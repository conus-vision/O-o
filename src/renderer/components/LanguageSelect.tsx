import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { Check, ChevronDown } from 'lucide-react';
import { LANGUAGES } from '@shared/i18n';
import type { Language } from '@shared/types';

const languages = Object.keys(LANGUAGES) as Language[];

interface LanguageSelectProps {
  label: string;
  value: Language;
  onChange: (value: Language) => void;
}

export function LanguageSelect({ label, value, onChange }: LanguageSelectProps) {
  const id = useId();
  const root = useRef<HTMLDivElement>(null);
  // Keyboard navigation only highlights an option. Saving requires an explicit choice.
  const [active, setActive] = useState<Language | null>(null);
  const open = active !== null;

  useEffect(() => {
    if (!open) return;
    const close = () => setActive(null);
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) close();
    };
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('scroll', close, true);
    window.addEventListener('blur', close);
    return () => {
      document.removeEventListener('pointerdown', outside, true);
      document.removeEventListener('scroll', close, true);
      window.removeEventListener('blur', close);
    };
  }, [open]);

  const choose = (language: Language) => {
    setActive(null);
    if (language !== value) onChange(language);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const { key } = event;
    if (key === 'Escape' && open) {
      event.preventDefault();
      event.stopPropagation();
      setActive(null);
    } else if (key === 'ArrowUp' || key === 'ArrowDown') {
      event.preventDefault();
      const index = languages.indexOf(active ?? value) + (key === 'ArrowDown' ? 1 : -1);
      setActive(languages[(index + languages.length) % languages.length]);
    } else if (key === 'Home' || key === 'End') {
      event.preventDefault();
      setActive(languages[key === 'Home' ? 0 : languages.length - 1]);
    } else if (open && (key === 'Enter' || key === ' ')) {
      event.preventDefault();
      choose(active);
    }
  };

  return (
    <div className="s-row">
      <span id={id}>{label}</span>
      <div className="locale-select" ref={root}>
        <button
          type="button" role="combobox" className="select locale-trigger"
          aria-labelledby={id} aria-expanded={open} aria-controls={open ? id + '-list' : undefined}
          aria-activedescendant={open ? id + '-' + active : undefined}
          onClick={() => setActive(open ? null : value)}
          onBlur={() => setActive(null)} onKeyDown={onKeyDown}
        >
          <span lang={value}>{LANGUAGES[value]}</span>
          <ChevronDown size={14} aria-hidden="true" />
        </button>
        {open && (
          <div role="listbox" className="dropdown-menu locale-menu" id={id + '-list'} aria-labelledby={id}>
            {languages.map((code) => (
              <div
                key={code} id={id + '-' + code} role="option" lang={code}
                aria-selected={code === value} className={active === code ? 'active' : undefined}
                onMouseDown={(event) => event.preventDefault()}
                onMouseEnter={() => setActive(code)}
                onClick={() => choose(code)}
              >
                {LANGUAGES[code]}
                {code === value && <Check size={13} aria-hidden="true" />}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
