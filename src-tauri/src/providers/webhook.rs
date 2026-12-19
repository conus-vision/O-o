use chrono::Utc;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::io::Read;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::models::{MessengerId, RawNotificationEvent, SourceKind};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebhookEventPayload {
    messenger: Option<String>,
    sender: String,
    sender_id: Option<String>,
    preview: Option<String>,
    count: Option<u32>,
    external_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebhookReadPayload {
    external_id: String,
}

#[derive(Debug, Clone)]
pub enum WebhookCommand {
    Push(RawNotificationEvent),
    Acknowledge(String),
}

pub struct WebhookHandle {
    stop_flag: Arc<AtomicBool>,
    bound_port: u16,
    token: Arc<RwLock<String>>,
}

impl WebhookHandle {
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }

    pub fn rotate(&self, token: String) {
        *self.token.write().unwrap() = token;
    }

    pub fn port(&self) -> u16 {
        self.bound_port
    }
}

fn parse_messenger(val: Option<&str>) -> MessengerId {
    match val.unwrap_or("custom").to_lowercase().as_str() {
        "whatsapp" | "wa" => MessengerId::Whatsapp,
        "viber" | "vb" => MessengerId::Viber,
        "telegram" | "tg" => MessengerId::Telegram,
        "teams" | "msteams" => MessengerId::Teams,
        "gmail" | "mail" => MessengerId::Gmail,
        _ => MessengerId::Custom,
    }
}

fn json_response(status: u16, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(StatusCode(status))
        .with_header(
            Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
        )
}

pub fn start_webhook_server(
    port: u16,
    token: String,
    on_command: Arc<dyn Fn(WebhookCommand) + Send + Sync>,
) -> Result<WebhookHandle, String> {
    if token.trim().is_empty() {
        return Err("Webhook token cannot be empty".into());
    }
    let token = Arc::new(RwLock::new(token));
    let current_token = Arc::clone(&token);
    let bind_addr = format!("0.0.0.0:{port}");
    let server = Server::http(&bind_addr)
        .map_err(|e| format!("Cannot start webhook on {bind_addr}: {e}"))?;
    let bound_port = server
        .server_addr()
        .to_ip()
        .map(|addr| addr.port())
        .unwrap_or(port);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = stop_flag.clone();

    thread::spawn(move || {
        while !stop_clone.load(Ordering::SeqCst) {
            let Ok(Some(mut req)) = server.recv_timeout(Duration::from_millis(400)) else {
                continue;
            };

            let url = req.url().to_string();
            let path = url.split('?').next().unwrap_or("/");

            if path == "/api/health" && req.method() == &Method::Get {
                let _ = req.respond(json_response(200, r#"{"ok":true,"app":"O!o!"}"#));
                continue;
            }

            // Authenticate via Authorization: Bearer <token> or exact ?token=<token> query param
            let token = current_token.read().unwrap().clone();
            let header_ok = req.headers().iter().any(|h| {
                h.field.equiv("Authorization")
                    && h.value.as_str().trim() == format!("Bearer {token}")
            });
            let query_ok = url
                .split_once('?')
                .map(|(_, q)| q.split('&').any(|pair| pair == format!("token={token}")))
                .unwrap_or(false);

            if !header_ok && !query_ok {
                let _ = req.respond(json_response(401, r#"{"ok":false,"error":"Unauthorized"}"#));
                continue;
            }

            if !matches!(path, "/api/event" | "/api/read") || req.method() != &Method::Post {
                let _ = req.respond(json_response(404, r#"{"ok":false,"error":"Not found"}"#));
                continue;
            }
            const LIMIT: u64 = 64 * 1024;
            let mut body = String::new();
            if req.as_reader().take(LIMIT + 1).read_to_string(&mut body).is_err() {
                let _ = req.respond(json_response(400, r#"{"ok":false,"error":"Invalid body"}"#));
                continue;
            }
            if body.len() > LIMIT as usize {
                let _ = req.respond(json_response(413, r#"{"ok":false,"error":"Payload too large"}"#));
                continue;
            }
            // Reject requests still in flight when the token was changed or the listener disabled.
            if stop_clone.load(Ordering::SeqCst) || *current_token.read().unwrap() != token {
                let _ = req.respond(json_response(401, r#"{"ok":false,"error":"Unauthorized"}"#));
                continue;
            }
            if path == "/api/event" {
                match serde_json::from_str::<WebhookEventPayload>(&body) {
                    Ok(payload) => {
                        let ev = RawNotificationEvent {
                            external_id: payload
                                .external_id
                                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                            messenger: parse_messenger(payload.messenger.as_deref()),
                            source_kind: SourceKind::Webhook,
                            sender: payload.sender,
                            sender_id: payload.sender_id,
                            preview: payload.preview,
                            count: payload.count.unwrap_or(1),
                            timestamp: Utc::now().timestamp_millis(),
                        };
                        on_command(WebhookCommand::Push(ev));
                        let _ = req.respond(json_response(200, r#"{"ok":true}"#));
                    }
                    Err(_) => {
                        let _ = req.respond(json_response(400, r#"{"ok":false,"error":"Invalid payload"}"#));
                    }
                }
            } else if let Ok(payload) = serde_json::from_str::<WebhookReadPayload>(&body) {
                on_command(WebhookCommand::Acknowledge(payload.external_id));
                let _ = req.respond(json_response(200, r#"{"ok":true}"#));
            } else {
                let _ = req.respond(json_response(400, r#"{"ok":false,"error":"Invalid payload"}"#));
            }
        }
    });

    Ok(WebhookHandle {
        stop_flag,
        bound_port,
        token,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn webhook_handles_health_auth_push_and_read() {
        let received: Arc<Mutex<Vec<WebhookCommand>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&received);

        let handle = start_webhook_server(
            0,
            "secret-tok".to_string(),
            Arc::new(move |cmd| {
                rec_clone.lock().unwrap().push(cmd);
            }),
        )
        .expect("webhook server should bind ephemeral port");

        let base = format!("http://127.0.0.1:{}", handle.port());
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        // 1. Health endpoint works without auth
        let health = client
            .get(format!("{base}/api/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(health.status(), 200);

        // 2. Missing / wrong / prefix-spoofed token is rejected
        let unauth = client
            .post(format!("{base}/api/event?token=secret-tok-extra"))
            .body(r#"{"sender":"Test"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), 401);

        // 3. Valid Bearer token pushes event
        let push_res = client
            .post(format!("{base}/api/event"))
            .bearer_auth("secret-tok")
            .header("Content-Type", "application/json")
            .body(r#"{"messenger":"viber","sender":"Анна","preview":"Привет","externalId":"ext-1","count":2}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(push_res.status(), 200);

        // 4. Valid query token acknowledges event
        let read_res = client
            .post(format!("{base}/api/read?token=secret-tok"))
            .header("Content-Type", "application/json")
            .body(r#"{"externalId":"ext-1"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(read_res.status(), 200);

        // 5. Unknown path returns 404
        let not_found = client
            .get(format!("{base}/api/unknown?token=secret-tok"))
            .send()
            .await
            .unwrap();
        assert_eq!(not_found.status(), 404);

        handle.rotate("replacement".to_string());
        let rejected = client.post(format!("{base}/api/event"))
            .bearer_auth("secret-tok").body(r#"{"sender":"Test"}"#).send().await.unwrap();
        assert_eq!(rejected.status(), 401);
        let too_large = client.post(format!("{base}/api/event"))
            .bearer_auth("replacement").body("a".repeat(65537)).send().await.unwrap();
        assert_eq!(too_large.status(), 413);
        let accepted = client.post(format!("{base}/api/event"))
            .bearer_auth("replacement").body(r#"{"sender":"Test"}"#).send().await.unwrap();
        assert_eq!(accepted.status(), 200);
        handle.stop();

        let cmds = received.lock().unwrap();
        assert_eq!(cmds.len(), 3);
        match &cmds[0] {
            WebhookCommand::Push(ev) => {
                assert_eq!(ev.messenger, MessengerId::Viber);
                assert_eq!(ev.sender, "Анна");
                assert_eq!(ev.external_id, "ext-1");
                assert_eq!(ev.count, 2);
            }
            _ => panic!("expected Push command"),
        }
        match &cmds[1] {
            WebhookCommand::Acknowledge(id) => assert_eq!(id, "ext-1"),
            _ => panic!("expected Acknowledge command"),
        }
    }
}
