use serde::{Deserialize, Serialize};

use crate::error::ComplianceError;
use crate::rules::classifier::{self, StepResult};
use crate::rules::DecisionTree;

/// A recorded answer in the assessment questionnaire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Answer {
    /// The tree ID this answer belongs to.
    pub tree_id: String,
    /// The question node ID.
    pub node_id: String,
    /// The chosen option label.
    pub label: String,
    /// The next node ID that was navigated to.
    pub next_node_id: String,
}

/// State of an ongoing assessment questionnaire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestionnaireState {
    /// The decision tree being walked.
    pub tree_id: String,
    /// Current node ID.
    pub current_node_id: String,
    /// Answers recorded so far.
    pub answers: Vec<Answer>,
    /// Whether the questionnaire is complete.
    pub completed: bool,
    /// Final classification (set when completed).
    pub classification: Option<String>,
    /// Final explanation (set when completed).
    pub explanation: Option<String>,
}

impl QuestionnaireState {
    /// Start a new questionnaire for a given decision tree.
    ///
    /// # Errors
    ///
    /// Returns an error if the tree has no nodes.
    pub fn start(tree: &DecisionTree) -> Result<Self, ComplianceError> {
        let first = tree
            .first_node()
            .ok_or_else(|| ComplianceError::RuleNotFound(tree.id.clone()))?;

        let first_id = match first {
            crate::rules::DecisionNode::Question { id, .. }
            | crate::rules::DecisionNode::Result { id, .. } => id.clone(),
        };

        let mut state = Self {
            tree_id: tree.id.clone(),
            current_node_id: first_id.clone(),
            answers: Vec::new(),
            completed: false,
            classification: None,
            explanation: None,
        };

        // If the first node is already a result, mark as completed
        if let StepResult::Classification {
            classification,
            explanation,
            ..
        } = classifier::step(tree, &first_id)?
        {
            state.completed = true;
            state.classification = Some(classification);
            state.explanation = Some(explanation);
        }

        Ok(state)
    }

    /// Submit an answer for the current question and advance.
    ///
    /// Returns the new current step (question or result).
    ///
    /// # Errors
    ///
    /// Returns an error if the questionnaire is already completed,
    /// or the answer is invalid.
    pub fn answer(
        &mut self,
        tree: &DecisionTree,
        chosen_label: &str,
    ) -> Result<StepResult, ComplianceError> {
        if self.completed {
            return Err(ComplianceError::InvalidInput(
                "cuestionario ya completado".to_owned(),
            ));
        }

        let next_id = classifier::resolve_answer(tree, &self.current_node_id, chosen_label)?;

        self.answers.push(Answer {
            tree_id: self.tree_id.clone(),
            node_id: self.current_node_id.clone(),
            label: chosen_label.to_owned(),
            next_node_id: next_id.clone(),
        });

        let result = classifier::step(tree, &next_id)?;
        self.current_node_id = next_id;

        if let StepResult::Classification {
            ref classification,
            ref explanation,
            ..
        } = result
        {
            self.completed = true;
            self.classification = Some(classification.clone());
            self.explanation = Some(explanation.clone());
        }

        Ok(result)
    }

    /// Get the current step without advancing.
    ///
    /// # Errors
    ///
    /// Returns an error if the current node cannot be found.
    pub fn current_step(
        &self,
        tree: &DecisionTree,
    ) -> Result<StepResult, ComplianceError> {
        classifier::step(tree, &self.current_node_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::loader::load_tree_from_str;

    fn two_step_tree() -> DecisionTree {
        load_tree_from_str(
            r#"
id: assessment_test
name: "Test de evaluación"
version: "1.0"
nodes:
  - type: question
    id: q1
    text: "¿El sistema toma decisiones automatizadas?"
    options:
      - label: "Sí"
        next: q2
      - label: "No"
        next: r_minimal
  - type: question
    id: q2
    text: "¿Afecta a derechos fundamentales?"
    options:
      - label: "Sí"
        next: r_high
      - label: "No"
        next: r_limited
  - type: result
    id: r_high
    classification: high_risk
    explanation: "Alto riesgo por afectación a derechos fundamentales."
  - type: result
    id: r_limited
    classification: limited_risk
    explanation: "Riesgo limitado."
  - type: result
    id: r_minimal
    classification: minimal_risk
    explanation: "Riesgo mínimo."
"#,
        )
        .unwrap()
    }

    #[test]
    fn test_start_questionnaire() {
        let tree = two_step_tree();
        let state = QuestionnaireState::start(&tree).unwrap();
        assert!(!state.completed);
        assert_eq!(state.current_node_id, "q1");
        assert!(state.answers.is_empty());
    }

    #[test]
    fn test_answer_to_completion_high_risk() {
        let tree = two_step_tree();
        let mut state = QuestionnaireState::start(&tree).unwrap();

        let step1 = state.answer(&tree, "Sí").unwrap();
        assert!(matches!(step1, StepResult::NextQuestion { .. }));
        assert!(!state.completed);
        assert_eq!(state.answers.len(), 1);

        let step2 = state.answer(&tree, "Sí").unwrap();
        assert!(matches!(step2, StepResult::Classification { .. }));
        assert!(state.completed);
        assert_eq!(state.classification.as_deref(), Some("high_risk"));
        assert_eq!(state.answers.len(), 2);
    }

    #[test]
    fn test_answer_to_completion_minimal() {
        let tree = two_step_tree();
        let mut state = QuestionnaireState::start(&tree).unwrap();

        let step1 = state.answer(&tree, "No").unwrap();
        assert!(matches!(step1, StepResult::Classification { .. }));
        assert!(state.completed);
        assert_eq!(state.classification.as_deref(), Some("minimal_risk"));
    }

    #[test]
    fn test_answer_after_completion() {
        let tree = two_step_tree();
        let mut state = QuestionnaireState::start(&tree).unwrap();
        state.answer(&tree, "No").unwrap();

        let result = state.answer(&tree, "Sí");
        assert!(result.is_err());
    }

    #[test]
    fn test_serialization_roundtrip() {
        let tree = two_step_tree();
        let mut state = QuestionnaireState::start(&tree).unwrap();
        state.answer(&tree, "Sí").unwrap();

        let json = serde_json::to_string(&state).unwrap();
        let deserialized: QuestionnaireState = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.current_node_id, state.current_node_id);
        assert_eq!(deserialized.answers.len(), 1);
    }

    #[test]
    fn test_current_step() {
        let tree = two_step_tree();
        let state = QuestionnaireState::start(&tree).unwrap();
        let step = state.current_step(&tree).unwrap();
        assert!(matches!(step, StepResult::NextQuestion { .. }));
    }
}
