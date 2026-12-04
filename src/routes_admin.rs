use axum::extract::{Multipart, Path, Query, State};
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::ai::{
    self, AiArticleOutput, AiAssistRequest, AiGenerateImageRequest, AiGenerateRequest,
    AiModelsResponse, AiTestResponse,
};
use crate::auth::{
    create_session, delete_session, verify_password, AdminUser, SESSION_COOKIE_NAME,
};
use crate::env_store::{
    self, mask_keys, ImportMode, MaskedApiKey, DEFAULT_GEMINI_IMAGE_MODEL, DEFAULT_GEMINI_MODEL,
};
use crate::server::AppState;
use crate::utils::{sanitize_html, slugify};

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

    state
        .db
        .create_or_update_admin(&payload.username, &payload.password)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;

    let pool = state.db.pool().await;
    let user_id: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username = ?")
        .bind(payload.username.trim())
        .fetch_one(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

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

#[derive(Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
}

pub async fn api_login(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiMessage>)> {
    let pool = state.db.pool().await;
    let row = sqlx::query("SELECT id, password_hash FROM users WHERE username = ?")
        .bind(payload.username.trim())
        .fetch_optional(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| {
            err_resp(
                StatusCode::UNAUTHORIZED,
                "Sai tên đăng nhập hoặc mật khẩu.",
            )
        })?;

    let user_id: i64 = row.get("id");
    let hash: String = row.get("password_hash");

    if !verify_password(&payload.password, &hash) {
        return Err(err_resp(
            StatusCode::UNAUTHORIZED,
            "Sai tên đăng nhập hoặc mật khẩu.",
        ));
    }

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
    sqlx::query(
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

    sqlx::query("DELETE FROM categories WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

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
    let q_like = format!("%{}%", q);
    let cat_id = params.category_id.unwrap_or(0);

    let rows = sqlx::query(
        "SELECT p.id, p.category_id, c.name AS category_name, c.slug AS category_slug,
                p.title, p.slug, p.description, p.is_published, p.updated_at
         FROM posts p
         JOIN categories c ON c.id = p.category_id
         WHERE (? = 0 OR p.category_id = ?)
           AND (? = '' OR p.title LIKE ? OR p.description LIKE ?)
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

    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let id: i64 = r.get("id");
        let tags = get_post_tag_names(&pool, id).await;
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
    let mut final_slug = base_slug.clone();
    let mut suffix = 2;
    loop {
        let exists: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts WHERE category_id = ? AND slug = ?",
        )
        .bind(payload.category_id)
        .bind(&final_slug)
        .fetch_one(&pool)
        .await
        .unwrap_or(0);
        if exists == 0 {
            break;
        }
        final_slug = format!("{}-{}", base_slug, suffix);
        suffix += 1;
    }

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
    let slug = if raw_slug.trim().is_empty() {
        slugify(&title)
    } else {
        slugify(&raw_slug)
    };
    let description = payload.description.unwrap_or_default().trim().to_string();
    let content_html = sanitize_html(&payload.content_html);
    let is_published = if payload.is_published { 1i64 } else { 0i64 };

    let pool = state.db.pool().await;
    sqlx::query(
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
    sqlx::query("DELETE FROM posts WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(ApiMessage {
        message: "Đã xóa bài viết".to_string(),
    }))
}

// --- Settings ---

#[derive(Serialize)]
pub struct SettingsResponse {
    pub posts_per_page: i64,
    pub ai_model: String,
    pub ai_image_model: String,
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
    pub ai_image_model: Option<String>,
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
    let ai_image_model = state
        .db
        .get_setting("ai_image_model", DEFAULT_GEMINI_IMAGE_MODEL)
        .await;
    let ai_system_tone = state.db.get_setting("ai_system_tone", "").await;
    let keys = env_store::load_gemini_keys(&state.env_path).await;

    Json(SettingsResponse {
        posts_per_page,
        ai_model,
        ai_image_model,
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

    if let Some(img_model) = payload.ai_image_model {
        let trimmed = img_model.trim().trim_start_matches("models/");
        let final_model = if trimmed.is_empty() {
            DEFAULT_GEMINI_IMAGE_MODEL
        } else {
            trimmed
        };
        state
            .db
            .set_setting("ai_image_model", final_model)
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

pub async fn admin_ai_generate(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiGenerateRequest>,
) -> Result<Json<AiArticleOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let image_model = state
        .db
        .get_setting("ai_image_model", DEFAULT_GEMINI_IMAGE_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let output = ai::generate_article(
        &state.ai_api_base,
        &model,
        &image_model,
        &tone,
        &keys,
        &state.db.upload_dir,
        payload,
    )
    .await
    .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(output))
}

#[derive(Serialize)]
pub struct AiGenerateImageResponse {
    pub url: String,
    pub caption: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

pub async fn admin_ai_generate_image(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiGenerateImageRequest>,
) -> Result<Json<AiGenerateImageResponse>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let image_model = state
        .db
        .get_setting("ai_image_model", DEFAULT_GEMINI_IMAGE_MODEL)
        .await;

    let (info, warning) = ai::generate_and_save_image(
        &state.ai_api_base,
        &image_model,
        &model,
        &keys,
        &state.db.upload_dir,
        payload,
    )
    .await
    .map_err(|(status, msg)| err_resp(status, msg))?;

    Ok(Json(AiGenerateImageResponse {
        url: info.url,
        caption: info.caption,
        warning,
    }))
}

pub async fn admin_ai_assist(
    State(state): State<AppState>,
    _user: AdminUser,
    Json(payload): Json<AiAssistRequest>,
) -> Result<Json<AiArticleOutput>, (StatusCode, Json<ApiMessage>)> {
    let keys = env_store::load_gemini_keys(&state.env_path).await;
    let model = state
        .db
        .get_setting("ai_model", DEFAULT_GEMINI_MODEL)
        .await;
    let tone = state.db.get_setting("ai_system_tone", "").await;

    let output = ai::assist_article(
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

        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg") {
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
        std::fs::write(&dest, &data)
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
