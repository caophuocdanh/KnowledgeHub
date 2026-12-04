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
async fn test_ai_endpoints_require_auth_and_block_image_traversal() {
    let env = setup_env().await;
    let cookie = setup_admin(&env.app).await;

    // 1. Unauthorized requests rejected
    for (method, uri) in [
        ("GET", "/api/admin/ai/keys"),
        ("POST", "/api/admin/ai/keys/import"),
        ("POST", "/api/admin/ai/generate"),
        ("POST", "/api/admin/ai/assist"),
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
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "Failed auth check for {} {}", method, uri);
    }

    // 2. Import valid dummy key and attempt image path traversal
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
                    json!({ "raw_text": "AIzaSyDummyKeyForValidation123", "mode": "replace" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    for bad_url in ["/uploads/../../Cargo.toml", "/static/admin.html", "https://evil.com/a.png"] {
        let resp = env
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/admin/ai/generate")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "mode": "notes_and_images",
                            "notes": "Ghi chú test",
                            "images": [{ "url": bad_url, "caption": "bad", "use_vision": true }]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "Failed traversal check for {}", bad_url);
    }
}

#[tokio::test]
async fn test_ai_generate_assist_and_failover_with_mock_gemini() {
    use axum::extract::Path as AxumPath;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use base64::Engine;

    async fn mock_models(headers: HeaderMap) -> (StatusCode, axum::Json<Value>) {
        let key = headers
            .get("x-goog-api-key")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if key == "bad-quota-key-1111111111" {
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
                        "name": "models/gemini-3.1-flash-image-preview",
                        "displayName": "Gemini 3.1 Flash Image Preview",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/text-embedding-004",
                        "displayName": "Embedding",
                        "supportedGenerationMethods": ["embedContent"]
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
        if key == "bad-quota-key-1111111111" {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                axum::Json(json!({ "error": { "message": "Rate limit exceeded" } })),
            );
        }

        if model_action.contains("image") {
            let fake_img_b64 = base64::engine::general_purpose::STANDARD.encode(b"GENERATED_PNG_BYTES");
            return (
                StatusCode::OK,
                axum::Json(json!({
                    "candidates": [{
                        "content": {
                            "parts": [{
                                "inlineData": {
                                    "mimeType": "image/png",
                                    "data": fake_img_b64
                                }
                            }]
                        },
                        "finishReason": "STOP"
                    }]
                })),
            );
        }

        let body_str = body.to_string();
        if body["contents"][0]["parts"][0]["text"].as_str() == Some("OK") {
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

        let expected_b64 = base64::engine::general_purpose::STANDARD.encode(b"FAKEPNGDATA");
        let has_vision_image = body_str.contains(&expected_b64);

        let reply_obj = if body_str.contains("Tác vụ biên tập") {
            json!({
                "title": "Hướng dẫn VPN đã chuẩn hóa",
                "description": "Tóm tắt mới từ trợ lý biên tập.",
                "tags": ["vpn", "huong-dan"],
                "content_html": "<h2>Mục lục</h2><p>Nội dung đã được trau chuốt mượt mà.</p>"
            })
        } else {
            assert!(has_vision_image, "Expected Base64 inlineData image in Gemini request");
            assert!(body.get("tools").is_some(), "Expected google_search tool when use_web_search is true");
            json!({
                "title": "Hướng dẫn kết nối VPN công ty",
                "description": "Tài liệu hướng dẫn từng bước cấu hình VPN.",
                "tags": ["#vpn", "noi-bo"],
                "content_html": "<h2>Bước 1</h2><p>[[AI_IMG_1]]</p><p>Mở phần mềm.</p><p><img src=\"/uploads/screen.png\" alt=\"Màn hình VPN\"></p><script>alert(9)</script>",
                "image_suggestions": [{
                    "placeholder": "[[AI_IMG_1]]",
                    "prompt": "Clean diagram showing employee laptop connecting securely via company VPN tunnel",
                    "caption": "Sơ đồ kết nối VPN nội bộ",
                    "aspect_ratio": "16:9"
                }]
            })
        };

        (
            StatusCode::OK,
            axum::Json(json!({
                "candidates": [{
                    "content": {
                        "parts": [{ "text": reply_obj.to_string() }]
                    },
                    "groundingMetadata": {
                        "webSearchQueries": ["huong dan ket noi vpn noi bo"],
                        "groundingChunks": [{
                            "web": {
                                "title": "Tài liệu VPN chuẩn",
                                "uri": "https://docs.example.com/vpn-guide"
                            }
                        }]
                    },
                    "finishReason": "STOP"
                }]
            })),
        )
    }

    let mock_app = axum::Router::new()
        .route("/v1beta/models", get(mock_models))
        .route("/v1beta/models/{model_action}", post(mock_generate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let env = setup_env_with_ai_base(format!("http://{}/v1beta", mock_addr)).await;
    let cookie = setup_admin(&env.app).await;

    // 1. Import 2 keys: first hits 429, second succeeds
    let imp_resp = env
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
                        "raw_text": "bad-quota-key-1111111111\ngood-valid-key-2222222222",
                        "mode": "replace"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(imp_resp.status(), StatusCode::OK);

    // 2. Test keys & live models list
    let test_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/test")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_resp.status(), StatusCode::OK);
    let test_json = body_json(test_resp).await;
    assert_eq!(test_json["ok"], true);
    assert_eq!(test_json["results"][0]["ok"], false);
    assert_eq!(test_json["results"][1]["ok"], true);
    assert_eq!(test_json["models"][0]["id"], "gemini-4-hydrogen");
    assert_eq!(test_json["image_models"][0]["id"], "gemini-3.1-flash-image-preview");

    // 3. Create real upload file and call /api/admin/ai/generate with web search + auto image gen
    std::fs::write(env.db.upload_dir.join("screen.png"), b"FAKEPNGDATA").unwrap();
    let gen_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/generate")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "mode": "notes_and_images",
                        "topic": "",
                        "notes": "- Bước 1 mở app\n- Nhìn ảnh cấu hình",
                        "category_name": "IT Nội bộ",
                        "style": "sop",
                        "length": "medium",
                        "use_web_search": true,
                        "auto_generate_images": true,
                        "max_generated_images": 2,
                        "images": [
                            { "url": "/uploads/screen.png", "caption": "Màn hình đăng nhập", "use_vision": true }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gen_resp.status(), StatusCode::OK);
    let gen_json = body_json(gen_resp).await;
    assert_eq!(gen_json["title"], "Hướng dẫn kết nối VPN công ty");
    assert_eq!(gen_json["tags"], json!(["vpn", "noi-bo"]));
    assert_eq!(gen_json["sources"][0]["url"], "https://docs.example.com/vpn-guide");
    assert_eq!(gen_json["generated_images"].as_array().unwrap().len(), 1);
    let ai_img_url = gen_json["generated_images"][0]["url"].as_str().unwrap();
    assert!(ai_img_url.starts_with("/uploads/ai-"));
    let ai_img_file = ai_img_url.strip_prefix("/uploads/").unwrap();
    assert_eq!(
        std::fs::read(env.db.upload_dir.join(ai_img_file)).unwrap(),
        b"GENERATED_PNG_BYTES"
    );
    let html = gen_json["content_html"].as_str().unwrap();
    assert!(html.contains(r#"<img src="/uploads/screen.png""#));
    assert!(html.contains(ai_img_url));
    assert!(!html.contains("[[AI_IMG_1]]"));
    assert!(!html.contains("<script>"));

    // 3b. Test standalone /api/admin/ai/generate-image
    let single_img_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/generate-image")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "prompt": "Minh họa bảo mật hai lớp 2FA",
                        "caption": "Bảo mật 2FA",
                        "aspect_ratio": "16:9"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(single_img_resp.status(), StatusCode::OK);
    let single_img_json = body_json(single_img_resp).await;
    assert!(single_img_json["url"].as_str().unwrap().starts_with("/uploads/ai-"));

    // 4. Test /api/admin/ai/assist (summarize_meta preserves original HTML)
    let assist_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/assist")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "action": "summarize_meta",
                        "current_title": "",
                        "current_html": "<p>Nội dung gốc cần giữ nguyên.</p>",
                        "instruction": ""
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(assist_resp.status(), StatusCode::OK);
    let assist_json = body_json(assist_resp).await;
    assert_eq!(assist_json["title"], "Hướng dẫn VPN đã chuẩn hóa");
    assert_eq!(
        assist_json["content_html"],
        "<p>Nội dung gốc cần giữ nguyên.</p>"
    );

    server_handle.abort();
}

#[tokio::test]
async fn test_ai_image_quota_429_fallbacks_to_svg_diagram() {
    use axum::extract::Path as AxumPath;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    async fn mock_models() -> (StatusCode, axum::Json<Value>) {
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
                        "name": "models/gemini-3.1-flash-image-preview",
                        "displayName": "Gemini 3.1 Flash Image Preview",
                        "supportedGenerationMethods": ["generateContent"]
                    }
                ]
            })),
        )
    }

    async fn mock_generate(
        AxumPath(model_action): AxumPath<String>,
        _headers: HeaderMap,
        axum::Json(body): axum::Json<Value>,
    ) -> (StatusCode, axum::Json<Value>) {
        // Simulate Google Free Tier returning 429 limit: 0 for raster image model
        if model_action.contains("image") {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                axum::Json(json!({
                    "error": {
                        "message": "Quota exceeded for quota metric 'Generate Content API requests per minute', limit: 0"
                    }
                })),
            );
        }

        let body_str = body.to_string();
        if body_str.contains("XML SVG") {
            let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"800\" height=\"360\" viewBox=\"0 0 800 360\"><rect width=\"800\" height=\"360\" fill=\"#f8fafc\"/><text x=\"400\" y=\"180\" text-anchor=\"middle\">Sơ đồ 2FA</text></svg>";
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

        let reply_obj = json!({
            "title": "Bảo mật 2FA",
            "description": "Hướng dẫn bật 2FA.",
            "tags": ["2fa", "bao-mat"],
            "content_html": "<h2>Bước 1</h2><p>[[AI_IMG_1]]</p><p>Quét mã QR.</p>",
            "image_suggestions": [{
                "placeholder": "[[AI_IMG_1]]",
                "prompt": "2FA login flow diagram",
                "caption": "Quy trình xác thực 2 bước",
                "aspect_ratio": "16:9"
            }]
        });

        (
            StatusCode::OK,
            axum::Json(json!({
                "candidates": [{
                    "content": { "parts": [{ "text": reply_obj.to_string() }] },
                    "finishReason": "STOP"
                }]
            })),
        )
    }

    let mock_app = axum::Router::new()
        .route("/v1beta/models", get(mock_models))
        .route("/v1beta/models/{model_action}", post(mock_generate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let env = setup_env_with_ai_base(format!("http://{}/v1beta", mock_addr)).await;
    let cookie = setup_admin(&env.app).await;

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
                    json!({ "raw_text": "AIzaSyFreeTierKey123456", "mode": "replace" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // Generate article: raster image returns 429 limit:0 -> automatically falls back to SVG diagram
    let gen_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/generate")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "mode": "topic",
                        "topic": "Hướng dẫn bật 2FA",
                        "use_web_search": false,
                        "auto_generate_images": true,
                        "max_generated_images": 1
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gen_resp.status(), StatusCode::OK);
    let gen_json = body_json(gen_resp).await;
    let svg_url = gen_json["generated_images"][0]["url"].as_str().unwrap();
    assert!(svg_url.starts_with("/uploads/ai-") && svg_url.ends_with(".svg"));
    let svg_file = svg_url.strip_prefix("/uploads/").unwrap();
    let saved_svg = std::fs::read_to_string(env.db.upload_dir.join(svg_file)).unwrap();
    assert!(saved_svg.contains("<svg"));
    assert!(gen_json["content_html"].as_str().unwrap().contains(svg_url));
    assert!(!gen_json["warnings"].as_array().unwrap().is_empty());

    server_handle.abort();
}

#[tokio::test]
async fn test_ai_503_high_demand_auto_fallbacks_to_available_model() {
    use axum::extract::Path as AxumPath;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    async fn mock_models() -> (StatusCode, axum::Json<Value>) {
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
        _headers: HeaderMap,
        axum::Json(body): axum::Json<Value>,
    ) -> (StatusCode, axum::Json<Value>) {
        if model_action.starts_with("gemini-4-hydrogen") {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(json!({
                    "error": {
                        "message": "This model is currently experiencing high demand. Spikes in demand are usually temporary. Please try again later."
                    }
                })),
            );
        }

        if body["contents"][0]["parts"][0]["text"].as_str() == Some("OK") {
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

        let reply_obj = json!({
            "title": "Quy trình sao lưu dữ liệu",
            "description": "Hướng dẫn sao lưu định kỳ.",
            "tags": ["backup", "luu-tru"],
            "content_html": "<h2>Mục 1</h2><p>Chạy backup hàng tuần.</p>"
        });
        (
            StatusCode::OK,
            axum::Json(json!({
                "candidates": [{
                    "content": { "parts": [{ "text": reply_obj.to_string() }] },
                    "finishReason": "STOP"
                }]
            })),
        )
    }

    let mock_app = axum::Router::new()
        .route("/v1beta/models", get(mock_models))
        .route("/v1beta/models/{model_action}", post(mock_generate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let env = setup_env_with_ai_base(format!("http://{}/v1beta", mock_addr)).await;
    let cookie = setup_admin(&env.app).await;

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
                    json!({ "raw_text": "AQ.Ab8TestKey123456Pjjw", "mode": "replace" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // Configure primary model to overloaded gemini-4-hydrogen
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
                    json!({ "posts_per_page": 15, "ai_model": "gemini-4-hydrogen" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // 1. Test keys reports valid + suggests fallback model when primary returns 503
    let test_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/test")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_resp.status(), StatusCode::OK);
    let test_json = body_json(test_resp).await;
    assert_eq!(test_json["ok"], true);
    assert_eq!(test_json["results"][0]["ok"], true);
    assert!(test_json["results"][0]["message"]
        .as_str()
        .unwrap()
        .contains("gemini-3.8-flash"));

    // 2. Generate automatically falls back from 503 gemini-4-hydrogen to gemini-3.8-flash
    let gen_resp = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/ai/generate")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "mode": "topic",
                        "topic": "Quy trình sao lưu",
                        "use_web_search": false,
                        "auto_generate_images": false
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gen_resp.status(), StatusCode::OK);
    let gen_json = body_json(gen_resp).await;
    assert_eq!(gen_json["model_used"], "gemini-3.8-flash");
    assert!(!gen_json["warnings"].as_array().unwrap().is_empty());

    server_handle.abort();
}
