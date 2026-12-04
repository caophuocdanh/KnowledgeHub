use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.8-flash";
pub const DEFAULT_GEMINI_IMAGE_MODEL: &str = "gemini-3.1-flash-image-preview";
pub const DEFAULT_GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

static ENV_FILE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn env_lock() -> &'static Mutex<()> {
    ENV_FILE_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct MaskedApiKey {
    pub index: usize,
    pub masked: String,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImportMode {
    Append,
    Replace,
}

fn strip_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn push_tokens_from_segment(segment: &str, out: &mut Vec<String>) {
    for part in segment.split([',', ';']) {
        // Strip optional inline comment after whitespace
        let before_comment = part.split(" #").next().unwrap_or(part);
        let cleaned = strip_quotes(before_comment).trim();
        if cleaned.len() >= 12 && !cleaned.chars().any(char::is_whitespace) {
            out.push(cleaned.to_string());
        }
    }
}

/// Parse pasted API keys or raw `.env` content into normalized, deduplicated keys.
pub fn parse_raw_keys_input(raw: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line_no_export = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        if let Some((var_name, val)) = line_no_export.split_once('=') {
            let name = var_name.trim();
            if name == "GEMINI_API_KEYS" || name == "GEMINI_API_KEY" {
                let val_clean = strip_quotes(val);
                push_tokens_from_segment(val_clean, &mut keys);
            }
        } else {
            push_tokens_from_segment(line_no_export, &mut keys);
        }
    }
    dedup_preserve_order(keys)
}

fn parse_keys_from_env_content(content: &str) -> (Vec<String>, bool) {
    let mut keys = Vec::new();
    let mut has_gemini_var = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line_no_export = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        if let Some((var_name, val)) = line_no_export.split_once('=') {
            let name = var_name.trim();
            if name == "GEMINI_API_KEYS" || name == "GEMINI_API_KEY" {
                has_gemini_var = true;
                let val_clean = strip_quotes(val);
                push_tokens_from_segment(val_clean, &mut keys);
            }
        }
    }
    (dedup_preserve_order(keys), has_gemini_var)
}

/// Read Gemini API keys from the `.env` file, falling back to process env if `.env` has no Gemini vars.
pub async fn load_gemini_keys(env_path: &Path) -> Vec<String> {
    let _guard = env_lock().lock().await;
    load_gemini_keys_unlocked(env_path)
}

fn load_gemini_keys_unlocked(env_path: &Path) -> Vec<String> {
    if let Ok(content) = std::fs::read_to_string(env_path) {
        let (keys, has_var) = parse_keys_from_env_content(&content);
        if has_var || !keys.is_empty() {
            return keys;
        }
    }

    let mut fallback = Vec::new();
    if let Ok(v) = std::env::var("GEMINI_API_KEYS") {
        push_tokens_from_segment(&v, &mut fallback);
    }
    if let Ok(v) = std::env::var("GEMINI_API_KEY") {
        push_tokens_from_segment(&v, &mut fallback);
    }
    dedup_preserve_order(fallback)
}

fn write_keys_to_env_unlocked(env_path: &Path, keys: &[String]) -> Result<(), String> {
    let existing = std::fs::read_to_string(env_path).unwrap_or_default();
    let mut kept_lines: Vec<String> = existing
        .lines()
        .filter(|line| {
            let t = line.trim();
            let no_exp = t.strip_prefix("export ").unwrap_or(t).trim();
            if let Some((name, _)) = no_exp.split_once('=') {
                let n = name.trim();
                n != "GEMINI_API_KEYS" && n != "GEMINI_API_KEY"
            } else {
                true
            }
        })
        .map(str::to_string)
        .collect();

    // Trim trailing empty lines before writing GEMINI_API_KEYS
    while kept_lines.last().is_some_and(|l| l.trim().is_empty()) {
        kept_lines.pop();
    }

    kept_lines.push(format!("GEMINI_API_KEYS={}", keys.join(",")));
    let output = format!("{}\n", kept_lines.join("\n"));

    if let Some(parent) = env_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Không thể tạo thư mục chứa .env: {e}"))?;
        }
    }
    std::fs::write(env_path, output).map_err(|e| format!("Không thể ghi tệp .env: {e}"))?;
    Ok(())
}

/// Import raw API keys or `.env` text and persist to `.env`. Returns `(all_keys, imported_count)`.
pub async fn import_gemini_keys(
    env_path: &Path,
    raw_text: &str,
    mode: ImportMode,
) -> Result<(Vec<String>, usize), String> {
    let parsed = parse_raw_keys_input(raw_text);
    if parsed.is_empty() {
        return Err(
            "Không tìm thấy Gemini API Key hợp lệ nào. Hãy nhập key (tối thiểu 12 ký tự, không khoảng trắng) hoặc chọn tệp .env."
                .to_string(),
        );
    }

    let _guard = env_lock().lock().await;
    let imported_count = parsed.len();
    let final_keys = match mode {
        ImportMode::Replace => parsed,
        ImportMode::Append => {
            let mut merged = load_gemini_keys_unlocked(env_path);
            merged.extend(parsed);
            dedup_preserve_order(merged)
        }
    };

    write_keys_to_env_unlocked(env_path, &final_keys)?;
    Ok((final_keys, imported_count))
}

/// Delete a single key by index, or clear all keys if `index` is `None`.
pub async fn delete_gemini_key(env_path: &Path, index: Option<usize>) -> Result<Vec<String>, String> {
    let _guard = env_lock().lock().await;
    let mut keys = load_gemini_keys_unlocked(env_path);
    match index {
        Some(idx) => {
            if idx >= keys.len() {
                return Err("Vị trí API key cần xóa không tồn tại.".to_string());
            }
            keys.remove(idx);
        }
        None => keys.clear(),
    }
    write_keys_to_env_unlocked(env_path, &keys)?;
    Ok(keys)
}

pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 10 {
        return "****".to_string();
    }
    let prefix: String = chars[..6].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{}...{}", prefix, suffix)
}

pub fn mask_keys(keys: &[String]) -> Vec<MaskedApiKey> {
    keys.iter()
        .enumerate()
        .map(|(index, k)| MaskedApiKey {
            index,
            masked: mask_key(k),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_raw_keys_supports_multiple_formats() {
        let input = r#"
            # Comment line
            PORT=3000
            AIzaSyKeyOne1234567890
            AIzaSyKeyTwo1234567890, AIzaSyKeyThree1234567890
            GEMINI_API_KEY="AIzaSyKeyFour1234567890"
            export GEMINI_API_KEYS='AIzaSyKeyTwo1234567890,AIzaSyKeyFive1234567890'
        "#;
        let parsed = parse_raw_keys_input(input);
        assert_eq!(
            parsed,
            vec![
                "AIzaSyKeyOne1234567890",
                "AIzaSyKeyTwo1234567890",
                "AIzaSyKeyThree1234567890",
                "AIzaSyKeyFour1234567890",
                "AIzaSyKeyFive1234567890",
            ]
        );
    }

    #[test]
    fn test_mask_key() {
        assert_eq!(mask_key("AIzaSyABCDEF123456WXYZ"), "AIzaSy...WXYZ");
        assert_eq!(mask_key("short"), "****");
    }
}
