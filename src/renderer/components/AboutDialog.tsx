import { useEffect, useRef } from 'react';
import { X } from 'lucide-react';
import type { Messages } from '@shared/i18n';
import { EyesLogo } from './EyesLogo';

export function AboutDialog({ t, onClose }: { t: Messages; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);

  return (
    <dialog ref={ref} className="about-dialog" aria-labelledby="about-heading"
      onCancel={onClose} onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}>
      <div className="about-body">
        <button className="icon-btn" type="button" aria-label={t.close} onClick={onClose}>
          <X size={16} />
        </button>
        <EyesLogo status="unread" size={64} />
        <h1 id="about-heading"><span>{t.about}</span> O!o!</h1>
        <strong>{t.version} 1.0 Alpha 2</strong>
        <p>{t.description}</p>
        <footer>{t.createdBy}<br />{t.author} · Volodymyr Moskvin</footer>
      </div>
    </dialog>
  );
}
