#![windows_subsystem = "windows"]

mod api;
mod http;
mod render;
mod sources;

use http::wide;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, ShellExecuteW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
    BROWSEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

const WM_APP_RESULT: u32 = WM_APP + 1;
const WM_APP_CSWAP: u32 = WM_APP + 2; // claude-swap finished; lparam: Box<Result<(), String>>
const WM_APP_SETUP_NOTICE: u32 = WM_APP + 3;
const T_LAYOUT: usize = 1; // keeps the widget attached and positioned
const T_ROLL: usize = 5; // animation frames while numbers roll
/// How long a changed number rolls.
const ROLL_SECS: f32 = 0.45;
const T_TICK: usize = 3; // refreshes tooltip countdowns
const T_FETCH_BASE: usize = 1000; // + account id, one-shot: that account's next fetch

const ID_REFRESH: usize = 1;
const ID_OPEN: usize = 2;
const ID_OPEN_CODEX: usize = 24;
const ID_SHOW_CLAUDE: usize = 27;
const ID_SHOW_CODEX: usize = 25;
const ID_SHOW_AGY: usize = 26;
const ID_LOGIN_CLAUDE: usize = 28;
const ID_LOGIN_CODEX: usize = 29;
const ID_LOGIN_AGY: usize = 30;
const ID_AGY_GROUP_BASE: usize = 1000;
const ID_CSWAP: usize = 9;
const ID_AUTOSTART: usize = 3;
const ID_EXIT: usize = 4;
const ID_SHOW_LEFT: usize = 5;
const ID_LABEL_MODE_BASE: usize = 700;
const ID_HIDE_LABELS: usize = 8;
const ID_ON_LEFT: usize = 11;
const ID_PIXEL_ICON: usize = 12;
const ID_RINGS: usize = 13;
const ID_RING_TEXT: usize = 14;
const ID_ROLL: usize = 15;
const ID_HIDE_FIVE: usize = 16;
const ID_HIDE_WEEK: usize = 17;
const ID_HIDE_FABLE: usize = 18;
const ID_CLAUDE_ICON: usize = 19;
const ID_RING_COLOR_ONLY: usize = 20;
const ID_RING_SPACE: usize = 21;
const ID_HIDE_PERCENT: usize = 22;
const ID_FAKE_DATA: usize = 23;
const ID_RING_MARGIN_BASE: usize = 600; // + index into RING_MARGINS
/// Gap between a ring's number and the ring (pixels at 100% scaling).
const RING_MARGINS: [u32; 7] = [0, 1, 2, 3, 4, 5, 6];
const DEFAULT_RING_MARGIN: u32 = 2;
/// Dev-only options exist in debug builds and with `--features dev`.
const DEV: bool = cfg!(any(debug_assertions, feature = "dev"));
/// Fake data changes this often.
const FAKE_DATA_SECS: u32 = 15;
const AGY_MIN_SECS: u32 = 60;
const ID_ADD_ACCOUNT: usize = 7;
const ID_REMOVE_BASE: usize = 300; // + index into the menu snapshot
const ID_PER_COL_BASE: usize = 400; // + accounts per column (1 to 3)
const DEFAULT_PER_COL: u32 = 2;
const ID_FONT_BASE: usize = 200; // + index into FONT_SIZES
const ID_ICON_SIZE_BASE: usize = 500; // + index into ICON_SIZES
const ID_INTERVAL_BASE: usize = 100; // + index into INTERVALS

/// Update interval choices (seconds, menu label).
const INTERVALS: [(u32, &str); 7] = [
    (30, "30초"),
    (60, "1분"),
    (120, "2분"),
    (300, "5분"),
    (600, "10분"),
    (900, "15분"),
    (1800, "30분"),
];
const DEFAULT_INTERVAL: u32 = 120;

/// Font size choices (pixels at 100% scaling, menu label).
const FONT_SIZES: [(u32, &str); 6] = [
    (12, "아주 작게"),
    (13, "작게"),
    (14, "보통"),
    (15, "크게"),
    (16, "더 크게"),
    (18, "아주 크게"),
];
/// Icon size choices (pixels at 100% scaling, menu label).
const ICON_SIZES: [(u32, &str); 4] = [(14, "작게"), (18, "보통"), (22, "크게"), (26, "아주 크게")];
const DEFAULT_ICON_SIZE: u32 = 18;
use render::DEFAULT_FONT_SIZE;

const USAGE_URL: &str = "https://claude.ai/settings/usage";
const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: *const u16 = w!("AiUsageWidgetRs");
const SETTINGS_KEY: *const u16 = w!("Software\\AiUsageWidgetRs");

#[derive(Clone, PartialEq)]
struct RenderKey {
    h: i32,
    vertical: bool,
    dpi: u32,
    dark: bool,
    hover: bool,
    /// Per account: rounded 5-hour %, weekly %, Fable %, stale.
    rows: Vec<(Kind, Option<i64>, Option<i64>, Option<i64>, bool, Option<u32>)>,
    show_left: bool,
    font_size: u32,
    icon_size: u32,
    label_mode: u32,
    pixel_icon: bool,
    rings: bool,
    ring_text: bool,
    ring_color_only: bool,
    ring_space: bool,
    ring_margin: u32,
    hide_labels: bool,
    hide_percent: bool,
    hide_five: bool,
    hide_week: bool,
    hide_fable: bool,
    rows_per_col: u32,
}

/// One Claude Code login, found in its config folder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Claude,
    Codex,
    Agy,
}

impl Kind {
    fn show_setting(self) -> &'static str {
        match self {
            Kind::Claude => "ShowClaude",
            Kind::Codex => "ShowCodex",
            Kind::Agy => "ShowAgy",
        }
    }
}

struct Account {
    kind: Kind,
    visible: bool,
    details: Vec<String>,
    group: Option<String>,
    as_of: Option<i64>,
    last_started: Option<Instant>,
    refetch: bool,
    /// Stable id; also picks the account's fetch timer.
    id: u32,
    dir: PathBuf,
    /// Email, or the folder name until it's known.
    label: String,
    usage: Option<api::Usage>,
    /// While the numbers roll: the usage before the last update, and when it arrived.
    prev: Option<(api::Usage, Instant)>,
    last_ok: Option<i64>,
    error: Option<api::FetchError>,
    fetching: bool,
    /// Rate-limit errors in a row; each one doubles the wait.
    rate_limited: u32,
}

impl Account {
    fn new(id: u32, kind: Kind, dir: PathBuf, visible: bool) -> Account {
        let label = match kind {
            Kind::Claude => api::account_label(&dir),
            Kind::Codex => "Codex".into(),
            Kind::Agy => "agy".into(),
        };
        Account { id, kind, visible, details: Vec::new(), group: None, as_of: None, last_started: None, refetch: false, dir, label, usage: None, prev: None, last_ok: None, error: None, fetching: false, rate_limited: 0 }
    }

    fn is_stale(&self) -> bool {
        (self.error.is_some() && self.last_ok.map_or(true, |t| now() - t > 600))
            || (self.kind == Kind::Codex && self.as_of.is_some_and(|t| now() - t > 6 * 3600))
    }

    fn account_label(&self) -> &str {
        &self.label
    }

    fn display_usage(&self, mut usage: api::Usage) -> api::Usage {
        let now = now();
        for limit in [&mut usage.five_hour, &mut usage.weekly, &mut usage.fable].into_iter().flatten() {
            if limit.resets_at.is_some_and(|t| t <= now) {
                limit.percent = 0.0;
                limit.resets_at = None;
            }
        }
        usage
    }
}

struct State {
    ctl: HWND,
    widget: HWND,
    tip: HWND,
    taskbar: HWND,
    taskbar_created_msg: u32,
    accounts: Vec<Account>,
    next_id: u32,
    hover: bool,
    dark: bool,
    rendered: Option<RenderKey>,
    pos: (i32, i32, i32, i32),
    /// Seconds between usage fetches.
    interval: u32,
    /// Show what's left instead of what's used.
    show_left: bool,
    /// Text size in pixels at 100% scaling.
    font_size: u32,
    icon_size: u32,
    /// Leave out the Claude mark.
    label_mode: u32,
    /// Leave out the `5h` / `주` labels.
    hide_labels: bool,
    hide_percent: bool,
    /// Sit at the taskbar's left end instead of next to the tray.
    on_left: bool,
    /// Pixel-art mark instead of the asterisk.
    pixel_icon: bool,
    /// A progress ring for each limit, and whether its number sits inside it.
    rings: bool,
    ring_text: bool,
    ring_color_only: bool,
    ring_space: bool,
    ring_margin: u32,
    /// Roll the digits when a number changes.
    roll: bool,
    /// Limits turned off in "표시할 한도". The 5-hour and Fable groups
    /// also hide on their own for plans without them.
    hide_five: bool,
    hide_week: bool,
    hide_fable: bool,
    /// Accounts stacked in each column of the widget.
    rows_per_col: u32,
    /// Dev only: random usage instead of the API.
    fake_data: bool,
    /// Dev only: the tooltip shown while hovering a menu item.
    menu_tip: HWND,
    /// claude-swap's `cswap.exe`, found once at launch.
    cswap: Option<PathBuf>,
    /// A `cswap switch` is running.
    cswap_running: bool,
    agy_path: Option<PathBuf>,
    agy_group: Option<String>,
    agy_groups: Vec<String>,

}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State {
        ctl: null_mut(), widget: null_mut(), tip: null_mut(), taskbar: null_mut(),
        taskbar_created_msg: 0, accounts: Vec::new(), next_id: 0,
        hover: false, dark: false, rendered: None, pos: (0, 0, 0, 0),
        interval: DEFAULT_INTERVAL, show_left: false,
        font_size: DEFAULT_FONT_SIZE, icon_size: DEFAULT_ICON_SIZE, label_mode: 1, hide_labels: false, hide_percent: false, on_left: false, pixel_icon: false, rings: false, ring_text: false, ring_color_only: false, ring_space: false, ring_margin: DEFAULT_RING_MARGIN, roll: false, hide_five: false, hide_week: false, hide_fable: false, rows_per_col: DEFAULT_PER_COL,
        fake_data: false, menu_tip: null_mut(),
        cswap: None, cswap_running: false, agy_path: None, agy_group: None, agy_groups: Vec::new(),
    });
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

fn main() {
    unsafe {
        let mutex = CreateMutexW(null(), 0, w!("Local\\AiUsageWidgetRs.Singleton"));
        if mutex.is_null() {
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            return;
        }
        repoint_autostart();
        // The folder picker needs COM on this thread.
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let hinst = GetModuleHandleW(null());
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        for (name, proc_) in [
            (w!("AiUsageRsCtl"), Some(ctl_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT)),
            (w!("AiUsageRsWidget"), Some(widget_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT)),
        ] {
            let wc = WNDCLASSW {
                lpfnWndProc: proc_,
                hInstance: hinst,
                lpszClassName: name,
                hCursor: cursor,
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
        }
        let mut icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        InitCommonControlsEx(&mut icc);

        // Hidden top-level window: owns timers and receives broadcasts
        // (TaskbarCreated, theme changes) that a taskbar child would not.
        let ctl = CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("AiUsageRsCtl"), w!("AI 사용량"), WS_POPUP,
            0, 0, 0, 0, null_mut(), null_mut(), hinst, null(),
        );
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        with(|s| {
            s.ctl = ctl;
            s.taskbar_created_msg = msg;
            s.dark = system_dark();
            s.interval = read_setting("IntervalSeconds")
                .filter(|v| (30..=1800).contains(v))
                .unwrap_or(DEFAULT_INTERVAL);
            s.show_left = read_setting("ShowRemaining") == Some(1);
            s.icon_size = read_setting("IconSize")
                .filter(|v| ICON_SIZES.iter().any(|(px, _)| px == v))
                .unwrap_or(DEFAULT_ICON_SIZE);
            s.font_size = read_setting("FontSize")
                .filter(|v| FONT_SIZES.iter().any(|(f, _)| f == v))
                .unwrap_or(DEFAULT_FONT_SIZE);
            s.label_mode = match read_setting("LabelMode") {
                Some(mode @ 0..=2) => mode,
                None if read_setting("HideIcon") == Some(1) => 0,
                _ => 1,
            };
            s.hide_labels = read_setting("HideLabels") == Some(1);
            s.hide_percent = read_setting("HidePercent") == Some(1);
            s.on_left = read_setting("OnLeft") == Some(1);
            s.pixel_icon = read_setting("PixelIcon") == Some(1);
            s.rings = read_setting("Rings") == Some(1);
            s.ring_text = read_setting("RingText") == Some(1);
            s.ring_color_only = read_setting("RingColorOnly") == Some(1);
            s.ring_space = read_setting("RingSpace") == Some(1);
            s.ring_margin = read_setting("RingMargin")
                .filter(|m| RING_MARGINS.contains(m))
                .unwrap_or(DEFAULT_RING_MARGIN);
            s.roll = read_setting("RollNumbers") == Some(1);
            s.hide_five = read_setting("HideFiveHour") == Some(1);
            s.hide_week = read_setting("HideWeekly") == Some(1);
            s.hide_fable = read_setting("HideFable") == Some(1);
            s.fake_data = DEV && read_setting("FakeData") == Some(1);
            s.cswap = find_cswap();
            s.rows_per_col = read_setting("AccountsPerColumn")
                .filter(|v| (1..=render::MAX_ROWS_PER_COLUMN as u32).contains(v))
                .unwrap_or(DEFAULT_PER_COL);
            let show_claude = read_setting(Kind::Claude.show_setting()).unwrap_or(1) != 0;
            for dir in load_account_dirs() {
                let id = s.next_id;
                s.next_id += 1;
                s.accounts.push(Account::new(id, Kind::Claude, dir, show_claude));
            }
            s.agy_path = read_string_setting("AgyPath").filter(|p| !p.is_empty()).map(PathBuf::from);
            s.agy_group = read_string_setting("AgyGroup");
            for kind in [Kind::Codex, Kind::Agy] {
                let id = s.next_id;
                s.next_id += 1;
                let visible = read_setting(kind.show_setting()).unwrap_or(1) != 0;
                s.accounts.push(Account::new(id, kind, PathBuf::new(), visible));
            }
        });
        let show_setup_notice = setup_sources();
        ensure_widget();
        SetTimer(ctl, T_LAYOUT, 1000, None);
        SetTimer(ctl, T_TICK, 30_000, None);
        start_fetch_all();
        if show_setup_notice {
            PostMessageW(ctl, WM_APP_SETUP_NOTICE, 0, 0);
        }

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        CloseHandle(mutex);
    }
}

// ---------- data ----------

fn start_fetch(id: u32) {
    let job = with(|s| {
        let a = s.accounts.iter_mut().find(|a| a.id == id)?;
        if !a.visible || a.fetching {
            return None;
        }
        if a.kind == Kind::Agy {
            if let Some(at) = a.last_started {
                let remaining = std::time::Duration::from_secs(AGY_MIN_SECS.into())
                    .saturating_sub(at.elapsed());
                if !remaining.is_zero() {
                    let millis = remaining.as_millis() as u32 + 1;
                    unsafe { SetTimer(s.ctl, T_FETCH_BASE + id as usize, millis, None) };
                    return None;
                }
            }
        }
        a.fetching = true;
        a.last_started = Some(Instant::now());
        Some((s.ctl as isize, a.kind, a.dir.clone(), s.fake_data, s.agy_path.clone(), s.agy_group.clone()))
    });
    let Some((ctl, kind, dir, fake, path, group)) = job else { return };
    unsafe { KillTimer(ctl as HWND, T_FETCH_BASE + id as usize) };
    std::thread::spawn(move || {
        let label = (kind == Kind::Claude).then(|| api::account_label(&dir));
        let r = if fake {
            let mut usage = api::fake_usage();
            if kind != Kind::Claude {
                usage.fable = None;
            }
            Ok(sources::Reading {
                usage,
                as_of: (kind == Kind::Codex).then(now),
                group: (kind == Kind::Agy).then(|| group.unwrap_or_else(|| "Gemini Models".into())),
                ..sources::Reading::default()
            })
        } else {
            match kind {
                Kind::Claude => api::fetch(&dir).map(|usage| sources::Reading { usage, ..sources::Reading::default() }),
                Kind::Codex => sources::codex(),
                Kind::Agy => sources::agy(path.as_deref(), group.as_deref()),
            }
        };
        let msg = Box::new(FetchResult { id, label, r });
        unsafe { PostMessageW(ctl as HWND, WM_APP_RESULT, 0, Box::into_raw(msg) as LPARAM) };
    });
}

fn start_fetch_all() {
    for id in with(|s| s.accounts.iter().filter(|a| a.visible).map(|a| a.id).collect::<Vec<_>>()) {
        start_fetch(id);
    }
}

struct FetchResult {
    id: u32,
    label: Option<String>,
    r: Result<sources::Reading, api::FetchError>,
}

fn on_result(res: FetchResult) {
    let next = with(|s| {
        let interval = s.interval;
        let roll = s.roll;
        // Ignore results for an account removed while it was fetching.
        let a = s.accounts.iter_mut().find(|a| a.id == res.id)?;
        a.fetching = false;
        if let Some(label) = res.label {
            a.label = label;
        }
        let limited = a.kind == Kind::Claude && matches!(res.r, Err(api::FetchError::RateLimited));
        match res.r {
            Ok(u) => {
                a.prev = a.usage.filter(|_| roll).map(|old| (old, Instant::now()));
                a.usage = Some(u.usage);
                a.details = u.details;
                a.as_of = u.as_of;
                if let Some(group) = u.group {
                    a.label = format!("agy ({group})");
                    a.group = Some(group);
                }
                if a.kind == Kind::Agy && !u.groups.is_empty() {
                    s.agy_groups = u.groups;
                }
                a.last_ok = Some(now());
                a.error = None;
            }
            Err(e) => a.error = Some(e),
        }
        if limited {
            a.rate_limited += 1;
        } else {
            a.rate_limited = 0;
        }
        let wait = if s.fake_data { FAKE_DATA_SECS } else { backoff_secs(interval, a.rate_limited) };
        let refetch = std::mem::take(&mut a.refetch);
        let wait = if a.kind == Kind::Agy { wait.max(AGY_MIN_SECS) } else { wait };
        a.visible.then_some((s.ctl, wait, refetch))
    });
    if let Some((ctl, secs, refetch)) = next {
        unsafe {
            if refetch {
                start_fetch(res.id);
            } else {
                SetTimer(ctl, T_FETCH_BASE + res.id as usize, secs * 1000, None);
            }
            SetTimer(ctl, T_ROLL, 15, None); // stops itself once nothing rolls
        }
    }
    ensure_widget();
    update_tooltip();
}

/// Wait before the next fetch. Normally the user's interval. After rate-limit
/// errors in a row it doubles each time, up to 10 minutes (never below the
/// user's interval).
fn backoff_secs(interval: u32, rate_limited: u32) -> u32 {
    const MAX_BACKOFF: u32 = 600;
    let grown = interval.saturating_mul(1 << rate_limited.min(10));
    grown.min(MAX_BACKOFF).max(interval)
}

// ---------- widget ----------

/// Creates the widget inside the taskbar if needed, positions it just left of
/// the tray area, and redraws it when anything visible changed.
fn ensure_widget() {
    unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), null());
        let (mut widget, old_taskbar) = with(|s| (s.widget, s.taskbar));
        if taskbar.is_null() {
            return;
        }
        if widget.is_null() || IsWindow(widget) == 0 || taskbar != old_taskbar {
            if !widget.is_null() && IsWindow(widget) != 0 {
                DestroyWindow(widget);
            }
            widget = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("AiUsageRsWidget"), w!("AI 사용량"),
                WS_CHILD | WS_CLIPSIBLINGS,
                0, 0, 1, 1, taskbar, null_mut(), GetModuleHandleW(null()), null(),
            );
            if widget.is_null() {
                return;
            }
            let tip = create_tooltip(widget);
            with(|s| {
                s.widget = widget;
                s.taskbar = taskbar;
                s.tip = tip;
                s.rendered = None;
                s.pos = (0, 0, 0, 0);
            });
            update_tooltip();
        }

        let mut tb = std::mem::zeroed::<RECT>();
        GetWindowRect(taskbar, &mut tb);
        let tray = FindWindowExW(taskbar, null_mut(), w!("TrayNotifyWnd"), null());
        let mut tr = std::mem::zeroed::<RECT>();
        if tray.is_null() || GetWindowRect(tray, &mut tr) == 0 {
            tr = tb;
            tr.left = tb.right;
            tr.top = tb.bottom;
        }
        // A vertical taskbar (ExplorerPatcher, Windhawk, Windows 10) is taller than wide:
        // the widget then stacks its lines and `h` is the bar's width.
        let vertical = tb.bottom - tb.top > tb.right - tb.left;
        let h = if vertical { tb.right - tb.left } else { tb.bottom - tb.top };
        let dpi = GetDpiForWindow(taskbar).max(96);
        let scale = dpi as f32 / 96.0;

        let (key, needs_render, model) = with(|s| {
            let rows: Vec<render::Row> = s
                .accounts
                .iter()
                .filter(|a| a.visible)
                .map(|a| {
                    let u = a.display_usage(a.usage.unwrap_or_default());
                    render::Row {
                        kind: a.kind,
                        label: match a.kind {
                            Kind::Claude => "Claude",
                            Kind::Codex => "Codex",
                            Kind::Agy => "agy",
                        }.into(),
                        five: u.five_hour.map(|l| l.percent),
                        week: u.weekly.map(|l| l.percent),
                        fable: u.fable.map(|l| l.percent),
                        roll: a.prev.and_then(|(o, at)| {
                            let o = a.display_usage(o);
                            let t = at.elapsed().as_secs_f32() / ROLL_SECS;
                            let pct = |l: Option<api::Limit>| l.map(|l| l.percent);
                            (t < 1.0).then_some(([pct(o.five_hour), pct(o.weekly), pct(o.fable)], t))
                        }),
                        stale: a.is_stale(),
                    }
                })
                .collect();
            // Plans without a 5-hour limit (Ultra) report none: hide the group
            // on its own once every loaded account says so.
            let mut loaded = s.accounts.iter().filter(|a| a.visible).filter_map(|a| a.usage).peekable();
            let hide_five = s.hide_five || (loaded.peek().is_some() && loaded.all(|u| !u.has_five_hour));
            let key = RenderKey {
                h,
                vertical,
                dpi,
                dark: s.dark,
                hover: s.hover,
                rows: rows
                    .iter()
                    .map(|r| {
                        let pct = |v: Option<f64>| v.map(|p| p.round() as i64);
                        (r.kind, pct(r.five), pct(r.week), pct(r.fable), r.stale, r.roll.map(|(_, t)| (t * 1000.0) as u32))
                    })
                    .collect(),
                show_left: s.show_left,
                font_size: s.font_size,
                icon_size: s.icon_size,
                label_mode: s.label_mode,
                pixel_icon: s.pixel_icon,
                rings: s.rings,
                ring_text: s.ring_text,
                ring_color_only: s.ring_color_only,
                ring_space: s.ring_space,
                ring_margin: s.ring_margin,
                hide_labels: s.hide_labels,
                hide_percent: s.hide_percent,
                hide_five,
                hide_week: s.hide_week,
                hide_fable: s.hide_fable,
                rows_per_col: s.rows_per_col,
            };
            let model = render::Model {
                rows,
                hover: s.hover,
                dark: s.dark,
                show_left: s.show_left,
                font_size: s.font_size,
                icon_size: s.icon_size,
                label_mode: s.label_mode,
                pixel_icon: s.pixel_icon,
                rings: s.rings,
                ring_text: s.ring_text,
                ring_color_only: s.ring_color_only,
                ring_space: s.ring_space,
                ring_margin: s.ring_margin,
                hide_labels: s.hide_labels,
                hide_percent: s.hide_percent,
                hide_five,
                hide_week: s.hide_week,
                hide_fable: s.hide_fable,
                rows_per_col: s.rows_per_col as usize,
            };
            let changed = s.rendered.as_ref() != Some(&key);
            (key, changed, model)
        });

        let (mut w, mut wh) = with(|s| (s.pos.2, s.pos.3));
        if needs_render {
            let frame = render::render(&model, h, scale, vertical.then_some(h));
            w = frame.w;
            wh = frame.h;
            present(widget, &frame);
            with(|s| s.rendered = Some(key));
        }

        let gap = (2.0 * scale) as i32;
        let on_left = with(|s| s.on_left);
        let pos = if vertical {
            // Centered across the bar, above the tray, or at the top with "left side".
            let y = if on_left { gap } else { tr.top - tb.top - wh - gap };
            (((h - w) / 2).max(0), y.max(0), w, wh)
        } else {
            // The left end is free on a centered taskbar (unless the Widgets button is on).
            let x = if on_left { gap } else { tr.left - tb.left - w - gap };
            (x.max(0), 0, w, h)
        };
        let moved = with(|s| {
            let changed = s.pos != pos;
            s.pos = pos;
            changed
        });
        // Stay above the taskbar's own XAML content.
        let on_top = GetWindow(taskbar, GW_CHILD) == widget;
        if moved || !on_top || IsWindowVisible(widget) == 0 {
            SetWindowPos(widget, HWND_TOP, pos.0, pos.1, pos.2, pos.3,
                SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

unsafe fn present(widget: HWND, f: &render::Frame) {
    let dc = CreateCompatibleDC(null_mut());
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: f.w,
            biHeight: -f.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        },
        ..std::mem::zeroed()
    };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    std::ptr::copy_nonoverlapping(f.px.as_ptr(), bits as *mut [u8; 4], f.px.len());
    let old = SelectObject(dc, bmp);
    let size = SIZE { cx: f.w, cy: f.h };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(widget, null_mut(), null(), &size, dc, &src, 0, &blend, ULW_ALPHA);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}

unsafe fn create_tooltip(widget: HWND) -> HWND {
    let tip = CreateWindowExW(
        WS_EX_TOPMOST, TOOLTIPS_CLASSW, null(),
        WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
        CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
        widget, null_mut(), GetModuleHandleW(null()), null(),
    );
    let mut text = wide("AI 사용량");
    let ti = tool_info(widget, text.as_mut_ptr());
    SendMessageW(tip, TTM_ADDTOOLW, 0, &ti as *const _ as LPARAM);
    SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, 600);
    SendMessageW(tip, TTM_SETDELAYTIME, TTDT_AUTOPOP as usize, 30_000);
    tip
}

fn tool_info(widget: HWND, text: *mut u16) -> TTTOOLINFOW {
    TTTOOLINFOW {
        cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_IDISHWND | TTF_SUBCLASS,
        hwnd: widget,
        uId: widget as usize,
        lpszText: text,
        ..unsafe { std::mem::zeroed() }
    }
}

fn update_tooltip() {
    let (tip, widget, text) = with(|s| (s.tip, s.widget, tooltip_text(s)));
    if tip.is_null() {
        return;
    }
    let mut t = wide(&text);
    let ti = tool_info(widget, t.as_mut_ptr());
    unsafe { SendMessageW(tip, TTM_UPDATETIPTEXTW, 0, &ti as *const _ as LPARAM) };
}

fn tooltip_text(s: &State) -> String {
    let mut out = String::from("AI 사용량");
    let count = s.accounts.iter().filter(|a| a.visible).count();
    let multi = count > 1;
    let indent = if multi { "  " } else { "" };
    let line = |name: &str, l: Option<api::Limit>, with_day: bool| -> String {
        match l {
            None => format!("\n{indent}{name}: –"),
            Some(l) => {
                let used = l.percent.round().clamp(0.0, 100.0) as i64;
                let mut t = format!("\n{indent}{name}: {used}% 사용 · {}% 남음", 100 - used);
                if let Some(at) = l.resets_at.filter(|&at| at > now()) {
                    t += &format!(
                        " · 리셋 {} 뒤 ({})",
                        countdown(at - now()),
                        local_time(at, with_day)
                    );
                }
                t
            }
        }
    };
    for (i, a) in s.accounts.iter().filter(|a| a.visible).enumerate() {
        if multi {
            // Say where the account sits: columns top to bottom, then left to right.
            let per = if s.rendered.as_ref().is_some_and(|key| key.vertical) {
                count
            } else {
                s.rows_per_col as usize
            };
            out += &format!("\n\n{}. {}", i + 1, a.account_label());
            out += &format!(" ({}열 {}행)", i / per + 1, i % per + 1);
        } else if a.kind != Kind::Claude {
            out += &format!("\n{}", a.account_label());
        }
        let u = a.display_usage(a.usage.unwrap_or_default());
        if a.usage.is_some() {
            if u.has_five_hour {
                out += &line("5시간", u.five_hour, false);
            }
            out += &line("주간", u.weekly, true);
            if u.fable.is_some() {
                out += &line("Fable(주간)", u.fable, true);
            }
        }
        if a.kind == Kind::Codex {
            if let Some(t) = a.as_of {
                out += &format!("\n{indent}기준 {}", local_time(t, true));
            }
        } else if let Some(t) = a.last_ok {
            out += &format!("\n{indent}갱신 {}", local_time(t, false));
        }
        for detail in &a.details {
            out += &format!("\n  {detail}");
        }
        if let Some(e) = &a.error {
            out += &format!("\n{indent}⚠ {}", e.message());
            if matches!(e, api::FetchError::NoLogin | api::FetchError::LoginExpired | api::FetchError::NotSetUp(_)) {
                out += &format!("\n{indent}→ 우클릭 > 로그인·설치 안내");
            }
        } else if a.usage.is_none() {
            out += &format!("\n{indent}불러오는 중…");
        }
    }
    out
}

fn countdown(secs: i64) -> String {
    let m = (secs.max(0) + 59) / 60;
    let (d, h, mm) = (m / 1440, (m % 1440) / 60, m % 60);
    if d > 0 {
        format!("{d}일 {h}시간")
    } else if h > 0 {
        format!("{h}시간 {mm}분")
    } else {
        format!("{mm}분")
    }
}

fn local_time(unix: i64, with_day: bool) -> String {
    unsafe {
        let ft_val = (unix + 11_644_473_600) as u64 * 10_000_000;
        let ft = FILETIME { dwLowDateTime: ft_val as u32, dwHighDateTime: (ft_val >> 32) as u32 };
        let mut utc = std::mem::zeroed();
        let mut local = std::mem::zeroed();
        FileTimeToSystemTime(&ft, &mut utc);
        SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local);
        let mut buf = [0u16; 64];
        let mut out = String::new();
        if with_day {
            let n = GetDateFormatEx(w!("ko-KR"), 0, &local, w!("ddd"), buf.as_mut_ptr(), 64, null());
            if n > 1 {
                out = String::from_utf16_lossy(&buf[..n as usize - 1]) + " ";
            }
        }
        let n = GetTimeFormatEx(w!("ko-KR"), 0, &local, w!("tt h:mm"), buf.as_mut_ptr(), 64);
        if n > 1 {
            out += &String::from_utf16_lossy(&buf[..n as usize - 1]);
        }
        out
    }
}

// ---------- settings ----------

fn system_dark() -> bool {
    let mut v: u32 = 1;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as *mut _, &mut size,
        )
    };
    r == ERROR_SUCCESS && v == 0
}

fn read_setting(name: &str) -> Option<u32> {
    let mut v: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, SETTINGS_KEY, wide(name).as_ptr(), RRF_RT_REG_DWORD,
            null_mut(), &mut v as *mut u32 as *mut _, &mut size)
    };
    (r == ERROR_SUCCESS).then_some(v)
}

fn write_setting(name: &str, v: u32) {
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, SETTINGS_KEY, wide(name).as_ptr(), REG_DWORD,
            &v as *const u32 as *const _, 4);
    }
}

/// Detect local tools once and return whether to show the setup notice.
fn setup_sources() -> bool {
    if read_setting("SetupDone").is_some() {
        return false;
    }
    let detected = with(|s| [
        (Kind::Claude, s.accounts.iter().any(|a| a.kind == Kind::Claude && api::has_login(&a.dir))),
        (Kind::Codex, sources::codex_has_history()),
        (Kind::Agy, sources::find_agy(s.agy_path.as_deref()).is_some()),
    ]);
    let any_detected = detected.iter().any(|&(_, found)| found);
    if any_detected {
        for (kind, found) in detected {
            if !found && read_setting(kind.show_setting()).is_none() {
                write_setting(kind.show_setting(), 0);
                with(|s| {
                    for a in s.accounts.iter_mut().filter(|a| a.kind == kind) {
                        a.visible = false;
                    }
                });
            }
        }
    }
    write_setting("SetupDone", 1);
    !any_detected
}

fn set_interval(secs: u32) {
    with(|s| s.interval = secs);
    write_setting("IntervalSeconds", secs);
    // Apply right away: fetch now, then keep the new pace. Accounts that are
    // mid-fetch pick up the new pace when they finish.
    start_fetch_all();
}

fn read_string_setting(name: &str) -> Option<String> {
    let name = wide(name);
    let mut size = 0u32;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, SETTINGS_KEY, name.as_ptr(), RRF_RT_REG_SZ,
            null_mut(), null_mut(), &mut size) != ERROR_SUCCESS
        {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        size = (buf.len() * 2) as u32;
        if RegGetValueW(HKEY_CURRENT_USER, SETTINGS_KEY, name.as_ptr(), RRF_RT_REG_SZ,
            null_mut(), buf.as_mut_ptr() as *mut _, &mut size) != ERROR_SUCCESS
        {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn write_string_setting(name: &str, v: &str) {
    let v = wide(v);
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, SETTINGS_KEY, wide(name).as_ptr(), REG_SZ,
            v.as_ptr() as *const _, (v.len() * 2) as u32);
    }
}

// ---------- accounts ----------

/// Saved account folders, separated by `|` (which paths can't contain).
/// With nothing saved, the one account Claude Code uses by default.
fn load_account_dirs() -> Vec<PathBuf> {
    let dirs: Vec<PathBuf> = read_string_setting("Accounts")
        .unwrap_or_default()
        .split('|')
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    if dirs.is_empty() {
        vec![api::default_dir()]
    } else {
        dirs
    }
}

fn save_accounts() {
    let joined = with(|s| {
        s.accounts.iter().filter(|a| a.kind == Kind::Claude).map(|a| a.dir.display().to_string()).collect::<Vec<_>>().join("|")
    });
    write_string_setting("Accounts", &joined);
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    norm(a) == norm(b)
}

unsafe fn message(text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let ctl = with(|s| s.ctl);
    MessageBoxW(ctl, wide(text).as_ptr(), w!("AI 사용량"), flags | MB_SETFOREGROUND)
}

/// Asks for a folder with the standard Windows folder picker.
unsafe fn pick_folder() -> Option<PathBuf> {
    let ctl = with(|s| s.ctl);
    let title = wide(
        "Claude Code 설정 폴더(CLAUDE_CONFIG_DIR, 예: .claude-work) 또는 .claude가 들어 있는 사용자 폴더를 선택하세요.",
    );
    let bi = BROWSEINFOW {
        hwndOwner: ctl,
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..std::mem::zeroed()
    };
    let pidl = SHBrowseForFolderW(&bi);
    if pidl.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0;
    CoTaskMemFree(pidl as *const _);
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

unsafe fn add_account() {
    let Some(picked) = pick_folder() else { return };
    // Accept the config folder itself, or a home folder holding `.claude`.
    let dir = if api::has_login(&picked) {
        picked
    } else if api::has_login(&picked.join(".claude")) {
        picked.join(".claude")
    } else {
        let text = format!(
            "{}\n폴더에 Claude Code 로그인이 없습니다.\n\n계정을 추가할까요? 이 폴더로 Claude Code에 로그인하면 사용량이 표시됩니다.",
            picked.display()
        );
        if message(&text, MB_YESNO | MB_ICONWARNING) != IDYES {
            return;
        }
        picked
    };
    if with(|s| s.accounts.iter().any(|a| a.kind == Kind::Claude && same_dir(&a.dir, &dir))) {
        message("이미 위젯에 추가된 계정입니다.", MB_OK | MB_ICONINFORMATION);
        return;
    }
    let id = with(|s| {
        let id = s.next_id;
        s.next_id += 1;
        let index = s.accounts.iter().position(|a| a.kind != Kind::Claude).unwrap_or(s.accounts.len());
        let visible = s.accounts[0].visible; // The first account is always Claude.
        s.accounts.insert(index, Account::new(id, Kind::Claude, dir, visible));
        id
    });
    save_accounts();
    ensure_widget();
    update_tooltip();
    start_fetch(id);
}

unsafe fn remove_account(id: u32) {
    let Some(label) = with(|s| s.accounts.iter().find(|a| a.id == id && a.kind == Kind::Claude).map(|a| a.label.clone())) else { return };
    let text = format!("위젯에서 {label} 계정을 삭제할까요?\n\nClaude Code 로그인은 유지됩니다.");
    if message(&text, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    let Some(ctl) = with(|s| {
        let index = s.accounts.iter().position(|a| a.id == id && a.kind == Kind::Claude)?;
        if s.accounts.iter().filter(|a| a.kind == Kind::Claude).count() <= 1 {
            return None;
        }
        s.accounts.remove(index);
        Some(s.ctl)
    }) else { return };
    KillTimer(ctl, T_FETCH_BASE + id as usize);
    save_accounts();
    ensure_widget();
    update_tooltip();
}

fn autostart_enabled() -> bool {
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ,
            null_mut(), null_mut(), &mut size) == ERROR_SUCCESS
    }
}

/// The command line "Windows 시작 시 실행" runs, if it's on.
fn autostart_command() -> Option<String> {
    let mut size = 0u32;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ,
            null_mut(), null_mut(), &mut size) != ERROR_SUCCESS
        {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        size = (buf.len() * 2) as u32;
        if RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ,
            null_mut(), buf.as_mut_ptr() as *mut _, &mut size) != ERROR_SUCCESS
        {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

/// If "Windows 시작 시 실행" is on but points at another exe (an older copy
/// downloaded to a different name or folder), points it at this one, so a
/// reboot doesn't bring the old version back. Dev builds leave it alone so
/// testing doesn't take over the installed copy's autostart.
fn repoint_autostart() {
    if DEV {
        return;
    }
    let Some(cmd) = autostart_command() else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    let current = format!("\"{}\"", exe.display());
    if !cmd.trim().eq_ignore_ascii_case(&current) {
        set_autostart(true);
    }
}

fn set_autostart(on: bool) {
    unsafe {
        if on {
            let exe = std::env::current_exe().unwrap_or_default();
            let v = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, REG_SZ,
                v.as_ptr() as *const _, (v.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        }
    }
}

// ---------- claude-swap ----------

/// Finds claude-swap's `cswap.exe`: on PATH, or in `~\.localin`, where
/// `uv tool install` and `pipx` put it.
fn find_cswap() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Ok(home) = std::env::var("USERPROFILE") {
        dirs.push(PathBuf::from(home).join(".local").join("bin"));
    }
    dirs.into_iter().map(|d| d.join("cswap.exe")).find(|p| p.is_file())
}

/// Runs `cswap switch` (rotate to the next account) in the background, then
/// refreshes the widget. JSON mode never stops to ask a question.
fn run_cswap_switch(exe: PathBuf) {
    let ctl = with(|s| {
        if s.cswap_running {
            return None;
        }
        s.cswap_running = true;
        Some(s.ctl as isize)
    });
    let Some(ctl) = ctl else { return };
    std::thread::spawn(move || {
        let r = Box::new(cswap_switch(&exe));
        unsafe { PostMessageW(ctl as HWND, WM_APP_CSWAP, 0, Box::into_raw(r) as LPARAM) };
    });
}

fn cswap_switch(exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TIMEOUT_SECS: u64 = 60;

    let mut child = Command::new(exe)
        .args(["switch", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("cswap을 시작할 수 없습니다: {e}"))?;
    // Read the pipes on their own threads so a chatty cswap can't block on a full pipe.
    let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed().as_secs() < TIMEOUT_SECS => {
                std::thread::sleep(std::time::Duration::from_millis(200))
            }
            _ => {
                let _ = child.kill();
                return Err(format!("cswap이 {TIMEOUT_SECS}초 안에 끝나지 않았습니다."));
            }
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    let json: Option<serde_json::Value> = serde_json::from_str(stdout.trim()).ok();
    if let Some(v) = &json {
        if let Some(m) = v["error"]["message"].as_str() {
            return Err(m.to_string());
        }
        if v["switched"] == serde_json::Value::Bool(false) {
            let reason = v["reason"].as_str().unwrap_or("cswap이 계정을 전환하지 못했습니다.");
            return Err(reason.to_string());
        }
    }
    if status.success() {
        Ok(())
    } else {
        let detail = [stderr.trim(), stdout.trim()].into_iter().find(|t| !t.is_empty());
        Err(detail.unwrap_or("cswap 실행에 실패했습니다.").chars().take(500).collect())
    }
}

unsafe fn quit() {
    let (widget, ctl) = with(|s| (s.widget, s.ctl));
    if !widget.is_null() {
        DestroyWindow(widget);
    }
    DestroyWindow(ctl);
}

fn on_cswap_done(r: Result<(), String>) {
    with(|s| s.cswap_running = false);
    match r {
        // The live login changed: show the new account's numbers now.
        Ok(()) => start_fetch_all(),
        Err(e) => unsafe {
            message(&format!("Claude 계정 전환에 실패했습니다.

{e}"), MB_OK | MB_ICONWARNING);
        },
    }
}

fn open_usage_page() {
    open_url(USAGE_URL);
}

fn find_cli(names: &[&str], home_bin: Option<PathBuf>) -> Option<PathBuf> {
    let path = std::env::var_os("PATH");
    path.iter().flat_map(std::env::split_paths).chain(home_bin).filter(|dir| dir.is_absolute()).find_map(|dir| {
        names.iter().map(|name| dir.join(name))
            .find(|path| path.is_file())
    })
}

unsafe fn show_login_guide(show_id: usize, kind: Kind) {
    if LOGIN_GUIDE_OPEN.replace(true) {
        return;
    }
    if setting_checked(show_id) == Some(false) {
        apply_setting(show_id);
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let agy_path = with(|s| s.agy_path.clone());
    let (name, exe, notice, url) = match kind {
        Kind::Claude => (
            "Claude Code",
            find_cli(&["claude.exe", "claude.cmd"], home.as_ref().map(|p| p.join(r".local\bin"))),
            "새 창에서 Claude Code 로그인을 마치면 위젯이 자동으로 사용량을 읽습니다. 로그인 후 창은 닫아도 됩니다.",
            "https://code.claude.com/docs/en/setup",
        ),
        Kind::Codex => (
            "Codex",
            find_cli(&["codex.cmd", "codex.exe"], None),
            "새 창에서 Codex에 로그인한 뒤, 질문을 한 번 보내야 사용 기록이 생겨 위젯에 표시됩니다.",
            "https://github.com/openai/codex",
        ),
        Kind::Agy => (
            "agy",
            sources::find_agy(agy_path.as_deref()),
            "새 창에서 agy 로그인을 마치면 위젯이 자동으로 사용량을 읽습니다.",
            "https://antigravity.google/download",
        ),
    };
    if let Some(exe) = exe {
        message(notice, MB_OK | MB_ICONINFORMATION);
        if let Err(e) = launch_login_console(&exe, home.as_deref(), kind == Kind::Agy) {
            message(&format!("{name} 로그인 창을 열 수 없습니다. {e}"), MB_OK | MB_ICONERROR);
        }
    } else {
        let prompt = format!("{name}가 설치되어 있지 않습니다. 설치 안내 페이지를 열까요?");
        if message(&prompt, MB_YESNO | MB_ICONQUESTION) == IDYES {
            open_url(url);
        }
    }
    LOGIN_GUIDE_OPEN.set(false);
}

fn launch_login_console(exe: &Path, home: Option<&Path>, agy: bool) -> std::io::Result<()> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;

    let home = home.ok_or_else(|| std::io::Error::new(
        std::io::ErrorKind::NotFound, "USERPROFILE을 확인할 수 없습니다",
    ))?;
    let system_root = std::env::var_os("SystemRoot").ok_or_else(|| std::io::Error::new(
        std::io::ErrorKind::NotFound, "SystemRoot를 확인할 수 없습니다",
    ))?;
    // cmd needs a regular drive or UNC path. Keep the original UTF-16 spelling.
    let path: Vec<u16> = exe.as_os_str().encode_wide().collect();
    let prefix: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
    let drive_prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let path = if let Some(rest) = path.strip_prefix(prefix.as_slice()) {
        std::ffi::OsString::from_wide(&[&[92u16, 92][..], rest].concat())
    } else {
        std::ffi::OsString::from_wide(path.strip_prefix(drive_prefix.as_slice()).unwrap_or(&path))
    };
    // Expand the path once inside quotes so percent signs in the path stay literal.
    std::process::Command::new(PathBuf::from(system_root).join(r"System32\cmd.exe"))
        .current_dir(home)
        .creation_flags(CREATE_NEW_CONSOLE)
        .env("AI_USAGE_WIDGET_LOGIN_CLI", path)
        .raw_arg(if agy {
            r#"/d /v:off /s /k ""%AI_USAGE_WIDGET_LOGIN_CLI%" login""#
        } else {
            r#"/d /v:off /s /k ""%AI_USAGE_WIDGET_LOGIN_CLI%"""#
        })
        .spawn()?;
    Ok(())
}

fn open_url(url: &str) {
    unsafe {
        ShellExecuteW(null_mut(), w!("open"), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

/// A small yellow dot next to the item (a native menu can show an icon but not a coloured label).
/// Bright when the option is on, faint when off. Both bitmaps are made once.
unsafe fn set_menu_dot(menu: HMENU, id: usize, on: bool) {
    thread_local! { static DOTS: Cell<[HBITMAP; 2]> = const { Cell::new([null_mut(); 2]) }; }
    let mut dots = DOTS.with(|d| d.get());
    if dots[on as usize].is_null() {
        dots[on as usize] = make_dot(if on { 1.0 } else { 0.35 });
        DOTS.with(|d| d.set(dots));
    }
    let bmp = dots[on as usize];
    if bmp.is_null() {
        return;
    }
    let mii = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_BITMAP,
        hbmpItem: bmp,
        ..std::mem::zeroed()
    };
    SetMenuItemInfoW(menu, id as u32, 0, &mii);
}

unsafe fn make_dot(opacity: f32) -> HBITMAP {
    const N: i32 = 16;
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: N, biHeight: -N, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB,
            ..std::mem::zeroed()
        },
        ..std::mem::zeroed()
    };
    let mut bits: *mut std::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        return null_mut();
    }
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (N * N) as usize);
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 + 0.5 - N as f32 / 2.0, y as f32 + 0.5 - N as f32 / 2.0);
            let a = (N as f32 / 2.0 - 2.0 - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0) * opacity;
            // Premultiplied ARGB: yellow (255, 200, 0).
            let c = |v: f32| (v * a) as u32;
            px[(y * N + x) as usize] = (c(255.0) << 24) | (c(255.0) << 16) | (c(200.0) << 8);
        }
    }
    bmp
}

/// Menus have no tooltips of their own, so this floats one next to the hovered item.
unsafe fn show_menu_tip(menu: HMENU, text: &str) {
    let ctl = with(|s| s.ctl);
    let mut tip = with(|s| s.menu_tip);
    if tip.is_null() {
        tip = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, TOOLTIPS_CLASSW, null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
            ctl, null_mut(), GetModuleHandleW(null()), null(),
        );
        with(|s| s.menu_tip = tip);
    }
    let mut t = wide(text);
    let ti = TTTOOLINFOW {
        cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_TRACK | TTF_ABSOLUTE,
        hwnd: ctl,
        uId: 1,
        lpszText: t.as_mut_ptr(),
        ..std::mem::zeroed()
    };
    let tool = &ti as *const _ as LPARAM;
    SendMessageW(tip, TTM_DELTOOLW, 0, tool);
    SendMessageW(tip, TTM_ADDTOOLW, 0, tool);
    // Beside the item, on the side with room.
    let mut item = std::mem::zeroed::<RECT>();
    for i in 0..GetMenuItemCount(menu) {
        if GetMenuItemID(menu, i) as usize == ID_FAKE_DATA {
            GetMenuItemRect(null_mut(), menu, i as u32, &mut item);
        }
    }
    let size = SendMessageW(tip, TTM_GETBUBBLESIZE, 0, tool) as u32;
    let width = (size & 0xFFFF) as i32;
    let x = if item.right + 4 + width <= GetSystemMetrics(SM_CXSCREEN) { item.right + 4 } else { item.left - 4 - width };
    SendMessageW(tip, TTM_TRACKPOSITION, 0, ((item.top as u32 & 0xFFFF) << 16 | (x as u32 & 0xFFFF)) as LPARAM);
    SendMessageW(tip, TTM_TRACKACTIVATE, 1, tool);
}

unsafe fn hide_menu_tip() {
    let tip = with(|s| s.menu_tip);
    if !tip.is_null() {
        let ti = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            hwnd: with(|s| s.ctl),
            uId: 1,
            ..std::mem::zeroed()
        };
        SendMessageW(tip, TTM_TRACKACTIVATE, 0, &ti as *const _ as LPARAM);
    }
}

unsafe fn show_menu() {
    if LOGIN_GUIDE_OPEN.get() {
        return;
    }
    let ctl = with(|s| s.ctl);
    let menu = CreatePopupMenu();
    // Settings first, then the everyday actions next to Exit, closest to the
    // taskbar where the menu opens.
    let tick = |id: usize| if setting_checked(id) == Some(true) { MF_STRING | MF_CHECKED } else { MF_STRING };
    let sub = CreatePopupMenu();
    for (i, (_, label)) in INTERVALS.iter().enumerate() {
        AppendMenuW(sub, tick(ID_INTERVAL_BASE + i), ID_INTERVAL_BASE + i, wide(label).as_ptr());
    }
    AppendMenuW(menu, MF_POPUP, sub as usize, w!("새로고침 간격"));
    AppendMenuW(menu, tick(ID_SHOW_LEFT), ID_SHOW_LEFT, w!("남은 양으로 보기"));
    let custom = CreatePopupMenu();
    let fonts = CreatePopupMenu();
    for (i, (_, label)) in FONT_SIZES.iter().enumerate() {
        AppendMenuW(fonts, tick(ID_FONT_BASE + i), ID_FONT_BASE + i, wide(label).as_ptr());
    }
    AppendMenuW(custom, MF_POPUP, fonts as usize, w!("글자 크기"));
    let icon = CreatePopupMenu();
    let label_modes = CreatePopupMenu();
    for (i, label) in ["이름", "아이콘", "아이콘+이름"].iter().enumerate() {
        AppendMenuW(label_modes, MF_STRING, ID_LABEL_MODE_BASE + i, wide(label).as_ptr());
    }
    refresh_menu(label_modes);
    AppendMenuW(custom, MF_POPUP, label_modes as usize, w!("라벨 표시"));
    AppendMenuW(icon, tick(ID_CLAUDE_ICON), ID_CLAUDE_ICON, w!("기본 Claude 아이콘"));
    AppendMenuW(icon, tick(ID_PIXEL_ICON), ID_PIXEL_ICON, w!("픽셀 Claude 아이콘"));
    AppendMenuW(icon, MF_SEPARATOR, 0, null());
    let sizes = CreatePopupMenu();
    for (i, (_, label)) in ICON_SIZES.iter().enumerate() {
        AppendMenuW(sizes, tick(ID_ICON_SIZE_BASE + i), ID_ICON_SIZE_BASE + i, wide(label).as_ptr());
    }
    AppendMenuW(icon, MF_POPUP, sizes as usize, w!("아이콘 크기"));
    AppendMenuW(custom, MF_POPUP, icon as usize, w!("아이콘"));
    let rings = CreatePopupMenu();
    AppendMenuW(rings, tick(ID_RINGS), ID_RINGS, w!("사용량 링 표시"));
    AppendMenuW(rings, MF_SEPARATOR, 0, null());
    AppendMenuW(rings, tick(ID_RING_TEXT), ID_RING_TEXT, w!("링 안에 숫자 표시"));
    AppendMenuW(rings, tick(ID_RING_COLOR_ONLY), ID_RING_COLOR_ONLY, w!("링에만 경고 색상 표시"));
    AppendMenuW(rings, tick(ID_RING_SPACE), ID_RING_SPACE, w!("링 주위 여백 (작은 작업 표시줄)"));
    let margins = CreatePopupMenu();
    for (i, px) in RING_MARGINS.iter().enumerate() {
        let text = wide(&format!("{px}픽셀"));
        AppendMenuW(margins, tick(ID_RING_MARGIN_BASE + i), ID_RING_MARGIN_BASE + i, text.as_ptr());
    }
    AppendMenuW(rings, MF_POPUP, margins as usize, w!("숫자 여백"));
    AppendMenuW(custom, MF_POPUP, rings as usize, w!("사용량 링"));
    AppendMenuW(custom, tick(ID_ROLL), ID_ROLL, w!("숫자 변경 시 굴림 효과"));
    AppendMenuW(custom, tick(ID_HIDE_LABELS), ID_HIDE_LABELS, w!("한도 이름 숨기기"));
    AppendMenuW(custom, tick(ID_HIDE_PERCENT), ID_HIDE_PERCENT, w!("% 기호 숨기기"));
    let limits = CreatePopupMenu();
    AppendMenuW(limits, tick(ID_HIDE_FIVE), ID_HIDE_FIVE, w!("5시간"));
    AppendMenuW(limits, tick(ID_HIDE_WEEK), ID_HIDE_WEEK, w!("주간"));
    AppendMenuW(limits, tick(ID_HIDE_FABLE), ID_HIDE_FABLE, w!("Fable(주간)"));
    AppendMenuW(custom, MF_POPUP, limits as usize, w!("표시할 한도"));
    // On a vertical taskbar the same setting moves the widget to the top.
    let vertical = with(|s| s.rendered.as_ref().is_some_and(|k| k.vertical));
    let side = if vertical { w!("위쪽에 표시") } else { w!("왼쪽에 표시") };
    AppendMenuW(custom, tick(ID_ON_LEFT), ID_ON_LEFT, side);
    // Only matters with more than one account.
    let n_accounts = with(|s| s.accounts.iter().filter(|a| a.visible).count());
    let per = CreatePopupMenu();
    for n in 1..=render::MAX_ROWS_PER_COLUMN {
        let text = wide(&n.to_string());
        AppendMenuW(per, tick(ID_PER_COL_BASE + n), ID_PER_COL_BASE + n, text.as_ptr());
    }
    let per_flags = if n_accounts > 1 { MF_POPUP } else { MF_POPUP | MF_GRAYED };
    AppendMenuW(custom, per_flags, per as usize, w!("열당 줄 수"));
    AppendMenuW(menu, MF_POPUP, custom as usize, w!("모양"));
    let accounts = CreatePopupMenu();
    AppendMenuW(accounts, MF_STRING, ID_ADD_ACCOUNT, w!("계정 추가…"));
    let labels = with(|s| s.accounts.iter().filter(|a| a.kind == Kind::Claude).map(|a| (a.id, a.label.clone())).collect::<Vec<_>>());
    if !labels.is_empty() {
        AppendMenuW(accounts, MF_SEPARATOR, 0, null());
    }
    // Keep at least one account.
    let removable = if labels.len() > 1 { MF_STRING } else { MF_STRING | MF_GRAYED };
    for (i, (_, label)) in labels.iter().enumerate() {
        let text = wide(&format!("{} 삭제", label.replace('&', "&&")));
        AppendMenuW(accounts, removable, ID_REMOVE_BASE + i, text.as_ptr());
    }
    AppendMenuW(menu, MF_POPUP, accounts as usize, w!("Claude 계정"));
    AppendMenuW(menu, tick(ID_SHOW_CLAUDE), ID_SHOW_CLAUDE, w!("Claude 표시"));
    AppendMenuW(menu, tick(ID_SHOW_CODEX), ID_SHOW_CODEX, w!("Codex 표시"));
    AppendMenuW(menu, tick(ID_SHOW_AGY), ID_SHOW_AGY, w!("agy 표시"));
    let (groups, selected) = with(|s| {
        let selected = s.accounts.iter().find(|a| a.kind == Kind::Agy).and_then(|a| a.group.clone());
        (s.agy_groups.clone(), selected)
    });
    let group_menu = CreatePopupMenu();
    for (i, group) in groups.iter().enumerate() {
        let label = match group.as_str() {
            "Gemini Models" => "Gemini 모델",
            "Claude and GPT models" => "Claude 및 GPT 모델",
            _ => group,
        };
        let text = wide(&label.replace('&', "&&"));
        AppendMenuW(group_menu, MF_STRING, ID_AGY_GROUP_BASE + i, text.as_ptr());
    }
    if let Some(i) = groups.iter().position(|g| Some(g) == selected.as_ref()) {
        CheckMenuRadioItem(group_menu, 0, groups.len() as u32 - 1, i as u32, MF_BYPOSITION);
    }
    let group_flags = if groups.is_empty() { MF_POPUP | MF_GRAYED } else { MF_POPUP };
    AppendMenuW(menu, group_flags, group_menu as usize, w!("agy 그룹"));
    let login_menu = CreatePopupMenu();
    AppendMenuW(login_menu, MF_STRING, ID_LOGIN_CLAUDE, w!("Claude Code 로그인"));
    AppendMenuW(login_menu, MF_STRING, ID_LOGIN_CODEX, w!("Codex 로그인"));
    AppendMenuW(login_menu, MF_STRING, ID_LOGIN_AGY, w!("agy 로그인"));
    AppendMenuW(menu, MF_POPUP, login_menu as usize, w!("로그인·설치 안내"));
    AppendMenuW(menu, tick(ID_AUTOSTART), ID_AUTOSTART, w!("Windows 시작 시 실행"));
    if DEV {
        AppendMenuW(menu, tick(ID_FAKE_DATA), ID_FAKE_DATA, w!("가상 데이터 사용 (개발용)"));
        set_menu_dot(menu, ID_FAKE_DATA, setting_checked(ID_FAKE_DATA) == Some(true));
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, ID_REFRESH, w!("지금 새로고침"));
    let pages = CreatePopupMenu();
    AppendMenuW(pages, MF_STRING, ID_OPEN, w!("Claude"));
    AppendMenuW(pages, MF_STRING, ID_OPEN_CODEX, w!("Codex"));
    AppendMenuW(menu, MF_POPUP, pages as usize, w!("사용량 페이지 열기"));
    // Only when claude-swap was installed at launch.
    let (cswap, running) = with(|s| (s.cswap.clone(), s.cswap_running));
    if cswap.is_some() {
        let (flags, text) = if running {
            (MF_STRING | MF_GRAYED, w!("계정 전환 중…"))
        } else {
            (MF_STRING, w!("다음 Claude 계정으로 전환"))
        };
        AppendMenuW(menu, flags, ID_CSWAP, text);
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, ID_EXIT, w!("끝내기"));
    refresh_menu(menu);
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(ctl);
    // Settings apply in place and leave the menu open; see `menu_filter`.
    MENU.set(menu);
    let hook = SetWindowsHookExW(WH_MSGFILTER, Some(menu_filter), null_mut(), GetCurrentThreadId());
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        pt.x, pt.y, 0, ctl, null());
    UnhookWindowsHookEx(hook);
    MENU.set(null_mut());
    PostMessageW(ctl, WM_NULL, 0, 0);
    DestroyMenu(menu);
    // Enter on a setting still closes the menu and lands here.
    if apply_setting(cmd as usize) {
        return;
    }
    match cmd as usize {
        ID_REFRESH => {
            with(|s| {
                if let Some(a) = s.accounts.iter_mut().find(|a| a.kind == Kind::Agy && a.visible) {
                    a.last_started = None;
                    a.refetch |= a.fetching;
                }
            });
            start_fetch_all();
        }
        ID_ADD_ACCOUNT => add_account(),
        ID_LOGIN_CLAUDE => show_login_guide(ID_SHOW_CLAUDE, Kind::Claude),
        ID_LOGIN_CODEX => show_login_guide(ID_SHOW_CODEX, Kind::Codex),
        ID_LOGIN_AGY => show_login_guide(ID_SHOW_AGY, Kind::Agy),
        id if (ID_REMOVE_BASE..ID_REMOVE_BASE + labels.len()).contains(&id) => {
            remove_account(labels[id - ID_REMOVE_BASE].0);
        }
        ID_OPEN => open_usage_page(),
        ID_OPEN_CODEX => open_url("https://chatgpt.com/codex/settings/usage"),
        id if (ID_AGY_GROUP_BASE..ID_AGY_GROUP_BASE + groups.len()).contains(&id) => {
            let group = groups[id - ID_AGY_GROUP_BASE].clone();
            write_string_setting("AgyGroup", &group);
            with(|s| s.agy_group = Some(group));
            refetch_source(Kind::Agy);
        }
        ID_CSWAP => {
            if let Some(exe) = cswap {
                run_cswap_switch(exe);
            }
        }
        ID_EXIT => quit(),
        _ => {}
    }
}

thread_local! {
    /// The context menu while it is open.
    static MENU: Cell<HMENU> = const { Cell::new(null_mut()) };
    static LOGIN_GUIDE_OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Whether a setting's menu item is ticked, or None for items that are not settings.
fn source_kind(id: usize) -> Option<Kind> {
    match id {
        ID_SHOW_CLAUDE => Some(Kind::Claude),
        ID_SHOW_CODEX => Some(Kind::Codex),
        ID_SHOW_AGY => Some(Kind::Agy),
        _ => None,
    }
}

fn refetch_source(kind: Kind) {
    let ids = with(|s| {
        s.accounts.iter_mut().filter(|a| a.kind == kind && a.visible).map(|a| {
            // Enabling a source or selecting an agy group requests an immediate read.
            a.last_started = None;
            a.refetch = a.fetching;
            a.id
        }).collect::<Vec<_>>()
    });
    for id in ids {
        start_fetch(id);
    }
}

fn setting_checked(id: usize) -> Option<bool> {
    if let Some(kind) = source_kind(id) {
        return with(|s| s.accounts.iter().find(|a| a.kind == kind).map(|a| a.visible));
    }
    if id == ID_AUTOSTART {
        return Some(autostart_enabled());
    }
    with(|s| {
        Some(match id {
            ID_SHOW_LEFT => s.show_left,
            ID_RINGS => s.rings,
            ID_RING_TEXT => s.ring_text,
            ID_RING_COLOR_ONLY => s.ring_color_only,
            ID_RING_SPACE => s.ring_space,
            ID_ROLL => s.roll,
            ID_HIDE_LABELS => s.hide_labels,
            ID_HIDE_PERCENT => s.hide_percent,
            ID_FAKE_DATA => s.fake_data,
            ID_ON_LEFT => s.on_left,
            // Ticked limits are shown.
            ID_HIDE_FIVE => !s.hide_five,
            ID_HIDE_WEEK => !s.hide_week,
            ID_HIDE_FABLE => !s.hide_fable,
            ID_CLAUDE_ICON => !s.pixel_icon,
            ID_PIXEL_ICON => s.pixel_icon,
            id if (ID_LABEL_MODE_BASE..ID_LABEL_MODE_BASE + 3).contains(&id) => {
                s.label_mode as usize == id - ID_LABEL_MODE_BASE
            }
            id if (ID_PER_COL_BASE + 1..=ID_PER_COL_BASE + render::MAX_ROWS_PER_COLUMN).contains(&id) => {
                s.rows_per_col as usize == id - ID_PER_COL_BASE
            }
            id if (ID_RING_MARGIN_BASE..ID_RING_MARGIN_BASE + RING_MARGINS.len()).contains(&id) => {
                s.ring_margin == RING_MARGINS[id - ID_RING_MARGIN_BASE]
            }
            id if (ID_FONT_BASE..ID_FONT_BASE + FONT_SIZES.len()).contains(&id) => {
                s.font_size == FONT_SIZES[id - ID_FONT_BASE].0
            }
            id if (ID_ICON_SIZE_BASE..ID_ICON_SIZE_BASE + ICON_SIZES.len()).contains(&id) => {
                s.icon_size == ICON_SIZES[id - ID_ICON_SIZE_BASE].0
            }
            id if (ID_INTERVAL_BASE..ID_INTERVAL_BASE + INTERVALS.len()).contains(&id) => {
                s.interval == INTERVALS[id - ID_INTERVAL_BASE].0
            }
            _ => return None,
        })
    })
}

/// Applies a setting picked in the menu. Returns false for other items.
fn apply_setting(id: usize) -> bool {
    if let Some(kind) = source_kind(id) {
        let visible = !setting_checked(id).unwrap_or(false);
        with(|s| {
            for a in s.accounts.iter_mut().filter(|a| a.kind == kind) {
                a.visible = visible;
                if !visible {
                    unsafe { KillTimer(s.ctl, T_FETCH_BASE + a.id as usize) };
                }
            }
        });
        write_setting(kind.show_setting(), visible as u32);
        if visible {
            refetch_source(kind);
        }
        ensure_widget();
        update_tooltip();
        return true;
    }
    match id {
        ID_AUTOSTART => set_autostart(!autostart_enabled()),
        ID_SHOW_LEFT => {
            let on = with(|s| {
                s.show_left = !s.show_left;
                s.show_left
            });
            write_setting("ShowRemaining", on as u32);
            ensure_widget();
        }
        ID_RINGS => {
            let on = with(|s| {
                s.rings = !s.rings;
                s.rings
            });
            write_setting("Rings", on as u32);
            ensure_widget();
        }
        ID_RING_SPACE => {
            let on = with(|s| {
                s.ring_space = !s.ring_space;
                s.ring_space
            });
            write_setting("RingSpace", on as u32);
            ensure_widget();
        }
        ID_RING_COLOR_ONLY => {
            let on = with(|s| {
                s.ring_color_only = !s.ring_color_only;
                s.ring_color_only
            });
            write_setting("RingColorOnly", on as u32);
            ensure_widget();
        }
        ID_RING_TEXT => {
            let on = with(|s| {
                s.ring_text = !s.ring_text;
                s.ring_text
            });
            write_setting("RingText", on as u32);
            ensure_widget();
        }
        ID_ROLL => {
            let on = with(|s| {
                s.roll = !s.roll;
                s.roll
            });
            write_setting("RollNumbers", on as u32);
        }
        ID_HIDE_FIVE => {
            let on = with(|s| {
                s.hide_five = !s.hide_five;
                s.hide_five
            });
            write_setting("HideFiveHour", on as u32);
            ensure_widget();
        }
        ID_HIDE_WEEK => {
            let on = with(|s| {
                s.hide_week = !s.hide_week;
                s.hide_week
            });
            write_setting("HideWeekly", on as u32);
            ensure_widget();
        }
        ID_HIDE_FABLE => {
            let on = with(|s| {
                s.hide_fable = !s.hide_fable;
                s.hide_fable
            });
            write_setting("HideFable", on as u32);
            ensure_widget();
        }
        ID_ON_LEFT => {
            let on = with(|s| {
                s.on_left = !s.on_left;
                s.on_left
            });
            write_setting("OnLeft", on as u32);
            ensure_widget();
        }
        ID_HIDE_LABELS => {
            let on = with(|s| {
                s.hide_labels = !s.hide_labels;
                s.hide_labels
            });
            write_setting("HideLabels", on as u32);
            ensure_widget();
        }
        ID_FAKE_DATA if DEV => {
            let on = with(|s| {
                s.fake_data = !s.fake_data;
                s.fake_data
            });
            write_setting("FakeData", on as u32);
            // Switch sources right away instead of at the next timer.
            start_fetch_all();
        }
        ID_HIDE_PERCENT => {
            let on = with(|s| {
                s.hide_percent = !s.hide_percent;
                s.hide_percent
            });
            write_setting("HidePercent", on as u32);
            ensure_widget();
        }
        id if (ID_LABEL_MODE_BASE..ID_LABEL_MODE_BASE + 3).contains(&id) => {
            let mode = (id - ID_LABEL_MODE_BASE) as u32;
            with(|s| s.label_mode = mode);
            write_setting("LabelMode", mode);
            ensure_widget();
        }
        ID_CLAUDE_ICON | ID_PIXEL_ICON => {
            let pixel = id == ID_PIXEL_ICON;
            with(|s| s.pixel_icon = pixel);
            write_setting("PixelIcon", pixel as u32);
            ensure_widget();
        }
        id if (ID_PER_COL_BASE + 1..=ID_PER_COL_BASE + render::MAX_ROWS_PER_COLUMN).contains(&id) => {
            let n = (id - ID_PER_COL_BASE) as u32;
            with(|s| s.rows_per_col = n);
            write_setting("AccountsPerColumn", n);
            ensure_widget();
            update_tooltip();
        }
        id if (ID_RING_MARGIN_BASE..ID_RING_MARGIN_BASE + RING_MARGINS.len()).contains(&id) => {
            let px = RING_MARGINS[id - ID_RING_MARGIN_BASE];
            with(|s| s.ring_margin = px);
            write_setting("RingMargin", px);
            ensure_widget();
        }
        id if (ID_ICON_SIZE_BASE..ID_ICON_SIZE_BASE + ICON_SIZES.len()).contains(&id) => {
            let px = ICON_SIZES[id - ID_ICON_SIZE_BASE].0;
            with(|s| s.icon_size = px);
            write_setting("IconSize", px);
            ensure_widget();
        }
        id if (ID_FONT_BASE..ID_FONT_BASE + FONT_SIZES.len()).contains(&id) => {
            let px = FONT_SIZES[id - ID_FONT_BASE].0;
            with(|s| s.font_size = px);
            write_setting("FontSize", px);
            ensure_widget();
        }
        id if (ID_INTERVAL_BASE..ID_INTERVAL_BASE + INTERVALS.len()).contains(&id) => {
            set_interval(INTERVALS[id - ID_INTERVAL_BASE].0);
        }
        _ => return false,
    }
    true
}

/// Brings the ticks up to date, and greys out the ring options without rings.
unsafe fn refresh_menu(menu: HMENU) {
    for i in 0..GetMenuItemCount(menu) {
        let sub = GetSubMenu(menu, i);
        if !sub.is_null() {
            refresh_menu(sub);
            continue;
        }
        let id = GetMenuItemID(menu, i) as usize;
        if (ID_LABEL_MODE_BASE..ID_LABEL_MODE_BASE + 3).contains(&id) {
            let selected = ID_LABEL_MODE_BASE as u32 + with(|s| s.label_mode);
            CheckMenuRadioItem(menu, ID_LABEL_MODE_BASE as u32, ID_LABEL_MODE_BASE as u32 + 2, selected, MF_BYCOMMAND);
            continue;
        }
        if let Some(on) = setting_checked(id) {
            CheckMenuItem(menu, i as u32, MF_BYPOSITION | if on { MF_CHECKED } else { MF_UNCHECKED });
            if id == ID_FAKE_DATA {
                set_menu_dot(menu, id, on);
            }
        }
        if (ID_RING_MARGIN_BASE..ID_RING_MARGIN_BASE + RING_MARGINS.len()).contains(&id) {
            let on = with(|s| s.rings && s.ring_text);
            EnableMenuItem(menu, i as u32, MF_BYPOSITION | if on { MF_ENABLED } else { MF_GRAYED });
        }
        if id == ID_RING_TEXT || id == ID_RING_COLOR_ONLY || id == ID_RING_SPACE {
            // Space around the rings only applies with the numbers inside them.
            let on = with(|s| s.rings && (id != ID_RING_SPACE || s.ring_text));
            EnableMenuItem(menu, i as u32, MF_BYPOSITION | if on { MF_ENABLED } else { MF_GRAYED });
        }
    }
}

/// Runs inside the menu's loop. A click on a setting applies it and updates
/// the open menu instead of closing it; any other click goes on as usual.
unsafe extern "system" fn menu_filter(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let m = &*(lp as *const MSG);
    let up = matches!(m.message, WM_LBUTTONUP | WM_RBUTTONUP);
    let dbl = matches!(m.message, WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK);
    if code == MSGF_MENU as i32 && (up || dbl) {
        let hwnd = WindowFromPoint(m.pt);
        let mut class = [0u16; 8];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        // Open menus are windows of class "#32768".
        if String::from_utf16_lossy(&class[..n]) == "#32768" {
            let menu = SendMessageW(hwnd, MN_GETHMENU, 0, 0) as HMENU;
            let i = MenuItemFromPoint(null_mut(), menu, m.pt);
            let usable = i >= 0 && GetMenuState(menu, i as u32, MF_BYPOSITION) & (MF_GRAYED | MF_DISABLED) == 0;
            let id = if usable { GetMenuItemID(menu, i) as usize } else { 0 };
            if dbl && setting_checked(id).is_some() {
                // A quick second click arrives as a double-click, which the menu
                // takes as a choice and closes; its button-up toggles again.
                return 1;
            }
            if up && apply_setting(id) {
                refresh_menu(MENU.get());
                EnumThreadWindows(GetCurrentThreadId(), Some(repaint_menu), 0);
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

unsafe extern "system" fn repaint_menu(hwnd: HWND, _: LPARAM) -> BOOL {
    InvalidateRect(hwnd, null(), 1);
    1
}

// ---------- window procs ----------

unsafe extern "system" fn ctl_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tb_msg = with(|s| s.taskbar_created_msg);
    match msg {
        WM_TIMER => {
            match wp {
                T_LAYOUT => ensure_widget(),
                T_ROLL => {
                    let rolling = with(|s| {
                        for a in &mut s.accounts {
                            a.prev = a.prev.filter(|(_, at)| at.elapsed().as_secs_f32() < ROLL_SECS);
                        }
                        s.accounts.iter().any(|a| a.prev.is_some())
                    });
                    if !rolling {
                        KillTimer(hwnd, T_ROLL);
                    }
                    ensure_widget(); // the next frame, or the settled numbers
                }
                T_TICK => {
                    update_tooltip();
                    // A window just reset: fetch now instead of waiting.
                    // Not while the last fetch failed: that would retry every
                    // 30 seconds and skip the backoff set in on_result.
                    let reset_passed: Vec<u32> = with(|s| {
                        s.accounts
                            .iter()
                            .filter(|a| {
                                if !a.visible || a.error.is_some() || a.kind == Kind::Codex
                                    || (a.kind == Kind::Agy && a.last_started.is_some_and(|at| at.elapsed().as_secs() < u64::from(AGY_MIN_SECS)))
                                {
                                    return false;
                                }
                                let u = a.usage.unwrap_or_default();
                                [u.five_hour, u.weekly, u.fable].iter().flatten().any(|l| {
                                    l.resets_at
                                        .is_some_and(|t| t < now() && a.last_ok.is_some_and(|ok| ok < t))
                                })
                            })
                            .map(|a| a.id)
                            .collect()
                    });
                    for id in reset_passed {
                        start_fetch(id);
                    }
                }
                id if id >= T_FETCH_BASE => start_fetch((id - T_FETCH_BASE) as u32),
                _ => {}
            }
            0
        }
        WM_MENUSELECT if DEV => {
            let id = (wp & 0xFFFF) as usize;
            let flags = ((wp >> 16) & 0xFFFF) as u32;
            if id == ID_FAKE_DATA && flags & MF_POPUP == 0 && flags != 0xFFFF {
                show_menu_tip(lp as HMENU, "개발 중 요청 한도 초과를 방지합니다");
            } else {
                hide_menu_tip();
            }
            0
        }
        WM_APP_SETUP_NOTICE => {
            message(
                "Claude Code, Codex, agy 중 로그인한 도구를 찾지 못했습니다.\n\n이 위젯은 각 도구의 로그인 정보와 사용 기록을 읽어 사용량을 보여 줍니다. 사용할 도구에 먼저 로그인해 주세요.\n\n안 쓰는 줄은 우클릭 메뉴에서 끌 수 있습니다.",
                MB_OK | MB_ICONINFORMATION,
            );
            0
        }
        WM_APP_CSWAP => {
            let r = Box::from_raw(lp as *mut Result<(), String>);
            on_cswap_done(*r);
            0
        }
        WM_APP_RESULT => {
            let r = Box::from_raw(lp as *mut FetchResult);
            on_result(*r);
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            with(|s| s.dark = system_dark());
            ensure_widget();
            0
        }
        WM_POWERBROADCAST => {
            if wp as u32 == PBT_APMRESUMEAUTOMATIC {
                for id in with(|s| s.accounts.iter().filter(|a| a.visible).map(|a| a.id).collect::<Vec<_>>()) {
                    SetTimer(hwnd, T_FETCH_BASE + id as usize, 5000, None);
                }
            }
            1
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ if msg == tb_msg && msg != 0 => {
            // Explorer restarted: our old widget died with the old taskbar.
            with(|s| s.widget = null_mut());
            ensure_widget();
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn widget_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            if !with(|s| std::mem::replace(&mut s.hover, true)) {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                ensure_widget();
            }
            0
        }
        WM_MOUSELEAVE => {
            with(|s| s.hover = false);
            ensure_widget();
            0
        }
        WM_LBUTTONUP => {
            open_usage_page();
            0
        }
        WM_RBUTTONUP => {
            show_menu();
            0
        }
        WM_DESTROY => {
            with(|s| {
                if s.widget == hwnd {
                    s.widget = null_mut();
                    s.tip = null_mut();
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
