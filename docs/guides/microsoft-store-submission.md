# Microsoft Store submission for OpenTaskbar

## Partner Center checklist

- [ ] Open the reserved product in Partner Center and compare **Product identity** with [the MSIX manifest](../../packaging/msix/AppxManifest.Rust.xml). Verify `Identity Name`, `Publisher`, and `PublisherDisplayName` character for character. The repository currently uses `Alicanztrk.OpenTaskbar.Rust` and `CN=EC415AE9-D8C2-4B79-8301-6B26DC5D8D0C`. Confirm those values against the product selected for upload.
- [ ] Build the unsigned x64 and x86 MSIX packages using the [release workflow](../../README.md#build-and-check-it). Check the generated manifests, package architectures, and versions before uploading the files from `artifacts/msix-rust/`.
- [ ] Complete Pricing and Availability, Properties, Age Ratings, Packages, and the localized Store listings. Provide accurate descriptions, screenshots, a logo, and support information. Complete the branding decisions below before uploading listing assets.
- [ ] Enter the [OpenTaskbar privacy policy](https://github.com/alztrk/opentaskbar/blob/master/PRIVACY.md) as the **Privacy policy URL**. Open the link while signed out and confirm it matches the policy linked from **Settings → About**.
- [ ] Enter the applicable capability justification and certification notes below. Compare the named capabilities with the **generated** package manifest before submitting.
- [ ] Complete the clean-VM and Windows App Certification Kit checks below. Keep the package version, OS build, architecture, and reports with the submission record.

[Microsoft Store readiness checklist](https://learn.microsoft.com/en-us/windows/apps/publish/store-readiness-checklist) · [Create an MSIX submission](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/create-app-submission)

## Capability justification

The generated MSIX declares `runFullTrust` (restricted), `userNotificationListener` (sensitive; Windows asks the user before access) and the `radios` and `location` device capabilities. Paste the matching text in Partner Center's justification fields.

**Full trust (`runFullTrust`)**. Paste this in the justification field for `runFullTrust`.

> OpenTaskbar is a native Windows desktop dock and taskbar utility. It uses Win32 desktop APIs to enumerate and activate top-level windows across applications, integrate with the Explorer taskbar, reserve screen space through AppBar, and display dock windows alongside other desktop apps. These are core features that require desktop access beyond an AppContainer. OpenTaskbar runs as the signed-in user without requesting administrator privileges for normal operation. On normal exit it restores the Windows taskbar and releases its AppBar reservation. Explorer tray menus are reached only through user-initiated UI Automation requests; the Store build never creates a `Shell_TrayWnd` window, intercepts `Shell_NotifyIcon` traffic or relaxes UIPI for tray messages.

**Notification listener (`userNotificationListener`)**, **Radios (`radios`)** and **Location (`location`)**. `userNotificationListener` is a sensitive capability, so justify it even though Windows also asks the user before granting access. Use the matching paragraphs from the certification notes below for all three.

[Microsoft app capability declarations](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/app-capability-declarations)

## Notes for certification

The checked-in manifest declares `runFullTrust`, `userNotificationListener`, `radios` and `location`. Remove the matching paragraph if a capability is dropped from the submitted package, and verify each permission flow on a clean VM.

> OpenTaskbar launches from the Start menu and its core dock works without an account. Open a desktop application and use the dock to switch to it. In **Settings → Preferences → Check for updates**, **Open Microsoft Store** opens the Store updates page. The packaged app receives updates through Microsoft Store. **Settings → About → Privacy Policy** opens the public policy.
>
> **Radios (`radios`)**. The dock reads supported radio state and lets users change supported Wi-Fi and Bluetooth radio settings when they select a control. The app uses Windows radio APIs and respects Windows permission and device limits. Radio state stays on the device.
>
> **Location (`location`)**. Only when the user selects **Detect location** in the weather settings, the app asks Windows for one position fix through the in-process WinRT `Geolocator` API to fill the weather city. It may send coordinates to the BigDataCloud reverse-geocoding service to identify the city. Users can deny location and choose a city manually.
>
> **Notification listener (`userNotificationListener`)**. When the user enables notification mirroring and allows Windows access, the app reads Windows notification metadata and text to display the notifications in the dock. Notification content stays on the device and is never transmitted.
>
> **Low-level input hooks**. `WH_KEYBOARD_LL` supports the Windows-key tap, dock slot shortcuts, hardware volume keys when the dock volume display is enabled, and Escape to cancel a dock drag. `WH_MOUSE_LL` supports dock-edge reveal and mouse-wheel actions over dock controls. Input is processed locally for these actions. OpenTaskbar does not record keystrokes, keep a history of mouse input, or transmit either.
>
> **System tray menus**. Right-clicking a background app in the dock opens that app's own tray menu. The Store build locates the app's button in Explorer's notification area with Microsoft UI Automation (`IUIAutomation`) and, only in response to that click, asks Explorer to show the button's context menu (`IUIAutomationElement3::ShowContextMenu`; a targeted right-click on the classic Windows 10 tray toolbar). This path reads no other process's memory. The community build's `live_tray` observer (a forwarding `Shell_TrayWnd` window, tray `WM_COPYDATA` interception, a UIPI exception for it and a startup `TaskbarCreated` re-registration broadcast) is compiled out of `--features store` builds, and `cargo xtask gate policy` enforces that isolation. When the Windows taskbar is hidden or the icon sits in a closed overflow flyout, the dock shows its own menu instead.

[Microsoft MSIX certification process](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-certification-process)

## Clean-VM verification

- [ ] Start from a clean Windows snapshot with Microsoft Store available, no prior OpenTaskbar install, and no developer tools needed for the install and launch smoke test. Exercise both submitted architectures on supported Windows configurations.
- [ ] Install a Store flight when available or use a separately signed test copy of the release MSIX. For sideloading, the test certificate subject must match the manifest publisher. Trust the public test certificate only on the test VM and keep the upload packages unsigned.
- [ ] Launch from Start as a standard user. Verify dock rendering, window switching, taskbar replacement and restoration, and startup registration if enabled. Exit and relaunch before any optional service sign-in.
- [ ] Verify the two automatic update switches and portable download action are absent. Open **Settings → Preferences → Check for updates → Open Microsoft Store** and confirm the Store opens its updates page. Open the privacy policy from **Settings → About**.
- [ ] Exercise supported radio controls. For capabilities in the submitted MSIX, test location and notification mirroring with permission both granted and denied. Confirm manual city selection still works after denial.
- [ ] Run the Windows App Certification Kit (WACK) on each submitted architecture using the matching release package. Save the reports, address failures, and rerun after changes.
- [ ] Quit and uninstall the package in Windows Settings. Verify the dock no longer launches at sign-in, the Windows taskbar is visible, and the desktop work area is restored. Check shared preferences separately because the app stores them under `%LOCALAPPDATA%\OpenTaskbar` for both portable and packaged builds. Restore the snapshot before reinstalling.

[Microsoft guidance for local testing and WACK](https://learn.microsoft.com/en-us/windows/apps/publish/fix-submission-failures)

## Resolved

- The packaged startup task ID is reconciled: the manifest's `desktop:StartupTask` and the WinRT `StartupTask` lookup both use `OpenTaskbarStartup`. Still verify start-at-sign-in on the clean VM.

## Open maintainer decisions

- Decide whether to rename **Dynamic Island** in the listing and localized UI. Review the name, screenshots, and captions together so they describe the shipped feature consistently.
- Review third-party AI names and icons in the UI and listing. Confirm that any retained use follows the providers' brand terms and communicates compatibility without implying endorsement. Replace any assets the project cannot use.
- Confirm the final Store product name, publisher display name, and package identity with the owner of the Partner Center product. Resolve any discrepancy before building submission packages.
- Decide whether native location and notification mirroring are part of the Store release, then align the packaged manifest, test results, and certification notes with that decision.
- The manifest and WinRT lookup both use `OpenTaskbarStartup`. Keep this ID aligned if either side changes.
