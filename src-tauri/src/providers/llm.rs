use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

use crate::models::{
    AiConfig, AutocompleteResult, CapturedMessage, ContextAnalysisResult, LlmProviderKind,
    ProTestResult,
};

fn message_language(value: &str) -> Option<String> {
    let primary = value.trim().split(['-', '_']).next()?;
    if primary.len() != 2 || !primary.bytes().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(if primary.eq_ignore_ascii_case("ua") { "uk".into() } else { primary.to_ascii_lowercase() })
}

pub fn language_display_name(code: &str) -> &str {
    match code.trim().to_lowercase().as_str() {
        "ru" => "Русский",
        "uk" | "ua" => "Українська",
        "en" => "English",
        "pl" => "Polski",
        "de" => "Deutsch",
        "fr" => "Français",
        "es" => "Español",
        "it" => "Italiano",
        "pt" => "Português",
        "tr" => "Türkçe",
        "nl" => "Nederlands",
        "cs" => "Čeština",
        "zh" => "中文",
        "ja" => "日本語",
        "ko" => "한국어",
        _ => code,
    }
}

fn is_local_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| is_loopback(&url))
}

fn is_loopback(url: &reqwest::Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

fn build_http_client(local: bool, timeout_secs: u64) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(timeout_secs));
    if local {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

#[derive(Deserialize)]
struct OllamaTagsResp {
    models: Option<Vec<OllamaModelInfo>>,
}

#[derive(Deserialize)]
struct OllamaModelInfo {
    name: String,
}

fn ollama_request_error(error: reqwest::Error) -> String {
    let lang = crate::models::ui_language();
    if error.is_builder() {
        return lang.text(
            "Check the Ollama URL in AI settings. Include http:// or https://.",
            "Перевірте адресу Ollama у налаштуваннях ШІ. Вкажіть http:// або https://.",
            "Vérifiez l’URL d’Ollama dans les paramètres IA. Indiquez http:// ou https://.",
            "Проверьте адрес Ollama в настройках AI. Укажите http:// или https://.",
        ).to_string();
    }
    if error.is_timeout() {
        return lang.text(
            "Ollama timed out. Wait for the server and model to load, then retry.",
            "Час очікування Ollama минув. Дочекайтеся завантаження сервера й моделі та повторіть запит.",
            "Délai dépassé. Attendez le chargement d’Ollama et du modèle, puis réessayez.",
            "Ollama не ответила вовремя. Дождитесь загрузки сервера и модели и повторите запрос.",
        ).to_string();
    }
    if error.is_decode() {
        return lang.text(
            "Invalid Ollama response. Check the server URL in AI settings.",
            "Некоректна відповідь Ollama. Перевірте адресу сервера в налаштуваннях ШІ.",
            "Réponse Ollama non valide. Vérifiez l’URL du serveur dans les paramètres IA.",
            "Неверный формат ответа Ollama. Проверьте адрес сервера в настройках AI.",
        ).to_string();
    }
    // Show only the origin, even if the configured URL contains credentials or a query.
    if let Some(url) = error.url().filter(|url| error.is_connect() && is_loopback(url)) {
        let address = url.origin().ascii_serialization();
        return local_format!(lang,
            "Ollama is unavailable at {address}. Start Ollama and check the port in AI settings.",
            "Ollama недоступна за адресою {address}. Запустіть Ollama й перевірте порт у налаштуваннях ШІ.",
            "Ollama est inaccessible à l’adresse {address}. Lancez Ollama et vérifiez le port dans les paramètres IA.",
            "Ollama недоступна по адресу {address}. Запустите Ollama и проверьте порт в настройках AI.");
    }
    lang.text(
        "Could not reach Ollama. Check the server address and connection, then retry.",
        "Не вдалося зв’язатися з Ollama. Перевірте адресу сервера й з’єднання та повторіть запит.",
        "Impossible de joindre Ollama. Vérifiez l’adresse du serveur et la connexion, puis réessayez.",
        "Не удалось связаться с Ollama. Проверьте адрес сервера и соединение, затем повторите запрос.",
    ).to_string()
}

pub async fn fetch_ollama_models(base_url: &str) -> Result<Vec<String>, String> {
    let url = format!("{}/api/tags", base_url.trim().trim_end_matches('/'));
    // Local Ollama may still be discovering GPUs immediately after startup.
    let local = is_local_url(&url);
    let client = build_http_client(local, if local { 15 } else { 6 })?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(ollama_request_error)?;

    if !resp.status().is_success() {
        return Err(local_format!(crate::models::ui_language(),
                "Ollama returned {}",
                "Ollama повернула {}",
                "Ollama a renvoyé {}",
                "Ollama вернула статус {}", resp.status()));
    }

    let parsed: OllamaTagsResp = resp.json().await.map_err(ollama_request_error)?;

    let mut chat_models = Vec::new();
    let mut embed_models = Vec::new();
    for m in parsed.models.unwrap_or_default() {
        if m.name.to_lowercase().contains("embed") {
            embed_models.push(m.name);
        } else {
            chat_models.push(m.name);
        }
    }
    chat_models.extend(embed_models);
    Ok(chat_models)
}

async fn call_ollama(
    cfg: &AiConfig,
    system: &str,
    user_prompt: &str,
    image_b64: Option<&str>,
    _json_mode: bool,
    max_tokens: u32,
) -> Result<String, String> {
    let base = cfg.ollama_url.trim().trim_end_matches('/');
    if base.is_empty() || cfg.ollama_model.trim().is_empty() {
        return Err(crate::models::ui_language().text(
                "Set the Ollama URL and model in AI settings",
                "Укажіть адресу та модель Ollama в налаштуваннях ШІ",
                "Indiquez l’URL et le modèle Ollama dans les paramètres IA",
                "Укажите URL и модель Ollama в настройках AI",
            ).to_string());
    }
    let url = format!("{base}/api/chat");
    let client = build_http_client(is_local_url(&url), 90)?;

    let mut user_msg = json!({
        "role": "user",
        "content": user_prompt,
    });
    if let Some(img) = image_b64 {
        user_msg["images"] = json!([img]);
    }

    let make_body = |with_think: bool| {
        let mut body = json!({
            "model": cfg.ollama_model.trim(),
            "stream": false,
            "options": {
                "temperature": 0.3,
                "num_predict": max_tokens,
            },
            "messages": [
                { "role": "system", "content": system },
                user_msg
            ]
        });
        if with_think {
            // Disable chain-of-thought reasoning on Qwen3/3.5 & Gemma4 for sub-second autocomplete;
            // intentionally omit Ollama `format: "json"` grammar which can deadlock on Qwen3.5 templates.
            body["think"] = json!(false);
        }
        body
    };

    let mut resp = client
        .post(&url)
        .json(&make_body(true))
        .send()
        .await
        .map_err(ollama_request_error)?;

    // Retry without `think` flag if an older Ollama version rejects it
    if resp.status().as_u16() == 400 {
        let err_txt = resp.text().await.unwrap_or_default();
        if err_txt.to_lowercase().contains("think") {
            resp = client
                .post(&url)
                .json(&make_body(false))
                .send()
                .await
                .map_err(ollama_request_error)?;
        } else {
            return Err(format!("Ollama 400: {err_txt}"));
        }
    }

    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("Ollama {status}: {err_txt}"));
    }

    let v: Value = resp.json().await.map_err(ollama_request_error)?;
    v.pointer("/message/content")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .ok_or_else(|| crate::models::ui_language().text(
                "Empty Ollama response",
                "Порожня відповідь Ollama",
                "Réponse Ollama vide",
                "Пустой ответ от Ollama",
            ).to_string())
}

async fn call_openai_compatible(
    cfg: &AiConfig,
    api_key: Option<&str>,
    system: &str,
    user_prompt: &str,
    image_b64: Option<&str>,
    json_mode: bool,
    max_tokens: u32,
) -> Result<String, String> {
    let base = cfg.openai_base_url.trim().trim_end_matches('/');
    if base.is_empty() || cfg.openai_model.trim().is_empty() {
        return Err(crate::models::ui_language().text(
                "Set the base URL and model for the OpenAI-compatible API",
                "Укажіть базову адресу й модель сумісного з OpenAI API",
                "Indiquez l’URL de base et le modèle de l’API compatible OpenAI",
                "Укажите Base URL и модель OpenAI-совместимого API",
            ).to_string());
    }
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let local = is_local_url(&url);
    if !local && api_key.map(|k| k.trim().is_empty()).unwrap_or(true) {
        return Err(crate::models::ui_language().text(
                "Enter an OpenAI-compatible API key",
                "Введіть ключ сумісного з OpenAI API",
                "Saisissez une clé API compatible OpenAI",
                "Укажите API Key для OpenAI-совместимого API",
            ).to_string());
    }

    let client = build_http_client(local, 60)?;

    let user_content = if let Some(img) = image_b64 {
        json!([
            { "type": "text", "text": user_prompt },
            {
                "type": "image_url",
                "image_url": { "url": format!("data:image/png;base64,{img}") }
            }
        ])
    } else {
        json!(user_prompt)
    };

    let make_body = |with_json_fmt: bool| {
        let mut body = json!({
            "model": cfg.openai_model.trim(),
            "temperature": 0.3,
            "max_tokens": max_tokens,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user_content }
            ]
        });
        if with_json_fmt {
            body["response_format"] = json!({ "type": "json_object" });
        }
        body
    };

    let send_once = |with_json_fmt: bool| {
        let mut req = client.post(&url).json(&make_body(with_json_fmt));
        if let Some(k) = api_key {
            if !k.trim().is_empty() {
                req = req.bearer_auth(k.trim());
            }
        }
        req.send()
    };

    let mut resp = send_once(json_mode)
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "OpenAI API error: {e}",
                "Помилка OpenAI API: {e}",
                "Erreur de l’API OpenAI: {e}",
                "Ошибка OpenAI API: {e}"))?;

    if json_mode && resp.status().as_u16() == 400 {
        resp = send_once(false)
            .await
            .map_err(|e| local_format!(crate::models::ui_language(),
                "OpenAI API error: {e}",
                "Помилка OpenAI API: {e}",
                "Erreur de l’API OpenAI: {e}",
                "Ошибка OpenAI API: {e}"))?;
    }

    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("OpenAI API {status}: {err_txt}"));
    }

    let v: Value = resp
        .json()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Invalid OpenAI response: {e}",
                "Некоректна відповідь OpenAI: {e}",
                "Réponse OpenAI non valide: {e}",
                "Ошибка разбора ответа OpenAI API: {e}"))?;
    v.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .ok_or_else(|| crate::models::ui_language().text(
                "Empty OpenAI response",
                "Порожня відповідь OpenAI",
                "Réponse OpenAI vide",
                "Пустой ответ от OpenAI API",
            ).to_string())
}

async fn call_gemini(
    cfg: &AiConfig,
    api_key: Option<&str>,
    system: &str,
    user_prompt: &str,
    image_b64: Option<&str>,
    json_mode: bool,
    max_tokens: u32,
) -> Result<String, String> {
    let key = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| crate::models::ui_language().text(
                "Enter a Google Gemini API key",
                "Введіть ключ API Google Gemini",
                "Saisissez une clé API Google Gemini",
                "Укажите API Key для Google Gemini",
            ).to_string())?;
    let model = cfg.gemini_model.trim();
    if model.is_empty() {
        return Err(crate::models::ui_language().text(
                "Choose a Google Gemini model",
                "Виберіть модель Google Gemini",
                "Choisissez un modèle Google Gemini",
                "Укажите модель Google Gemini",
            ).to_string());
    }

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );
    let client = build_http_client(false, 60)?;

    let mut parts = vec![json!({ "text": user_prompt })];
    if let Some(img) = image_b64 {
        parts.push(json!({
            "inlineData": {
                "mimeType": "image/png",
                "data": img
            }
        }));
    }

    let mut gen_cfg = json!({
        "temperature": 0.3,
        "maxOutputTokens": max_tokens,
    });
    if json_mode {
        gen_cfg["responseMimeType"] = json!("application/json");
    }

    let body = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": gen_cfg,
    });

    let resp = client
        .post(&url)
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Gemini API error: {e}",
                "Помилка Gemini API: {e}",
                "Erreur de l’API Gemini: {e}",
                "Ошибка Gemini API: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("Gemini API {status}: {err_txt}"));
    }

    let v: Value = resp
        .json()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Invalid Gemini response: {e}",
                "Некоректна відповідь Gemini: {e}",
                "Réponse Gemini non valide: {e}",
                "Ошибка разбора ответа Gemini: {e}"))?;

    let parts_arr = v
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| crate::models::ui_language().text(
                "Empty Gemini response",
                "Порожня відповідь Gemini",
                "Réponse Gemini vide",
                "Пустой ответ от Gemini API",
            ).to_string())?;

    let joined: String = parts_arr
        .iter()
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("");

    if joined.trim().is_empty() {
        Err(crate::models::ui_language().text(
                "Gemini returned no text",
                "Gemini не повернула текст",
                "Aucun texte renvoyé par Gemini",
                "Пустой текст ответа от Gemini API",
            ).to_string())
    } else {
        Ok(joined)
    }
}

async fn call_anthropic(
    cfg: &AiConfig,
    api_key: Option<&str>,
    system: &str,
    user_prompt: &str,
    image_b64: Option<&str>,
    max_tokens: u32,
) -> Result<String, String> {
    let key = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| crate::models::ui_language().text(
                "Enter an Anthropic API key",
                "Введіть ключ API Anthropic",
                "Saisissez une clé API Anthropic",
                "Укажите API Key для Anthropic Claude",
            ).to_string())?;
    let model = cfg.anthropic_model.trim();
    if model.is_empty() {
        return Err(crate::models::ui_language().text(
                "Choose a Claude model",
                "Виберіть модель Claude",
                "Choisissez un modèle Claude",
                "Укажите модель Anthropic Claude",
            ).to_string());
    }

    let client = build_http_client(false, 60)?;

    let user_content = if let Some(img) = image_b64 {
        json!([
            {
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": "image/png",
                    "data": img
                }
            },
            { "type": "text", "text": user_prompt }
        ])
    } else {
        json!(user_prompt)
    };

    let body = json!({
        "model": model,
        "max_tokens": max_tokens,
        "temperature": 0.3,
        "system": system,
        "messages": [
            { "role": "user", "content": user_content }
        ]
    });

    let resp = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Anthropic API error: {e}",
                "Помилка Anthropic API: {e}",
                "Erreur de l’API Anthropic: {e}",
                "Ошибка Anthropic API: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("Anthropic API {status}: {err_txt}"));
    }

    let v: Value = resp
        .json()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Invalid Anthropic response: {e}",
                "Некоректна відповідь Anthropic: {e}",
                "Réponse Anthropic non valide: {e}",
                "Ошибка разбора ответа Anthropic: {e}"))?;

    let blocks = v
        .pointer("/content")
        .and_then(Value::as_array)
        .ok_or_else(|| crate::models::ui_language().text(
                "Empty Anthropic response",
                "Порожня відповідь Anthropic",
                "Réponse Anthropic vide",
                "Пустой ответ от Anthropic API",
            ).to_string())?;

    let joined: String = blocks
        .iter()
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("");

    if joined.trim().is_empty() {
        Err(crate::models::ui_language().text(
                "Anthropic returned no text",
                "Anthropic не повернув текст",
                "Aucun texte renvoyé par Anthropic",
                "Пустой текст ответа от Anthropic API",
            ).to_string())
    } else {
        Ok(joined)
    }
}

async fn chat_completion(
    cfg: &AiConfig,
    api_key: Option<&str>,
    system: &str,
    user_prompt: &str,
    image_b64: Option<&str>,
    json_mode: bool,
    max_tokens: u32,
) -> Result<String, String> {
    match cfg.provider {
        LlmProviderKind::Ollama => {
            call_ollama(cfg, system, user_prompt, image_b64, json_mode, max_tokens).await
        }
        LlmProviderKind::OpenaiCompatible => {
            call_openai_compatible(cfg, api_key, system, user_prompt, image_b64, json_mode, max_tokens)
                .await
        }
        LlmProviderKind::Gemini => {
            call_gemini(cfg, api_key, system, user_prompt, image_b64, json_mode, max_tokens).await
        }
        LlmProviderKind::Anthropic => {
            call_anthropic(cfg, api_key, system, user_prompt, image_b64, max_tokens).await
        }
    }
}

fn strip_think_blocks(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let mut text = String::new();
    let mut cursor = 0;
    while let Some(start) = lower[cursor..].find("<think>") {
        text.push_str(&raw[cursor..cursor + start]);
        cursor += start + "<think>".len();
        let Some(end) = lower[cursor..].find("</think>") else {
            // A truncated response must not paste the model's internal notes.
            return String::new();
        };
        cursor += end + "</think>".len();
    }
    text.push_str(&raw[cursor..]);
    text.trim().to_string()
}

fn extract_tag_value<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    // Only tag names are case-insensitive. Unicode case folding can change byte offsets.
    let low = block.to_ascii_lowercase();
    let s = low.find(&open)? + open.len();
    let e = low[s..].find(&close).map(|rel| s + rel).unwrap_or(block.len());
    let slice = block[s..e].trim();
    if slice.is_empty() {
        None
    } else {
        Some(slice)
    }
}

pub(crate) fn parse_tagged_context(
    raw: &str,
    native_code: &str,
) -> Option<ContextAnalysisResult> {
    let cleaned = strip_think_blocks(raw);
    let low = cleaned.to_ascii_lowercase();
    if !low.contains("<msg>") {
        return None;
    }

    let header_lang = extract_tag_value(&cleaned, "chat_lang").and_then(message_language);

    let mut messages = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel_start) = low[cursor..].find("<msg>") {
        let block_start = cursor + rel_start + "<msg>".len();
        let (block, next_cursor) = match low[block_start..].find("</msg>") {
            Some(rel_end) => (
                &cleaned[block_start..block_start + rel_end],
                block_start + rel_end + "</msg>".len(),
            ),
            None => (&cleaned[block_start..], cleaned.len()),
        };
        cursor = next_cursor;

        let Some(orig) = extract_tag_value(block, "orig") else {
            continue;
        };
        let sender = extract_tag_value(block, "sender")
            .filter(|s| !s.eq_ignore_ascii_case("null") && !s.eq_ignore_ascii_case("none"))
            .map(|s| s.to_string());
        let lang = extract_tag_value(block, "lang").and_then(message_language);
        let translated = extract_tag_value(block, "trans")
            .filter(|s| {
                !s.eq_ignore_ascii_case("null")
                    && !s.eq_ignore_ascii_case("none")
                    && !s.eq_ignore_ascii_case("same")
                    && !s.eq_ignore_ascii_case(orig)
            })
            .map(|s| s.to_string());

        messages.push(CapturedMessage {
            id: format!("m-{}", messages.len()),
            sender,
            original: orig.to_string(),
            translated,
            detected_lang: lang,
        });
    }

    if messages.is_empty() {
        return None;
    }

    // Prefer the language of the latest non-native message (models sometimes put native lang in <chat_lang>)
    let last_non_native_lang = messages
        .iter()
        .rev()
        .filter_map(|m| m.detected_lang.as_deref())
        .find(|&l| l != native_code)
        .map(|s| s.to_string());

    let detected_language = last_non_native_lang
        .or(header_lang)
        .or_else(|| messages.last().and_then(|m| m.detected_lang.clone()))
        .unwrap_or_else(|| native_code.to_string());

    let needs_translation =
        detected_language != native_code || messages.iter().any(|m| m.translated.is_some());

    Some(ContextAnalysisResult {
        detected_language_name: language_display_name(&detected_language).to_string(),
        detected_language,
        needs_translation,
        messages,
    })
}

/// Strips `<think>...</think>` blocks and markdown code fences, extracts the JSON object,
/// and recovers cleanly from minor model formatting glitches or max-token truncation.
pub(crate) fn extract_json_object(raw: &str) -> Result<Value, String> {
    let text = strip_think_blocks(raw);
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Ok(v);
    }

    let Some(start) = trimmed.find('{') else {
        return Err(crate::models::ui_language().text(
                "The model returned invalid JSON",
                "Модель повернула некоректний JSON",
                "Le modèle a renvoyé un JSON non valide",
                "Модель вернула некорректный JSON",
            ).to_string());
    };
    let slice = match trimmed.rfind('}') {
        Some(end) if end > start => &trimmed[start..=end],
        _ => &trimmed[start..],
    };

    if let Ok(v) = serde_json::from_str::<Value>(slice) {
        return Ok(v);
    }

    // Repair 1: escape raw newlines/tabs, fix invalid \' escapes & trailing commas
    let sanitized = sanitize_json_strings(slice);
    if let Ok(v) = serde_json::from_str::<Value>(&sanitized) {
        return Ok(v);
    }

    // Repair 2: recover truncated `"messages": [ {...}, {...}, <cut>` arrays cleanly
    if let Some(recovered) = recover_truncated_messages_json(&sanitized) {
        return Ok(recovered);
    }

    Err(crate::models::ui_language().text(
                "The model returned invalid JSON",
                "Модель повернула некоректний JSON",
                "Le modèle a renvoyé un JSON non valide",
                "Модель вернула некорректный JSON",
            ).to_string())
}

fn sanitize_json_strings(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    let mut in_str = false;
    let mut escaped = false;
    for ch in input.chars() {
        if in_str {
            if escaped {
                // Only valid JSON escapes after backslash are ", \, /, b, f, n, r, t, u
                if matches!(ch, '"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't' | 'u') {
                    out.push('\\');
                    out.push(ch);
                } else {
                    // Drop invalid backslash (e.g. \' -> ')
                    out.push(ch);
                }
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
                out.push(ch);
            } else if ch == '\n' {
                out.push_str("\\n");
            } else if ch == '\r' {
                // skip raw CR
            } else if ch == '\t' {
                out.push_str("\\t");
            } else {
                out.push(ch);
            }
        } else {
            if ch == '"' {
                in_str = true;
            }
            out.push(ch);
        }
    }
    out.replace(",]", "]").replace(",}", "}")
}

fn recover_truncated_messages_json(input: &str) -> Option<Value> {
    let msg_key_idx = input.find("\"messages\"")?;
    let arr_open_rel = input[msg_key_idx..].find('[')?;
    let arr_start = msg_key_idx + arr_open_rel + 1;

    // Walk objects inside the messages array and track the byte end of each complete `{...}`
    let bytes = input.as_bytes();
    let mut i = arr_start;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut last_complete_obj_end: Option<usize> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    if depth > 0 {
                        depth -= 1;
                        if depth == 0 {
                            last_complete_obj_end = Some(i + 1);
                        }
                    }
                }
                b']' if depth == 0 => break,
                _ => {}
            }
        }
        i += 1;
    }

    let cut = last_complete_obj_end?;
    let candidate = format!("{} ]}}", &input[..cut]);
    serde_json::from_str::<Value>(&candidate).ok()
}

pub(crate) fn normalize_completion_suffix(draft: &str, raw_suggestion: &str) -> Option<String> {
    let mut s = raw_suggestion.trim_matches(|c| c == '\r' || c == '\n');
    // Strip wrapping quotes if LLM enclosed the suggestion in quotes
    s = s.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
        .or_else(|| s.strip_prefix('«').and_then(|v| v.strip_suffix('»')))
        .unwrap_or(s);
    if s.trim().is_empty() {
        return None;
    }

    if draft.is_empty() {
        return Some(s.trim().to_string());
    }

    // If model echoed the draft prefix at the start, strip it so Tab never duplicates text
    let draft_trim_end = draft.trim_end();
    if let Some(rest) = s.strip_prefix(draft) {
        s = rest;
    } else if !draft_trim_end.is_empty() {
        let s_low = s.to_lowercase();
        let d_low = draft_trim_end.to_lowercase();
        if s_low.starts_with(&d_low) {
            let byte_cut = s
                .char_indices()
                .nth(draft_trim_end.chars().count())
                .map(|(idx, _)| idx)
                .unwrap_or(s.len());
            s = &s[byte_cut..];
        }
    }

    if draft.ends_with(char::is_whitespace) {
        s = s.trim_start();
    }
    if s.trim().is_empty() {
        return None;
    }

    // Ensure clean space after sentence/comma punctuation if draft didn't end with space
    let last_draft_ch = draft.chars().last();
    let first_sug_ch = s.chars().next();
    let needs_space = match (last_draft_ch, first_sug_ch) {
        (Some(ld), Some(fs))
            if matches!(ld, ',' | '.' | '!' | '?' | ':' | ';')
                && !fs.is_whitespace()
                && !matches!(fs, '.' | ',' | '!' | '?') =>
        {
            true
        }
        _ => false,
    };

    if needs_space {
        Some(format!(" {s}"))
    } else {
        Some(s.to_string())
    }
}

pub async fn analyze_context(
    cfg: &AiConfig,
    api_key: Option<&str>,
    raw_context: &str,
    image_b64: Option<&str>,
) -> Result<ContextAnalysisResult, String> {
    let native_code = cfg.native_language.trim().to_lowercase();
    let native_name = language_display_name(&native_code);

    if raw_context.trim().is_empty() && image_b64.is_none() {
        return Ok(ContextAnalysisResult {
            detected_language: native_code.clone(),
            detected_language_name: native_name.to_string(),
            needs_translation: false,
            messages: Vec::new(),
        });
    }

    let system = format!(
        "Extract the recent chat/email messages shown above an input box and translate every non-{native_name} message into {native_name} (ISO code: {native_code}).\n\
         Use ONLY these exact tags for EVERY message (no markdown, no explanations):\n\
         <chat_lang>2-letter ISO code of the interlocutor's language</chat_lang>\n\
         <msg>\n\
         <sender>sender name</sender>\n\
         <lang>2-letter ISO code</lang>\n\
         <orig>merged original text of this message</orig>\n\
         <trans>MANDATORY full translation of <orig> into {native_name} (if <lang> is already {native_code}, write SAME)</trans>\n\
         </msg>\n\
         Rules:\n\
         - CRITICAL: OCR wraps long messages across many lines. Merge wrapped lines of the same message into ONE <msg>. Preserve paragraph breaks.\n\
         - Include up to the 5-6 most recent meaningful messages in chronological order (oldest first, newest last).\n\
         - Ignore system notices ('joined via an invite link', 'turned on disappearing messages'), sidebar chat lists, buttons, and stray timestamps.\n\
         - NEVER leave <trans> blank. Always write the full {native_name} translation inside <trans>...</trans> whenever <lang> != {native_code}.\n\
         - Keep all URLs intact (never translate domains/URLs; fix obvious OCR typos like bgps:// -> https://, qithub.com -> github.com)."
    );

    // Keep the newest tail of captured text (newest messages are always at the bottom above the input)
    let tail_context: String = {
        let chars: Vec<char> = raw_context.chars().collect();
        if chars.len() > 2400 {
            chars[chars.len() - 2400..].iter().collect()
        } else {
            raw_context.to_string()
        }
    };

    let user_prompt = if image_b64.is_some() {
        if tail_context.trim().is_empty() {
            format!(
                "Read all recent messages from this screenshot above the input box, merge wrapped lines into whole messages, and translate EVERY non-{native_name} message into {native_name} inside <trans>...</trans>."
            )
        } else {
            format!(
                "Read all recent messages from this screenshot (OCR hint below), merge wrapped lines into whole messages, and translate EVERY non-{native_name} message into {native_name} inside <trans>...</trans>.\n\nHint:\n{}",
                tail_context.chars().take(1500).collect::<String>()
            )
        }
    } else {
        format!(
            "Extract all recent messages from the captured text below, merge wrapped lines into whole messages, and translate EVERY non-{native_name} message into {native_name} inside <trans>...</trans>.\n\nCaptured text:\n{tail_context}"
        )
    };

    let raw_out = chat_completion(cfg, api_key, &system, &user_prompt, image_b64, false, 2600).await?;

    // Primary parser: quote-proof tagged <msg> format; fallback to JSON
    let mut result = if let Some(parsed) = parse_tagged_context(&raw_out, &native_code) {
        parsed
    } else {
        let val = extract_json_object(&raw_out)?;

        let detected_language = val
            .get("detectedLanguage")
            .and_then(Value::as_str)
            .and_then(message_language)
            .unwrap_or_else(|| native_code.clone());

        let mut messages = Vec::new();
        if let Some(arr) = val.get("messages").and_then(Value::as_array) {
            for (idx, item) in arr.iter().enumerate() {
                let original = item
                    .get("original")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if original.is_empty() {
                    continue;
                }
                let sender = item
                    .get("sender")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                let lang = item
                    .get("lang")
                    .and_then(Value::as_str)
                    .and_then(message_language);
                let translated = item
                    .get("translated")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| {
                        !s.is_empty()
                            && !s.eq_ignore_ascii_case("same")
                            && !s.eq_ignore_ascii_case(original)
                    })
                    .map(|s| s.to_string());

                messages.push(CapturedMessage {
                    id: format!("m-{idx}"),
                    sender,
                    original: original.to_string(),
                    translated,
                    detected_lang: lang,
                });
            }
        }

        let needs_translation =
            detected_language != native_code || messages.iter().any(|m| m.translated.is_some());

        ContextAnalysisResult {
            detected_language_name: language_display_name(&detected_language).to_string(),
            detected_language,
            needs_translation,
            messages,
        }
    };

    // Safety net: if the model detected non-native messages but left any <trans> empty,
    // fill missing translations automatically in one quick pass.
    let missing_indices: Vec<usize> = result
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            if m.translated.is_some() {
                return false;
            }
            let msg_lang = m
                .detected_lang
                .as_deref()
                .unwrap_or(&result.detected_language);
            msg_lang != native_code
        })
        .map(|(i, _)| i)
        .collect();

    if !missing_indices.is_empty() {
        let mut batch_in = String::new();
        for &idx in &missing_indices {
            batch_in.push_str(&format!("<m{idx}>\n{}\n</m{idx}>\n", result.messages[idx].original));
        }
        let tr_sys = format!(
            "Translate each tagged message into natural {native_name}. Keep the exact <mN>...</mN> tags and keep all URLs intact. Output ONLY the translated tags."
        );
        if let Ok(tr_raw) = chat_completion(cfg, api_key, &tr_sys, &batch_in, None, false, 2000).await {
            let tr_clean = strip_think_blocks(&tr_raw);
            for &idx in &missing_indices {
                let tag = format!("m{idx}");
                if let Some(tr_txt) = extract_tag_value(&tr_clean, &tag) {
                    if !tr_txt.eq_ignore_ascii_case(&result.messages[idx].original) {
                        result.messages[idx].translated = Some(tr_txt.to_string());
                        result.needs_translation = true;
                    }
                }
            }
        }
    }

    Ok(result)
}

pub(crate) fn format_user_profile_context(cfg: &AiConfig) -> String {
    let mut lines = Vec::new();
    let tasks: String = cfg.user_tasks.trim().chars().take(600).collect();
    let style: String = cfg.user_style.trim().chars().take(400).collect();
    let interests: String = cfg.user_interests.trim().chars().take(500).collect();

    if !tasks.is_empty() {
        lines.push(format!("- Current role & tasks: {tasks}"));
    }
    if !style.is_empty() {
        lines.push(format!("- Preferred communication style: {style}"));
    }
    if !interests.is_empty() {
        lines.push(format!("- Interests & background: {interests}"));
    }

    if lines.is_empty() {
        String::new()
    } else {
        format!(
            "About the user (adapt tone, ideas, and phrasing naturally to this persona without forcing irrelevant details):\n{}",
            lines.join("\n")
        )
    }
}

pub async fn generate_autocomplete(
    cfg: &AiConfig,
    api_key: Option<&str>,
    messages: &[CapturedMessage],
    reply_to: Option<&CapturedMessage>,
    draft: &str,
    target_lang: &str,
) -> Result<AutocompleteResult, String> {
    let native_code = cfg.native_language.trim().to_lowercase();
    let native_name = language_display_name(&native_code);
    let target_name = language_display_name(target_lang);
    let profile_block = format_user_profile_context(cfg);

    let (sender_label, incoming_block) = if let Some(rt) = reply_to {
        let who = rt.sender.as_deref().unwrap_or("the sender");
        let body = rt.translated.as_deref().unwrap_or(&rt.original);
        (
            who.to_string(),
            format!("INCOMING MESSAGE (written BY {who}, sent TO YOU):\n\"\"\"{body}\"\"\""),
        )
    } else {
        let recent: Vec<String> = messages
            .iter()
            .rev()
            .take(3)
            .rev()
            .map(|m| {
                let who = m.sender.as_deref().unwrap_or("Sender");
                let body = m.translated.as_deref().unwrap_or(&m.original);
                format!("{who}: {body}")
            })
            .collect();
        let last_sender = messages
            .last()
            .and_then(|m| m.sender.clone())
            .unwrap_or_else(|| "the sender".to_string());
        let blk = if recent.is_empty() {
            "(no incoming message context)".to_string()
        } else {
            format!(
                "INCOMING MESSAGES (written BY the other person, sent TO YOU):\n{}",
                recent.join("\n---\n")
            )
        };
        (last_sender, blk)
    };

    let profile_rule = if !profile_block.is_empty() {
        " Respect the user's persona, communication style, tasks, and interests when relevant."
    } else {
        ""
    };

    let role_clarity = format!(
        "ROLE CLARITY (CRITICAL):\n\
         - The INCOMING MESSAGE was written BY {sender_label} TO THE USER.\n\
         - YOU are writing AS THE USER replying BACK TO {sender_label}.\n\
         - NEVER write from {sender_label}'s perspective! NEVER address the user by the user's own name \
           (e.g., if the incoming message greets 'Владимир' or 'John', YOU ARE that person replying BACK TO {sender_label} — NEVER greet yourself!)."
    );

    let system = if draft.trim().is_empty() {
        format!(
            "You are an inline reply autocomplete assistant helping THE USER write a reply.\n\
             {role_clarity}\n\
             - Suggest 4 concise, natural reply drafts in {native_name} (user can translate later to {target_name} if needed).{profile_rule}\n\
             - Vary options slightly (interested, polite decline/busy, clarifying question, brief).\n\
             - Return ONLY JSON: {{\"suggestions\":[\"...\",\"...\",\"...\",\"...\"]}}"
        )
    } else {
        format!(
            "You are an inline ghost-text autocomplete assistant (like Gmail Smart Compose) helping THE USER finish their reply.\n\
             {role_clarity}\n\
             - Continue the user's current draft naturally in the EXACT same language as the draft.{profile_rule}\n\
             - Return 4 distinct continuation suffixes that append right after the last character of the draft.\n\
             - CRITICAL: Do NOT repeat the draft text itself; return ONLY the text to append.\n\
             - Include a leading space when starting a new word if the draft does not already end with a space.\n\
             - Return ONLY JSON: {{\"suggestions\":[\"...\",\"...\",\"...\",\"...\"]}}"
        )
    };

    let profile_section = if profile_block.is_empty() {
        String::new()
    } else {
        format!("{profile_block}\n\n")
    };

    let user_prompt = format!(
        "{profile_section}{incoming_block}\n\n\
         YOUR REPLY BACK TO {sender_label} (continue from your draft below):\n\
         Draft: \"\"\"{draft}\"\"\"\n\n\
         Return JSON with 4 natural continuations of YOUR reply to {sender_label}."
    );

    let raw_out = chat_completion(cfg, api_key, &system, &user_prompt, None, true, 320).await?;
    let mut suggestions = Vec::new();
    if let Ok(val) = extract_json_object(&raw_out) {
        if let Some(arr) = val.get("suggestions").and_then(Value::as_array) {
            for item in arr {
                if let Some(raw_s) = item.as_str() {
                    if let Some(clean) = normalize_completion_suffix(draft, raw_s) {
                        if !suggestions.iter().any(|existing: &String| existing == &clean) {
                            suggestions.push(clean);
                        }
                    }
                }
            }
        }
    } else {
        // Fallback: extract numbered/bulleted lines if model skipped JSON syntax
        for line in strip_think_blocks(&raw_out).lines() {
            let trimmed = line
                .trim()
                .trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | '•'))
                .trim();
            if trimmed.is_empty() || trimmed.starts_with('{') || trimmed.starts_with('}') {
                continue;
            }
            if let Some(clean) = normalize_completion_suffix(draft, trimmed) {
                if !suggestions.iter().any(|existing: &String| existing == &clean) {
                    suggestions.push(clean);
                }
            }
            if suggestions.len() >= 4 {
                break;
            }
        }
    }

    Ok(AutocompleteResult { suggestions })
}

pub async fn translate_reply(
    cfg: &AiConfig,
    api_key: Option<&str>,
    text: &str,
    target_lang: &str,
    messages: &[CapturedMessage],
    reply_to: Option<&CapturedMessage>,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let target_name = language_display_name(target_lang);

    let ctx_hint = if let Some(rt) = reply_to {
        format!(
            "\n\nTarget message being replied to (for tone & formality only, do NOT translate this):\n{}",
            rt.original
        )
    } else {
        let ctx_tail: Vec<String> = messages
            .iter()
            .rev()
            .take(4)
            .rev()
            .map(|m| m.original.clone())
            .collect();
        if ctx_tail.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nConversation context (for tone & formality only, do NOT translate this):\n{}",
                ctx_tail.join("\n")
            )
        }
    };

    let style_hint = if !cfg.user_style.trim().is_empty() {
        format!(
            " Follow the user's preferred communication style: {}.",
            cfg.user_style.trim().chars().take(240).collect::<String>()
        )
    } else {
        String::new()
    };

    let system = format!(
        "Translate the user's reply naturally and idiomatically into {target_name} ({target_lang}). \
         Match the tone and formality of the conversation.{style_hint} \
         Return ONLY the translated message text — no explanations, no quotes, no prefixes."
    );

    let user_prompt = format!("Reply to translate:\n{text}{ctx_hint}");
    let out = chat_completion(cfg, api_key, &system, &user_prompt, None, false, 800).await?;
    let cleaned = strip_think_blocks(&out).trim_matches('"').trim().to_string();
    if cleaned.is_empty() {
        Err(crate::models::ui_language().text(
                "The translation was empty",
                "Модель повернула порожній переклад",
                "Traduction vide",
                "Пустой перевод от модели",
            ).to_string())
    } else {
        Ok(cleaned)
    }
}

pub async fn test_llm_connection(cfg: &AiConfig, api_key: Option<&str>) -> ProTestResult {
    let started = Instant::now();
    match chat_completion(
        cfg,
        api_key,
        "Reply with exact JSON: {\"ok\":true}",
        "ping",
        None,
        true,
        40,
    )
    .await
    {
        Ok(_) => ProTestResult {
            ok: true,
            message: local_format!(crate::models::ui_language(),
                "Connected ({} ms)",
                "Підключено ({} мс)",
                "Connexion établie ({} ms)",
                "Подключено успешно ({} мс)", started.elapsed().as_millis()),
            unread_count: None,
        },
        Err(err) => ProTestResult {
            ok: false,
            message: err,
            unread_count: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_model_detection_checks_the_host() {
        assert!(is_local_url("http://localhost:11434/api/tags"));
        assert!(is_local_url("http://[::1]:11434"));
        assert!(!is_local_url("https://example.org/localhost"));
        assert!(!is_local_url("https://localhost.example.org"));
    }

    #[test]
    fn extracts_json_through_think_tags_and_fences() {
        let raw = "<think>reasoning here</think>\n```json\n{\"suggestions\":[\" world\", \" there\"]}\n```";
        let v = extract_json_object(raw).unwrap();
        assert_eq!(v["suggestions"][0], " world");
    }

    #[test]
    fn recovers_truncated_messages_json_and_raw_newlines() {
        let truncated = "{\"detectedLanguage\":\"en\",\"messages\":[{\"sender\":\"Can\",\"original\":\"Line 1\nLine 2\",\"translated\":\"Строка 1\"},{\"sender\":\"Can\",\"original\":\"Cut off mid-str";
        let v = extract_json_object(truncated).unwrap();
        assert_eq!(v["detectedLanguage"], "en");
        assert_eq!(v["messages"].as_array().unwrap().len(), 1);
        assert_eq!(v["messages"][0]["translated"], "Строка 1");
    }

    #[test]
    fn parses_tagged_context_with_unescaped_quotes_and_derives_language() {
        let tagged = "<chat_lang>ru</chat_lang>\n<msg>\n<sender>Can</sender>\n<lang>en</lang>\n<orig>For the Apart \"Rogue AI\" hackathon check https://welockai.com</orig>\n<trans>Для хакатона \"Rogue AI\" смотрите https://welockai.com</trans>\n</msg>";
        let parsed = parse_tagged_context(tagged, "ru").unwrap();
        assert_eq!(parsed.detected_language, "en");
        assert!(parsed.needs_translation);
        assert_eq!(parsed.messages.len(), 1);
        assert_eq!(parsed.messages[0].sender.as_deref(), Some("Can"));
        assert!(parsed.messages[0].translated.as_deref().unwrap().contains("\"Rogue AI\""));
    }

    #[test]
    fn formats_user_profile_context_only_for_populated_fields() {
        let mut cfg = AiConfig::default();
        assert!(format_user_profile_context(&cfg).is_empty());

        cfg.user_tasks = "Разрабатываю AI-инструменты".to_string();
        cfg.user_style = "Коротко и дружелюбно".to_string();
        cfg.user_interests = "Локальные LLM, музыка".to_string();
        let ctx = format_user_profile_context(&cfg);
        assert!(ctx.contains("Разрабатываю AI-инструменты"));
        assert!(ctx.contains("Коротко и дружелюбно"));
        assert!(ctx.contains("Локальные LLM, музыка"));
    }

    #[test]
    fn language_tags_use_the_primary_code_and_ignore_invalid_values() {
        assert_eq!(message_language("fr-CA").as_deref(), Some("fr"));
        assert_eq!(message_language("UA").as_deref(), Some("uk"));
        assert_eq!(message_language("unknown"), None);
        assert_eq!(message_language("??"), None);
    }

    #[tokio::test]
    async fn unreachable_ollama_reports_the_port_without_private_url_parts() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let cfg = AiConfig {
            ollama_url: format!("http://user:secret@{addr}/private"),
            ..AiConfig::default()
        };
        let tags = fetch_ollama_models(&cfg.ollama_url).await.unwrap_err();
        let chat = call_ollama(&cfg, "", "ping", None, false, 1).await.unwrap_err();
        assert_eq!(tags, chat);
        assert!(tags.contains(&format!("http://{addr}")), "{tags}");
        assert!(!tags.contains("secret"));
        assert!(!tags.contains("private"));
        assert!(!tags.contains("error sending request"));
    }

    #[tokio::test]
    async fn invalid_ollama_address_does_not_expose_the_configured_url() {
        let error = fetch_ollama_models("not a url/secret").await.unwrap_err();
        assert!(error.contains("http://"));
        assert!(!error.contains("secret"));
    }

    #[tokio::test]
    async fn ollama_chat_handles_legacy_retry_suggestions_and_translation() {
        use tiny_http::{Response, Server};

        let server = Server::http("127.0.0.1:0").unwrap();
        let cfg = AiConfig {
            ollama_url: format!("http://{}", server.server_addr()),
            ollama_model: "fixture".into(),
            provider: LlmProviderKind::Ollama,
            ..AiConfig::default()
        };
        let provider = std::thread::spawn(move || {
            for (i, content) in [
                "unsupported field think",
                r#"{"suggestions":["«Дякую, завтра»", " завтра", " сьогодні"]}"#,
                "<think>notes</think>Merci, à demain !",
                "<think>unfinished",
                "  ",
            ].iter().enumerate() {
                let mut req = server.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
                assert_eq!(req.url(), "/api/chat");
                let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
                assert_eq!(body["model"], "fixture");
                assert_eq!(body["stream"], false);
                if i == 1 {
                    assert!(body.get("think").is_none());
                } else {
                    assert_eq!(body["think"], false);
                }
                if i == 2 {
                    assert!(body["messages"][0]["content"].as_str().unwrap().contains("Français"));
                }
                let response = if i == 0 {
                    Response::from_string(*content).with_status_code(400)
                } else {
                    Response::from_string(json!({"message":{"content": content}}).to_string())
                };
                req.respond(response).unwrap();
            }
        });
        let result = generate_autocomplete(&cfg, None, &[], None, "Дякую,", "fr").await.unwrap();
        assert_eq!(result.suggestions, [" завтра", " сьогодні"]);
        let translated = translate_reply(&cfg, None, "Дякую, завтра", "fr", &[], None).await.unwrap();
        assert_eq!(translated, "Merci, à demain !");
        assert!(translate_reply(&cfg, None, "Hi", "fr", &[], None).await.is_err());
        assert!(!test_llm_connection(&cfg, None).await.ok);
        provider.join().unwrap();
    }

    #[test]
    fn unicode_quoted_suggestions_keep_their_content() {
        assert_eq!(normalize_completion_suffix("", "«Дякую!»").as_deref(), Some("Дякую!"));
        assert_eq!(normalize_completion_suffix("Oui", "«Oui, demain»").as_deref(), Some(", demain"));
        assert_eq!(normalize_completion_suffix("", "«»"), None);
        assert_eq!(normalize_completion_suffix("Yes ", " please").as_deref(), Some("please"));
    }

    #[test]
    fn unicode_before_and_inside_tags_does_not_shift_offsets() {
        let raw = "İ<MSG><Sender>İpek</Sender><ORIG>İyi günler 🙂</ORIG></MSG>\n<msg><orig>Привіт</orig></msg>";
        let parsed = parse_tagged_context(raw, "en").unwrap();
        assert_eq!(parsed.messages.len(), 2);
        assert_eq!(parsed.messages[0].sender.as_deref(), Some("İpek"));
        assert_eq!(parsed.messages[0].original, "İyi günler 🙂");
        assert_eq!(parsed.messages[1].original, "Привіт");
    }

    #[test]
    fn incomplete_thinking_is_never_used_as_a_reply() {
        assert!(strip_think_blocks("<think>unfinished").is_empty());
        assert_eq!(strip_think_blocks("<THINK>hidden</THINK>Bonjour"), "Bonjour");
    }

    #[test]
    fn normalizes_autocomplete_suffix_without_duplicating_draft() {
        assert_eq!(
            normalize_completion_suffix("Привет, ", "Привет, как дела?").as_deref(),
            Some("как дела?")
        );
        assert_eq!(
            normalize_completion_suffix("Привет,", "как дела?").as_deref(),
            Some(" как дела?")
        );
        assert_eq!(
            normalize_completion_suffix("При", "вет, скоро буду").as_deref(),
            Some("вет, скоро буду")
        );
        assert_eq!(
            normalize_completion_suffix("", "\"Добрый день!\"").as_deref(),
            Some("Добрый день!")
        );
    }
}
