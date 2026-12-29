import { getTranslations } from '@shared/i18n';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Check,
  CheckCircle2,
  Cpu,
  Eye,
  KeyRound,
  Keyboard,
  RefreshCw,
  Sparkles,
  User,
  Wifi,
  XCircle,
} from 'lucide-react';
import { AI_LANGUAGES } from '@shared/languages';
import type {
  AiConfig,
  EnterBehavior,
  Language,
  LlmProviderKind,
  OcrMode,
  ProTestResult,
} from '@shared/types';
import * as api from '../api/tauriClient';

interface AiTabProps {
  ai: AiConfig;
  lang: Language;
  onUpdateAi: (next: AiConfig) => Promise<boolean>;
  onSaveAiSecret: (provider: LlmProviderKind, secret: string) => Promise<boolean>;
}

const DELAY_PRESETS = [250, 420, 650, 1000];

const PROVIDERS: { id: LlmProviderKind; label: string }[] = [
  { id: 'ollama', label: 'Ollama' },
  { id: 'openai_compatible', label: 'OpenAI' },
  { id: 'gemini', label: 'Gemini' },
  { id: 'anthropic', label: 'Claude' },
];

export function AiTab({ ai, lang, onUpdateAi, onSaveAiSecret }: AiTabProps) {
  const t = getTranslations(lang);
  const [hotkeyDraft, setHotkeyDraft] = useState(ai.hotkey);
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const [secretInput, setSecretInput] = useState('');
  const [savedNotice, setSavedNotice] = useState(false);

  const [ollamaModels, setOllamaModels] = useState<string[]>([]);
  const [loadingModels, setLoadingModels] = useState(false);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const modelsRequest = useRef(0);

  const [ocrLangs, setOcrLangs] = useState<string[]>([]);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<ProTestResult | null>(null);

  // Local state for "About me" profile fields (saved smoothly on blur / button)
  const [userTasks, setUserTasks] = useState(ai.userTasks ?? '');
  const [userStyle, setUserStyle] = useState(ai.userStyle ?? '');
  const [userInterests, setUserInterests] = useState(ai.userInterests ?? '');
  const [profileSaved, setProfileSaved] = useState(false);

  useEffect(() => {
    setHotkeyDraft(ai.hotkey);
  }, [ai.hotkey]);

  useEffect(() => {
    setUserTasks(ai.userTasks ?? '');
    setUserStyle(ai.userStyle ?? '');
    setUserInterests(ai.userInterests ?? '');
  }, [ai.userTasks, ai.userStyle, ai.userInterests]);

  const profileDirty =
    userTasks !== (ai.userTasks ?? '') ||
    userStyle !== (ai.userStyle ?? '') ||
    userInterests !== (ai.userInterests ?? '');

  const saveProfile = async () => {
    if (!profileDirty) return;
    const saved = await onUpdateAi({
      ...ai,
      userTasks: userTasks.trim(),
      userStyle: userStyle.trim(),
      userInterests: userInterests.trim(),
    });
    if (!saved) return;
    setProfileSaved(true);
    window.setTimeout(() => setProfileSaved(false), 1600);
  };

  useEffect(() => {
    setSecretInput('');
    setTestResult(null);
  }, [ai.provider]);

  useEffect(() => {
    if (!api.isTauriRuntime()) return;
    void api.listOcrLanguages().then(setOcrLangs).catch(() => {});
  }, []);

  const loadOllamaModels = useCallback(async (url: string) => {
    if (!api.isTauriRuntime()) return;
    const request = ++modelsRequest.current;
    setLoadingModels(true);
    setModelsError(null);
    try {
      const list = await api.fetchOllamaModels(url);
      // Discovery is read-only. A missing tag may still be a valid Ollama alias.
      if (request === modelsRequest.current) setOllamaModels(list);
    } catch (err) {
      if (request === modelsRequest.current) setModelsError(String(err));
    } finally {
      if (request === modelsRequest.current) setLoadingModels(false);
    }
  }, []);

  useEffect(() => {
    setOllamaModels([]);
    setLoadingModels(false);
    setModelsError(null);
    if (ai.provider !== 'ollama' || !ai.ollamaUrl.trim()) return;
    const timer = window.setTimeout(() => void loadOllamaModels(ai.ollamaUrl), 350);
    return () => {
      window.clearTimeout(timer);
      ++modelsRequest.current;
    };
  }, [ai.provider, ai.ollamaUrl, loadOllamaModels]);

  const patch = (partial: Partial<AiConfig>) => {
    onUpdateAi({ ...ai, ...partial });
  };

  const handleHotkeyKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (!recordingHotkey) return;
    e.preventDefault();
    e.stopPropagation();

    if (e.key === 'Escape') {
      setRecordingHotkey(false);
      return;
    }

    const parts: string[] = [];
    if (e.ctrlKey) parts.push('Ctrl');
    if (e.altKey) parts.push('Alt');
    if (e.shiftKey) parts.push('Shift');

    const ignored = ['Control', 'Alt', 'Shift', 'Meta', 'OS'];
    if (ignored.includes(e.key)) return;

    let keyName = e.key;
    if (keyName === ' ') keyName = 'Space';
    else if (keyName.length === 1) keyName = keyName.toUpperCase();

    if (parts.length === 0) return;
    const combo = [...parts, keyName].join('+');
    setHotkeyDraft(combo);
    setRecordingHotkey(false);
    patch({ hotkey: combo });
  };

  const handleSaveKey = async () => {
    if (!secretInput.trim()) return;
    if (!await onSaveAiSecret(ai.provider, secretInput)) return;
    setSecretInput('');
    setSavedNotice(true);
    window.setTimeout(() => setSavedNotice(false), 1800);
  };

  const handleTest = async () => {
    setTesting(true);
    setTestResult(null);
    try {
      const res = await api.testAiConnection(secretInput);
      setTestResult(res);
    } catch (err) {
      setTestResult({ ok: false, message: String(err) });
    } finally {
      setTesting(false);
    }
  };

  const hasSavedKey =
    ai.provider === 'openai_compatible'
      ? ai.hasOpenaiKey
      : ai.provider === 'gemini'
        ? ai.hasGeminiKey
        : ai.provider === 'anthropic'
          ? ai.hasAnthropicKey
          : true;

  return (
    <div className="tab-stack">
      {/* 1. Overlay, Hotkey, Native Language & Enter behavior */}
      <section className="panel">
        <div className="panel-head">
          <Keyboard size={12} className="panel-head-icon" />
          <span className="panel-title">
            {t.aiOverlay}
          </span>
          <button
            type="button"
            className="btn btn-secondary btn-xs"
            style={{ marginLeft: 'auto' }}
            disabled={!ai.enabled}
            onClick={() => void api.openComposerNow()}
          >
            <Sparkles size={11} />
            {t.test}
          </button>
        </div>

        <p className="panel-hint">{t.privacyNote}</p>
        <div className="s-row">
          <span>{t.enableAi}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={ai.enabled}
              onChange={(e) => patch({ enabled: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        <div className="s-row">
          <span>{t.hotkey}</span>
          <div className="form-row" style={{ flex: '0 1 210px' }}>
            <input
              type="text"
              className="input mono"
              value={recordingHotkey ? (t.pressKeys) : hotkeyDraft}
              readOnly={recordingHotkey}
              onChange={(e) => setHotkeyDraft(e.target.value)}
              onBlur={() => {
                if (!recordingHotkey && hotkeyDraft.trim() && hotkeyDraft !== ai.hotkey) {
                  patch({ hotkey: hotkeyDraft.trim() });
                }
              }}
              onKeyDown={handleHotkeyKeyDown}
            />
            <button
              type="button"
              className={`icon-btn ${recordingHotkey ? 'icon-btn-active' : ''}`}
              title={t.recordKeys}
              onClick={() => setRecordingHotkey((v) => !v)}
            >
              <Keyboard size={12} />
            </button>
          </div>
        </div>

        <div className="s-row">
          <span>{t.nativeLanguage}</span>
          <select
            className="select"
            style={{ width: 150 }}
            value={ai.nativeLanguage}
            onChange={(e) => patch({ nativeLanguage: e.target.value })}
          >
            {AI_LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.native} ({l.short})
              </option>
            ))}
          </select>
        </div>

        <div className="s-row">
          <span>{t.enterKey}</span>
          <div className="segmented">
            {(['newline', 'submit'] as EnterBehavior[]).map((mode) => (
              <button
                key={mode}
                type="button"
                className={`seg-btn ${ai.enterBehavior === mode ? 'seg-active' : ''}`}
                onClick={() => patch({ enterBehavior: mode })}
              >
                {mode === 'newline'
                  ? t.newline
                  : t.submit}
              </button>
            ))}
          </div>
        </div>

        <div className="panel-hint">
          {ai.enterBehavior === 'newline'
            ? t.newlineHelp
            : t.submitHelp}
        </div>
      </section>

      {/* 2. Screen Capture & OCR + Autocomplete */}
      <section className="panel">
        <div className="panel-head">
          <Eye size={12} className="panel-head-icon" />
          <span className="panel-title">
            {t.screenOcr}
          </span>
        </div>

        <div className="s-row">
          <span>{t.fallbackOcr}</span>
          <div className="segmented">
            {(['windows_ocr', 'vision_llm'] as OcrMode[]).map((mode) => (
              <button
                key={mode}
                type="button"
                className={`seg-btn ${ai.ocrMode === mode ? 'seg-active' : ''}`}
                onClick={() => patch({ ocrMode: mode })}
              >
                {mode === 'windows_ocr' ? 'Windows OCR' : 'Vision LLM'}
              </button>
            ))}
          </div>
        </div>

        <div className="s-row">
          <span>{t.alwaysOcr}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={ai.alwaysUseOcr}
              onChange={(e) => patch({ alwaysUseOcr: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        {ocrLangs.length > 0 && (
          <div className="panel-hint">
            {t.ocrPacks} {ocrLangs.join(', ')}
          </div>
        )}

        <div className="s-sep" />

        <div className="s-row">
          <span>{t.autocomplete}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={ai.autocompleteEnabled}
              onChange={(e) => patch({ autocompleteEnabled: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        {ai.autocompleteEnabled && (
          <div className="s-row s-row-sub">
            <span>{t.delay}</span>
            <div className="preset-row">
              {DELAY_PRESETS.map((ms) => (
                <button
                  key={ms}
                  type="button"
                  className={`f-chip ${ai.autocompleteDelayMs === ms ? 'f-chip-active' : ''}`}
                  onClick={() => patch({ autocompleteDelayMs: ms })}
                >
                  {ms}
                  {t.milliseconds}
                </button>
              ))}
            </div>
          </div>
        )}
      </section>

      {/* 3. About Me (Personal Context for AI Autocomplete & Tone) */}
      <section className="panel">
        <div className="panel-head">
          <User size={12} className="panel-head-icon" />
          <span className="panel-title">
            {t.aboutMe}
          </span>
          {(profileDirty || profileSaved) && (
            <button
              type="button"
              className={`btn btn-xs ${profileSaved ? 'btn-secondary' : 'btn-primary'}`}
              style={{ marginLeft: 'auto' }}
              disabled={!profileDirty}
              onClick={saveProfile}
            >
              <Check size={11} />
              {profileSaved
                ? t.saved
                : t.save}
            </button>
          )}
        </div>

        <div className="compact-form">
          <label className="field-col">
            <span className="field-label">
              {t.tasks}
            </span>
            <textarea
              className="textarea"
              rows={2}
              placeholder={
                t.tasksHint
              }
              value={userTasks}
              onChange={(e) => setUserTasks(e.target.value)}
              onBlur={saveProfile}
            />
          </label>

          <label className="field-col">
            <span className="field-label">
              {t.style}
            </span>
            <input
              type="text"
              className="input"
              placeholder={
                t.styleHint
              }
              value={userStyle}
              onChange={(e) => setUserStyle(e.target.value)}
              onBlur={saveProfile}
            />
          </label>

          <label className="field-col">
            <span className="field-label">
              {t.interests}
            </span>
            <textarea
              className="textarea"
              rows={2}
              placeholder={
                t.interestsHint
              }
              value={userInterests}
              onChange={(e) => setUserInterests(e.target.value)}
              onBlur={saveProfile}
            />
          </label>
        </div>
      </section>

      {/* 4. LLM Provider */}
      <section className="panel">
        <div className="panel-head">
          <Cpu size={12} className="panel-head-icon" />
          <span className="panel-title">
            {t.provider}
          </span>
        </div>

        <div className="segmented segmented-4">
          {PROVIDERS.map((p) => (
            <button
              key={p.id}
              type="button"
              className={`seg-btn ${ai.provider === p.id ? 'seg-active' : ''}`}
              onClick={() => patch({ provider: p.id })}
            >
              {p.label}
            </button>
          ))}
        </div>

        {ai.provider === 'ollama' && (
          <div className="compact-form">
            <div className="field-col">
              <span className="field-label">Ollama · URL</span>
              <div className="form-row">
                <input
                  type="text"
                  className="input mono"
                  value={ai.ollamaUrl}
                  onChange={(e) => patch({ ollamaUrl: e.target.value })}
                />
                <button
                  type="button"
                  className="icon-btn"
                  title={t.fetchModels}
                  onClick={() => void loadOllamaModels(ai.ollamaUrl)}
                >
                  <RefreshCw size={12} className={loadingModels ? 'spin' : ''} />
                </button>
              </div>
            </div>

            <div className="field-col">
              <span className="field-label">{t.model}</span>
              {ollamaModels.length > 0 ? (
                <select
                  className="select"
                  value={ai.ollamaModel}
                  onChange={(e) => patch({ ollamaModel: e.target.value })}
                >
                  {!ollamaModels.includes(ai.ollamaModel) && (
                    <option value={ai.ollamaModel}>{ai.ollamaModel || '—'}</option>
                  )}
                  {ollamaModels.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  type="text"
                  className="input mono"
                  placeholder="qwen3.5:4b"
                  value={ai.ollamaModel}
                  onChange={(e) => patch({ ollamaModel: e.target.value })}
                />
              )}
            </div>

            {modelsError && <div className="error-inline">{modelsError}</div>}
          </div>
        )}

        {ai.provider === 'openai_compatible' && (
          <div className="compact-form">
            <div className="field-col">
              <span className="field-label">{t.baseUrl} (OpenAI / OpenRouter / DeepSeek / Groq)</span>
              <input
                type="text"
                className="input mono"
                value={ai.openaiBaseUrl}
                onChange={(e) => patch({ openaiBaseUrl: e.target.value })}
              />
            </div>
            <div className="field-col">
              <span className="field-label">{t.model}</span>
              <input
                type="text"
                className="input mono"
                placeholder="gpt-4o-mini"
                value={ai.openaiModel}
                onChange={(e) => patch({ openaiModel: e.target.value })}
              />
            </div>
          </div>
        )}

        {ai.provider === 'gemini' && (
          <div className="compact-form">
            <div className="field-col">
              <span className="field-label">Google Gemini · {t.model}</span>
              <input
                type="text"
                className="input mono"
                placeholder="gemini-2.5-flash"
                value={ai.geminiModel}
                onChange={(e) => patch({ geminiModel: e.target.value })}
              />
            </div>
          </div>
        )}

        {ai.provider === 'anthropic' && (
          <div className="compact-form">
            <div className="field-col">
              <span className="field-label">Anthropic Claude · {t.model}</span>
              <input
                type="text"
                className="input mono"
                placeholder="claude-sonnet-4-20250514"
                value={ai.anthropicModel}
                onChange={(e) => patch({ anthropicModel: e.target.value })}
              />
            </div>
          </div>
        )}

        {ai.provider !== 'ollama' && (
          <div className="field-col">
            <span className="field-label">
              <KeyRound size={11} /> {t.apiKey}
              {hasSavedKey && <span className="saved-pill">✓</span>}
            </span>
            <input
              type="password"
              className="input mono"
              placeholder={hasSavedKey ? '••••••••' : 'sk-...'}
              value={secretInput}
              onChange={(e) => setSecretInput(e.target.value)}
            />
          </div>
        )}

        <div className="form-row">
          {ai.provider !== 'ollama' && (
            <button
              type="button"
              className="btn btn-primary btn-xs"
              disabled={!secretInput.trim()}
              onClick={() => void handleSaveKey()}
            >
              {savedNotice
                ? t.saved
                : t.saveKey}
            </button>
          )}
          <button
            type="button"
            className="btn btn-secondary btn-xs"
            disabled={testing}
            onClick={() => void handleTest()}
          >
            <Wifi size={11} />
            {testing
              ? '…'
              : t.testLlm}
          </button>
        </div>

        {testResult && (
          <div
            className={`test-result ${
              testResult.ok ? 'test-result-ok' : 'test-result-err'
            }`}
          >
            {testResult.ok ? <CheckCircle2 size={13} /> : <XCircle size={13} />}
            <span>{testResult.message}</span>
          </div>
        )}
      </section>
    </div>
  );
}
