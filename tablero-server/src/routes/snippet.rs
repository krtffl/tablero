use axum::http::header;
use axum::response::IntoResponse;

/// Serve the tracking snippet with appropriate caching headers.
pub async fn serve_snippet() -> impl IntoResponse {
    let js = include_str!("../../../snippet/tablero.js");
    (
        [
            (header::CONTENT_TYPE, "application/javascript"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        js,
    )
}
