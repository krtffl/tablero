use crate::error::ComplianceError;
use crate::rules::{DecisionNode, DecisionTree};

/// The outcome of advancing one step through a decision tree.
#[derive(Debug, Clone)]
pub enum StepResult {
    /// The next node is a question — present it to the user.
    NextQuestion {
        node_id: String,
        text: String,
        help: Option<String>,
        options: Vec<(String, String)>, // (label, next_node_id)
    },
    /// The tree has reached a terminal result.
    Classification {
        node_id: String,
        classification: String,
        explanation: String,
    },
}

/// Advance one step in the decision tree.
///
/// Given the current node ID and the user's answer (the `next` field
/// of the chosen option), return the next state.
///
/// # Errors
///
/// Returns [`ComplianceError::RuleNotFound`] if the current node or
/// the target node cannot be found.
pub fn step(tree: &DecisionTree, current_node_id: &str) -> Result<StepResult, ComplianceError> {
    let node = tree
        .get_node(current_node_id)
        .ok_or_else(|| ComplianceError::RuleNotFound(current_node_id.to_owned()))?;

    match node {
        DecisionNode::Question {
            id,
            text,
            help,
            options,
        } => Ok(StepResult::NextQuestion {
            node_id: id.clone(),
            text: text.clone(),
            help: help.clone(),
            options: options
                .iter()
                .map(|o| (o.label.clone(), o.next.clone()))
                .collect(),
        }),
        DecisionNode::Result {
            id,
            classification,
            explanation,
        } => Ok(StepResult::Classification {
            node_id: id.clone(),
            classification: classification.clone(),
            explanation: explanation.clone(),
        }),
    }
}

/// Resolve the next node after the user picks an option.
///
/// Returns the `next` node ID for the chosen option label, or an error
/// if the current node is not a question or the label is not found.
///
/// # Errors
///
/// Returns [`ComplianceError::RuleNotFound`] if the node or option is
/// not found.
pub fn resolve_answer(
    tree: &DecisionTree,
    current_node_id: &str,
    chosen_label: &str,
) -> Result<String, ComplianceError> {
    let node = tree
        .get_node(current_node_id)
        .ok_or_else(|| ComplianceError::RuleNotFound(current_node_id.to_owned()))?;

    match node {
        DecisionNode::Question { options, .. } => {
            let option = options
                .iter()
                .find(|o| o.label == chosen_label)
                .ok_or_else(|| {
                    ComplianceError::InvalidInput(format!(
                        "opción '{chosen_label}' no encontrada en nodo '{current_node_id}'"
                    ))
                })?;
            Ok(option.next.clone())
        }
        DecisionNode::Result { .. } => Err(ComplianceError::InvalidInput(
            "no se puede responder a un nodo de resultado".to_owned(),
        )),
    }
}

/// Walk the entire tree with pre-determined answers and return the
/// final classification.
///
/// `answers` is a slice of chosen labels, one per question encountered.
///
/// # Errors
///
/// Returns an error if the tree cannot be fully traversed with the
/// given answers.
pub fn classify(
    tree: &DecisionTree,
    answers: &[&str],
) -> Result<(String, String), ComplianceError> {
    let first = tree
        .first_node()
        .ok_or_else(|| ComplianceError::RuleNotFound("empty tree".to_owned()))?;

    let mut current_id = match first {
        DecisionNode::Question { id, .. } | DecisionNode::Result { id, .. } => id.clone(),
    };

    let mut answer_idx = 0;

    loop {
        match step(tree, &current_id)? {
            StepResult::Classification {
                classification,
                explanation,
                ..
            } => return Ok((classification, explanation)),
            StepResult::NextQuestion { .. } => {
                if answer_idx >= answers.len() {
                    return Err(ComplianceError::InvalidInput(
                        "respuestas insuficientes para completar el árbol".to_owned(),
                    ));
                }
                current_id = resolve_answer(tree, &current_id, answers[answer_idx])?;
                answer_idx += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::loader::load_tree_from_str;

    fn sample_tree() -> DecisionTree {
        load_tree_from_str(
            r#"
id: test
name: "Test"
version: "1.0"
nodes:
  - type: question
    id: q1
    text: "¿Pregunta 1?"
    help: "Ayuda"
    options:
      - label: "Sí"
        next: q2
      - label: "No"
        next: r_low
  - type: question
    id: q2
    text: "¿Pregunta 2?"
    options:
      - label: "Sí"
        next: r_high
      - label: "No"
        next: r_low
  - type: result
    id: r_high
    classification: high_risk
    explanation: "Alto riesgo."
  - type: result
    id: r_low
    classification: low_risk
    explanation: "Bajo riesgo."
"#,
        )
        .unwrap()
    }

    #[test]
    fn test_step_question() {
        let tree = sample_tree();
        let result = step(&tree, "q1").unwrap();
        match result {
            StepResult::NextQuestion {
                node_id, options, ..
            } => {
                assert_eq!(node_id, "q1");
                assert_eq!(options.len(), 2);
            }
            StepResult::Classification { .. } => panic!("expected question"),
        }
    }

    #[test]
    fn test_step_result() {
        let tree = sample_tree();
        let result = step(&tree, "r_high").unwrap();
        match result {
            StepResult::Classification { classification, .. } => {
                assert_eq!(classification, "high_risk");
            }
            StepResult::NextQuestion { .. } => panic!("expected classification"),
        }
    }

    #[test]
    fn test_resolve_answer() {
        let tree = sample_tree();
        let next = resolve_answer(&tree, "q1", "Sí").unwrap();
        assert_eq!(next, "q2");
    }

    #[test]
    fn test_resolve_answer_invalid_option() {
        let tree = sample_tree();
        let result = resolve_answer(&tree, "q1", "Tal vez");
        assert!(result.is_err());
    }

    #[test]
    fn test_classify_high_risk() {
        let tree = sample_tree();
        let (classification, _) = classify(&tree, &["Sí", "Sí"]).unwrap();
        assert_eq!(classification, "high_risk");
    }

    #[test]
    fn test_classify_low_risk_first_no() {
        let tree = sample_tree();
        let (classification, _) = classify(&tree, &["No"]).unwrap();
        assert_eq!(classification, "low_risk");
    }

    #[test]
    fn test_classify_low_risk_second_no() {
        let tree = sample_tree();
        let (classification, _) = classify(&tree, &["Sí", "No"]).unwrap();
        assert_eq!(classification, "low_risk");
    }

    #[test]
    fn test_classify_insufficient_answers() {
        let tree = sample_tree();
        let result = classify(&tree, &["Sí"]);
        assert!(result.is_err());
    }

    #[test]
    fn test_step_nonexistent_node() {
        let tree = sample_tree();
        let result = step(&tree, "nonexistent");
        assert!(result.is_err());
    }
}
