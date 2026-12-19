# O!o! 1.0 Alpha code review

Review date 2026-12-20. Scope includes the Windows Tauri service, React windows, the rules engine, credential handling, the webhook and the optional AI composer. Checks use synthetic data unless explicitly indicated.

## Fixed for this release

| Finding | Change and evidence |
| --- | --- |
| The renderer and tray treated every non-English language as Russian. | Four locales, English fallback, persistent preference, language-specific tray, diagnostics and About. Rust configuration tests and Vitest catalog checks cover the fallback. |
| The composer could use a later conversation when a delayed request completed. | Analysis and insertion require a matching session ID. Cancellation clears the active session. A Rust test covers active, cancelled and replaced sessions. Windows checks foreground focus before pasting. |
| Silent contacts could produce audible repeat reminders in Quiet + VIP mode. | Rust and TypeScript reminder logic now honor the mode. Regression coverage includes an overdue ordinary alert. |
| Rotating a webhook token could race with the old listener on the same port. | In-place rotation, rejection of stale tokens and a 64 KiB request limit. A loopback test checks valid, invalid, rotated and oversized requests. |
| Selecting an unsupported WhatsApp or Viber API mode could stop Windows detection. | Only supported modes are offered. Legacy selections return to Auto. |
| A failed secret save could still show success. | The renderer now waits for successful completion before clearing the input or showing confirmation. |
| Telegram network diagnostics could include request URLs with bot tokens. | Request errors discard URLs. Malformed success responses no longer rely on an unchecked result. |
| Repeated startup writes and late event subscriptions could produce inconsistent UI state. | Preferences only change Windows startup when its value changes. Late subscriptions are disposed on unmount. |
| Very recent alerts could show zero minutes. | Shared relative time formatting handles the entire first minute. |

## Remaining findings and incomplete work

| Priority | Area | Current limitation and proposed work |
| --- | --- | --- |
| High | Webhook | Plain HTTP on all interfaces when enabled. A legacy query token is still accepted and the token is stored in the settings file. Add explicit bind controls, protected storage and transport options. |
| High | Composer | Foreground window checks cannot detect another conversation in the same window. The text clipboard path does not preserve every non-text format. Test focus changes and add a copy-only fallback before broad rollout. |
| High | Detection | A failed Windows scan can look like an empty snapshot. Mixed Auto and API sources can double-count an item. Distinguish a failed scan from an empty result and test cross-source deduplication. |
| Medium | Connector accuracy | API pages are capped. Gmail metadata fetch failures may drop a message. Missing Teams read timestamps can inflate counts. Add pagination and explicit partial-result diagnostics. |
| Medium | Configuration | Several commands update in-memory state before persistence. A failed save may leave different runtime and disk values. Apply a consistent commit and rollback strategy. |
| Medium | Account setup | No automatic OAuth token refresh, Telegram personal inbox support or bundled phone bridge. Telegram polling offsets are local to the running process. |
| Medium | Shortcuts | A hotkey can be unavailable even if its syntax is valid. Registration errors are recorded internally and need a visible recovery action. |
| Maintenance | Dependencies | Cargo flags future incompatibility in the transitive dependency imap-proto 0.10.2. Evaluate an updated IMAP client before upgrading Rust. |
| Planned | Distribution | The standalone EXE has no publisher signature or bundled installer. Non-Windows scanning lacks Windows feature parity. |

## How to reproduce the checks

Run the commands in the [build instructions](../README.md#build-from-source). For the UI smoke test, open each tab in every language, open About with the information button, close it with Escape, and switch back to English. In Services verify that WhatsApp and Viber offer the bridge instructions and Gmail offers Auto, API and Both. For a real client test, use an expendable test account and synthetic messages. Confirm the observed sender, timestamp, counter and alert sound separately.
