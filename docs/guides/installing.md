# Installing OpenTaskbar

OpenTaskbar ships three ways to run the dock. All of them work on Windows 10
(2004+) and Windows 11 without administrator rights.

| Asset | What it is | When to use it |
| :--- | :--- | :--- |
| `OpenTaskbar-vX.Y.Z-stable-win-x64.msi` | Per-user installer (x64) | Most people; choose any install folder |
| `OpenTaskbar-vX.Y.Z-stable-win-x86.msi` | Per-user installer (32-bit Windows) | 32-bit systems |
| `OpenTaskbar-vX.Y.Z-stable-win-x64.exe` | Portable executable | No install at all; run from any folder |
| `OpenTaskbar-vX.Y.Z-stable-win-x64.zip` | Portable EXE + README + LICENSE | Archiving, Scoop, manual deployment |
| `OpenTaskbar_X.Y.Z.0_{x64,x86}.msix` | Store-ready package | Store / sideloading workflows |

Downloads are on the [releases page](https://github.com/alztrk/opentaskbar/releases).

## Using the MSI installer

1. Download the MSI that matches your Windows (x64 for almost every modern PC).
2. Double-click it and follow the wizard. On the **Destination Folder** page,
   click **Browse** to install into any folder you can write to.
3. Optionally leave **Launch OpenTaskbar** checked on the last page to start the
   dock immediately.

The installer adds a Start Menu entry **and** a desktop shortcut, and registers
OpenTaskbar under Settings → Apps → Installed apps for repair or uninstall. The
default destination is `%LOCALAPPDATA%\Programs\OpenTaskbar`; nothing is written
to `Program Files`, so no elevation prompt appears. Your settings, themes and
watchdog still live in the shared `%LOCALAPPDATA%\OpenTaskbar\` folder.

Installing a newer build (dev or stable) replaces the older one automatically.
The installer keeps the folder you chose and installs the new files before
removing the old product, so a failed upgrade leaves the previous version
installed. User data is not removed by upgrades or uninstalls.

OpenTaskbar is per-user only. The installer rejects `ALLUSERS=1` or `ALLUSERS=2`
with a localized message; install it while signed in as the user who will run
the dock.

## Choosing another language for the installer

The base MSI uses English dialogs. Each release also contains small language
transforms (`.mst`), one for every other app locale: `de-DE`, `es-ES`, `fr-FR`,
`it-IT`, `ja-JP`, `ko-KR`, `nl-NL`, `pl-PL`, `pt-BR`, `ru-RU`, `tr-TR`, `uk-UA`,
`zh-CN` and `zh-TW`. A transform is only a few tens of kilobytes; it changes the wizard
text without duplicating the 24 MB executable.

Apply one at install time, next to the MSI:

```powershell
msiexec /i OpenTaskbar-v0.3.5-stable-win-x64.msi TRANSFORMS=OpenTaskbar-v0.3.5-stable-win-x64-tr-TR.mst
```

Keep the same `TRANSFORMS=` argument when you repair or uninstall that copy:

```powershell
msiexec /x OpenTaskbar-v0.3.5-stable-win-x64.msi TRANSFORMS=OpenTaskbar-v0.3.5-stable-win-x64-tr-TR.mst
```

## Silent installation (IT / scripts)

```powershell
$msi = 'OpenTaskbar-v0.3.5-stable-win-x64.msi'
msiexec /i $msi /qn /norestart INSTALLFOLDER='D:\Apps\OpenTaskbar'
```

Use the same `INSTALLFOLDER` value when uninstalling; the installer records the
chosen folder in the registry so cleanup removes the right files. Add
`TRANSFORMS=...` if you installed with a language transform. The MSI is
per-user, so it must be run as the user who will use the dock.

## Package managers

Stable releases include three generated winget manifests (`*-winget-installer.yaml`,
`*-winget-default.yaml`, `*-winget-version.yaml`) and a
`*-scoop.json`, all with hashes taken from `checksums.txt`. The winget files
match the `installer` / `defaultLocale` / `version` layout expected by
[winget-pkgs](https://github.com/microsoft/winget-pkgs); rename them to
`OpenTaskbar.OpenTaskbar.installer.yaml`, `OpenTaskbar.OpenTaskbar.locale.en-US.yaml` and
`OpenTaskbar.OpenTaskbar.yaml`, respectively when submitting. Submission to
winget-pkgs and a Scoop bucket is manual; until it is accepted, the commands
below are not yet available:

```powershell
winget install --id OpenTaskbar.OpenTaskbar
scoop install opentaskbar
```

## Troubleshooting

- **Windows SmartScreen warns about an unsigned installer.** The project generates unsigned MSIX packages for Store submission; Microsoft Store signs distributed packages. Community MSI and portable EXE files are unsigned.
  Verify the download source and compare its SHA-256 with `checksums.txt` before deciding whether to run it.
- **"Destination Folder" is greyed out during repair/uninstall.** That is
  expected; the folder is restored from the recorded value. To move the app,
  uninstall it and install again into the new folder.
- **The dock disappeared.** Run `OpenTaskbar.exe --restore`, or simply restart
  OpenTaskbar; the native taskbar is restored automatically when the app exits.
- **I want no installer at all.** Use the portable EXE from the same release;
  it behaves identically and has its own update check.
