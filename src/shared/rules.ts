import type {
  AppConfig,
  ContactRule,
  ContactRuleRole,
  MessengerId,
  NotificationPreferences,
  PopupBehavior,
  RawNotificationEvent,
  SoundId,
  TrayStatus,
  UnreadItem,
  UnreadSummary,
} from './types';

export interface RuleEvaluation {
  isVip: boolean;
  isNormal: boolean;
  isMuted: boolean;
  shouldNotify: boolean;
  shouldAlertNow: boolean;
  popupBehavior: PopupBehavior;
  soundId: SoundId;
  repeatMinutes: number;
  matchedRuleId?: string;
}

function normalize(value: string): string {
  return value.trim().toLowerCase();
}

export function matchesContactRule(
  rule: ContactRule,
  messenger: MessengerId,
  sender: string,
  senderId?: string
): boolean {
  if (!rule.enabled) return false;
  if (rule.messenger !== 'any' && rule.messenger !== messenger) return false;

  const pattern = rule.namePattern.trim();
  if (!pattern) return false;

  const candidates = [sender, senderId].filter((v): v is string => Boolean(v && v.trim()));
  if (candidates.length === 0) return false;

  if (rule.matchType === 'exact') {
    const target = normalize(pattern);
    return candidates.some((c) => normalize(c) === target);
  }

  if (rule.matchType === 'regex') {
    try {
      const re = new RegExp(pattern, 'i');
      return candidates.some((c) => re.test(c));
    } catch {
      return false;
    }
  }

  // Default: 'contains'
  const target = normalize(pattern);
  return candidates.some((c) => normalize(c).includes(target));
}

export function parseTimeToMinutes(hhmm: string): number {
  const match = /^(\d{1,2}):(\d{2})$/.exec(hhmm.trim());
  if (!match) return 0;
  const h = Math.max(0, Math.min(23, Number(match[1])));
  const m = Math.max(0, Math.min(59, Number(match[2])));
  return h * 60 + m;
}

export function isWithinQuietHours(
  prefs: Pick<NotificationPreferences, 'quietHoursEnabled' | 'quietHoursStart' | 'quietHoursEnd'>,
  now: Date = new Date()
): boolean {
  if (!prefs.quietHoursEnabled) return false;
  const start = parseTimeToMinutes(prefs.quietHoursStart);
  const end = parseTimeToMinutes(prefs.quietHoursEnd);
  if (start === end) return false;

  const current = now.getHours() * 60 + now.getMinutes();
  if (start < end) {
    return current >= start && current < end;
  }
  // Overnight window, e.g. 22:00 -> 08:00
  return current >= start || current < end;
}

export function isPermanentlyPaused(
  prefs: Pick<NotificationPreferences, 'notificationsPaused'>
): boolean {
  return Boolean(prefs.notificationsPaused);
}

export function isTimedSnoozed(
  prefs: Pick<NotificationPreferences, 'snoozeUntil' | 'notificationsPaused'>,
  nowMs = Date.now()
): boolean {
  return Boolean(!prefs.notificationsPaused && prefs.snoozeUntil && prefs.snoozeUntil > nowMs);
}

export function isSnoozed(
  prefs: Pick<NotificationPreferences, 'snoozeUntil' | 'notificationsPaused'>,
  nowMs = Date.now()
): boolean {
  return isPermanentlyPaused(prefs) || isTimedSnoozed(prefs, nowMs);
}

export function evaluateEvent(
  event: Pick<RawNotificationEvent, 'messenger' | 'sender' | 'senderId'>,
  config: AppConfig,
  now: Date = new Date()
): RuleEvaluation {
  const prefs = config.preferences;

  const priorityOrder = { exact: 0, contains: 1, regex: 2 } as const;
  const roleOrder: Record<ContactRuleRole, number> = { mute: 0, vip: 1, normal: 2 };
  const matchingRules = config.rules
    .filter((r) => matchesContactRule(r, event.messenger, event.sender, event.senderId))
    .sort((a, b) => {
      const mDiff = priorityOrder[a.matchType] - priorityOrder[b.matchType];
      return mDiff !== 0 ? mDiff : roleOrder[a.role] - roleOrder[b.role];
    });

  const winningRule = matchingRules[0];

  const isMuted = winningRule?.role === 'mute';
  const isVip = winningRule?.role === 'vip';
  const isNormal = winningRule?.role === 'normal';

  // Determine if event passes the filter mode at all
  let shouldNotify = false;
  if (isMuted) {
    shouldNotify = false;
  } else if (prefs.filterMode === 'only_vip') {
    shouldNotify = isVip;
  } else {
    // 'all_except_muted' or 'all_highlight_vip'
    shouldNotify = true;
  }

  // Determine whether to fire active audio/popup alert right now
  const permPaused = isPermanentlyPaused(prefs);
  const timedSnoozed = isTimedSnoozed(prefs, now.getTime());
  const quiet = isWithinQuietHours(prefs, now);

  let shouldAlertNow = shouldNotify;
  if (permPaused) {
    shouldAlertNow = false;
  } else if (quiet && !(isVip && prefs.quietHoursAllowVip)) {
    shouldAlertNow = false;
  } else if (prefs.filterMode === 'all_highlight_vip' && !isVip) {
    // In 'all_highlight_vip', normal items show silently in tray without active popup/sound
    shouldAlertNow = false;
  }

  let popupBehavior: PopupBehavior = 'hidden';
  if (shouldAlertNow && prefs.showDesktopPopup) {
    if (isNormal) {
      popupBehavior = prefs.showPopupForNormal ? 'auto_hide_3s' : 'hidden';
    } else {
      popupBehavior = 'sticky';
    }
  }

  // Pick effective sound (silent during timed pause or permanent pause)
  const messengerCfg =
    event.messenger !== 'custom' ? config.messengers[event.messenger] : undefined;
  let soundId: SoundId =
    prefs.soundEnabled && !permPaused && !timedSnoozed ? prefs.soundId : 'none';
  if (prefs.soundEnabled && !permPaused && !timedSnoozed) {
    if (isVip) {
      soundId = winningRule?.customSound ?? prefs.vipSoundId;
    } else if (messengerCfg?.customSound) {
      soundId = messengerCfg.customSound;
    }
  }

  const repeatMinutes =
    winningRule?.customRepeatMinutes && winningRule.customRepeatMinutes > 0
      ? winningRule.customRepeatMinutes
      : prefs.repeatIntervalMinutes;

  return {
    isVip,
    isNormal,
    isMuted,
    shouldNotify,
    shouldAlertNow,
    popupBehavior,
    soundId,
    repeatMinutes,
    matchedRuleId: winningRule?.id,
  };
}

export function shouldTriggerReminder(
  item: UnreadItem,
  config: AppConfig,
  now: Date = new Date()
): boolean {
  const prefs = config.preferences;
  if (!prefs.repeatEnabled) return false;
  if (item.acknowledged || item.isMuted || !item.shouldNotify) return false;
  if (!item.isVip && (prefs.repeatOnlyVip || prefs.filterMode === 'all_highlight_vip')) return false;

  const nowMs = now.getTime();
  if (isSnoozed(prefs, nowMs)) return false;
  if (isWithinQuietHours(prefs, now) && !(item.isVip && prefs.quietHoursAllowVip)) {
    return false;
  }

  const rule = item.matchedRuleId
    ? config.rules.find((r) => r.id === item.matchedRuleId)
    : undefined;
  const intervalMin =
    rule?.customRepeatMinutes && rule.customRepeatMinutes > 0
      ? rule.customRepeatMinutes
      : prefs.repeatIntervalMinutes;
  const intervalMs = Math.max(1, intervalMin) * 60_000;

  const baseline = item.lastRemindedAt ?? item.timestamp;
  return nowMs - baseline >= intervalMs;
}

export function computeSummary(items: UnreadItem[]): UnreadSummary {
  const byMessenger: Record<MessengerId, number> = {
    whatsapp: 0,
    viber: 0,
    telegram: 0,
    teams: 0,
    gmail: 0,
    custom: 0,
  };

  let totalUnread = 0;
  let vipUnread = 0;
  let unseenUnread = 0;
  let unseenVip = 0;

  for (const item of items) {
    if (item.acknowledged || !item.shouldNotify) continue;
    const qty = Math.max(1, item.count || 1);
    totalUnread += qty;
    byMessenger[item.messenger] = (byMessenger[item.messenger] ?? 0) + qty;
    if (item.isVip) {
      vipUnread += qty;
    }
    if (!item.traySeen) {
      unseenUnread += qty;
      if (item.isVip) {
        unseenVip += qty;
      }
    }
  }

  return { totalUnread, vipUnread, unseenUnread, unseenVip, byMessenger };
}

export function computeTrayStatus(
  summary: UnreadSummary,
  prefs: Pick<NotificationPreferences, 'snoozeUntil' | 'notificationsPaused'>,
  nowMs = Date.now()
): TrayStatus {
  if (isSnoozed(prefs, nowMs)) return 'snoozed';
  if (summary.unseenVip > 0) return 'vip';
  if (summary.unseenUnread > 0) return 'unread';
  return 'idle';
}
