use axum::Json;
use axum::response::IntoResponse;

pub async fn healthz() -> impl IntoResponse {
    Json(serde_json::json!({"status": "ok"}))
}
