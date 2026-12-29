use chrono::Utc;
use std::collections::{HashMap, HashSet};

use crate::models::{
    AiStatus, AlertDispatch, AppConfig, AppStateSnapshot, ContactRule, ContactRuleRole,
    KnownContact, LlmProviderKind, MessengerId, PopupBehavior, ProviderHealth,
    RawNotificationEvent, SourceKind, UnreadItem,
};
use crate::rules::{
    compute_summary, compute_tray_status, evaluate_event, is_snoozed, is_within_quiet_hours_now,
    should_trigger_reminder,
};

#[derive(Debug, Clone)]
struct AckMarker {
    timestamp: i64,
    count: u32,
}

pub struct NotificationEngine {
    pub config: AppConfig,
    items: HashMap<String, UnreadItem>,
    known_contacts: HashMap<String, KnownContact>,
    acknowledged: HashMap<String, AckMarker>,
    provider_health: HashMap<String, ProviderHealth>,
    ai_status: AiStatus,
    app_version: String,
}

impl NotificationEngine {
    pub fn default_ai_status(config: &AppConfig) -> AiStatus {
        let lang = config.preferences.language;
        let ai = &config.ai;
        let (provider_label, model, has_key) = match ai.provider {
            LlmProviderKind::Ollama => ("Ollama", ai.ollama_model.clone(), true),
            LlmProviderKind::OpenaiCompatible => ("OpenAI", ai.openai_model.clone(), ai.has_openai_key),
            LlmProviderKind::Gemini => ("Gemini", ai.gemini_model.clone(), ai.has_gemini_key),
            LlmProviderKind::Anthropic => ("Claude", ai.anthropic_model.clone(), ai.has_anthropic_key),
        };
        if !ai.enabled {
            return AiStatus {
                enabled: false,
                state: "disabled".to_string(),
                provider_label: provider_label.to_string(),
                model,
                detail: lang.text("AI disabled", "ШІ вимкнено", "IA désactivée", "AI отключён").to_string(),
            };
        }
        if !has_key {
            return AiStatus {
                enabled: true,
                state: "warning".to_string(),
                provider_label: provider_label.to_string(),
                model,
                detail: lang.text("Missing API key", "Не вказано ключ API", "Clé API manquante", "Не задан API-ключ").to_string(),
            };
        }
        if model.trim().is_empty() {
            return AiStatus {
                enabled: true,
                state: "warning".to_string(),
                provider_label: provider_label.to_string(),
                model,
                detail: lang.text("Model not selected", "Модель не вибрано", "Aucun modèle sélectionné", "Не выбрана модель").to_string(),
            };
        }
        AiStatus {
            enabled: true,
            state: "ready".to_string(),
            provider_label: provider_label.to_string(),
            model: model.clone(),
            detail: format!("{provider_label} · {model}"),
        }
    }

    pub fn new(config: AppConfig, app_version: String) -> Self {
        let now = Utc::now().timestamp_millis();
        let lang = config.preferences.language;
        let waiting_msg = lang.text(
            "Waiting for first check...",
            "Очікуємо на першу перевірку…",
            "En attente de la première vérification…",
            "Ожидание первой проверки...",
        );
        let mut provider_health = HashMap::new();
        for id in MessengerId::PRIMARY {
            let mode = config
                .messengers
                .get(id)
                .map(|m| m.mode)
                .unwrap_or(crate::models::ProviderMode::Auto);
            provider_health.insert(
                id.as_str().to_string(),
                ProviderHealth {
                    messenger: id,
                    mode,
                    status: "idle".to_string(),
                    app_running: false,
                    os_channel_detected: false,
                    message: waiting_msg.to_string(),
                    last_checked_at: now,
                    last_error: None,
                },
            );
        }

        let ai_status = Self::default_ai_status(&config);
        Self {
            config,
            items: HashMap::new(),
            known_contacts: HashMap::new(),
            acknowledged: HashMap::new(),
            provider_health,
            ai_status,
            app_version,
        }
    }

    fn build_id(source_kind: SourceKind, messenger: MessengerId, external_id: &str) -> String {
        format!("{}:{}:{}", source_kind.as_str(), messenger.as_str(), external_id)
    }

    fn is_messenger_enabled(&self, messenger: MessengerId) -> bool {
        match self.config.messengers.get(messenger) {
            Some(m) => m.enabled,
            None => true,
        }
    }

    fn record_known_contact(&mut self, sender: &str, messenger: MessengerId, ts: i64) {
        let clean = sender.trim();
        if clean.chars().count() < 2 {
            return;
        }
        let lower = clean.to_lowercase();
        // Skip aggregate placeholder titles
        if matches!(
            lower.as_str(),
            "whatsapp" | "viber" | "telegram" | "ms teams" | "teams" | "gmail"
        ) || lower.starts_with("ms teams (")
            || lower.starts_with("whatsapp (")
            || lower.starts_with("viber (")
            || lower.starts_with("telegram (")
            || lower.starts_with("gmail (")
        {
            return;
        }

        let key = format!("{}:{lower}", messenger.as_str());
        self.known_contacts.insert(
            key,
            KnownContact {
                name: clean.to_string(),
                messenger,
                last_seen_at: ts,
            },
        );

        if self.known_contacts.len() > 120 {
            let mut entries: Vec<(String, i64)> = self
                .known_contacts
                .iter()
                .map(|(k, v)| (k.clone(), v.last_seen_at))
                .collect();
            entries.sort_by_key(|(_, ts)| *ts);
            let remove_count = entries.len().saturating_sub(100);
            for (k, _) in entries.into_iter().take(remove_count) {
                self.known_contacts.remove(&k);
            }
        }
    }

    pub fn update_config(&mut self, next: AppConfig) {
        if self.config.ai != next.ai || self.config.preferences.language != next.preferences.language {
            self.ai_status = Self::default_ai_status(&next);
        }
        self.config = next;
        self.reevaluate_all();
    }

    // Re-evaluation can remove unread items. Only run it after persistence
    // succeeds, while the caller still holds the engine lock.
    pub fn edit_config(
        &mut self,
        edit: impl FnOnce(&mut AppConfig),
        save: impl FnOnce(&AppConfig) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.config.clone();
        edit(&mut next);
        save(&next)?;
        self.update_config(next);
        Ok(())
    }

    pub fn update_ai_status(&mut self, status: AiStatus) {
        self.ai_status = status;
    }
}

impl AppConfig {
    pub fn upsert_rule(&mut self, rule: ContactRule) {
        if let Some(existing) = self.rules.iter_mut().find(|r| r.id == rule.id) {
            *existing = rule;
        } else {
            self.rules.insert(0, rule);
        }
    }

    pub fn delete_rule(&mut self, rule_id: &str) {
        self.rules.retain(|r| r.id != rule_id);
    }

    pub fn delete_rules(&mut self, rule_ids: &[String]) {
        if rule_ids.is_empty() {
            return;
        }
        let id_set: HashSet<&str> = rule_ids.iter().map(String::as_str).collect();
        self.rules.retain(|r| !id_set.contains(r.id.as_str()));
    }

    pub fn move_rules_role(&mut self, rule_ids: &[String], role: ContactRuleRole) {
        if rule_ids.is_empty() {
            return;
        }
        let id_set: HashSet<&str> = rule_ids.iter().map(String::as_str).collect();
        for rule in &mut self.rules {
            if id_set.contains(rule.id.as_str()) {
                rule.role = role;
                if role != ContactRuleRole::Vip {
                    rule.custom_sound = None;
                    rule.custom_repeat_minutes = None;
                }
            }
        }
    }
}

impl NotificationEngine {
    pub fn mark_all_tray_seen(&mut self) -> bool {
        let mut changed = false;
        for item in self.items.values_mut() {
            if !item.acknowledged && item.should_notify && !item.tray_seen {
                item.tray_seen = true;
                changed = true;
            }
        }
        changed
    }

    pub fn update_health(&mut self, messenger: MessengerId, health: ProviderHealth) {
        self.provider_health
            .insert(messenger.as_str().to_string(), health);
    }

    fn reevaluate_all(&mut self) {
        let now_ms = Utc::now().timestamp_millis();
        let quiet_now = is_within_quiet_hours_now(&self.config.preferences);

        let enabled_map: HashMap<MessengerId, bool> = MessengerId::PRIMARY
            .iter()
            .map(|&id| (id, self.is_messenger_enabled(id)))
            .collect();

        self.items.retain(|_, item| {
            *enabled_map.get(&item.messenger).unwrap_or(&true)
        });

        for item in self.items.values_mut() {
            let ev = evaluate_event(
                item.messenger,
                &item.sender,
                item.sender_id.as_deref(),
                &self.config,
                now_ms,
                quiet_now,
            );
            item.is_vip = ev.is_vip;
            item.is_normal = ev.is_normal;
            item.is_muted = ev.is_muted;
            item.should_notify = ev.should_notify;
            item.matched_rule_id = ev.matched_rule_id;
        }
    }

    /// Synchronizes a polling snapshot for a given source_kind (and optional messenger_scope).
    /// Returns alerts that should fire right now, and whether state changed.
    pub fn sync_snapshot(
        &mut self,
        source_kind: SourceKind,
        events: Vec<RawNotificationEvent>,
        messenger_scope: Option<MessengerId>,
        silent_initial: bool,
    ) -> (bool, Vec<AlertDispatch>) {
        let now_ms = Utc::now().timestamp_millis();
        let quiet_now = is_within_quiet_hours_now(&self.config.preferences);
        let mut seen = HashSet::new();
        let mut alerts = Vec::new();
        let mut changed = false;

        let is_counter_source =
            matches!(source_kind, SourceKind::WindowTitle | SourceKind::OsBadge);

        for raw in events {
            if !self.is_messenger_enabled(raw.messenger) {
                continue;
            }
            let id = Self::build_id(source_kind, raw.messenger, &raw.external_id);
            seen.insert(id.clone());

            let qty = raw.count.max(1);
            let event_ts = if raw.timestamp > 0 {
                raw.timestamp
            } else {
                now_ms
            };
            self.record_known_contact(&raw.sender, raw.messenger, event_ts);

            if let Some(ack) = self.acknowledged.get_mut(&id) {
                if is_counter_source {
                    // If user read some messages (count dropped), lower the ack baseline
                    // so a subsequent new message will trigger an alert again.
                    if qty < ack.count {
                        ack.count = qty;
                    }
                    if qty <= ack.count {
                        continue;
                    }
                } else if (raw.timestamp <= 0 || raw.timestamp <= ack.timestamp)
                    && qty <= ack.count
                {
                    continue;
                }
            }

            let ev = evaluate_event(
                raw.messenger,
                &raw.sender,
                raw.sender_id.as_deref(),
                &self.config,
                now_ms,
                quiet_now,
            );

            match self.items.get(&id).cloned() {
                None => {
                    let item = UnreadItem {
                        id: id.clone(),
                        external_id: raw.external_id,
                        messenger: raw.messenger,
                        source_kind,
                        sender: raw.sender,
                        sender_id: raw.sender_id,
                        preview: raw.preview,
                        count: qty,
                        timestamp: event_ts,
                        last_reminded_at: None,
                        is_vip: ev.is_vip,
                        is_normal: ev.is_normal,
                        is_muted: ev.is_muted,
                        should_notify: ev.should_notify,
                        matched_rule_id: ev.matched_rule_id,
                        acknowledged: false,
                        tray_seen: false,
                    };
                    if !silent_initial && ev.should_alert_now {
                        alerts.push(AlertDispatch {
                            item: item.clone(),
                            sound_id: ev.sound_id,
                            is_reminder: false,
                            volume: self.config.preferences.volume,
                            hide_preview: self.config.preferences.hide_message_preview,
                            popup_behavior: ev.popup_behavior,
                        });
                    }
                    self.items.insert(id, item);
                    changed = true;
                }
                Some(existing) => {
                    let grew = if is_counter_source {
                        qty > existing.count
                    } else {
                        (raw.timestamp > 0 && raw.timestamp > existing.timestamp)
                            || qty > existing.count
                    };
                    let next_ts = if is_counter_source {
                        if grew { now_ms } else { existing.timestamp }
                    } else if raw.timestamp > 0 {
                        existing.timestamp.max(raw.timestamp)
                    } else {
                        existing.timestamp
                    };
                    if grew
                        || existing.count != qty
                        || existing.preview != raw.preview
                        || existing.sender != raw.sender
                        || existing.is_vip != ev.is_vip
                        || existing.is_normal != ev.is_normal
                        || existing.should_notify != ev.should_notify
                    {
                        let updated = UnreadItem {
                            sender: raw.sender,
                            sender_id: raw.sender_id,
                            preview: raw.preview,
                            count: qty,
                            timestamp: next_ts,
                            is_vip: ev.is_vip,
                            is_normal: ev.is_normal,
                            is_muted: ev.is_muted,
                            should_notify: ev.should_notify,
                            matched_rule_id: ev.matched_rule_id,
                            acknowledged: if grew { false } else { existing.acknowledged },
                            tray_seen: if grew { false } else { existing.tray_seen },
                            ..existing
                        };
                        if grew && ev.should_alert_now {
                            alerts.push(AlertDispatch {
                                item: updated.clone(),
                                sound_id: ev.sound_id,
                                is_reminder: false,
                                volume: self.config.preferences.volume,
                                hide_preview: self.config.preferences.hide_message_preview,
                                popup_behavior: ev.popup_behavior,
                            });
                        }
                        self.items.insert(id, updated);
                        changed = true;
                    }
                }
            }
        }

        let to_remove: Vec<String> = self
            .items
            .iter()
            .filter(|(id, item)| {
                item.source_kind == source_kind
                    && messenger_scope.map(|m| item.messenger == m).unwrap_or(true)
                    && !seen.contains(*id)
            })
            .map(|(id, _)| id.clone())
            .collect();

        for id in to_remove {
            self.items.remove(&id);
            self.acknowledged.remove(&id);
            changed = true;
        }

        (changed, alerts)
    }

    pub fn push_event(&mut self, raw: RawNotificationEvent) -> Option<AlertDispatch> {
        self.push_event_with_override(raw, false, false)
    }

    pub fn push_test_event(&mut self, raw: RawNotificationEvent, force_vip: bool) -> Option<AlertDispatch> {
        self.push_event_with_override(raw, force_vip, true)
    }

    fn push_event_with_override(
        &mut self,
        raw: RawNotificationEvent,
        force_vip: bool,
        force_alert: bool,
    ) -> Option<AlertDispatch> {
        if !force_alert && !self.is_messenger_enabled(raw.messenger) {
            return None;
        }
        let now_ms = Utc::now().timestamp_millis();
        let quiet_now = is_within_quiet_hours_now(&self.config.preferences);
        let id = Self::build_id(raw.source_kind, raw.messenger, &raw.external_id);
        let qty = raw.count.max(1);
        if raw.source_kind != SourceKind::Test {
            self.record_known_contact(&raw.sender, raw.messenger, raw.timestamp);
        }

        let ev = evaluate_event(
            raw.messenger,
            &raw.sender,
            raw.sender_id.as_deref(),
            &self.config,
            now_ms,
            quiet_now,
        );

        let is_vip = force_vip || ev.is_vip;
        let is_normal = if force_vip { false } else { ev.is_normal };
        let is_muted = if force_alert { false } else { ev.is_muted };
        let should_notify = if force_alert { true } else { ev.should_notify };
        let popup_behavior = if force_alert {
            if !self.config.preferences.show_desktop_popup {
                PopupBehavior::Hidden
            } else if is_normal {
                if self.config.preferences.show_popup_for_normal {
                    PopupBehavior::AutoHide3s
                } else {
                    PopupBehavior::Hidden
                }
            } else {
                PopupBehavior::Sticky
            }
        } else {
            ev.popup_behavior
        };
        let sound_id = if !self.config.preferences.sound_enabled
            || is_snoozed(&self.config.preferences, now_ms)
        {
            crate::models::SoundId::None
        } else if force_vip {
            self.config.preferences.vip_sound_id
        } else {
            ev.sound_id
        };

        let item = UnreadItem {
            id: id.clone(),
            external_id: raw.external_id,
            messenger: raw.messenger,
            source_kind: raw.source_kind,
            sender: raw.sender,
            sender_id: raw.sender_id,
            preview: raw.preview,
            count: qty,
            timestamp: raw.timestamp,
            last_reminded_at: None,
            is_vip,
            is_normal,
            is_muted,
            should_notify,
            matched_rule_id: ev.matched_rule_id,
            acknowledged: false,
            tray_seen: false,
        };

        self.acknowledged.remove(&id);
        self.items.insert(id, item.clone());

        if force_alert || ev.should_alert_now {
            Some(AlertDispatch {
                item,
                sound_id,
                is_reminder: false,
                volume: self.config.preferences.volume,
                hide_preview: self.config.preferences.hide_message_preview,
                popup_behavior,
            })
        } else {
            None
        }
    }

    pub fn acknowledge_item(&mut self, item_id: &str) -> bool {
        if let Some(item) = self.items.remove(item_id) {
            self.acknowledged.insert(
                item_id.to_string(),
                AckMarker {
                    timestamp: item.timestamp,
                    count: item.count,
                },
            );
            true
        } else {
            false
        }
    }

    pub fn acknowledge_external(&mut self, external_id: &str) -> bool {
        let matching: Vec<String> = self
            .items
            .iter()
            .filter(|(_, item)| item.external_id == external_id)
            .map(|(k, _)| k.clone())
            .collect();
        let mut any = false;
        for id in matching {
            if self.acknowledge_item(&id) {
                any = true;
            }
        }
        any
    }

    pub fn acknowledge_all(&mut self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        for (id, item) in self.items.drain() {
            self.acknowledged.insert(
                id,
                AckMarker {
                    timestamp: item.timestamp,
                    count: item.count,
                },
            );
        }
        true
    }

    pub fn check_reminders(&mut self) -> Vec<AlertDispatch> {
        let now_ms = Utc::now().timestamp_millis();
        let quiet_now = is_within_quiet_hours_now(&self.config.preferences);
        let mut dispatches = Vec::new();

        for item in self.items.values_mut() {
            if !should_trigger_reminder(item, &self.config, now_ms, quiet_now) {
                continue;
            }
            let ev = evaluate_event(
                item.messenger,
                &item.sender,
                item.sender_id.as_deref(),
                &self.config,
                now_ms,
                quiet_now,
            );
            item.last_reminded_at = Some(now_ms);
            item.tray_seen = false;
            dispatches.push(AlertDispatch {
                item: item.clone(),
                sound_id: ev.sound_id,
                is_reminder: true,
                volume: self.config.preferences.volume,
                hide_preview: self.config.preferences.hide_message_preview,
                popup_behavior: ev.popup_behavior,
            });
        }
        dispatches
    }

    pub fn snapshot(&self) -> AppStateSnapshot {
        let mut active: Vec<UnreadItem> = self
            .items
            .values()
            .filter(|i| !i.acknowledged)
            .cloned()
            .collect();

        active.sort_by(|a, b| {
            b.is_vip
                .cmp(&a.is_vip)
                .then_with(|| b.timestamp.cmp(&a.timestamp))
        });

        let now_ms = Utc::now().timestamp_millis();
        let summary = compute_summary(&active);
        let tray_status = compute_tray_status(&summary, &self.config.preferences, now_ms);

        let mut known_contacts: Vec<KnownContact> = self.known_contacts.values().cloned().collect();
        known_contacts.sort_by(|a, b| b.last_seen_at.cmp(&a.last_seen_at));
        known_contacts.truncate(40);

        AppStateSnapshot {
            items: active,
            known_contacts,
            config: self.config.clone(),
            provider_health: self.provider_health.clone(),
            ai_status: self.ai_status.clone(),
            platform: std::env::consts::OS.to_string(),
            tray_status,
            summary,
            app_version: self.app_version.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ContactMatchType, ContactRuleRole, FilterMode, SoundId, TrayStatus,
    };

    fn make_raw(
        ext_id: &str,
        messenger: MessengerId,
        source: SourceKind,
        sender: &str,
        count: u32,
        ts: i64,
    ) -> RawNotificationEvent {
        RawNotificationEvent {
            external_id: ext_id.to_string(),
            messenger,
            source_kind: source,
            sender: sender.to_string(),
            sender_id: None,
            preview: Some("Hello!".to_string()),
            count,
            timestamp: ts,
        }
    }

    #[test]
    fn sync_snapshot_silent_initial_records_items_without_firing_alerts() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "0.1.0".to_string());
        let now = Utc::now().timestamp_millis();

        let (changed, alerts) = engine.sync_snapshot(
            SourceKind::OsToast,
            vec![make_raw("1", MessengerId::Telegram, SourceKind::OsToast, "Анна", 1, now)],
            None,
            true,
        );

        assert!(changed);
        assert!(alerts.is_empty());
        let snap = engine.snapshot();
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.summary.total_unread, 1);
        assert_eq!(snap.tray_status, TrayStatus::Unread);
        assert_eq!(snap.known_contacts.len(), 1);
        assert_eq!(snap.known_contacts[0].name, "Анна");
    }

    #[test]
    fn sync_snapshot_fires_on_new_item_growth_and_clears_when_gone() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "0.1.0".to_string());
        let base = Utc::now().timestamp_millis();

        // 1. New event alerts immediately
        let (changed1, alerts1) = engine.sync_snapshot(
            SourceKind::OsBadge,
            vec![make_raw("b1", MessengerId::Whatsapp, SourceKind::OsBadge, "WhatsApp (1)", 1, base)],
            None,
            false,
        );
        assert!(changed1);
        assert_eq!(alerts1.len(), 1);

        // 2. Identical snapshot produces no change / no duplicate alert
        let (changed2, alerts2) = engine.sync_snapshot(
            SourceKind::OsBadge,
            vec![make_raw("b1", MessengerId::Whatsapp, SourceKind::OsBadge, "WhatsApp (1)", 1, base)],
            None,
            false,
        );
        assert!(!changed2);
        assert!(alerts2.is_empty());

        // 3. Count grows -> updates item & alerts again
        let (changed3, alerts3) = engine.sync_snapshot(
            SourceKind::OsBadge,
            vec![make_raw("b1", MessengerId::Whatsapp, SourceKind::OsBadge, "WhatsApp (3)", 3, base + 1000)],
            None,
            false,
        );
        assert!(changed3);
        assert_eq!(alerts3.len(), 1);
        assert_eq!(engine.snapshot().summary.total_unread, 3);

        // 4. Empty snapshot clears item
        let (changed4, alerts4) =
            engine.sync_snapshot(SourceKind::OsBadge, vec![], None, false);
        assert!(changed4);
        assert!(alerts4.is_empty());
        assert_eq!(engine.snapshot().summary.total_unread, 0);
        assert_eq!(engine.snapshot().tray_status, TrayStatus::Idle);
    }

    #[test]
    fn acknowledge_suppresses_same_event_and_reappears_on_newer_activity() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "0.1.0".to_string());
        let base = Utc::now().timestamp_millis();

        engine.sync_snapshot(
            SourceKind::GmailImap,
            vec![make_raw("uid-42", MessengerId::Gmail, SourceKind::GmailImap, "Boss", 1, base)],
            Some(MessengerId::Gmail),
            false,
        );
        let item_id = engine.snapshot().items[0].id.clone();

        assert!(engine.acknowledge_item(&item_id));
        assert_eq!(engine.snapshot().items.len(), 0);

        // Polling same timestamp & count stays acknowledged
        let (_, alerts_same) = engine.sync_snapshot(
            SourceKind::GmailImap,
            vec![make_raw("uid-42", MessengerId::Gmail, SourceKind::GmailImap, "Boss", 1, base)],
            Some(MessengerId::Gmail),
            false,
        );
        assert!(alerts_same.is_empty());
        assert_eq!(engine.snapshot().items.len(), 0);

        // Newer timestamp re-triggers notification
        let (_, alerts_new) = engine.sync_snapshot(
            SourceKind::GmailImap,
            vec![make_raw("uid-42", MessengerId::Gmail, SourceKind::GmailImap, "Boss", 1, base + 5000)],
            Some(MessengerId::Gmail),
            false,
        );
        assert_eq!(alerts_new.len(), 1);
        assert_eq!(engine.snapshot().items.len(), 1);

        // Acknowledge by external_id (used by webhook /api/read)
        assert!(engine.acknowledge_external("uid-42"));
        assert_eq!(engine.snapshot().items.len(), 0);
    }

    #[test]
    fn rejected_config_does_not_drop_unread_items_or_change_pause() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "test".into());
        engine.push_event(make_raw(
            "unread", MessengerId::Telegram, SourceKind::Webhook, "Sam", 1,
            Utc::now().timestamp_millis(),
        ));
        assert_eq!(engine.snapshot().summary.total_unread, 1);
        let result = engine.edit_config(
            |next| {
                next.messengers.telegram.enabled = false;
                next.preferences.notifications_paused = true;
            },
            |next| {
                assert!(!next.messengers.telegram.enabled);
                Err("disk full".into())
            },
        );
        assert!(result.is_err());
        assert!(engine.config.messengers.telegram.enabled);
        assert!(!engine.config.preferences.notifications_paused);
        assert_eq!(engine.snapshot().summary.total_unread, 1);
    }

    fn edit(engine: &mut NotificationEngine, update: impl FnOnce(&mut AppConfig)) {
        engine.edit_config(update, |_| Ok(())).unwrap();
    }

    #[test]
    fn rule_changes_reevaluate_active_items_and_tray_status() {
        let mut cfg = AppConfig::default();
        cfg.preferences.filter_mode = FilterMode::OnlyVip;
        let mut engine = NotificationEngine::new(cfg, "0.1.0".to_string());
        let now = Utc::now().timestamp_millis();

        engine.push_event(make_raw(
            "m1",
            MessengerId::Viber,
            SourceKind::Webhook,
            "Мария",
            1,
            now,
        ));
        assert_eq!(engine.snapshot().summary.total_unread, 0);
        assert_eq!(engine.snapshot().tray_status, TrayStatus::Idle);

        // Add VIP rule for Мария -> item becomes VIP and active
        edit(&mut engine, |cfg| cfg.upsert_rule(ContactRule {
            id: "r-vip".to_string(),
            name_pattern: "Мария".to_string(),
            messenger: "any".to_string(),
            role: ContactRuleRole::Vip,
            match_type: ContactMatchType::Contains,
            custom_sound: Some(SoundId::Chime),
            custom_repeat_minutes: Some(2),
            enabled: true,
            created_at: now,
        }));
        let snap = engine.snapshot();
        assert_eq!(snap.summary.total_unread, 1);
        assert_eq!(snap.summary.vip_unread, 1);
        assert_eq!(snap.tray_status, TrayStatus::Vip);

        // Delete VIP rule -> drops back to 0 in OnlyVip mode
        edit(&mut engine, |cfg| cfg.delete_rule("r-vip"));
        assert_eq!(engine.snapshot().summary.total_unread, 0);
    }

    #[test]
    fn quiet_vip_mode_does_not_wake_silent_chats_on_repeat() {
        let mut cfg = AppConfig::default();
        cfg.preferences.filter_mode = FilterMode::AllHighlightVip;
        let mut engine = NotificationEngine::new(cfg, "1.0.0-alpha.1".into());
        let earlier = Utc::now().timestamp_millis() - 600_000;
        engine.push_event(make_raw("quiet", MessengerId::Telegram, SourceKind::OsToast, "Sam", 1, earlier));
        assert_eq!(engine.snapshot().summary.total_unread, 1);
        assert!(engine.check_reminders().is_empty());
    }

    #[test]
    fn check_reminders_triggers_after_interval_and_respects_custom_sound() {
        let mut cfg = AppConfig::default();
        cfg.preferences.repeat_enabled = true;
        cfg.preferences.repeat_interval_minutes = 5;
        cfg.messengers.telegram.custom_sound = Some(SoundId::Drop);
        let mut engine = NotificationEngine::new(cfg, "0.1.0".to_string());

        let ten_mins_ago = Utc::now().timestamp_millis() - 10 * 60_000;
        engine.push_event(make_raw(
            "old-1",
            MessengerId::Telegram,
            SourceKind::OsToast,
            "Иван",
            1,
            ten_mins_ago,
        ));

        let reminders1 = engine.check_reminders();
        assert_eq!(reminders1.len(), 1);
        assert!(reminders1[0].is_reminder);
        assert_eq!(reminders1[0].sound_id, SoundId::Drop);

        // Immediately checking again should not fire a second reminder
        let reminders2 = engine.check_reminders();
        assert!(reminders2.is_empty());
    }

    #[test]
    fn known_contacts_ignores_aggregate_messenger_placeholders() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "0.1.0".to_string());
        let now = Utc::now().timestamp_millis();

        engine.sync_snapshot(
            SourceKind::OsBadge,
            vec![
                make_raw("1", MessengerId::Teams, SourceKind::OsBadge, "MS Teams (4)", 4, now),
                make_raw("2", MessengerId::Whatsapp, SourceKind::OsBadge, "WhatsApp", 1, now),
                make_raw("3", MessengerId::Telegram, SourceKind::OsToast, "Дмитрий", 1, now),
            ],
            None,
            true,
        );

        let contacts = engine.snapshot().known_contacts;
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].name, "Дмитрий");
    }

    #[test]
    fn window_title_steady_count_never_spams_on_repeated_polls_and_respects_ack() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "0.1.0".to_string());
        let t0 = 1_796_570_000_000i64;

        // First poll with Gmail (2) fires once
        let (c1, a1) = engine.sync_snapshot(
            SourceKind::WindowTitle,
            vec![make_raw("win-gmail", MessengerId::Gmail, SourceKind::WindowTitle, "Gmail (2)", 2, t0)],
            None,
            false,
        );
        assert!(c1);
        assert_eq!(a1.len(), 1);

        // Subsequent polls with newer clock timestamps and SAME count=2 must NOT alert or mutate!
        let (c2, a2) = engine.sync_snapshot(
            SourceKind::WindowTitle,
            vec![make_raw("win-gmail", MessengerId::Gmail, SourceKind::WindowTitle, "Gmail (2)", 2, t0 + 4_000)],
            None,
            false,
        );
        assert!(!c2);
        assert!(a2.is_empty());

        let (c3, a3) = engine.sync_snapshot(
            SourceKind::WindowTitle,
            vec![make_raw("win-gmail", MessengerId::Gmail, SourceKind::WindowTitle, "Gmail (2)", 2, t0 + 8_000)],
            None,
            false,
        );
        assert!(!c3);
        assert!(a3.is_empty());

        // User marks it read -> subsequent polls with count=2 stay quiet even with newer timestamp
        let item_id = engine.snapshot().items[0].id.clone();
        assert!(engine.acknowledge_item(&item_id));
        let (_, a4) = engine.sync_snapshot(
            SourceKind::WindowTitle,
            vec![make_raw("win-gmail", MessengerId::Gmail, SourceKind::WindowTitle, "Gmail (2)", 2, t0 + 12_000)],
            None,
            false,
        );
        assert!(a4.is_empty());
        assert_eq!(engine.snapshot().items.len(), 0);

        // User reads 1 email (count drops 2 -> 1), then a new email arrives (1 -> 2) -> MUST alert!
        let (_, a5) = engine.sync_snapshot(
            SourceKind::WindowTitle,
            vec![make_raw("win-gmail", MessengerId::Gmail, SourceKind::WindowTitle, "Gmail (1)", 1, t0 + 16_000)],
            None,
            false,
        );
        assert!(a5.is_empty());

        let (_, a6) = engine.sync_snapshot(
            SourceKind::WindowTitle,
            vec![make_raw("win-gmail", MessengerId::Gmail, SourceKind::WindowTitle, "Gmail (2)", 2, t0 + 20_000)],
            None,
            false,
        );
        assert_eq!(a6.len(), 1);
        assert_eq!(engine.snapshot().items.len(), 1);
    }

    #[test]
    fn tray_dot_clears_when_popup_opened_and_bulk_rule_ops_work() {
        let mut engine = NotificationEngine::new(AppConfig::default(), "0.1.0".to_string());
        let now = Utc::now().timestamp_millis();

        engine.push_event(make_raw(
            "t1",
            MessengerId::Telegram,
            SourceKind::OsToast,
            "Мария",
            1,
            now,
        ));
        let snap1 = engine.snapshot();
        assert_eq!(snap1.summary.total_unread, 1);
        assert_eq!(snap1.summary.unseen_unread, 1);
        assert_eq!(snap1.tray_status, TrayStatus::Unread);

        // Opening popup marks current items tray_seen -> tray dot clears, unread stays in list
        assert!(engine.mark_all_tray_seen());
        let snap2 = engine.snapshot();
        assert_eq!(snap2.summary.total_unread, 1);
        assert_eq!(snap2.summary.unseen_unread, 0);
        assert_eq!(snap2.tray_status, TrayStatus::Idle);

        // Bulk rule creation, move to another group, and bulk delete
        edit(&mut engine, |cfg| cfg.upsert_rule(ContactRule {
            id: "r1".to_string(),
            name_pattern: "Мария".to_string(),
            messenger: "telegram".to_string(),
            role: ContactRuleRole::Normal,
            match_type: ContactMatchType::Contains,
            custom_sound: None,
            custom_repeat_minutes: None,
            enabled: true,
            created_at: now,
        }));
        edit(&mut engine, |cfg| cfg.upsert_rule(ContactRule {
            id: "r2".to_string(),
            name_pattern: "Олег".to_string(),
            messenger: "any".to_string(),
            role: ContactRuleRole::Mute,
            match_type: ContactMatchType::Contains,
            custom_sound: None,
            custom_repeat_minutes: None,
            enabled: true,
            created_at: now,
        }));

        assert!(engine.snapshot().items[0].is_normal);
        let ids = ["r1".to_string(), "r2".to_string()];
        edit(&mut engine, |cfg| cfg.move_rules_role(&ids, ContactRuleRole::Vip));
        let snap3 = engine.snapshot();
        assert!(snap3.items[0].is_vip);
        assert!(!snap3.items[0].is_normal);
        assert!(snap3.config.rules.iter().all(|r| r.role == ContactRuleRole::Vip));

        edit(&mut engine, |cfg| cfg.delete_rules(&ids));
        let snap4 = engine.snapshot();
        assert!(snap4.config.rules.is_empty());
        assert!(!snap4.items[0].is_vip);
        assert!(!snap4.items[0].is_normal);
    }
}
