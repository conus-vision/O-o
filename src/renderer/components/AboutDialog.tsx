import { useEffect, useRef } from 'react';
import { X } from 'lucide-react';
import type { Messages } from '@shared/i18n';
import { EyesLogo } from './EyesLogo';

interface AboutDialogProps {
  t: Messages;
  version: string;
  standalone?: boolean;
  onClose: () => void;
}

export function AboutDialog({ t, version, standalone = false, onClose }: AboutDialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    // Keep Enter from opening an email draft as soon as the tray window opens.
    if (standalone) dialog.focus();
    return () => dialog.close();
  }, [standalone]);

  return (
    <dialog ref={ref} className={standalone ? 'about-dialog about-window' : 'about-dialog'}
      aria-label={t.about} aria-describedby="about-description"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }} onClick={(event) => {
        if (!standalone && event.target === event.currentTarget) onClose();
      }}>
      <div className="p-window about-body">
        <header className="p-header" data-tauri-drag-region={standalone ? '' : undefined}>
          <div className="p-header-left">
            <EyesLogo status="unread" size={19} />
            <h1 className="p-brand">O!o!</h1>
            <span className="about-version">{t.version} {version}</span>
          </div>
          <button className="p-icon-btn" type="button" aria-label={t.close} title={t.close} onClick={onClose}>
            <X size={13} />
          </button>
        </header>
        <p id="about-description">{t.description}</p>
        <footer className="p-footer">
          <dl>
            <dt>{t.studio}</dt><dd>Conus Vision</dd>
            <dt>{t.author}</dt><dd>Volodymyr Moskvin</dd>
            <dt>Email</dt><dd><a href="mailto:info@conus.vision">info@conus.vision</a></dd>
          </dl>
        </footer>
      </div>
    </dialog>
  );
}
