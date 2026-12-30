use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{ConnectOptions, Connection, Row, SqlitePool};
use tokio::sync::{Mutex, RwLock};

use crate::auth::hash_password;

const MAX_ZIP_DB_BYTES: u64 = 100 * 1024 * 1024;
const MAX_ZIP_UPLOAD_FILE_BYTES: u64 = 15 * 1024 * 1024;
const MAX_ZIP_TOTAL_UPLOAD_BYTES: u64 = 250 * 1024 * 1024;

#[derive(Clone)]
pub struct DbManager {
    inner: Arc<RwLock<SqlitePool>>,
    setup_lock: Arc<Mutex<()>>,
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
            setup_lock: Arc::new(Mutex::new(())),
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

        let _ = sqlx::query(
            "UPDATE ai_jobs
             SET status = 'failed',
                 error_message = 'Máy chủ đã khởi động lại khi tác vụ đang chạy.',
                 updated_at = datetime('now')
             WHERE status = 'running'",
        )
        .execute(&pool)
        .await;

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
                let db_entry = archive
                    .by_name("knowledge.db")
                    .map_err(|_| "File zip không chứa knowledge.db.".to_string())?;
                let mut out = std::fs::File::create(&temp_db)
                    .map_err(|e| format!("Lỗi tạo file tạm: {e}"))?;
                let copied = std::io::copy(&mut db_entry.take(MAX_ZIP_DB_BYTES + 1), &mut out)
                    .map_err(|e| format!("Lỗi giải nén DB: {e}"))?;
                if copied > MAX_ZIP_DB_BYTES {
                    let _ = std::fs::remove_file(&temp_db);
                    return Err("File knowledge.db trong gói sao lưu vượt quá giới hạn dung lượng (100MB).".to_string());
                }
            }

            let res = self.restore_from(&temp_db).await;
            let _ = std::fs::remove_file(&temp_db);
            res?;

            std::fs::create_dir_all(&self.upload_dir).ok();
            let mut total_upload_bytes: u64 = 0;
            for i in 0..archive.len() {
                if let Ok(entry) = archive.by_index(i) {
                    if !entry.is_file() {
                        continue;
                    }
                    let name = entry.name().to_string();
                    if let Some(rel) = name.strip_prefix("uploads/") {
                        if !rel.is_empty() && !rel.contains("..") && !rel.contains('/') && !rel.contains('\\') {
                            let dest_img = self.upload_dir.join(rel);
                            if let Ok(mut out) = std::fs::File::create(&dest_img) {
                                let copied = std::io::copy(
                                    &mut entry.take(MAX_ZIP_UPLOAD_FILE_BYTES + 1),
                                    &mut out,
                                )
                                .unwrap_or(0);
                                total_upload_bytes = total_upload_bytes.saturating_add(copied);
                                if copied > MAX_ZIP_UPLOAD_FILE_BYTES
                                    || total_upload_bytes > MAX_ZIP_TOTAL_UPLOAD_BYTES
                                {
                                    drop(out);
                                    let _ = std::fs::remove_file(&dest_img);
                                    return Err("Tổng dung lượng tệp đính kèm trong file zip vượt quá giới hạn cho phép.".to_string());
                                }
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

    pub async fn setup_initial_admin(
        &self,
        username: &str,
        password: &str,
    ) -> Result<i64, String> {
        let username = username.trim();
        if username.len() < 3 {
            return Err("Tên đăng nhập phải có ít nhất 3 ký tự.".to_string());
        }
        if password.len() < 6 {
            return Err("Mật khẩu phải có ít nhất 6 ký tự.".to_string());
        }

        let _guard = self.setup_lock.lock().await;
        if self.has_admin() {
            return Err("Admin đã được khởi tạo.".to_string());
        }

        let hash = hash_password(password)?;
        let pool = self.pool().await;
        let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

        if count > 0 {
            self.set_has_admin(true);
            return Err("Admin đã được khởi tạo.".to_string());
        }

        let res = sqlx::query("INSERT INTO users (username, password_hash) VALUES (?, ?)")
            .bind(username)
            .bind(&hash)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

        let user_id = res.last_insert_rowid();
        tx.commit().await.map_err(|e| e.to_string())?;
        self.set_has_admin(true);
        Ok(user_id)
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

    /// Batch-load `(name, slug)` tags for a slice of post IDs in a single query (avoids N+1).
    pub async fn load_tags_map_for_posts(
        pool: &SqlitePool,
        post_ids: &[i64],
    ) -> std::collections::HashMap<i64, Vec<(String, String)>> {
        let mut map: std::collections::HashMap<i64, Vec<(String, String)>> =
            std::collections::HashMap::new();
        if post_ids.is_empty() {
            return map;
        }
        let placeholders = vec!["?"; post_ids.len()].join(", ");
        let sql = format!(
            "SELECT pt.post_id, t.name, t.slug
             FROM tags t
             JOIN post_tags pt ON pt.tag_id = t.id
             WHERE pt.post_id IN ({placeholders})
             ORDER BY t.name ASC"
        );
        let mut query = sqlx::query(&sql);
        for &id in post_ids {
            query = query.bind(id);
        }
        if let Ok(rows) = query.fetch_all(pool).await {
            for r in rows {
                let post_id: i64 = r.get("post_id");
                let name: String = r.get("name");
                let slug: String = r.get("slug");
                map.entry(post_id).or_default().push((name, slug));
            }
        }
        map
    }
}
