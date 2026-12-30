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
    setup_env_with_ai_base(crate::env_store::DEFAULT_GEMINI_API_BASE.to_string()).await
}

async fn setup_env_with_ai_base(ai_api_base: String) -> TestEnv {
    let temp_dir = std::env::temp_dir().join(format!("kh_test_{}", uuid::Uuid::new_v4()));
    let data_dir = temp_dir.join("data");
    let static_dir = temp_dir.join("static");
    let env_path = temp_dir.join(".env");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>index</html>").unwrap();
    std::fs::write(static_dir.join("setup.html"), "<html>setup</html>").unwrap();
    std::fs::write(static_dir.join("login.html"), "<html>login</html>").unwrap();
    std::fs::write(static_dir.join("admin.html"), "<html>admin</html>").unwrap();

    let db = DbManager::init(&data_dir).await.unwrap();
    let app = build_router(AppState {
        db: db.clone(),
        static_dir,
        env_path,
        ai_api_base,
        ai_job_handles: std::sync::Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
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

#[tokio::test]
async fn test_env_store_import_hide_raw_keys_and_delete() {
    let env = setup_env().await;
    let cookie = setup_admin(&env.app).await;
    let env_file = env.temp_dir.join(".env");
    std::fs::write(&env_file, "APP_ENV=internal\n").unwrap();

    // Import multiple keys (raw + .env format + duplicate)
    let raw_text = "AIzaSyFirstTestKey123456\nGEMINI_API_KEY=\"AIzaSySecondTestKey98765\"\nAIzaSyFirstTestKey123456";
    let import_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/keys/import")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "raw_text": raw_text, "mode": "append" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(import_resp.status(), StatusCode::OK);
    let import_json = body_json(import_resp).await;
    assert_eq!(import_json["key_count"], 2);

    // .env preserves existing vars and stores GEMINI_API_KEYS
    let env_content = std::fs::read_to_string(&env_file).unwrap();
    assert!(env_content.contains("APP_ENV=internal"));
    assert!(env_content.contains("GEMINI_API_KEYS=AIzaSyFirstTestKey123456,AIzaSySecondTestKey98765"));

    // Settings endpoint must mask keys and never leak raw keys
    let settings_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/settings")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(settings_resp.status(), StatusCode::OK);
    let settings_bytes = settings_resp.into_body().collect().await.unwrap().to_bytes();
    let settings_str = String::from_utf8_lossy(&settings_bytes);
    assert!(!settings_str.contains("AIzaSyFirstTestKey123456"));
    assert!(!settings_str.contains("AIzaSySecondTestKey98765"));
    let settings_json: Value = serde_json::from_slice(&settings_bytes).unwrap();
    assert_eq!(settings_json["gemini_key_count"], 2);
    assert_eq!(settings_json["gemini_keys_masked"][0]["masked"], "AIzaSy...3456");

    // Delete first key
    let del_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/admin/ai/keys/0")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::OK);
    let del_json = body_json(del_resp).await;
    assert_eq!(del_json["key_count"], 1);
    assert_eq!(del_json["keys"][0]["masked"], "AIzaSy...8765");
}

#[tokio::test]
async fn test_ai_endpoints_require_auth() {
    let env = setup_env().await;

    for (method, uri) in [
        ("GET", "/api/admin/ai/keys"),
        ("POST", "/api/admin/ai/keys/import"),
        ("POST", "/api/admin/ai/outline"),
        ("POST", "/api/admin/ai/write"),
        ("POST", "/api/admin/ai/revise"),
        ("POST", "/api/admin/ai/revise-selection"),
        ("POST", "/api/admin/ai/meta"),
        ("POST", "/api/admin/ai/test"),
    ] {
        let resp = env
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Failed auth check for {} {}",
            method,
            uri
        );
    }
}

#[tokio::test]
async fn test_ai_write_revise_failover_and_503_fallback() {
    use axum::extract::Path as AxumPath;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    async fn mock_models(headers: HeaderMap) -> (StatusCode, axum::Json<Value>) {
        let key = headers
            .get("x-goog-api-key")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if key == "AIzaSyFirstKeyQuota12345" {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                axum::Json(json!({ "error": { "message": "Quota exceeded" } })),
            );
        }
        (
            StatusCode::OK,
            axum::Json(json!({
                "models": [
                    {
                        "name": "models/gemini-4-hydrogen",
                        "displayName": "Gemini 4 Hydrogen",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/gemini-3.8-flash",
                        "displayName": "Gemini 3.8 Flash",
                        "supportedGenerationMethods": ["generateContent"]
                    }
                ]
            })),
        )
    }

    async fn mock_generate(
        AxumPath(model_action): AxumPath<String>,
        headers: HeaderMap,
        axum::Json(body): axum::Json<Value>,
    ) -> (StatusCode, axum::Json<Value>) {
        let key = headers
            .get("x-goog-api-key")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if key == "AIzaSyFirstKeyQuota12345" {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                axum::Json(json!({ "error": { "message": "Rate limit exceeded" } })),
            );
        }
        if model_action.starts_with("gemini-4-hydrogen") {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(json!({
                    "error": { "code": 503, "message": "High demand" }
                })),
            );
        }

        let prompt = body["contents"][0]["parts"][0]["text"]
            .as_str()
            .unwrap_or("");
        if prompt == "OK" {
            return (
                StatusCode::OK,
                axum::Json(json!({
                    "candidates": [{
                        "content": { "parts": [{ "text": "OK" }] },
                        "finishReason": "STOP"
                    }]
                })),
            );
        }

        if prompt.contains("chuyên gia thiết kế sơ đồ minh họa kỹ thuật bằng SVG") {
            let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"800\" height=\"360\" viewBox=\"0 0 800 360\"><rect width=\"800\" height=\"360\" fill=\"#f8fafc\"/></svg>";
            return (
                StatusCode::OK,
                axum::Json(json!({
                    "candidates": [{
                        "content": { "parts": [{ "text": svg }] },
                        "finishReason": "STOP"
                    }]
                })),
            );
        }

        if prompt.contains("LẬP DÀN Ý") {
            let outline = json!({
                "title": "Dàn ý VPN",
                "description": "Hướng dẫn từng bước",
                "tags": ["vpn", "sop"],
                "sections": [
                    { "heading": "1. Chuẩn bị", "key_points": ["Cài app", "Tài khoản"] },
                    { "heading": "2. Kết nối", "key_points": ["Đăng nhập", "Xác thực 2FA"] }
                ]
            });
            return (
                StatusCode::OK,
                axum::Json(json!({
                    "candidates": [{
                        "content": { "parts": [{ "text": outline.to_string() }] },
                        "finishReason": "STOP"
                    }]
                })),
            );
        }

        if prompt.contains("CHỈNH SỬA RIÊNG ĐOẠN VĂN") {
            let sel = json!({ "revised_html": "<p><strong>Đoạn đã trau chuốt</strong> gọn gàng.</p>" });
            return (
                StatusCode::OK,
                axum::Json(json!({
                    "candidates": [{
                        "content": { "parts": [{ "text": sel.to_string() }] },
                        "finishReason": "STOP"
                    }]
                })),
            );
        }

        if prompt.contains("đề xuất:") && prompt.contains("Nội dung HTML:") {
            let meta = json!({
                "title": "Tiêu đề tối ưu",
                "description": "Mô tả 1 câu ngắn gọn.",
                "tags": ["tai-lieu", "huong-dan"]
            });
            return (
                StatusCode::OK,
                axum::Json(json!({
                    "candidates": [{
                        "content": { "parts": [{ "text": meta.to_string() }] },
                        "finishReason": "STOP"
                    }]
                })),
            );
        }

        let out_json = if prompt.contains("SỬA BÀI VIẾT TỪ BÀI VIẾT MẪU") {
            json!({
                "title": "Quy trình VPN chuẩn hóa",
                "description": "Đã chỉnh sửa nội dung và format rõ ràng.",
                "tags": ["vpn", "format"],
                "content_html": "<h2>Mục tiêu</h2><p>Nội dung đã chuẩn hóa.</p><img src=\"/uploads/kept.png\" onerror=\"alert(1)\">"
            })
        } else if prompt.contains("ĐƠN GIẢN") {
            json!({
                "title": "Hướng dẫn nhanh VPN",
                "description": "Tóm tắt ngắn gọn kết nối VPN.",
                "tags": ["vpn", "nhanh"],
                "content_html": "<h2>Các bước</h2><ul><li>Mở app</li><li>Đăng nhập</li></ul>"
            })
        } else {
            json!({
                "title": "Hướng dẫn chi tiết VPN nội bộ",
                "description": "Tài liệu đầy đủ về VPN công ty.",
                "tags": ["#vpn", "noi-bo"],
                "content_html": "<h2>1. Chuẩn bị</h2><p>[[AI_SVG_DIAGRAM]]</p><p>Tải client.</p><blockquote>Lưu ý bảo mật</blockquote><script>alert(1)</script>",
                "svg_prompt": "Sơ đồ kết nối VPN"
            })
        };

        (
            StatusCode::OK,
            axum::Json(json!({
                "candidates": [{
                    "content": { "parts": [{ "text": out_json.to_string() }] },
                    "finishReason": "STOP"
                }],
                "groundingMetadata": {}
            })),
        )
    }

    let mock_router = axum::Router::new()
        .route("/v1beta/models", get(mock_models))
        .route("/v1beta/models/{model_action}", post(mock_generate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let env = setup_env_with_ai_base(format!("http://{mock_addr}/v1beta")).await;
    let cookie = setup_admin(&env.app).await;

    // 1. Import 2 keys (first returns 429, second succeeds) and set primary model to gemini-4-hydrogen (returns 503 -> falls back to gemini-3.8-flash)
    let _ = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/keys/import")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "raw_text": "AIzaSyFirstKeyQuota12345\nAIzaSySecondKeyValid67890",
                        "mode": "replace"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    let _ = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/admin/settings")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "posts_per_page": 15,
                        "ai_model": "gemini-4-hydrogen"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // 2. Test /api/admin/ai/outline
    let outline_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/outline")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "topic_or_summary": "Hướng dẫn kết nối VPN",
                        "article_type": "sop",
                        "detail_level": "detailed"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(outline_resp.status(), StatusCode::OK);
    let outline_json = body_json(outline_resp).await;
    assert_eq!(outline_json["sections"].as_array().unwrap().len(), 2);

    // 3. Test /api/admin/ai/write (detailed + outline + svg_diagram + 503 fallback + XSS sanitization)
    let write_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/write")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "topic_or_summary": "Hướng dẫn kết nối VPN công ty",
                        "article_type": "sop",
                        "detail_level": "detailed",
                        "category_name": "IT",
                        "include_svg_diagram": true,
                        "include_checklist": true,
                        "outline": outline_json["sections"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(write_resp.status(), StatusCode::OK);
    let write_json = body_json(write_resp).await;
    assert_eq!(write_json["title"], "Hướng dẫn chi tiết VPN nội bộ");
    assert_eq!(write_json["model_used"], "gemini-3.8-flash");
    assert!(!write_json["warnings"].as_array().unwrap().is_empty());
    let svg_url = write_json["svg_url"].as_str().unwrap();
    assert!(svg_url.starts_with("/uploads/ai-") && svg_url.ends_with(".svg"));
    assert!(write_json["content_html"].as_str().unwrap().contains(svg_url));
    assert!(!write_json["content_html"].as_str().unwrap().contains("<script>"));

    // 4. Test /api/admin/ai/revise-selection & /api/admin/ai/meta
    let sel_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/revise-selection")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "selected_text": "Đoạn gốc chưa mượt",
                        "action": "rewrite"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sel_resp.status(), StatusCode::OK);
    assert!(body_json(sel_resp).await["revised_html"]
        .as_str()
        .unwrap()
        .contains("Đoạn đã trau chuốt"));

    let meta_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/meta")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "current_title": "",
                        "content_html": "<p>Nội dung hướng dẫn chi tiết.</p>"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(meta_resp.status(), StatusCode::OK);
    assert_eq!(body_json(meta_resp).await["title"], "Tiêu đề tối ưu");

    // 5. Test Background AI Job (/api/admin/ai/jobs)
    let job_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/jobs")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "job_type": "write",
                        "label": "Viết bài VPN chạy nền",
                        "payload": {
                            "topic_or_summary": "VPN nhanh",
                            "detail_level": "simple"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(job_resp.status(), StatusCode::ACCEPTED);
    let job_id = body_json(job_resp).await["job_id"].as_str().unwrap().to_string();

    let mut final_status = String::new();
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let check_resp = env
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/admin/ai/jobs/{job_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let detail = body_json(check_resp).await;
        final_status = detail["status"].as_str().unwrap_or("").to_string();
        if final_status == "completed" {
            assert_eq!(detail["result"]["title"], "Hướng dẫn nhanh VPN");
            break;
        }
    }
    assert_eq!(final_status, "completed");

    // 3. Test /api/admin/ai/write (simple)
    let simple_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/write")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "topic_or_summary": "VPN nhanh",
                        "detail_level": "simple"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(simple_resp.status(), StatusCode::OK);
    let simple_json = body_json(simple_resp).await;
    assert_eq!(simple_json["title"], "Hướng dẫn nhanh VPN");

    // 4. Test /api/admin/ai/revise (both content & format, preserves /uploads/ img and strips onerror)
    let revise_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/revise")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "sample_title": "VPN cũ",
                        "sample_html": "<p>Nội dung thô</p><img src=\"/uploads/kept.png\">",
                        "revise_mode": "both",
                        "instruction": "Format lại cho đẹp"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(revise_resp.status(), StatusCode::OK);
    let revise_json = body_json(revise_resp).await;
    assert_eq!(revise_json["title"], "Quy trình VPN chuẩn hóa");
    let revised_html = revise_json["content_html"].as_str().unwrap();
    assert!(revised_html.contains("/uploads/kept.png"));
    assert!(!revised_html.contains("onerror"));

    server_handle.abort();
}

#[tokio::test]
async fn test_svg_upload_rejected_and_update_404_and_slug_collision() {
    let env = setup_env().await;
    let cookie = setup_admin(&env.app).await;

    // 1. SVG upload must be rejected to prevent stored XSS
    let boundary = "----KHSvgBoundary";
    let svg_body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"evil.svg\"\r\nContent-Type: image/svg+xml\r\n\r\n<svg onload=\"alert(1)\"></svg>\r\n--{b}--\r\n",
        b = boundary
    );
    let upload_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/upload")
                .header(header::COOKIE, &cookie)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(svg_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upload_resp.status(), StatusCode::BAD_REQUEST);

    // 2. Updating/deleting missing post or category returns 404
    let miss_post = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/admin/posts/99999")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(miss_post.status(), StatusCode::NOT_FOUND);

    let miss_cat = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/admin/categories/99999")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(miss_cat.status(), StatusCode::NOT_FOUND);

    // 3. Updating a post to a colliding slug resolves to -2 instead of 400
    let cat_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/categories")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "name": "IT" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let cat_id = body_json(cat_resp).await["id"].as_i64().unwrap();

    for title in ["Bai Mot", "Bai Hai"] {
        let r = env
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
                            "title": title,
                            "content_html": "<p>Noi dung</p>",
                            "is_published": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }

    let posts_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/posts")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let posts = body_json(posts_resp).await;
    let post2_id = posts
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "Bai Hai")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    let upd_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/admin/posts/{post2_id}"))
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "category_id": cat_id,
                        "title": "Bai Mot",
                        "slug": "bai-mot",
                        "content_html": "<p>Cap nhat</p>",
                        "is_published": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upd_resp.status(), StatusCode::OK);
}
