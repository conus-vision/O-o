# O!o! — Windows tray alerts, voice typing and AI replies

**O!o! 1.0 Alpha 2, Update 1** brings unread alerts from WhatsApp, Viber, Telegram, Microsoft Teams and Gmail to the Windows system tray. Star important contacts, set quiet hours and give VIPs a separate sound. In **AI Composer** you can [dictate a reply](#dictate-a-reply) on your PC, edit it and translate it before inserting it in the chat.

[Как надиктовать ответ по-русски](docs/dictation-ru.md) · [Website](https://o-o.conus.vision/) · [Changes in Alpha 2](docs/alpha-review.md#alpha-2)

[Download Windows x64 EXE](https://github.com/conus-vision/O-o/releases/download/v1.0.0-alpha.2.1/O-o-1.0-Alpha-2-Update-1-windows-x64.exe) · [Release notes and SHA-256](https://github.com/conus-vision/O-o/releases/tag/v1.0.0-alpha.2.1) · [Watch the 40-second demo](https://github.com/conus-vision/O-o/releases/download/v1.0.0-alpha.1/O-o-1.0-Alpha-demo.mp4) · [Report an issue](https://github.com/conus-vision/O-o/issues)

## Who is it for?

If you work with clients in several languages, the important message might be buried in a busy chat list. In the demo, a designer stars a client, reads her French question in English, accepts a suggested ending with Tab and reviews the French draft before sending. The interface is the app’s own. Messages and model responses are examples.

Support teams can set reminders for customers and let urgent contacts through after hours. Notification rules work without an AI model.

O!o! starts in the notification area without opening an empty panel. The tray icon changes when a new alert arrives. Left-click it to see the panel. Right-click it for settings, a manual check, pause controls, **About** or **Quit**. Closing Settings keeps the tray app running.

## Install on Windows

1. Use Windows x64 with the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Save the standalone EXE to a permanent folder. There is no setup wizard.
2. The alpha is unsigned. In PowerShell, run `Get-FileHash .\O-o-1.0-Alpha-2-Update-1-windows-x64.exe -Algorithm SHA256` and compare the result with the release checksum. Windows may show a publisher warning. Follow your device’s security policy.
3. Run the EXE. Look for the eyes in the notification area, including the hidden icons menu. Right-click **O!o! → Settings**, then select **Inbox → Test VIP** to check local alerts.

When upgrading, quit your previous copy first. Update 1 still displays `1.0.0-alpha.2` in **About**. Use the filename and checksum to identify this build. To remove the app, turn off **Start at login**, quit from the tray and remove the executable. Settings and credentials are stored separately.

## Set up notifications

- **General → Language** starts in English regardless of the Windows language. Choose English, Українська, Français or Русский to save your preference for future launches. Click outside the list, press **Esc** or press **Tab** to dismiss it without changing the language.
- **About** in the tray menu shows the running version, a description and contact details. Drag the header to move the popup. The information button in Settings shows the same details. Press **Esc** or click **×** to close.
- **Services** enables each app. Start with **Auto** and allow Windows notifications in Windows Settings and in each messaging client. The first scan is quiet. Try **Check now** after a real message arrives.
- **Inbox** lets you star a sender, classify them as normal or ignore them. Marking a message read only acknowledges it in O!o! Opening a service may open its main window.
- **Contacts** supports exact, substring and regular expression rules. Choose **VIP only** to filter other senders or **Quiet + VIP** to keep ordinary alerts in the inbox without sounding a reminder. Sender rules need a name or address. A badge count alone cannot identify a contact.
- **General** controls volume, sounds, popup behavior, repeated reminders, quiet hours, VIP exceptions, preview privacy, theme and startup. A timed pause silences sounds and reminders. Some popups can remain visible.
- **AI** opens the [reply composer](#write-a-reply-with-ollama) and has separate settings for your writing language and the translation target.

## Write a reply with Ollama

For local inference, use a locally installed model in Ollama. The assistant also supports an OpenAI-compatible server, Gemini and Claude. If you select a remote service, it can receive your messages and draft. Review the [privacy notes](#privacy-and-local-data) before enabling it.

1. Start Ollama with a chat model installed. In **Settings → AI**, enable the assistant, choose Ollama, check the server URL (normally `http://127.0.0.1:11434`) and select the model. Choose your writing language and enable autocomplete.
2. Focus a message field in your chat app and press **Ctrl+Alt+Shift+Enter**. O!o! opens an editor over the original window. Click an incoming message to reply to it. Check the selected output language next to the translation button.
3. Type or dictate your reply. Use **Ctrl+↑** or **Ctrl+↓** to cycle suggestions and **Tab** to accept the visible continuation at the end of the draft.
4. **Ctrl+Enter** inserts the draft. **Ctrl+Shift+Enter** translates and inserts it. **Esc** closes the language menu or cancels the editor. Check the conversation and wording in the receiving app before sending.

O!o! uses the clipboard to insert text. Keep the same conversation open and save important clipboard contents first. See [privacy and local data](#privacy-and-local-data).

### If Ollama is unavailable

When Windows blocks the default local port `11434`, O!o! can run its own temporary Ollama process. This applies only when AI is enabled, Ollama is selected and the server address is `http://127.0.0.1:11434` or `http://localhost:11434`. O!o! uses the existing installation in `%LOCALAPPDATA%\Programs\Ollama` and a free loopback port. Your saved address and Windows environment stay unchanged. Disabling AI, changing providers or choosing **Quit** stops that process. A custom server address is always used as entered.

Keep your draft open. You can still dictate with TinyASR or press **Ctrl+Enter** to insert your text without translation. Once the server responds, select **Retry analysis** next to the error. The draft stays in place.

1. Check the server address in **Settings → AI** and refresh the model list. If you manage Ollama yourself, append `/api/tags` to its address in a browser on the same PC to view installed models. Enter only the base address in O!o!.
2. If Ollama cannot start, check `%LOCALAPPDATA%\Ollama\server.log` for a port binding error. In PowerShell, run `netsh interface ipv4 show excludedportrange protocol=tcp` to see which ports Windows has reserved.
3. If the port is reserved, choose a free port outside those ranges. For a temporary test, quit Ollama and run `$env:OLLAMA_HOST = '127.0.0.1:21434'` followed by `ollama serve` in the same PowerShell window. Set O!o! to `http://127.0.0.1:21434` and refresh the model list. Keep the terminal open during the test.
4. To keep the new port, stop the temporary server and [set OLLAMA_HOST for your Windows user](https://docs.ollama.com/faq#how-do-i-configure-ollama-server) before restarting Ollama. Update any other clients that still point to the old port.

## Dictate a reply

Enable the assistant under **Settings → AI**. Focus your chat input and press **Ctrl+Alt+Shift+Enter**. Speech recognition runs on your PC using [TinyASR](https://github.com/dkaraush/tinyasr). It works independently of the language model used for suggestions and translation. The linked Alpha 1 video shows the keyboard workflow.

1. Choose the language you speak next to **Dictate**. It defaults to your writing language each time you open the editor. The language next to **Translate and insert** controls the output separately.
2. Click **Dictate**. If prompted, click **Download** to get the required files from GitHub (about 35–42 MB on first use). Once ready, click **Dictate** again. Allow microphone access and wait for the timer.
3. Speak for up to 90 seconds. **Stop** adds the final transcript at the caret or replaces your selection. **Esc** or **Cancel** during dictation discards the recording and keeps the original draft. Switching windows during recording also cancels it.
4. Edit the text or dictate another segment. Use **Ctrl+Enter** to insert or **Ctrl+Shift+Enter** to translate and insert. Only send after checking the recipient and draft in the chat app.

Choose one language per recording. English, Russian and Ukrainian share one pack. The other options are Czech, Dutch, French, German, Italian, Japanese, Korean, Mandarin Chinese (simplified script), Polish, Portuguese, Spanish and Turkish.

O!o! checks the SHA-256 hashes of the engine, speech detector and language model before use. WebView2 caches the files for offline recognition. If Windows clears the cache, the app will offer to download them again. If setup fails, check free disk space, access to `raw.githubusercontent.com` and your WebView2 version. For microphone issues check the default input device and Windows microphone access for desktop apps.

**Audio stays on the PC.** O!o! keeps microphone samples in memory only. After recognition, autocomplete can send the draft to your configured AI provider automatically. Translation can also send the text. For local processing, choose a local Ollama server. See [privacy and local data](#privacy-and-local-data).

## Where alerts come from

| Source | What this alpha can read | Limits |
| --- | --- | --- |
| Windows Auto | Available Windows notifications, badges and window titles, including some browser and Phone Link signals | Depends on the client, notification permissions, language and Windows version. Counts can be incomplete or duplicated. |
| WhatsApp and Viber | Auto or a user-configured webhook | No direct account API connector. |
| Gmail | IMAP with an app password or Gmail REST with an OAuth access token | Up to 20 unseen messages for IMAP or 15 REST results per scan. |
| Telegram | Updates addressed to a bot using its token | Does not read a personal Telegram inbox. A bot using another updates consumer may conflict. |
| Microsoft Teams | Microsoft Graph access token with chat access | Uses previews from up to 20 chats. The token test checks identity, which alone does not prove chat access. |
| Webhook | Optional HTTP receiver for your own bridge | Disabled by default. No phone client is bundled. |

For supported connectors, expand the service, select **API** or **Both**, enter the required details, run **Test** and save the credential. Supply your own tokens. The alpha has no interactive OAuth sign-in or automatic token renewal.

## Privacy and local data

Auto mode reads local Windows signals. Hiding previews controls what is displayed. Rules, preferences, the optional AI profile and webhook token are stored in `%APPDATA%\o-o\o-o-config.json`. Service and AI credentials use Windows Credential Manager. Keep configuration files and screenshots with personal content out of issue reports.

The optional webhook listens on **all network interfaces over unencrypted HTTP**. Use a trusted network and restrict access with your firewall. Send the token in an Authorization Bearer header. Never publish the sample command with a real token.

The AI composer can read text from the foreground app and use OCR. A chosen AI provider may receive chat context, draft text and profile fields. Vision mode can include a screenshot. The initial provider is local Ollama. Disable the assistant if you do not want to use it. Pasting uses the Windows clipboard. Review the [alpha limitations](docs/alpha-review.md) before using sensitive data.

## Verification

The author used the earlier composer with local Ollama. Alpha 2 tests use simulated chats and provider responses, real TinyASR models and synthetic speech in English, Russian, Ukrainian and French. See [test scope and remaining issues](docs/alpha-review.md).

| Checked for this release | Still needs hands-on testing |
| --- | --- |
| TypeScript and production Vite build, 14 Vitest tests, 44 Rust tests | Fresh Windows installations, WebView2 setup, autostart, sound, system tray and multi-monitor behavior |
| Chromium and Edge dictation with prerecorded speech, all 15 language sessions with silence, offline reuse, cache corruption, cancellation, microphone denial and late permissions | Physical microphones, native WebView2 permission prompts and recognition accuracy across languages, accents and noisy rooms |
| Rule priority, quiet hours, VIP reminders, local acknowledgment, synthetic toast XML, SQLite notification data, badges and window counts | Live Windows clients, Phone Link, end-to-end delivery, startup permissions and real-world duplicate rates |
| Authenticated webhook requests on loopback, token rotation, oversized request rejection, email parsing, AI response parsing and stale composer session rejection | Phone automation, Gmail, Teams, Telegram bots, online LLMs, real OCR accuracy and paste behavior in each chat client |
| Main React UI in Chromium with simulated Tauri data, all five tabs, language changes and About in four languages | Native WebView2 usability with assistive technology and editorial review by native speakers |

## Roadmap

Next priorities are a clean-PC test matrix, better reporting of connector failures, safer webhook setup, and improved consistency between Windows signals and API results. Later candidates include token renewal, installer signing and better platform coverage. These are plans with no promised dates. See the [code review](docs/alpha-review.md) for outstanding issues.

## Build from source

Use Node.js and npm, Rust 1.88 or newer with the MSVC toolchain, Visual Studio C++ build tools, a Windows SDK and WebView2. From the repository root, run

```powershell
npm ci
npm run typecheck
npm test
cargo test --locked --lib --manifest-path src-tauri/Cargo.toml
npm run tauri:dev
```

Stop the development app before building. To create a standalone Windows executable, run

```powershell
npm run tauri:build -- --no-bundle
```

The default output is `src-tauri/target/release/o-o.exe`. If another copy is running from that path, quit it or set a different `CARGO_TARGET_DIR` before building. See [browser tests](docs/alpha-review.md#alpha-2) for optional voice and composer checks.

### Speech components

The executable contains the integration code. On request it downloads the WebAssembly runtime and model files directly from [TinyASR revision 8bdecc4](https://github.com/dkaraush/tinyasr/tree/8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0). TinyASR and its models are provided under [GPL v3 or later](https://github.com/dkaraush/tinyasr/blob/8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0/LICENSE) with [additional app store permission](https://github.com/dkaraush/tinyasr/blob/8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0/LICENSE-EXCEPTION.md). See also [Silero VAD](https://github.com/snakers4/silero-vad) and [model attribution](https://huggingface.co/TelegramMessenger/TinyASR).

Created by **Conus Vision**, 2026. Author **Volodymyr Moskvin**.
