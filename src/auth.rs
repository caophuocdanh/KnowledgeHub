use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::header::COOKIE;
use axum::http::request::Parts;
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::server::AppState;

pub const SESSION_COOKIE_NAME: &str = "kh_session";

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("Lỗi mã hóa mật khẩu: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub async fn create_session(pool: &sqlx::SqlitePool, user_id: i64) -> Result<String, String> {
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(&now)
        .execute(pool)
        .await;

    let token = Uuid::new_v4().to_string();
    let expires_at = (Utc::now() + Duration::days(7)).to_rfc3339();
    sqlx::query("INSERT INTO sessions (id, user_id, expires_at) VALUES (?, ?, ?)")
        .bind(&token)
        .bind(user_id)
        .bind(&expires_at)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(token)
}

pub async fn delete_session(pool: &sqlx::SqlitePool, token: &str) {
    let _ = sqlx::query("DELETE FROM sessions WHERE id = ?")
        .bind(token)
        .execute(pool)
        .await;
}

pub fn extract_cookie(parts: &Parts, name: &str) -> Option<String> {
    let cookie_header = parts.headers.get(COOKIE)?.to_str().ok()?;
    for pair in cookie_header.split(';') {
        let mut kv = pair.trim().splitn(2, '=');
        if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct AdminUser {
    #[allow(dead_code)]
    pub user_id: i64,
    pub username: String,
    pub session_id: String,
}

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = extract_cookie(parts, SESSION_COOKIE_NAME).ok_or(StatusCode::UNAUTHORIZED)?;
        let pool = state.db.pool().await;
        let now = Utc::now().to_rfc3339();

        let row = sqlx::query(
            "SELECT s.user_id, u.username FROM sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.id = ? AND s.expires_at > ?",
        )
        .bind(&token)
        .bind(&now)
        .fetch_optional(&pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::UNAUTHORIZED)?;

        Ok(AdminUser {
            user_id: row.get("user_id"),
            username: row.get("username"),
            session_id: token,
        })
    }
}

impl OptionalFromRequestParts<AppState> for AdminUser {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Option<Self>, Self::Rejection> {
        match <Self as FromRequestParts<AppState>>::from_request_parts(parts, state).await {
            Ok(user) => Ok(Some(user)),
            Err(StatusCode::UNAUTHORIZED) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
