# Privacy Policy — OpenTaskbar

Last updated: 10 December 2026

## The short version

- OpenTaskbar does not collect your data and does not send it to us. There is no account, analytics, advertising, or crash reporting.
- Your settings and widget data stay on this device.
- Some features talk directly to outside services (weather, markets, email, and so on). They only do this when you turn them on and set them up.
- You can stop any of this at any time by turning the feature off, disconnecting it in Settings, or deleting the app data folder.

## What stays on your device

OpenTaskbar stores its settings, pinned apps, widget data, themes, and logs in `%LOCALAPPDATA%\OpenTaskbar\`. Nothing in that folder is sent to us.

- The diagnostic log (`log.txt`, capped at 512 KB with one rotated backup) records local operational events — process start records (process and parent ids, exe name, truncated command-line arguments), app-bar and shell transitions, and widget errors — purely so problems can be diagnosed on your device. It is never uploaded, and API keys are never written to it.

- API keys you enter are stored encrypted for your Windows account only. They are not put in the settings file, logs, or backups.
- If you turn on Clipboard History, copied text and images are kept on this device only (up to 50 items, kept for 1–30 days by your choice; pinned items stay until you remove them).
- Notes, to-dos, and File Drop entries are local. File Drop stores file paths, not file contents, and clearing it does not delete the original files.

## When a feature talks to a service

Each feature sends only what it needs for that feature, directly to the service you chose. That service's own privacy policy applies to what it receives.

- **Weather and prayer times:** the city and country you picked, plus your app language. Your exact location is only requested if you tap "Detect location."
- **Markets, stocks, finance, and analytics widgets:** the symbols, tickers, or API keys you configure, sent to providers such as Binance, Kraken (`api.kraken.com`), MarketData (`api.marketdata.app`), Stripe, or Plausible. Off until you enable and configure them.
- **Lyrics:** the currently playing track title and artist, sent to LRCLIB (`lrclib.net`).
- **Social and developer widgets (YouTube, Twitch, Kick, GitHub, Linear, and similar):** the channel names or usernames you enter, and your API key if you add one, sent to that service. Twitch lookups go to `gql.twitch.tv`.
- **AI usage widgets:** only if you connect an account. Sign-in happens in your own browser or terminal — we never see the credentials you type there.
- **Email (Outlook):** only after you connect an account. Mail details are read from Microsoft (`graph.microsoft.com`) to show in the widget, and disconnecting removes the stored sign-in.
- **Calendar:** only the feed link you give us, sent to that feed's host.
- **Updates:** non-Store builds check GitHub Releases for a new version. Store builds update through the Microsoft Store instead.
- **Custom widgets:** a custom widget you approve runs its own program, which handles its own connections. We recommend only using custom widgets from sources you trust.

## Permissions and local features

To hide the Windows taskbar and show the dock, OpenTaskbar runs as a full-trust desktop app. It reads window and app details, media playback, and system stats locally to show widgets and shortcuts. It does not keep a history of your typing or clicks.

- Screen previews, the minimize effect, and the optional Screenshot widget capture images locally only. Genie snapshots stay in memory for up to five minutes and are never written to disk. Captures are not uploaded or logged.
- The per-process network monitor is optional and installs an elevated helper only after you approve a Windows prompt. Its traffic counters stay on this device.
- Camera/microphone indicators and notification mirroring read Windows' local state and stay on this device.

## Deleting your data

- Turn off a widget or disconnect an integration in Settings to stop its requests and remove its stored keys.
- Delete the `%LOCALAPPDATA%\OpenTaskbar` folder to remove all local data, including settings, history, and logs.

## Contact

Questions or privacy requests: https://github.com/alztrk/opentaskbar/issues
