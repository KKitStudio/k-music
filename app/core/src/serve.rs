// SPDX-License-Identifier: GPL-3.0
//! 本地 HTTP 服务（axum）：提供 REST 接口、静态前端、以及播放所需的 Range 音频流。
//! 设计要点（见 docs/02 §2.9、docs/01 FR-11）：
//! - 播放用原生 HTML5 <audio>，需要服务端支持 Range/206 断点续传（手写音频流实现）。
//! - 同一服务既承担 REST 数据接口，又承担音频文件分发，作为核心与 UI 的“文件 URL 接口”。
use crate::app;
use crate::config::{self, Config};
use crate::db;
use crate::duplicates::{self, DecisionInput, Origin};
use crate::import::{self, ImportMode};
use crate::library;
use crate::Result;
use axum::extract::{Path as AxumPath, Query, State};
use tower_http::services::fs::ServeDir;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::Router;
use rusqlite::Connection;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tokio::sync::{Mutex as TokioMutex, Notify, Semaphore};

/// v1.0.0：在途长任务 RAII 计数——drop 时递减并通知，切库前 drain 等待归零。
struct TaskGuard {
    count: Arc<AtomicUsize>,
    done: Arc<Notify>,
}
impl TaskGuard {
    fn new(st: &AppState) -> Self {
        st.inflight_tasks.fetch_add(1, Ordering::Release);
        Self { count: st.inflight_tasks.clone(), done: st.task_done.clone() }
    }
}
impl Drop for TaskGuard {
    fn drop(&mut self) {
        self.count.fetch_sub(1, Ordering::Release);
        self.done.notify_waiters();
    }
}

#[derive(Clone)]
struct AppState {
    cfg: Arc<Mutex<Config>>,
    conn: Arc<Mutex<Connection>>,
    /// 只读连接：纯读 handler 走它，WAL 下与写连接并发，导入/重组期间不再阻塞读请求。
    read_conn: Arc<Mutex<Connection>>,
    /// 前端磁盘目录：入口 HTML 需按当前 `[ui]` 外观内联注入首屏主题（见 index_handler）。
    frontend_dir: PathBuf,
    /// 当前曲库是否已初始化（.mt 已建）。驱动前端「初始化向导 / 主界面」两态。
    library_configured: Arc<Mutex<bool>>,
    /// 当前曲库配置路径（.mt/config.toml）。换库时更新，故用 Arc<Mutex> 包裹果。
    config_path: Arc<Mutex<PathBuf>>,
    /// app 级配置路径（exe 目录下的 kqk-app.toml）。存放应用自身设置 + 当前曲库路径。
    app_config_path: Arc<Mutex<PathBuf>>,
    /// 配置文件版本状态（生成版本 / 最低兼容版本 / 兼容判定 / 冲突原因）。
    config_status: Arc<Mutex<crate::config::ConfigStatus>>,
    /// 最近一次扫描（含启动自动扫描）发现的散落 .ncm 文件路径。
    /// status 返回给前端弹窗询问；organize 处理后清空。
    last_encrypted_found: Arc<Mutex<Vec<String>>>,
    /// 导入进度（共享状态）：导入在 blocking 线程执行，前端轮询 /api/import-progress 拉取。
    import_progress: crate::progress::ProgressTracker,
    /// v0.19.0：音频特征分析队列（独立状态，绝不复用导入进度 tracker）。
    eq_analysis: Arc<crate::eq_features::EqAnalysisQueue>,
    /// v0.19.6：启动扫描的停止标志。切库时置位让 boot scan 在目录项边界停下（不是暂停）。
    /// v0.19.9：切库成功后复位，避免标志粘滞。
    scan_cancel: Arc<AtomicBool>,
    /// v0.19.9：库代次。切库替换连接后递增；写请求取到锁后代次不符则拒绝写入，
    /// 防止「切库前排队、切库后才执行」的请求写进已被弃用的旧库 DB。
    library_epoch: Arc<AtomicU64>,
    /// v1.0.0：配置写异步闸——所有配置写 handler 与切库共用，串行化读-改-写。
    config_write: Arc<TokioMutex<()>>,
    /// v1.0.0：在途长任务计数（导入/重组/NCM/扫描/EQ/回收站/playstate 写）。
    inflight_tasks: Arc<AtomicUsize>,
    /// 任务退出通知（配合 inflight_tasks 做切库前的 drain）。
    task_done: Arc<Notify>,
}

#[derive(Deserialize)]
struct TracksQuery {
    q: Option<String>,
    /// 音质层级过滤：lossless / hires / lossless_up（无损+高解析）。空 = 不过滤。
    quality: Option<String>,
    /// 仅看已收藏。axum 的 Query 反序列化支持 bool（?favorite=true）。
    favorite: Option<bool>,
    /// v0.17.7：仅看不可访问曲目（?unavailable=true），默认 false = 全部含 ⚠ 标记项。
    unavailable: Option<bool>,
}

#[derive(Deserialize)]
struct NameQuery {
    name: String,
}

/// v1.7.4：搜索联想下拉专用轻量查询参数。
#[derive(Deserialize)]
struct SuggestQuery {
    q: Option<String>,
}

/// `POST /api/scan?force=true`：强制忽略快速扫描缓存、全量枚举并重写目录指纹。
#[derive(Deserialize)]
struct ScanQuery {
    #[serde(default)]
    force: bool,
}

/// `POST /api/sources/:id/import?force=true`：忽略曲源候选缓存、重新抽取标签。
#[derive(Deserialize)]
struct SourceImportQuery {
    #[serde(default)]
    force: bool,
}

/// `GET /api/sources/tracks?id=...`：按曲源 id 取曲目（缺省 = 未指定来源）。
#[derive(Deserialize)]
struct SourceTracksQuery {
    id: Option<String>,
}

#[derive(Deserialize)]
struct LibraryDirectoryRequest {
    path: String,
    #[serde(default)]
    file_scheme: String,
    #[serde(default)]
    library_name: String,
}

/// 在阻塞线程上执行同步（DB / 网络）任务，避免阻塞 tokio 工作线程。
async fn blocking<F, T>(f: F) -> T
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(v) => v,
        Err(e) => panic!("阻塞任务失败: {e}"),
    }
}

/// v1.3.11：首帧就绪后才启动的启动期后台重任务（全库扫描 / 歌词缓存回填 / EQ 缺特征入队）。
/// 三项串行执行，避免启动瞬间多条后台链同时与首屏抢机械硬盘磁头；
/// 当前播放曲的音频 / 封面 / 歌词 / EQ 优先级请求不在此链内，始终即时响应。
struct DeferredBootTasks {
    cfg: Config,
    encrypted_found: Arc<Mutex<Vec<String>>>,
    tracker: crate::progress::ProgressTracker,
    scan_cancel: Arc<AtomicBool>,
    eq_state: AppState,
}
static DEFERRED_BOOT: OnceLock<Mutex<Option<DeferredBootTasks>>> = OnceLock::new();

/// 前端首帧就绪（POST /api/window/control show）或 3s 兜底时调用，保证只触发一次。
pub fn trigger_deferred_boot_tasks() {
    let tasks = {
        let Some(cell) = DEFERRED_BOOT.get() else { return };
        let Ok(mut guard) = cell.lock() else { return };
        guard.take()
    };
    let Some(tasks) = tasks else { return };
    spawn_boot_scan(
        tasks.cfg,
        tasks.encrypted_found,
        tasks.tracker,
        tasks.scan_cancel,
        tasks.eq_state,
    );
}

/// v1.3.11：老库 has_lyrics 为 NULL 的记录分批补算（每批 100，批间让出），
/// 首屏绝不等待；切库取消标志置位即停。
fn backfill_has_lyrics(st: &AppState, cancel: &AtomicBool) {
    let mut total = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let batch: Vec<(i64, String)> = {
            let conn = st.read_conn.lock().unwrap();
            match db::list_has_lyrics_pending(&conn, 100) {
                Ok(v) => v,
                Err(_) => return,
            }
        };
        if batch.is_empty() {
            break;
        }
        let computed: Vec<(i64, bool)> = batch
            .iter()
            .map(|(id, path)| (*id, crate::lyrics::has_lyrics_fast(Path::new(path))))
            .collect();
        if let Ok(mut conn) = st.conn.lock() {
            if let Ok(tx) = conn.transaction() {
                for (id, has) in &computed {
                    let _ = db::set_has_lyrics(&tx, *id, *has);
                }
                let _ = tx.commit();
            }
        }
        total += computed.len();
        std::thread::yield_now();
    }
    if total > 0 {
        let cfg = st.cfg.lock().unwrap().clone();
        crate::log::event(&cfg, "gui-serve", &format!("boot has_lyrics backfill: {} rows", total));
    }
}

fn run_post_boot_tasks(cfg: &Config, cancel: &AtomicBool, eq_state: AppState) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let t = Instant::now();
    backfill_has_lyrics(&eq_state, cancel);
    crate::log::event(
        cfg,
        "gui-serve",
        &format!("boot has_lyrics done: {} ms", t.elapsed().as_millis()),
    );
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    enqueue_missing_eq_features(&eq_state, None);
}

/// 服务启动后异步跑一次扫描（含孤儿清理），使曲库与磁盘一致（档位②：启动自动扫描）。
/// 失败仅告警，不阻断服务启动。散落 .ncm 结果写入共享列表，供前端加载时弹窗询问。
fn spawn_boot_scan(
    cfg: Config,
    encrypted_found: Arc<Mutex<Vec<String>>>,
    tracker: crate::progress::ProgressTracker,
    scan_cancel: Arc<AtomicBool>,
    eq_state: AppState,
) {
    tokio::spawn(async move {
        // v0.18.11：胶囊在启动扫描前就置位，前端首屏拉 status 时能立即看到 running+pill，
        // 不必等 boot scan 结束再轮询，避免自动更新跑完了 UI 却从没出现。
        let auto_sources: Vec<config::SourceEntry> = if cfg.import.auto_update_sources_on_start {
            cfg.sources
                .iter()
                // v0.24.3：拖入收纳没有上游目录，不参与启动自动更新（与前端「全部更新」同口径）。
                .filter(|s| s.enabled && s.id != db::UNSPECIFIED_SOURCE && s.id != db::DROP_SOURCE_ID)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let auto_mode = !auto_sources.is_empty() && !tracker.snapshot().running;
        // v1.0.0：原子占用——启动自动更新与手动任务并发时只让一方拿到进度面板。
        if auto_mode && !tracker.try_start("启动自动更新曲源", "pill") {
            // 已有任务占用，跳过本次自动更新，不干扰在途任务。
        }
        let scan_cfg = cfg.clone();
        let scan_cancel_block = scan_cancel.clone();
        let post_cfg = cfg.clone();
        let post_cancel = scan_cancel.clone();
        match blocking(move || {
            // v0.19.9：独立连接，扫描全程不占 st.conn 写锁；扫描结束即 drop。
            let c = db::open(&scan_cfg)?;
            library::scan_library_with_cancel(&scan_cfg, &c, false, &scan_cancel_block)
        })
        .await
        {
            Ok(stats) => {
                // v0.19.6：切库停止——不把旧库的散件/自动导入结果倒进新库 UI。
                if scan_cancel.load(Ordering::Relaxed) {
                    if auto_mode { tracker.finish(); }
                    return;
                }
                *encrypted_found.lock().unwrap() = stats.loose_encrypted;
                if auto_mode {
                    for s in auto_sources {
                        if scan_cancel.load(Ordering::Relaxed) || tracker.is_cancelled() {
                            break;
                        }
                        let name = s.name.clone();
                        let c_cfg = cfg.clone();
                        let path = PathBuf::from(&s.path);
                        let protected_source = s.protected_source;
                        let mode = if s.mode == "move" && !s.protected_source {
                            ImportMode::Move
                        } else {
                            ImportMode::Copy
                        };
                        let source_id = s.id.clone();
                        tracker.set_source(&format!("启动自动更新：{name}"));
                        let t = tracker.clone();
                        match blocking(move || {
                            let c = db::open(&c_cfg)?;
                            import::import_source_with_progress(
                                &c_cfg, &c, &path, protected_source, mode, &source_id, &t,
                            )
                        })
                        .await
                        {
                            Ok(r) => eprintln!(
                                "启动自动导入曲源 {}：入库 {}，跳过 {}（含已决策跳过 {}），筛选 {}，同源跳过 {}，升级 {}，低质忽略 {}，挂起 {}",
                                name, r.imported, r.skipped, r.already_decided_skipped, r.filtered, r.intra_source_skipped,
                                r.upgraded, r.lower_quality_ignored, r.held
                            ),
                            Err(e) => eprintln!("启动自动导入曲源 {} 失败：{e}", name),
                        }
                    }
                    tracker.finish();
                }
            }
            Err(e) => {
                if auto_mode {
                    tracker.finish();
                }
                eprintln!("启动自动扫描失败：{e}");
            }
        }
        let _ = blocking(move || run_post_boot_tasks(&post_cfg, &post_cancel, eq_state)).await;
    });
}

/// v0.19.9：写请求在**拿到写锁之后**校验库代次。切库替换连接后递增代次，
/// 之前排队、之后才执行的请求会在此被拒，不会把数据写进已被弃用的旧库 DB。
fn guard_library_epoch(epoch: &Arc<AtomicU64>, expected: u64) -> Result<()> {
    if epoch.load(Ordering::Acquire) != expected {
        anyhow::bail!("曲库已切换，请重试当前操作");
    }
    Ok(())
}

/// 统一错误 JSON 响应。
fn err_json(msg: &str) -> Response {
    axum::Json(serde_json::json!({ "ok": false, "error": msg })).into_response()
}

/// v1.8.17：原生对话框标题 / 过滤名跟随界面语言（与前端 / 关于页共用 `app::effective_locale`）。
fn ui_locale_is_en(cfg: &Config) -> bool {
    crate::app::effective_locale(&cfg.ui.language) == "en"
}

/// 按是否英文取对应文案（两者均须为静态字面量，便于直接传给 rfd 的 `&str` 参数）。
fn ui_tr(en: bool, zh: &'static str, en_text: &'static str) -> &'static str {
    if en { en_text } else { zh }
}

/// 原生窗口标题栏颜色回调（GUI 壳注册）。
///
/// WebView 内的 `.topbar` 由 CSS 变量 `--primary` 着色，而 Windows 原生标题栏由 DWM 绘制，
/// 两者默认割裂。前端在每次外观变化后把固定强调色（FR-29 起不再由配置 / 皮肤派生）
/// POST 到 `/api/appearance/titlebar`，本钩子转交给 GUI 壳调用 DWM 把标题栏染成同色。
/// 用无捕获的 `fn` 指针而非闭包，保证跨线程调用安全；CLI `serve` 模式未注册，接口静默空转。
static TITLEBAR_COLOR_SINK: OnceLock<fn(u32, bool)> = OnceLock::new();

/// 由 GUI 壳在窗口创建后注册；重复注册忽略（OnceLock 语义）。
pub fn set_titlebar_color_sink(f: fn(u32, bool)) {
    let _ = TITLEBAR_COLOR_SINK.set(f);
}

/// 原生文件夹/文件对话框（rfd）在 Windows 上关闭后，WebView 常未能自动重获焦点，
/// 表现为「主窗口无响应 / 点击不生效 / 交互紊乱」。此钩子在对话框结束后调用，
/// 由 GUI 壳把主窗口带回前台并恢复焦点。无捕获 `fn` 指针保证跨线程安全；
/// CLI `serve` 模式未注册则空转。
static POST_DIALOG_FOCUS_SINK: OnceLock<fn()> = OnceLock::new();
// v1.0.0：原生对话框全局闸（permits=1）——rfd 弹窗与焦点恢复全程独占，RAII 释放。
static DIALOG_GATE: OnceLock<Semaphore> = OnceLock::new();
fn dialog_gate() -> &'static Semaphore { DIALOG_GATE.get_or_init(|| Semaphore::new(1)) }

/// 由 GUI 壳在窗口创建后注册；重复注册忽略（OnceLock 语义）。
pub fn set_post_dialog_focus_sink(f: fn()) {
    let _ = POST_DIALOG_FOCUS_SINK.set(f);
}

/// 在原生对话框结束后调用：把焦点交还给主窗口（GUI 壳负责具体实现，未注册则空转）。
fn restore_focus_after_dialog() {
    if let Some(sink) = POST_DIALOG_FOCUS_SINK.get() {
        sink();
    }
}

/// #32：无边框窗口自绘控制条回调（GUI 壳注册）。
/// 白名单动作由 /api/window/control 校验后转交，CLI serve 模式未注册则静默空转。
static WINDOW_CONTROL_SINK: OnceLock<fn(&'static str)> = OnceLock::new();

pub fn set_window_control_sink(f: fn(&'static str)) {
    let _ = WINDOW_CONTROL_SINK.set(f);
}

// v1.1.5：退出补存的 Rust 侧权威快照。前端在 pagehide / 隐藏时把当前播放态交给 GUI 壳，
// GUI 壳在 CloseRequested / 托盘退出 / RunEvent::Exit 调 save_cached_playstate_snapshot() 同步落盘。
// 只在生命周期边界写盘，播放中零写盘；切库后 cfg 走同一 Arc 回读，不会写回旧库。
static PLAYSTATE_EXIT_SNAPSHOT: OnceLock<(Arc<Mutex<Config>>, Arc<Mutex<Connection>>)> = OnceLock::new();
static PLAYSTATE_EXIT_CACHE: OnceLock<Mutex<Option<serde_json::Value>>> = OnceLock::new();
/// v1.1.6 B 路：播放期只在内存记当前位置（HTTP 上报，不写盘），退出时用它补 playstate.json 的 positionMs。
static EXIT_POSITION_MS: AtomicU64 = AtomicU64::new(0);

fn playstate_exit_cache() -> &'static Mutex<Option<serde_json::Value>> {
    PLAYSTATE_EXIT_CACHE.get_or_init(|| Mutex::new(None))
}

/// GUI 壳在 build_router 拿到真实 AppState 后安装，保证 cfg / read_conn 与 HTTP handler 同源。
pub fn install_playstate_snapshot(cfg: Arc<Mutex<Config>>, conn: Arc<Mutex<Connection>>) {
    let _ = PLAYSTATE_EXIT_SNAPSHOT.set((cfg, conn));
}

/// 缓存前端上报的当前播放态；只接受对象（空队列时前端返回 null，不覆盖已有快照）。
pub fn cache_playstate_snapshot_json(text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return false; };
    if !value.is_object() { return false; }
    *playstate_exit_cache().lock().unwrap_or_else(|e| e.into_inner()) = Some(value);
    true
}

/// 退出边界同步落盘；未缓存 / 未安装快照时静默失败，不影响退出流程。
pub fn save_cached_playstate_snapshot() -> bool {
    let Some((cfg_arc, conn)) = PLAYSTATE_EXIT_SNAPSHOT.get() else { return false; };
    let Some(value) = playstate_exit_cache()
        .lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false; };
    let cfg = cfg_arc.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match crate::playstate::save(&cfg, &conn.lock().unwrap_or_else(|e| e.into_inner()), &value) {
        Ok(()) => true,
        Err(e) => { eprintln!("退出补存播放状态失败: {e}"); false }
    }
}

/// 播放期内存上报：仅更新原子值，零磁盘写入。
pub fn set_exit_position_ms(ms: u64) {
    EXIT_POSITION_MS.store(ms, Ordering::Relaxed);
}

/// 退出兜底：把内存中的位置补进已落盘的 playstate.json（A 路缓存为空时用）。
pub fn save_position_snapshot() -> bool {
    let ms = EXIT_POSITION_MS.load(Ordering::Relaxed);
    if ms == 0 { return false; }
    let Some((cfg_arc, conn)) = PLAYSTATE_EXIT_SNAPSHOT.get() else { return false; };
    let cfg = cfg_arc.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let conn_guard = conn.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut state) = crate::playstate::load(&cfg, &conn_guard) else { return false; };
    state["positionMs"] = serde_json::json!(ms);
    match crate::playstate::save(&cfg, &conn_guard, &state) {
        Ok(()) => true,
        Err(e) => { eprintln!("退出补存播放位置失败: {e}"); false }
    }
}

/// 主窗口最大化状态的权威副本（GUI 壳在窗口事件 / toggle 后写入）。
/// 前端点击按钮时即时翻转图标，启动与 resize 时经 /api/status 回读校准；
/// CLI serve 模式无窗口，恒为 false，前端按字段缺失同样保持默认。
static WINDOW_MAXIMIZED: AtomicBool = AtomicBool::new(false);

pub fn set_window_maximized(maximized: bool) {
    WINDOW_MAXIMIZED.store(maximized, Ordering::Relaxed);
}

/// 托盘状态（前端事件驱动推送，零轮询）。
#[derive(Debug, Clone, Deserialize)]
pub struct TrayState {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub muted: bool,
    pub has_track: bool,
    /// v1.7.0：当前生效 locale（zh-CN / en），供托盘菜单文案同步。
    #[serde(default)]
    pub locale: String,
}

/// 托盘菜单项文案 / 灰显状态由 GUI 壳经此 sink 更新（无捕获 `fn` 指针，跨线程安全）。
static TRAY_STATE_SINK: OnceLock<fn(TrayState)> = OnceLock::new();

/// 由 GUI 壳在创建托盘后注册（捕获托盘句柄）；重复注册忽略（OnceLock 语义）。
pub fn set_tray_state_sink(f: fn(TrayState)) {
    let _ = TRAY_STATE_SINK.set(f);
}

/// 推送托盘状态给已注册的 sink（未注册则空转）。
fn notify_tray_state(mut s: TrayState) {
    if s.locale.is_empty() {
        s.locale = "zh-CN".to_string();
    }
    if let Some(sink) = TRAY_STATE_SINK.get() {
        sink(s);
    }
}

/// 隐藏态二次启动唤起 sink（GUI 壳注册：show + unminimize + set_focus）。
static FOCUS_WINDOW_SINK: OnceLock<fn()> = OnceLock::new();

/// 由 GUI 壳注册：隐藏态二次启动（/api/focus）时把主窗口显示并置前。
pub fn set_focus_window_sink(f: fn()) {
    let _ = FOCUS_WINDOW_SINK.set(f);
}

/// 托盘是否可用（GUI 壳在创建托盘后设置），经 /api/status 透出给前端做降级提示。
static TRAY_AVAILABLE_STATUS: OnceLock<bool> = OnceLock::new();

/// 由 GUI 壳注册：托盘创建成功与否（失败则前端显示降级提示，两开关强制按 false 生效）。
pub fn set_tray_available(available: bool) {
    let _ = TRAY_AVAILABLE_STATUS.set(available);
}

/// 解析 `#RRGGBB`（兼容 `#RGB`），返回 Windows COLORREF `0x00BBGGRR`。
fn parse_colorref(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    if !h.is_ascii() {
        return None; // 非 ASCII 会破坏字节切片边界，直接拒绝
    }
    let (r, g, b) = match h.len() {
        6 => (
            u8::from_str_radix(&h[0..2], 16).ok()?,
            u8::from_str_radix(&h[2..4], 16).ok()?,
            u8::from_str_radix(&h[4..6], 16).ok()?,
        ),
        3 => {
            let dup = |c: char| u8::from_str_radix(&format!("{c}{c}"), 16).ok();
            let mut it = h.chars();
            (dup(it.next()?)?, dup(it.next()?)?, dup(it.next()?)?)
        }
        _ => return None,
    };
    Some((b as u32) << 16 | (g as u32) << 8 | r as u32)
}

/// 外观同步端点：接收前端当前强调色与明暗，转交给 GUI 壳的 DWM 钩子。
async fn titlebar_color_handler(axum::Json(body): axum::Json<serde_json::Value>) -> Response {
    let parsed = body
        .get("color")
        .and_then(|v| v.as_str())
        .and_then(parse_colorref);
    let dark = body.get("dark").and_then(|v| v.as_bool()).unwrap_or(false);
    if let Some(color) = parsed {
        if let Some(sink) = TITLEBAR_COLOR_SINK.get() {
            sink(color, dark);
        }
    }
    axum::Json(serde_json::json!({ "ok": parsed.is_some() })).into_response()
}

/// v0.20.5：首帧就绪后由前端上报 show；3s 兜底定时器的去重标记。
/// true = 已显示（前端上报或兜底触发），避免窗口永远隐藏 / 重复 show。
static WINDOW_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// #32：自绘窗口控制条。只接受固定动作白名单，杜绝任意窗口操作被网页触发。
async fn window_control_handler(axum::Json(body): axum::Json<serde_json::Value>) -> Response {
    let action = match body.get("action").and_then(|v| v.as_str()) {
        Some("minimize") => "minimize",
        Some("toggle-maximize") => "toggle-maximize",
        Some("close") => "close",
        Some("drag") => "drag",
        // v1.2.0：精简界面进入 / 退出（显式态，避免前后端各自 toggle 失步）。
        Some("mini-enter") => "mini-enter",
        Some("mini-exit") => "mini-exit",
        // v0.20.5：前端首帧就绪后请求显示主窗口（延后 show 消除黑窗）。
        Some("show") => "show",
        // v1.3.11：首屏曲目表（含高亮/当前播放行）已渲染，启动全库扫描/回填/EQ 入队。
        Some("boot-ready") => "boot-ready",
        // v1.7.2：语言切换后即时同步原生窗口标题（固定两档白名单，不接收任意标题字符串）。
        Some("locale-zh-CN") => "locale-zh-CN",
        Some("locale-en") => "locale-en",
        _ => return axum::Json(serde_json::json!({ "ok": false })).into_response(),
    };
    if action == "show" {
        WINDOW_SHOWN.store(true, std::sync::atomic::Ordering::Release);
    }
    if action == "boot-ready" {
        trigger_deferred_boot_tasks();
    }
    if let Some(sink) = WINDOW_CONTROL_SINK.get() {
        sink(action);
    }
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

/// 解析前端（静态资源）目录：相对 exe 所在目录做级联查找。
/// 双击 exe 运行时 CWD 不可靠，不能写死 `./app/gui/frontend`。
/// 返回第一个含 index.html 的候选；都找不到时回退到 exe 同目录下的 frontend（ServeDir 将 404，但调用方应记录日志）。
pub fn resolve_frontend_dir(exe_dir: Option<&Path>, cwd: Option<&Path>) -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(ed) = exe_dir {
        candidates.push(ed.join("frontend"));
        candidates.push(ed.join("app").join("gui").join("frontend"));
        // 运行于 target/release 时，项目根 = exe_dir/../..
        if let Some(pr) = ed.parent().and_then(|p| p.parent()) {
            candidates.push(pr.join("app").join("gui").join("frontend"));
        }
    }
    if let Some(c) = cwd {
        candidates.push(c.join("app").join("gui").join("frontend"));
    }
    candidates.push(PathBuf::from("app/gui/frontend"));
    for c in &candidates {
        if c.join("index.html").exists() {
            return c.clone();
        }
    }
    exe_dir
        .map(|d| d.join("frontend"))
        .unwrap_or_else(|| PathBuf::from("app/gui/frontend"))
}

/// 启动服务并阻塞（CLI `serve` 模式），Ctrl-C 优雅退出。
pub fn run_server_blocking(
    cfg: Config,
    conn: Arc<Mutex<Connection>>,
    read_conn: Arc<Mutex<Connection>>,
    frontend_dir: PathBuf,
    config_path: PathBuf,
    app_config_path: PathBuf,
    library_configured: bool,
    config_status: crate::config::ConfigStatus,
) -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        let ip: std::net::IpAddr = cfg
            .server
            .host
            .parse()
            .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        let listener = tokio::net::TcpListener::bind((ip, cfg.server.port)).await?;
        let local = listener.local_addr()?;
        println!("{} 服务已启动：http://{}/", crate::app::APP_NAME, local);
        crate::log::event(&cfg, "serve", &format!("started http://{}/", local));
        let app = build_router(cfg, conn, read_conn, frontend_dir, config_path, app_config_path, library_configured, config_status);
        axum::serve::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        Ok(())
    })
}

/// 在独立线程启动服务，并通过 channel 回传实际监听端口（GUI 模式用）。
pub fn spawn_server(
    port_tx: std::sync::mpsc::Sender<u16>,
    cfg: Config,
    conn: Arc<Mutex<Connection>>,
    read_conn: Arc<Mutex<Connection>>,
    frontend_dir: PathBuf,
    config_path: PathBuf,
    app_config_path: PathBuf,
    library_configured: bool,
    config_status: crate::config::ConfigStatus,
) {
    std::thread::spawn(move || {
        let runtime_start = std::time::Instant::now();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime 创建失败");
        rt.block_on(async move {
            let ip: std::net::IpAddr = cfg
                .server
                .host
                .parse()
                .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
            // 优先用配置端口；若被占用（例如上一次实例未退出）则回退到系统分配的空闲端口，避免 GUI 僵死。
            let bind_port = cfg.server.port;
            let listener = match tokio::net::TcpListener::bind((ip, bind_port)).await {
                Ok(l) => l,
                Err(_) => {
                    crate::log::write_to(
                        &cfg.log_path(),
                        "gui-serve",
                        &format!("port {} 被占用，回退到随机空闲端口", bind_port),
                    );
                    tokio::net::TcpListener::bind((ip, 0))
                        .await
                        .expect("端口绑定失败（含随机端口）")
                }
            };
            let local = listener.local_addr().expect("取本地地址失败");
            let _ = port_tx.send(local.port());
            crate::log::event(
                &cfg,
                "gui-serve",
                &format!("started http://{}/ bind_ms={}", local, runtime_start.elapsed().as_millis()),
            );
            let log_path = cfg.log_path();
            let router_start = std::time::Instant::now();
            let app = build_router(cfg, conn, read_conn, frontend_dir, config_path, app_config_path, library_configured, config_status);
            crate::log::write_to(
                &log_path,
                "gui-serve",
                &format!("build_router_ms={}", router_start.elapsed().as_millis()),
            );
            if let Err(e) = axum::serve::serve(listener, app).await {
                eprintln!("服务错误：{e}");
                crate::log::write_to(&log_path, "gui-serve", &format!("error: {e}"));
            }
        });
    });
}

fn build_router(
    cfg: Config,
    conn: Arc<Mutex<Connection>>,
    read_conn: Arc<Mutex<Connection>>,
    frontend_dir: PathBuf,
    config_path: PathBuf,
    app_config_path: PathBuf,
    library_configured: bool,
    config_status: crate::config::ConfigStatus,
) -> Router {
    // v0.24.0：拖入专用曲源固定 id，缺则补一条并就地落盘（不随内置 local_scan 走）。
    let mut cfg = cfg;
    ensure_drop_source(&mut cfg, &config_path);
    let last_encrypted_found = Arc::new(Mutex::new(Vec::<String>::new()));
    let import_progress = crate::progress::ProgressTracker::new();
    let eq_analysis = Arc::new(crate::eq_features::EqAnalysisQueue::default());
    let scan_cancel = Arc::new(AtomicBool::new(false));
    let library_epoch = Arc::new(AtomicU64::new(0));
    let config_write = Arc::new(TokioMutex::new(()));
    let inflight_tasks = Arc::new(AtomicUsize::new(0));
    let task_done = Arc::new(Notify::new());
    // v0.20.5 / v1.3.11：延后 show 兜底 + 启动后台重任务兜底。
    // 前端首帧就绪会 POST {action:"show"} 置 WINDOW_SHOWN 并触发全库扫描/回填/EQ 入队；
    // 若 3s 内未上报（JS 崩溃 / 初始化向导态 / 无前端的 CLI serve），自动 show 并触发兜底，
    // 避免窗口永久隐藏或扫描永不执行。CLI serve 未注册 sink 时调用空转，无副作用。
    let fallback_log_path = cfg.log_path();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        if !WINDOW_SHOWN.load(std::sync::atomic::Ordering::Acquire) {
            WINDOW_SHOWN.store(true, std::sync::atomic::Ordering::Release);
            crate::log::write_to(&fallback_log_path, "gui-boot", "window shown (3s fallback)");
            if let Some(sink) = WINDOW_CONTROL_SINK.get() {
                sink("show");
            }
        }
        trigger_deferred_boot_tasks();
    });
    let state = AppState {
        cfg: Arc::new(Mutex::new(cfg)),
        conn,
        read_conn,
        frontend_dir: frontend_dir.clone(),
        library_configured: Arc::new(Mutex::new(library_configured)),
        config_path: Arc::new(Mutex::new(config_path)),
        app_config_path: Arc::new(Mutex::new(app_config_path)),
        config_status: Arc::new(Mutex::new(config_status)),
        last_encrypted_found,
        import_progress,
        eq_analysis: eq_analysis.clone(),
        scan_cancel,
        library_epoch,
        config_write,
        inflight_tasks,
        task_done,
    };
    // v1.3.11：登记延后启动任务；首帧 show 或 3s 兜底时统一触发（只跑一次）。
    // 扫描 / 歌词回填 / EQ 缺特征入队串行执行，不与首屏 /api/tracks 抢机械硬盘磁头。
    let _ = DEFERRED_BOOT.set(Mutex::new(Some(DeferredBootTasks {
        cfg: state.cfg.lock().unwrap().clone(),
        encrypted_found: state.last_encrypted_found.clone(),
        tracker: state.import_progress.clone(),
        scan_cancel: state.scan_cancel.clone(),
        eq_state: state.clone(),
    })));
    // v1.1.5：让退出补存与 HTTP handler 共用同一份 cfg / read_conn（含切库后的新 cfg）。
    install_playstate_snapshot(state.cfg.clone(), state.read_conn.clone());
    // worker 仍在 build_router 内启动，保证当前播放曲插队补算与 reanalyze 等端点首帧即可用；
    // 全库 EQ 入队已挪到首帧后的延后链（见 run_post_boot_tasks）。
    spawn_eq_analysis_worker(state.clone());
    // v0.25.0：回收站 30 天自动清理——延时 60s 在后台静默执行，避开启动自动播放高峰。
    // 开关默认开启；只清理、不弹 toast（toast 由前端打开回收站时按结果决定）。
    let trash_boot_cfg = state.cfg.lock().unwrap().clone();
    let trash_boot_auto = state.cfg.lock().unwrap().ui.trash_auto_clean;
    if trash_boot_auto {
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let cfg = trash_boot_cfg.clone();
            let _ = tokio::task::spawn_blocking(move || crate::trash::auto_clean(&cfg)).await;
            // v1.0.0：GET 不再触发清理后，长驻进程需每日兜底。
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(24 * 3600)).await;
                let cfg = trash_boot_cfg.clone();
                let _ = tokio::task::spawn_blocking(move || crate::trash::auto_clean(&cfg)).await;
            }
        });
    }
    Router::new()
        .route("/api/tracks", get(tracks_handler))
        .route("/api/search/suggest", get(search_suggest_handler))
        .route("/api/favorites", get(favorites_handler))
        .route("/api/window/control", post(window_control_handler))
        .route("/api/tracks/:id/favorite", post(track_favorite_handler))
        .route("/api/tracks/:id/verify", post(track_verify_handler))
        .route("/api/tracks/:id/refresh", post(track_refresh_handler))
        .route("/api/tracks/:id/tags", get(track_tags_get_handler).post(track_tags_post_handler))
        .route("/api/tracks/delete", post(track_delete_handler))
        .route("/api/tracks/delete-batch", post(tracks_delete_batch_handler))
        .route("/api/tracks/blacklist", post(track_blacklist_handler))
        // v1.4.0 曲库级歌曲黑名单
        .route("/api/blacklist", get(blacklist_list_handler).post(blacklist_add_handler))
        .route("/api/blacklist/remove", post(blacklist_remove_handler))
        .route("/api/blacklist/clear", post(blacklist_clear_handler))
        .route("/api/tracks/reveal", post(track_reveal_handler))
        .route("/api/tracks/export", post(tracks_export_handler))
        // v1.6.15：导出确认弹窗即时校验目标目录（只读，复用 validate_export_dir）
        .route("/api/tracks/export/validate-dir", post(tracks_export_validate_dir_handler))
        // v1.8.0：导出转码兼容性预检（只读；选定目标格式即调用，标叹号/禁用确认）
        .route("/api/tracks/export/preflight", post(tracks_export_preflight_handler))
        // v0.25.0 歌曲回收站
        .route("/api/trash", get(trash_list_handler))
        .route("/api/trash/auto-clean", post(trash_auto_clean_handler))
        .route("/api/trash/restore", post(trash_restore_handler))
        .route("/api/trash/delete-forever", post(trash_delete_forever_handler))
        .route("/api/trash/empty", post(trash_empty_handler))
        .route("/api/trash/preview/:id", get(trash_preview_handler))
        .route("/api/trash/cover/:id", get(trash_cover_handler))
        .route("/api/track/:id", get(track_handler))
        .route("/api/lyrics/:id", get(lyrics_handler))
        .route("/api/audio/:id", get(audio_handler))
        .route("/api/cover/:id", get(cover_handler))
        .route("/api/scan", post(scan_handler))
        // FR-22 重复文件挂起与批量对比决策（W15 角标 / W4 全部未决组一次展示）
        .route("/api/duplicates", get(duplicates_handler))
        .route("/api/duplicates/decide", post(duplicates_decide_handler))
        .route("/api/duplicates/preview/:id", get(duplicates_preview_handler))
        .route("/api/duplicates/history/clear", post(duplicates_history_clear_handler))
        .route("/api/pick-library-directory", post(pick_library_directory_handler))
        .route("/api/library-directory", post(library_directory_handler))
        .route("/api/library-history/remove", post(library_history_remove_handler))
        .route("/api/library-name", post(library_name_handler))
        .route("/api/pick-folder", post(pick_folder_handler))
        // v1.8.16：歌单文件选择（原生对话框，限 TXT / M3U / JSON / CSV，供新建弹窗「导入 TXT」使用）。
        .route("/api/pick-playlist-file", post(pick_playlist_file_handler))
        // v1.8.11：导出完成态「打开文件夹」（校验绝对路径且目录存在后交给系统文件管理器）。
        .route("/api/open-folder", post(open_folder_handler))
        .route("/api/encrypted/organize", post(encrypted_organize_handler))
        // 插件（L1 伪插件：当前仅自定义插件一项）
        .route("/api/plugins", get(plugins_list_handler))
        .route("/api/plugins/install", post(plugin_install_handler))
        .route("/api/plugins/open-dir", post(plugin_open_dir_handler))
        .route("/api/plugins/toggle", post(plugin_toggle_handler))
        .route("/api/reorganize", post(reorganize_handler))
        .route("/api/columns", get(columns_get_handler).post(columns_post_handler))
        .route("/api/ui-prefs", get(ui_prefs_get_handler).post(ui_prefs_post_handler))
        .route("/api/import-prefs", get(import_prefs_get_handler).post(import_prefs_post_handler))
        .route("/api/playback-prefs", get(playback_prefs_get_handler).post(playback_prefs_post_handler))
        .route("/api/update-prefs", get(update_prefs_get_handler).post(update_prefs_post_handler))
        .route("/api/window-prefs", get(window_prefs_get_handler).post(window_prefs_post_handler))
        .route("/api/import", post(import_handler))
        .route("/api/import-files", post(import_files_handler))
        .route("/api/import-netease", post(import_netease_handler))
        .route("/api/import-progress", get(import_progress_handler))
        .route("/api/import-cancel", post(import_cancel_handler))
        .route("/api/import-pause", post(import_pause_handler))
        .route("/api/import-resume", post(import_resume_handler))
        .route("/api/netease/library-dir", post(netease_library_dir_handler))
        // 曲源管理（曲库级 [[sources]]（随库切换，存 <库>/.mt/config.toml））：全部静态段必须先于动态段 /:id 注册，
        // 否则 /probe /groups /tracks 会被吞成 :id（axum 路由冲突）。
        .route("/api/sources", get(sources_get_handler).post(sources_create_handler))
        .route("/api/sources/probe", post(sources_probe_handler))
        .route("/api/sources/groups", get(sources_groups_handler))
        .route("/api/sources/tracks", get(sources_tracks_handler))
        .route("/api/sources/:id", put(sources_update_handler).delete(sources_delete_handler))
        .route("/api/sources/:id/import", post(sources_import_handler))
        .route("/api/playlists", get(playlists_handler).post(playlist_create_handler))
        .route("/api/playlists/:id", delete(playlist_delete_handler))
        .route("/api/playlists/:id/rename", post(playlist_rename_handler))
        .route("/api/playlists/:id/replace", post(playlist_replace_handler))
        .route("/api/playlists/:id/duplicate", post(playlist_duplicate_handler))
        .route("/api/playlists/:id/tracks", get(playlist_tracks_handler))
        .route("/api/playlists/:id/add", post(playlist_add_handler))
        .route("/api/playlists/:id/remove", post(playlist_remove_handler))
        .route("/api/playlists/:id/move", post(playlist_move_handler))
        .route("/api/playlists/:id/export", post(playlist_export_handler))
        .route("/api/playlist-import", post(playlist_import_handler))
        .route("/api/albums", get(albums_handler))
        .route("/api/albums/tracks", get(album_tracks_handler))
        .route("/api/artists", get(artists_handler))
        .route("/api/artists/tracks", get(artist_tracks_handler))
        .route("/api/status", get(status_handler))
        // v0.19.0：音频特征分析（独立状态，不占用导入进度浮窗）。
        .route("/api/eq-features/:local_id", get(eq_feature_handler))
        .route("/api/eq-analysis/status", get(eq_analysis_status_handler))
        .route("/api/eq-analysis/priority", post(eq_analysis_priority_handler))
        .route("/api/eq-analysis/reanalyze", post(eq_analysis_reanalyze_handler))
        .route("/api/eq-analysis/reanalyze-track", post(eq_analysis_reanalyze_track_handler))
        // FR-30：远程版本检测成功后写一行本地诊断日志（仅版本号，前端失败路径不发请求）。
        .route("/api/update-check/log", post(update_check_log_handler))
        .route("/api/playstate", get(playstate_get_handler).post(playstate_post_handler))
        .route("/api/playstate-position", post(playstate_position_handler))
        .route("/api/focus", get(focus_handler))
        .route("/api/tray/state", post(tray_state_handler))
        .route("/api/about", get(about_handler))
        .route("/api/appearance/titlebar", post(titlebar_color_handler))
        // 入口 HTML 由服务端注入首屏外观（权威源 = kqk-app.toml [ui]），
        // 其余静态资源仍交给 ServeDir。放在 with_state 之前以便读取 AppState。
        .route("/", get(index_handler))
        .route("/index.html", get(index_handler))
        .with_state(state)
        .fallback_service(ServeDir::new(frontend_dir))
}

/// 入口 HTML：把 app 级 `[ui]` 段的已保存外观内联进 `<head>`，让首帧就按用户主题渲染。
///
/// 背景：GUI 服务端口是动态的（端口占用时回退随机端口），而 `localStorage` 按 origin
/// 隔离（含端口），端口一变前端缓存就失效；若等 body 末尾的 `app.js` 或异步
/// `/api/status` 再应用外观，会先画出一帧 `styles.css` 的默认浅色（可见闪烁）。
///
/// 兼容：旧版 `dist/frontend/index.html` 没有占位符时原样返回，前端自然回退到
/// `localStorage` 缓存，不会因 build.rs 未同步而报错。
/// 注入值只做 JSON 序列化并把 `<` / `>` / `&` 转成 Unicode 转义，配置字符串无法提前闭合脚本块。
/// v1.3.11：首页 HTML 模板按 (路径, mtime) 缓存，避免每次刷新都读盘。
static INDEX_HTML_CACHE: OnceLock<Mutex<Option<(PathBuf, std::time::SystemTime, String)>>> =
    OnceLock::new();

async fn index_handler(State(st): State<AppState>) -> Response {
    let path = st.frontend_dir.join("index.html");
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let cache = INDEX_HTML_CACHE.get_or_init(|| Mutex::new(None));
    let html = {
        let hit = cache
            .lock()
            .ok()
            .and_then(|g| match (g.as_ref(), mtime) {
                (Some((p, mt, s)), Some(now)) if p == &path && *mt == now => Some(s.clone()),
                _ => None,
            });
        if let Some(s) = hit {
            s
        } else {
            let Ok(s) = std::fs::read_to_string(&path) else {
                return (StatusCode::NOT_FOUND, "index.html not found").into_response();
            };
            if let (Ok(mut g), Some(now)) = (cache.lock(), mtime) {
                *g = Some((path.clone(), now, s.clone()));
            }
            s
        }
    };
    const MARKER: &str = "<!--KQK_BOOT_APPEARANCE-->";
    let html = if html.contains(MARKER) {
        let ui = st.cfg.lock().unwrap().ui.clone();
        let json = serde_json::to_string(&appearance_json(&ui)).unwrap_or_else(|_| "{}".to_string());
        let json = escape_for_inline_script(&json);
        html.replace(
            MARKER,
            &format!("<script>window.__KQK_BOOT_APPEARANCE__={json};</script>"),
        )
    } else {
        html
    };
    let mut headers = HeaderMap::new();
    // 主题变更后刷新不能拿到浏览器缓存的旧 HTML。
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    (headers, Html(html)).into_response()
}

/// 把 JSON 字面量中可能提前闭合 `<script>` 的字符转成 Unicode 转义。
/// 配置值来自用户可编辑的 TOML，不能假设它不含 HTML 元字符。
fn escape_for_inline_script(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

#[cfg(test)]
mod boot_appearance_tests {
    use super::{escape_for_inline_script, find_source_by_path, source_path_key};
    use crate::config::SourceEntry;

    #[test]
    fn source_path_key_normalizes_separator_case_and_trailing_slash() {
        assert_eq!(source_path_key(r"E:\CloudMusic"), source_path_key("e:/cloudmusic/"));
        assert_ne!(source_path_key(r"E:\CloudMusic"), source_path_key(r"E:\CloudMusic2"));
    }

    #[test]
    fn find_source_by_path_matches_normalized_path() {
        let mk = |id: &str, path: &str| SourceEntry {
            id: id.into(), name: "CloudMusic".into(), path: path.into(),
            protected_source: true, mode: "copy".into(), enabled: true, watch: false,
        };
        let list = vec![mk("src-a", r"E:\CloudMusic"), mk("src-b", r"D:\Other")];
        assert_eq!(find_source_by_path(&list, "e:/cloudmusic/").unwrap().id, "src-a");
        assert!(find_source_by_path(&list, r"F:\CloudMusic").is_none());
    }

    #[test]
    fn script_terminator_is_escaped() {
        let s = escape_for_inline_script(r#"{"accent":"</script><script>alert(1)</script>&"}"#);
        assert!(!s.contains("</script>"), "不得出现可提前闭合脚本块的字面量");
        assert!(!s.contains("<script>"));
        assert!(s.contains("\\u0026"), "& 也应转义");
    }

    #[test]
    fn normal_json_is_unchanged() {
        let s = r##"{"theme":"dark","accent":"#7e57c2","saved":true}"##;
        assert_eq!(escape_for_inline_script(s), s);
    }

    #[test]
    fn eq_ids_from_outcomes_only_new_or_upgraded() {
        use crate::import::FileOutcome;
        let mk = |status: &str, id: Option<i64>| FileOutcome {
            fname: "x".into(), status: status.into(), local_id: id, reason: String::new(),
        };
        // 全跳过（拖入库内已有歌曲）→ 零 EQ 排队，不扫全库。
        assert!(super::eq_ids_from_outcomes(&[mk("skipped", Some(1)), mk("lower", Some(2))]).is_empty());
        // 只取新入库 / 升级 / 恢复的 local_id；挂起 / 失败 / 无 id 一律不算。
        let ids = super::eq_ids_from_outcomes(&[
            mk("imported", Some(10)), mk("upgraded", Some(11)), mk("restored", Some(12)),
            mk("skipped", Some(13)), mk("failed", Some(14)), mk("imported", None),
        ]);
        assert_eq!(ids, vec![10, 11, 12]);
    }

    /// v1.8.6：顶部「安装插件」按所选文件名自动识别插件类型。
    #[test]
    fn detect_plugin_id_by_file_name() {
        use super::detect_plugin_id_for_path;
        use std::path::Path;
        #[cfg(windows)]
        let ffmpeg = r"C:\tools\ffmpeg.exe";
        #[cfg(not(windows))]
        let ffmpeg = "/usr/local/bin/ffmpeg";
        assert_eq!(detect_plugin_id_for_path(Path::new(ffmpeg)), Some("transcode"));
        for name in ["ncmdump.exe", "ncmdump", "ncmpy.exe", "ncmpy", "NCMDump.EXE"] {
            let p = format!("/tmp/plugin/{name}");
            assert_eq!(detect_plugin_id_for_path(Path::new(&p)), Some("ncm"), "{name} 应识别为 NCM 插件");
        }
        assert_eq!(detect_plugin_id_for_path(Path::new("/tmp/random.exe")), None);
        assert_eq!(detect_plugin_id_for_path(Path::new("")), None);
    }
}

/// 单实例：第二个 GUI 进程请求「已有实例」把主窗口带回前台。
///
/// 复用 `restore_focus_after_dialog()`（原生对话框焦点恢复的 sink）——两者动作相同：
/// 由 GUI 壳调 `native_titlebar::refocus()` 执行 `SetForegroundWindow` / `SetFocus`。
/// CLI `serve` 未注册 sink 时为空操作，端点仍返回 ok，便于端到端冒烟。
/// 只监听 127.0.0.1 且无状态变更，GET 无副作用风险。
async fn focus_handler() -> Response {
    // 交互增强 b 级：隐藏态二次启动必须先把窗口显示出来再置前（否则 SetForegroundWindow 对隐藏窗口无效）。
    if let Some(sink) = FOCUS_WINDOW_SINK.get() {
        sink();
    }
    restore_focus_after_dialog();
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

/// 前端在播放状态变化（play / pause / ended / loadedmetadata / 选中曲目）时推送托盘状态。
/// 字段语义见 `TrayState`；事件驱动、零轮询。Rust 侧经 `TRAY_STATE_SINK` 更新托盘菜单项文案。
async fn tray_state_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let locale = crate::app::effective_locale(&st.cfg.lock().unwrap().ui.language).to_string();
    let state = TrayState {
        title: body.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        artist: body.get("artist").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        playing: body.get("playing").and_then(|v| v.as_bool()).unwrap_or(false),
        muted: body.get("muted").and_then(|v| v.as_bool()).unwrap_or(false),
        has_track: body.get("has_track").and_then(|v| v.as_bool()).unwrap_or(false),
        locale,
    };
    notify_tray_state(state);
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

// ---------- v0.19.0 音频特征后台分析（独立队列，不复用导入进度） ----------
// v0.21.32 分析/套用解耦：`auto_analyze_features` 配置键保留兼容但不再参与判定——
// 「按曲风自动套用」即同时代表「允许后台自动分析」（用户口径：开智能均衡器 =
// 按特征码套用 + 后台为缺特征歌曲生成特征码）。旧配置 false + 曲风自动开 → 视为启用。

fn eq_analysis_enabled(cfg: &Config) -> bool {
    cfg.playback.eq.auto_by_genre
}

/// 枚举需要分析的曲目；已有特征文件或失败标记的计为 skipped，绝不为不同清晰度重复入队。
fn build_eq_jobs(st: &AppState, only_identity: Option<&str>) -> (Vec<crate::eq_features::EqAnalysisJob>, u32) {
    let cfg = st.cfg.lock().unwrap().clone();
    let root = cfg.paths.download_root.clone();
    let tracks = {
        let conn = st.read_conn.lock().unwrap();
        crate::db::list_tracks_minimal(&conn).unwrap_or_default()
    };
    // v1.3.11：1 次目录枚举替代每首 2 次 .bin/.failed stat；可访问性由 DB unavailable 门控。
    let (known_features, known_failures) = crate::eq_features::feature_index(&root);
    let mut jobs = Vec::new();
    let mut skipped = 0u32;
    for t in tracks {
        let artist = t.artist.as_deref().unwrap_or("");
        let identity = crate::eq_features::identity_hash(artist, &t.name, t.duration_ms);
        if let Some(only) = only_identity {
            if identity != only {
                continue;
            }
        }
        if known_features.contains(&identity) || known_failures.contains(&identity) {
            skipped += 1;
            continue;
        }
        let path = std::path::PathBuf::from(&t.file_path);
        jobs.push(crate::eq_features::EqAnalysisJob {
            identity,
            file_path: path,
            duration_secs: t.duration_ms.map(|ms| (ms.max(0) / 1000) as u64),
            display: format!("{} - {}", artist, t.name),
            format_hint: t.format.clone(),
        });
    }
    (jobs, skipped)
}

/// v0.24.2：从逐条结果中提取「需要排 EQ」的 local_id——只有新入库 / 升级 / 恢复算，
/// 跳过 / 低质 / 同源 / 挂起 / 失败 / 加密跳过一律不算。纯函数，便于单测。
fn eq_ids_from_outcomes(outcomes: &[crate::import::FileOutcome]) -> Vec<i64> {
    outcomes
        .iter()
        .filter(|o| matches!(o.status.as_str(), "imported" | "upgraded" | "restored"))
        .filter_map(|o| o.local_id)
        .collect()
}

/// v0.24.2：只为本次导入新入库 / 升级的曲目排 EQ，不做全库扫描。
/// 拖入等场景常是「全部跳过」，此时零 EQ 排队；从 outcome 的 local_id 直接查单曲构造 job。
fn enqueue_eq_for_import(st: &AppState, outcomes: &[crate::import::FileOutcome]) {
    if !*st.library_configured.lock().unwrap() {
        return;
    }
    let cfg = st.cfg.lock().unwrap().clone();
    if !eq_analysis_enabled(&cfg) {
        return;
    }
    let root = cfg.paths.download_root.clone();
    let (known_features, known_failures) = crate::eq_features::feature_index(&root);
    let ids = eq_ids_from_outcomes(outcomes);
    if ids.is_empty() {
        return;
    }
    let mut jobs = Vec::new();
    {
        let conn = st.read_conn.lock().unwrap();
        for id in ids {
            let Ok(Some(t)) = db::get_track_by_local_id(&conn, id) else { continue };
            let path = std::path::PathBuf::from(&t.file_path);
            if !path.is_file() {
                continue;
            }
            let artist = t.artist.as_deref().unwrap_or("");
            let identity = crate::eq_features::identity_hash(artist, &t.name, t.duration_ms);
            if known_features.contains(&identity) || known_failures.contains(&identity) {
                continue;
            }
            jobs.push(crate::eq_features::EqAnalysisJob {
                identity,
                file_path: path,
                duration_secs: t.duration_ms.map(|ms| (ms.max(0) / 1000) as u64),
                display: format!("{} - {}", artist, t.name),
                format_hint: t.format.clone(),
            });
        }
    }
    if !jobs.is_empty() {
        st.eq_analysis.enqueue(jobs, false);
    }
}

fn enqueue_missing_eq_features(st: &AppState, priority_identity: Option<&str>) {
    if !*st.library_configured.lock().unwrap() {
        return;
    }
    let cfg = st.cfg.lock().unwrap().clone();
    if !eq_analysis_enabled(&cfg) {
        return;
    }
    let (jobs, skipped) = build_eq_jobs(st, priority_identity);
    st.eq_analysis.set_skipped(skipped);
    if !jobs.is_empty() {
        st.eq_analysis.enqueue(jobs, priority_identity.is_some());
    }
}

enum EqAnalysisWorkerOutcome {
    Done,
    Failed(String),
    Stale,
}

fn spawn_eq_analysis_worker(st: AppState) {
    tokio::spawn(async move {
        loop {
            let Some((job, generation)) = st.eq_analysis.begin() else {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                continue;
            };
            let cfg = st.cfg.lock().unwrap().clone();
            let root = cfg.paths.download_root.clone();
            let queue = st.eq_analysis.clone();
            let identity = job.identity.clone();
            let short = identity.chars().take(8).collect::<String>();
            let write_queue = queue.clone();
            let result = tokio::task::spawn_blocking(move || {
                if !write_queue.is_current(generation) {
                    return EqAnalysisWorkerOutcome::Stale;
                }
                match crate::eq_features::analyze_representative_segments(
                    &job.file_path,
                    job.duration_secs,
                    job.format_hint.as_deref(),
                ) {
                    Ok(feature) => {
                        // v1.0.0：写文件前复核代次——切库/reset 发生在分析途中时丢弃结果，
                        // 不把旧库的 EQ 特征写进磁盘（旧检查只在进入 blocking 时做了一次）。
                        if !write_queue.is_current(generation) {
                            return EqAnalysisWorkerOutcome::Stale;
                        }
                        match crate::eq_features::write_feature(&root, &job.identity, &feature) {
                            Ok(()) => EqAnalysisWorkerOutcome::Done,
                            Err(e) => EqAnalysisWorkerOutcome::Failed(e.to_string()),
                        }
                    }
                    Err(e) => {
                        if write_queue.is_current(generation) {
                            crate::eq_features::write_failure(&root, &job.identity, &e.to_string());
                        }
                        EqAnalysisWorkerOutcome::Failed(e.to_string())
                    }
                }
            })
            .await;
            match result {
                Ok(EqAnalysisWorkerOutcome::Done) => {
                    queue.finish(true, generation);
                    crate::log::event(&cfg, "eq-feature", &format!("done {short}"));
                }
                Ok(EqAnalysisWorkerOutcome::Failed(e)) => {
                    queue.finish(false, generation);
                    crate::log::event(&cfg, "eq-feature", &format!("failed {short}: {e}"));
                }
                Ok(EqAnalysisWorkerOutcome::Stale) => {
                    crate::log::event(&cfg, "eq-feature", &format!("stale {short}"));
                }
                Err(e) => {
                    queue.finish(false, generation);
                    crate::log::event(&cfg, "eq-feature", &format!("panic {short}: {e}"));
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        }
    });
}

/// 播放时查表：按 local_id 读特征文件，返回 10 段 gains；缺失返回 ok=false 由前端走兜底。
async fn eq_feature_handler(
    State(st): State<AppState>,
    axum::extract::Path(local_id): axum::extract::Path<i64>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let root = cfg.paths.download_root.clone();
    let track = {
        let conn = st.read_conn.lock().unwrap();
        crate::db::get_track_by_local_id(&conn, local_id).ok().flatten()
    };
    let Some(track) = track else {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "not_found" })).into_response();
    };
    let identity = crate::eq_features::identity_hash(
        track.artist.as_deref().unwrap_or(""),
        &track.name,
        track.duration_ms,
    );
    match crate::eq_features::read_feature(&root, &identity) {
        Ok(feature) => axum::Json(serde_json::json!({
            "ok": true,
            "identity": identity,
            "gains": crate::eq_features::gains_from_feature(&feature),
            "variation": feature.variation
        }))
        .into_response(),
        Err(_) => axum::Json(serde_json::json!({ "ok": false, "reason": "missing" })).into_response(),
    }
}

async fn eq_analysis_status_handler(State(st): State<AppState>) -> Response {
    axum::Json(st.eq_analysis.status()).into_response()
}

#[derive(Deserialize)]
struct EqAnalysisPriorityRequest {
    local_id: i64,
}

/// 播放时发现缺特征：先按曲风兜底开播，再把该曲插到分析队首。
async fn eq_analysis_priority_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<EqAnalysisPriorityRequest>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    if !eq_analysis_enabled(&cfg) {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "disabled" })).into_response();
    }
    let identity = {
        let conn = st.read_conn.lock().unwrap();
        crate::db::get_track_by_local_id(&conn, body.local_id)
            .ok()
            .flatten()
            .map(|t| crate::eq_features::identity_hash(t.artist.as_deref().unwrap_or(""), &t.name, t.duration_ms))
    };
    let Some(identity) = identity else {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "not_found" })).into_response();
    };
    enqueue_missing_eq_features(&st, Some(&identity));
    axum::Json(serde_json::json!({ "ok": true, "status": st.eq_analysis.status() })).into_response()
}

/// 「重新分析全部」：清掉特征与失败标记后重跑，用于文件替换或怀疑特征过期。
async fn eq_analysis_reanalyze_handler(State(st): State<AppState>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    if !eq_analysis_enabled(&cfg) {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "disabled" })).into_response();
    }
    let dir = cfg.paths.download_root.join(".mt").join("eq-features");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()).map_or(false, |e| e == "bin" || e == "failed") {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    crate::eq_features::invalidate_feature_cache();
    let (jobs, _) = build_eq_jobs(&st, None);
    st.eq_analysis.reset(jobs);
    crate::log::event(&cfg, "eq-feature", "reanalyze all requested");
    axum::Json(serde_json::json!({ "ok": true, "status": st.eq_analysis.status() })).into_response()
}

/// v0.21.32 单曲「重建歌曲特征」（右键菜单入口）：
/// 删除该曲旧特征/失败标记后插队重析。与自动套用开关解耦——即使关着也照常重建，
/// 特征落盘供下次开启时立即生效；仅要求曲库已配置。
async fn eq_analysis_reanalyze_track_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<EqAnalysisPriorityRequest>,
) -> Response {
    if !*st.library_configured.lock().unwrap() {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "no_library" })).into_response();
    }
    let cfg = st.cfg.lock().unwrap().clone();
    let identity = {
        let conn = st.read_conn.lock().unwrap();
        crate::db::get_track_by_local_id(&conn, body.local_id)
            .ok()
            .flatten()
            .map(|t| crate::eq_features::identity_hash(t.artist.as_deref().unwrap_or(""), &t.name, t.duration_ms))
    };
    let Some(identity) = identity else {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "not_found" })).into_response();
    };
    // 删除该曲旧特征与失败标记（强制重建，不等 worker 判 skipped）。
    let dir = cfg.paths.download_root.join(".mt").join("eq-features");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_stem().and_then(|s| s.to_str()) == Some(identity.as_str())
                && path.extension().and_then(|e| e.to_str()).map_or(false, |e| e == "bin" || e == "failed")
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    let (jobs, _) = build_eq_jobs(&st, Some(&identity));
    if jobs.is_empty() {
        return axum::Json(serde_json::json!({ "ok": false, "reason": "no_job" })).into_response();
    }
    // v1.0.0：强制重建——目标曲正在分析时也入队重跑（普通补算仍保留 current 跳过）。
    st.eq_analysis.enqueue_force(jobs);
    crate::log::event(&cfg, "eq-feature", &format!("reanalyze track {} requested", body.local_id));
    axum::Json(serde_json::json!({ "ok": true, "status": st.eq_analysis.status() })).into_response()
}

async fn status_handler(State(st): State<AppState>) -> Response {
    let library_configured = *st.library_configured.lock().unwrap();
    let loose_encrypted = st.last_encrypted_found.lock().unwrap().clone();
    let cfg_guard = st.cfg.lock().unwrap();
    let library_dir = cfg_guard.paths.download_root.to_string_lossy().to_string();
    let file_scheme = cfg_guard.library.file_scheme.clone();
    let library_name = cfg_guard.library.name.clone();
    // NCM 开关 = tool_ready()（插件启用且工具文件存在才自动转换）。
    let ncm_ready = cfg_guard.converter.tool_ready();
    let ncm_enabled = cfg_guard.converter.enabled;
    let ncm_tool = cfg_guard.converter.tool_path.to_string_lossy().to_string();
    let min_size_kb = cfg_guard.import.min_size_kb;
    let min_duration_sec = cfg_guard.import.min_duration_sec;
    let auto_update_sources_on_start = cfg_guard.import.auto_update_sources_on_start;
    let fast_scan = cfg_guard.import.fast_scan;
    let track_columns = cfg_guard.ui.track_columns.clone();
    let track_columns_saved = cfg_guard.ui.track_columns_saved;
    // 歌曲列表列宽占比（%）。布局风格字段已于 v0.21.3 删除。
    let column_widths = cfg_guard.ui.widths_map();
    let trash_column_widths = cfg_guard.ui.trash_widths_map();
    let auto_playlist_count = cfg_guard.ui.auto_playlist_count;
    // FR-24：侧栏宽度 / 收缩态 / 播放器音量（app 级 [ui]，不随曲库切换）。
    let sidebar_width = cfg_guard.ui.sidebar_width;
    let group_width = cfg_guard.ui.group_width;
    let sidebar_collapsed = cfg_guard.ui.sidebar_collapsed;
    let group_collapsed = cfg_guard.ui.group_collapsed;
    // v1.1.2：左侧栏「分类浏览」分组展开态（app 级 [ui]）。
    let browse_group_expanded = cfg_guard.ui.browse_group_expanded;
    let volume = cfg_guard.ui.volume;
    let muted = cfg_guard.ui.muted;
    // v0.18.0：均衡器偏好由 [playback].eq 权威给出，启动回显供前端还原面板。
    let eq = cfg_guard.playback.eq.clone();
    // v0.18.10：启动自动播放开关（app 级 [playback]，默认关）。
    let auto_play_on_start = cfg_guard.playback.auto_play_on_start;
    // v1.2.12：播放模式应用级偏好（清空队列 / 重启不重置）。
    let play_mode = cfg_guard.playback.play_mode.clone();
    // v1.7.1：界面语言档位（前端 refreshStatus() 据此回显 #ap-language-seg）。
    let language = cfg_guard.ui.language.clone();
    // v1.7.9：搜索历史 / 最近导出目录（[ui]，随 /api/status 在启动时读回，不依赖随机端口 localStorage）。
    let search_history = cfg_guard.ui.search_history.clone();
    let last_export_dir = cfg_guard.ui.last_export_dir.clone();
    // FR-30：联网总闸 / 版本检测（默认全关；前端 refreshStatus() 据此决定是否发起唯一一次外部 GET）。
    let network_enabled = cfg_guard.ui.network_enabled;
    let update_check_enabled = cfg_guard.ui.update_check_enabled;
    let update_source = cfg_guard.ui.update_source.clone();
    let update_check_interval = cfg_guard.ui.update_check_interval.clone();
    // 外观 / 主题方案（配置文件为准；自定义皮肤图片本体不入配置，由前端 localStorage 兜底）。
    let appearance = serde_json::json!({
        "theme": cfg_guard.ui.theme,
        "accent": cfg_guard.ui.accent,
        "skin_type": cfg_guard.ui.skin_type,
        "skin_preset": cfg_guard.ui.skin_preset,
        "skin_accent": cfg_guard.ui.skin_accent,
        "saved": cfg_guard.ui.appearance_saved,
        "layout_skin": cfg_guard.ui.layout_skin,
        "lyrics_opacity": cfg_guard.ui.lyrics_opacity,
        "skin_blur": cfg_guard.ui.skin_blur,
        "visual_theme": cfg_guard.ui.visual_theme,
    });
    // 本地网易云曲库目录（导入源）：空 = 未设置。
    let netease_library_dir = cfg_guard.netease.library_dir.to_string_lossy().to_string();
    // FR-22 W15：角标只读当前曲库的未决组数（换库不汇总、不自动清理）。
    let pending_duplicates = duplicates::pending_count(&cfg_guard);
    let pending_duplicates_dir = duplicates::pending_dir(&cfg_guard)
        .to_string_lossy()
        .to_string();
    // v0.19.7：最近曲库仅下发仍然存在的库，避免点选后报错；当前库也在列表里（前端标记）。
    let current_dir = cfg_guard.paths.download_root.clone();
    let recent_libraries: Vec<serde_json::Value> = cfg_guard
        .recent_libraries
        .iter()
        .filter(|e| e.path.is_dir() && config::library_config_path(&e.path).is_file())
        .map(|e| {
            serde_json::json!({
                "path": e.path.to_string_lossy(),
                "name": if e.name.trim().is_empty() { config::library_display_name(&e.path) } else { e.name.clone() },
                "last_used": e.last_used,
                "current": e.path == current_dir,
            })
        })
        .collect();
    drop(cfg_guard);
    // v1.6.5：曲库全量不可访问数（前端据此决定「仅看不可访问」入口是否出现）。
    let unavailable_count = {
        let c = st.read_conn.lock().unwrap();
        db::count_unavailable(&c).unwrap_or(0)
    };
    // 配置文件版本状态（生成版本 / 最低兼容版本 / 兼容判定 / 冲突原因）。
    let cs = st.config_status.lock().unwrap().clone();
    axum::Json(
        serde_json::json!({
            "tray_available": TRAY_AVAILABLE_STATUS.get().copied().unwrap_or(false),
            "maximized": WINDOW_MAXIMIZED.load(Ordering::Relaxed),
            "library_configured": library_configured,
            "library_dir": library_dir,
            "library_name": library_name,
            "recent_libraries": recent_libraries,
            "netease_library_dir": netease_library_dir,
            "file_scheme": file_scheme,
            "ncm_ready": ncm_ready,
            "converter_ready": ncm_ready,
            "ncm_enabled": ncm_enabled,
            "plugin_enabled": ncm_enabled,
            "ncm_tool": ncm_tool,
            "plugin_tool": ncm_tool,
            "loose_ncm": loose_encrypted,
            "loose_encrypted": loose_encrypted,
            "pending_duplicates": pending_duplicates,
            "unavailable_count": unavailable_count,
            "pending_duplicates_dir": pending_duplicates_dir,
            "track_columns": track_columns,
            "track_columns_saved": track_columns_saved,
            "min_size_kb": min_size_kb,
            "min_duration_sec": min_duration_sec,
            "auto_update_sources_on_start": auto_update_sources_on_start,
            "fast_scan": fast_scan,
            "column_widths": column_widths,
            "trash_column_widths": trash_column_widths,
            "appearance": appearance,
            "language": language,
            "search_history": search_history,
            "last_export_dir": last_export_dir,
            "auto_playlist_count": auto_playlist_count,
            "sidebar_width": sidebar_width,
            "group_width": group_width,
            "sidebar_collapsed": sidebar_collapsed,
            "group_collapsed": group_collapsed,
            "browse_group_expanded": browse_group_expanded,
            "volume": volume,
            "muted": muted,
            "eq": eq,
            "auto_play_on_start": auto_play_on_start,
            "play_mode": play_mode,
            "network_enabled": network_enabled,
            "update_check_enabled": update_check_enabled,
            "update_source": update_source,
            "update_check_interval": update_check_interval,
            "app_version": app::APP_VERSION,
            "min_compatible_version": app::MIN_COMPATIBLE_VERSION,
            "config_version": cs.app_config_version,
            "config_min_compatible_version": cs.app_min_compatible_version,
            "config_compat": cs.app_compat,
            "config_conflict_reason": cs.app_conflict_reason,
            "library_config_version": cs.library_config_version,
            "library_config_min_compatible_version": cs.library_min_compatible_version,
            "library_config_compat": cs.library_compat,
            "library_config_conflict_reason": cs.library_conflict_reason
        }),
    )
    .into_response()
}

/// 读取播放状态（跨重启恢复队列与位置）。失效 id → 后端返回 `state: null`，前端按「无队列」处理。
/// v1.1.6 B 路：播放期内存上报当前位置（不落盘），退出时由 save_position_snapshot 补写。
async fn playstate_position_handler(axum::Json(body): axum::Json<serde_json::Value>) -> Response {
    let ms = body.get("positionMs").and_then(|v| v.as_u64()).unwrap_or(0);
    set_exit_position_ms(ms);
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

async fn playstate_get_handler(State(st): State<AppState>) -> Response {
    // v0.18.5：配置在 async 侧 clone 后即释放 guard，且校验只读 → 走 WAL 读连接。
    // 旧写法在 blocking 线程持 cfg 等写库锁，导入整批持锁时会拖住所有同步等 cfg 的 handler。
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.read_conn.clone();
    let state = blocking(move || crate::playstate::load(&cfg, &conn.lock().unwrap())).await;
    axum::Json(serde_json::json!({ "ok": true, "state": state })).into_response()
}

/// 写入播放状态；`{"clear": true}` 表示清空队列并删除状态文件。
/// 保存前逐个校验 queue 里的 local_id 仍在 download_records（DB 是唯一权威源）。
async fn playstate_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    if body.get("clear").and_then(|v| v.as_bool()) == Some(true) {
        let cfg = st.cfg.lock().unwrap().clone();
        let epoch_arc = st.library_epoch.clone();
        let expected_epoch = epoch_arc.load(Ordering::Acquire);
        let res = blocking(move || {
            guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不写播放态
            crate::playstate::clear(&cfg)
        }).await;
        return match res {
            Ok(()) => axum::Json(serde_json::json!({ "ok": true })).into_response(),
            Err(e) => err_json(&format!("清空播放状态失败：{e}")),
        };
    }
    // v0.18.5：同上——cfg 先 clone 再进 blocking，校验走 WAL 读连接；
    // 点随机 / 循环触发的 savePlaystate 不再持 cfg 等导入的写库锁。
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.read_conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不写播放态
        crate::playstate::save(&cfg, &conn.lock().unwrap(), &body)
    }).await;
    match res {
        Ok(()) => axum::Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_json(&format!("保存播放状态失败：{e}")),
    }
}

// ---------- 播放列表导入导出（FR-20，格式方案 A）----------

#[derive(Deserialize)]
struct PlaylistExportReq {
    dir: String,
}

/// 导出**单个列表的全量**（绝不导出当前播放队列，否则 n 的截断结果会污染文件）。
/// 一次产出 `.json` 无损备份 + `.m3u8` 通用交换格式（UTF-8 Extended M3U）。
async fn playlist_export_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistExportReq>,
) -> Response {
    let dir = PathBuf::from(body.dir.trim());
    if body.dir.trim().is_empty() {
        return err_json("导出目录不能为空");
    }
    // v0.18.5：cfg 在 async 侧 clone 后释放，避免 blocking 线程持 cfg 等读连接（锁序归一）。
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.read_conn.clone();
    let res = blocking(move || -> Result<serde_json::Value> {
        let c = conn.lock().unwrap();
        let name: String = c
            .query_row("SELECT name FROM playlists WHERE id=?1", rusqlite::params![id], |r| r.get(0))
            .map_err(|_| anyhow::anyhow!("播放列表不存在或已被删除"))?;
        let tracks = db::get_playlist_tracks(&c, id)?;
        let root = cfg.paths.download_root.clone();
        let lib_name = cfg.library.name.clone();
        let backup = crate::playlist_io::build_backup(&name, &lib_name, &root, &tracks);
        let json_text = serde_json::to_string_pretty(&backup)?;
        let m3u8_text = crate::playlist_io::build_m3u8(&name, &tracks, &root);
        std::fs::create_dir_all(&dir)?;
        let (pj, pm) = crate::playlist_io::export_paths(&dir, &name);
        std::fs::write(&pj, json_text)?;
        std::fs::write(&pm, m3u8_text)?;
        Ok(serde_json::json!({
            "name": name,
            "track_count": tracks.len(),
            "files": [pj.to_string_lossy(), pm.to_string_lossy()],
        }))
    })
    .await;
    match res {
        Ok(mut v) => {
            v["ok"] = serde_json::json!(true);
            axum::Json(v).into_response()
        }
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct TracksExportReq {
    dir: String,
    local_ids: Vec<i64>,
    /// v1.8.0：缺省 = 纯复制导出；存在 = 按目标格式转码/复制。
    #[serde(default)]
    transcode: Option<crate::transcode::TranscodeReq>,
}

#[derive(Deserialize)]
struct TracksExportPreflightReq {
    local_ids: Vec<i64>,
    transcode: crate::transcode::TranscodeReq,
}

/// v1.8.5：FFmpeg 插件就绪时返回转码工具（否则 None → 回退内置编码器）。
fn transcode_engine(cfg: &Config) -> Option<crate::ffmpeg::FfmpegTool> {
    crate::ffmpeg::resolve_tool(&cfg.transcode.tool_path, cfg.transcode.enabled)
}

/// v1.8.0：导出转码预检（只读，不触碰源文件）；与提交时 `transcode::decide` 共用同一口径。
/// v1.8.5：`engine = "ffmpeg"` 时走 `decide_ffmpeg`（FFmpeg 插件规则），否则内置规则。
async fn tracks_export_preflight_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TracksExportPreflightReq>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let engine = transcode_engine(&cfg);
    let is_ffmpeg = engine.is_some();
    let conn = st.read_conn.clone();
    let res = blocking(move || -> Result<Vec<crate::transcode::PreflightItem>> {
        let c = conn.lock().unwrap();
        crate::transcode::preflight_with(&c, &body.local_ids, &body.transcode, engine.as_ref())
    })
    .await;
    match res {
        Ok(items) => axum::Json(serde_json::json!({
            "ok": true,
            "engine": if is_ffmpeg { "ffmpeg" } else { "builtin" },
            "results": items
        })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct TracksExportDirReq {
    dir: String,
}

/// v1.6.15：只读校验导出目标文件夹，供确认弹窗即时反馈；与提交时硬护栏共用同一份 validate_export_dir。
async fn tracks_export_validate_dir_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TracksExportDirReq>,
) -> Response {
    let dir = PathBuf::from(body.dir.trim());
    let cfg = st.cfg.lock().unwrap().clone();
    match crate::track_export::validate_export_dir(&dir, &cfg) {
        Ok(()) => axum::Json(serde_json::json!({
            "ok": true,
            "valid": true,
            "dir": dir.to_string_lossy(),
        })).into_response(),
        Err(e) => axum::Json(serde_json::json!({
            "ok": true,
            "valid": false,
            "error": e.to_string(),
        })).into_response(),
    }
}

/// v1.6.0 b 级：按 local_id[] 批量导出音频文件本体（固定平铺副本 + 同名 .lrc）。
/// 只读连接 + 全局 import_progress，绝不改动原曲库；目标目录护栏见 `track_export::validate_export_dir`。
async fn tracks_export_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TracksExportReq>,
) -> Response {
    let dir = PathBuf::from(body.dir.trim());
    let cfg = st.cfg.lock().unwrap().clone();
    if let Err(e) = crate::track_export::validate_export_dir(&dir, &cfg) {
        return err_json(&e.to_string());
    }
    if let Some(req) = body.transcode.as_ref() {
        if let Err(e) = req.validate() {
            return err_json(&e.to_string());
        }
    }
    let tracker = st.import_progress.clone();
    if !tracker.try_start("批量导出歌曲", "panel") {
        return err_json("已有任务在进行中，请稍候再导出");
    }
    // v1.8.5：插件就绪走 FFmpeg，否则回退内置规则（预检与导出同一时刻同口径）。
    let engine = if body.transcode.is_some() { transcode_engine(&cfg) } else { None };
    let conn = st.read_conn.clone();
    let t = tracker.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        crate::track_export::export_tracks_with(&c, &cfg, &dir, &body.local_ids, Some(&t), body.transcode.as_ref(), engine.as_ref())
    })
    .await;
    tracker.finish();
    match res {
        Ok(rep) => {
            let mut v = serde_json::to_value(rep).unwrap_or_default();
            v["ok"] = serde_json::json!(true);
            axum::Json(v).into_response()
        }
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct PlaylistImportReq {
    file: String,
    #[serde(default)]
    name: String,
}

/// 导入外部播放列表文件（M3U8 / JSON / CSV），匹配 → 两级去重 → **新建**列表并写 DB。
/// 未匹配跳过、不建占位；多副本取第一个并报告歧义；误合并逐条列出。
async fn playlist_import_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<PlaylistImportReq>,
) -> Response {
    let file = PathBuf::from(body.file.trim());
    let name_override = body.name.trim().to_string();
    // v0.18.5：锁序统一为「先 clone cfg 释放，再拿连接」，消除与 playstate 旧写法的 ABBA 隐患。
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || -> Result<serde_json::Value> {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        let parsed = crate::playlist_io::parse_file(&file)?;
        let c = conn.lock().unwrap();
        let root = cfg.paths.download_root.clone();
        let resolved = crate::playlist_io::resolve(&c, &root, &parsed)?;
        if resolved.local_ids.is_empty() {
            anyhow::bail!("没有匹配到任何本地曲目，未创建播放列表");
        }
        let base = if name_override.is_empty() {
            parsed.name.clone().unwrap_or_default()
        } else {
            name_override
        };
        let name = crate::playlist_io::unique_name(&c, &base)?;
        // v1.8.16：建列表 + 批量写条目收进同一事务，失败不留空列表。
        let id = db::create_playlist_with_tracks(&c, &name, &resolved.local_ids)?;
        Ok(serde_json::json!({
            "playlist_id": id,
            "name": name,
            "total": parsed.entries.len(),
            "matched": resolved.report.matched,
            "report": resolved.report,
        }))
    })
    .await;
    match res {
        Ok(mut v) => {
            v["ok"] = serde_json::json!(true);
            axum::Json(v).into_response()
        }
        Err(e) => err_json(&e.to_string()),
    }
}

/// 「关于」信息：应用名称 / 版本号 / 作者 / 项目主页 / 许可证 / 技术栈。
/// 数据源为 `crate::app` 常量（编译期注入），与窗口标题、顶栏徽标同源，保证显示一致。
async fn about_handler(State(st): State<AppState>) -> Response {
    let ui = st.cfg.lock().unwrap().ui.clone();
    let locale = app::effective_locale(&ui.language);
    axum::Json(serde_json::json!({
        "name": app::name_for(locale),
        "short_name": app::short_name_for(locale),
        "locale": locale,
        "legacy_name": app::APP_LEGACY_NAME,
        "version": app::APP_VERSION,
        "commit": app::APP_GIT_HASH,
        "author": app::APP_AUTHOR,
        "homepage": app::APP_HOMEPAGE,
        "license": app::APP_LICENSE,
        "description": app::description_for(locale),
        "tech": app::APP_TECH,
    }))
    .into_response()
}

async fn tracks_handler(
    State(st): State<AppState>,
    Query(q): Query<TracksQuery>,
) -> Response {
    let conn = st.read_conn.clone();
    let kw = q.q.clone();
    let quality = q.quality.clone();
    let fav = q.favorite.unwrap_or(false);
    let unavailable_only = q.unavailable.unwrap_or(false);
    let t = Instant::now();
    let is_default = kw.is_none() && quality.is_none() && !fav && !unavailable_only;
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::list_tracks(&c, kw.as_deref(), quality.as_deref(), fav, unavailable_only)
    })
    .await
    .unwrap_or_default();
    if is_default {
        let cfg = st.cfg.lock().unwrap().clone();
        crate::log::event(
            &cfg,
            "gui-serve",
            &format!("/api/tracks {} rows in {} ms", rows.len(), t.elapsed().as_millis()),
        );
    }
    axum::Json(serde_json::json!({ "tracks": rows, "count": rows.len() })).into_response()
}

/// v1.7.4 / v1.7.5：搜索联想下拉——按歌曲 / 歌手 / 专辑三类各返回最多 2 条去重建议。
/// 复用读连接，与 /api/tracks 共用同一 LIKE 口径；零 TrackView 全量构造。
async fn search_suggest_handler(
    State(st): State<AppState>,
    Query(q): Query<SuggestQuery>,
) -> Response {
    let kw = q.q.unwrap_or_default();
    let conn = st.read_conn.clone();
    let data = blocking(move || {
        let c = conn.lock().unwrap();
        db::suggest_search(&c, &kw, 2)
    })
    .await
    .unwrap_or_default();
    axum::Json(data).into_response()
}

/// 「喜爱」独立智能列表（第 5 个一级视图）：实时从 download_records 推导收藏集合。
/// 与 FR-23 一致——只读、不写 playlists 表、不建有名列表；前端拿到的是 local_id[] 快照来源。
async fn favorites_handler(State(st): State<AppState>) -> Response {
    let conn = st.read_conn.clone();
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::list_tracks(&c, None, None, true, false)
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "tracks": rows, "count": rows.len() })).into_response()
}

async fn track_handler(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Response {
    let conn = st.read_conn.clone();
    let row = blocking(move || {
        let c = conn.lock().unwrap();
        db::get_track_by_local_id(&c, id)
    })
    .await
    .ok()
    .flatten();
    axum::Json(serde_json::json!({ "track": row })).into_response()
}

#[derive(Deserialize)]
struct TrackFavoriteReq {
    favorite: bool,
}

/// v0.17.7：单点复核曲目文件是否恢复可访问（双击失效曲目时调用）。
/// 判定口径与扫描端一致：metadata 成功且文件非空。可访问且当前已标记则清标。
/// 返回 `{accessible: bool}`；前端据此决定自动播放或保持标记。
async fn track_verify_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if id <= 0 {
        return err_json("local_id 无效");
    }
    // v0.17.8：判定走读连接（WAL 下与导入并发），绝不因导入持写锁而卡住前端双击。
    // 写标只做 try_lock：导入长事务占用写连接时跳过，标记交给下次扫描对账补齐，
    // 前端按返回的 accessible 自行更新 UI —— 本接口永不阻塞等待写锁。
    // v1.0.0：代次先于连接快照，避免切库瞬间用 A 的 cfg/conn 写 B 库。
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let read_conn = st.read_conn.clone();
    let write_conn = st.conn.clone();
    let res = blocking(move || -> crate::Result<bool> {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        let accessible = {
            let rc = read_conn.lock().unwrap();
            let Some(path) = db::lookup_path_by_local_id(&rc, id)? else {
                return Ok(false);
            };
            drop(rc);
            std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false)
        };
        if let Ok(wc) = write_conn.try_lock() {
            if accessible {
                let _ = db::clear_unavailable(&wc, id);
            } else {
                let _ = db::mark_unavailable(&wc, id);
            }
        }
        Ok(accessible)
    })
    .await;
    match res {
        Ok(accessible) => axum::Json(serde_json::json!({ "id": id, "accessible": accessible }))
            .into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// v0.23.17：切歌时单曲检测 + 就地刷新元数据。
/// 磁盘 (size,mtime) 与库内一致 → 零操作返回 changed=false；
/// 变了 → lofty 重抽并 UPDATE，返回刷新后的 track；抽取失败静默跳过。
/// 若歌手/歌名/时长（EQ identity）变化，删旧特征文件并入队重算，避免一直用兜底曲线。
async fn track_refresh_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if id <= 0 {
        return err_json("local_id 无效");
    }
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let cfg = st.cfg.lock().unwrap().clone();
    let cfg_in = cfg.clone();
    let read_conn = st.read_conn.clone();
    let write_conn = st.conn.clone();
    let res = blocking(move || -> crate::Result<(bool, Option<db::TrackView>, String, String)> {
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不刷新旧库曲目
        // 阶段1：读 stat 与旧 identity，随即释放读锁。
        let (path_s, db_size, db_mtime, old_identity) = {
            let rc = read_conn.lock().unwrap();
            let stat = db::lookup_track_stat_by_local_id(&rc, id)?;
            let old = db::get_track_by_local_id(&rc, id)?;
            let identity = old
                .as_ref()
                .map(|t| crate::eq_features::identity_hash(t.artist.as_deref().unwrap_or(""), &t.name, t.duration_ms))
                .unwrap_or_default();
            match stat {
                Some((p, sz, mt)) => (Some(p), Some(sz), mt, identity),
                None => (None, None, None, identity),
            }
        };
        let (path_s, db_size) = match (path_s, db_size) {
            (Some(p), Some(s)) => (p, s),
            _ => return Ok((false, None, String::new(), String::new())),
        };
        // 阶段2：try_lock 写连接刷新（导入长事务占用则本次跳过）。
        let changed = if let Ok(wc) = write_conn.try_lock() {
            library::refresh_track_if_changed(&cfg_in, &path_s, db_size, db_mtime, &wc)?
        } else {
            false
        };
        // 阶段3：回读最新 view 与新 identity。
        let (new_view, new_identity) = {
            let rc = read_conn.lock().unwrap();
            let nv = db::get_track_by_local_id(&rc, id)?;
            let ni = nv
                .as_ref()
                .map(|t| crate::eq_features::identity_hash(t.artist.as_deref().unwrap_or(""), &t.name, t.duration_ms))
                .unwrap_or_default();
            (nv, ni)
        };
        Ok((changed, new_view, old_identity, new_identity))
    })
    .await;
    let (changed, view, old_identity, new_identity) = match res {
        Ok(v) => v,
        Err(e) => return err_json(&e.to_string()),
    };
    // EQ identity 变化：删旧特征 + 插队重算（无感后台）。
    if changed && !old_identity.is_empty() && old_identity != new_identity {
        let dir = cfg.paths.download_root.join(".mt").join("eq-features");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.file_stem().and_then(|s| s.to_str()) == Some(old_identity.as_str())
                    && p.extension().and_then(|e| e.to_str()).map_or(false, |e| e == "bin" || e == "failed")
                {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let (jobs, _) = build_eq_jobs(&st, Some(&new_identity));
        if !jobs.is_empty() {
            st.eq_analysis.enqueue(jobs, true);
        }
    }
    axum::Json(serde_json::json!({
        "ok": true,
        "id": id,
        "changed": changed,
        "track": view,
    }))
    .into_response()
}

/// v1.5.0：标签写串行闸，防止并发编辑与切歌刷新同时触碰同一音频文件。
static TAG_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// v1.5.0：读取音频文件真实标签（含 DB 未落列的曲目号 / 碟号），供编辑弹窗预填。
async fn track_tags_get_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if id <= 0 {
        return err_json("local_id 无效");
    }
    let read_conn = st.read_conn.clone();
    let res = blocking(move || -> crate::Result<crate::tags::TagInfo> {
        let rc = read_conn.lock().unwrap();
        let path = db::lookup_track_stat_by_local_id(&rc, id)?
            .map(|(p, _, _)| p)
            .ok_or_else(|| anyhow::anyhow!("未找到曲目记录"))?;
        crate::tags::read_tags(Path::new(&path))
    })
    .await;
    match res {
        Ok(tags) => axum::Json(serde_json::json!({ "ok": true, "id": id, "tags": tags })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// v1.5.0：保存歌曲信息（单曲、内置 lofty 写回文件标签 + 同步 DB 与下游联动）。
/// 失败时文件由临时备份还原、DB 不动；成功时同步新 (size, mtime) 避免扫描/切歌回滚。
async fn track_tags_post_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(patch): axum::Json<crate::tags::TagPatch>,
) -> Response {
    if id <= 0 {
        return err_json("local_id 无效");
    }
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let cfg = st.cfg.lock().unwrap().clone();
    let cfg_in = cfg.clone();
    let read_conn = st.read_conn.clone();
    let write_conn = st.conn.clone();
    let res = blocking(move || -> crate::Result<(bool, Option<db::TrackView>, String, String, bool)> {
        let _guard = TAG_WRITE_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不写标签文件
        let (old_identity, path) = {
            let rc = read_conn.lock().unwrap();
            let old = db::get_track_by_local_id(&rc, id)?;
            let identity = old
                .as_ref()
                .map(|t| crate::eq_features::identity_hash(t.artist.as_deref().unwrap_or(""), &t.name, t.duration_ms))
                .unwrap_or_default();
            let path = db::lookup_track_stat_by_local_id(&rc, id)?
                .map(|(p, _, _)| p)
                .ok_or_else(|| anyhow::anyhow!("未找到曲目记录"))?;
            (identity, path)
        };
        let backup_dir = cfg_in.paths.download_root.join(".mt").join("edit-backups");
        let out = crate::tags::write_tags(Path::new(&path), &patch, &backup_dir)?;
        {
            let wc = write_conn.lock().unwrap();
            guard_library_epoch(&epoch_arc, expected_epoch)?; // 文件改写期间若切库，不再写旧库索引
            db::update_track_tags(
                &wc,
                id,
                &out.info.title,
                (!out.info.artist.is_empty()).then_some(out.info.artist.as_str()),
                (!out.info.album.is_empty()).then_some(out.info.album.as_str()),
                Some(&out.info.genre),
                out.info.year.map(|v| v as i64),
                out.file_size,
                out.file_mtime,
                out.has_lyrics,
            )?;
        }
        let new_identity = {
            let rc = read_conn.lock().unwrap();
            let nv = db::get_track_by_local_id(&rc, id)?;
            nv.as_ref()
                .map(|t| crate::eq_features::identity_hash(t.artist.as_deref().unwrap_or(""), &t.name, t.duration_ms))
                .unwrap_or_default()
        };
        duplicates::forget_pending_groups_for_path(&cfg_in, &path)?;
        let blacklist_hit = crate::blacklist::contains(
            &cfg_in,
            &out.info.title,
            (!out.info.artist.is_empty()).then_some(out.info.artist.as_str()),
            (!out.info.album.is_empty()).then_some(out.info.album.as_str()),
        );
        let view = {
            let rc = read_conn.lock().unwrap();
            db::get_track_by_local_id(&rc, id)?
        };
        Ok((old_identity != new_identity, view, old_identity, new_identity, blacklist_hit))
    })
    .await;
    let (identity_changed, view, old_identity, new_identity, blacklist_hit) = match res {
        Ok(v) => v,
        Err(e) => return err_json(&e.to_string()),
    };
    // EQ identity 变化：删旧特征 + 插队重算（与切歌刷新同口径）。
    if identity_changed && !old_identity.is_empty() {
        let dir = cfg.paths.download_root.join(".mt").join("eq-features");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.file_stem().and_then(|s| s.to_str()) == Some(old_identity.as_str())
                    && p.extension().and_then(|e| e.to_str()).map_or(false, |e| e == "bin" || e == "failed")
                {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let (jobs, _) = build_eq_jobs(&st, Some(&new_identity));
        if !jobs.is_empty() {
            st.eq_analysis.enqueue(jobs, true);
        }
    }
    axum::Json(serde_json::json!({
        "ok": true,
        "id": id,
        "changed": identity_changed,
        "blacklist_hit": blacklist_hit,
        "track": view,
    }))
    .into_response()
}

/// 切换某曲目的收藏标记（按 local_id，路径参数）。只写 download_records.favorite。
async fn track_favorite_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<TrackFavoriteReq>,
) -> Response {
    if id <= 0 {
        return err_json("local_id 无效");
    }
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let conn = st.conn.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不改收藏
        db::set_favorite(&c, id, body.favorite)
    })
    .await;
    match res {
        Ok(n) if n > 0 => axum::Json(serde_json::json!({ "ok": true, "favorite": body.favorite }))
            .into_response(),
        Ok(_) => err_json("未找到该曲目"),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct TrackActionReq {
    local_id: i64,
}

/// v1.6.1：多选歌曲批量删除进回收站（逐条复用 `library::trash_track`，一次代次守卫与写锁）。
#[derive(Deserialize)]
struct TracksDeleteBatchReq {
    local_ids: Vec<i64>,
}

async fn tracks_delete_batch_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TracksDeleteBatchReq>,
) -> Response {
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        crate::track_delete_batch::delete_tracks_batch(&cfg, &c, &body.local_ids)
    })
    .await;
    match res {
        Ok(rep) => {
            let mut v = serde_json::to_value(rep).unwrap_or_default();
            v["ok"] = serde_json::json!(true);
            axum::Json(v).into_response()
        }
        Err(e) => err_json(&e.to_string()),
    }
}

/// 删除歌曲（FR-21）：把文件移入 `<曲库>/.mt/trash/`，并清掉索引与所有播放列表引用。
/// 文件移动失败时索引保持不变（见 `library::trash_track` 的回滚），不做不可逆删除。
async fn track_delete_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TrackActionReq>,
) -> Response {
    if body.local_id <= 0 {
        return err_json("local_id 无效");
    }
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：避免 A 的 cfg + B 的 conn 误删
        library::trash_track(&cfg, &c, body.local_id)
    })
    .await;
    match res {
        Ok(o) => axum::Json(serde_json::json!({
            "ok": true,
            "name": o.name,
            "trashed": o.trashed_path,
            "playlists_affected": o.playlists_affected,
        }))
        .into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

// ========== v1.4.0 曲库级歌曲黑名单端点 ==========

/// 右键「加入黑名单」：建立规则 + 把曲目移入回收站（reason=blacklist）。
async fn track_blacklist_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TrackActionReq>,
) -> Response {
    if body.local_id <= 0 {
        return err_json("local_id 无效");
    }
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        library::blacklist_track(&cfg, &c, body.local_id)
    })
    .await;
    match res {
        Ok(o) => axum::Json(serde_json::json!({
            "ok": true,
            "name": o.name,
            "trashed": o.trashed_path,
            "playlists_affected": o.playlists_affected,
            "trash_id": o.trash_id,
        }))
        .into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

async fn blacklist_list_handler(State(st): State<AppState>) -> Response {
    let entries = crate::blacklist::list(&st.cfg.lock().unwrap());
    axum::Json(serde_json::json!({ "ok": true, "entries": entries })).into_response()
}

#[derive(serde::Deserialize)]
struct BlacklistAddReq {
    name: String,
    artist: Option<String>,
    album: Option<String>,
}

/// 幂等加入黑名单规则（回收站条目右键「加入黑名单」时调用，文件不动）。
async fn blacklist_add_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<BlacklistAddReq>,
) -> Response {
    if body.name.trim().is_empty() {
        return err_json("歌名不能为空");
    }
    let cfg = st.cfg.lock().unwrap().clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        crate::blacklist::add(&cfg, &body.name, body.artist.as_deref(), body.album.as_deref())
    })
    .await;
    match res {
        Ok(entry) => axum::Json(serde_json::json!({ "ok": true, "entry": entry })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct BlacklistKeyReq {
    key: String,
}

async fn blacklist_remove_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<BlacklistKeyReq>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        crate::blacklist::remove(&cfg, &body.key)
    })
    .await;
    match res {
        Ok(removed) => axum::Json(serde_json::json!({ "ok": true, "removed": removed })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

async fn blacklist_clear_handler(State(st): State<AppState>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        crate::blacklist::clear(&cfg)
    })
    .await;
    match res {
        Ok(removed) => axum::Json(serde_json::json!({ "ok": true, "removed": removed })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

// ========== v0.25.0 歌曲回收站端点 ==========

/// 列出回收站条目。若自动清理开关开启，先清理超过 30 天的条目（返回 cleaned 数供前端按结果弹 toast）。
async fn trash_list_handler(State(st): State<AppState>) -> Response {
    // v1.0.0：GET 改为纯读——清理迁到 POST /api/trash/auto-clean + 启动/每日定时。
    // cleaned 字段保留恒 0，兼容旧前端读取；新前端从 POST 拿结果弹 toast。
    let cfg = st.cfg.lock().unwrap();
    let entries = crate::trash::list(&cfg);
    // v1.3.27：source_kind 在 manifest 里是曲源 id（如 src-18ed…），此处翻译成曲源展示名，
    // 不依赖前端懒加载的 state.sources，历史条目同样生效。
    let source_names: std::collections::HashMap<&str, &str> = cfg.sources.iter()
        .map(|s| (s.id.as_str(), s.name.as_str()))
        .collect();
    let items: Vec<serde_json::Value> = entries
        .iter()
        .filter_map(|e| {
            let mut v = serde_json::to_value(e).ok()?;
            // v1.4.0：blacklisted / blacklist_key 是运行时派生字段（serde skip），显式补进 API 响应。
            if let Some(obj) = v.as_object_mut() {
                obj.insert("blacklisted".into(), serde_json::json!(e.blacklisted));
                obj.insert("blacklist_key".into(), serde_json::json!(e.blacklist_key));
            }
            let label = source_names.get(e.source_kind.as_str()).map(|s| (*s).to_string());
            if let (Some(label), Some(obj)) = (label, v.as_object_mut()) {
                obj.insert("source_label".to_string(), serde_json::Value::String(label));
            }
            Some(v)
        })
        .collect();
    axum::Json(serde_json::json!({
        "ok": true,
        "entries": items,
        "cleaned": 0,
    }))
    .into_response()
}

/// v1.0.0：显式触发 30 天自动清理（GET 纯读后唯一的前端触发点）。
async fn trash_auto_clean_handler(State(st): State<AppState>) -> Response {
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let cfg = st.cfg.lock().unwrap().clone();
    if !cfg.ui.trash_auto_clean {
        return axum::Json(serde_json::json!({ "ok": true, "cleaned": 0 })).into_response();
    }
    let cleaned = match blocking(move || -> crate::Result<usize> {
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不清理旧库回收站
        crate::trash::auto_clean(&cfg)
    }).await {
        Ok(n) => n,
        Err(e) => {
            eprintln!("[trash] 自动清理失败：{}", e);
            0
        }
    };
    axum::Json(serde_json::json!({ "ok": true, "cleaned": cleaned })).into_response()
}

#[derive(serde::Deserialize)]
struct TrashIdReq {
    id: String,
}

/// 恢复一条手动删除的曲目（还原文件 + 索引 + 曲源 + 播放列表引用）。
async fn trash_restore_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TrashIdReq>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?; // v1.0.0：切库后旧请求不写回收站
        crate::trash::restore(&cfg, &c, &body.id)
    })
    .await;
    match res {
        Ok(local_id) => axum::Json(serde_json::json!({ "ok": true, "local_id": local_id })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// 彻底删除一条回收站条目（不可恢复）。返回实际删除的文件数。
async fn trash_delete_forever_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TrashIdReq>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        crate::trash::delete_forever(&cfg, &body.id)
    }).await;
    match res {
        Ok(n) => axum::Json(serde_json::json!({ "ok": true, "removed": n })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// 清空回收站（不可恢复）。返回实际删除的文件数。
async fn trash_empty_handler(State(st): State<AppState>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        crate::trash::empty(&cfg)
    }).await;
    match res {
        Ok(n) => axum::Json(serde_json::json!({ "ok": true, "removed": n })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// 在资源管理器中选中曲目文件。路径须落在当前曲库根内（`ensure_within_library` 防越界）。
/// 构造 explorer.exe 的定位参数（纯字符串，便于单测）。
///
/// explorer.exe 不按标准 `CommandLineToArgvW` 解析命令行：`Command::arg("/select,<path>")`
/// 在路径含空格时会把整段（含 `/select,` 前缀）加引号，explorer 于是把前缀当作路径的一部分，
/// 定位失败并落到默认位置 —— 这正是「打开的位置不对」的根因（曲库里 `Alan Walker`、
/// `Different World` 这类带空格的目录必然触发）。
/// 正确形式：`/select,"<path>"`，前缀在引号外、引号只包路径，用 `raw_arg` 原样传入。
/// 文件已不在磁盘时（索引残留 / 被外部移动）降级为只打开其父目录，保证至少落在正确目录。
#[cfg(windows)]
fn reveal_explorer_arg(abs: &Path, file_exists: bool) -> String {
    if file_exists {
        format!("/select,\"{}\"", abs.display())
    } else {
        let parent = abs.parent().unwrap_or(abs);
        format!("\"{}\"", parent.display())
    }
}

#[cfg(all(test, windows))]
mod reveal_tests {
    use super::reveal_explorer_arg;
    use std::path::Path;

    #[test]
    fn select_prefix_stays_outside_quotes_for_path_with_spaces() {
        let p = Path::new(r"D:\Music\Alan Walker\Different World\Faded.wav");
        let arg = reveal_explorer_arg(p, true);
        assert!(arg.starts_with("/select,\""), "前缀必须在引号外：{arg}");
        assert!(arg.ends_with('"'), "路径必须用引号闭合：{arg}");
        assert!(!arg.starts_with('"'), "整段参数不可被引号包裹：{arg}");
        assert!(arg.contains("Alan Walker\\Different World\\Faded.wav"));
    }

    #[test]
    fn missing_file_falls_back_to_parent_folder() {
        let p = Path::new(r"D:\Music\Alan Walker\Different World\Faded.wav");
        let arg = reveal_explorer_arg(p, false);
        assert!(!arg.contains("/select,"), "文件不存在时不应尝试选中：{arg}");
        assert!(arg.starts_with('"') && arg.ends_with('"'));
        assert!(arg.contains("Alan Walker\\Different World\""));
    }
}

async fn track_reveal_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<TrackActionReq>,
) -> Response {
    if body.local_id <= 0 {
        return err_json("local_id 无效");
    }
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.read_conn.clone();
    let res = blocking(move || -> crate::Result<PathBuf> {
        let c = conn.lock().unwrap();
        let path = db::lookup_path_by_local_id(&c, body.local_id)
            .ok()
            .flatten()
            .ok_or_else(|| anyhow::anyhow!("曲目不存在或没有文件路径"))?;
        library::ensure_within_library(&cfg, Path::new(&path))
    })
    .await;
    match res {
        Ok(abs) => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let mut cmd = crate::silent_command("explorer.exe");
                // raw_arg：/select, 前缀留在引号外，避免含空格路径被整段加引号后定位失败。
                cmd.raw_arg(reveal_explorer_arg(&abs, abs.is_file()));
                if let Err(e) = cmd.spawn() {
                    return err_json(&format!("无法打开资源管理器：{e}"));
                }
            }
            #[cfg(not(windows))]
            let _ = &abs;
            // 回带实际定位的绝对路径：便于端到端断言与真机排查「打开的位置不对」。
            axum::Json(serde_json::json!({
                "ok": true,
                "path": abs.display().to_string(),
            }))
            .into_response()
        }
        Err(e) => err_json(&e.to_string()),
    }
}

/// 歌词：按 local_id 取曲目文件路径 → 优先同名 `.lrc`，其次音频内嵌歌词。
/// 返回 `{ok, source, text, timed}`；无歌词时 `ok=true, text=""`（前端显示「暂无歌词」）。
async fn lyrics_handler(State(st): State<AppState>, AxumPath(id): AxumPath<i64>) -> Response {
    let conn = st.read_conn.clone();
    let result = blocking(move || {
        let c = conn.lock().unwrap();
        db::lookup_path_by_local_id(&c, id).ok().flatten()
    })
    .await;
    let Some(path) = result else {
        return axum::Json(serde_json::json!({ "ok": false, "text": "", "source": "" })).into_response();
    };
    let audio = PathBuf::from(&path);
    match crate::lyrics::get_lyrics(&audio) {
        Some(l) => axum::Json(serde_json::json!({
            "ok": true,
            "source": l.source.as_str(),
            "timed": l.timed,
            "text": l.text,
        }))
        .into_response(),
        None => axum::Json(serde_json::json!({
            "ok": true,
            "source": "",
            "timed": false,
            "text": "",
        }))
        .into_response(),
    }
}

/// 音频流：手写 Range/206 支持，满足 <audio> 拖拽进度。按 local_id 检索
/// （本地文件 song_id 可空，故不以 song_id 作为播放主键）。
type AudioChunk = (Vec<u8>, u64, bool, u64, u64, &'static str);

/// 手写 Range/206 读取。播放接口与 FR-22 挂起文件试听共用（见 `duplicates_preview_handler`）。
fn read_audio_range(pb: &Path, range: Option<&str>) -> Option<AudioChunk> {
    let meta = std::fs::metadata(pb).ok()?;
    let total = meta.len();
    let ext = pb
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ctype: &'static str = match ext.as_str() {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "ape" => "audio/x-ape",
        "wma" => "audio/x-ms-wma",
        _ => "application/octet-stream",
    };
    let (start, end, partial) = match range {
        Some(r) if r.starts_with("bytes=") => {
            let spec = &r["bytes=".len()..];
            let (s, e) = spec.split_once('-').unwrap_or(("", ""));
            let start = if s.is_empty() { None } else { s.trim().parse::<u64>().ok() };
            let end = if e.is_empty() { None } else { e.trim().parse::<u64>().ok() };
            match (start, end) {
                (Some(s), Some(e)) => (s, e.min(total.saturating_sub(1)), true),
                (Some(s), None) => (s, total.saturating_sub(1), true),
                (None, Some(e)) => (total.saturating_sub(e), total.saturating_sub(1), true),
                (None, None) => (0, total.saturating_sub(1), false),
            }
        }
        _ => (0, total.saturating_sub(1), false),
    };
    if total == 0 || start > end {
        return None;
    }
    let len = (end - start + 1) as usize;
    let mut f = std::fs::File::open(pb).ok()?;
    use std::io::{Read, Seek};
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).is_err() {
        return None;
    }
    let mut buf = vec![0u8; len];
    if f.read_exact(&mut buf).is_err() {
        return None;
    }
    Some((buf, total, partial, start, end, ctype))
}

fn audio_chunk_response(chunk: Option<AudioChunk>) -> Response {
    match chunk {
        Some((buf, total, partial, start, end, ctype)) => {
            let body = Body::from(Bytes::from(buf));
            let mut builder = Response::builder()
                .header(header::CONTENT_TYPE, ctype)
                .header(header::ACCEPT_RANGES, "bytes");
            if partial {
                builder = builder
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {}-{}/{}", start, end, total),
                    )
                    .header(header::CONTENT_LENGTH, end - start + 1);
            } else {
                builder = builder.status(StatusCode::OK).header(header::CONTENT_LENGTH, total);
            }
            builder.body(body).unwrap()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn audio_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(local_id): AxumPath<i64>,
) -> Response {
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.read_conn.clone();
    let result = blocking(move || -> Option<AudioChunk> {
        let c = conn.lock().unwrap();
        let (path, name, artist, album) = db::lookup_audio_identity_by_local_id(&c, local_id).ok().flatten()?;
        // v1.4.0：主播放器硬拒绝黑名单曲目；回收站/重复处理私有试听走独立端点，不受影响。
        if crate::blacklist::contains(&cfg, &name, artist.as_deref(), album.as_deref()) {
            return None;
        }
        drop(c);
        read_audio_range(Path::new(&path), range.as_deref())
    })
    .await;
    audio_chunk_response(result)
}

/// 专辑封面：优先内嵌封面（lofty 提取），无则 204。按 local_id 检索。
async fn cover_handler(State(st): State<AppState>, AxumPath(local_id): AxumPath<i64>) -> Response {
    let conn = st.read_conn.clone();
    let path_opt = blocking(move || {
        let c = conn.lock().unwrap();
        db::lookup_path_by_local_id(&c, local_id).ok().flatten()
    })
    .await;
    match path_opt {
        Some(p) => match crate::audio_meta::extract_cover(std::path::Path::new(&p)) {
            Some(data) => {
                let ct = if data.len() > 3 && &data[..3] == b"\xff\xd8\xff" {
                    "image/jpeg"
                } else {
                    "image/png"
                };
                let mut resp = Response::new(axum::body::Body::from(data));
                resp.headers_mut().insert(
                    header::CONTENT_TYPE,
                    header::HeaderValue::from_static(ct),
                );
                resp
            }
            None => StatusCode::NO_CONTENT.into_response(),
        },
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn scan_handler(
    State(st): State<AppState>,
    Query(query): Query<ScanQuery>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let cfg_for_count = cfg.clone();
    let res = blocking(move || {
        // v0.19.9：独立连接，扫描不占主写锁；期间新建播放列表等写请求可立即执行。
        let c = db::open(&cfg)?;
        library::scan_library_with_options(&cfg, &c, query.force)
    })
    .await;
    match res {
        Ok(stats) => {
            // 散落 .ncm 更新共享列表（覆盖旧值），供 status/前端弹窗使用。
            *st.last_encrypted_found.lock().unwrap() = stats.loose_encrypted.clone();
            enqueue_missing_eq_features(&st, None);
            axum::Json(serde_json::json!({
                "ok": true, "scanned": stats.scanned,
                "inserted": stats.inserted, "updated": stats.updated, "removed": stats.removed,
                "marked": stats.marked, "recovered": stats.recovered,
                "held": stats.held,
                "pending_duplicates": duplicates::pending_count(&cfg_for_count),
                "ncm_found": stats.loose_encrypted,
                "encrypted_found": stats.loose_encrypted,
                "encrypted_found": stats.loose_encrypted
            }))
            .into_response()
        }
        Err(e) => axum::Json(serde_json::json!({ "ok": false, "error": e.to_string() }))
            .into_response(),
    }
}

// ---------- FR-22 重复文件挂起与批量对比决策 ----------

/// 当前曲库的**全部未决组**（W4：弹窗一次展示；W15 角标按组数统计）。
/// 启动 boot scan 只静默登记，不自动弹窗（P1①）。
async fn duplicates_handler(State(st): State<AppState>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let groups = duplicates::pending_groups(&cfg);
    axum::Json(serde_json::json!({
        "ok": true,
        "count": groups.len(),
        "groups": groups,
        "pending_dir": duplicates::pending_dir(&cfg).to_string_lossy(),
        "log_path": duplicates::sync_log_file(&cfg).to_string_lossy(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct DuplicatesDecideRequest {
    #[serde(default)]
    decisions: Vec<DecisionInput>,
}

/// 提交批量决策；未列出的组保持挂起（「稍后处理」/关弹窗 = 不调此接口，W4）。
async fn duplicates_decide_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<DuplicatesDecideRequest>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let decisions = body.decisions;
    let cfg2 = cfg.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    // v1.3.13：与导入同口径——占住全局进度槽与在途任务计数，前端轮询 /api/import-progress 实时显示。
    let tracker = st.import_progress.clone();
    if !tracker.try_start("应用重复文件决策", "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st);
    let t = tracker.clone();
    let res = blocking(move || {
        duplicates::apply_decisions_with_progress(
            &cfg, &conn, &decisions, &t, &epoch_arc, expected_epoch,
        )
    })
    .await;
    tracker.finish();
    match res {
        Ok(o) => axum::Json(serde_json::json!({
            "ok": true,
            "applied": o.applied,
            "failed": o.failed,
            "pending_duplicates": duplicates::pending_count(&cfg2),
        }))
        .into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// 挂起文件试听：只按 candidate id 从挂起组里查路径，不接受请求方传入任意路径；
/// Range/206 复用播放接口的实现。
async fn duplicates_preview_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let result = blocking(move || -> Option<AudioChunk> {
        let p = duplicates::preview_path(&cfg, &id)?;
        read_audio_range(&p, range.as_deref())
    })
    .await;
    audio_chunk_response(result)
}

/// 回收站条目试听：与 /api/duplicates/preview/:id 同口径，只按 manifest id 查路径，
/// Range/206 复用播放接口的实现。
async fn trash_preview_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let result = blocking(move || -> Option<AudioChunk> {
        let p = crate::trash::preview_path(&cfg, &id)?;
        read_audio_range(&p, range.as_deref())
    })
    .await;
    audio_chunk_response(result)
}

/// 回收站条目的内嵌封面：按 manifest id 查回收站文件并提取音频标签封面，无封面返回 204。
async fn trash_cover_handler(State(st): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let data = blocking(move || crate::trash::cover_data(&cfg, &id)).await;
    match data {
        Some(data) => {
            let ct = if data.len() > 3 && &data[..3] == b"\xff\xd8\xff" {
                "image/jpeg"
            } else {
                "image/png"
            };
            let mut resp = Response::new(axum::body::Body::from(data));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static(ct),
            );
            resp
        }
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

/// 设置面板「清除同步/导入历史」：清空独立的 sync-import.jsonl（决策预选随之失效）。
async fn duplicates_history_clear_handler(State(st): State<AppState>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    match duplicates::clear_history(&cfg) {
        Ok(()) => axum::Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

async fn library_directory_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<LibraryDirectoryRequest>,
) -> Response {
    // v1.0.0：与所有配置写共用异步闸——切库不会被配置写插队，反之亦然。
    let _config_permit = st.config_write.lock().await;
    let path = body.path.trim().to_string();
    if path.is_empty() {
        return err_json("曲库目录不能为空");
    }
    let scheme = if body.file_scheme.trim().is_empty() {
        "artist_album".to_string()
    } else {
        body.file_scheme.trim().to_string()
    };
    if !config::LibraryConfig::is_valid_scheme(&scheme) {
        return err_json(&format!("未知文件结构方案：{scheme}"));
    }

    // v0.19.6：切库先**停止**（不是挂起）旧库后台任务：导入在下一首边界退出、
    // EQ 分析队列递增代次丢弃在途任务、boot scan 置位在目录项边界停下。
    st.import_progress.request_cancel();
    st.eq_analysis.reset(Vec::new());
    st.scan_cancel.store(true, Ordering::Relaxed);
    st.last_encrypted_found.lock().unwrap().clear();
    // v1.0.0：协作取消后等待在途长任务退出（最多 30s），避免旧任务写进新库。
    // 用轮询而非 Notify::notified 注册，规避「通知先于注册」的竞态。
    let drain_deadline = Instant::now() + std::time::Duration::from_secs(30);
    while st.inflight_tasks.load(Ordering::Acquire) > 0 && Instant::now() < drain_deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    crate::lyrics::clear_cache();
    crate::eq_features::invalidate_feature_cache();

    let cfg_arc = st.cfg.clone();
    let conn_arc = st.conn.clone();
    let read_conn_arc = st.read_conn.clone();
    let cp_arc = st.config_path.clone();
    let st_library_configured = st.library_configured.clone();
    let epoch_arc = st.library_epoch.clone();
    let scan_cancel_arc = st.scan_cancel.clone();

    match blocking(move || -> Result<(PathBuf, String)> {
        let requested = PathBuf::from(&path);
        std::fs::create_dir_all(&requested)?;
        if !requested.is_dir() {
            anyhow::bail!("指定路径不是目录");
        }
        // canonicalize 在 Windows 会返回带 \\?\ 前缀的 verbatim 路径，写入 config / UI / rfd 初始目录都不友好，去掉前缀。
        let canon = std::fs::canonicalize(&requested)?;
        let library_dir = match canon.to_string_lossy().strip_prefix(r"\\?\") {
            Some(s) => PathBuf::from(s),
            None => canon,
        };

        // 初始化曲库：建 .mt / config.toml / library.db / README / download 体系 / launcher 记忆。
        let new_cfg = config::init_library(&library_dir, &scheme, &body.library_name)?;
        let new_conn = db::open(&new_cfg)?;
        let new_read_conn = db::open_read(&new_cfg)?;

        // 换库：更新运行态（cfg / conn / read_conn / config_path / 已初始化标志）。
        // 固定替换顺序：先 cfg 与路径，再读连接，最后写连接，缩小读写指向不同库的窗口。
        *cfg_arc.lock().unwrap() = new_cfg.clone();
        *cp_arc.lock().unwrap() = library_dir.join(".mt").join("config.toml");
        *read_conn_arc.lock().unwrap() = new_read_conn;
        *conn_arc.lock().unwrap() = new_conn;
        *st_library_configured.lock().unwrap() = true;
        // v0.19.9：连接替换与代次递增在同一临界区完成后半段，缩小“新连接 + 旧代次”窗口。
        epoch_arc.fetch_add(1, Ordering::AcqRel);
        scan_cancel_arc.store(false, Ordering::Relaxed);

        Ok((library_dir, new_cfg.library.name.clone()))
    })
    .await
    {
        Ok((dir, name)) => {
            // 配置兼容状态是启动快照，切库后必须按目标库重算，否则设置页显示旧库信息。
            let new_lib_path = dir.join(".mt").join("config.toml");
            {
                let mut cs = st.config_status.lock().unwrap();
                config::ConfigStatus::refresh_library_side(&mut cs, &new_lib_path, &dir);
            }
            axum::Json(serde_json::json!({
                "ok": true,
                "library_dir": dir.to_string_lossy(),
                "library_name": name
            }))
            .into_response()
        }
        Err(e) => err_json(&e.to_string()),
    }
}

/// 插件静态描述表（轻量通用化）。新增插件只需在此登记一项，并在下方 `plugin_*` 分支补配置读写。
struct PluginDescriptor {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    /// 原生选文件对话框标题（中文 / 英文，v1.8.17 起跟随界面语言）。
    pick_title: &'static str,
    pick_title_en: &'static str,
    /// 文件过滤器：（显示名, 扩展名列表）；`None` = 不限制（Unix 可执行文件通常无扩展名）。
    file_filter: Option<(&'static str, &'static [&'static str])>,
    /// true = 选中后复制到 plugin 目录再引用（ncm 单文件工具）；
    /// false = 只记录所选路径、不复制（FFmpeg，可能有同目录 DLL 依赖且体积大）。
    copy_on_pick: bool,
}

/// 选工具对话框的扩展名过滤：Windows 仅提示 `.exe`；Unix 不限制扩展名。
#[cfg(windows)]
const PLUGIN_FILE_FILTER: Option<(&str, &[&str])> = Some(("可执行文件", &["exe"]));
#[cfg(not(windows))]
const PLUGIN_FILE_FILTER: Option<(&str, &[&str])> = None;

/// 当前已登记的插件（v1.8.5：ncm 自定义工具 + transcode（FFmpeg 转码））。
const PLUGIN_DESCRIPTORS: &[PluginDescriptor] = &[
    PluginDescriptor {
        id: "ncm",
        name: "NCM插件",
        description: "需自备 ncmdump 工具",
        pick_title: "选择 NCM 解密工具（ncmdump）",
        pick_title_en: "Select NCM decrypt tool (ncmdump)",
        file_filter: PLUGIN_FILE_FILTER,
        copy_on_pick: true,
    },
    PluginDescriptor {
        id: "transcode",
        name: "音频转码",
        description: "需自备 FFmpeg 可执行文件（仅记录路径，不复制文件）",
        pick_title: "选择 FFmpeg 可执行文件",
        pick_title_en: "Select FFmpeg executable",
        file_filter: PLUGIN_FILE_FILTER,
        copy_on_pick: false,
    },
];

/// 按 id 查插件描述；未知 id 返回 None。
fn find_plugin(id: &str) -> Option<&'static PluginDescriptor> {
    PLUGIN_DESCRIPTORS.iter().find(|p| p.id == id)
}

/// v1.8.6：按所选文件名自动识别插件类型。
/// - `ffmpeg(.exe)` → transcode（仅记录路径）；
/// - `ncmdump` / `ncmpy` 等登记工具名 → ncm（复制到 plugin 目录）；
/// - 其它文件名返回 None，由调用方报可识别错误，不修改配置。
fn detect_plugin_id_for_path(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if crate::ffmpeg::FFMPEG_NAMES.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
        return Some("transcode");
    }
    if crate::encrypted::spec_for_tool(path).map(|s| s.id) == Some("ncmdump") {
        return Some("ncm");
    }
    None
}

// 插件配置读写按 id 分派（ncm → [ncm]，transcode → [transcode]）。
fn plugin_path(cfg: &Config, id: &str) -> Option<PathBuf> {
    match id {
        "ncm" => Some(cfg.converter.tool_path.clone()),
        "transcode" => Some(cfg.transcode.tool_path.clone()),
        _ => None,
    }
}
fn plugin_enabled(cfg: &Config, id: &str) -> Option<bool> {
    match id {
        "ncm" => Some(cfg.converter.enabled),
        "transcode" => Some(cfg.transcode.enabled),
        _ => None,
    }
}
fn plugin_apply_install(cfg: &mut Config, id: &str, path: &Path) -> bool {
    match id {
        "ncm" => { cfg.converter.tool_path = path.to_path_buf(); cfg.converter.enabled = true; true }
        "transcode" => { cfg.transcode.tool_path = path.to_path_buf(); cfg.transcode.enabled = true; true }
        _ => false,
    }
}
fn plugin_apply_enabled(cfg: &mut Config, id: &str, enabled: bool) -> bool {
    match id {
        "ncm" => { cfg.converter.enabled = enabled; true }
        "transcode" => { cfg.transcode.enabled = enabled; true }
        _ => false,
    }
}

/// 重扫命中的工具路径写回配置（仅路径，不碰 enabled，避免重新打开用户手动关闭的插件）。
/// 返回是否实际写入，供调用方决定是否落盘。
fn plugin_apply_detected(cfg: &mut Config, id: &str, path: &Path) -> bool {
    match id {
        "ncm" if cfg.converter.tool_path != path => { cfg.converter.tool_path = path.to_path_buf(); true }
        "transcode" if cfg.transcode.tool_path != path => { cfg.transcode.tool_path = path.to_path_buf(); true }
        _ => false,
    }
}

/// 从工具文件名提取版本（如 ncmdump-1.5.1.exe → 1.5.1），失败留空由前端显示「—」。
fn plugin_version_from_path(tool: &Path) -> String {
    let stem = tool.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let digits: String = stem.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let parts: Vec<&str> = digits.split('.').filter(|s| !s.is_empty()).collect();
    if (2..=4).contains(&parts.len()) { digits } else { String::new() }
}

/// 插件管理列表（按 id 分派；当前仅 NCM 转换器一项）。
/// 每次查询对 plugin 目录做一次真实重扫：探测到工具即更新 cfg.tool_path 并落盘
/// （只改路径、不碰 enabled，避免把用户手动关闭的插件重新打开），使「重新检测」闭环。
/// installed = 工具文件存在且位于 plugin 目录；enabled = 用户开关；ready = 两者皆真。
async fn plugins_list_handler(State(st): State<AppState>) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let mut cfg = st.cfg.lock().unwrap().clone();
    let mut dirty = false;
    if let Some(ref found) = crate::config::detect_converter_tool() {
        dirty |= plugin_apply_detected(&mut cfg, "ncm", found);
    }
    // v1.8.5：FFmpeg 自动探测（配置路径 → plugin 目录 → exe 同目录 → PATH）。
    if let Some(found) = crate::ffmpeg::detect_ffmpeg(&cfg.transcode.tool_path) {
        dirty |= plugin_apply_detected(&mut cfg, "transcode", &found);
    }
    if dirty {
        let app_cp = st.app_config_path.lock().unwrap().clone();
        if let Err(e) = config::save_plugin_in_place(&app_cp, &cfg.converter, &cfg.transcode) {
            return err_json(&format!("保存插件探测结果失败：{e}"));
        }
        *st.cfg.lock().unwrap() = cfg.clone();
    }
    let plugins: Vec<serde_json::Value> = PLUGIN_DESCRIPTORS
        .iter()
        .map(|spec| {
            let tool = plugin_path(&cfg, spec.id).unwrap_or_default();
            let enabled = plugin_enabled(&cfg, spec.id).unwrap_or(false);
            let file_name = tool.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let (installed, version, missing_encoders): (bool, String, Vec<String>) = if spec.copy_on_pick {
                // v1.8.17：installed 与状态栏 `tool_ready()` 同口径（可执行文件存在即可，不再要求位于 plugin/）。
                // 用户手工/旧版配置把工具放在别处时，此前插件页显示「未安装」而实际转换可用。
                let installed = crate::is_executable_file(&tool);
                (installed, plugin_version_from_path(&tool), Vec::new())
            } else {
                let installed = crate::is_executable_file(&tool);
                let info = if installed { crate::ffmpeg::probe_ffmpeg(&tool) } else { None };
                let mut missing: Vec<String> = Vec::new();
                if let Some(ref info) = info {
                    for t in [
                        crate::transcode::TranscodeTarget::Mp3,
                        crate::transcode::TranscodeTarget::Flac,
                        crate::transcode::TranscodeTarget::Wav,
                        crate::transcode::TranscodeTarget::M4a,
                        crate::transcode::TranscodeTarget::Opus,
                        crate::transcode::TranscodeTarget::Alac,
                        crate::transcode::TranscodeTarget::Wma,
                        crate::transcode::TranscodeTarget::Aiff,
                    ] {
                        for e in crate::ffmpeg::required_encoders(t) {
                            if !info.has_encoder(e) && !missing.iter().any(|m| m == e) {
                                missing.push((*e).to_string());
                            }
                        }
                    }
                }
                (installed, info.map(|i| i.version).unwrap_or_default(), missing)
            };
            // v1.8.17：能力规格按工具文件名查 `encrypted::CONVERTERS`（id 为 ncmdump/musickey）；
            // 此前用 spec.id（ncm/transcode）查恒不命中，callable 恒 true、formats 恒空、priority 恒 0。
            let caps = if spec.id == "ncm" { crate::encrypted::spec_for_tool(&tool) } else { None };
            let callable = caps.map(|c| c.callable).unwrap_or(true);
            let ready = if spec.copy_on_pick { installed && enabled && callable } else { installed && enabled };
            let mut v = serde_json::json!({
                "id": spec.id,
                "name": spec.name,
                "description": spec.description,
                "formats": caps.map(|c| c.formats).unwrap_or(&[]),
                "priority": caps.map(|c| c.priority).unwrap_or(0),
                "callable": callable,
                "installed": installed,
                "enabled": enabled,
                "ready": ready,
                "version": version,
                "file_name": file_name,
                "path": tool.to_string_lossy(),
                "dir": crate::config::plugin_dir().to_string_lossy(),
            });
            if !spec.copy_on_pick {
                v["missing_encoders"] = serde_json::json!(missing_encoders);
            }
            v
        })
        .collect();
    axum::Json(serde_json::json!({ "ok": true, "plugins": plugins })).into_response()
}

/// v1.8.11：导出完成后「打开文件夹」的参数校验（纯函数，便于单测）。
/// 只接受非空绝对路径且目标必须已是目录，避免拼错路径或相对路径打开到意外位置。
fn normalize_open_folder_path(raw: &str) -> std::result::Result<PathBuf, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("文件夹路径为空".to_string());
    }
    let p = PathBuf::from(t);
    if !p.is_absolute() {
        return Err(format!("不是绝对路径：{t}"));
    }
    if !p.is_dir() {
        return Err(format!("文件夹不存在：{t}"));
    }
    Ok(p)
}

/// v1.8.11：在系统文件管理器中打开导出文件夹（与 `/api/plugins/open-dir` 同范式）。
async fn open_folder_handler(axum::Json(body): axum::Json<OpenFolderReq>) -> Response {
    let dir = match normalize_open_folder_path(&body.path) {
        Ok(d) => d,
        Err(e) => return err_json(&e),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = crate::silent_command("explorer.exe");
        // 引号只包路径，兼容带空格的目录（与 reveal_explorer_arg 同一约定）。
        cmd.raw_arg(format!("\"{}\"", dir.display()));
        if let Err(e) = cmd.spawn() {
            return err_json(&format!("无法打开资源管理器：{e}"));
        }
    }
    #[cfg(not(windows))]
    {
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        if let Err(e) = std::process::Command::new(opener).arg(&dir).spawn() {
            return err_json(&format!("无法打开文件夹：{e}"));
        }
    }
    axum::Json(serde_json::json!({
        "ok": true,
        "path": dir.display().to_string(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct OpenFolderReq {
    path: String,
}

#[cfg(test)]
mod open_folder_tests {
    use super::normalize_open_folder_path;

    #[test]
    fn open_folder_path_validation() {
        assert!(normalize_open_folder_path("").is_err());
        assert!(normalize_open_folder_path("   ").is_err());
        assert!(normalize_open_folder_path("relative/dir").is_err());
        let missing = std::env::temp_dir().join("kqk-not-exists-open-folder-test");
        assert!(normalize_open_folder_path(&missing.display().to_string()).is_err());
        let ok = normalize_open_folder_path(&std::env::temp_dir().display().to_string()).unwrap();
        assert_eq!(ok, std::env::temp_dir());
    }
}

/// 打开插件目录（资源管理器）：与 `/api/tracks/reveal` 同范式，走本地 REST + explorer.exe，
/// 不依赖前端 Tauri IPC `plugin:shell|open`（该路径传本地目录曾静默无反应）。
/// 路径由后端 `config::plugin_dir()` 权威给出，忽略前端输入，天然防路径穿越。
async fn plugin_open_dir_handler() -> Response {
    let dir = crate::config::plugin_dir();
    // 目录通常不存在时先创建（首次安装前用户也可能想查看位置）。
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err_json(&format!("无法创建插件目录：{e}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = crate::silent_command("explorer.exe");
        // 引号只包路径，兼容带空格的目录（与 reveal_explorer_arg 同一约定）。
        cmd.raw_arg(format!("\"{}\"", dir.display()));
        if let Err(e) = cmd.spawn() {
            return err_json(&format!("无法打开资源管理器：{e}"));
        }
    }
    #[cfg(not(windows))]
    {
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        if let Err(e) = std::process::Command::new(opener).arg(&dir).spawn() {
            return err_json(&format!("无法打开文件夹：{e}"));
        }
    }
    axum::Json(serde_json::json!({
        "ok": true,
        "path": dir.to_string_lossy(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PluginToggleRequest {
    id: String,
    enabled: bool,
}

/// 开启 / 关闭插件：只改 enabled，工具文件保留在 plugin 目录，随时可恢复。
async fn plugin_toggle_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<PluginToggleRequest>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    if find_plugin(&body.id).is_none() {
        return err_json("未知插件");
    }
    let mut cfg = st.cfg.lock().unwrap().clone();
    if !plugin_apply_enabled(&mut cfg, &body.id, body.enabled) {
        return err_json("未知插件");
    }
    let app_cp = st.app_config_path.lock().unwrap().clone();
    if let Err(e) = config::save_plugin_in_place(&app_cp, &cfg.converter, &cfg.transcode) {
        return err_json(&format!("保存配置失败：{e}"));
    }
    *st.cfg.lock().unwrap() = cfg;
    axum::Json(serde_json::json!({ "ok": true, "enabled": body.enabled })).into_response()
}

#[derive(Deserialize)]
struct PluginInstallRequest {
    /// 要安装的插件 id；缺省 ncm，兼容旧前端无 body 的 POST。
    #[serde(default = "default_plugin_id")]
    id: String,
}
fn default_plugin_id() -> String { "ncm".to_string() }

/// 安装插件（按 id 分派；`id = "auto"` 时按所选文件名自动识别 NCM / FFmpeg）：
/// 原生选文件 → 复制到 `<exe目录>/plugin/`（ncm）或只记录路径（transcode）→ 写配置并启用。
/// 复制是必然动作，前端无需也不应指定路径。**安装不触发任何转换**（积压由显式端点处理）。
async fn plugin_install_handler(
    State(st): State<AppState>,
    body: Option<axum::Json<PluginInstallRequest>>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let _dialog_permit = dialog_gate().acquire().await.expect("dialog gate closed");
    let requested_id = body.map(|axum::Json(b)| b.id).unwrap_or_else(default_plugin_id);
    let auto = requested_id == "auto";
    let explicit_spec = if auto {
        None
    } else {
        let Some(spec) = find_plugin(&requested_id) else {
            return err_json("未知插件");
        };
        Some(spec)
    };
    let init_dir = crate::config::app_dir();
    let en = ui_locale_is_en(&st.cfg.lock().unwrap());
    let pick_title = explicit_spec
        .map(|s| ui_tr(en, s.pick_title, s.pick_title_en).to_string())
        .unwrap_or_else(|| {
            ui_tr(en, "选择插件文件（ncmdump / ncmpy / ffmpeg）", "Select plugin file (ncmdump / ncmpy / ffmpeg)")
                .to_string()
        });
    let filter = explicit_spec.map(|s| s.file_filter).unwrap_or(PLUGIN_FILE_FILTER);
    let picked = blocking(move || {
        let mut dlg = rfd::FileDialog::new()
            .set_title(&pick_title)
            .set_directory(init_dir);
        if let Some((label, exts)) = filter {
            // 过滤名跟随界面语言：Windows 上该标签对用户可见；Unix 无过滤（None）不涉及。
            let label = if en { "Executable" } else { label };
            dlg = dlg.add_filter(label, exts);
        }
        dlg.pick_file()
    })
    .await;
    let Some(src) = picked else {
        restore_focus_after_dialog();
        return axum::Json(serde_json::json!({ "ok": true, "canceled": true })).into_response();
    };
    let spec = match explicit_spec {
        Some(spec) => spec,
        None => match detect_plugin_id_for_path(&src).and_then(find_plugin) {
            Some(spec) => spec,
            None => {
                restore_focus_after_dialog();
                return err_json("无法识别的插件文件：请选择 ncmdump / ncmpy 或 ffmpeg 可执行文件");
            }
        },
    };

    let dst = if spec.copy_on_pick {
        let dir = crate::config::plugin_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            restore_focus_after_dialog();
            return err_json(&format!("创建 plugin 目录失败：{e}"));
        }
        let dst = dir.join(src.file_name().unwrap_or_default());
        if let Err(e) = std::fs::copy(&src, &dst) {
            restore_focus_after_dialog();
            return err_json(&format!("复制工具失败：{e}"));
        }
        // 类 Unix：用户下载的工具可能丢了执行位；安装即补上可执行权限，避免装完仍不可用。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dst)
                .map(|m| m.permissions().mode() | 0o111)
                .unwrap_or(0o755);
            let _ = std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(mode));
        }
        dst
    } else {
        // v1.8.5：FFmpeg 只记录路径、不复制文件；类 Unix 选中文件必须已有可执行权限。
        if !crate::is_executable_file(&src) {
            restore_focus_after_dialog();
            return err_json("所选文件不可执行（缺少执行权限），请先执行 chmod +x 或选择可执行文件");
        }
        src
    };
    restore_focus_after_dialog();

    let mut cfg = st.cfg.lock().unwrap().clone();
    if !plugin_apply_install(&mut cfg, spec.id, &dst) {
        return err_json("未知插件");
    }
    let tool_ready = if spec.copy_on_pick { cfg.converter.tool_ready() } else { cfg.transcode.ready() };
    let app_cp = st.app_config_path.lock().unwrap().clone();
    if let Err(e) = config::save_plugin_in_place(&app_cp, &cfg.converter, &cfg.transcode) {
        return err_json(&format!("保存配置失败：{e}"));
    }
    *st.cfg.lock().unwrap() = cfg;

    // 安装只负责安装：不扫描、不转换、不上报进度。积压由 /api/ncm/backlog 显式触发。
    axum::Json(serde_json::json!({
        "ok": true,
        "id": spec.id,
        "tool_path": dst.to_string_lossy(),
        "tool_ready": tool_ready
    }))
    .into_response()
}

#[derive(Deserialize)]
struct EncryptedOrganizeRequest {
    /// 要处理的散落 .ncm 绝对路径列表（前端把扫描结果原样传回）。
    #[serde(default)]
    paths: Vec<String>,
}

/// 处理扫描发现的散落加密文件：原始文件一律不删不挪。
/// 有工具：复制一份到 .mt/convert 转换 → 音频按结构归位入库 → 清理中转副本，原件留原地；
/// 无工具：跳过、原件留原地。处理完成后清空共享散件列表；失败文件下次扫描会再次发现。
async fn encrypted_organize_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<EncryptedOrganizeRequest>,
) -> Response {
    if body.paths.is_empty() {
        return err_json("未指定要处理的加密文件");
    }
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let paths = body.paths.clone();
    let tracker = st.import_progress.clone();
    if !tracker.try_start("散落加密文件整理", "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st); // v1.0.0：在途任务计数，切库 drain 等待
    let t = tracker.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || -> Result<import::ImportResult> {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        let c = conn.lock().unwrap();
        let mut r = import::ImportResult::default();
        for p in &paths {
            let pb = PathBuf::from(p);
            if !pb.is_file() || !crate::encrypted::is_encrypted(&pb) {
                r.skipped += 1; // 已被移动/非加密文件：跳过（下次扫描自然消失）
                continue;
            }
            if let Some(platform) = crate::encrypted::platform_of(&pb) {
                r.platform_counts.add(platform);
            }
            let fname = pb
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            t.begin_file(&fname);
            // Copy 强制不删挪原始加密文件（原件留源曲源）。
            match import::import_encrypted_with_progress(
                &cfg,
                &c,
                &pb,
                import::ImportMode::Copy,
                Origin::EncryptedBackfill,
                &t,
            ) {
                Ok(import::ImportOutcome::Imported) => {
                    r.imported += 1;
                    // v0.24.2：回读新入库 local_id 供 EQ 精准排队（不扫全库）。
                    let local_id = db::get_track_by_path(&c, &pb.to_string_lossy())
                        .ok().flatten().map(|v| v.local_id);
                    r.outcomes.push(import::FileOutcome {
                        fname: fname.clone(), status: "imported".into(), local_id, reason: String::new(),
                    });
                    t.end_file(crate::progress::EntryStatus::Imported);
                }
                Ok(import::ImportOutcome::Skipped) => {
                    r.skipped += 1;
                    r.outcomes.push(import::FileOutcome {
                        fname: fname.clone(), status: "skipped".into(), local_id: None, reason: String::new(),
                    });
                    t.end_file(crate::progress::EntryStatus::Skipped);
                }
                Ok(import::ImportOutcome::Held) => {
                    // 重复已挂起：落盘等 GUI 批量对比，不就地默认保留第一个（W7–W13）。
                    r.held += 1;
                    r.outcomes.push(import::FileOutcome {
                        fname: fname.clone(), status: "held".into(), local_id: None, reason: String::new(),
                    });
                    t.end_file(crate::progress::EntryStatus::Held);
                }
                Err(e) => {
                    eprintln!("散落加密文件处理失败 {}: {}", pb.display(), e);
                    r.failed += 1;
                    t.log(
                        crate::progress::ImportAction::Convert,
                        &fname,
                        crate::progress::EntryStatus::Failed,
                        &e.to_string(),
                    );
                    t.end_file(crate::progress::EntryStatus::Failed);
                }
            }
        }
        Ok(r)
    })
    .await;
    tracker.finish();
    let res = match res {
        Ok(r) => r,
        Err(e) => return err_json(&e.to_string()),
    };
    // 清空共享散件列表：已处理的自然消失；失败/用户遗留的由下次扫描重新发现。
    st.last_encrypted_found.lock().unwrap().clear();
    enqueue_eq_for_import(&st, &res.outcomes); // v0.24.2：只排本次入库曲目，不扫全库
    axum::Json(serde_json::json!({
        "ok": true,
        "imported": res.imported,
        "skipped": res.skipped,
        "blacklist_skipped": res.blacklist_skipped,
        "blacklist_titles": res.blacklist_titles,
        "ncm_skipped": res.encrypted_skipped,
        "encrypted_skipped": res.encrypted_skipped,
        "platform_counts": res.platform_counts,
        "failed": res.failed,
        "held": res.held,
        "outcomes": res.outcomes
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ReorganizeRequest {
    scheme: String,
}

/// 一次重组移动的记录：(local_id, 音频旧路径, 音频新路径, 歌词旧路径)。
/// 歌词旧路径记录的是 `find_sidecar` 实际命中的文件（可能大小写不同），
/// 新路径由音频新路径 `with_extension("lrc")` 推导，不入库（见 lyrics.rs 约定）。
type ReorgMove = (i64, PathBuf, PathBuf, Option<PathBuf>);

/// 切换文件结构方案时全量重组（docs/05 §4c）：按新方案移动音频 + 同名歌词并更新 DB。
/// 复用全局 `import_progress`：支持暂停（协作式挂起）/ 停止（整体回滚），失败亦整体回滚。
async fn reorganize_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<ReorganizeRequest>,
) -> Response {
    let scheme = body.scheme.trim().to_string();
    if !config::LibraryConfig::is_valid_scheme(&scheme) {
        return err_json(&format!("未知文件结构方案：{scheme}"));
    }
    // 全局一份进度跟踪器：已有导入 / 重组在跑时拒绝，避免两套任务互相取消、进度串台。
    if st.import_progress.snapshot().running {
        return err_json("已有导入或重组任务正在进行，请等待完成后再试");
    }
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let cp_arc = st.config_path.clone();
    let scheme_inner = scheme.clone();
    let tracker = st.import_progress.clone();
    if !tracker.try_start("曲库重组（扫描中）", "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st); // v1.0.0：在途任务计数，切库 drain 等待
    let t = tracker.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);

    match blocking(move || -> Result<serde_json::Value> {
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        let c = conn.lock().unwrap();
        let rows = db::list_tracks(&c, None, None, false, false)?;
        let mut cfg = cfg;
        cfg.library.file_scheme = scheme_inner;
        t.set_total(rows.len() as u32);
        t.set_source("曲库重组（移动中）");
        let mut moved: u32 = 0;
        let mut mapping: Vec<ReorgMove> = Vec::new();
        let mut pruned: u32 = 0;
        let root = cfg.paths.download_root.clone();
        // v0.17.3：转换中转在 .mt/convert（被 .mt 排除规则覆盖），重组时保护该目录。
        let protected = cfg.paths.convert_dir.clone();
        let mut cancelled = false;

        for item in rows {
            t.wait_if_paused();
            if t.is_cancelled() {
                cancelled = true;
                break;
            }
            let old = PathBuf::from(&item.file_path);
            if !old.exists() {
                t.advance();
                continue;
            }
            let ext = old
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let new = library::target_path(
                &cfg,
                item.artist.as_deref().unwrap_or(""),
                item.album.as_deref().unwrap_or(""),
                &item.name,
                &ext,
            );
            if new == old {
                t.advance();
                continue;
            }
            t.begin_file(&old.to_string_lossy());
            t.set_action(crate::progress::ImportAction::Move);

            let old_lrc = crate::lyrics::find_sidecar(&old);
            let new_lrc = old_lrc.as_ref().map(|_| new.with_extension("lrc"));
            if let Some(parent) = new.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    rollback_reorg(&c, &mapping);
                    anyhow::bail!("创建目标目录失败，已回滚：{e}");
                }
            }
            if let Err(e) = std::fs::rename(&old, &new) {
                rollback_reorg(&c, &mapping);
                anyhow::bail!("重组移动失败，已回滚：{e}");
            }
            if let (Some(src_lrc), Some(dst_lrc)) = (&old_lrc, &new_lrc) {
                if src_lrc != dst_lrc {
                    let _ = std::fs::remove_file(dst_lrc);
                    if let Err(e) = std::fs::rename(src_lrc, dst_lrc) {
                        let _ = std::fs::rename(&new, &old);
                        rollback_reorg(&c, &mapping);
                        anyhow::bail!("歌词移动失败，已回滚：{e}");
                    }
                }
            }
            if let Err(e) = db::update_file_path(&c, item.local_id, &new.to_string_lossy()) {
                let _ = std::fs::rename(&new, &old);
                if let (Some(src_lrc), Some(dst_lrc)) = (&old_lrc, &new_lrc) {
                    if src_lrc != dst_lrc {
                        let _ = std::fs::rename(dst_lrc, src_lrc);
                    }
                }
                rollback_reorg(&c, &mapping);
                anyhow::bail!("重组更新数据库失败，已回滚：{e}");
            }
            mapping.push((item.local_id, old.clone(), new, old_lrc));
            moved += 1;
            t.advance();
            t.end_file(crate::progress::EntryStatus::Imported);
            // 随时清理：旧目录链一旦空了就逐层删，止于库根 / download/ 保护目录。
            if let Some(parent) = old.parent() {
                pruned += prune_empty_dirs_upward(&root, parent, &protected) as u32;
            }
        }

        if cancelled {
            t.set_source("曲库重组（回滚中）");
            let rolled_back = rollback_reorg(&c, &mapping);
            drop(c);
            t.set_source("曲库重组（已停止并回滚）");
            t.finish();
            return Ok(serde_json::json!({
                "ok": true, "cancelled": true, "moved": 0, "rolled_back": rolled_back
            }));
        }

        t.set_source("曲库重组（清理空目录）");
        // 完成时兜底：最后再扫一遍旧目录链，清掉重组过程中才变空的目录。
        for (_, old, _, _) in &mapping {
            if let Some(parent) = old.parent() {
                pruned += prune_empty_dirs_upward(&root, parent, &protected) as u32;
            }
        }
        drop(c);
        // 持久化新 scheme 到曲库配置 <曲库>/.mt/config.toml（曲库级）。
        let cp = cp_arc.lock().unwrap().clone();
        cfg.save_library(&cp)?;
        t.set_source("曲库重组（完成）");
        t.finish();
        Ok(serde_json::json!({ "ok": true, "moved": moved, "pruned": pruned }))
    })
    .await
    {
        Ok(v) => {
            let cancelled = v.get("cancelled").and_then(|x| x.as_bool()).unwrap_or(false);
            if !cancelled {
                // 同步运行态 scheme（仅成功且未取消时）。
                let mut g = st.cfg.lock().unwrap();
                g.library.file_scheme = scheme;
            }
            axum::Json(v).into_response()
        }
        // 失败路径也要让跟踪器收敛，否则前端会一直轮询一个永远不会完成的快照。
        Err(e) => {
            tracker.finish();
            err_json(&e.to_string())
        }
    }
}

/// 从 `start` 向上逐层删除因重组而变空的目录，止于曲库根 / download/ 保护目录。
/// 返回实际删除的目录数。清理失败一律忽略（空目录残留不影响数据正确性）。
fn prune_empty_dirs_upward(root: &Path, start: &Path, protected: &Path) -> usize {
    let mut cur = start.to_path_buf();
    let mut n = 0;
    loop {
        if cur == root || !cur.starts_with(root) || cur == protected {
            break;
        }
        match std::fs::read_dir(&cur) {
            Ok(mut it) => {
                if it.next().is_some() {
                    break;
                }
            }
            Err(_) => break,
        }
        if std::fs::remove_dir(&cur).is_err() {
            break;
        }
        n += 1;
        match cur.parent() {
            Some(p) => cur = p.to_path_buf(),
            None => break,
        }
    }
    n
}

/// 重组失败 / 停止时的整体回滚：还原音频与歌词、恢复 DB 路径，重建被清理掉的旧目录。
fn rollback_reorg(conn: &Connection, mapping: &[ReorgMove]) -> usize {
    let mut restored = 0;
    for (id, old, new, old_lrc) in mapping {
        if let Some(parent) = old.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if new.exists() && std::fs::rename(new, old).is_ok() {
            restored += 1;
        }
        if let Some(src_lrc) = old_lrc {
            let dst_lrc = new.with_extension("lrc");
            if src_lrc != &dst_lrc && dst_lrc.exists() {
                let _ = std::fs::rename(&dst_lrc, src_lrc);
            }
        }
        let _ = db::update_file_path(conn, *id, &old.to_string_lossy());
    }
    restored
}

async fn pick_library_directory_handler(State(st): State<AppState>) -> Response {
    let _dialog_permit = dialog_gate().acquire().await.expect("dialog gate closed");
    let (current_dir, en) = {
        let g = st.cfg.lock().unwrap();
        (g.paths.download_root.clone(), ui_locale_is_en(&g))
    };
    let resp = match blocking(move || {
        rfd::FileDialog::new()
            .set_title(ui_tr(en, "选择本地曲库目录", "Select library folder"))
            .set_directory(current_dir)
            .pick_folder()
    })
    .await
    {
        Some(path) => axum::Json(serde_json::json!({
            "ok": true,
            "path": path.to_string_lossy()
        }))
        .into_response(),
        None => axum::Json(serde_json::json!({
            "ok": true,
            "canceled": true
        }))
        .into_response(),
    };
    restore_focus_after_dialog();
    resp
}

/// 读取当前歌曲列表显示列（有序可见列 key）。
async fn columns_get_handler(State(st): State<AppState>) -> Response {
    let cols = st.cfg.lock().unwrap().ui.track_columns.clone();
    axum::Json(serde_json::json!({ "ok": true, "columns": cols })).into_response()
}

/// 保存歌曲列表显示列（有序可见列 key 列表，顺序即显示顺序）。
async fn columns_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let allowed: std::collections::HashSet<String> =
        crate::config::all_track_column_keys().into_iter().collect();
    let cols: Vec<String> = body
        .get("columns")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .filter(|s| allowed.contains(s))
                .collect()
        })
        .unwrap_or_default();
    if cols.is_empty() {
        return axum::Json(serde_json::json!({ "ok": false, "error": "至少保留一列" }))
            .into_response();
    }
    // 显示列属 app 级偏好 → 写 app 配置文件（kqk-app.toml）。
    let app_cp = st.app_config_path.lock().unwrap().clone();
    // v1.8.17：先改副本写盘成功后再替换内存，写盘失败时内存配置保持原值（与 ui-prefs 同口径）。
    let mut next_ui = st.cfg.lock().unwrap().ui.clone();
    next_ui.track_columns = cols.clone();
    // 打上「用户显式保存过」标记：后续启动时不再自动回填任何时间列，
    // 用户主动隐藏导入时间 / 主动打开创建时间的选择都能被完整保留。
    next_ui.track_columns_saved = true;
    next_ui.sanitize();
    // 与布局 / 列宽一致走「[ui] 段就地更新」：不要 save_app() 整份重写，
    // 否则用户在 app 配置里手写的注释 / 未知键会被这次勾选操作抹掉。
    if let Err(e) = config::save_ui_in_place(&app_cp, &next_ui) {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") }))
            .into_response();
    }
    {
        let mut g = st.cfg.lock().unwrap();
        g.ui.track_columns = cols.clone();
        g.ui.track_columns_saved = true;
        g.ui.sanitize();
    }
    axum::Json(serde_json::json!({ "ok": true, "columns": cols })).into_response()
}

// ---------- FR-30：版本检测诊断日志 ----------

/// 检测成功后把「本地版本 / 远端版本」写一行到 `<曲库>/.mt/app.log`。
///
/// 前端只在**检测成功**时发此请求；失败 / 超时 / 超限 / 非法 tag 一律静默不发，
/// 因此日志里不会出现网络噪声。请求体只接受两个三段数字版本号（可带 `v` 前缀、长度 ≤ 24），
/// 其它内容一律忽略——防止把任意文本写进本地日志，也杜绝任何曲库 / 机器 / 用户信息流入。
async fn update_check_log_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    fn clean_version(v: Option<&serde_json::Value>) -> Option<String> {
        let s = v?.as_str()?;
        if s.len() > 24 { return None; }
        let t = s.trim().strip_prefix('v').unwrap_or_else(|| s.trim());
        let parts: Vec<&str> = t.split('.').collect();
        let valid = parts.len() == 3
            && parts.iter().all(|p| !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()));
        if valid { Some(t.to_string()) } else { None }
    }
    if let (Some(local), Some(remote)) = (clean_version(body.get("local")), clean_version(body.get("remote"))) {
        let cfg = st.cfg.lock().unwrap();
        crate::log::event(&cfg, "update-check", &format!("local={local} remote={remote}"));
    }
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

// ---------- 界面偏好（列宽比例 + 外观与交互）----------

/// 读取界面偏好：歌曲列表各列宽度占比（%，总和 100）
/// + 外观主题方案（theme / skin_* / lyrics_opacity / skin_blur；accent / skin_accent 为 #37 恢复的主题色字段，
///   前端首屏脚本 / applyAppearance() 消费；自定义皮肤图片本体不落配置）+ FR-30 联网四键（network_enabled / update_check_enabled /
///   update_source / update_check_interval，默认全关）。
async fn ui_prefs_get_handler(State(st): State<AppState>) -> Response {
    let ui = st.cfg.lock().unwrap().ui.clone();
    axum::Json(serde_json::json!({
        "ok": true,
        "column_widths": ui.widths_map(),
        "trash_column_widths": ui.trash_widths_map(),
        "appearance": appearance_json(&ui),
        "language": ui.language,
        "search_history": ui.search_history.clone(),
        "last_export_dir": ui.last_export_dir.clone(),
        "auto_playlist_count": ui.auto_playlist_count,
        "sidebar_width": ui.sidebar_width,
        "group_width": ui.group_width,
        "sidebar_collapsed": ui.sidebar_collapsed,
        "group_collapsed": ui.group_collapsed,
        "browse_group_expanded": ui.browse_group_expanded,
        "volume": ui.volume,
        "muted": ui.muted,
        "lyrics_opacity": ui.lyrics_opacity,
        "skin_blur": ui.skin_blur,
        "layout_skin": ui.layout_skin,
        // FR-30：联网总闸 / 版本检测四键随偏好一起读回。
        "network_enabled": ui.network_enabled,
        "update_check_enabled": ui.update_check_enabled,
        "update_source": ui.update_source,
        "update_check_interval": ui.update_check_interval,
        // 交互增强 b 级：托盘最小化 / 关闭行为开关。
        "close_to_tray": ui.close_to_tray,
        "minimize_to_tray": ui.minimize_to_tray,
        // v0.25.0：回收站 30 天自动清理开关（默认 true）。
        "trash_auto_clean": ui.trash_auto_clean,
    }))
    .into_response()
}

/// 把 `UiConfig` 里的外观字段打包成前端可直接消费的对象。
fn appearance_json(ui: &config::UiConfig) -> serde_json::Value {
    serde_json::json!({
        "theme": ui.theme,
        "language": ui.language,
        "system_locale": app::system_locale(),
        "accent": ui.accent,
        "skin_type": ui.skin_type,
        "skin_preset": ui.skin_preset,
        "skin_accent": ui.skin_accent,
        "saved": ui.appearance_saved,
        // 布局：classic / modern（与底层背景皮肤 skin_type 正交）。
        "layout_skin": ui.layout_skin,
        // FR-29：两个可调数值也走同一份注入（首屏脚本据此预设 CSS 变量，避免启动闪烁）。
        "lyrics_opacity": ui.lyrics_opacity,
        "skin_blur": ui.skin_blur,
        // v0.20.8：主题风格（首屏脚本预设 data-visual-theme / --bg-alpha 防闪）。
        "visual_theme": ui.visual_theme,
    })
}

/// 请求体（三段均可选，只提交需要变更的部分）：
/// ```json
/// { "column_widths": { "name": 34.5 },
///   "appearance": { "theme": "dark", "accent": "#7e57c2",
///                   "skin_type": "preset", "skin_preset": "purple", "skin_accent": "#7e57c2",
///                   "lyrics_opacity": 82, "skin_blur": 18 } }
/// ```
/// - `column_widths`：列 key → 占比（%）；写入后统一归一化（总和 100，单列 ≥ 4%）。
///   失效键（旧版 `layout_styles` / `detail_collapsed`）被静默忽略，不报错、不重建配置。
/// - `appearance`：主题方案；非法值交给 `UiConfig::sanitize()` 回退，空串表示恢复默认。
///   `accent` / `skin_accent` 自 #37 起恢复消费（手动主题色 / 皮肤自动取色，均为 #RRGGBB）；
///   `lyrics_opacity` / `skin_blur` 为数值型，缺失时保持原值，越界由 `config::clamp_*` 钳制。
/// - `network_enabled` / `update_check_enabled`：布尔总闸与子项（FR-30，默认 false）。
/// - `update_source` / `update_check_interval`：枚举字符串，非法值由 `config::clamp_update_*` 回退默认。
///   全部为部分更新语义，缺失键保持原值。
///
/// 落盘走 `config::save_ui_in_place`：只就地替换 `[ui]` 段，其余内容（注释 / 未知键 / 键序）原样保留。
async fn ui_prefs_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let app_cp = st.app_config_path.lock().unwrap().clone();
    let mut g = st.cfg.lock().unwrap();
    let mut ui = g.ui.clone();

    // 列宽占比（曲库 / 回收站两套独立 map，同口径归一化）
    if let Some(obj) = body.get("column_widths").and_then(|v| v.as_object()) {
        for (key, val) in obj {
            if let Some(w) = val.as_f64() {
                ui.set_width(key, w);
            }
        }
    }
    if let Some(obj) = body.get("trash_column_widths").and_then(|v| v.as_object()) {
        for (key, val) in obj {
            if let Some(w) = val.as_f64() {
                ui.set_trash_width(key, w);
            }
        }
    }
    // 外观 / 主题方案：逐键取字符串，缺失的键保持原值（部分更新语义）。
    // 非法值不在这里硬拒绝，统一由 ui.sanitize() 回退到安全默认值。
    if let Some(obj) = body.get("appearance").and_then(|v| v.as_object()) {
        for (key, target) in [
            ("theme", &mut ui.theme),
            ("accent", &mut ui.accent),
            ("skin_type", &mut ui.skin_type),
            ("skin_preset", &mut ui.skin_preset),
            ("skin_accent", &mut ui.skin_accent),
            ("visual_theme", &mut ui.visual_theme),
        ] {
            if let Some(v) = obj.get(key).and_then(|v| v.as_str()) {
                *target = v.to_string();
            }
        }
        // FR-29：两个滑块数值（部分更新语义：缺失的键保持原值）。
        // 接受 Number / 数字字符串，坏值与越界由 config::clamp_* 统一钳制，不报错。
        if let Some(v) = obj.get("lyrics_opacity") {
            let n = match v {
                serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
                serde_json::Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
                _ => f64::NAN,
            };
            ui.lyrics_opacity = config::clamp_lyrics_opacity(n);
        }
        if let Some(v) = obj.get("skin_blur") {
            let n = match v {
                serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
                serde_json::Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
                _ => f64::NAN,
            };
            ui.skin_blur = config::clamp_skin_blur(n);
        }
        // 收到外观请求即视为「已显式保存过」，用于旧配置的一次性迁移判定。
        ui.appearance_saved = true;
    }
    // 自动播放列表上限 n：数字或数字字符串都接受，0 表示无限制，坏值回退默认 20、越界钳制到 [20, 99]。
    // 这是应用设置，与曲库无关，走同一处 [ui] 段就地更新。
    if let Some(v) = body.get("auto_playlist_count") {
        let n = match v {
            serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
            serde_json::Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        ui.auto_playlist_count = config::clamp_auto_playlist_count(n);
    }
    // FR-24：侧栏宽度 / 收缩态 / 音量，部分更新语义；越界值由 ui.sanitize() 回退。
    if let Some(v) = body.get("sidebar_width").and_then(|v| v.as_u64()) {
        ui.sidebar_width = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = body.get("group_width").and_then(|v| v.as_u64()) {
        ui.group_width = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = body.get("sidebar_collapsed").and_then(|v| v.as_bool()) {
        ui.sidebar_collapsed = v;
    }
    if let Some(v) = body.get("group_collapsed").and_then(|v| v.as_bool()) {
        ui.group_collapsed = v;
    }
    // v1.1.2：左侧栏「分类浏览」分组展开态，严格 bool 判定。
    if let Some(v) = body.get("browse_group_expanded").and_then(|v| v.as_bool()) {
        ui.browse_group_expanded = v;
    }
    if let Some(v) = body.get("volume").and_then(|v| v.as_u64()) {
        ui.volume = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = body.get("muted").and_then(|v| v.as_bool()) {
        ui.muted = v;
    }
    // FR-30：联网总闸 / 版本检测。部分更新语义；两个布尔只做严格 bool 判定，
    // 枚举字符串由 config::clamp_update_* 钳制（非法值回退已登记默认值），不会拼出意外 URL。
    // 注意：总闸关闭**不清零** update_check_enabled（A3：子项值保留、仅灰显禁用）。
    if let Some(v) = body.get("network_enabled").and_then(|v| v.as_bool()) {
        ui.network_enabled = v;
    }
    if let Some(v) = body.get("update_check_enabled").and_then(|v| v.as_bool()) {
        ui.update_check_enabled = v;
    }
    if let Some(v) = body.get("update_source").and_then(|v| v.as_str()) {
        ui.update_source = config::clamp_update_source(v);
    }
    if let Some(v) = body.get("update_check_interval").and_then(|v| v.as_str()) {
        ui.update_check_interval = config::clamp_update_interval(v);
    }
    // v1.7.0：界面语言档位（部分更新语义，非法值由 sanitize() 回退 system）。
    if let Some(v) = body.get("language").and_then(|v| v.as_str()) {
        ui.language = v.to_string();
    }
    // v1.7.9：搜索历史（数组整体替换，空数组 = 清空；去重 / 去空 / 上限 5 条由 sanitize 统一钳制）
    // 与最近导出目录（部分更新语义，空串 = 清除）。
    if let Some(arr) = body.get("search_history").and_then(|v| v.as_array()) {
        ui.search_history = arr.iter().filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string()).collect();
    }
    if let Some(v) = body.get("last_export_dir").and_then(|v| v.as_str()) {
        ui.last_export_dir = v.trim().to_string();
    }
    // 交互增强 b 级：托盘最小化 / 关闭行为开关（部分更新语义，严格 bool 判定）。
    if let Some(v) = body.get("close_to_tray").and_then(|v| v.as_bool()) {
        ui.close_to_tray = v;
    }
    if let Some(v) = body.get("minimize_to_tray").and_then(|v| v.as_bool()) {
        ui.minimize_to_tray = v;
    }
    // v0.25.0：回收站自动清理开关（部分更新语义，缺失保持原值）。
    if let Some(v) = body.get("trash_auto_clean").and_then(|v| v.as_bool()) {
        ui.trash_auto_clean = v;
    }
    // 布局：classic / modern（部分更新语义，非法值由 sanitize() 回退默认）。
    if let Some(v) = body.get("layout_skin").and_then(|v| v.as_str()) {
        if matches!(v, "classic" | "modern") {
            ui.layout_skin = v.to_string();
        }
    }
    ui.sanitize();

    // v0.16.18 兼容：老端点若带了拆分出去的键，同步写到新段，避免重启后新段优先把改动吞掉。
    let mut playback = config::PlaybackConfig::from_ui(&ui);
    playback.eq = g.playback.eq.clone();
    playback.auto_play_on_start = g.playback.auto_play_on_start;
    playback.play_mode = g.playback.play_mode.clone();
    let network = config::NetworkConfig::from_ui(&ui);
    let window = config::WindowConfig::from_ui(&ui);
    if let Err(e) = config::save_playback_in_place(&app_cp, &playback)
        .and_then(|_| config::save_network_in_place(&app_cp, &network))
        .and_then(|_| config::save_window_in_place(&app_cp, &window))
    {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") }))
            .into_response();
    }

    // 写盘（就地更新 [ui] 段）→ 失败则不污染内存状态。
    if let Err(e) = config::save_ui_in_place(&app_cp, &ui) {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") }))
            .into_response();
    }
    g.playback = playback;
    g.network = network;
    g.window = window;
    g.ui = ui.clone();
    axum::Json(serde_json::json!({
        "ok": true,
        "column_widths": ui.widths_map(),
        "trash_column_widths": ui.trash_widths_map(),
        "appearance": appearance_json(&ui),
        "language": ui.language,
        "search_history": ui.search_history.clone(),
        "last_export_dir": ui.last_export_dir.clone(),
        "auto_playlist_count": ui.auto_playlist_count,
        "sidebar_width": ui.sidebar_width,
        "group_width": ui.group_width,
        "sidebar_collapsed": ui.sidebar_collapsed,
        "group_collapsed": ui.group_collapsed,
        "browse_group_expanded": ui.browse_group_expanded,
        "volume": ui.volume,
        "muted": ui.muted,
        "lyrics_opacity": ui.lyrics_opacity,
        "skin_blur": ui.skin_blur,
        "layout_skin": ui.layout_skin,
        // FR-30：联网总闸 / 版本检测四键随偏好一起读回。
        "network_enabled": ui.network_enabled,
        "update_check_enabled": ui.update_check_enabled,
        "update_source": ui.update_source,
        "update_check_interval": ui.update_check_interval,
        // 交互增强 b 级：托盘最小化 / 关闭行为开关。
        "close_to_tray": ui.close_to_tray,
        "minimize_to_tray": ui.minimize_to_tray,
        // v0.25.0：回收站 30 天自动清理开关（默认 true）。
        "trash_auto_clean": ui.trash_auto_clean,
    }))
    .into_response()
}

/// 歌曲筛选设置（[import] 段）：与 UI 偏好分离，独立读写。
fn import_prefs_json(import: &config::ImportConfig) -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "default_mode": import.default_mode,
        "min_size_kb": import.min_size_kb,
        "min_duration_sec": import.min_duration_sec,
        "auto_update_sources_on_start": import.auto_update_sources_on_start,
        "fast_scan": import.fast_scan,
    })
}

async fn import_prefs_get_handler(State(st): State<AppState>) -> Response {
    let import = st.cfg.lock().unwrap().import.clone();
    axum::Json(import_prefs_json(&import)).into_response()
}

async fn import_prefs_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let app_cp = st.app_config_path.lock().unwrap().clone();
    let mut g = st.cfg.lock().unwrap();
    let mut import = g.import.clone();
    if let Some(v) = body.get("default_mode").and_then(|v| v.as_str()) {
        if matches!(v, "copy" | "move") {
            import.default_mode = v.to_string();
        }
    }
    if let Some(v) = body.get("min_size_kb") {
        let n = match v {
            serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
            serde_json::Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        import.min_size_kb = config::clamp_min_size_kb(n);
    }
    if let Some(v) = body.get("min_duration_sec") {
        let n = match v {
            serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
            serde_json::Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        import.min_duration_sec = config::clamp_min_duration_sec(n);
    }
    if let Some(v) = body.get("auto_update_sources_on_start").and_then(|v| v.as_bool()) {
        import.auto_update_sources_on_start = v;
    }
    if let Some(v) = body.get("fast_scan").and_then(|v| v.as_bool()) {
        import.fast_scan = v;
    }
    import.sanitize();
    if let Err(e) = config::save_import_in_place(&app_cp, &import) {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") }))
            .into_response();
    }
    g.import = import.clone();
    axum::Json(import_prefs_json(&import)).into_response()
}

// ---------- v0.16.18：从 [ui] 拆出的三组偏好 ----------

fn num_or_nan(v: &serde_json::Value) -> f64 {
    match v {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        serde_json::Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

fn playback_prefs_json(p: &config::PlaybackConfig) -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "auto_playlist_count": p.auto_playlist_count,
        "volume": p.volume,
        "muted": p.muted,
        // v0.18.0：均衡器偏好随播放偏好一起读回（老配置回退全平坦 / 全关）。
        "eq": p.eq,
        // v0.18.10：启动自动播放开关（老配置回退 false）。
        "auto_play_on_start": p.auto_play_on_start,
        // v1.2.12：播放模式应用级偏好（老配置回退 sequential）。
        "play_mode": p.play_mode,
    })
}

async fn playback_prefs_get_handler(State(st): State<AppState>) -> Response {
    let pref = st.cfg.lock().unwrap().playback.clone();
    axum::Json(playback_prefs_json(&pref)).into_response()
}

async fn playback_prefs_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let app_cp = st.app_config_path.lock().unwrap().clone();
    let mut g = st.cfg.lock().unwrap();
    let mut pref = g.playback.clone();
    if let Some(v) = body.get("auto_playlist_count") {
        pref.auto_playlist_count = config::clamp_auto_playlist_count(num_or_nan(v));
    }
    if let Some(v) = body.get("volume") {
        pref.volume = config::clamp_volume(num_or_nan(v));
    }
    if let Some(v) = body.get("muted").and_then(|v| v.as_bool()) {
        pref.muted = v;
    }
    if let Some(v) = body.get("auto_play_on_start").and_then(|v| v.as_bool()) {
        pref.auto_play_on_start = v;
    }
    // v1.2.12：播放模式部分更新，非法值回退 sequential（不破坏既有偏好）。
    if let Some(v) = body.get("play_mode").and_then(|v| v.as_str()) {
        pref.play_mode = config::clamp_play_mode(v);
    }
    // v0.18.0：eq 为部分更新（字段缺省沿用当前值），坏值忽略、不破坏既有偏好。
    if let Some(obj) = body.get("eq").and_then(|v| v.as_object()) {
        if let Ok(cur) = serde_json::to_value(&pref.eq) {
            if let Some(mut merged) = cur.as_object().cloned() {
                for (k, val) in obj {
                    merged.insert(k.clone(), val.clone());
                }
                if let Ok(eq) = serde_json::from_value::<config::EqConfig>(serde_json::Value::Object(merged)) {
                    pref.eq = eq;
                }
            }
        }
    }
    pref.sanitize();
    if let Err(e) = config::save_playback_in_place(&app_cp, &pref) {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") })).into_response();
    }
    pref.apply_to_ui(&mut g.ui);
    g.playback = pref.clone();
    axum::Json(playback_prefs_json(&pref)).into_response()
}

fn update_prefs_json(p: &config::NetworkConfig) -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "network_enabled": p.network_enabled,
        "update_check_enabled": p.update_check_enabled,
        "update_source": p.update_source,
        "update_check_interval": p.update_check_interval,
    })
}

async fn update_prefs_get_handler(State(st): State<AppState>) -> Response {
    let pref = st.cfg.lock().unwrap().network.clone();
    axum::Json(update_prefs_json(&pref)).into_response()
}

async fn update_prefs_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let app_cp = st.app_config_path.lock().unwrap().clone();
    let mut g = st.cfg.lock().unwrap();
    let mut pref = g.network.clone();
    if let Some(v) = body.get("network_enabled").and_then(|v| v.as_bool()) { pref.network_enabled = v; }
    if let Some(v) = body.get("update_check_enabled").and_then(|v| v.as_bool()) { pref.update_check_enabled = v; }
    if let Some(v) = body.get("update_source").and_then(|v| v.as_str()) { pref.update_source = config::clamp_update_source(v); }
    if let Some(v) = body.get("update_check_interval").and_then(|v| v.as_str()) { pref.update_check_interval = config::clamp_update_interval(v); }
    pref.sanitize();
    if let Err(e) = config::save_network_in_place(&app_cp, &pref) {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") })).into_response();
    }
    pref.apply_to_ui(&mut g.ui);
    g.network = pref.clone();
    axum::Json(update_prefs_json(&pref)).into_response()
}

fn window_prefs_json(p: &config::WindowConfig) -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "close_to_tray": p.close_to_tray,
        "minimize_to_tray": p.minimize_to_tray,
    })
}

async fn window_prefs_get_handler(State(st): State<AppState>) -> Response {
    let pref = st.cfg.lock().unwrap().window.clone();
    axum::Json(window_prefs_json(&pref)).into_response()
}

async fn window_prefs_post_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let app_cp = st.app_config_path.lock().unwrap().clone();
    let mut g = st.cfg.lock().unwrap();
    let mut pref = g.window.clone();
    if let Some(v) = body.get("close_to_tray").and_then(|v| v.as_bool()) { pref.close_to_tray = v; }
    if let Some(v) = body.get("minimize_to_tray").and_then(|v| v.as_bool()) { pref.minimize_to_tray = v; }
    if let Err(e) = config::save_window_in_place(&app_cp, &pref) {
        return axum::Json(serde_json::json!({ "ok": false, "error": format!("保存失败：{e}") })).into_response();
    }
    pref.apply_to_ui(&mut g.ui);
    g.window = pref.clone();
    axum::Json(window_prefs_json(&pref)).into_response()
}

#[derive(Deserialize)]
struct PickFolderReq {
    dir: Option<String>,
}

/// 通用文件夹选择：弹出原生目录选择对话框，返回绝对路径（导入源/曲库目录等复用）。
async fn pick_folder_handler(
    State(st): State<AppState>,
    req: Option<axum::Json<PickFolderReq>>,
) -> Response {
    let _dialog_permit = dialog_gate().acquire().await.expect("dialog gate closed");
    let (current_dir, en) = {
        let g = st.cfg.lock().unwrap();
        (g.paths.download_root.clone(), ui_locale_is_en(&g))
    };
    // v1.6.15：允许调用方传上次导出目录作为浏览起点；不存在时回退曲库根，兼容无 body 的旧调用。
    let start_dir = req
        .and_then(|axum::Json(r)| r.dir)
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from(current_dir));
    let resp = match blocking(move || {
        rfd::FileDialog::new()
            .set_title(ui_tr(en, "选择文件夹", "Select folder"))
            .set_directory(start_dir)
            .pick_folder()
    })
    .await
    {
        Some(path) => axum::Json(serde_json::json!({
            "ok": true,
            "path": path.to_string_lossy()
        }))
        .into_response(),
        None => axum::Json(serde_json::json!({
            "ok": true,
            "canceled": true
        }))
        .into_response(),
    };
    restore_focus_after_dialog();
    resp
}

/// v1.8.16：选择要导入的播放列表文件（原生对话框）；取消返回 canceled。
async fn pick_playlist_file_handler(State(st): State<AppState>) -> Response {
    let _dialog_permit = dialog_gate().acquire().await.expect("dialog gate closed");
    let en = ui_locale_is_en(&st.cfg.lock().unwrap());
    let picked = blocking(move || {
        rfd::FileDialog::new()
            .set_title(ui_tr(en, "选择歌单文件", "Select playlist file"))
            .add_filter(
                ui_tr(en, "歌单文件", "Playlist files"),
                &["txt", "m3u", "m3u8", "json", "csv"],
            )
            .pick_file()
    })
    .await;
    restore_focus_after_dialog();
    match picked {
        Some(path) => axum::Json(serde_json::json!({
            "ok": true,
            "path": path.to_string_lossy()
        }))
        .into_response(),
        None => axum::Json(serde_json::json!({
            "ok": true,
            "canceled": true
        }))
        .into_response(),
    }
}

/// v0.19.7：从最近曲库移除一条。**只改 app 配置**，不删曲库文件夹、不切库、不动曲库级配置。
async fn library_history_remove_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let raw = body
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if raw.is_empty() {
        return axum::Json(serde_json::json!({
            "ok": false, "error": "缺少曲库路径"
        }))
        .into_response();
    }
    let target = PathBuf::from(&raw);
    {
        let cfg = st.cfg.lock().unwrap();
        if target == cfg.paths.download_root {
            return axum::Json(serde_json::json!({
                "ok": false, "error": "当前曲库不可移除"
            }))
            .into_response();
        }
    }
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let app_cp = st.app_config_path.lock().unwrap().clone();
    match blocking(move || config::remove_recent_library(&app_cp, &target)).await {
        Ok(list) => {
            let entries: Vec<serde_json::Value> = list
                .iter()
                .map(|e| {
                    serde_json::json!({
                        "path": e.path.to_string_lossy(),
                        "name": e.name,
                        "last_used": e.last_used,
                        "current": false,
                    })
                })
                .collect();
            {
                let mut cfg = st.cfg.lock().unwrap();
                cfg.recent_libraries = list;
            }
            axum::Json(serde_json::json!({
                "ok": true,
                "recent_libraries": entries
            }))
            .into_response()
        }
        Err(e) => axum::Json(serde_json::json!({
            "ok": false, "error": e.to_string()
        }))
        .into_response(),
    }
}

/// 修改曲库名称并写回 .mt/config.toml（多曲库 / 多用户场景下区分曲库，docs/05）。
async fn library_name_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return err_json("曲库名称不能为空");
    }
    // 限制长度，避免极端输入影响 UI / 配置可读性。
    let name = name.chars().take(120).collect::<String>();
    // 曲库名称属曲库级设置 → 写 <曲库>/.mt/config.toml。
    let cp = st.config_path.lock().unwrap().clone();
    let mut cfg = st.cfg.lock().unwrap().clone();
    cfg.library.name = name.clone();
    // v1.8.17：就地更新 `[library]` 段，不再 save_library() 整份重写（保留手写注释 / 未知键 / 键序）。
    if let Err(e) = config::save_library_in_place(&cp, &cfg.library) {
        return err_json(&format!("保存配置失败：{e}"));
    }
    *st.cfg.lock().unwrap() = cfg.clone();
    axum::Json(serde_json::json!({
        "ok": true,
        "library_name": cfg.library.name
    }))
    .into_response()
}

/// 保存「本地网易云音乐曲库目录」（导入源）。
async fn netease_library_dir_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let dir = body
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if dir.is_empty() {
        return err_json("曲库目录不能为空");
    }
    let path = PathBuf::from(&dir);
    if !path.is_dir() {
        return err_json("指定路径不是已存在的目录");
    }
    // 本地网易云导入源属 app 级设置 → 写 app 配置文件（kqk-app.toml）。
    let app_cp = st.app_config_path.lock().unwrap().clone();
    let mut cfg = st.cfg.lock().unwrap().clone();
    cfg.netease.library_dir = path;
    // v1.8.17：就地更新 `[netease]` 段，不再 save_app() 整份重写。
    if let Err(e) = config::save_netease_in_place(&app_cp, &cfg.netease) {
        return err_json(&format!("保存配置失败：{e}"));
    }
    *st.cfg.lock().unwrap() = cfg.clone();
    axum::Json(serde_json::json!({
        "ok": true,
        "library_dir": cfg.netease.library_dir.to_string_lossy()
    }))
    .into_response()
}

/// 从本地网易云音乐曲库目录增量合并（本地操作，不联网/不登录）：
/// 仅把曲库中没有的歌曲复制进来，绝不反向删除原曲库文件（docs/02 FR-12、docs/05 §13）。
///
/// 导入在 blocking 线程执行，期间把逐文件进度写入共享 tracker，
/// 前端轮询 `GET /api/import-progress` 渲染实时进度。
async fn import_netease_handler(State(st): State<AppState>) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let tracker = st.import_progress.clone();
    if !tracker.try_start("本地网易云曲库", "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st); // v1.0.0：在途任务计数，切库 drain 等待
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let t = tracker.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        import::import_netease_library_with_progress(&cfg, &c, &t)
    })
    .await;
    tracker.finish();
    match res {
        Ok(r) => axum::Json(serde_json::json!({
            "ok": true,
            "imported": r.imported,
            "skipped": r.skipped,
            "blacklist_skipped": r.blacklist_skipped,
            "blacklist_titles": r.blacklist_titles,
            "ncm_skipped": r.encrypted_skipped,
            "encrypted_skipped": r.encrypted_skipped,
            "platform_counts": r.platform_counts,
            "failed": r.failed,
            "held": r.held,
            "filtered": r.filtered,
            "intra_source_skipped": r.intra_source_skipped,
            "upgraded": r.upgraded,
            "lower_quality_ignored": r.lower_quality_ignored,
            "already_decided_skipped": r.already_decided_skipped
        }))
        .into_response(),
        Err(e) => axum::Json(serde_json::json!({ "ok": false, "error": e.to_string() }))
            .into_response(),
    }
}

/// 查询当前导入进度（前端轮询）。
async fn import_progress_handler(State(st): State<AppState>) -> Response {
    axum::Json(st.import_progress.snapshot()).into_response()
}

/// `POST /api/import-cancel`：请求停止当前导入。
/// 只置协作式取消标志，不持 DB 锁、不回滚已入库结果；剩余候选由
/// `finalize_with_hook` 结算为「已停止 / 跳过」，保证进度收敛到总数。
async fn import_cancel_handler(State(st): State<AppState>) -> Response {
    st.import_progress.request_cancel();
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

/// `POST /api/import-pause`：请求暂停当前导入（协作式，导入线程到下一个检查点挂起）。
async fn import_pause_handler(State(st): State<AppState>) -> Response {
    st.import_progress.request_pause();
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

/// `POST /api/import-resume`：恢复被暂停的导入。
async fn import_resume_handler(State(st): State<AppState>) -> Response {
    st.import_progress.request_resume();
    axum::Json(serde_json::json!({ "ok": true })).into_response()
}

// ============================================================
// 曲库来源管理（app 级 [[sources]]，就地写入，旧字段 / 旧端点全部保留）
// ============================================================

/// 曲源路径去重键：统一分隔符 + 去尾部斜杠 + ASCII 小写（Windows 路径大小写不敏感）。
fn source_path_key(path: &str) -> String {
    path.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// 按规范化路径找已存在的曲源（新增时的幂等判重，避免同名同路径重复堆积）。
fn find_source_by_path<'a>(
    sources: &'a [config::SourceEntry],
    path: &str,
) -> Option<&'a config::SourceEntry> {
    let key = source_path_key(path);
    sources.iter().find(|s| source_path_key(&s.path) == key)
}

/// 单条来源的 JSON 形态（前端列表 / 详情共用）。
fn source_json(s: &config::SourceEntry) -> serde_json::Value {
    serde_json::json!({
        "id": s.id,
        "name": s.name,
        "path": s.path,
        "is_netease": s.protected_source,
        "protected_source": s.protected_source,
        "mode": s.mode,
        "enabled": s.enabled,
        "watch": s.watch
    })
}

/// 生成稳定且不与现有来源冲突的 id（时间戳 + 后缀兜底）。
fn new_source_id(existing: &[config::SourceEntry]) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = format!("src-{nanos:x}");
    if !existing.iter().any(|s| s.id == base) {
        return base;
    }
    let mut n = 1usize;
    loop {
        let candidate = format!("{base}-{n}");
        if !existing.iter().any(|s| s.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// 规范化一份来源数组（与落盘内容严格一致，避免内存 / 磁盘漂移）。
fn normalized_sources(sources: &[config::SourceEntry]) -> Vec<config::SourceEntry> {
    let mut v = sources.to_vec();
    for s in &mut v {
        config::normalize_source(s);
    }
    v
}

/// 「就地落盘 + 同步内存」公共范式（对齐 `ui_prefs_post_handler`）：
/// 先写盘，成功后才同步运行期配置；失败不污染内存。v0.19.6 起曲源**随库走**，
/// 写 `<当前曲库>/.mt/config.toml`（`st.config_path`），切库即换清单、切回自动恢复。
/// **绝不调用 `save_library()` / `save_app()`** 整份重写（抹注释 / 未知键 / 迁移标记）。
fn persist_sources(
    st: &AppState,
    sources: &[config::SourceEntry],
) -> std::result::Result<Vec<config::SourceEntry>, String> {
    let lib_cp = st.config_path.lock().unwrap().clone();
    let normalized = normalized_sources(sources);
    config::save_sources_in_place(&lib_cp, &normalized)
        .map_err(|e| format!("保存失败：{e}"))?;
    st.cfg.lock().unwrap().sources = normalized.clone();
    Ok(normalized)
}

fn sources_error(msg: String) -> Response {
    axum::Json(serde_json::json!({ "ok": false, "error": msg })).into_response()
}

/// v0.24.0：确保「拖入收纳」专用曲源存在（固定 id、不可删、可改名）。
/// 缺则在曲库配置里追加一条（path 为空、不参与目录扫描 / 自动更新），就地写盘并同步内存。
/// 失败仅告警，不阻断服务启动（下次启动会重试）。
fn ensure_drop_source(cfg: &mut Config, config_path: &Path) {
    if cfg.sources.iter().any(|s| s.id == db::DROP_SOURCE_ID) {
        return;
    }
    cfg.sources.push(config::SourceEntry {
        id: db::DROP_SOURCE_ID.to_string(),
        name: "拖入收纳".to_string(),
        path: String::new(),
        protected_source: false,
        mode: "copy".to_string(),
        enabled: true,
        watch: false,
    });
    let normalized = normalized_sources(&cfg.sources);
    if let Err(e) = config::save_sources_in_place(config_path, &normalized) {
        eprintln!("[v0.24.0] 写入拖入专用曲源失败（下次启动重试）：{e}");
    }
    // save_sources_in_place 内部会 normalize；内存同步用 normalize 后的值。
    cfg.sources = normalized;
}

/// `GET /api/sources`：来源列表 + 角标所需的重复组数 / NCM 工具状态。
async fn sources_get_handler(State(st): State<AppState>) -> Response {
    let (sources, ncm_ready, pending_duplicates) = {
        let g = st.cfg.lock().unwrap();
        (
            g.sources.clone(),
            g.converter.tool_ready(),
            duplicates::pending_count(&*g),
        )
    };
    axum::Json(serde_json::json!({
        "ok": true,
        "sources": sources.iter().map(source_json).collect::<Vec<_>>(),
        "ncm_ready": ncm_ready,
        "converter_ready": ncm_ready,
        "pending_duplicates": pending_duplicates
    }))
    .into_response()
}

/// `POST /api/sources/probe`：只读探测目录（自动判定网易云曲库 / 是否存在 .ncm）。
/// 探测失败静默降级为「未检测到」，不阻塞向导。
async fn sources_probe_handler(axum::Json(body): axum::Json<serde_json::Value>) -> Response {
    let path = body
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if path.is_empty() {
        return err_json("来源目录不能为空");
    }
    let p = PathBuf::from(&path);
    let probe = blocking(move || import::probe_source(&p)).await;
    axum::Json(serde_json::json!({
        "ok": true,
        "is_netease": probe.protected_source,
        "protected_source": probe.protected_source,
        "ncm_found": probe.encrypted_found,
        "encrypted_found": probe.encrypted_found,
        "detected_platform": probe.detected_platform,
        "platform_counts": probe.platform_counts,
        "probe_truncated": probe.probe_truncated,
        "suggested_name": probe.suggested_name,
        "exists": Path::new(&path).is_dir()
    }))
    .into_response()
}

/// `POST /api/sources`：新增一条来源（自动检测网易云标记，允许前端显式覆盖）。
async fn sources_create_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    let path = body
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if path.is_empty() {
        return err_json("来源目录不能为空");
    }
    if !Path::new(&path).is_dir() {
        return err_json("指定路径不是已存在的目录");
    }
    let probe_path = PathBuf::from(&path);
    let probe = blocking(move || import::probe_source(&probe_path)).await;

    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| probe.suggested_name.clone());
    let protected_source = body
        .get("protected_source")
        .or_else(|| body.get("is_netease"))
        .and_then(|v| v.as_bool())
        .unwrap_or(probe.protected_source);
    let mode = body
        .get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("copy")
        .to_string();
    let enabled = body
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let current = st.cfg.lock().unwrap().sources.clone();
    // v0.18.1：同路径已存在则直接返回那条，不新增、不写盘；typo 大小写 / 尾斜杠视为同一路径。
    if let Some(existing) = find_source_by_path(&current, &path) {
        return axum::Json(serde_json::json!({
            "ok": true,
            "duplicated": true,
            "source": source_json(existing),
            "sources": current.iter().map(source_json).collect::<Vec<_>>(),
            "ncm_found": probe.encrypted_found,
            "encrypted_found": probe.encrypted_found,
            "detected_platform": probe.detected_platform,
            "platform_counts": probe.platform_counts,
            "probe_truncated": probe.probe_truncated
        }))
        .into_response();
    }
    let watch = body
        .get("watch")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut entry = config::SourceEntry {
        id: new_source_id(&current),
        name,
        path,
        protected_source,
        mode,
        enabled,
        watch,
    };
    config::normalize_source(&mut entry);
    let mut next = current;
    next.push(entry.clone());
    match persist_sources(&st, &next) {
        Ok(list) => axum::Json(serde_json::json!({
            "ok": true,
            "duplicated": false,
            "source": source_json(&entry),
            "sources": list.iter().map(source_json).collect::<Vec<_>>(),
            "ncm_found": probe.encrypted_found,
            "encrypted_found": probe.encrypted_found,
            "detected_platform": probe.detected_platform,
            "platform_counts": probe.platform_counts,
            "probe_truncated": probe.probe_truncated
        }))
        .into_response(),
        Err(e) => sources_error(e),
    }
}

/// `PUT /api/sources/:id`：部分更新一条来源；改了路径且未显式覆盖标记时重新自动检测。
async fn sources_update_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    // v0.12.12：内置「本地曲库」不是配置里的 [[sources]]，禁止被伪造的 PUT 写入。
    if id == db::UNSPECIFIED_SOURCE {
        return err_json("本地曲库是内置曲源，不能修改");
    }
    let current = st.cfg.lock().unwrap().sources.clone();
    let Some(mut entry) = current.iter().find(|s| s.id == id).cloned() else {
        return err_json("来源不存在");
    };
    // v0.24.0：拖入收纳专用曲源只允许改名，忽略 path / mode / is_netease / enabled / watch 变更。
    if id == db::DROP_SOURCE_ID {
        if let Some(n) = body.get("name").and_then(|v| v.as_str()) {
            entry.name = n.trim().chars().take(120).collect();
            if entry.name.is_empty() {
                entry.name = "拖入收纳".to_string();
            }
        }
        let next: Vec<config::SourceEntry> = current.into_iter().map(|s| if s.id == id { entry.clone() } else { s }).collect();
        return match persist_sources(&st, &next) {
            Ok(list) => axum::Json(serde_json::json!({
                "ok": true,
                "sources": list.iter().map(source_json).collect::<Vec<_>>()
            })).into_response(),
            Err(e) => sources_error(e),
        };
    }
    let mut path_changed = false;
    if let Some(p) = body.get("path").and_then(|v| v.as_str()) {
        let p = p.trim().to_string();
        if p.is_empty() {
            return err_json("来源目录不能为空");
        }
        if !Path::new(&p).is_dir() {
            return err_json("指定路径不是已存在的目录");
        }
        path_changed = p != entry.path;
        entry.path = p;
    }
    if let Some(n) = body.get("name").and_then(|v| v.as_str()) {
        entry.name = n.to_string();
    }
    if let Some(v) = body.get("protected_source").or_else(|| body.get("is_netease")).and_then(|v| v.as_bool()) {
        entry.protected_source = v; // 用户手动覆盖误判
    } else if path_changed {
        let p = PathBuf::from(&entry.path);
        entry.protected_source = blocking(move || import::probe_source(&p)).await.protected_source;
    }
    if let Some(m) = body.get("mode").and_then(|v| v.as_str()) {
        entry.mode = m.to_string();
    }
    if let Some(v) = body.get("enabled").and_then(|v| v.as_bool()) {
        entry.enabled = v;
    }
    if let Some(v) = body.get("watch").and_then(|v| v.as_bool()) {
        entry.watch = v;
    }
    config::normalize_source(&mut entry);
    let next: Vec<config::SourceEntry> = current
        .iter()
        .map(|s| if s.id == id { entry.clone() } else { s.clone() })
        .collect();
    match persist_sources(&st, &next) {
        Ok(list) => {
            let saved = list.iter().find(|s| s.id == id).unwrap_or(&entry);
            axum::Json(serde_json::json!({
                "ok": true,
                "source": source_json(saved),
                "sources": list.iter().map(source_json).collect::<Vec<_>>()
            }))
            .into_response()
        }
        Err(e) => sources_error(e),
    }
}

/// `DELETE /api/sources/:id`：删除来源（空数组也会留下迁移标记，旧单值不会复活）。
async fn sources_delete_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let _config_permit = st.config_write.lock().await; // v1.0.0：配置写串行闸
    // v0.12.12：内置「本地曲库」不可删除（前端已隐藏删除入口，这里再加一道 API 防线）。
    if id == db::UNSPECIFIED_SOURCE {
        return err_json("本地曲库是内置曲源，不能删除");
    }
    // v0.24.0：拖入收纳为固定专用曲源，不可删除。
    if id == db::DROP_SOURCE_ID {
        return err_json("拖入收纳是专用曲源，不能删除");
    }
    let current = st.cfg.lock().unwrap().sources.clone();
    if !current.iter().any(|s| s.id == id) {
        return err_json("来源不存在");
    }
    let next: Vec<config::SourceEntry> = current.into_iter().filter(|s| s.id != id).collect();
    match persist_sources(&st, &next) {
        Ok(list) => axum::Json(serde_json::json!({
            "ok": true,
            "sources": list.iter().map(source_json).collect::<Vec<_>>()
        }))
        .into_response(),
        Err(e) => sources_error(e),
    }
}

/// `POST /api/sources/:id/import`：按来源导入。
/// 网易云来源在 `import_source_with_progress` 内强制复制 + `Origin::NeteaseSync`（只加不删）。
async fn sources_import_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<SourceImportQuery>,
) -> Response {
    // v0.12.12：内置「本地曲库」不是上游目录，不能按曲源导入（避免曲库复制到自身）。
    if id == db::UNSPECIFIED_SOURCE {
        return err_json("本地曲库是内置曲源，不能按曲源导入");
    }
    // v0.24.0：拖入收纳没有上游目录，只能经拖放入口导入。
    if id == db::DROP_SOURCE_ID {
        return err_json("拖入收纳不能按曲源导入，请直接把文件拖进歌曲列表");
    }
    let (cfg, source) = {
        let g = st.cfg.lock().unwrap();
        (g.clone(), g.sources.iter().find(|s| s.id == id).cloned())
    };
    let Some(s) = source else {
        return err_json("来源不存在");
    };
    if !s.enabled {
        return err_json("该来源已停用，请先启用");
    }
    let mode = if s.mode == "move" && !s.protected_source {
        ImportMode::Move
    } else {
        ImportMode::Copy
    };
    let conn = st.conn.clone();
    let tracker = st.import_progress.clone();
    if !tracker.try_start(&s.name, "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st); // v1.0.0：在途任务计数，切库 drain 等待
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let t = tracker.clone();
    let path = PathBuf::from(&s.path);
    let protected_source = s.protected_source;
    // 曲源稳定 id 沿导入链路落到 download_records.source_kind，改名不会让归属失效。
    let source_id = s.id.clone();
    let source_id_for_task = source_id.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        import::import_source_with_progress_options(
            &cfg, &c, &path, protected_source, mode, &source_id_for_task, &t, query.force,
        )
    })
    .await;
    tracker.finish();
    match res {
        Ok(r) => {
            // 探测漏报的兜底：实际导入发现加密文件后，保护标志只增不减（不回写平台标签）。
            if !protected_source && r.platform_counts.total() > 0 {
                let mut next = st.cfg.lock().unwrap().sources.clone();
                if let Some(item) = next.iter_mut().find(|x| x.id == source_id) {
                    item.protected_source = true;
                    config::normalize_source(item);
                    if let Err(e) = persist_sources(&st, &next) {
                        eprintln!("曲源保护标志回写失败：{e}");
                    }
                }
            }
            axum::Json(serde_json::json!({
            "ok": true,
            "imported": r.imported,
            "skipped": r.skipped,
            "blacklist_skipped": r.blacklist_skipped,
            "blacklist_titles": r.blacklist_titles,
            "ncm_skipped": r.encrypted_skipped,
            "encrypted_skipped": r.encrypted_skipped,
            "platform_counts": r.platform_counts,
            "failed": r.failed,
            "held": r.held,
            "filtered": r.filtered,
            "intra_source_skipped": r.intra_source_skipped,
            "upgraded": r.upgraded,
            "lower_quality_ignored": r.lower_quality_ignored,
            "already_decided_skipped": r.already_decided_skipped,
            "restored": r.restored,
            "outcomes": r.outcomes
            }))
            .into_response()
        }
        Err(e) => axum::Json(serde_json::json!({ "ok": false, "error": e.to_string() }))
            .into_response(),
    }
}

/// `GET /api/sources/groups`：曲源分组（按 `source_kind`，含内置「本地曲库」）。
/// 只返回统计，不批量 UPDATE；曲源被删后其歌曲自动落入内置组。
async fn sources_groups_handler(State(st): State<AppState>) -> Response {
    let sources: Vec<config::SourceEntry> = st.cfg.lock().unwrap().sources.clone();
    let conn = st.read_conn.clone();
    let (counts, total_size) = blocking(move || {
        let c = conn.lock().unwrap();
        (db::source_counts(&c).unwrap_or_default(), db::library_size(&c).unwrap_or(0))
    })
    .await;
    let known: Vec<String> = sources.iter().map(|s| s.id.clone()).collect();
    let mut unspecified = 0u32;
    for (key, n) in &counts {
        if key == db::UNSPECIFIED_SOURCE || !known.iter().any(|k| k == key) {
            unspecified = unspecified.saturating_add(*n);
        }
    }
    // v0.22.16：内置「本地曲库」置首（与设置曲源列表同序）。
    let groups: Vec<serde_json::Value> = std::iter::once(serde_json::json!({
        "id": db::UNSPECIFIED_SOURCE,
        "name": "本地曲库",
        "count": unspecified,
        "enabled": true,
        "path": "",
        "is_netease": false,
        "mode": "copy",
        "watch": false
    }))
        .chain(sources.iter().map(|s| {
            let n = counts
                .iter()
                .find(|(k, _)| k == &s.id)
                .map(|(_, n)| *n)
                .unwrap_or(0);
            serde_json::json!({
                "id": s.id,
                "name": s.name,
                "count": n,
                "enabled": s.enabled,
                "path": s.path,
                "is_netease": s.protected_source,
        "protected_source": s.protected_source,
                "mode": s.mode,
                "watch": s.watch
            })
        }))
        .collect();
    axum::Json(serde_json::json!({
        "ok": true,
        "groups": groups,
        "total_size": total_size,
        "unspecified_id": db::UNSPECIFIED_SOURCE
    }))
    .into_response()
}

/// `GET /api/sources/tracks?id=...`：取某曲源导入的曲目（缺省为未指定来源）。
/// 返回结构与 `/api/tracks` 一致，前端可直接复用 `renderBrowseTracks()`。
async fn sources_tracks_handler(
    State(st): State<AppState>,
    Query(q): Query<SourceTracksQuery>,
) -> Response {
    let id = q
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| db::UNSPECIFIED_SOURCE.to_string());
    let known: Vec<String> = st
        .cfg
        .lock()
        .unwrap()
        .sources
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let conn = st.read_conn.clone();
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::get_tracks_by_source(&c, &id, &known)
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "tracks": rows, "count": rows.len() })).into_response()
}

async fn import_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let src = body
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mode = if body.get("mode").and_then(|v| v.as_str()) == Some("move") {
        ImportMode::Move
    } else {
        ImportMode::Copy
    };
    if src.is_empty() {
        return axum::Json(serde_json::json!({ "ok": false, "error": "路径为空" })).into_response();
    }
    let tracker = st.import_progress.clone();
    let label = format!("文件夹 {}", fname_of_path(&src));
    if !tracker.try_start(&label, "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st); // v1.0.0：在途任务计数，切库 drain 等待
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let t = tracker.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        import::import_folder_with_progress(
            &cfg,
            &c,
            std::path::Path::new(&src),
            mode,
            Origin::Manual,
            &t,
        )
    })
    .await;
    tracker.finish();
    match res {
        Ok(r) => {
            enqueue_eq_for_import(&st, &r.outcomes); // v0.24.2：只排本次新入库曲目，不扫全库
            axum::Json(serde_json::json!({
                "ok": true, "imported": r.imported, "skipped": r.skipped,
                "blacklist_skipped": r.blacklist_skipped, "blacklist_titles": r.blacklist_titles,
                "failed": r.failed, "held": r.held,
                "filtered": r.filtered, "intra_source_skipped": r.intra_source_skipped,
                "upgraded": r.upgraded, "lower_quality_ignored": r.lower_quality_ignored,
                "already_decided_skipped": r.already_decided_skipped,
                // v1.8.17：与曲源导入 / 拖入 / 网易云导入同口径补齐字段（此前前端读加密跳过数恒为 undefined）。
                "ncm_skipped": r.encrypted_skipped, "encrypted_skipped": r.encrypted_skipped,
                "platform_counts": r.platform_counts, "restored": r.restored,
                "outcomes": r.outcomes
            }))
        }
        .into_response(),
        Err(e) => axum::Json(serde_json::json!({ "ok": false, "error": e.to_string() }))
            .into_response(),
    }
}

/// v0.24.0：`POST /api/import-files` —— 拖外部文件进主界面歌曲列表的导入端点。
/// body: `{ paths: string[], source_id?: string }`（source_id 缺省 drop_inbox；显式传入也固定复制，仅作归属标记）。
/// 复用 import_paths → import_batch 的判重 / 转换 / 归位 / 歌词随行链路；
/// 返回逐条 outcomes（含 local_id）供前端「拖入即播放」与 NCM 弱提示联动。
async fn import_files_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> Response {
    let paths: Vec<String> = body
        .get("paths")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    if paths.is_empty() {
        return axum::Json(serde_json::json!({ "ok": false, "error": "文件列表为空" })).into_response();
    }
    let source_id = body
        .get("source_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(db::DROP_SOURCE_ID)
        .to_string();
    // 本端点所有路径固定 Copy；source_id 只作归属标记，不参与模式选择。
    let cfg = st.cfg.lock().unwrap().clone();
    let conn = st.conn.clone();
    let tracker = st.import_progress.clone();
    let sid_for_import = source_id.clone();
    let ncm_ready = cfg.converter.tool_ready();
    let label = format!("拖入 {} 个文件", paths.len());
    if !tracker.try_start(&label, "panel") {
        return err_json("已有导入或整理任务在进行中");
    }
    let _task_guard = TaskGuard::new(&st); // v1.0.0：在途任务计数，切库 drain 等待
    let epoch_arc = st.library_epoch.clone();
    let expected_epoch = epoch_arc.load(Ordering::Acquire);
    let t = tracker.clone();
    let paths_for_task = paths.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected_epoch)?;
        import::import_paths(
            &cfg,
            &c,
            &paths_for_task,
            ImportMode::Copy,
            Origin::Manual,
            Some(&sid_for_import),
            &t,
        )
    })
    .await;
    tracker.finish();
    match res {
        Ok(r) => {
            enqueue_eq_for_import(&st, &r.outcomes); // v0.24.2：只排本次新入库曲目，不扫全库
            axum::Json(serde_json::json!({
                "ok": true,
                "imported": r.imported, "skipped": r.skipped,
                "failed": r.failed, "held": r.held,
                "filtered": r.filtered, "intra_source_skipped": r.intra_source_skipped,
                "upgraded": r.upgraded, "lower_quality_ignored": r.lower_quality_ignored,
                "already_decided_skipped": r.already_decided_skipped,
                "ncm_skipped": r.encrypted_skipped, "encrypted_skipped": r.encrypted_skipped,
                "platform_counts": r.platform_counts, "restored": r.restored,
                "ncm_ready": ncm_ready,
                "outcomes": r.outcomes,
                "source_id": source_id
            }))
            .into_response()
        }
        Err(e) => axum::Json(serde_json::json!({ "ok": false, "error": e.to_string() }))
            .into_response(),
    }
}

/// 取路径的最后一段（用于给导入任务起可读标签）。
fn fname_of_path(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

// ---------- 播放列表（本地曲库内用户自建，local_id 体系）----------

/// 列出全部播放列表（含各自曲目数）。
async fn playlists_handler(State(st): State<AppState>) -> Response {
    let conn = st.read_conn.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        db::list_playlists(&c)
    })
    .await;
    // DB 异常必须如实返回，不能用空数组伪装成「暂无播放列表」。
    match res {
        Ok(rows) => axum::Json(serde_json::json!({ "ok": true, "playlists": rows })).into_response(),
        Err(e) => err_json(&format!("读取播放列表失败：{e}")),
    }
}

#[derive(Deserialize)]
struct PlaylistCreate {
    name: String,
    /// 可选：保存当前播放队列时一次性传入 local_id 序列，单事务写入。
    #[serde(default)]
    local_ids: Vec<i64>,
}

/// 新建播放列表（可带曲目序列，一次事务落库）。
async fn playlist_create_handler(
    State(st): State<AppState>,
    axum::Json(body): axum::Json<PlaylistCreate>,
) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return err_json("播放列表名称不能为空");
    }
    let local_ids = body.local_ids;
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        if local_ids.is_empty() {
            db::create_playlist(&c, &name)
        } else {
            db::create_playlist_with_tracks(&c, &name, &local_ids)
        }
    })
    .await;
    match res {
        Ok(id) => axum::Json(serde_json::json!({ "ok": true, "id": id })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// 删除播放列表（级联删除其条目）。
async fn playlist_delete_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        db::delete_playlist(&c, id)
    })
    .await;
    match res {
        Ok(()) => axum::Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

/// 取播放列表内的曲目（按 position 排序）。
async fn playlist_tracks_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let conn = st.read_conn.clone();
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        db::get_playlist_tracks(&c, id)
    })
    .await;
    match res {
        Ok(rows) => axum::Json(serde_json::json!({ "ok": true, "tracks": rows })).into_response(),
        Err(e) => err_json(&format!("读取播放列表曲目失败：{e}")),
    }
}

#[derive(Deserialize)]
struct PlaylistTrackReq {
    local_id: i64,
}

/// 将曲目加入播放列表（追加到末尾；已存在则忽略）。
async fn playlist_add_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistTrackReq>,
) -> Response {
    if body.local_id <= 0 {
        return err_json("local_id 无效");
    }
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        db::add_to_playlist(&c, id, body.local_id)
    })
    .await;
    match res {
        Ok(()) => axum::Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

// v1.6.10：批量移除支持 local_ids[]；单曲 local_id 保留原「不在列表即报错」语义。
#[derive(Deserialize)]
struct PlaylistRemoveReq {
    #[serde(default)]
    local_id: i64,
    #[serde(default)]
    local_ids: Vec<i64>,
}

/// 从播放列表移除曲目（单曲或批量，均不触碰音频文件）。
async fn playlist_remove_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistRemoveReq>,
) -> Response {
    let batch: Option<Vec<i64>> = if body.local_ids.is_empty() {
        None
    } else {
        let ids = body.local_ids.into_iter().filter(|x| *x > 0).collect::<Vec<_>>();
        if ids.is_empty() { return err_json("local_ids 无效"); }
        Some(ids)
    };
    if batch.is_none() && body.local_id <= 0 {
        return err_json("local_id 无效");
    }
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        match batch {
            Some(ids) => db::remove_from_playlist_batch(&c, id, &ids).map(|removed| (removed, true)),
            None => db::remove_from_playlist(&c, id, body.local_id).map(|_| (1, false)),
        }
    })
    .await;
    match res {
        Ok((removed, is_batch)) => axum::Json(serde_json::json!({
            "ok": true, "removed": removed, "batch": is_batch
        })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct PlaylistReplace {
    local_ids: Vec<i64>,
}

/// 整单覆盖已有播放列表的条目（单事务，歌单名与 id 不动；保存/覆盖播放队列用）。
async fn playlist_replace_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistReplace>,
) -> Response {
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        db::replace_playlist_items(&c, id, &body.local_ids)
    })
    .await;
    match res {
        Ok(()) => axum::Json(serde_json::json!({ "ok": true, "id": id })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct PlaylistRename {
    name: String,
}

/// 重命名播放列表（名称非空 / ≤60 字符 / 同名拒绝，由 db 层统一校验）。
async fn playlist_rename_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistRename>,
) -> Response {
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        db::rename_playlist(&c, id, &body.name)
    })
    .await;
    match res {
        Ok(()) => axum::Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct PlaylistDuplicate {
    name: String,
}

/// 另存为副本：单事务复制源列表曲目序列到新命名列表。
async fn playlist_duplicate_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistDuplicate>,
) -> Response {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return err_json("播放列表名称不能为空");
    }
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        db::duplicate_playlist(&c, id, &name)
    })
    .await;
    match res {
        Ok(new_id) => axum::Json(serde_json::json!({ "ok": true, "id": new_id })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

#[derive(Deserialize)]
struct PlaylistMove {
    local_id: i64,
    /// -1 = 上移，+1 = 下移。
    delta: i64,
}

/// 列表内上移 / 下移一首（交换相邻 position）。
async fn playlist_move_handler(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<i64>,
    axum::Json(body): axum::Json<PlaylistMove>,
) -> Response {
    let conn = st.conn.clone();
    let epoch_arc = st.library_epoch.clone();
    let expected = epoch_arc.load(Ordering::Acquire);
    let res = blocking(move || {
        let c = conn.lock().unwrap();
        guard_library_epoch(&epoch_arc, expected)?;
        db::move_playlist_item(&c, id, body.local_id, body.delta)
    })
    .await;
    match res {
        Ok(moved) => axum::Json(serde_json::json!({ "ok": true, "moved": moved })).into_response(),
        Err(e) => err_json(&e.to_string()),
    }
}

// ---------- 专辑 / 歌手（本地曲库内按元数据维度的分组浏览）----------
// 与「播放列表」并列的二级导航：列表（专辑/歌手）→ 选中后展示其曲目（三级）。
// 分组用 COALESCE(NULLIF(字段,''),占位) 与成员查询保持一致，避免 NULL/空被漏分或无法点开。

/// 列出全部专辑（含各专辑曲目数）。
async fn albums_handler(State(st): State<AppState>) -> Response {
    let conn = st.read_conn.clone();
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::list_albums(&c)
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "albums": rows })).into_response()
}

/// 列出全部歌手（含各歌手曲目数）。
async fn artists_handler(State(st): State<AppState>) -> Response {
    let conn = st.read_conn.clone();
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::list_artists(&c)
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "artists": rows })).into_response()
}

/// 取某专辑内曲目（按名称排序）。`name` 为前端回传的分组名（含占位「未知专辑」）。
async fn album_tracks_handler(
    State(st): State<AppState>,
    Query(q): Query<NameQuery>,
) -> Response {
    if q.name.trim().is_empty() {
        return err_json("专辑名称不能为空");
    }
    let conn = st.read_conn.clone();
    let name = q.name.clone();
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::get_tracks_by_album(&c, &name)
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "tracks": rows, "count": rows.len() })).into_response()
}

/// 取某歌手内曲目（按名称排序）。`name` 为前端回传的分组名（含占位「未知艺人」）。
async fn artist_tracks_handler(
    State(st): State<AppState>,
    Query(q): Query<NameQuery>,
) -> Response {
    if q.name.trim().is_empty() {
        return err_json("歌手名称不能为空");
    }
    let conn = st.read_conn.clone();
    let name = q.name.clone();
    let rows = blocking(move || {
        let c = conn.lock().unwrap();
        db::get_tracks_by_artist(&c, &name)
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "tracks": rows, "count": rows.len() })).into_response()
}
