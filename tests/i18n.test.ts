import { describe, expect, it } from 'vitest';
import { TRANSLATIONS, LANGUAGES, getTranslations, formatRelativeTime, formatShortRemaining, languageOf } from '../src/shared/i18n';

describe('interface languages', () => {
  it('defaults safely to English', () => {
    for (const code of [undefined, '', 'xx', '__proto__', 'constructor']) {
      expect(languageOf(code)).toBe('en');
    }
  });

  it.each(Object.keys(LANGUAGES))('covers the full interface for %s', code => {
    const t = getTranslations(languageOf(code));
    expect(Object.keys(t).sort()).toEqual(Object.keys(TRANSLATIONS.en).sort());
    for (const value of Object.values(t)) expect(value.trim()).not.toBe('');
    expect(t.createdBy).toContain('Conus Vision');
    expect(t.createdBy).toContain('2026');
    expect(t.author).toBeTruthy();
  });

  it('formats short durations and never shows zero minutes for a fresh alert', () => {
    expect(formatShortRemaining(3900000, 'uk')).toBe('1 год 5 хв');
    expect(formatShortRemaining(3600000, 'fr')).toBe('1 h');
    expect(formatRelativeTime(Date.now() - 50000, 'en')).toBe('now');
  });
});
