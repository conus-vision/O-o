import { describe, expect, it } from 'vitest';
import { insertDictation, packs } from '../src/renderer/audio/dictation';
import { AI_LANGUAGES } from '../src/shared/languages';

describe('dictation in the reply editor', () => {
  it('has a speech pack for every writing language', () => {
    expect(Object.keys(packs).sort()).toEqual(AI_LANGUAGES.map(l => l.code).sort());
    expect(packs.ru).toBe(packs.uk);
    expect(packs.uk).toBe(packs.en);
  });

  it('replaces only the selection and leaves punctuation and line breaks intact', () => {
    expect(insertDictation('Привіт, Іване!', 8, 13, ' Олено ', 'uk'))
      .toEqual({ draft: 'Привіт, Олено!', caret: 13 });
    expect(insertDictation('Да\n', 3, 3, 'Согласен.', 'ru').draft).toBe('Да\nСогласен.');
  });

  it('separates adjacent words and preserves UTF-16 caret positions', () => {
    expect(insertDictation('👍today', 2, 2, 'Yes', 'en')).toEqual({ draft: '👍 Yes today', caret: 6 });
    expect(insertDictation('明日', 2, 2, '行きます。', 'ja').draft).toBe('明日行きます。');
  });
});
