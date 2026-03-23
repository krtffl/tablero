#[cfg(feature = "compliance")]
pub mod compliance {
    use std::collections::HashMap;

    use askama::Template;
    use axum::extract::{Path, Query, State};
    use axum::http::StatusCode;
    use axum::response::{Html, IntoResponse, Redirect, Response};
    use axum::routing::{get, post};
    use axum::{Form, Router};
    use serde::Deserialize;

    use tablero_compliance::assessment::questionnaire::QuestionnaireState;
    use tablero_compliance::checklist::responses as checklist_responses;
    use tablero_compliance::dashboard as compliance_dashboard;
    use tablero_compliance::db as compliance_db;
    use tablero_compliance::inventory::models::AiSystem;
    use tablero_compliance::rules::classifier::StepResult;

    use crate::state::AppState;

    // ---------------------------------------------------------------------------
    // Router
    // ---------------------------------------------------------------------------

    pub fn router() -> Router<AppState> {
        Router::new()
            .route("/compliance", get(dashboard))
            .route(
                "/compliance/inventory",
                get(list_systems).post(create_system),
            )
            .route("/compliance/inventory/new", get(new_system_form))
            .route("/compliance/inventory/{id}", get(system_detail))
            .route(
                "/compliance/inventory/{id}/edit",
                get(edit_system_form).post(update_system),
            )
            .route("/compliance/inventory/{id}/retire", post(retire_system))
            .route(
                "/compliance/inventory/{id}/assess",
                get(start_assessment).post(submit_answer),
            )
            .route(
                "/compliance/inventory/{id}/checklist/{guide_id}",
                get(show_checklist),
            )
            .route(
                "/compliance/inventory/{id}/checklist/{guide_id}/item/{item_id}",
                post(save_response),
            )
    }

    // ---------------------------------------------------------------------------
    // Template rendering helper
    // ---------------------------------------------------------------------------

    fn render_template(tmpl: impl Template) -> Response {
        match tmpl.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => {
                tracing::error!(error = %e, "compliance template render failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Dashboard
    // ---------------------------------------------------------------------------

    #[derive(Template)]
    #[template(path = "compliance/dashboard.html")]
    struct ComplianceDashboardTemplate {
        active: String,
        data: compliance_dashboard::DashboardData,
    }

    async fn dashboard(State(state): State<AppState>) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        // TODO: get account_id from session; for now use 1
        let account_id = 1_i64;

        let checklists = state
            .compliance_checklists
            .as_ref()
            .map_or_else(HashMap::new, |c| c.as_ref().clone());

        match compliance_dashboard::build_dashboard(conn, account_id, &checklists) {
            Ok(data) => render_template(ComplianceDashboardTemplate {
                active: "dashboard".to_owned(),
                data,
            }),
            Err(e) => {
                tracing::error!(error = %e, "compliance dashboard failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Inventory - List
    // ---------------------------------------------------------------------------

    #[derive(Template)]
    #[template(path = "compliance/inventory/list.html")]
    struct InventoryListTemplate {
        active: String,
        systems: Vec<AiSystem>,
    }

    async fn list_systems(State(state): State<AppState>) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();
        let account_id = 1_i64;

        match compliance_db::list_ai_systems(conn, account_id) {
            Ok(systems) => render_template(InventoryListTemplate {
                active: "inventory".to_owned(),
                systems,
            }),
            Err(e) => {
                tracing::error!(error = %e, "list systems failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Inventory - New form
    // ---------------------------------------------------------------------------

    #[derive(Template)]
    #[template(path = "compliance/inventory/new.html")]
    struct NewSystemTemplate {
        active: String,
        error: Option<String>,
    }

    async fn new_system_form() -> Response {
        render_template(NewSystemTemplate {
            active: "inventory".to_owned(),
            error: None,
        })
    }

    // ---------------------------------------------------------------------------
    // Inventory - Create
    // ---------------------------------------------------------------------------

    #[derive(Deserialize)]
    struct CreateSystemForm {
        name: String,
        provider: Option<String>,
        purpose: String,
        department: Option<String>,
        notes: Option<String>,
    }

    async fn create_system(
        State(state): State<AppState>,
        Form(form): Form<CreateSystemForm>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();
        let account_id = 1_i64;

        match compliance_db::create_ai_system(
            conn,
            account_id,
            &form.name,
            form.provider.as_deref(),
            &form.purpose,
            form.department.as_deref(),
            form.notes.as_deref(),
        ) {
            Ok(id) => Redirect::to(&format!("/compliance/inventory/{id}")).into_response(),
            Err(e) => {
                tracing::error!(error = %e, "create system failed");
                render_template(NewSystemTemplate {
                    active: "inventory".to_owned(),
                    error: Some(format!("Error al crear sistema: {e}")),
                })
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Inventory - Detail
    // ---------------------------------------------------------------------------

    #[derive(Template)]
    #[template(path = "compliance/inventory/detail.html")]
    struct SystemDetailTemplate {
        active: String,
        system: AiSystem,
        latest_assessment: Option<compliance_db::AssessmentRow>,
        checklist_progress: Vec<ChecklistProgressEntry>,
        available_trees: Vec<TreeSummary>,
    }

    struct ChecklistProgressEntry {
        guide_id: String,
        guide_name: String,
        percent: f64,
        complete: bool,
    }

    struct TreeSummary {
        id: String,
        name: String,
    }

    async fn system_detail(
        State(state): State<AppState>,
        Path(id): Path<i64>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        let system = match compliance_db::get_ai_system(conn, id) {
            Ok(s) => s,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        };

        let latest_assessment = compliance_db::get_latest_assessment(conn, id)
            .ok()
            .flatten();

        let checklists = state
            .compliance_checklists
            .as_ref()
            .map_or_else(HashMap::new, |c| c.as_ref().clone());

        let mut checklist_progress = Vec::new();
        for (guide_id, definition) in &checklists {
            let responses =
                compliance_db::get_checklist_responses(conn, id, guide_id).unwrap_or_default();
            let progress = checklist_responses::calculate_progress(definition, &responses);
            checklist_progress.push(ChecklistProgressEntry {
                guide_id: guide_id.clone(),
                guide_name: definition.name.clone(),
                percent: progress.required_percent(),
                complete: progress.is_complete(),
            });
        }

        let trees = state
            .compliance_trees
            .as_ref()
            .map_or_else(Vec::new, |t| {
                t.iter()
                    .map(|(id, tree)| TreeSummary {
                        id: id.clone(),
                        name: tree.name.clone(),
                    })
                    .collect()
            });

        render_template(SystemDetailTemplate {
            active: "inventory".to_owned(),
            system,
            latest_assessment,
            checklist_progress,
            available_trees: trees,
        })
    }

    // ---------------------------------------------------------------------------
    // Inventory - Edit form + update
    // ---------------------------------------------------------------------------

    #[derive(Template)]
    #[template(path = "compliance/inventory/edit.html")]
    struct EditSystemTemplate {
        active: String,
        system: AiSystem,
        error: Option<String>,
    }

    async fn edit_system_form(
        State(state): State<AppState>,
        Path(id): Path<i64>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        match compliance_db::get_ai_system(conn, id) {
            Ok(system) => render_template(EditSystemTemplate {
                active: "inventory".to_owned(),
                system,
                error: None,
            }),
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        }
    }

    #[derive(Deserialize)]
    struct UpdateSystemForm {
        name: String,
        provider: Option<String>,
        purpose: String,
        department: Option<String>,
        notes: Option<String>,
    }

    async fn update_system(
        State(state): State<AppState>,
        Path(id): Path<i64>,
        Form(form): Form<UpdateSystemForm>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        match compliance_db::update_ai_system(
            conn,
            id,
            &form.name,
            form.provider.as_deref(),
            &form.purpose,
            form.department.as_deref(),
            form.notes.as_deref(),
        ) {
            Ok(()) => Redirect::to(&format!("/compliance/inventory/{id}")).into_response(),
            Err(e) => {
                tracing::error!(error = %e, "update system failed");
                let system = compliance_db::get_ai_system(conn, id).ok();
                match system {
                    Some(system) => render_template(EditSystemTemplate {
                        active: "inventory".to_owned(),
                        system,
                        error: Some(format!("Error al actualizar: {e}")),
                    }),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Inventory - Retire
    // ---------------------------------------------------------------------------

    async fn retire_system(
        State(state): State<AppState>,
        Path(id): Path<i64>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        match compliance_db::retire_ai_system(conn, id) {
            Ok(()) => Redirect::to("/compliance/inventory").into_response(),
            Err(e) => {
                tracing::error!(error = %e, "retire system failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Assessment
    // ---------------------------------------------------------------------------

    #[derive(Deserialize)]
    struct AssessQuery {
        tree_id: Option<String>,
    }

    #[derive(Template)]
    #[template(path = "compliance/assessment/question.html")]
    struct AssessmentQuestionTemplate {
        active: String,
        system: AiSystem,
        tree_name: String,
        tree_id: String,
        node_id: String,
        question_text: String,
        help_text: Option<String>,
        options: Vec<(String, String)>,
        answers_json: String,
        progress_count: usize,
    }

    #[derive(Template)]
    #[template(path = "compliance/assessment/result.html")]
    struct AssessmentResultTemplate {
        active: String,
        system: AiSystem,
        classification: String,
        classification_label: String,
        explanation: String,
    }

    async fn start_assessment(
        State(state): State<AppState>,
        Path(id): Path<i64>,
        Query(query): Query<AssessQuery>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        let system = match compliance_db::get_ai_system(conn, id) {
            Ok(s) => s,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        };

        let trees = match &state.compliance_trees {
            Some(t) => t.clone(),
            None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };

        let tree_id = query
            .tree_id
            .unwrap_or_else(|| "article5_prohibited".to_owned());

        let tree = match trees.get(&tree_id) {
            Some(t) => t,
            None => return StatusCode::NOT_FOUND.into_response(),
        };

        let qs = match QuestionnaireState::start(tree) {
            Ok(qs) => qs,
            Err(e) => {
                tracing::error!(error = %e, "start assessment failed");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        };

        match qs.current_step(tree) {
            Ok(StepResult::NextQuestion {
                node_id,
                text,
                help,
                options,
            }) => {
                let answers_json = serde_json::to_string(&qs.answers).unwrap_or_default();
                render_template(AssessmentQuestionTemplate {
                    active: "inventory".to_owned(),
                    system,
                    tree_name: tree.name.clone(),
                    tree_id: tree_id.clone(),
                    node_id,
                    question_text: text,
                    help_text: help,
                    options,
                    answers_json,
                    progress_count: 0,
                })
            }
            Ok(StepResult::Classification {
                classification,
                explanation,
                ..
            }) => {
                let label = classification_label(&classification).to_owned();
                render_template(AssessmentResultTemplate {
                    active: "inventory".to_owned(),
                    system,
                    classification,
                    classification_label: label,
                    explanation,
                })
            }
            Err(e) => {
                tracing::error!(error = %e, "assessment step failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    #[derive(Deserialize)]
    struct SubmitAnswerForm {
        tree_id: String,
        node_id: String,
        answer: String,
        answers_json: String,
    }

    async fn submit_answer(
        State(state): State<AppState>,
        Path(id): Path<i64>,
        Form(form): Form<SubmitAnswerForm>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        let system = match compliance_db::get_ai_system(conn, id) {
            Ok(s) => s,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        };

        let trees = match &state.compliance_trees {
            Some(t) => t.clone(),
            None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };

        let tree = match trees.get(&form.tree_id) {
            Some(t) => t,
            None => return StatusCode::NOT_FOUND.into_response(),
        };

        // Deserialize current answers and rebuild state
        let mut answers: Vec<tablero_compliance::assessment::questionnaire::Answer> =
            serde_json::from_str(&form.answers_json).unwrap_or_default();

        // Resolve next node from current answer
        let next_id = match tablero_compliance::rules::classifier::resolve_answer(
            tree,
            &form.node_id,
            &form.answer,
        ) {
            Ok(next) => next,
            Err(e) => {
                tracing::error!(error = %e, "resolve answer failed");
                return StatusCode::BAD_REQUEST.into_response();
            }
        };

        answers.push(tablero_compliance::assessment::questionnaire::Answer {
            tree_id: form.tree_id.clone(),
            node_id: form.node_id.clone(),
            label: form.answer.clone(),
            next_node_id: next_id.clone(),
        });

        match tablero_compliance::rules::classifier::step(tree, &next_id) {
            Ok(StepResult::NextQuestion {
                node_id,
                text,
                help,
                options,
            }) => {
                let answers_json = serde_json::to_string(&answers).unwrap_or_default();
                render_template(AssessmentQuestionTemplate {
                    active: "inventory".to_owned(),
                    system,
                    tree_name: tree.name.clone(),
                    tree_id: form.tree_id,
                    node_id,
                    question_text: text,
                    help_text: help,
                    options,
                    answers_json,
                    progress_count: answers.len(),
                })
            }
            Ok(StepResult::Classification {
                classification,
                explanation,
                ..
            }) => {
                // Save the completed assessment
                let answers_json = serde_json::to_string(&answers).unwrap_or_default();
                if let Ok(assess_id) =
                    compliance_db::create_assessment(conn, id, &tree.version)
                {
                    let _ = compliance_db::update_assessment(
                        conn,
                        assess_id,
                        &answers_json,
                        Some(&classification),
                        Some(&explanation),
                        true,
                    );
                }

                // Update system classification
                let _ =
                    compliance_db::update_ai_system_classification(conn, id, &classification);

                let label = classification_label(&classification).to_owned();
                render_template(AssessmentResultTemplate {
                    active: "inventory".to_owned(),
                    system,
                    classification,
                    classification_label: label,
                    explanation,
                })
            }
            Err(e) => {
                tracing::error!(error = %e, "assessment step failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Checklists
    // ---------------------------------------------------------------------------

    /// A checklist section with pre-resolved response data for the template.
    struct TemplateSection {
        title: String,
        items: Vec<TemplateItem>,
    }

    /// A single checklist item with its current response pre-resolved.
    struct TemplateItem {
        id: String,
        text: String,
        input_type: String,
        required: bool,
        response: String,
        note: String,
        answered: bool,
    }

    #[derive(Template)]
    #[template(path = "compliance/checklists/show.html")]
    struct ChecklistShowTemplate {
        active: String,
        system: AiSystem,
        guide_id: String,
        checklist_name: String,
        checklist_description: String,
        sections: Vec<TemplateSection>,
        progress: checklist_responses::ChecklistProgress,
    }

    async fn show_checklist(
        State(state): State<AppState>,
        Path((id, guide_id)): Path<(i64, String)>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        let system = match compliance_db::get_ai_system(conn, id) {
            Ok(s) => s,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        };

        let checklists = match &state.compliance_checklists {
            Some(c) => c.clone(),
            None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };

        let definition = match checklists.get(&guide_id) {
            Some(d) => d.clone(),
            None => return StatusCode::NOT_FOUND.into_response(),
        };

        let rows = compliance_db::get_checklist_responses(conn, id, &guide_id).unwrap_or_default();
        let progress = checklist_responses::calculate_progress(&definition, &rows);

        let mut response_map = HashMap::new();
        let mut notes_map = HashMap::new();
        for row in &rows {
            response_map.insert(row.item_id.clone(), row.response.clone());
            if let Some(n) = &row.notes {
                notes_map.insert(row.item_id.clone(), n.clone());
            }
        }

        let sections = definition
            .sections
            .iter()
            .map(|s| TemplateSection {
                title: s.title.clone(),
                items: s
                    .items
                    .iter()
                    .map(|item| {
                        let response = response_map
                            .get(&item.id)
                            .cloned()
                            .unwrap_or_default();
                        let note = notes_map.get(&item.id).cloned().unwrap_or_default();
                        let answered = response_map.contains_key(&item.id);
                        TemplateItem {
                            id: item.id.clone(),
                            text: item.text.clone(),
                            input_type: item.input_type.clone(),
                            required: item.required,
                            response,
                            note,
                            answered,
                        }
                    })
                    .collect(),
            })
            .collect();

        render_template(ChecklistShowTemplate {
            active: "inventory".to_owned(),
            system,
            guide_id,
            checklist_name: definition.name.clone(),
            checklist_description: definition
                .description
                .clone()
                .unwrap_or_default(),
            sections,
            progress,
        })
    }

    #[derive(Deserialize)]
    struct SaveResponseForm {
        response: String,
        notes: Option<String>,
    }

    async fn save_response(
        State(state): State<AppState>,
        Path((id, guide_id, item_id)): Path<(i64, String, String)>,
        Form(form): Form<SaveResponseForm>,
    ) -> Response {
        let sqlite = state.sqlite.lock().await;
        let conn = sqlite.connection();

        match compliance_db::save_checklist_response(
            conn,
            id,
            &guide_id,
            &item_id,
            &form.response,
            form.notes.as_deref(),
        ) {
            Ok(()) => Redirect::to(&format!(
                "/compliance/inventory/{id}/checklist/{guide_id}"
            ))
            .into_response(),
            Err(e) => {
                tracing::error!(error = %e, "save checklist response failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    // ---------------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------------

    fn classification_label(classification: &str) -> &str {
        match classification {
            "prohibited" => "Prohibido",
            "high_risk" => "Alto riesgo",
            "limited_risk" => "Riesgo limitado",
            "minimal_risk" => "Riesgo mínimo",
            "not_prohibited" => "No prohibido",
            "not_high_risk" => "No alto riesgo",
            _ => classification,
        }
    }
}
