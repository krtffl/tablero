use rusqlite::{Connection, params};

use crate::error::ComplianceError;
use crate::inventory::models::AiSystem;

/// Initialize the compliance schema in the given `SQLite` connection.
///
/// All tables are prefixed with `compliance_` to avoid conflicts with
/// the main tablero schema.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] if any DDL statement fails.
pub fn init_compliance_schema(conn: &Connection) -> Result<(), ComplianceError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS compliance_ai_systems (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            provider TEXT,
            purpose TEXT NOT NULL,
            department TEXT,
            risk_classification TEXT,
            status TEXT NOT NULL DEFAULT 'draft',
            notes TEXT,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
        );
        CREATE INDEX IF NOT EXISTS idx_compliance_sys_account
            ON compliance_ai_systems(account_id);

        CREATE TABLE IF NOT EXISTS compliance_assessments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ai_system_id INTEGER NOT NULL REFERENCES compliance_ai_systems(id),
            rules_version TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'in_progress',
            answers TEXT NOT NULL DEFAULT '[]',
            result TEXT,
            explanation TEXT,
            started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
            completed_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_compliance_assess_sys
            ON compliance_assessments(ai_system_id);

        CREATE TABLE IF NOT EXISTS compliance_checklist_responses (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ai_system_id INTEGER NOT NULL,
            guide_id TEXT NOT NULL,
            item_id TEXT NOT NULL,
            response TEXT NOT NULL,
            notes TEXT,
            responded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
            UNIQUE(ai_system_id, guide_id, item_id)
        );
        CREATE INDEX IF NOT EXISTS idx_compliance_checklist
            ON compliance_checklist_responses(ai_system_id, guide_id);

        CREATE TABLE IF NOT EXISTS compliance_fria_documents (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ai_system_id INTEGER NOT NULL,
            form_data TEXT NOT NULL DEFAULT '{}',
            status TEXT NOT NULL DEFAULT 'in_progress',
            completed_at TEXT,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
        );",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// AI System CRUD
// ---------------------------------------------------------------------------

/// Insert a new AI system into the inventory.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn create_ai_system(
    conn: &Connection,
    account_id: i64,
    name: &str,
    provider: Option<&str>,
    purpose: &str,
    department: Option<&str>,
    notes: Option<&str>,
) -> Result<i64, ComplianceError> {
    conn.execute(
        "INSERT INTO compliance_ai_systems
            (account_id, name, provider, purpose, department, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![account_id, name, provider, purpose, department, notes],
    )?;
    Ok(conn.last_insert_rowid())
}

/// List all AI systems for a given account.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn list_ai_systems(
    conn: &Connection,
    account_id: i64,
) -> Result<Vec<AiSystem>, ComplianceError> {
    let mut stmt = conn.prepare(
        "SELECT id, account_id, name, provider, purpose, department,
                risk_classification, status, notes, created_at, updated_at
         FROM compliance_ai_systems
         WHERE account_id = ?1
         ORDER BY updated_at DESC",
    )?;

    let rows = stmt.query_map(params![account_id], row_to_ai_system)?;
    let mut systems = Vec::new();
    for row in rows {
        systems.push(row?);
    }
    Ok(systems)
}

/// Get a single AI system by ID.
///
/// # Errors
///
/// Returns [`ComplianceError::SystemNotFound`] if no matching row exists.
pub fn get_ai_system(conn: &Connection, id: i64) -> Result<AiSystem, ComplianceError> {
    let mut stmt = conn.prepare(
        "SELECT id, account_id, name, provider, purpose, department,
                risk_classification, status, notes, created_at, updated_at
         FROM compliance_ai_systems
         WHERE id = ?1",
    )?;

    stmt.query_row(params![id], row_to_ai_system)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => ComplianceError::SystemNotFound(id),
            other => ComplianceError::Database(other),
        })
}

/// Update an existing AI system's mutable fields.
///
/// # Errors
///
/// Returns [`ComplianceError::SystemNotFound`] if no matching row exists.
pub fn update_ai_system(
    conn: &Connection,
    id: i64,
    name: &str,
    provider: Option<&str>,
    purpose: &str,
    department: Option<&str>,
    notes: Option<&str>,
) -> Result<(), ComplianceError> {
    let affected = conn.execute(
        "UPDATE compliance_ai_systems
         SET name = ?1, provider = ?2, purpose = ?3, department = ?4, notes = ?5,
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')
         WHERE id = ?6",
        params![name, provider, purpose, department, notes, id],
    )?;

    if affected == 0 {
        return Err(ComplianceError::SystemNotFound(id));
    }
    Ok(())
}

/// Retire (soft-delete) an AI system by setting its status to `retired`.
///
/// # Errors
///
/// Returns [`ComplianceError::SystemNotFound`] if no matching row exists.
pub fn retire_ai_system(conn: &Connection, id: i64) -> Result<(), ComplianceError> {
    let affected = conn.execute(
        "UPDATE compliance_ai_systems
         SET status = 'retired',
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')
         WHERE id = ?1",
        params![id],
    )?;

    if affected == 0 {
        return Err(ComplianceError::SystemNotFound(id));
    }
    Ok(())
}

/// Update the risk classification of an AI system (called after an
/// assessment completes).
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn update_ai_system_classification(
    conn: &Connection,
    id: i64,
    classification: &str,
) -> Result<(), ComplianceError> {
    let affected = conn.execute(
        "UPDATE compliance_ai_systems
         SET risk_classification = ?1, status = 'classified',
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')
         WHERE id = ?2",
        params![classification, id],
    )?;

    if affected == 0 {
        return Err(ComplianceError::SystemNotFound(id));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Assessment CRUD
// ---------------------------------------------------------------------------

/// Assessment row from the database.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AssessmentRow {
    pub id: i64,
    pub ai_system_id: i64,
    pub rules_version: String,
    pub status: String,
    pub answers: String,
    pub result: Option<String>,
    pub explanation: Option<String>,
    pub started_at: String,
    pub completed_at: Option<String>,
}

/// Create a new assessment for an AI system.
///
/// # Errors
///
/// Returns [`ComplianceError::AssessmentInProgress`] if there is already
/// an incomplete assessment for this system.
pub fn create_assessment(
    conn: &Connection,
    ai_system_id: i64,
    rules_version: &str,
) -> Result<i64, ComplianceError> {
    // Check for existing in-progress assessment
    let existing: Option<i64> = conn
        .prepare(
            "SELECT id FROM compliance_assessments
             WHERE ai_system_id = ?1 AND status = 'in_progress'",
        )?
        .query_row(params![ai_system_id], |row| row.get(0))
        .ok();

    if existing.is_some() {
        return Err(ComplianceError::AssessmentInProgress(ai_system_id));
    }

    conn.execute(
        "INSERT INTO compliance_assessments (ai_system_id, rules_version)
         VALUES (?1, ?2)",
        params![ai_system_id, rules_version],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Get an assessment by ID.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn get_assessment(conn: &Connection, id: i64) -> Result<AssessmentRow, ComplianceError> {
    let mut stmt = conn.prepare(
        "SELECT id, ai_system_id, rules_version, status, answers,
                result, explanation, started_at, completed_at
         FROM compliance_assessments
         WHERE id = ?1",
    )?;

    stmt.query_row(params![id], |row| {
        Ok(AssessmentRow {
            id: row.get(0)?,
            ai_system_id: row.get(1)?,
            rules_version: row.get(2)?,
            status: row.get(3)?,
            answers: row.get(4)?,
            result: row.get(5)?,
            explanation: row.get(6)?,
            started_at: row.get(7)?,
            completed_at: row.get(8)?,
        })
    })
    .map_err(ComplianceError::Database)
}

/// Get the latest assessment for a given AI system.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn get_latest_assessment(
    conn: &Connection,
    ai_system_id: i64,
) -> Result<Option<AssessmentRow>, ComplianceError> {
    let mut stmt = conn.prepare(
        "SELECT id, ai_system_id, rules_version, status, answers,
                result, explanation, started_at, completed_at
         FROM compliance_assessments
         WHERE ai_system_id = ?1
         ORDER BY started_at DESC
         LIMIT 1",
    )?;

    let result = stmt.query_row(params![ai_system_id], |row| {
        Ok(AssessmentRow {
            id: row.get(0)?,
            ai_system_id: row.get(1)?,
            rules_version: row.get(2)?,
            status: row.get(3)?,
            answers: row.get(4)?,
            result: row.get(5)?,
            explanation: row.get(6)?,
            started_at: row.get(7)?,
            completed_at: row.get(8)?,
        })
    });

    match result {
        Ok(row) => Ok(Some(row)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(ComplianceError::Database(e)),
    }
}

/// Update assessment answers, and optionally complete it.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn update_assessment(
    conn: &Connection,
    id: i64,
    answers: &str,
    result: Option<&str>,
    explanation: Option<&str>,
    completed: bool,
) -> Result<(), ComplianceError> {
    if completed {
        conn.execute(
            "UPDATE compliance_assessments
             SET answers = ?1, result = ?2, explanation = ?3,
                 status = 'completed',
                 completed_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')
             WHERE id = ?4",
            params![answers, result, explanation, id],
        )?;
    } else {
        conn.execute(
            "UPDATE compliance_assessments
             SET answers = ?1
             WHERE id = ?2",
            params![answers, id],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Checklist responses
// ---------------------------------------------------------------------------

/// A single checklist item response.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChecklistResponseRow {
    pub id: i64,
    pub ai_system_id: i64,
    pub guide_id: String,
    pub item_id: String,
    pub response: String,
    pub notes: Option<String>,
    pub responded_at: String,
}

/// Save (upsert) a checklist response for a specific item.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn save_checklist_response(
    conn: &Connection,
    ai_system_id: i64,
    guide_id: &str,
    item_id: &str,
    response: &str,
    notes: Option<&str>,
) -> Result<(), ComplianceError> {
    conn.execute(
        "INSERT INTO compliance_checklist_responses
            (ai_system_id, guide_id, item_id, response, notes)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(ai_system_id, guide_id, item_id) DO UPDATE SET
            response = excluded.response,
            notes = excluded.notes,
            responded_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')",
        params![ai_system_id, guide_id, item_id, response, notes],
    )?;
    Ok(())
}

/// Get all checklist responses for a system + guide.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn get_checklist_responses(
    conn: &Connection,
    ai_system_id: i64,
    guide_id: &str,
) -> Result<Vec<ChecklistResponseRow>, ComplianceError> {
    let mut stmt = conn.prepare(
        "SELECT id, ai_system_id, guide_id, item_id, response, notes, responded_at
         FROM compliance_checklist_responses
         WHERE ai_system_id = ?1 AND guide_id = ?2
         ORDER BY item_id",
    )?;

    let rows = stmt.query_map(params![ai_system_id, guide_id], |row| {
        Ok(ChecklistResponseRow {
            id: row.get(0)?,
            ai_system_id: row.get(1)?,
            guide_id: row.get(2)?,
            item_id: row.get(3)?,
            response: row.get(4)?,
            notes: row.get(5)?,
            responded_at: row.get(6)?,
        })
    })?;

    let mut results = Vec::new();
    for row in rows {
        results.push(row?);
    }
    Ok(results)
}

/// Count responses for a system across all guides.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn count_checklist_responses(
    conn: &Connection,
    ai_system_id: i64,
) -> Result<i64, ComplianceError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM compliance_checklist_responses WHERE ai_system_id = ?1",
        params![ai_system_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

// ---------------------------------------------------------------------------
// FRIA documents
// ---------------------------------------------------------------------------

/// FRIA (Fundamental Rights Impact Assessment) document row.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FriaRow {
    pub id: i64,
    pub ai_system_id: i64,
    pub form_data: String,
    pub status: String,
    pub completed_at: Option<String>,
    pub created_at: String,
}

/// Create a new FRIA document for an AI system.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn create_fria(conn: &Connection, ai_system_id: i64) -> Result<i64, ComplianceError> {
    conn.execute(
        "INSERT INTO compliance_fria_documents (ai_system_id) VALUES (?1)",
        params![ai_system_id],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Update a FRIA document's form data.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn update_fria(
    conn: &Connection,
    id: i64,
    form_data: &str,
    completed: bool,
) -> Result<(), ComplianceError> {
    if completed {
        conn.execute(
            "UPDATE compliance_fria_documents
             SET form_data = ?1, status = 'completed',
                 completed_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')
             WHERE id = ?2",
            params![form_data, id],
        )?;
    } else {
        conn.execute(
            "UPDATE compliance_fria_documents
             SET form_data = ?1
             WHERE id = ?2",
            params![form_data, id],
        )?;
    }
    Ok(())
}

/// Get a FRIA document by ID.
///
/// # Errors
///
/// Returns [`ComplianceError::Database`] on failure.
pub fn get_fria(conn: &Connection, id: i64) -> Result<Option<FriaRow>, ComplianceError> {
    let mut stmt = conn.prepare(
        "SELECT id, ai_system_id, form_data, status, completed_at, created_at
         FROM compliance_fria_documents
         WHERE id = ?1",
    )?;

    let result = stmt.query_row(params![id], |row| {
        Ok(FriaRow {
            id: row.get(0)?,
            ai_system_id: row.get(1)?,
            form_data: row.get(2)?,
            status: row.get(3)?,
            completed_at: row.get(4)?,
            created_at: row.get(5)?,
        })
    });

    match result {
        Ok(row) => Ok(Some(row)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(ComplianceError::Database(e)),
    }
}

// ---------------------------------------------------------------------------
// Helper
// ---------------------------------------------------------------------------

fn row_to_ai_system(row: &rusqlite::Row<'_>) -> rusqlite::Result<AiSystem> {
    Ok(AiSystem {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        provider: row.get(3)?,
        purpose: row.get(4)?,
        department: row.get(5)?,
        risk_classification: row.get(6)?,
        status: row.get(7)?,
        notes: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        init_compliance_schema(&conn).expect("schema init");
        conn
    }

    #[test]
    fn test_schema_init_idempotent() {
        let conn = setup_db();
        // Running init twice should not fail
        init_compliance_schema(&conn).expect("second init");
    }

    #[test]
    fn test_create_and_get_ai_system() {
        let conn = setup_db();
        let id = create_ai_system(
            &conn,
            1,
            "ChatBot Interno",
            Some("OpenAI"),
            "Atención al cliente",
            Some("Soporte"),
            None,
        )
        .expect("create");

        let sys = get_ai_system(&conn, id).expect("get");
        assert_eq!(sys.name, "ChatBot Interno");
        assert_eq!(sys.provider.as_deref(), Some("OpenAI"));
        assert_eq!(sys.purpose, "Atención al cliente");
        assert_eq!(sys.status, "draft");
    }

    #[test]
    fn test_list_ai_systems() {
        let conn = setup_db();
        create_ai_system(&conn, 1, "Sistema A", None, "Propósito A", None, None).unwrap();
        create_ai_system(&conn, 1, "Sistema B", None, "Propósito B", None, None).unwrap();
        create_ai_system(&conn, 2, "Sistema C", None, "Propósito C", None, None).unwrap();

        let list = list_ai_systems(&conn, 1).unwrap();
        assert_eq!(list.len(), 2);

        let list2 = list_ai_systems(&conn, 2).unwrap();
        assert_eq!(list2.len(), 1);
    }

    #[test]
    fn test_update_ai_system() {
        let conn = setup_db();
        let id = create_ai_system(&conn, 1, "Original", None, "Propósito", None, None).unwrap();

        update_ai_system(
            &conn,
            id,
            "Actualizado",
            Some("Proveedor"),
            "Nuevo propósito",
            Some("IT"),
            Some("Notas"),
        )
        .unwrap();

        let sys = get_ai_system(&conn, id).unwrap();
        assert_eq!(sys.name, "Actualizado");
        assert_eq!(sys.provider.as_deref(), Some("Proveedor"));
        assert_eq!(sys.department.as_deref(), Some("IT"));
    }

    #[test]
    fn test_retire_ai_system() {
        let conn = setup_db();
        let id = create_ai_system(&conn, 1, "Para retirar", None, "Test", None, None).unwrap();
        retire_ai_system(&conn, id).unwrap();

        let sys = get_ai_system(&conn, id).unwrap();
        assert_eq!(sys.status, "retired");
    }

    #[test]
    fn test_retire_nonexistent_system() {
        let conn = setup_db();
        let result = retire_ai_system(&conn, 999);
        assert!(result.is_err());
    }

    #[test]
    fn test_assessment_crud() {
        let conn = setup_db();
        let sys_id = create_ai_system(&conn, 1, "Test", None, "Test", None, None).unwrap();

        let assess_id = create_assessment(&conn, sys_id, "2026.1").unwrap();
        let assess = get_assessment(&conn, assess_id).unwrap();
        assert_eq!(assess.status, "in_progress");
        assert_eq!(assess.rules_version, "2026.1");

        // Cannot create a second in-progress assessment
        let dup = create_assessment(&conn, sys_id, "2026.1");
        assert!(dup.is_err());

        // Complete the assessment
        update_assessment(
            &conn,
            assess_id,
            r#"[{"q":"q1","a":"Sí"}]"#,
            Some("high_risk"),
            Some("Sistema de alto riesgo"),
            true,
        )
        .unwrap();

        let completed = get_assessment(&conn, assess_id).unwrap();
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.result.as_deref(), Some("high_risk"));

        // Now we can create a new assessment
        let new_id = create_assessment(&conn, sys_id, "2026.2").unwrap();
        assert_ne!(new_id, assess_id);
    }

    #[test]
    fn test_latest_assessment() {
        let conn = setup_db();
        let sys_id = create_ai_system(&conn, 1, "Test", None, "Test", None, None).unwrap();

        // No assessments yet
        let latest = get_latest_assessment(&conn, sys_id).unwrap();
        assert!(latest.is_none());

        let id = create_assessment(&conn, sys_id, "2026.1").unwrap();
        let latest = get_latest_assessment(&conn, sys_id).unwrap();
        assert!(latest.is_some());
        assert_eq!(latest.unwrap().id, id);
    }

    #[test]
    fn test_checklist_response_upsert() {
        let conn = setup_db();
        let sys_id = create_ai_system(&conn, 1, "Test", None, "Test", None, None).unwrap();

        save_checklist_response(&conn, sys_id, "guide1", "item1", "yes", None).unwrap();
        save_checklist_response(&conn, sys_id, "guide1", "item2", "no", Some("nota")).unwrap();

        let responses = get_checklist_responses(&conn, sys_id, "guide1").unwrap();
        assert_eq!(responses.len(), 2);

        // Upsert: change the answer
        save_checklist_response(&conn, sys_id, "guide1", "item1", "no", Some("cambio")).unwrap();
        let responses = get_checklist_responses(&conn, sys_id, "guide1").unwrap();
        assert_eq!(responses.len(), 2);
        let item1 = responses.iter().find(|r| r.item_id == "item1").unwrap();
        assert_eq!(item1.response, "no");
        assert_eq!(item1.notes.as_deref(), Some("cambio"));
    }

    #[test]
    fn test_count_checklist_responses() {
        let conn = setup_db();
        let sys_id = create_ai_system(&conn, 1, "Test", None, "Test", None, None).unwrap();

        assert_eq!(count_checklist_responses(&conn, sys_id).unwrap(), 0);

        save_checklist_response(&conn, sys_id, "g1", "i1", "yes", None).unwrap();
        save_checklist_response(&conn, sys_id, "g1", "i2", "no", None).unwrap();
        save_checklist_response(&conn, sys_id, "g2", "i1", "yes", None).unwrap();

        assert_eq!(count_checklist_responses(&conn, sys_id).unwrap(), 3);
    }

    #[test]
    fn test_fria_crud() {
        let conn = setup_db();
        let sys_id = create_ai_system(&conn, 1, "Test", None, "Test", None, None).unwrap();

        let fria_id = create_fria(&conn, sys_id).unwrap();
        let fria = get_fria(&conn, fria_id).unwrap().unwrap();
        assert_eq!(fria.status, "in_progress");
        assert_eq!(fria.form_data, "{}");

        let data = r#"{"impact":"alto","measures":"formación"}"#;
        update_fria(&conn, fria_id, data, false).unwrap();
        let fria = get_fria(&conn, fria_id).unwrap().unwrap();
        assert_eq!(fria.form_data, data);
        assert_eq!(fria.status, "in_progress");

        update_fria(&conn, fria_id, data, true).unwrap();
        let fria = get_fria(&conn, fria_id).unwrap().unwrap();
        assert_eq!(fria.status, "completed");
        assert!(fria.completed_at.is_some());
    }

    #[test]
    fn test_get_nonexistent_fria() {
        let conn = setup_db();
        let result = get_fria(&conn, 999).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_update_classification() {
        let conn = setup_db();
        let id = create_ai_system(&conn, 1, "Test", None, "Test", None, None).unwrap();

        update_ai_system_classification(&conn, id, "high_risk").unwrap();
        let sys = get_ai_system(&conn, id).unwrap();
        assert_eq!(sys.risk_classification.as_deref(), Some("high_risk"));
        assert_eq!(sys.status, "classified");
    }
}
