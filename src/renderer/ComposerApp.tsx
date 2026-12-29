import { getTranslations, languageOf } from '@shared/i18n';
import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronUp,
  CornerDownRight,
  ExternalLink,
  Eye,
  Languages,
  Loader2,
  Mic,
  RefreshCw,
  Send,
  Sparkles,
  Square,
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
import { insertDictation, packs } from './audio/dictation';
import { useDictation } from './audio/useDictation';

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
  const [analyzeError, setAnalyzeError] = useState<{ message: string; forceVision: boolean } | null>(null);

  // Translation view toggle: global + per-message local overrides
  const [globalShowTranslation, setGlobalShowTranslation] = useState(true);
  const [localOverrides, setLocalOverrides] = useState<Record<string, boolean>>({});
  const [selectedMsgId, setSelectedMsgId] = useState<string | null>(null);

  // Compose & Ghost Autocomplete state
  const [draft, setDraft] = useState('');
  const voice = useDictation();
  const cancelVoice = voice.cancel;
  const [spokenLanguage, setSpokenLanguage] = useState<string | null>(null);
  const [caretAtEnd, setCaretAtEnd] = useState(true);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [suggestionIdx, setSuggestionIdx] = useState(0);
  const [loadingSuggest, setLoadingSuggest] = useState(false);

  // Target language for "Submit with translation"
  const [manualTarget, setManualTarget] = useState<string | null>(null);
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
  const pullSeqRef = useRef(0);

  const uiLang = languageOf(snapshot?.config.preferences.language);
  const t = getTranslations(uiLang);
  const aiCfg = snapshot?.config.ai;
  const aiStatus = snapshot?.aiStatus;
  const nativeLang = (aiCfg?.nativeLanguage ?? 'en').toLowerCase();
  const voiceLang = spokenLanguage ?? (Object.hasOwn(packs, nativeLang) ? nativeLang : uiLang);
  const enterBehavior = aiCfg?.enterBehavior ?? 'newline';
  const autocompleteEnabled = Boolean(aiCfg?.enabled && aiCfg.autocompleteEnabled);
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

  const runAnalysis = useCallback(async (
    sess: ComposerSessionPayload, curNative: string, forceVision = false
  ) => {
    const seq = ++analyzeSeqRef.current;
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
        return;
      }
      const res = await api.composerAnalyze(sess.sessionId, forceVision);
      if (seq !== analyzeSeqRef.current) return;
      setAnalysis(res);
      setLocalOverrides({});
      setSelectedMsgId(null);
      setGlobalShowTranslation(res.needsTranslation);
    } catch (err) {
      if (seq !== analyzeSeqRef.current) return;
      setAnalyzeError({ message: String(err), forceVision });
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
    (payload: ComposerSessionPayload | null, native = 'en') => {
      const id = payload?.sessionId ?? null;
      if (lastSessionIdRef.current === id) return;
      cancelVoice();
      setSpokenLanguage(null);
      lastSessionIdRef.current = id;
      ++pullSeqRef.current;
      ++acSeqRef.current;
      ++analyzeSeqRef.current;
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
      setSession(payload);
      setAnalysis(null);
      setAnalyzing(false);
      setAnalyzeError(null);
      setSubmitError(null);
      setSubmitting(null);
      setManualTarget(null);
      setLangMenuOpen(false);
      setLocalOverrides({});
      setSelectedMsgId(null);
      setGlobalShowTranslation(true);
      // Textarea selection indices use LF even when Windows supplies CRLF.
      setDraft((payload?.draftText ?? '').replace(/\r\n?/g, '\n'));
      setSuggestions([]);
      setSuggestionIdx(0);
      setLoadingSuggest(false);
      setCaretAtEnd(true);
      if (payload) {
        focusEditorAtEnd(payload.draftText.length);
        void runAnalysis(payload, native);
      }
    },
    [focusEditorAtEnd, runAnalysis, cancelVoice]
  );

  // Focus and native events may arrive out of order. Read the current session by ID.
  useEffect(() => {
    let mounted = true;
    let unlistenState: (() => void) | undefined;
    let unlistenComposer: (() => void) | undefined;

    const pullSession = async () => {
      if (!mounted || !api.isTauriRuntime()) return;
      const seq = ++pullSeqRef.current;
      try {
        const [st, pending] = await Promise.all([api.getState(), api.getComposerSession()]);
        if (!mounted || seq !== pullSeqRef.current) return;
        setSnapshot(st);
        activateSession(pending, (st.config.ai?.nativeLanguage ?? 'en').toLowerCase());
      } catch {
        // A later focus or native event will retry the snapshot.
      }
    };

    async function init() {
      if (!api.isTauriRuntime()) return;
      unlistenState = await api.subscribeState((next) => {
        if (mounted) setSnapshot(next);
      });
      if (!mounted) return unlistenState();
      unlistenComposer = await api.subscribeComposer(pullSession);
      if (!mounted) return unlistenComposer();
      await pullSession();
    }

    window.addEventListener('focus', pullSession);
    void init().catch(pullSession);
    return () => {
      mounted = false;
      window.removeEventListener('focus', pullSession);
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

  const targetLang = manualTarget ?? selectedMessage?.detectedLang ?? analysis?.detectedLanguage ?? nativeLang;
  const canSuggest = Boolean(session && autocompleteEnabled && !submitting && !analyzing && caretAtEnd && !voice.busy);

  const triggerAutocomplete = useCallback(async () => {
    if (!canSuggest || !session || lastSessionIdRef.current !== session.sessionId) return;
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    const seq = ++acSeqRef.current;
    setLoadingSuggest(true);
    try {
      const res = await api.composerAutocomplete(
        session.sessionId, messages, draft, targetLang, selectedMessage
      );
      if (seq !== acSeqRef.current) return;
      setSuggestions(res.suggestions);
      setSuggestionIdx(0);
    } catch {
      if (seq === acSeqRef.current) setSuggestions([]);
    } finally {
      if (seq === acSeqRef.current) setLoadingSuggest(false);
    }
  }, [canSuggest, session, messages, draft, targetLang, selectedMessage]);

  // Invalidate in-flight results as soon as the input changes, even during debounce.
  useLayoutEffect(() => {
    setSuggestions([]);
    setSuggestionIdx(0);
    setLoadingSuggest(false);
    if (canSuggest && (draft.trim() || messages.length)) {
      const delay = draft.trim().length === 0 ? 150 : Math.max(180, autocompleteDelay);
      debounceRef.current = window.setTimeout(triggerAutocomplete, delay);
    }
    return () => {
      ++acSeqRef.current;
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
    };
  }, [canSuggest, draft, messages, autocompleteDelay, triggerAutocomplete]);

  const activeSuggestion =
    canSuggest && suggestions.length > 0 ? suggestions[suggestionIdx % suggestions.length] ?? '' : '';

  const handleCancel = useCallback(async () => {
    const id = lastSessionIdRef.current;
    if (!id) return;
    cancelVoice();
    if (debounceRef.current !== null) window.clearTimeout(debounceRef.current);
    try {
      if (api.isTauriRuntime()) await api.composerCancel(id);
      if (lastSessionIdRef.current === id) activateSession(null);
    } catch (err) {
      if (lastSessionIdRef.current === id) setSubmitError(String(err));
    }
  }, [activateSession, cancelVoice]);

  const handleSubmit = useCallback(
    async (withTranslate: boolean) => {
      if (!session || submitting || voice.busy || !draft.trim()) return;
      if (withTranslate && analyzing && !manualTarget) return;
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
        if (lastSessionIdRef.current === session.sessionId) activateSession(null);
      } catch (err) {
        if (lastSessionIdRef.current !== session.sessionId) return;
        setSubmitError(String(err));
        setSubmitting(null);
      }
    },
    [session, submitting, voice.busy, draft, analyzing, manualTarget, targetLang, messages, selectedMessage, activateSession]
  );

  // Global Escape handler
  useEffect(() => {
    const onWinKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.isComposing) {
        e.preventDefault();
        if (langMenuOpen) {
          setLangMenuOpen(false);
        } else if (voice.busy) {
          cancelVoice();
          textareaRef.current?.focus();
        } else {
          handleCancel();
        }
      }
    };
    window.addEventListener('keydown', onWinKey);
    return () => window.removeEventListener('keydown', onWinKey);
  }, [handleCancel, langMenuOpen, cancelVoice, voice.busy]);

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
    if (e.nativeEvent.isComposing || submitting) return;
    // Only accept the suggestion while its full suffix is visible at the caret.
    if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      const ta = e.currentTarget;
      if (activeSuggestion && ta.selectionStart === draft.length && ta.selectionEnd === draft.length) {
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
    setSelectedMsgId(selectedMsgId === msg.id ? null : msg.id);
    focusEditorAtEnd();
  };

  const handleOpenLink = (href: string) => {
    if (api.isTauriRuntime()) {
      void api.openExternalUrl(href).catch((err) => setSubmitError(String(err)));
    } else {
      window.open(href, '_blank', 'noopener,noreferrer');
    }
  };

  if (!session) return null;

  const startVoice = (download: boolean) => {
    const editor = textareaRef.current;
    if (!editor || submitting) return;
    const { selectionStart, selectionEnd } = editor;
    setLangMenuOpen(false);
    setSubmitError(null);
    setSpokenLanguage(voiceLang);
    voice.start(voiceLang, download, text => {
      if (lastSessionIdRef.current !== session.sessionId) return;
      const next = insertDictation(draft, selectionStart, selectionEnd, text, voiceLang);
      setDraft(next.draft);
      window.requestAnimationFrame(() => {
        if (lastSessionIdRef.current !== session.sessionId) return;
        editor.focus();
        editor.setSelectionRange(next.caret, next.caret);
        syncCaretAndScroll(editor);
      });
    });
  };

  const methodBadge =
    session.captureMethod === 'uia'
      ? 'UIA'
      : session.captureMethod === 'windows_ocr'
        ? 'OCR'
        : session.captureMethod === 'vision_llm'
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
                onClick={() => void runAnalysis(session, nativeLang, true)}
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
            <div className="c-inline-err" role="alert">
              <span>{analyzeError.message}</span>
              {session && (
                <button
                  type="button"
                  className="c-retry-btn"
                  title={t.retryAnalysis}
                  aria-label={t.retryAnalysis}
                  onClick={() => void runAnalysis(session, nativeLang, analyzeError.forceVision)}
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
              readOnly={submitting !== null || voice.busy}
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
            {voice.busy ? (
              <div className="c-voice-status">
                {voice.phase === 'recording' ? (
                  <>
                    <span className="c-rec-time">{Math.floor(voice.seconds / 60)}:{String(voice.seconds % 60).padStart(2, '0')}</span>
                    <span className="c-voice-preview">{voice.preview.length > 64 ? '…' + voice.preview.slice(-64) : voice.preview || t.voiceListening}</span>
                  </>
                ) : (
                  <span role="status">
                    {voice.phase === 'confirm' ? t.voiceConfirm.replace('{mb}', String(voice.mb))
                      : voice.phase === 'downloading' ? t.voiceDownloading
                      : voice.phase === 'permission' ? t.voicePermission
                      : voice.phase === 'finishing' ? t.voiceFinishing : t.voicePreparing}
                  </span>
                )}
              </div>
            ) : (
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
            )}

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
              {autocompleteEnabled && !voice.busy && (
                <button
                  type="button"
                  className="c-mini-btn"
                  disabled={loadingSuggest || !canSuggest}
                  title={t.regenerateSuggestions}
                  onClick={() => void triggerAutocomplete()}
                >
                  <RefreshCw size={11} className={loadingSuggest ? 'spin' : ''} />
                </button>
              )}
              {!voice.busy ? (
                <div className="c-voice">
                  <button type="button" className="c-btn c-btn-plain" disabled={!!submitting}
                    onClick={() => startVoice(false)} title={t.voiceStart}>
                    <Mic size={14} /> {t.voiceStart}
                  </button>
                  <label className="c-voice-lang" title={t.voiceLanguage}>
                    {getLanguageShort(voiceLang)} <ChevronDown size={11} aria-hidden />
                    <select aria-label={t.voiceLanguage} value={voiceLang} disabled={!!submitting}
                      onChange={e => { cancelVoice(); setSpokenLanguage(e.target.value); }}>
                      {AI_LANGUAGES.map(l => (
                        <option key={l.code} value={l.code}>{l.short} · {getLanguageLabel(l.code, uiLang)}</option>
                      ))}
                    </select>
                  </label>
                </div>
              ) : (
                <>
                  {voice.phase === 'confirm' && (
                    <button type="button" className="c-btn c-btn-translate" onClick={() => startVoice(true)}>
                      {t.voiceDownload}
                    </button>
                  )}
                  {voice.phase === 'recording' && (
                    <button type="button" className="c-btn c-voice-stop" onClick={voice.stop}>
                      <Square size={11} fill="currentColor" /> {t.voiceStop}
                    </button>
                  )}
                  <button type="button" className="c-btn c-btn-plain" title="Esc" onClick={() => cancelVoice()}>
                    {t.cancel}
                  </button>
                </>
              )}
            </div>
          </div>

          {voice.notice && (
            <div className={voice.notice === 'voiceInstalled' ? 'c-voice-ready' : 'c-inline-err'} role="status">
              {t[voice.notice]}
              <button type="button" className="c-mini-btn" aria-label={t.close} onClick={() => cancelVoice()}><X size={12} /></button>
            </div>
          )}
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
                disabled={!draft.trim() || submitting !== null || voice.busy}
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
                  disabled={!draft.trim() || submitting !== null || voice.busy || (analyzing && !manualTarget)}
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
                    disabled={voice.busy || !!submitting}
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
                            setManualTarget(l.code);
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
