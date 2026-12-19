import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AiConfig,
  AppStateSnapshot,
  AutocompleteResult,
  CapturedMessage,
  ComposerSessionPayload,
  ContactRule,
  ContactRuleRole,
  ContextAnalysisResult,
  LlmProviderKind,
  MessengerId,
  MessengerSettings,
  NotificationPreferences,
  PopupBehavior,
  PrimaryMessengerId,
  ProTestResult,
  SoundId,
  UnreadItem,
  WebhookConfig,
} from '@shared/types';

export interface AlertDispatchPayload {
  item: UnreadItem;
  soundId: SoundId;
  isReminder: boolean;
  volume: number;
  hidePreview: boolean;
  popupBehavior: PopupBehavior;
}

export interface PopupEventPayload {
  mode: 'alert' | 'panel';
  alert?: AlertDispatchPayload | null;
}

export const EVENT_STATE = 'o-o://state';
export const EVENT_ALERT = 'o-o://alert';
export const EVENT_POPUP = 'o-o://popup';
export const EVENT_COMPOSER = 'o-o://composer';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function getState(): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('get_state');
}

export async function updatePreferences(
  preferences: NotificationPreferences
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('update_preferences', { preferences });
}

export async function upsertRule(rule: ContactRule): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('upsert_rule', { rule });
}

export async function deleteRule(ruleId: string): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('delete_rule', { ruleId });
}

export async function deleteRules(ruleIds: string[]): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('delete_rules', { ruleIds });
}

export async function moveRulesRole(
  ruleIds: string[],
  role: ContactRuleRole
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('move_rules_role', { ruleIds, role });
}

export async function markPopupSeen(): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('mark_popup_seen');
}

export async function quickRule(
  sender: string,
  messenger: string,
  role: ContactRuleRole
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('quick_rule', { sender, messenger, role });
}

export async function updateMessengerSettings(
  messenger: PrimaryMessengerId,
  settings: MessengerSettings
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('update_messenger_settings', { messenger, settings });
}

export async function saveMessengerSecret(
  messenger: PrimaryMessengerId,
  secret: string
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('save_messenger_secret', { messenger, secret });
}

export async function testMessengerConnection(
  messenger: PrimaryMessengerId,
  secretOverride?: string
): Promise<ProTestResult> {
  return invoke<ProTestResult>('test_messenger_connection', {
    messenger,
    secretOverride: secretOverride?.trim() ? secretOverride : null,
  });
}

export async function updateWebhookConfig(
  webhook: WebhookConfig
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('update_webhook_config', { webhook });
}

export async function regenerateWebhookToken(): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('regenerate_webhook_token');
}

export async function acknowledgeItem(itemId: string): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('acknowledge_item', { itemId });
}

export async function acknowledgeAll(): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('acknowledge_all');
}

export async function setSnooze(
  minutes: number | null,
  permanent = false
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('set_snooze', { minutes, permanent });
}

export async function triggerTestAlert(vip: boolean): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('trigger_test_alert', { vip });
}

export async function refreshNow(): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('refresh_now');
}

export async function openMessenger(messenger: MessengerId): Promise<void> {
  return invoke<void>('open_messenger', { messenger });
}

export async function openMainWindow(): Promise<void> {
  return invoke<void>('open_main_window');
}

export async function hidePopup(): Promise<void> {
  return invoke<void>('hide_popup');
}

export async function resizePopup(height: number): Promise<void> {
  return invoke<void>('resize_popup', { height });
}

export async function revealPopup(height: number): Promise<void> {
  return invoke<void>('reveal_popup', { height });
}

export async function subscribeState(
  handler: (snapshot: AppStateSnapshot) => void
): Promise<UnlistenFn> {
  return listen<AppStateSnapshot>(EVENT_STATE, (event) => handler(event.payload));
}

export async function subscribeAlert(
  handler: (alert: AlertDispatchPayload) => void
): Promise<UnlistenFn> {
  return listen<AlertDispatchPayload>(EVENT_ALERT, (event) => handler(event.payload));
}

export async function subscribePopup(
  handler: (payload: PopupEventPayload) => void
): Promise<UnlistenFn> {
  return listen<PopupEventPayload>(EVENT_POPUP, (event) => handler(event.payload));
}

export async function subscribeComposer(
  handler: (payload: ComposerSessionPayload) => void
): Promise<UnlistenFn> {
  return listen<ComposerSessionPayload>(EVENT_COMPOSER, (event) => handler(event.payload));
}

export async function updateAiConfig(ai: AiConfig): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('update_ai_config', { ai });
}

export async function saveAiSecret(
  provider: LlmProviderKind,
  secret: string
): Promise<AppStateSnapshot> {
  return invoke<AppStateSnapshot>('save_ai_secret', { provider, secret });
}

export async function fetchOllamaModels(baseUrl: string): Promise<string[]> {
  return invoke<string[]>('fetch_ollama_models', { baseUrl });
}

export async function listOcrLanguages(): Promise<string[]> {
  return invoke<string[]>('list_ocr_languages');
}

export async function testAiConnection(secretOverride?: string): Promise<ProTestResult> {
  return invoke<ProTestResult>('test_ai_connection', {
    secretOverride: secretOverride?.trim() ? secretOverride : null,
  });
}

export async function openComposerNow(): Promise<void> {
  return invoke<void>('open_composer_now');
}

export async function getComposerSession(): Promise<ComposerSessionPayload | null> {
  return invoke<ComposerSessionPayload | null>('get_composer_session');
}

export async function openExternalUrl(url: string): Promise<void> {
  return invoke<void>('open_external_url', { url });
}

export async function composerAnalyze(
  sessionId: string,
  forceVision = false
): Promise<ContextAnalysisResult> {
  return invoke<ContextAnalysisResult>('composer_analyze', { sessionId, forceVision });
}

export async function composerAutocomplete(
  messages: CapturedMessage[],
  draft: string,
  targetLang: string,
  replyTo: CapturedMessage | null = null
): Promise<AutocompleteResult> {
  return invoke<AutocompleteResult>('composer_autocomplete', {
    messages,
    replyTo,
    draft,
    targetLang,
  });
}

export async function composerSubmit(
  sessionId: string,
  text: string,
  translateTo: string | null,
  messages: CapturedMessage[],
  replyTo: CapturedMessage | null = null
): Promise<void> {
  return invoke<void>('composer_submit', {
    sessionId,
    text,
    translateTo,
    messages,
    replyTo,
  });
}

export async function composerCancel(): Promise<void> {
  return invoke<void>('composer_cancel');
}
