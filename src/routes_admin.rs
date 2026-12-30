use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::extract::{Multipart, Path, Query, State};
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::ai::{
    self, AiArticleOutput, AiMetaOutput, AiMetaRequest, AiModelsResponse, AiOutlineOutput,
    AiOutlineRequest, AiReviseRequest, AiReviseSelectionRequest, AiSelectionOutput, AiTestResponse,
    AiWriteRequest,
};
use crate::auth::{
    create_session, delete_session, verify_password, AdminUser, SESSION_COOKIE_NAME,
};
use crate::db::DbManager;
use crate::env_store::{self, mask_keys, ImportMode, MaskedApiKey, DEFAULT_GEMINI_MODEL};
use crate::server::AppState;
use crate::utils::{escape_like, sanitize_html, slugify};

#[derive(Serialize)]
pub struct ApiMessage {
    pub message: String,
}

fn err_resp(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ApiMessage>) {
    (
        status,
        Json(ApiMessage {
            message: msg.into(),
        }),
    )
}

fn session_cookie_header(token: &str, max_age: i64) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let val = format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        SESSION_COOKIE_NAME, token, max_age
    );
    if let Ok(hv) = val.parse() {
        headers.insert(SET_COOKIE, hv);
    }
    headers
}

#[derive(Deserialize)]
pub struct SetupPayload {
    pub username: String,
    pub password: String,
    pub confirm_password: String,
}

pub async fn api_setup(
    State(state): State<AppState>,
    Json(payload): Json<SetupPayload>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiMessage>)> {
    if state.db.has_admin() {
        return Err(err_resp(StatusCode::FORBIDDEN, "Admin đã được khởi tạo."));
    }
    if payload.password != payload.confirm_password {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Mật khẩu xác nhận không khớp.",
        ));
    }

    let user_id = state
        .db
        .setup_initial_admin(&payload.username, &payload.password)
        .await
        .map_err(|e| {
            let status = if e.contains("đã được khởi tạo") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            err_resp(status, e)
        })?;

    let pool = state.db.pool().await;
    let token = create_session(&pool, user_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok((
        session_cookie_header(&token, 604800),
        Json(ApiMessage {
            message: "Khởi tạo Admin thành công!".to_string(),
        }),
    ))
}

const LOGIN_MAX_FAILS: u32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(60);

fn login_failures() -> &'static Mutex<HashMap<String, (u32, Instant)>> {
    static MAP: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
}

pub async fn api_login(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiMessage>)> {
    let uname_key = payload.username.trim().to_ascii_lowercase();
    {
        let mut map = login_failures().lock().await;
        let now = Instant::now();
        map.retain(|_, (_, ts)| now.duration_since(*ts) < LOGIN_WINDOW);
        if let Some((count, ts)) = map.get(&uname_key) {
            if *count >= LOGIN_MAX_FAILS && now.duration_since(*ts) < LOGIN_WINDOW {
                return Err(err_resp(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Bạn đã thử đăng nhập sai quá nhiều lần. Vui lòng thử lại sau 1 phút.",
                ));
            }
        }
    }

    let pool = state.db.pool().await;
    let row = sqlx::query("SELECT id, password_hash FROM users WHERE username = ?")
        .bind(payload.username.trim())
        .fetch_optional(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let valid = match row {
        Some(ref r) => {
            let hash: String = r.get("password_hash");
            verify_password(&payload.password, &hash)
        }
        None => false,
    };

    if !valid {
        let mut map = login_failures().lock().await;
        let now = Instant::now();
        let entry = map.entry(uname_key).or_insert((0, now));
        if now.duration_since(entry.1) >= LOGIN_WINDOW {
            *entry = (1, now);
        } else {
            entry.0 += 1;
        }
        return Err(err_resp(
            StatusCode::UNAUTHORIZED,
            "Sai tên đăng nhập hoặc mật khẩu.",
        ));
    }

    {
        let mut map = login_failures().lock().await;
        map.remove(&uname_key);
    }

    let user_id: i64 = row.expect("row checked").get("id");
    let token = create_session(&pool, user_id)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok((
        session_cookie_header(&token, 604800),
        Json(ApiMessage {
            message: "Đăng nhập thành công".to_string(),
        }),
    ))
}

pub async fn api_logout(
    State(state): State<AppState>,
    user: AdminUser,
) -> impl IntoResponse {
    let pool = state.db.pool().await;
    delete_session(&pool, &user.session_id).await;
    (
        session_cookie_header("", 0),
        Json(ApiMessage {
            message: "Đã đăng xuất".to_string(),
        }),
    )
}

pub async fn api_admin_me(user: AdminUser) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "username": user.username }))
}

// --- Categories CRUD ---

#[derive(Serialize)]
pub struct AdminCategory {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub sort_order: i64,
    pub post_count: i64,
}

#[derive(Deserialize)]
pub struct CategoryPayload {
    pub name: String,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub sort_order: Option<i64>,
}

pub async fn admin_list_categories(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Result<Json<Vec<AdminCategory>>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let rows = sqlx::query(
        "SELECT c.id, c.name, c.slug, c.description, c.sort_order, COUNT(p.id) AS post_count
         FROM categories c
         LEFT JOIN posts p ON p.category_id = c.id
         GROUP BY c.id
         ORDER BY c.sort_order ASC, c.name ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        rows.into_iter()
            .map(|r| AdminCategory {
                id: r.get("id"),
                name: r.get("name"),
                slug: r.get("slug"),
                description: r.get("description"),
                sort_order: r.get("sort_order"),
                post_count: r.get("post_count"),
            })
            .collect(),
    ))
}

const RESERVED_SLUGS: &[&str] = &["admin", "setup", "api", "static", "uploads", "tag"];

fn is_reserved_slug(slug: &str) -> bool {
    RESERVED_SLUGS.contains(&slug)
}

pub async fn admin_create_category(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<CategoryPayload>,
) -> Result<Json<AdminCategory>, (StatusCode, Json<ApiMessage>)> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Tên danh mục không được để trống.",
        ));
    }
    let raw_slug = payload.slug.unwrap_or_default();
    let slug = if raw_slug.trim().is_empty() {
        slugify(&name)
    } else {
        slugify(&raw_slug)
    };
    if is_reserved_slug(&slug) {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            format!("Slug '{}' là đường dẫn hệ thống, vui lòng chọn tên khác.", slug),
        ));
    }
    let description = payload.description.unwrap_or_default().trim().to_string();
    let sort_order = payload.sort_order.unwrap_or(0);

    let pool = state.db.pool().await;
    let res = sqlx::query(
        "INSERT INTO categories (name, slug, description, sort_order) VALUES (?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&slug)
    .bind(&description)
    .bind(sort_order)
    .execute(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Slug đã tồn tại hoặc lỗi: {e}")))?;

    Ok(Json(AdminCategory {
        id: res.last_insert_rowid(),
        name,
        slug,
        description,
        sort_order,
        post_count: 0,
    }))
}

pub async fn admin_update_category(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<i64>,
    Json(payload): Json<CategoryPayload>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Tên danh mục không được để trống.",
        ));
    }
    let raw_slug = payload.slug.unwrap_or_default();
    let slug = if raw_slug.trim().is_empty() {
        slugify(&name)
    } else {
        slugify(&raw_slug)
    };
    if is_reserved_slug(&slug) {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            format!("Slug '{}' là đường dẫn hệ thống, vui lòng chọn tên khác.", slug),
        ));
    }
    let description = payload.description.unwrap_or_default().trim().to_string();
    let sort_order = payload.sort_order.unwrap_or(0);

    let pool = state.db.pool().await;
    let res = sqlx::query(
        "UPDATE categories SET name = ?, slug = ?, description = ?, sort_order = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(&slug)
    .bind(&description)
    .bind(sort_order)
    .bind(id)
    .execute(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Không thể cập nhật: {e}")))?;

    if res.rows_affected() == 0 {
        return Err(err_resp(StatusCode::NOT_FOUND, "Không tìm thấy danh mục."));
    }

    Ok(Json(ApiMessage {
        message: "Đã cập nhật danh mục".to_string(),
    }))
}

pub async fn admin_delete_category(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<i64>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE category_id = ?")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap_or(0);

    if count > 0 {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Không thể xóa danh mục đang có bài viết. Hãy chuyển hoặc xóa bài viết trước.",
        ));
    }

    let res = sqlx::query("DELETE FROM categories WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if res.rows_affected() == 0 {
        return Err(err_resp(StatusCode::NOT_FOUND, "Không tìm thấy danh mục."));
    }

    Ok(Json(ApiMessage {
        message: "Đã xóa danh mục".to_string(),
    }))
}

// --- Posts CRUD ---

#[derive(Serialize)]
pub struct AdminPostItem {
    pub id: i64,
    pub category_id: i64,
    pub category_name: String,
    pub category_slug: String,
    pub title: String,
    pub slug: String,
    pub description: String,
    pub is_published: bool,
    pub tags: Vec<String>,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct AdminPostDetail {
    pub id: i64,
    pub category_id: i64,
    pub title: String,
    pub slug: String,
    pub description: String,
    pub content_html: String,
    pub is_published: bool,
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
pub struct AdminPostsQuery {
    pub q: Option<String>,
    pub category_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct PostPayload {
    pub category_id: i64,
    pub title: String,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub content_html: String,
    pub is_published: bool,
    pub tags: Option<Vec<String>>,
}

async fn get_post_tag_names(pool: &sqlx::SqlitePool, post_id: i64) -> Vec<String> {
    sqlx::query(
        "SELECT t.name FROM tags t
         JOIN post_tags pt ON pt.tag_id = t.id
         WHERE pt.post_id = ?
         ORDER BY t.name ASC",
    )
    .bind(post_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|r| r.get("name"))
    .collect()
}

async fn sync_post_tags(
    pool: &sqlx::SqlitePool,
    post_id: i64,
    tags: &[String],
) -> Result<(), String> {
    sqlx::query("DELETE FROM post_tags WHERE post_id = ?")
        .bind(post_id)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;

    for raw in tags {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        let tag_slug = slugify(name);
        sqlx::query("INSERT OR IGNORE INTO tags (name, slug) VALUES (?, ?)")
            .bind(name)
            .bind(&tag_slug)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;

        if let Ok(Some(tag_id)) = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM tags WHERE slug = ? OR name = ? LIMIT 1",
        )
        .bind(&tag_slug)
        .bind(name)
        .fetch_optional(pool)
        .await
        {
            let _ = sqlx::query("INSERT OR IGNORE INTO post_tags (post_id, tag_id) VALUES (?, ?)")
                .bind(post_id)
                .bind(tag_id)
                .execute(pool)
                .await;
        }
    }
    Ok(())
}

pub async fn admin_list_posts(
    State(state): State<AppState>,
    _user: AdminUser,
    Query(params): Query<AdminPostsQuery>,
) -> Result<Json<Vec<AdminPostItem>>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let q = params.q.unwrap_or_default().trim().to_string();
    let q_like = format!("%{}%", escape_like(&q));
    let cat_id = params.category_id.unwrap_or(0);

    let rows = sqlx::query(
        "SELECT p.id, p.category_id, c.name AS category_name, c.slug AS category_slug,
                p.title, p.slug, p.description, p.is_published, p.updated_at
         FROM posts p
         JOIN categories c ON c.id = p.category_id
         WHERE (? = 0 OR p.category_id = ?)
           AND (? = '' OR p.title LIKE ? ESCAPE '\\' OR p.description LIKE ? ESCAPE '\\')
         ORDER BY p.updated_at DESC, p.id DESC",
    )
    .bind(cat_id)
    .bind(cat_id)
    .bind(&q)
    .bind(&q_like)
    .bind(&q_like)
    .fetch_all(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let post_ids: Vec<i64> = rows.iter().map(|r| r.get("id")).collect();
    let mut tags_map = DbManager::load_tags_map_for_posts(&pool, &post_ids).await;

    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let id: i64 = r.get("id");
        let tags = tags_map
            .remove(&id)
            .unwrap_or_default()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        list.push(AdminPostItem {
            id,
            category_id: r.get("category_id"),
            category_name: r.get("category_name"),
            category_slug: r.get("category_slug"),
            title: r.get("title"),
            slug: r.get("slug"),
            description: r.get("description"),
            is_published: r.get::<i64, _>("is_published") != 0,
            tags,
            updated_at: r.get("updated_at"),
        });
    }

    Ok(Json(list))
}

pub async fn admin_get_post(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<i64>,
) -> Result<Json<AdminPostDetail>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let row = sqlx::query(
        "SELECT id, category_id, title, slug, description, content_html, is_published
         FROM posts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Không tìm thấy bài viết."))?;

    let tags = get_post_tag_names(&pool, id).await;
    Ok(Json(AdminPostDetail {
        id: row.get("id"),
        category_id: row.get("category_id"),
        title: row.get("title"),
        slug: row.get("slug"),
        description: row.get("description"),
        content_html: row.get("content_html"),
        is_published: row.get::<i64, _>("is_published") != 0,
        tags,
    }))
}

async fn resolve_unique_post_slug(
    pool: &sqlx::SqlitePool,
    category_id: i64,
    base_slug: &str,
    exclude_post_id: Option<i64>,
) -> String {
    let mut final_slug = base_slug.to_string();
    let mut suffix = 2;
    let excl = exclude_post_id.unwrap_or(-1);
    loop {
        let exists: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts WHERE category_id = ? AND slug = ? AND id != ?",
        )
        .bind(category_id)
        .bind(&final_slug)
        .bind(excl)
        .fetch_one(pool)
        .await
        .unwrap_or(0);
        if exists == 0 {
            return final_slug;
        }
        final_slug = format!("{}-{}", base_slug, suffix);
        suffix += 1;
    }
}

pub async fn admin_create_post(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<PostPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ApiMessage>)> {
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Tiêu đề bài viết không được để trống.",
        ));
    }
    let raw_slug = payload.slug.unwrap_or_default();
    let base_slug = if raw_slug.trim().is_empty() {
        slugify(&title)
    } else {
        slugify(&raw_slug)
    };
    let description = payload.description.unwrap_or_default().trim().to_string();
    let content_html = sanitize_html(&payload.content_html);
    let is_published = if payload.is_published { 1i64 } else { 0i64 };

    let pool = state.db.pool().await;
    let final_slug = resolve_unique_post_slug(&pool, payload.category_id, &base_slug, None).await;

    let res = sqlx::query(
        "INSERT INTO posts (category_id, title, slug, description, content_html, is_published)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(payload.category_id)
    .bind(&title)
    .bind(&final_slug)
    .bind(&description)
    .bind(&content_html)
    .bind(is_published)
    .execute(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Không thể tạo bài viết: {e}")))?;

    let post_id = res.last_insert_rowid();
    if let Some(tags) = payload.tags {
        sync_post_tags(&pool, post_id, &tags)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    Ok(Json(serde_json::json!({ "id": post_id, "slug": final_slug })))
}

pub async fn admin_update_post(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<i64>,
    Json(payload): Json<PostPayload>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Tiêu đề bài viết không được để trống.",
        ));
    }
    let raw_slug = payload.slug.unwrap_or_default();
    let base_slug = if raw_slug.trim().is_empty() {
        slugify(&title)
    } else {
        slugify(&raw_slug)
    };
    let description = payload.description.unwrap_or_default().trim().to_string();
    let content_html = sanitize_html(&payload.content_html);
    let is_published = if payload.is_published { 1i64 } else { 0i64 };

    let pool = state.db.pool().await;
    let slug = resolve_unique_post_slug(&pool, payload.category_id, &base_slug, Some(id)).await;
    let res = sqlx::query(
        "UPDATE posts
         SET category_id = ?, title = ?, slug = ?, description = ?, content_html = ?,
             is_published = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(payload.category_id)
    .bind(&title)
    .bind(&slug)
    .bind(&description)
    .bind(&content_html)
    .bind(is_published)
    .bind(id)
    .execute(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Lỗi cập nhật bài viết: {e}")))?;

    if res.rows_affected() == 0 {
        return Err(err_resp(StatusCode::NOT_FOUND, "Không tìm thấy bài viết."));
    }

    if let Some(tags) = payload.tags {
        sync_post_tags(&pool, id, &tags)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    Ok(Json(ApiMessage {
        message: "Đã lưu bài viết".to_string(),
    }))
}

pub async fn admin_delete_post(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<i64>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let res = sqlx::query("DELETE FROM posts WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if res.rows_affected() == 0 {
        return Err(err_resp(StatusCode::NOT_FOUND, "Không tìm thấy bài viết."));
    }

    Ok(Json(ApiMessage {
        message: "Đã xóa bài viết".to_string(),
    }))
}

// --- Settings ---

#[derive(Serialize)]
pub struct SettingsResponse {
    pub posts_per_page: i64,
    pub ai_model: String,
    pub ai_system_tone: String,
    pub gemini_key_count: usize,
    pub gemini_keys_masked: Vec<MaskedApiKey>,
}

#[derive(Deserialize)]
pub struct SettingsPayload {
    pub posts_per_page: i64,
    #[serde(default)]
    pub ai_model: Option<String>,
    #[serde(default)]
    pub ai_system_tone: Option<String>,
}

pub async fn admin_get_settings(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Json<SettingsResponse> {
    let val = state.db.get_setting("posts_per_page", "15").await;
    let posts_per_page = val.parse::<i64>().unwrap_or(15).clamp(10, 20);
    let ai_model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let ai_system_tone = state.db.get_setting("ai_system_tone", "").await;
    let keys = env_store::load_gemini_keys(&state.env_path).await;

    Json(SettingsResponse {
        posts_per_page,
        ai_model,
        ai_system_tone,
        gemini_key_count: keys.len(),
        gemini_keys_masked: mask_keys(&keys),
    })
}

pub async fn admin_update_settings(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<SettingsPayload>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    if !(10..=20).contains(&payload.posts_per_page) {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Số bài viết mỗi trang phải nằm trong khoảng 10 đến 20.",
        ));
    }
    state
        .db
        .set_setting("posts_per_page", &payload.posts_per_page.to_string())
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(model) = payload.ai_model {
        let trimmed = model.trim().trim_start_matches("models/");
        let final_model = if trimmed.is_empty() {
            DEFAULT_GEMINI_MODEL
        } else {
            trimmed
        };
        state
            .db
            .set_setting("ai_model", final_model)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    if let Some(tone) = payload.ai_system_tone {
        state
            .db
            .set_setting("ai_system_tone", tone.trim())
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    Ok(Json(ApiMessage {
        message: "Đã lưu cài đặt".to_string(),
    }))
}

// --- AI (.env Keys & Gemini Backend) ---

#[derive(Serialize)]
pub struct AiKeysListResponse {
    pub key_count: usize,
    pub keys: Vec<MaskedApiKey>,
}

#[derive(Deserialize)]
pub struct AiKeysImportPayload {
    pub raw_text: String,
    #[serde(default = "default_import_mode")]
    pub mode: ImportMode,
}

fn default_import_mode() -> ImportMode {
    ImportMode::Append
}

#[derive(Serialize)]
pub struct AiKeysImportResponse {
    pub message: String,
    pub imported_count: usize,
    pub key_count: usize,
    pub keys: Vec<MaskedApiKey>,
}

pub async fn admin_ai_list_keys(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Json<AiKeysListResponse> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    Json(AiKeysListResponse {
        key_count: keys.len(),
        keys: mask_keys(&keys),
    })
}

pub async fn admin_ai_import_keys(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiKeysImportPayload>,
) -> Result<Json<AiKeysImportResponse>, (StatusCode, Json<ApiMessage>)> {
    let (all_keys, imported_count) =
        env_store::import_gemini_keys(&state.env_path, &payload.raw_text, payload.mode)
            .await
            .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;

    Ok(Json(AiKeysImportResponse {
        message: format!(
            "Đã import {} API key vào .env (tổng {} key khả dụng).",
            imported_count,
            all_keys.len()
        ),
        imported_count,
        key_count: all_keys.len(),
        keys: mask_keys(&all_keys),
    }))
}

pub async fn admin_ai_delete_key(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(index): Path<usize>,
) -> Result<Json<AiKeysListResponse>, (StatusCode, Json<ApiMessage>)> {
    let remaining = env_store::delete_gemini_key(&state.env_path, Some(index))
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(AiKeysListResponse {
        key_count: remaining.len(),
        keys: mask_keys(&remaining),
    }))
}

pub async fn admin_ai_clear_keys(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Result<Json<AiKeysListResponse>, (StatusCode, Json<ApiMessage>)> {
    let remaining = env_store::delete_gemini_key(&state.env_path, None)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(AiKeysListResponse {
        key_count: remaining.len(),
        keys: mask_keys(&remaining),
    }))
}

pub async fn admin_ai_models(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Json<AiModelsResponse> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    Json(ai::list_models(&state.ai_api_base, &keys).await)
}

pub async fn admin_ai_test(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Result<Json<AiTestResponse>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let res = ai::test_keys(&state.ai_api_base, &model, &keys)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;
    Ok(Json(res))
}

pub async fn admin_ai_outline(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiOutlineRequest>,
) -> Result<Json<AiOutlineOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let output = ai::generate_outline(&state.ai_api_base, &model, &tone, &keys, payload)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(output))
}

async fn fill_related_titles_for_write(db: &DbManager, req: &mut AiWriteRequest) {
    if req.related_titles.is_empty() && !req.category_name.trim().is_empty() {
        let pool = db.pool().await;
        if let Ok(rows) = sqlx::query(
            "SELECT p.title FROM posts p
             JOIN categories c ON c.id = p.category_id
             WHERE c.name = ?
             ORDER BY p.updated_at DESC
             LIMIT 6",
        )
        .bind(req.category_name.trim())
        .fetch_all(&pool)
        .await
        {
            req.related_titles = rows.into_iter().map(|r| r.get("title")).collect();
        }
    }
}

pub async fn admin_ai_write(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(mut payload): Json<AiWriteRequest>,
) -> Result<Json<AiArticleOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    fill_related_titles_for_write(&state.db, &mut payload).await;

    let output = ai::write_article(
        &state.ai_api_base,
        &model,
        &tone,
        &keys,
        &state.db.upload_dir,
        payload,
    )
    .await
    .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(output))
}

pub async fn admin_ai_revise(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiReviseRequest>,
) -> Result<Json<AiArticleOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let output = ai::revise_article(&state.ai_api_base, &model, &tone, &keys, payload)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(output))
}

pub async fn admin_ai_revise_selection(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiReviseSelectionRequest>,
) -> Result<Json<AiSelectionOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let output = ai::revise_selection(&state.ai_api_base, &model, &tone, &keys, payload)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(output))
}

pub async fn admin_ai_meta(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiMetaRequest>,
) -> Result<Json<AiMetaOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let output = ai::generate_meta(&state.ai_api_base, &model, &tone, &keys, payload)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(output))
}

// --- Background AI Jobs ---

#[derive(Deserialize)]
pub struct CreateAiJobPayload {
    pub job_type: String,
    #[serde(default)]
    pub target_post_id: Option<i64>,
    #[serde(default)]
    pub label: String,
    pub payload: serde_json::Value,
}

#[derive(Serialize)]
pub struct AiJobSummary {
    pub id: String,
    pub job_type: String,
    pub target_post_id: Option<i64>,
    pub label: String,
    pub status: String,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct AiJobDetail {
    pub id: String,
    pub job_type: String,
    pub target_post_id: Option<i64>,
    pub label: String,
    pub status: String,
    pub result: Option<serde_json::Value>,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

pub async fn admin_ai_create_job(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(req): Json<CreateAiJobPayload>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, Json<ApiMessage>)> {
    let job_type = req.job_type.trim().to_string();
    if !matches!(job_type.as_str(), "write" | "revise" | "outline") {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Loại tác vụ AI không hợp lệ (chỉ hỗ trợ write, revise, outline).",
        ));
    }

    let keys = env_store::load_gemini_keys(&state.env_path).await;
    if keys.is_empty() {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Chưa có Gemini API Key nào trong tệp .env. Hãy vào tab Cài đặt để import API Key.",
        ));
    }

    let label_clean: String = req.label.trim().chars().take(120).collect();
    let job_id = Uuid::new_v4().to_string();
    let pool = state.db.pool().await;

    sqlx::query(
        "INSERT INTO ai_jobs (id, job_type, target_post_id, label, status)
         VALUES (?, ?, ?, ?, 'running')",
    )
    .bind(&job_id)
    .bind(&job_type)
    .bind(req.target_post_id)
    .bind(if label_clean.is_empty() {
        "Tác vụ AI".to_string()
    } else {
        label_clean
    })
    .execute(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Keep history bounded to latest 20 jobs
    let _ = sqlx::query(
        "DELETE FROM ai_jobs WHERE id NOT IN (
            SELECT id FROM ai_jobs ORDER BY created_at DESC, rowid DESC LIMIT 20
        )",
    )
    .execute(&pool)
    .await;

    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let state_bg = state.clone();
    let job_id_bg = job_id.clone();
    let job_type_bg = job_type.clone();
    let payload_bg = req.payload;

    let join_handle = tokio::spawn(async move {
        let outcome: Result<serde_json::Value, String> = match job_type_bg.as_str() {
            "write" => match serde_json::from_value::<AiWriteRequest>(payload_bg) {
                Ok(mut wreq) => {
                    fill_related_titles_for_write(&state_bg.db, &mut wreq).await;
                    ai::write_article(
                        &state_bg.ai_api_base,
                        &model,
                        &tone,
                        &keys,
                        &state_bg.db.upload_dir,
                        wreq,
                    )
                    .await
                    .map(|out| serde_json::to_value(out).unwrap_or(serde_json::Value::Null))
                    .map_err(|(_, msg)| msg)
                }
                Err(e) => Err(format!("Dữ liệu yêu cầu không hợp lệ: {e}")),
            },
            "revise" => match serde_json::from_value::<AiReviseRequest>(payload_bg) {
                Ok(rreq) => ai::revise_article(&state_bg.ai_api_base, &model, &tone, &keys, rreq)
                    .await
                    .map(|out| serde_json::to_value(out).unwrap_or(serde_json::Value::Null))
                    .map_err(|(_, msg)| msg),
                Err(e) => Err(format!("Dữ liệu yêu cầu không hợp lệ: {e}")),
            },
            "outline" => match serde_json::from_value::<AiOutlineRequest>(payload_bg) {
                Ok(oreq) => ai::generate_outline(&state_bg.ai_api_base, &model, &tone, &keys, oreq)
                    .await
                    .map(|out| serde_json::to_value(out).unwrap_or(serde_json::Value::Null))
                    .map_err(|(_, msg)| msg),
                Err(e) => Err(format!("Dữ liệu yêu cầu không hợp lệ: {e}")),
            },
            _ => Err("Loại tác vụ không hợp lệ.".to_string()),
        };

        state_bg.ai_job_handles.lock().await.remove(&job_id_bg);

        let pool = state_bg.db.pool().await;
        match outcome {
            Ok(val) => {
                let json_str = serde_json::to_string(&val).unwrap_or_default();
                let _ = sqlx::query(
                    "UPDATE ai_jobs
                     SET status = 'completed', result_json = ?, updated_at = datetime('now')
                     WHERE id = ? AND status = 'running'",
                )
                .bind(&json_str)
                .bind(&job_id_bg)
                .execute(&pool)
                .await;
            }
            Err(err_msg) => {
                let _ = sqlx::query(
                    "UPDATE ai_jobs
                     SET status = 'failed', error_message = ?, updated_at = datetime('now')
                     WHERE id = ? AND status = 'running'",
                )
                .bind(&err_msg)
                .bind(&job_id_bg)
                .execute(&pool)
                .await;
            }
        }
    });

    state
        .ai_job_handles
        .lock()
        .await
        .insert(job_id.clone(), join_handle.abort_handle());

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "job_id": job_id,
            "status": "running"
        })),
    ))
}

pub async fn admin_ai_list_jobs(
    State(state): State<AppState>,
    _user: AdminUser,
) -> Result<Json<Vec<AiJobSummary>>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let rows = sqlx::query(
        "SELECT id, job_type, target_post_id, label, status, error_message, created_at, updated_at
         FROM ai_jobs
         ORDER BY created_at DESC, rowid DESC
         LIMIT 20",
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        rows.into_iter()
            .map(|r| AiJobSummary {
                id: r.get("id"),
                job_type: r.get("job_type"),
                target_post_id: r.get("target_post_id"),
                label: r.get("label"),
                status: r.get("status"),
                error_message: r.get("error_message"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect(),
    ))
}

pub async fn admin_ai_get_job(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<AiJobDetail>, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let row = sqlx::query(
        "SELECT id, job_type, target_post_id, label, status, result_json, error_message, created_at, updated_at
         FROM ai_jobs WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Không tìm thấy tác vụ AI."))?;

    let result_str: Option<String> = row.get("result_json");
    let result = result_str.and_then(|s| serde_json::from_str(&s).ok());

    Ok(Json(AiJobDetail {
        id: row.get("id"),
        job_type: row.get("job_type"),
        target_post_id: row.get("target_post_id"),
        label: row.get("label"),
        status: row.get("status"),
        result,
        error_message: row.get("error_message"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }))
}

pub async fn admin_ai_cancel_job(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    if let Some(handle) = state.ai_job_handles.lock().await.remove(&id) {
        handle.abort();
    }
    let pool = state.db.pool().await;
    let res = sqlx::query(
        "UPDATE ai_jobs
         SET status = 'cancelled', updated_at = datetime('now')
         WHERE id = ? AND status = 'running'",
    )
    .bind(&id)
    .execute(&pool)
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if res.rows_affected() == 0 {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Tác vụ không tồn tại hoặc đã kết thúc.",
        ));
    }

    Ok(Json(ApiMessage {
        message: "Đã hủy tác vụ AI.".to_string(),
    }))
}

pub async fn admin_ai_delete_job(
    State(state): State<AppState>,
    _user: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    if let Some(handle) = state.ai_job_handles.lock().await.remove(&id) {
        handle.abort();
    }
    let pool = state.db.pool().await;
    let res = sqlx::query("DELETE FROM ai_jobs WHERE id = ?")
        .bind(&id)
        .execute(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if res.rows_affected() == 0 {
        return Err(err_resp(StatusCode::NOT_FOUND, "Không tìm thấy tác vụ AI."));
    }

    Ok(Json(ApiMessage {
        message: "Đã xóa tác vụ AI.".to_string(),
    }))
}

// --- Image Upload ---

pub async fn admin_upload_image(
    State(state): State<AppState>,
    _user: AdminUser,
    mut multipart: Multipart,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ApiMessage>)> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Lỗi upload: {e}")))?
    {
        let filename = field.file_name().unwrap_or("image.png").to_string();
        let ext = std::path::Path::new(&filename)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();

        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") {
            return Err(err_resp(
                StatusCode::BAD_REQUEST,
                "Chỉ hỗ trợ file ảnh (png, jpg, jpeg, gif, webp).",
            ));
        }

        let data = field
            .bytes()
            .await
            .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("Lỗi đọc dữ liệu: {e}")))?;

        if data.len() > 10 * 1024 * 1024 {
            return Err(err_resp(
                StatusCode::BAD_REQUEST,
                "Dung lượng ảnh tối đa 10MB.",
            ));
        }

        let new_name = format!("{}.{}", Uuid::new_v4(), ext);
        let dest = state.db.upload_dir.join(&new_name);
        tokio::fs::write(&dest, &data)
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Lỗi lưu ảnh: {e}")))?;

        return Ok(Json(serde_json::json!({
            "url": format!("/uploads/{}", new_name)
        })));
    }

    Err(err_resp(
        StatusCode::BAD_REQUEST,
        "Không có file nào được gửi lên.",
    ))
}
