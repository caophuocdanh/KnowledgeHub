#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod auth;
mod autostart;
mod db;
mod desktop;
mod env_store;
mod routes_admin;
mod routes_public;
mod seed;
mod server;
mod utils;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use single_instance::SingleInstance;

use db::DbManager;
use desktop::DesktopApp;
use server::ServerController;
use utils::{format_http_url, resolve_base_dir, resolve_static_dir};

fn main() {
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let base_dir = resolve_base_dir();
    let data_dir = base_dir.join("data");
    let static_dir = resolve_static_dir();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to create Tokio runtime"),
    );

    let (db, port) = rt.block_on(async {
        let db = DbManager::init(&data_dir)
            .await
            .expect("Failed to initialize SQLite database");
        let port_str = db.get_setting("server_port", "3000").await;
        let port = port_str.parse::<u16>().unwrap_or(3000);
        (db, port)
    });

    // Single-instance check: if already running, open the web app in browser and exit
    let instance = SingleInstance::new("KnowledgeHub_Internal_KB_Lock").ok();
    if let Some(ref inst) = instance {
        if !inst.is_single() {
            let _ = open::that(format_http_url("127.0.0.1", port));
            return;
        }
    }

    let server_ctrl = ServerController::new(db.clone(), static_dir, base_dir.join(".env"));
    let ctrl_clone = server_ctrl.clone();
    rt.spawn(async move {
        let _ = ctrl_clone.start_on_port(port).await;
    });

    let _ = DesktopApp::run(db, server_ctrl, rt, port, start_minimized);
    drop(instance);
}
