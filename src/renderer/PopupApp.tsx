import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Bell,
  BellOff,
  Check,
  CheckCheck,
  ChevronDown,
  Clock,
  ExternalLink,
  EyeOff,
  Infinity as InfinityIcon,
  RefreshCw,
  Star,
  UserCheck,
  VolumeX,
  X,
} from 'lucide-react';
import { getTranslations, languageOf, formatRelativeTime, formatShortRemaining } from '@shared/i18n';
import {
  MESSENGER_META,
  type AppStateSnapshot,
  type ContactRuleRole,
  type MessengerId,
  type UnreadItem,
} from '@shared/types';
import * as api from './api/tauriClient';
import { CALM_MESSENGER_COLORS, MessengerIcon } from './components/MessengerIcon';

function formatCountdown(remainingMs: number): string {
  const totalSec = Math.max(0, Math.ceil(remainingMs / 1000));
  const hrs = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  if (hrs > 0) {
    return `${hrs}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(mins)}:${pad(secs)}`;
}

interface MessengerGroup {
  messenger: MessengerId;
  items: UnreadItem[];
  totalCount: number;
  hasVip: boolean;
  latestTs: number;
}

const SNOOZE_PRESETS = [
  { mins: 15 },
  { mins: 30 },
  { mins: 60 },
  { mins: 240 },
];

export function PopupApp() {
  const [snapshot, setSnapshot] = useState<AppStateSnapshot | null>(null);
  const [popupMode, setPopupMode] = useState<'alert' | 'panel'>('panel');
  const [heroAlert, setHeroAlert] = useState<api.AlertDispatchPayload | null>(null);
  const [animKey, setAnimKey] = useState(0);
  const [closing, setClosing] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [expandedMessengers, setExpandedMessengers] = useState<Record<string, boolean>>({});
  const [notice, setNotice] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());

  const containerRef = useRef<HTMLDivElement | null>(null);
  const autoHideTimerRef = useRef<number | null>(null);
  const hideAnimTimerRef = useRef<number | null>(null);
  const pendingRevealRef = useRef(false);

  const clearTimers = useCallback(() => {
    if (autoHideTimerRef.current !== null) {
      window.clearTimeout(autoHideTimerRef.current);
      autoHideTimerRef.current = null;
    }
    if (hideAnimTimerRef.current !== null) {
      window.clearTimeout(hideAnimTimerRef.current);
      hideAnimTimerRef.current = null;
    }
  }, []);

  const dismissPopup = useCallback(
    (markSeen = false) => {
      clearTimers();
      if (markSeen && api.isTauriRuntime()) {
        void api.markPopupSeen();
      }
      setClosing((prev) => {
        if (prev && api.isTauriRuntime()) {
          void api.hidePopup();
        }
        return true;
      });
      hideAnimTimerRef.current = window.setTimeout(() => {
        setExpandedMessengers({});
        setNotice(null);
        setClosing(false);
        if (api.isTauriRuntime()) {
          void api.hidePopup();
        }
      }, 150);
    },
    [clearTimers]
  );

  // Close on Escape key (manual close -> clear tray dot)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        dismissPopup(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [dismissPopup]);

  useEffect(() => {
    let mounted = true;
    let unlistenState: (() => void) | undefined;
    let unlistenPopup: (() => void) | undefined;

    async function init() {
      try {
        const initial = await api.getState();
        if (mounted) setSnapshot(initial);
      } catch {
        // Ignore outside Tauri runtime
      }

      if (mounted && api.isTauriRuntime()) {
        unlistenState = await api.subscribeState((next) => {
          if (mounted) setSnapshot(next);
        });
        if (!mounted) return unlistenState();
        unlistenPopup = await api.subscribePopup((payload) => {
          if (!mounted) return;
          clearTimers();
          pendingRevealRef.current = true;
          setClosing(false);
          setNotice(null);
          setNowMs(Date.now());
          setPopupMode(payload.mode === 'alert' ? 'alert' : 'panel');
          setHeroAlert(payload.alert ?? null);
          setExpandedMessengers({});
          setAnimKey((k) => k + 1);
          // Refresh snapshot immediately so panel always shows latest state
          void api.getState().then((s) => {
            if (mounted) setSnapshot(s);
          });
        });
        if (!mounted) unlistenPopup();
      }
    }

    void init();
    return () => {
      mounted = false;
      clearTimers();
      unlistenState?.();
      unlistenPopup?.();
    };
  }, [clearTimers]);

  // Sync dark/light theme
  useEffect(() => {
    const theme = snapshot?.config.preferences.theme ?? 'dark';
    const root = document.documentElement;
    root.lang = languageOf(snapshot?.config.preferences.language);
    if (theme === 'system') {
      const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
      root.setAttribute('data-theme', prefersDark ? 'dark' : 'light');
    } else {
      root.setAttribute('data-theme', theme);
    }
  }, [snapshot?.config.preferences.theme, snapshot?.config.preferences.language]);

  // Live 1-second countdown ticker whenever timed snooze is active
  const snoozeUntil = snapshot?.config.preferences.snoozeUntil ?? null;
  const permanentlyPaused = snapshot?.config.preferences.notificationsPaused ?? false;
  const timedRemainingMs =
    !permanentlyPaused && snoozeUntil && snoozeUntil > nowMs ? snoozeUntil - nowMs : 0;
  const isTimedSnoozed = timedRemainingMs > 0;
  const isPaused = permanentlyPaused || isTimedSnoozed;

  useEffect(() => {
    if (permanentlyPaused || !snoozeUntil) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => {
      const cur = Date.now();
      setNowMs(cur);
      if (cur >= snoozeUntil) {
        window.clearInterval(id);
        if (api.isTauriRuntime()) {
          void api.getState().then(setSnapshot);
        }
      }
    }, 1000);
    return () => window.clearInterval(id);
  }, [snoozeUntil, permanentlyPaused]);

  const activeItems = useMemo(() => {
    if (!snapshot) return [];
    return snapshot.items.filter((i) => !i.acknowledged && i.shouldNotify);
  }, [snapshot]);

  // Hero item is shown only in 'alert' mode
  const heroItem: UnreadItem | null = useMemo(() => {
    if (popupMode !== 'alert') return null;
    if (heroAlert) {
      const liveMatch = activeItems.find((i) => i.id === heroAlert.item.id);
      if (liveMatch) return liveMatch;
      if (snapshot) return activeItems[0] ?? null;
      return heroAlert.item;
    }
    return activeItems[0] ?? null;
  }, [popupMode, heroAlert, activeItems, snapshot]);

  // Unread messages grouped by messenger
  const messengerGroups: MessengerGroup[] = useMemo(() => {
    const map = new Map<MessengerId, UnreadItem[]>();
    for (const item of activeItems) {
      const list = map.get(item.messenger) ?? [];
      list.push(item);
      map.set(item.messenger, list);
    }
    const groups: MessengerGroup[] = [];
    for (const [messenger, items] of map.entries()) {
      const totalCount = items.reduce((acc, it) => acc + Math.max(1, it.count), 0);
      const hasVip = items.some((it) => it.isVip);
      const latestTs = items.reduce((mx, it) => Math.max(mx, it.timestamp), 0);
      groups.push({ messenger, items, totalCount, hasVip, latestTs });
    }
    groups.sort((a, b) => {
      if (a.hasVip !== b.hasVip) return a.hasVip ? -1 : 1;
      return b.latestTs - a.latestTs;
    });
    return groups;
  }, [activeItems]);

  // In panel mode, auto-expand if there's exactly 1 messenger group so messages are immediately readable
  const effectiveExpanded = useCallback(
    (messenger: MessengerId) => {
      if (messenger in expandedMessengers) {
        return Boolean(expandedMessengers[messenger]);
      }
      return popupMode === 'panel' && messengerGroups.length === 1;
    },
    [expandedMessengers, popupMode, messengerGroups.length]
  );

  const anyExpanded = useMemo(
    () => messengerGroups.some((g) => effectiveExpanded(g.messenger)),
    [messengerGroups, effectiveExpanded]
  );

  const showGroupsSection =
    popupMode === 'panel'
      ? messengerGroups.length > 0
      : Boolean(heroItem && activeItems.some((i) => i.id !== heroItem.id));

  // Measure exact rendered height BEFORE revealing popup so it never jumps top-to-bottom,
  // and atomically re-anchor on subsequent accordion expand/collapse.
  useEffect(() => {
    const el = containerRef.current;
    if (!el || !api.isTauriRuntime()) return;

    const syncHeight = () => {
      const h = Math.ceil(el.getBoundingClientRect().height);
      if (h <= 40) return;
      if (pendingRevealRef.current) {
        pendingRevealRef.current = false;
        void api.revealPopup(h);
      } else {
        void api.resizePopup(h);
      }
    };

    const raf = window.requestAnimationFrame(syncHeight);
    const ro = new ResizeObserver(() => {
      if (!pendingRevealRef.current) {
        syncHeight();
      }
    });
    ro.observe(el);
    return () => {
      window.cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [animKey, popupMode, heroItem?.id, messengerGroups.length, anyExpanded, notice, isPaused]);

  // Automatically hide alert popup if all messages were read externally or muted
  useEffect(() => {
    if (popupMode === 'alert' && snapshot && activeItems.length === 0 && !closing) {
      dismissPopup(false);
    }
  }, [popupMode, snapshot, activeItems.length, closing, dismissPopup]);

  // Popup lifetime rule:
  // - Normal contacts -> auto-hide after 3 seconds (without clearing tray dot!)
  // - Unknown & Important (VIP) contacts -> sticky (stay open until manually closed or read)
  // - Tray panel mode -> never auto-hides
  const isNormalAutoHide = useMemo(() => {
    if (popupMode !== 'alert' || !heroItem) return false;
    if (heroItem.isNormal) return true;
    if (!heroItem.isVip && heroAlert?.item.id === heroItem.id) {
      return heroAlert.popupBehavior === 'auto_hide_3s';
    }
    return false;
  }, [popupMode, heroItem, heroAlert]);

  const autoHideMs = isNormalAutoHide ? 3000 : null;

  useEffect(() => {
    if (!autoHideMs || closing || hovered || anyExpanded || !heroItem) {
      if (autoHideTimerRef.current !== null) {
        window.clearTimeout(autoHideTimerRef.current);
        autoHideTimerRef.current = null;
      }
      return;
    }

    autoHideTimerRef.current = window.setTimeout(() => {
      // Auto-hide after 3s does NOT clear tray dot — dot remains until user opens popup or reads message
      dismissPopup(false);
    }, autoHideMs);

    return () => {
      if (autoHideTimerRef.current !== null) {
        window.clearTimeout(autoHideTimerRef.current);
        autoHideTimerRef.current = null;
      }
    };
  }, [animKey, closing, hovered, anyExpanded, heroItem, autoHideMs, dismissPopup]);

  const lang = languageOf(snapshot?.config.preferences.language);
  const t = getTranslations(lang);
  const hidePreview =
    snapshot?.config.preferences.hideMessagePreview ?? heroAlert?.hidePreview ?? false;

  const flashNotice = (msg: string) => {
    setNotice(msg);
    window.setTimeout(() => setNotice(null), 1600);
  };

  const handleOpenMessenger = async (messenger: MessengerId) => {
    try {
      await api.openMessenger(messenger);
      dismissPopup(true);
    } catch (err) {
      flashNotice(String(err));
    }
  };

  const handleAcknowledge = async (item: UnreadItem) => {
    const next = await api.acknowledgeItem(item.id);
    setSnapshot(next);
    const remaining = next.items.filter((i) => !i.acknowledged && i.shouldNotify);
    if (popupMode === 'alert' && remaining.length === 0) {
      dismissPopup(true);
    }
  };

  const handleAcknowledgeAll = async () => {
    const next = await api.acknowledgeAll();
    setSnapshot(next);
    if (popupMode === 'alert') {
      dismissPopup(true);
    }
  };

  const handleSetSenderRole = async (item: UnreadItem, role: ContactRuleRole) => {
    const next = await api.quickRule(item.sender, item.messenger, role);
    setSnapshot(next);
    const label =
      role === 'mute'
        ? t.ignored
        : role === 'vip'
          ? t.important
          : t.normal;
    flashNotice(`${label}: ${item.sender}`);
    const remaining = next.items.filter((i) => !i.acknowledged && i.shouldNotify);
    if (popupMode === 'alert' && remaining.length === 0) {
      window.setTimeout(() => dismissPopup(true), 450);
    }
  };

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      const next = await api.refreshNow();
      setSnapshot(next);
    } finally {
      setRefreshing(false);
    }
  };

  const handleSnooze = async (minutes: number | null, permanent = false) => {
    const next = await api.setSnooze(minutes, permanent);
    setSnapshot(next);
    setNowMs(Date.now());
    // Keep popup & messages visible on timed pause; only auto-dismiss on permanent off in alert mode
    if (popupMode === 'alert' && permanent) {
      window.setTimeout(() => dismissPopup(), 750);
    }
  };

  const toggleGroup = (messenger: MessengerId) => {
    setExpandedMessengers((prev) => ({
      ...prev,
      [messenger]: !effectiveExpanded(messenger),
    }));
  };

  const heroColor = heroItem
    ? heroItem.isVip
      ? 'var(--p-vip)'
      : CALM_MESSENGER_COLORS[heroItem.messenger]
    : 'var(--p-accent)';
  const totalUnread = snapshot?.summary.totalUnread ?? activeItems.length;
  const hasVipAny = (snapshot?.summary.vipUnread ?? 0) > 0;
  const aiStatus = snapshot?.aiStatus;
  const aiHotkey = snapshot?.config.ai?.hotkey ?? 'Ctrl+Alt+Shift+Enter';

  return (
    <div
      ref={containerRef}
      className="p-shell"
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
    >
      <div
        key={animKey}
        className={`p-window ${closing ? 'p-exit' : 'p-enter'}`}
      >
        {/* Subtle 3s auto-hide progress line (Normal contacts in alert mode only) */}
        {autoHideMs !== null && heroItem && (
          <div className="p-progress-track">
            <div
              className={`p-progress-fill ${hovered || anyExpanded ? 'p-progress-paused' : ''}`}
              style={{
                background: heroColor,
                animationDuration: `${autoHideMs}ms`,
              }}
            />
          </div>
        )}

        {/* Group 1: Minimal Header */}
        <header className="p-header">
          <div className="p-header-left">
            <span className="p-brand">O!o!</span>
            {totalUnread > 0 && (
              <span className={`p-counter ${hasVipAny ? 'p-counter-vip' : ''}`}>
                {totalUnread}
              </span>
            )}
            {aiStatus && (
              <button
                type="button"
                className={`p-ai-pill p-ai-${aiStatus.state}`}
                title={`${t.ai} · ${aiStatus.detail}${aiStatus.enabled ? ` (${aiHotkey})` : ''}`}
                onClick={() => {
                  if (aiStatus.enabled) {
                    void api.openComposerNow();
                  }
                }}
              >
                <span className={`p-ai-dot p-ai-dot-${aiStatus.state}`} />
                <span className="p-ai-text">
                  {aiStatus.state === 'ready'
                    ? aiStatus.model || aiStatus.providerLabel
                    : aiStatus.detail}
                </span>
              </button>
            )}
          </div>

          <div className="p-icon-group">
            {totalUnread > 0 && (
              <button
                type="button"
                className="p-icon-btn"
                title={t.markAllRead}
                onClick={() => void handleAcknowledgeAll()}
              >
                <CheckCheck size={13} />
              </button>
            )}
            <button
              type="button"
              className="p-icon-btn"
              title={t.refresh}
              onClick={() => void handleRefresh()}
            >
              <RefreshCw size={12} className={refreshing ? 'spin' : ''} />
            </button>
            <button
              type="button"
              className="p-icon-btn"
              title={t.close}
              onClick={() => dismissPopup(true)}
            >
              <X size={13} />
            </button>
          </div>
        </header>

        {notice && <div className="p-notice">{notice}</div>}

        {/* Group 2A: Fresh Incoming Alert Hero (only in alert mode) */}
        {popupMode === 'alert' && heroItem && (
          <section className="p-section">
            <div className="p-hero" style={{ borderLeftColor: heroColor }}>
              <div className="p-hero-head">
                <button
                  type="button"
                  className="p-hero-identity"
                  title={t.openMessenger}
                  onClick={() => void handleOpenMessenger(heroItem.messenger)}
                >
                  <MessengerIcon id={heroItem.messenger} size={14} className="p-m-icon" />
                  <span className="p-sender">
                    {heroItem.isVip && <Star size={11} className="p-vip-icon" />}
                    {heroItem.sender}
                  </span>
                  {heroItem.count > 1 && <span className="p-qty">×{heroItem.count}</span>}
                  <span className="p-time">{formatRelativeTime(heroItem.timestamp, lang)}</span>
                </button>

                <div className="p-icon-group">
                  <button
                    type="button"
                    className={`p-icon-btn p-icon-vip ${heroItem.isVip ? 'p-icon-vip-active' : ''}`}
                    title={t.important}
                    onClick={() => void handleSetSenderRole(heroItem, 'vip')}
                  >
                    <Star size={12} />
                  </button>
                  <button
                    type="button"
                    className={`p-icon-btn p-icon-normal ${heroItem.isNormal ? 'p-icon-normal-active' : ''}`}
                    title={t.normal}
                    onClick={() => void handleSetSenderRole(heroItem, 'normal')}
                  >
                    <UserCheck size={12} />
                  </button>
                  <button
                    type="button"
                    className="p-icon-btn p-icon-mute"
                    title={t.ignore}
                    onClick={() => void handleSetSenderRole(heroItem, 'mute')}
                  >
                    <VolumeX size={12} />
                  </button>
                  <span className="p-btn-sep" />
                  <button
                    type="button"
                    className="p-icon-btn p-icon-open"
                    title={t.open}
                    onClick={() => void handleOpenMessenger(heroItem.messenger)}
                  >
                    <ExternalLink size={12} />
                  </button>
                  <button
                    type="button"
                    className="p-icon-btn p-icon-read"
                    title={t.markRead}
                    onClick={() => void handleAcknowledge(heroItem)}
                  >
                    <Check size={12} />
                  </button>
                </div>
              </div>

              <button
                type="button"
                className="p-hero-body"
                title={t.openMessenger}
                onClick={() => void handleOpenMessenger(heroItem.messenger)}
              >
                {hidePreview ? (
                  <span className="p-preview-hidden">
                    <EyeOff size={11} />
                    {t.previewHidden}
                  </span>
                ) : (
                  <span className="p-preview">{heroItem.preview || t.newMessage}</span>
                )}
              </button>
            </div>
          </section>
        )}

        {/* Group 2B: Unread Messages Grouped by Messenger */}
        {showGroupsSection ? (
          <section className="p-groups-wrap">
            {messengerGroups.map((group) => {
              const meta = MESSENGER_META[group.messenger] ?? MESSENGER_META.custom;
              const expanded = effectiveExpanded(group.messenger);
              return (
                <div key={group.messenger} className="p-group">
                  <div className="p-group-row">
                    <button
                      type="button"
                      className="p-group-btn"
                      onClick={() => toggleGroup(group.messenger)}
                    >
                      <MessengerIcon id={group.messenger} size={14} className="p-m-icon" />
                      <span className="p-group-name">{group.messenger === 'custom' ? t.bridge : meta.name}</span>
                      {group.hasVip && <Star size={10} className="p-vip-icon" />}
                      <span className="p-group-count">{group.totalCount}</span>
                      <ChevronDown
                        size={12}
                        className={`p-chev ${expanded ? 'p-chev-open' : ''}`}
                      />
                    </button>
                    <button
                      type="button"
                      className="p-icon-btn p-group-open"
                      title={t.open}
                      onClick={() => void handleOpenMessenger(group.messenger)}
                    >
                      <ExternalLink size={11} />
                    </button>
                  </div>

                  {expanded && (
                    <div className="p-items">
                      {group.items.map((item) => (
                        <div
                          key={item.id}
                          className={`p-item ${item.isVip ? 'p-item-vip' : ''}`}
                        >
                          <button
                            type="button"
                            className="p-item-main"
                            title={t.openMessenger}
                            onClick={() => void handleOpenMessenger(item.messenger)}
                          >
                            <div className="p-item-top">
                              <span className="p-item-sender">
                                {item.isVip && <Star size={10} className="p-vip-icon" />}
                                {item.sender}
                                {item.count > 1 && <span className="p-qty">×{item.count}</span>}
                              </span>
                              <span className="p-time">
                                {formatRelativeTime(item.timestamp, lang)}
                              </span>
                            </div>
                            {hidePreview ? (
                              <span className="p-item-preview p-preview-hidden">
                                <EyeOff size={10} />
                                {t.previewHidden}
                              </span>
                            ) : item.preview ? (
                              <span className="p-item-preview">{item.preview}</span>
                            ) : null}
                          </button>

                          <div className="p-icon-group">
                            <button
                              type="button"
                              className={`p-icon-btn p-icon-vip ${item.isVip ? 'p-icon-vip-active' : ''}`}
                              title={t.important}
                              onClick={() => void handleSetSenderRole(item, 'vip')}
                            >
                              <Star size={11} />
                            </button>
                            <button
                              type="button"
                              className={`p-icon-btn p-icon-normal ${item.isNormal ? 'p-icon-normal-active' : ''}`}
                              title={t.normal}
                              onClick={() => void handleSetSenderRole(item, 'normal')}
                            >
                              <UserCheck size={11} />
                            </button>
                            <button
                              type="button"
                              className="p-icon-btn p-icon-mute"
                              title={t.ignore}
                              onClick={() => void handleSetSenderRole(item, 'mute')}
                            >
                              <VolumeX size={11} />
                            </button>
                            <button
                              type="button"
                              className="p-icon-btn p-icon-read"
                              title={t.markRead}
                              onClick={() => void handleAcknowledge(item)}
                            >
                              <Check size={11} />
                            </button>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
          </section>
        ) : (
          popupMode === 'panel' && (
            <div className="p-empty">
              <Check size={13} />
              <span>{t.quiet}</span>
            </div>
          )
        )}

        {/* Group 3: Notification Pause / Resume Bar (timed countdown + permanent off) */}
        <footer className="p-footer">
          {isPaused ? (
            <div className="p-pause-active">
              <div className="p-pause-status">
                {permanentlyPaused ? (
                  <>
                    <BellOff size={12} className="p-pause-icon" />
                    <InfinityIcon size={13} className="p-pause-icon" />
                  </>
                ) : (
                  <>
                    <Clock size={12} className="p-pause-icon" />
                    <span className="p-countdown">{formatCountdown(timedRemainingMs)}</span>
                  </>
                )}
              </div>

              <div className="p-icon-group">
                {!permanentlyPaused && (
                  <button
                    type="button"
                    className="p-seg-btn"
                    title={t.pausePermanent}
                    onClick={() => void handleSnooze(null, true)}
                  >
                    <InfinityIcon size={12} />
                  </button>
                )}
                <button
                  type="button"
                  className="p-resume-btn"
                  title={t.resume}
                  onClick={() => void handleSnooze(null, false)}
                >
                  <Bell size={12} />
                </button>
              </div>
            </div>
          ) : (
            <div className="p-pause-bar">
              <BellOff size={12} className="p-muted-icon" />
              <div className="p-seg-group">
                {SNOOZE_PRESETS.map((preset) => (
                  <button
                    key={preset.mins}
                    type="button"
                    className="p-seg-btn"
                    title={`${t.pause} ${formatShortRemaining(preset.mins * 60_000, lang)}`}
                    onClick={() => void handleSnooze(preset.mins, false)}
                  >
                    {formatShortRemaining(preset.mins * 60_000, lang)}
                  </button>
                ))}
                <span className="p-seg-sep" />
                <button
                  type="button"
                  className="p-seg-btn p-seg-perm"
                  title={t.pausePermanent}
                  onClick={() => void handleSnooze(null, true)}
                >
                  <InfinityIcon size={12} />
                </button>
              </div>
            </div>
          )}
        </footer>
      </div>
    </div>
  );
}
