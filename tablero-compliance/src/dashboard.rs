use std::collections::HashMap;
use std::hash::BuildHasher;

use rusqlite::Connection;

use crate::checklist::definition::ChecklistDefinition;
use crate::checklist::responses;
use crate::db;
use crate::error::ComplianceError;

/// Aggregated compliance dashboard data for an account.
#[derive(Debug, Clone)]
pub struct DashboardData {
    /// Total number of AI systems.
    pub total_systems: usize,
    /// Systems by risk classification.
    pub by_risk: HashMap<String, usize>,
    /// Systems by status.
    pub by_status: HashMap<String, usize>,
    /// Number of systems with incomplete assessments.
    pub pending_assessments: usize,
    /// Per-system checklist progress summaries.
    pub checklist_summaries: Vec<SystemChecklistSummary>,
}

/// Checklist progress summary for a single AI system.
#[derive(Debug, Clone)]
pub struct SystemChecklistSummary {
    pub system_id: i64,
    pub system_name: String,
    pub risk_classification: Option<String>,
    /// Average completion percentage across all applicable checklists.
    pub avg_completion: f64,
    /// Number of checklists fully completed.
    pub completed_checklists: usize,
    /// Total applicable checklists.
    pub total_checklists: usize,
}

/// Build the compliance dashboard for a given account.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on database failures.
pub fn build_dashboard<S: BuildHasher>(
    conn: &Connection,
    account_id: i64,
    checklists: &HashMap<String, ChecklistDefinition, S>,
) -> Result<DashboardData, ComplianceError> {
    let systems = db::list_ai_systems(conn, account_id)?;

    let mut by_risk: HashMap<String, usize> = HashMap::new();
    let mut by_status: HashMap<String, usize> = HashMap::new();
    let mut pending_assessments: usize = 0;
    let mut checklist_summaries = Vec::new();

    for system in &systems {
        // Count by risk classification
        let risk_key = system
            .risk_classification
            .clone()
            .unwrap_or_else(|| "unclassified".to_owned());
        *by_risk.entry(risk_key).or_insert(0) += 1;

        // Count by status
        *by_status.entry(system.status.clone()).or_insert(0) += 1;

        // Check for in-progress assessments
        if let Some(assessment) = db::get_latest_assessment(conn, system.id)?
            && assessment.status == "in_progress"
        {
            pending_assessments += 1;
        }

        // Calculate checklist progress
        let mut completed_count = 0usize;
        let mut total_percent = 0.0f64;
        let applicable = checklists.len();

        for (guide_id, definition) in checklists {
            let resp = db::get_checklist_responses(conn, system.id, guide_id)?;
            let progress = responses::calculate_progress(definition, &resp);
            total_percent += progress.required_percent();
            if progress.is_complete() {
                completed_count += 1;
            }
        }

        #[allow(clippy::cast_precision_loss)]
        let avg = if applicable > 0 {
            total_percent / applicable as f64
        } else {
            0.0
        };

        checklist_summaries.push(SystemChecklistSummary {
            system_id: system.id,
            system_name: system.name.clone(),
            risk_classification: system.risk_classification.clone(),
            avg_completion: avg,
            completed_checklists: completed_count,
            total_checklists: applicable,
        });
    }

    Ok(DashboardData {
        total_systems: systems.len(),
        by_risk,
        by_status,
        pending_assessments,
        checklist_summaries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checklist::definition::load_checklist_from_str;

    fn setup() -> (Connection, HashMap<String, ChecklistDefinition>) {
        let conn = Connection::open_in_memory().unwrap();
        db::init_compliance_schema(&conn).unwrap();

        let mut checklists = HashMap::new();
        let cl = load_checklist_from_str(
            r#"
id: test_guide
name: "Test"
sections:
  - id: s1
    title: "S1"
    items:
      - id: item1
        text: "Req 1"
        input_type: "yes_no"
        required: true
      - id: item2
        text: "Req 2"
        input_type: "yes_no"
        required: true
"#,
        )
        .unwrap();
        checklists.insert(cl.id.clone(), cl);

        (conn, checklists)
    }

    #[test]
    fn test_empty_dashboard() {
        let (conn, checklists) = setup();
        let data = build_dashboard(&conn, 1, &checklists).unwrap();
        assert_eq!(data.total_systems, 0);
        assert!(data.by_risk.is_empty());
    }

    #[test]
    fn test_dashboard_with_systems() {
        let (conn, checklists) = setup();

        let id1 = db::create_ai_system(&conn, 1, "Sistema A", None, "Prop", None, None).unwrap();
        db::update_ai_system_classification(&conn, id1, "high_risk").unwrap();

        db::create_ai_system(&conn, 1, "Sistema B", None, "Prop", None, None).unwrap();

        let data = build_dashboard(&conn, 1, &checklists).unwrap();
        assert_eq!(data.total_systems, 2);
        assert_eq!(*data.by_risk.get("high_risk").unwrap_or(&0), 1);
        assert_eq!(*data.by_risk.get("unclassified").unwrap_or(&0), 1);
        assert_eq!(data.checklist_summaries.len(), 2);
    }

    #[test]
    fn test_dashboard_checklist_progress() {
        let (conn, checklists) = setup();

        let sys_id = db::create_ai_system(&conn, 1, "Sistema", None, "Prop", None, None).unwrap();

        // Answer one of two required items
        db::save_checklist_response(&conn, sys_id, "test_guide", "item1", "yes", None).unwrap();

        let data = build_dashboard(&conn, 1, &checklists).unwrap();
        let summary = &data.checklist_summaries[0];
        assert!((summary.avg_completion - 50.0).abs() < f64::EPSILON);
        assert_eq!(summary.completed_checklists, 0);
    }

    #[test]
    fn test_dashboard_pending_assessment() {
        let (conn, checklists) = setup();

        let sys_id = db::create_ai_system(&conn, 1, "Sistema", None, "Prop", None, None).unwrap();
        db::create_assessment(&conn, sys_id, "2026.1").unwrap();

        let data = build_dashboard(&conn, 1, &checklists).unwrap();
        assert_eq!(data.pending_assessments, 1);
    }
}
