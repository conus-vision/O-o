import { useMemo, useState } from 'react';
import {
  BellRing,
  Check,
  CheckCheck,
  ExternalLink,
  EyeOff,
  Sparkles,
  Star,
  UserCheck,
  VolumeX,
} from 'lucide-react';
import { getTranslations, languageOf, formatRelativeTime } from '@shared/i18n';
import {
  MESSENGER_META,
  PRIMARY_MESSENGERS,
  type AppStateSnapshot,
  type MessengerId,
  type Language,
  type SourceKind,
  type UnreadItem,
} from '@shared/types';
import { MessengerIcon } from './MessengerIcon';

interface InboxTabProps {
  snapshot: AppStateSnapshot;
  onAcknowledge: (itemId: string) => void;
  onAcknowledgeAll: () => void;
  onOpenMessenger: (messenger: MessengerId) => void;
  onQuickVip: (item: UnreadItem) => void;
  onQuickNormal: (item: UnreadItem) => void;
  onQuickMute: (item: UnreadItem) => void;
  onTestAlert: (vip: boolean) => void;
}

function sourceTag(kind: SourceKind, lang: Language): string {
  const t = getTranslations(lang);
  switch (kind) {
    case 'os-toast':
    case 'os-badge':
      return t.os;
    case 'window-title':
      return t.window;
    case 'gmail-imap':
    case 'gmail-api':
    case 'telegram-bot-bridge':
    case 'teams-graph':
      return 'API';
    case 'webhook':
      return t.hook;
    case 'test':
      return t.test;
  }
}

export function InboxTab({
  snapshot,
  onAcknowledge,
  onAcknowledgeAll,
  onOpenMessenger,
  onQuickVip,
  onQuickNormal,
  onQuickMute,
  onTestAlert,
}: InboxTabProps) {
  const lang = languageOf(snapshot.config.preferences.language);
  const t = getTranslations(lang);
  const hidePreview = snapshot.config.preferences.hideMessagePreview;

  const [onlyVip, setOnlyVip] = useState(false);
  const [messengerFilter, setMessengerFilter] = useState<MessengerId | 'all'>('all');

  const visibleItems = useMemo(() => {
    return snapshot.items.filter((item) => {
      if (item.acknowledged || !item.shouldNotify) return false;
      if (onlyVip && !item.isVip) return false;
      if (messengerFilter !== 'all' && item.messenger !== messengerFilter) return false;
      return true;
    });
  }, [snapshot.items, onlyVip, messengerFilter]);

  return (
    <div className="tab-stack">
      {/* Compact single-bar filter + icon actions */}
      <div className="inbox-bar">
        <div className="filter-strip">
          <button
            type="button"
            className={`f-chip ${!onlyVip && messengerFilter === 'all' ? 'f-chip-active' : ''}`}
            onClick={() => {
              setOnlyVip(false);
              setMessengerFilter('all');
            }}
          >
            {t.all}
            {snapshot.summary.totalUnread > 0 && (
              <span className="f-cnt">{snapshot.summary.totalUnread}</span>
            )}
          </button>

          <button
            type="button"
            className={`f-chip f-chip-icon ${onlyVip ? 'f-chip-vip-active' : ''}`}
            title={t.vipOnly}
            onClick={() => setOnlyVip((v) => !v)}
          >
            <Star size={12} />
            {snapshot.summary.vipUnread > 0 && (
              <span className="f-cnt">{snapshot.summary.vipUnread}</span>
            )}
          </button>

          {PRIMARY_MESSENGERS.map((id) => {
            const count = snapshot.summary.byMessenger[id] ?? 0;
            const active = messengerFilter === id;
            return (
              <button
                key={id}
                type="button"
                className={`f-chip f-chip-icon ${active ? 'f-chip-active' : ''}`}
                title={MESSENGER_META[id].name}
                onClick={() => setMessengerFilter(active ? 'all' : id)}
              >
                <MessengerIcon id={id} size={13} />
                {count > 0 && <span className="f-cnt">{count}</span>}
              </button>
            );
          })}
        </div>

        <div className="toolbar-icons">
          <button
            type="button"
            className="icon-btn icon-btn-sm"
            title={t.test}
            onClick={() => onTestAlert(false)}
          >
            <BellRing size={13} />
          </button>
          <button
            type="button"
            className="icon-btn icon-btn-sm icon-btn-vip"
            title={t.testVip}
            onClick={() => onTestAlert(true)}
          >
            <Sparkles size={13} />
          </button>
          {snapshot.summary.totalUnread > 0 && (
            <button
              type="button"
              className="icon-btn icon-btn-sm icon-btn-ok"
              title={t.markAllRead}
              onClick={onAcknowledgeAll}
            >
              <CheckCheck size={13} />
            </button>
          )}
        </div>
      </div>

      {/* Unread list or minimal calm empty state */}
      {visibleItems.length === 0 ? (
        <div className="empty-box">
          <Check size={16} className="empty-icon" />
          <div className="empty-title">{t.quiet}</div>
          <div className="empty-btns">
            <button
              type="button"
              className="btn btn-secondary btn-xs"
              onClick={() => onTestAlert(false)}
            >
              <BellRing size={12} />
              {t.test}
            </button>
            <button
              type="button"
              className="btn btn-secondary btn-xs"
              onClick={() => onTestAlert(true)}
            >
              <Star size={12} />
              {t.testVip}
            </button>
          </div>
        </div>
      ) : (
        <div className="list-surface">
          {visibleItems.map((item) => (
            <div
              key={item.id}
              className={`msg-row ${item.isVip ? 'msg-row-vip' : ''}`}
            >
              <div className="msg-row-top">
                <button
                  type="button"
                  className="msg-row-identity"
                  title={t.openMessenger}
                  onClick={() => onOpenMessenger(item.messenger)}
                >
                  <MessengerIcon id={item.messenger} size={14} className="shrink-0" />
                  <span className="msg-sender">
                    {item.isVip && <Star size={11} className="vip-star" />}
                    {item.sender}
                  </span>
                  {item.count > 1 && <span className="qty-tag">×{item.count}</span>}
                  <span className="src-tag">{sourceTag(item.sourceKind, lang)}</span>
                  <span className="msg-time">{formatRelativeTime(item.timestamp, lang)}</span>
                </button>

                <div className="row-actions">
                  <button
                    type="button"
                    className="icon-btn icon-btn-xs"
                    title={t.open}
                    onClick={() => onOpenMessenger(item.messenger)}
                  >
                    <ExternalLink size={12} />
                  </button>
                  <button
                    type="button"
                    className={`icon-btn icon-btn-xs icon-btn-vip ${
                      item.isVip ? 'icon-btn-vip-active' : ''
                    }`}
                    title={t.important}
                    onClick={() => onQuickVip(item)}
                  >
                    <Star size={12} />
                  </button>
                  <button
                    type="button"
                    className={`icon-btn icon-btn-xs icon-btn-normal ${
                      item.isNormal ? 'icon-btn-normal-active' : ''
                    }`}
                    title={t.normal}
                    onClick={() => onQuickNormal(item)}
                  >
                    <UserCheck size={12} />
                  </button>
                  <button
                    type="button"
                    className="icon-btn icon-btn-xs icon-btn-danger"
                    title={t.ignore}
                    onClick={() => onQuickMute(item)}
                  >
                    <VolumeX size={12} />
                  </button>
                  <button
                    type="button"
                    className="icon-btn icon-btn-xs icon-btn-ok"
                    title={t.markRead}
                    onClick={() => onAcknowledge(item.id)}
                  >
                    <Check size={12} />
                  </button>
                </div>
              </div>

              {hidePreview ? (
                <div className="msg-preview msg-preview-hidden">
                  <EyeOff size={11} />
                  {t.previewHidden}
                </div>
              ) : item.preview ? (
                <button
                  type="button"
                  className="msg-preview msg-preview-btn"
                  title={t.openMessenger}
                  onClick={() => onOpenMessenger(item.messenger)}
                >
                  {item.preview}
                </button>
              ) : null}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
