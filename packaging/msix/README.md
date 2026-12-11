# OpenTaskbar

OpenTaskbar is a customizable floating dock and widget shell for Windows. It
replaces the Windows taskbar with a modern dock: pinned and running apps,
live window previews, system tray access, Start/Search/Quick Settings
anchoring, a Dynamic Island style widget surface, themes, and dozens of
widgets (weather, media, clipboard history, network monitor, markets, AI
usage, finance, developer tools, and user-created custom widgets).

This Microsoft Store package is the same application as the builds published
on the project GitHub page: identical features, widgets, settings, themes,
and behaviour. The only differences are platform lifecycle mechanics —
installation, removal, signing, and updates are handled by Microsoft Store.

## Privacy

OpenTaskbar has no developer-operated collection service, no analytics, no
telemetry, and no advertising. Optional widgets only contact their provider
after you enable and configure them; credentials you enter are stored
locally, encrypted with Windows DPAPI, and sent only to that provider.
Location is requested only when you choose "Detect location" in the weather
settings, and notification mirroring only runs when you enable it and grant
Windows permission.

Full details: see `PRIVACY.md` in the project repository
(https://github.com/alztrk/opentaskbar/blob/master/PRIVACY.md).

## Restoring the Windows taskbar

Replacing the Windows taskbar is opt-in: OpenTaskbar asks on first launch
before it ever hides the native taskbar, and declining leaves it untouched.
OpenTaskbar exits cleanly from its tray/settings UI and restores the native
Windows taskbar and screen work area whenever it closes. A packaged watchdog
process restores the taskbar if the dock ever exits unexpectedly. Turning
"Replace Windows taskbar" off in Settings also brings the native taskbar
back immediately. Uninstalling the package from Windows Settings removes
the app and its startup registration.

## Support

Issues and questions: https://github.com/alztrk/opentaskbar/issues

## License

MIT. See `LICENSE`. Third-party components, fonts, and assets are listed
with their licenses in `NOTICE`.
