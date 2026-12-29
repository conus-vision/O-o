use std::fs;
use std::path::PathBuf;

use crate::models::{AppConfig, MessengerId};

const KEYRING_SERVICE: &str = "app.o-o.notifier";
const LEGACY_KEYRING_SERVICE: &str = "app.oioi.notifier";

pub struct ConfigStore {
    config_path: PathBuf,
    legacy_config_path: PathBuf,
}

impl ConfigStore {
    pub fn new() -> Self {
        let root = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        let base = root.join("o-o");
        let _ = fs::create_dir_all(&base);
        Self {
            config_path: base.join("o-o-config.json"),
            legacy_config_path: root.join("oioi").join("oioi-config.json"),
        }
    }

    pub fn load(&self) -> AppConfig {
        let mut cfg = if self.config_path.exists() {
            fs::read_to_string(&self.config_path)
                .ok()
                .and_then(|s| serde_json::from_str::<AppConfig>(&s).ok())
                .unwrap_or_default()
        } else if self.legacy_config_path.exists() {
            // One-time seamless migration from legacy oioi config
            let migrated = fs::read_to_string(&self.legacy_config_path)
                .ok()
                .and_then(|s| serde_json::from_str::<AppConfig>(&s).ok())
                .unwrap_or_default();
            let _ = self.save(&migrated);
            migrated
        } else {
            let fresh = AppConfig::default();
            let _ = self.save(&fresh);
            fresh
        };

        // Migrate unsupported API-only choices to Windows notifications.
        cfg.messengers.whatsapp.mode = crate::models::ProviderMode::Auto;
        cfg.messengers.viber.mode = crate::models::ProviderMode::Auto;
        self.sync_secret_flags(&mut cfg);
        cfg
    }

    pub fn save(&self, cfg: &AppConfig) -> Result<(), String> {
        let mut to_save = cfg.clone();
        self.sync_secret_flags(&mut to_save);
        let serialized = serde_json::to_string_pretty(&to_save)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        let tmp = self.config_path.with_extension("json.tmp");
        fs::write(&tmp, serialized).map_err(|e| format!("Failed to write config: {e}"))?;
        fs::rename(&tmp, &self.config_path).map_err(|e| format!("Failed to commit config: {e}"))?;
        Ok(())
    }

    pub fn set_secret(&self, messenger: MessengerId, secret: &str) -> Result<(), String> {
        self.set_named_secret(messenger.as_str(), secret)
    }

    pub fn get_secret(&self, messenger: MessengerId) -> Option<String> {
        self.get_named_secret(messenger.as_str())
    }

    pub fn set_named_secret(&self, key: &str, secret: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|e| format!("Keyring init error: {e}"))?;
        let trimmed = secret.trim();
        if trimmed.is_empty() {
            // Delete the fallback first so it cannot restore a cleared secret.
            let legacy = keyring::Entry::new(LEGACY_KEYRING_SERVICE, key)
                .map_err(|e| format!("Keyring init error: {e}"))?;
            for stored in [legacy, entry] {
                match stored.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => {}
                    Err(e) => return Err(format!("Keyring delete error: {e}")),
                }
            }
            Ok(())
        } else {
            entry
                .set_password(trimmed)
                .map_err(|e| format!("Keyring save error: {e}"))
        }
    }

    pub fn get_named_secret(&self, key: &str) -> Option<String> {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key) {
            if let Ok(secret) = entry.get_password() {
                if !secret.trim().is_empty() {
                    return Some(secret);
                }
            }
        }
        // Fallback & migrate from legacy oioi keyring entry if present
        if let Ok(legacy) = keyring::Entry::new(LEGACY_KEYRING_SERVICE, key) {
            if let Ok(secret) = legacy.get_password() {
                if !secret.trim().is_empty() {
                    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key) {
                        let _ = entry.set_password(&secret);
                    }
                    return Some(secret);
                }
            }
        }
        None
    }

    pub fn sync_secret_flags(&self, cfg: &mut AppConfig) {
        if let Some(g) = cfg.messengers.gmail.gmail.as_mut() {
            g.has_secret = self.get_secret(MessengerId::Gmail).is_some();
        }
        if let Some(t) = cfg.messengers.telegram.telegram.as_mut() {
            t.has_secret = self.get_secret(MessengerId::Telegram).is_some();
        }
        if let Some(tm) = cfg.messengers.teams.teams.as_mut() {
            tm.has_secret = self.get_secret(MessengerId::Teams).is_some();
        }
        if let Some(w) = cfg.messengers.whatsapp.whatsapp.as_mut() {
            w.has_secret = self.get_secret(MessengerId::Whatsapp).is_some();
        }
        if let Some(v) = cfg.messengers.viber.viber.as_mut() {
            v.has_secret = self.get_secret(MessengerId::Viber).is_some();
        }
        cfg.ai.has_openai_key = self.get_named_secret("ai_openai").is_some();
        cfg.ai.has_gemini_key = self.get_named_secret("ai_gemini").is_some();
        cfg.ai.has_anthropic_key = self.get_named_secret("ai_anthropic").is_some();
    }
}
