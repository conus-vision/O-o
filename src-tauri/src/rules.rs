use chrono::{Local, Timelike};
use regex::RegexBuilder;
use std::collections::HashMap;

use crate::models::{
    AppConfig, ContactMatchType, ContactRule, ContactRuleRole, FilterMode, MessengerId,
    NotificationPreferences, PopupBehavior, SoundId, TrayStatus, UnreadItem, UnreadSummary,
};

#[derive(Debug, Clone)]
pub struct RuleEvaluation {
    pub is_vip: bool,
    pub is_normal: bool,
    pub is_muted: bool,
    pub should_notify: bool,
    pub should_alert_now: bool,
    pub popup_behavior: PopupBehavior,
    pub sound_id: SoundId,
    #[allow(dead_code)]
    pub repeat_minutes: u32,
    pub matched_rule_id: Option<String>,
}

pub fn matches_contact_rule(
    rule: &ContactRule,
    messenger: MessengerId,
    sender: &str,
    sender_id: Option<&str>,
) -> bool {
    if !rule.enabled {
        return false;
    }
    if rule.messenger != "any" && rule.messenger != messenger.as_str() {
        return false;
    }

    let pattern = rule.name_pattern.trim();
    if pattern.is_empty() {
        return false;
    }

    let mut candidates: Vec<&str> = Vec::new();
    if !sender.trim().is_empty() {
        candidates.push(sender.trim());
    }
    if let Some(sid) = sender_id {
        if !sid.trim().is_empty() {
            candidates.push(sid.trim());
        }
    }
    if candidates.is_empty() {
        return false;
    }

    match rule.match_type {
        ContactMatchType::Exact => {
            let target = pattern.to_lowercase();
            candidates.iter().any(|c| c.to_lowercase() == target)
        }
        ContactMatchType::Regex => match RegexBuilder::new(pattern).case_insensitive(true).build() {
            Ok(re) => candidates.iter().any(|c| re.is_match(c)),
            Err(_) => false,
        },
        ContactMatchType::Contains => {
            let target = pattern.to_lowercase();
            candidates.iter().any(|c| c.to_lowercase().contains(&target))
        }
    }
}

pub fn parse_hhmm_minutes(hhmm: &str) -> u32 {
    let parts: Vec<&str> = hhmm.trim().split(':').collect();
    if parts.len() != 2 {
        return 0;
    }
    let h = parts[0].parse::<u32>().unwrap_or(0).min(23);
    let m = parts[1].parse::<u32>().unwrap_or(0).min(59);
    h * 60 + m
}

pub fn is_within_quiet_hours_at(prefs: &NotificationPreferences, hour: u32, minute: u32) -> bool {
    if !prefs.quiet_hours_enabled {
        return false;
    }
    let start = parse_hhmm_minutes(&prefs.quiet_hours_start);
    let end = parse_hhmm_minutes(&prefs.quiet_hours_end);
    if start == end {
        return false;
    }
    let current = hour * 60 + minute;
    if start < end {
        current >= start && current < end
    } else {
        // Overnight window e.g. 22:00 -> 08:00
        current >= start || current < end
    }
}

pub fn is_within_quiet_hours_now(prefs: &NotificationPreferences) -> bool {
    let now = Local::now();
    is_within_quiet_hours_at(prefs, now.hour(), now.minute())
}

pub fn is_permanently_paused(prefs: &NotificationPreferences) -> bool {
    prefs.notifications_paused
}

pub fn is_timed_snoozed(prefs: &NotificationPreferences, now_ms: i64) -> bool {
    !prefs.notifications_paused && prefs.snooze_until.map(|u| u > now_ms).unwrap_or(false)
}

pub fn is_snoozed(prefs: &NotificationPreferences, now_ms: i64) -> bool {
    is_permanently_paused(prefs) || is_timed_snoozed(prefs, now_ms)
}

fn match_priority(mt: ContactMatchType) -> u8 {
    match mt {
        ContactMatchType::Exact => 0,
        ContactMatchType::Contains => 1,
        ContactMatchType::Regex => 2,
    }
}

fn role_priority(role: ContactRuleRole) -> u8 {
    match role {
        ContactRuleRole::Mute => 0,
        ContactRuleRole::Vip => 1,
        ContactRuleRole::Normal => 2,
    }
}

pub fn evaluate_event(
    messenger: MessengerId,
    sender: &str,
    sender_id: Option<&str>,
    config: &AppConfig,
    now_ms: i64,
    quiet_now: bool,
) -> RuleEvaluation {
    let prefs = &config.preferences;

    let mut matching: Vec<&ContactRule> = config
        .rules
        .iter()
        .filter(|r| matches_contact_rule(r, messenger, sender, sender_id))
        .collect();
    matching.sort_by_key(|r| (match_priority(r.match_type), role_priority(r.role)));

    let winning = matching.first().copied();

    let is_muted = winning.map(|r| r.role == ContactRuleRole::Mute).unwrap_or(false);
    let is_vip = winning.map(|r| r.role == ContactRuleRole::Vip).unwrap_or(false);
    let is_normal = winning.map(|r| r.role == ContactRuleRole::Normal).unwrap_or(false);

    let should_notify = if is_muted {
        false
    } else {
        match prefs.filter_mode {
            FilterMode::OnlyVip => is_vip,
            FilterMode::AllExceptMuted | FilterMode::AllHighlightVip => true,
        }
    };

    let perm_paused = is_permanently_paused(prefs);
    let timed_snoozed = is_timed_snoozed(prefs, now_ms);
    let mut should_alert_now = should_notify;
    if perm_paused {
        should_alert_now = false;
    } else if quiet_now && !(is_vip && prefs.quiet_hours_allow_vip) {
        should_alert_now = false;
    } else if prefs.filter_mode == FilterMode::AllHighlightVip && !is_vip {
        should_alert_now = false;
    }

    let popup_behavior = if !should_alert_now || !prefs.show_desktop_popup {
        PopupBehavior::Hidden
    } else if is_normal {
        if prefs.show_popup_for_normal {
            PopupBehavior::AutoHide3s
        } else {
            PopupBehavior::Hidden
        }
    } else {
        // Both Unknown senders and Important (VIP) contacts stay on screen until manually closed or read
        PopupBehavior::Sticky
    };

    let sound_id = if !prefs.sound_enabled || perm_paused || timed_snoozed {
        SoundId::None
    } else if is_vip {
        winning.and_then(|r| r.custom_sound).unwrap_or(prefs.vip_sound_id)
    } else {
        config
            .messengers
            .get(messenger)
            .and_then(|m| m.custom_sound)
            .unwrap_or(prefs.sound_id)
    };

    let repeat_minutes = winning
        .and_then(|r| r.custom_repeat_minutes)
        .filter(|&m| m > 0)
        .unwrap_or(prefs.repeat_interval_minutes.max(1));

    RuleEvaluation {
        is_vip,
        is_normal,
        is_muted,
        should_notify,
        should_alert_now,
        popup_behavior,
        sound_id,
        repeat_minutes,
        matched_rule_id: winning.map(|r| r.id.clone()),
    }
}

pub fn should_trigger_reminder(
    item: &UnreadItem,
    config: &AppConfig,
    now_ms: i64,
    quiet_now: bool,
) -> bool {
    let prefs = &config.preferences;
    if !prefs.repeat_enabled || item.acknowledged || item.is_muted || !item.should_notify {
        return false;
    }
    if !item.is_vip && (prefs.repeat_only_vip || prefs.filter_mode == FilterMode::AllHighlightVip) {
        return false;
    }
    if is_snoozed(prefs, now_ms) {
        return false;
    }
    if quiet_now && !(item.is_vip && prefs.quiet_hours_allow_vip) {
        return false;
    }

    let custom_min = item
        .matched_rule_id
        .as_deref()
        .and_then(|rid| config.rules.iter().find(|r| r.id == rid))
        .and_then(|r| r.custom_repeat_minutes)
        .filter(|&m| m > 0);
    let interval_min = custom_min.unwrap_or(prefs.repeat_interval_minutes).max(1);
    let interval_ms = (interval_min as i64) * 60_000;

    let baseline = item.last_reminded_at.unwrap_or(item.timestamp);
    now_ms - baseline >= interval_ms
}

pub fn compute_summary(items: &[UnreadItem]) -> UnreadSummary {
    let mut by_messenger: HashMap<String, u32> = HashMap::new();
    for id in [
        MessengerId::Whatsapp,
        MessengerId::Viber,
        MessengerId::Telegram,
        MessengerId::Teams,
        MessengerId::Gmail,
        MessengerId::Custom,
    ] {
        by_messenger.insert(id.as_str().to_string(), 0);
    }

    let mut total_unread = 0u32;
    let mut vip_unread = 0u32;
    let mut unseen_unread = 0u32;
    let mut unseen_vip = 0u32;

    for item in items {
        if item.acknowledged || !item.should_notify {
            continue;
        }
        let qty = item.count.max(1);
        total_unread = total_unread.saturating_add(qty);
        let count = by_messenger
            .entry(item.messenger.as_str().to_string())
            .or_insert(0);
        *count = count.saturating_add(qty);
        if item.is_vip {
            vip_unread = vip_unread.saturating_add(qty);
        }
        if !item.tray_seen {
            unseen_unread = unseen_unread.saturating_add(qty);
            if item.is_vip {
                unseen_vip = unseen_vip.saturating_add(qty);
            }
        }
    }

    UnreadSummary {
        total_unread,
        vip_unread,
        unseen_unread,
        unseen_vip,
        by_messenger,
    }
}

pub fn compute_tray_status(
    summary: &UnreadSummary,
    prefs: &NotificationPreferences,
    now_ms: i64,
) -> TrayStatus {
    if is_snoozed(prefs, now_ms) {
        TrayStatus::Snoozed
    } else if summary.unseen_vip > 0 {
        TrayStatus::Vip
    } else if summary.unseen_unread > 0 {
        TrayStatus::Unread
    } else {
        TrayStatus::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rule(pattern: &str, role: ContactRuleRole, match_type: ContactMatchType) -> ContactRule {
        ContactRule {
            id: format!("r-{pattern}"),
            name_pattern: pattern.to_string(),
            messenger: "any".to_string(),
            role,
            match_type,
            custom_sound: None,
            custom_repeat_minutes: None,
            enabled: true,
            created_at: 0,
        }
    }

    #[test]
    fn vip_only_mode_blocks_unknown_and_allows_vip() {
        let mut cfg = AppConfig::default();
        cfg.preferences.filter_mode = FilterMode::OnlyVip;
        cfg.rules.push(sample_rule("Анна", ContactRuleRole::Vip, ContactMatchType::Contains));

        let ev_unknown = evaluate_event(MessengerId::Telegram, "Спам-бот", None, &cfg, 1000, false);
        assert!(!ev_unknown.should_notify);
        assert!(!ev_unknown.should_alert_now);

        let ev_vip = evaluate_event(MessengerId::Telegram, "Анна Иванова", None, &cfg, 1000, false);
        assert!(ev_vip.is_vip);
        assert!(ev_vip.should_notify);
        assert!(ev_vip.should_alert_now);
        assert_eq!(ev_vip.sound_id, SoundId::Urgent);
    }

    #[test]
    fn exact_vip_overrides_contains_mute() {
        let mut cfg = AppConfig::default();
        cfg.rules.push(sample_rule("work", ContactRuleRole::Mute, ContactMatchType::Contains));
        cfg.rules.push(sample_rule("Work Boss", ContactRuleRole::Vip, ContactMatchType::Exact));

        let ev_chat = evaluate_event(MessengerId::Teams, "Work General", None, &cfg, 1000, false);
        assert!(ev_chat.is_muted);
        assert!(!ev_chat.should_notify);

        let ev_boss = evaluate_event(MessengerId::Teams, "Work Boss", None, &cfg, 1000, false);
        assert!(ev_boss.is_vip);
        assert!(ev_boss.should_notify);
    }

    #[test]
    fn overnight_quiet_hours_handles_midnight_wrap() {
        let mut prefs = NotificationPreferences::default();
        prefs.quiet_hours_enabled = true;
        prefs.quiet_hours_start = "22:00".to_string();
        prefs.quiet_hours_end = "08:00".to_string();

        assert!(is_within_quiet_hours_at(&prefs, 23, 30));
        assert!(is_within_quiet_hours_at(&prefs, 3, 15));
        assert!(!is_within_quiet_hours_at(&prefs, 12, 0));
        assert!(!is_within_quiet_hours_at(&prefs, 8, 0));
    }

    #[test]
    fn quiet_hours_allows_vip_when_enabled() {
        let mut cfg = AppConfig::default();
        cfg.preferences.quiet_hours_enabled = true;
        cfg.preferences.quiet_hours_allow_vip = true;
        cfg.rules.push(sample_rule("Мама", ContactRuleRole::Vip, ContactMatchType::Contains));

        let regular = evaluate_event(MessengerId::Viber, "Курьер", None, &cfg, 1000, true);
        assert!(regular.should_notify);
        assert!(!regular.should_alert_now);

        let vip = evaluate_event(MessengerId::Viber, "Мама", None, &cfg, 1000, true);
        assert!(vip.is_vip);
        assert!(vip.should_alert_now);
    }

    #[test]
    fn permanent_pause_silences_alerts_and_sets_snoozed_tray() {
        let mut cfg = AppConfig::default();
        cfg.preferences.notifications_paused = true;
        cfg.rules.push(sample_rule("Мама", ContactRuleRole::Vip, ContactMatchType::Contains));

        let vip = evaluate_event(MessengerId::Telegram, "Мама", None, &cfg, 1000, false);
        assert!(vip.should_notify);
        assert!(!vip.should_alert_now);

        let summary = compute_summary(&[]);
        assert_eq!(compute_tray_status(&summary, &cfg.preferences, 1000), TrayStatus::Snoozed);
    }

    #[test]
    fn timed_snooze_keeps_silent_messages_without_sound_or_tray_blink() {
        let mut cfg = AppConfig::default();
        cfg.preferences.snooze_until = Some(60_000);
        cfg.preferences.notifications_paused = false;

        let ev = evaluate_event(MessengerId::Whatsapp, "Иван", None, &cfg, 1000, false);
        assert!(ev.should_notify);
        assert!(ev.should_alert_now);
        assert_eq!(ev.sound_id, SoundId::None);

        let summary = compute_summary(&[]);
        assert_eq!(compute_tray_status(&summary, &cfg.preferences, 1000), TrayStatus::Snoozed);
    }

    #[test]
    fn contact_tiers_control_popup_behavior_correctly() {
        let mut cfg = AppConfig::default();
        cfg.preferences.show_desktop_popup = true;
        cfg.preferences.show_popup_for_normal = true;
        cfg.rules.push(sample_rule("Важный", ContactRuleRole::Vip, ContactMatchType::Contains));
        cfg.rules.push(sample_rule("Обычный", ContactRuleRole::Normal, ContactMatchType::Contains));
        cfg.rules.push(sample_rule("Спам", ContactRuleRole::Mute, ContactMatchType::Contains));

        // Unknown sender -> sticky popup
        let ev_unknown = evaluate_event(MessengerId::Whatsapp, "Новый контакт", None, &cfg, 1000, false);
        assert!(ev_unknown.should_notify);
        assert!(!ev_unknown.is_vip && !ev_unknown.is_normal && !ev_unknown.is_muted);
        assert_eq!(ev_unknown.popup_behavior, PopupBehavior::Sticky);

        // Important sender -> sticky popup
        let ev_vip = evaluate_event(MessengerId::Whatsapp, "Важный клиент", None, &cfg, 1000, false);
        assert!(ev_vip.is_vip);
        assert_eq!(ev_vip.popup_behavior, PopupBehavior::Sticky);

        // Normal sender with show_popup_for_normal = true -> 3s auto-hide
        let ev_norm = evaluate_event(MessengerId::Whatsapp, "Обычный чат", None, &cfg, 1000, false);
        assert!(ev_norm.is_normal);
        assert!(ev_norm.should_notify);
        assert_eq!(ev_norm.popup_behavior, PopupBehavior::AutoHide3s);

        // Normal sender with show_popup_for_normal = false -> hidden popup, still notifies tray
        cfg.preferences.show_popup_for_normal = false;
        let ev_norm_hidden = evaluate_event(MessengerId::Whatsapp, "Обычный чат", None, &cfg, 1000, false);
        assert!(ev_norm_hidden.is_normal);
        assert!(ev_norm_hidden.should_notify);
        assert_eq!(ev_norm_hidden.popup_behavior, PopupBehavior::Hidden);

        // Ignored sender -> completely suppressed
        let ev_mute = evaluate_event(MessengerId::Whatsapp, "Спам рассылка", None, &cfg, 1000, false);
        assert!(ev_mute.is_muted);
        assert!(!ev_mute.should_notify);
        assert_eq!(ev_mute.popup_behavior, PopupBehavior::Hidden);
    }
}
