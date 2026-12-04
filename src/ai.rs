use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::http::StatusCode;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::env_store::{mask_key, DEFAULT_GEMINI_IMAGE_MODEL, DEFAULT_GEMINI_MODEL};
use crate::utils::sanitize_html;

const MAX_VISION_IMAGES: usize = 6;
const MAX_TOTAL_IMAGES: usize = 20;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_HTML_INPUT_CHARS: usize = 40_000;
const MAX_AI_GENERATED_IMAGES: usize = 5;

fn default_true() -> bool {
    true
}

fn default_max_images() -> usize {
    3
}

fn default_aspect_ratio() -> String {
    "16:9".to_string()
}

#[derive(Deserialize, Clone, Debug)]
pub struct AiImageInput {
    pub url: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default = "default_true")]
    pub use_vision: bool,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GenerateMode {
    Topic,
    NotesAndImages,
}

#[derive(Deserialize, Debug)]
pub struct AiGenerateRequest {
    pub mode: GenerateMode,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub category_name: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub length: String,
    #[serde(default)]
    pub images: Vec<AiImageInput>,
    #[serde(default = "default_true")]
    pub use_web_search: bool,
    #[serde(default = "default_true")]
    pub auto_generate_images: bool,
    #[serde(default = "default_max_images")]
    pub max_generated_images: usize,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssistAction {
    Rewrite,
    Continue,
    Expand,
    FixGrammar,
    SummarizeMeta,
}

#[derive(Deserialize, Debug)]
pub struct AiAssistRequest {
    pub action: AssistAction,
    #[serde(default)]
    pub current_title: String,
    #[serde(default)]
    pub current_html: String,
    #[serde(default)]
    pub instruction: String,
    #[serde(default)]
    pub images: Vec<AiImageInput>,
    #[serde(default)]
    pub use_web_search: bool,
}

#[derive(Deserialize, Debug)]
pub struct AiGenerateImageRequest {
    pub prompt: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default = "default_aspect_ratio")]
    pub aspect_ratio: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AiSourceRef {
    pub title: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AiGeneratedImageInfo {
    pub url: String,
    pub caption: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AiArticleOutput {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub content_html: String,
    pub model_used: String,
    #[serde(default)]
    pub sources: Vec<AiSourceRef>,
    #[serde(default)]
    pub search_queries: Vec<String>,
    #[serde(default)]
    pub generated_images: Vec<AiGeneratedImageInfo>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Serialize, Debug, Clone)]
pub struct AiModelInfo {
    pub id: String,
    pub display_name: String,
    pub is_recommended: bool,
}

#[derive(Serialize, Debug, Clone)]
pub struct AiModelsResponse {
    pub models: Vec<AiModelInfo>,
    pub image_models: Vec<AiModelInfo>,
    pub from_live_api: bool,
    pub note: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct AiKeyTestItem {
    pub index: usize,
    pub masked: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct AiTestResponse {
    pub ok: bool,
    pub key_count: usize,
    pub results: Vec<AiKeyTestItem>,
    pub models: Vec<AiModelInfo>,
    pub image_models: Vec<AiModelInfo>,
}

#[derive(Deserialize)]
struct GeminiImageSuggestion {
    #[serde(default)]
    placeholder: String,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    caption: String,
    #[serde(default = "default_aspect_ratio")]
    aspect_ratio: String,
}

#[derive(Deserialize)]
struct GeminiRawArticle {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    content_html: String,
    #[serde(default)]
    image_suggestions: Vec<GeminiImageSuggestion>,
}

pub fn recommended_default_models() -> Vec<AiModelInfo> {
    vec![
        AiModelInfo {
            id: "gemini-3.8-flash".to_string(),
            display_name: "Gemini 3.8 Flash (Khuyên dùng - Nhanh & ổn định)".to_string(),
            is_recommended: true,
        },
        AiModelInfo {
            id: "gemini-4-hydrogen".to_string(),
            display_name: "Gemini 4 Hydrogen (Mới nhất - Cân bằng)".to_string(),
            is_recommended: true,
        },
        AiModelInfo {
            id: "gemini-4-neon".to_string(),
            display_name: "Gemini 4 Neon (Tốc độ cao)".to_string(),
            is_recommended: true,
        },
        AiModelInfo {
            id: "gemini-4-argon".to_string(),
            display_name: "Gemini 4 Argon (Lập luận sâu)".to_string(),
            is_recommended: false,
        },
        AiModelInfo {
            id: "gemini-3.5-flash-lite".to_string(),
            display_name: "Gemini 3.5 Flash Lite (Siêu nhẹ)".to_string(),
            is_recommended: false,
        },
    ]
}

pub const SVG_DIAGRAM_IMAGE_MODE: &str = "svg-diagram";

pub fn recommended_default_image_models() -> Vec<AiModelInfo> {
    vec![
        AiModelInfo {
            id: "gemini-3.1-flash-image-preview".to_string(),
            display_name: "Gemini 3.1 Flash Image Preview (Ảnh AI — tự fallback SVG nếu limit=0)".to_string(),
            is_recommended: true,
        },
        AiModelInfo {
            id: "gemini-3-pro-image-preview".to_string(),
            display_name: "Gemini 3 Pro Image Preview (Chi tiết cao — cần Billing)".to_string(),
            is_recommended: false,
        },
        AiModelInfo {
            id: "gemini-2.5-flash-image".to_string(),
            display_name: "Gemini 2.5 Flash Image (Tự fallback SVG nếu limit=0)".to_string(),
            is_recommended: false,
        },
        AiModelInfo {
            id: SVG_DIAGRAM_IMAGE_MODE.to_string(),
            display_name: "Vẽ Sơ đồ / Infographic SVG (Chạy 100% Free Tier, không tốn quota ảnh)".to_string(),
            is_recommended: true,
        },
    ]
}

fn build_http_client() -> Result<reqwest::Client, (StatusCode, String)> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Không thể khởi tạo HTTP client: {e}"),
            )
        })
}

fn resolve_upload_file(upload_dir: &Path, url: &str) -> Result<(PathBuf, String), (StatusCode, String)> {
    let trimmed = url.trim();
    let filename = trimmed.strip_prefix("/uploads/").ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("Đường dẫn ảnh không hợp lệ (chỉ chấp nhận /uploads/...): {trimmed}"),
        )
    })?;

    if filename.is_empty()
        || filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Tên tệp ảnh không hợp lệ: {trimmed}"),
        ));
    }

    let full_path = upload_dir.join(filename);
    if !full_path.is_file() {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Không tìm thấy tệp ảnh đã upload: {trimmed}"),
        ));
    }

    Ok((full_path, filename.to_string()))
}

fn raster_mime_from_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn ext_from_mime(mime: &str) -> &'static str {
    let lower = mime.to_ascii_lowercase();
    if lower.contains("jpeg") || lower.contains("jpg") {
        "jpg"
    } else if lower.contains("webp") {
        "webp"
    } else if lower.contains("gif") {
        "gif"
    } else {
        "png"
    }
}

struct PreparedImages {
    prompt_summary: String,
    vision_parts: Vec<Value>,
}

fn prepare_image_parts(
    upload_dir: &Path,
    images: &[AiImageInput],
) -> Result<PreparedImages, (StatusCode, String)> {
    if images.len() > MAX_TOTAL_IMAGES {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Chỉ hỗ trợ tối đa {MAX_TOTAL_IMAGES} hình ảnh mỗi lần tạo bài."),
        ));
    }

    let mut summary_lines = Vec::new();
    let mut vision_parts = Vec::new();
    let mut vision_count = 0usize;

    for (idx, img) in images.iter().enumerate() {
        let (path, filename) = resolve_upload_file(upload_dir, &img.url)?;
        let ext = Path::new(&filename)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let caption_clean = img.caption.trim();
        let mut vision_note = "không dùng Vision";

        if img.use_vision {
            if let Some(mime) = raster_mime_from_ext(&ext) {
                if vision_count < MAX_VISION_IMAGES {
                    let meta = std::fs::metadata(&path).map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("Không thể đọc thông tin ảnh {}: {e}", img.url),
                        )
                    })?;
                    if meta.len() > MAX_IMAGE_BYTES {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            format!("Ảnh {} vượt quá giới hạn 8MB cho Vision.", img.url),
                        ));
                    }
                    let bytes = std::fs::read(&path).map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("Lỗi đọc file ảnh {}: {e}", img.url),
                        )
                    })?;
                    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                    vision_parts.push(json!({
                        "text": format!("Đây là [ẢNH {}] (URL nội bộ: {}, Chú thích admin: {}):", idx + 1, img.url.trim(), if caption_clean.is_empty() { "Không có" } else { caption_clean })
                    }));
                    vision_parts.push(json!({
                        "inlineData": {
                            "mimeType": mime,
                            "data": b64
                        }
                    }));
                    vision_count += 1;
                    vision_note = "đã đính kèm ảnh để Gemini Vision phân tích trực tiếp";
                } else {
                    vision_note = "vượt quá 6 ảnh Vision nên chỉ dùng chú thích";
                }
            } else {
                vision_note = "ảnh vector SVG, dùng qua URL & chú thích";
            }
        }

        summary_lines.push(format!(
            "- [ẢNH {}] URL bắt buộc dùng trong thẻ img: `{}` | Chú thích: {} ({})",
            idx + 1,
            img.url.trim(),
            if caption_clean.is_empty() {
                "Admin không nhập chú thích — hãy tự mô tả dựa theo nội dung ảnh nếu đã Vision"
            } else {
                caption_clean
            },
            vision_note
        ));
    }

    Ok(PreparedImages {
        prompt_summary: summary_lines.join("\n"),
        vision_parts,
    })
}

fn style_instruction(style: &str) -> &'static str {
    match style {
        "sop" => "Viết theo cấu trúc Quy trình / Hướng dẫn từng bước (SOP): Mục tiêu, Điều kiện chuẩn bị, Các bước thực hiện đánh số rõ ràng, Lưu ý quan trọng.",
        "announcement" => "Viết theo cấu trúc Thông báo nội bộ: Tóm tắt nội dung chính, Thời gian/Phạm vi áp dụng, Hành động cần thực hiện, Đầu mối liên hệ.",
        "faq" => "Viết theo dạng Hỏi & Đáp (FAQ): Phân nhóm câu hỏi thường gặp bằng <h2>/<h3> và câu trả lời ngắn gọn, thực tế.",
        "knowledge" => "Viết theo dạng Tài liệu tổng hợp kiến thức: Khái niệm, Nguyên lý/Cấu trúc, Ví dụ minh họa, Kinh nghiệm áp dụng.",
        _ => "Tự động chọn bố cục tài liệu nội bộ khoa học, mạch lạc và dễ tra cứu nhất.",
    }
}

fn length_instruction(length: &str) -> &'static str {
    match length {
        "short" => "Độ dài ngắn gọn, súc tích (khoảng 300-500 từ), đi thẳng vào trọng tâm.",
        "detailed" => "Độ dài chi tiết, đầy đủ (khoảng 900-1500 từ), giải thích cặn kẽ các bước và lưu ý.",
        _ => "Độ dài tiêu chuẩn vừa phải (khoảng 550-900 từ), cân bằng giữa đầy đủ và dễ đọc.",
    }
}

fn build_system_prompt(system_tone: &str, max_generated_images: usize) -> String {
    let tone = if system_tone.trim().is_empty() {
        "Chuyên nghiệp, rõ ràng, thân thiện, chuẩn mực cho tài liệu nội bộ văn phòng tiếng Việt."
    } else {
        system_tone.trim()
    };

    let mut prompt = format!(
        "Bạn là biên tập viên tài liệu nội bộ chuyên nghiệp của hệ thống KnowledgeHub.\n\
         Giọng văn mặc định: {tone}\n\
         Quy tắc bắt buộc:\n\
         1. Luôn viết bằng tiếng Việt tự nhiên, mạch lạc, chính xác về mặt kiến thức và ngữ pháp.\n\
         2. Chỉ trả về JSON hợp lệ khớp chính xác schema được yêu cầu.\n\
         3. Trường `content_html` chỉ sử dụng các thẻ HTML sạch tương thích tốt với trình soạn thảo Quill 2.0: \
            <h2>, <h3>, <p>, <strong>, <em>, <ul>, <ol>, <li>, <blockquote>, <pre><code>...</code></pre>, <hr>, <a>, <img>.\n\
         4. KHÔNG dùng thẻ <h1> (vì tiêu đề bài viết hiển thị riêng), KHÔNG dùng <script>, <style>, inline CSS phức tạp hoặc <figure>.\n\
         5. Khi chèn hình ảnh Admin cung cấp sẵn, BẮT BUỘC giữ nguyên chính xác thuộc tính src=\"/uploads/...\" dưới dạng: \
            <p><img src=\"/uploads/...\" alt=\"Mô tả ảnh\"></p> và có thể thêm dòng chú thích <p><em>Chú thích: ...</em></p>. Không tự bịa đường dẫn URL ảnh.\n\
         6. Trường `tags` gồm 2 đến 5 từ khóa ngắn gọn, không chứa ký tự #."
    );

    if max_generated_images > 0 {
        prompt.push_str(&format!(
            "\n7. CHẾ ĐỘ TẠO ẢNH MINH HỌA TỰ ĐỘNG (tối đa {max_generated_images} ảnh):\n\
             - Hãy chia bài viết thành các mục <h2> rõ ràng.\n\
             - Tại tối đa {max_generated_images} mục quan trọng nhất cần hình minh họa trực quan, đặt một thẻ đoạn văn riêng chứa đúng mã đánh dấu: <p>[[AI_IMG_1]]</p>, <p>[[AI_IMG_2]]</p>... ở ngay dưới tiêu đề mục hoặc sau đoạn giải thích chính của mục đó.\n\
             - Trong mảng `image_suggestions`, cung cấp danh sách tương ứng với đúng các mã `[[AI_IMG_1]]`... đã đặt:\n\
               * `placeholder`: ví dụ `[[AI_IMG_1]]`\n\
               * `prompt`: mô tả chi tiết bằng tiếng Anh để AI vẽ ảnh minh họa chuyên nghiệp, rõ nét, phong cách editorial/clean infographic hoặc ảnh minh họa hiện đại, tránh yêu cầu vẽ chữ dài khó đọc.\n\
               * `caption`: chú thích tiếng Việt ngắn gọn giải thích nội dung ảnh cho người đọc.\n\
               * `aspect_ratio`: chọn một trong các giá trị `16:9`, `4:3`, `1:1`."
        ));
    }

    prompt
}

fn build_response_schema(include_image_suggestions: bool) -> Value {
    if include_image_suggestions {
        json!({
            "type": "OBJECT",
            "properties": {
                "title": { "type": "STRING" },
                "description": { "type": "STRING" },
                "tags": {
                    "type": "ARRAY",
                    "items": { "type": "STRING" }
                },
                "content_html": { "type": "STRING" },
                "image_suggestions": {
                    "type": "ARRAY",
                    "items": {
                        "type": "OBJECT",
                        "properties": {
                            "placeholder": { "type": "STRING" },
                            "prompt": { "type": "STRING" },
                            "caption": { "type": "STRING" },
                            "aspect_ratio": { "type": "STRING" }
                        },
                        "required": ["placeholder", "prompt", "caption"]
                    }
                }
            },
            "required": ["title", "description", "tags", "content_html", "image_suggestions"]
        })
    } else {
        json!({
            "type": "OBJECT",
            "properties": {
                "title": { "type": "STRING" },
                "description": { "type": "STRING" },
                "tags": {
                    "type": "ARRAY",
                    "items": { "type": "STRING" }
                },
                "content_html": { "type": "STRING" }
            },
            "required": ["title", "description", "tags", "content_html"]
        })
    }
}

fn extract_text_from_gemini_response(resp_json: &Value) -> Result<String, String> {
    if let Some(candidates) = resp_json.get("candidates").and_then(|c| c.as_array()) {
        for cand in candidates {
            if let Some(parts) = cand
                .get("content")
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.as_array())
            {
                let mut combined = String::new();
                for part in parts {
                    if let Some(txt) = part.get("text").and_then(|t| t.as_str()) {
                        combined.push_str(txt);
                    }
                }
                if !combined.trim().is_empty() {
                    return Ok(combined);
                }
            }
            if let Some(reason) = cand.get("finishReason").and_then(|r| r.as_str()) {
                if reason != "STOP" {
                    return Err(format!("Gemini dừng sinh nội dung với lý do: {reason}"));
                }
            }
        }
    }

    if let Some(block) = resp_json
        .get("promptFeedback")
        .and_then(|p| p.get("blockReason"))
        .and_then(|b| b.as_str())
    {
        return Err(format!("Yêu cầu bị bộ lọc an toàn của Gemini từ chối: {block}"));
    }

    Err("Gemini không trả về nội dung văn bản hợp lệ.".to_string())
}

fn extract_grounding_metadata(resp_json: &Value) -> (Vec<String>, Vec<AiSourceRef>) {
    let mut queries = Vec::new();
    let mut seen_queries = HashSet::new();
    let mut sources = Vec::new();
    let mut seen_urls = HashSet::new();

    if let Some(candidates) = resp_json.get("candidates").and_then(|c| c.as_array()) {
        for cand in candidates {
            let Some(gm) = cand.get("groundingMetadata") else {
                continue;
            };
            if let Some(q_arr) = gm.get("webSearchQueries").and_then(|v| v.as_array()) {
                for q in q_arr {
                    if let Some(qs) = q.as_str() {
                        let clean = qs.trim();
                        if !clean.is_empty() && seen_queries.insert(clean.to_string()) {
                            queries.push(clean.to_string());
                        }
                    }
                }
            }
            if let Some(chunks) = gm.get("groundingChunks").and_then(|v| v.as_array()) {
                for chunk in chunks {
                    let Some(web) = chunk.get("web") else {
                        continue;
                    };
                    let url = web.get("uri").and_then(|u| u.as_str()).unwrap_or("").trim();
                    if !(url.starts_with("http://") || url.starts_with("https://")) {
                        continue;
                    }
                    if !seen_urls.insert(url.to_string()) {
                        continue;
                    }
                    let title = web
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or(url)
                        .trim()
                        .to_string();
                    sources.push(AiSourceRef {
                        title: if title.is_empty() {
                            url.to_string()
                        } else {
                            title
                        },
                        url: url.to_string(),
                    });
                }
            }
        }
    }

    (queries, sources)
}

fn parse_gemini_article_json(raw_text: &str) -> Result<GeminiRawArticle, String> {
    let trimmed = raw_text.trim();
    if let Ok(parsed) = serde_json::from_str::<GeminiRawArticle>(trimmed) {
        return Ok(parsed);
    }

    let no_fence = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);

    if let Ok(parsed) = serde_json::from_str::<GeminiRawArticle>(no_fence) {
        return Ok(parsed);
    }

    if let (Some(start), Some(end)) = (no_fence.find('{'), no_fence.rfind('}')) {
        if start < end {
            if let Ok(parsed) = serde_json::from_str::<GeminiRawArticle>(&no_fence[start..=end]) {
                return Ok(parsed);
            }
        }
    }

    Err("Không thể phân tích dữ liệu JSON từ Gemini trả về.".to_string())
}

fn escape_html_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn strip_ai_image_markers(html: &str) -> String {
    let mut out = html.to_string();
    for i in 1..=10 {
        let marker = format!("[[AI_IMG_{i}]]");
        let p_marker = format!("<p>{marker}</p>");
        out = out.replace(&p_marker, "");
        out = out.replace(&marker, "");
    }
    out
}

fn sanitize_article_output(
    raw: GeminiRawArticle,
    model_used: String,
    sources: Vec<AiSourceRef>,
    search_queries: Vec<String>,
    generated_images: Vec<AiGeneratedImageInfo>,
    warnings: Vec<String>,
) -> AiArticleOutput {
    let mut seen = HashSet::new();
    let tags: Vec<String> = raw
        .tags
        .into_iter()
        .map(|t| t.trim().trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty() && seen.insert(t.to_lowercase()))
        .take(8)
        .collect();

    let cleaned_markers = strip_ai_image_markers(raw.content_html.trim());

    AiArticleOutput {
        title: raw.title.trim().to_string(),
        description: raw.description.trim().to_string(),
        tags,
        content_html: sanitize_html(&cleaned_markers),
        model_used,
        sources,
        search_queries,
        generated_images,
        warnings,
    }
}

const TEXT_FALLBACK_CANDIDATES: &[&str] = &[
    "gemini-3.8-flash",
    "gemini-4-neon",
    "gemini-3.5-flash-lite",
    "gemini-2.5-flash",
];

fn should_failover_key(status: StatusCode, body_text: &str) -> bool {
    if matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS
            | StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::BAD_GATEWAY
            | StatusCode::GATEWAY_TIMEOUT
            | StatusCode::INTERNAL_SERVER_ERROR
    ) {
        return true;
    }
    if status == StatusCode::BAD_REQUEST {
        let lower = body_text.to_ascii_lowercase();
        return lower.contains("api_key_invalid")
            || lower.contains("api key not valid")
            || lower.contains("quota")
            || lower.contains("rate limit");
    }
    false
}

fn is_model_fallback_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::TOO_MANY_REQUESTS
            | StatusCode::NOT_FOUND
            | StatusCode::BAD_GATEWAY
            | StatusCode::GATEWAY_TIMEOUT
            | StatusCode::INTERNAL_SERVER_ERROR
    )
}

fn is_tool_json_conflict_error(status: StatusCode, msg: &str) -> bool {
    if status != StatusCode::BAD_REQUEST {
        return false;
    }
    let lower = msg.to_ascii_lowercase();
    lower.contains("tool")
        || lower.contains("search")
        || lower.contains("response_mime_type")
        || lower.contains("response_schema")
        || lower.contains("json")
}

fn parse_gemini_error_message(body_text: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(body_text) {
        if let Some(msg) = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return msg.to_string();
        }
    }
    body_text.chars().take(240).collect()
}

async fn call_gemini_with_failover(
    api_base: &str,
    model: &str,
    keys: &[String],
    request_body: &Value,
) -> Result<Value, (StatusCode, String)> {
    if keys.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Chưa có Gemini API Key nào được cấu hình trong tệp .env. Hãy vào tab Cài đặt để import API Key."
                .to_string(),
        ));
    }

    let client = build_http_client()?;
    let base = api_base.trim_end_matches('/');
    let model_clean = model.trim().trim_start_matches("models/");
    let model_final = if model_clean.is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        model_clean
    };
    let endpoint = format!("{base}/models/{model_final}:generateContent");

    let mut attempt_errors = Vec::new();

    for (idx, key) in keys.iter().enumerate() {
        let resp = client
            .post(&endpoint)
            .header("x-goog-api-key", key)
            .json(request_body)
            .send()
            .await;

        match resp {
            Ok(r) => {
                let status = r.status();
                let text = r.text().await.unwrap_or_default();
                if status.is_success() {
                    let parsed: Value = serde_json::from_str(&text).map_err(|e| {
                        (
                            StatusCode::BAD_GATEWAY,
                            format!("Phản hồi từ Gemini không phải JSON hợp lệ: {e}"),
                        )
                    })?;
                    return Ok(parsed);
                }

                let err_detail = parse_gemini_error_message(&text);
                if should_failover_key(status, &text) && idx + 1 < keys.len() {
                    attempt_errors.push(format!(
                        "Key #{} ({}): HTTP {} - {}",
                        idx + 1,
                        mask_key(key),
                        status.as_u16(),
                        err_detail
                    ));
                    continue;
                }

                attempt_errors.push(format!(
                    "Key #{} ({}): HTTP {} - {}",
                    idx + 1,
                    mask_key(key),
                    status.as_u16(),
                    err_detail
                ));
                let out_status = if matches!(
                    status,
                    StatusCode::TOO_MANY_REQUESTS
                        | StatusCode::SERVICE_UNAVAILABLE
                        | StatusCode::NOT_FOUND
                ) {
                    status
                } else if status.is_client_error() {
                    StatusCode::BAD_REQUEST
                } else {
                    StatusCode::BAD_GATEWAY
                };
                return Err((
                    out_status,
                    format!("Lỗi từ Google Gemini API: {}", attempt_errors.join(" | ")),
                ));
            }
            Err(e) => {
                return Err((
                    StatusCode::BAD_GATEWAY,
                    format!("Không thể kết nối tới Google Gemini API: {e}"),
                ));
            }
        }
    }

    Err((
        StatusCode::BAD_GATEWAY,
        format!(
            "Tất cả Gemini API Keys đều thất bại: {}",
            attempt_errors.join(" | ")
        ),
    ))
}

async fn call_text_model_with_fallback(
    api_base: &str,
    primary_model: &str,
    keys: &[String],
    request_body: &Value,
) -> Result<(Value, String, Option<String>), (StatusCode, String)> {
    let clean_primary = primary_model.trim().trim_start_matches("models/");
    let first_model = if clean_primary.is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        clean_primary
    };

    match call_gemini_with_failover(api_base, first_model, keys, request_body).await {
        Ok(resp) => Ok((resp, first_model.to_string(), None)),
        Err((status, err_msg)) if is_model_fallback_status(status) => {
            let mut last_err = (status, err_msg);
            let mut tried = 0usize;
            for &cand in TEXT_FALLBACK_CANDIDATES {
                if cand == first_model {
                    continue;
                }
                tried += 1;
                if tried > 2 {
                    break;
                }
                match call_gemini_with_failover(api_base, cand, keys, request_body).await {
                    Ok(resp) => {
                        let warn = format!(
                            "Model '{first_model}' đang quá tải/hết hạn mức (HTTP {}). Hệ thống đã tự động chuyển sang '{cand}'.",
                            status.as_u16()
                        );
                        return Ok((resp, cand.to_string(), Some(warn)));
                    }
                    Err(e) => {
                        last_err = e;
                    }
                }
            }
            Err(last_err)
        }
        Err(e) => Err(e),
    }
}

fn normalize_aspect_ratio(raw: &str) -> &'static str {
    match raw.trim() {
        "1:1" => "1:1",
        "4:3" => "4:3",
        "3:4" => "3:4",
        "9:16" => "9:16",
        _ => "16:9",
    }
}

fn extract_inline_image_from_gemini_response(resp_json: &Value) -> Result<(String, String), String> {
    if let Some(candidates) = resp_json.get("candidates").and_then(|c| c.as_array()) {
        for cand in candidates {
            if let Some(parts) = cand
                .get("content")
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.as_array())
            {
                for part in parts {
                    let inline = part
                        .get("inlineData")
                        .or_else(|| part.get("inline_data"));
                    if let Some(obj) = inline {
                        let data = obj.get("data").and_then(|d| d.as_str()).unwrap_or("");
                        if !data.is_empty() {
                            let mime = obj
                                .get("mimeType")
                                .or_else(|| obj.get("mime_type"))
                                .and_then(|m| m.as_str())
                                .unwrap_or("image/png")
                                .to_string();
                            return Ok((mime, data.to_string()));
                        }
                    }
                }
            }
        }
    }
    Err("Model tạo ảnh không trả về dữ liệu hình ảnh (inlineData).".to_string())
}

fn is_image_quota_or_unavailable(status: StatusCode, msg: &str) -> bool {
    if matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
    ) {
        return true;
    }
    let lower = msg.to_ascii_lowercase();
    lower.contains("limit: 0")
        || lower.contains("quota")
        || lower.contains("resource_exhausted")
        || lower.contains("not found")
        || lower.contains("not supported")
}

fn extract_and_validate_svg(raw_text: &str) -> Result<String, String> {
    let trimmed = raw_text.trim();
    let no_fence = trimmed
        .strip_prefix("```svg")
        .or_else(|| trimmed.strip_prefix("```xml"))
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);

    let start = no_fence
        .find("<svg")
        .ok_or_else(|| "Gemini không trả về thẻ <svg> hợp lệ.".to_string())?;
    let end_rel = no_fence[start..]
        .rfind("</svg>")
        .ok_or_else(|| "Thẻ SVG không có phần đóng </svg>.".to_string())?;
    let svg = no_fence[start..start + end_rel + 6].trim().to_string();

    if svg.len() > 200_000 {
        return Err("Kích thước SVG vượt quá giới hạn cho phép.".to_string());
    }

    let lower = svg.to_ascii_lowercase();
    for forbidden in [
        "<script",
        "javascript:",
        "data:text/html",
        "<foreignobject",
        "<iframe",
        "<object",
        "<embed",
        "onload=",
        "onerror=",
        "onclick=",
        "onmouseover=",
        "onfocus=",
    ] {
        if lower.contains(forbidden) {
            return Err(format!("SVG chứa thành phần không an toàn ({forbidden})."));
        }
    }

    if !lower.contains("xmlns=") {
        if let Some(rest) = svg.strip_prefix("<svg") {
            return Ok(format!("<svg xmlns=\"http://www.w3.org/2000/svg\"{rest}"));
        }
    }

    Ok(svg)
}

fn svg_dimensions_for_ratio(aspect_ratio: &str) -> (u32, u32) {
    match normalize_aspect_ratio(aspect_ratio) {
        "1:1" => (560, 560),
        "4:3" => (760, 570),
        "3:4" => (570, 760),
        "9:16" => (450, 800),
        _ => (800, 360),
    }
}

async fn generate_svg_diagram_and_save(
    api_base: &str,
    text_model: &str,
    keys: &[String],
    upload_dir: &Path,
    prompt: &str,
    caption: &str,
    aspect_ratio: &str,
) -> Result<AiGeneratedImageInfo, (StatusCode, String)> {
    let (w, h) = svg_dimensions_for_ratio(aspect_ratio);
    let model_clean = if text_model.trim().is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        text_model.trim()
    };

    let svg_prompt = format!(
        "Bạn là chuyên gia thiết kế sơ đồ minh họa kỹ thuật bằng SVG thuần.\n\
         Hãy vẽ một sơ đồ / infographic SVG sạch sẽ, hiện đại, dễ đọc cho bài viết tài liệu nội bộ:\n\
         - Kích thước: width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"\n\
         - Chủ đề cần minh họa: {prompt}\n\
         - Tiêu đề/Chú thích tiếng Việt: {caption}\n\
         - Yêu cầu bắt buộc:\n\
           1. Chỉ trả về mã XML SVG thuần bắt đầu bằng `<svg xmlns=\"http://www.w3.org/2000/svg\" ...>` và kết thúc bằng `</svg>` (không giải thích thêm).\n\
           2. Dùng nền sáng `#f8fafc`, viền `#cbd5e1`, màu nhấn xanh `#2563eb`, nền hộp `#eff6ff` / `#dcfce7`, chữ `#0f172a` / `#475569` với font `Segoe UI, Arial, sans-serif`.\n\
           3. Sử dụng các khối chữ nhật bo góc, mũi tên, biểu tượng hình học rõ ràng, bố cục cân đối không bị tràn khung hoặc đè chữ.\n\
           4. Tuyệt đối KHÔNG dùng `<script>`, `onload`, `onerror`, `<foreignObject>`, hay link ảnh/font bên ngoài."
    );

    let payload = json!({
        "contents": [{
            "role": "user",
            "parts": [{ "text": svg_prompt }]
        }],
        "generationConfig": {
            "temperature": 0.3
        }
    });

    let (resp_json, _used_model, _) =
        call_text_model_with_fallback(api_base, model_clean, keys, &payload).await?;
    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let svg_clean = extract_and_validate_svg(&raw_text)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    std::fs::create_dir_all(upload_dir).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Không thể tạo thư mục uploads: {e}"),
        )
    })?;

    let filename = format!("ai-{}.svg", Uuid::new_v4());
    let dest = upload_dir.join(&filename);
    std::fs::write(&dest, svg_clean.as_bytes()).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Lỗi lưu sơ đồ SVG AI tạo ra: {e}"),
        )
    })?;

    let final_caption = if caption.trim().is_empty() {
        prompt.chars().take(120).collect()
    } else {
        caption.trim().to_string()
    };

    Ok(AiGeneratedImageInfo {
        url: format!("/uploads/{filename}"),
        caption: final_caption,
    })
}

pub async fn generate_and_save_image(
    api_base: &str,
    image_model: &str,
    text_model: &str,
    keys: &[String],
    upload_dir: &Path,
    req: AiGenerateImageRequest,
) -> Result<(AiGeneratedImageInfo, Option<String>), (StatusCode, String)> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Vui lòng nhập mô tả hình ảnh cần AI tạo.".to_string(),
        ));
    }

    let model_clean = image_model.trim().trim_start_matches("models/");
    let model_final = if model_clean.is_empty() {
        DEFAULT_GEMINI_IMAGE_MODEL
    } else {
        model_clean
    };
    let aspect_ratio = normalize_aspect_ratio(&req.aspect_ratio);
    let caption_clean = if req.caption.trim().is_empty() {
        prompt.chars().take(120).collect::<String>()
    } else {
        req.caption.trim().to_string()
    };

    if model_final == SVG_DIAGRAM_IMAGE_MODE {
        let info = generate_svg_diagram_and_save(
            api_base,
            text_model,
            keys,
            upload_dir,
            prompt,
            &caption_clean,
            aspect_ratio,
        )
        .await?;
        return Ok((info, None));
    }

    let payload = json!({
        "contents": [{
            "role": "user",
            "parts": [{
                "text": format!(
                    "Create a clean, high-quality, professional illustration image for a knowledge base article. \
                     Avoid cluttered or unreadable small text. Subject: {prompt}"
                )
            }]
        }],
        "generationConfig": {
            "responseModalities": ["TEXT", "IMAGE"],
            "imageConfig": {
                "aspectRatio": aspect_ratio
            }
        }
    });

    match call_gemini_with_failover(api_base, model_final, keys, &payload).await {
        Ok(resp_json) => {
            let (mime, b64_data) = extract_inline_image_from_gemini_response(&resp_json)
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64_data.trim())
                .map_err(|e| {
                    (
                        StatusCode::BAD_GATEWAY,
                        format!("Không thể giải mã dữ liệu ảnh từ Gemini: {e}"),
                    )
                })?;

            std::fs::create_dir_all(upload_dir).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Không thể tạo thư mục uploads: {e}"),
                )
            })?;

            let ext = ext_from_mime(&mime);
            let filename = format!("ai-{}.{}", Uuid::new_v4(), ext);
            let dest = upload_dir.join(&filename);
            std::fs::write(&dest, &bytes).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Lỗi lưu ảnh AI tạo ra: {e}"),
                )
            })?;

            Ok((
                AiGeneratedImageInfo {
                    url: format!("/uploads/{filename}"),
                    caption: caption_clean,
                },
                None,
            ))
        }
        Err((status, err_msg)) if is_image_quota_or_unavailable(status, &err_msg) => {
            // Automatic fallback to SVG diagram generation via text model when Free Tier sets limit=0 on image models
            let info = generate_svg_diagram_and_save(
                api_base,
                text_model,
                keys,
                upload_dir,
                prompt,
                &caption_clean,
                aspect_ratio,
            )
            .await?;
            let warn = format!(
                "Model tạo ảnh '{model_final}' bị giới hạn quota (gói Free Tier thường đặt limit=0 cho ảnh raster). Hệ thống đã tự động chuyển sang vẽ sơ đồ minh họa SVG bằng '{text_model}'."
            );
            Ok((info, Some(warn)))
        }
        Err(e) => Err(e),
    }
}

async fn run_search_research_step(
    api_base: &str,
    model: &str,
    keys: &[String],
    topic_or_query: &str,
) -> Result<(String, Vec<String>, Vec<AiSourceRef>), (StatusCode, String)> {
    let payload = json!({
        "contents": [{
            "role": "user",
            "parts": [{
                "text": format!(
                    "Hãy tìm kiếm trên Internet và tổng hợp các thông tin chính xác, mới nhất, \
                     các bước thực hiện chuẩn và lưu ý thực tế về chủ đề sau bằng tiếng Việt:\n{topic_or_query}"
                )
            }]
        }],
        "tools": [{ "google_search": {} }],
        "generationConfig": {
            "temperature": 0.2
        }
    });

    let (resp_json, _, _) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    let (queries, sources) = extract_grounding_metadata(&resp_json);
    let text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    Ok((text, queries, sources))
}

async fn call_structured_with_optional_search(
    api_base: &str,
    model: &str,
    keys: &[String],
    system_prompt: &str,
    parts: Vec<Value>,
    schema: Value,
    temperature: f64,
    use_web_search: bool,
    search_topic_hint: &str,
) -> Result<(Value, String, Vec<String>, Vec<AiSourceRef>, Vec<String>), (StatusCode, String)> {
    let mut warnings = Vec::new();

    if use_web_search {
        let combined_payload = json!({
            "systemInstruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": [{
                "role": "user",
                "parts": parts.clone()
            }],
            "tools": [{ "google_search": {} }],
            "generationConfig": {
                "temperature": temperature,
                "responseMimeType": "application/json",
                "responseSchema": schema.clone()
            }
        });

        match call_text_model_with_fallback(api_base, model, keys, &combined_payload).await {
            Ok((resp_json, used_model, maybe_warn)) => {
                if let Some(w) = maybe_warn {
                    warnings.push(w);
                }
                let (queries, sources) = extract_grounding_metadata(&resp_json);
                return Ok((resp_json, used_model, queries, sources, warnings));
            }
            Err((status, msg)) if is_tool_json_conflict_error(status, &msg) => {
                let (research_notes, queries, sources) =
                    run_search_research_step(api_base, model, keys, search_topic_hint).await?;
                let mut enriched_parts = parts;
                enriched_parts.push(json!({
                    "text": format!(
                        "\n[THÔNG TIN ĐÃ TÌM KIẾM TỪ INTERNET ĐỂ THAM KHẢO CHÍNH XÁC]:\n{research_notes}"
                    )
                }));
                let json_payload = json!({
                    "systemInstruction": {
                        "parts": [{ "text": system_prompt }]
                    },
                    "contents": [{
                        "role": "user",
                        "parts": enriched_parts
                    }],
                    "generationConfig": {
                        "temperature": temperature,
                        "responseMimeType": "application/json",
                        "responseSchema": schema
                    }
                });
                let (resp_json, used_model, maybe_warn) =
                    call_text_model_with_fallback(api_base, model, keys, &json_payload).await?;
                if let Some(w) = maybe_warn {
                    warnings.push(w);
                }
                warnings.push(
                    "Model hiện tại được xử lý theo quy trình 2 bước (Tìm kiếm Internet trước → Tổng hợp bài viết)."
                        .to_string(),
                );
                return Ok((resp_json, used_model, queries, sources, warnings));
            }
            Err(err) => return Err(err),
        }
    }

    let payload = json!({
        "systemInstruction": {
            "parts": [{ "text": system_prompt }]
        },
        "contents": [{
            "role": "user",
            "parts": parts
        }],
        "generationConfig": {
            "temperature": temperature,
            "responseMimeType": "application/json",
            "responseSchema": schema
        }
    });

    let (resp_json, used_model, maybe_warn) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    if let Some(w) = maybe_warn {
        warnings.push(w);
    }
    Ok((resp_json, used_model, Vec::new(), Vec::new(), warnings))
}

pub async fn generate_article(
    api_base: &str,
    model: &str,
    image_model: &str,
    system_tone: &str,
    keys: &[String],
    upload_dir: &Path,
    req: AiGenerateRequest,
) -> Result<AiArticleOutput, (StatusCode, String)> {
    let prepared = prepare_image_parts(upload_dir, &req.images)?;
    let cat_label = if req.category_name.trim().is_empty() {
        "Tài liệu nội bộ"
    } else {
        req.category_name.trim()
    };

    let max_gen_imgs = if req.auto_generate_images {
        req.max_generated_images.min(MAX_AI_GENERATED_IMAGES)
    } else {
        0
    };

    let mut prompt = String::new();
    let search_hint;

    match req.mode {
        GenerateMode::Topic => {
            if req.topic.trim().is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Vui lòng nhập chủ đề hoặc tên bài viết để AI tạo nội dung.".to_string(),
                ));
            }
            search_hint = format!("{} {}", req.topic.trim(), req.notes.trim());
            prompt.push_str(&format!(
                "Chế độ: TẠO BÀI VIẾT MỚI TỪ CHỦ ĐỀ.\n\
                 Danh mục: {cat_label}\n\
                 Chủ đề / Yêu cầu: {}\n\
                 Phong cách: {}\n\
                 Độ dài: {}\n",
                req.topic.trim(),
                style_instruction(&req.style),
                length_instruction(&req.length)
            ));
            if !req.notes.trim().is_empty() {
                prompt.push_str(&format!("Ghi chú bổ sung: {}\n", req.notes.trim()));
            }
        }
        GenerateMode::NotesAndImages => {
            if req.notes.trim().is_empty() && req.images.is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Vui lòng nhập các ý chính hoặc tải lên ít nhất 1 hình ảnh.".to_string(),
                ));
            }
            search_hint = format!("{} {}", req.topic.trim(), req.notes.trim());
            prompt.push_str(&format!(
                "Chế độ: TỔNG HỢP Ý CHÍNH & HÌNH ẢNH THÀNH BÀI VIẾT HOÀN CHỈNH.\n\
                 Danh mục: {cat_label}\n\
                 Chủ đề gợi ý (nếu có): {}\n\
                 Phong cách: {}\n\
                 Độ dài: {}\n\n\
                 Các ý chính / Ghi chú thô từ Admin:\n{}\n",
                if req.topic.trim().is_empty() {
                    "(Tự đặt tiêu đề phù hợp nhất từ nội dung)"
                } else {
                    req.topic.trim()
                },
                style_instruction(&req.style),
                length_instruction(&req.length),
                if req.notes.trim().is_empty() {
                    "(Admin không nhập văn bản, hãy phân tích các hình ảnh đính kèm để viết bài hướng dẫn hoàn chỉnh.)"
                } else {
                    req.notes.trim()
                }
            ));
        }
    }

    if req.use_web_search {
        prompt.push_str(
            "\nYÊU CẦU NGHIÊN CỨU INTERNET: Hãy tìm kiếm các bài viết, tài liệu chính thống trên Internet \
             trước khi viết để đảm bảo thông số kỹ thuật, quy trình và kiến thức trong bài chính xác tuyệt đối.\n",
        );
    }

    if !req.images.is_empty() {
        prompt.push_str(&format!(
            "\nDanh sách hình ảnh có sẵn của Admin (bắt buộc chèn đầy đủ các ảnh này đúng ngữ cảnh bằng URL nội bộ):\n{}\n",
            prepared.prompt_summary
        ));
    }

    let mut parts = vec![json!({ "text": prompt })];
    parts.extend(prepared.vision_parts);

    let model_clean = if model.trim().is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        model.trim()
    };

    let system_prompt = build_system_prompt(system_tone, max_gen_imgs);
    let schema = build_response_schema(max_gen_imgs > 0);

    let (resp_json, used_model, search_queries, sources, mut warnings) =
        call_structured_with_optional_search(
            api_base,
            model_clean,
            keys,
            &system_prompt,
            parts,
            schema,
            0.4,
            req.use_web_search,
            &search_hint,
        )
        .await?;

    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let mut raw_article =
        parse_gemini_article_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    let mut generated_images = Vec::new();
    if max_gen_imgs > 0 && !raw_article.image_suggestions.is_empty() {
        let suggestions: Vec<GeminiImageSuggestion> = raw_article
            .image_suggestions
            .drain(..)
            .take(max_gen_imgs)
            .collect();

        let mut active_img_model = image_model.to_string();
        let mut fallback_warned = false;

        for (idx, item) in suggestions.into_iter().enumerate() {
            if item.prompt.trim().is_empty() {
                continue;
            }
            let placeholder = if item.placeholder.trim().is_empty() {
                format!("[[AI_IMG_{}]]", idx + 1)
            } else {
                item.placeholder.trim().to_string()
            };

            match generate_and_save_image(
                api_base,
                &active_img_model,
                &used_model,
                keys,
                upload_dir,
                AiGenerateImageRequest {
                    prompt: item.prompt.clone(),
                    caption: item.caption.clone(),
                    aspect_ratio: item.aspect_ratio.clone(),
                },
            )
            .await
            {
                Ok((img_info, maybe_warn)) => {
                    if let Some(w) = maybe_warn {
                        // Switch directly to SVG for subsequent sections so we don't hit 429 again
                        active_img_model = SVG_DIAGRAM_IMAGE_MODE.to_string();
                        if !fallback_warned {
                            warnings.push(w);
                            fallback_warned = true;
                        }
                    }
                    let alt_attr = escape_html_attr(&img_info.caption);
                    let caption_html = escape_html_attr(&img_info.caption);
                    let img_block = format!(
                        "<p><img src=\"{}\" alt=\"{}\"></p><p><em>{}</em></p>",
                        img_info.url, alt_attr, caption_html
                    );
                    let p_placeholder = format!("<p>{placeholder}</p>");
                    if raw_article.content_html.contains(&p_placeholder) {
                        raw_article.content_html =
                            raw_article.content_html.replace(&p_placeholder, &img_block);
                    } else if raw_article.content_html.contains(&placeholder) {
                        raw_article.content_html =
                            raw_article.content_html.replace(&placeholder, &img_block);
                    } else {
                        raw_article.content_html.push_str(&img_block);
                    }
                    generated_images.push(img_info);
                }
                Err((_, err_msg)) => {
                    warnings.push(format!(
                        "Không thể tạo ảnh minh họa #{}: {}",
                        idx + 1,
                        err_msg
                    ));
                }
            }
        }
    }

    Ok(sanitize_article_output(
        raw_article,
        used_model,
        sources,
        search_queries,
        generated_images,
        warnings,
    ))
}

pub async fn assist_article(
    api_base: &str,
    model: &str,
    system_tone: &str,
    keys: &[String],
    upload_dir: &Path,
    req: AiAssistRequest,
) -> Result<AiArticleOutput, (StatusCode, String)> {
    let html_trimmed = req.current_html.trim();
    if html_trimmed.is_empty() && req.current_title.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Trình soạn thảo hiện đang trống, hãy nhập nội dung trước khi dùng trợ lý biên tập."
                .to_string(),
        ));
    }

    let html_truncated: String = html_trimmed.chars().take(MAX_HTML_INPUT_CHARS).collect();
    let prepared = prepare_image_parts(upload_dir, &req.images)?;

    let action_desc = match req.action {
        AssistAction::Rewrite => {
            "VIẾT LẠI & TRAU CHUỐT toàn bộ nội dung bài viết cho mượt mà, chuyên nghiệp, giữ nguyên các ý chính và thẻ ảnh /uploads/... hiện có."
        }
        AssistAction::Continue => {
            "VIẾT TIẾP phần nội dung còn dang dở để bài viết hoàn chỉnh hơn. Trả về TOÀN BỘ `content_html` đầy đủ (bao gồm phần cũ đã giữ/chuẩn hóa và phần mới viết tiếp liền mạch)."
        }
        AssistAction::Expand => {
            "MỞ RỘNG CHI TIẾT nội dung hiện có: bổ sung các bước cụ thể, giải thích rõ hơn và thêm mục Lưu ý quan trọng nếu phù hợp."
        }
        AssistAction::FixGrammar => {
            "CHUẨN HÓA CHÍNH TẢ, NGỮ PHÁP tiếng Việt và sắp xếp lại các thẻ HTML (h2, h3, p, ul, ol) gọn gàng mà không làm mất ý."
        }
        AssistAction::SummarizeMeta => {
            "GIỮ NGUYÊN nội dung `content_html` hiện có (có thể chuẩn hóa nhẹ nếu cần) và tập trung tạo `title` (nếu tiêu đề hiện tại trống hoặc chưa tối ưu), `description` súc tích 1-2 câu và `tags` phù hợp nhất."
        }
    };

    let mut prompt = format!(
        "Tác vụ biên tập: {action_desc}\n\
         Tiêu đề hiện tại: {}\n\
         Yêu cầu bổ sung từ Admin: {}\n\n\
         Nội dung HTML hiện tại trong trình soạn thảo:\n{}\n",
        if req.current_title.trim().is_empty() {
            "(Chưa có tiêu đề)"
        } else {
            req.current_title.trim()
        },
        if req.instruction.trim().is_empty() {
            "(Không có)"
        } else {
            req.instruction.trim()
        },
        html_truncated
    );

    if !req.images.is_empty() {
        prompt.push_str(&format!(
            "\nHình ảnh bổ sung (nếu cần chèn thêm):\n{}\n",
            prepared.prompt_summary
        ));
    }

    let mut parts = vec![json!({ "text": prompt })];
    parts.extend(prepared.vision_parts);

    let temperature = if req.action == AssistAction::FixGrammar {
        0.2
    } else {
        0.4
    };

    let model_clean = if model.trim().is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        model.trim()
    };

    let search_hint = format!("{} {}", req.current_title.trim(), req.instruction.trim());
    let (resp_json, used_model, search_queries, sources, warnings) =
        call_structured_with_optional_search(
            api_base,
            model_clean,
            keys,
            &build_system_prompt(system_tone, 0),
            parts,
            build_response_schema(false),
            temperature,
            req.use_web_search,
            &search_hint,
        )
        .await?;

    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let raw_article =
        parse_gemini_article_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    let mut out = sanitize_article_output(
        raw_article,
        used_model,
        sources,
        search_queries,
        Vec::new(),
        warnings,
    );
    if req.action == AssistAction::SummarizeMeta && !html_trimmed.is_empty() {
        out.content_html = sanitize_html(html_trimmed);
    }
    Ok(out)
}

fn is_image_gemini_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.starts_with("gemini-") && lower.contains("image")
}

fn is_text_gemini_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    if !lower.starts_with("gemini-") {
        return false;
    }
    !["embedding", "imagen", "veo", "tts", "aqa", "robotics", "audio", "image"]
        .iter()
        .any(|bad| lower.contains(bad))
}

fn model_sort_rank(id: &str) -> (u8, String) {
    let lower = id.to_ascii_lowercase();
    let tier = if lower.starts_with("gemini-4") {
        0
    } else if lower.starts_with("gemini-3") {
        1
    } else if lower.starts_with("gemini-2.5") {
        2
    } else {
        3
    };
    (tier, lower)
}

async fn fetch_models_with_single_key(
    client: &reqwest::Client,
    api_base: &str,
    key: &str,
) -> Result<(Vec<AiModelInfo>, Vec<AiModelInfo>), (StatusCode, String)> {
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/models?pageSize=100");
    let resp = client
        .get(&url)
        .header("x-goog-api-key", key)
        .send()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Lỗi kết nối Gemini API: {e}"),
            )
        })?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err((status, parse_gemini_error_message(&body)));
    }

    let val: Value = serde_json::from_str(&body).map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("Dữ liệu danh sách model không hợp lệ: {e}"),
        )
    })?;

    let mut text_list = Vec::new();
    let mut image_list = Vec::new();

    if let Some(arr) = val.get("models").and_then(|m| m.as_array()) {
        for item in arr {
            let supports_gen = item
                .get("supportedGenerationMethods")
                .and_then(|m| m.as_array())
                .is_some_and(|methods| {
                    methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"))
                });
            if !supports_gen {
                continue;
            }
            let raw_name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let id = raw_name.strip_prefix("models/").unwrap_or(raw_name).trim();
            let display_name = item
                .get("displayName")
                .and_then(|d| d.as_str())
                .unwrap_or(id)
                .to_string();

            if is_image_gemini_model(id) {
                let is_recommended = id.contains("3.1-flash-image") || id.contains("3-pro-image");
                image_list.push(AiModelInfo {
                    id: id.to_string(),
                    display_name,
                    is_recommended,
                });
            } else if is_text_gemini_model(id) {
                let is_recommended = id.starts_with("gemini-4") || id.contains("3.8-flash");
                text_list.push(AiModelInfo {
                    id: id.to_string(),
                    display_name,
                    is_recommended,
                });
            }
        }
    }

    text_list.sort_by(|a, b| model_sort_rank(&a.id).cmp(&model_sort_rank(&b.id)));
    image_list.sort_by(|a, b| model_sort_rank(&a.id).cmp(&model_sort_rank(&b.id)));
    if image_list.is_empty() {
        image_list = recommended_default_image_models();
    } else if !image_list.iter().any(|m| m.id == SVG_DIAGRAM_IMAGE_MODE) {
        image_list.push(AiModelInfo {
            id: SVG_DIAGRAM_IMAGE_MODE.to_string(),
            display_name: "Vẽ Sơ đồ / Infographic SVG (Chạy 100% Free Tier, không tốn quota ảnh)".to_string(),
            is_recommended: true,
        });
    }
    Ok((text_list, image_list))
}

pub async fn list_models(api_base: &str, keys: &[String]) -> AiModelsResponse {
    if keys.is_empty() {
        return AiModelsResponse {
            models: recommended_default_models(),
            image_models: recommended_default_image_models(),
            from_live_api: false,
            note: "Đang hiển thị danh sách mặc định (chưa có API Key trong .env).".to_string(),
        };
    }

    let Ok(client) = build_http_client() else {
        return AiModelsResponse {
            models: recommended_default_models(),
            image_models: recommended_default_image_models(),
            from_live_api: false,
            note: "Không thể khởi tạo HTTP client, dùng danh sách mặc định.".to_string(),
        };
    };

    for key in keys {
        if let Ok((models, image_models)) = fetch_models_with_single_key(&client, api_base, key).await {
            if !models.is_empty() {
                return AiModelsResponse {
                    models,
                    image_models,
                    from_live_api: true,
                    note: "Đã đồng bộ danh sách model mới nhất trực tiếp từ Google Gemini API."
                        .to_string(),
                };
            }
        }
    }

    AiModelsResponse {
        models: recommended_default_models(),
        image_models: recommended_default_image_models(),
        from_live_api: false,
        note: "Không thể tải danh sách trực tuyến từ Gemini, đang dùng danh sách mặc định."
            .to_string(),
    }
}

async fn probe_text_generate_with_key(
    client: &reqwest::Client,
    api_base: &str,
    model: &str,
    key: &str,
) -> Result<(), (StatusCode, String)> {
    let base = api_base.trim_end_matches('/');
    let model_clean = model.trim().trim_start_matches("models/");
    let model_final = if model_clean.is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        model_clean
    };
    let url = format!("{base}/models/{model_final}:generateContent");
    let payload = json!({
        "contents": [{ "role": "user", "parts": [{ "text": "OK" }] }],
        "generationConfig": { "maxOutputTokens": 4 }
    });
    let resp = client
        .post(&url)
        .header("x-goog-api-key", key)
        .json(&payload)
        .send()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("Lỗi kết nối: {e}")))?;

    let status = resp.status();
    if status.is_success() {
        return Ok(());
    }
    let body = resp.text().await.unwrap_or_default();
    Err((status, parse_gemini_error_message(&body)))
}

pub async fn test_keys(
    api_base: &str,
    text_model: &str,
    keys: &[String],
) -> Result<AiTestResponse, (StatusCode, String)> {
    if keys.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Chưa có Gemini API Key nào trong .env để kiểm tra.".to_string(),
        ));
    }

    let client = build_http_client()?;
    let mut results = Vec::with_capacity(keys.len());
    let mut live_models: Option<(Vec<AiModelInfo>, Vec<AiModelInfo>)> = None;
    let model_check = if text_model.trim().is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        text_model.trim()
    };

    for (index, key) in keys.iter().enumerate() {
        match fetch_models_with_single_key(&client, api_base, key).await {
            Ok((models, image_models)) => {
                let count = models.len() + image_models.len();
                if live_models.is_none() && !models.is_empty() {
                    live_models = Some((models, image_models));
                }
                match probe_text_generate_with_key(&client, api_base, model_check, key).await {
                    Ok(()) => {
                        results.push(AiKeyTestItem {
                            index,
                            masked: mask_key(key),
                            ok: true,
                            message: format!(
                                "Hợp lệ — Model '{model_check}' sẵn sàng ({count} model khả dụng)"
                            ),
                        });
                    }
                    Err((st, err_msg)) if is_model_fallback_status(st) => {
                        let mut fallback_ok: Option<&'static str> = None;
                        for &cand in TEXT_FALLBACK_CANDIDATES {
                            if cand == model_check {
                                continue;
                            }
                            if probe_text_generate_with_key(&client, api_base, cand, key)
                                .await
                                .is_ok()
                            {
                                fallback_ok = Some(cand);
                                break;
                            }
                        }
                        if let Some(alt) = fallback_ok {
                            results.push(AiKeyTestItem {
                                index,
                                masked: mask_key(key),
                                ok: true,
                                message: format!(
                                    "Key hợp lệ — '{model_check}' tạm quá tải/giới hạn (HTTP {}), nhưng model dự phòng '{alt}' hoạt động bình thường ({count} model khả dụng).",
                                    st.as_u16()
                                ),
                            });
                        } else if st == StatusCode::SERVICE_UNAVAILABLE {
                            results.push(AiKeyTestItem {
                                index,
                                masked: mask_key(key),
                                ok: true,
                                message: format!(
                                    "Key hợp lệ ({count} model khả dụng), nhưng máy chủ Google đang quá tải tạm thời (HTTP 503): {err_msg}"
                                ),
                            });
                        } else {
                            results.push(AiKeyTestItem {
                                index,
                                masked: mask_key(key),
                                ok: false,
                                message: format!(
                                    "Key đọc được danh sách nhưng '{model_check}' và model dự phòng đều báo HTTP {}: {}",
                                    st.as_u16(),
                                    err_msg
                                ),
                            });
                        }
                    }
                    Err((st, err_msg)) => {
                        results.push(AiKeyTestItem {
                            index,
                            masked: mask_key(key),
                            ok: false,
                            message: format!(
                                "Key đọc được danh sách nhưng '{model_check}' báo HTTP {}: {}",
                                st.as_u16(),
                                err_msg
                            ),
                        });
                    }
                }
            }
            Err((status, msg)) => {
                results.push(AiKeyTestItem {
                    index,
                    masked: mask_key(key),
                    ok: false,
                    message: format!("Lỗi HTTP {}: {}", status.as_u16(), msg),
                });
            }
        }
    }

    let ok = results.iter().any(|r| r.ok);
    let (models, image_models) = live_models
        .unwrap_or_else(|| (recommended_default_models(), recommended_default_image_models()));
    Ok(AiTestResponse {
        ok,
        key_count: keys.len(),
        results,
        models,
        image_models,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_gemini_json_handles_fences_and_sanitizes() {
        let raw = r##"```json
        {
          "title": "Hướng dẫn VPN",
          "description": "Kết nối VPN nội bộ nhanh.",
          "tags": ["#vpn", "VPN", "noi-bo"],
          "content_html": "<h2>Bước 1</h2><p>[[AI_IMG_1]]</p><p>Chạy app</p><script>alert(1)</script><img src=\"/uploads/a.png\" onerror=\"x()\">"
        }
        ```"##;
        let parsed = parse_gemini_article_json(raw).unwrap();
        let clean = sanitize_article_output(
            parsed,
            "gemini-4-hydrogen".to_string(),
            vec![],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(clean.title, "Hướng dẫn VPN");
        assert_eq!(clean.tags, vec!["vpn", "noi-bo"]);
        assert!(!clean.content_html.contains("<script>"));
        assert!(!clean.content_html.contains("onerror"));
        assert!(!clean.content_html.contains("[[AI_IMG_1]]"));
        assert!(clean.content_html.contains(r#"<img src="/uploads/a.png">"#));
    }

    #[test]
    fn test_extract_and_validate_svg_sanitizes() {
        let valid = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\"><rect width=\"100\" height=\"50\"/></svg>\n```";
        assert!(extract_and_validate_svg(valid).is_ok());

        let xss = "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
        assert!(extract_and_validate_svg(xss).is_err());
    }
}
