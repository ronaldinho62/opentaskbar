//! The hidden WebView2 pages of the Twitch Drops widget, on their own STA thread.
//!
//! One cloaked window holds two controllers of the same profile: the player
//! (the channel page, 160p and muted) and the API page (the drops pages of
//! twitch.tv). Campaigns, drops and progress are read from the answers Twitch's
//! own pages receive (a document script passes them on), so the account's
//! session and Twitch's integrity checks stay entirely Twitch's; a drop is
//! claimed with the inventory page's own button. Finding a live channel uses the
//! public, tokenless GQL queries on a worker thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, ICoreWebView2, ICoreWebView2_8, ICoreWebView2Controller,
    ICoreWebView2Environment,
};
use webview2_com::{
    ExecuteScriptCompletedHandler, NavigationCompletedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE,
    GetClientRect, GetMessageW, GetSystemMetrics, KillTimer, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, Interface, PWSTR, w};

use super::parse::{self, Candidate};
use super::{Phase, images, now_unix, update};
use crate::kick_loot::host::{
    browser_process, create_controller, create_environment_with, end_browser, set_cloaked,
};

/// Requests to the page thread.
pub(super) enum Cmd {
    /// Open the pages (widget turned on).
    Start,
    /// Close the pages and end the thread.
    Stop,
    /// Show the sign-in window.
    Login,
    /// Read the campaigns unless the last read is younger than this.
    Refresh(Duration),
    /// Watch for this campaign, or stop watching.
    Select(Option<String>),
    /// A channel search finished: campaign id and the ranked live channels.
    Found(String, Result<Vec<Candidate>, String>),
    /// A check of the playing channel finished: login and whether it still
    /// streams and offers the campaign (`None`: Twitch did not answer).
    Checked(String, Option<bool>),
}

const WM_APP_CMD: u32 = WM_APP + 0x4c;
const TICK_TIMER: usize = 1;
const SETTLE_TIMER: usize = 2;
const TICK: Duration = Duration::from_mins(1);
/// Time a drops page gets to load its data before the next step.
const SETTLE: Duration = Duration::from_secs(10);
/// A read cycle not finished after this long is started again.
const CYCLE_TIMEOUT: Duration = Duration::from_secs(120);
/// Campaigns are read this often while a campaign plays, and otherwise.
const REFRESH_WATCHING: Duration = Duration::from_mins(5);
const REFRESH_IDLE: Duration = Duration::from_mins(30);
/// The playing channel is asked whether it still offers the campaign this often.
const CHECK_EVERY: Duration = Duration::from_mins(5);
/// No progress for this long on one channel moves to another.
const NO_PROGRESS_SWITCH: Duration = Duration::from_mins(25);
/// A channel left for a reason is not picked again for this long.
const BAN_FOR: Duration = Duration::from_mins(30);
/// After no channel was found, the search runs again after this long.
const SEARCH_AGAIN: Duration = Duration::from_mins(5);
/// A search or check not answered after this long counts as lost.
const PENDING_TIMEOUT: Duration = Duration::from_secs(90);
/// Ticks without the video moving before the channel page is loaded again.
const STALL_RELOAD_TICKS: u32 = 3;
/// Claim attempts in a row before waiting for the normal cycle.
const CLAIM_TRIES: u32 = 3;

const PROFILE_DIR: &str = "twitch_webview";
const BROWSER_ARGS: &str = "--mute-audio --autoplay-policy=no-user-gesture-required \
    --disable-background-media-suspend --disable-renderer-backgrounding \
    --disable-background-timer-throttling --disable-backgrounding-occluded-windows \
    --disable-features=CalculateNativeWinOcclusion,IntensiveWakeUpThrottling";

const INVENTORY_URL: &str = "https://www.twitch.tv/drops/inventory";
const CAMPAIGNS_URL: &str = "https://www.twitch.tv/drops/campaigns";

/// Keeps the page "visible" (Twitch pauses or drops to audio in a background
/// tab otherwise), asks the player for 160p muted, and passes the drops answers
/// Twitch's own requests receive on to the widget.
const DOCUMENT_JS: &str = r"(() => {
  try {
    Object.defineProperty(Document.prototype, 'visibilityState', { get() { return 'visible'; }, configurable: true });
    Object.defineProperty(Document.prototype, 'hidden', { get() { return false; }, configurable: true });
    Document.prototype.hasFocus = function () { return true; };
    window.addEventListener('visibilitychange', e => e.stopImmediatePropagation(), true);
    window.addEventListener('blur', e => e.stopImmediatePropagation(), true);
  } catch (e) {}
  try {
    localStorage.setItem('video-quality', JSON.stringify({ default: '160p30' }));
    localStorage.setItem('video-muted', JSON.stringify({ default: true }));
    localStorage.setItem('volume', '0');
    localStorage.setItem('mature', 'true');
  } catch (e) {}
  try {
    const keep = ['ViewerDropsDashboard', 'Inventory', 'DropCampaignDetails', 'DropCurrentSessionContext'];
    const original = window.fetch;
    window.fetch = async function (input, init) {
      const res = await original.apply(this, arguments);
      try {
        const url = typeof input === 'string' ? input : ((input && input.url) || '');
        if (url.indexOf('gql.twitch.tv/gql') >= 0 && window.chrome && chrome.webview) {
          res.clone().json().then(j => {
            for (const x of (Array.isArray(j) ? j : [j])) {
              const op = x && x.extensions && x.extensions.operationName;
              if (keep.includes(op) && x.data) chrome.webview.postMessage(JSON.stringify({ kind: 'cap', op, data: x.data }));
            }
          }).catch(() => {});
        }
      } catch (e) {}
      return res;
    };
  } catch (e) {}
})();";

/// Whether the profile holds a Twitch session, and its login.
const WHO_JS: &str = r"(() => { const c = document.cookie;
  const login = (c.match(/(?:^|;\s*)login=([^;]+)/) || [])[1] || '';
  chrome.webview.postMessage(JSON.stringify({ kind: 'who', logged: /(?:^|;\s*)auth-token=/.test(c), login: decodeURIComponent(login) })); })()";

/// Presses the inventory page's claim buttons.
const CLAIM_JS: &str = r"(() => { const words = ['claim', 'claim now', 'şimdi al', 'talep et', 'şimdi talep et', 'al', 'ödülü al'];
  let n = 0;
  for (const b of document.querySelectorAll('button')) {
    const t = (b.innerText || '').trim().toLowerCase();
    const target = (b.getAttribute('data-a-target') || '').toLowerCase();
    if (!b.disabled && (words.includes(t) || target.includes('claim'))) { b.click(); n++; }
  }
  chrome.webview.postMessage(JSON.stringify({ kind: 'claimclick', n })); })()";

/// Reads the reward names and pictures of the campaigns named in `WANTED`
/// (`[[id, name], ...]`, page order for equal names) from the campaigns page,
/// with the reward of each "how to earn" line in page order.
const REWARDS_JS: &str = r#"((wanted) => {
  const seen = {}; const titles = {};
  for (const e of document.querySelectorAll('*')) {
    if (e.childElementCount !== 0) continue;
    const t = (e.textContent || '').trim();
    if (t) (titles[t] = titles[t] || []).push(e);
  }
  const out = [];
  for (const [id, name] of wanted) {
    const n = seen[name] = (seen[name] || 0); seen[name]++;
    let card = (titles[name] || [])[n];
    while (card && !card.querySelector('img[src*="quests-assets"]')) card = card.parentElement;
    if (!card || card === document.body) continue;
    const rewards = []; const names = [];
    for (const i of card.querySelectorAll('img[src*="quests-assets"]')) {
      const a = (i.alt || '').trim();
      if (a && !names.includes(a)) { names.push(a); rewards.push([a, i.src]); }
    }
    const sorted = names.slice().sort((x, y) => y.length - x.length);
    const order = []; let last = null;
    for (const e of card.querySelectorAll('*')) {
      if (e.childElementCount !== 0) continue;
      const t = (e.innerText || '').trim();
      if (!/\d/.test(t) || t.length > 240) continue;
      const hit = sorted.find(x => t.includes(x));
      if (hit && t !== last) { order.push([hit, t]); last = t; }
    }
    out.push({ id, rewards, order });
  }
  chrome.webview.postMessage(JSON.stringify({ kind: 'rewards', list: out }));
})(WANTED)"#;

/// Accepts the mature / content gates, nudges a paused video and reports its
/// position.
const VIDEO_JS: &str = r#"(() => {
  for (const sel of ['[data-a-target="player-overlay-mature-accept"]', '[data-a-target="content-classification-gate-overlay-start-watching-button"]']) {
    const b = document.querySelector(sel); if (b) b.click();
  }
  const v = document.querySelector('video');
  if (v && v.paused) { try { v.muted = true; v.play().catch(() => {}); } catch (e) {} }
  chrome.webview.postMessage(JSON.stringify({ kind: 'video', found: !!v, t: v ? v.currentTime : 0 }));
})()"#;

struct Handle {
    tx: mpsc::Sender<Cmd>,
    thread_id: u32,
}

static HANDLE: Mutex<Option<Handle>> = Mutex::new(None);

/// Sends `cmd` to the page thread, starting it for a start or a sign-in.
pub(super) fn send(cmd: Cmd) {
    let Ok(mut guard) = HANDLE.lock() else {
        return;
    };
    if guard.is_none() {
        match cmd {
            Cmd::Start | Cmd::Login => {}
            Cmd::Stop => {
                update(|s| {
                    s.phase = Phase::Off;
                    s.channel = None;
                });
                return;
            }
            _ => return,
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
        .name("otb-twitch-drops".to_owned())
        .spawn(move || {
            // SAFETY: plain thread-id query.
            let _ = id_tx.send(unsafe { GetCurrentThreadId() });
            run(&rx);
        })
        .ok()?;
    let thread_id = id_rx.recv().ok()?;
    Some(Handle { tx, thread_id })
}

/// Where the API page is in its read cycle.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Idle,
    Campaigns,
    Inventory,
}

struct App {
    hwnd: HWND,
    player_ctl: ICoreWebView2Controller,
    player: ICoreWebView2,
    api_ctl: ICoreWebView2Controller,
    api: ICoreWebView2,
    logged_in: Option<bool>,
    step: Step,
    cycle_started: Option<Instant>,
    next_refresh: Instant,
    refreshed: Option<Instant>,
    selected: Option<String>,
    channel: Option<String>,
    channel_since: Option<Instant>,
    /// Minutes watched of the started campaign, and since when unchanged.
    progress: Option<(u32, Instant)>,
    banned: HashMap<String, Instant>,
    search_pending: Option<Instant>,
    next_search: Instant,
    check_pending: Option<Instant>,
    checked: Option<Instant>,
    video_time: Option<f64>,
    video_stalls: u32,
    claim_tries: u32,
    /// Watch time of the started campaign without its minutes growing.
    stall: parse::Stall,
    /// Campaigns done in this run, never started again automatically.
    done: Vec<String>,
    login: bool,
    quit: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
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
        Ok(()) => {
            begin_cycle();
            message_loop(rx);
        }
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
        Cmd::Start => {}
        Cmd::Stop => {
            with_app(|app| app.quit = true);
        }
        Cmd::Login => begin_login(),
        Cmd::Refresh(min_age) => {
            let due = with_app(|app| {
                !app.login
                    && app.step == Step::Idle
                    && app.refreshed.is_none_or(|at| at.elapsed() >= min_age)
            })
            .unwrap_or(false);
            if due {
                begin_cycle();
            }
        }
        Cmd::Select(campaign) => {
            let reread = with_app(|app| {
                app.selected.clone_from(&campaign);
                app.banned.clear();
                app.progress = None;
                app.search_pending = None;
                app.next_search = Instant::now();
                app.claim_tries = 0;
                app.step == Step::Idle && campaign.is_some()
            })
            .unwrap_or(false);
            stop_player();
            if reread {
                // The campaign page brings the started campaign's drops and channels.
                begin_cycle();
            }
            drive();
        }
        Cmd::Found(campaign, result) => on_found(&campaign, result),
        Cmd::Checked(login, ok) => on_checked(&login, ok),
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
        let env = create_environment_with(&dir, BROWSER_ARGS)?;
        // The API page first, so the player lies on top of it.
        let api_ctl = create_controller(&env, hwnd)?;
        let player_ctl = create_controller(&env, hwnd)?;
        let api = api_ctl.CoreWebView2().map_err(|e| e.message())?;
        let player = player_ctl.CoreWebView2().map_err(|e| e.message())?;
        for (ctl, view, is_player) in [(&api_ctl, &api, false), (&player_ctl, &player, true)] {
            let _ = ctl.SetIsVisible(true);
            if let Ok(view8) = view.cast::<ICoreWebView2_8>() {
                let _ = view8.SetIsMuted(true);
            }
            install_request_filter(view, &env).map_err(|e| e.message())?;
            install_message_handler(view).map_err(|e| e.message())?;
            install_navigation_handler(view, is_player).map_err(|e| e.message())?;
            let _ = view.AddScriptToExecuteOnDocumentCreated(
                &HSTRING::from(DOCUMENT_JS),
                &webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(
                    Box::new(|_, _| Ok(())),
                ),
            );
        }
        set_cloaked(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TICK_TIMER, TICK.as_millis() as u32, None);
        APP.with(|cell| {
            *cell.borrow_mut() = Some(App {
                hwnd,
                player_ctl,
                player,
                api_ctl,
                api,
                logged_in: None,
                step: Step::Idle,
                cycle_started: None,
                next_refresh: Instant::now(),
                refreshed: None,
                selected: super::state().selected,
                channel: None,
                channel_since: None,
                progress: None,
                banned: HashMap::new(),
                search_pending: None,
                next_search: Instant::now(),
                check_pending: None,
                checked: None,
                video_time: None,
                video_stalls: 0,
                claim_tries: 0,
                stall: parse::Stall::default(),
                done: Vec::new(),
                login: false,
                quit: false,
            });
        });
        layout(hwnd);
    }
    Ok(())
}

fn teardown() {
    let app = APP.with(|cell| cell.borrow_mut().take());
    if let Some(app) = app {
        let browser = browser_process(&app.api);
        // SAFETY: the controllers and window belong to this thread.
        unsafe {
            let _ = KillTimer(Some(app.hwnd), TICK_TIMER);
            let _ = KillTimer(Some(app.hwnd), SETTLE_TIMER);
            let _ = app.player_ctl.Close();
            let _ = app.api_ctl.Close();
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
    let class = w!("OpenTaskbarTwitchDrops");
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
            w!("Twitch"),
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

/// Sizes the pages: the player fills the window, except while signing in, when
/// the API page does and the player is hidden.
fn layout(hwnd: HWND) {
    let Some((player, api, login)) =
        with_app(|app| (app.player_ctl.clone(), app.api_ctl.clone(), app.login))
    else {
        return;
    };
    let mut rect = RECT::default();
    // SAFETY: own window, own controllers.
    unsafe {
        let _ = GetClientRect(hwnd, &raw mut rect);
        let _ = api.SetBounds(rect);
        let _ = player.SetBounds(rect);
        let _ = player.SetIsVisible(!login);
    }
}

unsafe fn install_request_filter(
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
) -> windows::core::Result<()> {
    for pattern in [
        "*://*.doubleclick.net/*",
        "*://imasdk.googleapis.com/*",
        "*://*.googlesyndication.com/*",
        "*://*.googleadservices.com/*",
        "*://*.adnxs.com/*",
        "*://*.amazon-adsystem.com/*",
        "*://*.scorecardresearch.com/*",
        "*://*.facebook.net/*",
        "*://*.branch.io/*",
    ] {
        unsafe {
            webview.AddWebResourceRequestedFilter(
                &HSTRING::from(pattern),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
        }
    }
    let env = env.clone();
    let mut token = 0i64;
    unsafe {
        webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&raw mut uri)?;
                if parse::is_blocked_request(&take_pwstr(uri)) {
                    let response =
                        env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                    args.SetResponse(&response)?;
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

unsafe fn install_navigation_handler(
    webview: &ICoreWebView2,
    is_player: bool,
) -> windows::core::Result<()> {
    let mut token = 0i64;
    unsafe {
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                if !is_player {
                    on_api_loaded();
                }
                Ok(())
            })),
            &raw mut token,
        )
    }
}

fn execute(on_player: bool, js: &str) {
    let Some(webview) = with_app(|app| {
        if on_player {
            app.player.clone()
        } else {
            app.api.clone()
        }
    }) else {
        return;
    };
    // SAFETY: called on the page thread, which owns the WebView.
    unsafe {
        let _ = webview.ExecuteScript(
            &HSTRING::from(js),
            &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
        );
    }
}

fn navigate(on_player: bool, url: &str) {
    let Some(webview) = with_app(|app| {
        if on_player {
            app.player.clone()
        } else {
            app.api.clone()
        }
    }) else {
        return;
    };
    // SAFETY: called on the page thread, which owns the WebView.
    unsafe {
        let _ = webview.Navigate(&HSTRING::from(url));
    }
}

fn set_timer(id: usize, after: Duration) {
    if let Some(hwnd) = with_app(|app| app.hwnd) {
        // SAFETY: timer on this thread's window.
        unsafe {
            SetTimer(Some(hwnd), id, after.as_millis() as u32, None);
        }
    }
}

fn kill_timer(id: usize) {
    if let Some(hwnd) = with_app(|app| app.hwnd) {
        // SAFETY: timer on this thread's window.
        unsafe {
            let _ = KillTimer(Some(hwnd), id);
        }
    }
}

fn is_pending(started: Option<Instant>) -> bool {
    started.is_some_and(|at| at.elapsed() < PENDING_TIMEOUT)
}

/// Loads the campaigns page (opened on the started campaign, so Twitch also
/// sends its drops and channels), then the inventory page.
fn begin_cycle() {
    let Some(selected) = with_app(|app| {
        if app.login {
            return None;
        }
        app.step = Step::Campaigns;
        app.cycle_started = Some(Instant::now());
        Some(app.selected.clone())
    })
    .flatten() else {
        return;
    };
    kill_timer(SETTLE_TIMER);
    let url = selected.map_or_else(
        || CAMPAIGNS_URL.to_owned(),
        |id| format!("{CAMPAIGNS_URL}?dropID={}", encode(&id)),
    );
    navigate(false, &url);
}

/// Percent-encodes everything but unreserved characters.
fn encode(raw: &str) -> String {
    raw.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

fn on_api_loaded() {
    if with_app(|app| app.login).unwrap_or(true) {
        return;
    }
    execute(false, WHO_JS);
    set_timer(SETTLE_TIMER, SETTLE);
}

/// The page had its time: move to the next page of the cycle, or finish it.
fn on_settled() {
    kill_timer(SETTLE_TIMER);
    let step = with_app(|app| app.step).unwrap_or(Step::Idle);
    match step {
        Step::Campaigns => {
            read_rewards();
            with_app(|app| app.step = Step::Inventory);
            navigate(false, INVENTORY_URL);
        }
        Step::Inventory => finish_cycle(),
        Step::Idle => {}
    }
}

/// Asks the campaigns page for the reward names and pictures of the listed
/// campaigns and the started one.
fn read_rewards() {
    let state = super::state();
    let mut wanted: Vec<(String, String)> = super::view::listed_campaigns(&state)
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();
    if let Some(c) = state.selected_campaign()
        && !wanted.iter().any(|(id, _)| *id == c.id)
    {
        wanted.push((c.id.clone(), c.name.clone()));
    }
    // Equal names are told apart by their order on the page (the dashboard's),
    // so every campaign of a wanted name is asked for, in that order.
    let mut all: Vec<(String, String)> = Vec::new();
    for campaign in &state.campaigns {
        if wanted.iter().any(|(_, name)| *name == campaign.name) {
            all.push((campaign.id.clone(), campaign.name.clone()));
        }
    }
    if all.is_empty() {
        return;
    }
    let list = serde_json::to_string(&all).unwrap_or_else(|_| "[]".to_owned());
    execute(false, &REWARDS_JS.replace("WANTED", &list));
}

fn on_rewards(message: &Value) {
    let Some(list) = message.get("list").and_then(Value::as_array) else {
        return;
    };
    let pairs = |v: Option<&Value>| -> Vec<(String, String)> {
        v.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                Some((
                    p.get(0)?.as_str()?.to_owned(),
                    p.get(1)?.as_str()?.to_owned(),
                ))
            })
            .collect()
    };
    update(|s| {
        for item in list {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let Some(campaign) = s.campaigns.iter_mut().find(|c| c.id == id) else {
                continue;
            };
            let rewards = pairs(item.get("rewards"));
            // Each line is `[reward, line text]`; lines of rewards earned by
            // subscribing are left out, as their drops are.
            let order: Vec<String> = item
                .get("order")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| match v {
                    Value::String(name) => Some(name.clone()),
                    Value::Array(pair) => {
                        let name = pair.first()?.as_str()?;
                        let line = pair.get(1).and_then(Value::as_str).unwrap_or_default();
                        (!parse::is_subscription_line(line)).then(|| name.to_owned())
                    }
                    _ => None,
                })
                .collect();
            parse::apply_rewards(campaign, &rewards, &order);
        }
    });
    fetch_pictures();
}

fn finish_cycle() {
    let claimable = super::state()
        .campaigns
        .iter()
        // Twitch grants nothing for an unlinked campaign, so its finished drops
        // would only use up the claim attempts of the others.
        .any(|c| c.connected && c.drops.iter().any(parse::Drop::claimable));
    let claim = with_app(|app| {
        app.step = Step::Idle;
        app.cycle_started = None;
        app.refreshed = Some(Instant::now());
        let claim = claimable && app.claim_tries < CLAIM_TRIES;
        app.claim_tries = if claimable { app.claim_tries + 1 } else { 0 };
        app.next_refresh = Instant::now()
            + if claim {
                // Read again soon to see the claim went through.
                Duration::from_secs(20)
            } else if app.channel.is_some() {
                REFRESH_WATCHING
            } else {
                REFRESH_IDLE
            };
        // The page's own claim buttons are pressed on every read, so a drop
        // earned without the widget seeing its progress is claimed too.
        app.logged_in == Some(true)
    })
    .unwrap_or(false);
    if claim {
        execute(false, CLAIM_JS);
    }
    drive();
}

/// The inventory page pressed claim buttons: read it again soon.
fn on_claim_click(message: &Value) {
    if message.get("n").and_then(Value::as_u64).unwrap_or(0) > 0 {
        with_app(|app| {
            app.next_refresh = app
                .next_refresh
                .min(Instant::now() + Duration::from_secs(20));
        });
    }
}

fn on_page_message(message: &Value) {
    match message.get("kind").and_then(Value::as_str) {
        Some("who") => on_who(message),
        Some("cap") => on_capture(message),
        Some("video") => on_video(message),
        Some("rewards") => on_rewards(message),
        Some("claimclick") => on_claim_click(message),
        _ => {}
    }
}

fn on_who(message: &Value) {
    let logged = message
        .get("logged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let login = message
        .get("login")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    with_app(|app| {
        app.logged_in = Some(logged);
        if !logged {
            // Nothing to read without a session: wait for the sign-in.
            app.step = Step::Idle;
            app.cycle_started = None;
            app.next_refresh = Instant::now() + REFRESH_IDLE;
        }
    });
    if !logged {
        kill_timer(SETTLE_TIMER);
        stop_player();
    }
    update(|s| {
        if logged {
            if login.is_some() {
                s.user = login;
            }
        } else {
            s.user = None;
            s.phase = Phase::NeedLogin;
        }
    });
    if logged {
        drive();
    }
}

fn on_capture(message: &Value) {
    let op = message.get("op").and_then(Value::as_str).unwrap_or("");
    let Some(data) = message.get("data") else {
        return;
    };
    let current_user = data.get("currentUser").filter(|v| !v.is_null());
    let mut claimed_now: Vec<String> = Vec::new();
    let mut session = false;
    update(|s| {
        let before: Vec<(String, bool)> = s
            .campaigns
            .iter()
            .flat_map(|c| c.drops.iter().map(|d| (d.id.clone(), d.claimed)))
            .collect();
        match op {
            "ViewerDropsDashboard" => {
                if let Some(user) = current_user {
                    s.campaigns = parse::campaigns_from_dashboard(user, &s.campaigns);
                    if let Some((_, login)) = parse::user_of(user)
                        && !login.is_empty()
                    {
                        s.user = Some(login);
                    }
                }
            }
            "Inventory" => {
                if let Some(user) = current_user {
                    parse::apply_inventory(&mut s.campaigns, user);
                    parse::apply_earned(&mut s.campaigns, user);
                    s.fetched_at = Some(Instant::now());
                    s.watched_secs_since_fetch = 0;
                }
            }
            "DropCampaignDetails" => {
                if let Some(user) = data.get("user").filter(|v| !v.is_null()) {
                    parse::apply_details(&mut s.campaigns, user);
                }
            }
            "DropCurrentSessionContext" => {
                if let Some(user) = current_user
                    && parse::apply_session(&mut s.campaigns, user).is_some()
                {
                    s.watched_secs_since_fetch = 0;
                    session = true;
                }
            }
            _ => {}
        }
        for campaign in &s.campaigns {
            for drop in &campaign.drops {
                if drop.claimed && before.iter().any(|(id, was)| *id == drop.id && !*was) {
                    claimed_now.push(drop.benefit.clone().unwrap_or_else(|| drop.name.clone()));
                }
            }
        }
        for name in &claimed_now {
            s.claimed.push(name.clone());
        }
        let excess = s.claimed.len().saturating_sub(10);
        s.claimed.drain(..excess);
        if s.fetched_at.is_none() && op == "ViewerDropsDashboard" {
            s.fetched_at = Some(Instant::now());
        }
    });
    if !claimed_now.is_empty() {
        with_app(|app| app.claim_tries = 0);
    }
    fetch_pictures();
    if session || op == "Inventory" || op == "ViewerDropsDashboard" {
        drive();
    }
}

/// Loads the pictures the flyout shows: box art of the listed campaigns and the
/// rewards of the started one.
fn fetch_pictures() {
    let state = super::state();
    let mut urls: Vec<String> = super::view::listed_campaigns(&state)
        .iter()
        .filter_map(|c| c.box_art.clone())
        .collect();
    if let Some(campaign) = state.selected_campaign() {
        urls.extend(campaign.drops.iter().filter_map(|d| d.image_url.clone()));
    }
    images::fetch_missing(urls);
}

/// Decides what to do next for the started campaign: stop when it is done,
/// look for a channel, check the playing one, or move on when it earns nothing.
fn drive() {
    let Some((login, logged, selected, channel)) = with_app(|app| {
        (
            app.login,
            app.logged_in,
            app.selected.clone(),
            app.channel.clone(),
        )
    }) else {
        return;
    };
    if login || logged != Some(true) {
        return;
    }
    let state = super::state();
    let now = now_unix();
    let Some(id) = selected else {
        if channel.is_some() {
            stop_player();
        }
        set_phase(if state.fetched_at.is_some() {
            Phase::Idle
        } else {
            Phase::Starting
        });
        return;
    };
    if state.stalled.contains(&id) {
        campaign_done(&state, &id);
        return;
    }
    let Some(campaign) = state.campaigns.iter().find(|c| c.id == id) else {
        if state.fetched_at.is_some() && with_app(|app| app.refreshed.is_some()).unwrap_or(false) {
            // Gone from the list: the campaign ended.
            campaign_done(&state, &id);
        } else {
            set_phase(Phase::Starting);
        }
        return;
    };
    // Nothing left to watch for and the rest cannot be claimed (the account is
    // not linked, the claims kept failing, or the rest closed): go on with the
    // next campaign.
    let claims_failed = with_app(|app| app.claim_tries >= CLAIM_TRIES).unwrap_or(false);
    let stuck = !campaign.drops.is_empty()
        && campaign.nothing_to_watch(now)
        && (!campaign.connected
            || claims_failed
            || !campaign.drops.iter().any(parse::Drop::claimable));
    if campaign.finished() || stuck || campaign.ends.is_some_and(|end| end <= now) {
        campaign_done(&state, &id);
        return;
    }
    if let Some(playing) = channel {
        let watched = campaign.totals().0;
        let (switch, check) = with_app(|app| {
            match app.progress {
                Some((last, _)) if watched <= last => {}
                _ => app.progress = Some((watched, Instant::now())),
            }
            let stuck = app
                .progress
                .is_some_and(|(_, since)| since.elapsed() >= NO_PROGRESS_SWITCH)
                && app
                    .channel_since
                    .is_some_and(|since| since.elapsed() >= NO_PROGRESS_SWITCH);
            let check = !stuck
                && !is_pending(app.check_pending)
                && app.checked.is_none_or(|at| at.elapsed() >= CHECK_EVERY);
            if check {
                app.check_pending = Some(Instant::now());
            }
            (stuck, check)
        })
        .unwrap_or((false, false));
        if switch {
            leave_channel(&playing);
        } else if check {
            spawn_check(playing, campaign.game_id.clone());
        }
        return;
    }
    let search = with_app(|app| {
        let due = !is_pending(app.search_pending) && Instant::now() >= app.next_search;
        if due {
            app.search_pending = Some(Instant::now());
        }
        due
    })
    .unwrap_or(false);
    if search {
        set_phase(Phase::Searching);
        spawn_search(campaign.clone());
    }
}

/// The started campaign is done or ended: start the next one (a preferred
/// game's first, else a random one), or stop when none is left.
fn campaign_done(state: &super::DropsState, id: &str) {
    stop_player();
    let mut skip = with_app(|app| {
        if !app.done.iter().any(|d| d == id) {
            app.done.push(id.to_owned());
        }
        app.done.clone()
    })
    .unwrap_or_default();
    skip.extend(state.stalled.iter().cloned());
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    match parse::pick_next(
        &state.campaigns,
        id,
        &skip,
        &state.queue,
        &state.hidden_games,
        now_unix(),
        seed,
    ) {
        Some(next) => super::select(Some(next)),
        None => set_phase(Phase::Done),
    }
}

fn set_phase(phase: Phase) {
    update(|s| {
        if s.phase != phase {
            s.phase = phase;
        }
    });
}

/// Leaves `login` for a while and looks for another channel.
fn leave_channel(login: &str) {
    with_app(|app| {
        app.banned.insert(login.to_owned(), Instant::now());
        app.next_search = Instant::now();
    });
    stop_player();
    drive();
}

fn stop_player() {
    let had = with_app(|app| {
        app.video_time = None;
        app.video_stalls = 0;
        app.progress = None;
        app.channel_since = None;
        app.channel.take().is_some()
    })
    .unwrap_or(false);
    if had {
        navigate(true, "about:blank");
    }
    update(|s| {
        s.channel = None;
        s.playing = None;
        s.channel_always_on = false;
    });
}

fn play(candidate: &Candidate) {
    with_app(|app| {
        app.channel = Some(candidate.login.clone());
        app.channel_since = Some(Instant::now());
        app.progress = None;
        app.checked = Some(Instant::now());
        app.video_time = None;
        app.video_stalls = 0;
        // Progress is read more often while watching.
        app.next_refresh = app.next_refresh.min(Instant::now() + REFRESH_WATCHING);
    });
    navigate(true, &format!("https://www.twitch.tv/{}", candidate.login));
    let always_on = candidate
        .since
        .is_some_and(|since| now_unix() - since >= parse::ALWAYS_ON_SECS);
    update(|s| {
        s.channel = Some(candidate.login.clone());
        s.channel_always_on = always_on;
        s.playing = None;
        s.phase = Phase::Watching;
        s.error = None;
    });
}

fn on_found(campaign: &str, result: Result<Vec<Candidate>, String>) {
    let pick = with_app(|app| {
        app.search_pending = None;
        if app.selected.as_deref() != Some(campaign) || app.channel.is_some() {
            return Err(None);
        }
        app.banned.retain(|_, at| at.elapsed() < BAN_FOR);
        match &result {
            Ok(list) => {
                let pick = list
                    .iter()
                    .find(|c| !app.banned.contains_key(&c.login))
                    .cloned();
                if pick.is_none() {
                    app.next_search = Instant::now() + SEARCH_AGAIN;
                }
                Ok(pick)
            }
            Err(error) => {
                app.next_search = Instant::now() + Duration::from_mins(2);
                Err(Some(error.clone()))
            }
        }
    });
    match pick {
        Some(Ok(Some(candidate))) => play(&candidate),
        Some(Ok(None)) => set_phase(Phase::NoChannel),
        Some(Err(Some(error))) => update(|s| {
            s.phase = Phase::NoChannel;
            s.error = Some(error);
        }),
        _ => {}
    }
}

fn on_checked(login: &str, ok: Option<bool>) {
    let leave = with_app(|app| {
        app.check_pending = None;
        app.checked = Some(Instant::now());
        app.channel.as_deref() == Some(login) && ok == Some(false)
    })
    .unwrap_or(false);
    if leave {
        leave_channel(login);
    }
}

/// Posts a public GQL query and returns its `data`.
fn gql_public(query: &str) -> Option<Value> {
    use opentaskbar_platform::http;
    let mut cfg = http::HttpCfg::new(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
         Chrome/131.0.0.0 Safari/537.36",
    );
    cfg.timeouts = [5_000, 5_000, 15_000, 15_000];
    cfg.max_response_bytes = Some(2 * 1024 * 1024);
    cfg.headers = vec![
        (
            "Client-Id".to_owned(),
            opentaskbar_widgets::telemetry::TWITCH_GQL_CLIENT_ID.to_owned(),
        ),
        (
            "Content-Type".to_owned(),
            "text/plain;charset=UTF-8".to_owned(),
        ),
    ];
    cfg.body = serde_json::json!({ "query": query })
        .to_string()
        .into_bytes();
    let mut body = Vec::new();
    let status = http::request(&cfg, "gql.twitch.tv", "/gql", "POST", |chunk| {
        body.extend_from_slice(chunk);
    })?;
    if status != 200 {
        return None;
    }
    let answer: Value = serde_json::from_slice(&body).ok()?;
    answer.get("data").filter(|d| !d.is_null()).cloned()
}

/// The live channels of `logins` that play `game_id`.
fn live_channels(logins: &[String], game_id: &str) -> Option<Vec<Candidate>> {
    let mut found = Vec::new();
    let mut answered = false;
    for chunk in logins.chunks(20) {
        if let Some(data) = gql_public(&parse::channels_query(chunk)) {
            answered = true;
            found.extend(parse::channels_live(&data, chunk.len(), game_id));
        }
    }
    answered.then_some(found)
}

fn spawn_search(campaign: parse::Campaign) {
    let _ = std::thread::Builder::new()
        .name("otb-twitch-search".to_owned())
        .spawn(move || {
            let result = search(&campaign);
            send(Cmd::Found(campaign.id.clone(), result));
        });
}

/// Live channels for `campaign`, best first: its own channel list when it has
/// one, otherwise the game's streams that have drops on. Twitch credits a
/// campaign without a channel list on any such stream of its game.
fn search(campaign: &parse::Campaign) -> Result<Vec<Candidate>, String> {
    let failed = || "Twitch did not answer the channel search".to_owned();
    let mut list = if campaign.channels.is_empty() {
        if campaign.game_id.is_empty() {
            return Err("The campaign names no game".to_owned());
        }
        let data = gql_public(&parse::streams_query(&campaign.game_id)).ok_or_else(failed)?;
        parse::candidates_from_streams(data.get("game").unwrap_or(&Value::Null))
    } else {
        let logins: Vec<String> = campaign.channels.iter().take(100).cloned().collect();
        live_channels(&logins, &campaign.game_id).ok_or_else(failed)?
    };
    parse::rank_candidates(&mut list, now_unix());
    Ok(list)
}

/// Checks that `login` is still live on `game_id`.
fn spawn_check(login: String, game_id: String) {
    let _ = std::thread::Builder::new()
        .name("otb-twitch-check".to_owned())
        .spawn(move || {
            let ok =
                live_channels(std::slice::from_ref(&login), &game_id).map(|list| !list.is_empty());
            send(Cmd::Checked(login, ok));
        });
}

fn on_tick() {
    let (watching, cycle_due) = with_app(|app| {
        if app.step != Step::Idle
            && app
                .cycle_started
                .is_some_and(|at| at.elapsed() >= CYCLE_TIMEOUT)
        {
            app.step = Step::Idle;
        }
        (
            app.channel.is_some() && !app.login,
            !app.login
                && app.step == Step::Idle
                && app.logged_in != Some(false)
                && Instant::now() >= app.next_refresh,
        )
    })
    .unwrap_or((false, false));
    if watching {
        update(|s| s.watched_secs_since_fetch += TICK.as_secs());
        execute(true, VIDEO_JS);
        give_up_if_stalled();
    }
    if cycle_due {
        begin_cycle();
    }
    drive();
}

/// Gives up the started campaign once an hour of watching (over any number of
/// channels) gained it next to nothing, and goes on with the next one.
fn give_up_if_stalled() {
    let state = super::state();
    let Some(campaign) = state.selected_campaign() else {
        return;
    };
    let watched = campaign.totals().0;
    let stalled = with_app(|app| {
        // A read cycle finished lately, so the minutes are current.
        let fresh = app
            .refreshed
            .is_some_and(|at| at.elapsed() < 3 * REFRESH_WATCHING);
        app.stall.observe(&campaign.id, watched, fresh, TICK)
    })
    .unwrap_or(false);
    if stalled {
        let id = campaign.id.clone();
        opentaskbar_core::log::info(format!(
            "Twitch drops: campaign {id} gained under {} minutes in an hour of watching; skipped",
            parse::STALL_MIN_GAIN
        ));
        super::give_up(&id);
        campaign_done(&super::state(), &id);
    }
}

/// The player's video state, once a tick: playing when its position moved; a
/// video stuck for a few ticks gets its page loaded again.
fn on_video(message: &Value) {
    let time = message.get("t").and_then(Value::as_f64).unwrap_or(0.0);
    let found = message
        .get("found")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (playing, reload) = with_app(|app| {
        if app.channel.is_none() || app.login {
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
        let reload = (app.video_stalls >= STALL_RELOAD_TICKS)
            .then(|| {
                app.video_stalls = 0;
                app.video_time = None;
                app.channel.clone()
            })
            .flatten();
        (if first { None } else { Some(moved) }, reload)
    })
    .unwrap_or((None, None));
    if playing.is_some() {
        update(|s| s.playing = playing);
    }
    if let Some(channel) = reload {
        navigate(true, &format!("https://www.twitch.tv/{channel}"));
    }
}

fn begin_login() {
    let Some(hwnd) = with_app(|app| {
        app.login = true;
        app.step = Step::Idle;
        app.hwnd
    }) else {
        return;
    };
    kill_timer(SETTLE_TIMER);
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
        let _ = SetWindowTextW(hwnd, w!("Twitch - OpenTaskbar"));
    }
    layout(hwnd);
    navigate(false, "https://www.twitch.tv/login");
    // SAFETY: as above.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Closing the sign-in window hides it again and reads the account afresh.
fn end_login() {
    let Some(hwnd) = with_app(|app| {
        app.login = false;
        app.logged_in = None;
        app.hwnd
    }) else {
        return;
    };
    update(|s| {
        s.login_open = false;
        if s.phase == Phase::NeedLogin {
            s.phase = Phase::Starting;
        }
    });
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
    layout(hwnd);
    begin_cycle();
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == SETTLE_TIMER {
                on_settled();
            } else {
                on_tick();
            }
            LRESULT(0)
        }
        WM_SIZE => {
            layout(hwnd);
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
