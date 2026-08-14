use axum::Form;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum_extra::extract::cookie::{Cookie, CookieJar};
use serde::Deserialize;

use tablero_core::auth;
use tablero_core::error::TableroError;

use crate::state::AppState;

/// Session cookie name.
const SESSION_COOKIE: &str = "tablero_session";

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct RegisterForm {
    pub email: String,
    pub password: String,
    /// Collected at registration and then discarded — never persisted.
    #[allow(dead_code)]
    pub name: String,
}

/// `POST /login`
///
/// Authenticates with email + password, sets an `HttpOnly` session cookie.
pub async fn login(
    State(state): State<AppState>,
    cookies: CookieJar,
    Form(form): Form<LoginForm>,
) -> impl IntoResponse {
    let sqlite = state.sqlite.lock().await;

    match auth::login(&sqlite, &form.email, &form.password) {
        Ok((_account, token)) => {
            let cookie = Cookie::build((SESSION_COOKIE, token))
                .path("/")
                .http_only(true)
                .secure(true)
                .same_site(axum_extra::extract::cookie::SameSite::Lax)
                .max_age(time::Duration::days(14));

            let jar = cookies.add(cookie);
            (jar, StatusCode::OK).into_response()
        }
        Err(TableroError::InvalidCredentials) => {
            tracing::debug!(email = %form.email, "login failed: invalid credentials");
            StatusCode::UNAUTHORIZED.into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "login error");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `POST /register`
///
/// Creates a new account with email + password.
pub async fn register(
    State(state): State<AppState>,
    Form(form): Form<RegisterForm>,
) -> impl IntoResponse {
    let sqlite = state.sqlite.lock().await;

    match auth::register(&sqlite, &form.email, &form.password) {
        Ok(_account) => StatusCode::CREATED,
        Err(e) => {
            tracing::debug!(error = %e, email = %form.email, "registration failed");
            // Don't reveal whether the email already exists
            StatusCode::BAD_REQUEST
        }
    }
}

/// `POST /logout`
///
/// Clears the session cookie and invalidates the session server-side.
pub async fn logout(State(state): State<AppState>, cookies: CookieJar) -> impl IntoResponse {
    if let Some(session_cookie) = cookies.get(SESSION_COOKIE) {
        let token = session_cookie.value().to_owned();
        let sqlite = state.sqlite.lock().await;
        if let Err(e) = auth::logout(&sqlite, &token) {
            tracing::error!(error = %e, "logout error");
        }
    }

    let removal = Cookie::build(SESSION_COOKIE)
        .path("/")
        .max_age(time::Duration::ZERO);

    let jar = cookies.remove(removal);
    (jar, StatusCode::OK).into_response()
}
