// SPDX-License-Identifier: GPL-3.0
//! 主窗口几何状态（位置 / 尺寸 / 最大化）的持久化。
//!
//! 独立于 `kqk-app.toml`：窗口几何由 GUI 进程独占写，而 `[ui]` 段由前端
//! `/api/ui-prefs` 从 axum 服务线程的内存副本整段就地写回；两者若写同一文件，
//! 任一方拿着旧副本整段落盘都会抹掉对方刚写入的值。单独一份
//! `kqk-window.state`（exe 目录）既消除竞态，也不改变「配置双文件」结构。
//!
//! 一律使用**物理像素**：Tauri 的 `outer_position()` / `inner_size()` 返回物理值，
//! 而 `WebviewWindowBuilder::position()` / `inner_size()` / `min_inner_size()` 接受逻辑值。
//! 若在 builder 阶段直接把物理值当逻辑值传入，高 DPI（125% / 150%）下窗口会明显偏移，
//! 因此统一在窗口创建后用 `set_position(Position::Physical)` /
//! `set_size(Size::Physical)` / `set_min_size(Size::Physical)` 恢复与约束。
//! v1.4.6：下限按当前 DPI 换算成物理值后被工作区封顶，避免 Windows 因
//! `min > 工作区` 无视 ptMinTrackSize 强制压缩窗口。
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{Monitor, PhysicalPosition, PhysicalSize, Position, Size, WebviewWindow, WindowEvent};

use mt_core::{config, serve};

pub const STATE_FILE: &str = "kqk-window.state";
/// 设计下限（**逻辑 CSS 像素**口径）：v0.21.0 移除右侧 240px 详情栏后，
/// 列表获得完整宽度；默认 / 硬下限收窄到「能完整显示」的 1080x720，
/// 更小的窗口会让播放栏控件与列表列被挤出。
/// 运行期按 scale_factor 换算成物理像素，并被当前显示器工作区封顶（见 effective_floor_physical）。
pub const MIN_W: u32 = 1080;
pub const MIN_H: u32 = 720;
/// v1.2.0：精简界面（迷你播放器）几何。小于硬下限，进入时临时下调 min_inner_size 才放得下；
/// track() 只收 >= MIN 的尺寸，故该几何永远不会被写进 kqk-window.state。
pub const MINI_W: u32 = 360;
pub const MINI_H: u32 = 48;
/// #33：首次启动 / 旧状态失效 / 取不到窗口尺寸时的默认几何，必须 ≥ 硬下限。
/// 曾硬编码 1100x720（小于 MIN_W），「不允许更小」在首次启动就不成立。
/// builder、current_geometry 与 parse() 共用这一组常量，避免出现第二套下限。
pub const DEFAULT_W: u32 = MIN_W;
pub const DEFAULT_H: u32 = MIN_H;
const MAX_W: u32 = 8192;
const MAX_H: u32 = 8192;
/// 窗口至少要有这么大的区域落在某台显示器上，才认为旧坐标仍然可用。
const MIN_VISIBLE_W: i64 = 160;
const MIN_VISIBLE_H: i64 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

/// 精简态进入前记下的完整详细几何（x/y/w/h/maximized）。
/// 只在会话内由 GUI 壳持有：迷你矩形不落盘，退出时严格按快照回原位原尺寸。
static DETAILED: OnceLock<Mutex<Geometry>> = OnceLock::new();
fn detailed() -> &'static Mutex<Geometry> {
    DETAILED.get_or_init(|| Mutex::new(Geometry {
        x: 0, y: 0, w: DEFAULT_W, h: DEFAULT_H, maximized: false,
    }))
}
pub fn remember_detailed(g: Geometry) {
    *detailed().lock().unwrap() = g;
}
pub fn take_detailed() -> Geometry {
    *detailed().lock().unwrap()
}

/// v1.8.4：精简态（迷你窗）活动标记。迷你窗是 360×48、远小于详细下限，
/// 且几何只是会话内的临时形态，不应被 track() 当作详细窗几何记录 / 触发下限刷新。
static MINI_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn set_mini_active(on: bool) {
    MINI_ACTIVE.store(on, Ordering::SeqCst);
}
pub fn mini_active() -> bool {
    MINI_ACTIVE.load(Ordering::SeqCst)
}

/// v1.2.3：由详细窗快照派生精简窗坐标——右下角贴合详细窗右下角。
/// x/y 为物理像素，w/h 这里也返回物理尺寸，供 set_position 使用；
/// set_size 仍用 MINI_W/MINI_H 的逻辑值，避免高 DPI 下 CSS 视口被缩小。
pub fn mini_geometry_from(detailed: Geometry, scale: f64) -> Geometry {
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let mw = ((MINI_W as f64) * s).round() as u32;
    let mh = ((MINI_H as f64) * s).round() as u32;
    Geometry {
        x: detailed.x.saturating_add(detailed.w as i32).saturating_sub(mw as i32),
        y: detailed.y.saturating_add(detailed.h as i32).saturating_sub(mh as i32),
        w: mw,
        h: mh,
        maximized: false,
    }
}

/// 显示器矩形（物理像素，左上角 x/y + 右下角 x/y）。与 tauri::Monitor 解耦，便于单测。
pub type Rect = (i64, i64, i64, i64);

/// 迷你窗至少要有自身一半宽/高落在某台显示器上，才认为「找得到」。
/// 迷你窗本身只有 360×48，不能套用详细窗 160×120 的阈值。
/// 显示器列表为空时不擅自否决调用方坐标（真机必有主屏）。
pub fn mini_visible_on_any(m: &Geometry, monitors: &[Rect]) -> bool {
    if monitors.is_empty() {
        return true;
    }
    let (mx1, my1) = (m.x as i64, m.y as i64);
    let (mx2, my2) = (mx1 + m.w as i64, my1 + m.h as i64);
    let half_w = (m.w as i64) / 2;
    let half_h = (m.h as i64) / 2;
    monitors.iter().any(|&(rx1, ry1, rx2, ry2)| {
        let iw = mx2.min(rx2) - mx1.max(rx1);
        let ih = my2.min(ry2) - my1.max(ry1);
        iw >= half_w && ih >= half_h
    })
}

/// 找包含指定点（物理像素）的显示器矩形；没有则 None。
/// 用于确定详细窗所在屏，作为迷你窗 clamp 的首选目标。
pub fn rect_containing_point(point: (i64, i64), monitors: &[Rect]) -> Option<Rect> {
    let (px, py) = point;
    monitors.iter().copied().find(|&(rx1, ry1, rx2, ry2)| {
        px >= rx1 && px < rx2 && py >= ry1 && py < ry2
    })
}

/// 把迷你窗 clamp 进指定显示器矩形（物理像素），四边留 8px 边距。
/// 用于派生坐标落在屏外时的兜底：优先传详细窗所在屏，其次主屏。
/// 显示器比迷你窗还小（极端）时退到显示器左上角，保证窗口顶部/左侧可见可拖。
pub fn clamp_mini_to_rect(m: Geometry, rect: Rect) -> Geometry {
    const PAD: i64 = 8;
    let (rx1, ry1, rx2, ry2) = rect;
    let mw = m.w as i64;
    let mh = m.h as i64;
    let max_x = (rx2 - PAD - mw).max(rx1 + PAD);
    let max_y = (ry2 - PAD - mh).max(ry1 + PAD);
    let x = (m.x as i64).clamp(rx1 + PAD, max_x);
    let y = (m.y as i64).clamp(ry1 + PAD, max_y);
    Geometry { x: x as i32, y: y as i32, ..m }
}

/// 在指定显示器上居中的默认详细几何（物理像素）。启动时存档几何无效时用它初始化
/// DETAILED 快照，避免迷你窗派生沿用了「原点 1080×720」这个不代表实际位置的默认值。
pub fn default_geometry_on(rect: Rect) -> Geometry {
    let (rx1, ry1, rx2, ry2) = rect;
    let sw = (rx2 - rx1).max(DEFAULT_W as i64);
    let sh = (ry2 - ry1).max(DEFAULT_H as i64);
    let x = rx1 + (sw - DEFAULT_W as i64) / 2;
    let y = ry1 + (sh - DEFAULT_H as i64) / 2;
    Geometry { x: x as i32, y: y as i32, w: DEFAULT_W, h: DEFAULT_H, maximized: false }
}

/// 当前可用工作区矩形列表（物理像素，来自 `available_monitors`，已排除任务栏）。
pub fn work_rects(win: &WebviewWindow) -> Vec<Rect> {
    win.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let p = m.position();
            let s = m.size();
            (p.x as i64, p.y as i64, p.x as i64 + s.width as i64, p.y as i64 + s.height as i64)
        })
        .collect()
}

/// 有效物理下限：设计下限（MIN_W×MIN_H 按 DPI 换算成物理）被当前工作区封顶。
/// 工作区不足时留 16px 边距，保证 `ptMinTrackSize` 永远在工作区内，
/// 系统不会静默把窗口压得比下限还小；真正的窄屏降级由前端 compact-bare 兜底。
pub fn effective_floor_physical(work_rect: Rect, scale: f64) -> (u32, u32) {
    const PAD: u32 = 16;
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let want_w = (MIN_W as f64 * s).round() as u32;
    let want_h = (MIN_H as f64 * s).round() as u32;
    let avail_w = (work_rect.2 - work_rect.0).max(0) as u32;
    let avail_h = (work_rect.3 - work_rect.1).max(0) as u32;
    let cap_w = avail_w.saturating_sub(PAD).max(MINI_W);
    let cap_h = avail_h.saturating_sub(PAD).max(MINI_H);
    (want_w.min(cap_w), want_h.min(cap_h))
}

/// 取离几何中心最近的工作区，用于把旧坐标 clamp 进当前显示器（含多屏负坐标）。
pub fn work_rect_for_geometry(g: &Geometry, rects: &[Rect]) -> Option<Rect> {
    let center = (g.x as i64 + g.w as i64 / 2, g.y as i64 + g.h as i64 / 2);
    rect_containing_point(center, rects).or_else(|| {
        rects.iter().copied().min_by_key(|&(rx1, ry1, rx2, ry2)| {
            let cx = rx1.max(rx2.min(center.0));
            let cy = ry1.max(ry2.min(center.1));
            (center.0 - cx).abs() + (center.1 - cy).abs()
        })
    })
}

/// 把几何（物理像素）clamp 进指定工作区：四边留 8px、尺寸不超过工作区且不低于有效下限。
pub fn clamp_geometry_to_rect(g: Geometry, rect: Rect, floor: (u32, u32)) -> Geometry {
    const PAD: i64 = 8;
    let (rx1, ry1, rx2, ry2) = rect;
    let avail_w = (rx2 - rx1).max(0) as u32;
    let avail_h = (ry2 - ry1).max(0) as u32;
    let w = g.w.min(avail_w.saturating_sub(PAD as u32)).max(floor.0);
    let h = g.h.min(avail_h.saturating_sub(PAD as u32)).max(floor.1);
    let max_x = (rx2 - PAD - w as i64).max(rx1 + PAD);
    // v1.8.4：y 轴上下界必须取 ry1（此前误用 rx1，右侧副屏 / 非零原点屏会把窗口夹到屏外）。
    let max_y = (ry2 - PAD - h as i64).max(ry1 + PAD);
    Geometry {
        x: (g.x as i64).clamp(rx1 + PAD, max_x) as i32,
        y: (g.y as i64).clamp(ry1 + PAD, max_y) as i32,
        w,
        h,
        ..g
    }
}

/// v1.8.4：取几何中心所在显示器的缩放因子（缺省回退当前窗口缩放）。
/// 迷你窗被拖到不同 DPI 的显示器后还原时，下限必须按详细窗将要回去的那块屏计算，
/// 不能误用迷你窗当前所在屏的 scale_factor。
pub fn scale_for_geometry_rects(g: &Geometry, monitors: &[(Rect, f64)]) -> Option<f64> {
    let cx = g.x as i64 + g.w as i64 / 2;
    let cy = g.y as i64 + g.h as i64 / 2;
    monitors.iter().find_map(|&((rx1, ry1, rx2, ry2), scale)| {
        (cx >= rx1 && cx < rx2 && cy >= ry1 && cy < ry2 && scale.is_finite() && scale > 0.0)
            .then_some(scale)
    })
}

pub fn scale_for_geometry(win: &WebviewWindow, g: &Geometry) -> f64 {
    let monitors: Vec<(Rect, f64)> = win
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let p = m.position();
            let s = m.size();
            (
                (
                    p.x as i64,
                    p.y as i64,
                    p.x as i64 + s.width as i64,
                    p.y as i64 + s.height as i64,
                ),
                m.scale_factor(),
            )
        })
        .collect();
    scale_for_geometry_rects(g, &monitors).unwrap_or_else(|| win.scale_factor().unwrap_or(1.0))
}

/// v1.8.4：落盘前最终几何。精简态期间窗口是 360×48 的迷你矩形（且可能已从最大化
/// 取消最大化），状态文件必须写回进入精简态前的详细快照与其最大化态，不能把迷你
/// 坐标 / 临时非最大化态写进 kqk-window.state。
pub fn persisted_geometry(
    state: Geometry,
    detailed: Geometry,
    mini: bool,
    win_maximized: bool,
) -> Geometry {
    if mini {
        Geometry { maximized: detailed.maximized, ..detailed }
    } else {
        Geometry { maximized: win_maximized, ..state }
    }
}

/// 按当前窗口所在屏与 DPI 计算有效物理下限，并写入窗口（运行期统一物理口径）。
pub fn apply_floor(win: &WebviewWindow, rects: &[Rect]) -> (u32, u32) {
    let rect = work_rect_for_geometry(&current_geometry(win), rects)
        .or_else(|| rects.first().copied())
        .unwrap_or((0, 0, i64::from(u32::MAX), i64::from(u32::MAX)));
    let floor = effective_floor_physical(rect, win.scale_factor().unwrap_or(1.0));
    let _ = win.set_min_size(Some(Size::Physical(PhysicalSize::new(floor.0, floor.1))));
    floor
}

/// 跨屏移动 / DPI 变更后重算有效物理下限；下限无变化时不触碰窗口，避免拖动抖动。
fn refresh_floor(
    win: &WebviewWindow,
    floor_atomic: &AtomicU64,
    scale: f64,
    pos_hint: Option<(i32, i32)>,
) -> (u32, u32) {
    let rects = work_rects(win);
    let mut g = current_geometry(win);
    if let Some((x, y)) = pos_hint {
        g.x = x;
        g.y = y;
    }
    let rect = work_rect_for_geometry(&g, &rects)
        .or_else(|| rects.first().copied())
        .unwrap_or((0, 0, i64::from(u32::MAX), i64::from(u32::MAX)));
    let new_floor = effective_floor_physical(rect, scale);
    let packed = ((new_floor.0 as u64) << 32) | u64::from(new_floor.1);
    if floor_atomic.swap(packed, Ordering::Relaxed) == packed {
        return new_floor;
    }
    let _ = win.set_min_size(Some(Size::Physical(PhysicalSize::new(new_floor.0, new_floor.1))));
    let cur = current_geometry(win);
    if !cur.maximized && (cur.w < new_floor.0 || cur.h < new_floor.1) {
        let _ = win.set_size(Size::Physical(PhysicalSize::new(
            cur.w.max(new_floor.0),
            cur.h.max(new_floor.1),
        )));
    }
    new_floor
}

/// 状态文件路径：exe 所在目录（双击运行时 CWD 不可靠），取不到时退回当前目录。
pub fn state_path(exe_dir: Option<&Path>) -> PathBuf {
    let base = exe_dir
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default();
    base.join(STATE_FILE)
}

/// 解析极简 `key=value` 文本。任一必需字段缺失 / 非法 / 越界都判为无效，
/// 由调用方回退到默认几何——绝不把窗口恢复到屏幕外的坐标。
#[cfg(test)]
pub fn parse(text: &str) -> Option<Geometry> {
    parse_with_floor(text, (MIN_W, MIN_H))
}

/// 按当前工作区的有效物理下限解析状态文件：小屏下保存的几何可能低于设计下限
/// （如 720p 工作区净高 704 < 720），不能用固定的 MIN_W/MIN_H 判废导致每次重启回退默认。
pub fn parse_with_floor(text: &str, floor: (u32, u32)) -> Option<Geometry> {
    let (mut x, mut y, mut w, mut h) = (None, None, None, None);
    let mut maximized = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "x" => x = v.parse::<i32>().ok(),
            "y" => y = v.parse::<i32>().ok(),
            "w" => w = v.parse::<u32>().ok(),
            "h" => h = v.parse::<u32>().ok(),
            "maximized" => maximized = v == "1" || v.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    let g = Geometry {
        x: x?,
        y: y?,
        w: w?,
        h: h?,
        maximized,
    };
    if !(floor.0..=MAX_W).contains(&g.w) || !(floor.1..=MAX_H).contains(&g.h) {
        return None;
    }
    Some(g)
}

#[cfg(test)]
pub fn load(path: &Path) -> Option<Geometry> {
    parse(&std::fs::read_to_string(path).ok()?)
}

pub fn load_with_floor(path: &Path, floor: (u32, u32)) -> Option<Geometry> {
    parse_with_floor(&std::fs::read_to_string(path).ok()?, floor)
}

/// 原子替换（临时文件 + rename），避免关闭瞬间被打断留下半截状态文件。
pub fn save(path: &Path, g: &Geometry) {
    let text = format!(
        "# 空谷 · Kmusic 主窗口几何（物理像素，由 GUI 自动维护）\nx={}\ny={}\nw={}\nh={}\nmaximized={}\n",
        g.x,
        g.y,
        g.w,
        g.h,
        if g.maximized { 1 } else { 0 }
    );
    let tmp = path.with_extension("state.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// 旧坐标是否仍与当前任一显示器有足够交集。
/// 外接显示器被拔掉 / 分辨率变化后，直接恢复旧坐标会让窗口落在屏幕外且无法拖回。
/// 拿不到显示器列表时返回 true（不擅自否决用户保存的位置）。
pub fn visible_on_any_monitor(g: &Geometry, monitors: &[Monitor]) -> bool {
    if monitors.is_empty() {
        return true;
    }
    let (gx1, gy1) = (g.x as i64, g.y as i64);
    let (gx2, gy2) = (gx1 + g.w as i64, gy1 + g.h as i64);
    monitors.iter().any(|m| {
        let mx1 = m.position().x as i64;
        let my1 = m.position().y as i64;
        let mx2 = mx1 + m.size().width as i64;
        let my2 = my1 + m.size().height as i64;
        let iw = gx2.min(mx2) - gx1.max(mx1);
        let ih = gy2.min(my2) - gy1.max(my1);
        iw >= MIN_VISIBLE_W && ih >= MIN_VISIBLE_H
    })
}

/// 从窗口读取当前完整几何，供进入精简态时快照。
pub fn current_geometry(win: &WebviewWindow) -> Geometry {
    let p = win.outer_position().ok();
    let s = win.inner_size().ok();
    Geometry {
        x: p.as_ref().map(|p| p.x).unwrap_or(0),
        y: p.as_ref().map(|p| p.y).unwrap_or(0),
        w: s.as_ref().map(|s| s.width).unwrap_or(DEFAULT_W),
        h: s.as_ref().map(|s| s.height).unwrap_or(DEFAULT_H),
        maximized: win.is_maximized().unwrap_or(false),
    }
}

/// 窗口创建完成后恢复几何（物理像素）。调用方应让窗口先处于隐藏态，恢复完再 `show()`，
/// 避免用户看到「先出现在默认位置、再跳到上次位置」。
pub fn restore(win: &WebviewWindow, g: &Geometry) {
    let _ = win.set_position(Position::Physical(PhysicalPosition::new(g.x, g.y)));
    let _ = win.set_size(Size::Physical(PhysicalSize::new(g.w, g.h)));
    if g.maximized {
        let _ = win.maximize();
    }
}

type SharedGeometry = Arc<Mutex<(Geometry, bool)>>;

fn persist(state: &SharedGeometry, path: &Path, win: &WebviewWindow) {
    let mut guard = state.lock().unwrap();
    let mini = mini_active();
    // 第二项是 dirty 标记：用户从未动过窗口且没有历史状态时不写盘，保持系统默认居中。
    // v1.8.4：精简态下即使未拖动过主窗口也要落盘，避免「开着迷你窗退出」丢掉详细几何。
    if !guard.1 && !mini {
        return;
    }
    let d = take_detailed();
    guard.0 = persisted_geometry(guard.0, d, mini, win.is_maximized().unwrap_or(false));
    save(path, &guard.0);
    guard.1 = false; // Destroyed 紧随 CloseRequested 时不重复写
}

/// 注册窗口事件：拖动 / 缩放更新缓存，关闭时一次性落盘。
/// 最大化期间跳过几何更新，保留最大化之前的正常矩形，避免把边框负偏移写进状态。
pub fn track(
    win: &WebviewWindow,
    path: PathBuf,
    tray_available: Arc<AtomicBool>,
    app_cfg_path: PathBuf,
    floor: (u32, u32),
    initial_rects: Vec<Rect>,
) {
    let loaded = load_with_floor(&path, floor).map(|g| {
        let rect = work_rect_for_geometry(&g, &initial_rects)
            .or_else(|| initial_rects.first().copied())
            .unwrap_or((0, 0, i64::from(u32::MAX), i64::from(u32::MAX)));
        clamp_geometry_to_rect(g, rect, floor)
    });
    let dirty = loaded.is_some();
    let state: SharedGeometry =
        Arc::new(Mutex::new((loaded.unwrap_or_else(|| current_geometry(win)), dirty)));

    let event_win = win.clone();
    let (s_moved, s_resized, s_close, s_destroy) =
        (state.clone(), state.clone(), state.clone(), state.clone());
    // 运行期下限可被跨屏 / DPI 变更更新，供 Resized 与 ScaleFactorChanged 共用同一权威值。
    let floor_atomic = Arc::new(AtomicU64::new(((floor.0 as u64) << 32) | u64::from(floor.1)));
    let (s_floor_moved, s_floor_resized, s_floor_scale) =
        (floor_atomic.clone(), floor_atomic.clone(), floor_atomic.clone());
    let (p_close, p_destroy) = (path.clone(), path.clone());
    let (w_close, w_destroy) = (event_win.clone(), event_win.clone());

    win.on_window_event(move |event| match event {
        WindowEvent::Moved(p) => {
            if mini_active() || event_win.is_maximized().unwrap_or(false) {
                return;
            }
            // v1.8.4：精简态 / 过渡态窗口小于有效下限（360×48），坐标绝不写进详细状态。
            let raw_size = s_floor_moved.load(Ordering::Relaxed);
            let (fw, fh) = ((raw_size >> 32) as u32, raw_size as u32);
            if let Ok(sz) = event_win.inner_size() {
                if sz.width < fw || sz.height < fh {
                    return;
                }
            }
            // v1.4.8：同 DPI 跨屏拖动也会切换工作区，需同步重算有效下限。
            refresh_floor(
                &event_win,
                &s_floor_moved,
                event_win.scale_factor().unwrap_or(1.0),
                Some((p.x, p.y)),
            );
            let mut guard = s_moved.lock().unwrap();
            guard.0.x = p.x;
            guard.0.y = p.y;
            guard.1 = true;
            drop(guard);
            // v1.8.4：详细快照同步跟随非最大化移动，最大化后进入精简态不回落启动旧位置。
            let mut d = detailed().lock().unwrap();
            d.x = p.x;
            d.y = p.y;
            d.maximized = false;
        }
        WindowEvent::Resized(s) => {
            // v0.14.13：双击标题栏 / 贴靠 / 任务栏按钮等外部操作也走此事件。
            // 必须在下面的「最大化期间跳过几何更新」早退之前同步，供前端
            // resize 校准图标；自绘按钮的 toggle 也经此事件落到同一权威值。
            serve::set_window_maximized(event_win.is_maximized().unwrap_or(false));
            if mini_active() || event_win.is_maximized().unwrap_or(false) {
                return;
            }
            let raw = s_floor_resized.load(Ordering::Relaxed);
            let (fw, fh) = ((raw >> 32) as u32, raw as u32);
            if s.width >= fw && s.height >= fh {
                let mut guard = s_resized.lock().unwrap();
                guard.0.w = s.width;
                guard.0.h = s.height;
                guard.1 = true;
                drop(guard);
                let mut d = detailed().lock().unwrap();
                d.w = s.width;
                d.h = s.height;
                d.maximized = false;
            }
        }
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
            // v1.8.4：精简窗跨屏拖动 / 迷你态 DPI 变化不得按详细下限把窗口顶回大尺寸。
            if mini_active() {
                return;
            }
            let raw_size = s_floor_scale.load(Ordering::Relaxed);
            let (fw, fh) = ((raw_size >> 32) as u32, raw_size as u32);
            if let Ok(sz) = event_win.inner_size() {
                if sz.width < fw || sz.height < fh {
                    return;
                }
            }
            // v1.4.6：改系统缩放后重算有效物理下限，避免旧下限再次被系统强压。
            refresh_floor(&event_win, &s_floor_scale, *scale_factor, None);
        }
        WindowEvent::CloseRequested { api, .. } => {
            // v1.1.6：先拦下关闭，等非阻塞取到当前播放态并落盘后再 hide / destroy。
            // 开启「关闭→托盘」时仍隐藏到托盘（语义不变）；否则走正常退出。
            let should_hide = tray_available.load(Ordering::Relaxed) &&
                config::read_ui_tray_flags(&app_cfg_path).0;
            api.prevent_close();
            let win = event_win.clone();
            crate::flush_playstate_from_webview_then(move || {
                if should_hide { let _ = win.hide(); } else { let _ = win.destroy(); }
            });
            persist(&s_close, &p_close, &w_close);
        }
        WindowEvent::Destroyed => persist(&s_destroy, &p_destroy, &w_destroy),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_geometry_is_the_full_layout_floor() {
        // v0.21.0：移除详情栏后的硬下限；builder 直接引用这两个常量，改变它即改变窗口下限。
        assert_eq!(MIN_W, 1080);
        assert_eq!(MIN_H, 720);
        assert!(MIN_W < MAX_W && MIN_H < MAX_H);
    }

    #[test]
    fn mini_geometry_stays_below_the_floor_and_out_of_state_file() {
        // v1.2.0：迷你窗必须小于硬下限，且 parse 会拒绝该尺寸——绝不作为恢复几何落盘。
        assert!(MINI_W < MIN_W && MINI_H < MIN_H);
        assert!(parse(&format!("x=0\ny=0\nw={}\nh={}\nmaximized=0\n", MINI_W, MINI_H)).is_none());
    }

    #[test]
    fn mini_geometry_aligns_bottom_right_of_detailed() {
        let d = sample();
        let m = mini_geometry_from(d, 1.0);
        assert_eq!((m.x, m.y, m.w, m.h), (1040, 832, MINI_W, MINI_H));
        assert_eq!(m.x + m.w as i32, d.x + d.w as i32);
        assert_eq!(m.y + m.h as i32, d.y + d.h as i32);
        let hi = mini_geometry_from(Geometry { x: 0, y: 0, w: 1920, h: 1080, maximized: false }, 1.5);
        assert_eq!((hi.x, hi.y, hi.w, hi.h), (1380, 1008, 540, 72));
    }

    #[test]
    fn mini_visible_on_any_checks_half_overlap() {
        let monitors = [(0, 0, 1920, 1080)];
        // 完全在屏内 / 贴右下角都可见。
        assert!(mini_visible_on_any(&Geometry { x: 1500, y: 1000, w: MINI_W, h: MINI_H, maximized: false }, &monitors));
        // 整体在屏外（负坐标副屏方向的旧快照）不可见。
        assert!(!mini_visible_on_any(&Geometry { x: -500, y: 300, w: MINI_W, h: MINI_H, maximized: false }, &monitors));
        // 只露出极小一角（不足半宽/半高）不可见。
        assert!(!mini_visible_on_any(&Geometry { x: 1900, y: 1070, w: MINI_W, h: MINI_H, maximized: false }, &monitors));
        // 空列表不否决。
        assert!(mini_visible_on_any(&Geometry { x: -9999, y: -9999, w: MINI_W, h: MINI_H, maximized: false }, &[]));
    }

    #[test]
    fn clamp_mini_back_into_monitor_with_margin() {
        let rect = (0, 0, 1920, 1080);
        // 右下角越界：clamp 到屏内留 8px。
        let off = Geometry { x: 1900, y: 1070, w: MINI_W, h: MINI_H, maximized: false };
        let c = clamp_mini_to_rect(off, rect);
        assert_eq!((c.x, c.y), (1920 - 8 - MINI_W as i32, 1080 - 8 - MINI_H as i32));
        assert!(mini_visible_on_any(&c, &[rect]));
        // 负坐标：clamp 到左上 8px。
        let neg = Geometry { x: -300, y: -200, w: MINI_W, h: MINI_H, maximized: false };
        let c2 = clamp_mini_to_rect(neg, rect);
        assert_eq!((c2.x, c2.y), (8, 8));
        assert!(mini_visible_on_any(&c2, &[rect]));
        // 副屏负坐标原点：clamp 落在该屏内。
        let secondary = (-1920, 0, 0, 1080);
        let c3 = clamp_mini_to_rect(Geometry { x: 100, y: 500, w: MINI_W, h: MINI_H, maximized: false }, secondary);
        assert_eq!(c3.x, 0 - 8 - MINI_W as i32);
        assert!(mini_visible_on_any(&c3, &[secondary]));
    }

    #[test]
    fn rect_containing_point_picks_right_monitor() {
        let monitors = [(0, 0, 1920, 1080), (-1920, 0, 0, 1080)];
        assert_eq!(rect_containing_point((100, 100), &monitors), Some((0, 0, 1920, 1080)));
        assert_eq!(rect_containing_point((-100, 100), &monitors), Some((-1920, 0, 0, 1080)));
        assert_eq!(rect_containing_point((5000, 5000), &monitors), None);
    }

    #[test]
    fn default_geometry_centers_on_monitor() {
        let g = default_geometry_on((0, 0, 1920, 1080));
        assert_eq!(g.w, DEFAULT_W);
        assert_eq!(g.h, DEFAULT_H);
        assert_eq!(g.x as i64, (1920 - DEFAULT_W as i64) / 2);
        assert_eq!(g.y as i64, (1080 - DEFAULT_H as i64) / 2);
        assert!(!g.maximized);
        // 副屏负坐标原点也要居中，不是回到屏幕原点。
        let g2 = default_geometry_on((-1920, 0, 0, 1080));
        assert_eq!(g2.x as i64, -1920 + (1920 - DEFAULT_W as i64) / 2);
        // 显示器比默认还小：不产生负坐标越界，退到显示器左上角。
        let g3 = default_geometry_on((100, 100, 500, 400));
        assert_eq!((g3.x, g3.y), (100, 100));
    }

    #[test]
    fn default_geometry_never_below_the_floor() {
        // #33：首次启动 / 回退默认时不能比硬下限更小，否则音量条等控件仍会被挤出。
        assert_eq!(DEFAULT_W, MIN_W);
        assert_eq!(DEFAULT_H, MIN_H);
        assert!(parse(&format!("x=0\ny=0\nw={}\nh={}\nmaximized=0\n", DEFAULT_W, DEFAULT_H)).is_some());
    }

    #[test]
    fn effective_floor_caps_to_work_area_and_scales_with_dpi() {
        let wide = (0, 0, 1920, 1080);
        assert_eq!(effective_floor_physical(wide, 1.0), (MIN_W, MIN_H));
        assert_eq!(effective_floor_physical(wide, 1.25), (1350, 900));
        // 小屏高 DPI：工作区 1080×711 物理，实际下限被封顶到工作区 - 16。
        assert_eq!(effective_floor_physical((0, 0, 1080, 711), 4.0 / 3.0), (1064, 695));
        // 极端小工作区：封顶到工作区 - 16，且不低于迷你窗下限。
        let tiny = effective_floor_physical((0, 0, 100, 100), 1.0);
        assert_eq!(tiny, (MINI_W, 84));
        assert!(tiny.0 >= MINI_W && tiny.1 >= MINI_H);
    }

    #[test]
    fn clamp_geometry_fits_work_area_and_picks_nearest_rect() {
        let rects = [(0, 0, 1920, 1080), (-1920, 0, 0, 1080)];
        let g = Geometry { x: -1700, y: 50, w: 1280, h: 800, maximized: false };
        assert_eq!(work_rect_for_geometry(&g, &rects), Some(rects[1]));
        let c = clamp_geometry_to_rect(g, rects[1], (MIN_W, MIN_H));
        assert!(c.x >= -1920 + 8 && c.x + c.w as i32 <= -8);
        assert!(c.y >= 8 && c.y + c.h as i32 <= 1080 - 8);
        let c2 = clamp_geometry_to_rect(
            Geometry { x: 500, y: 400, w: 1400, h: 900, maximized: false },
            rects[0],
            (MIN_W, MIN_H),
        );
        assert_eq!((c2.w, c2.h), (1400, 900));
        assert!(c2.x as i64 + c2.w as i64 <= 1920 - 8);
        assert_eq!(c2.y as i64 + c2.h as i64, 1080 - 8);
    }

    #[test]
    fn clamp_geometry_respects_y_origin_on_offset_monitors() {
        // v1.8.4：右侧副屏（x 原点 1920、y 原点 0）y 轴必须按 ry1 计算，不能误用 rx1。
        let right = (1920, 0, 3840, 1040);
        let inside = Geometry { x: 2000, y: 120, w: 1280, h: 800, maximized: false };
        let c = clamp_geometry_to_rect(inside, right, (MIN_W, MIN_H));
        assert_eq!((c.x, c.y), (2000, 120));
        // 越界（如从迷你坐标还原）必须夹回副屏内，绝不能跑到 y≈1928 整窗出屏。
        let out = Geometry { x: 5000, y: 5000, w: 1280, h: 800, maximized: false };
        let c2 = clamp_geometry_to_rect(out, right, (MIN_W, MIN_H));
        assert_eq!((c2.x, c2.y), (3840 - 8 - 1280, 1040 - 8 - 800));
        assert!(c2.y >= 8 && c2.y + c2.h as i32 <= 1040 - 8);
        // 上方副屏（负 y 原点）y 下限按 ry1=-1080 而非 rx1=0。
        let top = (0, -1080, 1920, 0);
        let c3 = clamp_geometry_to_rect(
            Geometry { x: 100, y: -2000, w: 1280, h: 800, maximized: false },
            top,
            (MIN_W, MIN_H),
        );
        assert_eq!(c3.y, -1080 + 8);
    }

    #[test]
    fn persisted_geometry_uses_detailed_snapshot_while_mini() {
        // v1.8.4：关在精简态时不能把迷你坐标 / 临时非最大化态写进状态文件。
        let mini_state = Geometry { x: 2504, y: 1784, w: 1641, h: 1084, maximized: false };
        let detailed = Geometry { x: 1403, y: 772, w: 1641, h: 1084, maximized: true };
        assert_eq!(
            persisted_geometry(mini_state, detailed, true, false),
            Geometry { x: 1403, y: 772, w: 1641, h: 1084, maximized: true }
        );
        // 非精简态仍以当前窗口几何 + 实时最大化态为准。
        assert_eq!(
            persisted_geometry(detailed, mini_state, false, true),
            Geometry { x: 1403, y: 772, w: 1641, h: 1084, maximized: true }
        );
        assert_eq!(
            persisted_geometry(detailed, mini_state, false, false),
            Geometry { x: 1403, y: 772, w: 1641, h: 1084, maximized: false }
        );
    }

    #[test]
    fn scale_for_geometry_matches_monitor_containing_center() {
        let monitors = [((0, 0, 3840, 2160), 1.5), ((3840, 0, 6400, 1600), 1.0)];
        let on_primary = Geometry { x: 1403, y: 772, w: 1641, h: 1084, maximized: false };
        let on_second = Geometry { x: 4200, y: 200, w: 1080, h: 720, maximized: false };
        assert_eq!(scale_for_geometry_rects(&on_primary, &monitors), Some(1.5));
        assert_eq!(scale_for_geometry_rects(&on_second, &monitors), Some(1.0));
        assert_eq!(scale_for_geometry_rects(&sample(), &[]), None);
    }

    #[test]
    fn parse_with_floor_accepts_small_screen_geometry_but_rejects_mini() {
        assert_eq!(
            parse_with_floor("x=0\ny=0\nw=1064\nh=695\nmaximized=0\n", (1064, 695))
                .unwrap()
                .w,
            1064
        );
        assert!(parse_with_floor(
            &format!("x=0\ny=0\nw={}\nh={}\nmaximized=0\n", MINI_W, MINI_H),
            (1064, 695),
        )
        .is_none());
    }

    fn sample() -> Geometry {
        Geometry { x: 120, y: 80, w: 1280, h: 800, maximized: false }
    }

    #[test]
    fn parse_roundtrip_and_save() {
        let dir = std::env::temp_dir().join(format!("kqk-window-state-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(STATE_FILE);
        let g = Geometry { maximized: true, ..sample() };
        save(&path, &g);
        assert_eq!(load(&path), Some(g), "保存后应能原样读回");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_rejects_broken_or_out_of_range_values() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("x=1\ny=2\nw=1280\n"), None, "缺字段必须判无效");
        assert_eq!(parse("x=no\ny=2\nw=1280\nh=800\n"), None);
        assert_eq!(parse("x=1\ny=2\nw=10\nh=800\n"), None, "小于最小尺寸");
        assert_eq!(parse("x=1\ny=2\nw=99999\nh=800\n"), None, "超上限");
        // 坏行 / 注释 / 未知键应被忽略，不影响有效字段
        assert_eq!(
            parse("# comment\nbroken-line\nunknown=7\nx=-1920\ny=0\nw=1280\nh=720\nmaximized=0\n"),
            Some(Geometry { x: -1920, y: 0, w: 1280, h: 720, maximized: false }),
            "多显示器负坐标必须保留"
        );
    }

    #[test]
    fn parse_accepts_true_false_for_maximized() {
        assert_eq!(parse("x=0\ny=0\nw=1280\nh=720\nmaximized=true\n").unwrap().maximized, true);
        assert_eq!(parse("x=0\ny=0\nw=1280\nh=720\nmaximized=0\n").unwrap().maximized, false);
    }

    #[test]
    fn empty_monitor_list_does_not_veto() {
        assert!(visible_on_any_monitor(&sample(), &[]));
    }
}
