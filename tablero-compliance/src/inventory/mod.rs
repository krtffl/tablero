pub mod models;

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use crate::db;

    #[test]
    fn test_create_list_retire_flow() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_compliance_schema(&conn).unwrap();

        // Create two systems
        let id1 = db::create_ai_system(
            &conn,
            1,
            "Chatbot RRHH",
            Some("Anthropic"),
            "Asistente de recursos humanos",
            Some("RRHH"),
            None,
        )
        .unwrap();

        let id2 = db::create_ai_system(
            &conn,
            1,
            "Filtro CV",
            Some("Interno"),
            "Preselección de candidatos",
            Some("RRHH"),
            Some("Posible alto riesgo"),
        )
        .unwrap();

        // List should show both
        let all = db::list_ai_systems(&conn, 1).unwrap();
        assert_eq!(all.len(), 2);

        // Retire one
        db::retire_ai_system(&conn, id1).unwrap();
        let sys = db::get_ai_system(&conn, id1).unwrap();
        assert_eq!(sys.status, "retired");

        // The other is still draft
        let sys2 = db::get_ai_system(&conn, id2).unwrap();
        assert_eq!(sys2.status, "draft");
    }

    #[test]
    fn test_system_not_found() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_compliance_schema(&conn).unwrap();

        let result = db::get_ai_system(&conn, 999);
        assert!(result.is_err());
    }
}
