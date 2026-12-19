import { useState } from 'react';
import {
  Check,
  CheckCircle2,
  ChevronDown,
  Copy,
  KeyRound,
  Play,
  RefreshCw,
  Volume2,
  Wifi,
  XCircle,
} from 'lucide-react';
import { getTranslations, languageOf, SOUND_OPTIONS } from '@shared/i18n';
import {
  MESSENGER_META,
  PRIMARY_MESSENGERS,
  type AppStateSnapshot,
  type MessengerSettings,
  type PrimaryMessengerId,
  type ProTestResult,
  type ProviderMode,
  type SoundId,
  type WebhookConfig,
} from '@shared/types';
import { playAlertSound } from '@renderer/audio/soundSynth';
import { MessengerIcon } from './MessengerIcon';

interface MessengersTabProps {
  snapshot: AppStateSnapshot;
  onUpdateMessenger: (id: PrimaryMessengerId, settings: MessengerSettings) => void;
  onSaveSecret: (id: PrimaryMessengerId, secret: string) => Promise<boolean>;
  onTestConnection: (id: PrimaryMessengerId, secretOverride?: string) => Promise<ProTestResult>;
  onUpdateWebhook: (webhook: WebhookConfig) => void;
  onRegenerateWebhookToken: () => void;
}

export function MessengersTab({
  snapshot,
  onUpdateMessenger,
  onSaveSecret,
  onTestConnection,
  onUpdateWebhook,
  onRegenerateWebhookToken,
}: MessengersTabProps) {
  const lang = languageOf(snapshot.config.preferences.language);
  const t = getTranslations(lang);

  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [secretInputs, setSecretInputs] = useState<Partial<Record<PrimaryMessengerId, string>>>({});
  const [testingId, setTestingId] = useState<PrimaryMessengerId | null>(null);
  const [testResults, setTestResults] = useState<Partial<Record<PrimaryMessengerId, ProTestResult>>>({});
  const [savedNotice, setSavedNotice] = useState<PrimaryMessengerId | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const copyText = (key: string, text: string) => {
    void navigator.clipboard.writeText(text);
    setCopiedKey(key);
    setTimeout(() => setCopiedKey(null), 1500);
  };

  const handleSaveSecret = async (id: PrimaryMessengerId) => {
    const val = secretInputs[id] ?? '';
    if (!await onSaveSecret(id, val)) return;
    setSecretInputs((prev) => ({ ...prev, [id]: '' }));
    setSavedNotice(id);
    setTimeout(() => setSavedNotice(null), 1800);
  };

  const handleTest = async (id: PrimaryMessengerId) => {
    setTestingId(id);
    try {
      const res = await onTestConnection(id, secretInputs[id]);
      setTestResults((prev) => ({ ...prev, [id]: res }));
    } catch (error) {
      setTestResults((prev) => ({ ...prev, [id]: { ok: false, message: String(error) } }));
    } finally {
      setTestingId(null);
    }
  };

  const modeShortLabel = (mode: ProviderMode) => {
    if (mode === 'auto') return t.auto;
    if (mode === 'pro') return 'API';
    return t.both;
  };

  const webhook = snapshot.config.webhook;
  const webhookOpen = expandedId === 'webhook';
  const webhookUrl = `http://127.0.0.1:${webhook.port}/api/event`;
  const sampleCurl = `curl -X POST http://<PC-IP>:${webhook.port}/api/event -H "Authorization: Bearer ${webhook.token}" -H "Content-Type: application/json" -d '{"messenger":"viber","sender":"Anna","preview":"Hi!"}'`;

  return (
    <div className="tab-stack">
      {/* Grouped collapsible services list */}
      <section className="panel panel-flush">
        {PRIMARY_MESSENGERS.map((id) => {
          const meta = MESSENGER_META[id];
          const cfg = snapshot.config.messengers[id];
          const health = snapshot.providerHealth[id];
          const isOpen = expandedId === id;
          const showPro = cfg.mode === 'pro' || cfg.mode === 'hybrid';
          const testRes = testResults[id];

          const statusDotClass =
            health?.status === 'active'
              ? 'dot-ok'
              : health?.status === 'error'
                ? 'dot-err'
                : health?.status === 'warning'
                  ? 'dot-warn'
                  : 'dot-muted';

          const setMode = (mode: ProviderMode) => {
            onUpdateMessenger(id, { ...cfg, mode });
          };

          return (
            <div
              key={id}
              className={`svc-item ${!cfg.enabled ? 'svc-item-off' : ''}`}
            >
              <div className="svc-row">
                <button
                  type="button"
                  className="svc-toggle"
                  onClick={() => setExpandedId(isOpen ? null : id)}
                >
                  <MessengerIcon id={id} size={16} className="shrink-0" />
                  <div className="svc-meta">
                    <div className="svc-name-line">
                      <span className="svc-name">{meta.name}</span>
                      <span className="svc-mode-tag">{modeShortLabel(cfg.mode)}</span>
                    </div>
                    <div className="svc-status-line">
                      <span className={`s-dot ${statusDotClass}`} />
                      <span className="svc-status-text">{health?.message ?? '—'}</span>
                    </div>
                  </div>
                  <ChevronDown
                    size={13}
                    className={`svc-chev ${isOpen ? 'svc-chev-open' : ''}`}
                  />
                </button>

                <label className="switch switch-sm svc-switch">
                  <input
                    type="checkbox"
                    checked={cfg.enabled}
                    onChange={(e) =>
                      onUpdateMessenger(id, { ...cfg, enabled: e.target.checked })
                    }
                  />
                  <span className="switch-track" />
                </label>
              </div>

              {isOpen && (
                <div className="svc-drawer">
                  {health?.lastError && (
                    <div className="error-inline">{health.lastError}</div>
                  )}

                  {id === 'telegram' && cfg.mode !== 'pro' && (
                    <div className="panel-hint">
                      {t.telegramHint}
                    </div>
                  )}

                  {id === 'viber' && (
                    <div className="panel-hint">
                      {t.viberHint}
                    </div>
                  )}

                  {id === 'gmail' && cfg.mode === 'auto' && (
                    <div className="panel-hint">
                      {t.gmailHint}
                    </div>
                  )}

                  {/* Mode selector */}
                  {id === 'whatsapp' || id === 'viber' ? (
                    <div className="panel-hint">{t.bridgeHint}</div>
                  ) : (
                    <div className="segmented segmented-full">
                      <button
                        type="button"
                        className={`seg-btn ${cfg.mode === 'auto' ? 'seg-active' : ''}`}
                        onClick={() => setMode('auto')}
                      >
                        {t.autoOS}
                      </button>
                      <button
                        type="button"
                        className={`seg-btn ${cfg.mode === 'pro' ? 'seg-active' : ''}`}
                        onClick={() => setMode('pro')}
                      >
                        API
                      </button>
                      <button
                        type="button"
                        className={`seg-btn ${cfg.mode === 'hybrid' ? 'seg-active' : ''}`}
                        onClick={() => setMode('hybrid')}
                      >
                        {t.both}
                      </button>
                    </div>
                  )}

                  {/* Per-messenger sound */}
                  <div className="form-row">
                    <span className="inline-icon-label" title={t.customSound}>
                      <Volume2 size={13} />
                    </span>
                    <select
                      className="select"
                      value={cfg.customSound ?? ''}
                      onChange={(e) => {
                        const val = e.target.value as SoundId | '';
                        onUpdateMessenger(id, {
                          ...cfg,
                          customSound: val ? val : undefined,
                        });
                        if (val) {
                          playAlertSound(val, snapshot.config.preferences.volume);
                        }
                      }}
                    >
                      <option value="">{t.defaultSound}</option>
                      {SOUND_OPTIONS.map((opt) => (
                        <option key={opt.id} value={opt.id}>
                          {t[opt.id]}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      className="icon-btn"
                      title={t.play}
                      onClick={() =>
                        playAlertSound(
                          cfg.customSound ?? snapshot.config.preferences.soundId,
                          snapshot.config.preferences.volume
                        )
                      }
                    >
                      <Play size={12} />
                    </button>
                  </div>

                  {/* Pro API credentials */}
                  {showPro && (
                    <div className="pro-box">
                      {id === 'gmail' && cfg.gmail && (
                        <>
                          <select
                            className="select"
                            value={cfg.gmail.protocol}
                            onChange={(e) =>
                              onUpdateMessenger('gmail', {
                                ...cfg,
                                gmail: {
                                  ...cfg.gmail!,
                                  protocol: e.target.value as 'imap' | 'oauth_token',
                                },
                              })
                            }
                          >
                            <option value="imap">IMAP + {t.appPassword}</option>
                            <option value="oauth_token">Gmail REST API (OAuth2)</option>
                          </select>

                          {cfg.gmail.protocol === 'imap' && (
                            <div className="form-row">
                              <input
                                type="email"
                                className="input"
                                placeholder="you@gmail.com"
                                value={cfg.gmail.email}
                                onChange={(e) =>
                                  onUpdateMessenger('gmail', {
                                    ...cfg,
                                    gmail: { ...cfg.gmail!, email: e.target.value },
                                  })
                                }
                              />
                              <input
                                type="text"
                                className="input input-sm"
                                value={cfg.gmail.folder}
                                title={t.folder}
                                onChange={(e) =>
                                  onUpdateMessenger('gmail', {
                                    ...cfg,
                                    gmail: { ...cfg.gmail!, folder: e.target.value },
                                  })
                                }
                              />
                            </div>
                          )}

                          <div className="field-col">
                            <span className="field-label">
                              <KeyRound size={11} />
                              {cfg.gmail.protocol === 'imap'
                                ? t.appPassword
                                : 'OAuth2 · ' + t.token}
                              {cfg.gmail.hasSecret && (
                                <span className="saved-pill">✓</span>
                              )}
                            </span>
                            <input
                              type="password"
                              className="input"
                              placeholder={
                                cfg.gmail.hasSecret ? '••••••••' : 'xxxx xxxx xxxx xxxx'
                              }
                              value={secretInputs.gmail ?? ''}
                              onChange={(e) =>
                                setSecretInputs((p) => ({ ...p, gmail: e.target.value }))
                              }
                            />
                          </div>
                        </>
                      )}

                      {id === 'telegram' && cfg.telegram && (
                        <>
                          <div className="field-col">
                            <span className="field-label">
                              <KeyRound size={11} /> Telegram Bot · {t.token}
                              {cfg.telegram.hasSecret && <span className="saved-pill">✓</span>}
                            </span>
                            <input
                              type="password"
                              className="input"
                              placeholder="123456:ABC-DEF..."
                              value={secretInputs.telegram ?? ''}
                              onChange={(e) =>
                                setSecretInputs((p) => ({ ...p, telegram: e.target.value }))
                              }
                            />
                          </div>
                          <input
                            type="text"
                            className="input"
                            placeholder={
                              t.chatFilter
                            }
                            value={cfg.telegram.chatFilter}
                            onChange={(e) =>
                              onUpdateMessenger('telegram', {
                                ...cfg,
                                telegram: { ...cfg.telegram!, chatFilter: e.target.value },
                              })
                            }
                          />
                        </>
                      )}

                      {id === 'teams' && cfg.teams && (
                        <div className="field-col">
                          <span className="field-label">
                            <KeyRound size={11} /> Graph · {t.token} (Chat.Read)
                            {cfg.teams.hasSecret && <span className="saved-pill">✓</span>}
                          </span>
                          <input
                            type="password"
                            className="input"
                            placeholder="eyJ0eXAiOiJKV1Qi..."
                            value={secretInputs.teams ?? ''}
                            onChange={(e) =>
                              setSecretInputs((p) => ({ ...p, teams: e.target.value }))
                            }
                          />
                        </div>
                      )}



                      {(id === 'gmail' || id === 'telegram' || id === 'teams') && (
                        <div className="form-row">
                          <button
                            type="button"
                            className="btn btn-primary btn-xs"
                            disabled={!(secretInputs[id] ?? '').trim()}
                            onClick={() => void handleSaveSecret(id)}
                          >
                            {savedNotice === id ? t.saved : t.save}
                          </button>
                          <button
                            type="button"
                            className="btn btn-secondary btn-xs"
                            disabled={testingId === id}
                            onClick={() => void handleTest(id)}
                          >
                            <Wifi size={11} />
                            {testingId === id ? '…' : t.test}
                          </button>
                        </div>
                      )}

                      {testRes && (
                        <div
                          className={`test-result ${
                            testRes.ok ? 'test-result-ok' : 'test-result-err'
                          }`}
                        >
                          {testRes.ok ? <CheckCircle2 size={13} /> : <XCircle size={13} />}
                          <span>{testRes.message}</span>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </section>

      {/* Collapsible Webhook / Mobile Bridge card */}
      <section className="panel panel-flush">
        <div className={`svc-item ${!webhook.enabled ? 'svc-item-off' : ''}`}>
          <div className="svc-row">
            <button
              type="button"
              className="svc-toggle"
              onClick={() => setExpandedId(webhookOpen ? null : 'webhook')}
            >
              <MessengerIcon id="custom" size={16} className="shrink-0" />
              <div className="svc-meta">
                <div className="svc-name-line">
                  <span className="svc-name">
                    {t.bridge}
                  </span>
                  {webhook.enabled && (
                    <span className="svc-mode-tag">:{webhook.port}</span>
                  )}
                </div>
                <div className="svc-status-line">
                  <span className={`s-dot ${webhook.enabled ? 'dot-ok' : 'dot-muted'}`} />
                  <span className="svc-status-text">
                    {webhook.enabled
                      ? `POST /api/event (:${webhook.port})`
                      : t.receiver}
                  </span>
                </div>
              </div>
              <ChevronDown
                size={13}
                className={`svc-chev ${webhookOpen ? 'svc-chev-open' : ''}`}
              />
            </button>

            <label className="switch switch-sm svc-switch">
              <input
                type="checkbox"
                checked={webhook.enabled}
                onChange={(e) => {
                  const enabled = e.target.checked;
                  onUpdateWebhook({ ...webhook, enabled });
                  if (enabled) setExpandedId('webhook');
                }}
              />
              <span className="switch-track" />
            </label>
          </div>

          {webhookOpen && (
            <div className="svc-drawer">
              <p className="panel-hint">{t.webhookNote}</p>
              <div className="form-row">
                <input
                  type="number"
                  className="input input-sm"
                  min={1024}
                  max={65535}
                  title="Port"
                  key={webhook.port}
                  defaultValue={webhook.port}
                  onBlur={(e) => {
                    const p = Number(e.target.value);
                    if (Number.isInteger(p) && p >= 1024 && p <= 65535 && p !== webhook.port) {
                      onUpdateWebhook({ ...webhook, port: p });
                    }
                    e.target.value = String(webhook.port);
                  }}
                />
                <input type="text" className="input mono" readOnly value={webhookUrl} />
                <button
                  type="button"
                  className="icon-btn"
                  title={t.copy}
                  onClick={() => copyText('url', webhookUrl)}
                >
                  {copiedKey === 'url' ? <Check size={12} /> : <Copy size={12} />}
                </button>
              </div>

              <div className="form-row">
                <input
                  type="text"
                  className="input mono"
                  readOnly
                  title={t.token + " (Bearer)"}
                  value={webhook.token}
                />
                <button
                  type="button"
                  className="icon-btn"
                  title={t.copy}
                  onClick={() => copyText('token', webhook.token)}
                >
                  {copiedKey === 'token' ? <Check size={12} /> : <Copy size={12} />}
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  title={t.regenerate}
                  onClick={onRegenerateWebhookToken}
                >
                  <RefreshCw size={12} />
                </button>
              </div>

              <div className="code-snippet">
                <code>{sampleCurl}</code>
                <button
                  type="button"
                  className="icon-btn icon-btn-xs"
                  title={t.copy}
                  onClick={() => copyText('curl', sampleCurl)}
                >
                  {copiedKey === 'curl' ? <Check size={11} /> : <Copy size={11} />}
                </button>
              </div>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
