use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::env_store::{mask_key, DEFAULT_GEMINI_MODEL};
use crate::utils::sanitize_html;

const MAX_HTML_INPUT_CHARS: usize = 50_000;
const MAX_SELECTION_CHARS: usize = 12_000;

fn default_detail_level() -> DetailLevel {
    DetailLevel::Detailed
}

fn default_revise_mode() -> ReviseMode {
    ReviseMode::Both
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DetailLevel {
    Simple,
    Detailed,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AiOutlineSection {
    #[serde(default)]
    pub heading: String,
    #[serde(default)]
    pub key_points: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AiOutlineOutput {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub sections: Vec<AiOutlineSection>,
    pub model_used: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Deserialize, Debug)]
pub struct AiOutlineRequest {
    #[serde(default)]
    pub topic_or_summary: String,
    #[serde(default)]
    pub article_type: String,
    #[serde(default = "default_detail_level")]
    pub detail_level: DetailLevel,
    #[serde(default)]
    pub target_audience: String,
    #[serde(default)]
    pub category_name: String,
    #[serde(default)]
    pub extra_instruction: String,
}

#[derive(Deserialize, Debug)]
pub struct AiWriteRequest {
    #[serde(default)]
    pub topic_or_summary: String,
    #[serde(default)]
    pub article_type: String,
    #[serde(default = "default_detail_level")]
    pub detail_level: DetailLevel,
    #[serde(default)]
    pub target_audience: String,
    #[serde(default)]
    pub category_name: String,
    #[serde(default)]
    pub extra_instruction: String,
    #[serde(default)]
    pub outline: Vec<AiOutlineSection>,
    #[serde(default)]
    pub use_web_search: bool,
    #[serde(default)]
    pub include_svg_diagram: bool,
    #[serde(default)]
    pub include_checklist: bool,
    #[serde(default)]
    pub related_titles: Vec<String>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviseMode {
    Both,
    Content,
    Format,
    Expand,
    Shorten,
    ToSop,
    FixGrammar,
    AddFaq,
}

#[derive(Deserialize, Debug)]
pub struct AiReviseRequest {
    #[serde(default)]
    pub sample_title: String,
    #[serde(default)]
    pub sample_html: String,
    #[serde(default = "default_revise_mode")]
    pub revise_mode: ReviseMode,
    #[serde(default)]
    pub instruction: String,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SelectionAction {
    Rewrite,
    Expand,
    Shorten,
    FixGrammar,
    Custom,
}

#[derive(Deserialize, Debug)]
pub struct AiReviseSelectionRequest {
    #[serde(default)]
    pub selected_text: String,
    #[serde(default)]
    pub article_title: String,
    #[serde(default = "default_selection_action")]
    pub action: SelectionAction,
    #[serde(default)]
    pub instruction: String,
}

fn default_selection_action() -> SelectionAction {
    SelectionAction::Rewrite
}

#[derive(Serialize, Debug)]
pub struct AiSelectionOutput {
    pub revised_html: String,
    pub model_used: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Deserialize, Debug)]
pub struct AiMetaRequest {
    #[serde(default)]
    pub current_title: String,
    #[serde(default)]
    pub content_html: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct AiMetaOutput {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub model_used: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AiSourceRef {
    pub title: String,
    pub url: String,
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
    pub svg_url: Option<String>,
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
    svg_prompt: String,
}

#[derive(Deserialize)]
struct GeminiRawOutline {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    sections: Vec<AiOutlineSection>,
}

#[derive(Deserialize)]
struct GeminiRawMeta {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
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

static SHARED_HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn build_http_client() -> Result<&'static reqwest::Client, (StatusCode, String)> {
    if let Some(client) = SHARED_HTTP_CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Không thể khởi tạo HTTP client: {e}"),
            )
        })?;
    Ok(SHARED_HTTP_CLIENT.get_or_init(|| client))
}

fn article_type_instruction(article_type: &str) -> &'static str {
    match article_type {
        "sop" => "Loại bài: Quy trình / Hướng dẫn từng bước (SOP) — trình bày Mục tiêu, Điều kiện chuẩn bị, Các bước thực hiện đánh số rõ ràng, Lưu ý & Xử lý sự cố.",
        "announcement" => "Loại bài: Thông báo nội bộ — trình bày Tóm tắt chính, Phạm vi & Thời gian áp dụng, Việc cần làm, Đầu mối liên hệ.",
        "faq" => "Loại bài: Hỏi & Đáp (FAQ) — phân nhóm câu hỏi bằng <h2>, từng câu hỏi dùng <h3> kèm câu trả lời súc tích, thực tế.",
        "technical" => "Loại bài: Tài liệu kỹ thuật / IT — có Tổng quan kiến trúc/cấu hình, Yêu cầu hệ thống, Các bước thao tác kèm khối lệnh <pre><code>, Kiểm tra & Khắc phục lỗi.",
        "knowledge" => "Loại bài: Tài liệu tổng hợp kiến thức — có Khái niệm cốt lõi, Nguyên lý hoạt động, Ví dụ minh họa, Kinh nghiệm áp dụng.",
        _ => "Loại bài: Tự động chọn bố cục tài liệu nội bộ khoa học, mạch lạc và dễ tra cứu nhất.",
    }
}

fn build_system_prompt(system_tone: &str) -> String {
    let tone = if system_tone.trim().is_empty() {
        "Chuyên nghiệp, rõ ràng, thân thiện, chuẩn mực cho tài liệu nội bộ văn phòng tiếng Việt."
    } else {
        system_tone.trim()
    };

    format!(
        "Bạn là biên tập viên tài liệu nội bộ chuyên nghiệp của hệ thống KnowledgeHub.\n\
         Giọng văn mặc định: {tone}\n\
         Quy tắc bắt buộc:\n\
         1. Luôn viết bằng tiếng Việt tự nhiên, mạch lạc, chính xác về mặt kiến thức và ngữ pháp.\n\
         2. Chỉ trả về JSON hợp lệ khớp chính xác schema được yêu cầu.\n\
         3. Trường `content_html` chỉ sử dụng các thẻ HTML sạch tương thích tốt với trình soạn thảo Quill 2.0: \
            <h2>, <h3>, <p>, <strong>, <em>, <ul>, <ol>, <li>, <blockquote>, <pre><code>...</code></pre>, <hr>, <a>, <img>.\n\
         4. KHÔNG dùng thẻ <h1> (vì tiêu đề bài viết hiển thị riêng), KHÔNG dùng <script>, <style>, inline CSS phức tạp.\n\
         5. Bảo toàn nguyên vẹn các thẻ <img src=\"/uploads/...\"> nếu có trong bài viết mẫu.\n\
         6. Trường `tags` gồm 2 đến 5 từ khóa ngắn gọn, không chứa ký tự #."
    )
}

fn build_article_schema(include_svg_prompt: bool) -> Value {
    if include_svg_prompt {
        json!({
            "type": "OBJECT",
            "properties": {
                "title": { "type": "STRING" },
                "description": { "type": "STRING" },
                "tags": { "type": "ARRAY", "items": { "type": "STRING" } },
                "content_html": { "type": "STRING" },
                "svg_prompt": { "type": "STRING" }
            },
            "required": ["title", "description", "tags", "content_html", "svg_prompt"]
        })
    } else {
        json!({
            "type": "OBJECT",
            "properties": {
                "title": { "type": "STRING" },
                "description": { "type": "STRING" },
                "tags": { "type": "ARRAY", "items": { "type": "STRING" } },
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
        return Err(format!(
            "Yêu cầu bị bộ lọc an toàn của Gemini từ chối: {block}"
        ));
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

fn parse_gemini_json<T: for<'de> Deserialize<'de>>(raw_text: &str) -> Result<T, String> {
    let trimmed = raw_text.trim();
    if let Ok(parsed) = serde_json::from_str::<T>(trimmed) {
        return Ok(parsed);
    }

    let no_fence = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);

    if let Ok(parsed) = serde_json::from_str::<T>(no_fence) {
        return Ok(parsed);
    }

    if let (Some(start), Some(end)) = (no_fence.find('{'), no_fence.rfind('}')) {
        if start < end {
            if let Ok(parsed) = serde_json::from_str::<T>(&no_fence[start..=end]) {
                return Ok(parsed);
            }
        }
    }

    Err("Không thể phân tích dữ liệu JSON từ Gemini trả về.".to_string())
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.into_iter()
        .map(|t| t.trim().trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty() && seen.insert(t.to_lowercase()))
        .take(6)
        .collect()
}

fn sanitize_article_output(
    raw: GeminiRawArticle,
    model_used: String,
    sources: Vec<AiSourceRef>,
    search_queries: Vec<String>,
    svg_url: Option<String>,
    warnings: Vec<String>,
) -> AiArticleOutput {
    let cleaned_html = raw.content_html.trim().replace("[[AI_SVG_DIAGRAM]]", "");
    AiArticleOutput {
        title: raw.title.trim().to_string(),
        description: raw.description.trim().to_string(),
        tags: normalize_tags(raw.tags),
        content_html: sanitize_html(&cleaned_html),
        model_used,
        sources,
        search_queries,
        svg_url,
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
                            "Model '{first_model}' đang quá tải/hết hạn mức (HTTP {}). Đã tự động chuyển sang '{cand}'.",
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
        "generationConfig": { "temperature": 0.2 }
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
    user_prompt: String,
    schema: Value,
    temperature: f64,
    use_web_search: bool,
    search_hint: &str,
) -> Result<(Value, String, Vec<String>, Vec<AiSourceRef>, Vec<String>), (StatusCode, String)> {
    let mut warnings = Vec::new();
    let parts = vec![json!({ "text": user_prompt })];

    if use_web_search {
        let combined_payload = json!({
            "systemInstruction": { "parts": [{ "text": system_prompt }] },
            "contents": [{ "role": "user", "parts": parts.clone() }],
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
                    run_search_research_step(api_base, model, keys, search_hint).await?;
                let mut enriched_parts = parts;
                enriched_parts.push(json!({
                    "text": format!(
                        "\n[THÔNG TIN ĐÃ TÌM KIẾM TỪ INTERNET ĐỂ THAM KHẢO CHÍNH XÁC]:\n{research_notes}"
                    )
                }));
                let json_payload = json!({
                    "systemInstruction": { "parts": [{ "text": system_prompt }] },
                    "contents": [{ "role": "user", "parts": enriched_parts }],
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
                return Ok((resp_json, used_model, queries, sources, warnings));
            }
            Err(err) => return Err(err),
        }
    }

    let payload = json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": [{ "role": "user", "parts": parts }],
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

fn has_svg_event_handler(lower_svg: &str) -> bool {
    let bytes = lower_svg.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if (bytes[i].is_ascii_whitespace()
            || bytes[i] == b'<'
            || bytes[i] == b'"'
            || bytes[i] == b'\'')
            && bytes[i + 1] == b'o'
            && bytes[i + 2] == b'n'
            && bytes[i + 3].is_ascii_alphabetic()
        {
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                return true;
            }
        }
        i += 1;
    }
    false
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
        "vbscript:",
        "data:text/html",
        "<foreignobject",
        "<iframe",
        "<object",
        "<embed",
        "<animate",
        "<set",
    ] {
        if lower.contains(forbidden) {
            return Err(format!("SVG chứa thành phần không an toàn ({forbidden})."));
        }
    }
    if has_svg_event_handler(&lower) {
        return Err("SVG chứa thuộc tính sự kiện (on*=) không an toàn.".to_string());
    }

    if !lower.contains("xmlns=") {
        if let Some(rest) = svg.strip_prefix("<svg") {
            return Ok(format!("<svg xmlns=\"http://www.w3.org/2000/svg\"{rest}"));
        }
    }

    Ok(svg)
}

async fn generate_svg_diagram_file(
    api_base: &str,
    model: &str,
    keys: &[String],
    upload_dir: &Path,
    diagram_topic: &str,
) -> Result<String, (StatusCode, String)> {
    let svg_prompt = format!(
        "Bạn là chuyên gia thiết kế sơ đồ minh họa kỹ thuật bằng SVG thuần.\n\
         Hãy vẽ một sơ đồ / infographic SVG sạch sẽ, hiện đại, dễ đọc cho tài liệu nội bộ:\n\
         - Kích thước: width=\"800\" height=\"360\" viewBox=\"0 0 800 360\"\n\
         - Chủ đề sơ đồ: {diagram_topic}\n\
         - Yêu cầu:\n\
           1. Chỉ trả về mã XML SVG thuần bắt đầu bằng `<svg xmlns=\"http://www.w3.org/2000/svg\" ...>` và kết thúc bằng `</svg>`.\n\
           2. Nền sáng `#f8fafc`, viền `#cbd5e1`, màu nhấn `#2563eb`, nền hộp `#eff6ff` / `#dcfce7`, chữ `#0f172a` với font `Segoe UI, Arial, sans-serif`.\n\
           3. Bố cục cân đối không tràn khung, không đè chữ; tuyệt đối KHÔNG dùng `<script>`, `on*`, `<foreignObject>`."
    );

    let payload = json!({
        "contents": [{ "role": "user", "parts": [{ "text": svg_prompt }] }],
        "generationConfig": { "temperature": 0.3 }
    });

    let (resp_json, _, _) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let svg_clean = extract_and_validate_svg(&raw_text)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    tokio::fs::create_dir_all(upload_dir).await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Không thể tạo thư mục uploads: {e}"),
        )
    })?;

    let filename = format!("ai-{}.svg", Uuid::new_v4());
    let dest = upload_dir.join(&filename);
    tokio::fs::write(&dest, svg_clean.as_bytes())
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Lỗi lưu sơ đồ SVG: {e}"),
            )
        })?;

    Ok(format!("/uploads/{filename}"))
}

pub async fn generate_outline(
    api_base: &str,
    model: &str,
    system_tone: &str,
    keys: &[String],
    req: AiOutlineRequest,
) -> Result<AiOutlineOutput, (StatusCode, String)> {
    let topic = req.topic_or_summary.trim();
    if topic.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Vui lòng nhập chủ đề hoặc đoạn tóm tắt để AI lên dàn ý.".to_string(),
        ));
    }

    let cat_label = if req.category_name.trim().is_empty() {
        "Tài liệu nội bộ"
    } else {
        req.category_name.trim()
    };
    let audience = if req.target_audience.trim().is_empty() {
        "Nhân viên nội bộ"
    } else {
        req.target_audience.trim()
    };
    let section_count = match req.detail_level {
        DetailLevel::Simple => "3 đến 4 mục lớn",
        DetailLevel::Detailed => "5 đến 7 mục lớn",
    };

    let prompt = format!(
        "Tác vụ: LẬP DÀN Ý BÀI VIẾT TÀI LIỆU NỘI BỘ.\n\
         Danh mục: {cat_label}\n\
         {type_inst}\n\
         Đối tượng đọc: {audience}\n\
         Số lượng mục đề xuất: {section_count}\n\
         Yêu cầu bổ sung: {extra}\n\n\
         Chủ đề / Đoạn tóm tắt:\n{topic}\n\n\
         Trả về JSON gồm: `title` (tiêu đề hấp dẫn, rõ ràng), `description` (mô tả 1-2 câu), `tags` (2-5 từ khóa), \
         và `sections` (mỗi phần gồm `heading` là tiêu đề mục H2 và `key_points` là 2-4 ý chính ngắn gọn).",
        type_inst = article_type_instruction(&req.article_type),
        extra = if req.extra_instruction.trim().is_empty() {
            "(Không có)"
        } else {
            req.extra_instruction.trim()
        }
    );

    let schema = json!({
        "type": "OBJECT",
        "properties": {
            "title": { "type": "STRING" },
            "description": { "type": "STRING" },
            "tags": { "type": "ARRAY", "items": { "type": "STRING" } },
            "sections": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "heading": { "type": "STRING" },
                        "key_points": { "type": "ARRAY", "items": { "type": "STRING" } }
                    },
                    "required": ["heading", "key_points"]
                }
            }
        },
        "required": ["title", "description", "tags", "sections"]
    });

    let payload = json!({
        "systemInstruction": { "parts": [{ "text": build_system_prompt(system_tone) }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "temperature": 0.4,
            "responseMimeType": "application/json",
            "responseSchema": schema
        }
    });

    let (resp_json, used_model, maybe_warn) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let parsed: GeminiRawOutline =
        parse_gemini_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    let sections = parsed
        .sections
        .into_iter()
        .filter(|s| !s.heading.trim().is_empty())
        .map(|s| AiOutlineSection {
            heading: s.heading.trim().to_string(),
            key_points: s
                .key_points
                .into_iter()
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .collect(),
        })
        .collect();

    Ok(AiOutlineOutput {
        title: parsed.title.trim().to_string(),
        description: parsed.description.trim().to_string(),
        tags: normalize_tags(parsed.tags),
        sections,
        model_used: used_model,
        warnings: maybe_warn.into_iter().collect(),
    })
}

pub async fn write_article(
    api_base: &str,
    model: &str,
    system_tone: &str,
    keys: &[String],
    upload_dir: &Path,
    req: AiWriteRequest,
) -> Result<AiArticleOutput, (StatusCode, String)> {
    let topic = req.topic_or_summary.trim();
    if topic.is_empty() && req.outline.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Vui lòng nhập chủ đề hoặc đoạn tóm tắt để AI viết bài.".to_string(),
        ));
    }

    let cat_label = if req.category_name.trim().is_empty() {
        "Tài liệu nội bộ"
    } else {
        req.category_name.trim()
    };
    let audience = if req.target_audience.trim().is_empty() {
        "Nhân viên nội bộ"
    } else {
        req.target_audience.trim()
    };

    let detail_instruction = match req.detail_level {
        DetailLevel::Simple => {
            "Mức độ: ĐƠN GIẢN & SÚC TÍCH (khoảng 300-500 từ). \
             Tập trung vào ý cốt lõi, trình bày ngắn gọn bằng các mục <h2> và gạch đầu dòng dễ đọc lướt nhanh."
        }
        DetailLevel::Detailed => {
            "Mức độ: CHI TIẾT & ĐẦY ĐỦ (khoảng 900-1500 từ). \
             Tự động phát triển sâu các luận điểm: giải thích bối cảnh, hướng dẫn từng bước cụ thể, \
             ví dụ minh họa thực tế và mục Lưu ý quan trọng (dùng <blockquote>)."
        }
    };

    let mut prompt = format!(
        "Tác vụ: VIẾT BÀI MỚI hoàn chỉnh từ chủ đề / đoạn tóm tắt.\n\
         Danh mục: {cat_label}\n\
         {type_inst}\n\
         Đối tượng đọc: {audience}\n\
         {detail_instruction}\n\
         Yêu cầu định dạng: Chia bố cục rõ ràng bằng <h2>, <h3>, đoạn văn ngắn gọn <p>, danh sách <ul>/<ol>, \
         in đậm từ khóa quan trọng bằng <strong>, dùng <blockquote> cho lưu ý và <pre><code> cho câu lệnh/mã (nếu có).\n",
        type_inst = article_type_instruction(&req.article_type)
    );

    if !req.outline.is_empty() {
        prompt.push_str("\nDÀN Ý BẮT BUỘC BÁM SÁT:\n");
        for (i, sec) in req.outline.iter().enumerate() {
            prompt.push_str(&format!("{}. <h2>{}</h2>", i + 1, sec.heading.trim()));
            if !sec.key_points.is_empty() {
                prompt.push_str(&format!(" — Ý chính: {}", sec.key_points.join("; ")));
            }
            prompt.push('\n');
        }
    }

    if req.include_checklist {
        prompt.push_str(
            "\nYÊU CẦU CHECKLIST: Cuối bài viết, hãy thêm một mục `<h2>Checklist kiểm tra nhanh</h2>` gồm các đầu việc cần làm dạng `<ul><li>☐ ...</li></ul>`.\n",
        );
    }

    if req.include_svg_diagram {
        prompt.push_str(
            "\nYÊU CẦU SƠ ĐỒ MINH HỌA: Đặt một đoạn `<p>[[AI_SVG_DIAGRAM]]</p>` tại vị trí phù hợp nhất trong bài, và điền mô tả chi tiết cho sơ đồ đó vào trường `svg_prompt` (bằng tiếng Việt rõ ràng về các khối và mũi tên cần vẽ).\n",
        );
    }

    if !req.related_titles.is_empty() {
        let joined = req.related_titles.join(" | ");
        prompt.push_str(&format!(
            "\nBài viết đã có trong cùng danh mục (để tránh trùng lặp nội dung và giữ mạch nhất quán): {joined}\n"
        ));
    }

    if !req.extra_instruction.trim().is_empty() {
        prompt.push_str(&format!(
            "\nYêu cầu bổ sung từ Admin: {}\n",
            req.extra_instruction.trim()
        ));
    }

    prompt.push_str(&format!("\nChủ đề / Đoạn tóm tắt đầu vào:\n{topic}"));

    let (resp_json, used_model, search_queries, sources, mut warnings) =
        call_structured_with_optional_search(
            api_base,
            model,
            keys,
            &build_system_prompt(system_tone),
            prompt,
            build_article_schema(req.include_svg_diagram),
            0.45,
            req.use_web_search,
            topic,
        )
        .await?;

    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let mut raw_article: GeminiRawArticle =
        parse_gemini_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    let mut svg_url = None;
    if req.include_svg_diagram {
        let diagram_topic = if raw_article.svg_prompt.trim().is_empty() {
            raw_article.title.trim()
        } else {
            raw_article.svg_prompt.trim()
        };
        if !diagram_topic.is_empty() {
            match generate_svg_diagram_file(api_base, &used_model, keys, upload_dir, diagram_topic)
                .await
            {
                Ok(url) => {
                    let img_block = format!(
                        "<p><img src=\"{}\" alt=\"Sơ đồ minh họa\"></p>",
                        url
                    );
                    if raw_article.content_html.contains("<p>[[AI_SVG_DIAGRAM]]</p>") {
                        raw_article.content_html = raw_article
                            .content_html
                            .replace("<p>[[AI_SVG_DIAGRAM]]</p>", &img_block);
                    } else if raw_article.content_html.contains("[[AI_SVG_DIAGRAM]]") {
                        raw_article.content_html = raw_article
                            .content_html
                            .replace("[[AI_SVG_DIAGRAM]]", &img_block);
                    } else {
                        raw_article.content_html.push_str(&img_block);
                    }
                    svg_url = Some(url);
                }
                Err((_, err_msg)) => {
                    warnings.push(format!("Không thể vẽ sơ đồ SVG minh họa: {err_msg}"));
                }
            }
        }
    }

    Ok(sanitize_article_output(
        raw_article,
        used_model,
        sources,
        search_queries,
        svg_url,
        warnings,
    ))
}

pub async fn revise_article(
    api_base: &str,
    model: &str,
    system_tone: &str,
    keys: &[String],
    req: AiReviseRequest,
) -> Result<AiArticleOutput, (StatusCode, String)> {
    let sample_trimmed = req.sample_html.trim();
    if sample_trimmed.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Vui lòng nhập hoặc lấy bài viết mẫu từ trình soạn thảo trước khi sửa.".to_string(),
        ));
    }

    let sample_truncated: String = sample_trimmed.chars().take(MAX_HTML_INPUT_CHARS).collect();

    let (mode_instruction, temperature) = match req.revise_mode {
        ReviseMode::Content => (
            "Chế độ sửa: SỬA NỘI DUNG — Trau chuốt câu chữ, làm rõ ý còn mơ hồ, sửa lỗi diễn đạt/chính tả, giữ nguyên các thẻ ảnh /uploads/... hiện có.",
            0.35,
        ),
        ReviseMode::Format => (
            "Chế độ sửa: SỬA LẠI FORMAT — Giữ nguyên tối đa thông tin và ý nghĩa gốc, sắp xếp lại bố cục HTML thật đẹp (<h2>, <h3>, <ul>/<ol>, <strong>, <blockquote>), chuẩn hóa chính tả.",
            0.2,
        ),
        ReviseMode::Both => (
            "Chế độ sửa: SỬA CẢ NỘI DUNG & FORMAT — Vừa tối ưu, làm mượt nội dung, vừa tái cấu trúc HTML chuyên nghiệp, dễ tra cứu.",
            0.35,
        ),
        ReviseMode::Expand => (
            "Chế độ sửa: MỞ RỘNG CHI TIẾT — Phát triển sâu hơn các ý trong bài mẫu: thêm giải thích cụ thể, ví dụ thực tế, lưu ý quan trọng và các bước chi tiết.",
            0.45,
        ),
        ReviseMode::Shorten => (
            "Chế độ sửa: RÚT GỌN SÚC TÍCH — Cô đọng bài viết còn khoảng 40-60% độ dài gốc, giữ lại toàn bộ thông tin cốt lõi dưới dạng gạch đầu dòng rõ ràng.",
            0.25,
        ),
        ReviseMode::ToSop => (
            "Chế độ sửa: CHUYỂN THÀNH QUY TRÌNH (SOP) — Tổ chức lại bài mẫu thành chuẩn SOP gồm: Mục tiêu, Điều kiện chuẩn bị, Các bước thực hiện đánh số, Lưu ý & Xử lý lỗi.",
            0.35,
        ),
        ReviseMode::FixGrammar => (
            "Chế độ sửa: SỬA CHÍNH TẢ & NGỮ PHÁP — Sửa toàn bộ lỗi chính tả tiếng Việt, dấu câu, lặp từ và chuẩn hóa thẻ HTML mà không làm thay đổi ý gốc.",
            0.15,
        ),
        ReviseMode::AddFaq => (
            "Chế độ sửa: BỔ SUNG MỤC HỎI & ĐÁP (FAQ) — Giữ nguyên nội dung bài mẫu hiện có (chỉ chuẩn hóa nhẹ format nếu cần) và bổ sung thêm mục `<h2>Câu hỏi thường gặp (FAQ)</h2>` ở cuối bài với 3-5 câu hỏi thực tế.",
            0.4,
        ),
    };

    let title_label = if req.sample_title.trim().is_empty() {
        "(Chưa có tiêu đề — hãy đặt tiêu đề phù hợp)"
    } else {
        req.sample_title.trim()
    };

    let extra = if req.instruction.trim().is_empty() {
        "(Không có yêu cầu thêm)"
    } else {
        req.instruction.trim()
    };

    let prompt = format!(
        "Tác vụ: SỬA BÀI VIẾT TỪ BÀI VIẾT MẪU.\n\
         {mode_instruction}\n\
         Tiêu đề bài mẫu: {title_label}\n\
         Yêu cầu chỉnh sửa cụ thể từ Admin: {extra}\n\n\
         Nội dung bài viết mẫu:\n{sample_truncated}"
    );

    let payload = json!({
        "systemInstruction": { "parts": [{ "text": build_system_prompt(system_tone) }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "temperature": temperature,
            "responseMimeType": "application/json",
            "responseSchema": build_article_schema(false)
        }
    });

    let (resp_json, used_model, maybe_warn) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let raw_article: GeminiRawArticle =
        parse_gemini_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    Ok(sanitize_article_output(
        raw_article,
        used_model,
        Vec::new(),
        Vec::new(),
        None,
        maybe_warn.into_iter().collect(),
    ))
}

pub async fn revise_selection(
    api_base: &str,
    model: &str,
    system_tone: &str,
    keys: &[String],
    req: AiReviseSelectionRequest,
) -> Result<AiSelectionOutput, (StatusCode, String)> {
    let selected = req.selected_text.trim();
    if selected.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Hãy bôi đen đoạn văn bản cần sửa trong trình soạn thảo trước.".to_string(),
        ));
    }
    let truncated: String = selected.chars().take(MAX_SELECTION_CHARS).collect();

    let action_desc = match req.action {
        SelectionAction::Rewrite => "Viết lại đoạn văn bản này cho mượt mà, chuyên nghiệp và rõ ý hơn.",
        SelectionAction::Expand => "Mở rộng đoạn văn bản này chi tiết hơn, thêm giải thích hoặc ví dụ minh họa.",
        SelectionAction::Shorten => "Rút gọn đoạn văn bản này thật súc tích nhưng vẫn giữ đủ ý chính.",
        SelectionAction::FixGrammar => "Sửa lỗi chính tả, ngữ pháp, dấu câu của đoạn văn bản này, giữ nguyên ý.",
        SelectionAction::Custom => "Chỉnh sửa đoạn văn bản này theo đúng yêu cầu cụ thể của Admin.",
    };

    let prompt = format!(
        "Tác vụ: CHỈNH SỬA RIÊNG ĐOẠN VĂN ĐANG CHỌN.\n\
         Ngữ cảnh tiêu đề bài viết: {}\n\
         Thao tác: {action_desc}\n\
         Yêu cầu bổ sung: {}\n\n\
         Đoạn văn gốc:\n{truncated}\n\n\
         Trả về JSON gồm duy nhất trường `revised_html` chứa đoạn HTML sạch (dùng <p>, <strong>, <em>, <ul>, <li>, <code> phù hợp, KHÔNG thêm tiêu đề bài hay giải thích thừa).",
        if req.article_title.trim().is_empty() {
            "(Chưa có)"
        } else {
            req.article_title.trim()
        },
        if req.instruction.trim().is_empty() {
            "(Không có)"
        } else {
            req.instruction.trim()
        }
    );

    let schema = json!({
        "type": "OBJECT",
        "properties": { "revised_html": { "type": "STRING" } },
        "required": ["revised_html"]
    });

    let payload = json!({
        "systemInstruction": { "parts": [{ "text": build_system_prompt(system_tone) }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "temperature": if req.action == SelectionAction::FixGrammar { 0.15 } else { 0.35 },
            "responseMimeType": "application/json",
            "responseSchema": schema
        }
    });

    let (resp_json, used_model, maybe_warn) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    #[derive(Deserialize)]
    struct RawSelection {
        #[serde(default)]
        revised_html: String,
    }
    let parsed: RawSelection =
        parse_gemini_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    Ok(AiSelectionOutput {
        revised_html: sanitize_html(parsed.revised_html.trim()),
        model_used: used_model,
        warnings: maybe_warn.into_iter().collect(),
    })
}

pub async fn generate_meta(
    api_base: &str,
    model: &str,
    system_tone: &str,
    keys: &[String],
    req: AiMetaRequest,
) -> Result<AiMetaOutput, (StatusCode, String)> {
    let html_trimmed = req.content_html.trim();
    if html_trimmed.is_empty() && req.current_title.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Trình soạn thảo đang trống, hãy nhập nội dung trước khi sinh Tiêu đề/Mô tả/Tags.".to_string(),
        ));
    }
    let truncated: String = html_trimmed.chars().take(MAX_HTML_INPUT_CHARS).collect();

    let prompt = format!(
        "Tác vụ: Đọc nội dung bài viết dưới đây và đề xuất:\n\
         - `title`: Tiêu đề ngắn gọn, chuẩn xác (nếu tiêu đề hiện tại đã tốt có thể giữ hoặc tối ưu nhẹ).\n\
         - `description`: Mô tả ngắn súc tích 1-2 câu tóm tắt giá trị bài viết.\n\
         - `tags`: 3 đến 5 từ khóa ngắn gọn (không có #).\n\n\
         Tiêu đề hiện tại: {}\n\
         Nội dung HTML:\n{truncated}",
        if req.current_title.trim().is_empty() {
            "(Trống)"
        } else {
            req.current_title.trim()
        }
    );

    let schema = json!({
        "type": "OBJECT",
        "properties": {
            "title": { "type": "STRING" },
            "description": { "type": "STRING" },
            "tags": { "type": "ARRAY", "items": { "type": "STRING" } }
        },
        "required": ["title", "description", "tags"]
    });

    let payload = json!({
        "systemInstruction": { "parts": [{ "text": build_system_prompt(system_tone) }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "temperature": 0.3,
            "responseMimeType": "application/json",
            "responseSchema": schema
        }
    });

    let (resp_json, used_model, _) =
        call_text_model_with_fallback(api_base, model, keys, &payload).await?;
    let raw_text = extract_text_from_gemini_response(&resp_json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let parsed: GeminiRawMeta =
        parse_gemini_json(&raw_text).map_err(|e| (StatusCode::BAD_GATEWAY, e))?;

    Ok(AiMetaOutput {
        title: parsed.title.trim().to_string(),
        description: parsed.description.trim().to_string(),
        tags: normalize_tags(parsed.tags),
        model_used: used_model,
    })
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
) -> Result<Vec<AiModelInfo>, (StatusCode, String)> {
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
            if is_text_gemini_model(id) {
                let display_name = item
                    .get("displayName")
                    .and_then(|d| d.as_str())
                    .unwrap_or(id)
                    .to_string();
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
    Ok(text_list)
}

pub async fn list_models(api_base: &str, keys: &[String]) -> AiModelsResponse {
    if keys.is_empty() {
        return AiModelsResponse {
            models: recommended_default_models(),
            from_live_api: false,
            note: "Đang hiển thị danh sách mặc định (chưa có API Key trong .env).".to_string(),
        };
    }

    let Ok(client) = build_http_client() else {
        return AiModelsResponse {
            models: recommended_default_models(),
            from_live_api: false,
            note: "Không thể khởi tạo HTTP client, dùng danh sách mặc định.".to_string(),
        };
    };

    for key in keys {
        if let Ok(models) = fetch_models_with_single_key(client, api_base, key).await {
            if !models.is_empty() {
                return AiModelsResponse {
                    models,
                    from_live_api: true,
                    note: "Đã đồng bộ danh sách model mới nhất trực tiếp từ Google Gemini API."
                        .to_string(),
                };
            }
        }
    }

    AiModelsResponse {
        models: recommended_default_models(),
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
    let mut live_models: Option<Vec<AiModelInfo>> = None;
    let model_check = if text_model.trim().is_empty() {
        DEFAULT_GEMINI_MODEL
    } else {
        text_model.trim()
    };

    for (index, key) in keys.iter().enumerate() {
        match fetch_models_with_single_key(client, api_base, key).await {
            Ok(models) => {
                let count = models.len();
                if live_models.is_none() && !models.is_empty() {
                    live_models = Some(models);
                }
                match probe_text_generate_with_key(client, api_base, model_check, key).await {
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
                            if probe_text_generate_with_key(client, api_base, cand, key)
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
    let models = live_models.unwrap_or_else(recommended_default_models);
    Ok(AiTestResponse {
        ok,
        key_count: keys.len(),
        results,
        models,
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
          "content_html": "<h2>Bước 1</h2><p>Chạy app</p><script>alert(1)</script><img src=\"/uploads/a.png\" onerror=\"x()\">"
        }
        ```"##;
        let parsed: GeminiRawArticle = parse_gemini_json(raw).unwrap();
        let clean = sanitize_article_output(
            parsed,
            "gemini-4-hydrogen".to_string(),
            vec![],
            vec![],
            None,
            vec![],
        );
        assert_eq!(clean.title, "Hướng dẫn VPN");
        assert_eq!(clean.tags, vec!["vpn", "noi-bo"]);
        assert!(!clean.content_html.contains("<script>"));
        assert!(!clean.content_html.contains("onerror"));
        assert!(clean.content_html.contains(r#"<img src="/uploads/a.png">"#));
    }

    #[test]
    fn test_extract_and_validate_svg_sanitizes() {
        let valid = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\"><rect width=\"100\" height=\"50\"/></svg>\n```";
        assert!(extract_and_validate_svg(valid).is_ok());

        let xss = "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
        assert!(extract_and_validate_svg(xss).is_err());

        let xss_space = "<svg xmlns=\"http://www.w3.org/2000/svg\" onload =\"alert(1)\"></svg>";
        assert!(extract_and_validate_svg(xss_space).is_err());
    }
}
