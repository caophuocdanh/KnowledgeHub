use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{ConnectOptions, Connection, Row, SqlitePool};
use tokio::sync::RwLock;

use crate::auth::hash_password;

#[derive(Clone)]
pub struct DbManager {
    inner: Arc<RwLock<SqlitePool>>,
    pub db_path: PathBuf,
    pub upload_dir: PathBuf,
    pub has_admin: Arc<AtomicBool>,
}

#[derive(Clone, Debug, Default)]
pub struct DbStats {
    pub db_size_bytes: u64,
    pub category_count: i64,
    pub post_count: i64,
    pub admin_usernames: Vec<String>,
}

impl DbManager {
    pub async fn init(data_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|e| format!("Không thể tạo thư mục data: {e}"))?;
        let upload_dir = data_dir.join("uploads");
        std::fs::create_dir_all(&upload_dir)
            .map_err(|e| format!("Không thể tạo thư mục uploads: {e}"))?;

        let db_path = data_dir.join("knowledge.db");
        let pool = Self::connect_and_migrate(&db_path).await?;
        #[cfg(not(test))]
        crate::seed::seed_sample_data_if_empty(&pool, &upload_dir).await;

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&pool)
            .await
            .map_err(|e| format!("Lỗi kiểm tra bảng users: {e}"))?;

        Ok(Self {
            inner: Arc::new(RwLock::new(pool)),
            db_path,
            upload_dir,
            has_admin: Arc::new(AtomicBool::new(count > 0)),
        })
    }

    async fn connect_and_migrate(db_path: &Path) -> Result<SqlitePool, String> {
        let opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .map_err(|e| format!("Không thể kết nối SQLite: {e}"))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| format!("Lỗi chạy migration: {e}"))?;

        Ok(pool)
    }

    pub async fn pool(&self) -> SqlitePool {
        self.inner.read().await.clone()
    }

    pub fn has_admin(&self) -> bool {
        self.has_admin.load(Ordering::Relaxed)
    }

    pub fn set_has_admin(&self, val: bool) {
        self.has_admin.store(val, Ordering::Relaxed);
    }

    pub async fn get_stats(&self) -> Result<DbStats, String> {
        let pool = self.pool().await;
        let db_size_bytes = std::fs::metadata(&self.db_path).map(|m| m.len()).unwrap_or(0);
        let category_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories")
            .fetch_one(&pool)
            .await
            .unwrap_or(0);
        let post_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts")
            .fetch_one(&pool)
            .await
            .unwrap_or(0);
        let rows = sqlx::query("SELECT username FROM users ORDER BY id ASC")
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
        let admin_usernames = rows
            .into_iter()
            .filter_map(|r| r.try_get::<String, _>("username").ok())
            .collect();

        Ok(DbStats {
            db_size_bytes,
            category_count,
            post_count,
            admin_usernames,
        })
    }

    pub async fn backup_to(&self, dest: &Path) -> Result<(), String> {
        if dest.exists() {
            std::fs::remove_file(dest)
                .map_err(|e| format!("Không thể ghi đè file đích: {e}"))?;
        }
        let pool = self.pool().await;
        let dest_str = dest
            .to_str()
            .ok_or_else(|| "Đường dẫn không hợp lệ".to_string())?;
        sqlx::query("VACUUM INTO ?")
            .bind(dest_str)
            .execute(&pool)
            .await
            .map_err(|e| format!("Lỗi sao lưu DB: {e}"))?;
        Ok(())
    }

    pub async fn backup_zip_to(&self, dest: &Path) -> Result<(), String> {
        let temp_db = std::env::temp_dir().join(format!("kh_backup_{}.db", uuid::Uuid::new_v4()));
        self.backup_to(&temp_db).await?;

        let file = std::fs::File::create(dest)
            .map_err(|e| format!("Không thể tạo file zip: {e}"))?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("knowledge.db", options)
            .map_err(|e| format!("Lỗi ghi zip: {e}"))?;
        let db_bytes = std::fs::read(&temp_db)
            .map_err(|e| format!("Lỗi đọc DB tạm: {e}"))?;
        use std::io::Write;
        zip.write_all(&db_bytes)
            .map_err(|e| format!("Lỗi nén DB: {e}"))?;
        let _ = std::fs::remove_file(&temp_db);

        if let Ok(entries) = std::fs::read_dir(&self.upload_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if let Ok(bytes) = std::fs::read(&path) {
                            let zip_path = format!("uploads/{}", name);
                            if zip.start_file(&zip_path, options).is_ok() {
                                let _ = zip.write_all(&bytes);
                            }
                        }
                    }
                }
            }
        }

        zip.finish().map_err(|e| format!("Lỗi hoàn tất zip: {e}"))?;
        Ok(())
    }

    pub async fn restore_any_from(&self, src: &Path) -> Result<(), String> {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if ext == "zip" {
            let file = std::fs::File::open(src)
                .map_err(|e| format!("Không thể mở file zip: {e}"))?;
            let mut archive = zip::ZipArchive::new(file)
                .map_err(|e| format!("File zip không hợp lệ: {e}"))?;

            let temp_db =
                std::env::temp_dir().join(format!("kh_restore_{}.db", uuid::Uuid::new_v4()));
            {
                let mut db_entry = archive
                    .by_name("knowledge.db")
                    .map_err(|_| "File zip không chứa knowledge.db.".to_string())?;
                let mut out = std::fs::File::create(&temp_db)
                    .map_err(|e| format!("Lỗi tạo file tạm: {e}"))?;
                std::io::copy(&mut db_entry, &mut out)
                    .map_err(|e| format!("Lỗi giải nén DB: {e}"))?;
            }

            let res = self.restore_from(&temp_db).await;
            let _ = std::fs::remove_file(&temp_db);
            res?;

            std::fs::create_dir_all(&self.upload_dir).ok();
            for i in 0..archive.len() {
                if let Ok(mut entry) = archive.by_index(i) {
                    let name = entry.name().to_string();
                    if let Some(rel) = name.strip_prefix("uploads/") {
                        if !rel.is_empty() && !rel.contains("..") && !rel.contains('/') && !rel.contains('\\') {
                            let dest_img = self.upload_dir.join(rel);
                            if let Ok(mut out) = std::fs::File::create(&dest_img) {
                                let _ = std::io::copy(&mut entry, &mut out);
                            }
                        }
                    }
                }
            }
            Ok(())
        } else {
            self.restore_from(src).await
        }
    }

    pub async fn restore_from(&self, src: &Path) -> Result<(), String> {
        // Validate source SQLite file first
        let check_opts = SqliteConnectOptions::new()
            .filename(src)
            .create_if_missing(false)
            .read_only(true);
        let mut conn = check_opts
            .connect()
            .await
            .map_err(|e| format!("File không phải SQLite hợp lệ: {e}"))?;

        let has_posts: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='posts'",
        )
        .fetch_one(&mut conn)
        .await
        .map_err(|e| format!("Không thể kiểm tra cấu trúc DB: {e}"))?;
        let _ = conn.close().await;

        if has_posts == 0 {
            return Err("File DB không chứa bảng dữ liệu của KnowledgeHub.".to_string());
        }

        // Lock pool exclusively, close old handles, replace file, reopen
        let mut guard = self.inner.write().await;
        guard.close().await;

        let wal_path = self.db_path.with_extension("db-wal");
        let shm_path = self.db_path.with_extension("db-shm");
        let _ = std::fs::remove_file(&wal_path);
        let _ = std::fs::remove_file(&shm_path);

        std::fs::copy(src, &self.db_path)
            .map_err(|e| format!("Không thể chép file DB: {e}"))?;

        let new_pool = Self::connect_and_migrate(&self.db_path).await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&new_pool)
            .await
            .unwrap_or(0);
        self.set_has_admin(count > 0);
        *guard = new_pool;
        Ok(())
    }

    pub async fn create_or_update_admin(
        &self,
        username: &str,
        password: &str,
    ) -> Result<(), String> {
        let username = username.trim();
        if username.len() < 3 {
            return Err("Tên đăng nhập phải có ít nhất 3 ký tự.".to_string());
        }
        if password.len() < 6 {
            return Err("Mật khẩu phải có ít nhất 6 ký tự.".to_string());
        }
        let hash = hash_password(password)?;
        let pool = self.pool().await;

        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE username = ?")
            .bind(username)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        if exists > 0 {
            sqlx::query("UPDATE users SET password_hash = ? WHERE username = ?")
                .bind(&hash)
                .bind(username)
                .execute(&pool)
                .await
                .map_err(|e| e.to_string())?;
            // Invalidate old sessions when password changes
            let _ = sqlx::query(
                "DELETE FROM sessions WHERE user_id = (SELECT id FROM users WHERE username = ?)",
            )
            .bind(username)
            .execute(&pool)
            .await;
        } else {
            sqlx::query("INSERT INTO users (username, password_hash) VALUES (?, ?)")
                .bind(username)
                .bind(&hash)
                .execute(&pool)
                .await
                .map_err(|e| e.to_string())?;
            self.set_has_admin(true);
        }
        Ok(())
    }

    pub async fn get_setting(&self, key: &str, default: &str) -> String {
        let pool = self.pool().await;
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| default.to_string())
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let pool = self.pool().await;
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
