use chrono::Utc;
use mailparse::{parse_headers, parse_mail, MailHeaderMap, ParsedMail};
use native_tls::TlsConnector;
use regex::Regex;
use serde::Deserialize;
use std::sync::OnceLock;

use crate::models::{GmailProConfig, MessengerId, ProTestResult, RawNotificationEvent, SourceKind};

fn parse_from_header(raw_from: &str) -> (String, Option<String>) {
    // Handles `Display Name <user@example.com>` or bare `user@example.com`
    let trimmed = raw_from.trim();
    if let (Some(lt), Some(gt)) = (trimmed.find('<'), trimmed.rfind('>')) {
        if lt < gt {
            let email = trimmed[lt + 1..gt].trim().to_string();
            let name = trimmed[..lt].trim().trim_matches('"').trim().to_string();
            if !name.is_empty() {
                return (name, Some(email));
            }
            return (email.clone(), Some(email));
        }
    }
    (trimmed.to_string(), Some(trimmed.to_string()))
}

fn decode_basic_html_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&laquo;", "«")
        .replace("&raquo;", "»")
}

fn strip_html_to_text(html: &str) -> String {
    static RE_STYLE_SCRIPT: OnceLock<Regex> = OnceLock::new();
    static RE_TAG: OnceLock<Regex> = OnceLock::new();

    let re_ss = RE_STYLE_SCRIPT.get_or_init(|| {
        Regex::new(r"(?is)<(?:style|script|head)[^>]*>.*?</(?:style|script|head)>").unwrap()
    });
    let re_tag = RE_TAG.get_or_init(|| Regex::new(r"(?s)<[^>]*>").unwrap());

    let no_blocks = re_ss.replace_all(html, " ");
    let no_tags = re_tag.replace_all(&no_blocks, " ");
    decode_basic_html_entities(&no_tags)
}

fn clean_snippet(raw: &str, max_chars: usize) -> Option<String> {
    let decoded = decode_basic_html_entities(raw);
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    let count = trimmed.chars().count();
    if count <= max_chars {
        Some(trimmed.to_string())
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        Some(out)
    }
}

fn collect_mail_bodies(part: &ParsedMail<'_>, plain_out: &mut Option<String>, html_out: &mut Option<String>) {
    if !part.subparts.is_empty() {
        for sub in &part.subparts {
            collect_mail_bodies(sub, plain_out, html_out);
            if plain_out.is_some() {
                return;
            }
        }
        return;
    }

    let ctype = part.ctype.mimetype.to_lowercase();
    if ctype == "text/plain" && plain_out.is_none() {
        if let Ok(body) = part.get_body() {
            if let Some(clean) = clean_snippet(&body, 220) {
                *plain_out = Some(clean);
            }
        }
    } else if ctype == "text/html" && html_out.is_none() {
        if let Ok(body) = part.get_body() {
            let stripped = strip_html_to_text(&body);
            if let Some(clean) = clean_snippet(&stripped, 220) {
                *html_out = Some(clean);
            }
        }
    }
}

pub(crate) fn extract_body_snippet_from_parts(header_bytes: &[u8], text_bytes: &[u8]) -> Option<String> {
    if text_bytes.is_empty() {
        return None;
    }
    // Reconstruct a minimal RFC822 message so mailparse decodes MIME boundaries,
    // quoted-printable, base64, and charsets (UTF-8, Windows-1251, KOI8-R, etc.).
    let mut combined = Vec::with_capacity(header_bytes.len() + text_bytes.len() + 4);
    combined.extend_from_slice(header_bytes);
    if !header_bytes.ends_with(b"\r\n\r\n") && !header_bytes.ends_with(b"\n\n") {
        if header_bytes.ends_with(b"\r\n") || header_bytes.ends_with(b"\n") {
            combined.extend_from_slice(b"\r\n");
        } else {
            combined.extend_from_slice(b"\r\n\r\n");
        }
    }
    combined.extend_from_slice(text_bytes);

    if let Ok(parsed) = parse_mail(&combined) {
        let mut plain = None;
        let mut html = None;
        collect_mail_bodies(&parsed, &mut plain, &mut html);
        if let Some(s) = plain.or(html) {
            return Some(s);
        }
    }

    // Fallback when BODY.PEEK[TEXT]<0.4096> was truncated mid-MIME or lacks valid boundary
    let raw = String::from_utf8_lossy(text_bytes);
    let cleaned = if raw.contains("<html") || raw.contains("<div") || raw.contains("<p>") || raw.contains("<br") {
        strip_html_to_text(&raw)
    } else {
        raw.lines()
            .filter(|ln| {
                let t = ln.trim();
                !t.starts_with("--")
                    && !t.to_lowercase().starts_with("content-type:")
                    && !t.to_lowercase().starts_with("content-transfer-encoding:")
                    && !t.to_lowercase().starts_with("charset=")
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    clean_snippet(&cleaned, 220)
}

pub(crate) fn format_email_preview(subject: Option<String>, snippet: Option<String>) -> Option<String> {
    let subj = subject.and_then(|s| clean_snippet(&s, 120));
    let body = snippet.and_then(|s| clean_snippet(&s, 180));
    match (subj, body) {
        (Some(s), Some(b)) => {
            if b.to_lowercase().starts_with(&s.to_lowercase()) {
                Some(b)
            } else {
                Some(format!("{s} — {b}"))
            }
        }
        (Some(s), None) => Some(s),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

pub fn fetch_gmail_imap_blocking(
    cfg: &GmailProConfig,
    password: &str,
) -> Result<Vec<RawNotificationEvent>, String> {
    if cfg.email.trim().is_empty() || password.trim().is_empty() {
        return Err(crate::models::ui_language().text(
                "Enter your Gmail address and app password",
                "Введіть адресу Gmail і пароль додатка",
                "Saisissez votre adresse Gmail et le mot de passe d’application",
                "Укажите Gmail и App Password",
            ).to_string());
    }
    let host = if cfg.imap_host.trim().is_empty() {
        "imap.gmail.com"
    } else {
        cfg.imap_host.trim()
    };
    let port = if cfg.imap_port == 0 { 993 } else { cfg.imap_port };
    let folder = if cfg.folder.trim().is_empty() {
        "INBOX"
    } else {
        cfg.folder.trim()
    };

    let tls = TlsConnector::builder()
        .build()
        .map_err(|e| format!("TLS error: {e}"))?;
    let client = imap::connect((host, port), host, &tls)
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Cannot connect to {host}:{port} — {e}",
                "Не вдалося підключитися до {host}:{port} — {e}",
                "Connexion impossible à {host}:{port} — {e}",
                "Не удалось подключиться к {host}:{port} — {e}"))?;

    let mut session = client
        .login(cfg.email.trim(), password.trim())
        .map_err(|(e, _)| local_format!(crate::models::ui_language(),
                "IMAP sign-in failed. Check your app password: {e}",
                "Не вдалося увійти в IMAP. Перевірте пароль додатка: {e}",
                "Échec de connexion IMAP. Vérifiez le mot de passe d’application: {e}",
                "Ошибка авторизации IMAP (проверьте App Password): {e}"))?;

    // EXAMINE opens the mailbox strictly read-only, and BODY.PEEK never sets \Seen
    session
        .examine(folder)
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Cannot open folder {folder}: {e}",
                "Не вдалося відкрити папку {folder}: {e}",
                "Impossible d’ouvrir le dossier {folder}: {e}",
                "Не удалось открыть папку {folder}: {e}"))?;

    let unseen = session
        .uid_search("UNSEEN")
        .map_err(|e| local_format!(crate::models::ui_language(),
                "UNSEEN search failed: {e}",
                "Помилка пошуку UNSEEN: {e}",
                "Échec de la recherche UNSEEN: {e}",
                "Ошибка поиска UNSEEN: {e}"))?;

    let mut uids: Vec<u32> = unseen.into_iter().collect();
    uids.sort_unstable();
    // Take the 20 most recent unseen messages
    if uids.len() > 20 {
        uids = uids.split_off(uids.len() - 20);
    }

    let mut events = Vec::new();
    if !uids.is_empty() {
        let seq_set = uids
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",");

        let fetches = session
            .uid_fetch(
                &seq_set,
                "(UID INTERNALDATE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE CONTENT-TYPE CONTENT-TRANSFER-ENCODING)] BODY.PEEK[TEXT]<0.4096>)",
            )
            .map_err(|e| local_format!(crate::models::ui_language(),
                "Cannot fetch messages: {e}",
                "Не вдалося завантажити листи: {e}",
                "Impossible de récupérer les messages: {e}",
                "Ошибка загрузки писем: {e}"))?;

        for msg in fetches.iter() {
            let uid = msg.uid.unwrap_or(msg.message);
            let header_bytes = msg.header().unwrap_or(&[]);
            let text_bytes = msg.text().unwrap_or(&[]);
            let (sender, sender_id, subject) = match parse_headers(header_bytes) {
                Ok((headers, _)) => {
                    let from_raw = headers
                        .get_first_value("From")
                        .unwrap_or_else(|| "Gmail".to_string());
                    let (name, email) = parse_from_header(&from_raw);
                    let subj = headers.get_first_value("Subject");
                    (name, email, subj)
                }
                Err(_) => ("Gmail".to_string(), None, None),
            };

            let body_snippet = extract_body_snippet_from_parts(header_bytes, text_bytes);
            let preview = format_email_preview(subject, body_snippet);

            let ts = msg
                .internal_date()
                .map(|dt| dt.timestamp_millis())
                .unwrap_or_else(|| Utc::now().timestamp_millis());

            events.push(RawNotificationEvent {
                external_id: format!("imap-{uid}"),
                messenger: MessengerId::Gmail,
                source_kind: SourceKind::GmailImap,
                sender,
                sender_id,
                preview,
                count: 1,
                timestamp: ts,
            });
        }
    }

    let _ = session.logout();
    Ok(events)
}

#[derive(Deserialize)]
struct GmailListResp {
    messages: Option<Vec<GmailMsgRef>>,
}

#[derive(Deserialize)]
struct GmailMsgRef {
    id: String,
}

#[derive(Deserialize)]
struct GmailMsgDetail {
    id: String,
    #[serde(rename = "internalDate")]
    internal_date: Option<String>,
    snippet: Option<String>,
    payload: Option<GmailPayload>,
}

#[derive(Deserialize)]
struct GmailPayload {
    headers: Option<Vec<GmailHeader>>,
}

#[derive(Deserialize)]
struct GmailHeader {
    name: String,
    value: String,
}

pub async fn fetch_gmail_api(token: &str) -> Result<Vec<RawNotificationEvent>, String> {
    if token.trim().is_empty() {
        return Err(crate::models::ui_language().text(
                "Enter a Gmail OAuth2 access token",
                "Укажіть токен OAuth2 для Gmail",
                "Saisissez un jeton OAuth2 Gmail",
                "Укажите OAuth2 Access Token для Gmail API",
            ).to_string());
    }

    let client = reqwest::Client::new();
    let list_res = client
        .get("https://gmail.googleapis.com/gmail/v1/users/me/messages?q=is:unread&maxResults=15")
        .bearer_auth(token.trim())
        .send()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Gmail API network error: {e}",
                "Мережева помилка Gmail API: {e}",
                "Erreur réseau de l’API Gmail: {e}",
                "Сетевая ошибка Gmail API: {e}"))?;

    if !list_res.status().is_success() {
        return Err(local_format!(crate::models::ui_language(),
                "Gmail API returned {}",
                "Gmail API повернув {}",
                "L’API Gmail a renvoyé {}",
                "Gmail API вернул статус {}", list_res.status()));
    }

    let list: GmailListResp = list_res
        .json()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Invalid Gmail API response: {e}",
                "Некоректна відповідь Gmail API: {e}",
                "Réponse de l’API Gmail non valide: {e}",
                "Ошибка разбора ответа Gmail API: {e}"))?;

    let mut events = Vec::new();
    for msg_ref in list.messages.unwrap_or_default() {
        let url = format!(
            "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}?format=metadata&metadataHeaders=From&metadataHeaders=Subject",
            msg_ref.id
        );
        let Ok(res) = client.get(&url).bearer_auth(token.trim()).send().await else {
            continue;
        };
        let Ok(detail) = res.json::<GmailMsgDetail>().await else {
            continue;
        };

        let mut from_raw = "Gmail".to_string();
        let mut subject: Option<String> = None;
        if let Some(headers) = detail.payload.and_then(|p| p.headers) {
            for h in headers {
                if h.name.eq_ignore_ascii_case("From") {
                    from_raw = h.value;
                } else if h.name.eq_ignore_ascii_case("Subject") {
                    subject = Some(h.value);
                }
            }
        }
        let (sender, sender_id) = parse_from_header(&from_raw);
        let ts = detail
            .internal_date
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or_else(|| Utc::now().timestamp_millis());

        let preview = format_email_preview(subject, detail.snippet);

        events.push(RawNotificationEvent {
            external_id: format!("gapi-{}", detail.id),
            messenger: MessengerId::Gmail,
            source_kind: SourceKind::GmailApi,
            sender,
            sender_id,
            preview,
            count: 1,
            timestamp: ts,
        });
    }

    Ok(events)
}

pub async fn fetch_gmail(
    cfg: &GmailProConfig,
    secret: &str,
) -> Result<(SourceKind, Vec<RawNotificationEvent>), String> {
    if cfg.protocol == "oauth_token" {
        let evs = fetch_gmail_api(secret).await?;
        Ok((SourceKind::GmailApi, evs))
    } else {
        let cfg_clone = cfg.clone();
        let pwd = secret.to_string();
        let evs = tokio::task::spawn_blocking(move || fetch_gmail_imap_blocking(&cfg_clone, &pwd))
            .await
            .map_err(|e| format!("IMAP task error: {e}"))??;
        Ok((SourceKind::GmailImap, evs))
    }
}

pub async fn test_gmail(cfg: &GmailProConfig, secret: &str) -> ProTestResult {
    match fetch_gmail(cfg, secret).await {
        Ok((_, events)) => ProTestResult {
            ok: true,
            message: local_format!(crate::models::ui_language(),
                "Connected ({} unread emails)",
                "Підключено (непрочитаних листів {})",
                "Connexion établie ({} e-mails non lus)",
                "Подключено успешно! Непрочитанных писем: {}", events.len()),
            unread_count: Some(events.len() as u32),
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
    fn extracts_multipart_plain_and_html_snippets() {
        let headers = b"From: Alice <alice@example.com>\r\nSubject: Report\r\nContent-Type: multipart/alternative; boundary=\"bnd\"\r\n";
        let text = b"--bnd\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\xD0\x9F\xD1\x80\xD0\xB8\xD0\xB2\xD0\xB5\xD1\x82! \xD0\x9E\xD1\x82\xD0\xBF\xD1\x80\xD0\xB0\xD0\xB2\xD0\xB8\xD0\xBB\xD0\xB0 \xD0\xBE\xD1\x82\xD1\x87\xD1\x91\xD1\x82.\r\n--bnd\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>HTML</p>\r\n--bnd--";
        let snippet = extract_body_snippet_from_parts(headers, text);
        assert_eq!(snippet.as_deref(), Some("Привет! Отправила отчёт."));
        let preview = format_email_preview(Some("Report".to_string()), snippet);
        assert_eq!(preview.as_deref(), Some("Report — Привет! Отправила отчёт."));
    }

    #[test]
    fn strips_html_and_entities_for_html_only_emails() {
        let headers = b"Content-Type: text/html; charset=utf-8\r\n";
        let text = b"<html><head><style>body{color:red}</style></head><body><div>Hello &amp; welcome to <b>O!o!</b></div></body></html>";
        let snippet = extract_body_snippet_from_parts(headers, text);
        assert_eq!(snippet.as_deref(), Some("Hello & welcome to O!o!"));
    }
}
