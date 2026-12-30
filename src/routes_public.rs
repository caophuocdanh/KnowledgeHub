use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::auth::AdminUser;
use crate::db::DbManager;
use crate::server::AppState;
use crate::utils::escape_like;

#[derive(Serialize)]
pub struct CategoryPublic {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub post_count: i64,
}

#[derive(Serialize)]
pub struct TagPublic {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub post_count: i64,
}

#[derive(Serialize)]
pub struct TagRef {
    pub name: String,
    pub slug: String,
}

#[derive(Serialize)]
pub struct PostSummary {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub description: String,
    pub category_name: String,
    pub category_slug: String,
    pub tags: Vec<TagRef>,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct PostListResponse {
    pub items: Vec<PostSummary>,
    pub page: i64,
    pub per_page: i64,
    pub total: i64,
    pub total_pages: i64,
}

#[derive(Serialize)]
pub struct PostDetail {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub description: String,
    pub content_html: String,
    pub category_name: String,
    pub category_slug: String,
    pub tags: Vec<TagRef>,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct PostsQuery {
    pub category: Option<String>,
    pub tag: Option<String>,
    pub q: Option<String>,
    pub page: Option<i64>,
}

async fn serve_html_file(state: &AppState, filename: &str) -> Response {
    let path = state.static_dir.join(filename);
    match tokio::fs::read_to_string(&path).await {
        Ok(content) => Html(content).into_response(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            format!("Không tìm thấy giao diện: {}", path.display()),
        )
            .into_response(),
    }
}

pub async fn page_index(State(state): State<AppState>) -> Response {
    if !state.db.has_admin() {
        return Redirect::temporary("/setup").into_response();
    }
    serve_html_file(&state, "index.html").await
}

pub async fn page_setup(State(state): State<AppState>) -> Response {
    if state.db.has_admin() {
        return Redirect::temporary("/").into_response();
    }
    serve_html_file(&state, "setup.html").await
}

pub async fn page_login(State(state): State<AppState>) -> Response {
    if !state.db.has_admin() {
        return Redirect::temporary("/setup").into_response();
    }
    serve_html_file(&state, "login.html").await
}

pub async fn page_admin(
    State(state): State<AppState>,
    user: Option<AdminUser>,
) -> Response {
    if !state.db.has_admin() {
        return Redirect::temporary("/setup").into_response();
    }
    if user.is_none() {
        return Redirect::temporary("/admin/login").into_response();
    }
    serve_html_file(&state, "admin.html").await
}

pub async fn api_categories(
    State(state): State<AppState>,
) -> Result<Json<Vec<CategoryPublic>>, StatusCode> {
    let pool = state.db.pool().await;
    let rows = sqlx::query(
        "SELECT c.id, c.name, c.slug, c.description,
                COUNT(p.id) AS post_count
         FROM categories c
         LEFT JOIN posts p ON p.category_id = c.id AND p.is_published = 1
         GROUP BY c.id
         ORDER BY c.sort_order ASC, c.name ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let list = rows
        .into_iter()
        .map(|r| CategoryPublic {
            id: r.get("id"),
            name: r.get("name"),
            slug: r.get("slug"),
            description: r.get("description"),
            post_count: r.get("post_count"),
        })
        .collect();

    Ok(Json(list))
}

pub async fn api_tags(
    State(state): State<AppState>,
) -> Result<Json<Vec<TagPublic>>, StatusCode> {
    let pool = state.db.pool().await;
    let rows = sqlx::query(
        "SELECT t.id, t.name, t.slug, COUNT(p.id) AS post_count
         FROM tags t
         JOIN post_tags pt ON pt.tag_id = t.id
         JOIN posts p ON p.id = pt.post_id AND p.is_published = 1
         GROUP BY t.id
         HAVING post_count > 0
         ORDER BY post_count DESC, t.name ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let list = rows
        .into_iter()
        .map(|r| TagPublic {
            id: r.get("id"),
            name: r.get("name"),
            slug: r.get("slug"),
            post_count: r.get("post_count"),
        })
        .collect();

    Ok(Json(list))
}

async fn load_tags_for_post(pool: &sqlx::SqlitePool, post_id: i64) -> Vec<TagRef> {
    sqlx::query(
        "SELECT t.name, t.slug FROM tags t
         JOIN post_tags pt ON pt.tag_id = t.id
         WHERE pt.post_id = ?
         ORDER BY t.name ASC",
    )
    .bind(post_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|r| TagRef {
        name: r.get("name"),
        slug: r.get("slug"),
    })
    .collect()
}

pub async fn api_posts(
    State(state): State<AppState>,
    Query(params): Query<PostsQuery>,
) -> Result<Json<PostListResponse>, StatusCode> {
    let pool = state.db.pool().await;
    let per_page_str = state.db.get_setting("posts_per_page", "15").await;
    let per_page: i64 = per_page_str.parse::<i64>().unwrap_or(15).clamp(10, 20);
    let page = params.page.unwrap_or(1).max(1);
    let offset = (page - 1) * per_page;

    let cat_filter = params.category.unwrap_or_default().trim().to_string();
    let tag_filter = params.tag.unwrap_or_default().trim().to_string();
    let q_filter = params.q.unwrap_or_default().trim().to_string();
    let q_like = format!("%{}%", escape_like(&q_filter));

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT p.id)
         FROM posts p
         JOIN categories c ON c.id = p.category_id
         LEFT JOIN post_tags pt ON pt.post_id = p.id
         LEFT JOIN tags t ON t.id = pt.tag_id
         WHERE p.is_published = 1
           AND (? = '' OR c.slug = ?)
           AND (? = '' OR t.slug = ?)
           AND (? = '' OR p.title LIKE ? ESCAPE '\\' OR p.description LIKE ? ESCAPE '\\' OR p.content_html LIKE ? ESCAPE '\\')",
    )
    .bind(&cat_filter)
    .bind(&cat_filter)
    .bind(&tag_filter)
    .bind(&tag_filter)
    .bind(&q_filter)
    .bind(&q_like)
    .bind(&q_like)
    .bind(&q_like)
    .fetch_one(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let rows = sqlx::query(
        "SELECT DISTINCT p.id, p.title, p.slug, p.description, p.updated_at,
                c.name AS category_name, c.slug AS category_slug
         FROM posts p
         JOIN categories c ON c.id = p.category_id
         LEFT JOIN post_tags pt ON pt.post_id = p.id
         LEFT JOIN tags t ON t.id = pt.tag_id
         WHERE p.is_published = 1
           AND (? = '' OR c.slug = ?)
           AND (? = '' OR t.slug = ?)
           AND (? = '' OR p.title LIKE ? ESCAPE '\\' OR p.description LIKE ? ESCAPE '\\' OR p.content_html LIKE ? ESCAPE '\\')
         ORDER BY p.updated_at DESC, p.id DESC
         LIMIT ? OFFSET ?",
    )
    .bind(&cat_filter)
    .bind(&cat_filter)
    .bind(&tag_filter)
    .bind(&tag_filter)
    .bind(&q_filter)
    .bind(&q_like)
    .bind(&q_like)
    .bind(&q_like)
    .bind(per_page)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let post_ids: Vec<i64> = rows.iter().map(|r| r.get("id")).collect();
    let mut tags_map = DbManager::load_tags_map_for_posts(&pool, &post_ids).await;

    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let post_id: i64 = r.get("id");
        let tags = tags_map
            .remove(&post_id)
            .unwrap_or_default()
            .into_iter()
            .map(|(name, slug)| TagRef { name, slug })
            .collect();
        items.push(PostSummary {
            id: post_id,
            title: r.get("title"),
            slug: r.get("slug"),
            description: r.get("description"),
            category_name: r.get("category_name"),
            category_slug: r.get("category_slug"),
            tags,
            updated_at: r.get("updated_at"),
        });
    }

    let total_pages = if total == 0 {
        1
    } else {
        (total + per_page - 1) / per_page
    };

    Ok(Json(PostListResponse {
        items,
        page,
        per_page,
        total,
        total_pages,
    }))
}

pub async fn api_post_detail(
    State(state): State<AppState>,
    Path((category_slug, post_slug)): Path<(String, String)>,
) -> Result<Json<PostDetail>, StatusCode> {
    let pool = state.db.pool().await;
    let row = sqlx::query(
        "SELECT p.id, p.title, p.slug, p.description, p.content_html, p.updated_at,
                c.name AS category_name, c.slug AS category_slug
         FROM posts p
         JOIN categories c ON c.id = p.category_id
         WHERE p.is_published = 1 AND c.slug = ? AND p.slug = ?",
    )
    .bind(&category_slug)
    .bind(&post_slug)
    .fetch_optional(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;

    let post_id: i64 = row.get("id");
    let tags = load_tags_for_post(&pool, post_id).await;

    Ok(Json(PostDetail {
        id: post_id,
        title: row.get("title"),
        slug: row.get("slug"),
        description: row.get("description"),
        content_html: row.get("content_html"),
        category_name: row.get("category_name"),
        category_slug: row.get("category_slug"),
        tags,
        updated_at: row.get("updated_at"),
    }))
}
