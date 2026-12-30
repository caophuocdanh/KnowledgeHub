use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Request};
use axum::http::header::{CONTENT_SECURITY_POLICY, X_CONTENT_TYPE_OPTIONS};
use axum::http::HeaderValue;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, post, put};
use axum::Router;
use tokio::sync::{oneshot, Mutex, RwLock};
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;

use crate::db::DbManager;
use crate::env_store::DEFAULT_GEMINI_API_BASE;
use crate::{routes_admin, routes_public};

#[derive(Clone)]
pub struct AppState {
    pub db: DbManager,
    pub static_dir: PathBuf,
    pub env_path: PathBuf,
    pub ai_api_base: String,
    pub ai_job_handles: Arc<Mutex<HashMap<String, tokio::task::AbortHandle>>>,
}

#[derive(Clone, Debug)]
pub enum ServerStatus {
    Starting,
    Running(u16),
    Error(String),
}

#[derive(Clone)]
pub struct ServerController {
    db: DbManager,
    static_dir: PathBuf,
    env_path: PathBuf,
    shutdown_tx: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    status: Arc<RwLock<ServerStatus>>,
}

impl ServerController {
    pub fn new(db: DbManager, static_dir: PathBuf, env_path: PathBuf) -> Self {
        Self {
            db,
            static_dir,
            env_path,
            shutdown_tx: Arc::new(Mutex::new(None)),
            status: Arc::new(RwLock::new(ServerStatus::Starting)),
        }
    }

    pub async fn status(&self) -> ServerStatus {
        self.status.read().await.clone()
    }

    pub async fn start_on_port(&self, port: u16) -> Result<(), String> {
        if !crate::utils::is_valid_server_port(port) {
            return Err("Cổng (Port) phải nằm trong khoảng 1 - 65535.".to_string());
        }
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| {
            if port < 1024 && e.kind() == std::io::ErrorKind::PermissionDenied {
                format!(
                    "Không thể mở cổng {}: Quyền bị từ chối hoặc cổng đang bị dịch vụ hệ thống (như IIS) chiếm. Hãy chạy với quyền Administrator.",
                    port
                )
            } else {
                format!("Không thể mở cổng {}: {}", port, e)
            }
        });

        let listener = match listener {
            Ok(l) => l,
            Err(e) => {
                // Only set Error status if no server is currently running
                if matches!(*self.status.read().await, ServerStatus::Starting) {
                    *self.status.write().await = ServerStatus::Error(e.clone());
                }
                return Err(e);
            }
        };

        // Gracefully stop previous server if running
        if let Some(prev_tx) = self.shutdown_tx.lock().await.take() {
            let _ = prev_tx.send(());
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }

        let (tx, rx) = oneshot::channel::<()>();
        *self.shutdown_tx.lock().await = Some(tx);
        *self.status.write().await = ServerStatus::Running(port);

        let state = AppState {
            db: self.db.clone(),
            static_dir: self.static_dir.clone(),
            env_path: self.env_path.clone(),
            ai_api_base: DEFAULT_GEMINI_API_BASE.to_string(),
            ai_job_handles: Arc::new(Mutex::new(HashMap::new())),
        };
        let app = build_router(state);

        let status_arc = self.status.clone();
        tokio::spawn(async move {
            let server = axum::serve(listener, app).with_graceful_shutdown(async {
                let _ = rx.await;
            });
            if let Err(e) = server.await {
                *status_arc.write().await = ServerStatus::Error(format!("Lỗi server: {e}"));
            }
        });

        Ok(())
    }
}

async fn harden_svg_uploads(req: Request, next: Next) -> Response {
    let is_svg = req
        .uri()
        .path()
        .to_ascii_lowercase()
        .ends_with(".svg");
    let mut resp = next.run(req).await;
    if is_svg {
        resp.headers_mut().insert(
            CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
        );
        resp.headers_mut().insert(
            X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
    }
    resp
}

pub fn build_router(state: AppState) -> Router {
    let static_service = ServeDir::new(&state.static_dir);
    let uploads_service = axum::routing::get_service(ServeDir::new(&state.db.upload_dir))
        .layer(middleware::from_fn(harden_svg_uploads));

    Router::new()
        // Auth & Setup
        .route("/setup", get(routes_public::page_setup))
        .route("/api/setup", post(routes_admin::api_setup))
        .route("/admin/login", get(routes_public::page_login))
        .route("/api/login", post(routes_admin::api_login))
        .route("/api/logout", post(routes_admin::api_logout))
        .route("/admin", get(routes_public::page_admin))
        // Admin APIs
        .route("/api/admin/me", get(routes_admin::api_admin_me))
        .route(
            "/api/admin/categories",
            get(routes_admin::admin_list_categories).post(routes_admin::admin_create_category),
        )
        .route(
            "/api/admin/categories/{id}",
            put(routes_admin::admin_update_category).delete(routes_admin::admin_delete_category),
        )
        .route(
            "/api/admin/posts",
            get(routes_admin::admin_list_posts).post(routes_admin::admin_create_post),
        )
        .route(
            "/api/admin/posts/{id}",
            get(routes_admin::admin_get_post)
                .put(routes_admin::admin_update_post)
                .delete(routes_admin::admin_delete_post),
        )
        .route(
            "/api/admin/settings",
            get(routes_admin::admin_get_settings).put(routes_admin::admin_update_settings),
        )
        .route(
            "/api/admin/upload",
            post(routes_admin::admin_upload_image)
                .layer(DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        // Admin AI (Google Gemini & .env Keys)
        .route(
            "/api/admin/ai/keys",
            get(routes_admin::admin_ai_list_keys).delete(routes_admin::admin_ai_clear_keys),
        )
        .route(
            "/api/admin/ai/keys/import",
            post(routes_admin::admin_ai_import_keys),
        )
        .route(
            "/api/admin/ai/keys/{index}",
            delete(routes_admin::admin_ai_delete_key),
        )
        .route("/api/admin/ai/models", get(routes_admin::admin_ai_models))
        .route("/api/admin/ai/test", post(routes_admin::admin_ai_test))
        .route(
            "/api/admin/ai/outline",
            post(routes_admin::admin_ai_outline)
                .layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/admin/ai/write",
            post(routes_admin::admin_ai_write)
                .layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/admin/ai/revise",
            post(routes_admin::admin_ai_revise)
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/api/admin/ai/revise-selection",
            post(routes_admin::admin_ai_revise_selection)
                .layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/admin/ai/meta",
            post(routes_admin::admin_ai_meta)
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/api/admin/ai/jobs",
            get(routes_admin::admin_ai_list_jobs).post(routes_admin::admin_ai_create_job),
        )
        .route(
            "/api/admin/ai/jobs/{id}",
            get(routes_admin::admin_ai_get_job).delete(routes_admin::admin_ai_delete_job),
        )
        .route(
            "/api/admin/ai/jobs/{id}/cancel",
            post(routes_admin::admin_ai_cancel_job),
        )
        // Public APIs
        .route("/api/categories", get(routes_public::api_categories))
        .route("/api/tags", get(routes_public::api_tags))
        .route("/api/posts", get(routes_public::api_posts))
        .route(
            "/api/posts/{category_slug}/{post_slug}",
            get(routes_public::api_post_detail),
        )
        // Static & Uploads
        .nest_service("/static", static_service)
        .nest_service("/uploads", uploads_service)
        // Public Friendly URLs
        .route("/", get(routes_public::page_index))
        .route("/tag/{tag_slug}", get(routes_public::page_index))
        .route("/{category_slug}", get(routes_public::page_index))
        .route("/{category_slug}/{post_slug}", get(routes_public::page_index))
        .layer(CompressionLayer::new())
        .with_state(state)
}
