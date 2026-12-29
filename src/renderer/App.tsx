import { useCallback, useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  Info,
  Bell,
  BellOff,
  Clock,
  Inbox,
  Infinity as InfinityIcon,
  Radio,
  RefreshCw,
  SlidersHorizontal,
  Sparkles,
  Users,
} from 'lucide-react';
import { getTranslations, languageOf, formatShortRemaining } from '@shared/i18n';
import type {
  AiConfig,
  AppStateSnapshot,
  ContactRule,
  ContactRuleRole,
  FilterMode,
  LlmProviderKind,
  MessengerId,
  MessengerSettings,
  NotificationPreferences,
  PrimaryMessengerId,
  UnreadItem,
  WebhookConfig,
} from '@shared/types';
import * as api from './api/tauriClient';
import { playAlertSound } from './audio/soundSynth';
import { AboutDialog } from './components/AboutDialog';
import { InboxTab } from './components/InboxTab';
import { ContactsTab } from './components/ContactsTab';
import { MessengersTab } from './components/MessengersTab';
import { AiTab } from './components/AiTab';
import { SettingsTab } from './components/SettingsTab';

type TabId = 'inbox' | 'contacts' | 'messengers' | 'ai' | 'settings';

export function App({ aboutOnly = false }: { aboutOnly?: boolean }) {
  const [snapshot, setSnapshot] = useState<AppStateSnapshot | null>(null);
  const [startupError, setStartupError] = useState<string | null>(null);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [tab, setTab] = useState<TabId>('inbox');
  const [refreshing, setRefreshing] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [snoozeMenuOpen, setSnoozeMenuOpen] = useState(false);

  useEffect(() => {
    let mounted = true;
    let unlistenState: (() => void) | undefined;
    let unlistenAlert: (() => void) | undefined;

    async function init() {
      try {
        const initial = await api.getState();
        if (mounted) setSnapshot(initial);
      } catch (err) {
        if (mounted) setStartupError(String(err));
      }

      if (mounted && api.isTauriRuntime()) {
        unlistenState = await api.subscribeState((next) => {
          if (mounted) setSnapshot(next);
        });
        if (!mounted) return unlistenState();
        // Only the settings webview owns notification playback.
        if (aboutOnly) return;
        unlistenAlert = await api.subscribeAlert((alert) => {
          if (mounted) playAlertSound(alert.soundId, alert.volume);
        });
        if (!mounted) unlistenAlert();
      }
    }

    void init();

    return () => {
      mounted = false;
      unlistenState?.();
      unlistenAlert?.();
    };
  }, [aboutOnly]);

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

  const runAction = useCallback(async (fn: () => Promise<AppStateSnapshot>) => {
    try {
      setErrorBanner(null);
      const next = await fn();
      setSnapshot(next);
      return true;
    } catch (err) {
      setErrorBanner(String(err));
      return false;
    }
  }, []);

  const handleUpdatePrefs = useCallback(
    (preferences: NotificationPreferences) => {
      void runAction(() => api.updatePreferences(preferences));
    },
    [runAction]
  );

  const handleChangeFilterMode = useCallback(
    (filterMode: FilterMode) => {
      if (!snapshot) return;
      void runAction(() =>
        api.updatePreferences({ ...snapshot.config.preferences, filterMode })
      );
    },
    [snapshot, runAction]
  );

  const handleUpsertRule = useCallback(
    (rule: ContactRule) => {
      void runAction(() => api.upsertRule(rule));
    },
    [runAction]
  );

  const handleDeleteRule = useCallback(
    (ruleId: string) => {
      void runAction(() => api.deleteRule(ruleId));
    },
    [runAction]
  );

  const handleDeleteRules = useCallback(
    (ruleIds: string[]) => {
      void runAction(() => api.deleteRules(ruleIds));
    },
    [runAction]
  );

  const handleMoveRulesRole = useCallback(
    (ruleIds: string[], role: ContactRuleRole) => {
      void runAction(() => api.moveRulesRole(ruleIds, role));
    },
    [runAction]
  );

  const handleQuickVip = useCallback(
    (item: UnreadItem) => {
      void runAction(() => api.quickRule(item.sender, item.messenger, 'vip'));
    },
    [runAction]
  );

  const handleQuickNormal = useCallback(
    (item: UnreadItem) => {
      void runAction(() => api.quickRule(item.sender, item.messenger, 'normal'));
    },
    [runAction]
  );

  const handleQuickMute = useCallback(
    (item: UnreadItem) => {
      void runAction(() => api.quickRule(item.sender, item.messenger, 'mute'));
    },
    [runAction]
  );

  const handleUpdateMessenger = useCallback(
    (id: PrimaryMessengerId, settings: MessengerSettings) => {
      void runAction(() => api.updateMessengerSettings(id, settings));
    },
    [runAction]
  );

  const handleSaveSecret = useCallback(
    async (id: PrimaryMessengerId, secret: string) => {
      return runAction(() => api.saveMessengerSecret(id, secret));
    },
    [runAction]
  );

  const handleUpdateWebhook = useCallback(
    (webhook: WebhookConfig) => {
      void runAction(() => api.updateWebhookConfig(webhook));
    },
    [runAction]
  );

  const handleUpdateAi = useCallback(
    (ai: AiConfig) => {
      return runAction(() => api.updateAiConfig(ai));
    },
    [runAction]
  );

  const handleSaveAiSecret = useCallback(
    async (provider: LlmProviderKind, secret: string) => {
      return runAction(() => api.saveAiSecret(provider, secret));
    },
    [runAction]
  );

  const handleRefresh = useCallback(async () => {
    setRefreshing(true);
    try {
      await runAction(() => api.refreshNow());
    } finally {
      setRefreshing(false);
    }
  }, [runAction]);

  const handleSnooze = useCallback(
    (minutes: number | null, permanent = false) => {
      setSnoozeMenuOpen(false);
      void runAction(() => api.setSnooze(minutes, permanent));
    },
    [runAction]
  );

  const handleOpenMessenger = useCallback(async (messenger: MessengerId) => {
    try {
      setErrorBanner(null);
      await api.openMessenger(messenger);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, []);

  if (!snapshot) {
    return (
      <div className="app-loading">
        <div className="loading-title">O!o!</div>
        {startupError && <div className="error-banner">{startupError}</div>}
      </div>
    );
  }

  const lang = languageOf(snapshot.config.preferences.language);
  const t = getTranslations(lang);
  if (aboutOnly) {
    return <AboutDialog t={t} version={snapshot.appVersion} standalone
      onClose={() => void getCurrentWindow().close()} />;
  }
  const prefs = snapshot.config.preferences;
  const isPermPaused = prefs.notificationsPaused;
  const timedMs =
    !isPermPaused && prefs.snoozeUntil && prefs.snoozeUntil > Date.now()
      ? prefs.snoozeUntil - Date.now()
      : 0;
  const isSnoozed = isPermPaused || timedMs > 0;

  return (
    <div className="app-shell">
      {/* Compact minimal header */}
      <header className="app-header">
        <div className="brand-block">
          <span className="brand-name">O!o!</span>
          <span className={`brand-dot brand-dot-${snapshot.trayStatus}`} />
          {isSnoozed ? (
            <span className="header-pill header-pill-warn">
              {isPermPaused ? (
                <>
                  <BellOff size={11} />
                  <InfinityIcon size={11} />
                </>
              ) : (
                <>
                  <Clock size={11} />
                  {formatShortRemaining(timedMs, lang)}
                </>
              )}
            </span>
          ) : snapshot.summary.totalUnread > 0 ? (
            <span
              className={`header-pill ${
                snapshot.summary.vipUnread > 0 ? 'header-pill-vip' : ''
              }`}
            >
              {snapshot.summary.totalUnread}
            </span>
          ) : null}
        </div>

        <div className="header-controls">
          <button type="button" className="icon-btn" title={t.about} aria-label={t.about} onClick={() => setAboutOpen(true)}>
            <Info size={14} />
          </button>
          <div className="snooze-wrap">
            {isSnoozed ? (
              <button
                type="button"
                className="icon-btn icon-btn-ok"
                title={t.resume}
                onClick={() => handleSnooze(null, false)}
              >
                <Bell size={14} />
              </button>
            ) : (
              <>
                <button
                  type="button"
                  className="icon-btn"
                  title={t.pause}
                  onClick={() => setSnoozeMenuOpen((v) => !v)}
                >
                  <BellOff size={14} />
                </button>
                {snoozeMenuOpen && (
                  <div className="dropdown-menu">
                    <button type="button" onClick={() => handleSnooze(15)}>
                      {t.quarterHour}
                    </button>
                    <button type="button" onClick={() => handleSnooze(30)}>
                      {t.halfHour}
                    </button>
                    <button type="button" onClick={() => handleSnooze(60)}>
                      {t.hour}
                    </button>
                    <button type="button" onClick={() => handleSnooze(240)}>
                      {t.fourHours}
                    </button>
                    <div className="dropdown-sep" />
                    <button
                      type="button"
                      className="dropdown-danger"
                      onClick={() => handleSnooze(null, true)}
                    >
                      {t.pausePermanent}
                    </button>
                  </div>
                )}
              </>
            )}
          </div>

          <button
            type="button"
            className="icon-btn"
            title={t.refresh}
            onClick={() => void handleRefresh()}
          >
            <RefreshCw size={14} className={refreshing ? 'spin' : ''} />
          </button>
        </div>
      </header>

      {/* Clean navigation tabs */}
      <nav className="tab-nav">
        <button
          type="button"
          className={`tab-btn ${tab === 'inbox' ? 'tab-btn-active' : ''}`}
          onClick={() => setTab('inbox')}
        >
          <Inbox size={13} />
          <span>{t.inbox}</span>
          {snapshot.summary.totalUnread > 0 && (
            <span
              className={`nav-badge ${
                snapshot.summary.vipUnread > 0 ? 'nav-badge-vip' : ''
              }`}
            >
              {snapshot.summary.totalUnread}
            </span>
          )}
        </button>

        <button
          type="button"
          className={`tab-btn ${tab === 'contacts' ? 'tab-btn-active' : ''}`}
          onClick={() => setTab('contacts')}
        >
          <Users size={13} />
          <span>{t.contacts}</span>
          {snapshot.config.rules.length > 0 && (
            <span className="nav-badge">{snapshot.config.rules.length}</span>
          )}
        </button>

        <button
          type="button"
          className={`tab-btn ${tab === 'messengers' ? 'tab-btn-active' : ''}`}
          onClick={() => setTab('messengers')}
        >
          <Radio size={13} />
          <span>{t.services}</span>
        </button>

        <button
          type="button"
          className={`tab-btn ${tab === 'ai' ? 'tab-btn-active' : ''}`}
          onClick={() => setTab('ai')}
        >
          <Sparkles size={13} />
          <span>{t.ai}</span>
        </button>

        <button
          type="button"
          className={`tab-btn ${tab === 'settings' ? 'tab-btn-active' : ''}`}
          onClick={() => setTab('settings')}
        >
          <SlidersHorizontal size={13} />
          <span>{t.general}</span>
        </button>
      </nav>

      {errorBanner && (
        <div className="error-banner" onClick={() => setErrorBanner(null)}>
          {errorBanner}
        </div>
      )}

      {/* Main Content */}
      <main className="app-content">
        {tab === 'inbox' && (
          <InboxTab
            snapshot={snapshot}
            onAcknowledge={(id) => void runAction(() => api.acknowledgeItem(id))}
            onAcknowledgeAll={() => void runAction(() => api.acknowledgeAll())}
            onOpenMessenger={(m) => void handleOpenMessenger(m)}
            onQuickVip={handleQuickVip}
            onQuickNormal={handleQuickNormal}
            onQuickMute={handleQuickMute}
            onTestAlert={(vip) => void runAction(() => api.triggerTestAlert(vip))}
          />
        )}

        {tab === 'contacts' && (
          <ContactsTab
            snapshot={snapshot}
            onChangeFilterMode={handleChangeFilterMode}
            onUpsertRule={handleUpsertRule}
            onDeleteRule={handleDeleteRule}
            onDeleteRules={handleDeleteRules}
            onMoveRulesRole={handleMoveRulesRole}
          />
        )}

        {tab === 'messengers' && (
          <MessengersTab
            snapshot={snapshot}
            onUpdateMessenger={handleUpdateMessenger}
            onSaveSecret={handleSaveSecret}
            onTestConnection={(id, secretOverride) =>
              api.testMessengerConnection(id, secretOverride)
            }
            onUpdateWebhook={handleUpdateWebhook}
            onRegenerateWebhookToken={() =>
              void runAction(() => api.regenerateWebhookToken())
            }
          />
        )}

        {tab === 'ai' && (
          <AiTab
            ai={snapshot.config.ai}
            lang={lang}
            onUpdateAi={handleUpdateAi}
            onSaveAiSecret={handleSaveAiSecret}
          />
        )}

        {tab === 'settings' && (
          <SettingsTab
            prefs={snapshot.config.preferences}
            onChange={handleUpdatePrefs}
          />
        )}
      </main>
      {aboutOpen && <AboutDialog t={t} version={snapshot.appVersion} onClose={() => setAboutOpen(false)} />}
    </div>
  );
}
