import { describe, expect, it } from 'vitest';
import {
  computeSummary,
  computeTrayStatus,
  evaluateEvent,
  isWithinQuietHours,
  shouldTriggerReminder,
} from '../src/shared/rules';
import type { AppConfig, UnreadItem } from '../src/shared/types';

function makeConfig(overrides?: Partial<AppConfig['preferences']>): AppConfig {
  return {
    version: 1,
    preferences: {
      filterMode: 'all_except_muted',
      soundEnabled: true,
      soundId: 'knock',
      vipSoundId: 'urgent',
      volume: 0.75,
      showDesktopPopup: true,
      showPopupForNormal: true,
      blinkTrayIcon: true,
      repeatEnabled: true,
      repeatIntervalMinutes: 5,
      repeatOnlyVip: false,
      quietHoursEnabled: false,
      quietHoursStart: '22:00',
      quietHoursEnd: '08:00',
      quietHoursAllowVip: true,
      hideMessagePreview: false,
      snoozeUntil: null,
      notificationsPaused: false,
      launchAtLogin: false,
      language: 'ru',
      theme: 'dark',
      pollIntervalSeconds: 4,
      ...overrides,
    },
    rules: [],
    messengers: {
      whatsapp: { enabled: true, mode: 'auto' },
      viber: { enabled: true, mode: 'auto' },
      telegram: { enabled: true, mode: 'auto' },
      teams: { enabled: true, mode: 'auto' },
      gmail: { enabled: true, mode: 'auto' },
    },
    webhook: { enabled: false, port: 39101, token: 'test-token' },
    ai: {
      enabled: true,
      hotkey: 'Ctrl+Alt+Shift+Enter',
      nativeLanguage: 'ru',
      enterBehavior: 'newline',
      ocrMode: 'windows_ocr',
      alwaysUseOcr: false,
      autocompleteEnabled: true,
      autocompleteDelayMs: 420,
      provider: 'ollama',
      ollamaUrl: 'http://127.0.0.1:11434',
      ollamaModel: 'qwen3.5:4b',
      openaiBaseUrl: 'https://api.openai.com/v1',
      openaiModel: 'gpt-4o-mini',
      hasOpenaiKey: false,
      geminiModel: 'gemini-2.5-flash',
      hasGeminiKey: false,
      anthropicModel: 'claude-sonnet-4-20250514',
      hasAnthropicKey: false,
      userTasks: '',
      userStyle: '',
      userInterests: '',
    },
  };
}

describe('O!o! shared rules engine', () => {
  it('filters contacts accurately in only_vip mode', () => {
    const cfg = makeConfig({ filterMode: 'only_vip' });
    cfg.rules.push({
      id: 'vip-1',
      namePattern: 'Анна',
      messenger: 'any',
      role: 'vip',
      matchType: 'contains',
      enabled: true,
      createdAt: 0,
    });

    const random = evaluateEvent({ messenger: 'whatsapp', sender: 'Магазин' }, cfg);
    expect(random.shouldNotify).toBe(false);
    expect(random.shouldAlertNow).toBe(false);

    const vip = evaluateEvent({ messenger: 'viber', sender: 'Анна Смирнова' }, cfg);
    expect(vip.isVip).toBe(true);
    expect(vip.shouldNotify).toBe(true);
    expect(vip.shouldAlertNow).toBe(true);
    expect(vip.soundId).toBe('urgent');
  });

  it('supports overnight quiet hours and VIP bypass', () => {
    const cfg = makeConfig({
      quietHoursEnabled: true,
      quietHoursStart: '22:00',
      quietHoursEnd: '08:00',
      quietHoursAllowVip: true,
    });
    cfg.rules.push({
      id: 'vip-mom',
      namePattern: 'Мама',
      messenger: 'any',
      role: 'vip',
      matchType: 'exact',
      enabled: true,
      createdAt: 0,
    });

    const night = new Date(2026, 11, 6, 23, 45);
    expect(isWithinQuietHours(cfg.preferences, night)).toBe(true);

    const normalNight = evaluateEvent({ messenger: 'telegram', sender: 'Чат' }, cfg, night);
    expect(normalNight.shouldNotify).toBe(true);
    expect(normalNight.shouldAlertNow).toBe(false);

    const vipNight = evaluateEvent({ messenger: 'telegram', sender: 'Мама' }, cfg, night);
    expect(vipNight.shouldAlertNow).toBe(true);
  });

  it('triggers reminders after configured repeat interval', () => {
    const cfg = makeConfig({ repeatEnabled: true, repeatIntervalMinutes: 5 });
    const baseMs = 1_700_000_000_000;
    const item: UnreadItem = {
      id: 'os-toast:telegram:1',
      externalId: '1',
      messenger: 'telegram',
      sourceKind: 'os-toast',
      sender: 'Алексей',
      count: 1,
      timestamp: baseMs,
      isVip: false,
      isNormal: false,
      isMuted: false,
      shouldNotify: true,
      acknowledged: false,
      traySeen: false,
    };

    expect(shouldTriggerReminder(item, cfg, new Date(baseMs + 4 * 60_000))).toBe(false);
    expect(shouldTriggerReminder(item, cfg, new Date(baseMs + 5 * 60_000))).toBe(true);
    cfg.preferences.filterMode = 'all_highlight_vip';
    const due = new Date(baseMs + 5 * 60_000);
    expect(shouldTriggerReminder({ ...item, isVip: false }, cfg, due)).toBe(false);
    expect(shouldTriggerReminder({ ...item, isVip: true }, cfg, due)).toBe(true);

    const summary = computeSummary([item]);
    expect(summary.totalUnread).toBe(1);
    expect(computeTrayStatus(summary, cfg.preferences, baseMs)).toBe('unread');
  });

  it('keeps silent message popups on timed snooze without sound or tray blink', () => {
    const baseMs = 1_700_000_000_000;
    const cfg = makeConfig({ snoozeUntil: baseMs + 15 * 60_000, notificationsPaused: false });
    const ev = evaluateEvent({ messenger: 'whatsapp', sender: 'Иван' }, cfg, new Date(baseMs));
    expect(ev.shouldNotify).toBe(true);
    expect(ev.shouldAlertNow).toBe(true);
    expect(ev.soundId).toBe('none');
    expect(computeTrayStatus(computeSummary([]), cfg.preferences, baseMs)).toBe('snoozed');
  });

  it('distinguishes unknown, normal, vip, and ignore popup behaviors and tray seen dot', () => {
    const baseMs = 1_700_000_000_000;
    const cfg = makeConfig({ showDesktopPopup: true, showPopupForNormal: true });
    cfg.rules.push(
      {
        id: 'r-vip',
        namePattern: 'Босс',
        messenger: 'any',
        role: 'vip',
        matchType: 'contains',
        enabled: true,
        createdAt: 0,
      },
      {
        id: 'r-norm',
        namePattern: 'Коллега',
        messenger: 'any',
        role: 'normal',
        matchType: 'contains',
        enabled: true,
        createdAt: 0,
      },
      {
        id: 'r-mute',
        namePattern: 'Бот',
        messenger: 'any',
        role: 'mute',
        matchType: 'contains',
        enabled: true,
        createdAt: 0,
      }
    );

    expect(evaluateEvent({ messenger: 'telegram', sender: 'Незнакомец' }, cfg).popupBehavior).toBe(
      'sticky'
    );
    expect(evaluateEvent({ messenger: 'telegram', sender: 'Босс' }, cfg).popupBehavior).toBe(
      'sticky'
    );
    expect(evaluateEvent({ messenger: 'telegram', sender: 'Коллега' }, cfg).popupBehavior).toBe(
      'auto_hide_3s'
    );
    expect(evaluateEvent({ messenger: 'telegram', sender: 'Бот' }, cfg).popupBehavior).toBe(
      'hidden'
    );

    cfg.preferences.showPopupForNormal = false;
    const normSilent = evaluateEvent({ messenger: 'telegram', sender: 'Коллега' }, cfg);
    expect(normSilent.shouldNotify).toBe(true);
    expect(normSilent.popupBehavior).toBe('hidden');

    // Tray dot clears once traySeen is true, even while item stays unread
    const unseenItem: UnreadItem = {
      id: 'os-toast:telegram:2',
      externalId: '2',
      messenger: 'telegram',
      sourceKind: 'os-toast',
      sender: 'Коллега',
      count: 1,
      timestamp: baseMs,
      isVip: false,
      isNormal: true,
      isMuted: false,
      shouldNotify: true,
      acknowledged: false,
      traySeen: false,
    };
    expect(computeTrayStatus(computeSummary([unseenItem]), cfg.preferences, baseMs)).toBe('unread');
    const seenSummary = computeSummary([{ ...unseenItem, traySeen: true }]);
    expect(seenSummary.totalUnread).toBe(1);
    expect(seenSummary.unseenUnread).toBe(0);
    expect(computeTrayStatus(seenSummary, cfg.preferences, baseMs)).toBe('idle');
  });
});
