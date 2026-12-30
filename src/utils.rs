use std::collections::HashSet;
use std::path::PathBuf;

/// Resolve the base directory for data/static files.
/// In development (when Cargo.toml is in cwd), uses cwd.
/// In packaged release, uses the directory containing the .exe so Windows Autostart works from any cwd.
pub fn resolve_base_dir() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("Cargo.toml").exists() {
            return cwd;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn resolve_static_dir() -> PathBuf {
    let base = resolve_base_dir();
    let candidate = base.join("static");
    if candidate.exists() {
        return candidate;
    }
    if let Ok(cwd) = std::env::current_dir() {
        let cwd_static = cwd.join("static");
        if cwd_static.exists() {
            return cwd_static;
        }
    }
    candidate
}

/// Convert Vietnamese/Unicode text into a clean URL-friendly ASCII slug.
pub fn slugify(input: &str) -> String {
    let mut ascii = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ'
            | 'ặ' | 'ẳ' | 'ẵ' | 'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ' | 'Ậ' | 'Ẩ'
            | 'Ẫ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ặ' | 'Ẳ' | 'Ẵ' => 'a',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' | 'È' | 'É' | 'Ẹ'
            | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ' => 'e',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' | 'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ'
            | 'ợ' | 'ở' | 'ỡ' | 'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố' | 'Ộ' | 'Ổ'
            | 'Ỗ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ợ' | 'Ở' | 'Ỡ' => 'o',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' | 'Ù' | 'Ú' | 'Ụ'
            | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ' => 'u',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' | 'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' => 'y',
            'đ' | 'Đ' => 'd',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => '-',
        };
        ascii.push(mapped);
    }

    let mut result = String::with_capacity(ascii.len());
    let mut prev_hyphen = true;
    for ch in ascii.chars() {
        if ch == '-' {
            if !prev_hyphen {
                result.push('-');
                prev_hyphen = true;
            }
        } else {
            result.push(ch);
            prev_hyphen = false;
        }
    }
    if result.ends_with('-') {
        result.pop();
    }
    if result.is_empty() {
        "item".to_string()
    } else {
        result
    }
}

/// Sanitize WYSIWYG HTML output to prevent XSS while preserving rich formatting.
pub fn sanitize_html(html: &str) -> String {
    let mut tags: HashSet<&str> = [
        "h1", "h2", "h3", "h4", "h5", "h6", "p", "br", "hr", "strong", "b", "em", "i", "u",
        "s", "strike", "sub", "sup", "blockquote", "pre", "code", "ul", "ol", "li", "a", "img",
        "table", "thead", "tbody", "tr", "th", "td", "span", "div",
    ]
    .into_iter()
    .collect();
    let _ = &mut tags;

    let mut builder = ammonia::Builder::default();
    builder.tags(tags);
    builder.add_tag_attributes("a", &["href", "title", "target"]);
    builder.add_tag_attributes("img", &["src", "alt", "title", "width", "height"]);
    builder.add_tag_attributes("pre", &["spellcheck"]);
    builder.add_allowed_classes("pre", &["ql-syntax"]);
    builder.add_allowed_classes("p", &["ql-align-center", "ql-align-right", "ql-align-justify"]);
    builder.url_relative(ammonia::UrlRelative::PassThrough);
    builder.clean(html).to_string()
}

/// Escape SQLite LIKE wildcards (`\`, `%`, `_`) for use with `ESCAPE '\'`.
pub fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Format HTTP URL cleanly, omitting `:80` for default HTTP port 80.
pub fn format_http_url(host: &str, port: u16) -> String {
    if port == 80 {
        format!("http://{host}")
    } else {
        format!("http://{host}:{port}")
    }
}

/// Validate server port (1..=65535, explicitly allowing port 80 as well as >= 1024).
pub fn is_valid_server_port(port: u16) -> bool {
    port >= 1
}

/// Generate a square RGBA app icon of the given pixel size (blue rounded square with a crisp white 'K').
pub fn generate_app_icon_rgba_sized(size: u32) -> (Vec<u8>, u32, u32) {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let scale = 32.0 / (size.max(1) as f32);

    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let nx = (x as f32 + 0.5) * scale;
            let ny = (y as f32 + 0.5) * scale;

            let dx = if nx < 6.0 {
                6.0 - nx
            } else if nx > 26.0 {
                nx - 26.0
            } else {
                0.0
            };
            let dy = if ny < 6.0 {
                6.0 - ny
            } else if ny > 26.0 {
                ny - 26.0
            } else {
                0.0
            };

            if dx * dx + dy * dy > 36.0 {
                rgba[idx + 3] = 0;
                continue;
            }

            let is_k_stem = (9.0..=12.8).contains(&nx) && (7.0..=25.0).contains(&ny);
            let is_k_upper = nx >= 12.5
                && nx <= 23.0
                && ny >= 7.0
                && ny <= 16.5
                && (nx + ny >= 27.0 && nx + ny <= 31.5);
            let is_k_lower = nx >= 12.5
                && nx <= 23.0
                && ny >= 15.0
                && ny <= 25.0
                && ((nx - ny).abs() <= 2.3);

            if is_k_stem || is_k_upper || is_k_lower {
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = 255;
            } else {
                rgba[idx] = 37;
                rgba[idx + 1] = 99;
                rgba[idx + 2] = 235;
                rgba[idx + 3] = 255;
            }
        }
    }

    (rgba, size, size)
}

/// Generate a 32x32 RGBA app icon (blue rounded square with a crisp white 'K' / book mark).
pub fn generate_app_icon_rgba() -> (Vec<u8>, u32, u32) {
    generate_app_icon_rgba_sized(32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slugify_vietnamese() {
        assert_eq!(slugify("Hướng dẫn cài đặt VPN"), "huong-dan-cai-dat-vpn");
        assert_eq!(slugify("  Đánh giá & Tổng hợp! "), "danh-gia-tong-hop");
        assert_eq!(slugify("SQLite3_Setup"), "sqlite3-setup");
    }

    #[test]
    fn test_sanitize_html_strips_xss() {
        let dirty = r#"<p>Hello</p><script>alert(1)</script><img src="/uploads/a.png" onerror="alert(2)">"#;
        let clean = sanitize_html(dirty);
        assert!(!clean.contains("<script>"));
        assert!(!clean.contains("onerror"));
        assert!(clean.contains(r#"<img src="/uploads/a.png">"#));
    }

    #[test]
    fn test_port_80_and_url_formatting() {
        assert!(!is_valid_server_port(0));
        assert!(is_valid_server_port(80));
        assert!(is_valid_server_port(3000));
        assert!(is_valid_server_port(65535));

        assert_eq!(format_http_url("127.0.0.1", 80), "http://127.0.0.1");
        assert_eq!(format_http_url("192.168.1.10", 80), "http://192.168.1.10");
        assert_eq!(format_http_url("127.0.0.1", 3000), "http://127.0.0.1:3000");
    }

    #[test]
    fn test_escape_like_wildcards() {
        assert_eq!(escape_like("100%_test\\a"), r"100\%\_test\\a");
    }

    #[test]
    fn test_generate_app_icon_rgba_sizes() {
        let (icon16, w16, h16) = generate_app_icon_rgba_sized(16);
        assert_eq!((w16, h16), (16, 16));
        assert_eq!(icon16.len(), 16 * 16 * 4);

        let (icon32, w32, h32) = generate_app_icon_rgba();
        assert_eq!((w32, h32), (32, 32));
        assert_eq!(icon32.len(), 32 * 32 * 4);
    }
}
