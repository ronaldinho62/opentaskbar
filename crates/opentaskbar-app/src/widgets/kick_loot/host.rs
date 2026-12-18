//! The hidden WebView2 of the Kick Loot widget, on its own STA thread.
//!
//! The window is cloaked (DWM never draws it) but "shown", so Chromium keeps the
//! page visible and the player running. Every Kick request runs inside the page
//! (`ExecuteScript` + `chrome.webview.postMessage`), with the profile's own
//! session and Cloudflare clearance, exactly like a browser tab.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2,
    ICoreWebView2_8, ICoreWebView2Controller, ICoreWebView2Deferral, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions, ICoreWebView2WebResourceRequestedEventArgs,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler,
    NavigationCompletedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{
    CloseHandle, E_POINTER, ERROR_BUSY, HWND, LPARAM, LRESULT, RECT, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE,
    GetClientRect, GetMessageW, GetSystemMetrics, KillTimer, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w};

use super::images;
use super::parse::{self, ChallengeStatus};
use super::{Phase, update};

/// Requests to the player thread.
pub(super) enum Cmd {
    /// Watch the first live channel of this list.
    Configure(Vec<String>),
    /// Close the player and end the thread.
    Stop,
    /// Show the sign-in window.
    Login,
    /// Read the cases unless the last read is younger than this.
    Refresh(Duration),
}

const WM_APP_CMD: u32 = WM_APP + 0x4b;
const TICK_TIMER: usize = 1;
const REFETCH_TIMER: usize = 2;
const TICK: Duration = Duration::from_secs(60);
/// How often the channel list is asked who is live.
const LIVE_CHECK_EVERY: Duration = Duration::from_mins(5);
/// A live check or case read whose answer has not come back after this long is
/// treated as lost (the page navigated away or the request hung) and runs again.
const PENDING_TIMEOUT: Duration = Duration::from_secs(90);
/// Ticks without the video moving before the player page is loaded again.
const STALL_RELOAD_TICKS: u32 = 3;
/// A read of the cases after claiming waits this long.
const AFTER_CLAIM: Duration = Duration::from_secs(10);

const PROFILE_DIR: &str = "kick_webview";
const BROWSER_ARGS: &str = "--mute-audio --autoplay-policy=no-user-gesture-required \
    --disable-background-media-suspend --disable-renderer-backgrounding \
    --disable-background-timer-throttling --disable-backgrounding-occluded-windows \
    --disable-features=CalculateNativeWinOcclusion";

/// Keeps `document.visibilityState` "visible", so the player never pauses.
const VISIBLE_JS: &str = r"try {
  Object.defineProperty(Document.prototype, 'visibilityState', { get() { return 'visible'; }, configurable: true });
  Object.defineProperty(Document.prototype, 'hidden', { get() { return false; }, configurable: true });
  window.addEventListener('visibilitychange', e => e.stopImmediatePropagation(), true);
} catch (e) {}";

/// Session header shared by the Kick API scripts.
const AUTH_JS: &str = r"const m = document.cookie.match(/(?:^|;\s*)session_token=([^;]+)/);
  const h = { 'Accept': 'application/json', 'x-app-platform': 'web' };
  if (m) h['Authorization'] = 'Bearer ' + decodeURIComponent(m[1]);";

struct Handle {
    tx: mpsc::Sender<Cmd>,
    thread_id: u32,
}

static HANDLE: Mutex<Option<Handle>> = Mutex::new(None);

/// Sends `cmd` to the player thread, starting it first unless it is a stop.
pub(super) fn send(cmd: Cmd) {
    let Ok(mut guard) = HANDLE.lock() else {
        return;
    };
    if guard.is_none() {
        // Only a channel list or a sign-in starts the player.
        match cmd {
            Cmd::Configure(_) | Cmd::Login => {}
            Cmd::Stop => {
                update(|s| {
                    s.phase = Phase::Off;
                    s.channel = None;
                });
                return;
            }
            Cmd::Refresh(_) => return,
        }
        match spawn() {
            Some(handle) => *guard = Some(handle),
            None => return,
        }
    }
    let stop = matches!(cmd, Cmd::Stop);
    let Some(handle) = guard.as_ref() else {
        return;
    };
    if handle.tx.send(cmd).is_err() {
        *guard = None;
        return;
    }
    // SAFETY: posting to a thread id is thread-safe and fails harmlessly once the
    // thread is gone; the command waits in the channel either way.
    unsafe {
        let _ = PostThreadMessageW(handle.thread_id, WM_APP_CMD, WPARAM(0), LPARAM(0));
    }
    if stop {
        *guard = None;
    }
}

fn spawn() -> Option<Handle> {
    let (tx, rx) = mpsc::channel();
    let (id_tx, id_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("otb-kick-loot".to_owned())
        .spawn(move || {
            // SAFETY: plain thread-id query.
            let _ = id_tx.send(unsafe { GetCurrentThreadId() });
            run(&rx);
        })
        .ok()?;
    let thread_id = id_rx.recv().ok()?;
    Some(Handle { tx, thread_id })
}

/// Everything the player thread keeps between messages.
#[allow(clippy::struct_excessive_bools)]
struct App {
    hwnd: HWND,
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    channels: Vec<String>,
    /// The channel whose player page is loaded and live.
    current: Option<String>,
    /// The channel whose player page was last navigated to.
    loaded: Option<String>,
    /// The loaded page finished loading, so scripts can run in it.
    page_ready: bool,
    page_loaded: bool,
    live_checked: Option<Instant>,
    /// When the live check now running was started.
    live_pending: Option<Instant>,
    fetched: Option<Instant>,
    /// When the case read now running was started.
    fetch_pending: Option<Instant>,
    /// Video position at the last tick, and ticks it has not moved since.
    video_time: Option<f64>,
    video_stalls: u32,
    next_fetch: Instant,
    claims_pending: usize,
    login: bool,
    logged_in: Option<bool>,
    watching: bool,
    quit: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static PLAYLISTS: RefCell<PlaylistState> = RefCell::new(PlaylistState::default());
}

/// Master playlists being rewritten: the page fetches the same URL again (let
/// through once via `bypass`) and posts the text back.
#[derive(Default)]
struct PlaylistState {
    next: u32,
    bypass: HashSet<String>,
    pending: HashMap<
        u32,
        (
            ICoreWebView2WebResourceRequestedEventArgs,
            ICoreWebView2Deferral,
        ),
    >,
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.borrow_mut().as_mut().map(f))
}

fn run(rx: &mpsc::Receiver<Cmd>) {
    // SAFETY: COM is initialized once for this thread and released at its end;
    // `PeekMessageW` creates the thread's message queue.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut msg = MSG::default();
        let _ = PeekMessageW(&raw mut msg, None, 0, 0, PM_NOREMOVE);
    }
    update(|s| {
        s.phase = Phase::Starting;
        s.error = None;
    });
    match start() {
        Ok(()) => message_loop(rx),
        Err(error) => update(|s| {
            s.phase = Phase::Failed;
            s.error = Some(error);
        }),
    }
    teardown();
    // SAFETY: plain thread-id query.
    let me = unsafe { GetCurrentThreadId() };
    if let Ok(mut guard) = HANDLE.lock()
        && guard.as_ref().is_some_and(|h| h.thread_id == me)
    {
        *guard = None;
    }
    // SAFETY: pairs with `CoInitializeEx` above.
    unsafe { CoUninitialize() };
}

fn message_loop(rx: &mpsc::Receiver<Cmd>) {
    let mut msg = MSG::default();
    loop {
        while let Ok(cmd) = rx.try_recv() {
            handle_cmd(cmd);
        }
        if with_app(|app| app.quit).unwrap_or(true) {
            return;
        }
        // SAFETY: standard message pump of the thread that owns the window.
        unsafe {
            if GetMessageW(&raw mut msg, None, 0, 0).0 <= 0 {
                return;
            }
            if msg.hwnd.is_invalid() && msg.message == WM_APP_CMD {
                continue;
            }
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}

fn handle_cmd(cmd: Cmd) {
    match cmd {
        Cmd::Configure(channels) => {
            let navigate = with_app(|app| {
                app.channels = channels;
                if app
                    .current
                    .as_ref()
                    .is_some_and(|current| !app.channels.contains(current))
                {
                    app.current = None;
                }
                app.live_checked = None;
                (!app.page_loaded && !app.login)
                    .then(|| app.channels.first().cloned())
                    .flatten()
            })
            .flatten();
            update(|s| {
                if s.phase != Phase::Watching && s.phase != Phase::NeedLogin {
                    s.phase = Phase::Searching;
                }
            });
            if let Some(channel) = navigate {
                navigate_player(&channel);
            } else {
                run_due();
            }
        }
        Cmd::Stop => {
            with_app(|app| app.quit = true);
        }
        Cmd::Login => begin_login(),
        Cmd::Refresh(min_age) => {
            let due = with_app(|app| {
                !app.login
                    && !is_pending(app.fetch_pending)
                    && app.fetched.is_none_or(|at| at.elapsed() >= min_age)
            })
            .unwrap_or(false);
            if due {
                with_app(|app| app.next_fetch = Instant::now());
                run_due();
            }
        }
    }
}

fn profile_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        std::path::PathBuf::from(base)
            .join("OpenTaskbar")
            .join(PROFILE_DIR),
    )
}

fn start() -> Result<(), String> {
    let dir = profile_dir().ok_or_else(|| "LOCALAPPDATA is not set".to_owned())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // SAFETY: window creation and WebView2 setup on this STA thread, which pumps
    // the messages WebView2's callbacks arrive with.
    unsafe {
        let hwnd = create_window().map_err(|e| e.message())?;
        let env = create_environment(&dir)?;
        let controller = create_controller(&env, hwnd)?;
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &raw mut rect);
        let _ = controller.SetBounds(rect);
        let _ = controller.SetIsVisible(true);
        let webview = controller.CoreWebView2().map_err(|e| e.message())?;
        if let Ok(webview8) = webview.cast::<ICoreWebView2_8>() {
            let _ = webview8.SetIsMuted(true);
        }
        install_request_filter(&webview, &env).map_err(|e| e.message())?;
        install_message_handler(&webview).map_err(|e| e.message())?;
        install_navigation_handler(&webview).map_err(|e| e.message())?;
        let _ = webview.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(VISIBLE_JS),
            &webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                |_, _| Ok(()),
            )),
        );
        set_cloaked(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TICK_TIMER, TICK.as_millis() as u32, None);
        APP.with(|cell| {
            *cell.borrow_mut() = Some(App {
                hwnd,
                controller,
                webview,
                channels: Vec::new(),
                current: None,
                loaded: None,
                page_ready: false,
                page_loaded: false,
                live_checked: None,
                live_pending: None,
                fetched: None,
                fetch_pending: None,
                video_time: None,
                video_stalls: 0,
                next_fetch: Instant::now(),
                claims_pending: 0,
                login: false,
                logged_in: None,
                watching: false,
                quit: false,
            });
        });
    }
    Ok(())
}

fn teardown() {
    let app = APP.with(|cell| cell.borrow_mut().take());
    PLAYLISTS.with(|cell| {
        let pending = std::mem::take(&mut cell.borrow_mut().pending);
        for (_, (_, deferral)) in pending {
            // SAFETY: completing a deferral this thread took.
            unsafe {
                let _ = deferral.Complete();
            }
        }
    });
    if let Some(app) = app {
        let browser = browser_process(&app.webview);
        // SAFETY: the controller and window belong to this thread.
        unsafe {
            let _ = KillTimer(Some(app.hwnd), TICK_TIMER);
            let _ = app.controller.Close();
            let _ = DestroyWindow(app.hwnd);
        }
        drop(app);
        if let Some(browser) = browser {
            end_browser(browser);
        }
    }
    update(|s| {
        if s.phase != Phase::Failed {
            s.phase = Phase::Off;
        }
        s.channel = None;
        s.login_open = false;
        s.playing = None;
    });
}

unsafe fn create_window() -> windows::core::Result<HWND> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = w!("OpenTaskbarKickLoot");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    // A second registration (thread restarted) fails harmlessly.
    unsafe {
        RegisterClassW(&raw const wc);
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Kick"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            540,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

pub(crate) unsafe fn set_cloaked(hwnd: HWND, cloaked: bool) {
    let value: BOOL = cloaked.into();
    // SAFETY: `value` outlives the call and has the size passed.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            std::ptr::from_ref(&value).cast(),
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

unsafe fn create_environment(dir: &std::path::Path) -> Result<ICoreWebView2Environment, String> {
    // SAFETY: same contract as the shared helper.
    unsafe { create_environment_with(dir, BROWSER_ARGS) }
}

/// Opens the WebView2 environment of the profile in `dir` with `args`, retrying
/// while a browser process of an earlier run still holds the profile.
pub(crate) unsafe fn create_environment_with(
    dir: &std::path::Path,
    args: &str,
) -> Result<ICoreWebView2Environment, String> {
    let mut last_error = String::new();
    for attempt in 0..4 {
        if attempt > 0 {
            // A browser process of an earlier run may still hold the profile.
            if attempt == 2 {
                stop_stale_browsers(dir);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: the options object is not shared yet.
        unsafe { options.set_additional_browser_arguments(args.to_owned()) };
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let dir = HSTRING::from(dir.as_os_str());
        let (tx, rx) = mpsc::channel();
        let created = CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &dir, &options, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error, env| {
                let _ = tx.send(
                    error.and_then(|()| env.ok_or_else(|| windows::core::Error::from(E_POINTER))),
                );
                Ok(())
            }),
        );
        let result = match created {
            Ok(()) => rx
                .recv()
                .unwrap_or_else(|_| Err(windows::core::Error::from(E_POINTER))),
            Err(webview2_com::Error::WindowsError(error)) => Err(error),
            Err(other) => return Err(format!("{other:?}")),
        };
        match result {
            Ok(env) => return Ok(env),
            Err(error) if error.code() == ERROR_BUSY.to_hresult() => {
                last_error = error.message();
            }
            Err(error) => return Err(error.message()),
        }
    }
    Err(last_error)
}

/// Holds the browser process of `webview` so it can be awaited once its
/// controllers are closed (`None` when WebView2 does not name it).
pub(crate) fn browser_process(
    webview: &ICoreWebView2,
) -> Option<windows::Win32::Foundation::HANDLE> {
    let mut pid = 0u32;
    // SAFETY: plain property read on the thread that owns the WebView, and a
    // process handle the caller closes through `end_browser`.
    unsafe {
        webview.BrowserProcessId(&raw mut pid).ok()?;
        OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid).ok()
    }
}

/// Waits for the browser process from `browser_process` to exit after its last
/// controller closed and every reference to it was dropped, and ends it if it
/// lingers, so a stopped or paused widget leaves no WebView2 process running.
pub(crate) fn end_browser(process: windows::Win32::Foundation::HANDLE) {
    const GRACE_MS: u32 = 5_000;
    // SAFETY: the handle came from `browser_process` and is closed here once.
    unsafe {
        if WaitForSingleObject(process, GRACE_MS) == WAIT_TIMEOUT {
            let _ = TerminateProcess(process, 0);
        }
        let _ = CloseHandle(process);
    }
}

/// Ends WebView2 processes still running on the profile in `dir` (left over
/// when OpenTaskbar was killed), so a new player can open it.
fn stop_stale_browsers(dir: &std::path::Path) {
    let pattern = dir.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | \
         Where-Object {{ $_.CommandLine -like '*{pattern}*' }} | \
         ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}"
    );
    let mut command = std::process::Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = command.output();
}

pub(crate) unsafe fn create_controller(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
) -> Result<ICoreWebView2Controller, String> {
    let env = env.clone();
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2Controller(hwnd, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error, controller| {
            let _ = tx
                .send(error.and_then(|()| {
                    controller.ok_or_else(|| windows::core::Error::from(E_POINTER))
                }));
            Ok(())
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    rx.recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.message())
}

unsafe fn install_request_filter(
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
) -> windows::core::Result<()> {
    for pattern in [
        "*://static.kick.com/ads/*",
        "*://*.doubleclick.net/*",
        "*://imasdk.googleapis.com/*",
        "*://*.googlesyndication.com/*",
        "*://*.googleadservices.com/*",
        "*://*.adnxs.com/*",
        "*://*.amazon-adsystem.com/*",
        "*://*.facebook.net/*",
        "*://*.facebook.com/*",
        "*://*.tiktok.com/*",
        "*://*.quora.com/*",
        "*://*.playback.live-video.net/*",
    ] {
        unsafe {
            webview.AddWebResourceRequestedFilter(
                &HSTRING::from(pattern),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
        }
    }
    let env = env.clone();
    let page = webview.clone();
    let mut token = 0i64;
    unsafe {
        webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&raw mut uri)?;
                let uri = take_pwstr(uri);
                if parse::is_blocked_request(&uri) {
                    let response = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                    args.SetResponse(&response)?;
                    return Ok(());
                }
                if parse::is_master_playlist(&uri) {
                    // The page's own fetch of the same URL goes through untouched.
                    if PLAYLISTS.with(|p| p.borrow_mut().bypass.remove(&uri)) {
                        return Ok(());
                    }
                    let deferral = args.GetDeferral()?;
                    let id = PLAYLISTS.with(|p| {
                        let mut p = p.borrow_mut();
                        p.next = p.next.wrapping_add(1);
                        let id = p.next;
                        p.bypass.insert(uri.clone());
                        p.pending.insert(id, (args.clone(), deferral));
                        id
                    });
                    let url = serde_json::to_string(&uri).unwrap_or_default();
                    let js = format!(
                        "(async () => {{ let s = 0, t = ''; \
                         try {{ const r = await fetch({url}, {{ credentials: 'omit' }}); s = r.status; t = await r.text(); }} \
                         catch (e) {{ t = String(e); }} \
                         chrome.webview.postMessage(JSON.stringify({{ kind: 'pl', id: {id}, s, t }})); }})()"
                    );
                    page.ExecuteScript(
                        &HSTRING::from(js),
                        &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
                    )?;
                }
                Ok(())
            })),
            &raw mut token,
        )?;
    }
    Ok(())
}

unsafe fn install_message_handler(webview: &ICoreWebView2) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        webview.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut raw = PWSTR::null();
                if args.TryGetWebMessageAsString(&raw mut raw).is_err() {
                    return Ok(());
                }
                let raw = take_pwstr(raw);
                if let Ok(message) = serde_json::from_str::<Value>(&raw) {
                    on_page_message(&message);
                }
                Ok(())
            })),
            &raw mut token,
        )
    }
}

unsafe fn install_navigation_handler(webview: &ICoreWebView2) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(|_, _| {
                with_app(|app| app.page_ready = true);
                run_due();
                Ok(())
            })),
            &raw mut token,
        )
    }
}

fn execute(js: &str) {
    let Some(webview) = with_app(|app| app.webview.clone()) else {
        return;
    };
    // SAFETY: called on the player thread, which owns the WebView.
    unsafe {
        let _ = webview.ExecuteScript(
            &HSTRING::from(js),
            &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
        );
    }
}

fn navigate(url: &str) {
    let Some(webview) = with_app(|app| {
        app.page_ready = false;
        app.page_loaded = true;
        app.loaded = None;
        // Scripts of the page being left never answer: run them again on the new one.
        app.live_pending = None;
        app.fetch_pending = None;
        app.video_time = None;
        app.video_stalls = 0;
        app.webview.clone()
    }) else {
        return;
    };
    // SAFETY: called on the player thread, which owns the WebView.
    unsafe {
        let _ = webview.Navigate(&HSTRING::from(url));
    }
}

fn navigate_player(channel: &str) {
    navigate(&format!("https://player.kick.com/{channel}"));
    with_app(|app| app.loaded = Some(channel.to_owned()));
    update(|s| s.playing = None);
}

/// A request started at `started` is still waiting for its answer.
fn is_pending(started: Option<Instant>) -> bool {
    started.is_some_and(|at| at.elapsed() < PENDING_TIMEOUT)
}

/// Runs the live check and the case read when they are due and a page can run
/// them.
fn run_due() {
    let (live, fetch) = with_app(|app| {
        if !app.page_ready || app.login {
            return (None, false);
        }
        let live = !is_pending(app.live_pending)
            && !app.channels.is_empty()
            && app
                .live_checked
                .is_none_or(|at| at.elapsed() >= LIVE_CHECK_EVERY);
        let fetch = !is_pending(app.fetch_pending) && Instant::now() >= app.next_fetch;
        if live {
            app.live_pending = Some(Instant::now());
        }
        if fetch {
            app.fetch_pending = Some(Instant::now());
        }
        (live.then(|| app.channels.clone()), fetch)
    })
    .unwrap_or((None, false));
    if let Some(channels) = live {
        let slugs = serde_json::to_string(&channels).unwrap_or_else(|_| "[]".to_owned());
        // The first live channel in list order wins, so the search stops there.
        execute(&format!(
            "(async () => {{ const slugs = {slugs}; let live = null, failed = 0;
              for (const s of slugs) {{
                try {{
                  const r = await fetch('https://kick.com/api/v2/channels/' + encodeURIComponent(s), {{ credentials: 'include', headers: {{ 'Accept': 'application/json' }} }});
                  if (!r.ok) {{ failed++; continue; }}
                  const j = await r.json();
                  if (j && j.livestream) {{ live = s; break; }}
                }} catch (e) {{ failed++; }}
              }}
              chrome.webview.postMessage(JSON.stringify({{ kind: 'live', live, failed, total: slugs.length,
                logged: /(?:^|;\\s*)session_token=/.test(document.cookie) }}));
            }})()"
        ));
    }
    if fetch {
        execute(&format!(
            "(async () => {{ {AUTH_JS}
              let msg;
              try {{
                const base = 'https://web.kick.com/api/v1/gamification/';
                const get = async (path) => {{
                  try {{ const x = await fetch(base + path, {{ credentials: 'include', headers: h }}); return x.ok ? await x.json() : null; }}
                  catch (e) {{ return null; }}
                }};
                const r = await fetch(base + 'challenges', {{ credentials: 'include', headers: h }});
                const body = r.ok ? await r.json() : null;
                let level = null, streak = null, collect = [];
                if (body) {{
                  [level, streak] = await Promise.all([get('user/level'), get('streak')]);
                  // Only rewards the case answer leaves unnamed need the collectibles list.
                  const list = Array.isArray(body) ? body : (body.data || body.challenges || []);
                  const ids = new Set(list.map(c => c && c.winner).filter(w => w && w.id && !w.card_url && !(w.thumbnail_url || '').includes('/skins/')).map(w => w.id));
                  if (ids.size) {{
                    const all = await get('collectibles');
                    const items = all ? (Array.isArray(all) ? all : (all.data || [])) : [];
                    collect = items.filter(c => c && ids.has(c.id));
                  }}
                }}
                msg = {{ kind: 'ch', status: r.status, logged: !!m, body, level, streak, collect }};
              }} catch (e) {{ msg = {{ kind: 'ch', status: 0, logged: !!m, body: null, error: String(e) }}; }}
              chrome.webview.postMessage(JSON.stringify(msg));
            }})()"
        ));
    }
}

fn on_page_message(message: &Value) {
    match message.get("kind").and_then(Value::as_str) {
        Some("pl") => on_playlist(message),
        Some("live") => on_live(message),
        Some("ch") => on_challenges(message),
        Some("claim") => on_claim(message),
        Some("video") => on_video(message),
        _ => {}
    }
}

fn on_playlist(message: &Value) {
    let Some(id) = message.get("id").and_then(Value::as_u64) else {
        return;
    };
    let Some((args, deferral)) = PLAYLISTS.with(|p| {
        u32::try_from(id)
            .ok()
            .and_then(|id| p.borrow_mut().pending.remove(&id))
    }) else {
        return;
    };
    let status = message.get("s").and_then(Value::as_u64).unwrap_or(0);
    let text = message.get("t").and_then(Value::as_str).unwrap_or("");
    let env = environment();
    if status == 200
        && let Some(body) = parse::lowest_variant(text)
        && let Some(env) = env
    {
        // SAFETY: the deferred request, the stream and the environment all belong
        // to this thread; the stream is copied by WebView2.
        unsafe {
            let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(body.as_bytes()));
            if let Ok(response) = env.CreateWebResourceResponse(
                stream.as_ref(),
                200,
                w!("OK"),
                w!("Content-Type: application/vnd.apple.mpegurl\r\nAccess-Control-Allow-Origin: *"),
            ) {
                let _ = args.SetResponse(&response);
            }
        }
    }
    // Without a response the request simply goes to the network.
    // SAFETY: completing the deferral this thread took.
    unsafe {
        let _ = deferral.Complete();
    }
}

/// The environment of the WebView (for building responses).
fn environment() -> Option<ICoreWebView2Environment> {
    with_app(|app| app.webview.clone())
        .and_then(|webview| {
            webview
                .cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2>()
                .ok()
        })
        // SAFETY: plain property read on the owning thread.
        .and_then(|webview| unsafe { webview.Environment().ok() })
}

fn on_live(message: &Value) {
    let logged = message.get("logged").and_then(Value::as_bool);
    let live = message
        .get("live")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let all_failed = message.get("failed").and_then(Value::as_u64)
        == message.get("total").and_then(Value::as_u64)
        && message.get("total").and_then(Value::as_u64).unwrap_or(0) > 0;
    let switch_to = with_app(|app| {
        app.live_pending = None;
        let rechecked = app.live_checked.is_some();
        let was_live = app.current.is_some();
        app.live_checked = Some(Instant::now());
        if logged.is_some() {
            app.logged_in = logged;
        }
        if all_failed {
            // Kick did not answer: keep whatever plays now and ask again later.
            return None;
        }
        app.watching = live.is_some();
        // The page already playing that channel is kept (at start the first channel
        // is loaded before the check confirms it is live).
        // A channel that just came back online gets a fresh page too, since the
        // offline player does not start by itself.
        let switch = live
            .clone()
            .filter(|slug| app.loaded.as_ref() != Some(slug) || (rechecked && !was_live));
        app.current.clone_from(&live);
        switch
    })
    .flatten();
    let watching = with_app(|app| (app.watching, app.logged_in)).unwrap_or((false, None));
    update(|s| {
        s.channel.clone_from(&live);
        if !watching.0 {
            s.playing = None;
        }
        s.phase = match watching {
            (_, Some(false)) => Phase::NeedLogin,
            (true, _) => Phase::Watching,
            (false, _) => Phase::AllOffline,
        };
        if all_failed {
            s.error = Some("Kick did not answer the live check".to_owned());
        }
    });
    if let Some(channel) = switch_to {
        navigate_player(&channel);
    }
}

fn on_challenges(message: &Value) {
    let status = message.get("status").and_then(Value::as_u64).unwrap_or(0);
    let logged = message.get("logged").and_then(Value::as_bool);
    let collectibles = message
        .get("collect")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let list = message
        .get("body")
        .filter(|body| !body.is_null())
        .map(|body| parse::challenges_with_rewards(body, &collectibles));
    let level = message
        .get("level")
        .filter(|v| !v.is_null())
        .and_then(parse::level_from_json);
    let streak = message
        .get("streak")
        .filter(|v| !v.is_null())
        .and_then(parse::streak_from_json);
    let watching = with_app(|app| {
        app.fetch_pending = None;
        if logged.is_some() {
            app.logged_in = logged;
        }
        app.watching
    })
    .unwrap_or(false);
    let Some(list) = list.filter(|_| status == 200) else {
        let need_login = status == 401 || status == 403 || logged == Some(false);
        with_app(|app| app.next_fetch = Instant::now() + parse::FETCH_RETRY);
        update(|s| {
            if need_login {
                s.phase = Phase::NeedLogin;
            }
            s.error = Some(format!("Kick answered {status}"));
        });
        return;
    };
    let delay = parse::next_fetch_delay(&list, watching);
    with_app(|app| {
        app.fetched = Some(Instant::now());
        app.next_fetch = Instant::now() + delay;
    });
    images::fetch_missing(
        list.iter()
            .filter_map(|c| c.reward.as_ref()?.image_url.clone()),
    );
    let claimable: Vec<(String, String)> = list
        .iter()
        .filter(|c| c.status == ChallengeStatus::Claimable)
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();
    update(|s| {
        s.challenges = list;
        if level.is_some() {
            s.level = level;
        }
        if streak.is_some() {
            s.streak = streak;
        }
        s.fetched_at = Some(Instant::now());
        s.watched_secs_since_fetch = 0;
        s.error = None;
        if s.phase == Phase::NeedLogin && logged == Some(true) {
            s.phase = if watching {
                Phase::Watching
            } else {
                Phase::AllOffline
            };
        }
    });
    if !claimable.is_empty() {
        with_app(|app| app.claims_pending = claimable.len());
        claim(&claimable);
    }
}

/// Opens each case after a short random pause, like a person would.
fn claim(cases: &[(String, String)]) {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    for (index, (id, name)) in cases.iter().enumerate() {
        let delay = 2_000 + (seed.wrapping_mul(index as u32 + 7) % 13_000) + index as u32 * 4_000;
        let id_json = serde_json::to_string(id).unwrap_or_default();
        let name_json = serde_json::to_string(name).unwrap_or_default();
        execute(&format!(
            "setTimeout(async () => {{ {AUTH_JS}
              h['Content-Type'] = 'application/json';
              let status = 0;
              try {{
                const r = await fetch('https://web.kick.com/api/v1/gamification/challenges/' + encodeURIComponent({id_json}) + '/claim', {{ method: 'POST', credentials: 'include', headers: h }});
                status = r.status;
              }} catch (e) {{}}
              chrome.webview.postMessage(JSON.stringify({{ kind: 'claim', id: {id_json}, name: {name_json}, status }}));
            }}, {delay})"
        ));
    }
}

fn on_claim(message: &Value) {
    let status = message.get("status").and_then(Value::as_u64).unwrap_or(0);
    let name = message
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let ok = (200..300).contains(&status);
    let done = with_app(|app| {
        app.claims_pending = app.claims_pending.saturating_sub(1);
        app.claims_pending == 0
    })
    .unwrap_or(true);
    update(|s| {
        if ok {
            s.claimed.push(name.clone());
            if s.claimed.len() > 10 {
                s.claimed.remove(0);
            }
        } else {
            s.error = Some(format!("{name}: Kick answered {status}"));
        }
    });
    if done && let Some(hwnd) = with_app(|app| app.hwnd) {
        // SAFETY: one-shot timer on this thread's window.
        unsafe {
            SetTimer(
                Some(hwnd),
                REFETCH_TIMER,
                AFTER_CLAIM.as_millis() as u32,
                None,
            );
        }
    }
}

fn on_tick() {
    let watching = with_app(|app| app.watching && !app.login && app.page_ready).unwrap_or(false);
    if watching {
        update(|s| s.watched_secs_since_fetch += TICK.as_secs());
        // Asks the player whether the video moves; a paused one is nudged to play.
        execute(
            "(() => { const v = document.querySelector('video');
              if (v && v.paused) { try { v.muted = true; v.play().catch(() => {}); } catch (e) {} }
              chrome.webview.postMessage(JSON.stringify({ kind: 'video', found: !!v,
                t: v ? v.currentTime : 0, paused: v ? v.paused : true, ready: v ? v.readyState : 0 })); })()",
        );
    }
    run_due();
}

/// The player's video state, once a tick: playing when its position moved since
/// the last tick; a video stuck for a few ticks gets its page loaded again.
fn on_video(message: &Value) {
    let time = message.get("t").and_then(Value::as_f64).unwrap_or(0.0);
    let found = message
        .get("found")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let reload = with_app(|app| {
        if !app.watching || app.login {
            return (None, None);
        }
        let moved = found && app.video_time.is_some_and(|last| (time - last).abs() > 1.0);
        let first = app.video_time.is_none();
        app.video_time = Some(time);
        if moved {
            app.video_stalls = 0;
        } else if !first {
            app.video_stalls += 1;
        }
        let playing = if first { None } else { Some(moved) };
        let reload = (app.video_stalls >= STALL_RELOAD_TICKS)
            .then(|| app.loaded.clone())
            .flatten();
        (playing, reload)
    })
    .unwrap_or((None, None));
    let (playing, reload) = reload;
    if playing.is_some() {
        update(|s| s.playing = playing);
    }
    if let Some(channel) = reload {
        navigate_player(&channel);
    }
}

fn begin_login() {
    let Some(hwnd) = with_app(|app| {
        app.login = true;
        app.hwnd
    }) else {
        return;
    };
    update(|s| s.login_open = true);
    // SAFETY: window calls on the thread that owns the window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        set_cloaked(hwnd, false);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, 0);
        let (width, height) = (1100, 860);
        let x = (GetSystemMetrics(SM_CXSCREEN) - width).max(0) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - height).max(0) / 2;
        let _ = SetWindowPos(hwnd, None, x, y, width, height, SWP_NOZORDER);
        let _ = SetWindowTextW(hwnd, w!("Kick - OpenTaskbar"));
    }
    navigate("https://kick.com/");
    // SAFETY: as above.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Closing the sign-in window hides it again and restarts the player.
fn end_login() {
    let Some((hwnd, first)) = with_app(|app| {
        app.login = false;
        app.current = None;
        app.live_checked = None;
        app.next_fetch = Instant::now();
        if app.channels.is_empty() {
            app.quit = true;
        }
        (app.hwnd, app.channels.first().cloned())
    }) else {
        return;
    };
    update(|s| s.login_open = false);
    // SAFETY: window calls on the thread that owns the window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize,
        );
        let _ = SetWindowPos(hwnd, None, 0, 0, 960, 540, SWP_NOZORDER);
        set_cloaked(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    if let Some(channel) = first {
        navigate_player(&channel);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == REFETCH_TIMER {
                // SAFETY: one-shot timer on this window.
                unsafe {
                    let _ = KillTimer(Some(hwnd), REFETCH_TIMER);
                }
                with_app(|app| app.next_fetch = Instant::now());
                run_due();
            } else {
                on_tick();
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(controller) = with_app(|app| app.controller.clone()) {
                let mut rect = RECT::default();
                // SAFETY: own window, own controller.
                unsafe {
                    let _ = GetClientRect(hwnd, &raw mut rect);
                    let _ = controller.SetBounds(rect);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            end_login();
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
