use axum::http::{Method, header};
use tower_http::cors::{Any, CorsLayer};

/// CORS configuration for the tracking snippet.
///
/// Allows all origins to POST to /api/event with a JSON content type.
/// This is intentional: the tracking snippet runs on arbitrary domains.
pub fn cors_layer() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE])
}
