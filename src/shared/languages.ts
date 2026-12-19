import type { Language } from './types';

export interface LanguageOption {
  code: string;
  short: string;
  native: string;
  ru: string;
  en: string;
}

export const AI_LANGUAGES: LanguageOption[] = [
  { code: 'ru', short: 'RU', native: 'Русский', ru: 'Русский', en: 'Russian' },
  { code: 'uk', short: 'UK', native: 'Українська', ru: 'Украинский', en: 'Ukrainian' },
  { code: 'en', short: 'EN', native: 'English', ru: 'Английский', en: 'English' },
  { code: 'pl', short: 'PL', native: 'Polski', ru: 'Польский', en: 'Polish' },
  { code: 'de', short: 'DE', native: 'Deutsch', ru: 'Немецкий', en: 'German' },
  { code: 'fr', short: 'FR', native: 'Français', ru: 'Французский', en: 'French' },
  { code: 'es', short: 'ES', native: 'Español', ru: 'Испанский', en: 'Spanish' },
  { code: 'it', short: 'IT', native: 'Italiano', ru: 'Итальянский', en: 'Italian' },
  { code: 'pt', short: 'PT', native: 'Português', ru: 'Португальский', en: 'Portuguese' },
  { code: 'tr', short: 'TR', native: 'Türkçe', ru: 'Турецкий', en: 'Turkish' },
  { code: 'nl', short: 'NL', native: 'Nederlands', ru: 'Нидерландский', en: 'Dutch' },
  { code: 'cs', short: 'CS', native: 'Čeština', ru: 'Чешский', en: 'Czech' },
  { code: 'zh', short: 'ZH', native: '中文', ru: 'Китайский', en: 'Chinese' },
  { code: 'ja', short: 'JA', native: '日本語', ru: 'Японский', en: 'Japanese' },
  { code: 'ko', short: 'KO', native: '한국어', ru: 'Корейский', en: 'Korean' },
];

export function getLanguageShort(code: string): string {
  const low = code.trim().toLowerCase();
  const found = AI_LANGUAGES.find((l) => l.code === low);
  return found ? found.short : low.slice(0, 2).toUpperCase() || 'EN';
}

export function getLanguageLabel(code: string, uiLang: Language): string {
  const low = code.trim().toLowerCase();
  const found = AI_LANGUAGES.find((l) => l.code === low);
  if (!found) return code.toUpperCase();
  return new Intl.DisplayNames([uiLang], { type: 'language' }).of(found.code) ?? found.native;
}
