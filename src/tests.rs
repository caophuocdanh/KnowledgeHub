use std::path::PathBuf;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::db::DbManager;
use crate::server::{build_router, AppState};

struct TestEnv {
    app: axum::Router,
    db: DbManager,
    temp_dir: PathBuf,
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

async fn setup_env() -> TestEnv {
    let temp_dir = std::env::temp_dir().join(format!("kh_test_{}", uuid::Uuid::new_v4()));
    let data_dir = temp_dir.join("data");
    let static_dir = temp_dir.join("static");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>index</html>").unwrap();
    std::fs::write(static_dir.join("setup.html"), "<html>setup</html>").unwrap();
    std::fs::write(static_dir.join("login.html"), "<html>login</html>").unwrap();
    std::fs::write(static_dir.join("admin.html"), "<html>admin</html>").unwrap();

    let db = DbManager::init(&data_dir).await.unwrap();
    let app = build_router(AppState {
        db: db.clone(),
        static_dir,
    });

    TestEnv { app, db, temp_dir }
}

async fn body_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn extract_session_cookie(resp: &axum::response::Response) -> Option<String> {
    resp.headers()
        .get(header::SET_COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .next()
        .map(|s| s.to_string())
}

async fn setup_admin(app: &axum::Router) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/setup")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "username": "admin",
                "password": "StrongPassword123",
                "confirm_password": "StrongPassword123"
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    extract_session_cookie(&resp).unwrap()
}

#[tokio::test]
async fn test_first_run_setup_and_lock() {
    let env = setup_env().await;

    // 1. Before setup, GET / redirects to /setup
    let resp = env
        .app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(resp.headers().get(header::LOCATION).unwrap(), "/setup");

    // 2. Setup creates admin
    let cookie = setup_admin(&env.app).await;
    assert!(cookie.starts_with("kh_session="));

    // 3. Second setup attempt is forbidden
    let resp2 = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/setup")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "username": "hacker",
                        "password": "Password123",
                        "confirm_password": "Password123"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_auth_and_session_invalidation_on_password_change() {
    let env = setup_env().await;
    let old_cookie = setup_admin(&env.app).await;

    // Unauthorized request rejected
    let unauth = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/posts")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // Authorized request succeeds
    let auth_ok = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/me")
                .header(header::COOKIE, &old_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auth_ok.status(), StatusCode::OK);

    // Changing password via Desktop UI helper invalidates old session
    env.db
        .create_or_update_admin("admin", "NewPassword456")
        .await
        .unwrap();

    let after_change = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/me")
                .header(header::COOKIE, &old_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_change.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_security_sqli_xss_reserved_slugs_and_traversal() {
    let env = setup_env().await;
    let cookie = setup_admin(&env.app).await;

    // 1. Reserved category slug blocked
    for reserved in ["admin", "setup", "api", "static", "uploads", "tag"] {
        let resp = env
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/admin/categories")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({ "name": reserved, "slug": reserved }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "Failed for {}", reserved);
    }

    // 2. Create valid category
    let cat_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/categories")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "Hướng dẫn IT" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cat_resp.status(), StatusCode::OK);
    let cat_json = body_json(cat_resp).await;
    let cat_id = cat_json["id"].as_i64().unwrap();
    assert_eq!(cat_json["slug"], "huong-dan-it");

    // 3. Stored XSS sanitized in post content
    let post_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/posts")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "category_id": cat_id,
                        "title": "Bài test bảo mật",
                        "description": "Mô tả an toàn",
                        "content_html": "<p>Nội dung</p><script>alert(1)</script><img src=\"/uploads/a.png\" onerror=\"alert(2)\">",
                        "is_published": true,
                        "tags": ["security", "vpn"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(post_resp.status(), StatusCode::OK);

    let detail_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/posts/huong-dan-it/bai-test-bao-mat")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(detail_resp.status(), StatusCode::OK);
    let detail = body_json(detail_resp).await;
    let html = detail["content_html"].as_str().unwrap();
    assert!(!html.contains("<script>"));
    assert!(!html.contains("onerror"));
    assert!(html.contains("/uploads/a.png"));

    // 4. SQL Injection in search query
    let sqli_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/posts?q=%27%20OR%20%271%27%3D%271%27%3B%20DROP%20TABLE%20posts%3B--")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sqli_resp.status(), StatusCode::OK);
    let sqli_json = body_json(sqli_resp).await;
    assert_eq!(sqli_json["total"], 0);

    // Verify posts table still intact
    let stats = env.db.get_stats().await.unwrap();
    assert_eq!(stats.post_count, 1);

    // 5. Path Traversal blocked
    let trav_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/uploads/../../Cargo.toml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(trav_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_upload_validation_and_size_limit() {
    let env = setup_env().await;
    let cookie = setup_admin(&env.app).await;

    // 1. Malicious .exe upload rejected
    let boundary = "----KHBoundary123";
    let body_exe = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"evil.exe\"\r\nContent-Type: application/octet-stream\r\n\r\nMZ_FAKE_EXE\r\n--{b}--\r\n",
        b = boundary
    );
    let resp_exe = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/upload")
                .header(header::COOKIE, &cookie)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={}", boundary),
                )
                .body(Body::from(body_exe))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_exe.status(), StatusCode::BAD_REQUEST);

    // 2. Oversized (>10MB) upload rejected
    let mut big_bytes = Vec::new();
    big_bytes.extend_from_slice(
        format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"big.png\"\r\nContent-Type: image/png\r\n\r\n",
            b = boundary
        )
        .as_bytes(),
    );
    big_bytes.resize(big_bytes.len() + 10 * 1024 * 1024 + 100, b'A');
    big_bytes.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let resp_big = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/upload")
                .header(header::COOKIE, &cookie)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={}", boundary),
                )
                .body(Body::from(big_bytes))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_big.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_pagination_bounds_zip_backup_and_zip_slip() {
    let env = setup_env().await;
    let cookie = setup_admin(&env.app).await;

    // 1. Pagination out of bounds rejected
    for invalid in [5, 9, 21, 100] {
        let resp = env
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/admin/settings")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "posts_per_page": invalid }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    // Valid pagination accepted
    let ok_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/admin/settings")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "posts_per_page": 10 }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);

    // 2. Zip Backup & Restore + Zip Slip protection
    std::fs::write(env.db.upload_dir.join("pic.png"), b"PNGDATA").unwrap();
    let zip_path = env.temp_dir.join("backup.zip");
    env.db.backup_zip_to(&zip_path).await.unwrap();
    assert!(zip_path.exists());

    // Delete upload and restore from zip
    std::fs::remove_file(env.db.upload_dir.join("pic.png")).unwrap();
    env.db.restore_any_from(&zip_path).await.unwrap();
    assert!(env.db.upload_dir.join("pic.png").exists());

    // Zip Slip test: crafted zip with uploads/../../evil.txt must NOT write outside upload_dir
    let slip_zip = env.temp_dir.join("slip.zip");
    {
        use std::io::Write;
        let f = std::fs::File::create(&slip_zip).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("knowledge.db", opts).unwrap();
        zw.write_all(&std::fs::read(&env.db.db_path).unwrap()).unwrap();
        zw.start_file("uploads/../../evil.txt", opts).unwrap();
        zw.write_all(b"PWNED").unwrap();
        zw.finish().unwrap();
    }
    env.db.restore_any_from(&slip_zip).await.unwrap();
    assert!(!env.temp_dir.join("evil.txt").exists());
}

#[tokio::test]
async fn test_concurrency_and_capacity_200_posts() {
    let env = setup_env().await;
    let _cookie = setup_admin(&env.app).await;

    let pool = env.db.pool().await;
    let cat_id: i64 = sqlx::query(
        "INSERT INTO categories (name, slug) VALUES ('Tài liệu chung', 'tai-lieu-chung')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    for i in 1..=200 {
        sqlx::query(
            "INSERT INTO posts (category_id, title, slug, description, content_html, is_published)
             VALUES (?, ?, ?, ?, ?, 1)",
        )
        .bind(cat_id)
        .bind(format!("Bài viết số {}", i))
        .bind(format!("bai-viet-so-{}", i))
        .bind(format!("Mô tả ngắn cho bài {}", i))
        .bind(format!("<p>Nội dung chi tiết bài viết số {}</p>", i))
        .execute(&pool)
        .await
        .unwrap();
    }

    // 50 concurrent requests
    let mut handles = Vec::new();
    for _ in 0..50 {
        let app = env.app.clone();
        handles.push(tokio::spawn(async move {
            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/api/posts?page=1")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
}

#[tokio::test]
async fn test_sample_seed_idempotent_and_images() {
    let env = setup_env().await;
    let pool = env.db.pool().await;

    crate::seed::seed_sample_data_if_empty(&pool, &env.db.upload_dir).await;
    let stats1 = env.db.get_stats().await.unwrap();
    assert_eq!(stats1.category_count, 3);
    assert_eq!(stats1.post_count, 5);
    assert!(env.db.upload_dir.join("sample-cong-van.svg").exists());
    assert!(env.db.upload_dir.join("sample-vpn-it.svg").exists());
    assert!(env.db.upload_dir.join("sample-excel.svg").exists());
    assert!(env.db.upload_dir.join("sample-luu-tru.svg").exists());

    // Calling again should not duplicate anything
    crate::seed::seed_sample_data_if_empty(&pool, &env.db.upload_dir).await;
    let stats2 = env.db.get_stats().await.unwrap();
    assert_eq!(stats2.category_count, 3);
    assert_eq!(stats2.post_count, 5);
}
