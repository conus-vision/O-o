use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessengerId {
    Whatsapp,
    Viber,
    Telegram,
    Teams,
    Gmail,
    Custom,
}

impl MessengerId {
    pub const PRIMARY: [MessengerId; 5] = [
        MessengerId::Whatsapp,
        MessengerId::Viber,
        MessengerId::Telegram,
        MessengerId::Teams,
        MessengerId::Gmail,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            MessengerId::Whatsapp => "whatsapp",
            MessengerId::Viber => "viber",
            MessengerId::Telegram => "telegram",
            MessengerId::Teams => "teams",
            MessengerId::Gmail => "gmail",
            MessengerId::Custom => "custom",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            MessengerId::Whatsapp => "WhatsApp",
            MessengerId::Viber => "Viber",
            MessengerId::Telegram => "Telegram",
            MessengerId::Teams => "MS Teams",
            MessengerId::Gmail => "Gmail",
            MessengerId::Custom => "Webhook / Мост",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderMode {
    Auto,
    Pro,
    Hybrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContactRuleRole {
    #[serde(alias = "important")]
    Vip,
    Normal,
    #[serde(alias = "ignore")]
    Mute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PopupBehavior {
    Sticky,
    AutoHide3s,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContactMatchType {
    Contains,
    Exact,
    Regex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterMode {
    AllExceptMuted,
    OnlyVip,
    AllHighlightVip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundId {
    None,
    Knock,
    Chime,
    Drop,
    Urgent,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    OsToast,
    OsBadge,
    WindowTitle,
    GmailImap,
    GmailApi,
    TelegramBotBridge,
    TeamsGraph,
    Webhook,
    Test,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::OsToast => "os-toast",
            SourceKind::OsBadge => "os-badge",
            SourceKind::WindowTitle => "window-title",
            SourceKind::GmailImap => "gmail-imap",
            SourceKind::GmailApi => "gmail-api",
            SourceKind::TelegramBotBridge => "telegram-bot-bridge",
            SourceKind::TeamsGraph => "teams-graph",
            SourceKind::Webhook => "webhook",
            SourceKind::Test => "test",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrayStatus {
    Idle,
    Unread,
    Vip,
    Snoozed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRule {
    pub id: String,
    pub name_pattern: String,
    pub messenger: String, // "any" | MessengerId
    pub role: ContactRuleRole,
    pub match_type: ContactMatchType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_sound: Option<SoundId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_repeat_minutes: Option<u32>,
    pub enabled: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawNotificationEvent {
    pub external_id: String,
    pub messenger: MessengerId,
    pub source_kind: SourceKind,
    pub sender: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default = "default_count")]
    pub count: u32,
    pub timestamp: i64,
}

fn default_count() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadItem {
    pub id: String,
    pub external_id: String,
    pub messenger: MessengerId,
    pub source_kind: SourceKind,
    pub sender: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    pub count: u32,
    pub timestamp: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_reminded_at: Option<i64>,
    pub is_vip: bool,
    #[serde(default)]
    pub is_normal: bool,
    pub is_muted: bool,
    pub should_notify: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_rule_id: Option<String>,
    pub acknowledged: bool,
    #[serde(default)]
    pub tray_seen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownContact {
    pub name: String,
    pub messenger: MessengerId,
    pub last_seen_at: i64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Uk,
    Fr,
    Ru,
    #[default]
    #[serde(other)]
    En,
}

// Worker threads (OCR, hotkeys and network clients) report diagnostics without a config handle.
pub static UI_LANGUAGE: std::sync::RwLock<Language> = std::sync::RwLock::new(Language::En);

pub fn ui_language() -> Language {
    *UI_LANGUAGE.read().unwrap()
}

impl Language {
    pub fn text(self, en: &'static str, uk: &'static str, fr: &'static str, ru: &'static str) -> &'static str {
        match self {
            Self::En => en,
            Self::Uk => uk,
            Self::Fr => fr,
            Self::Ru => ru,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPreferences {
    pub filter_mode: FilterMode,
    pub sound_enabled: bool,
    pub sound_id: SoundId,
    pub vip_sound_id: SoundId,
    pub volume: f32,
    pub show_desktop_popup: bool,
    #[serde(default = "default_true")]
    pub show_popup_for_normal: bool,
    pub blink_tray_icon: bool,
    pub repeat_enabled: bool,
    pub repeat_interval_minutes: u32,
    pub repeat_only_vip: bool,
    pub quiet_hours_enabled: bool,
    pub quiet_hours_start: String,
    pub quiet_hours_end: String,
    pub quiet_hours_allow_vip: bool,
    pub hide_message_preview: bool,
    pub snooze_until: Option<i64>,
    #[serde(default)]
    pub notifications_paused: bool,
    pub launch_at_login: bool,
    #[serde(default)]
    pub language: Language,
    pub theme: String,
    pub poll_interval_seconds: u32,
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            filter_mode: FilterMode::AllExceptMuted,
            sound_enabled: true,
            sound_id: SoundId::Knock,
            vip_sound_id: SoundId::Urgent,
            volume: 0.75,
            show_desktop_popup: true,
            show_popup_for_normal: true,
            blink_tray_icon: true,
            repeat_enabled: true,
            repeat_interval_minutes: 5,
            repeat_only_vip: false,
            quiet_hours_enabled: false,
            quiet_hours_start: "22:00".to_string(),
            quiet_hours_end: "08:00".to_string(),
            quiet_hours_allow_vip: true,
            hide_message_preview: false,
            snooze_until: None,
            notifications_paused: false,
            launch_at_login: false,
            language: Language::En,
            theme: "dark".to_string(),
            poll_interval_seconds: 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailProConfig {
    pub protocol: String, // "imap" | "oauth_token"
    pub email: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub folder: String,
    pub has_secret: bool,
}

impl Default for GmailProConfig {
    fn default() -> Self {
        Self {
            protocol: "imap".to_string(),
            email: String::new(),
            imap_host: "imap.gmail.com".to_string(),
            imap_port: 993,
            folder: "INBOX".to_string(),
            has_secret: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelegramProConfig {
    pub mode: String, // "bot_token" | "api_bridge"
    pub chat_filter: String,
    pub has_secret: bool,
}

impl Default for TelegramProConfig {
    fn default() -> Self {
        Self {
            mode: "bot_token".to_string(),
            chat_filter: String::new(),
            has_secret: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamsProConfig {
    pub tenant_id: String,
    pub has_secret: bool,
}

impl Default for TeamsProConfig {
    fn default() -> Self {
        Self {
            tenant_id: "common".to_string(),
            has_secret: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppProConfig {
    pub bridge_url: String,
    pub has_secret: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViberProConfig {
    pub note: String,
    pub has_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookConfig {
    pub enabled: bool,
    pub port: u16,
    pub token: String,
}

pub fn generate_token() -> String {
    let mut rng = rand::thread_rng();
    let bytes: [u8; 16] = rng.gen();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 39101,
            token: generate_token(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessengerSettings {
    pub enabled: bool,
    pub mode: ProviderMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_sound: Option<SoundId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gmail: Option<GmailProConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub telegram: Option<TelegramProConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teams: Option<TeamsProConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp: Option<WhatsAppProConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viber: Option<ViberProConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessengersMap {
    pub whatsapp: MessengerSettings,
    pub viber: MessengerSettings,
    pub telegram: MessengerSettings,
    pub teams: MessengerSettings,
    pub gmail: MessengerSettings,
}

impl MessengersMap {
    pub fn get(&self, id: MessengerId) -> Option<&MessengerSettings> {
        match id {
            MessengerId::Whatsapp => Some(&self.whatsapp),
            MessengerId::Viber => Some(&self.viber),
            MessengerId::Telegram => Some(&self.telegram),
            MessengerId::Teams => Some(&self.teams),
            MessengerId::Gmail => Some(&self.gmail),
            MessengerId::Custom => None,
        }
    }

    pub fn get_mut(&mut self, id: MessengerId) -> Option<&mut MessengerSettings> {
        match id {
            MessengerId::Whatsapp => Some(&mut self.whatsapp),
            MessengerId::Viber => Some(&mut self.viber),
            MessengerId::Telegram => Some(&mut self.telegram),
            MessengerId::Teams => Some(&mut self.teams),
            MessengerId::Gmail => Some(&mut self.gmail),
            MessengerId::Custom => None,
        }
    }
}

impl Default for MessengersMap {
    fn default() -> Self {
        Self {
            whatsapp: MessengerSettings {
                enabled: true,
                mode: ProviderMode::Auto,
                custom_sound: None,
                gmail: None,
                telegram: None,
                teams: None,
                whatsapp: Some(WhatsAppProConfig::default()),
                viber: None,
            },
            viber: MessengerSettings {
                enabled: true,
                mode: ProviderMode::Auto,
                custom_sound: None,
                gmail: None,
                telegram: None,
                teams: None,
                whatsapp: None,
                viber: Some(ViberProConfig::default()),
            },
            telegram: MessengerSettings {
                enabled: true,
                mode: ProviderMode::Auto,
                custom_sound: None,
                gmail: None,
                telegram: Some(TelegramProConfig::default()),
                teams: None,
                whatsapp: None,
                viber: None,
            },
            teams: MessengerSettings {
                enabled: true,
                mode: ProviderMode::Auto,
                custom_sound: None,
                gmail: None,
                telegram: None,
                teams: Some(TeamsProConfig::default()),
                whatsapp: None,
                viber: None,
            },
            gmail: MessengerSettings {
                enabled: true,
                mode: ProviderMode::Auto,
                custom_sound: None,
                gmail: Some(GmailProConfig::default()),
                telegram: None,
                teams: None,
                whatsapp: None,
                viber: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProviderKind {
    Ollama,
    OpenaiCompatible,
    Gemini,
    Anthropic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrMode {
    WindowsOcr,
    VisionLlm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnterBehavior {
    Newline,
    Submit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_ai_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_native_lang")]
    pub native_language: String,
    #[serde(default = "default_enter_behavior")]
    pub enter_behavior: EnterBehavior,
    #[serde(default = "default_ocr_mode")]
    pub ocr_mode: OcrMode,
    #[serde(default)]
    pub always_use_ocr: bool,
    #[serde(default = "default_true")]
    pub autocomplete_enabled: bool,
    #[serde(default = "default_autocomplete_delay")]
    pub autocomplete_delay_ms: u32,
    #[serde(default = "default_llm_provider")]
    pub provider: LlmProviderKind,
    #[serde(default = "default_ollama_url")]
    pub ollama_url: String,
    #[serde(default = "default_ollama_model")]
    pub ollama_model: String,
    #[serde(default = "default_openai_url")]
    pub openai_base_url: String,
    #[serde(default = "default_openai_model")]
    pub openai_model: String,
    #[serde(default)]
    pub has_openai_key: bool,
    #[serde(default = "default_gemini_model")]
    pub gemini_model: String,
    #[serde(default)]
    pub has_gemini_key: bool,
    #[serde(default = "default_anthropic_model")]
    pub anthropic_model: String,
    #[serde(default)]
    pub has_anthropic_key: bool,
    #[serde(default)]
    pub user_tasks: String,
    #[serde(default)]
    pub user_style: String,
    #[serde(default)]
    pub user_interests: String,
}

fn default_ai_hotkey() -> String {
    "Ctrl+Alt+Shift+Enter".to_string()
}
fn default_native_lang() -> String {
    "en".to_string()
}
fn default_enter_behavior() -> EnterBehavior {
    EnterBehavior::Newline
}
fn default_ocr_mode() -> OcrMode {
    OcrMode::WindowsOcr
}
fn default_autocomplete_delay() -> u32 {
    420
}
fn default_llm_provider() -> LlmProviderKind {
    LlmProviderKind::Ollama
}
fn default_ollama_url() -> String {
    "http://127.0.0.1:11434".to_string()
}
fn default_ollama_model() -> String {
    "qwen3.5:4b".to_string()
}
fn default_openai_url() -> String {
    "https://api.openai.com/v1".to_string()
}
fn default_openai_model() -> String {
    "gpt-4o-mini".to_string()
}
fn default_gemini_model() -> String {
    "gemini-2.5-flash".to_string()
}
fn default_anthropic_model() -> String {
    "claude-sonnet-4-20250514".to_string()
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: default_ai_hotkey(),
            native_language: default_native_lang(),
            enter_behavior: default_enter_behavior(),
            ocr_mode: default_ocr_mode(),
            always_use_ocr: false,
            autocomplete_enabled: true,
            autocomplete_delay_ms: default_autocomplete_delay(),
            provider: default_llm_provider(),
            ollama_url: default_ollama_url(),
            ollama_model: default_ollama_model(),
            openai_base_url: default_openai_url(),
            openai_model: default_openai_model(),
            has_openai_key: false,
            gemini_model: default_gemini_model(),
            has_gemini_key: false,
            anthropic_model: default_anthropic_model(),
            has_anthropic_key: false,
            user_tasks: String::new(),
            user_style: String::new(),
            user_interests: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedMessage {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    pub original: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_lang: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposerSessionPayload {
    pub session_id: String,
    pub app_title: String,
    pub capture_method: String,
    pub raw_context: String,
    pub draft_text: String,
    pub has_initial_draft: bool,
    pub has_screenshot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ocr_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextAnalysisResult {
    pub detected_language: String,
    pub detected_language_name: String,
    pub needs_translation: bool,
    pub messages: Vec<CapturedMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteResult {
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub version: u32,
    pub preferences: NotificationPreferences,
    pub rules: Vec<ContactRule>,
    pub messengers: MessengersMap,
    pub webhook: WebhookConfig,
    #[serde(default)]
    pub ai: AiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 1,
            preferences: NotificationPreferences::default(),
            rules: Vec::new(),
            messengers: MessengersMap::default(),
            webhook: WebhookConfig::default(),
            ai: AiConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealth {
    pub messenger: MessengerId,
    pub mode: ProviderMode,
    pub status: String, // "active" | "idle" | "warning" | "error" | "disabled"
    pub app_running: bool,
    pub os_channel_detected: bool,
    pub message: String,
    pub last_checked_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadSummary {
    pub total_unread: u32,
    pub vip_unread: u32,
    pub unseen_unread: u32,
    pub unseen_vip: u32,
    pub by_messenger: HashMap<String, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub enabled: bool,
    pub state: String, // "ready" | "warning" | "error" | "disabled"
    pub provider_label: String,
    pub model: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateSnapshot {
    pub items: Vec<UnreadItem>,
    pub known_contacts: Vec<KnownContact>,
    pub config: AppConfig,
    pub provider_health: HashMap<String, ProviderHealth>,
    pub ai_status: AiStatus,
    pub platform: String,
    pub tray_status: TrayStatus,
    pub summary: UnreadSummary,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertDispatch {
    pub item: UnreadItem,
    pub sound_id: SoundId,
    pub is_reminder: bool,
    pub volume: f32,
    pub hide_preview: bool,
    pub popup_behavior: PopupBehavior,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PopupPayload {
    pub mode: String, // "alert" | "panel"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alert: Option<AlertDispatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProTestResult {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unread_count: Option<u32>,
}

#[cfg(test)]
mod locale_tests {
    use super::*;

    #[test]
    fn preferences_default_to_english_and_preserve_saved_locales() {
        let default = NotificationPreferences::default();
        assert_eq!(default.language, Language::En);
        let mut json = serde_json::to_value(default).unwrap();
        for (code, expected) in [("fr", Language::Fr), ("uk", Language::Uk), ("en", Language::En), ("ru", Language::Ru), ("other", Language::En)] {
            json["language"] = code.into();
            let prefs: NotificationPreferences = serde_json::from_value(json.clone()).unwrap();
            assert_eq!(prefs.language, expected);
        }
        json.as_object_mut().unwrap().remove("language");
        assert_eq!(serde_json::from_value::<NotificationPreferences>(json).unwrap().language, Language::En);
    }
}
