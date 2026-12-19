use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::models::{MessengerId, ProTestResult, RawNotificationEvent, SourceKind};

#[derive(Deserialize)]
struct GraphMe {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    #[serde(rename = "userPrincipalName")]
    upn: Option<String>,
}

#[derive(Deserialize)]
struct GraphChatsResp {
    value: Option<Vec<GraphChat>>,
}

#[derive(Deserialize)]
struct GraphChat {
    id: String,
    topic: Option<String>,
    #[serde(rename = "viewpoint")]
    viewpoint: Option<GraphViewpoint>,
    #[serde(rename = "lastMessagePreview")]
    last_message_preview: Option<GraphLastMessage>,
}

#[derive(Deserialize)]
struct GraphViewpoint {
    #[serde(rename = "lastMessageReadDateTime")]
    last_read: Option<String>,
}

#[derive(Deserialize)]
struct GraphLastMessage {
    id: Option<String>,
    #[serde(rename = "createdDateTime")]
    created: Option<String>,
    body: Option<GraphBody>,
    from: Option<GraphFrom>,
}

#[derive(Deserialize)]
struct GraphBody {
    content: Option<String>,
}

#[derive(Deserialize)]
struct GraphFrom {
    user: Option<GraphUser>,
}

#[derive(Deserialize)]
struct GraphUser {
    id: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub async fn test_teams(token: &str) -> ProTestResult {
    if token.trim().is_empty() {
        return ProTestResult {
            ok: false,
            message: crate::models::ui_language().text(
                "Enter a Microsoft Graph access token with Chat.Read",
                "Введіть токен Microsoft Graph з дозволом Chat.Read",
                "Saisissez un jeton Microsoft Graph avec Chat.Read",
                "Введите Microsoft Graph Access Token (с правом Chat.Read)",
            ).to_string(),
            unread_count: None,
        };
    }

    let client = reqwest::Client::new();
    match client
        .get("https://graph.microsoft.com/v1.0/me")
        .bearer_auth(token.trim())
        .send()
        .await
    {
        Ok(res) if res.status().is_success() => match res.json::<GraphMe>().await {
            Ok(me) => {
                let who = me.display_name.or(me.upn).unwrap_or_else(|| "Microsoft".to_string());
                ProTestResult {
                    ok: true,
                    message: local_format!(crate::models::ui_language(),
                "Valid token ({who})",
                "Токен дійсний ({who})",
                "Jeton valide ({who})",
                "Токен действителен ({who})!"),
                    unread_count: None,
                }
            }
            Err(e) => ProTestResult {
                ok: false,
                message: local_format!(crate::models::ui_language(),
                "Invalid Graph API response: {e}",
                "Некоректна відповідь Graph API: {e}",
                "Réponse de l’API Graph non valide: {e}",
                "Ошибка разбора Graph API: {e}"),
                unread_count: None,
            },
        },
        Ok(res) => ProTestResult {
            ok: false,
            message: local_format!(crate::models::ui_language(),
                "Microsoft Graph {} — check token expiry and Chat.Read",
                "Microsoft Graph {} — перевірте термін дії токена й Chat.Read",
                "Microsoft Graph {} — vérifiez la validité du jeton et Chat.Read",
                "Microsoft Graph вернул {} (проверьте срок токена и права Chat.Read)",
                res.status()
            ),
            unread_count: None,
        },
        Err(e) => ProTestResult {
            ok: false,
            message: local_format!(crate::models::ui_language(),
                "Graph API network error: {e}",
                "Мережева помилка Graph API: {e}",
                "Erreur réseau de l’API Graph: {e}",
                "Сетевая ошибка Graph API: {e}"),
            unread_count: None,
        },
    }
}

pub async fn fetch_teams_unread(token: &str) -> Result<Vec<RawNotificationEvent>, String> {
    if token.trim().is_empty() {
        return Err(crate::models::ui_language().text(
                "Missing Graph API token",
                "Не вказано токен Graph API",
                "Jeton de l’API Graph manquant",
                "Graph API Token не задан",
            ).to_string());
    }

    let client = reqwest::Client::new();
    let res = client
        .get("https://graph.microsoft.com/v1.0/me/chats?$expand=lastMessagePreview&$top=20")
        .bearer_auth(token.trim())
        .send()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Graph API network error: {e}",
                "Мережева помилка Graph API: {e}",
                "Erreur réseau de l’API Graph: {e}",
                "Сетевая ошибка Graph API: {e}"))?;

    if !res.status().is_success() {
        return Err(local_format!(crate::models::ui_language(),
                "Teams Graph API returned {}",
                "Teams Graph API повернув {}",
                "L’API Graph de Teams a renvoyé {}",
                "Teams Graph API вернул статус {}", res.status()));
    }

    let body: GraphChatsResp = res
        .json()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Invalid Teams chat data: {e}",
                "Некоректні дані чатів Teams: {e}",
                "Données de conversation Teams non valides: {e}",
                "Ошибка разбора Teams чатов: {e}"))?;

    let mut events = Vec::new();
    for chat in body.value.unwrap_or_default() {
        let Some(last_msg) = chat.last_message_preview else {
            continue;
        };
        let created_ts = last_msg
            .created
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp_millis())
            .unwrap_or_else(|| Utc::now().timestamp_millis());

        let last_read_ts = chat
            .viewpoint
            .and_then(|v| v.last_read)
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0);

        if last_read_ts >= created_ts {
            continue;
        }

        let sender = last_msg
            .from
            .as_ref()
            .and_then(|f| f.user.as_ref())
            .and_then(|u| u.display_name.clone())
            .or(chat.topic.clone())
            .unwrap_or_else(|| "MS Teams".to_string());

        let sender_id = last_msg
            .from
            .and_then(|f| f.user)
            .and_then(|u| u.id);

        let preview = last_msg
            .body
            .and_then(|b| b.content)
            .map(|c| strip_html(&c))
            .filter(|s| !s.is_empty());

        let ext_id = format!(
            "teams-{}-{}",
            chat.id,
            last_msg.id.unwrap_or_else(|| created_ts.to_string())
        );

        events.push(RawNotificationEvent {
            external_id: ext_id,
            messenger: MessengerId::Teams,
            source_kind: SourceKind::TeamsGraph,
            sender,
            sender_id,
            preview,
            count: 1,
            timestamp: created_ts,
        });
    }

    Ok(events)
}
