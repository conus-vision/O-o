import { getTranslations, languageOf } from '@shared/i18n';
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronUp,
  CornerDownRight,
  ExternalLink,
  Eye,
  Languages,
  Loader2,
  RefreshCw,
  Send,
  Sparkles,
  X,
} from 'lucide-react';
import { AI_LANGUAGES, getLanguageShort, getLanguageLabel } from '@shared/languages';
import type {
  AppStateSnapshot,
  CapturedMessage,
  ComposerSessionPayload,
  ContextAnalysisResult,
} from '@shared/types';
import * as api from './api/tauriClient';

const URL_REGEX =
  /((?:https?|bgps|btps|htps|htpps):\/\/[^\s<>()]+|\bwww\.[a-z0-9-]+(?:\.[a-z0-9-]+)+(?:\/[^\s<>()]*)?|\b(?:[a-z0-9-]+\.)+(?:com|org|net|io|ai|dev|app|co|me|ua|ru|de|pl|uk|edu|gov|gg|tv|info|biz)(?:\/[^\s<>()]*)?)/gi;

function repairDisplayUrl(raw: string): string {
  return raw
    .replace(/^(?:bgps|btps|htps|htpps):\/\//i, 'https://')
    .replace(/\bqithub\.com\b/gi, 'github.com');
}

function renderTextWithLinks(
  text: string,
  onOpenUrl: (url: string) => void
) {
  const parts: React.ReactNode[] = [];
  let lastIndex = 0;
  URL_REGEX.lastIndex = 0;

  let match: RegExpExecArray | null;
  let keyIdx = 0;
  while ((match = URL_REGEX.exec(text)) !== null) {
    const start = match.index;
    const rawMatched = match[0];

    // Skip email addresses like user@domain.com
    if (start > 0 && text[start - 1] === '@') {
      continue;
    }

    if (start > lastIndex) {
      parts.push(<Fragment key={`t-${keyIdx++}`}>{text.slice(lastIndex, start)}</Fragment>);
    }

    // Separate trailing sentence punctuation from the clickable URL
    const trimmed = rawMatched.replace(/[.,;:!?)>\]]+$/, '');
    const trailing = rawMatched.slice(trimmed.length);
    const fixed = repairDisplayUrl(trimmed);
    const href = /^https?:\/\//i.test(fixed) ? fixed : `https://${fixed}`;

    parts.push(
      <a
        key={`l-${keyIdx++}`}
        href={href}
        className="c-link"
        title={href}
        onClick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onOpenUrl(href);
        }}
      >
        <span>{fixed}</span>
        <ExternalLink size={10} className="c-link-icon" />
      </a>
    );

    if (trailing) {
      parts.push(<Fragment key={`p-${keyIdx++}`}>{trailing}</Fragment>);
    }

    lastIndex = start + rawMatched.length;
  }

  if (lastIndex < text.length) {
    parts.push(<Fragment key={`e-${keyIdx++}`}>{text.slice(lastIndex)}</Fragment>);
  }

  return parts.length > 0 ? parts : text;
}

export function ComposerApp() {
  const [snapshot, setSnapshot] = useState<AppStateSnapshot | null>(null);
  const [session, setSession] = useState<ComposerSessionPayload | null>(null);
  const [analysis, setAnalysis] = useState<ContextAnalysisResult | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [analyzeError, setAnalyzeError] = useState<string | null>(null);

  // Translation view toggle: global + per-message local overrides
  const [globalShowTranslation, setGlobalShowTranslation] = useState(true);
  const [localOverrides, setLocalOverrides] = useState<Record<string, boolean>>({});
  const [selectedMsgId, setSelectedMsgId] = useState<string | null>(null);

  // Compose & Ghost Autocomplete state
  const [draft, setDraft] = useState('');
  const [caretAtEnd, setCaretAtEnd] = useState(true);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [suggestionIdx, setSuggestionIdx] = useState(0);
  const [loadingSuggest, setLoadingSuggest] = useState(false);

  // Target language for "Submit with translation"
  const [targetLang, setTargetLang] = useState('en');
  const [langMenuOpen, setLangMenuOpen] = useState(false);
  const [submitting, setSubmitting] = useState<'plain' | 'translate' | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const mirrorRef = useRef<HTMLDivElement | null>(null);
  const messagesEndRef = useRef<HTMLDivElement | null>(null);
  const debounceRef = useRef<number | null>(null);
  const acSeqRef = useRef(0);
  const analyzeSeqRef = useRef(0);
  const lastSessionIdRef = useRef<string | null>(null);
  const nativeLangRef = useRef('en');

  const uiLang = languageOf(snapshot?.config.preferences.language);
  const t = getTranslations(uiLang);
  const aiCfg = snapshot?.config.ai;
  const aiStatus = snapshot?.aiStatus;
  const nativeLang = (aiCfg?.nativeLanguage ?? 'en').toLowerCase();
  nativeLangRef.current = nativeLang;
  const enterBehavior = aiCfg?.enterBehavior ?? 'newline';
  const autocompleteEnabled = aiCfg?.autocompleteEnabled ?? true;
  const autocompleteDelay = aiCfg?.autocompleteDelayMs ?? 420;

  const focusEditorAtEnd = useCallback((textLen?: number) => {
    window.requestAnimationFrame(() => {
      const ta = textareaRef.current;
      if (!ta) return;
      ta.focus();
      const pos = textLen ?? ta.value.length;
      ta.setSelectionRange(pos, pos);
      setCaretAtEnd(true);
    });
  }, []);

  const runAnalysis = useCallback(async (sess: ComposerSessionPayload, forceVision = false) => {
    const seq = ++analyzeSeqRef.current;
    const curNative = nativeLangRef.current;
    setAnalyzing(true);
    setAnalyzeError(null);

    try {
      if (
        !sess.rawContext.trim() &&
        !(sess.hasScreenshot && (forceVision || sess.captureMethod === 'vision_llm'))
      ) {
        setAnalysis({
          detectedLanguage: curNative,
          detectedLanguageName: curNative.toUpperCase(),
          needsTranslation: false,
          messages: [],
        });
        setAnalyzing(false);
        return;
      }
      const res = await api.composerAnalyze(sess.sessionId, forceVision);
      if (seq !== analyzeSeqRef.current) return;
      setAnalysis(res);
      setLocalOverrides({});
      setSelectedMsgId(null);
      setGlobalShowTranslation(res.needsTranslation);
      if (res.detectedLanguage && res.detectedLanguage !== curNative) {
        setTargetLang(res.detectedLanguage);
      } else {
        setTargetLang(curNative === 'en' ? 'ru' : 'en');
      }
    } catch (err) {
      if (seq !== analyzeSeqRef.current) return;
      setAnalyzeError(String(err));
      // Fallback: display raw captured text as a single clean readable block
      if (sess.rawContext.trim()) {
        const merged = sess.rawContext
          .split('\n')
          .map((l) => l.trim())
          .filter(Boolean)
          .slice(-24)
          .join('\n');
        setAnalysis({
          detectedLanguage: curNative,
          detectedLanguageName: curNative.toUpperCase(),
          needsTranslation: false,
          messages: merged ? [{ id: 'raw-0', original: merged }] : [],
        });
      }
    } finally {
      if (seq === analyzeSeqRef.current) {
        setAnalyzing(false);
      }
    }
  }, []);

  const activateSession = useCallback(
    (payload: ComposerSessionPayload) => {
      if (lastSessionIdRef.current === payload.sessionId) return;
      lastSessionIdRef.current = payload.sessionId;
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
      acSeqRef.current += 1;
      setSession(payload);
      setAnalysis(null);
      setAnalyzeError(null);
      setSubmitError(null);
      setSubmitting(null);
      setLangMenuOpen(false);
      setLocalOverrides({});
      setSelectedMsgId(null);
      setGlobalShowTranslation(true);
      setDraft(payload.draftText ?? '');
      setSuggestions([]);
      setSuggestionIdx(0);
      setLoadingSuggest(false);
      focusEditorAtEnd((payload.draftText ?? '').length);
      void runAnalysis(payload, false);
    },
    [focusEditorAtEnd, runAnalysis]
  );

  // Initialize state, pull any pending session, & listen for new Composer sessions from hotkey
  useEffect(() => {
    let mounted = true;
    let unlistenState: (() => void) | undefined;
    let unlistenComposer: (() => void) | undefined;

    const pullSession = async () => {
      if (!api.isTauriRuntime()) return;
      try {
        const st = await api.getState();
        if (mounted) {
          nativeLangRef.current = (st.config.ai?.nativeLanguage ?? 'en').toLowerCase();
          setSnapshot(st);
        }
        const pending = await api.getComposerSession();
        if (mounted && pending) {
          activateSession(pending);
        }
      } catch {
        // Ignore
      }
    };

    async function init() {
      await pullSession();

      if (mounted && api.isTauriRuntime()) {
        unlistenState = await api.subscribeState((next) => {
          if (mounted) setSnapshot(next);
        });
        if (!mounted) return unlistenState();
        unlistenComposer = await api.subscribeComposer((payload) => {
          if (!mounted) return;
          void api.getState().then((st) => {
            if (mounted) {
              nativeLangRef.current = (st.config.ai?.nativeLanguage ?? 'en').toLowerCase();
              setSnapshot(st);
            }
          });
          activateSession(payload);
        });
        if (!mounted) unlistenComposer();
      }
    }

    const onWindowFocus = () => {
      void pullSession();
    };
    window.addEventListener('focus', onWindowFocus);

    void init();
    return () => {
      mounted = false;
      window.removeEventListener('focus', onWindowFocus);
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
      }
      unlistenState?.();
      unlistenComposer?.();
    };
  }, [activateSession]);

  // Sync theme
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

  // Scroll messages to bottom when analysis arrives
  useEffect(() => {
    if (analysis && analysis.messages.length > 0) {
      messagesEndRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
    }
  }, [analysis]);

  const messages = useMemo(() => analysis?.messages ?? [], [analysis]);
  const selectedMessage = useMemo(
    () => (selectedMsgId ? messages.find((m) => m.id === selectedMsgId) ?? null : null),
    [messages, selectedMsgId]
  );
  const hasAnyTranslation = useMemo(
    () => messages.some((m) => Boolean(m.translated)),
    [messages]
  );

  // Request AI autocomplete suggestions (3-4 variants in one call)
  const triggerAutocomplete = useCallback(
    async (
      currentDraft: string,
      currentMsgs: CapturedMessage[],
      currentTarget: string,
      replyTo: CapturedMessage | null
    ) => {
      if (!autocompleteEnabled || !session) return;
      const seq = ++acSeqRef.current;
      setLoadingSuggest(true);
      try {
        const res = await api.composerAutocomplete(
          currentMsgs,
          currentDraft,
          currentTarget,
          replyTo
        );
        if (seq !== acSeqRef.current) return;
        setSuggestions(res.suggestions);
        setSuggestionIdx(0);
      } catch {
        if (seq !== acSeqRef.current) return;
        setSuggestions([]);
      } finally {
        if (seq === acSeqRef.current) {
          setLoadingSuggest(false);
        }
      }
    },
    [autocompleteEnabled, session]
  );

  // Debounced autocomplete whenever draft, messages, or selected reply target changes
  useEffect(() => {
    if (!session || !autocompleteEnabled || submitting || analyzing) return;
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
    }
    const delay = draft.trim().length === 0 ? 150 : Math.max(180, autocompleteDelay);
    debounceRef.current = window.setTimeout(() => {
      void triggerAutocomplete(draft, messages, targetLang, selectedMessage);
    }, delay);

    return () => {
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
    };
  }, [
    session,
    draft,
    messages,
    selectedMessage,
    targetLang,
    autocompleteEnabled,
    autocompleteDelay,
    submitting,
    analyzing,
    triggerAutocomplete,
  ]);

  const activeSuggestion =
    suggestions.length > 0 ? suggestions[suggestionIdx % suggestions.length] ?? '' : '';

  const handleCancel = useCallback(() => {
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
    }
    setLangMenuOpen(false);
    setSubmitting(null);
    if (api.isTauriRuntime()) {
      void api.composerCancel();
    }
  }, []);

  const handleSubmit = useCallback(
    async (withTranslate: boolean) => {
      if (!session || submitting) return;
      if (!draft.trim()) return;
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
      }
      setSubmitting(withTranslate ? 'translate' : 'plain');
      setSubmitError(null);
      setLangMenuOpen(false);
      try {
        await api.composerSubmit(
          session.sessionId,
          draft,
          withTranslate ? targetLang : null,
          messages,
          selectedMessage
        );
        setSubmitting(null);
      } catch (err) {
        setSubmitError(String(err));
        setSubmitting(null);
      }
    },
    [session, submitting, draft, targetLang, messages, selectedMessage]
  );

  // Global Escape handler
  useEffect(() => {
    const onWinKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        if (langMenuOpen) {
          setLangMenuOpen(false);
        } else {
          handleCancel();
        }
      }
    };
    window.addEventListener('keydown', onWinKey);
    return () => window.removeEventListener('keydown', onWinKey);
  }, [handleCancel, langMenuOpen]);

  const acceptSuggestion = () => {
    if (!activeSuggestion) return;
    const nextText = draft + activeSuggestion;
    setDraft(nextText);
    setSuggestions([]);
    setSuggestionIdx(0);
    focusEditorAtEnd(nextText.length);
  };

  const cycleSuggestion = (delta: number) => {
    if (suggestions.length <= 1) return;
    setSuggestionIdx((prev) => (prev + delta + suggestions.length) % suggestions.length);
  };

  const handleEditorKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    // Tab -> accept inline autocomplete suggestion
    if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      if (activeSuggestion) {
        e.preventDefault();
        acceptSuggestion();
      }
      return;
    }

    // Ctrl+ArrowDown -> next suggestion variant
    if (e.key === 'ArrowDown' && e.ctrlKey && !e.altKey && !e.shiftKey) {
      if (suggestions.length > 0) {
        e.preventDefault();
        cycleSuggestion(1);
      }
      return;
    }

    // Ctrl+ArrowUp -> previous suggestion variant
    if (e.key === 'ArrowUp' && e.ctrlKey && !e.altKey && !e.shiftKey) {
      if (suggestions.length > 0) {
        e.preventDefault();
        cycleSuggestion(-1);
      }
      return;
    }

    // Ctrl+Shift+Enter -> Submit with translation
    if (e.key === 'Enter' && e.ctrlKey && e.shiftKey && !e.altKey) {
      e.preventDefault();
      void handleSubmit(true);
      return;
    }

    // Ctrl+Enter -> Submit
    if (e.key === 'Enter' && e.ctrlKey && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      void handleSubmit(false);
      return;
    }

    // Plain Enter behavior configurable in Settings
    if (e.key === 'Enter' && !e.ctrlKey && !e.altKey) {
      if (enterBehavior === 'submit' && !e.shiftKey) {
        e.preventDefault();
        void handleSubmit(false);
      }
    }
  };

  const syncCaretAndScroll = (ta: HTMLTextAreaElement) => {
    setCaretAtEnd(
      ta.selectionStart === ta.value.length && ta.selectionEnd === ta.value.length
    );
    if (mirrorRef.current) {
      mirrorRef.current.scrollTop = ta.scrollTop;
    }
  };

  const handleGlobalToggle = (showTranslated: boolean) => {
    setGlobalShowTranslation(showTranslated);
    setLocalOverrides({});
  };

  const toggleMessageLocal = (msgId: string, currentlyTranslated: boolean) => {
    setLocalOverrides((prev) => ({
      ...prev,
      [msgId]: !currentlyTranslated,
    }));
  };

  const handleSelectMessage = (msg: CapturedMessage) => {
    // Do not toggle selection if the user was highlighting text to copy
    const sel = window.getSelection();
    if (sel && sel.toString().trim().length > 0) {
      return;
    }
    setSelectedMsgId((prev) => {
      const next = prev === msg.id ? null : msg.id;
      if (next && msg.detectedLang && msg.detectedLang !== nativeLang) {
        setTargetLang(msg.detectedLang);
      }
      return next;
    });
    setSuggestions([]);
    focusEditorAtEnd();
  };

  const handleOpenLink = (href: string) => {
    if (api.isTauriRuntime()) {
      void api.openExternalUrl(href).catch((err) => setSubmitError(String(err)));
    } else {
      window.open(href, '_blank', 'noopener,noreferrer');
    }
  };

  const methodBadge =
    session?.captureMethod === 'uia'
      ? 'UIA'
      : session?.captureMethod === 'windows_ocr'
        ? 'OCR'
        : session?.captureMethod === 'vision_llm'
          ? 'Vision'
          : null;

  const detectedShort = analysis?.detectedLanguage
    ? getLanguageShort(analysis.detectedLanguage)
    : null;
  const nativeShort = getLanguageShort(nativeLang);
  const targetShort = getLanguageShort(targetLang);

  return (
    <div
      className="c-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          handleCancel();
        }
      }}
    >
      <div className="c-stage" onMouseDown={(e) => e.stopPropagation()}>
        {/* Top bar */}
        <header className="c-header">
          <div className="c-header-left">
            <span className="c-brand">O!o! {t.ai}</span>
            {aiStatus && (
              <span
                className={`c-ai-pill c-ai-${analyzing || loadingSuggest ? 'busy' : aiStatus.state}`}
                title={aiStatus.detail}
              >
                <span
                  className={`c-ai-dot c-ai-dot-${analyzing || loadingSuggest ? 'busy' : aiStatus.state}`}
                />
                <span>
                  {analyzing
                    ? t.analyzing
                    : loadingSuggest
                      ? t.thinking
                      : aiStatus.detail}
                </span>
              </span>
            )}
            {session?.appTitle && (
              <span className="c-app-title" title={session.appTitle}>
                {session.appTitle}
              </span>
            )}
            {methodBadge && <span className="c-pill">{methodBadge}</span>}
            {detectedShort && detectedShort !== nativeShort && (
              <span className="c-pill c-pill-accent">
                {detectedShort} → {nativeShort}
              </span>
            )}
          </div>

          <div className="c-header-right">
            {hasAnyTranslation && (
              <div className="c-lang-seg" role="group">
                <button
                  type="button"
                  className={`c-lang-btn ${globalShowTranslation ? 'c-lang-btn-active' : ''}`}
                  onClick={() => handleGlobalToggle(true)}
                >
                  {t.translated}
                </button>
                <button
                  type="button"
                  className={`c-lang-btn ${!globalShowTranslation ? 'c-lang-btn-active' : ''}`}
                  onClick={() => handleGlobalToggle(false)}
                >
                  {t.original}
                </button>
              </div>
            )}

            {session?.hasScreenshot && (
              <button
                type="button"
                className="c-icon-btn"
                disabled={analyzing}
                title={
                  t.scanChat
                }
                onClick={() => session && void runAnalysis(session, true)}
              >
                <Eye size={13} />
              </button>
            )}

            <button
              type="button"
              className="c-icon-btn"
              title="Esc"
              onClick={handleCancel}
            >
              <X size={14} />
            </button>
          </div>
        </header>

        {/* Upper context section: Messages above input */}
        <section className="c-messages-panel">
          {analyzing ? (
            <div className="c-loading-row">
              <Loader2 size={14} className="spin" />
              <span>
                {t.reading}
              </span>
            </div>
          ) : messages.length > 0 ? (
            <div className="c-messages-list">
              {messages.map((msg) => {
                const hasTrans = Boolean(msg.translated);
                const showTrans = hasTrans
                  ? msg.id in localOverrides
                    ? localOverrides[msg.id]
                    : globalShowTranslation
                  : false;

                const isSelected = selectedMsgId === msg.id;
                const displayBody = showTrans && msg.translated ? msg.translated : msg.original;

                return (
                  <div
                    key={msg.id}
                    className={`c-msg-card ${isSelected ? 'c-msg-card-selected' : ''}`}
                    onClick={() => handleSelectMessage(msg)}
                  >
                    {(msg.sender || hasTrans || isSelected) && (
                      <div className="c-msg-head">
                        {msg.sender && <span className="c-msg-sender">{msg.sender}</span>}
                        {isSelected && (
                          <span className="c-reply-badge">
                            <CornerDownRight size={10} />
                            <span>{t.replying}</span>
                          </span>
                        )}
                        {hasTrans && (
                          <button
                            type="button"
                            className={`c-local-toggle ${showTrans ? 'c-local-toggle-tr' : ''}`}
                            title={
                              showTrans
                                ? t.showOriginal
                                : t.showTranslation
                            }
                            onClick={(e) => {
                              e.stopPropagation();
                              toggleMessageLocal(msg.id, showTrans);
                            }}
                          >
                            <Languages size={10} />
                            <span>
                              {showTrans
                                ? t.original
                                : t.translate}
                            </span>
                          </button>
                        )}
                      </div>
                    )}
                    <div className="c-msg-body">
                      {renderTextWithLinks(displayBody, handleOpenLink)}
                    </div>
                  </div>
                );
              })}
              <div ref={messagesEndRef} />
            </div>
          ) : (
            <div className="c-empty-context">
              <span>
                {session?.ocrWarning ||
                  (t.noMessages)}
              </span>
            </div>
          )}

          {analyzeError && (
            <div className="c-inline-err">
              <span>{analyzeError}</span>
              {session && (
                <button
                  type="button"
                  className="c-retry-btn"
                  onClick={() => void runAnalysis(session, false)}
                >
                  <RefreshCw size={11} />
                </button>
              )}
            </div>
          )}
        </section>

        {/* Lower compose section: AI Autocomplete input + Submit actions */}
        <section className="c-compose-panel">
          <div className="c-editor-wrap">
            {/* Ghost-text mirror layer */}
            <div ref={mirrorRef} className="c-editor-mirror" aria-hidden="true">
              <span className="c-mirror-typed">{draft}</span>
              {caretAtEnd && activeSuggestion && (
                <span className="c-mirror-ghost">{activeSuggestion}</span>
              )}
              {'\n'}
            </div>

            <textarea
              ref={textareaRef}
              className="c-editor-input"
              value={draft}
              spellCheck={false}
              placeholder={
                caretAtEnd && activeSuggestion
                  ? ''
                  : t.typeReply
              }
              onChange={(e) => {
                setDraft(e.target.value);
                setSuggestions([]);
                syncCaretAndScroll(e.target);
              }}
              onKeyDown={handleEditorKeyDown}
              onSelect={(e) => syncCaretAndScroll(e.currentTarget)}
              onScroll={(e) => syncCaretAndScroll(e.currentTarget)}
            />
          </div>

          {/* Autocomplete status & cycling bar */}
          <div className="c-ac-bar">
            <div className="c-ac-left">
              {selectedMessage && (
                <button
                  type="button"
                  className="c-target-chip"
                  title={t.clearSelection}
                  onClick={() => {
                    setSelectedMsgId(null);
                    setSuggestions([]);
                    focusEditorAtEnd();
                  }}
                >
                  <CornerDownRight size={10} />
                  <span>
                    {selectedMessage.sender ||
                      (selectedMessage.translated || selectedMessage.original).slice(0, 22)}
                  </span>
                  <X size={10} />
                </button>
              )}
              {loadingSuggest ? (
                <span className="c-ac-hint">
                  <Loader2 size={11} className="spin" />
                  {t.generating}
                </span>
              ) : suggestions.length > 0 ? (
                <span className="c-ac-hint">
                  <Sparkles size={11} className="c-ac-spark" />
                  <kbd>Tab</kbd> {t.accept}
                  <span className="c-ac-sep">·</span>
                  <kbd>Ctrl+↑/↓</kbd>{' '}
                  <span className="c-ac-idx">
                    {(suggestionIdx % suggestions.length) + 1}/{suggestions.length}
                  </span>
                </span>
              ) : (
                <span className="c-ac-hint c-ac-muted">
                  {autocompleteEnabled
                    ? t.ready
                    : t.autocompleteOff}
                </span>
              )}
            </div>

            <div className="c-ac-controls">
              {suggestions.length > 1 && (
                <>
                  <button
                    type="button"
                    className="c-mini-btn"
                    title="Ctrl+↑"
                    onClick={() => cycleSuggestion(-1)}
                  >
                    <ChevronUp size={12} />
                  </button>
                  <button
                    type="button"
                    className="c-mini-btn"
                    title="Ctrl+↓"
                    onClick={() => cycleSuggestion(1)}
                  >
                    <ChevronDown size={12} />
                  </button>
                </>
              )}
              {autocompleteEnabled && (
                <button
                  type="button"
                  className="c-mini-btn"
                  disabled={loadingSuggest}
                  title={t.regenerateSuggestions}
                  onClick={() =>
                    void triggerAutocomplete(draft, messages, targetLang, selectedMessage)
                  }
                >
                  <RefreshCw size={11} className={loadingSuggest ? 'spin' : ''} />
                </button>
              )}
            </div>
          </div>

          {submitError && <div className="c-inline-err">{submitError}</div>}

          {/* Footer: shortcuts + Submit + Submit with translation (+ target language badge) */}
          <footer className="c-footer">
            <span className="c-shortcut-note">
              {enterBehavior === 'submit'
                ? t.enterSubmit
                : t.enterNewline}
            </span>

            <div className="c-submit-group">
              <button
                type="button"
                className="c-btn c-btn-plain"
                disabled={!draft.trim() || submitting !== null}
                title={enterBehavior === 'submit' ? 'Enter' : 'Ctrl+Enter'}
                onClick={() => void handleSubmit(false)}
              >
                {submitting === 'plain' ? (
                  <Loader2 size={12} className="spin" />
                ) : (
                  <Send size={12} />
                )}
                <span>{t.submit}</span>
              </button>

              <div className="c-translate-split">
                <button
                  type="button"
                  className="c-btn c-btn-translate"
                  disabled={!draft.trim() || submitting !== null}
                  title="Ctrl+Shift+Enter"
                  onClick={() => void handleSubmit(true)}
                >
                  {submitting === 'translate' ? (
                    <Loader2 size={12} className="spin" />
                  ) : (
                    <Languages size={12} />
                  )}
                  <span>
                    {t.submitTranslate}
                  </span>
                </button>

                <div className="c-lang-picker-wrap">
                  <button
                    type="button"
                    className="c-lang-badge-btn"
                    title={t.target}
                    onClick={() => setLangMenuOpen((v) => !v)}
                  >
                    <span>→ {targetShort}</span>
                    <ChevronDown size={10} />
                  </button>

                  {langMenuOpen && (
                    <div className="c-lang-menu">
                      {AI_LANGUAGES.map((l) => (
                        <button
                          key={l.code}
                          type="button"
                          className={`c-lang-menu-item ${
                            targetLang === l.code ? 'c-lang-menu-item-active' : ''
                          }`}
                          onClick={() => {
                            setTargetLang(l.code);
                            setLangMenuOpen(false);
                          }}
                        >
                          <span className="c-lang-code">{l.short}</span>
                          <span>{getLanguageLabel(l.code, uiLang)}</span>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>
          </footer>
        </section>
      </div>
    </div>
  );
}
