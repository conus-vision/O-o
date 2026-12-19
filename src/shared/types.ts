export type MessengerId =
  | 'whatsapp'
  | 'viber'
  | 'telegram'
  | 'teams'
  | 'gmail'
  | 'custom';

export type PrimaryMessengerId = Exclude<MessengerId, 'custom'>;

export type ProviderMode = 'auto' | 'pro' | 'hybrid';

export type ContactRuleRole = 'vip' | 'normal' | 'mute';

export type PopupBehavior = 'sticky' | 'auto_hide_3s' | 'hidden';

export type ContactMatchType = 'contains' | 'exact' | 'regex';

export type FilterMode =
  | 'all_except_muted'
  | 'only_vip'
  | 'all_highlight_vip';

export type SoundId = 'none' | 'knock' | 'chime' | 'drop' | 'urgent' | 'double';

export type SourceKind =
  | 'os-toast'
  | 'os-badge'
  | 'window-title'
  | 'gmail-imap'
  | 'gmail-api'
  | 'telegram-bot-bridge'
  | 'teams-graph'
  | 'webhook'
  | 'test';

export type TrayStatus = 'idle' | 'unread' | 'vip' | 'snoozed';

export type Language = 'en' | 'uk' | 'fr' | 'ru';
export type ThemeMode = 'dark' | 'light' | 'system';

export interface ContactRule {
  id: string;
  namePattern: string;
  messenger: MessengerId | 'any';
  role: ContactRuleRole;
  matchType: ContactMatchType;
  customSound?: SoundId;
  customRepeatMinutes?: number;
  enabled: boolean;
  createdAt: number;
}

export interface RawNotificationEvent {
  externalId: string;
  messenger: MessengerId;
  sourceKind: SourceKind;
  sender: string;
  senderId?: string;
  preview?: string;
  count?: number;
  timestamp: number;
}

export interface UnreadItem {
  id: string;
  externalId: string;
  messenger: MessengerId;
  sourceKind: SourceKind;
  sender: string;
  senderId?: string;
  preview?: string;
  count: number;
  timestamp: number;
  lastRemindedAt?: number;
  isVip: boolean;
  isNormal: boolean;
  isMuted: boolean;
  shouldNotify: boolean;
  matchedRuleId?: string;
  acknowledged: boolean;
  traySeen: boolean;
}

export interface KnownContact {
  name: string;
  messenger: MessengerId;
  lastSeenAt: number;
}

export interface NotificationPreferences {
  filterMode: FilterMode;
  soundEnabled: boolean;
  soundId: SoundId;
  vipSoundId: SoundId;
  volume: number;
  showDesktopPopup: boolean;
  showPopupForNormal: boolean;
  blinkTrayIcon: boolean;
  repeatEnabled: boolean;
  repeatIntervalMinutes: number;
  repeatOnlyVip: boolean;
  quietHoursEnabled: boolean;
  quietHoursStart: string;
  quietHoursEnd: string;
  quietHoursAllowVip: boolean;
  hideMessagePreview: boolean;
  snoozeUntil: number | null;
  notificationsPaused: boolean;
  launchAtLogin: boolean;
  language: Language;
  theme: ThemeMode;
  pollIntervalSeconds: number;
}

export interface GmailProConfig {
  protocol: 'imap' | 'oauth_token';
  email: string;
  imapHost: string;
  imapPort: number;
  folder: string;
  hasSecret: boolean;
}

export interface TelegramProConfig {
  mode: 'bot_token' | 'api_bridge';
  chatFilter: string;
  hasSecret: boolean;
}

export interface TeamsProConfig {
  tenantId: string;
  hasSecret: boolean;
}

export interface WhatsAppProConfig {
  bridgeUrl: string;
  hasSecret: boolean;
}

export interface ViberProConfig {
  note: string;
  hasSecret: boolean;
}

export interface WebhookConfig {
  enabled: boolean;
  port: number;
  token: string;
}

export interface MessengerSettings {
  enabled: boolean;
  mode: ProviderMode;
  customSound?: SoundId;
  gmail?: GmailProConfig;
  telegram?: TelegramProConfig;
  teams?: TeamsProConfig;
  whatsapp?: WhatsAppProConfig;
  viber?: ViberProConfig;
}

export type LlmProviderKind =
  | 'ollama'
  | 'openai_compatible'
  | 'gemini'
  | 'anthropic';

export type OcrMode = 'windows_ocr' | 'vision_llm';

export type EnterBehavior = 'newline' | 'submit';

export interface AiConfig {
  enabled: boolean;
  hotkey: string;
  nativeLanguage: string;
  enterBehavior: EnterBehavior;
  ocrMode: OcrMode;
  alwaysUseOcr: boolean;
  autocompleteEnabled: boolean;
  autocompleteDelayMs: number;
  provider: LlmProviderKind;
  ollamaUrl: string;
  ollamaModel: string;
  openaiBaseUrl: string;
  openaiModel: string;
  hasOpenaiKey: boolean;
  geminiModel: string;
  hasGeminiKey: boolean;
  anthropicModel: string;
  hasAnthropicKey: boolean;
  userTasks: string;
  userStyle: string;
  userInterests: string;
}

export interface CapturedMessage {
  id: string;
  sender?: string;
  original: string;
  translated?: string;
  detectedLang?: string;
}

export interface ComposerSessionPayload {
  sessionId: string;
  appTitle: string;
  captureMethod: 'uia' | 'windows_ocr' | 'vision_llm' | 'none';
  rawContext: string;
  draftText: string;
  hasInitialDraft: boolean;
  hasScreenshot: boolean;
  ocrWarning?: string;
}

export interface ContextAnalysisResult {
  detectedLanguage: string;
  detectedLanguageName: string;
  needsTranslation: boolean;
  messages: CapturedMessage[];
}

export interface AutocompleteResult {
  suggestions: string[];
}

export interface AppConfig {
  version: number;
  preferences: NotificationPreferences;
  rules: ContactRule[];
  messengers: Record<PrimaryMessengerId, MessengerSettings>;
  webhook: WebhookConfig;
  ai: AiConfig;
}

export interface ProviderHealth {
  messenger: PrimaryMessengerId;
  mode: ProviderMode;
  status: 'active' | 'idle' | 'warning' | 'error' | 'disabled';
  appRunning: boolean;
  osChannelDetected: boolean;
  message: string;
  lastCheckedAt: number;
  lastError?: string;
}

export interface UnreadSummary {
  totalUnread: number;
  vipUnread: number;
  unseenUnread: number;
  unseenVip: number;
  byMessenger: Record<MessengerId, number>;
}

export interface AiStatus {
  enabled: boolean;
  state: 'ready' | 'warning' | 'error' | 'disabled';
  providerLabel: string;
  model: string;
  detail: string;
}

export interface AppStateSnapshot {
  items: UnreadItem[];
  knownContacts: KnownContact[];
  config: AppConfig;
  providerHealth: Record<PrimaryMessengerId, ProviderHealth>;
  aiStatus: AiStatus;
  platform: string;
  trayStatus: TrayStatus;
  summary: UnreadSummary;
  appVersion: string;
}

export interface ProTestResult {
  ok: boolean;
  message: string;
  unreadCount?: number;
}

export interface MessengerMeta {
  id: PrimaryMessengerId;
  name: string;
  shortName: string;
  color: string;
  tint: string;
  autoSupportedPlatforms: string[];
  proSupported: boolean;
}

export const PRIMARY_MESSENGERS: PrimaryMessengerId[] = [
  'whatsapp',
  'viber',
  'telegram',
  'teams',
  'gmail',
];

export const MESSENGER_META: Record<MessengerId, MessengerMeta | { id: 'custom'; name: string; shortName: string; color: string; tint: string }> = {
  whatsapp: {
    id: 'whatsapp',
    name: 'WhatsApp',
    shortName: 'WA',
    color: '#22c55e',
    tint: 'rgba(34, 197, 94, 0.14)',
    autoSupportedPlatforms: ['win32', 'linux'],
    proSupported: false,
      },
  viber: {
    id: 'viber',
    name: 'Viber',
    shortName: 'VB',
    color: '#8b5cf6',
    tint: 'rgba(139, 92, 246, 0.15)',
    autoSupportedPlatforms: ['win32', 'linux'],
    proSupported: false,
      },
  telegram: {
    id: 'telegram',
    name: 'Telegram',
    shortName: 'TG',
    color: '#38bdf8',
    tint: 'rgba(56, 189, 248, 0.15)',
    autoSupportedPlatforms: ['win32', 'linux'],
    proSupported: true,
      },
  teams: {
    id: 'teams',
    name: 'MS Teams',
    shortName: 'TM',
    color: '#6366f1',
    tint: 'rgba(99, 102, 241, 0.16)',
    autoSupportedPlatforms: ['win32', 'linux'],
    proSupported: true,
      },
  gmail: {
    id: 'gmail',
    name: 'Gmail',
    shortName: 'GM',
    color: '#ef4444',
    tint: 'rgba(239, 68, 68, 0.15)',
    autoSupportedPlatforms: ['win32', 'linux'],
    proSupported: true,
      },
  custom: {
    id: 'custom',
    name: 'Webhook',
    shortName: 'WB',
    color: '#f59e0b',
    tint: 'rgba(245, 158, 11, 0.15)',
  },
};
