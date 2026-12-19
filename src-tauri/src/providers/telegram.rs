use chrono::Utc;
use serde::Deserialize;

use crate::models::{MessengerId, ProTestResult, RawNotificationEvent, SourceKind, TelegramProConfig};

#[derive(Deserialize)]
struct TgResponse<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct TgBotUser {
    username: Option<String>,
    first_name: String,
}

#[derive(Deserialize)]
struct TgUpdate {
    update_id: i64,
    message: Option<TgMessage>,
    channel_post: Option<TgMessage>,
}

#[derive(Deserialize)]
struct TgMessage {
    message_id: i64,
    date: i64,
    text: Option<String>,
    caption: Option<String>,
    from: Option<TgSender>,
    chat: TgChat,
}

#[derive(Deserialize)]
struct TgSender {
    id: i64,
    first_name: Option<String>,
    last_name: Option<String>,
    username: Option<String>,
}

#[derive(Deserialize)]
struct TgChat {
    id: i64,
    title: Option<String>,
    first_name: Option<String>,
    username: Option<String>,
}

pub async fn test_telegram(token: &str) -> ProTestResult {
    if token.trim().is_empty() {
        return ProTestResult {
            ok: false,
            message: crate::models::ui_language().text(
                "Enter the bot token from @BotFather",
                "Введіть токен бота від @BotFather",
                "Saisissez le jeton fourni par @BotFather",
                "Введите Bot Token из @BotFather",
            ).to_string(),
            unread_count: None,
        };
    }

    let url = format!("https://api.telegram.org/bot{}/getMe", token.trim());
    let client = reqwest::Client::new();
    match client.get(&url).send().await {
        Ok(res) => match res.json::<TgResponse<TgBotUser>>().await {
            Ok(TgResponse { ok: true, result: Some(bot), .. }) => {
                let handle = bot
                    .username
                    .map(|u| format!("@{u}"))
                    .unwrap_or(bot.first_name);
                ProTestResult {
                    ok: true,
                    message: local_format!(crate::models::ui_language(),
                "Connected to {handle}",
                "Підключено до {handle}",
                "Connexion à {handle} établie",
                "Подключено к боту {handle}!"),
                    unread_count: None,
                }
            }
            Ok(body) => ProTestResult {
                ok: false,
                message: body
                    .description
                    .unwrap_or_else(|| crate::models::ui_language().text(
                "Invalid Telegram bot token",
                "Недійсний токен бота Telegram",
                "Jeton de bot Telegram non valide",
                "Неверный Telegram Bot Token",
            ).to_string()),
                unread_count: None,
            },
            Err(e) => ProTestResult {
                ok: false,
                message: local_format!(crate::models::ui_language(),
                "Telegram API response error: {}",
                "Помилка відповіді Telegram API: {}",
                "Réponse incorrecte de l’API Telegram: {}",
                "Ошибка ответа Telegram API: {}", e.without_url()),
                unread_count: None,
            },
        },
        Err(e) => ProTestResult {
            ok: false,
            message: local_format!(crate::models::ui_language(),
                "Telegram API network error: {}",
                "Мережева помилка Telegram API: {}",
                "Erreur réseau de l’API Telegram: {}",
                "Сетевая ошибка Telegram API: {}", e.without_url()),
            unread_count: None,
        },
    }
}

pub async fn fetch_telegram_updates(
    cfg: &TelegramProConfig,
    token: &str,
    last_offset: &mut i64,
) -> Result<Vec<RawNotificationEvent>, String> {
    if token.trim().is_empty() {
        return Err(crate::models::ui_language().text(
                "Missing Telegram bot token",
                "Не вказано токен бота Telegram",
                "Jeton du bot Telegram manquant",
                "Telegram Bot Token не задан",
            ).to_string());
    }

    let mut url = format!(
        "https://api.telegram.org/bot{}/getUpdates?limit=25&timeout=0",
        token.trim()
    );
    if *last_offset > 0 {
        url.push_str(&format!("&offset={}", *last_offset));
    }

    let client = reqwest::Client::new();
    let res = client
        .get(&url)
        .send()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Telegram network error: {}",
                "Мережева помилка Telegram: {}",
                "Erreur réseau Telegram: {}",
                "Сетевая ошибка Telegram: {}", e.without_url()))?;

    let body: TgResponse<Vec<TgUpdate>> = res
        .json()
        .await
        .map_err(|e| local_format!(crate::models::ui_language(),
                "Invalid Telegram getUpdates response: {}",
                "Некоректна відповідь Telegram getUpdates: {}",
                "Réponse Telegram getUpdates non valide: {}",
                "Ошибка разбора Telegram getUpdates: {}", e.without_url()))?;

    if !body.ok {
        return Err(body
            .description
            .unwrap_or_else(|| crate::models::ui_language().text(
                "Telegram API error",
                "Помилка Telegram API",
                "Erreur de l’API Telegram",
                "Telegram API вернул ошибку",
            ).to_string()));
    }

    let filter = cfg.chat_filter.trim().to_lowercase();
    let mut events = Vec::new();

    for upd in body.result.unwrap_or_default() {
        if upd.update_id >= *last_offset {
            *last_offset = upd.update_id + 1;
        }
        let Some(msg) = upd.message.or(upd.channel_post) else {
            continue;
        };

        let sender = if let Some(from) = &msg.from {
            let full = [
                from.first_name.as_deref().unwrap_or(""),
                from.last_name.as_deref().unwrap_or(""),
            ]
            .join(" ")
            .trim()
            .to_string();
            if !full.is_empty() {
                full
            } else {
                from.username
                    .clone()
                    .unwrap_or_else(|| format!("User {}", from.id))
            }
        } else {
            msg.chat
                .title
                .clone()
                .or(msg.chat.first_name.clone())
                .or(msg.chat.username.clone())
                .unwrap_or_else(|| format!("Chat {}", msg.chat.id))
        };

        if !filter.is_empty() {
            let chat_id_str = msg.chat.id.to_string();
            let chat_title = msg.chat.title.as_deref().unwrap_or("").to_lowercase();
            if !chat_id_str.contains(&filter)
                && !chat_title.contains(&filter)
                && !sender.to_lowercase().contains(&filter)
            {
                continue;
            }
        }

        let preview = msg.text.or(msg.caption);
        let ts = if msg.date > 0 {
            msg.date * 1000
        } else {
            Utc::now().timestamp_millis()
        };

        events.push(RawNotificationEvent {
            external_id: format!("tg-{}-{}", msg.chat.id, msg.message_id),
            messenger: MessengerId::Telegram,
            source_kind: SourceKind::TelegramBotBridge,
            sender,
            sender_id: msg.from.map(|f| f.id.to_string()),
            preview,
            count: 1,
            timestamp: ts,
        });
    }

    Ok(events)
}
