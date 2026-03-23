use std::collections::HashSet;

use crate::checklist::definition::ChecklistDefinition;
use crate::db::ChecklistResponseRow;

/// Progress of a checklist for a given AI system.
#[derive(Debug, Clone)]
pub struct ChecklistProgress {
    /// Total required items in the checklist.
    pub required_total: usize,
    /// Number of required items answered.
    pub required_answered: usize,
    /// Total items in the checklist (required + optional).
    pub total_items: usize,
    /// Total items answered (required + optional).
    pub total_answered: usize,
}

impl ChecklistProgress {
    /// Percentage of required items completed (0–100).
    #[must_use]
    pub fn required_percent(&self) -> f64 {
        if self.required_total == 0 {
            return 100.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let pct = (self.required_answered as f64 / self.required_total as f64) * 100.0;
        pct
    }

    /// Whether all required items have been answered.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.required_answered >= self.required_total
    }
}

/// Calculate the progress of a checklist given its definition and
/// the stored responses.
#[must_use]
pub fn calculate_progress(
    definition: &ChecklistDefinition,
    responses: &[ChecklistResponseRow],
) -> ChecklistProgress {
    let answered_ids: HashSet<&str> = responses.iter().map(|r| r.item_id.as_str()).collect();

    let required_ids = definition.required_item_ids();
    let required_answered = required_ids
        .iter()
        .filter(|id| answered_ids.contains(**id))
        .count();

    ChecklistProgress {
        required_total: required_ids.len(),
        required_answered,
        total_items: definition.total_items(),
        total_answered: answered_ids.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checklist::definition::load_checklist_from_str;

    fn sample_definition() -> ChecklistDefinition {
        load_checklist_from_str(
            r#"
id: progress_test
name: "Test"
sections:
  - id: s1
    title: "Sección 1"
    items:
      - id: req1
        text: "Requerido 1"
        input_type: "yes_no"
        required: true
      - id: req2
        text: "Requerido 2"
        input_type: "yes_no"
        required: true
      - id: opt1
        text: "Opcional 1"
        input_type: "text"
        required: false
"#,
        )
        .unwrap()
    }

    fn make_response(item_id: &str) -> ChecklistResponseRow {
        ChecklistResponseRow {
            id: 1,
            ai_system_id: 1,
            guide_id: "progress_test".to_owned(),
            item_id: item_id.to_owned(),
            response: "yes".to_owned(),
            notes: None,
            responded_at: "2026-01-01T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn test_empty_progress() {
        let def = sample_definition();
        let progress = calculate_progress(&def, &[]);
        assert_eq!(progress.required_total, 2);
        assert_eq!(progress.required_answered, 0);
        assert_eq!(progress.total_items, 3);
        assert_eq!(progress.total_answered, 0);
        assert!(!progress.is_complete());
        assert!((progress.required_percent() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_partial_progress() {
        let def = sample_definition();
        let responses = vec![make_response("req1")];
        let progress = calculate_progress(&def, &responses);
        assert_eq!(progress.required_answered, 1);
        assert!(!progress.is_complete());
        assert!((progress.required_percent() - 50.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_complete_progress() {
        let def = sample_definition();
        let responses = vec![make_response("req1"), make_response("req2")];
        let progress = calculate_progress(&def, &responses);
        assert!(progress.is_complete());
        assert!((progress.required_percent() - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_with_optional_answered() {
        let def = sample_definition();
        let responses = vec![
            make_response("req1"),
            make_response("req2"),
            make_response("opt1"),
        ];
        let progress = calculate_progress(&def, &responses);
        assert!(progress.is_complete());
        assert_eq!(progress.total_answered, 3);
    }

    #[test]
    fn test_no_required_items() {
        let def = load_checklist_from_str(
            r#"
id: all_optional
name: "Test"
sections:
  - id: s1
    title: "S1"
    items:
      - id: opt1
        text: "Opcional"
        input_type: "text"
        required: false
"#,
        )
        .unwrap();

        let progress = calculate_progress(&def, &[]);
        assert!(progress.is_complete());
        assert!((progress.required_percent() - 100.0).abs() < f64::EPSILON);
    }
}
