// Keep format arguments checked by Rust for every UI language.
macro_rules! local_format {
    ($lang:expr, $en:literal, $uk:literal, $fr:literal, $ru:literal $(, $arg:expr)*) => {
        match $lang {
            crate::models::Language::En => format!($en $(, $arg)*),
            crate::models::Language::Uk => format!($uk $(, $arg)*),
            crate::models::Language::Fr => format!($fr $(, $arg)*),
            crate::models::Language::Ru => format!($ru $(, $arg)*),
        }
    }
}

mod composer_win;
mod engine;
mod models;
mod platform;
mod providers;
mod rules;
mod storage;
mod tray;

pub use tray::show_about_window;

use chrono::Utc;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;

use crate::engine::NotificationEngine;
use crate::models::{
    generate_token, AiConfig, AiStatus, AlertDispatch, AppStateSnapshot, AutocompleteResult,
    CapturedMessage, ComposerSessionPayload, ContactMatchType, ContactRule, ContactRuleRole,
    ContextAnalysisResult, LlmProviderKind, MessengerId, MessengerSettings,
    NotificationPreferences, PopupBehavior, PopupPayload, ProTestResult, ProviderHealth,
    ProviderMode, RawNotificationEvent, SourceKind, TrayStatus, WebhookConfig,
};
use crate::providers::webhook::{start_webhook_server, WebhookCommand, WebhookHandle};
use crate::providers::local_ollama::LocalOllama;
use crate::storage::ConfigStore;

pub const EVENT_STATE: &str = "o-o://state";
pub const EVENT_ALERT: &str = "o-o://alert";
pub const EVENT_POPUP: &str = "o-o://popup";
pub const EVENT_COMPOSER: &str = "o-o://composer";

const POPUP_LOGICAL_WIDTH: f64 = 368.0;

fn composer_hwnd(app: &AppHandle) -> isize {
    #[cfg(target_os = "windows")]
    {
        app.get_webview_window("composer")
            .and_then(|win| win.hwnd().ok())
            .map_or(0, |hwnd| hwnd.0 as isize)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        0
    }
}

static POPUP_PENDING_REVEAL: AtomicBool = AtomicBool::new(false);
static POPUP_PENDING_ACTIVATE: AtomicBool = AtomicBool::new(false);
static POPUP_IS_ALERT_MODE: AtomicBool = AtomicBool::new(false);
static POPUP_LAST_HEIGHT: AtomicI64 = AtomicI64::new(140);

fn compute_popup_rect(app: &AppHandle, logical_height: f64) -> Option<(i32, i32, u32, u32)> {
    let win = app.get_webview_window("popup")?;
    let monitor = win
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| win.current_monitor().ok().flatten())?;

    let scale = monitor.scale_factor().max(1.0);
    let work = monitor.work_area();
    let max_logical_h = ((work.size.height as f64) / scale - 24.0).clamp(220.0, 640.0);
    let clamped_h = logical_height.clamp(96.0, max_logical_h);

    let w_phys = (POPUP_LOGICAL_WIDTH * scale).round().max(300.0) as u32;
    let h_phys = (clamped_h * scale).round().max(96.0) as u32;
    let margin = (12.0 * scale).round() as i32;

    let x = work.position.x + (work.size.width as i32) - (w_phys as i32) - margin;
    let y = work.position.y + (work.size.height as i32) - (h_phys as i32) - margin;
    Some((x, y, w_phys, h_phys))
}

fn apply_popup_bounds(app: &AppHandle, logical_height: f64, show: bool, activate: bool) {
    POPUP_LAST_HEIGHT.store(logical_height.round().max(96.0) as i64, Ordering::SeqCst);
    let Some(win) = app.get_webview_window("popup") else {
        return;
    };
    let Some((x, y, w_phys, h_phys)) = compute_popup_rect(app, logical_height) else {
        return;
    };

    #[cfg(target_os = "windows")]
    {
        if let Ok(hwnd) = win.hwnd() {
            platform::set_hwnd_bounds(hwnd.0, x, y, w_phys as i32, h_phys as i32, show, activate);
            return;
        }
    }

    let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(w_phys, h_phys)));
    let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(x, y)));
    if show {
        let _ = win.show();
        if activate {
            let _ = win.set_focus();
        }
    }
}

fn position_and_resize_popup(app: &AppHandle, logical_height: f64) {
    apply_popup_bounds(app, logical_height, false, false);
}

fn hide_custom_popup(app: &AppHandle) {
    POPUP_PENDING_REVEAL.store(false, Ordering::SeqCst);
    POPUP_IS_ALERT_MODE.store(false, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("popup") {
        #[cfg(target_os = "windows")]
        if let Ok(hwnd) = win.hwnd() {
            platform::hide_hwnd(hwnd.0);
        }
        let _ = win.hide();
    }
}

fn is_popup_currently_visible(app: &AppHandle) -> bool {
    let Some(win) = app.get_webview_window("popup") else {
        return false;
    };
    #[cfg(target_os = "windows")]
    {
        win.hwnd()
            .map(|h| platform::is_hwnd_visible(h.0))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        win.is_visible().unwrap_or(false)
    }
}

fn show_custom_popup(
    app: &AppHandle,
    mode: &str,
    alert: Option<AlertDispatch>,
    activate: bool,
) -> bool {
    if app.get_webview_window("popup").is_none() {
        return false;
    }

    let already_visible = is_popup_currently_visible(app);
    POPUP_IS_ALERT_MODE.store(mode == "alert", Ordering::SeqCst);
    if !already_visible {
        POPUP_PENDING_ACTIVATE.store(activate, Ordering::SeqCst);
        POPUP_PENDING_REVEAL.store(true, Ordering::SeqCst);
    }

    let payload = PopupPayload {
        mode: mode.to_string(),
        alert,
    };
    let _ = app.emit_to("popup", EVENT_POPUP, &payload);

    if already_visible {
        if activate {
            let h = POPUP_LAST_HEIGHT.load(Ordering::SeqCst) as f64;
            apply_popup_bounds(app, h, true, true);
        }
        return true;
    }

    // Safety fallback if webview hasn't invoked `reveal_popup` within 240ms
    let app_fallback = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(240)).await;
        if POPUP_PENDING_REVEAL.swap(false, Ordering::SeqCst) {
            let act = POPUP_PENDING_ACTIVATE.load(Ordering::SeqCst);
            let h = POPUP_LAST_HEIGHT.load(Ordering::SeqCst) as f64;
            apply_popup_bounds(&app_fallback, h, true, act);
        }
    });

    true
}

fn toggle_tray_popup(app: &AppHandle, rt: &SharedRuntime) {
    if is_popup_currently_visible(app) {
        hide_custom_popup(app);
    } else {
        // Opening the popup panel marks current unread items as seen for the tray dot
        let changed = rt.engine.lock().unwrap().mark_all_tray_seen();
        if changed {
            rt.emit_snapshot(app);
        }
        show_custom_popup(app, "panel", None, true);
    }
}

struct ActiveComposerSession {
    payload: ComposerSessionPayload,
    target_hwnd: isize,
    screenshot_png_b64: Option<String>,
    // Dropping this session interrupts pending provider calls, including translation retries.
    lifetime: tokio::sync::watch::Sender<()>,
}

impl ActiveComposerSession {
    fn image_for_analysis(&self, force_vision: bool) -> Option<&str> {
        // Vision can be selected after UIA returns a short, incomplete hint.
        if force_vision || self.payload.capture_method == "vision_llm" {
            self.screenshot_png_b64.as_deref()
        } else {
            None
        }
    }
}

fn session_ended() -> String {
    models::ui_language().text(
        "This composer session has ended",
        "Сеанс редактора завершено",
        "Cette session de rédaction est terminée",
        "Сеанс редактора завершён",
    ).to_string()
}

fn require_session<'a>(
    active: &'a Option<ActiveComposerSession>,
    requested_id: &str,
) -> Result<&'a ActiveComposerSession, String> {
    active.as_ref().filter(|s| s.payload.session_id == requested_id).ok_or_else(session_ended)
}

async fn during_session<T>(
    mut lifetime: tokio::sync::watch::Receiver<()>,
    request: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::select! {
        biased;
        _ = lifetime.changed() => Err(session_ended()),
        result = request => result,
    }
}

#[tokio::test]
async fn cancelled_or_replaced_composer_cannot_supply_a_target() {
    let mut active = Some(ActiveComposerSession {
        payload: ComposerSessionPayload {
            session_id: "new".into(), app_title: String::new(), capture_method: "none".into(),
            raw_context: String::new(), draft_text: String::new(), has_initial_draft: false,
            has_screenshot: false, ocr_warning: None,
        },
        target_hwnd: 12,
        screenshot_png_b64: None,
        lifetime: tokio::sync::watch::channel(()).0,
    });
    assert_eq!(require_session(&active, "new").unwrap().target_hwnd, 12);
    assert!(require_session(&active, "old").is_err());
    let lifetime = require_session(&active, "new").unwrap().lifetime.subscribe();
    assert_eq!(during_session(lifetime.clone(), async { Ok(12) }).await.unwrap(), 12);
    active.take();
    assert!(require_session(&active, "new").is_err());
    assert!(during_session(lifetime, async { Ok("late response") }).await.is_err());
}

#[test]
fn vision_capture_includes_the_image_even_with_a_short_text_hint() {
    let mut session = ActiveComposerSession {
        payload: ComposerSessionPayload {
            session_id: "vision".into(), app_title: String::new(), capture_method: "vision_llm".into(),
            raw_context: "Hi".into(), draft_text: String::new(), has_initial_draft: false,
            has_screenshot: true, ocr_warning: None,
        },
        target_hwnd: 1,
        screenshot_png_b64: Some("image".into()),
        lifetime: tokio::sync::watch::channel(()).0,
    };
    assert_eq!(session.image_for_analysis(false), Some("image"));
    session.payload.capture_method = "uia".into();
    assert_eq!(session.image_for_analysis(false), None);
    assert_eq!(session.image_for_analysis(true), Some("image"));
}

struct SharedRuntime {
    engine: Mutex<NotificationEngine>,
    local_ollama: Mutex<LocalOllama>,
    store: ConfigStore,
    webhook: Mutex<Option<WebhookHandle>>,
    telegram_offset: AtomicI64,
    first_os_scan_done: AtomicBool,
    last_tray_status: Mutex<Option<TrayStatus>>,
    active_composer: Mutex<Option<ActiveComposerSession>>,
    composer_transition: tokio::sync::Mutex<()>,
    hotkey_controller: Mutex<Option<composer_win::HotkeyController>>,
}

impl SharedRuntime {
    fn new(version: String) -> Self {
        let store = ConfigStore::new();
        let config = store.load();
        let mut local_ollama = LocalOllama::default();
        local_ollama.configure(&config.ai);
        Self {
            engine: Mutex::new(NotificationEngine::new(config, version)),
            local_ollama: Mutex::new(local_ollama),
            store,
            webhook: Mutex::new(None),
            telegram_offset: AtomicI64::new(0),
            first_os_scan_done: AtomicBool::new(false),
            last_tray_status: Mutex::new(None),
            active_composer: Mutex::new(None),
            composer_transition: tokio::sync::Mutex::new(()),
            hotkey_controller: Mutex::new(None),
        }
    }

    fn ai_for_request(&self) -> AiConfig {
        let mut ai = self.engine.lock().unwrap().config.ai.clone();
        if ai.provider == LlmProviderKind::Ollama {
            self.local_ollama.lock().unwrap().resolve(&mut ai.ollama_url);
        }
        ai
    }

    async fn ollama_models(&self, mut url: String) -> Result<Vec<String>, String> {
        self.local_ollama.lock().unwrap().resolve(&mut url);
        providers::llm::fetch_ollama_models(&url).await
    }

    fn edit_config(&self, edit: impl FnOnce(&mut models::AppConfig)) -> Result<(), String> {
        self.engine.lock().unwrap().edit_config(edit, |next| self.store.save(next))
    }

    fn set_pause(&self, permanent: bool, until: Option<i64>) -> Result<(), String> {
        self.edit_config(|next| {
            next.preferences.notifications_paused = permanent;
            next.preferences.snooze_until = until;
        })
    }

    // The keyring is authoritative. Loading the app also refreshes these
    // derived flags, so a secret change needs no second write to JSON.
    fn refresh_secret_flags(&self) {
        let mut engine = self.engine.lock().unwrap();
        let mut next = engine.config.clone();
        self.store.sync_secret_flags(&mut next);
        engine.update_config(next);
    }

    fn ai_secret_key(provider: LlmProviderKind) -> Option<&'static str> {
        match provider {
            LlmProviderKind::Ollama => None,
            LlmProviderKind::OpenaiCompatible => Some("ai_openai"),
            LlmProviderKind::Gemini => Some("ai_gemini"),
            LlmProviderKind::Anthropic => Some("ai_anthropic"),
        }
    }

    fn get_ai_api_key(&self, provider: LlmProviderKind) -> Option<String> {
        Self::ai_secret_key(provider).and_then(|k| self.store.get_named_secret(k))
    }

    fn hide_composer_window(&self, app: &AppHandle) {
        self.active_composer.lock().unwrap().take();
        self.hide_composer_view(app);
        let _ = app.emit_to("composer", EVENT_COMPOSER, ());
    }

    fn hide_composer_view(&self, app: &AppHandle) {
        if let Some(win) = app.get_webview_window("composer") {
            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = win.hwnd() {
                platform::hide_hwnd(hwnd.0);
            }
            let _ = win.hide();
        }
    }

    fn is_composer_visible(&self, app: &AppHandle) -> bool {
        let Some(win) = app.get_webview_window("composer") else {
            return false;
        };
        #[cfg(target_os = "windows")]
        {
            win.hwnd()
                .map(|h| platform::is_hwnd_visible(h.0))
                .unwrap_or(false)
        }
        #[cfg(not(target_os = "windows"))]
        {
            win.is_visible().unwrap_or(false)
        }
    }

    fn trigger_composer(self: &Arc<Self>, app: &AppHandle) {
        if self.is_composer_visible(app) {
            return;
        }
        let ai_cfg = self.engine.lock().unwrap().config.ai.clone();
        if !ai_cfg.enabled {
            return;
        }

        let rt = Arc::clone(self);
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            // A repeated shortcut must not capture a second window during OCR or paste.
            let Ok(_transition) = rt.composer_transition.try_lock() else { return };
            if rt.active_composer.lock().unwrap().is_some() {
                return;
            }
            let ocr_mode = ai_cfg.ocr_mode;
            let always_ocr = ai_cfg.always_use_ocr;
            let native_lang = ai_cfg.native_language.clone();
            let owner = composer_hwnd(&handle);

            let captured = tokio::task::spawn_blocking(move || {
                composer_win::capture_active_window_context(owner, ocr_mode, always_ocr, &native_lang)
            })
            .await;

            let Ok(Some(cap)) = captured else {
                return;
            };
            if rt.engine.lock().unwrap().config.ai != ai_cfg {
                return;
            }
            let Some(win) = handle.get_webview_window("composer") else { return };

            let session_id = uuid::Uuid::new_v4().to_string();
            let has_screenshot = cap.screenshot_png_b64.is_some();
            let payload = ComposerSessionPayload {
                session_id,
                app_title: cap.app_title,
                capture_method: cap.capture_method,
                raw_context: cap.raw_context,
                draft_text: cap.draft_text,
                has_initial_draft: cap.has_initial_draft,
                has_screenshot,
                ocr_warning: cap.ocr_warning,
            };

            *rt.active_composer.lock().unwrap() = Some(ActiveComposerSession {
                payload,
                target_hwnd: cap.target_hwnd,
                screenshot_png_b64: cap.screenshot_png_b64,
                lifetime: tokio::sync::watch::channel(()).0,
            });

            // Hide alert popup if visible so fullscreen composer sits cleanly on top
            hide_custom_popup(&handle);

            let (mx, my, mw, mh) = cap.monitor_rect;
            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = win.hwnd() {
                composer_win::show_fullscreen_overlay(hwnd.0, mx, my, mw, mh);
                let _ = win.set_focus();
                let _ = handle.emit_to("composer", EVENT_COMPOSER, ());
                return;
            }
            let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(mx, my)));
            let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(mw as u32, mh as u32)));
            let _ = win.show();
            let _ = win.set_focus();
            let _ = handle.emit_to("composer", EVENT_COMPOSER, ());
        });
    }

    async fn check_ai_health(&self, app: &AppHandle) {
        let (cfg, lang) = {
            let eng = self.engine.lock().unwrap();
            (eng.config.clone(), eng.config.preferences.language)
        };
        let ai = &cfg.ai;
        let next_status = if !ai.enabled {
            NotificationEngine::default_ai_status(&cfg)
        } else if ai.provider == LlmProviderKind::Ollama {
            match self.ollama_models(ai.ollama_url.clone()).await {
                Ok(models) => {
                    let chosen = ai.ollama_model.trim();
                    if chosen.is_empty() {
                        AiStatus {
                            enabled: true,
                            state: "warning".to_string(),
                            provider_label: "Ollama".to_string(),
                            model: String::new(),
                            detail: lang.text(
                                "Ollama online, pick a model",
                                "Ollama доступна, виберіть модель",
                                "Ollama est disponible, choisissez un modèle",
                                "Ollama активна, выберите модель",
                            )
                            .to_string(),
                        }
                    } else if models.iter().any(|m| m == chosen || m.starts_with(&format!("{chosen}:")))
                    {
                        AiStatus {
                            enabled: true,
                            state: "ready".to_string(),
                            provider_label: "Ollama".to_string(),
                            model: chosen.to_string(),
                            detail: format!("Ollama · {chosen}"),
                        }
                    } else {
                        AiStatus {
                            enabled: true,
                            state: "warning".to_string(),
                            provider_label: "Ollama".to_string(),
                            model: chosen.to_string(),
                            detail: local_format!(lang, "Model {chosen} not found in Ollama",
                "Модель {chosen} не знайдено в Ollama", "Modèle {chosen} introuvable dans Ollama", "Модель {chosen} не найдена в Ollama"),
                        }
                    }
                }
                Err(_) => AiStatus {
                    enabled: true,
                    state: "error".to_string(),
                    provider_label: "Ollama".to_string(),
                    model: ai.ollama_model.clone(),
                    detail: lang.text("Ollama unreachable", "Ollama недоступна", "Ollama inaccessible", "Ollama недоступна")
                    .to_string(),
                },
            }
        } else {
            NotificationEngine::default_ai_status(&cfg)
        };

        {
            let mut engine = self.engine.lock().unwrap();
            if engine.config.ai != *ai || engine.config.preferences.language != lang {
                return;
            }
            engine.update_ai_status(next_status);
        }
        self.emit_snapshot(app);
    }

    fn emit_snapshot(&self, app: &AppHandle) -> AppStateSnapshot {
        let snapshot = self.engine.lock().unwrap().snapshot();
        if snapshot.summary.total_unread == 0 && POPUP_IS_ALERT_MODE.load(Ordering::SeqCst) {
            hide_custom_popup(app);
        }
        *self.last_tray_status.lock().unwrap() = Some(snapshot.tray_status);
        tray::update_tray_visuals(app, &snapshot, false);
        let _ = app.emit(EVENT_STATE, &snapshot);
        snapshot
    }

    fn sync_tray_if_status_changed(&self, app: &AppHandle, snapshot: &AppStateSnapshot) -> bool {
        let mut last = self.last_tray_status.lock().unwrap();
        if *last != Some(snapshot.tray_status) {
            *last = Some(snapshot.tray_status);
            drop(last);
            tray::update_tray_visuals(app, snapshot, false);
            let _ = app.emit(EVENT_STATE, snapshot);
            true
        } else {
            false
        }
    }

    fn dispatch_alerts(&self, app: &AppHandle, alerts: Vec<AlertDispatch>) {
        if alerts.is_empty() {
            return;
        }
        let (show_popup, lang) = {
            let eng = self.engine.lock().unwrap();
            (
                eng.config.preferences.show_desktop_popup,
                eng.config.preferences.language,
            )
        };

        // Emit sound alerts to main window only when sound is active (silent during timed pause)
        for alert in &alerts {
            if alert.sound_id != crate::models::SoundId::None {
                let _ = app.emit_to("main", EVENT_ALERT, alert);
            }
        }

        if show_popup {
            // Only alerts whose popup_behavior is not Hidden trigger the custom popup
            let popup_alerts: Vec<&AlertDispatch> = alerts
                .iter()
                .filter(|a| a.popup_behavior != PopupBehavior::Hidden)
                .collect();

            // Priority: Sticky VIP > Sticky Unknown > AutoHide3s Normal (latest wins within tier)
            let hero = popup_alerts
                .iter()
                .rev()
                .find(|a| a.popup_behavior == PopupBehavior::Sticky && a.item.is_vip)
                .or_else(|| {
                    popup_alerts
                        .iter()
                        .rev()
                        .find(|a| a.popup_behavior == PopupBehavior::Sticky)
                })
                .or_else(|| popup_alerts.last())
                .copied();

            if let Some(alert) = hero {
                if !show_custom_popup(app, "alert", Some(alert.clone()), false) {
                    // Fallback to native OS toast only if popup window is unavailable
                    let prefix = if alert.item.is_vip { "★ VIP · " } else { "" };
                    let rem = if alert.is_reminder {
                        lang.text(" (reminder)", " (нагадування)", " (rappel)", " (напоминание)")
                    } else {
                        ""
                    };
                    let title = format!(
                        "O!o! {prefix}{} — {}{rem}",
                        alert.item.messenger.display_name(),
                        alert.item.sender
                    );
                    let body = if alert.hide_preview {
                        lang.text(
                            "You have an unread message",
                            "У вас є непрочитане повідомлення",
                            "Vous avez un message non lu",
                            "Есть непрочитанное сообщение",
                        ).to_string()
                    } else {
                        alert.item.preview.clone().unwrap_or_else(|| {
                            lang.text(
                                "New unread message",
                                "Нове непрочитане повідомлення",
                                "Nouveau message non lu",
                                "Новое непрочитанное сообщение",
                            ).to_string()
                        })
                    };
                    let _ = app.notification().builder().title(title).body(body).show();
                }
            }
        }
    }

    fn configure_webhook(self: &Arc<Self>, app: &AppHandle, cfg: &WebhookConfig) -> Result<(), String> {
        let mut guard = self.webhook.lock().unwrap();
        if !cfg.enabled {
            if let Some(prev) = guard.take() {
                prev.stop();
            }
            return Ok(());
        }
        if cfg.port < 1024 || cfg.token.trim().is_empty() {
            return Err("Invalid webhook port or token".into());
        }
        if let Some(current) = guard.as_ref().filter(|h| h.port() == cfg.port) {
            current.rotate(cfg.token.clone());
            return Ok(());
        }

        let rt_arc = Arc::clone(self);
        let app_handle = app.clone();
        let handle = start_webhook_server(
            cfg.port,
            cfg.token.clone(),
            Arc::new(move |cmd| match cmd {
                WebhookCommand::Push(ev) => {
                    let alert = rt_arc.engine.lock().unwrap().push_event(ev);
                    rt_arc.emit_snapshot(&app_handle);
                    if let Some(a) = alert {
                        rt_arc.dispatch_alerts(&app_handle, vec![a]);
                    }
                }
                WebhookCommand::Acknowledge(ext_id) => {
                    let changed = rt_arc.engine.lock().unwrap().acknowledge_external(&ext_id);
                    if changed {
                        rt_arc.emit_snapshot(&app_handle);
                    }
                }
            }),
        )?;

        if let Some(prev) = guard.replace(handle) {
            prev.stop();
        }
        Ok(())
    }

    fn run_os_scan(&self, app: &AppHandle) {
        let (enabled_auto, cfg_snapshot) = {
            let eng = self.engine.lock().unwrap();
            let mut set = HashSet::new();
            for id in MessengerId::PRIMARY {
                if let Some(m) = eng.config.messengers.get(id) {
                    if m.enabled && matches!(m.mode, ProviderMode::Auto | ProviderMode::Hybrid) {
                        set.insert(id);
                    }
                }
            }
            (set, eng.config.clone())
        };

        let lang = cfg_snapshot.preferences.language;
        let scan = platform::scan_os_sources(&enabled_auto, lang);
        let silent_initial = !self.first_os_scan_done.swap(true, Ordering::SeqCst);

        let mut all_alerts = Vec::new();
        let any_changed: bool;

        {
            let mut eng = self.engine.lock().unwrap();

            let (c1, mut a1) =
                eng.sync_snapshot(SourceKind::OsToast, scan.toast_events, None, silent_initial);
            let (c2, mut a2) =
                eng.sync_snapshot(SourceKind::OsBadge, scan.badge_events, None, silent_initial);
            let (c3, mut a3) =
                eng.sync_snapshot(SourceKind::WindowTitle, scan.window_events, None, silent_initial);

            any_changed = c1 || c2 || c3;
            all_alerts.append(&mut a1);
            all_alerts.append(&mut a2);
            all_alerts.append(&mut a3);

            let now = Utc::now().timestamp_millis();
            for id in MessengerId::PRIMARY {
                let Some(m) = cfg_snapshot.messengers.get(id) else {
                    continue;
                };
                let app_running = scan.running_apps.contains(&id);
                let os_channel = scan.detected_channels.contains(&id);
                let phonelink_active =
                    scan.phonelink_running && scan.phonelink_channels.contains(&id);

                if !m.enabled {
                    eng.update_health(
                        id,
                        ProviderHealth {
                            messenger: id,
                            mode: m.mode,
                            status: "disabled".to_string(),
                            app_running: app_running || phonelink_active,
                            os_channel_detected: os_channel,
                            message: lang.text("Disabled", "Вимкнено", "Désactivé", "Отключено").to_string(),
                            last_checked_at: now,
                            last_error: None,
                        },
                    );
                    continue;
                }

                if matches!(m.mode, ProviderMode::Auto | ProviderMode::Hybrid) {
                    let note = scan.notes.get(&id).cloned();
                    let (status, msg) = if let Some(n) = note {
                        ("warning".to_string(), n)
                    } else if id == MessengerId::Viber
                        && app_running
                        && !phonelink_active
                    {
                        (
                            "warning".to_string(),
                            lang.text(
                                "If Viber alerts are missing, try Phone Link",
                                "Немає сповіщень Viber. Увімкніть «Зв’язок зі смартфоном»",
                                "Aucune alerte Viber. Activez Mobile connecté",
                                "Viber Desktop не шлёт уведомления в Windows — включите Viber в «Связь с телефоном»",
                            )
                            .to_string(),
                        )
                    } else if scan.wpn_available && (os_channel || app_running) {
                        let detail = match (os_channel, app_running, phonelink_active) {
                            (true, true, _) => lang.text("Auto · channel and app active", "Авто · канал і програма активні", "Auto · canal et application actifs", "Авто · канал и приложение активны"),
                            (true, false, true) => lang.text("Auto · Phone Link active", "Авто · Зв’язок зі смартфоном", "Auto · Mobile connecté", "Авто · Связь с телефоном"),
                            (true, false, false) => lang.text("Auto · channel detected", "Авто · канал виявлено", "Auto · canal détecté", "Авто · канал обнаружен"),
                            (false, true, _) => lang.text("Auto · app running", "Авто · програму запущено", "Auto · application en cours", "Авто · приложение запущено"),
                            _ => "",
                        };
                        ("active".to_string(), detail.to_string())
                    } else if scan.wpn_available {
                        (
                            "idle".to_string(),
                            lang.text(
                                "Auto (Windows): waiting for app notifications",
                                "Авто (Windows) · очікування сповіщень",
                                "Auto (Windows) · en attente des notifications",
                                "Авто (Windows): ждём уведомлений от приложения",
                            )
                            .to_string(),
                        )
                    } else {
                        (
                            "warning".to_string(),
                            lang.text(
                                "No OS channel. Try an API or webhook",
                                "Канал ОС недоступний. Спробуйте API або вебхук",
                                "Canal système indisponible. Essayez l’API ou le webhook",
                                "Канал ОС недоступен — включите Pro-режим",
                            )
                            .to_string(),
                        )
                    };

                    eng.update_health(
                        id,
                        ProviderHealth {
                            messenger: id,
                            mode: m.mode,
                            status,
                            app_running: app_running || phonelink_active,
                            os_channel_detected: os_channel,
                            message: msg,
                            last_checked_at: now,
                            last_error: None,
                        },
                    );
                }
            }
        }

        if any_changed || silent_initial {
            self.emit_snapshot(app);
        } else {
            let snapshot = self.engine.lock().unwrap().snapshot();
            if !self.sync_tray_if_status_changed(app, &snapshot) {
                let _ = app.emit(EVENT_STATE, &snapshot);
            }
        }
        self.dispatch_alerts(app, all_alerts);
    }

    async fn run_pro_scan(&self, app: &AppHandle) {
        let cfg = self.engine.lock().unwrap().config.clone();
        let lang = cfg.preferences.language;

        // 1. Gmail Pro (IMAP or REST API)
        if cfg.messengers.gmail.enabled
            && matches!(cfg.messengers.gmail.mode, ProviderMode::Pro | ProviderMode::Hybrid)
        {
            if let (Some(gcfg), Some(secret)) = (
                cfg.messengers.gmail.gmail.as_ref(),
                self.store.get_secret(MessengerId::Gmail),
            ) {
                match providers::gmail::fetch_gmail(gcfg, &secret).await {
                    Ok((kind, events)) => {
                        let count = events.len();
                        let alerts = {
                            let mut eng = self.engine.lock().unwrap();
                            let (_, alerts) = eng.sync_snapshot(
                                kind,
                                events,
                                Some(MessengerId::Gmail),
                                false,
                            );
                            eng.update_health(
                                MessengerId::Gmail,
                                ProviderHealth {
                                    messenger: MessengerId::Gmail,
                                    mode: cfg.messengers.gmail.mode,
                                    status: "active".to_string(),
                                    app_running: true,
                                    os_channel_detected: false,
                                    message: local_format!(lang, "API/IMAP connected (unread: {count})",
                "API/IMAP підключено (непрочитаних {count})", "API/IMAP connecté ({count} non lus)", "API/IMAP подключён (непрочитанных: {count})"),
                                    last_checked_at: Utc::now().timestamp_millis(),
                                    last_error: None,
                                },
                            );
                            alerts
                        };
                        self.emit_snapshot(app);
                        self.dispatch_alerts(app, alerts);
                    }
                    Err(err) => {
                        self.engine.lock().unwrap().update_health(
                            MessengerId::Gmail,
                            ProviderHealth {
                                messenger: MessengerId::Gmail,
                                mode: cfg.messengers.gmail.mode,
                                status: "error".to_string(),
                                app_running: false,
                                os_channel_detected: false,
                                message: lang.text(
                                    "Gmail Pro connection error",
                                    "Помилка підключення Gmail Pro",
                                    "Échec de la connexion Gmail Pro",
                                    "Ошибка подключения Gmail Pro",
                                )
                                .to_string(),
                                last_checked_at: Utc::now().timestamp_millis(),
                                last_error: Some(err),
                            },
                        );
                        self.emit_snapshot(app);
                    }
                }
            }
        }

        // 2. Telegram Pro (Bot/Bridge API)
        if cfg.messengers.telegram.enabled
            && matches!(
                cfg.messengers.telegram.mode,
                ProviderMode::Pro | ProviderMode::Hybrid
            )
        {
            if let (Some(tcfg), Some(token)) = (
                cfg.messengers.telegram.telegram.as_ref(),
                self.store.get_secret(MessengerId::Telegram),
            ) {
                let mut offset = self.telegram_offset.load(Ordering::SeqCst);
                match providers::telegram::fetch_telegram_updates(tcfg, &token, &mut offset).await {
                    Ok(events) => {
                        self.telegram_offset.store(offset, Ordering::SeqCst);
                        let mut alerts = Vec::new();
                        {
                            let mut eng = self.engine.lock().unwrap();
                            for ev in events {
                                if let Some(a) = eng.push_event(ev) {
                                    alerts.push(a);
                                }
                            }
                            eng.update_health(
                                MessengerId::Telegram,
                                ProviderHealth {
                                    messenger: MessengerId::Telegram,
                                    mode: cfg.messengers.telegram.mode,
                                    status: "active".to_string(),
                                    app_running: true,
                                    os_channel_detected: false,
                                    message: lang.text("Telegram API connected", "Telegram API підключено", "API Telegram connectée", "Telegram API подключён")
                                    .to_string(),
                                    last_checked_at: Utc::now().timestamp_millis(),
                                    last_error: None,
                                },
                            );
                        }
                        self.emit_snapshot(app);
                        self.dispatch_alerts(app, alerts);
                    }
                    Err(err) => {
                        self.engine.lock().unwrap().update_health(
                            MessengerId::Telegram,
                            ProviderHealth {
                                messenger: MessengerId::Telegram,
                                mode: cfg.messengers.telegram.mode,
                                status: "error".to_string(),
                                app_running: false,
                                os_channel_detected: false,
                                message: lang.text("Telegram API error", "Помилка Telegram API", "Erreur de l’API Telegram", "Ошибка Telegram API")
                                .to_string(),
                                last_checked_at: Utc::now().timestamp_millis(),
                                last_error: Some(err),
                            },
                        );
                        self.emit_snapshot(app);
                    }
                }
            }
        }

        // 3. MS Teams Pro (Graph API)
        if cfg.messengers.teams.enabled
            && matches!(cfg.messengers.teams.mode, ProviderMode::Pro | ProviderMode::Hybrid)
        {
            if let Some(token) = self.store.get_secret(MessengerId::Teams) {
                match providers::teams::fetch_teams_unread(&token).await {
                    Ok(events) => {
                        let count = events.len();
                        let alerts = {
                            let mut eng = self.engine.lock().unwrap();
                            let (_, alerts) = eng.sync_snapshot(
                                SourceKind::TeamsGraph,
                                events,
                                Some(MessengerId::Teams),
                                false,
                            );
                            eng.update_health(
                                MessengerId::Teams,
                                ProviderHealth {
                                    messenger: MessengerId::Teams,
                                    mode: cfg.messengers.teams.mode,
                                    status: "active".to_string(),
                                    app_running: true,
                                    os_channel_detected: false,
                                    message: local_format!(lang, "Graph API connected (chats: {count})",
                "Graph API підключено (чатів {count})", "API Graph connectée ({count} discussions)", "Graph API подключён (чатов: {count})"),
                                    last_checked_at: Utc::now().timestamp_millis(),
                                    last_error: None,
                                },
                            );
                            alerts
                        };
                        self.emit_snapshot(app);
                        self.dispatch_alerts(app, alerts);
                    }
                    Err(err) => {
                        self.engine.lock().unwrap().update_health(
                            MessengerId::Teams,
                            ProviderHealth {
                                messenger: MessengerId::Teams,
                                mode: cfg.messengers.teams.mode,
                                status: "error".to_string(),
                                app_running: false,
                                os_channel_detected: false,
                                message: lang.text(
                                    "Microsoft Graph API error",
                                    "Помилка Microsoft Graph API",
                                    "Erreur de l’API Microsoft Graph",
                                    "Ошибка Microsoft Graph API",
                                )
                                .to_string(),
                                last_checked_at: Utc::now().timestamp_millis(),
                                last_error: Some(err),
                            },
                        );
                        self.emit_snapshot(app);
                    }
                }
            }
        }
    }
}

// ==================== TAURI COMMANDS ====================

#[tauri::command]
fn get_state(rt: State<'_, Arc<SharedRuntime>>) -> AppStateSnapshot {
    rt.engine.lock().unwrap().snapshot()
}

#[tauri::command]
fn update_preferences(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    preferences: NotificationPreferences,
) -> Result<AppStateSnapshot, String> {
    let launch_at_login = preferences.launch_at_login;
    let new_lang = preferences.language;
    let lang_changed = {
        let mut eng = rt.engine.lock().unwrap();
        let prev_lang = eng.config.preferences.language;
        let mut next = eng.config.clone();
        next.preferences = preferences;
        let change_startup = launch_at_login != eng.config.preferences.launch_at_login;
        let set_startup = |enabled| {
            let autostart = app.autolaunch();
            if enabled { autostart.enable() } else { autostart.disable() }
                .map_err(|err| err.to_string())
        };
        if change_startup {
            set_startup(launch_at_login)?;
        }
        if let Err(err) = rt.store.save(&next) {
            if change_startup {
                let _ = set_startup(!launch_at_login);
            }
            return Err(err);
        }
        eng.update_config(next);
        prev_lang != new_lang
    };

    if lang_changed {
        *models::UI_LANGUAGE.write().unwrap() = new_lang;
        tray::update_tray_menu_language(&app, new_lang);
        let rt_clone = Arc::clone(&rt);
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                rt_clone.run_os_scan(&app_clone);
            })
            .await;
        });
    }

    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn upsert_rule(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    mut rule: ContactRule,
) -> Result<AppStateSnapshot, String> {
    if rule.id.trim().is_empty() {
        rule.id = uuid::Uuid::new_v4().to_string();
    }
    if rule.created_at == 0 {
        rule.created_at = Utc::now().timestamp_millis();
    }
    rt.edit_config(|cfg| cfg.upsert_rule(rule))?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn delete_rule(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    rule_id: String,
) -> Result<AppStateSnapshot, String> {
    rt.edit_config(|cfg| cfg.delete_rule(&rule_id))?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn delete_rules(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    rule_ids: Vec<String>,
) -> Result<AppStateSnapshot, String> {
    rt.edit_config(|cfg| cfg.delete_rules(&rule_ids))?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn move_rules_role(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    rule_ids: Vec<String>,
    role: ContactRuleRole,
) -> Result<AppStateSnapshot, String> {
    rt.edit_config(|cfg| cfg.move_rules_role(&rule_ids, role))?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn mark_popup_seen(app: AppHandle, rt: State<'_, Arc<SharedRuntime>>) -> AppStateSnapshot {
    let changed = rt.engine.lock().unwrap().mark_all_tray_seen();
    if changed {
        rt.emit_snapshot(&app)
    } else {
        rt.engine.lock().unwrap().snapshot()
    }
}

#[tauri::command]
fn quick_rule(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    sender: String,
    messenger: String,
    role: ContactRuleRole,
) -> Result<AppStateSnapshot, String> {
    let rule = ContactRule {
        id: uuid::Uuid::new_v4().to_string(),
        name_pattern: sender.trim().to_string(),
        messenger,
        role,
        match_type: ContactMatchType::Contains,
        custom_sound: None,
        custom_repeat_minutes: None,
        enabled: true,
        created_at: Utc::now().timestamp_millis(),
    };
    rt.edit_config(|cfg| {
        // Remove conflicting rule with identical pattern+messenger
        cfg.rules.retain(|r| {
            !(r.name_pattern.eq_ignore_ascii_case(&rule.name_pattern)
                && r.messenger == rule.messenger)
        });
        cfg.upsert_rule(rule);
    })?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn update_messenger_settings(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    messenger: MessengerId,
    settings: MessengerSettings,
) -> Result<AppStateSnapshot, String> {
    rt.edit_config(|next| {
        if let Some(slot) = next.messengers.get_mut(messenger) {
            *slot = settings;
        }
        rt.store.sync_secret_flags(next);
    })?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn save_messenger_secret(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    messenger: MessengerId,
    secret: String,
) -> Result<AppStateSnapshot, String> {
    rt.store.set_secret(messenger, &secret)?;
    rt.refresh_secret_flags();
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
async fn test_messenger_connection(
    rt: State<'_, Arc<SharedRuntime>>,
    messenger: MessengerId,
    secret_override: Option<String>,
) -> Result<ProTestResult, String> {
    let cfg = rt.engine.lock().unwrap().config.clone();
    let secret = secret_override
        .filter(|s| !s.trim().is_empty())
        .or_else(|| rt.store.get_secret(messenger))
        .unwrap_or_default();

    let lang = cfg.preferences.language;
    let result = match messenger {
        MessengerId::Gmail => {
            let gcfg = cfg.messengers.gmail.gmail.unwrap_or_default();
            providers::gmail::test_gmail(&gcfg, &secret).await
        }
        MessengerId::Telegram => providers::telegram::test_telegram(&secret).await,
        MessengerId::Teams => providers::teams::test_teams(&secret).await,
        MessengerId::Whatsapp | MessengerId::Viber => ProTestResult {
            ok: false,
            message: lang.text(
                "Use Auto mode (Windows) or Mobile Bridge / Webhook for this messenger.",
                "Використовуйте авторежим Windows або вебхук.",
                "Utilisez le mode Auto de Windows ou le webhook.",
                "Для этого мессенджера используйте Авто-режим (Windows) или Мобильный мост / Webhook.",
            )
            .to_string(),
            unread_count: None,
        },
        MessengerId::Custom => ProTestResult {
            ok: rt.webhook.lock().unwrap().is_some(),
            message: if cfg.webhook.enabled {
                lang.text("Webhook active", "Вебхук активний", "Webhook actif", "Webhook активен")
            } else {
                lang.text("Disabled", "Вимкнено", "Désactivé", "Отключено")
            }.to_string(),
            unread_count: None,
        },
    };
    Ok(result)
}

#[tauri::command]
fn update_webhook_config(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    webhook: WebhookConfig,
) -> Result<AppStateSnapshot, String> {
    {
        let mut eng = rt.engine.lock().unwrap();
        let mut next = eng.config.clone();
        next.webhook = webhook;
        rt.configure_webhook(&app, &next.webhook)?;
        if let Err(err) = rt.store.save(&next) {
            let _ = rt.configure_webhook(&app, &eng.config.webhook);
            return Err(err);
        }
        eng.update_config(next);
    }
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn regenerate_webhook_token(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
) -> Result<AppStateSnapshot, String> {
    let mut webhook = rt.engine.lock().unwrap().config.webhook.clone();
    webhook.token = generate_token();
    update_webhook_config(app, rt, webhook)
}

#[tauri::command]
fn acknowledge_item(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    item_id: String,
) -> AppStateSnapshot {
    rt.engine.lock().unwrap().acknowledge_item(&item_id);
    rt.emit_snapshot(&app)
}

#[tauri::command]
fn acknowledge_all(app: AppHandle, rt: State<'_, Arc<SharedRuntime>>) -> AppStateSnapshot {
    rt.engine.lock().unwrap().acknowledge_all();
    hide_custom_popup(&app);
    rt.emit_snapshot(&app)
}

#[tauri::command]
fn set_snooze(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    minutes: Option<u32>,
    permanent: Option<bool>,
) -> Result<AppStateSnapshot, String> {
    let is_perm = permanent.unwrap_or(false);
    let until = if is_perm {
        None
    } else {
        minutes.map(|m| Utc::now().timestamp_millis() + (m as i64) * 60_000)
    };
    rt.set_pause(is_perm, until)?;
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
fn trigger_test_alert(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    vip: bool,
) -> AppStateSnapshot {
    let lang = rt.engine.lock().unwrap().config.preferences.language;
    let (messenger, sender, preview) = if vip {
        // Pick first VIP rule name if user created one, else demo VIP contact
        let vip_name = rt
            .engine
            .lock()
            .unwrap()
            .config
            .rules
            .iter()
            .find(|r| r.enabled && r.role == ContactRuleRole::Vip)
            .map(|r| r.name_pattern.clone());
        (
            MessengerId::Telegram,
            vip_name.unwrap_or_else(|| {
                lang.text("Alex (VIP test)", "Анна (тест VIP)", "Alex (test VIP)", "Анна (VIP-тест)").to_string()
            }),
            lang.text(
                "Urgent! Please check your chat message.",
                "Терміново! Перевірте повідомлення в чаті.",
                "Urgent ! Consultez votre conversation.",
                "Срочно! Посмотри, пожалуйста, сообщение в чате.",
            )
            .to_string(),
        )
    } else {
        (
            MessengerId::Whatsapp,
            lang.text("Sam (Test)", "Олексій (тест)", "Sam (test)", "Алексей (Тест)").to_string(),
            lang.text(
                "Hi! This is a test O!o! notification — everything works!",
                "Привіт! Це тестове сповіщення O!o!",
                "Bonjour ! Ceci est une notification de test O!o!",
                "Привет! Это тестовое уведомление O!o! — всё работает!",
            )
            .to_string(),
        )
    };

    let raw = RawNotificationEvent {
        external_id: format!("test-{}", Utc::now().timestamp_millis()),
        messenger,
        source_kind: SourceKind::Test,
        sender: sender.clone(),
        sender_id: None,
        preview: Some(preview),
        count: 1,
        timestamp: Utc::now().timestamp_millis(),
    };

    let alert = rt.engine.lock().unwrap().push_test_event(raw, vip);

    let snap = rt.emit_snapshot(&app);
    if let Some(a) = alert {
        rt.dispatch_alerts(&app, vec![a]);
    }
    snap
}

#[tauri::command]
async fn refresh_now(app: AppHandle, rt: State<'_, Arc<SharedRuntime>>) -> Result<AppStateSnapshot, String> {
    let rt_clone = Arc::clone(&rt);
    let app_clone = app.clone();
    tokio::task::spawn_blocking(move || {
        rt_clone.run_os_scan(&app_clone);
    })
    .await
    .map_err(|e| e.to_string())?;
    rt.run_pro_scan(&app).await;
    Ok(rt.engine.lock().unwrap().snapshot())
}

#[tauri::command]
fn open_messenger(app: AppHandle, messenger: MessengerId) -> Result<(), String> {
    if messenger == MessengerId::Custom {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
        return Ok(());
    }
    platform::open_messenger_window(messenger)
}

#[tauri::command]
fn open_main_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn hide_popup(app: AppHandle) {
    hide_custom_popup(&app);
}

#[tauri::command]
fn resize_popup(app: AppHandle, height: f64) {
    position_and_resize_popup(&app, height);
}

#[tauri::command]
fn reveal_popup(app: AppHandle, height: f64) {
    let pending = POPUP_PENDING_REVEAL.swap(false, Ordering::SeqCst);
    let activate = POPUP_PENDING_ACTIVATE.load(Ordering::SeqCst);
    if pending || !is_popup_currently_visible(&app) {
        apply_popup_bounds(&app, height, true, activate);
    } else {
        apply_popup_bounds(&app, height, false, false);
    }
}

// ==================== AI COMPOSER COMMANDS ====================

#[tauri::command]
fn update_ai_config(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    mut ai: AiConfig,
) -> Result<AppStateSnapshot, String> {
    if ai.enabled {
        composer_win::parse_hotkey_string(&ai.hotkey)?;
    }
    {
        let mut eng = rt.engine.lock().unwrap();
        let mut next = eng.config.clone();
        next.ai = ai;
        rt.store.sync_secret_flags(&mut next);
        rt.store.save(&next)?;
        ai = next.ai.clone();
        eng.update_config(next);
    }
    rt.local_ollama.lock().unwrap().configure(&ai);
    if !ai.enabled {
        rt.hide_composer_window(&app);
    }
    if let Some(ctrl) = rt.hotkey_controller.lock().unwrap().as_ref() {
        ctrl.update(ai.enabled, &ai.hotkey);
    }
    let snap = rt.emit_snapshot(&app);
    let rt_bg = Arc::clone(&rt);
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        rt_bg.check_ai_health(&app_bg).await;
    });
    Ok(snap)
}

#[tauri::command]
fn get_composer_session(rt: State<'_, Arc<SharedRuntime>>) -> Option<ComposerSessionPayload> {
    rt.active_composer
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.payload.clone())
}

#[tauri::command]
fn save_ai_secret(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    provider: LlmProviderKind,
    secret: String,
) -> Result<AppStateSnapshot, String> {
    let key = SharedRuntime::ai_secret_key(provider)
        .ok_or_else(|| "Ollama does not need an API key".to_string())?;
    rt.store.set_named_secret(key, &secret)?;
    rt.refresh_secret_flags();
    Ok(rt.emit_snapshot(&app))
}

#[tauri::command]
async fn fetch_ollama_models(rt: State<'_, Arc<SharedRuntime>>, base_url: String) -> Result<Vec<String>, String> {
    rt.ollama_models(base_url).await
}

#[tauri::command]
fn list_ocr_languages() -> Vec<String> {
    composer_win::list_windows_ocr_languages()
}

#[tauri::command]
async fn test_ai_connection(
    rt: State<'_, Arc<SharedRuntime>>,
    secret_override: Option<String>,
) -> Result<ProTestResult, String> {
    let ai_cfg = rt.ai_for_request();
    let api_key = secret_override
        .filter(|s| !s.trim().is_empty())
        .or_else(|| rt.get_ai_api_key(ai_cfg.provider));
    Ok(providers::llm::test_llm_connection(&ai_cfg, api_key.as_deref()).await)
}

#[tauri::command]
fn open_composer_now(app: AppHandle, rt: State<'_, Arc<SharedRuntime>>) {
    rt.trigger_composer(&app);
}

#[tauri::command]
async fn composer_analyze(
    rt: State<'_, Arc<SharedRuntime>>,
    session_id: String,
    force_vision: bool,
) -> Result<ContextAnalysisResult, String> {
    let ai_cfg = rt.ai_for_request();
    let api_key = rt.get_ai_api_key(ai_cfg.provider);

    let (raw_context, screenshot_b64, lifetime) = {
        let guard = rt.active_composer.lock().unwrap();
        let s = require_session(&guard, &session_id)?;
        (
            s.payload.raw_context.clone(),
            s.image_for_analysis(force_vision).map(str::to_owned),
            s.lifetime.subscribe(),
        )
    };

    during_session(lifetime, providers::llm::analyze_context(
        &ai_cfg, api_key.as_deref(), &raw_context, screenshot_b64.as_deref(),
    )).await
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    composer_win::open_external_url(&url)
}

#[tauri::command]
async fn composer_autocomplete(
    rt: State<'_, Arc<SharedRuntime>>,
    session_id: String,
    messages: Vec<CapturedMessage>,
    reply_to: Option<CapturedMessage>,
    draft: String,
    target_lang: String,
) -> Result<AutocompleteResult, String> {
    let lifetime = require_session(&rt.active_composer.lock().unwrap(), &session_id)?.lifetime.subscribe();
    let ai_cfg = rt.ai_for_request();
    if !ai_cfg.enabled || !ai_cfg.autocomplete_enabled {
        return Ok(AutocompleteResult {
            suggestions: Vec::new(),
        });
    }
    let api_key = rt.get_ai_api_key(ai_cfg.provider);
    during_session(lifetime, providers::llm::generate_autocomplete(
        &ai_cfg,
        api_key.as_deref(),
        &messages,
        reply_to.as_ref(),
        &draft,
        &target_lang,
    ))
    .await
}

#[tauri::command]
async fn composer_submit(
    app: AppHandle,
    rt: State<'_, Arc<SharedRuntime>>,
    session_id: String,
    text: String,
    translate_to: Option<String>,
    messages: Vec<CapturedMessage>,
    reply_to: Option<CapturedMessage>,
) -> Result<(), String> {
    // A delayed translation must never be inserted into a newer conversation.
    let lifetime = require_session(&rt.active_composer.lock().unwrap(), &session_id)?.lifetime.subscribe();
    let final_text = if let Some(lang) = translate_to.filter(|l| !l.trim().is_empty()) {
        let ai_cfg = rt.ai_for_request();
        let api_key = rt.get_ai_api_key(ai_cfg.provider);
        during_session(lifetime, providers::llm::translate_reply(
            &ai_cfg,
            api_key.as_deref(),
            &text,
            &lang,
            &messages,
            reply_to.as_ref(),
        ))
        .await?
    } else {
        text
    };

    let _transition = rt.composer_transition.lock().await;
    let session = {
        let mut guard = rt.active_composer.lock().unwrap();
        require_session(&guard, &session_id)?;
        guard.take().ok_or_else(session_ended)?
    };
    session.lifetime.send_replace(());
    let target_hwnd = session.target_hwnd;
    let owner = composer_hwnd(&app);
    let replace_existing = session.payload.has_initial_draft;
    rt.hide_composer_view(&app);

    let result = tokio::task::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(65));
        composer_win::paste_text_to_hwnd(target_hwnd, owner, &final_text, replace_existing)
    })
    .await
    .map_err(|e| e.to_string()).and_then(|r| r);

    // Keep the edited text and show the failure so the user can copy or retry it.
    if result.is_err() && rt.engine.lock().unwrap().config.ai.enabled {
        *rt.active_composer.lock().unwrap() = Some(session);
        if let Some(win) = app.get_webview_window("composer") {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
    result
}

#[tauri::command]
fn composer_cancel(app: AppHandle, rt: State<'_, Arc<SharedRuntime>>, session_id: String) {
    let target_hwnd = {
        let mut guard = rt.active_composer.lock().unwrap();
        let Ok(s) = require_session(&guard, &session_id) else { return };
        let hwnd = s.target_hwnd;
        guard.take();
        hwnd
    };
    rt.hide_composer_view(&app);
    if target_hwnd != 0 {
        let runtime = Arc::clone(&rt);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(45));
            let Ok(_transition) = runtime.composer_transition.try_lock() else { return };
            if runtime.active_composer.lock().unwrap().is_none() {
                composer_win::restore_target_focus(target_hwnd);
            }
        });
    }
}

// ==================== APP BOOTSTRAP ====================

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    let runtime = Arc::new(SharedRuntime::new(context.package_info().version.to_string()));
    let initial_snapshot = runtime.engine.lock().unwrap().snapshot();
    *models::UI_LANGUAGE.write().unwrap() = initial_snapshot.config.preferences.language;

    // Tauri creates the configured webviews before setup. They can invoke get_state immediately.
    tauri::Builder::default()
        .manage(Arc::clone(&runtime))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(move |app| {
            if initial_snapshot.config.preferences.launch_at_login {
                let _ = app.autolaunch().enable();
            }
            let rt_menu = Arc::clone(&runtime);
            tray::setup_tray(app.handle(), &initial_snapshot, move |handle, action_id| {
                match action_id {
                    "tray_left_click" => toggle_tray_popup(handle, &rt_menu),
                    "open" => tray::show_main_window(handle),
                    "about" => show_about_window(handle),
                    "read_all" => {
                        rt_menu.engine.lock().unwrap().acknowledge_all();
                        hide_custom_popup(handle);
                        rt_menu.emit_snapshot(handle);
                    }
                    "snooze_30" | "pause_forever" | "snooze_off" => {
                        let until = (action_id == "snooze_30")
                            .then(|| Utc::now().timestamp_millis() + 30 * 60_000);
                        if let Err(err) = rt_menu.set_pause(action_id == "pause_forever", until) {
                            let _ = handle.notification().builder().title("O!o!").body(err).show();
                        }
                        rt_menu.emit_snapshot(handle);
                    }
                    "refresh" => {
                        let r = Arc::clone(&rt_menu);
                        let h = handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let r2 = Arc::clone(&r);
                            let h2 = h.clone();
                            let _ = tokio::task::spawn_blocking(move || r2.run_os_scan(&h2)).await;
                            r.run_pro_scan(&h).await;
                        });
                    }
                    "quit" => {
                        if let Some(wh) = rt_menu.webhook.lock().unwrap().take() {
                            wh.stop();
                        }
                        platform::cleanup_os_temp();
                        handle.exit(0);
                    }
                    _ => {}
                }
            })?;

            // Start webhook server if enabled in saved config
            if let Err(error) = runtime.configure_webhook(app.handle(), &initial_snapshot.config.webhook) {
                eprintln!("{error}");
                runtime.engine.lock().unwrap().config.webhook.enabled = false;
            }

            // Hide popup window instead of destroying it if closed externally
            if let Some(pwin) = app.get_webview_window("popup") {
                position_and_resize_popup(app.handle(), 260.0);
                let app_close = app.handle().clone();
                pwin.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        hide_custom_popup(&app_close);
                    }
                });
            }

            // Hide composer window instead of destroying it if closed externally
            if let Some(cwin) = app.get_webview_window("composer") {
                let rt_close = Arc::clone(&runtime);
                let app_close = app.handle().clone();
                cwin.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        rt_close.hide_composer_window(&app_close);
                    }
                });
            }

            // Start global hotkey listener for AI Composer overlay (default Ctrl+Alt+Shift+Enter)
            {
                let ai_init = initial_snapshot.config.ai.clone();
                let rt_hk = Arc::clone(&runtime);
                let app_hk = app.handle().clone();
                let ctrl = composer_win::HotkeyController::start(
                    ai_init.enabled,
                    ai_init.hotkey,
                    move || {
                        rt_hk.trigger_composer(&app_hk);
                    },
                );
                *runtime.hotkey_controller.lock().unwrap() = Some(ctrl);
            }

            // Settings window stays hidden on startup; opens only via right-click tray menu -> Settings
            if let Some(win) = app.get_webview_window("main") {
                let win_clone = win.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
            }

            // 1. OS Auto-detector loop (lightweight WPN + window scanner)
            {
                let rt = Arc::clone(&runtime);
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        let rt_block = Arc::clone(&rt);
                        let h_block = handle.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            rt_block.run_os_scan(&h_block);
                        })
                        .await;

                        let secs = rt
                            .engine
                            .lock()
                            .unwrap()
                            .config
                            .preferences
                            .poll_interval_seconds
                            .clamp(2, 60);
                        tokio::time::sleep(Duration::from_secs(secs as u64)).await;
                    }
                });
            }

            // 2. Pro Connectors & AI health loop (every 30s)
            {
                let rt = Arc::clone(&runtime);
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    rt.check_ai_health(&handle).await;
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    loop {
                        rt.run_pro_scan(&handle).await;
                        rt.check_ai_health(&handle).await;
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                });
            }

            // 3. Reminder checker loop (every 10s)
            {
                let rt = Arc::clone(&runtime);
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        let reminders = rt.engine.lock().unwrap().check_reminders();
                        if !reminders.is_empty() {
                            rt.emit_snapshot(&handle);
                            rt.dispatch_alerts(&handle, reminders);
                        }
                    }
                });
            }

            // 4. Tray icon subtle blink animation loop (only animates when unread/VIP + blink enabled)
            {
                let rt = Arc::clone(&runtime);
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let mut frame = false;
                    loop {
                        tokio::time::sleep(Duration::from_millis(950)).await;
                        let snap = rt.engine.lock().unwrap().snapshot();
                        if snap.config.preferences.blink_tray_icon
                            && matches!(snap.tray_status, TrayStatus::Unread | TrayStatus::Vip)
                        {
                            frame = !frame;
                            *rt.last_tray_status.lock().unwrap() = Some(snap.tray_status);
                            tray::update_tray_visuals(&handle, &snap, frame);
                        } else if frame {
                            frame = false;
                            *rt.last_tray_status.lock().unwrap() = Some(snap.tray_status);
                            tray::update_tray_visuals(&handle, &snap, false);
                        } else {
                            rt.sync_tray_if_status_changed(&handle, &snap);
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            update_preferences,
            upsert_rule,
            delete_rule,
            delete_rules,
            move_rules_role,
            quick_rule,
            mark_popup_seen,
            update_messenger_settings,
            save_messenger_secret,
            test_messenger_connection,
            update_webhook_config,
            regenerate_webhook_token,
            acknowledge_item,
            acknowledge_all,
            set_snooze,
            trigger_test_alert,
            refresh_now,
            open_messenger,
            open_main_window,
            hide_popup,
            resize_popup,
            reveal_popup,
            update_ai_config,
            save_ai_secret,
            fetch_ollama_models,
            list_ocr_languages,
            test_ai_connection,
            open_composer_now,
            get_composer_session,
            open_external_url,
            composer_analyze,
            composer_autocomplete,
            composer_submit,
            composer_cancel,
        ])
        .build(context)
        .expect("error while building O!o! application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let runtime = app_handle.state::<Arc<SharedRuntime>>();
                *runtime.local_ollama.lock().unwrap() = LocalOllama::default();
                platform::cleanup_os_temp();
            }
        });
}
