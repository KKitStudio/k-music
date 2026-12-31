// SPDX-License-Identifier: GPL-3.0
//! 空谷 · Kmusic GUI（Tauri 壳）。
//! 启动流程：加载配置 → 打开 SQLite → 启动 Rust localhost HTTP 服务（REST + 前端 + Range 音频流）
//! → 接收服务实际端口 → 打开 WebView 窗口加载该地址（同源，前端用相对路径调用 /api）。
//! 网易云服务端登录/下载已于 2026-10-29 移除；本地导入源仅「从本地网易云音乐曲库更新」按钮。
use mt_core::{config, db, log, serve};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, PhysicalPosition, PhysicalSize, Position, Size};

mod single_instance;
mod window_state;

/// #32：无边框窗口的自绘控制条。前端 POST /api/window/control，本回调通过
/// Tauri 窗口 API 执行动作；start_dragging() 内部把请求投递到 UI 线程，
/// 因此无需手写 Win32、也不依赖 WebView 的 IPC 权限（CLI serve 模式未注册则空转）。
static APP_HANDLE: OnceLock<tauri::AppHandle> = OnceLock::new();

/// v1.1.6 A 路：退出边界从 WebView 取当前播放态并同步落盘，**不阻塞事件循环**。
/// v1.1.5 用 recv_timeout 等回调，反而堵死派发回调的主线程，真机等于没写；改为回调里
/// 完成落盘后再执行 on_done（destroy / exit）。500ms 超时兜底，避免回调丢失导致关不掉窗。
pub(crate) fn flush_playstate_from_webview_then(on_done: impl FnOnce() + Send + 'static) {
    let Some(app) = APP_HANDLE.get() else { on_done(); return; };
    let Some(win) = app.get_webview_window("main") else { on_done(); return; };
    let fired = Arc::new(AtomicBool::new(false));
    let done: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>> =
        Arc::new(Mutex::new(Some(Box::new(on_done))));

    let fired_timeout = fired.clone();
    let done_timeout = done.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        if !fired_timeout.swap(true, Ordering::AcqRel) {
            // 回调丢失兜底：至少把内存里上报的位置落盘，避免关窗到托盘后位置全丢。
            serve::save_position_snapshot();
            if let Some(f) = done_timeout.lock().unwrap_or_else(|e| e.into_inner()).take() { f(); }
        }
    });

    let script = "window.__getPlaystatePayload ? window.__getPlaystatePayload() : null";
    let fired_cb = fired.clone();
    let done_cb = done.clone();
    if win.eval_with_callback(script, move |text| {
        if fired_cb.swap(true, Ordering::AcqRel) { return; }
        // v1.8.17：缓存成功但落盘失败（返回 false）同样回落到位置快照，不再静默丢位置。
        let saved = serve::cache_playstate_snapshot_json(&text)
            && serve::save_cached_playstate_snapshot();
        if !saved {
            // B 路兜底：WebView 取不到 / 落盘失败时用播放期内存上报的位置补写已落盘的 playstate。
            serve::save_position_snapshot();
        }
        if let Some(f) = done_cb.lock().unwrap_or_else(|e| e.into_inner()).take() { f(); }
    }).is_err() {
        // 由上面的超时线程兜底执行 on_done。
    }
}

/// 托盘是否成功创建（创建失败则两开关强制按 false 生效，R1 降级）。
static TRAY_AVAILABLE: OnceLock<Arc<AtomicBool>> = OnceLock::new();
/// 应用配置路径（供关闭 / 最小化时实时读取托盘开关，避免过期内存副本）。
static APP_CFG_PATH: OnceLock<std::path::PathBuf> = OnceLock::new();
/// v0.20.5：启动埋点日志路径（setup 存入，show 回调写延迟 show 触发点）。
static BOOT_LOG_PATH: OnceLock<std::path::PathBuf> = OnceLock::new();

fn window_control(action: &'static str) {
    let Some(app) = APP_HANDLE.get() else { return };
    let Some(win) = app.get_webview_window("main") else { return };
    let tray_ok = TRAY_AVAILABLE.get().map(|a| a.load(Ordering::Relaxed)).unwrap_or(false);
    let (close_to_tray, minimize_to_tray) = match APP_CFG_PATH.get() {
        Some(p) => config::read_ui_tray_flags(p),
        None => (false, false),
    };
    match action {
        "minimize" => {
            if tray_ok && minimize_to_tray { let _ = win.hide(); }
            else { let _ = win.minimize(); }
        }
        "toggle-maximize" => {
            let _ = if win.is_maximized().unwrap_or(false) {
                win.unmaximize()
            } else {
                win.maximize()
            };
        }
        "close" => {
            if tray_ok && close_to_tray { let _ = win.hide(); }
            else { let _ = win.close(); }
        }
        "drag" => { let _ = win.start_dragging(); }
        // v1.2.0：精简界面（迷你播放器）。详细几何只在会话内由 window_state 持有；
        // 迷你尺寸低于有效下限，必须先下调 set_min_size 才能 set_size 成功。
        // v1.4.6：下限与迷你尺寸统一走物理口径，与 window_state 全模块一致。
        "mini-enter" => {
            // v1.8.4：重复 enter 直接忽略，避免二次压缩把迷你几何写进详细快照。
            if window_state::mini_active() {
                return;
            }
            window_state::set_mini_active(true);
            let rects = window_state::work_rects(&win);
            let primary = rects.first().copied().unwrap_or((0, 0, i64::from(u32::MAX), i64::from(u32::MAX)));
            let scale = win.scale_factor().unwrap_or(1.0);
            let snap = window_state::current_geometry(&win);
            // v1.4.8：按当前所在屏算下限，副屏异 DPI 不误用主屏矩形。
            let snap_rect = window_state::work_rect_for_geometry(&snap, &rects).unwrap_or(primary);
            let floor = window_state::effective_floor_physical(snap_rect, scale);
            if snap.maximized {
                // 最大化时 inner_size 是全屏矩形，不能当详细尺寸：沿用记下的正常几何，只保留最大化态。
                let mut normal = window_state::take_detailed();
                normal.maximized = true;
                window_state::remember_detailed(normal);
                let _ = win.unmaximize();
            } else if snap.w >= floor.0 && snap.h >= floor.1 {
                // 快照存物理像素，与 kqk-window.state / restore() 同口径。
                window_state::remember_detailed(snap);
            }
            let detailed = window_state::take_detailed();
            let mut m = window_state::mini_geometry_from(detailed, scale);
            // v1.2.4：迷你窗「找不到」保护——派生坐标（详细窗右下角）若落在屏外，
            // clamp 到详细窗所在显示器（找不到则主屏）工作区内，留边距。
            if !window_state::mini_visible_on_any(&m, &rects) {
                let center = (detailed.x as i64 + detailed.w as i64 / 2,
                              detailed.y as i64 + detailed.h as i64 / 2);
                let fallback = window_state::rect_containing_point(center, &rects)
                    .or_else(|| rects.first().copied());
                if let Some(rect) = fallback {
                    m = window_state::clamp_mini_to_rect(m, rect);
                }
            }
            let mini = Size::Physical(PhysicalSize::new(m.w, m.h));
            let _ = win.set_min_size(Some(mini));
            let _ = win.set_size(mini);
            // v1.2.3：迷你窗右下角贴合缩小前详细窗右下角（屏外时已被 clamp）。
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(m.x, m.y)));
        }
        "mini-exit" => {
            if !window_state::mini_active() {
                return;
            }
            let rects = window_state::work_rects(&win);
            let primary = rects.first().copied().unwrap_or((0, 0, i64::from(u32::MAX), i64::from(u32::MAX)));
            let raw = window_state::take_detailed();
            let restore_rect = window_state::work_rect_for_geometry(&raw, &rects).unwrap_or(primary);
            // v1.8.4：下限按详细窗将要回去的目标屏 DPI 计算，不能误用迷你窗当前所在屏；
            // 迷你窗拖到不同 DPI 显示器后再还原也不会被错误放大/缩小。
            let floor = window_state::effective_floor_physical(
                restore_rect,
                window_state::scale_for_geometry(&win, &raw),
            );
            // 迷你期间工作区 / DPI 可能变化：还原快照先 clamp 进所在屏工作区，再按有效下限恢复。
            let g = window_state::clamp_geometry_to_rect(raw, restore_rect, floor);
            let _ = win.set_min_size(Some(Size::Physical(PhysicalSize::new(floor.0, floor.1))));
            let _ = win.set_size(Size::Physical(PhysicalSize::new(g.w, g.h)));
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(g.x, g.y)));
            if g.maximized {
                let _ = win.maximize();
            }
            window_state::remember_detailed(window_state::Geometry { maximized: false, ..g });
            window_state::set_mini_active(false);
        }
        // v0.20.15：首帧就绪后显示主窗口并把冷启动实例置前（用户刚点开应用，
        // 预期窗口到前台；不置前时只在任务栏闪一下，容易被当成「没点中」）。
        // 不 unminimize（新窗口非最小化态）；隐藏态二次启动仍走 focus_main_window。
        "show" => {
            let _ = win.show();
            let _ = win.set_focus();
            if let Some(p) = BOOT_LOG_PATH.get() {
                mt_core::log::write_to(p, "gui-boot", "window shown (deferred show)");
            }
        }
        // v1.7.2：语言切换后即时同步原生窗口标题（白名单两档，与启动 title_for 同源）。
        "locale-zh-CN" => {
            let _ = win.set_title(&mt_core::app::title_for("zh-CN"));
        }
        "locale-en" => {
            let _ = win.set_title(&mt_core::app::title_for("en"));
        }
        _ => {}
    }
}

/// Windows 原生标题栏着色。
///
/// WebView 里的 `.topbar` 由 CSS `--primary` 渐变着色，窗口标题栏却由 DWM 按系统主题绘制，
/// 二者默认不一致。通过 `DwmSetWindowAttribute` 把标题栏背景/文字设为应用当前强调色，
/// 即可与顶栏统一；前端 `/api/appearance/titlebar` 负责在每次外观变化时上报颜色。
/// - Win11 21H2+：`DWMWA_CAPTION_COLOR` / `DWMWA_TEXT_COLOR` 支持任意颜色。
/// - Win10：上述两个属性不被支持（调用静默失败），退化为 `DWMWA_USE_IMMERSIVE_DARK_MODE`
///   跟随明暗，至少不与系统主题割裂。
#[cfg(windows)]
mod native_titlebar {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

    /// 主窗口 HWND 原始值；0 表示窗口尚未创建。
    static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
    /// 最近一次上报的 COLORREF，用于窗口创建前已收到上报时补刷。
    static LAST_COLOR: AtomicU32 = AtomicU32::new(0);
    static LAST_DARK: AtomicBool = AtomicBool::new(false);

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: usize,
            attr: u32,
            value: *const c_void,
            len: u32,
        ) -> i32;
    }

    // 恢复焦点用：原生对话框（rfd）关闭后把主窗口带回前台并夺回键盘焦点。
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetForegroundWindow(hwnd: usize) -> i32;
        fn SetFocus(hwnd: usize) -> usize;
    }

    unsafe fn set_attr(hwnd: usize, attr: u32, value: *const c_void, len: u32) {
        let _ = DwmSetWindowAttribute(hwnd, attr, value, len);
    }

    /// 原生文件夹/文件对话框（rfd）在 Windows 上关闭后，WebView 常未自动重获焦点，
    /// 主窗口表现为「无响应 / 点击不生效」。此函数把主窗口带回前台并把键盘焦点设回它，
    /// 解决导入云音乐曲库等场景后主界面交互紊乱的问题。
    pub fn refocus() {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        unsafe {
            // 先带回前台（突破前台锁，用户刚在同源对话框交互过，本进程持有前台权限）；
            // 再把键盘焦点设回主窗口，使 WebView 重新可交互。
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }

    /// 由 axum 端点回调（可在任意线程）。
    pub fn apply(color: u32, dark: bool) {
        LAST_COLOR.store(color, Ordering::Relaxed);
        LAST_DARK.store(dark, Ordering::Relaxed);
        paint(color, dark);
    }

    /// 窗口创建完成后调用：登记 HWND 并补刷挂起的颜色。
    pub fn bind(hwnd: usize) {
        MAIN_HWND.store(hwnd, Ordering::Relaxed);
        let color = LAST_COLOR.load(Ordering::Relaxed);
        if color != 0 {
            paint(color, LAST_DARK.load(Ordering::Relaxed));
        }
    }

    fn paint(color: u32, dark: bool) {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        unsafe {
            let mode: u32 = if dark { 1 } else { 0 };
            set_attr(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &mode as *const u32 as *const c_void,
                4,
            );
            set_attr(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &color as *const u32 as *const c_void,
                4,
            );
            let white: u32 = 0x00FF_FFFF; // COLORREF 白色（0x00BBGGRR）
            set_attr(
                hwnd,
                DWMWA_TEXT_COLOR,
                &white as *const u32 as *const c_void,
                4,
            );
        }
    }
}

/// 隐藏态二次启动（单实例 /api/focus）必须先把窗口显示出来再置前，否则 SetForegroundWindow 对隐藏窗口无效。
fn focus_main_window() {
    let Some(app) = APP_HANDLE.get() else { return };
    let Some(win) = app.get_webview_window("main") else { return };
    let _ = win.show();
    let _ = win.unminimize();
    let _ = win.set_focus();
}

/// 托盘菜单项句柄（创建后存入，供 apply_tray_state 零 JS 反调更新文案 / 灰显）。
struct TrayMenuItems {
    title: tauri::menu::MenuItem<tauri::Wry>,
    show_hide: tauri::menu::MenuItem<tauri::Wry>,
    play_pause: tauri::menu::MenuItem<tauri::Wry>,
    prev: tauri::menu::MenuItem<tauri::Wry>,
    next: tauri::menu::MenuItem<tauri::Wry>,
    mute: tauri::menu::MenuItem<tauri::Wry>,
    settings: tauri::menu::MenuItem<tauri::Wry>,
    quit: tauri::menu::MenuItem<tauri::Wry>,
}
static TRAY_ITEMS: OnceLock<TrayMenuItems> = OnceLock::new();

/// 托盘菜单项文案 / 灰显状态（零 JS 反调，仅经已注册 sink 更新；sink 未注册时静默无操作）。
/// v1.7.0：按 `s.locale` 同步中英文文案，确保切换语言后托盘不残留中文 / 英文孤岛。
fn apply_tray_state(s: mt_core::serve::TrayState) {
    let Some(app) = APP_HANDLE.get() else { return };
    let Some(win) = app.get_webview_window("main") else { return };
    let Some(items) = TRAY_ITEMS.get() else { return };
    let en = s.locale == "en";
    let title_text = if !s.has_track {
        if en { "Not Playing".to_string() } else { "未在播放".to_string() }
    } else if s.playing {
        format!("{} - {}", s.title, s.artist)
    } else if en {
        format!("Paused: {} - {}", s.title, s.artist)
    } else {
        format!("已暂停：{} - {}", s.title, s.artist)
    };
    let _ = items.title.set_text(&title_text);
    let _ = items.title.set_enabled(false);
    let visible = win.is_visible().unwrap_or(true);
    let (hide_txt, show_txt) = if en { ("Hide Main Window", "Show Main Window") } else { ("隐藏主窗口", "显示主窗口") };
    let _ = items.show_hide.set_text(if visible { hide_txt } else { show_txt });
    let (pause_txt, play_txt) = if en { ("Pause", "Play") } else { ("暂停", "播放") };
    let _ = items.play_pause.set_text(if s.playing { pause_txt } else { play_txt });
    let _ = items.play_pause.set_enabled(s.has_track);
    let _ = items.prev.set_text(if en { "Previous" } else { "上一首" });
    let _ = items.next.set_text(if en { "Next" } else { "下一首" });
    let _ = items.prev.set_enabled(s.has_track);
    let _ = items.next.set_enabled(s.has_track);
    let (unmute_txt, mute_txt) = if en { ("Unmute", "Mute") } else { ("取消静音", "静音") };
    let _ = items.mute.set_text(if s.muted { unmute_txt } else { mute_txt });
    let _ = items.settings.set_text(if en { "Settings…" } else { "设置…" });
    let quit_label = if en {
        format!("Quit {}", mt_core::app::APP_NAME_EN)
    } else {
        mt_core::app::APP_NAME.to_string()
    };
    let _ = items.quit.set_text(&quit_label);
}

/// 由托盘菜单项触发的前端命令（白名单，计划 N2/N5）。仅 `eval` 顶层 `window.kqkCommand`。
fn tray_eval(app: &tauri::AppHandle, cmd: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval(&format!("window.kqkCommand('{}')", cmd));
    }
}

/// 创建系统托盘 + 右键菜单；失败返回 false（R1 降级：两开关强制按 false 生效）。
#[cfg(windows)]
fn create_tray(app: &tauri::AppHandle, locale: &str) -> bool {
    let en = locale == "en";
    let icon = match app.default_window_icon() {
        Some(i) => i.clone(),
        None => { eprintln!("托盘创建失败：缺少窗口图标"); return false; }
    };
    let title_item = match MenuItem::with_id(app, "tray_title", if en { "Not Playing" } else { "未在播放" }, false, None::<&str>) {
        Ok(m) => m,
        Err(e) => { eprintln!("托盘菜单创建失败: {e}"); return false; }
    };
    let show_hide_item = MenuItem::with_id(app, "show_hide", if en { "Hide Main Window" } else { "隐藏主窗口" }, true, None::<&str>).unwrap();
    let sep1 = PredefinedMenuItem::separator(app).unwrap();
    let play_pause_item = MenuItem::with_id(app, "play_pause", if en { "Pause" } else { "暂停" }, true, None::<&str>).unwrap();
    let prev_item = MenuItem::with_id(app, "prev", if en { "Previous" } else { "上一首" }, true, None::<&str>).unwrap();
    let next_item = MenuItem::with_id(app, "next", if en { "Next" } else { "下一首" }, true, None::<&str>).unwrap();
    let sep2 = PredefinedMenuItem::separator(app).unwrap();
    let mute_item = MenuItem::with_id(app, "mute", if en { "Mute" } else { "静音" }, true, None::<&str>).unwrap();
    let settings_item = MenuItem::with_id(app, "settings", if en { "Settings…" } else { "设置…" }, true, None::<&str>).unwrap();
    let sep3 = PredefinedMenuItem::separator(app).unwrap();
    let quit_label = if en {
        format!("Quit {}", mt_core::app::APP_NAME_EN)
    } else {
        mt_core::app::APP_NAME.to_string()
    };
    let quit_item = MenuItem::with_id(app, "quit", &quit_label, true, None::<&str>).unwrap();
    let items: &[&dyn tauri::menu::IsMenuItem<tauri::Wry>] = &[
        &title_item,
        &show_hide_item,
        &sep1,
        &play_pause_item,
        &prev_item,
        &next_item,
        &sep2,
        &mute_item,
        &settings_item,
        &sep3,
        &quit_item,
    ];
    let menu = match Menu::with_items(app, items) {
        Ok(m) => m,
        Err(e) => { eprintln!("托盘菜单创建失败: {e}"); return false; }
    };
    let tray = TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip(mt_core::app::name_for(locale))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            match event.id.as_ref() {
                "show_hide" => {
                    if let Some(w) = app.get_webview_window("main") {
                        if w.is_visible().unwrap_or(false) { let _ = w.hide(); }
                        else { let _ = w.show(); let _ = w.unminimize(); let _ = w.set_focus(); }
                    }
                }
                "play_pause" => tray_eval(app, "toggle-play"),
                "prev" => tray_eval(app, "prev"),
                "next" => tray_eval(app, "next"),
                "mute" => tray_eval(app, "toggle-mute"),
                "settings" => tray_eval(app, "show-settings"),
                "quit" => {
                    // v1.1.6：先取当前播放态并落盘，回调完成后才 exit；500ms 超时兜底。
                    let app_exit = app.clone();
                    crate::flush_playstate_from_webview_then(move || app_exit.exit(0));
                },
                _ => {}
            }
        })
        .build(app);
    let _tray = match tray {
        Ok(t) => t,
        Err(e) => { eprintln!("托盘图标创建失败: {e}"); return false; }
    };
    // 左键点击 = 显示/隐藏主窗口（右键由 .menu 弹出）。
    app.on_tray_icon_event(|app, event| {
        if let tauri::tray::TrayIconEvent::Click {
            button: tauri::tray::MouseButton::Left,
            button_state: tauri::tray::MouseButtonState::Up,
            ..
        } = event
        {
            if let Some(w) = app.get_webview_window("main") {
                if w.is_visible().unwrap_or(false) { let _ = w.hide(); }
                else { let _ = w.show(); let _ = w.unminimize(); let _ = w.set_focus(); }
            }
        }
    });
    let _ = TRAY_ITEMS.set(TrayMenuItems {
        title: title_item,
        show_hide: show_hide_item,
        play_pause: play_pause_item,
        prev: prev_item,
        next: next_item,
        mute: mute_item,
        settings: settings_item,
        quit: quit_item,
    });
    true
}

#[cfg(not(windows))]
fn create_tray(_app: &tauri::AppHandle, _locale: &str) -> bool {
    false
}

pub fn run() {
    // v0.20.3 诊断埋点：进程起点（log 只在 cfg 就绪后写，先存 Instant）。
    let boot_t0 = std::time::Instant::now();
    let boot_mark = |cfg: &mt_core::config::Config, label: &str| {
        log::event(cfg, "gui-boot", &format!("{} +{}ms", label, boot_t0.elapsed().as_millis()));
    };
    // 创建 Tauri 窗口前预检 WebView2 运行时：缺失时原生弹窗提示并打开下载页后退出，
    // 避免 WebView 创建失败导致的白屏/崩溃（此时 WebView 自身还不可用，必须用原生 MessageBox）。
    #[cfg(windows)]
    webview2_check::ensure();
    // exe 所在目录：作为前端/资源解析与 launcher 记忆的基准（双击运行时 CWD 不可靠）。
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    // 启动早期单实例锁：必须早于配置加载 / DB 打开 / axum 服务 / 全库后台扫描。
    // 第二个实例在此直接退出（并唤起已有窗口），不会产生第二份 DB 写入与重复扫描。
    let mut instance_guard = single_instance::acquire(exe_dir.as_deref());
    // 主窗口几何状态（独立于配置双文件，理由见 window_state 模块头注释）。
    // 解析延后到 setup：需先按当前工作区与 DPI 算出有效下限再判读存档尺寸。
    let window_state_path = window_state::state_path(exe_dir.as_deref());
    // 加载两份配置：app 级（exe 目录 kqk-app.toml，含当前曲库路径）+ 曲库级（<曲库>/.mt/config.toml）。
    let loaded = match config::load_startup() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("配置加载失败: {e}");
            return;
        }
    };
    let cfg = loaded.cfg.clone();
    let library_configured = loaded.library_configured;
    let cfg_path = loaded.library_path.clone();
    let app_cfg_path = loaded.app_path.clone();
    // 配置文件版本状态（生成版本 / 最低兼容版本 / 兼容判定 / 冲突原因）。
    let config_status = config::ConfigStatus::from_loaded(&loaded);
    // 存在逻辑冲突时明确告知（配置已被备份并重建，原文件内容保留在 .bak 中）。
    if !config_status.app_conflict_reason.is_empty() {
        eprintln!("app 配置存在逻辑冲突，已备份并重建：{}", config_status.app_conflict_reason);
    }
    if !config_status.library_conflict_reason.is_empty() {
        eprintln!("曲库配置存在逻辑冲突，已备份并重建：{}", config_status.library_conflict_reason);
    }
    log::event(&cfg, "gui", "run started");
    boot_mark(&cfg, "config+webview2-check");
    // 仅已配置曲库时才建目录（guest 态不污染发布目录）。
    if library_configured {
        if let Err(e) = cfg.ensure_dirs() {
            eprintln!("目录创建失败: {e}");
            return;
        }
    }
    let conn = match db::open(&cfg) {
        Ok(c) => Arc::new(Mutex::new(c)),
        Err(e) => {
            eprintln!("数据库打开失败: {e}");
            return;
        }
    };
    // 只读连接：纯读 handler 走它，导入/扫描期间列表与播放读取不再被写锁阻塞。
    let read_conn = match db::open_read(&cfg) {
        Ok(c) => Arc::new(Mutex::new(c)),
        Err(e) => {
            eprintln!("只读连接打开失败: {e}");
            return;
        }
    };

    boot_mark(&cfg, "db opened");
    // 在独立线程启动 HTTP 服务，并通过 channel 回传实际监听端口。
    let (tx, rx) = mpsc::channel::<u16>();
    let server_cfg = cfg.clone();
    let server_conn = conn.clone();
    let server_read_conn = read_conn.clone();
    let server_cfg_path = cfg_path.clone();
    let server_app_cfg_path = app_cfg_path.clone();
    // 前端目录：相对 exe 级联解析（双击运行时 CWD 不可靠，不能写死 ./app/gui/frontend）。
    let frontend = serve::resolve_frontend_dir(exe_dir.as_deref(), std::env::current_dir().ok().as_deref());
    log::event(&cfg, "gui", &format!("frontend_dir={}", frontend.display()));
    serve::spawn_server(
        tx,
        server_cfg,
        server_conn,
        server_read_conn,
        frontend,
        server_cfg_path,
        server_app_cfg_path,
        library_configured,
        config_status,
    );

    let port = rx.recv().unwrap_or(59637);
    let url = format!("http://127.0.0.1:{}/", port);
    // 等待后端真正开始响应，避免 WebView 打开瞬间连不上（旧实例残留/端口回退等）。
    wait_for_server(&url, Duration::from_secs(5));
    println!("GUI 窗口加载地址：{}", url);
    log::event(&cfg, "gui", &format!("window url={}", url));
    boot_mark(&cfg, "server ready");
    // 服务确认可响应后才发布端口，保证第二个实例 GET /api/focus 一定命中。
    instance_guard.publish(port);

    // setup 闭包内写埋点用的 cfg 副本（setup 是 move 闭包）。
    let boot_log_cfg = cfg.clone();
    let _ = BOOT_LOG_PATH.set(cfg.log_path());
    tauri::Builder::default()
        .setup(move |app| {
            // 先注册钩子（不依赖 HWND）：前端可能在窗口创建完成前就上报颜色，
            // apply() 会暂存 LAST_COLOR，待 bind() 时补刷，避免启动时标题栏来不及染色。
            #[cfg(windows)]
            serve::set_titlebar_color_sink(native_titlebar::apply);
            // 原生对话框（rfd）关闭后恢复主窗口焦点，避免「主窗口无响应 / 点击不生效」。
            #[cfg(windows)]
            serve::set_post_dialog_focus_sink(native_titlebar::refocus);
            // 交互增强 b 级：托盘状态 sink（前端推送）、隐藏态二次启动唤起 sink。
            serve::set_focus_window_sink(focus_main_window);
            serve::set_tray_state_sink(apply_tray_state);
            // #32：登记窗口句柄与自绘控制条回调，供 /api/window/control 调用。
            let _ = APP_HANDLE.set(app.handle().clone());
            let _ = APP_CFG_PATH.set(app_cfg_path.clone());
            serve::set_window_control_sink(window_control);
            let uri = tauri::Url::parse(&url).expect("无效的服务地址");
            // v1.4.6：先按当前主屏工作区与 DPI 算出有效物理下限，再判读存档几何。
            // builder 的 inner_size / min_inner_size 为逻辑像素，故换算回逻辑值传入；
            // 窗口创建后立即用 set_min_size(Size::Physical) 锁成物理口径，与 window_state 一致。
            let monitors = app.available_monitors().unwrap_or_default();
            let work_rects: Vec<window_state::Rect> = monitors.iter().map(|m| {
                let p = m.position();
                let s = m.size();
                (p.x as i64, p.y as i64, p.x as i64 + s.width as i64, p.y as i64 + s.height as i64)
            }).collect();
            let primary_rect = app.primary_monitor().ok().flatten().map(|m| {
                let p = m.position();
                let s = m.size();
                (p.x as i64, p.y as i64, p.x as i64 + s.width as i64, p.y as i64 + s.height as i64)
            }).unwrap_or((0, 0, i64::from(u32::MAX), i64::from(u32::MAX)));
            let scale = app.primary_monitor().ok().flatten()
                .map(|m| m.scale_factor())
                .unwrap_or(1.0);
            let floor = window_state::effective_floor_physical(primary_rect, scale);
            // 恢复上次窗口位置：校验坐标仍落在当前某台显示器上，并把尺寸 / 位置 clamp 进工作区。
            let geom = window_state::load_with_floor(&window_state_path, floor)
                .filter(|g| window_state::visible_on_any_monitor(g, &monitors))
                .map(|g| {
                    let rect = window_state::work_rect_for_geometry(&g, &work_rects)
                        .unwrap_or(primary_rect);
                    window_state::clamp_geometry_to_rect(g, rect, floor)
                });
            // v1.2.4：精简态详细几何快照启动时必须有合理值——存档有效用存档，
            // 否则用主屏居中默认，绝不留在「原点 1080×720」这个不代表实际位置的初值，
            // 从根上避免迷你窗派生沿用到屏外坐标。
            if let Some(g) = geom {
                window_state::remember_detailed(g);
            } else {
                let fallback = window_state::default_geometry_on(primary_rect);
                window_state::remember_detailed(window_state::clamp_geometry_to_rect(fallback, primary_rect, floor));
            }
            let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
            let init_logical = (floor.0 as f64 / s, floor.1 as f64 / s);
            let win = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(uri))
                .title(mt_core::app::title_for(mt_core::app::effective_locale(&loaded.cfg.ui.language)))
                // v0.18.10：允许「启动后自动播放」在无用户手势时开始播放。
                // 自定义参数会覆盖 wry 默认禁用段，必须原样保留后再追加。
                .additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required")
                // 默认几何与有效下限同源：小屏 / 高 DPI 下不超出工作区，避免创建即被系统压缩。
                .inner_size(init_logical.0, init_logical.1)
                // #32：隐藏 Windows 原生标题栏（与 modern 深色 rail / 米色 stage 割裂），
                // 拖动与最小化 / 最大化 / 关闭改由前端自绘控制条经 REST 驱动。
                .decorations(false)
                // v0.20.10：主题风格系统。窗口固定透明（创建时一次性，Tauri 2 无运行期
                // transparent setter）；毛玻璃主题靠 setEffects() 运行期开 Acrylic 透出桌面，
                // 实心 / 伪 3D 主题由 CSS 铺满不透明底色遮住。不可延后到切换时设置。
                .transparent(true)
                // v0.20.11：wry 在 transparent 时自动把 WebView2 背景设为全透明
                // （webview2/mod.rs:473 SetDefaultBackgroundColor(0,0,0,0)），
                // 无需也无法通过 .background_color() 覆盖（该调用在 transparent 分支被忽略）。
                .min_inner_size(init_logical.0, init_logical.1)
                // 先隐藏：定位 / 恢复尺寸 / 最大化完成后再显示，避免位置跳变被看见。
                .visible(false)
                .build()?;
            log::event(&boot_log_cfg, "gui-boot", &format!("webview built +{}ms", boot_t0.elapsed().as_millis()));
            let _ = window_state::apply_floor(&win, &work_rects);
            if let Some(g) = geom {
                window_state::restore(&win, &g);
            } else {
                // 无历史几何时以窗口实际几何为基准，高 DPI 下不拿默认 1080x720 硬像素冒充。
                window_state::remember_detailed(window_state::current_geometry(&win));
            }
            // v0.14.13：几何恢复（含上次最大化态）完成后立即同步给前端，
            // 否则首屏 /api/status 拿不到真实状态，图标停留在「最大化」。
            serve::set_window_maximized(win.is_maximized().unwrap_or(false));
            // 交互增强 b 级：先建托盘状态原子（供 track 共享），再建托盘；
            // 关闭行为按「开关 + 托盘可用性」决策（R1：托盘失败则开关强制 false）。
            let tray_atomic = Arc::new(AtomicBool::new(false));
            let _ = TRAY_AVAILABLE.set(tray_atomic.clone());
            window_state::track(&win, window_state_path.clone(), tray_atomic.clone(), app_cfg_path.clone(), floor, work_rects);
            let tray_ok = create_tray(app.handle(), mt_core::app::effective_locale(&loaded.cfg.ui.language));
            tray_atomic.store(tray_ok, Ordering::Relaxed);
            serve::set_tray_available(tray_ok);
            #[cfg(windows)]
            {
                // HWND 是 `windows` crate 的 newtype `HWND(pub *mut c_void)`，需取 .0 再转地址值。
                if let Ok(hwnd) = win.hwnd() {
                    native_titlebar::bind(hwnd.0 as usize);
                }
            }
            // v0.20.5：不再在这里 show —— 延后到前端首帧就绪后由 POST /api/window/control
            // {action:"show"} 触发（core.js renderTracks 之后），消除 WebView 首绘前的黑窗。
            // 3s 兜底见 serve.rs::build_router（JS 崩溃 / 向导态 / CLI 无前端时仍会 show）。
            log::event(&boot_log_cfg, "gui-boot", &format!("setup done (show deferred) +{}ms", boot_t0.elapsed().as_millis()));
            Ok(())
        })
        .plugin(tauri_plugin_shell::init())
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |_app, event| {
            // App::run 内部直接 process::exit()、永不返回，run() 之后的 drop 不会执行。
            // 端口文件必须在真正的退出事件里清理，否则每次正常关闭都残留。
            // RunEvent::Exit 由 Tauri 在事件循环退出时触发（含托盘退出 / 关窗退出），
            // 且早于 process::exit()，是可靠的清理点。
            if matches!(event, tauri::RunEvent::Exit) {
                // v1.1.6：最后兜底——A 路缓存 + B 路内存位置都写一次（幂等）。
                // B 路内存位置先落（兜底），A 路缓存后落（含退出瞬间精确 positionMs，优先）；顺序不可反。
                serve::save_position_snapshot();
                serve::save_cached_playstate_snapshot();
                instance_guard.cleanup();
            }
        });
}

/// 轮询后端端口直至可连接（最多 `timeout`），避免 WebView 打开瞬间后端尚未就绪。
fn wait_for_server(url: &str, timeout: Duration) {
    use std::net::TcpStream;
    use std::time::Instant;
    let Some((_, hp)) = url.trim_start_matches("http://").split_once('/').map(|(h, _)| (h, h)) else {
        return;
    };
    let Some((_, port_str)) = hp.rsplit_once(':') else {
        return;
    };
    let Ok(port) = port_str.trim_end_matches('/').parse::<u16>() else {
        return;
    };
    let addr = std::net::SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port);
    let start = Instant::now();
    while start.elapsed() < timeout {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// WebView2 运行时预检（仅 Windows）。
///
/// 采用微软官方检测 API `GetAvailableCoreWebView2BrowserVersionString`（由 webview2-com-sys 暴露，
/// 与 Tauri 同源链接，零新增体积）。它能权威探测所有可用运行时：Win11 内置、Edge 随附、独立安装。
/// 不使用注册表探测——现代 WebView2（尤其 Edge 随附版）往往不写注册表，注册表方案会误杀已装用户。
///
/// 必须在创建 Tauri 窗口前调用：缺失时 WebView 自身还不可用，故用原生 `MessageBoxW` 弹窗，
/// 并自动打开微软官方下载页，随后退出，避免白屏/崩溃。
#[cfg(windows)]
mod webview2_check {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use webview2_com_sys::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
    use windows_core::{PCWSTR, PWSTR};

    const LINK: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(h: *mut c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// 入口：缺失 WebView2 则原生弹窗 + 打开下载页 + 退出；否则无副作用返回。
    pub fn ensure() {
        if is_missing() {
            show_missing_dialog();
        }
    }

    /// 探测系统是否缺少可用的 WebView2 运行时（`true` = 缺失）。
    ///
    /// 使用微软官方 API `GetAvailableCoreWebView2BrowserVersionString`（传 null 文件夹 =>
    /// 在系统默认位置查找已安装运行时），权威覆盖 Win11 内置 / Edge 随附 / 独立安装等所有来源。
    /// 不使用注册表探测——现代 WebView2（尤其 Edge 随附版）往往不写注册表，注册表方案会误杀已装用户。
    pub(crate) fn is_missing() -> bool {
        unsafe {
            let mut version: PWSTR = PWSTR(std::ptr::null_mut());
            let result = GetAvailableCoreWebView2BrowserVersionString(
                PCWSTR(std::ptr::null()),
                &mut version,
            );
            let installed = result.is_ok() && !version.is_null();
            // 成功时该 API 经 CoTaskMemAlloc 返回版本字符串，需释放（失败时为 null，释放无害）。
            if !version.is_null() {
                CoTaskMemFree(version.0 as *mut c_void);
            }
            !installed
        }
    }

    /// 原生弹窗提示并打开下载页后退出（缺失时调用；此时 WebView 自身还不可用，必须用原生 MessageBox）。
    fn show_missing_dialog() {
        unsafe {
            let msg = format!(
                "无法启动 空谷 · Kmusic：当前系统缺少 WebView2 运行时（窗口需要它来显示界面）。\n\n\
请安装后重新打开本程序（仅首次需要，装好即永久可用）：\n{}",
                LINK
            );
            MessageBoxW(
                std::ptr::null_mut(),
                to_wide(&msg).as_ptr(),
                to_wide("空谷 · Kmusic - 缺少 WebView2 运行时").as_ptr(),
                0x10, // MB_ICONERROR
            );
            // 直接打开微软官方 WebView2 下载页（Evergreen 引导器）。
            let _ = std::process::Command::new("cmd")
                .args(["/c", "start", "", LINK])
                .spawn();
            std::process::exit(1);
        }
    }

    #[cfg(all(windows, test))]
    mod tests {
        #[test]
        fn local_machine_has_webview2() {
            // 本机（开发机）已安装 WebView2（GUI 可正常运行），预检绝不可判定缺失而误杀已装用户。
            assert!(
                !super::is_missing(),
                "本机 WebView2 未被检测到，预检会误杀已装用户！"
            );
        }
    }
}
