# Privacy Policy — OpenTaskbar

Last updated: 2026-12-06

OpenTaskbar is an open-source desktop dock and taskbar utility for Windows, built entirely in Rust. OpenTaskbar has no developer-operated collection service and does not sell user data. The optional connections below go directly from your device to the named services.

## Local storage only

Preferences, pinned apps, widget settings, profiles, themes and diagnostics stay on your device in the shared folder `%LOCALAPPDATA%\OpenTaskbar\`:

- `settings.json` stores preferences and pins. OpenTaskbar preserves unknown keys on save and backs up unreadable files before restoring defaults.
- `log.txt` diagnostics (rotated to `log.old.txt`).
- `Themes\` theme packs, `rust-cache\icon-cache\` extracted icons, and local caches such as `country-city-cache.json` and `wireless-battery-cache.json`.
- `secrets\*.bin` encrypted provider credentials, protected with Windows DPAPI and app-specific entropy.

There is no analytics, telemetry, usage tracking, crash reporting or advertising identifier. No secret, API key, token or password is printed to the log, passed on a process command line, or included in a `.otbackup` archive (which contains only settings and pins, not theme packs).

## Optional network requests

OpenTaskbar only makes outbound HTTPS requests when a relevant feature is enabled or used:

- **Weather widget — Open-Meteo:** OpenTaskbar sends your configured city name and app language to `geocoding-api.open-meteo.com`. It uses the returned city coordinates to request a forecast from `api.open-meteo.com`. The app applies your chosen display units locally. No API key is used.
- **Weather location lookup — Windows location service and BigDataCloud:** only when you select **Detect location** in the weather settings, OpenTaskbar asks Windows for one position fix through the in-process WinRT `Geolocator` API, with your Windows location permission. It never tracks location in the background. Reverse geocoding can send those coordinates and the app language to `api.bigdatacloud.net` to turn them into a city name. Denying Windows location permission keeps the lookup off. You can choose a city manually.
- **Weather and Prayer Times location pickers — CountriesNow:** the settings can fetch country and city lists from `countriesnow.space`, supplying the selected country when requesting cities. Country flags are bundled, and an offline catalog is available.
- **Prayer Times widget — AlAdhan:** when enabled and configured, the widget sends your chosen city and country to `api.aladhan.com`, along with the requested date and prayer-time calculation method. The request uses the chosen city and country in place of device coordinates.
- **Lyrics display — LRCLIB:** when enabled, synced-lyrics lookups send the currently playing track title and artist to `lrclib.net`. Exact-match lookups also include track duration when available.
- **AI usage widgets — provider APIs:** each provider is opt-in. The app queries the provider for quota, plan, or balance when its widget is enabled, when you test the connection, or when you save an API key and the app tests it. Depending on the provider, the app reads a credential from an environment variable, an existing CLI credential file, the GitHub CLI keyring via `gh`, or OpenTaskbar's own secret store. The app reads third-party credential files without changing them and asks you to sign in again when a Claude Code token expires. OpenTaskbar encrypts the credentials it stores locally with Windows DPAPI. Requests send the access credential to the corresponding provider and may also send the ChatGPT account ID. OpenTaskbar does not send prompts, conversations, or source code. Credentials are never sent to the developer, written to diagnostics, or added to backups.

  API-key format checks are local and advisory: they compare the key's documented prefix and, where the provider publishes one, its length and character class. They do not contact the provider or authenticate the key; the connection test is the only authentication step. The warning text never includes the key.

  When you connect a CLI or OAuth account, OpenTaskbar may show the account e-mail, login and subscription/plan that are already present in that tool's local session file (for example Claude Code's `subscriptionType`, Codex's local ID token, or a GitHub Copilot login). It reads these values only for display, never fetches them from the network, and never stores them in OpenTaskbar's own files. An e-mail address is masked by default and is shown in full only after you choose **Show email** in Settings.

  | Provider | Service used by OpenTaskbar |
  | --- | --- |
  | Anthropic (Claude Code) | `api.anthropic.com/api/oauth/usage` |
  | OpenAI (ChatGPT/Codex) | `chatgpt.com/backend-api/wham/usage` |
  | OpenCode Go | `opencode.ai/zen/go/v1/usage` |
  | GitHub Copilot | `api.github.com/copilot_internal/user` |
  | Ollama Cloud | `ollama.com/api/balance` and `ollama.com/api/usage?range=24h` (opt-in, bearer API key) |
  | Kimi | `api.moonshot.ai/v1/users/me/balance` (opt-in, bearer API key) |
  | DeepSeek | `api.deepseek.com/user/balance` |
  | OpenRouter | `openrouter.ai/api/v1/credits` |
  | Cursor | `api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage` and `/aiserver.v1.DashboardService/GetPlanInfo`. If you choose to sign in, your browser opens `cursor.com/loginDeepControl`, and OpenTaskbar polls `api2.cursor.sh/auth/poll` with the login identifier and PKCE verifier. The resulting tokens are stored locally with DPAPI. |

- **Developer widgets:** each widget is off by default and makes read-only HTTPS requests once enabled and configured. Resend reads sent email status from `api.resend.com/emails`. Linear reads assigned issues from `api.linear.app/graphql`. Supabase sends your project reference to `api.supabase.com` for project status and API counts. The three GitHub widgets share one personal access token for notifications, account information, contributions, pull requests and repository stars from `api.github.com`. LeetCode sends your configured public username to `leetcode.com/graphql` for solved problems and activity statistics. Credentials are entered in OpenTaskbar and stored only in its Windows DPAPI secret store. The app sends each credential only to the corresponding provider. It keeps widget results in memory.

- **Update checks — GitHub Releases API (portable builds only):** the portable build may query `api.github.com/repos/alztrk/opentaskbar/releases/latest` or `api.github.com/repos/alztrk/opentaskbar/releases` for version information. When you install an update, it downloads the matching architecture asset from GitHub Releases over HTTPS, including GitHub's download redirects, and verifies its digest. Disable updates in Settings to stop this check. The updater stages files under `%TEMP%\OpenTaskbar\update`. Microsoft Store builds rely exclusively on the Microsoft Store for updates.
- **Net Speed test (user-triggered only):** the speed-test button in the Net Speed widget opens parallel HTTPS streams to `speed.cloudflare.com` to measure download throughput and connection latency. No account or credential is used, and the test measures download traffic only.
- **Custom widgets (optional):** if you add a custom widget, OpenTaskbar runs the program in that widget's folder as a separate process (sidecar), in a kill-on-close Job Object, only after you approve its manifest hash. Editing the manifest revokes that approval. Approving the new hash restarts the sidecar with the updated code. The sidecar program controls its own network requests. The host keeps widget data local. The host only fulfills requests for stored DPAPI-encrypted secrets under the requesting widget's own `widget:<slug>:` namespace, using names such as `widget:<slug>:<key>`. Requests outside that namespace receive an empty result. The host returns the value over the local sidecar connection and does not log it or send it to the developer. Sidecar stderr goes to the local log. Sidecars are not fully sandboxed, so only install widgets from sources you trust. See [docs/guides/custom-widgets.md](docs/guides/custom-widgets.md).

- **Local wireless-battery providers (loopback only):** when a supported gaming headset/controller utility is present, the dock reads its battery level from a local loopback endpoint (`127.0.0.1`) exposed by that utility on your machine. No data is sent off the device by OpenTaskbar for these providers.
- **Wireless peripheral battery (local HID):** for supported wireless headsets, mice and keyboards (for example ASUS ROG OMNI receivers), the dock sends the vendor's battery-status query over the device's local HID interface and reads the reply. It does not change device settings or firmware. Battery levels stay on the device (in memory and the local `wireless-battery-cache.json`) and are never transmitted.

Opening a provider dashboard, the GitHub repository or privacy policy, or Microsoft Store hands the link to Windows. The browser or Store handles those connections.

## Permissions

OpenTaskbar runs as a full-trust desktop application (`runFullTrust`) to replace/hide the Explorer taskbar and reserve an AppBar work area, enumerate and activate windows, render a layered dock above them, support Start/Search/Control Center anchoring, and read local device state for widgets such as audio, media, battery, network speed and radios. Location access is opt-in through Windows. Radio toggles and Night Light use Windows APIs on your machine only.

- **Desktop and input:** the dock reads local window and application details to show running apps, icons and jump lists. Low-level keyboard and mouse hooks handle dock shortcuts, reveal gestures and local controls. OpenTaskbar does not record or transmit a history of input.
- **System and media widgets:** widgets read local system statistics and Windows media session metadata, playback state and artwork. Audio controls use local audio session state, and the audio waveform can sample local playback. OpenTaskbar keeps this information on the device, except for the track details sent when lyrics lookups are enabled.

- **Camera and microphone privacy dots:** OpenTaskbar reads Windows' local `CapabilityAccessManager\ConsentStore\webcam` and `CapabilityAccessManager\ConsentStore\microphone` registry entries to show when apps are using those devices. It reads these entries without changing them or capturing audio or video. The registry information stays on the device and is never transmitted.
- **Notification mirroring:** when enabled in a packaged build and allowed by Windows, `UserNotificationListener` reads notification metadata and text from Windows to display the notifications locally. Portable builds can show local shell alerts instead. Notification data stays on the device and is never transmitted.

## Contact

For questions or privacy requests, open an issue on the project repository:

https://github.com/alztrk/opentaskbar/issues
