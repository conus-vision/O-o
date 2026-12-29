// The writing language and translation target are independent. TinyASR needs
// one explicit language even for models that share several alphabets.
export const packs: Record<string, string> = {
  en: 'en-ru-uk', uk: 'en-ru-uk', ru: 'en-ru-uk',
  fr: 'fr-de', de: 'fr-de', es: 'en-es-it-pt', it: 'en-es-it-pt', pt: 'en-es-it-pt',
  cs: 'pl-cs-sk', pl: 'pl-cs-sk', nl: 'nl-sv-no-da-is-af', tr: 'tr-az',
  ja: 'ja', zh: 'zh', ko: 'ko',
};

export type SpeechRequest =
  | { type: 'prepare'; language: string; download: boolean }
  | { type: 'audio'; pcm: Float32Array }
  | { type: 'finish' };

export type SpeechResponse =
  | { type: 'download'; mb: number }
  | { type: 'ready' | 'installed' | 'error' }
  | { type: 'partial' | 'result'; text: string };

export function insertDictation(draft: string, start: number, end: number, text: string, language: string) {
  const before = draft.slice(0, start);
  const after = draft.slice(end);
  const space = language !== 'zh' && language !== 'ja';
  const left = space && /[^\s([{«“]$/u.test(before) ? ' ' : '';
  const right = space && /^[^\s.,;:!?…)}\]»”]/u.test(after) ? ' ' : '';
  const prefix = before + left + text.trim();
  return { draft: prefix + right + after, caret: prefix.length };
}
