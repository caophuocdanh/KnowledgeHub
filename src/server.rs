use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use axum::Router;
use tokio::sync::{oneshot, Mutex, RwLock};
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;

use crate::db::DbManager;
use crate::{routes_admin, routes_public};

#[derive(Clone)]
pub struct AppState {
    pub db: DbManager,
    pub static_dir: PathBuf,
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
    shutdown_tx: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    status: Arc<RwLock<ServerStatus>>,
}

impl ServerController {
    pub fn new(db: DbManager, static_dir: PathBuf) -> Self {
        Self {
            db,
            static_dir,
            shutdown_tx: Arc::new(Mutex::new(None)),
            status: Arc::new(RwLock::new(ServerStatus::Starting)),
        }
    }

    pub async fn status(&self) -> ServerStatus {
        self.status.read().await.clone()
    }

    pub async fn start_on_port(&self, port: u16) -> Result<(), String> {
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| {
            let msg = format!("Không thể mở cổng {}: {}", port, e);
            msg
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

pub fn build_router(state: AppState) -> Router {
    let static_service = ServeDir::new(&state.static_dir);
    let uploads_service = ServeDir::new(&state.db.upload_dir);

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
