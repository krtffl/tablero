use axum::extract::State;
use axum::http::Request;
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};

use crate::state::AppState;

/// Session cookie name (must match `routes::auth::SESSION_COOKIE`).
const SESSION_COOKIE: &str = "tablero_session";

/// Middleware that checks for a valid session cookie on dashboard routes.
///
/// Redirects unauthenticated users to `/login`.
pub async fn require_auth(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    // Extract the session token from the Cookie header
    let token = request
        .headers()
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .map(str::trim)
        .find_map(|cookie| {
            let (name, value) = cookie.split_once('=')?;
            if name.trim() == SESSION_COOKIE {
                Some(value.trim().to_owned())
            } else {
                None
            }
        });

    let Some(token) = token else {
        return Redirect::to("/login").into_response();
    };

    // Validate the session token
    let sqlite = state.sqlite.lock().await;
    match tablero_core::auth::validate_session(&sqlite, &token) {
        Ok(_account) => {
            drop(sqlite);
            next.run(request).await
        }
        Err(_) => Redirect::to("/login").into_response(),
    }
}
