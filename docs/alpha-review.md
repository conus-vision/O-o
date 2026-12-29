# O!o! 1.0 Alpha 2 code review

Updated 2026-12-29. Scope includes the Windows Tauri service, React windows, the rules engine, credential handling, the webhook and the optional AI composer. Checks use synthetic data unless explicitly indicated.

## Alpha 2

### Tray startup and local Ollama

Manual launch and login both leave the panel hidden. A tray click opens the panel, and a new alert can still show a notification. About uses the popup header, close control and footer in both themes.

On Windows, an access-denied error binding the default local port can indicate a reserved range. The app first checks for an existing listener, then starts the installed Ollama server on an available loopback port only when the default local provider is enabled. Model discovery, health checks, analysis, suggestions and translations use the session address. The address on disk remains unchanged.

The optional test below requires Windows to exclude port 11434, the standard per-user Ollama installation and the local `qwen3.5:4b` model. It exercises model discovery, a synthetic chat request and release of the temporary port.

```powershell
cargo test --locked --lib --manifest-path src-tauri/Cargo.toml windows_ollama_session -- --ignored
```

### Startup and interface language

The Tauri builder registers shared state before it creates any webviews. Each window can request its first snapshot immediately. The settings window only displays a startup error while it lacks valid state.

After `npm run build`, run `python tests/language_smoke.py` with Playwright and Chromium installed. The test starts with a Russian browser locale and no saved preference. It checks the English default, keyboard navigation, dismissal without saving, restoring Russian after a reload and recovery from a failed initial snapshot.

### Follow-up for About and Ollama

The tray opens **About** on demand. Its WebView2 instance uses the browser arguments from the main window so both can share the same profile. The Windows test opens and closes About twice, checks that the window stays visible and verifies that Settings stays hidden. Run it on a Windows desktop with WebView2 installed.

```powershell
cargo test --locked --bin o-o --manifest-path src-tauri/Cargo.toml about_window_lifecycle -- --ignored
npm run build
python tests/about_smoke.py
python tests/composer_smoke.py
```

The two Python tests use Playwright and Chromium with synthetic data. They cover localized About content, closing with Escape, preserving the draft after a connection error and retrying text or vision analysis. The Rust tests exercise a refused local connection and an invalid server address. See [Ollama troubleshooting](../README.md#if-ollama-is-unavailable) for Windows port conflicts.

### Original Alpha 2 checks

- **Voice typing.** The editor starts with the writing language. The microphone language can change independently of the translation target. A local AudioWorklet delivers 16 kHz mono samples to a dedicated TinyASR worker. Partial results stay in the preview. Only the final transcript changes the original selection. The editor blocks paste actions and autocomplete while dictation is active. Stop finishes the current segment. Escape, loss of focus while recording or a new session discards it. A timer ends each segment after 90 seconds.
- **Downloads.** The app asks before downloading missing files from the [pinned upstream revision](https://github.com/dkaraush/tinyasr/tree/8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0). The worker checks file length and SHA-256 on both download and cache reads. The cache `o-o-tinyasr-v10` holds compressed models and the WASM binary. Audio is transient. The configured provider can receive completed drafts when autocomplete resumes or the user requests translation.
- **Failed writes.** Contact rules, service changes and tray pauses previously modified live state before the settings file was saved. A failed change could remove unread items or leave a pause active. The engine now saves the candidate configuration under the same lock before applying it. A regression test simulates a failed save. Unrelated updates also preserve the AI health result.
- **Credential removal.** The previous path ignored keyring deletion failures. It now deletes the legacy fallback first and propagates unexpected errors. Credential status comes from the keyring. Saving a credential no longer depends on an additional settings file write.
- **Editing.** Windows line endings are normalized before applying textarea offsets. The editor distinguishes the speech language from the target language. The fixes from the [composer follow-up](#composer-follow-up) below are included.

The Alpha 2 checks passed 44 Rust and 14 Vitest tests, TypeScript checking and the production Vite build. The browser tests used a simulated Tauri bridge. Chromium transcribed prerecorded English through the real audio pipeline and downloaded the model from GitHub. Microsoft Edge transcribed Russian, Ukrainian and French samples using locally supplied copies of the upstream files. The test clips were synthesized. All nine packs were also verified with silent input across all 15 language selections. These checks do not measure recognition accuracy in real conversations.

After `npm run build`, install Python Playwright and its Chromium browser and run these checks from the repository root. Supply a short English speech file and a word it contains.

```powershell
python tests/composer_smoke.py
python tests/voice_smoke.py path/to/sample.wav --contains hello
python tests/voice_smoke.py path/to/russian.mp3 --language ru --contains документы --edge
```

The voice test supplies an in-memory microphone. It checks selection replacement, suppression of submit, cache reuse, corruption rejection, permission denial, silence, cancellation and a permission grant arriving after the chat changes. Add `--all-languages` to exercise all language packs (about 310 MB). For offline tests use `--assets path/to/files` with the pinned `tinyasr.wasm`, `silero_vad.onnx.gz` and relevant `*.tzf.gz` files together in one directory.

For a native check, use a disposable conversation. Deny microphone access and confirm that the draft survives. Enable access and dictate short phrases in your languages. Check the final text, stop and cancel, change focus, then verify both paste shortcuts. Real microphone drivers, WebView2 permission dialogs, long sessions, live clients and Windows clipboard timing still need hands-on checks.

## Alpha 1 fixes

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

## Composer follow-up

The project owner confirmed a working local Ollama setup before this review. The following changes were made after `v1.0.0-alpha.1` and shipped in Alpha 2.

| Finding | Change and evidence |
| --- | --- |
| Two UTF-8 indexing errors could abort the release process. | Tests reproduced crashes for `«Дякую!»` and `İ` in a tagged response. Quote removal now works on characters. Only ASCII tag names are folded when calculating offsets. |
| Incomplete model output could appear in a translation. | A truncated thinking block produces an error. The loopback Ollama fixture covers legacy request retry, Unicode autocomplete, duplicate removal, translation and empty output. |
| Delayed suggestions could replace newer text. Closing the editor could trigger another request. | Composer requests and cancellations use a session ID. Dropping a session interrupts the client request. The renderer clears stale results on edits, cursor movement, cancellation and successful insertion. A provider may have already processed data it received. |
| Language detection could overwrite the selected target or assume Russian for an English chat. | An explicit choice takes precedence for the current session. Otherwise the selected message, conversation and configured writing language supply the target in that order. Short UI Automation hints no longer suppress an explicitly selected Vision capture. |
| Model discovery could silently replace the configured model and other settings. | Discovery is read-only and ignores results from an earlier URL. AI settings are saved before updating the running configuration. |
| A failed paste hid the draft. Clipboard reads could exceed the allocation. | Detected paste failures reopen the editor. Clipboard decoding is bounded and tested against malformed UTF-16. Capture checks the foreground window and skips fields marked as passwords by UI Automation. Clipboard restoration checks the sequence number. |

The follow-up passed 43 Rust tests, 11 Vitest tests, TypeScript checks and a Vite production build. After `npm run build`, run `python tests/composer_smoke.py` with Python Playwright and Chromium installed. The test uses the built UI with simulated Tauri commands and checks delayed responses, Tab and arrow keys, language selection, cancellation, paste errors and out-of-order model discovery.

Native focus, clipboard timing, Windows OCR and real chat clients still need an end-to-end check of this build. Successful keyboard injection does not prove the receiving client accepted the paste. Password detection depends on the client exposing the field to Windows.

## Remaining findings and incomplete work

| Priority | Area | Current limitation and proposed work |
| --- | --- | --- |
| High | Webhook | Plain HTTP on all interfaces when enabled. A legacy query token is still accepted and the token is stored in the settings file. Add explicit bind controls, protected storage and transport options. |
| High | Composer | Foreground window checks cannot detect another conversation in the same window. The text clipboard path does not preserve every non-text format. Test focus changes and add a copy-only fallback before broad rollout. |
| High | Detection | A failed Windows scan can look like an empty snapshot. Mixed Auto and API sources can double-count an item. Distinguish a failed scan from an empty result and test cross-source deduplication. |
| Medium | Connector accuracy | API pages are capped. Gmail metadata fetch failures may drop a message. Missing Teams read timestamps can inflate counts. Add pagination and explicit partial-result diagnostics. |
| Medium | Configuration | Windows startup, webhook listener changes and the settings file cannot be committed atomically. A failed rollback still needs a recovery flow. |
| Medium | Account setup | No automatic OAuth token refresh, Telegram personal inbox support or bundled phone bridge. Telegram polling offsets are local to the running process. |
| Medium | Shortcuts | A hotkey can be unavailable even if its syntax is valid. Registration errors are recorded internally and need a visible recovery action. |
| Maintenance | Dependencies | Cargo flags future incompatibility in the transitive dependency imap-proto 0.10.2. Evaluate an updated IMAP client before upgrading Rust. |
| Planned | Distribution | The standalone EXE has no publisher signature or bundled installer. Non-Windows scanning lacks Windows feature parity. |

## How to reproduce the checks

Run the commands in the [build instructions](../README.md#build-from-source). For the UI smoke test, open each tab in every language, open About with the information button, close it with Escape, and switch back to English. In Services verify that WhatsApp and Viber offer the bridge instructions and Gmail offers Auto, API and Both. For a real client test, use an expendable test account and synthetic messages. Confirm the observed sender, timestamp, counter and alert sound separately.
