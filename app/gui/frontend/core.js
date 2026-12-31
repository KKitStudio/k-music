// SPDX-License-Identifier: GPL-3.0
// 空谷 · Kmusic 前端（原生 JS + Material 风样式）。所有接口走相对路径（WebView 与后端同源）。
// 设计要点：网易云服务端登录/下载已移除（2026-10-29）；本地导入源统一在「设置 → 曲源」维护。

const $ = (id) => document.getElementById(id);
const audio = $('audio');

// v1.2.14：图标一律内联 SVG + currentColor。字符图标（⏮/⏭/▶/⏸/🔊/🗑 等）在部分
// Windows / WebView2 上会回退到 emoji 字体，渲染成蓝底彩色图形，与线稿风格冲突。
const SVG_O = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';
const SVG_F = '<svg viewBox="0 0 24 24" fill="currentColor" stroke="none" style="fill:currentColor;stroke:none" aria-hidden="true">';
const BROWSE_EMPTY_ICON = '<span class="bp-icon" aria-hidden="true">' +
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/></svg></span>';
function browsePlaceholderHtml(msg) {
  return '<div class="placeholder browse-placeholder">' + BROWSE_EMPTY_ICON +
    '<span class="bp-text">' + esc(msg) + '</span></div>';
}

const ICON = {
  play: SVG_F + '<path d="M8 5.5v13l11-6.5z"/></svg>',
  pause: SVG_F + '<rect x="7" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/></svg>',
  // v1.2.14：标准媒体符号 = 竖条（填充矩形，不能用无 stroke 的线段）+ 双三角。
  prev: SVG_F + '<rect x="3" y="5" width="2.2" height="14" rx="1"/><path d="M7 12 14 5v14z"/><path d="M14 12 21 5v14z"/></svg>',
  next: SVG_F + '<path d="M3 5l7 7-7 7z"/><path d="M10 5l7 7-7 7z"/><rect x="18.8" y="5" width="2.2" height="14" rx="1"/></svg>',
  volume: SVG_O + '<path d="M4 9v6h4l5 4V5L8 9H4z"/><path d="M16.5 8.5a5 5 0 0 1 0 7"/><path d="M19 5.5a9 9 0 0 1 0 13"/></svg>',
  muted: SVG_O + '<path d="M4 9v6h4l5 4V5L8 9H4z"/><path d="m17 9 5 6M22 9l-5 6"/></svg>',
  music: SVG_O + '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/></svg>',
  menu: SVG_O + '<path d="M4 6h16M4 12h16M4 18h16"/></svg>',
  grid: SVG_O + '<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/></svg>',
  chevronLeft: SVG_O + '<path d="m14 6-6 6 6 6"/></svg>',
  chevronRight: SVG_O + '<path d="m10 6 6 6-6 6"/></svg>',
  chevronUp: SVG_O + '<path d="m6 14 6-6 6 6"/></svg>',
  chevronDown: SVG_O + '<path d="m6 10 6 6 6-6"/></svg>',
  chevronsUp: SVG_O + '<path d="m6 11 6-6 6 6M6 18l6-6 6 6"/></svg>',
  chevronsDown: SVG_O + '<path d="m6 6 6 6 6-6M6 13l6 6 6-6"/></svg>',
  repeatOne: SVG_O + '<path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/><text x="12" y="16" font-size="10" font-family="sans-serif" text-anchor="middle" fill="currentColor" stroke="none">1</text></svg>',
  close: SVG_O + '<path d="M5 5l14 14M19 5 5 19"/></svg>',
  minus: SVG_O + '<path d="M5 12h14"/></svg>',
  plus: SVG_O + '<path d="M12 5v14M5 12h14"/></svg>',
  minusCircle: SVG_O + '<circle cx="12" cy="12" r="9"/><path d="M8 12h8"/></svg>',
  folder: SVG_O + '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v1"/><path d="M3 9h18l-2 9H5z"/></svg>',
  copy: SVG_O + '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3"/></svg>',
  refresh: SVG_O + '<path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/></svg>',
  trash: SVG_O + '<path d="M3 6h18M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2M19 6l-1 14a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1L5 6M10 11v6M14 11v6"/></svg>',
  ban: SVG_O + '<circle cx="12" cy="12" r="9"/><path d="m5.6 5.6 12.8 12.8"/>',
  restore: SVG_O + '<path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/></svg>',
  grip: SVG_F + '<circle cx="9" cy="5" r="1.3"/><circle cx="15" cy="5" r="1.3"/><circle cx="9" cy="12" r="1.3"/><circle cx="15" cy="12" r="1.3"/><circle cx="9" cy="19" r="1.3"/><circle cx="15" cy="19" r="1.3"/></svg>',
  check: SVG_O + '<path d="m4 12 5 5L20 6"/></svg>',
  warning: SVG_O + '<path d="M12 3 2 20h20L12 3z"/><path d="M12 9v5M12 17h.01"/></svg>',
  dash: SVG_O + '<path d="M6 12h12"/></svg>',
};
function setPlayIcon(paused) {
  const b = $('btn-play');
  if (!b) return;
  b.innerHTML = paused ? ICON.pause : ICON.play;
  b.dataset.icon = paused ? 'pause' : 'play';
  const label = paused ? '暂停' : '播放';
  b.dataset.tip = label; b.setAttribute('aria-label', label);
}
function setMuteIcon(muted) {
  const b = $('btn-mute');
  if (!b) return;
  b.innerHTML = muted ? ICON.muted : ICON.volume;
  b.dataset.icon = muted ? 'muted' : 'volume';
}
// 交互增强 b 级：托盘菜单 / 媒体键的顶层命令入口（必须定义在 boot 之外，供 Rust 侧 window.eval 调用）。
// 白名单：toggle-play / prev / next / toggle-mute / show-settings；其余命令被忽略。
window.kqkCommand = function (cmd) {
  switch (cmd) {
    case 'toggle-play':
      // v1.0.0：play 入链（捕获代次+src）；pause 不入链、同步生效并作废旧 play。
      if (!audio.src) { if (state.playback.queue.length) playCurrent(); else playFromSelectionOrFirst(); }
      else if (audio.paused) { enqueuePlay(); setPlayIcon(true); }
      else { cancelPendingPlay(); setPlayIcon(false); }
      break;
    case 'prev': stepQueue(-1, false); break;
    case 'next': stepQueue(1, false); break;
    case 'toggle-mute':
      state.muted = !state.muted;
      if (!state.muted && state.volume === 0) state.volume = 100;
      applyVolume();
      savePanePrefs({ muted: state.muted, volume: Math.round(state.volume) });
      break;
    case 'show-settings': {
      openSettings();
      // v0.20.0 scrollspy：只切高亮不自动滚动，随后手动精确定位到「窗口与托盘」区块。
      activateSettingsTab('appearance', { scrollTo: false });
      const sc = document.querySelector('.settings-content');
      const sec = $('ap-tray-section');
      if (sc && sec) {
        const d = sec.getBoundingClientRect().top - sc.getBoundingClientRect().top;
        sc.scrollTop = Math.max(0, sc.scrollTop + d - 8);
        sec.classList.remove('focus-flash'); void sec.offsetWidth; sec.classList.add('focus-flash');
      }
      break;
    }
    default: break;
  }
};

// 歌曲列表全部可选列（顺序即「设置 → 列表」里的默认顺序）。
const ALL_COLUMN_KEYS = [
  'name', 'artist', 'album', 'quality_tier', 'duration_ms', 'file_size',
  'imported_at', 'created_at',
];
// 默认可见列：仅曲名 / 艺人 / 专辑 / 音质 / 时长；文件大小 / 导入时间 / 创建时间默认隐藏，
// 仍可在设置面板勾选开启。定义必须早于 state，避免 const 暂时性死区。
const DEFAULT_VISIBLE_COLUMN_KEYS = ALL_COLUMN_KEYS.filter(
  (k) => k !== 'created_at' && k !== 'imported_at' && k !== 'file_size'
);

// 自动（无名）播放列表上限 n：app 级设置，默认 20 / 三档 seg 20·99·无限制（v1.7.10 上限 999→99，手改下限 1→20），0 表示无限制。
// 只允许 autoPlaylistLimit() 这个唯一入口读取，且只用于「生成队列」，绝不用于表格 / 导出。
const AUTO_COUNT_DEFAULT = 20;
const AUTO_COUNT_MIN = 20;
const AUTO_COUNT_MAX = 99;
function clampAutoCount(v) {
  const n = Number(v);
  if (!isFinite(n) || n < 0) return AUTO_COUNT_DEFAULT;
  if (n === 0) return 0;
  return Math.min(Math.max(Math.round(n), AUTO_COUNT_MIN), AUTO_COUNT_MAX) || AUTO_COUNT_DEFAULT;
}
function autoPlaylistLimit() { return clampAutoCount(state.autoPlaylistCount); }
// v1.7.8：队列面板固定分页每页 60 首，行号始终为全队列绝对序号（不随播放窗口漂移）。
const QUEUE_PAGE_SIZE = 60;
const QUEUE_HARD_MAX = 5000; // 与 playstate.rs::MAX_QUEUE_LEN 对齐

const state = {
  library_configured: false,
  library_dir: '',
  library_name: '',
  // v0.19.7：最近曲库（app 级入口记录；当前库也在列表里）
  recent_libraries: [],
  // 应用元信息（来自 /api/about）：名称、版本号、作者、联系方式、许可证等。
  about: null,
  netease_library_dir: '',
  // 配置文件版本状态：生成版本 / 最低兼容版本 / 兼容判定 / 冲突原因。
  config_version: '',
  config_min_version: '',
  config_compat: '',
  config_conflict: '',
  library_config_version: '',
  library_config_compat: '',
  library_config_conflict: '',
  app_version: '',
  // FR-30：更新检查三键 + 旧版总闸兼容位（权威源 = /api/status 下发的 app 级 [ui]）。
  networkEnabled: false,
  updateCheckEnabled: false,
  updateSource: 'github',
  updateInterval: 'daily',
  // 「稍后」只在本次会话隐藏提示条；重启后按缓存结果重现（A6）。
  updateBarDismissed: false,
  file_scheme: 'artist_album',
  converter_ready: false,
  converter_enabled: true,
  converter_tool: '',
  // 添加曲源探测到加密曲库且无对应转换工具时的引导，会话内只弹一次。
  converterGuideShown: false,
  // 插件页状态（GET /api/plugins）。
  plugins: [],
  // FR-22：未决重复组数（W15 只统计当前曲库、按组数）与挂起目录 / 独立日志路径。
  pendingDuplicates: 0,
  duplicatesDir: '',
  duplicatesLogPath: '',
  duplicateGroups: [],
  // 会话内草稿：点「稍后处理」/Esc 关闭时保留用户手动选中的版本，但不提交决策、不改文件。
  dupDraftChoices: {},
  // 批量选择模式：quality / custom / size；手动改选自动回落 custom。
  dupBulkMode: 'custom',
  tracks: [],
  // v1.6.0 b 级：显式多选模式（勾选集合独立于 .selected 单选态；切视图 / Esc 自动退出）
  multiSelect: false,
  checkedIds: new Set(),
  multiAnchorId: null,
  exportConfirmResolve: null,
  // 全部曲库视图的筛选状态（会话内有效，不持久化；音质 quality / 仅看收藏 favorite）。
  tracksQuery: '',
  // v1.1.0：搜索结果页——searchQuery 为本页权威查询词（切到别的 tab 不清空、切回保留），
  // searchTabReturnTab 记录进入搜索前的来源 tab（清空搜索词时返回）。
  searchQuery: '',
  searchTabReturnTab: 'library',
  // v1.1.2：「分类浏览」分组（专辑/歌手/曲源）展开态，持久化到 [ui].browse_group_expanded，默认 true。
  browseGroupExpanded: true,
  // 竖条目标覆盖：'browse-head' = 最后点的是分组头（竖条落它），null = 跟随 .tab-btn.active。
  navIndicatorTarget: null,
  // v0.16.2：曲库列表加载状态（idle/loading/ready/empty/error）与错误信息。
  // 失败时保留 state.tracks 旧数据，不清空表格；状态条显示在曲库表格上方。
  trackListState: 'idle',
  trackListError: '',
  // #33：曲库筛选只保留音质；「已收藏」入口已删除（收藏是第 5 个一级视图）。
  // v0.17.7：unavailable=true = 仅看不可访问（正向筛选；默认 false = 全部含 ⚠ 标记项）。
  trackFilters: { quality: '', unavailable: false },
  // v1.6.5：曲库全量不可访问数（/api/status），决定「仅看不可访问」入口是否出现。
  unavailableCount: 0,
  // #31/#32：「喜爱」= 第 5 个一级视图（activeTab==='favorites'），与专辑/歌手同级。
  // 集合是实时推导的播放来源快照，绝不写入 playlists 表；无二级栏，直接复用曲库表格。
  favoriteTracks: [],
  favoriteCount: 0,
  current: null,
  // 分视图选中态：五个页面各自的「曲级选中」互不干扰。
  // value = { track: 列表中的曲目摘要, trx: /api/track 返回的完整详情 } 或 null。
  // 旧实现只有一个全局 state.current，切页后选中态会残留上一页的数据。
  // v0.12.7：第 6 个视图「曲源」加入分视图选中态，避免跨页串详情。
  viewSelection: { library: null, playlists: null, albums: null, artists: null, favorites: null, sources: null },
  activeTab: 'library',
  // v0.23.0：视图切换历史栈（前进/后退）。每条 = {tab, key, scroll}；key 为二级选中标识。
  navHistory: [],
  navIndex: -1,
  navReplaying: false,
  groupLoads: { albums: null, artists: null },
  // v0.25.3：左侧分组双击防抖——记录 click(1) 已启动的在途 load（{view,key,promise}|null）；
  // dblclick 播放时复用它，避免 selectXxx 再 load+render 一次造成界面抖动。
  lastGroupSelect: null,
  // 播放列表（本地曲库内用户自建，local_id 体系）。
  playlists: [],
  currentPlaylist: null,
  playlistTracks: [],
  // 专辑 / 歌手（按元数据维度的分组浏览，与播放列表同构：列表 → 选中后歌曲）。
  albums: [],
  currentAlbum: null,
  albumTracks: [],
  // #27：专辑集合的呈现形态（'list' 文字行 / 'grid' 封面卡片）。会话内有效、不落盘；
  // 只影响二级栏 al-list 的渲染，al-content 曲目表格 / 列宽 / 播放队列完全不变。
  albumView: 'list',
  artists: [],
  currentArtist: null,
  artistTracks: [],
  // v0.12.7 曲源页：二级分组（按 source_kind 归属）、当前选中曲源、三级曲目。
  // 以 source.id 为 key，改名只影响 name，不影响已导入歌曲归属。
  sourceGroups: [],
  currentSource: null,
  sourceTracks: [],
  // 曲源总览：每行状态（idle / running / done / error）与串行更新汇总，仅会话内有效。
  sourceStatus: {},
  // 散落加密文件处理
  encryptedOrganizePaths: [],
  encryptedDismissed: new Set(), // 用户点过「暂不处理」的路径（本次会话内不再自动弹）
  // 歌曲列表显示列：columns = 全列 key 的有序列表（含隐藏）；visible = 可见列 key 集合。
  // 默认只显示 5 列；文件大小 / 导入时间 / 创建时间由「设置 → 列表 → 歌曲列表显示项」勾选开启。
  columns: ['name', 'artist', 'album', 'quality_tier', 'duration_ms', 'file_size', 'imported_at', 'created_at'],
  visible: new Set(DEFAULT_VISIBLE_COLUMN_KEYS),
  // 歌曲列表各列宽度占比（%），八列之和恒为 100（持久化在配置文件 [ui] 段）。
  columnWidths: { name: 24, artist: 16, album: 18, quality_tier: 6, duration_ms: 6, file_size: 8, imported_at: 11, created_at: 11 },
  // 回收站列宽占比（%），与曲库 columnWidths 同口径、独立持久化在 [ui] 段（trash_column_widths）。
  trashColumnWidths: { name: 45.05, artist: 12.09, source: 8.79, reason: 9.89, time: 14.29, op: 9.89 },
  trashMode: 'trash',      // v1.4.0：弹窗内「回收站 / 黑名单」会话内切换（不落盘、不动顶栏）
  // v1.4.10：列表排序状态（仅本次会话有效，不落盘）。按语义视图分作用域（search 与 library 共用），
  // key = '__default' 表示后端原序，否则为列 key；dir = 'asc' | 'desc'。播放列表走拖拽排序，不在此列。
  // sortBase 保存各视图后端原始顺序快照，供「恢复默认顺序」使用；排序直接重排数组本体，
  // 保证队列构造 / 可视段 / 选中反查 / 悬浮卡与界面显示顺序一致。
  sort: {
    library: { key: '__default', dir: 'asc' },
    favorites: { key: '__default', dir: 'asc' },
    albums: { key: '__default', dir: 'asc' },
    artists: { key: '__default', dir: 'asc' },
    sources: { key: '__default', dir: 'asc' },
    trash: { key: '__default', dir: 'asc' },
    blacklist: { key: '__default', dir: 'asc' },
  },
  sortBase: {},
  // 自动播放列表上限（由 /api/status 读回；设置 → 播放 可改）。
  autoPlaylistCount: 20,
  // v1.2.12：播放模式应用级偏好（[playback].play_mode，由 /api/status 读回；清空队列 / 重启不重置）。
  playMode: 'sequential',
  // v0.18.10：启动后自动播放上次歌曲（app 级 [playback]，默认关，由 /api/status 读回）。
  autoPlayOnStart: false,
  // 歌曲筛选设置（app 级 [import]；0 = 不启用）。
  importPrefs: { minSizeKb: 500, minDurationSec: 30, autoUpdateSourcesOnStart: false },
  // FR-24：侧栏宽度（px）/ 收缩态 / 播放器音量，均为 app 级 [ui] 偏好（换曲库不变）。
  sidebarWidth: 144,
  groupWidth: 230,
  sidebarCollapsed: false,
  groupCollapsed: false,
  volume: 100,
  muted: false,
  // v0.18.0：均衡器偏好（app 级 [playback].eq，由 /api/status 读回；缺省出厂平坦 / 全关）。
  eq: { auto_by_genre: false, auto_analyze_features: true, feature_active: false, preset: 'flat', preamp: 0, gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
  // v0.24.6：智能均衡器特征增益缓存（local_id -> 10 段增益）与异步查表序号守卫。
  // 缓存命中即同步套用，切歌不再归零/重套曲风；序号守卫防快速切歌时旧曲的过期特征覆盖新曲。
  trashAutoClean: true,   // v0.25.0：回收站 30 天自动清理开关（默认开，boot 由 ui-prefs 回显）
  eqFeatureCache: new Map(),
  eqFeatureReq: 0,
  eqRetryTimers: new Set(),  // v0.24.7：缺特征退避重试定时器，切库/关自动时清除
  eqFeatureLookupId: null,   // v0.24.8：在途查表的 local_id，避免 playCurrent + 原生 play 事件对同曲双查表
  // 歌词：{ timed, lines: [{t, text}], plain }；lyricsIndex = 当前高亮行序号。
  lyrics: null,
  lyricsIndex: -1,
  lyricsSource: '',
  // #29：全屏「正在播放 / 歌词」覆盖层开关（会话内，不落 [ui] / playstate）。
  nowViewOpen: false,
  // v1.6.9：播放列表二级行操作图标开关（仅会话内，不落盘）。
  plRowActionsOn: false,
  // 当前歌词所属曲目，避免打开全屏层时重复请求 /api/lyrics。
  lyricsLocalId: null,
};

// 曲名单元格内的「正在播放」音符（SVG 结构，切歌增量同步共用）。
const PLAY_MARK_SVG = '<svg viewBox="0 0 12 12" aria-hidden="true"><ellipse cx="4.1" cy="8.9" rx="2.7" ry="2.2" transform="rotate(-22 4.1 8.9)"/><rect x="6.1" y="1.4" width="1.35" height="7.7" rx=".6"/></svg>';
// v0.24.16：播放列表按钮统一内联 SVG（沿用 .md-btn svg 的 currentColor 口径，不写字符）。
const ICON_UP = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M6 11l6-6 6 6"/></svg>';
const ICON_DOWN = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 5v14M6 13l6 6 6-6"/></svg>';
const ICON_EDIT = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4 12.5-12.5z"/></svg>';
const ICON_EXPORT = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3v12m-4-4 4 4 4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/></svg>';
const ICON_DELETE = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18M6 6l12 12"/></svg>';
const PLAY_MARK_HTML = `<span class="play-mark" data-tip="正在播放" aria-label="正在播放">${PLAY_MARK_SVG}</span>`;
// v0.17.7：文件不可访问标记（与正在播放 ♪ 同一位置、互斥；失效优先覆盖 ♪）。
const UNAVAILABLE_MARK_HTML = `<span class="unavailable-mark" data-tip="文件不可访问（双击尝试恢复）" aria-label="文件不可访问">${ICON.warning}</span>`;
// 当前播放曲目 id（queue 为空 / index 越界时为 null）。兼容 number / string。
function currentPlayingId() {
  const pb = state.playback;
  return pb && pb.queue ? (pb.queue[pb.index] ?? null) : null;
}
function isPlayingTrack(t) {
  const id = currentPlayingId();
  return id != null && String(t.local_id) === String(id);
}
// 切歌 / 清空队列 / 失效状态变化后增量更新列表标记：不重建表格，保留列宽 / 选中态 / 滚动位置。
// v0.17.7：同一位置管两种标记，失效（⚠）优先于正在播放（♪）——失效曲目此刻不可播放。
function syncTrackMarks() {
  document.querySelectorAll('.track-table .name-cell').forEach((cell) => {
    const id = cell.dataset.localId;
    const unavail = cell.dataset.unavailable === 'true';
    const row = cell.closest('tr');
    const play = cell.querySelector('.play-mark');
    const warn = cell.querySelector('.unavailable-mark');
    if (unavail) {
      if (play) play.remove();
      if (!warn) cell.insertAdjacentHTML('afterbegin', UNAVAILABLE_MARK_HTML);
      if (row) row.classList.remove('track-playing');
    } else {
      if (warn) warn.remove();
      const should = isPlayingTrack({ local_id: id });
      if (should && !play) cell.insertAdjacentHTML('afterbegin', PLAY_MARK_HTML);
      else if (!should && play) play.remove();
      // v1.1.5：当前播放曲整行淡高亮（12%），常驻；与 ♪ 同口径、失效优先、切歌即移。
      if (row) row.classList.toggle('track-playing', should);
    }
  });
}
// 兼容旧调用名（切歌等处沿用 syncPlayingMark）。
function syncPlayingMark() { syncTrackMarks(); }

// v0.22.8：tier 是后端内部 id（筛选 / 重复判定继续用 id），这里只做展示映射。
const QUALITY_LABELS = {
  hires: 'Hi-Res',
  lossless: 'Lossless',
  exhigh: 'HQ',
  higher: '较高',
  standard: '标准',
};
function qualityLabel(tier) {
  const key = String(tier || '').trim();
  return QUALITY_LABELS[key] || key;
}
// 后端 bitrate 已是 kbps（lofty audio_bitrate 口径），不要再除 1000。
function fmtBitrate(kbps) {
  const n = Number(kbps);
  return n > 0 ? Math.round(n) + ' kbps' : '';
}
// v0.22.9：采样率统一 kHz 无空格，整数不补 .0（44100 → 44.1kHz，48000 → 48kHz）。
function fmtSampleRate(hz) {
  const n = Number(hz);
  if (!(n > 0)) return '';
  return Number((n / 1000).toFixed(1)) + 'kHz';
}

// 歌曲列表列定义（key → 表头文案 + 单元格渲染）。顺序即默认显示顺序。
const COLUMN_DEFS = {
  name: {
    label: '曲名',
    render: (t) =>
      `<div class="name-cell" data-local-id="${t.local_id}" data-unavailable="${t.unavailable ? 'true' : 'false'}">` +
      (t.unavailable ? UNAVAILABLE_MARK_HTML : (isPlayingTrack(t) ? PLAY_MARK_HTML : '')) +
      `<span class="name-text">${esc(t.name)}</span>` +
      (t.has_lyrics ? '<span class="lyric-mark" data-tip="有歌词">词</span>' : '') +
      `</div>`,
  },
  artist: {
    label: '艺人',
    render: (t) => t.artist
      ? `<span class="jump-text artist-text" data-jump="artist" data-value="${esc(t.artist)}" role="link" tabindex="0" data-tip="双击查看这位歌手">${esc(t.artist)}</span>`
      : '',
  },
  album: {
    label: '专辑',
    render: (t) => t.album
      ? `<span class="jump-text album-text" data-jump="album" data-value="${esc(t.album)}" role="link" tabindex="0" data-tip="双击查看这张专辑">${esc(t.album)}</span>`
      : '',
  },
  quality_tier: {
    label: '音质',
    render: (t) => {
      const label = qualityLabel(t.quality_tier);
      return label
        ? `<span class="quality-badge" data-tip="${esc(label)}">${esc(label)}</span>`
        : '';
    },
  },
  duration_ms: { label: '时长', render: (t) => fmtTime(t.duration_ms) },
  file_size: { label: '文件大小', render: (t) => fmtSize(t.file_size) },
  imported_at: { label: '导入时间', render: (t) => fmtDateTimeCell(t.imported_at) },
  created_at: { label: '创建时间', render: (t) => fmtDateTimeCell(t.created_at) },
};

// ---------- v1.4.10 列表排序（会话内，前端本地重排数组本体） ----------
// 排序必须重排 state 数组本身：队列构造 buildQueue、可视段 visibleRange、行委托反查、
// 悬浮卡 trackOf 均依赖数组 / DOM 顺序，只改 DOM 会让播放与显示错位。
const SORT_DEFAULT_KEY = '__default';
// v1.4.14：表头排序双箭头（单个内联 SVG 内两条 45° 细线 chevron，currentColor）。
// 两条 path 共用 14×16 视图、笔画间距 3px、stroke-width 1.6，与全站 1.8px 线性图标协调；
// stroke="currentColor" 落在 path 上以支持按方向独立着色，不污染表头 textContent。
const SORT_IND_HTML =
  '<span class="sort-ind" aria-hidden="true">' +
  '<svg viewBox="0 0 14 16" fill="none" stroke-linecap="round" stroke-linejoin="round">' +
  '<path class="sort-up" d="M3.5 6.5 7 3l3.5 3.5" stroke="currentColor" stroke-width="1.6"/>' +
  '<path class="sort-down" d="M3.5 9.5 7 13l3.5-3.5" stroke="currentColor" stroke-width="1.6"/>' +
  '</svg></span>';
const SORT_COLLATOR = (typeof Intl !== 'undefined' && Intl.Collator)
  ? new Intl.Collator('zh-CN', { numeric: true, sensitivity: 'base' }) : null;
const QUALITY_SORT_RANK = { hires: 5, lossless: 4, exhigh: 3, higher: 2, standard: 1 };
const TRACK_SORT_FIELDS = {
  name: (t) => t.name,
  artist: (t) => t.artist,
  album: (t) => t.album,
  quality_tier: (t) => QUALITY_SORT_RANK[String(t.quality_tier || '')] ?? null,
  duration_ms: (t) => t.duration_ms,
  file_size: (t) => t.file_size,
  imported_at: (t) => t.imported_at,
  created_at: (t) => t.created_at,
};
// 回收站只排 name/artist/source/time（reason/op/勾选不排）；黑名单只排 name/artist/album/time
// （status 由 trashEntries 实时推导，不宜排）。时间按原始毫秒排，不排格式化文本。
const TRASH_SORT_FIELDS = {
  name: (e) => e.name,
  artist: (e) => e.artist,
  source: (e) => trashSourceLabel(e.source_kind, e.source_label),
  time: (e) => e.deleted_at,
};
const BLACKLIST_SORT_FIELDS = {
  name: (r) => r.name,
  artist: (r) => r.artist,
  album: (r) => r.album,
  time: (r) => r.created_at,
};
const SORT_VIEW_ARR = {
  library: 'tracks', favorites: 'favoriteTracks', albums: 'albumTracks',
  artists: 'artistTracks', sources: 'sourceTracks',
};
// 空值恒排末尾（不随升降序翻转）；同值按原下标稳定排序。
function sortRows(list, scope, fields) {
  const s = state.sort[scope];
  if (!s || s.key === SORT_DEFAULT_KEY) return list;
  const get = fields[s.key];
  if (!get) return list;
  const sign = s.dir === 'desc' ? -1 : 1;
  const indexed = list.map((item, i) => ({ item, i }));
  indexed.sort((a, b) => {
    const av = get(a.item), bv = get(b.item);
    const aEmpty = av == null || av === '' || (typeof av === 'number' && !Number.isFinite(av));
    const bEmpty = bv == null || bv === '' || (typeof bv === 'number' && !Number.isFinite(bv));
    if (aEmpty || bEmpty) return aEmpty === bEmpty ? a.i - b.i : (aEmpty ? 1 : -1);
    let c;
    if (typeof av === 'number' && typeof bv === 'number') c = av < bv ? -1 : av > bv ? 1 : 0;
    else {
      const x = String(av), y = String(bv);
      c = SORT_COLLATOR ? SORT_COLLATOR.compare(x, y) : (x < y ? -1 : x > y ? 1 : 0);
    }
    return c ? sign * c : a.i - b.i;
  });
  return indexed.map((x) => x.item);
}
// 数据加载统一出口：保存后端原序快照，再按当前排序写回数组本体。
function setTracksForView(view, arr) {
  const list = arr || [];
  state.sortBase[view] = list;
  const key = SORT_VIEW_ARR[view];
  if (key) state[key] = sortRows(list, view, TRACK_SORT_FIELDS);
  return list;
}
function applyTracksSort(view) {
  const key = SORT_VIEW_ARR[view];
  const base = state.sortBase[view];
  if (key && base) state[key] = sortRows(base, view, TRACK_SORT_FIELDS);
}
// 一级视图 → 排序作用域（search 与 library 共用 state.tracks）。
function sortScopeForTab(tab) {
  return tab === 'favorites' ? 'favorites'
    : tab === 'albums' ? 'albums'
    : tab === 'artists' ? 'artists'
    : tab === 'sources' ? 'sources'
    : 'library';
}
// 三态循环：默认 → 升序 → 降序 → 默认；点序号列（__default）直接恢复默认顺序。
function cycleSort(scope, key) {
  const s = state.sort[scope];
  if (!s) return;
  if (key === SORT_DEFAULT_KEY) { s.key = SORT_DEFAULT_KEY; s.dir = 'asc'; }
  else if (s.key !== key) { s.key = key; s.dir = 'asc'; }
  else if (s.dir === 'asc') s.dir = 'desc';
  else { s.key = SORT_DEFAULT_KEY; s.dir = 'asc'; }
  refreshSortedView(scope);
}
function refreshSortedView(scope) {
  if (scope === 'trash') { renderTrash(); syncTrashHeadSort(); return; }
  if (scope === 'blacklist') { renderBlacklist(); syncTrashHeadSort(); return; }
  const key = SORT_VIEW_ARR[scope];
  if (!key) return;
  applyTracksSort(scope);
  if (scope === 'library' || scope === 'favorites') renderTracks();
  else if (scope === 'albums' && state.currentAlbum) renderBrowseTracks('al-content', state.albumTracks, '暂无歌曲。');
  else if (scope === 'artists' && state.currentArtist) renderBrowseTracks('ar-content', state.artistTracks, '暂无歌曲。');
  else if (scope === 'sources' && state.currentSource) renderBrowseTracks('sv-content', state.sourceTracks, '该曲源暂无歌曲');
}
// 回收站 / 黑名单共用 #trash-table 的两套静态表头：按各自排序态同步箭头与 aria-sort。
function syncTrashHeadSort() {
  ['trash', 'blacklist'].forEach((scope) => {
    const tr = $(scope === 'trash' ? 'trash-head' : 'blacklist-head');
    if (!tr) return;
    const s = state.sort[scope];
    tr.querySelectorAll('th[data-sort-scope]').forEach((th) => {
      if (!th.querySelector('.sort-ind')) th.insertAdjacentHTML('beforeend', SORT_IND_HTML);
      const active = th.dataset.sortKey === s.key;
      th.classList.toggle('is-sorted', active);
      if (active) {
        th.dataset.sortDir = s.dir;
        th.setAttribute('aria-sort', s.dir === 'desc' ? 'descending' : 'ascending');
      } else {
        delete th.dataset.sortDir;
        th.removeAttribute('aria-sort');
      }
    });
  });
}

// 四张歌曲表（曲库 / 播放列表 / 专辑 / 歌手）共用同一套显示列与顺序，
// 「设置 → 列表 → 歌曲列表显示项」的勾选对它们同时生效。
function visibleTrackCols() {
  return state.columns.filter((k) => state.visible.has(k));
}
function trackHeadHtml(cols, sortScope) {
  // 表头浮层化：列名裹进 .th-face（绝对定位、默认透明不占位），由 thead tr:hover 点亮。
  // 排序双箭头 SVG 挂在 th 上：未排序列随表头 hover 显淡双箭头，已排序列常显高亮方向，
  // 其余列仍默认透明不遮挡首行；播放列表走拖拽排序，不传 sortScope → 无排序语义与图标。
  const s = sortScope ? state.sort[sortScope] : null;
  return cols.map((k) => {
    const active = !!(s && s.key === k);
    const dir = active ? s.dir : '';
    const colName = t('column.' + k, { _fallback: COLUMN_DEFS[k].label });
    const aria = active ? ` aria-sort="${dir === 'desc' ? 'descending' : 'ascending'}"` : '';
    const thSort = sortScope ? ` data-sort-scope="${sortScope}" data-sort-key="${k}"${active ? ` data-sort-dir="${dir}"` : ''}` : '';
    const faceSort = sortScope
      ? ` data-sort-scope="${sortScope}" data-sort-key="${k}" role="button" tabindex="0" aria-label="${esc(t('table.sort_aria', { name: colName }))}" data-tip="${esc(t('table.sort_tip', { name: colName }))}"`
      : '';
    return `<th data-col-key="${k}"${aria}${thSort}><span class="th-face"${faceSort}>${esc(colName)}</span>${sortScope ? SORT_IND_HTML : ''}</th>`;
  }).join('');
}
// v1.4.8：compactHide 仅用于主歌曲表，按 name 列在 cols 中的实际下标标记隐藏格，
// 用户调换列序后仍与表头一一对应；回收站 / 播放列表表不传此参数，完全不受影响。
function trackCellsHtml(t, cols, compactHide) {
  const nameIdx = cols.indexOf('name');
  return cols.map((k, i) =>
    `<td${compactHide && i !== nameIdx ? ' data-compact-hide="1"' : ''}>${COLUMN_DEFS[k].render(t)}</td>`
  ).join('');
}
// v1.1.4：收藏心形统一 SVG（同 path 改 fill，根治 ♥/♡ 字符基线跳动）；列表 / 播放栏 / 视图头共用。
// 实心/空心只切 .active 控制 fill，path 与描边完全一致，点击零位移。
const FAV_SVG_PATH = 'M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z';
function favSvgHtml() {
  return '<svg class="fav-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" ' +
    'stroke-width="1.8" stroke-linejoin="round" aria-hidden="true"><path d="' +
    FAV_SVG_PATH + '"/></svg>';
}

// 序号列内嵌收藏心形（不新增独立列，避免破坏列宽 / 拖拽 / nth-child 回归断言）。
// 四表共用：点击心形切换收藏，捕获阶段委托已阻止冒泡到行选中。
function idxCellHtml(t, i, plDrag) {
  const cls = t.favorite ? 'fav-btn active' : 'fav-btn';
  const num = plDrag
    ? `<span class="idx-num pl-drag-handle" draggable="true" data-tip="按住拖动调整顺序" aria-label="拖动调整顺序">${i + 1}</span>`
    : `<span class="idx-num">${i + 1}</span>`;
  // v1.6.0：多选态在行首原位把收藏心形换成方形复选框，不新增列、不破坏列宽与单选 .selected 语义。
  const lead = state.multiSelect
    ? `<input type="checkbox" class="row-check" data-id="${t.local_id}" aria-label="选择「${esc(t.name || '未命名')}」"` +
      `${state.checkedIds.has(Number(t.local_id)) ? ' checked' : ''} />`
    : `<button class="${cls}" type="button" data-id="${t.local_id}" ` +
      `aria-label="${t.favorite ? '取消收藏' : '收藏'}" aria-pressed="${!!t.favorite}">${favSvgHtml()}</button>`;
  return `<td class="idx-col">${lead}${num}</td>`;
}

// 每个页面的「歌曲列表容器」id（用于定位表格、同步选中高亮）。
const VIEW_BOX = {
  library: 'library-scroll',
  playlists: 'pl-content',
  albums: 'al-content',
  artists: 'ar-content',
  // #32：收藏复用曲库表格，故共用同一个滚动容器（无二级栏）。
  favorites: 'library-scroll',
  // v1.1.0：搜索结果页复用曲库表格与同一个滚动容器。
  search: 'library-scroll',
  // v0.12.7：曲源页三级歌曲表容器，供选中高亮 / 右键菜单定位。
  sources: 'sv-content',
};

// 列宽占比下限（%）：与后端 config::MIN_COLUMN_WIDTH_PCT 保持一致。
const MIN_COL_PCT = 4;
// 列宽像素下限（px）：单元格左右内边距合计 24px，再留一点文字宽度；
// 窄于此值浏览器会强制撑宽（border-box 下 padding 不可压缩），导致表格溢出。
const MIN_COL_PX = 48;
// 八列默认宽度占比（%），合计 100；与后端 config.rs 的 default_width_* 保持一致。
const DEFAULT_COL_WIDTHS = {
  name: 24, artist: 16, album: 18, quality_tier: 6,
  duration_ms: 6, file_size: 8, imported_at: 11, created_at: 11,
};

async function api(path, opts) {
  // v0.12.7：可选超时（仅轮询类请求传入）。超时只结束前端等待，
  // 不 abort 后端正在执行的导入；导入请求本身不传 timeoutMs，保持长连接语义。
  const timeoutMs = opts && opts.timeoutMs ? opts.timeoutMs : 0;
  const init = Object.assign({}, opts);
  delete init.timeoutMs;
  let ctrl = null;
  let timer = null;
  if (timeoutMs > 0 && typeof AbortController !== 'undefined') {
    ctrl = new AbortController();
    init.signal = ctrl.signal;
    timer = setTimeout(() => ctrl.abort(), timeoutMs);
  }
  try {
    const res = await fetch(path, init);
    let data = null;
    try { data = await res.json(); } catch (e) { /* 空体 */ }
    return { ok: res.ok, data };
  } catch (e) {
    return { ok: false, data: null };
  } finally {
    if (timer) clearTimeout(timer);
  }
}

// v0.12.7：字典取值的统一入口（旧 dist 缺语言文件时退回 fallback，不外抛）。
// 集中在此处引用 key，便于 check_i18n.py 校验「字典无未使用条目」。
function t(key, params) {
  return (window.KQK && typeof window.KQK.t === 'function')
    ? window.KQK.t(key, params || {}) : ((params && params._fallback) || '');
}

// v1.4.1：导入/曲源更新统一弱提示——黑名单拦截独立计数与歌名明细。
function blacklistSkippedSuffix(data, sep) {
  const n = Number(data && (data.blacklist_skipped ?? 0)) || 0;
  if (!n) return '';
  const titles = Array.isArray(data && data.blacklist_titles) ? data.blacklist_titles : [];
  const detail = titles.length
    ? '（' + titles.slice(0, 3).join('、') + (titles.length > 3 ? '等' : '') + '）' : '';
  return (sep || '；') + t('blacklist.skipped_hint', {
    count: n, titles: detail,
    _fallback: `黑名单拦截 ${n} 首${detail}，未入库`,
  });
}

// v1.3.23：已应用重复决策的候选自动跳过独立计数，与黑名单拦截同口径仅在 >0 时追加。
function alreadyDecidedSuffix(data, sep) {
  const n = Number(data && (data.already_decided_skipped ?? 0)) || 0;
  return n > 0 ? (sep || '；') + `已决策自动跳过 ${n} 首` : '';
}

// v1.3.0：加密曲库平台展示口径（与 app/core/src/encrypted.rs 的 PlatformCounts 对齐）。
// 界面只说「{平台}曲库对应的转换工具」，不出现具体插件名。
const PLUGIN_PLATFORM_NAMES = {
  netease: '网易云', qq: 'QQ 音乐', kugou: '酷狗', kuwo: '酷我',
};

function pluginPlatformLabel(data) {
  const d = data || {};
  const c = d.platform_counts || {};
  const names = Object.keys(PLUGIN_PLATFORM_NAMES)
    .filter((k) => Number(c[k]) > 0)
    .map((k) => PLUGIN_PLATFORM_NAMES[k]);
  if (names.length > 1) return '多平台';
  if (names.length === 1) return names[0];
  return PLUGIN_PLATFORM_NAMES[d.detected_platform] || '加密';
}

function pluginEncryptedFound(data) {
  const d = data || {};
  return !!(d.encrypted_found || d.ncm_found);
}

function pluginLibraryLabel(data) {
  const l = pluginPlatformLabel(data);
  return l === '加密' ? '加密曲库' : l + '曲库';
}

function fmtTime(ms) {
  if (!ms || ms < 0) ms = 0;
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  const r = s % 60;
  return m + ':' + String(r).padStart(2, '0');
}

// ---------- 时间戳显示（导入时间 / 创建时间）----------
// 后端统一给 UNIX **毫秒**（见 db.rs TrackView），用 Date 直接按本地时区渲染，避免
// SQLite datetime 文本（UTC、无时区标记）在浏览器里被误解析成 UTC 或本地时间。
// 同年显示「MM-DD HH:MM」节省列宽，跨年显示「YYYY-MM-DD」；完整值放 title 供 hover 查看。
function fmtDateTimeParts(ms) {
  const n = Number(ms);
  if (!isFinite(n) || n <= 0) return null;
  const d = new Date(n);
  if (isNaN(d.getTime())) return null;
  const p = (x) => String(x).padStart(2, '0');
  const y = d.getFullYear();
  const md = p(d.getMonth() + 1) + '-' + p(d.getDate());
  const hm = p(d.getHours()) + ':' + p(d.getMinutes());
  return {
    full: y + '-' + md + ' ' + hm + ':' + p(d.getSeconds()),
    short: (y === new Date().getFullYear()) ? (md + ' ' + hm) : (y + '-' + md),
  };
}

function fmtDateTimeFull(ms) {
  const p = fmtDateTimeParts(ms);
  return p ? p.full : '';
}

// 列表单元格：空值返回空串（不渲染「—」等占位内容，与信息浮窗口径一致）。
function fmtDateTimeCell(ms) {
  const p = fmtDateTimeParts(ms);
  if (!p) return '';
  return `<span class="dt-cell" data-tip="${esc(p.full)}">${esc(p.short)}</span>`;
}

// ---------- 导入进度面板 ----------
// 后端导入在 blocking 线程执行（HTTP 请求直到全部完成才返回），
// 因此这里在发起导入请求的同时轮询 /api/import-progress 拉取实时快照。
// 轮询在导入请求返回后停止，导入结果仍以请求返回值为准。

const progressState = {
  timer: null,
  // 日志游标：已渲染到的 seq（后端日志「新的在前」，靠 seq 精确取增量，不重不漏）。
  logSeq: 0,
  visible: false,
  // 空积压单行模式：renderProgress 直接 return，避免残留轮询帧覆盖「无积压」提示。
  emptyMode: false,
  // 自动消失定时器（空积压 + 正常完成场景共用）。
  autoHideTimer: null,
  // v0.24.2：完成态延时消失——当前档位时长（断言可读）+ 用户是否正在查看面板（hover/交互时为 true，暂停消失）。
  autoHideMs: 0,
  viewing: false,
  // v0.14.5：任务是否已结算完成（决定完成态收口：标题/按钮/spinner/自动消失）。
  finished: false,
  // v0.24.11：完成态起始时间戳，用于 viewing 顺延的「最大存活」兜底（防鼠标久停面板永不消失）。
  finishedAt: 0,
  // v0.14.5：用户是否已点「×」彻底关闭（此类不再自动弹面板/胶囊，但后台任务继续）。
  dismissed: false,
  // v0.12.18：暂停=POST 后端真实挂起导入线程；停止是协作式取消，不回滚已入库。
  paused: false,
  cancelled: false,
  taskActive: false,
  // 轮询连续失败次数 + 最近一次快照（面板隐藏时供胶囊读取）。
  failStreak: 0,
  lastSnapshot: null,
  // v0.18.5：在途轮询守卫（防慢响应叠加占满 WebView 连接池）+ 列表重绘节流时间戳。
  pollInFlight: false,
  lastListRenderAt: 0,
  // 胶囊状态：updating / paused / stopped / done / error。
  pillMode: 'updating',
  // v0.15.1：任务种类（import=导入 / reorg=曲库重组）与重组计时。
  kind: 'import',
  startedAt: 0,
  pausedAt: 0,
  pausedMs: 0,
  // v0.17.1：导入期间「新入库曲目」增量游标与待刷新缓冲。
  // importSeq 按后端 new_imports[].seq 增量消费；pendingImports 攒够一批（约 10 首）
  // 才追加进 state.tracks 并渲染一次，避免逐首重绘。
  importSeq: 0,
  pendingImports: [],
};

/** 秒 → mm:ss（超过 1 小时显示 hh:mm:ss，用于重组已用 / 预计剩余时间）。 */
function fmtProgressDuration(sec) {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  const mm = String(m).padStart(2, '0');
  const ss = String(r).padStart(2, '0');
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

// 动作 key → 中文文案（与后端 progress.rs 的 ImportAction 对应）。
const ACTION_LABELS = {
  inspect: '读取',
  copy: '复制',
  move: '移动',
  convert: '转换',
  transcode: '转码',
  stage: '暂存',
  skip: '跳过',
};
const STATUS_LABELS = {
  imported: '已入库',
  converted: '待入库',
  skipped: '已跳过',
  held: '重复挂起',
  failed: '失败',
};

// v0.24.2：说明列去掉与状态列重复的尾缀（"…，跳过"等），只留真正原因。
function progressNote(message) {
  if (!message) return '';
  return String(message).replace(/[，,]\s*(跳过|已跳过|失败|入库|已入库)\s*$/, '');
}

function showProgressPanel(title, kind) {
  state.progressTitle = title || '正在处理…';
  const panel = $('progress-panel');
  if (!panel) return;
  clearAutoHideProgressPanel();
  progressState.emptyMode = false;
  // v0.15.1：新一轮任务重置种类与计时；重组据此显示时间行与「结束（回滚）」文案。
  progressState.kind = kind === 'reorg' ? 'reorg' : 'import';
  progressState.startedAt = Date.now();
  progressState.pausedAt = 0;
  progressState.pausedMs = 0;
  progressState.lastListRenderAt = 0;
  const stopBtn = $('pp-stop');
  if (stopBtn) {
    stopBtn.textContent = progressState.kind === 'reorg' ? t('progress.reorg_end', { _fallback: '结束' }) : t('progress.stop', { _fallback: '停止' });
    stopBtn.dataset.tip = progressState.kind === 'reorg' ? '结束并回滚到原结构' : t('progress.stop', { _fallback: '停止导入' });
    stopBtn.setAttribute('aria-label', stopBtn.dataset.tip);
  }
  // v0.14.5：新一轮任务重置完成态 / 关闭态。
  progressState.finished = false;
  progressState.finishedAt = 0;
  progressState.dismissed = false;
  // v0.12.7：新一轮任务重置暂停 / 取消 / 失败计数，收起胶囊。
  progressState.paused = false;
  progressState.cancelled = false;
  progressState.failStreak = 0;
  progressState.taskActive = true;
  progressState.lastSnapshot = null;
  progressState.viewing = false; // v0.24.2：新一轮任务重置查看标记
  // v0.17.1：新一轮任务重置导入明细游标与缓冲。
  progressState.importSeq = 0;
  progressState.pendingImports = [];
  setProgressPillMode('updating');
  hideProgressPill();
  syncProgressButtons();
  panel.hidden = false;
  progressState.visible = true;
  progressState.logSeq = 0;
  $('pp-title').textContent = state.progressTitle;
  $('pp-title').dataset.tip = state.progressTitle;
  $('pp-count').textContent = '';
  // 复位空积压模式隐藏的子元素与进度条状态。
  const bar = panel.querySelector('.pp-bar');
  if (bar) { bar.hidden = false; bar.classList.remove('indeterminate'); }
  const table = $('pp-table');
  if (table) table.hidden = false;
  const log = $('pp-log');
  if (log) { log.hidden = false; log.innerHTML = ''; }
  const failuresBox = $('pp-failures');
  const failuresList = $('pp-failures-list');
  if (failuresBox) failuresBox.hidden = true;
  if (failuresList) failuresList.innerHTML = '';
  const spin = panel.querySelector('.pp-spinner');
  if (spin) spin.hidden = false;
  const timeEl = $('pp-time');
  if (timeEl) timeEl.textContent = '';
  $('pp-summary').textContent = '';
  $('pp-summary').hidden = false;
  const fill = $('pp-bar-fill');
  if (fill) fill.style.width = '0%';
}

// v0.24.2：完成态两段式延时消失。
// - 基础延时分两档（v1.5.4）：无失败 / 未取消的干净完成 3s 快速收成胶囊；
//   有失败或已停止仍留 8s，给用户看清失败明细与停止结果；
// - 大延时 AUTO_HIDE_IDLE_MS：用户查看/操作过面板后，离开再给一段更长时间；
// - 用户正在查看（viewing=true）时暂停消失，直到 pointerleave 才重新启动。
const AUTO_HIDE_CLEAN_MS = 3000;
const AUTO_HIDE_BASE_MS = 8000;
const AUTO_HIDE_IDLE_MS = 20000;
// v0.24.11：完成态最大存活时间——鼠标停在面板上（viewing）时每次到点顺延 20s，
// 若无上限会永远不消失。超过本上限则强制收口，保证「已完成」面板必定自动消失。
const AUTO_HIDE_MAX_ALIVE_MS = 60000;

/** v1.5.4：完成态自动消失基础档位——仅「无失败且未取消」快速收口，异常保留 8s。
 *  settleProgressDone 与 expandProgressPanel 共用，避免重开回看后档位漂移。 */
function progressAutoHideBaseMs() {
  const final = progressState.lastSnapshot;
  const failed = Number(final && final.failed) || 0;
  const cancelled = progressState.cancelled || !!(final && final.cancelled);
  return (cancelled || failed > 0) ? AUTO_HIDE_BASE_MS : AUTO_HIDE_CLEAN_MS;
}

// 安排自动消失；重复调用不叠加。autoHideMs 记录档位供断言读取。
function scheduleAutoHideProgressPanel(ms) {
  clearAutoHideProgressPanel();
  progressState.autoHideMs = ms;
  progressState.autoHideTimer = setTimeout(() => {
    progressState.autoHideTimer = null;
    progressState.autoHideMs = 0;
    // 到点仍在查看（如鼠标未离开）→ 顺延一个大延时；但完成态存活已超上限则强制消失。
    if (progressState.viewing && Date.now() - progressState.finishedAt < AUTO_HIDE_MAX_ALIVE_MS) {
      scheduleAutoHideProgressPanel(AUTO_HIDE_IDLE_MS); return;
    }
    progressState.emptyMode = false;
    finishProgressPanel();
  }, ms);
}

function clearAutoHideProgressPanel() {
  if (progressState.autoHideTimer) {
    clearTimeout(progressState.autoHideTimer);
    progressState.autoHideTimer = null;
  }
  progressState.autoHideMs = 0;
}

/** v0.24.2：用户 hover / 点击 / 滚动面板 → 暂停自动消失（查看期间不消失）。
 *  v1.3.1：只顺延不清空兜底——若 pointerleave 从未触发，也要在最大存活时刻强制收口，
 *  避免「已完成」面板永久停留。 */
function holdProgressAutoHide() {
  if (!progressState.finished) return; // 仅完成态需要防消失；进行中本无定时器
  progressState.viewing = true;
  if (!progressState.autoHideTimer) {
    const remain = Math.max(1000, AUTO_HIDE_MAX_ALIVE_MS - (Date.now() - progressState.finishedAt));
    scheduleAutoHideProgressPanel(remain);
  }
}

/** v0.24.2：鼠标离开面板 → 若此前在查看，重新启动大延时；期间再交互会再次 hold。 */
function releaseProgressAutoHide() {
  if (!progressState.viewing) return;
  progressState.viewing = false;
  if (progressState.finished && !progressState.dismissed) {
    scheduleAutoHideProgressPanel(AUTO_HIDE_IDLE_MS);
  }
}

// 启动进度轮询（每 400ms 拉一次）。幂等：重复调用不会起多个定时器。
function startProgressPolling() {
  stopProgressPolling();
  progressState.taskActive = true;
  progressState.timer = setInterval(pollProgress, 400);
}

function stopProgressPolling() {
  if (progressState.timer) {
    clearInterval(progressState.timer);
    progressState.timer = null;
  }
}

async function pollProgress() {
  // v0.18.5：400ms 定频下若单帧响应变慢，旧写法会叠加多个在途请求占满 WebView 连接池；
  // 在途守卫让慢帧自然跳过，下一帧再拉，任务结束靠 finishProgressTask 补最终快照。
  if (progressState.pollInFlight) return;
  progressState.pollInFlight = true;
  try {
    await pollProgressOnce();
  } finally {
    progressState.pollInFlight = false;
  }
}

async function pollProgressOnce() {
  // v0.18.5：超时 3s→8s（大列表重绘拖住主线程时 3s 极易误判断连）；
  // 任务仍在跑时连续失败只静默重试，不弹「连接异常」；恢复后自动清零并退出 error 态。
  const { ok, data } = await api('/api/import-progress', { timeoutMs: 8000 });
  if (!ok || !data) {
    progressState.failStreak += 1;
    if (progressState.failStreak === 5 && !progressState.taskActive) {
      setProgressPillMode('error');
      setHint(t('progress.conn_error', { _fallback: '连接异常，进度刷新暂不可用' }));
    }
    return;
  }
  progressState.failStreak = 0;
  if (progressState.pillMode === 'error') setProgressPillMode('updating');
  progressState.lastSnapshot = data;
  // 后端已收敛（processed 到达 total）→ 胶囊切「已完成」。
  // v0.12.18：以快照的 paused 为真值同步前端暂停态（后端才是暂停的唯一事实源）。
  progressState.paused = !!data.paused;
  if (data.cancelled) setProgressPillMode('stopped');
  else if (data.paused) setProgressPillMode('paused');
  else if (data.total > 0 && data.processed >= data.total && !data.running) setProgressPillMode('done');
  else if (progressState.pillMode === 'paused') setProgressPillMode('updating');
  renderProgress(data);
  consumeImportTracks(data);
  // v0.18.11：启动自动更新没有前端可 await 的请求，收敛后在这里主动收口
  // （手动任务仍由 finishProgressTask 负责，避免两条路径重复刷列表）。
  if (data.ui_mode === 'pill' && progressState.taskActive && !data.running) {
    consumeImportTracks(data, true);
    reloadCurrentTracks();
    settleProgressDone();
  }
  syncProgressButtons();
}

/** v1.5.13：与后端 db::list_tracks 对齐的前端过滤口径，用于导入增量 new_imports。
 *  state.tracks 是「全部」与「搜索结果」共用表：搜索页只认搜索词，
 *  音质 / 仅看不可访问沿用 state.trackFilters（筛选条在搜索页也常显）。 */
function matchesCurrentListFilters(t) {
  const f = state.trackFilters || {};
  if (f.quality === 'lossless' || f.quality === 'hires') {
    if (t.quality_tier !== f.quality) return false;
  } else if (f.quality === 'lossless_up') {
    if (t.quality_tier !== 'lossless' && t.quality_tier !== 'hires') return false;
  }
  if (f.unavailable && !t.unavailable) return false;
  const kw = String(state.activeTab === 'search' ? (state.searchQuery || '') : '').trim();
  if (!kw) return true;
  // SQLite LIKE %kw%：% / _ 为通配符，ASCII 不区分大小写。
  const like = kw.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/%/g, '.*').replace(/_/g, '.');
  const re = new RegExp(like, 'i');
  return [t.name, t.artist, t.album].some((v) => re.test(String(v == null ? '' : v)));
}

/** v0.17.2：导入期间把后端 new_imports 增量按 seq 攒入缓冲，每约 10 首追加进
 *  全部列表并渲染一次；收敛时 flush 剩余。v0.17.2 两处修复：① 去掉 state.activeTab==='library'
 *  门槛（曲源页 / 向导导入也照常累积，否则导入期间列表不刷新）；② 新增 force 参数，供
 *  finishProgressTask 在轮询停止后用最终快照强制刷出尾批（不足 10 首时原逻辑永远丢失）。
 *  v1.5.13：追加前按当前视图生效的搜索词 / 筛选条件过滤，避免搜索页点更新时
 *  不匹配的新导入歌曲混进搜索结果（或绕过音质 / 仅看不可访问筛选）。
 *  重组任务不处理。 */
function consumeImportTracks(p, force) {
  if (progressState.kind !== 'reorg' && Array.isArray(p.new_imports)) {
    const fresh = p.new_imports.filter((t) => (t.seq || 0) > progressState.importSeq);
    if (fresh.length) {
      fresh.sort((a, b) => (a.seq || 0) - (b.seq || 0));
      for (const t of fresh) progressState.importSeq = Math.max(progressState.importSeq, t.seq || 0);
      progressState.pendingImports.push(...fresh);
    }
    // 每攒够 10 首刷一次；导入已收敛或 finish 强制时把剩余全部刷出（不遗漏尾批）。
    // v0.18.5：全量重建表格在大曲库下很重，非收敛帧至少间隔 1s 才重绘一次；
    // 未刷的曲目继续留在 pendingImports，收敛 / force 时一次性 flush，不丢数据。
    const settled = !!force || (!p.running && p.total > 0 && p.processed >= p.total);
    if (progressState.pendingImports.length >= 10 || (settled && progressState.pendingImports.length)) {
      const now = Date.now();
      if (settled || now - progressState.lastListRenderAt >= 1000) {
        // v1.4.10：排序态下 sortBase.library 与 state.tracks 是不同数组，新导入曲目须同步
        // 追加到原序快照并重排，避免新歌被甩到末尾或「恢复默认顺序」时丢失。
        const base = state.sortBase.library;
        const baseSeparate = base && base !== state.tracks;
        const addedTracks = [];
        for (const t of progressState.pendingImports) {
          if (!matchesCurrentListFilters(t)) continue;
          if (!state.tracks.some((x) => Number(x.local_id) === Number(t.local_id))) {
            state.tracks.push(t);
            addedTracks.push(t);
          }
        }
        progressState.pendingImports = [];
        progressState.lastListRenderAt = now;
        // 不原地改 base（可能与后端响应 / mock 源共享引用）；用 concat 生成新原序快照后重排。
        if (baseSeparate && addedTracks.length) {
          state.sortBase.library = base.concat(addedTracks);
          applyTracksSort('library');
        }
        if (addedTracks.length) renderTracks();
      }
    }
  }
}

function renderProgress(p) {
  const panel = $('progress-panel');
  if (!panel) return;
  // v0.12.18：暂停时面板保持展开并继续显示真实进度（不再只在胶囊显示）；
  // 仅「面板收起」时才跳过面板 DOM，仅更新胶囊。
  if (!progressState.visible) {
    // v0.14.5：用户点「×」彻底关闭后，后台轮询更新也不再弹胶囊。
    // v1.2.14：已收口后残留的在途轮询帧同样不得弹回胶囊——否则自动消失定时器收口
    // （finishProgressPanel）后胶囊会永久留在屏幕上（启动自动更新 pill 路径最常见）。
    if (!progressState.dismissed && !progressState.finished) renderProgressPill(p);
    return;
  }
  // 空积压单行模式：残留轮询帧不要覆盖「无积压」提示。
  if (progressState.emptyMode) return;

  // 标题：本次任务来源 + 真实状态。
  // v0.14.5：完成态用「已完成」收口（不再停在「导入中」）；v0.12.18 的暂停/停止态保留。
  const title = $('pp-title');
  if (title && p.source) {
    let fullTitle;
    if (progressState.kind === 'reorg') {
      // 重组阶段文案由后端 set_source 下发（扫描 / 移动 / 清理 / 回滚 / 完成），
      // 不再拼「导入中」；暂停单独标注，完成/取消状态已含在后端文案里。
      fullTitle = p.source + (p.paused && !p.cancelled && !progressState.finished ? '（已暂停）' : '');
    } else {
      // 后端已收敛（running=false 且 processed 达 total）也视为完成，避免异步快照稍慢时
      // 面板停在「导入中」——这是「看起来已完成却还显示更新中」的直接修复。
      const backendDone = !p.running && p.total > 0 && p.processed >= p.total;
      const phase = p.cancelled
        ? t('progress.stopped', { _fallback: '已停止' })
        : (progressState.finished || backendDone)
          ? t('progress.done', { _fallback: '已完成' })
          : p.paused
            ? t('progress.paused', { _fallback: '已暂停' })
            : t('progress.updating', { _fallback: '导入中' });
      fullTitle = p.source + '：' + phase;
    }
    title.textContent = fullTitle;
    title.dataset.tip = fullTitle; // 超长时悬停可见全文
  }

  // 计数：主行 N/M（v0.24.2 从头部移到底部主行，样式与胶囊同构）。
  const count = $('pp-count');
  if (count) {
    count.textContent = p.total > 0 ? `${p.processed} / ${p.total}` : `${p.processed}`;
  }
  const primary = $('pp-primary');
  if (primary) {
    // 状态类跟随胶囊口径，供状态点着色。
    let pm = 'updating';
    if (p.cancelled) pm = 'stopped';
    else if (p.paused) pm = 'paused';
    else if (p.total > 0 && p.processed >= p.total && !p.running) pm = 'done';
    primary.className = 'pp-primary st-' + pm;
  }

  // 进度条：总数未知（扫描阶段）时用不确定态（CSS 动画）。
  const fill = $('pp-bar-fill');
  if (fill) {
    if (p.total > 0) {
      const pct = Math.min(100, Math.round((p.processed / p.total) * 100));
      fill.style.width = pct + '%';
      fill.parentElement.classList.remove('indeterminate');
    } else {
      fill.style.width = '30%';
      fill.parentElement.classList.add('indeterminate');
    }
  }

  // v0.24.2：当前处理文件并入三列日志首行（状态=动作+"中"、说明空），不再单独占一行。

  // v0.15.1：重组显示已用 / 预计剩余时间（线性外推；暂停期间不计入已用）。
  const timeEl = $('pp-time');
  if (timeEl) {
    if (progressState.kind === 'reorg' && progressState.startedAt) {
      const now = Date.now();
      if (p.paused && !progressState.pausedAt) progressState.pausedAt = now;
      if (!p.paused && progressState.pausedAt) {
        progressState.pausedMs += now - progressState.pausedAt;
        progressState.pausedAt = 0;
      }
      const pausedNow = progressState.pausedAt ? now - progressState.pausedAt : 0;
      const elapsedMs = Math.max(0, now - progressState.startedAt - progressState.pausedMs - pausedNow);
      const elapsed = Math.floor(elapsedMs / 1000);
      let txt = (progressState.finished ? '用时 ' : '已用 ') + fmtProgressDuration(elapsed);
      if (p.paused && !progressState.finished) txt += ' · 预计剩余 —（已暂停）';
      else if (progressState.finished || p.cancelled) { /* 完成 / 结束不再显示剩余 */ }
      else if (p.total > 0 && p.processed > 0) {
        const remain = Math.ceil((p.total - p.processed) * elapsedMs / p.processed / 1000);
        txt += ' · 预计剩余 ' + fmtProgressDuration(remain);
      } else txt += ' · 预计剩余 —';
      timeEl.textContent = txt;
    } else {
      timeEl.textContent = '';
    }
  }

  // v0.24.2：三列动作日志（歌名 / 状态 / 说明）。后端 recent「新的在前」，按 seq 取增量（不重不漏）。
  // 顺序不改：反向插入使列表「旧在上、新在下」；同一文件多行并存（不删旧）。
  const log = $('pp-log');
  if (log) {
    const fresh = (p.recent || []).filter((e) => (e.seq || 0) > progressState.logSeq);
    const running = p.running && !p.cancelled && !p.finished && !progressState.finished;
    const verb = p.current_action ? (ACTION_LABELS[p.current_action] || p.current_action) : '';
    // 当前处理行置顶：状态=动作+"中"（如 复制中/转换中），说明空；任务收敛后隐藏。
    let curRow = log.querySelector('.pp-log-current');
    if (!curRow) {
      curRow = document.createElement('li');
      curRow.className = 'pp-log-item pp-log-current st-current';
      curRow.innerHTML = '<span class="pp-log-name"></span><span class="pp-log-status"></span><span class="pp-log-note"></span>';
      log.insertBefore(curRow, log.firstChild);
    }
    if (running && p.current_file) {
      curRow.hidden = false;
      const nameEl = curRow.querySelector('.pp-log-name');
      const stEl = curRow.querySelector('.pp-log-status');
      nameEl.textContent = p.current_file;
      nameEl.dataset.tip = p.current_file;
      stEl.textContent = verb ? verb + '中' : '处理中';
    } else {
      curRow.hidden = true;
    }
    if (fresh.length) {
      // fresh 是新→旧，反向插入使历史行「旧在上、新在下」；当前处理行始终在最顶。
      for (let i = fresh.length - 1; i >= 0; i--) {
        const e = fresh[i];
        progressState.logSeq = Math.max(progressState.logSeq, e.seq || 0);
        const li = document.createElement('li');
        li.className = 'pp-log-item st-' + e.status;
        const st = STATUS_LABELS[e.status] || e.status;
        const note = progressNote(e.message);
        li.innerHTML = `<span class="pp-log-name" data-tip="${esc(e.name)}">${esc(e.name)}</span>` +
          `<span class="pp-log-status">${esc(st)}</span>` +
          `<span class="pp-log-note" data-tip="${esc(note)}">${esc(note)}</span>`;
        log.insertBefore(li, curRow.nextSibling);
        // 只保留最近 60 条 DOM 节点，避免长时间导入堆积。
        while (log.children.length > 60) log.removeChild(log.lastChild);
      }
      log.scrollTop = log.scrollHeight;
    }
  }

  // v1.3.3：导入日志与失败明细共用总行数预算（10 行 / 矮窗口 5 行），面板高度恒定封顶。
  // 失败区先占 N 行（最多 4 行，矮窗口 2 行，超出滚动），导入日志只显示 10-N 行。
  // N=0 且无日志行时连表头一起收起，不留空白面板；当前处理行计入导入日志行数。
  const table = $('pp-table');
  const logEl = $('pp-log');
  const cap = window.innerHeight <= 620 ? 5 : 10;
  const failureCap = cap <= 5 ? 2 : 4;
  const failureRows = renderProgressFailures(p, failureCap);
  if (table && logEl) {
    let rows = 0;
    for (const child of logEl.children) if (!child.hidden) rows++;
    const visible = Math.min(rows, Math.max(1, cap - failureRows));
    const h = visible * 20;
    table.hidden = visible === 0;
    if (logEl.style.height !== h + 'px') logEl.style.height = h + 'px';
  }

  // 底部汇总计数；取消后切换为「已停止，保留已入库」。
  // 重复挂起计入 held，结果分布见底部汇总。
  const sum = $('pp-summary');
  if (sum && progressState.kind === 'reorg') {
    sum.textContent = p.cancelled
      ? '已结束并回滚到原结构'
      : (progressState.finished || (!p.running && p.total > 0 && p.processed >= p.total))
        ? `重组完成：已移动 ${p.processed} 首`
        : `正在重组：已处理 ${p.processed}${p.total ? ' / ' + p.total : ''} 首`;
    sum.classList.toggle('is-stopped', !!p.cancelled);
  } else if (sum) {
    const parts = [`入库 ${p.imported}`, `跳过 ${p.skipped}`];
    if (p.held) parts.push(`重复挂起 ${p.held}`);
    if (p.failed) parts.push(`失败 ${p.failed}`);
    // v1.3.1：整源跳过等全零收敛时补「无新增」，避免 0 被误读为卡住。
    const allZero = !p.imported && !p.skipped && !p.held && !p.failed;
    if (allZero && (progressState.finished || (!p.running && p.total > 0 && p.processed >= p.total)) && !p.cancelled) {
      parts.push('无新增');
    }
    sum.textContent = p.cancelled
      ? t('progress.stopped_keep', { _fallback: '已停止，保留已入库' }) + '，' + parts.join('，')
      : parts.join('，');
    sum.classList.toggle('is-stopped', !!p.cancelled);
  }
}

/** 失败明细常驻区：数据来自后端 failures（独立于 100 条滚动日志），
 *  不会被成百上千条跳过/入库行冲没。v1.3.3 与导入日志共用 10 行预算：
 *  仅渲染最近 N 条（最多 4 条 / 矮窗口 2 条），超出滚动，返回实际显示行数。
 *  顺序与滚动日志一致（旧在上、新在下），说明列加宽便于直接查看报错。 */
function renderProgressFailures(p, rowCap) {
  const box = $('pp-failures');
  const head = $('pp-failures-head');
  const list = $('pp-failures-list');
  if (!box || !head || !list) return 0;
  const failures = Array.isArray(p.failures) ? p.failures : [];
  if (!failures.length) {
    box.hidden = true;
    head.textContent = '';
    list.innerHTML = '';
    list.style.height = '';
    return 0;
  }
  box.hidden = false;
  head.textContent = '失败明细（' + (p.failed || failures.length) + '）';
  const n = Math.min(failures.length, Math.max(1, rowCap || 4));
  list.innerHTML = '';
  // failures 后端新的在前；取最近 n 条并反向追加，使旧在上、新在下。
  for (let i = failures.length - 1; i >= failures.length - n; i--) {
    const e = failures[i];
    const li = document.createElement('li');
    li.className = 'pp-log-item st-failed';
    const note = progressNote(e.message);
    li.innerHTML = `<span class="pp-log-name" data-tip="${esc(e.name)}">${esc(e.name)}</span>` +
      `<span class="pp-log-note" data-tip="${esc(note)}">${esc(note)}</span>`;
    list.appendChild(li);
  }
  const h = n * 20;
  if (list.style.height !== h + 'px') list.style.height = h + 'px';
  return n;
}

// ---------- v0.12.7 胶囊 / 暂停 / 停止 ----------
function progressPillLabel(mode) {
  if (mode === 'paused') return t('progress.paused', { _fallback: '已暂停' });
  if (mode === 'stopped') return progressState.kind === 'reorg' ? '已结束' : t('progress.stopped', { _fallback: '已停止' });
  if (mode === 'done') return t('progress.done', { _fallback: '已完成' });
  if (mode === 'error') return t('progress.conn_error', { _fallback: '连接异常' });
  return progressState.kind === 'reorg' ? '重组中' : t('progress.updating', { _fallback: '导入中' });
}

function setProgressPillMode(mode, failed) {
  progressState.pillMode = mode;
  const hasFailed = mode === 'done' && Number(failed) > 0;
  const pill = $('progress-pill');
  if (pill) {
    pill.className = 'progress-pill st-' + (hasFailed ? 'failed' : mode);
    pill.dataset.tip = hasFailed ? '点击查看本次导入进度与失败明细' : '点击查看本次导入进度';
  }
  const status = $('pill-status');
  if (status) status.textContent = hasFailed ? `已完成 · 失败 ${failed}` : progressPillLabel(mode);
  const dot = $('pill-dot');
  if (dot) dot.className = 'pill-dot';
}

function renderProgressPill(p) {
  const count = $('pill-count');
  if (count) count.textContent = p && p.total > 0 ? `${p.processed} / ${p.total}` : `${(p && p.processed) || 0}`;
  // v0.24.2：胶囊补来源（与面板主进度行同构），CSS 限宽省略防撑破。
  const src = $('pill-source');
  if (src) { const text = (p && p.source) || ''; src.textContent = text; src.dataset.tip = text; }
  if (p && p.cancelled) setProgressPillMode('stopped');
  showProgressPill();
}

function showProgressPill() {
  const pill = $('progress-pill');
  if (pill) pill.hidden = false;
}

function hideProgressPill() {
  const pill = $('progress-pill');
  if (pill) pill.hidden = true;
}

/** 按当前状态同步「暂停/继续」「停止」「最小化/关闭」按钮文案、可用态。 */
function syncProgressButtons() {
  // v0.14.5：完成/取消/未激活后禁用暂停与停止（消除「点了没反应」的误导）。
  const dead = progressState.finished || progressState.cancelled || !progressState.taskActive;
  const pause = $('pp-pause');
  if (pause) {
    pause.textContent = progressState.paused
      ? t('progress.resume', { _fallback: '继续' })
      : t('progress.pause', { _fallback: '暂停' });
    pause.classList.toggle('is-active', progressState.paused);
    pause.disabled = dead;
  }
  const stop = $('pp-stop');
  if (stop) stop.disabled = dead || !!progressState.cancelled;
}

/** 收起：保留轮询（后台继续）、只显示胶囊；任务结束才真正停轮询。 */
function collapseProgressPanel() {
  const panel = $('progress-panel');
  if (panel) panel.hidden = true;
  progressState.visible = false;
  progressState.viewing = false; // v0.24.2：面板收起，清除查看标记
  renderProgressPill(progressState.lastSnapshot);
}

/** 「×」彻底关闭：隐藏面板与胶囊且不再弹出；后台导入继续，不碰轮询/taskActive。 */
function dismissProgressPanel() {
  const panel = $('progress-panel');
  if (panel) panel.hidden = true;
  progressState.visible = false;
  progressState.dismissed = true;
  progressState.viewing = false; // v0.24.2
  clearAutoHideProgressPanel();
  hideProgressPill();
}

/** 完成态收口（v0.14.5）：渲染最终帧、标题「已完成」、按钮禁用、停 spinner、胶囊 done，
 *  并按结果安排自动消失（干净 3s / 异常 8s）。幂等：重复调用不再叠加定时器。 */
function settleProgressDone() {
  // v1.2.14：完成即停轮询。启动自动更新走 ui_mode='pill'，没有可 await 的导入请求，
  // 旧逻辑收口后仍每 400ms 轮询：重复收口不断刷新 finishedAt 令 60s 上限永不触发，
  // 且定时器收口后的在途帧会把胶囊重新弹回。手动任务在此重复停一次无副作用。
  stopProgressPolling();
  progressState.finished = true;
  // v1.3.1：完成时刻只在本轮首次收口时记一次，避免串行多曲源重复收口不断推后 60s 存活上限。
  if (!progressState.finishedAt) progressState.finishedAt = Date.now();
  progressState.paused = false;
  const final = progressState.lastSnapshot;
  // 面板可见且非空积压：用最终快照刷新（标题走「已完成」、计数补上重复挂起）。
  if (final && progressState.visible && !progressState.emptyMode) renderProgress(final);
  const failed = Number(final && final.failed) || 0;
  setProgressPillMode(progressState.cancelled ? 'stopped' : 'done', failed);
  if (!progressState.visible && !progressState.dismissed) showProgressPill();
  syncProgressButtons();
  const panel = $('progress-panel');
  const spin = panel && panel.querySelector('.pp-spinner');
  if (spin) spin.hidden = true;
  // v1.3.3 / v1.5.4：完成态统一走有界自动消失（面板收口后保留胶囊作为回看入口），
  // 干净完成 3s、有失败 / 已停止 8s。沿用 v0.24.11 竞态修复：只要没有在途定时器且未手动关闭，
  // 就补排消失定时器（避免串行多曲源里前一轮面板永久卡在「已完成」）。
  if (!progressState.dismissed && !progressState.autoHideTimer) {
    scheduleAutoHideProgressPanel(progressAutoHideBaseMs());
  }
}

/** 任务结束：停轮询、隐藏面板（自动消失定时器用）；完成态保留胶囊作为回看入口。 */
function finishProgressPanel() {
  stopProgressPolling();
  progressState.taskActive = false;
  clearAutoHideProgressPanel();
  progressState.viewing = false; // v0.24.2
  progressState.emptyMode = false;
  const panel = $('progress-panel');
  if (panel) panel.hidden = true;
  progressState.visible = false;
  // v1.3.3：面板自动收口后仍保留「已完成 / 已完成 · 失败 N」胶囊，点胶囊可重开面板回看本次日志与失败明细；
  // 仅手动 × 关闭（dismissed）或未完成态的强制收口才连胶囊一起隐藏。
  if (progressState.finished && !progressState.dismissed) {
    const final = progressState.lastSnapshot;
    const failed = progressState.cancelled ? 0 : (Number(final && final.failed) || 0);
    setProgressPillMode(progressState.cancelled ? 'stopped' : 'done', failed);
    renderProgressPill(final);
  } else {
    hideProgressPill();
  }
}

/** 导入请求返回：主动拉一次最终快照（此刻后端 running=false、计数已结算），
 *  解决「面板停在倒数第二帧（入库 20 vs 主界面 23）」，随后完成态收口 + 自动消失。 */
function finishProgressTask() {
  stopProgressPolling();
  progressState.taskActive = false;
  progressState.failStreak = 0;
  // v0.24.11：返回 Promise，供串行多曲源导入（importSource）await 到收口完成再进入下一曲源，
  // 避免下一轮的 showProgressPanel() 清掉本轮刚排的消失定时器。
  return api('/api/import-progress', { timeoutMs: 3000 }).then(({ ok, data }) => {
    if (ok && data) {
      progressState.lastSnapshot = data;
      progressState.cancelled = !!data.cancelled;
      // v0.17.2 A：轮询已停，这里用最终快照强制刷出不足 10 首的尾批 new_imports。
      consumeImportTracks(data, true);
    }
    // v0.17.2 B：导入完成后无条件重载权威列表，确保增量链路失效时列表也不为空。
    if (progressState.kind !== 'reorg') reloadCurrentTracks();
    settleProgressDone();
  }).catch(() => {
    if (progressState.kind !== 'reorg') reloadCurrentTracks();
    settleProgressDone();
  });
}

/** v0.18.11：启动时若后端正在跑「启动自动更新」，只挂胶囊、不展开面板。
 *  用户点胶囊仍走 expandProgressPanel() 展开完整明细。 */
async function maybeAttachAutoUpdatePill() {
  if (progressState.taskActive || progressState.dismissed) return;
  const { data } = await api('/api/import-progress', { timeoutMs: 3000 });
  if (!data || !data.running || data.ui_mode !== 'pill') return;
  progressState.taskActive = true;
  progressState.finished = false;
  progressState.dismissed = false;
  progressState.visible = false;
  progressState.emptyMode = false;
  progressState.kind = 'import';
  progressState.lastSnapshot = data;
  progressState.importSeq = 0;
  progressState.pendingImports = [];
  progressState.logSeq = 0;
  setProgressPillMode('updating');
  showProgressPill();
  startProgressPolling();
}

/** 面板隐藏后重新展开：恢复轮询；暂停态以后端快照为准，不在此擅自清除。 */
function expandProgressPanel() {
  const panel = $('progress-panel');
  if (panel) panel.hidden = false;
  progressState.visible = true;
  progressState.dismissed = false;
  progressState.viewing = false; // v0.24.2：重新展开，清除查看标记
  clearAutoHideProgressPanel();
  setProgressPillMode(progressState.cancelled ? 'stopped'
    : (progressState.paused ? 'paused'
      : (progressState.taskActive ? 'updating' : (progressState.pillMode === 'error' ? 'error' : 'done'))));
  hideProgressPill();
  syncProgressButtons();
  if (progressState.taskActive) startProgressPolling();
  if (progressState.lastSnapshot) renderProgress(progressState.lastSnapshot);
  // v1.3.3 / v1.5.4：从「已完成」胶囊重新展开回看时，同样按结果档位排有界自动消失，避免面板永久停留。
  if (progressState.finished && !progressState.dismissed && !progressState.autoHideTimer) {
    scheduleAutoHideProgressPanel(progressAutoHideBaseMs());
  }
}

/** 暂停 / 继续：POST 后端真实挂起/恢复导入；暂停时面板保持展开并继续轮询，进度自然停在最新帧。 */
async function toggleProgressPause() {
  if (!progressState.taskActive) return;
  const toPaused = !progressState.paused;
  const endpoint = toPaused ? '/api/import-pause' : '/api/import-resume';
  const { ok } = await api(endpoint, { method: 'POST', timeoutMs: 3000 });
  if (!ok) {
    setHint(t('progress.toggle_error', { _fallback: '连接异常，暂停 / 继续请求未生效' }));
    return;
  }
  progressState.paused = toPaused;
  progressState.visible = true;
  const panel = $('progress-panel');
  if (panel) panel.hidden = false;
  hideProgressPill();
  setProgressPillMode(toPaused ? 'paused' : 'updating');
  syncProgressButtons();
  // 暂停后不停止轮询：后端挂起进度自然不动；继续后立即恢复真实刷新。
  if (!progressState.timer && progressState.taskActive) startProgressPolling();
  // 用刚请求的暂停态覆盖快照再渲染，让标题/状态即时反映，不等下一次轮询帧。
  if (progressState.lastSnapshot) {
    renderProgress(Object.assign({}, progressState.lastSnapshot, { paused: toPaused }));
  }
}

/** 停止：POST 取消标志。导入=保留已入库；重组=整体回滚到原结构。 */
async function stopProgressTask() {
  if (!progressState.taskActive || progressState.cancelled) return;
  progressState.cancelled = true;
  setProgressPillMode('stopped');
  syncProgressButtons();
  const { ok } = await api('/api/import-cancel', { method: 'POST', timeoutMs: 3000 });
  if (!ok) setHint(t('progress.conn_error', { _fallback: '连接异常，进度刷新暂不可用' }));
  // 保持轮询到后端收敛，胶囊持续显示 N/M 与「已停止」。
  if (!progressState.timer && progressState.taskActive) startProgressPolling();
}

// v0.14.5：最小化=收起为胶囊（可点胶囊恢复）；×=彻底关闭（不再弹，后台继续）。
const ppMinimize = $('pp-minimize');
if (ppMinimize) ppMinimize.addEventListener('click', collapseProgressPanel);
const ppClose = $('pp-close');
if (ppClose) ppClose.addEventListener('click', dismissProgressPanel);
const ppPause = $('pp-pause');
if (ppPause) ppPause.addEventListener('click', toggleProgressPause);
const ppStop = $('pp-stop');
if (ppStop) ppStop.addEventListener('click', stopProgressTask);
// v1.5.2：胶囊由 <button> 改为 <div role="button">，内嵌独立关闭 X（按钮不可嵌套）。
// 点胶囊主体 / Enter / Space 展开回看；点 X 复用面板 × 的 dismissProgressPanel()，不冒泡展开。
const progressPill = $('progress-pill');
if (progressPill) {
  progressPill.addEventListener('click', (e) => {
    if (e.target.closest && e.target.closest('#pill-close')) return;
    expandProgressPanel();
  });
  progressPill.addEventListener('keydown', (e) => {
    if (e.target !== progressPill) return;
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); expandProgressPanel(); }
  });
}
const pillClose = $('pill-close');
if (pillClose) pillClose.addEventListener('click', (e) => {
  e.stopPropagation();
  dismissProgressPanel();
});
// v0.24.2：完成态延时消失的交互感知——查看/操作面板时暂停，离开后重新计时。
const progressPanelEl = $('progress-panel');
if (progressPanelEl) {
  progressPanelEl.addEventListener('pointerenter', holdProgressAutoHide);
  progressPanelEl.addEventListener('pointerdown', holdProgressAutoHide);
  progressPanelEl.addEventListener('wheel', holdProgressAutoHide, { passive: true });
  progressPanelEl.addEventListener('pointerleave', releaseProgressAutoHide);
}

// 文件大小格式化（字节 → 易读单位）。
function fmtSize(bytes) {
  if (!bytes || bytes < 0) bytes = 0;
  if (bytes < 1024) return bytes + ' B';
  const kb = bytes / 1024;
  if (kb < 1024) return kb.toFixed(1) + ' KB';
  const mb = kb / 1024;
  if (mb < 1024) return mb.toFixed(1) + ' MB';
  return (mb / 1024).toFixed(2) + ' GB';
}

function esc(s) {
  return String(s == null ? '' : s).replace(/[&<>"]/g, (c) =>
    ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c])
  );
}

let hintHideTimer = null;
let hintClearTimer = null;
const HINT_SLIDE_MS = 180;   // 与 CSS 滑出过渡同长：先滑走、后清文字
function hideHint() {
  if (hintHideTimer) { clearTimeout(hintHideTimer); hintHideTimer = null; }
  if (hintClearTimer) { clearTimeout(hintClearTimer); hintClearTimer = null; }
  const wrap = $('hint-wrap');
  if (!wrap || wrap.hidden) return;
  wrap.hidden = true;   // 先触发向上收回动画，文字仍在条内
  hintClearTimer = setTimeout(() => { hintClearTimer = null; $('hint').textContent = ''; }, HINT_SLIDE_MS);
}
/** 成功反馈可传 autoHideMs 定时收起；错误 / 失败类不传，保持常驻。 */
/** 弹窗打开时弱提示需浮到遮罩之上，否则设置窗/重复窗等 30+ 处弹窗内提示全被 .modal-mask 盖住。 */
function syncHintOverlay() {
  document.body.classList.toggle('hint-over-modal', !!document.querySelector('.modal-mask:not([hidden])'));
}
new MutationObserver(syncHintOverlay).observe(document, {
  subtree: true, attributes: true, attributeFilter: ['hidden'],
});
function setHint(msg, opts) {
  if (hintHideTimer) { clearTimeout(hintHideTimer); hintHideTimer = null; }
  if (hintClearTimer) { clearTimeout(hintClearTimer); hintClearTimer = null; }
  // 先让 live region 所在的 #hint-wrap 脱离 hidden 进入无障碍树，再写文案，避免读屏器漏播；
  // 同一同步任务内完成，不改变可见样式、滑出动画与断言时序。
  const wrap = $('hint-wrap');
  if (wrap) {
    wrap.hidden = !msg;
    wrap.dataset.tone = (opts && opts.tone) || 'warn';
  }
  $('hint').textContent = msg || '';
  syncHintOverlay();
  const ms = opts && opts.autoHideMs;
  if (msg && ms > 0) {
    hintHideTimer = setTimeout(() => { hintHideTimer = null; hideHint(); }, ms);
  }
}
/** 纯成功确认提示：5s 后自动收起（可传 ms 覆盖）；错误 / 警告 / 进度仍用 setHint 常驻。 */
function setHintOk(msg, ms = 5000) { setHint(msg, { autoHideMs: ms, tone: 'ok' }); }
$('hint-close').addEventListener('click', hideHint);

// ---------- 状态与界面 ----------
// v1.0.0：配置快照整盘丢弃——旧响应不得回滚用户刚改的列宽/音量/开关/阈值。
let statusReq = 0;
async function refreshStatus(prefetchedTracks) {
  const seq = ++statusReq;
  const { data } = await api('/api/status');
  if (seq !== statusReq) return;
  if (bootPerf && !bootPerf.statusMs) bootPerf.statusMs = performance.now() - bootT0;
  if (data) {
    state.library_configured = !!data.library_configured;
    state.library_dir = data.library_dir || '';
    state.library_name = data.library_name || '';
    state.recent_libraries = Array.isArray(data.recent_libraries) ? data.recent_libraries : [];
    state.netease_library_dir = data.netease_library_dir || '';
    state.file_scheme = data.file_scheme || 'artist_album';
    state.converter_ready = !!(data.converter_ready ?? data.ncm_ready);
    state.converter_enabled = data.converter_enabled !== false && data.ncm_enabled !== false;
    state.converter_tool = data.converter_tool || data.ncm_tool || '';
    state.pendingDuplicates = Number(data.pending_duplicates) || 0;
    state.unavailableCount = Number(data.unavailable_count) || 0;
    syncUnavailableFilterVisibility();
    state.duplicatesDir = data.pending_duplicates_dir || '';
    dupBadgeReq += 1; // v1.0.0：让在途的轻量角标刷新作废，避免旧值回写
    updateDupBadge(state.pendingDuplicates);
    // 配置文件版本状态（生成版本 / 最低兼容版本 / 兼容判定 / 冲突原因）。
    state.config_version = data.config_version || '';
    state.config_min_version = data.config_min_compatible_version || '';
    state.config_compat = data.config_compat || '';
    state.config_conflict = data.config_conflict_reason || '';
    state.library_config_version = data.library_config_version || '';
    state.library_config_compat = data.library_config_compat || '';
    state.library_config_conflict = data.library_config_conflict_reason || '';
    state.app_version = data.app_version || '';
    // v0.14.13：窗口最大化态由 GUI 壳写入权威值，首屏 / 设置重读时校准图标。
    if (typeof data.maximized === 'boolean') applyWindowMaximizeState(data.maximized);
    // #34：左侧品牌区第二行显示编译期版本号，与窗口标题 / 设置·关于同源，升级版本自动跟随。
    const brandVer = $('brand-version');
    if (brandVer) brandVer.textContent = state.app_version ? 'v' + state.app_version : '';
    // v0.21.30：总闸 UI 已移除，network_enabled 仅作旧配置兼容：
    // 旧配置「总闸关 + 子项开」不再隐式联网，改为落盘关闭自动检查。
    state.networkEnabled = data.network_enabled === true;
    state.updateCheckEnabled = data.update_check_enabled === true;
    if (!state.networkEnabled && state.updateCheckEnabled) {
      state.updateCheckEnabled = false;
      saveUpdatePrefs({ update_check_enabled: false });
    }
    // 当前仅登记 GitHub 一个更新源；未登记值一律回落 github。
    state.updateSource = data.update_source === 'github' ? 'github' : 'github';
    state.updateInterval = ['daily', 'weekly', 'monthly'].includes(data.update_check_interval)
      ? data.update_check_interval : 'daily';
    // v1.7.0：界面语言档位（权威源 [ui].language，默认 system）。
    state.uiLanguage = ['zh-CN', 'system', 'en'].includes(data.language) ? data.language : 'system';
    // v1.7.9：搜索历史 / 最近导出目录权威源 [ui]（随机端口使 localStorage 按 origin 隔离，重启必丢）。
    if (Array.isArray(data.search_history)) {
      searchHistory = data.search_history.filter((x) => typeof x === 'string' && x.trim()).slice(0, SEARCH_HISTORY_MAX);
    }
    if (typeof data.last_export_dir === 'string') lastExportDir = data.last_export_dir.trim();
    // 外观 / 主题方案：以配置文件为准（或把旧版 localStorage 偏好一次性迁移进配置）。
    syncAppearanceFromStatus(data.appearance);
    // 自动播放列表上限 n（app 级设置，换曲库不变）。
    if (data.auto_playlist_count !== undefined) {
      state.autoPlaylistCount = clampAutoCount(data.auto_playlist_count);
    }
    // v0.18.10：启动自动播放开关（默认关）。
    if (data.auto_play_on_start !== undefined) {
      state.autoPlayOnStart = !!data.auto_play_on_start;
    }
    // v1.2.12：播放模式 [playback].play_mode（队列尚未恢复时先作为初值，restorePlaystate 再按单库状态覆盖）。
    if (data.play_mode !== undefined && PLAY_MODES.includes(data.play_mode)) {
      state.playMode = data.play_mode;
      if (!state.playback.queue.length) state.playback.mode = data.play_mode;  // 只作队列恢复前的初值
    }
    // 歌曲筛选阈值（app 级 [import]，坏值由后端 sanitize；这里再兜一层）。
    if (data.min_size_kb !== undefined) {
      const n = Number(data.min_size_kb);
      state.importPrefs.minSizeKb = Number.isFinite(n) && n >= 0 && n <= 102400 ? Math.round(n) : 500;
    }
    if (data.min_duration_sec !== undefined) {
      const n = Number(data.min_duration_sec);
      state.importPrefs.minDurationSec = Number.isFinite(n) && n >= 0 && n <= 3600 ? Math.round(n) : 30;
    }
    if (data.auto_update_sources_on_start !== undefined) {
      state.importPrefs.autoUpdateSourcesOnStart = !!data.auto_update_sources_on_start;
    }
    renderImportPrefs();
    // 解析歌曲列表显示列配置（持久化的是可见列有序列表；补齐缺失列并保留顺序）。
    // 后端 UiConfig::sanitize() 已做过旧配置迁移，这里再兜一层：
    // v0.21.6 起未显式保存过的旧配置剔除三个默认隐藏列（文件大小 / 导入时间 / 创建时间），
    // 且不补任何默认隐藏列；显式保存过则原样尊重。
    if (Array.isArray(data.track_columns) && data.track_columns.length) {
      let saved = data.track_columns.filter((k) => ALL_COLUMN_KEYS.includes(k));
      if (!data.track_columns_saved) {
        saved = saved.filter((k) => k !== 'created_at' && k !== 'imported_at' && k !== 'file_size');
      }
      if (!saved.length) saved = DEFAULT_VISIBLE_COLUMN_KEYS.slice();
      const savedSet = new Set(saved);
      state.columns = saved.concat(ALL_COLUMN_KEYS.filter((k) => !savedSet.has(k)));
      state.visible = savedSet;
    } else {
      state.columns = ALL_COLUMN_KEYS.slice();
      state.visible = new Set(DEFAULT_VISIBLE_COLUMN_KEYS);
    }
    // 解析列宽比例（%）：非法值忽略，保留默认值。
    if (data.column_widths && typeof data.column_widths === 'object') {
      ALL_COLUMN_KEYS.forEach((k) => {
        const w = Number(data.column_widths[k]);
        if (isFinite(w) && w > 0) state.columnWidths[k] = w;
      });
    }
    if (data.trash_column_widths && typeof data.trash_column_widths === 'object') {
      Object.keys(state.trashColumnWidths).forEach((k) => {
        const w = Number(data.trash_column_widths[k]);
        if (isFinite(w) && w >= 4 && w <= 40) state.trashColumnWidths[k] = w;
      });
      normalizeTrashColWidths();
    }
    // FR-24：读回侧栏宽度 / 收缩态 / 音量（app 级 [ui]，坏值由后端 sanitize 挡掉，这里再兜一层）。
    if (data.sidebar_width !== undefined) state.sidebarWidth = clampPaneWidth(Number(data.sidebar_width), 'sidebar');
    if (data.group_width !== undefined) state.groupWidth = clampPaneWidth(Number(data.group_width), 'group');
    if (typeof data.sidebar_collapsed === 'boolean') state.sidebarCollapsed = data.sidebar_collapsed;
    if (typeof data.group_collapsed === 'boolean') state.groupCollapsed = data.group_collapsed;
    // v1.1.2：分类浏览分组展开态回显（默认 true = 展开），回显后立即应用子项显隐。
    if (typeof data.browse_group_expanded === 'boolean') state.browseGroupExpanded = data.browse_group_expanded;
    if (data.volume !== undefined) state.volume = Math.min(100, Math.max(0, Number(data.volume) || 0));
    if (typeof data.muted === 'boolean') state.muted = data.muted;
    // v0.18.0：均衡器偏好回显（老配置 / mock 无 eq 时保持出厂平坦，不影响既有断言）。
    if (data.eq && typeof data.eq === 'object') {
      const e = data.eq;
      state.eq = {
        auto_by_genre: !!e.auto_by_genre,
        auto_analyze_features: e.auto_analyze_features !== false,
        feature_active: false,
        preset: EQ_PRESETS[e.preset] ? e.preset : 'flat',
        preamp: quantizePreamp(e.preamp),
        gains: Array.isArray(e.gains) && e.gains.length === EQ_BANDS.length
          ? e.gains.map((g) => Number(g) || 0) : EQ_PRESETS.flat.slice(),
      };
      renderEqUI();
      applyEqGains();
    }
    // 交互增强 b 级：托盘最小化 / 关闭行为开关（app 级 [ui]）。
    state.closeToTray = typeof data.close_to_tray === 'boolean' ? data.close_to_tray : false;
    state.minimizeToTray = typeof data.minimize_to_tray === 'boolean' ? data.minimize_to_tray : false;
    // v0.25.0：回收站自动清理开关回显（默认开）+ 刷新角标。
    state.trashAutoClean = typeof data.trash_auto_clean === 'boolean' ? data.trash_auto_clean : true;
    syncTrashAuto(state.trashAutoClean);
    refreshTrashBadge();
    applyPaneLayout();
    // v1.1.2：应用分组展开态与搜索 tab 初始显隐（首帧无查询词 → 搜索 tab 保持隐藏）。
    applyBrowseGroup();
    syncSearchTab();
    applyVolume();
    // 启动自动扫描 / 上次扫描发现的散落加密文件：提示处理（用户已明确忽略的不重复弹）。
    maybeShowEncryptedOrganize(data.loose_encrypted || data.loose_ncm || [], false);
    // v0.18.11：启动自动更新若在跑，只显示胶囊；手动任务在跑时自动跳过。
    maybeAttachAutoUpdatePill();
  }
  updateChrome();
  updateLibraryName();
  // 未配置曲库 → 进入初始化向导；已配置 → 显示主界面并载入库。
  if (!state.library_configured) {
    showInitWizard();
  } else {
    $('init-wizard').hidden = true;
    // v0.20.3 B：传首屏预取的 tracks promise（仅 boot 路径携带；其它刷新路径为 undefined）。
    // v1.0.2：仅 boot 预取路径等曲目表渲染完成，让随后 restorePlaystate 的启动定位有目标行。
    if (prefetchedTracks) await loadTracks($('search').value, prefetchedTracks);
    else reloadCurrentTracks();
  }
}

function updateChrome() {
  const box = $('status');
  const st = $('status-text');
  if (!st || !box) return;
  // v0.25.5：状态文字统一出口，优先级 加载中 > 加载失败 > 待处理重复 > 曲库就绪。
  // loading/error 走这里（左下角固定一行，不占布局高度），不再用表格上方的状态条顶动表格。
  const lst = state.trackListState;
  const dup = Number(state.pendingDuplicates) || 0;
  let text, action;
  if (lst === 'loading') {
    text = '正在加载曲库…'; action = null;
  } else if (lst === 'error') {
    text = state.trackListError || '曲库加载失败'; action = 'retry';
  } else if (dup > 0) {
    text = state.library_configured ? dup + ' 组待处理重复' : '未指定曲库 · ' + dup + ' 组待处理重复';
    action = 'dups';
  } else {
    text = state.library_configured ? '曲库就绪' : '未指定曲库'; action = null;
  }
  st.textContent = text;
  state.statusAction = action;
  const clickable = !!action;
  // has-dups 保留重复态语义；is-action 作为「可点击」通用样式（错误态重试也用）。
  st.classList.toggle('has-dups', action === 'dups');
  st.classList.toggle('is-action', clickable);
  if (clickable) {
    st.setAttribute('role', 'button');
    st.setAttribute('tabindex', '0');
    st.setAttribute('aria-label', text + (action === 'retry' ? '，点击重试' : '，点击打开对比窗口'));
  } else {
    st.removeAttribute('role'); st.removeAttribute('tabindex'); st.removeAttribute('aria-label');
  }
}

// ---------- 分组列表字段格式化 ----------
// v0.21.0：右侧详情区 / 内联详情条 / 布局风格已下线；本函数仍供分组列表与
// 二级卡片渲染复用，空字段一律返回 null（不渲染「—」「暂无」占位）。
// 字段值 → 展示文本。空值（null/undefined/空串）返回 null 表示「该字段不渲染」。
function detailValue(v) {
  if (v === null || v === undefined) return null;
  const s = String(v).trim();
  return s === '' ? null : s;
}

// 同步表格高亮：清除所有表格的选中态，再把当前页的选中项标回去。
function syncSelectionHighlight(view) {
  document.querySelectorAll('.track-table tbody tr.selected')
    .forEach((r) => r.classList.remove('selected'));
  // v1.1.0：搜索页复用曲库表格，选中态与 library 同源（tracksView() 也归 library）。
  const v = view === 'search' ? 'library' : view;
  const sel = state.viewSelection[v];
  if (!sel || !sel.track) return;
  const box = $(VIEW_BOX[v]);
  if (!box) return;
  const tr = box.querySelector('tr[data-id="' + sel.track.local_id + '"]');
  if (tr) tr.classList.add('selected');
}

// v1.2.16：曲库名称唯一回退口径——自定义名为空时用当前库目录末段兜底。
// 顶栏 / 设置输入框 / 清空恢复 / 初始化向导共用，避免旧库缺 [library].name 时口径打架。
function displayLibraryName() {
  if (state.library_name) return state.library_name;
  const parts = (state.library_dir || '').split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || '';
}

// 顶栏曲库名称：优先显示用户自定义名称；已配置但未命名时回退为「未命名曲库」。
function updateLibraryName() {
  const el = $('library-name');
  if (!el) return;
  // v0.23.2：无自定义名时用库目录末段兜底，不再动不动就写「未命名曲库」。
  const name = displayLibraryName();
  if (name) {
    el.textContent = name;
    el.dataset.tip = (state.library_name ? '曲库名称：' : '曲库目录：') + name + '（点击 ✎ 切换曲库）';
  } else if (state.library_configured) {
    el.textContent = '未命名曲库';
    el.dataset.tip = '未命名曲库（点击 ✎ 切换曲库）';
  } else {
    el.textContent = '';
    el.dataset.tip = '';
  }
}

// ---------- 关于（应用元信息） ----------
// 数据源：后端 /api/about（编译期常量 mt_core::app），与原生窗口标题「空谷 · Kmusic vX.Y.Z」同源。
async function loadAbout() {
  const { data } = await api('/api/about');
  if (data) state.about = data;
  renderAbout();
}

// 渲染版本号（文档标题）与「关于」面板内容。
function renderAbout() {
  const a = state.about;
  // 版本号：文档标题（窗口标题栏已显示版本号，顶栏不再重复徽标）。
  const ver = a && a.version ? a.version : '';
  if (ver) {
    document.title = (a.name || '空谷 · Kmusic') + ' v' + ver;
  }
  if (!a) return;
  const set = (id, text) => {
    const el = $(id);
    if (el) el.textContent = text;
  };
  set('about-name', a.name ? (a.name + (a.description ? '（' + a.description + '）' : '')) : '—');
  // v0.21.34：应用描述并入名称行括号，about-desc 独立行删除。
  // commit hash 与 exe 二进制绑定（build.rs 编译期注入 /api/about），便于辨认跑的是哪次构建。
  // unknown（构建环境无 git）时不显示括号；hash 仅展示，不参与版本比较 / 更新检测。
  const commit = a.commit && a.commit !== 'unknown' ? ' (' + a.commit + ')' : '';
  set('about-version', a.version ? 'v' + a.version + commit : '—');
  set('about-author', a.author || '—');
  set('about-license', a.license || '—');
  set('about-tech', a.tech || '—');
  const home = $('about-homepage');
  if (home) {
    if (a.homepage) {
      home.textContent = a.homepage;
      home.href = a.homepage;
    } else {
      home.textContent = '—';
      home.removeAttribute('href');
    }
  }
}

// ---------- 配置文件版本状态 ----------
// 数据源：后端 /api/status 的 config_* 字段（见 core/src/config.rs 的 ConfigStatus）。
const COMPAT_LABELS = {
  compatible: '兼容（已保留既有配置）',
  legacy: '旧格式（内容已保留并补写版本信息）',
  conflict: '冲突（已备份原文件并重建）',
};

// 渲染「配置文件」分区：版本信息 + 兼容判定 + 冲突原因。
function renderConfigStatus() {
  const set = (id, text) => {
    const el = $(id);
    if (el) el.textContent = text;
  };
  const appOk = !state.config_compat || state.config_compat === 'compatible';
  const libOk = !state.library_config_compat || state.library_config_compat === 'compatible';
  const normal = appOk && libOk;
  // v0.21.34：「配置摘要」行删除——状态一句话并入 details 内首段（cfg-summary 元素保留在折叠内）。
  const summary = $('cfg-summary');
  if (summary) {
    summary.textContent = normal
      ? '配置文件状态：正常（app 与曲库配置均兼容）'
      : '配置文件状态：存在兼容性提示，详见下方版本信息';
  }
  const detail = $('cfg-detail');
  // v0.21.31 修复：正常态不再强制 hidden——details 默认收起，用户展开后字段必须有值；
  // 此前 `detail.hidden = normal` 导致「高级：配置文件详情」展开后内容为空。
  if (detail) {
    if (normal) {
      set('cfg-version', state.config_version ? 'v' + state.config_version : '—');
      set('cfg-min-version', state.config_min_version ? 'v' + state.config_min_version : '—');
      set('cfg-app-version', state.app_version ? 'v' + state.app_version : '—');
      const labelN = COMPAT_LABELS[state.config_compat] || '兼容（已保留既有配置）';
      const libLabelN = COMPAT_LABELS[state.library_config_compat] || '兼容（已保留既有配置）';
      set('cfg-compat', labelN + ' / 曲库：' + libLabelN);
      set('cfg-library-version', state.library_config_version ? 'v' + state.library_config_version : '—');
    } else {
      set('cfg-version', state.config_version ? 'v' + state.config_version : '—');
      set('cfg-min-version', state.config_min_version ? 'v' + state.config_min_version : '—');
      set('cfg-app-version', state.app_version ? 'v' + state.app_version : '—');
      set('cfg-library-version', state.library_config_version ? 'v' + state.library_config_version : '—');
      const label = COMPAT_LABELS[state.config_compat] || state.config_compat || '—';
      const libLabel = COMPAT_LABELS[state.library_config_compat];
      set('cfg-compat', libLabel ? label + ' / 曲库：' + libLabel : label);
    }
    detail.hidden = false;
  }
  // 冲突原因：明确展示（app 级与曲库级都列出）。
  const reasons = [];
  if (state.config_conflict) reasons.push('app 配置：' + state.config_conflict);
  if (state.library_config_conflict) reasons.push('曲库配置：' + state.library_config_conflict);
  const box = $('cfg-conflict');
  if (box) {
    if (reasons.length) {
      box.textContent = '⚠ 配置冲突：' + reasons.join('；');
      box.hidden = false;
    } else {
      box.textContent = '';
      box.hidden = true;
    }
  }
}

// ---------- 曲库列表 ----------
// v0.16.2：并发序号守卫（与 plReq / albumReq / artistReq 同构）+ 四态状态条。
// 防抖只挂在搜索框 input 事件上，不进 loadTracks 本体（筛选 / 切 tab / 重组后刷新即时生效）。
let tracksReq = 0;
let dropReq = 0;
let searchDebounce = null;
// v0.20.3 启动埋点：boot() 首帧到列表可选中的耗时（仅 console.debug，不写 DOM / 不改状态）。
let bootT0 = 0;
let bootPerf = null;
function bootPerfMark(label) {
  if (!bootPerf || typeof console === 'undefined' || !console.debug) return;
  console.debug('[boot] ' + label + ': ' + Math.round(performance.now() - bootT0) + 'ms');
}
// v0.20.15：主通知点提前到 boot() 的 applyAppearance() 之后（外观令牌+窗口材质已落定）。
// 先等 setEffects 的 IPC promise，再双 rAF 确认已绘制一帧，避免透明窗口在令牌生效前显示。
// 幂等：boot 主路径与 renderTracks / showInitWizard 冗余路径谁先就绪谁触发；
// 后端 3s 兜底兜住 JS 崩溃 / 无前端的 CLI serve（本函数只在有前端时执行）。
let firstFrameNotified = false;
let windowEffectsReady = Promise.resolve();
function notifyFirstFrameReady() {
  if (firstFrameNotified) return;
  firstFrameNotified = true;
  bootPerfMark('first frame');
  api('/api/window/control', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'show' }),
  }).catch(() => {});
}
// v1.3.11：首屏曲目表（含高亮/当前播放行）渲染完成后通知后端启动全库扫描/回填/EQ 入队。
let bootReadyNotified = false;
function notifyBootReady() {
  if (bootReadyNotified) return;
  bootReadyNotified = true;
  api('/api/window/control', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'boot-ready' }),
  }).catch(() => {});
}
/** 外观令牌与窗口材质就绪、浏览器已绘制首帧后再通知（v0.20.15）。 */
function notifyFirstFramePainted() {
  Promise.resolve(windowEffectsReady).catch(() => {}).then(() => {
    requestAnimationFrame(() => requestAnimationFrame(notifyFirstFrameReady));
  });
}

function setTrackListStatus(st, err) {
  state.trackListState = st;
  state.trackListError = err || '';
  const box = $('track-load-status');
  if (box) {
    // v0.25.5：loading/error 改投左下角 status-text（零位移，根治表格闪）；
    // empty 仍用原位状态条——搜索/筛选本就重渲染列表，状态条显隐被列表刷新淹没，不算额外闪动。
    // 收藏视图复用同一表格，任何状态都不显示状态条。
    if (!(state.activeTab === 'library' || state.activeTab === 'search') || st !== 'empty') {
      box.hidden = true; box.textContent = '';
    } else {
      const filtered = !!(state.tracksQuery || state.trackFilters.quality || state.trackFilters.unavailable);
      // v1.5.x：曲库真空态补「导入文件夹 / 导入歌曲」入口（打开现成 #import-modal）+ 拖拽提示；
      // 筛选无结果仍只显示「没有匹配歌曲」，不把导入入口误当清空筛选的出口。
      box.innerHTML = filtered
        ? '<span>' + t('library.empty_no_match') + '</span>'
        : '<span>' + t('library.empty') + '</span>' +
          '<span>' + t('library.empty_drop_hint') + '</span>' +
          '<button id="empty-import-btn" class="md-btn sm primary" type="button">' +
          t('library.empty_import') + '</button>';
      box.hidden = false;
    }
  }
  // 左下角状态文字随 trackListState 同步（loading/error 时显示，其余恢复常规）。
  updateChrome();
}

// v0.20.3 B：首屏 /api/status 与 /api/tracks 并行。boot() 一进入就发列表请求，
// refreshStatus() 处理完配置后把这份 promise 传给 loadTracks 消费，省一次串行 RTT。
// 仅「空查询 + 默认筛选」时复用，其余调用一律照常发请求。
async function loadTracks(q, prefetched) {
  state.tracksQuery = q || '';
  const seq = ++tracksReq;
  const params = new URLSearchParams();
  if (state.tracksQuery) params.set('q', state.tracksQuery);
  if (state.trackFilters.quality) params.set('quality', state.trackFilters.quality);
  if (state.trackFilters.unavailable) params.set('unavailable', 'true');
  setTrackListStatus('loading');
  const canUsePrefetch = prefetched && !state.tracksQuery
    && !state.trackFilters.quality && !state.trackFilters.unavailable;
  const { ok, data } = canUsePrefetch
    ? await prefetched
    : await api('/api/tracks?' + params.toString());
  if (bootPerf && !bootPerf.listMs) bootPerf.listMs = performance.now() - bootT0;
  if (seq !== tracksReq) return; // 旧响应直接丢弃：不改数据、不渲染
  if (!ok || !data || !Array.isArray(data.tracks)) {
    // 失败保留旧列表，不清空 state.tracks / 不 renderTracks；仅状态条提示错误 + 重试。
    const why = (data && data.error) || '曲库加载失败';
    setTrackListStatus('error', why + '，已保留上次结果');
    notifyFirstFrameReady();  // v0.20.15：失败路径也不能把窗口拖到 3s 兜底才显示
    notifyBootReady();        // v1.3.11：列表失败也不能让启动扫描/回填/EQ 入队永不触发
    return;
  }
  setTracksForView('library', data.tracks);
  setTrackListStatus(data.tracks.length ? 'ready' : 'empty');
  renderTracks();
  bootPerfMark('list rendered');
}

// v1.1.0：统一「刷新当前曲目表」入口——搜索页带搜索词、其余视图一律空串。
// 历史 16 处 reloadCurrentTracks() 收敛到此处，避免搜索词污染「全部」tab。
function reloadCurrentTracks() {
  return loadTracks(state.activeTab === 'search' ? (state.searchQuery || '') : '');
}

// v1.1.2：搜索结果 Tab 显隐——仅当有查询词时显示，固定末尾。
// 显示/隐藏前后重算主导航指示条：隐藏的 active 会读到 offsetTop=0 导致竖条跳顶，
// 故调用方必须先解除 hidden 再 switchTab('search')；退出时先 switchTab(back) 再隐藏。
function syncSearchTab() {
  const t = $('tab-search');
  if (t) t.hidden = !state.searchQuery;
}

// v1.1.2：「分类浏览」分组应用——切三个子 Tab 的 hidden + 分组头 aria/caret。
// 用 hidden 而非 display:none，保留 .sidebar > .tab-btn 的 DOM 顺序（A3 断言只读 id）。
function applyBrowseGroup() {
  const head = $('nav-browse-head');
  ['tab-albums', 'tab-artists', 'tab-sources'].forEach((id) => {
    const el = $(id);
    if (el) el.hidden = !state.browseGroupExpanded;
  });
  if (head) head.setAttribute('aria-expanded', state.browseGroupExpanded ? 'true' : 'false');
}

// v1.1.2：折叠/展开分组——纯布局操作，不切页、不改右侧界面；active 在组内也保留当前视图。
// 点分组头即把竖条目标设为它（点谁竖条去谁），改状态、应用显隐、重算竖条，最后持久化。
function toggleBrowseGroup() {
  state.navIndicatorTarget = 'browse-head';
  state.browseGroupExpanded = !state.browseGroupExpanded;
  applyBrowseGroup();
  syncMainNavIndicator();
  void postPrefs('/api/ui-prefs', { browse_group_expanded: state.browseGroupExpanded });
}

// v1.1.0：进入搜索结果页——记录来源 tab，切页后由 switchTab 加载搜索结果。
// v1.1.1：提交导航落点——顶栏输入是主入口，必须入历史（此前只有手点 tab 才入栈）。
// v1.1.2：进入前先解除搜索 Tab 的 hidden，保证 switchTab 读 offsetTop 时它是可见的。
function enterSearch(q) {
  // v1.7.10：本函数由 180ms 输入防抖驱动，只负责呈现结果、不写历史；
  // 历史仅在用户产生有效动作（点联想项 / 点结果曲目行 / 搜索框 Enter）时记录。
  state.searchQuery = q || '';
  syncSearchTab();
  if (state.activeTab !== 'search') {
    state.searchTabReturnTab = state.activeTab;
    switchTab('search');
  } else {
    loadTracks(state.searchQuery);
  }
  commitNav();
}

// v1.5.14：搜索框「清除 ×」显隐——有输入才显示，与搜索词/防抖状态无关。
function syncSearchClear() {
  const input = $('search');
  const btn = $('search-clear');
  if (input && btn) btn.hidden = !input.value;
}

// ============ v1.7.4 / v1.7.9：搜索历史 / 联想下拉（两套皮肤共用同一 DOM 与交互逻辑） ============
// 空输入：最近搜索（[ui].search_history，最多 5 条 + 清空）；有输入：歌曲 / 歌手 / 专辑三类联想（各最多 2 条）。
// 关闭 Chromium 原生 type=search 自动补全弹窗，避免双弹窗叠加及宽度 / 条数不受控。
const SEARCH_HISTORY_MAX = 5;
let searchHistory = [];
let searchSuggestSeq = 0;
let searchDropdownItems = [];
let searchDropdownActive = -1;

// v1.7.9：历史落 [ui].search_history（app 级 kqk-app.toml），启动由 /api/status 读回。
function saveSearchHistory() {
  void postPrefs('/api/ui-prefs', { search_history: searchHistory });
}
function pushSearchHistory(q) {
  const s = String(q || '').trim();
  if (!s || searchHistory[0] === s) return;
  searchHistory = [s, ...searchHistory.filter((x) => x !== s)].slice(0, SEARCH_HISTORY_MAX);
  saveSearchHistory();
}
function closeSearchDropdown() {
  const dd = $('search-dropdown');
  const input = $('search');
  searchSuggestSeq += 1;
  searchDropdownItems = [];
  searchDropdownActive = -1;
  if (dd) { dd.hidden = true; dd.innerHTML = ''; }
  if (input) input.setAttribute('aria-expanded', 'false');
}
// v1.7.5：下拉高度上限锚定侧栏「曲源」项下沿（紧凑窗口下侧栏 Tab 会变矮，不能写死像素）。
function syncSearchDropdownMaxHeight() {
  const dd = $('search-dropdown');
  const src = $('tab-sources');
  if (!dd || !src || dd.hidden) return;
  const ddTop = dd.getBoundingClientRect().top;
  const srcBottom = src.getBoundingClientRect().bottom;
  dd.style.maxHeight = Math.max(96, Math.floor(srcBottom - ddTop)) + 'px';
}
function syncSearchDropdownActive() {
  const dd = $('search-dropdown');
  if (!dd) return;
  dd.querySelectorAll('[data-sd-idx]').forEach((el) => {
    const on = Number(el.dataset.sdIdx) === searchDropdownActive;
    el.classList.toggle('active', on);
    el.setAttribute('aria-selected', on ? 'true' : 'false');
  });
  const active = dd.querySelector('.search-dd-item.active');
  if (active && active.scrollIntoView) active.scrollIntoView({ block: 'nearest' });
}
function renderSearchHistoryDropdown() {
  searchSuggestSeq += 1;
  if (!searchHistory.length) { closeSearchDropdown(); return; }
  const dd = $('search-dropdown');
  if (!dd) return;
  const head = '<div class="search-dd-head"><span class="search-dd-label">' + esc(t('ui.search.history')) +
    '</span><button type="button" class="search-dd-clear" data-sd-act="clear-history">' +
    esc(t('ui.search.clear_history')) + '</button></div>';
  const items = searchHistory.map((q) => ({ kind: 'history', value: q, title: q, count: '' }));
  dd.innerHTML = head + items.map((it, i) =>
    '<button type="button" class="search-dd-item" role="option" aria-selected="false" data-sd-idx="' + i +
    '" data-tip="' + esc(it.title) + '"><span class="search-dd-name">' + esc(it.value) + '</span></button>'
  ).join('');
  searchDropdownItems = items;
  searchDropdownActive = -1;
  dd.hidden = false;
  syncSearchDropdownMaxHeight();
  const input = $('search');
  if (input) input.setAttribute('aria-expanded', 'true');
}
function searchSuggestHead(field, q) {
  if (field === 'songs') return t('ui.search.songs', { q: q });
  if (field === 'artists') return t('ui.search.artists', { q: q });
  return t('ui.search.albums', { q: q });
}
// v1.7.5：在组标题 / 联想项名称中弱高亮输入框内容（先按原文切片再逐片 esc，不破坏 HTML 实体）。
function highlightKw(text, q) {
  const s = String(text == null ? '' : text);
  const kw = String(q || '').trim();
  if (!kw) return esc(s);
  const lower = s.toLowerCase(), k = kw.toLowerCase();
  let out = '', at = 0, i;
  while ((i = lower.indexOf(k, at)) >= 0) {
    out += esc(s.slice(at, i)) +
      '<mark class="search-dd-kw">' + esc(s.slice(i, i + kw.length)) + '</mark>';
    at = i + kw.length;
  }
  return out + esc(s.slice(at));
}
function renderSearchSuggestDropdown(q, data) {
  const dd = $('search-dropdown');
  if (!dd) return;
  const groups = [
    ['songs', 'song'], ['artists', 'artist'], ['albums', 'album'],
  ];
  const items = [];
  const parts = [];
  let shownGroups = 0;
  for (const [field, kind] of groups) {
    const list = Array.isArray(data && data[field]) ? data[field] : [];
    if (!list.length) continue;
    // v1.7.5：非首组加细线分隔，风格与全站分区一致；历史态单组不出现细线。
    const sep = shownGroups > 0 ? ' sep' : '';
    parts.push('<div class="search-dd-head' + sep + '"><span class="search-dd-label">' +
      highlightKw(searchSuggestHead(field, q), q) + '</span></div>');
    shownGroups += 1;
    for (const it of list) {
      const idx = items.length;
      const title = it.sub ? (it.name + ' — ' + it.sub) : it.name;
      const count = Number(it.count) > 0 ? esc(t('ui.search.track_count', { count: it.count })) : '';
      items.push({ kind: kind, value: it.name, title: title, count: count });
      parts.push('<button type="button" class="search-dd-item" role="option" aria-selected="false" data-sd-idx="' +
        idx + '" data-tip="' + esc(title) + '"><span class="search-dd-name">' + highlightKw(it.name, q) +
        '</span>' + (count ? '<span class="search-dd-count">' + count + '</span>' : '') + '</button>');
    }
  }
  if (!items.length) { closeSearchDropdown(); return; }
  dd.innerHTML = parts.join('');
  searchDropdownItems = items;
  searchDropdownActive = -1;
  dd.hidden = false;
  syncSearchDropdownMaxHeight();
  const input = $('search');
  if (input) input.setAttribute('aria-expanded', 'true');
}
async function refreshSearchSuggest(q) {
  const seq = ++searchSuggestSeq;
  const kw = String(q || '').trim();
  if (!kw) { renderSearchHistoryDropdown(); return; }
  const { ok, data } = await api('/api/search/suggest?q=' + encodeURIComponent(kw));
  if (seq !== searchSuggestSeq) return;
  const input = $('search');
  if (document.activeElement !== input || input.value.trim() !== kw) return;
  if (!ok || !data || !data.has_matches) { closeSearchDropdown(); return; }
  renderSearchSuggestDropdown(kw, data);
}
async function activateSearchDropdownItem(picked) {
  const input = $('search');
  if (!picked || !input) return;
  // v1.7.10：点联想项即有效搜索；歌手 / 专辑记选中的实体名，歌曲 / 历史记该项值。
  pushSearchHistory(picked.value);
  closeSearchDropdown();
  if (picked.kind === 'history' || picked.kind === 'song') {
    input.value = picked.value;
    syncSearchClear();
    enterSearch(picked.value);
    input.focus();
    return;
  }
  // 歌手 / 专辑：直达实体页，清空顶栏搜索词避免与当前视图不一致。
  input.value = '';
  state.searchQuery = '';
  syncSearchClear();
  syncSearchTab();
  const tab = picked.kind === 'artist' ? 'artists' : 'albums';
  if (state.activeTab !== tab) switchTab(tab);
  const pending = state.groupLoads && state.groupLoads[tab];
  if (pending) await pending;
  if (picked.kind === 'artist') await selectArtist(picked.value);
  else await selectAlbum(picked.value);
}

// v1.1.0：退出搜索页——清词、切回来源 tab（由 switchTab 重载无词列表）。
// v1.1.1：退出同样入历史，前进可回搜索结果。
function exitSearch() {
  state.searchQuery = '';
  const searchEl = $('search');
  if (searchEl && searchEl.value) searchEl.value = '';
  syncSearchClear();
  const back = state.searchTabReturnTab || 'library';
  if (state.activeTab === 'search') switchTab(back);
  syncSearchTab();
  commitNav();
}

/** v1.1.3：是否收藏的唯一口径——直接查权威集合 state.favoriteTracks（一次命中）。
 *  该集合由 /api/favorites 一次加载、toggleFavorite 增量维护；播放栏心形与列表心形共用此判定。 */
function isFavorite(id) {
  const fid = Number(id);
  if (!fid) return false;
  return (state.favoriteTracks || []).some((t) => Number(t.local_id) === fid);
}

// 切换某曲目收藏标记（按 local_id）。更新本地数据 + 所有表格里对应的心形按钮。
async function toggleFavorite(id) {
  const VIEWS = ['tracks','playlistTracks','albumTracks','artistTracks','favoriteTracks','sourceTracks'];
  const fid = Number(id);
  const matches = [];
  VIEWS.forEach(k => (state[k] || []).forEach(t => { if (Number(t.local_id) === fid) matches.push(t); }));
  const inFavorites = isFavorite(id);
  const next = !inFavorites;
  try {
    const { data } = await api('/api/tracks/' + id + '/favorite', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ favorite: next }),
    });
    if (!data || !data.ok) {
      setHint((data && data.error) || '收藏失败');
      return;
    }
    matches.forEach(t => { t.favorite = next; });
    // #31：增量维护「喜爱」缓存，不重新请求 /api/favorites；
    // 收藏模式下取消收藏立即从列表移除（实时推导语义）。
    if (next) {
      if (!inFavorites) {
        const stub = { local_id: id, favorite: true };
        state.favoriteTracks.push(stub);
        if (state.sortBase.favorites) state.sortBase.favorites.push(stub);
        applyTracksSort('favorites');
      }
    } else {
      state.favoriteTracks = state.favoriteTracks.filter((t) => Number(t.local_id) !== fid);
      if (state.sortBase.favorites) state.sortBase.favorites = state.sortBase.favorites.filter((t) => Number(t.local_id) !== fid);
    }
    state.favoriteCount = state.favoriteTracks.length;
    syncFavoriteCount();
    if (state.activeTab === 'favorites') renderTracks();
    document.querySelectorAll('.fav-btn[data-id="' + id + '"]').forEach((b) => {
      // v1.1.4：SVG 心形只切 .active（控制 fill），不再写 textContent。
      b.classList.toggle('active', next);
      b.setAttribute('aria-pressed', String(next));
      b.setAttribute('aria-label', next ? '取消收藏' : '收藏');
    });
  } catch (e) {
    setHint('收藏请求失败：' + (e && e.message ? e.message : e));
  }
}

// 收藏心形点击：捕获阶段委托，stopPropagation 避免误触发行选中 / 详情。
document.addEventListener(
  'click',
  (e) => {
    const btn = e.target.closest('.fav-btn');
    if (!btn) return;
    e.stopPropagation();
    e.preventDefault();
    toggleFavorite(Number(btn.dataset.id));
  },
  true
);

// v1.6.4：统一「可展开胶囊组」——多选 / 音质共用同一触发与内联划出模型。
// 常显 .cap-trigger；展开时 .capsule-items 参与 flex 流，后续兄弟项自动右移，
// 筛选条高度不变；同一时刻最多展开一组；组外 pointerdown / Esc 只收起展开项，不改业务态。
const CAPSULE_GROUPS = [];
function setCapsuleGroupOpen(target, open) {
  CAPSULE_GROUPS.forEach((g) => {
    // v1.6.7：多选组恒展开（sticky），多选态下只由 setMultiSelect(false) 收起，
    // 组外点击 / Esc / 音质组展开均不收起它。
    const want = (g === target ? !!open : false) ||
      (!!g.sticky && state.multiSelect && !(g === target && open === false));
    g.items.hidden = !want;
    g.group.classList.toggle('is-expanded', want);
    g.trigger.setAttribute('aria-expanded', String(want));
    const raw = want ? g.expandedLabel : (g.syncLabel ? g.syncLabel() : g.collapsedLabel);
    // v1.7.2：胶囊标签支持函数态（多选中英文案按 locale 取值，中文零变化）。
    const label = typeof raw === 'function' ? raw() : raw;
    if (g.trigger.textContent !== label) g.trigger.textContent = label;
    if (g.syncState) g.syncState(want);
    if (want && g.onOpen) g.onOpen();
  });
}
function closeAllCapsuleGroups() {
  // 只统计非 sticky 组：多选组恒展开，收起动作不针对它，避免 Esc 提前返回而漏掉退出多选。
  const changed = CAPSULE_GROUPS.some((g) => !g.sticky && !g.items.hidden);
  if (changed) setCapsuleGroupOpen(null, false);
  return changed;
}
function registerCapsuleGroup(opts) {
  const group = $(opts.groupId), trigger = $(opts.triggerId), items = $(opts.itemsId);
  if (!group || !trigger || !items) return null;
  const g = {
    group, trigger, items,
    collapsedLabel: opts.collapsedLabel,
    expandedLabel: opts.expandedLabel || opts.collapsedLabel,
    syncLabel: opts.syncLabel || null,
    syncState: opts.syncState || null,
    onOpen: opts.onOpen || null,
    onTrigger: opts.onTrigger || null,
    onItemClick: opts.onItemClick || null,
    sticky: !!opts.sticky,
  };
  CAPSULE_GROUPS.push(g);
  trigger.addEventListener('click', (e) => {
    e.stopPropagation();
    if (g.onTrigger) g.onTrigger(g); else setCapsuleGroupOpen(g, items.hidden);
  });
  items.addEventListener('click', (e) => {
    const b = e.target && e.target.closest ? e.target.closest('[data-cap-value]') : null;
    if (b && items.contains(b) && g.onItemClick) g.onItemClick(b);
  });
  return g;
}

// 音质筛选：4 档互斥、不复位（点已选档不取消）；展开后触发胶囊文案切「返回全部」，点它才复位。
// 仍只影响本视图；收藏集合由第 5 个一级视图 /api/favorites 独立推导。
const QUALITY_LABEL = { '': '全部音质', lossless: '仅无损', hires: '仅高解析', lossless_up: '无损及以上' };
const qualityGroup = registerCapsuleGroup({
  groupId: 'filter-quality', triggerId: 'quality-trigger', itemsId: 'quality-items',
  collapsedLabel: '全部音质', expandedLabel: '返回全部',
  syncLabel: () => QUALITY_LABEL[state.trackFilters.quality] || '全部音质',
  syncState: (expanded) => {
    const trig = $('quality-trigger');
    if (trig) {
      // v1.6.5：展开态触发胶囊切「返回全部」并降亮，视觉中心让给弹出的 3 档。
      trig.classList.toggle('is-return', expanded);
      trig.classList.toggle('is-on', !expanded && !!state.trackFilters.quality);
    }
  },
  onTrigger: (g) => {
    if (g.items.hidden) setCapsuleGroupOpen(g, true);
    else { setQualityFilter(''); setCapsuleGroupOpen(g, false); } // 「返回全部」：复位并收起
  },
  onItemClick: (b) => setQualityFilter(b.dataset.capValue),
});
function setQualityFilter(value) {
  state.trackFilters.quality = String(value || '');
  const trig = $('quality-trigger'), items = $('quality-items');
  if (trig) {
    trig.classList.toggle('is-on', !!state.trackFilters.quality);
    trig.dataset.quality = state.trackFilters.quality;
    trig.setAttribute('aria-pressed', String(!!state.trackFilters.quality));
  }
  if (items) {
    items.querySelectorAll('[data-cap-value]').forEach((b) => {
      const active = (b.dataset.capValue || '') === state.trackFilters.quality;
      b.classList.toggle('active', active);
      b.setAttribute('aria-checked', String(active));
    });
  }
  // v1.6.5：点 3 档只切筛选与高亮，不折叠；「返回全部」才复位并收起。
  if (qualityGroup && items && !items.hidden) qualityGroup.syncState(true);
  loadTracks(state.tracksQuery);
}
// v1.6.5：仅曲库全量不可访问数 > 0 时显示入口；归零时隐藏并强制复位筛选，避免隐形筛选。
function syncUnavailableFilterVisibility() {
  const seg = $('filter-unavailable');
  const has = state.unavailableCount > 0;
  if (seg) seg.hidden = !has;
  if (!has && state.trackFilters.unavailable) setUnavailableFilter(false, true);
  else if (seg) {
    seg.querySelectorAll('.filter-chip').forEach((b) => {
      const active = state.trackFilters.unavailable;
      b.classList.toggle('active', active);
      b.setAttribute('aria-pressed', String(active));
    });
  }
}
// v0.17.7：仅看不可访问（正向筛选，仅全部曲库视图生效）。
function setUnavailableFilter(on, skipReload) {
  state.trackFilters.unavailable = !!on;
  const seg = $('filter-unavailable');
  if (seg) {
    seg.querySelectorAll('.filter-chip').forEach((b) => {
      const active = state.trackFilters.unavailable;
      b.classList.toggle('active', active);
      b.setAttribute('aria-pressed', String(active));
    });
  }
  if (!skipReload) loadTracks(state.tracksQuery);
}
(function initTrackFilters() {
  const ua = $('filter-unavailable');
  if (ua) {
    ua.addEventListener('click', (e) => {
      const b = e.target.closest('.filter-chip');
      if (b && ua.contains(b)) setUnavailableFilter(b.dataset.unavailable === 'true' && !state.trackFilters.unavailable);
    });
  }
})();

// ---------- #31/#32：「喜爱」独立智能列表（第 5 个一级视图）----------
// 实时从 /api/favorites 推导收藏集合（绝不写 playlists 表）。boot / 切到本视图时取权威值，
// 之后由 toggleFavorite() 增量维护；播放队列是 local_id[] 快照、生成后不读 DOM。
// v1.0.0：收藏权威集合守卫——失败分支同样产副作用，故守卫紧贴 await 一并覆盖。
let favoritesReq = 0;
async function loadFavorites(render) {
  const seq = ++favoritesReq;
  const { ok, data } = await api('/api/favorites');
  if (seq !== favoritesReq) return false;
  // 后端暂不可用时保留上一次缓存，避免侧栏计数 / 整组播放被误清零；
  // 但仍按当前缓存重绘，绝不把「全部曲库」的行残留在收藏视图里。
  if (!ok || !data || !Array.isArray(data.tracks)) {
    syncFavoriteCount();
    if (render) renderTracks();
    return;
  }
  setTracksForView('favorites', data.tracks);
  state.favoriteCount = state.favoriteTracks.length;
  syncFavoriteCount();
  if (render) renderTracks();
  return true;
}

function syncFavoriteCount() {
  const c = $('fav-count');
  if (c) c.textContent = String(state.favoriteCount);
  const c2 = $('favorites-count');
  if (c2) c2.textContent = `共 ${state.favoriteCount} 首`;
}

// 整组播放：双击侧栏入口或点「播放全部」；走既有 startPlayback(fullGroup)，
// 队列来源 = sourceTracks('favorites')，buildQueue() 算法一行不改。
// v0.25.6：整组播放入口的请求序号守卫——快速混合点击（含随机模式）会让多个 async
// 播放入口并发 await，旧请求恢复后若仍 startPlayback 就造成多次重叠 audio.play()（后一次
// 打断前一次抛 AbortError、被静默吞掉→UI 显示播放但无声）。取最新序号、过期请求直接作废，
// 保证只有最后一次请求真正播放（不延迟、不丢最后一次）。
let playReqSeq = 0;
async function playAllFavorites() {
  const seq = ++playReqSeq;
  // v1.0.11：整组播放先停旧曲再等权威列表——六 Tab 统一「停→等→播」，
  // 避免 await 期间旧曲继续播（双击切 Tab 时上一列表的歌还响几秒）。
  cancelPendingPlay();
  locateScrollHoldSrc = audio.src; // v1.0.12：等待期禁止定位滚动，见 locateCurrentTrack
  if (state.activeTab !== 'favorites') switchTab('favorites');
  // 先取权威集合：boot 缓存可能尚未回来或已过期，直接用它生成 fullGroup 会漏播。
  await loadFavorites(false);
  if (seq !== playReqSeq) return; // 过期请求作废（更新请求会重置 token，此处不清）
  if (!state.favoriteTracks.length) { locateScrollHoldSrc = null; setHint('还没有收藏的歌曲'); return; }
  startPlayback(state.favoriteTracks[0], 'favorites', { fullGroup: true });
}

// v0.23.18：双击「全部」Tab = 当前筛选列表整组全量播放。
// v0.25.7：已在 library 且查询与列表状态一致时复用现有 state.tracks，不再 loadTracks + renderTracks；
// 跨 Tab / 查询变化 / 仍在加载或失败仍取权威集合，避免用过期或半写入列表起播。
// v1.5.13：查询词只属于搜索页，「全部」恒用空词，避免从搜索页双击「全部」把顶栏
// 残留搜索词带进曲库表并污染 state.tracksQuery。
async function playAllLibrary() {
  const seq = ++playReqSeq;
  // v1.0.11：与 playAllFavorites 同口径，await 前先停旧曲。
  cancelPendingPlay();
  locateScrollHoldSrc = audio.src; // v1.0.12：等待期禁止定位滚动，见 locateCurrentTrack
  const q = '';
  const canReuse = state.activeTab === 'library'
    && state.tracksQuery === q
    && (state.trackListState === 'ready' || state.trackListState === 'empty');
  if (!canReuse) {
    if (state.activeTab !== 'library') switchTab('library');
    await loadTracks(q);
  } else {
    // 复用路径没有网络 await：同 tick 连击会全部同步走到这里，必须在微任务让出一次，
    // 让后续双击先 ++seq，再由序号守卫只留最后一次真正播放（无定时器、不引入可感延迟）。
    await Promise.resolve();
  }
  if (seq !== playReqSeq) return; // v0.25.6：过期请求作废（更新请求会重置 token，此处不清）
  if (!state.tracks.length) { locateScrollHoldSrc = null; setHint('当前列表没有可播放的歌曲'); return; }
  startPlayback(state.tracks[0], 'library', { fullGroup: true });
}

// v1.1.0：搜索结果页双击整组播放——复用 library 整表播放口径，查询词取搜索页权威状态。
async function playAllSearch() {
  const seq = ++playReqSeq;
  cancelPendingPlay();
  locateScrollHoldSrc = audio.src; // v1.0.12：等待期禁止定位滚动
  if (state.activeTab !== 'search') { syncSearchTab(); switchTab('search'); }
  const q = state.searchQuery || '';
  const canReuse = state.activeTab === 'search'
    && state.tracksQuery === q
    && (state.trackListState === 'ready' || state.trackListState === 'empty');
  if (!canReuse) await loadTracks(q);
  else await Promise.resolve();
  if (seq !== playReqSeq) return;
  if (!state.tracks.length) { locateScrollHoldSrc = null; setHint('当前搜索结果没有可播放的歌曲'); return; }
  startPlayback(state.tracks[0], 'search', { fullGroup: true });
}

(function initFavoritesEntry() {
  const play = $('favorites-play');
  if (play) play.addEventListener('click', playAllFavorites);
  // #35：无「返回曲库」按钮；喜爱与专辑/歌手同级，返回走侧栏「全部曲库」Tab。
  // boot 缓存一次集合供侧栏计数与双击整组播放；不渲染，首屏曲库表格零行为变化。
  loadFavorites(false);
})();

// ---------- #32：无边框窗口自绘控制条 ----------
// 隐藏系统标题栏后，拖动与三个按钮都走本机 REST，由 GUI 壳调用 Tauri 窗口 API。
// 不依赖 WebView IPC 权限；keepalive 保证拖拽请求在快速交互中不被丢弃。
function windowControl(action) {
  fetch('/api/window/control', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action }),
    keepalive: true,
  }).catch(() => {});
}

// v1.2.2：最大化按钮的 SVG 图标必须跟随窗口真实状态（.is-maximized 切双 SVG）。
// 后端在 toggle / 启动恢复 / 外部 Resized 后写入权威值，前端首屏与 resize 时
// 从 /api/status 回读；点击时即时翻转以保证零延迟（后端动作是确定性 toggle），
// 避免 Tauri maximize() 异步状态导致读回滞后一帧。
let windowMaximized = false;
function applyWindowMaximizeState(on) {
  const btn = $('win-maximize');
  if (!btn) return;
  windowMaximized = !!on;
  const label = windowMaximized ? '还原' : '最大化';
  btn.classList.toggle('is-maximized', windowMaximized);
  if (btn.dataset.tip !== label) btn.dataset.tip = label;
  if (btn.getAttribute('aria-label') !== label) btn.setAttribute('aria-label', label);
}

// 外部方式（双击标题栏 / Win+↑ / 贴靠 / 任务栏）最大化不走本按钮点击，
// 靠 resize 事件回读权威态；150ms 防抖 + 在途去重，避免拖动窗口时刷请求。
let maxResizeTimer = null;
let maxSyncInFlight = false;
async function syncWindowMaximizeFromStatus() {
  if (maxSyncInFlight) return;
  maxSyncInFlight = true;
  try {
    const { data } = await api('/api/status');
    if (data && typeof data.maximized === 'boolean') applyWindowMaximizeState(data.maximized);
  } catch (_) {
    // 后端尚未就绪 / CLI serve 模式无窗口：保留当前图标，不打扰用户。
  } finally {
    maxSyncInFlight = false;
  }
}
window.addEventListener('resize', () => {
  clearTimeout(maxResizeTimer);
  maxResizeTimer = setTimeout(syncWindowMaximizeFromStatus, 150);
});

// v1.2.0：精简界面（迷你播放器）——同一窗口两种形态，原按钮原地切换 SVG 图标。
// 窗口几何由 Rust 侧记 detailed 尺寸并返回，前端只切 class，不自己算尺寸。
let miniMode = false;
function applyMiniMode(on) {
  miniMode = !!on;
  document.documentElement.classList.toggle('mini-player', miniMode);
  const btn = $('win-mini');
  if (btn) {
    const label = miniMode ? '还原窗口' : '迷你窗口';
    btn.classList.toggle('is-mini', miniMode);
    if (btn.dataset.tip !== label) btn.dataset.tip = label;
    if (btn.getAttribute('aria-label') !== label) btn.setAttribute('aria-label', label);
    btn.setAttribute('aria-pressed', miniMode ? 'true' : 'false');
  }
  // 浮层在迷你窗里会溢出可视区，进入前统一收起（与切界面口径一致）。
  if (miniMode) closeFloatingPanels();
  // v1.8.4：精简态的 360px 窗口不能再套主界面的极限紧凑类（compact-bare 会把播放栏左侧
  // 封面/曲名/歌词整列隐藏、compact-ultra 会藏掉音量），也不在退出时残留旧类。
  // 必须在 setupNowPlayingMarquee 之前同步，跑马灯按真实可见的 .now-playing 宽度测量。
  syncCompactClasses();
  // v1.2.3：进出精简态都重置单行接力，并按新宽度重测跑马灯。
  resetMiniLyricPhase();
  updateMiniCoverTitle();
  setupNowPlayingMarquee();
  windowControl(miniMode ? 'mini-enter' : 'mini-exit');
}

(function initWindowControls() {
  const map = {
    'win-minimize': 'minimize',
    'win-maximize': 'toggle-maximize',
    'win-close': 'close',
  };
  Object.keys(map).forEach((id) => {
    const el = $(id);
    if (el) el.addEventListener('click', () => {
      if (id === 'win-maximize') applyWindowMaximizeState(!windowMaximized);
      windowControl(map[id]);
    });
  });
  const miniBtn = $('win-mini');
  if (miniBtn) miniBtn.addEventListener('click', () => applyMiniMode(!miniMode));
  // v0.12.10：主界面背景空白区也能拖动窗口。判定用 matches 而非 closest —— 只有事件
  // **直接命中**背景容器才算，否则点内容 / 控件时会因其祖先是背景容器而误拖窗口。
  // 播放栏（.player 及其子级）按需求不纳入；两套皮肤共用同一份选择器。
  const BG_DRAG = 'html, body, .layout, .sidebar, .list-pane, .playlists-pane, .pl-sidebar, .pl-main, .pl-content, .list-scroll, .filter-bar, .favorites-bar, .pl-sidebar-head, .pl-main-head';
  const BG_BLOCK = 'button, input, select, textarea, a, label, [contenteditable], .win-controls, .topbar-search, .topbar-extras, #library-name, tr, td, th, li, img, svg, canvas, video, audio, .track-table, .pl-list, .tab-btn, .pane-resizer, .pane-handle, .col-resizer, .modal-mask, .modal, .now-view, .lyrics-drawer, .queue-drawer, .progress-panel, .progress-pill, .update-bar, .hint-bar, .player, .brand, .status, .actions, .cover, .lyric-line, .gcard, .group-row, .ctx-menu';
  // v0.12.13：原生滚动条（::-webkit-scrollbar）是伪元素，拖它时 mousedown 的
  // e.target 就是滚动容器本身；若该容器也在 BG_DRAG 里，会把「拖滚动条」误判成
  // 「拖背景」并发 drag，start_dragging() 抢走鼠标后滚动条就拖不动了。
  // 按几何位置把垂直 / 水平滚动条带排除：带宽 = offset - client（含边框），
  // 只有确实可滚动且指针落在右 / 下带内才算命中。
  // v0.21.18-after 修复：真机 mousedown 的 e.target 有时是祖先（body/.layout/.list-pane），
  // 而非滚动容器本身，原逻辑只沿 e.target 祖先链查，滚动容器是后代 → 漏判 → 误拖窗口。
  // 改为直接对一组候选滚动容器做几何判定（不依赖事件目标），并保留原目标链作为快路径。
  const SCROLL_BAR_HOSTS = '.list-scroll, .pl-content, .ctx-menu, .settings-content, .enc-list-wrap';
  const dragOnScrollbar = (x, y, target) => {
    const inBar = (node) => {
      const v = node.offsetWidth - node.clientWidth;
      const h = node.offsetHeight - node.clientHeight;
      if (v <= 0 && h <= 0) return false;
      const r = node.getBoundingClientRect();
      return (v > 0 && node.scrollHeight > node.clientHeight + 1 && x >= r.right - v && x <= r.right + 1)
          || (h > 0 && node.scrollWidth > node.clientWidth + 1 && y >= r.bottom - h && y <= r.bottom + 1);
    };
    // 快路径：事件目标 / elementFromPoint 的祖先链。
    const seen = new Set();
    const roots = [target, document.elementFromPoint(x, y)];
    for (const root of roots) {
      let node = root instanceof Element ? root : null;
      while (node && !seen.has(node)) {
        seen.add(node);
        if (inBar(node)) return true;
        node = node.parentElement;
      }
    }
    // 兜底：真机目标落在祖先时，滚动容器不在祖先链上，直接扫可见候选容器。
    const hosts = document.querySelectorAll(SCROLL_BAR_HOSTS);
    for (const node of hosts) {
      if (seen.has(node)) continue;
      const cs = getComputedStyle(node);
      if (cs.display === 'none' || cs.visibility === 'hidden') continue;
      const r = node.getBoundingClientRect();
      if (x < r.left - 1 || x > r.right + 1 || y < r.top - 1 || y > r.bottom + 1) continue;
      if (inBar(node)) return true;
    }
    return false;
  };
  // 顶栏空白区（#32 原逻辑，含交互元素排除）与背景空白区共用一条委托；
  // 双击的第二下不重复发拖动请求。
  // v0.16.14：设置弹窗打开时遮罩盖住整窗，标题栏空白区作为等价拖动把手（关闭按钮除外）。
  document.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || e.detail > 1) return;
    // v1.2.0：精简态播放栏（封面 / 曲名 / 空白区）整体作拖动把手；控件与自绘控制条不拖。
    if (document.documentElement.classList.contains('mini-player') &&
        e.target instanceof Element && e.target.closest('.player') &&
        !e.target.closest('button, input, .win-controls')) {
      windowControl('drag');
      return;
    }
    // v0.21.30 / v1.3.9：设置弹窗与重复处理弹窗的遮罩空白区也是拖动把手
    // （BG_BLOCK 后面会排除 .modal-mask，需先放行）。
    if (e.target instanceof Element &&
        (e.target.id === 'settings-modal' || e.target.id === 'duplicates-modal' || e.target.id === 'trash-modal' || e.target.id === 'export-modal')) {
      windowControl('drag');
      return;
    }
    if (e.target.closest('#settings-modal .settings-head, #duplicates-modal .dup-head, #export-modal .export-head, #trash-modal .trash-toolbar')) {
      if (e.target.closest('button, input, select, textarea, a, label, [contenteditable]')) return;
      windowControl('drag');
      return;
    }
    if (e.target.closest('.topbar, .toolbar')) {
      if (e.target.closest('button, input, select, textarea, a, label, [contenteditable], .win-controls, #library-name, #status-text, .topbar-search, .topbar-extras')) return;
      windowControl('drag');
      return;
    }
    if (!(e.target instanceof Element) || !e.target.matches(BG_DRAG)) return;
    if (e.target.closest(BG_BLOCK)) return;
    if (dragOnScrollbar(e.clientX, e.clientY, e.target)) return;
    windowControl('drag');
  });
})();

// v0.21.34：内容区空白处拖动滚动（手机式）——设置内容栏与四张歌曲表共用。
// 移动 <4px 视为点击不拦截；拖动期间禁选中文本；松手按末速指数衰减惯性（v1.0.13 恢复，v0.22.6 曾短暂关闭）。
// 滚动条区域由 dragOnScrollbar 在窗口拖动委托里先行排除，本函数不再处理。
// v0.21.35 行模式（四张歌曲表容器）：行/单元格占满整行宽，按下必然落在行上——
// 竖向位移主导时接管滚动、横向位移主导时放行给原生文字选择；已选文字不接管；
// 接管后在捕获阶段拦下紧随的 click / dblclick（防误选中 / 误双击播放）。
function initDragScroll(container, opts) {
  const rowMode = !!(opts && opts.rowMode);
  if (!container || container.__dragScroll) return;
  container.__dragScroll = true;
  const PASS = 'button, input, select, textarea, a, label, [contenteditable], img, svg, .seg, .seg-btn, .col-drag, .col-vis, .md-btn, .ctx-menu, .eq-band, .swatch, details, summary, .src-item, .plugin-item, .fav-btn, .th-face, .pl-drag-handle, .q-grip';
  const INTERCEPT = 'button, input, select, textarea, a, label, [contenteditable], .fav-btn';
  let drag = null;
  let suppress = null;   // { x, y, until, used }：行拖拽后只拦「拖完那一下的收尾 click」一次
  let inertiaRaf = 0;    // v1.0.13：在途惯性 rAF id；再次按下即取消，避免与新手势打架
  const stopInertia = () => {
    if (inertiaRaf) { cancelAnimationFrame(inertiaRaf); inertiaRaf = 0; }
    container.classList.remove('is-drag-scrolling');
  };
  container.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    stopInertia();       // v1.0.13：松手续滚期间再次按下立即停住
    const t = e.target;
    if (!(t instanceof Element)) return;
    // 一切交互控件放行（两模式一致）。
    if (t.closest(PASS)) return;
    if (!rowMode) {
      // 空白模式：行/单元格/列表项等结构性元素也放行（点选、右键、拖拽条目不动）。
      if (t.closest('tr, td, th, li, .group-row')) return;
      // 空白模式仅在已有选区时不接管（文字选择让位）。
      if (String(getSelection())) return;
    } else {
      // 行模式：结构元素（tr/td/th/li）参与拖动；已有选区时放行给原生操作。
      if (String(getSelection())) return;
    }
    const canScroll = container.scrollHeight > container.clientHeight + 1;
    if (!canScroll) return;
    drag = {
      y: e.clientY, x: e.clientX, top: container.scrollTop, moved: false,
      locked: false, id: e.pointerId, row: rowMode && !!t.closest('tr, td, th, li'),
      captured: false,
    };
    // v0.21.37：**不再在 pointerdown 即 setPointerCapture**——capture 会把 pointerup 的
    // target 重定向到容器，浏览器合成的 click/dblclick 目标=down/up 共同祖先=容器，
    // tbody 委托收不到行上的 click/dblclick，双击播放静默失效（v0.21.35/36 回归真因）。
    // 改为方向锁定（确认接管滚动）时才 capture；轻点不 capture，合成事件目标保持行元素。
  });
  container.addEventListener('pointermove', (e) => {
    if (!drag || e.pointerId !== drag.id) return;
    const dy = e.clientY - drag.y;
    const dx = e.clientX - drag.x;
    if (!drag.moved) {
      if (Math.abs(dy) < 4 && Math.abs(dx) < 4) return;
      // 方向仲裁：横向位移主导 → 放弃接管（原生拖动选择文字）；竖向主导 → 锁定滚动。
      if (Math.abs(dx) > Math.abs(dy)) { drag = null; return; }
      drag.moved = true;
      drag.locked = true;
      document.body.classList.add('drag-scrolling');
      container.classList.add('is-drag-scrolling');
      // 锁定后才 capture：拖拽已确认接管，收尾合成 click 重定向到容器由 stopOnce 处理。
      if (!drag.captured) {
        try { container.setPointerCapture(drag.id); drag.captured = true; } catch (err) { /* 合成事件忽略 */ }
      }
    }
    container.scrollTop = drag.top - dy;
    drag.lastDy = dy - (drag.prevDy || 0);   // v1.0.13：末两帧位移差，松手续滚的初速来源
    drag.prevDy = dy;
    drag.lastT = performance.now();
  });
  const finish = (e) => {
    if (!drag || (e && e.pointerId !== drag.id)) return;
    const d = drag;
    drag = null;
    document.body.classList.remove('drag-scrolling');
    // 容器的 is-drag-scrolling 留到惯性结束：scroll-behavior:auto!important 防 scrollTop 赋值被平滑滚动接管。
    if (!d.moved) { container.classList.remove('is-drag-scrolling'); return; }
    // v0.21.36：行拖拽收尾只拦「本次拖拽对应的收尾 click」一次（且不放行 dblclick）——
    // 旧实现 350ms 捕获窗口会吞掉用户紧随的双击前置 click（手抖 4px+ 就建窗），双击播放因此失效。
    if (d.row) {
      suppress = { x: e.clientX, y: e.clientY, used: false };
      const stopOnce = (ev) => {
        container.removeEventListener('click', stopOnce, true);
        container.removeEventListener('dblclick', stopOnce, true);
        // 仅吞 click 一次；dblclick 到这里说明浏览器已合并双击，不拦（避免误吞真双击）。
        if (ev.type === 'click' && !suppress.used &&
            Math.abs(ev.clientX - suppress.x) < 12 && Math.abs(ev.clientY - suppress.y) < 12) {
          suppress.used = true;
          ev.stopPropagation();
        }
      };
      container.addEventListener('click', stopOnce, true);
      container.addEventListener('dblclick', stopOnce, true);
    }
    // v1.0.13：恢复手机式惯性——按末两帧速度指数衰减续滚；停顿/极低速不触发。
    // 末速上限 3px/ms 防合成事件或极端甩动飞出；衰减 0.985/ms 约 380ms 收尾。
    const now = performance.now();
    const lastT = d.lastT || now - 16;
    if (now - lastT > 100) { container.classList.remove('is-drag-scrolling'); return; }
    const dt = Math.max(1, now - lastT);
    let v = -(d.lastDy || 0) / dt;   // px/ms，方向与拖动相反（松手继续滑）
    if (!isFinite(v) || Math.abs(v) < 0.05) { container.classList.remove('is-drag-scrolling'); return; }
    v = Math.max(-3, Math.min(3, v));
    let last = now;
    const decay = () => {
      const t = performance.now();
      const ms = Math.min(32, t - last);
      last = t;
      container.scrollTop += v * ms;
      v *= Math.pow(0.985, ms);
      if (Math.abs(v) > 0.01) inertiaRaf = requestAnimationFrame(decay);
      else { inertiaRaf = 0; container.classList.remove('is-drag-scrolling'); }
    };
    inertiaRaf = requestAnimationFrame(decay);
  };
  container.addEventListener('pointerup', finish);
  container.addEventListener('pointercancel', finish);
}

// v0.21.35 / v1.3.9：设置弹窗与重复处理弹窗的遮罩空白区 = 窗口拖动把手，
// 只在指针直接命中遮罩本体（面板外空白）时挂 body.mask-drag-hover；
// 移入面板或关闭弹窗即清理（MutationObserver 兜底防关闭时残留）。
{
  const masks = ['settings-modal', 'duplicates-modal', 'trash-modal'].map($).filter(Boolean);
  const syncMaskHover = () => {
    document.body.classList.toggle('mask-drag-hover', masks.some((m) => !m.hidden && m.dataset.maskHover === '1'));
  };
  masks.forEach((mask) => {
    mask.addEventListener('pointerover', (e) => {
      mask.dataset.maskHover = e.target === mask ? '1' : '';
      syncMaskHover();
    });
    mask.addEventListener('pointerleave', () => {
      mask.dataset.maskHover = '';
      syncMaskHover();
    });
    new MutationObserver(syncMaskHover).observe(mask, { attributes: true, attributeFilter: ['hidden'] });
  });
}
{
  const sc = document.querySelector('#settings-modal .settings-content');
  if (sc) initDragScroll(sc);
  // 四张歌曲表：曲库走 .list-scroll，播放列表/专辑/歌手走 .pl-content（行模式）。
  document.querySelectorAll('.list-scroll, .pl-content')
    .forEach((c) => initDragScroll(c, { rowMode: true }));
}

// v0.20.3 C：歌曲行的 click / dblclick / contextmenu 改委托到 tbody（一次性绑定 3 个监听器，
// 不再每行 3 个闭包）。DOM 结构完全不变（tr[data-id] / .fav-btn / 单元格文本照旧），
// 断言通过 bubbles:true 事件触发，语义等价。行数据按 data-id 从当前 libraryTracks() 反查，
// 保证搜索 / 筛选 / 切视图后拿到的是最新对象（旧实现的闭包 t 也来自同一列表）。
(function initTrackRowDelegation() {
  const body = $('track-body');
  if (!body) return;
  const findRow = (target) => target && target.closest
    ? target.closest('#track-body tr[data-id]') : null;
  const findTrack = (tr) => tr && libraryTracks().find((t) => String(t.local_id) === tr.dataset.id);
  body.addEventListener('click', (e) => {
    const tr = findRow(e.target);
    if (!tr) return;
    const t = findTrack(tr);
    if (t) selectTrack(t, tr);
    // v1.7.10：搜索结果区仅「点击曲目行」视为有效搜索；输入一半 / 点表头 / 点空白均不写历史。
    if (t && state.activeTab === 'search' && state.searchQuery) {
      pushSearchHistory(state.searchQuery);
    }
  });
  body.addEventListener('dblclick', handleJumpDblClick, true);
  body.addEventListener('dblclick', (e) => {
    const tr = findRow(e.target);
    if (!tr) return;
    const t = findTrack(tr);
    if (t) { selectTrack(t, tr); playTrackToggleIfCurrent(t, state.activeTab, { noLocate: true }); }
  });
  body.addEventListener('contextmenu', (e) => {
    const tr = findRow(e.target);
    if (!tr) return;
    const t = findTrack(tr);
    if (t) openTrackContextMenu(e, t, 'library', tr);
  });
})();

// v1.5.x：曲目行键盘点播——Enter 播放（与双击行完全同语义）、Space 选中（与单击行同语义）、
// Shift+F10 / ContextMenu 键打开右键菜单并锚定当前聚焦行。一张 document 级委托覆盖四张歌曲表
// （主曲库 / 喜爱 / 搜索、播放列表、专辑、歌手、曲源），数据按 data-id 反查内存列表，
// 复用 selectTrack / playTrackToggleIfCurrent / openTrackContextMenu，不新增播放或请求口径。
document.addEventListener('keydown', (e) => {
  const isMenuKey = e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey);
  if (e.key !== 'Enter' && e.key !== ' ' && !isMenuKey) return;
  const target = e.target;
  if (!target || !target.closest) return;
  // v1.7.15：队列抽屉行支持 Shift+F10 / ContextMenu 打开右键菜单（行 tabindex=0 可聚焦）。
  const qLi = target.closest('#queue-list li[data-id]');
  if (qLi) {
    if (!isMenuKey) return;
    if (!$('track-context-menu').hidden || document.querySelector('.modal-mask:not([hidden])')) return;
    e.preventDefault();
    const qid = Number(qLi.dataset.id);
    const qm = state.playback.meta[qid] || {};
    openTrackContextMenu(
      { clientX: -1, clientY: -1, target: qLi, preventDefault() {}, stopPropagation() {} },
      { local_id: qid, name: qm.name, artist: qm.artist }, 'queue', qLi
    );
    return;
  }
  const tr = target.closest('.track-table tbody tr[data-id]');
  if (!tr || tr.closest('.trash-table')) return;
  // 行内按钮 / 收藏 / 艺人专辑跳转链接 / 输入框等保留自身按键语义。
  const inner = target.closest('button, input, textarea, select, a[href], .jump-text, [contenteditable], [tabindex]');
  if (inner && inner !== tr) return;
  // 右键菜单或模态弹窗打开时不让行按键穿透。
  if (!$('track-context-menu').hidden || !$('trash-context-menu').hidden ||
      document.querySelector('.modal-mask:not([hidden])')) return;
  const t = trackOfRow(tr);
  if (!t) return;
  if (e.key === ' ') {
    e.preventDefault();
    selectTrack(t, tr);
  } else if (e.key === 'Enter') {
    e.preventDefault();
    selectTrack(t, tr);
    playTrackToggleIfCurrent(t, state.activeTab, { noLocate: true });
  } else {
    e.preventDefault();
    // 负坐标让 positionTrackContextMenu 走锚点回退分支（行左侧 +24、行底沿）。
    openTrackContextMenu(
      { clientX: -1, clientY: -1, target: tr, preventDefault() {}, stopPropagation() {} },
      t, trackRowPane(tr), tr
    );
  }
});

// v0.22.8：艺人 / 专辑文字双击跳到对应分组页；捕获阶段拦下，避免同时触发整行播放。
function handleJumpDblClick(e) {
  const el = e.target && e.target.closest ? e.target.closest('.jump-text[data-jump]') : null;
  if (!el) return;
  e.stopPropagation();
  e.preventDefault();
  openGroupFromTrack(el.dataset.jump === 'album' ? 'albums' : 'artists', el.dataset.value || '');
}
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' && e.key !== ' ') return;
  const el = e.target && e.target.closest ? e.target.closest('.jump-text[data-jump]') : null;
  if (!el) return;
  e.preventDefault();
  openGroupFromTrack(el.dataset.jump === 'album' ? 'albums' : 'artists', el.dataset.value || '');
});
async function openGroupFromTrack(tab, name) {
  if (!name || !String(name).trim()) return;
  if (state.activeTab !== tab) switchTab(tab);
  const pending = state.groupLoads[tab];
  if (pending) await pending;
  const list = tab === 'albums' ? state.albums : state.artists;
  // 后端按整字段精确分组；多人合辑 / 空值匹配不到时静默 no-op。
  if (!list || !list.some((x) => x.name === name)) return;
  if (tab === 'albums') await selectAlbum(name);
  else await selectArtist(name);
}

// v0.25.4：目标分组是否就是当前已展示的分组。用于「该不该刷页面」的场景判定：
// 已是当前分组时数据早已就绪，单击/双击都无需再 load+render（零刷新）。
// key 口径与各 selectXxx / loadSourceTracks 写入的 currentXxx 一一对应。
function isCurrentGroup(view, key) {
  if (view === 'playlists') return !!state.currentPlaylist && String(state.currentPlaylist.id) === String(key);
  if (view === 'albums') return !!state.currentAlbum && state.currentAlbum.name === key;
  if (view === 'artists') return !!state.currentArtist && state.currentArtist.name === key;
  if (view === 'sources') return !!state.currentSource && String(state.currentSource.id) === String(key);
  return false;
}

// v1.0.9：程序化滚动的距离护栏——原生 smooth 时长随距离增长（Chromium 封顶 3s）。
// v1.0.10：远距改「两段式」——先 instant 跳到目标附近（约一屏），下一帧再 smooth 滚完最后一段，
// 保留滚动感且时长恒定（约一屏 smooth，几百 ms），避免 v1.0.9 全瞬时的生硬感。
// 近距（<=1.2×可视高）单段 smooth；reduce 一律 instant 到底。只作用于程序化定位，
// 不碰用户手势（拖拽/滚轮）与 nav 快照恢复。
const SCROLL_FAR_FACTOR = 1.2;
function scrollToCapped(sc, targetTop, reduced) {
  const top = Math.max(0, targetTop);
  const delta = top - sc.scrollTop;
  const far = Math.abs(delta) > sc.clientHeight * SCROLL_FAR_FACTOR;
  if (reduced || !far) {
    if (sc.scrollTo) sc.scrollTo({ top, behavior: reduced ? 'instant' : 'smooth' });
    else sc.scrollTop = top;
    return;
  }
  // 远距两段式：先瞬时到离目标约一屏处，再下一帧平滑滚完最后一屏。
  const sign = delta > 0 ? 1 : -1;
  const nearTop = Math.max(0, top - sign * sc.clientHeight);
  if (sc.scrollTo) {
    sc.scrollTo({ top: nearTop, behavior: 'instant' });
    requestAnimationFrame(() => sc.scrollTo({ top, behavior: 'smooth' }));
  } else sc.scrollTop = top;
}

// v0.22.8：双击播放栏曲名 / 封面，在当前显示的列表里定位并高亮正在播放的歌曲；找不到则静默。
// v1.0.1：scrollOnly=true 时只滚动不写选中态——供「切换视图/分组后定位」用，避免抢走
// 用户在各视图自己的曲级选中（C6/C8/C10 语义）；切歌（playCurrent）走默认完整语义。
// v1.0.2：定位后给目标行一次性闪烁（不改 selected 静态态）；noScroll=true 只选中/闪烁不滚动；不做自绘滚动动画。
let locateFlashRow = null;
let locateFlashTimer = 0;
let locateFlashHandler = null;
function clearLocateFlash() {
  if (locateFlashRow && locateFlashHandler) locateFlashRow.removeEventListener('animationend', locateFlashHandler);
  if (locateFlashRow) locateFlashRow.classList.remove('track-locate-flash');
  if (locateFlashTimer) clearTimeout(locateFlashTimer);
  locateFlashRow = null; locateFlashTimer = 0; locateFlashHandler = null;
}
// v1.0.12：整组播放停旧曲时挂「不滚标记」= 当前 audio.src。在这个 src 未变前，
// 一切「定位当前曲」的滚动都跳过（选中/高亮照常），避免双击切 Tab 时先滚到旧曲 A、
// 起播新曲 B 又滚一次。src 一换标记自动失效；不碰 state.playback / state.current，
// 播放栏不会出现短暂空白。异常返回路径显式清空，防标记残留。
let locateScrollHoldSrc = null;
function locateCurrentTrack(scrollOnly, noScroll) {
  const pb = state.playback || {};
  const id = Number((pb.queue || [])[pb.index]) || Number(state.current && state.current.local_id);
  if (!id) return;
  const box = $(VIEW_BOX[state.activeTab]);
  if (!box) return;
  const tr = box.querySelector('tr[data-id="' + id + '"]');
  if (!tr) return;
  if (!scrollOnly) {
    const t = sourceTracks(state.activeTab).find((x) => Number(x.local_id) === id);
    if (t) selectTrack(t, tr);
  }
  const reduced = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  // v1.0.12：停旧曲后的等待期，src 未变说明新曲还没起播——抑制滚动但保留选中/高亮。
  const scrollHeld = !!(locateScrollHoldSrc && locateScrollHoldSrc === audio.src);
  if (!noScroll && !scrollHeld) {
    let sc = tr.parentElement;
    while (sc && sc !== document.body && sc !== document.documentElement) {
      const ov = window.getComputedStyle(sc).overflowY;
      if (ov === 'auto' || ov === 'scroll') break;
      sc = sc.parentElement;
    }
    if (sc && sc.clientHeight > 0) {
      const delta = tr.getBoundingClientRect().top - sc.getBoundingClientRect().top;
      const top = Math.max(0, sc.scrollTop + delta - sc.clientHeight / 2 + tr.offsetHeight / 2);
      // v1.0.10：两阶段距离护栏（远距瞬移到附近+平滑收尾 / 近距单段 / reduce 瞬时）。
      scrollToCapped(sc, top, reduced);
    } else if (tr.scrollIntoView) {
      // 无滚动容器兜底：按目标相对视口中心的距离估算，用 scrollIntoView 两段式。
      const vh = window.innerHeight || 0;
      const off = tr.getBoundingClientRect().top - vh / 2;
      if (reduced || Math.abs(off) <= vh * SCROLL_FAR_FACTOR) {
        tr.scrollIntoView({ block: 'center', behavior: reduced ? 'instant' : 'smooth' });
      } else {
        const sign = off > 0 ? 1 : -1;
        // 瞬时先滚到目标附近（用 window.scrollTo 移动视口），下一帧 scrollIntoView 平滑收尾。
        window.scrollTo({ top: Math.max(0, window.scrollY + off - sign * vh), behavior: 'instant' });
        requestAnimationFrame(() => tr.scrollIntoView({ block: 'center', behavior: 'smooth' }));
      }
    }
  }
  clearLocateFlash();
  // v1.0.3：reduce 下也挂 class，CSS 会用静态高亮替代动画；1s 定时器负责清理。
  void tr.offsetWidth; // 同一行连续定位时强制重排，让 CSS 动画重新播放
  tr.classList.add('track-locate-flash');
  locateFlashRow = tr;
  locateFlashHandler = (e) => { if (e && e.animationName === 'track-locate-flash') clearLocateFlash(); };
  tr.addEventListener('animationend', locateFlashHandler);
  locateFlashTimer = setTimeout(clearLocateFlash, 1000);
}

// 行所属视图与行数据反查：悬浮卡、键盘点播、右键菜单共用同一口径，不新增请求。
function trackRowPane(tr) {
  return tr.closest('#track-table') ? 'library'
    : tr.closest('#pl-content') ? 'playlists'
    : tr.closest('#al-content') ? 'albums'
    : tr.closest('#ar-content') ? 'artists'
    : tr.closest('#sv-content') ? 'sources' : null;
}
function trackOfRow(tr) {
  // v1.3.26：回收站行复用同一张信息浮窗，数据直接取内存 trashEntries（按 manifest id 命中）。
  if (tr.closest('#trash-body')) {
    return (trashEntries || []).find((e) => String(e.id) === tr.dataset.id) || null;
  }
  const pane = trackRowPane(tr);
  const list = pane === 'library' ? libraryTracks()
    : pane === 'playlists' ? state.playlistTracks
    : pane === 'albums' ? state.albumTracks
    : pane === 'artists' ? state.artistTracks
    : pane === 'sources' ? state.sourceTracks : null;
  return (list || []).find((t) => String(t.local_id) === tr.dataset.id) || null;
}

// ---------- v0.21.1 歌曲信息浮窗（鼠标悬停 / 键盘焦点共用同一张卡） ----------
// 数据直接取内存中的 TrackView（local_id → 行对象 O(1) 命中），零新增 /api/track/:id 请求。
// 每个表体一条委托监听；pointer-events:none 保证不拦截点击、滚动与右键菜单。
(function initTrackHoverCard() {
  const card = document.createElement('div');
  card.id = 'track-hover-card';
  card.className = 'track-hover-card';
  card.setAttribute('role', 'tooltip');
  card.setAttribute('aria-hidden', 'true');
  card.hidden = true;
  document.body.appendChild(card);

  // v1.4.5：全站悬浮说明统一引擎——歌曲信息卡与纯文字 data-tip 共用同一张浮层、
  // 同一套 200ms 延迟 / 视口翻转 / 收口事件，彻底脱离 WebView2 原生 title 的慢与偶发不出。
  const TIP_DELAY = 200;
  let showTimer = null;
  let hoverTarget = null;
  let hoverMode = null;
  let describedEl = null;

  const clearTimer = () => {
    if (showTimer) { clearTimeout(showTimer); showTimer = null; }
  };

  window.hideTrackHoverCard = function hideTrackHoverCard() {
    clearTimer();
    card.hidden = true;
    card.className = 'track-hover-card';
    card.textContent = '';
    card.setAttribute('aria-hidden', 'true');
    if (describedEl) { describedEl.removeAttribute('aria-describedby'); describedEl = null; }
    hoverTarget = null;
    hoverMode = null;
  };
  window.hideAppTooltip = window.hideTrackHoverCard;

  // 表格由四个页面各自渲染，统一在这里给行补可聚焦语义；不改既有点击 / 双击 / 右键绑定。
  window.markHoverRows = function markHoverRows(root) {
    if (!root) return;
    root.querySelectorAll('.track-table tbody tr[data-id], .track-table tbody tr[data-key]').forEach((tr) => {
      if (!tr.hasAttribute('tabindex')) tr.setAttribute('tabindex', '0');
    });
  };

  function specHtml(label, value) {
    if (value === null || value === undefined || value === '') return '';
    return '<div class="thc-spec"><span class="thc-spec-label">' + esc(label) +
      '</span><span class="thc-spec-value">' + esc(String(value)) + '</span></div>';
  }

  function cardHtml(t) {
    const name = esc(t.name || ('#' + t.local_id));
    const meta = [t.artist, t.album].filter((v) => v && String(v).trim()).map(esc).join(' · ');
    // 无 local_id / 无封面时不显示「无封面」占位文字，直接不渲染封面区。
    // v1.3.27：回收站条目按 manifest id 请求内嵌封面（无封面 204 时由 error 收口隐藏封面区）。
    const coverSrc = Number(t.local_id) > 0 ? '/api/cover/' + Number(t.local_id)
      : (t.reason ? '/api/trash/cover/' + encodeURIComponent(t.id) : null);
    const cover = coverSrc
      ? '<div class="thc-cover"><img src="' + coverSrc + '" alt="" /></div>'
      : '';
    const qLabel = qualityLabel(t.quality_tier);
    const quality = qLabel
      ? '<span class="thc-quality">' + esc(qLabel) + '</span>' : '';
    const specs = [
      specHtml('格式', t.format),
      specHtml('采样率', fmtSampleRate(t.sample_rate)),
      specHtml('位深', t.bit_depth ? t.bit_depth + ' bit' : null),
      specHtml('码率', fmtBitrate(t.bitrate)),
      specHtml('声道', t.channels),
      specHtml('时长', t.duration_ms ? fmtTime(t.duration_ms) : null),
      specHtml('流派', t.genre),
      specHtml('年份', t.year),
      specHtml('大小', t.file_size ? fmtSize(t.file_size) : null),
    ].filter(Boolean).join('');
    const imported = fmtDateTimeFull(t.imported_at);
    const deleted = t.deleted_at ? trashTimeLabel(t.deleted_at) : null;
    const footText = deleted ? '删除时间 ' + deleted : (imported ? '导入时间 ' + imported : '');
    const foot = footText ? '<div class="thc-foot">' + esc(footText) + '</div>' : '';
    return cover +
      '<div class="thc-main">' +
        '<div class="thc-title">' + name + quality + '</div>' +
        (meta ? '<div class="thc-meta">' + meta + '</div>' : '') +
      '</div>' +
      (specs ? '<div class="thc-specs">' + specs + '</div>' : '') +
      foot;
  }

  function place(anchor, mode) {
    const r = anchor.getBoundingClientRect();
    const w = card.offsetWidth;
    const h = card.offsetHeight;
    const gap = 8;
    const vp = fixedViewportSize();
    let left, top;
    if (mode === 'tip') {
      // 纯文字说明贴近锚点右下方（与原生 title「鼠标下方」一致）；下方放不下再翻上方。
      left = r.left;
      if (left + w > vp.w - gap) left = Math.max(gap, r.right - w);
      top = r.bottom + gap;
      if (top + h > vp.h - gap) top = Math.max(gap, r.top - h - gap);
    } else {
      // 歌曲信息卡较大，贴锚点右上方，避免盖住后续歌曲行与底部播放栏。
      left = r.right - w;
      if (left < gap) left = gap;
      if (left + w > vp.w - gap) left = Math.max(gap, r.left - gap - w);
      top = r.top - h - gap;
      if (top < gap) top = Math.min(vp.h - h - gap, r.bottom + gap);
    }
    card.style.left = Math.max(gap, left) + 'px';
    card.style.top = Math.max(gap, top) + 'px';
  }

  function showCard(tr) {
    const t = trackOfRow(tr);
    if (!t) return;
    card.className = 'track-hover-card';
    card.innerHTML = cardHtml(t);
    card.classList.toggle('thc-no-cover', !card.querySelector('.thc-cover'));
    card.hidden = false;
    card.setAttribute('aria-hidden', 'false');
    place(tr, 'card');
  }

  function showTip(el) {
    const text = (el.getAttribute('data-tip') || '').trim();
    if (!text) return;
    card.className = 'track-hover-card is-tip';
    card.textContent = text;
    card.hidden = false;
    card.setAttribute('aria-hidden', 'false');
    place(el, 'tip');
  }

  const rowOf = (target) => target && target.closest
    ? target.closest('.track-table tbody tr[data-id]') : null;
  const tipOf = (target) => target && target.closest
    ? target.closest('[data-tip]') : null;

  // 优先级：操作栏图标只出文字说明；歌曲行出歌曲卡；其余 data-tip 出文字说明。
  function resolve(target) {
    if (!(target instanceof Element)) return null;
    const tip = tipOf(target);
    // .pane-handle / .src-tip 已有自己的即时 CSS data-tip 气泡，避免双浮层。
    if (tip && tip.closest('.pane-handle, .src-tip')) return null;
    const op = target.closest('.trash-op-col, [data-trash-act], [data-bl-act]');
    if (op) return tip && op.contains(tip) ? { el: tip, mode: 'tip' } : null;
    const tr = rowOf(target);
    if (tr && trackOfRow(tr)) return { el: tr, mode: 'card' };
    return tip ? { el: tip, mode: 'tip' } : null;
  }

  function schedule(r) {
    if (hoverTarget === r.el && hoverMode === r.mode && !card.hidden) return;
    window.hideTrackHoverCard();
    hoverTarget = r.el;
    hoverMode = r.mode;
    showTimer = setTimeout(() => {
      showTimer = null;
      if (hoverTarget !== r.el || hoverMode !== r.mode) return;
      if (r.mode === 'card') showCard(r.el); else showTip(r.el);
    }, TIP_DELAY);
  }

  document.addEventListener('pointerover', (e) => {
    const r = resolve(e.target);
    if (r) schedule(r); else if (!card.hidden) window.hideTrackHoverCard();
  });
  document.addEventListener('pointerout', (e) => {
    const from = resolve(e.target);
    if (!from) return;
    const to = resolve(e.relatedTarget);
    if (to && to.el === from.el && to.mode === from.mode) return;
    window.hideTrackHoverCard();
  });
  document.addEventListener('focusin', (e) => {
    const r = resolve(e.target);
    if (!r) return;
    if (describedEl && describedEl !== r.el) describedEl.removeAttribute('aria-describedby');
    describedEl = r.el;
    r.el.setAttribute('aria-describedby', 'track-hover-card');
    clearTimer();
    hoverTarget = r.el;
    hoverMode = r.mode;
    if (r.mode === 'card') showCard(r.el); else showTip(r.el); // 键盘用户不等延时
  });
  document.addEventListener('focusout', (e) => {
    const r = resolve(e.target);
    if (r && hoverTarget === r.el) window.hideTrackHoverCard();
  });
  // 捕获阶段收起：拖窗委托 / 控件 stopPropagation 不会让悬浮卡残留。
  document.addEventListener('mousedown', () => window.hideTrackHoverCard(), true);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !card.hidden) {
      e.preventDefault();
      window.hideTrackHoverCard();
    }
  });
  window.addEventListener('scroll', () => window.hideTrackHoverCard(), true);
  window.addEventListener('resize', () => window.hideTrackHoverCard());
  document.addEventListener('error', (e) => {
    const img = e.target;
    if (img && img.tagName === 'IMG' && img.closest('.track-hover-card .thc-cover')) {
      const cover = img.closest('.thc-cover');
      if (cover) cover.hidden = true; // 封面加载失败时整块消失，不留破图 / 占位文字
      if (card.hidden === false) card.classList.add('thc-no-cover');
    }
  }, true);
})();
// 供非委托渲染路径调用：包住所有歌曲表格的行，补 tabindex="0"。
function syncHoverRows() {
  document.querySelectorAll('.track-table').forEach((table) => window.markHoverRows(table));
}

// v1.3.11：首屏曲目表分批渲染。第 0 批优先「当前播放曲 + 高亮曲 + 列表前 200 行」，
// 保证高亮/当前播放的数据与 DOM 在首帧即可选中播放；其余按帧追加，避免 2000+ 行一次 DOM 阻塞。
let renderTracksSeq = 0;
const RENDER_FIRST_CHUNK = 200;
const RENDER_CHUNK_SIZE = 250;

function renderTracks() {
  const head = $('track-head');
  const body = $('track-body');
  // 状态条只与曲库视图绑定：收藏视图复用同一表格，此时状态条必须隐藏。
  const statusBox = $('track-load-status');
  if (statusBox && state.activeTab !== 'library' && state.activeTab !== 'search') statusBox.hidden = true;
  // 表头：最左侧固定序号列（文字留空）+ 可见业务列（按 state.columns 顺序）。
  // 业务列带 data-col-key，供列宽拖拽与占比分配使用。
  const cols = visibleTrackCols();
  head.innerHTML = '<th class="idx-col"><span class="th-face"></span></th>' +
    trackHeadHtml(cols, sortScopeForTab(state.activeTab));
  const seq = ++renderTracksSeq;
  const list = libraryTracks();
  const t0 = performance.now();

  const pb = state.playback || {};
  const view = state.activeTab === 'search' ? 'library' : state.activeTab;
  const sel = state.viewSelection && state.viewSelection[view];
  const priorityIds = new Set();
  const curId = Number((pb.queue || [])[pb.index]);
  if (curId) priorityIds.add(curId);
  if (sel && sel.track && sel.track.local_id != null) priorityIds.add(Number(sel.track.local_id));
  if (state.current && state.current.local_id != null) priorityIds.add(Number(state.current.local_id));

  const makeRow = (t, i) => {
    const tr = document.createElement('tr');
    tr.dataset.id = t.local_id;
    tr.innerHTML = idxCellHtml(t, i) + trackCellsHtml(t, cols, true);
    return tr;
  };
  const seen = new Set();
  const frag = document.createDocumentFragment();
  const append = (t, i) => {
    const id = Number(t.local_id);
    if (seen.has(id)) return;
    seen.add(id);
    frag.appendChild(makeRow(t, i));
  };
  // 第 0 批保持列表原序（不重排用户可见顺序）：前 200 行 + 其外的优先级行。
  const firstEnd = Math.min(list.length, RENDER_FIRST_CHUNK);
  for (let i = 0; i < firstEnd; i++) append(list[i], i);
  for (let i = firstEnd; i < list.length; i++) {
    if (priorityIds.has(Number(list[i].local_id))) append(list[i], i);
  }
  body.replaceChildren(frag);
  window.markHoverRows($('track-table'));
  setupColumnResize($('track-table'));
  updateTrackCount();
  autoSelectFirst();
  // v1.1.5：重建行后补回 ♪ / 当前播放整行高亮（切 Tab、重渲染都不丢标记）。
  syncPlayingMark();
  syncMultiSelectUI();
  notifyFirstFrameReady();  // v0.20.15：冗余兜底（幂等），主通知已在 boot 首绘后发出
  notifyBootReady();        // v1.3.11：首屏 + 高亮/当前播放行就绪后再启动后台扫描/回填/EQ
  if (bootPerf && !bootPerf.renderFirstChunkMs) bootPerf.renderFirstChunkMs = performance.now() - t0;

  if (list.length <= seen.size) {
    if (bootPerf && !bootPerf.renderMs) bootPerf.renderMs = performance.now() - t0;
    return;
  }
  let cursor = 0;
  const appendRest = () => {
    if (seq !== renderTracksSeq) return;
    const nextFrag = document.createDocumentFragment();
    const end = Math.min(list.length, cursor + RENDER_CHUNK_SIZE);
    for (let i = cursor; i < end; i++) {
      if (seen.has(Number(list[i].local_id))) continue;
      seen.add(Number(list[i].local_id));
      nextFrag.appendChild(makeRow(list[i], i));
    }
    cursor = end;
    body.appendChild(nextFrag);
    window.markHoverRows($('track-table'));
    syncPlayingMark();
    if (cursor < list.length) setTimeout(appendRest, 0);
    else if (bootPerf && !bootPerf.renderMs) bootPerf.renderMs = performance.now() - t0;
  };
  setTimeout(appendRest, 0);
}

// ---------- 歌曲列表列宽可调 ----------
// 列宽以「占比 %」存储（state.columnWidths，八列之和恒为 100，持久化在配置文件 [ui] 段）。
// 渲染时把占比换算成像素宽应用到表头 th；拖拽表头分隔线实时调整并回写占比。
// 因 table-layout:fixed，占比之和恒定 → 拖拽不会撑破表格，窗口缩放时按占比重新分配。

// 表格中可见业务列的归一化占比（%）：只在该表格实际显示的列之间归一化。
function normalizedColPcts(keys) {
  const vals = keys.map((k) => Number(state.columnWidths[k]) || 0);
  const sum = vals.reduce((a, b) => a + b, 0);
  if (sum <= 0) return keys.map(() => 100 / keys.length);
  return vals.map((v) => (v / sum) * 100);
}

// 计算表格里「业务列可用总宽」：滚动容器宽 - 固定列（序号 / 播放 / 移除）宽度。
// ⚠️ 基准必须用**容器**宽度，不能用表格自身宽度：table-layout:fixed 下浏览器在尚未
// 显式设列宽时会按表头内容把表格撑宽（8 列实测撑到 1216px，而容器只有 904px），
// 若拿这个已撑宽的值再分配列宽就形成正反馈，末尾几列会被永远挤出可视区。
// 且容器宽必须用 clientWidth（不含纵向滚动条）：getBoundingClientRect().width 含滚动条占宽，
// 歌曲多到出纵滚时会多算一个滚动条宽度（实测 10px），列宽之和超出可视宽 → 底部冒出横条。
// 向下取整，保证「业务列宽 + 固定列宽 ≤ 容器可视宽」。
function tableAvailWidth(table) {
  const host = table.parentElement;
  const total = host
    ? host.clientWidth
    : table.getBoundingClientRect().width;
  if (!total) return 0;
  let fixed = 0;
  table.querySelectorAll('thead th').forEach((th) => {
    if (!th.dataset.colKey) fixed += th.getBoundingClientRect().width;
  });
  return Math.max(Math.floor(total - fixed), 60);
}

// 把占比分配到表头 th 的像素宽度上。
// 用「累计取整」而非逐列取整，保证各列宽度之和**恰好**等于 avail（否则逐列舍入误差
// 累积会让总宽超出 avail 几个像素，导致表格被撑宽）。
function applyWidthsToThs(cols, pcts, avail) {
  const n = cols.length;
  let acc = 0;
  let prev = 0;
  for (let i = 0; i < n; i++) {
    acc += pcts[i];
    const end = i === n - 1 ? avail : Math.round((avail * acc) / 100);
    cols[i].style.width = Math.max(end - prev, 1) + 'px';
    prev = end;
  }
}

// 按当前占比重新分配所有歌曲表格的列宽（窗口缩放 / 布局切换 / 数据刷新后调用）。
// v1.4.6 极限紧凑态：CSS 只显示序号/收藏列 + 歌名，此处把全部 avail 给 name 列，
// 不能仍按原始占比分配（否则歌名只拿到 ~34% 依旧被截断）；绝不改 state.visible。
function applyColumnWidths(table) {
  if (!table) return;
  // v1.4.8：紧凑列宽只作用于主歌曲表；回收站 / 播放列表表保持原占比分配。
  const bare = table.id === 'track-table' && document.documentElement.classList.contains('compact-bare');
  const cols = bare
    ? Array.from(table.querySelectorAll('thead th[data-col-key="name"]'))
    : Array.from(table.querySelectorAll('thead th[data-col-key]'));
  if (!cols.length) return;
  const avail = tableAvailWidth(table);
  if (!avail) return; // 面板隐藏（宽度为 0）→ 跳过，切回时再算
  const keys = cols.map((th) => th.dataset.colKey);
  applyWidthsToThs(cols, bare ? [100] : normalizedColPcts(keys), avail);
}

// 汇总调度：一次刷新所有可见表格的列宽（合并同一帧内的多次请求）。
let colWidthRaf = 0;
// 拖拽进行中标记：拖拽期间**不能**重算列宽，否则会覆盖用户正在拖出来的宽度。
let colDragActive = false;
function scheduleColumnWidths() {
  if (colWidthRaf) cancelAnimationFrame(colWidthRaf);
  colWidthRaf = requestAnimationFrame(() => {
    colWidthRaf = 0;
    // 拖拽中直接跳过（拖拽结束会自行写回比例并落盘）。
    if (colDragActive) return;
    document.querySelectorAll('.track-table').forEach((t) => applyColumnWidths(t));
  });
}
// 仅宽度变化才重排：纵向 resize 不改变列宽，避免滚动条出现/消失引发列宽反馈抖动。
// 不加延迟，横向拉伸仍逐帧跟手。
let lastResizeWidth = window.innerWidth;
let lastResizeHeight = window.innerHeight;
let resizeEndTimer = 0;
window.addEventListener('resize', () => {
  // 拉伸期间冻结滚动条占位，松手 120ms 后再让浏览器一次性决定，避免竖向 resize 抖动。
  document.documentElement.classList.add('is-resizing');
  clearTimeout(resizeEndTimer);
  resizeEndTimer = setTimeout(() => {
    document.documentElement.classList.remove('is-resizing');
  }, 120);

  // v1.3.20：同宽变高 / 纯 DPI 变化也必须刷新列宽，不能只按宽度早退。
  const vp = fixedViewportSize();
  if (vp.w === lastResizeWidth && vp.h === lastResizeHeight) return;
  lastResizeWidth = vp.w;
  lastResizeHeight = vp.h;
  scheduleColumnWidths();
});

// v1.4.6 极限紧凑兜底：由 matchMedia 单点维护阈值，同步 <html> 类给 CSS 与列宽计算。
// 与 CSS 中的 compact-bare / compact-ultra 规则同源；窗口恢复足够宽后自动复原，
// 用户勾选的显示列与列宽占比全程不落盘、不受影响。
const COMPACT_BARE_MQ = window.matchMedia ? window.matchMedia('(max-width: 859px)') : null;
const COMPACT_ULTRA_MQ = window.matchMedia ? window.matchMedia('(max-width: 639px)') : null;
function syncCompactClasses() {
  const root = document.documentElement;
  // v1.8.4：精简态是独立 UI 布局，宽度天然 <860px；主界面极限紧凑类只在非精简态生效，
  // 否则 360px 迷你窗必然命中 compact-bare 把封面/曲名/歌词整列隐藏掉。
  const mini = miniIsActive();
  root.classList.toggle('compact-bare', !mini && !!(COMPACT_BARE_MQ && COMPACT_BARE_MQ.matches));
  root.classList.toggle('compact-ultra', !mini && !!(COMPACT_ULTRA_MQ && COMPACT_ULTRA_MQ.matches));
  scheduleColumnWidths();
}
if (COMPACT_BARE_MQ && COMPACT_BARE_MQ.addEventListener) COMPACT_BARE_MQ.addEventListener('change', syncCompactClasses);
if (COMPACT_ULTRA_MQ && COMPACT_ULTRA_MQ.addEventListener) COMPACT_ULTRA_MQ.addEventListener('change', syncCompactClasses);
syncCompactClasses();

// 为业务列表头挂上拖拽手柄，并应用当前列宽。
function setupColumnResize(table) {
  if (!table) return;
  const cols = Array.from(table.querySelectorAll('thead th[data-col-key]'));
  cols.forEach((th, i) => {
    // 最后一列没有右邻列可交换宽度 → 不加手柄。
    if (i === cols.length - 1) return;
    if (th.querySelector('.col-resizer')) return;
    th.classList.add('col-resizable');
    const handle = document.createElement('span');
    handle.className = 'col-resizer';
    handle.dataset.tip = t('player.drag_resize_col', { _fallback: '拖动调整列宽' });
    th.appendChild(handle);
    handle.addEventListener('mousedown', (e) => startColResize(e, table, cols, i));
  });
  applyColumnWidths(table);
}

// 开始拖拽列分隔线：该列变宽、右邻列等量变窄（总宽不变）。
// 拖拽过程按**像素**计算（与用户直觉一致：分隔线移动了多少像素），
// 松手时再换算成占比写回配置。
function startColResize(e, table, cols, idx) {
  const next = cols[idx + 1];
  if (!next) return;
  e.preventDefault();
  e.stopPropagation();
  const keys = cols.map((th) => th.dataset.colKey);
  const avail = tableAvailWidth(table);
  if (!avail) return;
  const startA = cols[idx].getBoundingClientRect().width;
  const startB = next.getBoundingClientRect().width;
  const totalPx = Math.round(startA + startB); // 两列宽度之和保持不变
  // 自适应像素下限：显示「导入时间」时可见列变多，窄列（音质/时长/文件大小）会被
  // 归一化压到 48px 以下，此时若两列都硬钳到 MIN_COL_PX=48，两列总额 < 96px 会让
  // 下面两条 clamp 互相覆盖、无论往哪拖都被钉死成固定值。下限取「不超过列对总宽
  // 一半再留 12px 余量」，保证这对列有可拖动空间；24px 是单元格左右内边距之和
  // （border-box 下不可再压缩），低于它浏览器会强制撑宽、把表格顶破，故以此为硬底。
  // 列对足够宽时下限仍等于 48px，原行为不变（见 demo B 组「艺人列 ≥48px」断言）。
  const pairMin = Math.min(MIN_COL_PX, Math.max(24, Math.floor(totalPx / 2) - 12));
  const startX = e.clientX;
  const handle = e.currentTarget;
  handle.classList.add('active');
  document.body.classList.add('col-resizing');
  colDragActive = true;

  const onMove = (ev) => {
    // 表格若在拖拽期间被重新渲染（表头元素已被替换），拖拽失效 → 直接放弃。
    if (!cols[idx].isConnected) return;
    let aPx = Math.round(startA + (ev.clientX - startX));
    let bPx = totalPx - aPx;
    // 任一列不得窄于自适应下限（受单元格内边距限制）；差额回推给对方。
    if (bPx < pairMin) { bPx = pairMin; aPx = totalPx - bPx; }
    if (aPx < pairMin) { aPx = pairMin; bPx = totalPx - aPx; }
    cols[idx].style.width = aPx + 'px';
    next.style.width = bPx + 'px';
  };
  const onUp = () => {
    document.removeEventListener('mousemove', onMove);
    document.removeEventListener('mouseup', onUp);
    handle.classList.remove('active');
    document.body.classList.remove('col-resizing');
    colDragActive = false;
    // 表头元素已被替换（表格重新渲染）→ 本次拖拽结果作废，不写回。
    if (!cols[idx].isConnected) return;
    // 像素 → 占比：**只**把本次拖拽的像素变化折算回被拖动的两列，其余列保持原值。
    // 不能按「各列实际渲染宽度 / 总渲染宽度」整体重算：窄窗口下浏览器会按单元格
    // 内边距给窄列施加最小宽度（MIN_COL_PX），渲染占比与配置占比并不一致，
    // 整体重算会把这些纯布局误差永久写进配置，甚至让没被拖动的列比例漂移。
    const finalA = cols[idx].getBoundingClientRect().width;
    const deltaPx = finalA - startA;
    const keyA = keys[idx], keyB = keys[idx + 1];
    const storedA = Number(state.columnWidths[keyA]) || 0;
    const storedB = Number(state.columnWidths[keyB]) || 0;
    const pair = storedA + storedB;
    const deltaPct = (deltaPx / (totalPx || 1)) * pair;
    // 两列之和保持 pair 不变 → 隐藏列份额不变 → 八列存储占比之和仍为 100。
    const nextA = Math.min(Math.max(storedA + deltaPct, MIN_COL_PCT), pair - MIN_COL_PCT);
    const nextB = pair - nextA;
    state.columnWidths[keyA] = Math.round(nextA * 100) / 100;
    state.columnWidths[keyB] = Math.round(nextB * 100) / 100;
    saveColumnWidths();
    renderColWidthUI();
  };
  document.addEventListener('mousemove', onMove);
  document.addEventListener('mouseup', onUp);
}

// 持久化列宽比例（只提交 column_widths，后端就地更新配置文件的 [ui] 段）。
async function saveColumnWidths() {
  // 先按后端同一套规则归一化，保证内存状态与落盘内容一致。
  normalizeStoredWidths();
  const { data } = await api('/api/ui-prefs', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ column_widths: state.columnWidths }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '保存列宽比例失败'); return; }
}

// 把八列占比归一化：单列低于下限 → 恢复默认；总和 ≠ 100 → 等比缩放到 100。
// 与后端 config::UiConfig::sanitize 规则一致，避免前后端比例不一致。
function normalizeStoredWidths() {
  ALL_COLUMN_KEYS.forEach((k) => {
    const v = Number(state.columnWidths[k]) || 0;
    if (!isFinite(v) || v < MIN_COL_PCT) state.columnWidths[k] = DEFAULT_COL_WIDTHS[k];
  });
  const sum = ALL_COLUMN_KEYS.reduce((a, k) => a + (Number(state.columnWidths[k]) || 0), 0);
  if (sum > 0 && Math.abs(sum - 100) > 0.01) {
    const scale = 100 / sum;
    ALL_COLUMN_KEYS.forEach((k) => {
      state.columnWidths[k] = Math.round((Number(state.columnWidths[k]) || 0) * scale * 100) / 100;
    });
  }
}

// 渲染后默认选中：保持当前选中的曲目（若仍在过滤后列表内），否则选中第一行。
// 保证打开主界面时默认选中第一首歌曲，列表高亮为首行；歌曲信息由悬停浮窗按需展示。
function autoSelectFirst() {
  const view = tracksView();
  const list = libraryTracks();
  if (!list.length) {
    state.current = null;
    state.viewSelection[view] = null;
    clearDetail();
    return;
  }
  // 只认当前表格所属视图自己的选中态，避免其它页面的选中串进来。
  const prev = state.viewSelection[view];
  let sel = null;
  if (prev && prev.track) {
    sel = list.find((t) => t.local_id === prev.track.local_id) || null;
  }
  if (!sel) sel = list[0];
  const tr = $('track-body').querySelector('tr[data-id="' + sel.local_id + '"]');
  if (!tr) return;
  // 仅当切换了选中对象时才重新拉取详情，避免搜索过滤时反复请求。
  if (!prev || !prev.track || prev.track.local_id !== sel.local_id) {
    selectTrack(sel, tr);
  } else {
    tr.classList.add('selected');
  }
}

// 当前表格无曲目 / 未选中时清空该视图的曲级选中态。
function clearDetail() {
  state.viewSelection[tracksView()] = null;
}

// 刷新按钮旁的统计：当前列表（已按搜索过滤）的歌曲数量。
function updateTrackCount() {
  $('track-count').textContent = `共 ${libraryTracks().length} 首`;
}

// v0.21.0：单击只维护选中高亮与上下文；歌曲元信息改由 hover / 键盘焦点浮窗
// 从内存 TrackView 直接读取，不再为详情栏发 /api/track/:id 请求。
function selectTrack(t, tr) {
  // v1.1.0：搜索页复用曲库表格，选中态归 library（与 tracksView/autoSelectFirst 同源）。
  const view = state.activeTab === 'search' ? 'library' : state.activeTab;
  document.querySelectorAll('.track-table tbody tr.selected')
    .forEach((r) => r.classList.remove('selected'));
  if (tr) tr.classList.add('selected');
  state.current = t;
  state.viewSelection[view] = { track: t };
}

// ==========================================================================
// 统一播放上下文（FR-16 ～ FR-18）
//
// 两类播放列表共用一套状态机：
//   * 有名播放列表 = DB 持久化的集合，播放时队列 = 列表全量（不受 n 影响）；
//   * 无名播放列表 = 播放瞬间由「触发播放的来源视图」推导出的 local_id[] 快照，
//     受 app 级 n 约束。播放是全局功能，不局限于播放列表页。
//
// 三条硬规则（防回归）：
//   1. 队列只快照 id 与显示摘要，**不引用** state.tracks 等来源数组
//      （搜索 / 扫描 / 导入 / 切 Tab 都不会改写正在播放的队列）。
//   2. n 只在「生成队列」这一处读取，绝不用于表格行数、DB 内容或导出内容。
//   3. 「仅选中、不播放」不切换队列；换来源播放一律重建当前队列。
// ==========================================================================

// ---------- v0.18.0 b 级：10 段图示均衡器（Web Audio，零 Rust 依赖）----------
const EQ_BANDS = [60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000];
const EQ_BAND_LABELS = ['60', '170', '310', '600', '1k', '3k', '6k', '12k', '14k', '16k'];
const EQ_PRESETS = {
  flat:      [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  pop:       [2, 3, 3, 1, 0, -1, -1, 1, 2, 2],
  rock:      [4, 3, 1, -1, -2, 1, 3, 4, 4, 3],
  jazz:      [3, 2, 1, 2, -1, -1, 0, 2, 3, 3],
  classical: [3, 2, 1, 0, -1, -1, 0, 2, 3, 3],
  electronic:[4, 3, 1, 0, -1, 1, 3, 4, 4, 3],
  vocal:     [-2, -1, 0, 2, 4, 4, 2, 0, -1, -2],
  bass:      [6, 5, 3, 1, 0, -1, -2, -2, -2, -2],
  treble:    [-2, -2, -1, 0, 1, 3, 5, 6, 6, 5],
};
const EQ_PRESET_LABELS = {
  flat: '平坦', pop: '流行', rock: '摇滚', jazz: '爵士', classical: '古典',
  electronic: '电子', vocal: '人声', bass: '低音增强', treble: '高音增强',
};
function eqDefaultState() {
  return { auto_by_genre: false, auto_analyze_features: true, feature_active: false, preset: 'flat', preamp: 0, gains: EQ_PRESETS.flat.slice() };
}
// v0.18.2：平坦即关闭，不再有独立启用开关。
function eqIsFlat() {
  const eq = state.eq || eqDefaultState();
  return (eq.gains || []).every((g) => Number(g) === 0) && Number(eq.preamp || 0) === 0;
}
function eqEnsureActive() {
  const nodes = ensureEqGraph();
  if (nodes && nodes.ctx.state === 'suspended') nodes.ctx.resume().catch(() => {});
  return nodes;
}

// 音频图懒建：createMediaElementSource 每个元素只能调用一次，换歌只改 audio.src。
let eqNodes = null;
let eqPointerBound = false;
function ensureEqGraph() {
  if (eqNodes) return eqNodes;
  const Ctor = window.AudioContext || window.webkitAudioContext;
  if (!Ctor || !audio) return null;
  try {
    const ctx = new Ctor();
    const src = ctx.createMediaElementSource(audio);
    const preamp = ctx.createGain();
    const filters = EQ_BANDS.map((freq, i) => {
      const f = ctx.createBiquadFilter();
      f.type = i === 0 ? 'lowshelf' : (i === EQ_BANDS.length - 1 ? 'highshelf' : 'peaking');
      f.frequency.value = freq;
      if (f.type === 'peaking') f.Q.value = 1.0;
      f.gain.value = 0;
      return f;
    });
    const out = ctx.createGain();
    out.gain.value = 1;
    src.connect(preamp);
    let tail = preamp;
    filters.forEach((f) => { tail.connect(f); tail = f; });
    tail.connect(out);
    out.connect(ctx.destination);
    eqNodes = { ctx, src, preamp, filters, out };
    if (!eqPointerBound) {
      eqPointerBound = true;
      window.addEventListener('pointerdown', () => {
        if (eqNodes && eqNodes.ctx.state === 'suspended') eqNodes.ctx.resume().catch(() => {});
      }, { once: true });
    }
    return eqNodes;
  } catch (e) {
    eqNodes = null;
    return null;
  }
}
function quantizeEqDb(v, min, max) {
  const n = Number(v);
  if (!Number.isFinite(n)) return 0;
  return Math.max(min, Math.min(max, Math.round(n * 2) / 2));
}
function quantizeEqGain(v) { return quantizeEqDb(v, -12, 12); }
function quantizePreamp(v) { return quantizeEqDb(v, -6, 6); }
function formatEqGain(v) {
  const n = quantizeEqGain(v);
  return (n > 0 ? '+' : '') + n;
}
function formatPreamp(v) {
  const n = quantizePreamp(v);
  return (n > 0 ? '+' : '') + n + ' dB';
}
function applyEqGains() {
  // 未建图时保持原生 <audio> 链路；已建图则平坦 = 全 0dB 恒等，无需开关。
  if (!eqNodes) return;
  const eq = state.eq || eqDefaultState();
  const now = eqNodes.ctx.currentTime || 0;
  eqNodes.filters.forEach((f, i) => {
    const g = quantizeEqGain((eq.gains || [])[i]);
    if (f.gain.setTargetAtTime) f.gain.setTargetAtTime(g, now, 0.01);
    else f.gain.value = g;
  });
  const pre = Math.pow(10, quantizePreamp(eq.preamp) / 20);
  if (eqNodes.preamp.gain.setTargetAtTime) eqNodes.preamp.gain.setTargetAtTime(pre, now, 0.01);
  else eqNodes.preamp.gain.value = pre;
}
function eqCurrentText() {
  if (!state.eq.auto_by_genre) return '';
  // v0.24.6：命中特征缓存即显示「音频特征」；未命中保持上一首曲线，显示「沿用上一曲」。
  // 曲风兜底文案（E2）已下线——智能均衡器不再按曲风猜曲线，只认音频特征。
  if (state.eq.feature_active) return '当前：音频特征（智能EQ）';
  return '当前：沿用上一曲（智能EQ）';
}
/// v0.24.7：查特征表；命中则写缓存并套用（带序号守卫防过期覆盖）。
/// 未命中不归零、不套曲风——第一声保持当前曲线；POST priority 插队补算后有限退避重试，
/// 后台算完即自动套用（修「开启后一直沿用上一曲、永不更新」）。
/// attempt=0 首次查表并插队；attempt>0 为重试，不再重复插队。
async function refreshEqFeatureForCurrentTrack(id, attempt) {
  if (!state.eq || !state.eq.auto_by_genre || !id) return;
  const n = Number(attempt) || 0;
  const pb = state.playback;
  const current = pb && pb.queue ? pb.queue[pb.index] : undefined;
  const req = ++state.eqFeatureReq;
  if (n === 0) state.eqFeatureLookupId = Number(id);  // v0.24.8：标记本曲查表在途，供 dedup
  const { data } = await api('/api/eq-features/' + encodeURIComponent(id)).catch(() => ({ data: null }));
  // 序号守卫 + 当前曲目校验，快速切歌时丢弃过期响应（举一反三歌词竞态 N18）。
  // 过期响应不碰 eqFeatureLookupId——仍由最新那次的在途/完成分支负责清理。
  if (req !== state.eqFeatureReq || current !== id || !state.eq.auto_by_genre) return;
  if (data && data.ok && Array.isArray(data.gains) && data.gains.length === EQ_BANDS.length) {
    const gains = data.gains.map((g) => quantizeEqGain(g));
    state.eqFeatureCache.set(Number(id), gains);
    state.eq.gains = gains;
    state.eq.feature_active = true;
    state.eqFeatureLookupId = null;
    if (!eqIsFlat()) eqEnsureActive();
    applyEqGains();
    renderEqUI();
    return;
  }
  // 缺特征静默等待——不归零、不沿用曲风、不重绘曲线，仅插队补算。
  if (n === 0) {
    await api('/api/eq-analysis/priority', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ local_id: Number(id) }),
    }).catch(() => {});
  }
  // v0.24.7：有限退避重试（1s / 2s / 4s），后台算完即自动套用；受同一序号守卫保护，
  // 切歌/关自动/切库会作废在途重试。
  // demo 可用 window.__EQ_RETRY_DELAYS__ 缩短等待以便端到端断言（真机保持 1/2/4s）。
  const delays = (typeof window !== 'undefined' && window.__EQ_RETRY_DELAYS__) || [1000, 2000, 4000];
  if (n < delays.length && req === state.eqFeatureReq) {
    const timer = setTimeout(() => {
      state.eqRetryTimers.delete(timer);
      if (req === state.eqFeatureReq) refreshEqFeatureForCurrentTrack(id, n + 1);
    }, delays[n]);
    state.eqRetryTimers.add(timer);
  } else if (req === state.eqFeatureReq) {
    // v0.24.8：重试耗尽仍缺特征，清掉在途标记，允许下次播放该曲时再查一次。
    state.eqFeatureLookupId = null;
  }
}
/// v0.24.6：应用当前曲目均衡器。缓存命中即同步套用（一次到位、无归零）；
/// 未命中则先发出异步查表（此时保持当前曲线），待特征回来再套。
function applyEqForCurrentTrack(id) {
  const eq = state.eq;
  if (!eq || !eq.auto_by_genre) return;
  const cached = id && state.eqFeatureCache.get(Number(id));
  if (cached && cached.length === EQ_BANDS.length) {
    // 缓存命中：同步套用，不经过归零 / 曲风兜底那一段。
    eq.gains = cached.slice();
    eq.feature_active = true;
    if (!eqIsFlat()) eqEnsureActive();
    applyEqGains();
    renderEqUI();
    return;
  }
  // 缓存未命中：静默保持当前曲线，仅发异步查表；不在此时归零。
  eq.feature_active = false;
  renderEqUI();
  // v0.24.8：dedup——playCurrent 与原生 play 事件都会为同曲调用本函数，
  // 已有在途查表则不重复 GET/POST，避免双查表。
  if (state.eqFeatureLookupId === Number(id)) return;
  refreshEqFeatureForCurrentTrack(id);
}

let eqSaveTimer = null;
// v0.21.32：eq-analysis-status 行与其 5s 轮询已删（UI 无处显示）；refreshEqAnalysisStatus
// 保留为空操作兼容旧调用点，后续可清。
async function refreshEqAnalysisStatus() { /* v0.21.32 已无状态行 */ }
function saveEqPrefs(immediate) {
  const eq = state.eq || eqDefaultState();
  const payload = {
    auto_by_genre: !!eq.auto_by_genre,
    // v0.21.32：auto_analyze_features 随「按曲风自动套用」派生（分析随套用）；
    // 配置键保留写入以兼容旧版本读回，UI 不再有独立开关。
    auto_analyze_features: eq.auto_by_genre ? (eq.auto_analyze_features !== false) : false,
    preset: EQ_PRESETS[eq.preset] ? eq.preset : 'flat',
    preamp: quantizePreamp(eq.preamp),
    gains: (eq.gains || []).slice(0, EQ_BANDS.length).map((g) => quantizeEqGain(g)),
  };
  if (eqSaveTimer) { clearTimeout(eqSaveTimer); eqSaveTimer = null; }
  if (immediate) {
    savePanePrefs({ eq: payload });
    if (typeof setHintOk === 'function') setHintOk('均衡器设置已保存');
    return;
  }
  eqSaveTimer = setTimeout(() => savePanePrefs({ eq: payload }), 150);
}
function renderEqValues() {
  // 设置页与快捷抽屉共用同一份状态，两处滑块 / 读数同步投射。
  [['eq-band-', 'eq-gain-'], ['eq-quick-band-', 'eq-quick-gain-']].forEach((pair) => {
    EQ_BANDS.forEach((_, i) => {
      const s = $(pair[0] + i);
      if (!s) return;
      const v = quantizeEqGain((state.eq.gains || [])[i]);
      s.value = String(v);
      const t = $(pair[1] + i + '-text');
      if (t) {
        t.textContent = formatEqGain(v);
        // v0.24.7：非 0 增益主色高亮，平坦保持次色，浮窗一眼看出曲线形状。
        t.classList.toggle('eq-gain-on', v !== 0);
      }
    });
  });
  const pre = $('eq-preamp');
  if (pre) {
    const v = quantizePreamp(state.eq.preamp);
    pre.value = String(v);
    const t = $('eq-preamp-value');
    if (t) t.textContent = formatPreamp(v);
  }
  const autoOn = !!state.eq.auto_by_genre;
  ['eq-preset', 'eq-quick-preset'].forEach((id) => {
    const el = $(id);
    if (el) { el.value = state.eq.preset || 'flat'; el.disabled = autoOn; }
  });
  // v0.22.15：自动开关回显投射到设置页 seg 与浮窗胶囊开关（同一 state，无 checkbox）。
  syncSpinSeg('eq-auto-seg', autoOn);
  syncEqQuickChip(autoOn);
  // v0.21.32：auto-analyze 勾选框（设置页 + 向导）已删除；分析随「按曲风自动套用」派生。
  ['eq-section', 'eq-quick'].forEach((id) => {
    const box = $(id);
    if (box) box.classList.toggle('eq-auto-on', autoOn);
  });
  // v0.18.13：浮窗互斥两态 —— 自动开显示回显、藏预设；自动关恢复预设、清回显。
  // v0.24.13：手动态胶囊恢复隐藏——v0.24.12 的「当前：<预设名>」与旁边预设下拉语义重复，用户要求去掉；
  // CSS 的 :not([hidden]) 守卫仍在（v0.24.12），隐藏时空胶囊不会露出，空壳 bug 不回归。
  const quickPreset = $('eq-quick-preset-row');
  const quickCurrent = $('eq-quick-current-genre');
  if (quickPreset) quickPreset.hidden = autoOn;
  if (quickCurrent) {
    quickCurrent.hidden = !autoOn;
    if (autoOn) quickCurrent.textContent = eqCurrentText();
    else quickCurrent.textContent = '';
  }
  // v1.2.11：播放栏 EQ 按钮投射功能态——主色 = 自动套用开启；抽屉态另由浅 chip 底表达。
  const btnEqMode = $('btn-eq');
  if (btnEqMode) {
    btnEqMode.classList.toggle('eq-auto-on', autoOn);
    const label = autoOn ? '智能EQ（已开启）' : '智能均衡器';
    btnEqMode.dataset.tip = label;
    btnEqMode.setAttribute('aria-label', label);
  }
}
function eqBandHtml(prefix, i) {
  return '<div class="eq-band"><span class="eq-gain" id="' + prefix + 'gain-' + i + '-text">0</span>' +
    '<input class="eq-band-slider" id="' + prefix + 'band-' + i +
    '" type="range" min="-12" max="12" step="0.5" value="0" aria-label="' + EQ_BAND_LABELS[i] + ' Hz" />' +
    '<span class="eq-freq">' + EQ_BAND_LABELS[i] + '</span></div>';
}
/** v0.22.15：EQ 浮窗「自动套用」改小胶囊开关，与音质筛选同款选中态。 */
function syncEqQuickChip(on) {
  const b = $('eq-quick-auto');
  if (!b) return;
  b.classList.toggle('active', !!on);
  b.setAttribute('aria-pressed', String(!!on));
}

function setEqAuto(on, doSave, focusPreset) {
  state.eq.auto_by_genre = !!on;
  // v0.24.7：关闭智能EQ 时作废在途查表/退避重试，避免关掉后仍被后台结果改写曲线。
  if (!on) {
    state.eqRetryTimers.forEach(clearTimeout); state.eqRetryTimers.clear();
    state.eqFeatureReq++;
    state.eqFeatureLookupId = null;
  }
  syncEqQuickChip(!!on);
  syncSpinSeg('eq-auto-seg', !!on);   // v0.21.39：seg 直持状态，state 即权威回显
  if (on) {
    const pb = state.playback;
    const currentId = pb && pb.queue ? pb.queue[pb.index] : undefined;
    applyEqForCurrentTrack(currentId);
  }
  // v0.18.6：取消自动也必须重绘，否则两处预设的 disabled / eq-auto-on 会残留。
  renderEqUI();
  // v0.24.14：仅「点浮窗智能EQ 胶囊主动关闭」时把焦点移到预设下拉条（蓝边 focus 态，方便直接选预设）；
  // 拖滑块 / 选预设 / 重置等被动退出不传此参数，避免抢走正在操作的焦点。
  if (focusPreset && !on) {
    const preset = $('eq-quick-preset');
    // 延迟到 click 默认行为之后，避免按钮点击的焦点处理把焦点抢回。
    if (preset) setTimeout(() => preset.focus(), 0);
  }
  if (doSave !== false) saveEqPrefs();
}
function setEqBand(i, value) {
  state.eq.gains[i] = Number(value) || 0;
  // E3：手动拖动即退出自动模式，保留当前曲线，无隐藏覆盖态。
  setEqAuto(false, false);
  if (!eqIsFlat()) eqEnsureActive();
  applyEqGains();
  renderEqUI();
  saveEqPrefs();
}
function setEqPreset(p, immediate) {
  if (!EQ_PRESETS[p]) return;
  state.eq.preset = p;
  state.eq.gains = EQ_PRESETS[p].slice();
  setEqAuto(false, false);
  if (!eqIsFlat()) eqEnsureActive();
  applyEqGains();
  renderEqUI();
  saveEqPrefs(!!immediate);
}
function resetEqFlat() {
  state.eq.preset = 'flat';
  state.eq.gains = EQ_PRESETS.flat.slice();
  state.eq.preamp = 0;
  setEqAuto(false, false);
  applyEqGains();
  renderEqUI();
  saveEqPrefs(true);
}
// v0.18.10：四个浮层统一互斥——打开任一浮层前关掉其余三个。
// 同步 hidden / 按钮 is-active / 全屏层会话态，避免关掉全屏后露出底层抽屉。
const FLOATING_PANELS = [
  ['now-view', 'btn-now-view', 'nowViewOpen'],
  ['lyrics-drawer', 'btn-lyrics', null],
  ['eq-quick', 'btn-eq', null],
  ['queue-drawer', 'btn-queue', null],
];
function closeFloatingPanels(exceptId) {
  FLOATING_PANELS.forEach(([boxId, btnId, flag]) => {
    if (boxId === exceptId) return;
    const box = $(boxId);
    if (box) box.hidden = true;
    const btn = $(btnId);
    if (btn) btn.classList.remove('is-active');
    if (flag) state[flag] = false;
  });
}
// v0.24.17：浮层互斥扩大到切界面自动关闭——界面身份 sig 变化即收起四个浮层。
// sig = 一级 tab + 详情 key（navKey）+ 专辑墙 picked 二级态；不含滚动位置（仅滚动视为同界面）。
// 同一详情页刷新（同 id/name 重载）sig 不变 → 不关；回放期间各挂点跳过，由 goNavTo 的 finally 统一收口。
function viewSig() {
  return state.activeTab + '|' + navKey() + '|' + (navPicked() ? 'p' : '');
}
let lastViewSig = viewSig();
function closeFloatingOnViewChange() {
  const sig = viewSig();
  if (sig === lastViewSig) return;
  lastViewSig = sig;
  closeFloatingPanels();
}
function renderEqUI() {
  [['eq-bands', 'eq-'], ['eq-quick-bands', 'eq-quick-']].forEach((pair) => {
    const box = $(pair[0]);
    if (box && !box.querySelector('.eq-band')) {
      box.insertAdjacentHTML('beforeend', EQ_BANDS.map((_, i) => eqBandHtml(pair[1], i)).join(''));
      EQ_BANDS.forEach((_, i) => {
        const s = $(pair[1] + 'band-' + i);
        if (s) s.addEventListener('input', () => setEqBand(i, s.value));
      });
    }
  });
  // v0.18.13：设置页是全局偏好，不展示随单曲变化的自动套用回显；浮窗回显由 renderEqValues 投射。
  renderEqValues();
}
function setupEq() {
  const options = Object.keys(EQ_PRESETS).map((k) =>
    '<option value="' + k + '">' + EQ_PRESET_LABELS[k] + '</option>').join('');
  ['eq-preset', 'eq-quick-preset'].forEach((id) => {
    const el = $(id);
    if (el && !el.children.length) el.innerHTML = options;
  });
  renderEqUI();
  // v0.22.15：设置页 seg 与浮窗胶囊共用 setEqAuto（state 为唯一真相）。
  bindSpinSeg('eq-auto-seg', (on) => setEqAuto(on));
  const eqQuickAutoBox = $('eq-quick-auto');
  // v0.24.14：点胶囊关闭智能EQ 时把焦点移到预设下拉条；开启时不需要（下拉会被禁用）。
  // 注意 focusPreset 传「本次是否关闭」=点击前的开启态，不能用 !auto（那是目标态，关闭时为 false）。
  if (eqQuickAutoBox) eqQuickAutoBox.addEventListener('click', () => {
    const turningOff = !!state.eq.auto_by_genre;
    setEqAuto(!turningOff, true, turningOff);
  });
  ['eq-preset', 'eq-quick-preset'].forEach((id) => {
    const el = $(id);
    if (el) el.addEventListener('change', () => setEqPreset(el.value));
  });
  const pre = $('eq-preamp');
  if (pre) {
    pre.addEventListener('input', () => {
      state.eq.preamp = quantizePreamp(pre.value);
      if (!eqIsFlat()) eqEnsureActive();
      renderEqValues();
      applyEqGains();
      saveEqPrefs();
    });
  }
  // v0.20.1：「应用」按钮删除——滑块 input 已实时 applyEqGains + saveEqPrefs，无冗余请求。
  // v0.21.32：「重置」按钮删除（预设选平坦即重置）、「重新分析」按钮删除（改歌曲右键
  // 「重建歌曲特征」单曲入口）、「允许后台自动分析」开关删除（分析随「按曲风自动套用」）。
  const btnEq = $('btn-eq'), box = $('eq-quick');
  if (btnEq && box) {
    btnEq.addEventListener('click', () => {
      const opening = box.hidden;
      if (opening) closeFloatingPanels('eq-quick');
      box.hidden = !opening;
      btnEq.classList.toggle('is-active', opening);
      if (opening) renderEqUI();
    });
  }
}

// v0.18.8：播放模式四态互斥，单按钮循环切换；替代旧 shuffle/repeat 两个正交布尔。
const PLAY_MODES = ['sequential', 'loop-all', 'loop-one', 'shuffle'];
const MODE_META = {
  'sequential': { label: '顺序播放', hint: '顺序播放：到末尾停止' },
  'loop-all':   { label: '列表循环', hint: '列表循环：播完回到第一首' },
  'loop-one':   { label: '单曲循环', hint: '单曲循环：重复播放当前曲目' },
  'shuffle':    { label: '随机播放', hint: '随机播放：每轮结束重新洗牌' },
};

function freshPlayback() {
  return {
    queue: [],            // 实际播放顺序（洗牌后可能不同于界面顺序）
    originalQueue: [],    // 生成时的界面顺序快照（离开随机时还原）
    meta: {},             // local_id → { name, artist } 显示摘要（副本，非引用）
    index: -1,
    source: '',
    title: '',
    named: false,         // true = 有名播放列表
    n: null,              // 生成队列时的 n；改 n 只影响下次生成
    mode: 'sequential',   // sequential / loop-all / loop-one / shuffle
  };
}

// state 的队列字段（放在 state 初始化之后补齐，避免打乱既有初始化结构）。
state.playback = freshPlayback();
// 队列面板当前页（仅运行态，不落 playstate；0 起）。
state.queuePage = 0;

// #32：曲库表格由 library / favorites 两个一级视图共用（无二级栏）。
// tracksView() 决定选中态归属，libraryTracks() 决定渲染哪一组。
function tracksView() {
  return state.activeTab === 'favorites' ? 'favorites' : 'library';
}

function libraryTracks() {
  return (state.activeTab === 'favorites' ? state.favoriteTracks : state.tracks) || [];
}

function sourceTracks(view) {
  // v0.17.7：队列来源自动跳过不可访问曲目（避免"播放全部"塞满失效 id 反复 404）。
  // 例外：单独双击失效曲目走 playTrackToggleIfCurrent 的 verify 恢复入口，恢复后 t.unavailable
  // 已被清为 false，故此处过滤不影响恢复播放。
  const skipUnavailable = (arr) => (arr || []).filter((t) => !t.unavailable);
  if (view === 'favorites') return skipUnavailable(state.favoriteTracks);
  if (view === 'library' || view === 'search') return skipUnavailable(state.tracks);
  if (view === 'playlists') return skipUnavailable(state.playlistTracks);
  if (view === 'albums') return skipUnavailable(state.albumTracks);
  if (view === 'artists') return skipUnavailable(state.artistTracks);
  // v0.12.7：曲源页三级曲目（按 source_kind 归属查询所得），供队列 / 双击播放使用。
  if (view === 'sources') return skipUnavailable(state.sourceTracks);
  return [];
}

// 「可视段」= 屏幕上实际可见的行；播放瞬间冻结成 [start, end)，播放过程中不再读 DOM。
function visibleRange(view, total) {
  if (!total) return [0, 0];
  const box = $(VIEW_BOX[view]);
  const table = box && box.querySelector('table.track-table');
  if (!table) return [0, Math.min(total, 1)];
  const rows = Array.from(table.querySelectorAll('tbody tr[data-id]'));
  if (!rows.length) return [0, Math.min(total, 1)];
  const host = box.getBoundingClientRect();
  let start = -1;
  let end = -1;
  rows.forEach((tr, i) => {
    const r = tr.getBoundingClientRect();
    if (r.bottom > host.top + 1 && r.top < host.bottom - 1) {
      if (start < 0) start = i;
      end = i + 1;
    }
  });
  if (start < 0) return [0, Math.min(total, 1)];
  return [Math.min(start, total - 1), Math.min(end, total)];
}

// FR-17 队列构造：可视段第一项为队首 → 向后最多 n 首 → 尾部不足从紧邻 V 之前连续段前补。
// 总数不足就不足（搜索过滤态不跨过滤补）；|V| > n 时以当前曲为锚在 V 内截连续 n 首。
function buildQueue(view, clickedId, named) {
  const src = sourceTracks(view);
  const ids = src.map((t) => Number(t.local_id)).filter((n) => n > 0);
  if (!ids.length) return null;
  if (named) return { queue: ids.slice(), n: null };  // 有名列表：全量，n 不生效

  const n = autoPlaylistLimit();                     // n 的唯一消费点
  if (!n) return { queue: ids.slice(), n: null };    // 0 = 无限制：与有名列表同路径取全量
  const [vs, ve] = visibleRange(view, ids.length);
  const clickedIdx = ids.indexOf(clickedId);
  let from;
  let to;
  const vLen = ve - vs;
  if (vLen > n) {
    from = Math.max(vs, Math.min(clickedIdx - Math.floor(n / 2), ve - n));
    from = Math.min(Math.max(from, vs), Math.max(vs, ve - n));
    to = Math.min(from + n, ids.length);
  } else {
    from = vs;
    to = Math.min(from + n, ids.length);
  }
  // 尾部不足 → 从紧邻 V 之前的连续段前补（Q2.A），队列始终是 src 的连续区间。
  if (to - from < n && from > 0) {
    from = Math.max(0, from - (n - (to - from)));
  }
  // 兜底：确保被点击的曲一定在队列内（Q1 的根本要求）。
  if (clickedIdx >= 0 && (clickedIdx < from || clickedIdx >= to)) {
    from = Math.max(0, Math.min(clickedIdx, Math.max(0, ids.length - n)));
    to = Math.min(from + n, ids.length);
  }
  return { queue: ids.slice(from, to), n: n };
}

function queueTitle(view, named) {
  // #32：收藏是第 5 个一级视图，队列标题与曲库区分。
  if (view === 'favorites') return '喜爱';
  if (view === 'search') return '搜索结果';
  // FR-23：智能三视图（全部曲库 / 专辑 / 歌手）标题直接用维度名；
  // 有名播放列表仍属手工维护列表，标题不变。
  if (view === 'playlists' && state.currentPlaylist) {
    return '播放列表：' + state.currentPlaylist.name;
  }
  if (view === 'albums') {
    return '专辑：' + (state.currentAlbum ? state.currentAlbum.name : '未知专辑');
  }
  if (view === 'artists') {
    return '艺人：' + (state.currentArtist ? state.currentArtist.name : '未知艺人');
  }
  // v0.12.7：曲源页按归属形成的分组，队列标题带上曲源名。
  if (view === 'sources') {
    return '曲源：' + (state.currentSource ? state.currentSource.name
      : t('sources.local_library', { _fallback: '本地曲库' }));
  }
  return named ? '播放列表' : '全部';
}

// 洗牌一次并固定顺序（S2）：整个队列 Fisher-Yates，随后把当前曲重新定位。
// 「上一首」按洗牌后的播放顺序回退，不再随机一次（S3）。
function applyShuffle() {
  const pb = state.playback;
  if (pb.queue.length < 2) return;
  const cur = pb.queue[pb.index];
  for (let i = pb.queue.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const tmp = pb.queue[i];
    pb.queue[i] = pb.queue[j];
    pb.queue[j] = tmp;
  }
  pb.index = Math.max(0, pb.queue.indexOf(cur));
}

// v0.18.8：随机播完一轮后重新洗牌并从第一首播。
// 与 applyShuffle 不同：applyShuffle 保持当前曲位置（切入随机时用），本函数强制 index=0。
function reshuffleFromStart() {
  const pb = state.playback;
  if (pb.queue.length < 2) { pb.index = 0; return; }
  for (let i = pb.queue.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const tmp = pb.queue[i];
    pb.queue[i] = pb.queue[j];
    pb.queue[j] = tmp;
  }
  pb.index = 0;
}

function restoreOriginalOrder() {
  const pb = state.playback;
  if (!pb.originalQueue.length) return;
  const cur = pb.queue[pb.index];
  pb.queue = pb.originalQueue.slice();
  pb.index = Math.max(0, pb.queue.indexOf(cur));
}

// v1.2.12：随机模式「换一批」——保留当前播放曲不打断，从来源视图重抽其余 n-1 首，
// 当前曲置于队首（index=0），不重设 audio.src（声音 / 进度 / 歌词 / EQ 全连续）。
function regenerateShuffleBatch() {
  const pb = state.playback;
  if (pb.mode !== 'shuffle') return;
  const curId = pb.queue[pb.index];
  if (!curId) { setHint('当前没有正在播放的歌曲'); return; }
  const n = pb.n || pb.queue.length;   // 无名列表用生成时的 n；有名 / 全量列表保持原队列长度
  // v1.7.8：有名列表插播后转为无名（source 仍为 playlists），此时候选池改取队列自身，
  // 避免从 state.playlistTracks（可能是另一份歌单）抽曲或重复引入已被替换的成员。
  const poolIds = (!pb.named && pb.source === 'playlists')
    ? pb.queue.slice()
    : sourceTracks(pb.source || state.activeTab).map((t) => Number(t.local_id));
  const pool = poolIds.filter((id) => Number(id) > 0 && Number(id) !== Number(curId));
  for (let i = pool.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const tmp = pool[i]; pool[i] = pool[j]; pool[j] = tmp;
  }
  const ids = [curId, ...pool.slice(0, Math.max(0, n - 1))];
  const have = new Set(ids);
  for (const id of pb.queue) {
    if (ids.length >= n) break;
    if (!have.has(id)) { ids.push(id); have.add(id); }
  }
  pb.queue = ids;
  pb.originalQueue = ids.slice();      // 界面顺序快照同步：切出随机时按新一批还原
  pb.index = 0;
  ids.forEach((id) => ensureQueueMeta(pb, id, pb.source || state.activeTab));
  renderQueueUI();
  savePlaystate();
  setHintOk('已换一批，当前歌曲继续播放');
}

// v1.2.12：队列为空时播放键兜底——优先光标所在歌曲，否则当前视图首曲。
function playFromSelectionOrFirst() {
  const view = state.activeTab;
  const key = view === 'search' ? 'library' : view;
  const sel = state.viewSelection[key] && state.viewSelection[key].track;
  const cur = sel && Number(sel.local_id) > 0 && !sel.unavailable ? sel : null;
  const t = cur || sourceTracks(view).find((x) => Number(x.local_id) > 0) || null;
  if (!t) { setHint('当前没有可播放的歌曲'); return; }
  playTrack(t, view);
}

// 播放入口：所有来源（曲库 / 播放列表 / 专辑 / 歌手）都走这里重建上下文。
function startPlayback(t, view, opts) {
  const v = view || state.activeTab;
  if (!t || !Number(t.local_id)) return;
  const named = (v === 'playlists' && !!state.currentPlaylist);
  // FR-24 T1：双击二级列表整组播放是**独立新入口**，队列 = 来源视图当前全集。
  // 单曲双击 / 右键播放仍完全由 buildQueue() 决定（n / 视口段 V / 点击曲锚点），算法一行不改。
  const built = (opts && opts.fullGroup)
    ? { queue: sourceTracks(v).map((x) => Number(x.local_id)).filter((n) => n > 0), n: null }
    : buildQueue(v, Number(t.local_id), named);
  if (!built || !built.queue.length) { setHint('当前列表没有可播放的歌曲'); return; }

  // 只快照显示摘要，不引用来源数组（搜索 / 扫描 / 导入不会改写队列）。
  const meta = {};
  sourceTracks(v).forEach((x) => {
    const id = Number(x.local_id);
    if (id > 0) meta[id] = { name: x.name || '', artist: x.artist || '', genre: x.genre || '' };
  });
  const pb = freshPlayback();
  pb.mode = state.playback.mode;   // 模式是全局偏好，跨队列保留
  pb.originalQueue = built.queue.slice();
  pb.queue = built.queue.slice();
  pb.meta = meta;
  pb.source = v;
  pb.named = named;
  pb.n = built.n;
  pb.title = queueTitle(v, named);
  pb.index = Math.max(0, pb.queue.indexOf(Number(t.local_id)));
  state.playback = pb;
  state.queuePage = 0;
  if (pb.mode === 'shuffle') {
    applyShuffle(); // 保持当前曲位置：单曲双击 / 右键播放语义不变
    // v0.25.7：整组播放每次重新随机起播曲。applyShuffle 只重排队列、不换当前曲，
    // 所以仅 fullGroup 入口在洗牌后随机落点；下一曲自动推进仍走 reshuffleFromStart。
    if (opts && opts.fullGroup && pb.queue.length > 1) {
      pb.index = Math.floor(Math.random() * pb.queue.length);
    }
  }
  renderQueueUI();
  // v1.0.12：新队列已提交，解除「不滚标记」——后续定位（含 playCurrent 换 src 后的
  // 定位）正常滚动到新曲；同时兜底 src 未变（首曲恰为旧曲）时标记不会残留。
  locateScrollHoldSrc = null;
  // v1.0.2：noLocate 由双击歌曲行传入，避免切歌定位造成额外滚动/抖动。
  playCurrent(opts);
}

// v1.7.8：插播后的队列长度上限——跟随当前设置 autoPlaylistLimit()（0=无限制档亦受 5000 硬顶），
// 有名转无名时以插播前长度 baseLen 保底，绝不腰斩原列表；超限从 queue 末位删并同步删 originalQueue。
// 弱提示仅在真正删掉行末曲目时给出（setHint 自动消失，不打断）。
function enforceQueueLimit(pb, baseLen) {
  const n = autoPlaylistLimit();
  const cap = n > 0 ? Math.min(QUEUE_HARD_MAX, Math.max(n, baseLen)) : QUEUE_HARD_MAX;
  while (pb.queue.length > cap) {
    const tail = pb.queue[pb.queue.length - 1];
    // 防御：删尾目标恰为当前曲时跳过（避免极端边界顶掉「刚才的歌」）。
    if (Number(tail) === Number(pb.queue[pb.index])) break;
    pb.queue.pop();
    const oi = pb.originalQueue.indexOf(tail);
    if (oi >= 0) pb.originalQueue.splice(oi, 1);
    const m = pb.meta && pb.meta[tail];
    setHint(`已达上限 ${cap} 首，已移除列表末尾「${(m && m.name) || ('#' + tail)}」`);
  }
  pb.index = Math.max(0, Math.min(pb.index, pb.queue.length - 1));
}

// v1.7.8：队列面板固定分页——跳到指定下标所在页（插播 / 新队列起播用；自动推进切歌不调用）。
function queueJumpToIndex(idx) {
  const total = state.playback.queue.length;
  state.queuePage = total <= QUEUE_PAGE_SIZE ? 0 : Math.floor(Math.max(0, idx) / QUEUE_PAGE_SIZE);
}

// v1.7.8：单曲播放 = 插到当前播放曲之前并立即播放（播完自然接回原当前曲）。
// 全局覆盖 playTrack 的全部调用点；整组播放仍走 startPlayback(fullGroup: true) 重建队列。
function insertAndPlay(t, view, opts) {
  const v = view || state.activeTab;
  const id = Number(t && t.local_id);
  if (!id || id <= 0) return;
  const pb = state.playback;
  const curId = pb.queue.length ? pb.queue[pb.index] : null;

  // ① 尚无队列：按来源视图建立一份上下文（此时无原队列可保留），从被点曲起播。
  if (!curId) {
    const named = (v === 'playlists' && !!state.currentPlaylist);
    const built = buildQueue(v, id, named);
    const ids = built && built.queue.length ? built.queue.slice() : [id];
    if (ids.indexOf(id) < 0) ids.push(id);
    const fresh = freshPlayback();
    fresh.mode = pb.mode;
    fresh.originalQueue = ids.slice();
    fresh.queue = ids.slice();
    fresh.named = named;
    fresh.n = built ? built.n : autoPlaylistLimit();
    fresh.source = v;
    fresh.title = queueTitle(v, named);
    fresh.index = Math.max(0, fresh.queue.indexOf(id));
    ids.forEach((k) => ensureQueueMeta(fresh, k, v));
    state.playback = fresh;
    if (fresh.mode === 'shuffle') applyShuffle();
    queueJumpToIndex(fresh.index);
    renderQueueUI();
    locateScrollHoldSrc = null;
    playCurrent(opts);
    return;
  }

  // ② 已有队列：插到当前曲之前并立即播。queue / originalQueue 各自定位，
  // 规避随机模式下下标错位；重复曲先去旧位再前移。
  const baseLen = pb.queue.length;
  const pos = pb.queue.indexOf(id);
  if (pos >= 0) pb.queue.splice(pos, 1);
  const curIdx = Math.max(0, pb.queue.indexOf(curId));
  pb.queue.splice(curIdx, 0, id);
  const oPos = pb.originalQueue.indexOf(id);
  if (oPos >= 0) pb.originalQueue.splice(oPos, 1);
  const oCur = Math.max(0, pb.originalQueue.indexOf(curId));
  pb.originalQueue.splice(oCur, 0, id);
  ensureQueueMeta(pb, id, v);
  pb.index = Math.max(0, pb.queue.indexOf(id));
  // 有名播放列表一旦插播即转为无名临时上下文；DB 中原有名歌单不动。
  if (pb.named) {
    pb.named = false;
    pb.title = '播放列表';
  }
  enforceQueueLimit(pb, baseLen);
  queueJumpToIndex(pb.index);
  renderQueueUI();
  locateScrollHoldSrc = null;
  playCurrent(opts);
}

// 兼容既有调用点：双击歌曲行 / 右键菜单「播放」都使用指定视图（或当前活动视图）作为队列来源。
// 列表内不再渲染 ▶ 按钮（用户要求）；播放入口统一为双击与右键菜单。
function playTrack(t, view, opts) {
  insertAndPlay(t, view || state.activeTab, opts);
}

// 双击列表歌曲：若双击的正是当前曲目（♪ 标记同源），则切换暂停/继续而非从头重播。
// v0.17.7：不可访问（⚠）曲目双击先做单点复核，恢复则清标并播放；失败保持标记 + 提示。
// v1.0.2：opts.noLocate 透传，双击播放不滚动定位。
async function playTrackToggleIfCurrent(t, view, opts) {
  if (t && t.unavailable) {
    const id = Number(t.local_id);
    const { ok, data } = await api('/api/tracks/' + id + '/verify', { method: 'POST' });
    if (!ok || !data || !data.accessible) {
      setHint('文件仍不可访问，未播放');
      return;
    }
    t.unavailable = false;
    state.unavailableCount = Math.max(0, (Number(state.unavailableCount) || 1) - 1);
    syncUnavailableFilterVisibility();
    // 同步所有内存视图里该曲的不可用状态，否则 sourceTracks() 过滤会把刚恢复的曲排除，
    // 导致双击恢复后 buildQueue 找不到锚点。
    ['tracks', 'playlistTracks', 'albumTracks', 'artistTracks', 'favoriteTracks', 'sourceTracks'].forEach((k) => {
      (state[k] || []).forEach((x) => { if (Number(x.local_id) === id) x.unavailable = false; });
    });
    // 增量更新所有视图的 ⚠ 标记（清掉该 id），不整表重建。
    document.querySelectorAll('.track-table .name-cell').forEach((cell) => {
      if (String(cell.dataset.localId) === String(id)) {
        cell.dataset.unavailable = 'false';
        const w = cell.querySelector('.unavailable-mark');
        if (w) w.remove();
      }
    });
    setHint('文件已恢复访问');
  }
  if (isPlayingTrack(t)) {
    window.kqkCommand('toggle-play');
    // v1.0.3：双击播放不滚动，但仍给当前行一次性高亮反馈。
    if (opts && opts.noLocate) locateCurrentTrack(false, true);
    return;
  }
  playTrack(t, view, opts);
  if (opts && opts.noLocate) locateCurrentTrack(false, true);
}

// v0.14.10：播放栏左列统一渲染——第一行曲名（播放时含艺人），第二行当前歌词行。
// v0.19.8：首行包 .np-title，超宽才复制一份做跑马灯；短文本保持静态、不复制不动画。
// 抽成函数供 playCurrent / clearQueue / restorePlaystate 复用，避免各处 textContent 覆盖
// 把第二行歌词节点一起抹掉；第二行文本由 syncLyrics() 随进度维护。
const NP_MARQUEE_GAP = 24;
const NP_MARQUEE_SPEED = 40;      // px/s（常态）
const NP_MARQUEE_SLOW_SPEED = 20; // px/s（减少动效：仍滚动，只是更慢）
const NP_MARQUEE_MIN_MS = 8000;
let npMarqueeSeq = 0;
// v1.2.3：精简态歌名只滚一次后接歌词带；短歌名（无动画）直接进歌词阶段。
let miniLyricDone = false;
function hasTimedLyrics() {
  const L = state.lyrics;
  return !!(L && L.timed && L.lines && L.lines.length);
}
function miniIsActive() {
  return document.documentElement.classList.contains('mini-player');
}
function resetMiniLyricPhase() {
  miniLyricDone = false;
  const np = $('now-playing');
  if (np) np.classList.remove('np-lyric-phase');
}
function enterMiniLyricPhase() {
  if (!miniIsActive()) return;
  const np = $('now-playing');
  if (!np) return;
  miniLyricDone = true;
  if (!hasTimedLyrics()) {
    np.classList.remove('is-marquee'); // 无歌词：滚完保持静态歌名，不回卷也不卡在动画尾。
    return;
  }
  np.classList.add('np-lyric-phase');
}
function updateMiniCoverTitle() {
  const cover = $('np-cover');
  if (!cover) return;
  if (!miniIsActive()) {
    cover.dataset.tip = '双击在列表中定位这首歌';
    return;
  }
  const pb = state.playback || {};
  const id = pb.queue ? pb.queue[pb.index] : undefined;
  const meta = (id !== undefined && pb.meta) ? (pb.meta[id] || {}) : {};
  // v1.6.14：封面提示只取播放曲自身的 meta / 视图数据，不借选中态 state.current。
  const t = nowViewTrack(id) || {};
  const parts = [meta.name || t.name || '未在播放', meta.artist || t.artist || '', meta.album || t.album || '']
    .filter((v) => v && String(v).trim());
  cover.dataset.tip = parts.join(' · ');
}
// v1.1.10：播放栏歌词改「连续滚动带」——句子首尾相接一直流，滚动位置由播放绝对时间算出，
// 换句不中断不回卷；DOM 只渲染可视窗口附近几句（歌词数据全量在内存）。曲名跑马灯保持原口径不动。
const NP_LYRIC_GAP = 36; // 句间距（px），给相邻句子留呼吸。
let npLyricRaf = 0;
let npLyricTrack = null;
let npLyricMeasure = null;
let npLyricWidths = [];
let npLyricAcc = [];
let npLyricDurs = [];
let npLyricWin = [-1, -1];
let npLyricCurIdx = -1;

/** 重建副本并按实测宽度投射跑马灯；每次调用先清旧态，切曲 / resize 都走这里。
 *  v0.19.10：减少动效不再禁用跑马灯（用户明确要求超宽即滚），只把速度减半。 */
function setupNowPlayingMarquee(attempt) {
  const seq = ++npMarqueeSeq;
  const n = Number(attempt) || 0;
  const np = $('now-playing');
  // v1.4.6：极限紧凑态隐藏了 .player-info，避免对隐藏元素空转重试。
  if (!np || !np.offsetParent) return;
  // 精简态已切到歌词阶段：不再重建标题动画，避免 resize 把接力重置。
  if (miniLyricDone && miniIsActive()) {
    np.classList.remove('is-marquee');
    return;
  }
  const title = np.querySelector('.np-title');
  if (!title) return;
  np.classList.remove('is-marquee');
  title.style.removeProperty('--marquee-shift');
  title.style.removeProperty('--marquee-duration');
  Array.from(title.children).forEach((child) => {
    if (child.classList.contains('np-title-copy')) child.remove();
  });
  const full = Math.ceil(title.scrollWidth);
  // v1.1.4：心形已移出信息区到右侧工具组，标题可用宽度回归 np.clientWidth（不再扣减）。
  const avail = np.clientWidth;
  // 启动早期布局未就绪（宽 0）时最多重测 3 次，避免一次测不到就永久不滚。
  if ((!full || !avail) && n < 3) {
    setTimeout(() => { if (seq === npMarqueeSeq) setupNowPlayingMarquee(n + 1); }, 150);
    return;
  }
  if (!full || !avail || full <= avail + 1) {
    if (miniIsActive()) enterMiniLyricPhase(); // 短歌名无需滚动，直接进入歌词阶段。
    return;
  }
  const copy = document.createElement('span');
  copy.className = 'np-title-copy';
  copy.setAttribute('aria-hidden', 'true');
  copy.textContent = title.textContent;
  title.appendChild(copy);
  const shift = full + NP_MARQUEE_GAP;
  const reduced = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  const speed = reduced ? NP_MARQUEE_SLOW_SPEED : NP_MARQUEE_SPEED;
  title.style.setProperty('--marquee-shift', shift + 'px');
  title.style.setProperty('--marquee-duration',
    Math.max(NP_MARQUEE_MIN_MS, Math.round(shift / speed * 1000)) + 'ms');
  np.classList.add('is-marquee');
}

let npMarqueeResizeTimer = null;
let lastPlayerMarqueeSize = null;
function playerMarqueeSizeKey() {
  const np = $('now-playing');
  if (!np) return '';
  return np.clientWidth + 'x' + Math.round(np.getBoundingClientRect().height);
}
window.addEventListener('resize', () => {
  clearTimeout(npMarqueeResizeTimer);
  npMarqueeResizeTimer = setTimeout(() => {
    const sizeKey = playerMarqueeSizeKey();
    // 播放栏尺寸被 80/64px 夹住后继续调整不重建；尺寸真变才在动画暂停期重算一次。
    if (lastPlayerMarqueeSize !== null && sizeKey === lastPlayerMarqueeSize) return;
    lastPlayerMarqueeSize = sizeKey;
    setupNowPlayingMarquee();
    // 歌词带的每句渲染宽度与播放时长无关，resize 只影响可视窗口，重锚一帧即可（不重新测量）。
    // v1.4.6：从极限紧凑态恢复宽度时，此前因隐藏而停掉的 rAF 需重新拉起。
    if (npLyricTrack) { npLyricTick(true); npLyricStart(); }
  }, 100);
});

// v1.1.10：歌词连续滚动带。歌词文本全量在 state.lyrics.lines（内存），这里只量每句渲染宽度、
// 算累计起点与每句时间窗；滚动位置 = f(播放绝对时间)，句内线性推进、跨句天然连续，
// 拖进度条瞬跳、暂停冻结。DOM 只留可视窗口附近几句（绝对定位在累计起点），跨句才重建节点，
// 每帧只改一次 transform。曲名跑马灯（setupNowPlayingMarquee）口径不变。
function npLyricCalcDurs() {
  const L = state.lyrics;
  npLyricDurs = [];
  if (!L || !L.timed || !L.lines.length) return;
  const n = L.lines.length;
  for (let i = 0; i < n; i++) {
    const t0 = L.lines[i].t;
    let t1 = i + 1 < n ? L.lines[i + 1].t : NaN;
    if (!Number.isFinite(t1)) {
      t1 = Number.isFinite(audio.duration) && audio.duration > t0 ? audio.duration : t0 + 4;
    }
    npLyricDurs[i] = Math.max(0.2, t1 - t0);
  }
}

function npLyricMeasureWidths() {
  const L = state.lyrics;
  npLyricWidths = []; npLyricAcc = [];
  if (!L || !L.timed || !L.lines.length) return;
  const line = $('now-playing') && $('now-playing').querySelector('.np-lyric');
  if (!line) return;
  if (!npLyricMeasure || !npLyricMeasure.isConnected) {
    npLyricMeasure = document.createElement('span');
    npLyricMeasure.className = 'np-lyric-line';
    npLyricMeasure.setAttribute('aria-hidden', 'true');
    npLyricMeasure.style.cssText = 'position:absolute;visibility:hidden;left:-99999px;white-space:nowrap;';
    line.appendChild(npLyricMeasure);
  }
  let acc = 0;
  L.lines.forEach((l, i) => {
    npLyricMeasure.textContent = l.text || '\u00a0';
    const w = Math.max(1, Math.ceil(npLyricMeasure.scrollWidth));
    npLyricWidths[i] = w;
    npLyricAcc[i] = acc;
    acc += w + NP_LYRIC_GAP;
  });
  npLyricMeasure.textContent = ''; // 测量节点不参与 .np-lyric 的 textContent（hover/断言口径）。
  npLyricCalcDurs();
}

function npLyricScrollXAt(t) {
  const L = state.lyrics;
  if (!L || !npLyricWidths.length) return 0;
  let i = 0;
  for (let k = 0; k < L.lines.length; k++) {
    if (L.lines[k].t <= t + 0.05) i = k; else break;
  }
  const p = Math.max(0, Math.min(1, (t - L.lines[i].t) / (npLyricDurs[i] || 1)));
  return npLyricAcc[i] + p * (npLyricWidths[i] + NP_LYRIC_GAP);
}

function npLyricEnsureWindow(i0, i1, cur) {
  if (npLyricWin[0] === i0 && npLyricWin[1] === i1) {
    if (npLyricCurIdx === cur) return;
    npLyricTrack.querySelectorAll('.np-lyric-line').forEach((el) => {
      el.classList.toggle('is-current', Number(el.dataset.i) === cur);
    });
    npLyricCurIdx = cur;
    return;
  }
  const L = state.lyrics;
  const frag = document.createDocumentFragment();
  for (let i = i0; i <= i1; i++) {
    const s = document.createElement('span');
    s.className = 'np-lyric-line' + (i === cur ? ' is-current' : '');
    s.dataset.i = String(i);
    s.style.left = npLyricAcc[i] + 'px';
    s.textContent = L.lines[i].text || '\u00a0';
    frag.appendChild(s);
  }
  npLyricTrack.textContent = '';
  npLyricTrack.appendChild(frag);
  npLyricWin = [i0, i1];
  npLyricCurIdx = cur;
}

// 返回 false 表示状态失效（无词 / 无曲目 / 结构不在），调用方据此停 rAF。
function npLyricTick(force) {
  const np = $('now-playing');
  const L = state.lyrics;
  if (!np || !np.offsetParent || !npLyricTrack || !L || !L.timed || !L.lines.length || !npLyricWidths.length) return false;
  const t = audio.currentTime || 0;
  if (audio.paused && !force) return true; // 暂停冻结；seek 的 force 仍瞬时重锚。
  const x = npLyricScrollXAt(t);
  const avail = np.clientWidth || 240;
  // v1.2.13：未到第一句时间戳前不预告高亮，与 syncLyrics() 抽屉/全屏层 idx=-1 同口径；
  // 首句仍按连续带显示（中性灰），只是不抢「当前句」主色。
  let cur = -1;
  for (let k = 0; k < L.lines.length; k++) {
    if (L.lines[k].t <= t + 0.05) cur = k; else break;
  }
  // hover 看全文：title 跟随当前句（结构不重建时也持续可用）。
  const lineEl = npLyricTrack.parentElement;
  if (lineEl) {
    const txt = L.lines[cur] ? (L.lines[cur].text || '') : '';
    if (lineEl.dataset.tip !== txt) lineEl.dataset.tip = txt;
  }
  const n = L.lines.length;
  let i0 = 0;
  for (let i = 0; i < n; i++) {
    if (npLyricAcc[i] + npLyricWidths[i] >= x - NP_LYRIC_GAP) { i0 = Math.max(0, i - 1); break; }
  }
  let i1 = i0;
  for (let i = i0; i < n; i++) {
    if (npLyricAcc[i] <= x + avail + NP_LYRIC_GAP) i1 = i; else break;
  }
  npLyricEnsureWindow(i0, i1, cur);
  npLyricTrack.style.transform = 'translateX(' + (-x) + 'px)';
  return true;
}

function npLyricStart() {
  if (npLyricRaf) return;
  const loop = () => {
    if (!npLyricTick(false)) { npLyricRaf = 0; return; }
    npLyricRaf = requestAnimationFrame(loop);
  };
  npLyricRaf = requestAnimationFrame(loop);
}
function npLyricStop() {
  if (npLyricRaf) cancelAnimationFrame(npLyricRaf);
  npLyricRaf = 0;
}

// 重建入口：切曲 / 歌词到达 / 结构重建时调用。先停旧循环、重测宽度、立即锚定一帧再启动。
function setupNpLyricMarquee() {
  const np = $('now-playing');
  const line = np && np.querySelector('.np-lyric');
  const track = line && line.querySelector('.np-lyric-scroll');
  if (!line || !track) return;
  npLyricStop();
  npLyricTrack = track;
  npLyricWin = [-1, -1];
  npLyricCurIdx = -1;
  track.textContent = '';
  npLyricMeasure = null; // 旧测量节点随结构重建已脱离，强制新建。
  // v1.1.10：切曲后 loadLyrics 尚未到齐时 state.lyrics 仍是上一首，这里只清不带，
  // 避免旧歌词闪一帧；新歌词到齐会再调本函数启动。
  const pb = state.playback;
  const curId = pb && pb.queue ? pb.queue[pb.index] : null;
  if (state.lyricsLocalId && curId && Number(state.lyricsLocalId) !== Number(curId)) return;
  npLyricMeasureWidths();
  npLyricTick(true);
  npLyricStart();
  if (miniLyricDone) enterMiniLyricPhase();
}

// v1.1.4：同步右侧工具组收藏心形——支持点击切换、data-id 随当前曲、无曲目隐藏。
// 心形常驻 DOM（首帧在 index.html），这里只切 data-id / active / aria / hidden，不重建节点。
function syncPlayerFav(id) {
  const btn = $('btn-fav');
  if (!btn) return;
  const fid = Number(id);
  if (!fid) {
    btn.hidden = true;
    btn.removeAttribute('data-id');
    btn.classList.remove('active');
    btn.setAttribute('aria-label', '收藏');
    btn.setAttribute('aria-pressed', 'false');
    return;
  }
  const favOn = isFavorite(fid);
  btn.hidden = false;
  btn.dataset.id = String(fid);
  btn.classList.toggle('active', favOn);
  btn.setAttribute('aria-label', favOn ? '取消收藏' : '收藏');
  btn.setAttribute('aria-pressed', String(favOn));
}

// v0.21.2：播放栏封面与两行文字分节点维护，写入封面绝不碰第二行歌词。
function setNowPlayingCover(id) {
  const cover = $('np-cover');
  if (!cover) return;
  const fallback = '<span class="np-fallback" aria-hidden="true">' + ICON.music + '</span>';
  if (!Number(id)) { cover.innerHTML = fallback; return; }
  // fallback 常驻、被 img 盖住；/api/cover 返回 204/404 时只隐藏 img，不删节点。
  cover.innerHTML = '<img src="/api/cover/' + Number(id) + '" alt="" />' + fallback;
}

function setNowPlayingTitle(text, id) {
  const np = $('now-playing');
  if (!np) return;
  // id 为 undefined 表示调用方只想改文字（如清空），此时不动封面。
  if (arguments.length > 1) setNowPlayingCover(id);
  np.textContent = '';
  // v1.1.4：首行回归纯 .np-title（心形已移到右侧工具组），标题与歌词天然左对齐。
  const title = document.createElement('span');
  title.className = 'np-title';
  title.textContent = text || t('player.not_playing', { _fallback: '未在播放' });
  np.appendChild(title);
  // v1.1.4：同步右侧工具组心形（有曲目才显示、data-id 随曲、状态由 isFavorite 单源）。
  syncPlayerFav(id);
  // v1.1.10：第二行是连续滚动带容器 .np-lyric > .np-lyric-scroll；句子节点由引擎按可视窗口动态挂入，
  // 不再有单一 .np-lyric-text。外层 .np-lyric 仍承载 hover 看全文的 title。
  const makeLyric = () => {
    const line = document.createElement('span');
    line.className = 'np-lyric';
    const track = document.createElement('span');
    track.className = 'np-lyric-scroll';
    line.appendChild(track);
    return line;
  };
  np.appendChild(makeLyric());
  resetMiniLyricPhase();
  updateMiniCoverTitle();
  setupNowPlayingMarquee();
  setupNpLyricMarquee();
}

// v1.2.3：精简态曲名跑马灯结束即切歌词带（detail 态 infinite 不受影响）。
document.addEventListener('animationend', (e) => {
  if (!miniIsActive() || e.animationName !== 'np-marquee') return;
  const el = e.target;
  if (!(el instanceof Element) || !el.closest('#now-playing .np-title')) return;
  enterMiniLyricPhase();
});

// v0.22.8：播放栏曲名 / 封面双击（或 Enter）定位当前列表；节点每次切曲重建，故委托在 .player-info。
(function initPlayerLocate() {
  const info = document.querySelector('.player-info');
  if (!info) return;
  info.addEventListener('dblclick', (e) => {
    // v1.1.3：双击心形只切收藏，不触发定位。
    if (e.target && e.target.closest && e.target.closest('.np-fav')) return;
    const el = e.target && e.target.closest ? e.target.closest('#now-playing, #np-cover') : null;
    if (!el) return;
    e.preventDefault();
    locateCurrentTrack();
  });
  info.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter' && e.key !== ' ') return;
    // v1.1.3：焦点在心形上时交给按钮自身的 click（切收藏），不触发定位。
    if (e.target && e.target.closest && e.target.closest('.np-fav')) return;
    const el = e.target && e.target.closest ? e.target.closest('#now-playing, #np-cover') : null;
    if (!el) return;
    e.preventDefault();
    locateCurrentTrack();
  });
})();

// v0.23.17：切歌时检测单曲文件是否被三方软件原地改过（改标签/封面/歌词→size/mtime 变），
// 变了则后端就地刷新 DB 并返回最新 track，这里完整同步到界面。非阻塞，不延迟第一声。
// 边界：只覆盖同路径内容变动；改扩展名/改名/移动文件感知不到（旧路径 stat 失效），仍靠全量扫描。
async function applyTrackRefresh(id, t) {
  if (!t || !Number(t.local_id)) return;
  const nid = Number(t.local_id);
  // ① 6 个内存视图统一替换该曲对象字段（不换引用，避免队列/选中态失效）。
  ['tracks', 'playlistTracks', 'albumTracks', 'artistTracks', 'favoriteTracks', 'sourceTracks'].forEach((k) => {
    (state[k] || []).forEach((x) => {
      if (Number(x.local_id) !== nid) return;
      x.name = t.name; x.artist = t.artist; x.album = t.album;
      x.format = t.format; x.sample_rate = t.sample_rate; x.bit_depth = t.bit_depth;
      x.bitrate = t.bitrate; x.channels = t.channels; x.duration_ms = t.duration_ms;
      x.quality_tier = t.quality_tier; x.file_size = t.file_size;
      x.genre = t.genre; x.year = t.year; x.has_lyrics = t.has_lyrics;
      x.unavailable = !!t.unavailable;
    });
  });
  // ② 队列显示摘要同步。
  const pmeta = state.playback && state.playback.meta;
  if (pmeta && pmeta[nid]) {
    pmeta[nid] = { name: t.name || '', artist: t.artist || '', genre: t.genre || '' };
  }
  // ③ 局部更新所有表格该曲行的文字单元格（不整表重建）。
  // 按语义 class 定位而非列索引：四张表列结构不同，按索引会错位。
  document.querySelectorAll('.track-table tr[data-id]').forEach((tr) => {
    if (String(tr.dataset.id) !== String(nid)) return;
    const nameText = tr.querySelector('.name-cell .name-text');
    if (nameText) nameText.textContent = t.name || '';
    const artist = tr.querySelector('.artist-text');
    if (artist) {
      artist.textContent = t.artist || '';
      if (t.artist) { artist.dataset.value = t.artist; artist.removeAttribute('hidden'); }
      else artist.setAttribute('hidden', '');
    }
    const album = tr.querySelector('.album-text');
    if (album) {
      album.textContent = t.album || '';
      if (t.album) { album.dataset.value = t.album; album.removeAttribute('hidden'); }
      else album.setAttribute('hidden', '');
    }
    const badge = tr.querySelector('.quality-badge');
    if (badge) {
      const label = qualityLabel(t.quality_tier);
      if (label) { badge.textContent = label; badge.dataset.tip = label; badge.removeAttribute('hidden'); }
      else badge.setAttribute('hidden', '');
    }
  });
  // ④ 正在播放栏标题（用 live 摘要，不重建歌词节点）。
  if (state.playback && state.playback.queue[state.playback.index] === nid) {
    const m = pmeta && pmeta[nid];
    const npTitle = document.querySelector('#now-playing .np-title');
    if (npTitle && m) npTitle.textContent = (m.name || ('#' + nid)) + (m.artist ? ' — ' + m.artist : '');
    if (state.nowViewOpen) syncNowViewMeta();
    updateMediaSessionMetadata();
  }
  // ⑤ v1.0.0：只有被刷新的曲仍是当前曲才重拉分组，避免 A 的过期刷新触发 B 的分组请求。
  if (state.playback && state.playback.queue[state.playback.index] === nid) {
    if (state.activeTab === 'albums') loadAlbums();
    else if (state.activeTab === 'artists') loadArtists();
  }
}

// v1.0.0：按 id 在途去重——同曲不重复 POST；切歌后新 id 覆盖旧在途标记，切回同曲可再刷。
let refreshTrackReq = 0;
let inFlightRefreshId = null;
async function maybeRefreshTrackOnPlay(id) {
  if (!Number(id)) return;
  const seq = ++refreshTrackReq;
  if (inFlightRefreshId === id) return;
  inFlightRefreshId = id;
  try {
    const { ok, data } = await api('/api/tracks/' + Number(id) + '/refresh', { method: 'POST' });
    // 响应归属校验：只接受返回的确实是本次 id；字段更新按 nid 幂等，分组重拉另判当前曲。
    if (ok && data && data.changed && data.track && Number(data.track.local_id) === Number(id)) {
      await applyTrackRefresh(id, data.track);
    }
  } catch (_) { /* 离线 / 后端忙：静默，不影响播放 */ }
  finally { if (inFlightRefreshId === id) inFlightRefreshId = null; }
}

function playCurrent(opts = {}) {
  const pb = state.playback;
  const id = pb.queue[pb.index];
  if (!id) { setHint('播放列表已空'); return; }
  // v0.23.17：所有切歌（双击 / 回车 / 上下首 / 自动推进 / 点队列）都经此，统一触发检测。
  maybeRefreshTrackOnPlay(id);
  const m = pb.meta[id] || {};
  // v0.18.2：平坦 = 关闭，不建图、保持原生 <audio> 链路；自动套出非平坦曲线时才在手势内建图。
  if (state.eq) {
    if (state.eq.auto_by_genre) applyEqForCurrentTrack(id);
    if (!eqIsFlat()) { eqEnsureActive(); applyEqGains(); }
  }
  // v0.24.6：查表已合并进 applyEqForCurrentTrack（缓存命中同步套、未命中异步补），不再重复发请求。
  // v0.21.11：启动恢复已设好 src 与 pendingResumeMs 时不再重设，否则会把续播位置冲掉。
  // v0.23.16：真正切换 audio.src（手动切歌 / 自动推进 / 失效跳过）时清掉 pendingResumeMs，
  // 避免新曲的 loadedmetadata 误跳到上一首的续播位置；src 未变（启动恢复首次定位）则保留。
  const wantSrc = '/api/audio/' + id;
  if (audio.src !== new URL(wantSrc, location.href).href) {
    audio.src = wantSrc;
    pendingResumeMs = 0;
    // v1.0.1：真正切歌（手动 / 自动播完 / 队列点击 / 删曲补播）后，把当前播放曲
    // 滚动定位到当前视图列表并高亮；当前列表不含该曲时 locateCurrentTrack 静默跳过。
    // src 未变（启动恢复首帧 / 暂停继续 / 同曲重播）不触发；回放期由 goNavTo 的滚动快照接管。
    // v1.0.2：用户双击歌曲行传 noLocate，避免切歌定位带来的额外滚动/抖动。
    if (!state.navReplaying && !opts.noLocate) locateCurrentTrack();
  }
  // v1.0.0：统一入链——捕获 src + 代次，执行前校验，避免过期 play 误播新曲。
  enqueuePlay();
  setNowPlayingTitle((m.name || ('#' + id)) + (m.artist ? ' — ' + m.artist : ''), id);
  // v0.17.7：按钮 ⏸/▶ 由 audio 的 play/pause/error 事件驱动（真实状态），
  // 歌词延迟到 playing 事件才拉（失效文件不发无效歌词请求）。
  // 这里不再直接写 btn-play 与 loadLyrics。
  // #29：全屏层打开时切曲，左栏标题/封面/副信息同步更新（零新增请求）。
  if (state.nowViewOpen) syncNowViewMeta();
  renderQueueUI();
  syncPlayingMark();
  savePlaystate();
}

// 上一首 / 下一首 / 自动推进。auto=true 表示由 audio.ended 触发。
function stepQueue(delta, auto) {
  const pb = state.playback;
  if (!pb.queue.length) { setHint('当前没有播放列表'); return; }
  // v0.18.8：单曲循环只在自动播完时重播当前曲，手动切歌仍正常推进。
  if (auto && pb.mode === 'loop-one') {
    // v1.0.0：设位置与播放在链内对同一 src 原子生效，过期 ended 不误播新曲。
    enqueuePlayAction(() => { audio.currentTime = 0; return audio.play(); });
    return;
  }
  let next = pb.index + delta;
  if (next < 0 || next >= pb.queue.length) {
    // v0.18.8：随机播完一轮后重新洗牌并从第一首播；手动下一首不重洗（仅回绕）。
    if (auto && pb.mode === 'shuffle') {
      reshuffleFromStart();
      playCurrent();
      return;
    }
    if (pb.mode === 'sequential') {
      if (auto) {
        setPlayIcon(false);
        setHint('播放结束');
      } else {
        setHint(delta > 0 ? '已是播放列表最后一首' : '已是播放列表第一首');
      }
      return;
    }
    next = delta > 0 ? 0 : pb.queue.length - 1;   // 列表循环回绕
  }
  pb.index = next;
  playCurrent();
}

// 从来源视图补一首曲目的显示摘要（队列只存副本，绝不引用 state.tracks 的对象）。
function ensureQueueMeta(pb, id, view) {
  if (pb.meta[id]) return;
  const views = [view, 'library', 'playlists', 'albums', 'artists'];
  for (const v of views) {
    const hit = sourceTracks(v).find((x) => Number(x.local_id) === id);
    if (hit) {
      pb.meta[id] = { name: hit.name || '', artist: hit.artist || '', genre: hit.genre || '' };
      return;
    }
  }
  pb.meta[id] = { name: '', artist: '', genre: '' };
}

// 「下一首播放」插播（工具栏 / 队列面板 / 右键菜单共用）。
//
// FR-21 追加要求：被点歌曲必须**同步追加到当前无名播放列表**，成为队列的持久成员——
// 即同时写入 queue（播放顺序）与 originalQueue（界面顺序快照），并由 savePlaystate() 落盘，
// 关闭随机 / 重启后都仍在。当前没有队列时（例如未播放就右键），先按来源视图构造一个
// 无名列表再加入，而不是只提示「请先播放」。
function enqueueNext(id, view) {
  const pb = state.playback;
  const n = Number(id);
  if (!n) return;
  const v = view || pb.source || state.activeTab;

  // ① 尚无队列：按既有 n 规则建立无名播放列表，把该曲追加进去并开始播放。
  if (!pb.queue.length) {
    const built = buildQueue(v, n, false);
    const ids = built && built.queue.length ? built.queue.slice() : [];
    if (ids.indexOf(n) < 0) ids.push(n);          // 追加到当前无名播放列表
    const fresh = freshPlayback();
    fresh.mode = pb.mode;
    fresh.originalQueue = ids.slice();
    fresh.queue = ids.slice();
    fresh.meta = {};
    ids.forEach((k) => ensureQueueMeta(fresh, k, v));
    fresh.source = v;
    fresh.named = false;
    fresh.n = built ? built.n : autoPlaylistLimit();
    fresh.title = queueTitle(v, false);
    fresh.index = Math.max(0, ids.indexOf(n));
    state.playback = fresh;
    if (fresh.mode === 'shuffle') applyShuffle();
    renderQueueUI();
    playCurrent();                                // 内部会 savePlaystate()
    setHintOk('已建立自动播放列表，并把该曲加入其中');
    return;
  }

  // ② 已有队列：插播项同步进入两个快照，且**各自按自己的顺序定位**。
  // 随机模式下 queue 已被洗牌，若把洗牌后的下标 at 直接用到 originalQueue 会错位，
  // 关闭随机后插播项会跑到别的位置（旧缺陷）。
  const curId = pb.queue[pb.index];
  const pos = pb.queue.indexOf(n);
  if (pos >= 0) pb.queue.splice(pos, 1);
  const curIdx = Math.max(0, pb.queue.indexOf(curId));
  const at = Math.min(curIdx + 1, pb.queue.length);
  pb.queue.splice(at, 0, n);
  ensureQueueMeta(pb, n, v);

  const oPos = pb.originalQueue.indexOf(n);
  if (oPos >= 0) pb.originalQueue.splice(oPos, 1);
  const oCur = Math.max(0, pb.originalQueue.indexOf(curId));
  const oAt = Math.min(oCur + 1, pb.originalQueue.length);
  pb.originalQueue.splice(oAt, 0, n);

  pb.index = Math.max(0, pb.queue.indexOf(curId));
  renderQueueUI();
  savePlaystate();
  setHintOk('已插到下一首播放，并同步加入当前播放列表');
}

// v1.7.15：队列行右键「从队列移除」——只摘当前播放队列，不动音频文件与磁盘。
// 移除当前播放曲时索引留在原位置（即下一首）并 playCurrent() 自动接下一首；队列清空则停播。
function removeFromQueue(id) {
  const pb = state.playback;
  const n = Number(id);
  const at = pb.queue.indexOf(n);
  if (at < 0) return;
  const wasCurrent = at === pb.index;
  const strip = (arr) => { const p = arr.indexOf(n); if (p >= 0) arr.splice(p, 1); };
  strip(pb.queue);
  strip(pb.originalQueue);
  if (pb.meta) delete pb.meta[n];
  const pages = Math.max(1, Math.ceil(pb.queue.length / QUEUE_PAGE_SIZE));
  state.queuePage = Math.min(Number(state.queuePage) || 0, pages - 1);
  if (pb.queue.length) {
    if (wasCurrent) {
      pb.index = Math.min(at, pb.queue.length - 1);
      syncPlayingMark();
      playCurrent();                    // 内部 renderQueueUI + savePlaystate，自动接下一首
      notifyTrayState();
      setHintOk('已从队列移除');
      return;
    }
    if (at < pb.index) pb.index = Math.max(0, pb.index - 1);
    renderQueueUI();
    syncPlayingMark();
    savePlaystate();
  } else {
    pb.index = -1;
    cancelPendingPlay();
    audio.removeAttribute('src');
    audio.load();
    setNowPlayingTitle('未在播放', null);
    loadLyrics(null);
    setPlayIcon(false);
    renderQueueUI();
    syncPlayingMark();
    notifyTrayState();
    // v1.8.17：队列清空时显式清空后端播放态（与 clearQueue 同口径）。此前 savePlaystate 遇空队列
    // 直接 return，后端仍保留旧队列，重启后已移除的歌曲会复活。
    clearTimeout(playstateTimer);
    api('/api/playstate', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ clear: true }),
    });
  }
  setHintOk('已从队列移除');
}

function clearQueue() {
  const mode = state.playback.mode;
  cancelPendingPlay();
  audio.removeAttribute('src');
  audio.load();
  state.playback = freshPlayback();
  state.playback.mode = mode;
  state.queuePage = 0;
  setNowPlayingTitle('未在播放', null);
  loadLyrics(null);                    // v1.2.12：清空队列同步清歌词（抽屉 / 全屏层 / 播放栏滚动带 / 来源标签）
  setPlayIcon(false);
  renderQueueUI();
  syncPlayingMark();
  api('/api/playstate', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ clear: true }),
  });
  setHintOk('播放列表已清空');
}

// 队列面板：v1.7.8 固定分页每页 60，行号始终为全队列绝对序号（从 1 起，对应本列表第一首）。
// 页眉给出页码 / 总数 / 本页范围，让用户在翻页时可推算任意行的绝对编号；仅多页时显示翻页条。
function renderQueueUI() {
  const pb = state.playback;
  const total = pb.queue.length;
  const pages = Math.max(1, Math.ceil(total / QUEUE_PAGE_SIZE));
  const page = Math.max(0, Math.min(Number(state.queuePage) || 0, pages - 1));
  state.queuePage = page;
  const from = page * QUEUE_PAGE_SIZE;
  const to = Math.min(total, from + QUEUE_PAGE_SIZE);
  $('queue-drawer-title').textContent = pb.title || t('player.queue_title', { _fallback: '播放列表' });
  // v1.7.16：320px 抽屉只留短页码，总首数放 tooltip；行号仍为全队列绝对序号。
  const countEl = $('queue-count');
  countEl.textContent = total ? `${page + 1}/${pages}` : '';
  if (total) countEl.setAttribute('data-tip', `共 ${total} 首`);
  else countEl.removeAttribute('data-tip');
  const pager = $('queue-pager');
  if (pager) pager.hidden = pages <= 1;
  const prevBtn = $('queue-page-prev');
  const nextBtn = $('queue-page-next');
  if (prevBtn) prevBtn.disabled = page <= 0;
  if (nextBtn) nextBtn.disabled = page >= pages - 1;
  // v0.18.8：模式按钮靠 data-mode 投射四态，SVG 字形由 CSS 按 data-mode 显隐。
  const modeBtn = $('btn-mode');
  if (modeBtn) {
    if (modeBtn.dataset.mode !== pb.mode) modeBtn.dataset.mode = pb.mode;
    const meta = MODE_META[pb.mode] || MODE_META.sequential;
    if (modeBtn.dataset.tip !== meta.hint) modeBtn.dataset.tip = meta.hint;
    if (modeBtn.getAttribute('aria-label') !== meta.label) modeBtn.setAttribute('aria-label', meta.label);
  }
  // v1.2.12：「换一批」仅随机模式显示；队列无当前曲时禁用（避免重抽无锚点）。
  const batchBtn = $('queue-shuffle-batch');
  if (batchBtn) {
    batchBtn.hidden = pb.mode !== 'shuffle';
    const noCur = !pb.queue.length || pb.index < 0 || !pb.queue[pb.index];
    if (batchBtn.disabled !== noCur) batchBtn.disabled = noCur;
  }
  // v1.6.3：队列无有效曲目时禁用「保存」胶囊，头部高度不跳动。
  const saveBtn = $('queue-save');
  if (saveBtn) {
    const noItems = !total || !pb.queue.some((id) => Number(id) > 0);
    if (saveBtn.disabled !== noItems) saveBtn.disabled = noItems;
  }
  const rows = [];
  for (let i = from; i < to; i++) {
    const id = pb.queue[i];
    const m = pb.meta[id] || {};
    rows.push(
      `<li data-id="${id}" tabindex="0" class="${i === pb.index ? 'is-current' : ''}">` +
      `<span class="q-idx">${i + 1}</span>` +
      `<span class="q-name">${esc(m.name || ('#' + id))}</span>` +
      `<span class="q-artist">${esc(m.artist || '')}</span>` +
      `<span class="q-grip" draggable="true" data-tip="${esc(t('ui.queue.drag_tip', { _fallback: '按住拖动调整顺序' }))}" aria-label="${esc(t('ui.queue.drag_tip', { _fallback: '按住拖动调整顺序' }))}"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M5 7h14M5 12h14M5 17h14"/></svg></span>` +
      `</li>`,
    );
  }
  const listEl = $('queue-list');
  listEl.innerHTML = rows.join('');
  initQueueRowDrag(listEl);
}

// v1.7.16：队列行三横握把拖拽排序——仅 .q-grip 可发起，落点按本页 DOM 行序换算；
// queue 与 originalQueue 双快照各自移到同一绝对槽位，保持当前播放曲 id 不变并落盘。
let qDragId = null;
function clearQDragMarks(box) {
  box.querySelectorAll('li.q-drop-before, li.q-drop-after, li.q-drag-source')
    .forEach((r) => r.classList.remove('q-drop-before', 'q-drop-after', 'q-drag-source'));
}
function initQueueRowDrag(box) {
  if (box.dataset.dragBound) return;
  box.dataset.dragBound = '1';
  box.addEventListener('dragstart', (e) => {
    const handle = e.target.closest && e.target.closest('.q-grip');
    if (!handle) { e.preventDefault(); return; }
    const li = handle.closest('li[data-id]');
    if (!li) return;
    qDragId = Number(li.dataset.id);
    e.dataTransfer.effectAllowed = 'move';
    try { e.dataTransfer.setData('text/plain', String(qDragId)); } catch (_) {}
    li.classList.add('q-drag-source');
  });
  box.addEventListener('dragover', (e) => {
    if (qDragId == null) return;
    const li = e.target.closest && e.target.closest('li[data-id]');
    if (!li) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
    box.querySelectorAll('li.q-drop-before, li.q-drop-after')
      .forEach((r) => r.classList.remove('q-drop-before', 'q-drop-after'));
    const rect = li.getBoundingClientRect();
    li.classList.add(e.clientY > rect.top + rect.height / 2 ? 'q-drop-after' : 'q-drop-before');
  });
  box.addEventListener('dragleave', (e) => {
    if (!box.contains(e.relatedTarget)) clearQDragMarks(box);
  });
  box.addEventListener('drop', (e) => {
    if (qDragId == null) return;
    const fromId = qDragId;
    qDragId = null;
    const li = e.target.closest && e.target.closest('li[data-id]');
    const rect = li ? li.getBoundingClientRect() : null;
    const after = rect ? e.clientY > rect.top + rect.height / 2 : false;
    clearQDragMarks(box);
    if (!li) return;
    e.preventDefault();
    const toId = Number(li.dataset.id);
    if (toId === fromId) return;
    const rows = Array.from(box.querySelectorAll('li[data-id]'));
    const from = rows.findIndex((r) => Number(r.dataset.id) === fromId);
    const toRaw = rows.findIndex((r) => Number(r.dataset.id) === toId);
    if (from < 0 || toRaw < 0) return;
    const insertIdx = toRaw + (after ? 1 : 0);
    const dest = Math.min(Math.max(insertIdx > from ? insertIdx - 1 : insertIdx, 0), rows.length - 1);
    reorderQueueByDrag(fromId, dest - from);
  });
  box.addEventListener('dragend', () => { qDragId = null; clearQDragMarks(box); });
}

// v1.7.19：队列调序唯一入口（拖拽与右键四项共用），toAbs 为移除后的目标最终绝对下标。
function moveQueueItemTo(fromId, toAbs) {
  const pb = state.playback;
  const id = Number(fromId);
  const len = pb.queue.length;
  const pos = pb.queue.indexOf(id);
  if (pos < 0 || len < 2) return;
  const dest = Math.min(Math.max(toAbs, 0), len - 1);
  if (dest === pos) return;
  const currentId = pb.queue[pb.index];
  const move = (arr) => {
    const p = arr.indexOf(id);
    if (p < 0) return;
    arr.splice(p, 1);
    arr.splice(Math.min(dest, arr.length), 0, id);
  };
  move(pb.queue);
  move(pb.originalQueue);
  if (currentId != null) pb.index = Math.max(0, pb.queue.indexOf(currentId));
  renderQueueUI();
  syncPlayingMark();
  savePlaystate();
  setHintOk('已调整播放顺序');
}
function reorderQueueByDrag(fromId, delta) {
  const rows = Array.from($('queue-list').querySelectorAll('li[data-id]'));
  const from = rows.findIndex((r) => Number(r.dataset.id) === Number(fromId));
  if (from < 0 || !delta) return;
  const dest = Math.min(Math.max(from + delta, 0), rows.length - 1);
  if (dest === from) return;
  const base = (Number(state.queuePage) || 0) * QUEUE_PAGE_SIZE;
  moveQueueItemTo(fromId, base + dest);
}

// v1.6.3：保存当前播放队列为播放列表——预填「播放列表 YYYY-MM-DD」并自动避重，一次批量落库。
// v1.6.9：避重抽成公共函数，供「保存歌单」与「另存为副本」共用。
function uniquePlaylistName(base) {
  const used = new Set((state.playlists || []).map((p) => String(p.name || '').toLowerCase()));
  if (!used.has(String(base).toLowerCase())) return base;
  let i = 2;
  while (used.has(`${base} (${i})`.toLowerCase())) i += 1;
  return `${base} (${i})`;
}

function defaultQueueSaveName() {
  const d = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  return uniquePlaylistName(`播放列表 ${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`);
}

// v1.7.8：保存当前播放队列——默认「新建歌单」（旧口径不变），可切「覆盖已有」：
// 列全部歌单 + 名称过滤 + 二次确认，覆盖走 POST /api/playlists/:id/replace 单事务；
// 覆盖后不把当前队列回绑为 named（保持无名临时上下文），DB 其余歌单不受影响。
async function saveQueueAsPlaylist() {
  const q = (state.playback && state.playback.queue) || [];
  const localIds = q.map((x) => Number(x)).filter((x) => x > 0);
  if (!localIds.length) return;
  const modeState = { mode: 'new', target: null, filter: '' };
  const extraHtml =
    '<div class="save-pl-modes">' +
    '<button id="save-pl-mode-new" class="md-btn sm primary" type="button">新建歌单</button>' +
    '<button id="save-pl-mode-overwrite" class="md-btn sm" type="button">覆盖已有</button>' +
    '</div>' +
    '<div id="save-pl-overwrite-wrap" hidden>' +
    '<input id="save-pl-filter" class="pl-dialog-input save-pl-filter" type="text" placeholder="按名称筛选播放列表" autocomplete="off" />' +
    '<ul id="save-pl-list" class="save-pl-list"></ul>' +
    '</div>';
  const renderList = () => {
    const ul = $('save-pl-list');
    if (!ul) return;
    const kw = String(modeState.filter || '').trim().toLowerCase();
    const items = (state.playlists || []).filter((p) => !kw || String(p.name || '').toLowerCase().indexOf(kw) >= 0);
    ul.innerHTML = items.length
      ? items.map((p) => {
          const sel = modeState.target && Number(modeState.target.id) === Number(p.id);
          return `<li data-pl-id="${Number(p.id)}" class="${sel ? 'is-selected' : ''}">` +
            `<span class="save-pl-name">${esc(p.name || '')}</span><span>${Number(p.track_count) || 0} 首</span></li>`;
        }).join('')
      : '<li class="pl-empty">没有匹配的播放列表</li>';
  };
  const setMode = (mode) => {
    modeState.mode = mode;
    modeState.target = null;
    const inp = $('pl-dialog-input');
    const wrap = $('save-pl-overwrite-wrap');
    const btnNew = $('save-pl-mode-new');
    const btnOver = $('save-pl-mode-overwrite');
    if (inp) inp.hidden = mode !== 'new';
    if (wrap) wrap.hidden = mode !== 'overwrite';
    if (btnNew) btnNew.classList.toggle('primary', mode === 'new');
    if (btnOver) btnOver.classList.toggle('primary', mode === 'overwrite');
    const okBtn = $('pl-dialog-ok');
    if (okBtn) okBtn.textContent = mode === 'new' ? '保存' : '覆盖';
    if (mode === 'overwrite') renderList();
  };
  const raw = await showDialog({
    title: '保存歌单',
    text: '将当前播放列表保存为新的播放列表，或覆盖已有播放列表。',
    input: true,
    value: defaultQueueSaveName(),
    okText: '保存',
    extraHtml,
    onExtra: (box) => {
      const btnNew = box.querySelector('#save-pl-mode-new');
      const btnOver = box.querySelector('#save-pl-mode-overwrite');
      const filter = box.querySelector('#save-pl-filter');
      const ul = box.querySelector('#save-pl-list');
      if (btnNew) btnNew.addEventListener('click', () => setMode('new'));
      if (btnOver) btnOver.addEventListener('click', () => setMode('overwrite'));
      if (filter) filter.addEventListener('input', () => { modeState.filter = filter.value; renderList(); });
      if (ul) ul.addEventListener('click', (e) => {
        const li = e.target.closest('li[data-pl-id]');
        if (!li) return;
        modeState.target = (state.playlists || []).find((p) => Number(p.id) === Number(li.dataset.plId)) || null;
        renderList();
      });
    },
    beforeOk: () => {
      if (modeState.mode === 'overwrite' && !modeState.target) {
        setHint('请先选择要覆盖的播放列表');
        return false;
      }
      return true;
    },
  });
  if (raw === null) return;
  if (modeState.mode === 'overwrite') {
    const target = modeState.target;
    if (!target) return;
    const confirmed = await showDialog({
      title: '覆盖播放列表',
      text: `将用当前 ${localIds.length} 首覆盖「${target.name}」（原 ${Number(target.track_count) || 0} 首），原有内容将被替换。`,
      okText: '确认覆盖',
    });
    if (!confirmed) return;
    setHint('正在覆盖歌单…');
    const { data } = await api('/api/playlists/' + Number(target.id) + '/replace', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ local_ids: localIds }),
    });
    if (!data || !data.ok) { setHint((data && data.error) || '覆盖歌单失败'); return; }
    await loadPlaylists();
    if (state.currentPlaylist && Number(state.currentPlaylist.id) === Number(target.id)) {
      await loadPlaylistTracks(Number(target.id));
    }
    setHintOk('已覆盖歌单：' + target.name);
    return;
  }
  const name = String(raw).trim();
  if (!name) return;
  setHint('正在保存歌单…');
  const { data } = await api('/api/playlists', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name, local_ids: localIds }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '保存歌单失败'); return; }
  await loadPlaylists();
  if (state.currentPlaylist && Number(state.currentPlaylist.id) === Number(data.id)) {
    await loadPlaylistTracks(data.id);
  }
  setHintOk('已保存歌单：' + name);
}

// 播放状态持久化：切歌 / 暂停 / 模式切换时短防抖写；退出 / 隐藏时立即补一次（v1.1.4）。
// 播放过程中不做周期写盘（S4）——用户明确不接受持续写盘。
let playstateTimer = null;
// v0.21.11：启动恢复的待续播位置（ms），由 loadedmetadata 统一消费。
let pendingResumeMs = 0;
// v0.25.6：audio.play() 串行链，防止快速切歌时多次 play 重叠抛 AbortError。
let playPromise = null;
// v1.0.0：播放请求代次 + src 归属校验。所有 play 入口统一入链：
// 入链时捕获 gen 与 src，链内执行前校验，避免排队中的 play 在 src 已切换后误播新曲或从旧位置起播。
// pause 不入链（audio.pause() 本身同步），只递增 gen 作废旧 play，消除「点暂停却先响一声」。
let playGen = 0;
// v1.0.0：库代次——boot 的 playstate 恢复与切库竞态时，旧库快照不得覆盖新库播放态。
let playstateEpoch = 0;
function enqueuePlayAction(action) {
  const gen = ++playGen;
  const wantSrc = audio.src;
  playPromise = (playPromise || Promise.resolve())
    .catch(() => {})
    .then(() => {
      if (gen !== playGen || audio.src !== wantSrc) return;
      return action();
    })
    .catch(() => {});
}
function enqueuePlay() { enqueuePlayAction(() => audio.play()); }
function cancelPendingPlay() { playGen += 1; audio.pause(); }
// v0.21.12：顶部细线拖动中，timeupdate 暂停写进度，避免覆盖预览位置。
let progressDragging = false;
// v1.1.4：正常防抖与退出 flush 共用同一份 payload 口径，避免两处字段漂移。
function playstatePayload() {
  const pb = state.playback;
  if (!pb.queue.length) return null;
  return {
    queue: pb.queue,
    originalQueue: pb.originalQueue,
    meta: pb.meta,
    index: pb.index,
    source: pb.source,
    title: pb.title,
    named: pb.named,
    n: pb.n,
    mode: pb.mode,
    // v0.21.11：记录当前播放位置（ms），供启动 / 切库恢复后续播；无有效 duration 记 0。
    positionMs: Number.isFinite(audio.duration) && audio.duration > 0
      ? Math.max(0, Math.round(audio.currentTime * 1000)) : 0,
  };
}
function savePlaystate() {
  const payload = playstatePayload();
  if (!payload) return;
  clearTimeout(playstateTimer);
  playstateTimer = setTimeout(() => {
    api('/api/playstate', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  }, 120);
}

// v1.1.4：正常关闭窗口时 audio 不触发 pause，playstate 会停在上一次暂停 / 切歌位置。
// pagehide 与 visibilitychange→hidden 两条路径兜底：清掉在途防抖（旧位置不得覆盖），
// 立即 keepalive 提交当前播放点；仅在退出 / 隐藏时发生，播放期间零额外写盘。
function flushPlaystateOnExit() {
  const payload = playstatePayload();
  if (!payload) return;
  clearTimeout(playstateTimer);
  playstateTimer = null;
  api('/api/playstate', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    keepalive: true,
  });
}
// v1.1.5：Rust 退出补存通过 evaluate_script 取同一份 payload（无副作用、不写盘）。
window.__getPlaystatePayload = function () { return playstatePayload(); };
// v1.1.6 B 路：播放期只在内存上报当前位置（HTTP 到 Rust 原子值，零磁盘写入），退出兜底用。
let lastPosReportMs = 0;
let lastPosReportAt = 0;
window.__KQK_REPORT_POSITION__ = function (ms) {
  api('/api/playstate-position', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ positionMs: ms }),
  });
};
window.addEventListener('pagehide', flushPlaystateOnExit);
document.addEventListener('visibilitychange', () => {
  if (document.visibilityState === 'hidden') flushPlaystateOnExit();
});

// 启动恢复：队列与位置读回，但**不自动开始播放**（避免重启即出声）。
// 失效 id 由后端校验并丢弃整份队列（返回 state:null）。
async function restorePlaystate(opts = {}) {
  const epoch = playstateEpoch;
  const { data } = await api('/api/playstate');
  if (epoch !== playstateEpoch) return; // v1.0.0：切库后旧库的慢响应整份作废
  const s = data && data.state;
  if (!s || !Array.isArray(s.queue) || !s.queue.length) return;
  const pb = freshPlayback();
  pb.queue = s.queue.map(Number);
  pb.originalQueue = (Array.isArray(s.originalQueue) && s.originalQueue.length
    ? s.originalQueue : s.queue).map(Number);
  pb.meta = s.meta && typeof s.meta === 'object' ? s.meta : {};
  pb.index = Math.max(0, Math.min(Number(s.index) || 0, pb.queue.length - 1));
  pb.source = s.source || '';
  pb.title = s.title || '播放列表';
  pb.named = !!s.named;
  pb.n = s.n == null ? null : Number(s.n);
  // 老 playstate 兼容：无 mode 字段时按 shuffle/repeat 布尔推导。
  pb.mode = PLAY_MODES.indexOf(s.mode) >= 0 ? s.mode
    : (s.shuffle ? 'shuffle' : (s.repeat ? 'loop-all' : 'sequential'));
  state.playback = pb;
  // v1.2.12：单库 playstate 的 mode 覆盖配置初值后回写 [playback]，保持应用级偏好单一权威源。
  if (state.playMode !== pb.mode) {
    state.playMode = pb.mode;
    savePanePrefs({ play_mode: pb.mode });
  }
  const id = pb.queue[pb.index];
  // v0.21.11：恢复上次播放位置（老 playstate 无此字段按 0）；只预载元信息，不 play。
  pendingResumeMs = Math.max(0, Number(s.positionMs) || 0);
  if (id) {
    audio.preload = 'metadata';
    const wantSrc = '/api/audio/' + id;
    if (audio.src !== new URL(wantSrc, location.href).href) audio.src = wantSrc;
  }
  // v0.24.9：新启动恢复态——播放栏已显示上次曲目，即使尚未点播放，智能EQ 也必须立即套用
  // 该曲曲线（缓存命中同步套、缺特征异步查表+退避重试），而不是停在「沿用上一曲 + 0 增益」
  // 等用户点播放才套用。与 playCurrent / 原生 play 事件共用 eqFeatureLookupId dedup 不双查表。
  if (id != null && state.eq && state.eq.auto_by_genre) applyEqForCurrentTrack(id);
  const m = pb.meta[id] || {};
  // v0.14.10：恢复态第二行由「已暂停提示」改为当前歌词行（标题用统一渲染，保留歌词节点）。
  // v0.19.8：恢复态与播放态同口径补上歌手名，超宽时由 setNowPlayingTitle 自动挂跑马灯。
  // 用 textContent 写入，不拼 HTML，曲目名含特殊字符也不会被解析。
  setNowPlayingTitle((m.name || ('#' + id)) + (m.artist ? ' — ' + m.artist : ''), id);
  // v0.14.10(a)：恢复队列即拉一次歌词，无需等用户点播放 / 打开歌词抽屉。
  if (id) loadLyrics(id);
  renderQueueUI();
  syncPlayingMark();
  // v1.0.2：启动 / 切库恢复也定位当前曲（boot 路径已等曲目表渲染完成），
  // scrollOnly 不抢各视图选中态；回放期仍由 navRestoreScroll 快照接管。
  if (id && !state.navReplaying) locateCurrentTrack(true);
  // v0.18.10：开启「启动后自动播放」时，恢复完队列即从当前曲开头播。
  // v0.19.6：切库恢复队列不算启动，传 noAutoPlay 避免切库后突然出声。
  // playCurrent() 内部 audio.play().catch(() => {}) 静默降级，不打扰用户。
  if (state.autoPlayOnStart && !opts.noAutoPlay && id) playCurrent();
}

// ---------- 播放列表通用对话框（替代 prompt / confirm，避免原生对话框抢焦点）----------
let dialogResolve = null;
let dialogCancelValue = null;
let dialogBeforeOk = null;
let dialogOnExtra = null;
let dialogImportHandler = null;
function showDialog(opts) {
  return new Promise((resolve) => {
    // v1.0.0：覆盖式语义不变，但先把旧 Promise 按取消 settle，避免其 await 永久悬挂。
    if (dialogResolve) {
      const old = dialogResolve;
      const cancelVal = dialogCancelValue;
      dialogResolve = null;
      old(cancelVal);
    }
    dialogResolve = resolve;
    dialogCancelValue = Object.prototype.hasOwnProperty.call(opts, 'cancelValue') ? opts.cancelValue : null;
    dialogBeforeOk = typeof opts.beforeOk === 'function' ? opts.beforeOk : null;
    dialogOnExtra = typeof opts.onExtra === 'function' ? opts.onExtra : null;
    // v1.8.16：可选第三按钮「导入 TXT」（仅新建播放列表流程显示）；点击先选文件，取消则留在弹窗。
    dialogImportHandler = null;
    const impBtn = $('pl-dialog-import');
    if (impBtn) {
      impBtn.hidden = !opts.importTxt;
      if (opts.importTxt) {
        dialogImportHandler = async () => {
          const { data } = await api('/api/pick-playlist-file', { method: 'POST' });
          if (!data || !data.ok) { setHint((data && data.error) || t('ui.playlist.pick_fail', { _fallback: '选择歌单文件失败' })); return; }
          if (data.canceled || !data.path) return;
          closeDialog({ importPath: String(data.path) });
        };
      }
    }
    $('pl-dialog-title').textContent = opts.title || '';
    $('pl-dialog-title').classList.toggle('dialog-title-accent', !!opts.titleAccent);
    // v0.25.0：删除确认等需要富文本排版时用 html（调用方负责转义）；否则维持纯文本。
    if (Object.prototype.hasOwnProperty.call(opts, 'html')) {
      $('pl-dialog-text').innerHTML = opts.html;
    } else {
      $('pl-dialog-text').textContent = opts.text || '';
    }
    const inp = $('pl-dialog-input');
    inp.hidden = !opts.input;
    inp.value = opts.value || '';
    const rep = $('pl-dialog-report');
    const report = opts.report || [];
    rep.hidden = !report.length;
    rep.innerHTML = report.map((x) => `<li>${esc(x)}</li>`).join('');
    $('pl-dialog-ok').textContent = opts.okText || t('ui.modal.s074', { _fallback: '确定' });
    $('pl-dialog-cancel').textContent = opts.cancelText || t('ui.modal.s006', { _fallback: '取消' });
    $('pl-dialog-cancel').hidden = !!report.length && !opts.input;
    // v1.7.8：可选扩展区（保存/覆盖歌单的选择器）；无 extraHtml 时彻底复位，旧弹窗零变化。
    const extra = $('pl-dialog-extra');
    if (extra) {
      extra.hidden = !opts.extraHtml;
      extra.innerHTML = opts.extraHtml || '';
    }
    $('pl-dialog-modal').hidden = false;
    if (extra && dialogOnExtra) dialogOnExtra(extra);
    if (opts.input) setTimeout(() => { inp.focus(); inp.select(); }, 0);
  });
}
function closeDialog(val) {
  $('pl-dialog-modal').hidden = true;
  const r = dialogResolve;
  dialogResolve = null;
  if (r) r(val);
}
$('pl-dialog-ok').addEventListener('click', () => { submitDialog(); });
$('pl-dialog-cancel').addEventListener('click', () => closeDialog(dialogCancelValue));
$('pl-dialog-import').addEventListener('click', () => { if (dialogImportHandler) dialogImportHandler(); });
// v1.8.17：输入框回车与「确定」按钮走同一提交路径（此前绕过 beforeOk 的校验 / 保存前置逻辑）。
function submitDialog() {
  if (dialogBeforeOk && dialogBeforeOk() === false) return;
  closeDialog($('pl-dialog-input').hidden ? true : $('pl-dialog-input').value);
}
$('pl-dialog-input').addEventListener('keydown', (e) => {
  if (e.key === 'Enter') submitDialog();
  if (e.key === 'Escape') closeDialog(dialogCancelValue);
});

// ==========================================================================
// 歌曲列表右键菜单（FR-21）
// 四张歌曲表（曲库 / 播放列表 / 专辑 / 歌手）共用一个浮动菜单。
// 菜单只保存 local_id 与曲目摘要快照，不引用表格行对象；播放列表清单在二级浮层按需补齐。
// 删除采用「移入曲库回收站 .mt/trash/ + 清索引」，不做不可逆删除（见后端 trash_track）。
// ==========================================================================
let ctxTrack = null;   // { id, track, view }
let plCtxRow = null;   // v1.6.9：播放列表二级右键菜单目标 { id, name }，不选中目标行
let ctxReturnFocus = null; // Escape 关闭右键菜单后归还焦点的行 / 触发元素
let ctxEscConsumed = false; // v1.6.1：菜单 Esc 已消费，避免全局 Esc 顺带退出多选

// 右键菜单可用项（跳过分隔线与 disabled），供打开聚焦与 ↑/↓ 导航共用。
function ctxMenuItems(container) {
  return container ? Array.from(container.querySelectorAll('.ctx-item:not([disabled]):not([hidden])')) : [];
}
function focusCtxMenuItem(container, key) {
  const items = ctxMenuItems(container);
  if (!items.length) return false;
  const i = items.indexOf(document.activeElement);
  const dir = key === 'ArrowDown' ? 1 : -1;
  let next;
  if (key === 'Home') next = items[0];
  else if (key === 'End') next = items[items.length - 1];
  else next = i < 0 ? (dir > 0 ? items[0] : items[items.length - 1])
    : items[(i + dir + items.length) % items.length];
  next.focus();
  return true;
}

function ctxItem(icon, label, act, extra, danger) {
  return `<button type="button" class="ctx-item${danger ? ' ctx-danger' : ''}"` +
    ` data-ctx-act="${act}"${extra ? ' ' + extra : ''}${danger ? ' data-ctx-danger="1"' : ''}>` +
    `<span class="ctx-icon">${icon}</span><span class="ctx-label">${esc(label)}</span></button>`;
}

function renderTrackContextMenu(view) {
  // v1.7.19：队列抽屉行右键编辑——单击行即播故不设「播放」，位置操作显式入菜单，
  // 「单曲循环」与播放栏 #btn-mode 共用 setPlayMode()；「从队列移除」不动音频文件。
  if (view === 'queue') {
    const pb = state.playback;
    const at = ctxTrack ? pb.queue.indexOf(ctxTrack.id) : -1;
    const len = pb.queue.length;
    const disUp = at <= 0 ? 'disabled' : '';
    const disDown = at < 0 || at >= len - 1 ? 'disabled' : '';
    const repeatOn = pb.mode === 'loop-one';
    const repeatLabel = repeatOn
      ? t('ctx.repeat_one_off', { _fallback: '取消单曲循环' })
      : t('ctx.repeat_one', { _fallback: '单曲循环' });
    $('ctx-menu-items').innerHTML =
      ctxItem(ICON.repeatOne, repeatLabel, 'repeat-one')
      + '<div class="ctx-sep"></div>'
      + ctxItem(ICON.chevronUp, t('ctx.move_up', { _fallback: '上移一位' }), 'move-up', disUp)
      + ctxItem(ICON.chevronDown, t('ctx.move_down', { _fallback: '下移一位' }), 'move-down', disDown)
      + ctxItem(ICON.chevronsUp, t('ctx.move_top', { _fallback: '移到队首' }), 'move-top', disUp)
      + ctxItem(ICON.chevronsDown, t('ctx.move_bottom', { _fallback: '移到队尾' }), 'move-bottom', disDown)
      + '<div class="ctx-sep"></div>'
      + ctxItem(ICON.minusCircle, t('ctx.remove_from_queue', { _fallback: '从队列移除' }), 'remove-from-queue', '', true);
    return;
  }
  // v1.6.1 / v1.6.10：多选态菜单只围绕勾选集合（导出 + 删除/移除），作用域唯一；未勾选时两项禁用。
  // 播放列表视图的「移除」只从当前列表摘除曲目，不删除音频文件。
  if (state.multiSelect) {
    const n = state.checkedIds.size;
    const dis = n === 0 ? 'disabled data-tip="' + esc(t('ctx.select_first', { _fallback: '请先勾选歌曲' })) + '"' : '';
    $('ctx-menu-items').innerHTML = view === 'playlists'
      ? ctxItem(ICON_EXPORT, t('ctx.export', { _fallback: '导出/转码歌曲' }), 'export', dis)
        + ctxItem(ICON.minusCircle, t('ctx.remove', { _fallback: '移除' }), 'remove', dis)
      : ctxItem(ICON_EXPORT, t('ctx.export', { _fallback: '导出/转码歌曲' }), 'export', dis)
        + ctxItem(ICON.trash, t('ctx.delete', { _fallback: '删除歌曲' }), 'delete', dis, true);
    return;
  }
  let html = ctxItem(ICON.play, t('ctx.play', { _fallback: '播放' }), 'play') + ctxItem(ICON.next, t('ctx.enqueue', { _fallback: '下一首播放' }), 'enqueue');
  html += '<div class="ctx-sep"></div>';
  // v1.5.1：播放列表清单收进二级浮层，主菜单高度恒定不随列表数量膨胀。
  html += '<button type="button" class="ctx-item ctx-sub-trigger" data-ctx-act="add-submenu"' +
    ' aria-haspopup="menu" aria-expanded="false">' +
    '<span class="ctx-icon">' + ICON.plus + '</span><span class="ctx-label">' + esc(t('ctx.add_submenu', { _fallback: '添加到播放列表' })) + '</span>' +
    '<span class="ctx-arrow">' + ICON.chevronRight + '</span></button>';
  if (view === 'playlists') {
    html += '<div class="ctx-sep"></div>' + ctxItem(ICON.minusCircle, t('ctx.remove_from_playlist', { _fallback: '从本播放列表移除' }), 'remove');
  }
  html += '<div class="ctx-sep"></div>';
  html += ctxItem(ICON_EXPORT, t('ctx.export', { _fallback: '导出/转码歌曲' }), 'export') + '<div class="ctx-sep"></div>';
  html += ctxItem(ICON.folder, t('ctx.reveal', { _fallback: '打开文件所在位置' }), 'reveal')
    + ctxItem(ICON.copy, t('ctx.copy_info', { _fallback: '复制歌曲信息' }), 'copy')
    + ctxItem(ICON_EDIT, t('ctx.edit_tags', { _fallback: '编辑歌曲信息' }), 'edit-tags');
  // v0.21.32：单曲重建特征（分析/套用解耦——套用开关关着也可重建，特征落盘备用）。
  html += ctxItem(ICON.refresh, t('ctx.reanalyze_feature', { _fallback: '重建歌曲特征' }), 'reanalyze-feature');
  // v1.6.10：播放列表视图不提供「删除歌曲 / 黑名单」，避免误删音频文件，
  // 只保留上方「从本播放列表移除」与行尾「移除」同一口径。
  if (view !== 'playlists') {
    html += '<div class="ctx-sep"></div>' + ctxItem(ICON.ban, t('blacklist.ctx_add'), 'blacklist', '', true);
    html += ctxItem(ICON.trash, t('ctx.delete', { _fallback: '删除歌曲' }), 'delete', '', true);
  }
  $('ctx-menu-items').innerHTML = html;
}

// v1.3.20：fixed 浮层统一以布局视口（documentElement.clientWidth/Height，与
// getBoundingClientRect 同源）为边界；跨屏 DPI / 分辨率切换时避免用旧 innerWidth 钳新坐标。
function fixedViewportSize() {
  const de = document.documentElement;
  return {
    w: (de && de.clientWidth) || window.innerWidth,
    h: (de && de.clientHeight) || window.innerHeight
  };
}
function positionTrackContextMenu(x, y, anchorEl, menu) {
  menu = menu || (!$('track-context-menu').hidden ? $('track-context-menu') : $('trash-context-menu'));
  if (!menu) return;
  const gap = 8;
  const vp = fixedViewportSize();
  const r = anchorEl && anchorEl.isConnected && anchorEl.getBoundingClientRect
    ? anchorEl.getBoundingClientRect() : null;
  // 光标优先；仅当事件坐标有限、在视口内且落在被右键元素邻域内才采信。
  // 跨屏缩放 / 分辨率切换导致 clientX/Y 与布局视口不同步、键盘 Shift+F10 给 0,0 时，
  // 一律回退到锚点（行左侧 +24、行底沿），不再钉死窗口左上角。
  const valid = Number.isFinite(x) && Number.isFinite(y) &&
    x >= 0 && x <= vp.w && y >= 0 && y <= vp.h;
  const nearAnchor = !!r && valid &&
    x >= r.left - 24 && x <= r.right + 24 && y >= r.top - 24 && y <= r.bottom + 24;
  let px = nearAnchor ? x : (r ? r.left + 24 : gap);
  let py = nearAnchor ? y : (r ? r.bottom : gap);
  const w = menu.offsetWidth || 240;
  const h = menu.offsetHeight || 360;
  menu.style.left = Math.round(Math.max(gap, Math.min(px, vp.w - w - gap))) + 'px';
  menu.style.top = Math.round(Math.max(gap, Math.min(py, vp.h - h - gap))) + 'px';
}

function closeTrackContextMenu() {
  $('track-context-menu').hidden = true;
  $('pl-context-menu').hidden = true;
  plCtxRow = null;
  ctxTrack = null;
  ctxReturnFocus = null;
  closeCtxPlaylistSubmenu();
  closeTrashContextMenu();
}

// ---------- 播放列表二级浮层（v1.5.1）----------
let ctxSubOpen = false;
let ctxSubHoverTimer = null;
let ctxSubLeaveTimer = null;
let ctxSubReq = 0;

function clearCtxSubTimers() {
  clearTimeout(ctxSubHoverTimer); ctxSubHoverTimer = null;
  clearTimeout(ctxSubLeaveTimer); ctxSubLeaveTimer = null;
}

function renderCtxPlaylistSubmenu(lists) {
  let html = ctxItem(ICON.plus, t('ctx.new_and_add', { _fallback: '新建播放列表并加入' }), 'new') + '<div class="ctx-sep"></div>';
  if (lists && lists.length) {
    lists.forEach((pl) => {
      html += ctxItem(ICON.plus, pl.name || '未命名列表', 'add', `data-pl-id="${Number(pl.id)}"`);
    });
  } else {
    html += '<div class="ctx-empty">暂无播放列表，可新建</div>';
  }
  $('ctx-playlist-submenu-items').innerHTML = html;
}

function positionCtxPlaylistSubmenu() {
  const sub = $('ctx-playlist-submenu');
  const main = $('track-context-menu');
  const trig = $('ctx-menu-items').querySelector('[data-ctx-act="add-submenu"]');
  if (!sub || !main || sub.hidden) return;
  const vp = fixedViewportSize();
  const gap = 8;
  const mr = main.getBoundingClientRect();
  const tr = trig ? trig.getBoundingClientRect() : mr;
  const sw = sub.offsetWidth || 224;
  const sh = sub.offsetHeight || 200;
  // 右侧放不下则翻到主菜单左侧；纵向按触发项对齐并钳制在视口内。
  let left = mr.right + 2;
  if (left + sw + gap > vp.w) left = mr.left - sw - 2;
  left = Math.max(gap, Math.min(left, vp.w - sw - gap));
  const top = Math.max(gap, Math.min(tr.top, vp.h - sh - gap));
  sub.style.left = Math.round(left) + 'px';
  sub.style.top = Math.round(top) + 'px';
}

async function openCtxPlaylistSubmenu() {
  const sub = $('ctx-playlist-submenu');
  if (!sub || $('track-context-menu').hidden || ctxSubOpen) return;
  clearCtxSubTimers();
  ctxSubOpen = true;
  // 先用内存中的列表瞬时呈现，再拉最新列表校验，主菜单不会因异步补齐而跳动。
  renderCtxPlaylistSubmenu(state.playlists || []);
  sub.hidden = false;
  const trig = $('ctx-menu-items').querySelector('[data-ctx-act="add-submenu"]');
  if (trig) trig.setAttribute('aria-expanded', 'true');
  positionCtxPlaylistSubmenu();
  const seq = ++ctxSubReq;
  const { data } = await api('/api/playlists');
  if (seq !== ctxSubReq || !ctxSubOpen || $('track-context-menu').hidden || !ctxTrack) return;
  renderCtxPlaylistSubmenu((data && data.playlists) || []);
  positionCtxPlaylistSubmenu();
}

function closeCtxPlaylistSubmenu() {
  clearCtxSubTimers();
  ctxSubReq++;
  ctxSubOpen = false;
  const sub = $('ctx-playlist-submenu');
  if (sub) sub.hidden = true;
  const trig = $('ctx-menu-items').querySelector('[data-ctx-act="add-submenu"]');
  if (trig) trig.setAttribute('aria-expanded', 'false');
}

function openTrackContextMenu(e, t, view, tr) {
  if (!t || !(Number(t.local_id) > 0)) return;
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  e.preventDefault();
  e.stopPropagation();
  closeCtxPlaylistSubmenu();
  const id = Number(t.local_id);
  ctxTrack = { id: id, track: t, view: view, x: e.clientX, y: e.clientY, anchor: tr };
  // v1.7.15：队列行不是曲库表格行，跳过 selectTrack() 避免污染主界面选中上下文。
  if (view !== 'queue') selectTrack(t, tr);
  $('ctx-track-name').textContent = (t.name || '未命名') + (t.artist ? ' — ' + t.artist : '');
  renderTrackContextMenu(view);
  $('track-context-menu').hidden = false;
  positionTrackContextMenu(ctxTrack.x, ctxTrack.y, ctxTrack.anchor, $('track-context-menu'));
  ctxReturnFocus = tr || (e.target && e.target.closest ? e.target.closest('tr[data-id]') : null);
  // 打开即把焦点移到首个可用菜单项，键盘用户可直接 ↑/↓ 导航。
  focusCtxMenuItem($('ctx-menu-items'), 'Home');
}

function ctxPost(path, body) {
  return api(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

// ---------- v1.5.0：编辑歌曲信息（内置，右键菜单入口，点保存才写回文件标签）----------
let tagEditorId = null;
let tagEditorBusy = false;

function setTagEditorHint(msg, isError) {
  const el = $('tag-editor-hint');
  if (!el) return;
  el.textContent = msg;
  el.classList.toggle('is-error', !!isError);
}

function closeTagEditor() {
  const modal = $('tag-editor-modal');
  if (modal) modal.hidden = true;
  tagEditorId = null;
  tagEditorBusy = false;
  const save = $('tag-editor-save');
  if (save) save.disabled = false;
}
$('tag-editor-cancel').addEventListener('click', closeTagEditor);
$('tag-editor-save').addEventListener('click', saveTagEditor);
$('tag-editor-modal').addEventListener('click', (e) => {
  if (e.target === $('tag-editor-modal')) closeTagEditor();
});

async function openTagEditor(id) {
  if (!id) return;
  const modal = $('tag-editor-modal');
  if (!modal) return;
  tagEditorId = id;
  setTagEditorHint('读取文件标签中…', false);
  modal.hidden = false;
  const { data } = await api('/api/tracks/' + id + '/tags');
  if (tagEditorId !== id || modal.hidden) return;
  if (!data || !data.ok) {
    setTagEditorHint((data && data.error) || '读取歌曲信息失败', true);
    return;
  }
  const tg = data.tags || {};
  const fill = (fid, v) => { const el = $(fid); if (el) el.value = v == null ? '' : String(v); };
  fill('tag-title', tg.title || '');
  fill('tag-artist', tg.artist || '');
  fill('tag-album', tg.album || '');
  fill('tag-genre', tg.genre || '');
  fill('tag-year', tg.year);
  fill('tag-track', tg.track);
  fill('tag-disc', tg.disc);
  setTagEditorHint('保存后将直接写回音频文件标签，取消不改动文件。', false);
  const titleEl = $('tag-title');
  if (titleEl) setTimeout(() => { titleEl.focus(); titleEl.select(); }, 0);
}

function tagEditorCollect() {
  const val = (fid) => { const el = $(fid); return el ? el.value.trim() : ''; };
  return {
    title: val('tag-title'), artist: val('tag-artist'), album: val('tag-album'),
    genre: val('tag-genre'), year: val('tag-year'), track: val('tag-track'), disc: val('tag-disc'),
  };
}

/** 当前播放曲写完后强制重载最新文件字节，续回原位（防标签头长度变化导致缓冲错位）。 */
function reloadPlayingAudio(id, pos, wasPlaying) {
  pendingResumeMs = 0;
  audio.removeAttribute('src');
  audio.load();
  audio.src = '/api/audio/' + id;
  const onMeta = () => {
    audio.removeEventListener('loadedmetadata', onMeta);
    const dur = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : pos;
    try { audio.currentTime = Math.max(0, Math.min(pos, dur - 0.1)); } catch (_) {}
    if (wasPlaying) enqueuePlay();
  };
  audio.addEventListener('loadedmetadata', onMeta);
}

async function refreshTagViews() {
  await reloadCurrentTracks();
  if (state.activeTab === 'albums' && typeof loadAlbums === 'function') await loadAlbums();
  if (state.activeTab === 'artists' && typeof loadArtists === 'function') await loadArtists();
  if (state.currentPlaylist && typeof loadPlaylistTracks === 'function') {
    await loadPlaylistTracks(state.currentPlaylist.id);
  }
}

async function saveTagEditor() {
  if (tagEditorBusy || !tagEditorId) return;
  const id = tagEditorId;
  const patch = tagEditorCollect();
  if (!patch.title) { setTagEditorHint('歌名不能为空', true); return; }
  const pb = state.playback;
  const isCurrent = Number(pb.queue[pb.index]) === Number(id);
  const pos = Number.isFinite(audio.currentTime) ? audio.currentTime : 0;
  const wasPlaying = !audio.paused;
  // 正在播放目标曲：先暂停，避免写标签改变文件头长度后 Range 读错位触发 audio error 剔除队列。
  if (isCurrent) audio.pause();
  tagEditorBusy = true;
  const saveBtn = $('tag-editor-save');
  if (saveBtn) saveBtn.disabled = true;
  setTagEditorHint('保存中…', false);
  let res = { data: null };
  try {
    res = await api('/api/tracks/' + id + '/tags', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(patch),
    });
  } catch (_) {}
  tagEditorBusy = false;
  if (saveBtn) saveBtn.disabled = false;
  if (!res.data || !res.data.ok) {
    setTagEditorHint((res.data && res.data.error) || '保存失败，原文件未改动', true);
    if (isCurrent) reloadPlayingAudio(id, pos, wasPlaying);
    return;
  }
  closeTagEditor();
  // 播放栏与 playstate 缓存的 meta 同步，否则仍显示旧歌名/歌手
  if (pb.meta) pb.meta[id] = { name: patch.title, artist: patch.artist, genre: patch.genre };
  setNowPlayingTitle(patch.title + (patch.artist ? ' — ' + patch.artist : ''), id);
  if (state.nowViewOpen) syncNowViewMeta();
  const npImg = $('np-cover') && $('np-cover').querySelector('img');
  if (npImg) npImg.src = '/api/cover/' + Number(id) + '?v=' + Date.now();
  savePlaystate();
  await refreshTagViews();
  if (isCurrent) reloadPlayingAudio(id, pos, wasPlaying);
  setHint(res.data.blacklist_hit ? '已保存歌曲信息（命中黑名单规则）' : '已保存歌曲信息');
}

async function runTrackContextAction(act, btn) {
  const ctx = ctxTrack;
  if (!ctx) return;
  const id = ctx.id;
  const t = ctx.track;
  const view = ctx.view;
  closeTrackContextMenu();

  // v1.7.19：队列右键六项——单曲循环同步播放栏模式按钮，四项位置操作复用双快照重排。
  if (view === 'queue') {
    const pb = state.playback;
    if (act === 'repeat-one') { setPlayMode(pb.mode === 'loop-one' ? 'sequential' : 'loop-one'); return; }
    const pos = pb.queue.indexOf(id);
    if (act === 'move-up') { if (pos > 0) moveQueueItemTo(id, pos - 1); return; }
    if (act === 'move-down') { if (pos >= 0 && pos < pb.queue.length - 1) moveQueueItemTo(id, pos + 1); return; }
    if (act === 'move-top') { moveQueueItemTo(id, 0); return; }
    if (act === 'move-bottom') { moveQueueItemTo(id, pb.queue.length - 1); return; }
    if (act === 'remove-from-queue') { removeFromQueue(id); return; }
  }
  if (act === 'play') { playTrack(t, view); return; }
  if (act === 'enqueue') { enqueueNext(id, view); return; }

  if (act === 'add' || act === 'new') {
    let plId = Number(btn.dataset.plId);
    if (act === 'new') {
      const name = await showDialog({
        title: '新建播放列表',
        text: `将把「${t.name || '未命名'}」加入新建的播放列表。`,
        input: true, value: '', okText: '创建并加入',
      });
      if (!name || !String(name).trim()) return;
      const created = await ctxPost('/api/playlists', { name: String(name).trim() });
      if (!created.data || !created.data.ok) {
        setHint((created.data && created.data.error) || '新建播放列表失败');
        return;
      }
      plId = Number(created.data.id);
      await loadPlaylists();
    }
    const added = await ctxPost('/api/playlists/' + plId + '/add', { local_id: id });
    if (!added.data || !added.data.ok) {
      setHint((added.data && added.data.error) || '加入播放列表失败');
      return;
    }
    await loadPlaylists();
    // 加入动作可能来自曲库 / 专辑 / 歌手任意视图：只要目标列表正是当前已打开的列表，
    // 就必须刷新右侧曲目表格，否则切回播放列表页看到的仍是旧快照。
    if (state.currentPlaylist && Number(state.currentPlaylist.id) === plId) {
      await loadPlaylistTracks(plId);
    }
    setHintOk(`「${t.name || '未命名'}」已加入播放列表`);
    return;
  }

  if (act === 'remove') {
    if (state.multiSelect && view === 'playlists') {
      await removeTracksFromCurrentPlaylist(Array.from(state.checkedIds));
    } else {
      await removeFromPlaylist(id);
    }
    return;
  }

  // v1.8.11：非多选态右键「导出歌曲」直接导出该首（不再先切多选）；多选态作用于勾选集合，与删除作用域一致。
  if (act === 'export' || act === 'delete') {
    const ids = state.multiSelect ? Array.from(state.checkedIds) : [id];
    if (act === 'export') {
      await exportTracksFlow(ids, state.multiSelect ? '勾选歌曲' : '单曲');
    } else if (state.multiSelect) {
      await deleteTracksFlow(ids);
    } else {
      // v1.6.2：单曲删除并入统一表格确认弹窗与 /api/tracks/delete-batch。
      await deleteTracksFlow([id]);
    }
    return;
  }

  if (act === 'reveal') {
    const r = await ctxPost('/api/tracks/reveal', { local_id: id });
    setHint((r.data && r.data.ok) ? '已在资源管理器中定位文件' : ((r.data && r.data.error) || '定位失败'));
    return;
  }

  if (act === 'edit-tags') { openTagEditor(id); return; }

  if (act === 'copy') {
    const text = (t.name || '未命名') + (t.artist ? ' — ' + t.artist : '') + (t.album ? '，' + t.album : '');
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement('textarea');
        ta.value = text; ta.style.position = 'fixed'; ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        ta.remove();
      }
      setHintOk('已复制歌曲信息');
    } catch (err) {
      setHint('复制失败：' + (err && err.message ? err.message : err));
    }
    return;
  }

  // v0.21.32：单曲重建特征——分析/套用解耦，无论「按曲风自动套用」开关如何都照常重建。
  if (act === 'reanalyze-feature') {
    setHint('正在重建「' + (t.name || '未命名') + '」的特征…');
    const r = await ctxPost('/api/eq-analysis/reanalyze-track', { local_id: id });
    if (r.data && r.data.ok) {
      setHintOk('已重新排队「' + (t.name || '未命名') + '」的特征分析，完成后自动生效');
    } else {
      const reason = r.data && r.data.reason;
      setHint(reason === 'no_library' ? '请先配置曲库'
        : reason === 'not_found' ? '歌曲不在曲库中'
        : (r.data && r.data.error) || '重建特征失败');
    }
    return;
  }

  if (act === 'blacklist') { await confirmDeleteTrack(id, t, view, true); }
}

async function confirmDeleteTrack(id, tr, view, blacklist) {
  const detail = await api('/api/track/' + id);
  const trx = (detail.data && detail.data.track) || tr;
  const path = trx.file_path || '';
  const songName = tr.name || '未命名';
  // v0.25.0：A 版重排——标题即歌名，正文分区弱化；所有动态值经 esc 转义。
  // v1.4.0：加入黑名单复用本确认框，正文补「同标记不再入库/播放」说明。
  // 注意：局部参数不可命名 t，否则遮蔽全局 i18n 函数 t()。
  const html = '<div class="del-confirm">' +
    '<div class="del-lead">' + (blacklist ? t('blacklist.confirm_lead') : '即将删除歌曲文件') + '</div>' +
    (path ? '<div class="del-path-box" data-tip="' + esc(path) + '">' + esc(path) + '</div>' : '') +
    '<div class="del-note">文件将移入曲库回收站</div>' +
    (blacklist ? '<div class="del-note">' + t('blacklist.confirm_note') + '</div>' : '') +
    '<div class="del-note">同步删除播放列表引用</div>' +
    '</div>';
  const ok = await showDialog({
    title: (blacklist ? t('blacklist.ctx_add') : '删除歌曲') + '：' + songName,
    titleAccent: true,
    html,
    okText: blacklist ? t('blacklist.ctx_add') : '移入回收站',
  });
  if (!ok) return;
  const res = await ctxPost(blacklist ? '/api/tracks/blacklist' : '/api/tracks/delete', { local_id: id });
  if (!res.data || !res.data.ok) {
    setHint((res.data && res.data.error) || (blacklist ? '加入黑名单失败' : '删除失败'));
    return;
  }
  dropFromPlaybackQueue(id);
  await refreshAfterTrackDelete(id, view);
  refreshTrashBadge();
  setHintOk((blacklist ? t('blacklist.added') : '已删除') + '「' + (tr.name || '未命名') + '」' +
    (res.data.playlists_affected ? '，并从 ' + res.data.playlists_affected + ' 个列表移除' : '') +
    (res.data.trashed ? '；已移入回收站' : ''));
}

// ========== v0.25.0 歌曲回收站 ==========
function trashReasonLabel(r) { return r === 'auto_replace' ? '自动替换' : (r === 'blacklist' ? t('trash.reason_blacklist') : '主动删除'); }
function trashSourceLabel(s, label) {
  if (label) return label;
  if (s === 'local_scan') return '本地曲库';
  if (s === 'drop_inbox') return '拖入';
  return s || '未指定来源';
}
function trashTimeLabel(ms) {
  if (!ms) return '';
  const d = new Date(ms);
  const p = (n) => String(n).padStart(2, '0');
  return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()) +
    ' ' + p(d.getHours()) + ':' + p(d.getMinutes());
}
function trashToast(msg) { if (msg) setHintOk(msg); }

let trashEntries = [];
let blacklistEntries = [];
const isBlacklistMode = () => state.trashMode === 'blacklist';
function renderTrash(entries) {
  const body = $('trash-body');
  if (!body) return;
  if (window.hideTrackHoverCard) window.hideTrackHoverCard(); // 行重建前收口，避免旧行浮窗残留
  if (arguments.length) state.sortBase.trash = entries || [];
  trashEntries = sortRows(state.sortBase.trash || [], 'trash', TRASH_SORT_FIELDS);
  const empty = $('trash-empty-state');
  const count = $('trash-count');
  if (count) count.textContent = '共 ' + trashEntries.length + ' 首';
  if (empty) empty.hidden = trashEntries.length > 0;
  if (trashPreview && !trashEntries.some((e) => e.id === trashPreview.id)) stopTrashPreview();
  if (!trashEntries.length) { body.innerHTML = ''; syncTrashSelection(); syncTrashPreviewUI(); return; }
  const restoreSvg = ICON.restore;
  const trashSourceCell = (e) => {
    const label = trashSourceLabel(e.source_kind, e.source_label);
    const title = (e.source_kind && e.source_kind !== label) ? label + '（' + e.source_kind + '）' : label;
    return '<td data-tip="' + esc(title) + '">' + esc(label) + '</td>';
  };
  const delSvg = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 6h18M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2M19 6l-1 14a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1L5 6"/></svg>';
  body.innerHTML = trashEntries.map((e) => {
    const manual = e.reason !== 'auto_replace';
    const restoreBtn = manual
      ? '<button class="md-btn icon-btn" type="button" data-trash-act="restore" data-id="' + esc(e.id) + '" data-tip="恢复" aria-label="恢复">' + restoreSvg + '</button>'
      : '<button class="md-btn icon-btn" type="button" data-trash-act="restore" data-id="' + esc(e.id) + '" disabled data-tip="自动替换的旧版本不支持恢复" aria-label="不支持恢复">' + restoreSvg + '</button>';
    const unblockBtn = e.blacklisted
      ? '<button class="md-btn icon-btn" type="button" data-trash-act="unblock" data-id="' + esc(e.id) + '" data-tip="' + esc(t('blacklist.unblock_tip')) + '" aria-label="' + esc(t('blacklist.unblock')) + '">' + ICON.ban + '</button>'
      : '<button class="md-btn icon-btn" type="button" data-trash-act="unblock" data-id="' + esc(e.id) + '" disabled data-tip="' + esc(t('blacklist.not_in')) + '" aria-label="' + esc(t('blacklist.unblock')) + '">' + ICON.ban + '</button>';
    return '<tr data-id="' + esc(e.id) + '">' +
      '<td class="trash-check-col"><input type="checkbox" class="trash-row-check" aria-label="选择" /></td>' +
      '<td class="trash-name" data-tip="' + esc(e.name) + '">' + esc(e.name) + '</td>' +
      '<td class="trash-artist-col" data-tip="' + esc(e.artist || '') + '">' + esc(e.artist || '') + '</td>' +
      trashSourceCell(e) +
      '<td><span class="trash-reason ' + (manual ? 'manual' : 'auto') + '" data-tip="' + esc(trashReasonLabel(e.reason)) + '">' + trashReasonLabel(e.reason) + '</span>' +
      (e.blacklisted && e.reason !== 'blacklist' ? '<span class="trash-blacklisted-tag">' + esc(t('blacklist.tag')) + '</span>' : '') + '</td>' +
      '<td>' + esc(trashTimeLabel(e.deleted_at)) + '</td>' +
      '<td class="trash-op-col">' + restoreBtn + unblockBtn +
      '<button class="md-btn icon-btn danger" type="button" data-trash-act="forever" data-id="' + esc(e.id) + '" data-tip="彻底删除（不可恢复）" aria-label="彻底删除">' + delSvg + '</button>' +
      '</td></tr>';
    }).join('');
  syncTrashSelection();
  syncTrashPreviewUI();
  syncHoverRows(); // v1.3.26：回收站行补 tabindex=0，键盘焦点也能触发信息浮窗
}

// 选定态唯一真相：行内 checkbox；整行点击等价于切换勾选，胶囊与之一同同步。
function syncTrashRowCheck(cb, on) {
  cb.checked = on;
  const tr = cb.closest('tr[data-id]');
  if (tr) tr.classList.toggle('selected', on);
}
function syncTrashSelection() {
  const all = Array.from(document.querySelectorAll('#trash-body .trash-row-check'));
  const checked = all.filter((c) => c.checked);
  const allOn = all.length > 0 && checked.length === all.length;
  const checkAll = $('trash-check-all');
  if (checkAll) {
    checkAll.disabled = all.length === 0;
    checkAll.checked = allOn;
    checkAll.indeterminate = checked.length > 0 && !allOn;
  }
  const delSel = $('trash-delete-selected');
  if (delSel) {
    delSel.disabled = checked.length === 0;
    delSel.textContent = checked.length ? '删除选定 (' + checked.length + ')' : '删除选定';
  }
  const restorable = checked.filter((c) => {
    const tr = c.closest('tr[data-id]');
    return !!(tr && trashEntries.some((e) => e.id === tr.dataset.id && e.reason !== 'auto_replace'));
  }).length;
  const restSel = $('trash-restore-selected');
  if (restSel) {
    restSel.disabled = restorable === 0;
    restSel.textContent = restorable ? '恢复选定 (' + restorable + ')' : '恢复选定';
  }
  const blSel = $('blacklist-remove-selected');
  if (blSel) {
    blSel.disabled = checked.length === 0;
    blSel.textContent = checked.length ? t('blacklist.remove_selected') + ' (' + checked.length + ')' : t('blacklist.remove_selected');
  }
}

// v1.3.17：回收站弹窗开关（rail 图标可再次点击关闭，Esc 同效）。
function openTrashModal() {
  if (!$('trash-modal').hidden) { closeTrashModal(); return; }
  closeTrackContextMenu();
  closeDuplicatesDialog();
  setTrashMode('trash');
  $('trash-modal').hidden = false;
  applyTrashColWidths();
  loadTrash();
}
function setTrashMode(mode) {
  state.trashMode = mode === 'blacklist' ? 'blacklist' : 'trash';
  const bl = isBlacklistMode();
  document.querySelectorAll('[data-trash-only]').forEach((el) => { el.hidden = bl; });
  document.querySelectorAll('[data-blacklist-only]').forEach((el) => { el.hidden = !bl; });
  document.querySelectorAll('[data-trash-mode]').forEach((btn) => {
    const on = btn.dataset.trashMode === state.trashMode;
    btn.classList.toggle('is-active', on);
    btn.setAttribute('aria-selected', on ? 'true' : 'false');
  });
  $('trash-head').hidden = bl;
  $('blacklist-head').hidden = !bl;
  $('trash-table').classList.toggle('blacklist-mode', bl);
  const tip = $('trash-tip');
  if (tip) tip.textContent = bl ? t('blacklist.tip') : (state.trashAutoClean ? '超 30 天自动彻底删除' : '自动清理已关闭');
  const empty = $('trash-empty-state');
  if (empty) empty.textContent = bl ? t('blacklist.empty') : '回收站是空的';
  const closeBtn = $('trash-close');
  if (closeBtn) {
    closeBtn.dataset.tip = bl ? '关闭黑名单（Esc）' : '关闭回收站（Esc）';
    closeBtn.setAttribute('aria-label', bl ? '关闭黑名单' : '关闭回收站');
  }
  if (bl) {
    $('trash-table').querySelectorAll('thead th[data-trash-col]').forEach((th) => { th.style.width = ''; });
    stopTrashPreview();
    renderBlacklist();
  } else {
    applyTrashColWidths();
    renderTrash();
  }
  syncTrashHeadSort();
}
function renderBlacklist() {
  const body = $('trash-body');
  if (!body) return;
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  if (state.sortBase.blacklist) blacklistEntries = sortRows(state.sortBase.blacklist, 'blacklist', BLACKLIST_SORT_FIELDS);
  const count = $('trash-count');
  const empty = $('trash-empty-state');
  if (count) count.textContent = '共 ' + blacklistEntries.length + ' 条';
  if (empty) empty.hidden = blacklistEntries.length > 0;
  if (!blacklistEntries.length) { body.innerHTML = ''; syncTrashSelection(); syncTrashPreviewUI(); return; }
  body.innerHTML = blacklistEntries.map((rule) => {
    // 关联状态由后端同键匹配：存在可恢复的回收站条目才可「还原歌曲」。
    const linked = trashEntries.find((e) => e.blacklist_key === rule.key && e.reason !== 'auto_replace');
    const status = linked
      ? '<span class="bl-status restorable" data-tip="' + esc(trashTimeLabel(linked.deleted_at)) + '">' + esc(t('blacklist.status_restorable')) + '</span>'
      : '<span class="bl-status only-rule" data-tip="' + esc(t('blacklist.status_only_rule_tip')) + '">' + esc(t('blacklist.status_only_rule')) + '</span>';
    const restoreBtn = linked
      ? '<button class="md-btn icon-btn" type="button" data-bl-act="restore" data-id="' + esc(linked.id) + '" data-tip="' + esc(t('blacklist.restore')) + '" aria-label="' + esc(t('blacklist.restore')) + '">' + ICON.restore + '</button>'
      : '<button class="md-btn icon-btn" type="button" data-bl-act="restore" disabled data-tip="' + esc(t('blacklist.status_only_rule_tip')) + '" aria-label="' + esc(t('blacklist.restore')) + '">' + ICON.restore + '</button>';
    return '<tr data-key="' + esc(rule.key) + '">' +
      '<td class="trash-check-col"><input type="checkbox" class="trash-row-check" aria-label="选择" /></td>' +
      '<td class="trash-name" data-tip="' + esc(rule.name) + '">' + esc(rule.name) + '</td>' +
      '<td class="trash-artist-col" data-tip="' + esc(rule.artist || '') + '">' + esc(rule.artist || '') + '</td>' +
      '<td data-tip="' + esc(rule.album || '') + '">' + esc(rule.album || '') + '</td>' +
      '<td>' + esc(trashTimeLabel(rule.created_at)) + '</td>' +
      '<td>' + status + '</td>' +
      '<td class="trash-op-col">' + restoreBtn +
      '<button class="md-btn icon-btn" type="button" data-bl-act="unblock" data-key="' + esc(rule.key) + '" data-tip="' + esc(t('blacklist.unblock')) + '" aria-label="' + esc(t('blacklist.unblock')) + '">' + ICON.ban + '</button>' +
      '</td></tr>';
  }).join('');
  syncTrashSelection();
  syncTrashPreviewUI();
  syncHoverRows();
}
function closeTrashModal() {
  $('trash-modal').hidden = true;
  closeTrashContextMenu();
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  stopTrashPreview();
}

// 列宽拖拽：与曲库同口径的百分比 map，松手 POST /api/ui-prefs 持久化；操作列锁死不可调。
const TRASH_COL_MIN = 48;
function applyTrashColWidths() {
  const table = $('trash-table');
  if (!table) return;
  table.querySelectorAll('thead th[data-trash-col]').forEach((th) => {
    // 操作列固定 94px 容纳「恢复 / 解除黑名单 / 彻底删除」三枚图标，不随持久化百分比缩放。
    if (th.dataset.trashCol === 'op') { th.style.width = ''; return; }
    const pct = state.trashColumnWidths[th.dataset.trashCol];
    if (pct) th.style.width = pct + '%';
  });
}
// 与后端 config::UiConfig::normalize_widths 同口径：单列 ≥ 4%，总和归一 100。
function normalizeTrashColWidths() {
  const keys = Object.keys(state.trashColumnWidths);
  keys.forEach((k) => { if (!isFinite(state.trashColumnWidths[k]) || state.trashColumnWidths[k] < 4) state.trashColumnWidths[k] = 4; });
  const sum = keys.reduce((a, k) => a + state.trashColumnWidths[k], 0);
  if (sum > 0 && Math.abs(sum - 100) > 0.01) {
    const scale = 100 / sum;
    keys.forEach((k) => { state.trashColumnWidths[k] = Math.round(state.trashColumnWidths[k] * scale * 100) / 100; });
  }
  const deficit = keys.reduce((a, k) => a + Math.max(0, 4 - state.trashColumnWidths[k]), 0);
  if (deficit > 0) {
    keys.forEach((k) => { state.trashColumnWidths[k] = Math.max(4, state.trashColumnWidths[k]); });
    const headroom = keys.reduce((a, k) => a + Math.max(0, state.trashColumnWidths[k] - 4), 0);
    if (headroom > 0) keys.forEach((k) => {
      state.trashColumnWidths[k] = Math.round((4 + Math.max(0, state.trashColumnWidths[k] - 4) * (headroom - deficit) / headroom) * 100) / 100;
    });
  }
}
async function saveTrashColumnWidths() {
  const { data } = await api('/api/ui-prefs', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ trash_column_widths: state.trashColumnWidths }),
  });
  if (!data || !data.ok) setHint((data && data.error) || '保存回收站列宽失败');
}
function setupTrashColumnResize() {
  const table = $('trash-table');
  if (!table) return;
  const cols = Array.from(table.querySelectorAll('thead th[data-trash-col]'));
  // 最后两列（删除时间、操作）不挂手柄 → 操作列宽度恒定
  cols.slice(0, -2).forEach((th, i) => {
    if (th.querySelector('.col-resizer')) return;
    th.classList.add('col-resizable');
    const handle = document.createElement('span');
    handle.className = 'col-resizer';
    handle.dataset.tip = t('player.drag_resize_col', { _fallback: '拖动调整列宽' });
    th.appendChild(handle);
    handle.addEventListener('mousedown', (e) => startTrashColResize(e, table, cols, i));
  });
  applyTrashColWidths();
}
function startTrashColResize(e, table, cols, idx) {
  const a = cols[idx], b = cols[idx + 1];
  if (!a || !b) return;
  e.preventDefault();
  e.stopPropagation();
  const startA = a.getBoundingClientRect().width, startB = b.getBoundingClientRect().width;
  const totalPx = Math.round(startA + startB);
  const pairMin = Math.min(TRASH_COL_MIN, Math.max(28, Math.floor(totalPx / 2) - 12));
  const startX = e.clientX, handle = e.currentTarget;
  handle.classList.add('active');
  document.body.classList.add('col-resizing');
  const onMove = (ev) => {
    let aPx = Math.round(startA + (ev.clientX - startX));
    let bPx = totalPx - aPx;
    if (bPx < pairMin) { bPx = pairMin; aPx = totalPx - bPx; }
    if (aPx < pairMin) { aPx = pairMin; bPx = totalPx - aPx; }
    a.style.width = aPx + 'px';
    b.style.width = bPx + 'px';
  };
  const onUp = () => {
    document.removeEventListener('mousemove', onMove);
    document.removeEventListener('mouseup', onUp);
    handle.classList.remove('active');
    document.body.classList.remove('col-resizing');
    const checkTh = table.querySelector('thead th.trash-check-col');
    const checkW = checkTh ? checkTh.getBoundingClientRect().width : 0;
    const total = Math.max(1, table.getBoundingClientRect().width - checkW);
    [[a, startA], [b, startB]].forEach(([col]) => {
      const key = col.dataset.trashCol;
      const pct = Math.round(col.getBoundingClientRect().width / total * 10000) / 100;
      state.trashColumnWidths[key] = Math.max(4, Math.min(40, pct));
    });
    normalizeTrashColWidths();
    applyTrashColWidths();
    saveTrashColumnWidths();
  };
  document.addEventListener('mousemove', onMove);
  document.addEventListener('mouseup', onUp);
}
setupTrashColumnResize();

// v1.0.0：回收站列表/角标各自守卫，旧响应不覆盖新删除结果。
let trashReq = 0;
let trashBadgeReq = 0;
async function loadTrash() {
  const seq = ++trashReq;
  // v1.0.0：30 天清理改显式 POST（GET 纯读）；toast 只认 POST 的 cleaned。
  const clean = await api('/api/trash/auto-clean', { method: 'POST' }).catch(() => ({ data: null }));
  const [r, b] = await Promise.all([
    api('/api/trash').catch(() => ({ data: null })),
    api('/api/blacklist').catch(() => ({ data: null })),
  ]);
  if (seq !== trashReq) return;
  const d = r.data || {};
  if (clean && clean.data && clean.data.cleaned > 0) {
    trashToast('已自动清理 ' + clean.data.cleaned + ' 首超过 30 天的歌曲');
  }
  state.sortBase.trash = d.entries || [];
  state.sortBase.blacklist = (b.data && b.data.entries) || [];
  trashEntries = sortRows(state.sortBase.trash, 'trash', TRASH_SORT_FIELDS);
  blacklistEntries = sortRows(state.sortBase.blacklist, 'blacklist', BLACKLIST_SORT_FIELDS);
  if (isBlacklistMode()) renderBlacklist();
  else renderTrash();
  syncTrashHeadSort();
  refreshTrashBadge();
}

// v1.4.0：仅解除黑名单规则，回收站条目与文件保持不动。
async function blacklistUnblock(key) {
  const r = await ctxPost('/api/blacklist/remove', { key });
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || t('blacklist.unblock_failed')); return; }
  setHintOk(t('blacklist.unblocked'));
  await loadTrash();
}
async function trashUnblock(id) {
  const e = trashEntries.find((x) => x.id === id);
  if (e && e.blacklist_key) await blacklistUnblock(e.blacklist_key);
}
async function trashAddBlacklist(entry) {
  const r = await ctxPost('/api/blacklist', {
    name: entry.name || '', artist: entry.artist || null, album: entry.album || null,
  });
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || t('blacklist.add_failed')); return; }
  setHintOk(t('blacklist.added_trash'));
  await loadTrash();
}
async function blacklistRemoveSelected() {
  const keys = Array.from(document.querySelectorAll('#trash-body .trash-row-check:checked'))
    .map((c) => { const tr = c.closest('tr[data-key]'); return tr ? tr.dataset.key : ''; })
    .filter(Boolean);
  if (!keys.length) return;
  const ok = await showDialog({
    title: t('blacklist.remove_selected'),
    text: t('blacklist.remove_selected_text', { count: keys.length }),
    okText: t('blacklist.unblock'),
  });
  if (!ok) return;
  let removed = 0;
  for (const key of keys) {
    const r = await ctxPost('/api/blacklist/remove', { key });
    if (r.data && r.data.ok) removed++;
  }
  if (removed > 0) setHintOk(t('blacklist.unblocked_count', { count: removed }));
  await loadTrash();
}
async function blacklistClear() {
  const ok = await showDialog({
    title: t('blacklist.clear_title'),
    text: t('blacklist.clear_text'),
    okText: t('blacklist.clear_ok'),
  });
  if (!ok) return;
  const r = await ctxPost('/api/blacklist/clear', {});
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || t('blacklist.clear_failed')); return; }
  if (r.data.removed > 0) setHintOk(t('blacklist.cleared', { count: r.data.removed }));
  await loadTrash();
}

async function refreshTrashBadge() {
  const seq = ++trashBadgeReq;
  const r = await api('/api/trash').catch(() => ({ data: null }));
  if (seq !== trashBadgeReq) return;
  const n = (r.data && r.data.entries) ? r.data.entries.length : 0;
  const badge = $('trash-badge');
  if (badge) { badge.textContent = String(n); badge.hidden = n === 0; }
}

async function trashRestore(id) {
  const wasBl = !!trashEntries.find((e) => e.id === id && e.blacklisted);
  const r = await ctxPost('/api/trash/restore', { id });
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || '恢复失败'); return; }
  setHintOk(wasBl ? '已解除黑名单并恢复到曲库' : '已恢复到曲库');
  await loadTrash();
  reloadCurrentTracks();
}

async function trashDeleteForever(id) {
  const ok = await showDialog({
    title: '彻底删除',
    text: '彻底删除后无法恢复，确定继续吗？',
    okText: '彻底删除',
  });
  if (!ok) return;
  const r = await ctxPost('/api/trash/delete-forever', { id });
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || '删除失败'); return; }
  if (r.data.removed > 0) setHintOk('已彻底删除 ' + r.data.removed + ' 首');
  await loadTrash();
}

async function trashEmpty() {
  const ok = await showDialog({
    title: '清空回收站',
    text: '清空后回收站内的歌曲将被彻底删除、无法恢复，确定继续吗？',
    okText: '清空',
  });
  if (!ok) return;
  const r = await ctxPost('/api/trash/empty', {});
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || '清空失败'); return; }
  if (r.data.removed > 0) setHintOk('已清空 ' + r.data.removed + ' 首');
  await loadTrash();
}

async function trashRestoreAll() {
  // v1.8.17：与 trashRestoreSelected 同口径跳过 auto_replace（后端拒绝恢复），并提示跳过数。
  const rows = Array.from(document.querySelectorAll('#trash-body tr[data-id]'));
  const allIds = rows.map((tr) => tr.dataset.id).filter(Boolean);
  const ids = allIds.filter((id) => trashEntries.some((e) => e.id === id && e.reason !== 'auto_replace'));
  const skipped = allIds.length - ids.length;
  if (!ids.length) {
    if (skipped > 0) setHint('自动替换的旧版本不支持恢复（跳过 ' + skipped + ' 首）');
    return;
  }
  let restored = 0;
  for (const id of ids) {
    const r = await ctxPost('/api/trash/restore', { id });
    if (r.data && r.data.ok) restored++;
  }
  if (restored > 0) {
    setHintOk('已恢复 ' + restored + ' 首' + (skipped > 0 ? '（跳过 ' + skipped + ' 首自动替换的旧版本）' : ''));
    reloadCurrentTracks();
  }
  await loadTrash();
}

// 恢复已选定的歌曲：只提交可恢复条目，跳过 auto_replace（后端拒绝恢复）。
async function trashRestoreSelected() {
  const checked = Array.from(document.querySelectorAll('#trash-body .trash-row-check:checked'))
    .map((c) => { const tr = c.closest('tr[data-id]'); return tr ? tr.dataset.id : ''; })
    .filter(Boolean);
  const ids = checked.filter((id) => trashEntries.some((e) => e.id === id && e.reason !== 'auto_replace'));
  if (!ids.length) return;
  const skipped = checked.length - ids.length;
  const ok = await showDialog({
    title: '恢复选定歌曲',
    text: '确定恢复已选定的 ' + ids.length + ' 首歌曲吗？' + (skipped > 0 ? '（跳过 ' + skipped + ' 首自动替换的旧版本，不支持恢复）' : ''),
    okText: '恢复',
  });
  if (!ok) return;
  let restored = 0;
  for (const id of ids) {
    const r = await ctxPost('/api/trash/restore', { id });
    if (r.data && r.data.ok) restored++;
  }
  if (restored > 0) { setHintOk('已恢复 ' + restored + ' 首'); reloadCurrentTracks(); }
  await loadTrash();
}

// 彻底删除已选定的歌曲（与 trashRestoreAll 同口径逐条提交，后端无批量端点）。
async function trashDeleteSelected() {
  const ids = Array.from(document.querySelectorAll('#trash-body .trash-row-check:checked'))
    .map((c) => { const tr = c.closest('tr[data-id]'); return tr ? tr.dataset.id : ''; })
    .filter(Boolean);
  if (!ids.length) return;
  const ok = await showDialog({
    title: '彻底删除选定歌曲',
    text: '彻底删除后无法恢复，确定删除已选定的 ' + ids.length + ' 首歌曲吗？',
    okText: '彻底删除',
  });
  if (!ok) return;
  let removed = 0;
  for (const id of ids) {
    const r = await ctxPost('/api/trash/delete-forever', { id });
    if (r.data && r.data.ok) removed += Number(r.data.removed) || 0;
  }
  if (removed > 0) setHintOk('已彻底删除 ' + removed + ' 首');
  await loadTrash();
}

// 行内操作事件委托（恢复 / 彻底删除）+ 整行勾选 + 表头全选复选框 / 删除选定胶囊。
$('trash-body').addEventListener('click', (e) => {
  const blBtn = e.target.closest('[data-bl-act]');
  if (blBtn) {
    if (blBtn.dataset.blAct === 'restore') trashRestore(blBtn.dataset.id);
    else if (blBtn.dataset.blAct === 'unblock') blacklistUnblock(blBtn.dataset.key);
    return;
  }
  const btn = e.target.closest('[data-trash-act]');
  if (btn) {
    const id = btn.dataset.id;
    if (btn.dataset.trashAct === 'restore') trashRestore(id);
    else if (btn.dataset.trashAct === 'forever') trashDeleteForever(id);
    else if (btn.dataset.trashAct === 'unblock') trashUnblock(id);
    return;
  }
  if (e.target.closest('input.trash-row-check')) return;
  const tr = e.target.closest('tr[data-id], tr[data-key]');
  if (!tr) return;
  const cb = tr.querySelector('.trash-row-check');
  if (!cb) return;
  syncTrashRowCheck(cb, !cb.checked);
  syncTrashSelection();
});
$('trash-body').addEventListener('change', (e) => {
  if (!e.target.classList.contains('trash-row-check')) return;
  syncTrashRowCheck(e.target, e.target.checked);
  syncTrashSelection();
});
$('trash-body').addEventListener('contextmenu', (e) => {
  if (isBlacklistMode()) {
    const tr = e.target.closest('tr[data-key]');
    const rule = tr && blacklistEntries.find((x) => x.key === tr.dataset.key);
    if (rule) openBlacklistContextMenu(e, rule);
    return;
  }
  const tr = e.target.closest('tr[data-id]');
  if (!tr) return;
  const entry = trashEntries.find((x) => x.id === tr.dataset.id);
  if (entry) openTrashContextMenu(e, entry);
});
$('trash-body').addEventListener('dblclick', (e) => {
  if (e.target.closest('input, [data-trash-act], [data-bl-act]')) return;
  if (isBlacklistMode()) {
    const tr = e.target.closest('tr[data-key]');
    const rule = tr && blacklistEntries.find((x) => x.key === tr.dataset.key);
    const linked = rule && trashEntries.find((x) => x.blacklist_key === rule.key && x.reason !== 'auto_replace');
    if (linked) trashPreviewEntry(linked);
    return;
  }
  const tr = e.target.closest('tr[data-id]');
  if (!tr) return;
  const entry = trashEntries.find((x) => x.id === tr.dataset.id);
  if (entry) trashPreviewEntry(entry);
});
// v1.5.x：回收站 / 黑名单行键盘可达——Space 切勾选、Enter 试听（同双击）、Shift+F10 / ContextMenu 开菜单。
$('trash-body').addEventListener('keydown', (e) => {
  const isMenuKey = e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey);
  if (e.key !== 'Enter' && e.key !== ' ' && !isMenuKey) return;
  const target = e.target;
  const tr = target && target.closest ? target.closest('tr[data-id], tr[data-key]') : null;
  if (!tr) return;
  const inner = target.closest('input, button, textarea, select, a[href], [contenteditable], [tabindex]');
  if (inner && inner !== tr) return;
  if (!$('trash-context-menu').hidden) return;
  const cb = tr.querySelector('.trash-row-check');
  if (e.key === ' ') {
    if (!cb) return;
    e.preventDefault();
    syncTrashRowCheck(cb, !cb.checked);
    syncTrashSelection();
    return;
  }
  const synthetic = { clientX: -1, clientY: -1, target: tr, preventDefault() {}, stopPropagation() {} };
  if (isBlacklistMode()) {
    const rule = blacklistEntries.find((x) => x.key === tr.dataset.key);
    if (!rule) return;
    e.preventDefault();
    if (e.key === 'Enter') {
      const linked = trashEntries.find((x) => x.blacklist_key === rule.key && x.reason !== 'auto_replace');
      if (linked) trashPreviewEntry(linked);
    } else openBlacklistContextMenu(synthetic, rule);
    return;
  }
  const entry = trashEntries.find((x) => x.id === tr.dataset.id);
  if (!entry) return;
  e.preventDefault();
  if (e.key === 'Enter') trashPreviewEntry(entry);
  else openTrashContextMenu(synthetic, entry);
});
$('trash-check-all').addEventListener('change', (e) => {
  const on = e.target.checked;
  document.querySelectorAll('#trash-body .trash-row-check').forEach((c) => syncTrashRowCheck(c, on));
  syncTrashSelection();
});
$('blacklist-check-all').addEventListener('change', (e) => {
  const on = e.target.checked;
  document.querySelectorAll('#trash-body .trash-row-check').forEach((c) => syncTrashRowCheck(c, on));
  syncTrashSelection();
});
document.querySelectorAll('[data-trash-mode]').forEach((btn) => {
  btn.addEventListener('click', () => { setTrashMode(btn.dataset.trashMode); loadTrash(); });
});
$('blacklist-remove-selected').addEventListener('click', () => blacklistRemoveSelected());
$('blacklist-clear').addEventListener('click', () => blacklistClear());
$('trash-restore-selected').addEventListener('click', () => trashRestoreSelected());
$('trash-delete-selected').addEventListener('click', () => trashDeleteSelected());
$('trash-restore-all').addEventListener('click', () => trashRestoreAll());
$('trash-empty').addEventListener('click', () => trashEmpty());
$('trash-close').addEventListener('click', () => closeTrashModal());

// 回收站独立轻量右键菜单（仅播放 / 恢复 / 彻底删除），与曲库菜单互不干扰。
let trashCtxEntry = null;
function closeTrashContextMenu() {
  const m = $('trash-context-menu');
  if (m) m.hidden = true;
  trashCtxEntry = null;
}
function openTrashContextMenu(e, entry) {
  if (!entry) return;
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  e.preventDefault();
  e.stopPropagation();
  closeTrackContextMenu();
  trashCtxEntry = entry;
  $('trash-ctx-name').textContent = (entry.name || '未命名') + (entry.artist ? ' — ' + entry.artist : '');
  const manual = entry.reason !== 'auto_replace';
  let html = ctxItem(ICON.play, t('ctx.play', { _fallback: '播放' }), 'play');
  html += '<div class="ctx-sep"></div>';
  html += ctxItem(ICON.restore, t('ctx.restore', { _fallback: '恢复' }), 'restore', manual ? '' : 'disabled data-tip="' + esc(t('ctx.cannot_restore', { _fallback: '自动替换的旧版本不支持恢复' })) + '"');
  html += ctxItem(ICON.ban, entry.blacklisted ? t('blacklist.unblock') : t('blacklist.ctx_add'),
    entry.blacklisted ? 'unblock' : 'blacklist-add',
    entry.blacklisted ? '' : 'data-tip="' + esc(t('blacklist.ctx_add_tip')) + '"');
  html += ctxItem(ICON.trash, t('ctx.delete_forever', { _fallback: '彻底删除（不可恢复）' }), 'forever', '', true);
  $('trash-ctx-items').innerHTML = html;
  const menu = $('trash-context-menu');
  menu.hidden = false;
  const row = e.target && e.target.closest ? e.target.closest('tr[data-id]') : null;
  positionTrackContextMenu(e.clientX, e.clientY, row, menu);
  ctxReturnFocus = row;
  focusCtxMenuItem($('trash-ctx-items'), 'Home');
}
$('trash-ctx-items').addEventListener('click', (e) => {
  const btn = e.target.closest('[data-ctx-act]');
  if (!btn || btn.disabled || !trashCtxEntry) return;
  e.stopPropagation();
  const ctx = trashCtxEntry;
  const act = btn.dataset.ctxAct;
  closeTrashContextMenu();
  if (ctx.mode === 'blacklist') {
    if (act === 'play' && ctx.linked) trashPreviewEntry(ctx.linked);
    else if (act === 'restore' && ctx.linked) trashRestore(ctx.linked.id);
    else if (act === 'unblock') blacklistUnblock(ctx.rule.key);
    return;
  }
  const entry = ctx;
  if (act === 'play') trashPreviewEntry(entry);
  else if (act === 'restore') trashRestore(entry.id);
  else if (act === 'blacklist-add') trashAddBlacklist(entry);
  else if (act === 'unblock') trashUnblock(entry.id);
  else if (act === 'forever') trashDeleteForever(entry.id);
});
function openBlacklistContextMenu(e, rule) {
  if (!rule) return;
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  e.preventDefault();
  e.stopPropagation();
  closeTrackContextMenu();
  const linked = trashEntries.find((x) => x.blacklist_key === rule.key && x.reason !== 'auto_replace');
  trashCtxEntry = { mode: 'blacklist', rule, linked };
  $('trash-ctx-name').textContent = (rule.name || '未命名') + (rule.artist ? ' — ' + rule.artist : '');
  let html = ctxItem(ICON.play, '播放', 'play', linked ? '' : 'disabled data-tip="' + esc(t('blacklist.status_only_rule_tip')) + '"');
  html += '<div class="ctx-sep"></div>';
  html += ctxItem(ICON.restore, t('blacklist.restore'), 'restore', linked ? '' : 'disabled data-tip="' + esc(t('blacklist.status_only_rule_tip')) + '"');
  html += ctxItem(ICON.ban, t('blacklist.unblock'), 'unblock');
  $('trash-ctx-items').innerHTML = html;
  const menu = $('trash-context-menu');
  menu.hidden = false;
  const row = e.target && e.target.closest ? e.target.closest('tr[data-key]') : null;
  positionTrackContextMenu(e.clientX, e.clientY, row, menu);
  ctxReturnFocus = row;
  focusCtxMenuItem($('trash-ctx-items'), 'Home');
}

// 回收站私有试听：独立 <audio> + 底部试听条，主播放器队列 / 自动EQ / 歌词 / 封面全不介入。
let trashPreview = null; // { id, name, artist, url }
let trashPreviewSeq = 0;
function syncTrashPreviewUI() {
  const a = $('trash-preview-audio');
  const bar = $('trash-preview-bar');
  const wrap = $('trash-preview-bar-wrap');
  const toggle = $('trash-preview-toggle');
  const seek = $('trash-preview-seek');
  const time = $('trash-preview-time');
  const name = $('trash-preview-name');
  if (!a || !bar || !toggle || !seek || !time || !name) return;
  const active = !!trashPreview && a.dataset.url === trashPreview.url;
  if (wrap) wrap.hidden = isBlacklistMode(); // v1.4.1：黑名单模式不显示回收站私有试听条
  const playing = active && !a.paused;
  const dur = active && Number.isFinite(a.duration) && a.duration > 0 ? a.duration : 0;
  const cur = active && Number.isFinite(a.currentTime) ? a.currentTime : 0;
  toggle.disabled = !active;
  toggle.innerHTML = playing ? ICON.pause : ICON.play;
  toggle.dataset.tip = playing ? '暂停试听' : '试听';
  toggle.setAttribute('aria-label', playing ? '暂停试听' : '试听');
  seek.disabled = !active || !dur;
  const pct = dur ? Math.round(cur / dur * 1000) : 0;
  seek.value = String(pct);
  seek.style.setProperty('--dup-progress', (pct / 10) + '%');
  time.textContent = fmtDupTime(cur) + ' / ' + fmtDupTime(dur);
  name.textContent = active
    ? ((trashPreview.name || '未命名') + (trashPreview.artist ? ' — ' + trashPreview.artist : ''))
    : '双击歌曲或右键「播放」试听';
  document.querySelectorAll('#trash-body tr[data-id]').forEach((tr) => {
    tr.classList.toggle('is-previewing', active && tr.dataset.id === trashPreview.id);
  });
}
function stopTrashPreview() {
  const a = $('trash-preview-audio');
  trashPreviewSeq += 1;
  trashPreview = null;
  if (a) { a.pause(); a.removeAttribute('src'); a.load(); delete a.dataset.url; }
  syncTrashPreviewUI();
}
function trashPreviewEntry(entry) {
  const a = $('trash-preview-audio');
  if (!a || !entry) return;
  const url = '/api/trash/preview/' + encodeURIComponent(entry.id);
  const seq = ++trashPreviewSeq;
  if (trashPreview && trashPreview.url === url && !a.paused) {
    a.pause();
    syncTrashPreviewUI();
    return;
  }
  stopDuplicatePreview(); // 与重复处理试听互斥，避免双声
  if (a.dataset.url !== url) { a.dataset.url = url; a.src = url; }
  trashPreview = { id: entry.id, name: entry.name, artist: entry.artist, url };
  syncTrashPreviewUI();
  const played = a.play();
  if (played && typeof played.catch === 'function') {
    played.catch(() => {
      if (seq !== trashPreviewSeq || a.dataset.url !== url) return;
      setHint('试听失败');
      stopTrashPreview();
    });
  }
}
const trashAudio = $('trash-preview-audio');
if (trashAudio) {
  ['loadedmetadata', 'timeupdate', 'play', 'pause', 'ended', 'error'].forEach((ev) => {
    trashAudio.addEventListener(ev, () => {
      if (ev === 'ended' || ev === 'error') {
        if (ev === 'error' && trashPreview) setHint('试听失败');
        stopTrashPreview();
        return;
      }
      syncTrashPreviewUI();
    });
  });
}
$('trash-preview-toggle').addEventListener('click', () => {
  const a = $('trash-preview-audio');
  if (!a || !trashPreview) return;
  if (a.paused) { const p = a.play(); if (p && p.catch) p.catch(() => stopTrashPreview()); }
  else a.pause();
  syncTrashPreviewUI();
});
$('trash-preview-seek').addEventListener('input', (e) => {
  const a = $('trash-preview-audio');
  if (!a || !trashPreview || !Number.isFinite(a.duration) || a.duration <= 0) return;
  a.currentTime = Number(e.target.value) / 1000 * a.duration;
  syncTrashPreviewUI();
});
$('trash-preview-stop').addEventListener('click', () => stopTrashPreview());

// 开关回显：设置页 spin-seg 与回收站胶囊同源（state 为唯一真相）。
function syncTrashAuto(on) {
  syncSpinSeg('set-trash-auto-seg', !!on);
  const chip = $('trash-auto-chip');
  if (chip) {
    chip.classList.toggle('active', !!on);
    chip.setAttribute('aria-pressed', on ? 'true' : 'false');
  }
  const tip = $('trash-tip');
  if (tip && !isBlacklistMode()) tip.textContent = on ? '超 30 天自动彻底删除' : '自动清理已关闭';
}

async function setTrashAuto(on) {
  const prev = !!state.trashAutoClean;
  syncTrashAuto(on);
  const r = await api('/api/ui-prefs', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ trash_auto_clean: !!on }),
  }).catch(() => ({ data: null }));
  if (!r.data || !r.data.ok) {
    // 保存失败回滚到上次已确认的权威值（state 不提前改，避免回滚到未生效的新值）。
    syncTrashAuto(prev);
    setHint('保存自动清理设置失败');
  } else {
    // v1.8.17：保存成功后同步 state，后续失败回滚与重开弹窗回显才是最新值。
    state.trashAutoClean = !!on;
  }
}

// 两处开关绑定：设置页 seg + 回收站胶囊，均走 setTrashAuto。
bindSpinSeg('set-trash-auto-seg', (on) => setTrashAuto(on));
$('trash-auto-chip').addEventListener('click', () => {
  const turningOn = !($('trash-auto-chip').classList.contains('active'));
  setTrashAuto(turningOn);
});

// 删除曲目后从正在播放的队列里摘掉该 id；若删的正是当前曲则顺延到下一首。
function dropFromPlaybackQueue(id) {
  const pb = state.playback;
  if (!pb.queue || !pb.queue.length || pb.queue.indexOf(id) < 0) return;
  const curId = pb.queue[pb.index];
  const wasPlaying = !audio.paused;
  pb.queue = pb.queue.filter((x) => x !== id);
  pb.originalQueue = (pb.originalQueue || []).filter((x) => x !== id);
  delete pb.meta[id];
  if (!pb.queue.length) { clearQueue(); return; }
  const kept = pb.queue.indexOf(curId);
  pb.index = kept >= 0 ? kept : Math.min(pb.index, pb.queue.length - 1);
  if (curId !== pb.queue[pb.index]) {
    if (wasPlaying) playCurrent();
    else {
      cancelPendingPlay(); audio.removeAttribute('src');
      setPlayIcon(false);
      renderQueueUI(); savePlaystate();
    }
  } else {
    renderQueueUI(); savePlaystate();
  }
}

// 删除后刷新当前视图与分组计数，并清掉四页内存里残留的该曲，避免详情/队列显示脏数据。
async function refreshAfterTrackDelete(ids, view) {
  const delSet = new Set((Array.isArray(ids) ? ids : [ids]).map(Number));
  ['tracks', 'playlistTracks', 'albumTracks', 'artistTracks', 'favoriteTracks', 'sourceTracks'].forEach((k) => {
    state[k] = (state[k] || []).filter((x) => !delSet.has(Number(x.local_id)));
  });
  ['library', 'playlists', 'albums', 'artists', 'favorites', 'sources', 'search'].forEach((v) => {
    const sel = state.viewSelection[v];
    if (sel && sel.track && delSet.has(Number(sel.track.local_id))) state.viewSelection[v] = null;
  });
  if (state.current && delSet.has(Number(state.current.local_id))) state.current = null;
  if (view === 'library' || view === 'search') await reloadCurrentTracks();
  else if (view === 'favorites') await loadFavorites(true);
  else if (view === 'playlists' && state.currentPlaylist) await loadPlaylistTracks(state.currentPlaylist.id);
  else if (view === 'albums' && state.currentAlbum) await loadAlbumTracks(state.currentAlbum.name);
  else if (view === 'artists' && state.currentArtist) await loadArtistTracks(state.currentArtist.name);
  else if (view === 'sources' && state.currentSource) await loadSourceTracks(state.currentSource.id);
  await loadPlaylists();
  if (state.activeTab === 'albums') await loadAlbums();
  if (state.activeTab === 'artists') await loadArtists();
  // v0.12.7：替换归属修正后，曲源分组计数与曲目列表即时重算（从原列表移除、在新列表出现）。
  if (state.activeTab === 'sources') await loadSourceGroups();
}

$('ctx-menu-items').addEventListener('click', (e) => {
  const btn = e.target.closest('[data-ctx-act]');
  if (!btn) return;
  e.stopPropagation();
  if (btn.dataset.ctxAct === 'add-submenu') {
    clearTimeout(ctxSubHoverTimer);
    if (ctxSubOpen) closeCtxPlaylistSubmenu(); else openCtxPlaylistSubmenu();
    return;
  }
  runTrackContextAction(btn.dataset.ctxAct, btn);
});
// 悬停 160ms 展开、移出 220ms 收起，斜向移向子菜单不会误关。
$('ctx-menu-items').addEventListener('pointerover', (e) => {
  const b = e.target.closest('[data-ctx-act]');
  if (!b) return;
  if (b.dataset.ctxAct === 'add-submenu') {
    clearTimeout(ctxSubLeaveTimer);
    if (!ctxSubOpen) ctxSubHoverTimer = setTimeout(openCtxPlaylistSubmenu, 160);
  } else {
    clearTimeout(ctxSubHoverTimer);
    if (ctxSubOpen) closeCtxPlaylistSubmenu();
  }
});
$('ctx-menu-items').addEventListener('pointerout', (e) => {
  const b = e.target.closest('[data-ctx-act="add-submenu"]');
  if (!b || b.contains(e.relatedTarget)) return;
  clearTimeout(ctxSubHoverTimer);
  if (ctxSubOpen) ctxSubLeaveTimer = setTimeout(closeCtxPlaylistSubmenu, 220);
});
const ctxSubEl = $('ctx-playlist-submenu');
ctxSubEl.addEventListener('pointerenter', () => clearTimeout(ctxSubLeaveTimer));
ctxSubEl.addEventListener('pointerleave', () => {
  clearTimeout(ctxSubHoverTimer);
  if (ctxSubOpen) ctxSubLeaveTimer = setTimeout(closeCtxPlaylistSubmenu, 160);
});
ctxSubEl.addEventListener('click', (e) => {
  const btn = e.target.closest('[data-ctx-act]');
  if (!btn) return;
  e.stopPropagation();
  runTrackContextAction(btn.dataset.ctxAct, btn);
});
// v1.5.17：浮层「点外部关闭」统一走捕获阶段 pointerdown —— 顶栏 / 空白区 mousedown 会触发
// windowControl('drag') 进入原生拖窗，WebView2 不再派发 click；各控件的 stopPropagation 也会
// 拦掉冒泡 click。捕获阶段先于两者收起右键菜单与导航历史下拉，且不拦截原点击 / 拖窗语义。
// v1.7.12：同一捕获入口扩到「底部浮层」——四浮层 + 进度面板/胶囊统一收起，保持视觉清爽。
// 白名单豁免 + 默认收起：仅浮层自身、四个入口按钮、提示条 / 更新条不触发；标题栏多选 /
// 音质 / 加入当前列表、筛选 chip、曲目行、表头、Tab、侧栏等主界面操作一律收起。
// 进度面板先 collapseProgressPanel() 再隐藏胶囊（不设 dismissed，完成提醒与轮询语义不变）。
const CTX_MENU_SELECTOR = '#track-context-menu, #pl-context-menu, #ctx-playlist-submenu, #trash-context-menu';
const OVERLAY_EXEMPT_SELECTOR = [
  '#now-view', '#lyrics-drawer', '#eq-quick', '#queue-drawer',
  '#progress-panel', '#progress-pill',
  '#btn-now-view', '#btn-lyrics', '#btn-eq', '#btn-queue',
  '#hint-wrap', '#update-bar',
].join(', ');
function closeBottomOverlaysOnMainInteraction(t) {
  if (!t || !t.closest || t.closest(OVERLAY_EXEMPT_SELECTOR)) return;
  closeFloatingPanels();
  const panel = $('progress-panel');
  if (progressState.visible && panel && !panel.hidden) collapseProgressPanel();
  hideProgressPill();
}
// v1.7.14：与弹窗统一收口（core.js:13773）及 v1.7.12 底部浮层收起对称——多选态下点击
// 「弹浮窗 / 浮窗项」入口即退出多选（清勾选 + 收起多选胶囊），避免两种操作态并存。
// 豁免：多选胶囊自身操作链、右键菜单（多选态下批量导出/删除/移除依赖 state.multiSelect）、
// 模态弹窗（删除/导出确认窗 #export-modal 独立持有快照，不丢待删记录）、提示条 / 更新条 / 进度面板。
const OVERLAY_TRIGGER_SELECTOR = [
  '#topbar-search', '#nav-back', '#nav-forward', '#nav-history-menu',
  '#btn-lyrics', '#btn-eq', '#btn-queue', '#btn-now-view',
  '.capsule-group:not(#multi-capsule) .cap-trigger',
  '.capsule-group:not(#multi-capsule) .cap-item',
].join(', ');
const MULTI_EXEMPT_SELECTOR = [
  '#multi-capsule', CTX_MENU_SELECTOR, '.modal-mask',
  '#hint-wrap', '#update-bar', '#progress-panel', '#progress-pill',
].join(', ');
function exitMultiSelectOnOverlayOpen(t) {
  if (!state.multiSelect || !t || !t.closest) return;
  if (t.closest(MULTI_EXEMPT_SELECTOR)) return;
  if (t.closest(OVERLAY_TRIGGER_SELECTOR)) setMultiSelect(false);
}
document.addEventListener('pointerdown', (e) => {
  const t = e.target;
  const hit = t && t.closest ? (sel) => t.closest(sel) : () => null;
  if (!hit(CTX_MENU_SELECTOR)) closeTrackContextMenu();
  if (!hit('#nav-history-menu, #nav-back, #nav-forward')) closeNavMenu();
  if (!hit('#topbar-search')) closeSearchDropdown();
  if (!hit('.capsule-group')) closeAllCapsuleGroups();
  closeBottomOverlaysOnMainInteraction(t);
  exitMultiSelectOnOverlayOpen(t);
}, true);
// 合成 click（demo 断言等）不派发 pointerdown，故同样在捕获阶段收口；收起动作幂等。
document.addEventListener('click', (e) => {
  closeBottomOverlaysOnMainInteraction(e.target);
  exitMultiSelectOnOverlayOpen(e.target);
}, true);
document.addEventListener('click', (e) => {
  if (e.target && e.target.closest && !e.target.closest(CTX_MENU_SELECTOR)) closeTrackContextMenu();
});
document.addEventListener('contextmenu', (e) => {
  if (e.target && e.target.closest && e.target.closest(CTX_MENU_SELECTOR)) { e.preventDefault(); return; }
  closeTrackContextMenu();
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    // v1.7.4：搜索下拉打开时 Esc 收起下拉，不触发全局退出多选等副作用。
    const sd = $('search-dropdown');
    if (sd && !sd.hidden && !ctxSubOpen && $('track-context-menu').hidden
        && $('pl-context-menu').hidden && $('trash-context-menu').hidden) {
      closeSearchDropdown();
      return;
    }
    // v1.6.1：菜单确实打开时标记已消费，避免全局 Esc 监听顺带退出多选。
    ctxEscConsumed = !!(ctxSubOpen || !$('track-context-menu').hidden || !$('pl-context-menu').hidden || !$('trash-context-menu').hidden);
    if (ctxSubOpen) {
      const trig = $('ctx-menu-items').querySelector('[data-ctx-act="add-submenu"]');
      closeCtxPlaylistSubmenu();
      if (trig) trig.focus();
    } else {
      const back = ctxReturnFocus;
      closeTrackContextMenu();
      // 归还焦点到触发菜单的行，键盘用户可继续 Tab / Shift+F10 / Enter 操作。
      if (back && back.isConnected && back.focus) back.focus();
    }
    return;
  }
  // ↑/↓/Home/End 导航当前聚焦的菜单（主菜单 / 二级浮层 / 回收站菜单）。
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Home' || e.key === 'End') {
    const main = $('track-context-menu');
    const pl = $('pl-context-menu');
    const trash = $('trash-context-menu');
    const sub = $('ctx-playlist-submenu');
    let itemsEl = null;
    if (ctxSubOpen && sub.contains(e.target)) itemsEl = $('ctx-playlist-submenu-items');
    else if (!pl.hidden && pl.contains(e.target)) itemsEl = $('pl-ctx-items');
    else if (!trash.hidden && trash.contains(e.target)) itemsEl = $('trash-ctx-items');
    else if (!main.hidden && main.contains(e.target)) itemsEl = $('ctx-menu-items');
    if (itemsEl) {
      if (itemsEl === $('ctx-menu-items') && ctxSubOpen) closeCtxPlaylistSubmenu();
      if (focusCtxMenuItem(itemsEl, e.key)) e.preventDefault();
      return;
    }
  }
  if (e.key === 'ArrowRight' && !ctxSubOpen &&
      $('ctx-menu-items').querySelector('[data-ctx-act="add-submenu"]:focus')) {
    e.preventDefault();
    openCtxPlaylistSubmenu().then(() => {
      if (ctxSubOpen) focusCtxMenuItem($('ctx-playlist-submenu-items'), 'Home');
    });
  } else if (e.key === 'ArrowLeft' && ctxSubOpen) {
    e.preventDefault();
    const trig = $('ctx-menu-items').querySelector('[data-ctx-act="add-submenu"]');
    closeCtxPlaylistSubmenu();
    if (trig) trig.focus();
  }
});
window.addEventListener('resize', closeTrackContextMenu);
// v1.3.20：跨屏 DPI / 分辨率切换可能不触发 window.resize，补 visualViewport 与 resolution 监听。
if (window.visualViewport && window.visualViewport.addEventListener) {
  window.visualViewport.addEventListener('resize', closeTrackContextMenu);
}
let dpiScaleQuery = null;
function onDisplayScaleChange() {
  closeTrackContextMenu();
  closeNavMenu();
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  watchDisplayScale();
}
function watchDisplayScale() {
  if (dpiScaleQuery && dpiScaleQuery.removeEventListener) {
    dpiScaleQuery.removeEventListener('change', onDisplayScaleChange);
  }
  if (!window.matchMedia) return;
  dpiScaleQuery = window.matchMedia('(resolution: ' + (window.devicePixelRatio || 1) + 'dppx)');
  if (dpiScaleQuery.addEventListener) dpiScaleQuery.addEventListener('change', onDisplayScaleChange);
}
watchDisplayScale();
document.addEventListener('scroll', (e) => {
  // 菜单自身滚动（播放列表很多时）不能误关菜单。
  if (e.target && e.target.closest && e.target.closest(CTX_MENU_SELECTOR)) return;
  // 右键菜单打开期间，设置面板派生的任何 scroll 一律忽略：真机语义上菜单开着时
  // 设置面板必隐藏，其 scroll 必为程序残留（v0.21.28 起面板分页，无程序性滚动）。
  const t = e.target;
  if (t && t.closest && t.closest('#settings-modal')) {
    const menu = $('track-context-menu');
    const plMenu = $('pl-context-menu');
    if ((menu && !menu.hidden) || (plMenu && !plMenu.hidden)) return;
    const modal = $('settings-modal');
    if (modal && modal.hidden) return;
  }
  closeTrackContextMenu();
}, true);

// ---------- 歌词 ----------
// LRC 时间戳：[mm:ss] / [mm:ss.xx] / [mm:ss.xxx]，一行可带多个时间戳。
const LRC_STAMP = /\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g;

// 解析 LRC 文本 → { timed, lines:[{t,text}], plain }。
// 无时间轴时 timed=false，按纯文本整段展示。
function parseLrc(text) {
  const lines = [];
  let timed = false;
  const strip = new RegExp(LRC_STAMP.source, 'g');
  (text || '').split(/\r?\n/).forEach((raw) => {
    const line = raw.trim();
    if (!line) return;
    const stamps = [];
    const re = new RegExp(LRC_STAMP.source, 'g');
    let m;
    while ((m = re.exec(line)) !== null) {
      const min = parseInt(m[1], 10);
      const sec = parseInt(m[2], 10);
      // 小数部分按毫秒补齐（.5 → 500ms）。
      const frac = m[3] ? parseInt(m[3].padEnd(3, '0').slice(0, 3), 10) : 0;
      stamps.push(min * 60 + sec + frac / 1000);
    }
    if (!stamps.length) return; // 空行 / 元信息行（[ti:...]）不参与歌词轴。
    timed = true;
    const content = line.replace(strip, '').trim();
    stamps.forEach((t) => lines.push({ t, text: content }));
  });
  lines.sort((a, b) => a.t - b.t);
  return { timed, lines, plain: text || '' };
}

// 歌词请求序号：切歌 / 切库 / 开抽屉会并发拉歌词，只有最后一次响应可写状态与 UI。
// v0.23.16：仿 tracksReq 的守卫模式，避免上一首的慢响应晚到覆盖新歌歌词（播放栏 / 抽屉 / 全屏层）。
let lyricsReq = 0;
// v1.6.14：歌词抽屉标题只认播放队列 meta，绝不回退到视图选中态 state.current。
function lyricsTitleText(localId) {
  if (localId == null) return '歌词';
  const m = ((state.playback && state.playback.meta) || {})[localId] || {};
  return m.name ? (m.name + (m.artist ? ' — ' + m.artist : '')) : '歌词';
}
// 拉取并渲染歌词（local_id 为空则清空）。
async function loadLyrics(localId) {
  const seq = ++lyricsReq;
  state.lyrics = null;
  state.lyricsIndex = -1;
  state.lyricsSource = '';
  state.lyricsLocalId = localId || null;
  // v1.6.14：标题、正文、来源标签统一由本出口按 localId 维护，杜绝「内容是 A / 标题是 B」。
  const titleEl = $('lyrics-title');
  if (titleEl) titleEl.textContent = lyricsTitleText(localId);
  // v1.1.10：切曲即停旧滚动带并清空句子节点（新曲歌词到达前不残留上一首）。
  // .np-lyric-scroll 结构保留，待新歌词到齐后由 setupNpLyricMarquee() 重测重建。
  const npSub0 = $('now-playing') && $('now-playing').querySelector('.np-lyric');
  if (npSub0) npSub0.removeAttribute('data-tip');
  npLyricStop();
  if (npLyricTrack) { npLyricTrack.textContent = ''; npLyricWin = [-1, -1]; }
  const srcEl = $('lyrics-source');
  const nvSrc = $('nv-src');
  if (srcEl) srcEl.textContent = '';
  if (nvSrc) nvSrc.textContent = '';
  if (!localId) { syncLyrics(); renderLyrics(); return; }  // v1.2.12：同步复位歌名偏移 / has-lyric 与两处歌词容器
  const { data } = await api('/api/lyrics/' + localId);
  // 过期响应（期间又切歌 / 切库 / 重开抽屉）直接丢弃：不改 state、不碰播放栏 / 抽屉 / 全屏层 / 来源标签。
  if (seq !== lyricsReq) return;
  // v1.2.13：无歌词响应也要复位歌名偏移 / has-lyric，不能沿用上一首的「有歌词」状态。
  if (!data || !data.ok) { syncLyrics(); renderLyrics(); return; }
  const text = data.text || '';
  if (!text.trim()) { syncLyrics(); renderLyrics(); return; }
  state.lyrics = parseLrc(text);
  state.lyricsSource = data.source || '';
  const label = data.source === 'lrc' ? 'LRC 文件' : (data.source === 'embedded' ? '内嵌歌词' : '');
  if (srcEl) srcEl.textContent = label;
  if (nvSrc) nvSrc.textContent = label;
  renderLyrics();
  setupNpLyricMarquee(); // 新歌词到齐：量宽度、算时间窗、启动连续滚动带。
  syncLyrics();
}

// #29：抽屉与全屏层共用同一份歌词 HTML，保证行序 / data-i / data-t 完全一致。
const LYRICS_BODIES = ['lyrics-body', 'nv-lyrics'];
function lyricsHtml(L) {
  if (!L) return '<div class="placeholder">暂无歌词</div>';
  if (!L.timed || !L.lines.length) {
    // 纯文本歌词：整段展示（去掉元信息行）。
    const plain = L.plain.split(/\r?\n/)
      .filter((l) => l.trim() && !/^\[[a-zA-Z]+:.*\]$/.test(l.trim()))
      .map((l) => `<div class="lyric-line">${esc(l.trim())}</div>`)
      .join('');
    return plain || '<div class="placeholder">暂无歌词</div>';
  }
  return L.lines
    .map((l, i) => `<div class="lyric-line" data-i="${i}" data-t="${l.t}">${esc(l.text) || '&nbsp;'}</div>`)
    .join('');
}

// 渲染歌词面板（抽屉 + 全屏层两个容器）。
function renderLyrics() {
  const html = lyricsHtml(state.lyrics);
  LYRICS_BODIES.forEach((id) => {
    const body = $(id);
    if (body) body.innerHTML = html;
  });
}

// 点击某行跳转到对应时间点：两个容器统一委托一次，避免逐行绑定。
document.addEventListener('click', (e) => {
  const line = e.target.closest && e.target.closest('.lyric-line[data-t]');
  if (!line || !line.closest('#lyrics-body, #nv-lyrics')) return;
  const t = parseFloat(line.dataset.t);
  if (!isNaN(t) && audio.duration) audio.currentTime = t;
});

// 按播放进度同步高亮行并居中滚动（抽屉 + 全屏层同步）。
// v1.1.3：无歌词时歌名下沉 7px（两行网格）居中，有歌词时浮回顶部；只在状态真正变化时写一次。
// 同一状态机顺带切 has-lyric class 驱动亮度分层（当前歌词最亮 / 歌名次档）。
let npOffsetState = null;
function setNpOffset(mode) {
  if (npOffsetState === mode) return;
  npOffsetState = mode;
  const np = $('now-playing');
  if (!np) return;
  np.style.setProperty('--np-offset', mode === 'lyric' ? '0px' : '9px');
  np.classList.toggle('has-lyric', mode === 'lyric');
}
function syncLyrics() {
  const L = state.lyrics;
  // v1.1.10：播放栏歌词由 npLyricTick 按绝对时间驱动（含高亮 / 发光），这里只管抽屉 / 全屏层高亮
  // 与歌名上下位置，不再逐句写文本、不再重启跑马灯。
  if (!L || !L.timed || !L.lines.length) {
    setNpOffset('none');
    return;
  }
  const now = audio.currentTime;
  let idx = -1;
  for (let i = 0; i < L.lines.length; i++) {
    if (L.lines[i].t <= now + 0.05) idx = i;
    else break;
  }
  // v1.2.13：歌名上浮只取决于「有无时间轴歌词」——滚动带在歌词到达时就渲染首句，
  // 未起播 / 前奏期第一句已可见；若按 idx>=0 判无词会把歌名压回两行中间，起播越过首句才跳上去。
  setNpOffset('lyric');
  if (idx === state.lyricsIndex) return;
  state.lyricsIndex = idx;
  LYRICS_BODIES.forEach((id) => {
    const body = $(id);
    if (!body) return;
    body.querySelectorAll('.lyric-line.current').forEach((el) => el.classList.remove('current'));
    if (idx < 0) return;
    const el = body.querySelector(`.lyric-line[data-i="${idx}"]`);
    if (!el) return;
    el.classList.add('current');
    // 隐藏容器 clientHeight=0，跳过滚动；打开全屏层时会强制重算一次。
    // v1.0.9/v1.0.10：两容器 CSS 带 scroll-behavior:smooth，直接赋值 scrollTop 也会被平滑化；
    // 改走 scrollToCapped（远距两段式 / 近距单段 / reduce 瞬时），cover CSS smooth 不滚数秒。
    if (body.clientHeight > 0) {
      const targetTop = el.offsetTop - body.clientHeight / 2 + el.offsetHeight / 2;
      const reduced = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
      scrollToCapped(body, targetTop, reduced);
    }
  });
}

// 歌词面板开关（按钮激活态与抽屉显示态同步）；与 EQ 快捷抽屉互斥。
$('btn-lyrics').addEventListener('click', () => {
  const drawer = $('lyrics-drawer');
  if (drawer.hidden) closeFloatingPanels('lyrics-drawer');
  drawer.hidden = !drawer.hidden;
  $('btn-lyrics').classList.toggle('is-active', !drawer.hidden);
  if (!drawer.hidden) {
    // v1.6.14：歌词浮窗只随播放队列当前曲，切视图 / 换选中行不改歌词与标题。
    loadLyrics(currentPlayingId());  // 无播放曲时同步清歌词与标题
  }
});

// ---------- #29 正在播放 / 全屏歌词 ----------
// 元数据只从内存取（播放队列 meta + 各视图已加载的曲目数组），零新增 API 端点。
function nowViewTrack(id) {
  const pools = [state.tracks, state.playlistTracks, state.albumTracks, state.artistTracks];
  for (const arr of pools) {
    if (!Array.isArray(arr)) continue;
    const hit = arr.find((t) => Number(t.local_id) === Number(id));
    if (hit) return hit;
  }
  return null;
}

function syncNowViewMeta() {
  const pb = state.playback;
  const id = pb.queue[pb.index];
  const m = pb.meta[id] || null;
  const titleEl = $('nv-title');
  const metaEl = $('nv-meta');
  const coverEl = $('nv-cover');
  if (!titleEl || !coverEl) return;
  if (!m) {
    titleEl.textContent = '未在播放';
    if (metaEl) metaEl.textContent = '';
    coverEl.innerHTML = '<span class="nv-fallback" aria-hidden="true">' + ICON.music + '</span>';
    return;
  }
  const t = nowViewTrack(id);
  titleEl.textContent = m.name || ('#' + id);
  if (metaEl) metaEl.textContent = [m.artist, t && t.album, t && t.format].filter(Boolean).join('，');
  // fallback 常驻、被 img 盖住；/api/cover 返回 204/404 时只隐藏 img、不删节点（同 #27）。
  coverEl.innerHTML = `<img src="/api/cover/${Number(id)}" alt="" />` +
    '<span class="nv-fallback" aria-hidden="true">' + ICON.music + '</span>';
}

function openNowView() {
  const view = $('now-view');
  if (!view) return;
  state.nowViewOpen = true;
  view.hidden = false;
  $('btn-now-view').classList.add('is-active');
  syncNowViewMeta();
  const id = state.playback.queue[state.playback.index];
  if (id && state.lyricsLocalId != null && Number(state.lyricsLocalId) === Number(id)) {
    // 歌词已是当前曲目：复用内存数据，不重复请求 /api/lyrics。
    renderLyrics();
    state.lyricsIndex = -1;
    syncLyrics();
  } else if (id) {
    loadLyrics(id);
  } else {
    loadLyrics(null);  // v1.2.12：无当前曲打开全屏层同样清滚动带与来源标签
  }
}

function closeNowView() {
  const view = $('now-view');
  if (!view) return;
  state.nowViewOpen = false;
  view.hidden = true;
  $('btn-now-view').classList.remove('is-active');
}

$('btn-now-view').addEventListener('click', () => {
  if (state.nowViewOpen) closeNowView();
  else { closeFloatingPanels('now-view'); openNowView(); }
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && state.nowViewOpen) closeNowView();
});

// ---------- 播放控制（全局队列状态机）----------
$('btn-play').addEventListener('click', () => {
  if (!audio.src) {
    // 重启后恢复了队列但尚未设置 audio.src：点播放即从恢复的位置继续。
    if (state.playback.queue.length) { playCurrent(); return; }
    playFromSelectionOrFirst();   // v1.2.12：空队列从光标所在歌曲（或首曲）起播，不再静默无反应
    return;
  }
  // v1.0.0：play 入链；pause 不入链——同步生效并作废旧 play，避免「点暂停却先响一声」。
  if (audio.paused) {
    enqueuePlay();
    setPlayIcon(true);
  } else {
    cancelPendingPlay();
    setPlayIcon(false);
  }
});
audio.addEventListener('timeupdate', () => {
  const player = document.querySelector('.player');
  if (player) {
    // v0.21.10：顶部细线复用同一百分比；v0.21.11 滑块显隐；v0.21.12 拖动中让位给预览值。
    if (!progressDragging) {
      const pct = audio.duration ? (audio.currentTime / audio.duration) * 100 : 0;
      player.style.setProperty('--play-progress', pct.toFixed(2) + '%');
      player.style.setProperty('--play-marker-opacity', pct > 0 ? '1' : '0');
    }
  }
  syncLyrics();
  // v1.1.6 B 路：播放位置每秒左右上报一次到 Rust 内存（不写盘），退出时补进 playstate.json。
  const posMs = Math.round(audio.currentTime * 1000);
  const posNow = Date.now();
  if (posMs > 0 && Math.abs(posMs - lastPosReportMs) >= 1000 && posNow - lastPosReportAt >= 800) {
    lastPosReportMs = posMs;
    lastPosReportAt = posNow;
    window.__KQK_REPORT_POSITION__(posMs);
  }
});
// v0.21.11：启动恢复的续播位置在此落地；总时长由顶部细线悬停浮层实时读取 audio.duration。
audio.addEventListener('loadedmetadata', () => {
  npLyricCalcDurs(); // 总时长就绪后重算末句时间窗（歌词可能先于 metadata 到达）。
  const player = document.querySelector('.player');
  if (pendingResumeMs > 0 && Number.isFinite(audio.duration) && audio.duration > 0) {
    const target = Math.min(pendingResumeMs / 1000, Math.max(0, audio.duration - 0.1));
    if (Math.abs(audio.currentTime - target) > 0.2) audio.currentTime = target;
    pendingResumeMs = 0;
    if (player) {
      const pct = audio.currentTime / audio.duration * 100;
      player.style.setProperty('--play-progress', pct.toFixed(2) + '%');
      player.style.setProperty('--play-marker-opacity', '1');
    }
    syncLyrics();
  } else if (player && !audio.duration) {
    player.style.setProperty('--play-marker-opacity', '0');
  }
});
// v1.1.10：拖进度条 / 媒体键快进快退后歌词带瞬间重锚到新时间（暂停态也要跳）。
audio.addEventListener('seeked', () => { npLyricTick(true); });
// 一曲结束：按队列推进；列表循环开启时回绕，否则停在末尾。
audio.addEventListener('ended', () => { stepQueue(1, true); });
// 暂停时落盘（S4：不做定时写盘）。
audio.addEventListener('pause', () => { savePlaystate(); });
// 文件失效 / 无法解码：标记不可访问 + 从队列剔除 + 跳过该 id（FR-18 / v0.17.7）。
let errorSkips = 0;
let errorSeq = 0;
audio.addEventListener('error', async () => {
  // 无头断言环境里 /api/audio 不可达，禁用自动跳过以免队列被连续推进（仅供测试置位）。
  if (window.__KQK_DISABLE_AUDIO_ERROR_SKIP__) return;
  const pb = state.playback;
  if (!audio.src || !pb.queue.length) return;
  const failedId = pb.queue[pb.index];
  // v1.0.0：错误事件不带 src 身份——快照 src + 序号，await 期间换曲则整段作废。
  const errorSrc = audio.src;
  const seq = ++errorSeq;
  errorSkips += 1;

  // v0.17.7：后端单点复核并打标（口径：metadata 成功且非空）；随后从队列剔除，
  // 避免前后切歌又撞上同一个失效 id。verify 失败（网络抖动）也照常剔除，不影响播放。
  if (failedId != null) {
    try { await api('/api/tracks/' + failedId + '/verify', { method: 'POST' }); } catch (_) {}
    if (seq !== errorSeq || audio.src !== errorSrc || pb.queue[pb.index] !== failedId) return;
    const pos = pb.queue.indexOf(Number(failedId));
    if (pos >= 0) {
      pb.queue.splice(pos, 1);
      if (pb.originalQueue) {
        const oi = pb.originalQueue.indexOf(Number(failedId));
        if (oi >= 0) pb.originalQueue.splice(oi, 1);
      }
      if (pb.meta) delete pb.meta[Number(failedId)];
      pb.index = Math.min(pos, Math.max(0, pb.queue.length - 1));
      syncTrackMarks();
      savePlaystate();
    }
  }

  if (!pb.queue.length) {
    setHint('曲目文件不可访问，已从播放队列移除');
    errorSkips = 0;
    setPlayIcon(false);
    return;
  }
  if (errorSkips > pb.queue.length + 1) {
    setHint('播放列表中多首歌曲已失效，播放停止');
    errorSkips = 0;
    setPlayIcon(false);
    return;
  }
  setHint('曲目文件不可访问，已从播放队列移除');
  playCurrent();
});
audio.addEventListener('playing', () => {
  errorSkips = 0;
  setPlayIcon(true);
  const id = currentPlayingId();
  if (id != null) loadLyrics(id);
});
// v0.24.8：所有 audio.play() 入口统一在此触发当前曲目的 EQ 查表/套用——覆盖
// btn-play 恢复播放 / 托盘或媒体键 toggle-play / 拖进度续播等不经过 playCurrent 的路径，
// 根治「开启智能EQ后直接点播放一直沿用上一曲且 0 增益不动」。playCurrent 已同步查表，
// applyEqForCurrentTrack 的 eqFeatureLookupId dedup 保证同曲不会双查表。
audio.addEventListener('play', () => {
  setPlayIcon(true);
  if (!state.eq || !state.eq.auto_by_genre) return;
  const pb = state.playback;
  const id = pb && pb.queue ? pb.queue[pb.index] : undefined;
  if (id != null) applyEqForCurrentTrack(id);
});
audio.addEventListener('pause', () => { setPlayIcon(false); });
// v0.21.10：底部空白事件监听已随 #seek 删除；顶部细线接管进度显示与跳转。
// 按悬停位置时间找对应歌词行，与 syncLyrics() 同一口径（line.t <= t 取最后一行）。
function lyricTextAt(t) {
  const L = state.lyrics;
  if (!L || !L.timed || !L.lines || !L.lines.length) return '';
  let text = '';
  for (const line of L.lines) {
    if (line.t <= t + 0.05) text = line.text || '';
    else break;
  }
  return text;
}
const playerEl = document.querySelector('.player');
const progressTip = $('player-progress-tip');
if (playerEl) {
  const HIT = 6;
  const hitTest = (e) => {
    const r = playerEl.getBoundingClientRect();
    return e.clientY >= r.top && e.clientY <= r.top + HIT ? r : null;
  };
  const ratioAt = (e, r) => Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
  const showTip = (e, r) => {
    if (!progressTip) return;
    const ratio = ratioAt(e, r);
    const t = ratio * (audio.duration || 0);
    const total = audio.duration ? fmtTime(audio.duration * 1000) : '0:00';
    const lyric = lyricTextAt(t);
    // v0.21.11：位置时间（主色）/ 分隔符（弱化）/ 总时长（弱化）三段分色。
    progressTip.innerHTML = '<span class="ppt-times">' +
      '<span class="ppt-cur">' + fmtTime(t * 1000) + '</span>' +
      '<span class="ppt-sep">/</span>' +
      '<span class="ppt-total">' + total + '</span></span>' +
      '<span class="ppt-lyric"' + (lyric ? '' : ' hidden') + '>' +
      (lyric ? lyric.replace(/[<>&]/g, (c) => ({ '<': '&lt;', '>': '&gt;', '&': '&amp;' })[c]) : '') +
      '</span>';
    progressTip.hidden = false;
    const tw = progressTip.offsetWidth;
    const cx = e.clientX - r.left;
    let left = (Number.isFinite(cx) && cx >= 0 && cx <= r.width ? cx : r.width / 2) - tw / 2;
    left = Math.max(8, Math.min(left, r.width - tw - 8));
    progressTip.style.left = Math.round(left) + 'px';
  };
  playerEl.addEventListener('mousemove', (e) => {
    if (progressDragging) return;
    const r = hitTest(e);
    if (!r) { if (progressTip) progressTip.hidden = true; return; }
    showTip(e, r);
  });
  playerEl.addEventListener('mouseleave', () => {
    if (!progressDragging && progressTip) progressTip.hidden = true;
  });
  // v0.21.12：拖动定位——按下 / 移动只更新预览，松手才一次性 seek + 从该处播放。
  playerEl.addEventListener('pointerdown', (e) => {
    const r = hitTest(e);
    if (!r || !audio.duration || (e.button !== undefined && e.button !== 0)) return;
    progressDragging = true;
    if (playerEl.setPointerCapture) {
      try { playerEl.setPointerCapture(e.pointerId); } catch (_) {}
    }
    showTip(e, r);
    e.preventDefault();
  });
  playerEl.addEventListener('pointermove', (e) => {
    if (!progressDragging) return;
    const r = playerEl.getBoundingClientRect();
    showTip(e, r);
    const pct = ratioAt(e, r) * 100;
    playerEl.style.setProperty('--play-progress', pct.toFixed(2) + '%');
    playerEl.style.setProperty('--play-marker-opacity', '1');
  });
  const finishSeek = (e) => {
    if (!progressDragging) return;
    progressDragging = false;
    if (playerEl.releasePointerCapture) {
      try { playerEl.releasePointerCapture(e.pointerId); } catch (_) {}
    }
    const r = playerEl.getBoundingClientRect();
    if (audio.duration) {
      // v1.0.0：设位置与播放对同一 src 原子生效（切歌/清队列期间不误播、不跳错位置）。
      const ratio = ratioAt(e, r);
      enqueuePlayAction(() => {
        if (Number.isFinite(audio.duration) && audio.duration > 0) audio.currentTime = ratio * audio.duration;
        return audio.play();
      });
    }
    if (progressTip) progressTip.hidden = true;
  };
  playerEl.addEventListener('pointerup', finishSeek);
  playerEl.addEventListener('pointercancel', finishSeek);
}

// 交互增强 b 级：播放状态变化 → 推送托盘 + 更新系统媒体键元数据（事件驱动，零轮询）。
audio.addEventListener('play', () => { notifyTrayState(); updateMediaSessionPlaybackState('playing'); });
audio.addEventListener('pause', () => { notifyTrayState(); updateMediaSessionPlaybackState('paused'); });
audio.addEventListener('loadedmetadata', () => { updateMediaSessionMetadata(); notifyTrayState(); });
audio.addEventListener('ended', () => { notifyTrayState(); });

// v1.6.14：当前曲目元信息只认播放队列当前曲，不再回退到视图选中态 state.current。
function currentTrackMeta() {
  const pb = state.playback;
  const id = pb && pb.queue ? pb.queue[pb.index] : undefined;
  const m = (id !== undefined && pb.meta) ? (pb.meta[id] || {}) : {};
  return { title: m.name || '', artist: m.artist || '' };
}

// 推送托盘状态（事件驱动，零轮询）。
function notifyTrayState() {
  const meta = currentTrackMeta();
  api('/api/tray/state', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      title: meta.title,
      artist: meta.artist,
      playing: !audio.paused && !audio.ended,
      muted: !!state.muted,
      has_track: currentPlayingId() != null,
    }),
  }).catch(() => {});
}

// 系统媒体键 / 锁屏控件（无 artwork，避免加载失败）。
function updateMediaSessionMetadata() {
  if (!('mediaSession' in navigator)) return;
  const meta = currentTrackMeta();
  navigator.mediaSession.metadata = new MediaMetadata({
    title: meta.title || '未在播放',
    artist: meta.artist || 'Kmusic',
    album: 'Kmusic',
  });
}
function updateMediaSessionPlaybackState(s) {
  if (!('mediaSession' in navigator)) return;
  navigator.mediaSession.playbackState = s;
}
function setupMediaSession() {
  if (!('mediaSession' in navigator)) return;
  const map = {
    play: () => window.kqkCommand('toggle-play'),
    pause: () => window.kqkCommand('toggle-play'),
    previoustrack: () => window.kqkCommand('prev'),
    nexttrack: () => window.kqkCommand('next'),
    stop: () => { cancelPendingPlay(); },
    // v0.24.15：补齐快进/快退多媒体键，复用既有 seek（±10s，明确的媒体语义，与视图前进后退无关）。
    seekbackward: () => { if (audio.src && isFinite(audio.duration)) audio.currentTime = Math.max(0, (audio.currentTime || 0) - 10); },
    seekforward: () => { if (audio.src && isFinite(audio.duration)) audio.currentTime = Math.min(audio.duration, (audio.currentTime || 0) + 10); },
  };
  Object.keys(map).forEach((action) => {
    try { navigator.mediaSession.setActionHandler(action, map[action]); } catch (e) { /* 不支持的动作忽略 */ }
  });
}

$('btn-prev').addEventListener('click', () => stepQueue(-1, false));
$('btn-next').addEventListener('click', () => stepQueue(1, false));
// v1.7.19：播放模式唯一切换入口（播放栏按钮与队列右键「单曲循环」共用）。
function setPlayMode(to) {
  const pb = state.playback;
  const from = pb.mode;
  if (!PLAY_MODES.includes(to) || from === to) return;
  pb.mode = to;
  state.playMode = to;          // v1.2.12：同步应用级偏好，清空队列 / 重启不丢失
  savePanePrefs({ play_mode: to });
  if (to === 'shuffle' && from !== 'shuffle') applyShuffle();
  else if (from === 'shuffle' && to !== 'shuffle') restoreOriginalOrder();
  renderQueueUI();
  savePlaystate();
  setHintOk((MODE_META[to] || MODE_META.sequential).hint);
}
// v0.18.8：四态互斥单按钮——顺序 → 列表循环 → 单曲循环 → 随机 → 顺序。
$('btn-mode').addEventListener('click', () => {
  const from = state.playback.mode;
  setPlayMode(PLAY_MODES[(PLAY_MODES.indexOf(from) + 1) % PLAY_MODES.length]);
});
$('btn-queue').addEventListener('click', () => {
  const box = $('queue-drawer');
  const opening = box.hidden;
  if (opening) closeFloatingPanels('queue-drawer');
  box.hidden = !opening;
  $('btn-queue').classList.toggle('is-active', opening);
  if (opening) renderQueueUI();
});
$('queue-shuffle-batch').addEventListener('click', () => regenerateShuffleBatch());
$('queue-clear').addEventListener('click', () => clearQueue());
$('queue-save').addEventListener('click', () => saveQueueAsPlaylist());
$('queue-page-prev').addEventListener('click', () => {
  if (state.queuePage > 0) { state.queuePage -= 1; renderQueueUI(); }
});
$('queue-page-next').addEventListener('click', () => {
  const pages = Math.max(1, Math.ceil(state.playback.queue.length / QUEUE_PAGE_SIZE));
  if (state.queuePage < pages - 1) { state.queuePage += 1; renderQueueUI(); }
});
$('queue-locate').addEventListener('click', () => {
  queueJumpToIndex(state.playback.index);
  renderQueueUI();
});
$('queue-list').addEventListener('click', (e) => {
  const li = e.target.closest('li[data-id]');
  if (!li || e.target.closest('.q-grip')) return; // v1.7.16：拖动手柄不触发点播
  const id = Number(li.dataset.id);
  const pb = state.playback;
  pb.index = Math.max(0, pb.queue.indexOf(id));
  playCurrent();
});
// v1.7.15：队列行右键编辑（播放 / 移到下一首播放 / 从队列移除），取代原常显的「下一首播放」文字按钮。
$('queue-list').addEventListener('contextmenu', (e) => {
  const li = e.target.closest('li[data-id]');
  if (!li) return;
  const id = Number(li.dataset.id);
  const m = state.playback.meta[id] || {};
  openTrackContextMenu(e, { local_id: id, name: m.name, artist: m.artist }, 'queue', li);
});
// FR-29：主界面顶部「下一首播放」按钮已移除；enqueueNext() 仍由右键菜单调用，
// FR-21「同步写 queue/originalQueue + savePlaystate()」不变式不动。

// ---------- 顶栏「重新扫描曲库」（原工具栏「扫描曲库」迁移，逻辑不变） ----------
$('btn-rescan').addEventListener('click', async () => {
  setHint('更新中…');
  const { data } = await api('/api/scan', { method: 'POST' });
  const scanOk = !!(data && data.ok);
  let msg = scanOk
    ? `曲库扫描：新增 ${data.inserted}，更新 ${data.updated}，移除 ${data.removed}${data.held ? `，重复挂起 ${data.held}` : ''}`
    : '曲库扫描失败';
  // v0.16.11：串联外部曲源导入，让「重新扫描曲库」一并覆盖 [[sources]] 上游目录。
  // boot 不预加载 state.sources，必须先拉取；沿用各曲源 copy/move 配置（网易云后端强制 copy）。
  if (scanOk) {
    try {
      await loadSources();
      // v0.24.3：与「全部更新」同口径——拖入收纳不计入可更新曲源。
      const enabled = (state.sources || []).filter((s) => s.enabled && !isDropSource(s.id));
      if (enabled.length) {
        await updateAllEnabledSources();
        const ss = state.sourceSummary || {};
        msg += `；曲源导入：已完成 ${ss.done || 0}/${ss.total || 0}，入库 ${ss.imported || 0}，跳过 ${ss.skipped || 0}，筛除 ${ss.filtered || 0}，同源跳过 ${ss.intra || 0}，升级 ${ss.upgraded || 0}，低质忽略 ${ss.low || 0}${ss.blacklist ? `，黑名单拦截 ${ss.blacklist}` : ''}${ss.decided ? `，已决策自动跳过 ${ss.decided}` : ''}`;
      } else {
        msg += '；无启用的曲源';
      }
    } catch (e) {
      msg += '；曲源导入未完成';
    }
  }
  setHint(msg);
  // 手动扫描是新决策点：即使之前忽略过，发现散落加密文件仍再次询问。
  maybeShowEncryptedOrganize((data && (data.encrypted_found || data.ncm_found)) || [], true);
  // FR-22 P1①：手动「重新扫描曲库」才打开批量对比窗；boot scan 只静默登记角标。
  if (scanOk && (data.pending_duplicates || 0) > 0) {
    updateDupBadge(data.pending_duplicates);
    await openDuplicatesDialog();
  } else {
    await refreshDuplicateBadge();
  }
  reloadCurrentTracks();
});

// ==========================================================================
// FR-22 重复文件挂起与批量对比决策（W15 角标 / W4 全部未决组一次展示 / C 语义预选）
// 交互范式复用 loose_encrypted：状态里带数据 + 用户主动点才弹窗，启动不打断。
// ==========================================================================
const DUP_ORIGIN_LABELS = {
  'netease-sync': '受保护曲库同步', 'ncm-backfill': '加密文件回补',
  manual: '手工导入', scan: '曲库扫描',
};

function updateDupBadge(n) {
  const count = Number(n) || 0;
  state.pendingDuplicates = count;
  // v0.23.0：顶栏曲源图标删除，未决状态改由左下状态栏文字承担（点击直接打开对比弹窗）。
  const nav = $('sources-nav-badge');
  if (nav) {
    nav.textContent = String(count);
    nav.classList.toggle('is-zero', count === 0);
  }
  // v1.3.14：设置→曲源页「重复文件处理」常显入口，0 组时角标显示 0（弱色），决策统一在 #duplicates-modal。
  updateChrome();
}

/** 轻量刷新：只读 /api/status 的角标字段，不重置外观 / 列表 / 选中态。
 *  boot scan 在后台跑，启动瞬间的 status 可能还没登记完，故定时补拉。 */
// v1.0.0：与 refreshStatus 共用角标代次；过期时只丢弃角标数据，状态文字仍照常刷新。
let dupBadgeReq = 0;
async function refreshDuplicateBadge() {
  const seq = ++dupBadgeReq;
  const { data } = await api('/api/status');
  if (seq !== dupBadgeReq) { updateChrome(); return; }
  if (data) {
    state.duplicatesDir = data.pending_duplicates_dir || state.duplicatesDir;
    updateDupBadge(data.pending_duplicates);
  }
}

/** 每组最优音质指标（与「按音质择优」同口径）：只在同音质档内存在严格差异时标出胜出值。 */
function dupBestMetrics(g) {
  const opts = [];
  if (g.existing) opts.push(g.existing);
  (g.candidates || []).forEach((c) => opts.push(c));
  if (opts.length < 2) return {};
  const tiers = opts.map(dupQualityTier);
  const topRank = Math.max(...tiers.map((t) => DUP_TIER_RANK[t] || 0));
  const top = opts.filter((_, i) => (DUP_TIER_RANK[tiers[i]] || 0) === topRank);
  // 最高档有 2 个以上时组内互比；仅 1 个时拿它与低档比绝对数值（它已是档位胜出者）。
  // 最终只允许最高档版本获得高亮，避免给低档有损格式的高码率着色。
  const pool = top.length >= 2 ? top : opts;
  const best = {};
  ['sample_rate', 'bit_depth', 'bitrate'].forEach((key) => {
    const vals = pool.map((m) => Number(m[key]) || 0);
    const max = Math.max(...vals);
    if (max > 0 && vals.some((v) => v < max) && top.some((m) => Number(m[key]) === max)) best[key] = max;
  });
  return best;
}

/** 一行六指标：来源 | 采样率 | 位深 | 码率 | 格式 | 大小；紧挨小竖线分隔，位深为空仍保留列位，胜出指标仅主色字。 */
function dupAttrsHtml(m, best) {
  const origin = m.origin ? (DUP_ORIGIN_LABELS[m.origin] || m.origin) : '';
  const sr = fmtSampleRate(m.sample_rate);
  const bd = m.bit_depth ? m.bit_depth + ' bit' : '';
  const br = fmtBitrate(m.bitrate);
  const fmt = m.format ? String(m.format).toUpperCase() : '';
  const size = (m.file_size || m.size) ? fmtSize(m.file_size || m.size) : '';
  const cells = [
    ['origin', '来源', origin, false, '来源：' + (origin || '无')],
    ['sample_rate', '采样率', sr, !!best && best.sample_rate && Number(m.sample_rate) === best.sample_rate, '采样率：' + (sr || '无')],
    ['bit_depth', '位深', bd, !!best && best.bit_depth && Number(m.bit_depth) === best.bit_depth, '位深：' + (bd || '无')],
    ['bitrate', '码率', br, !!best && best.bitrate && Number(m.bitrate) === best.bitrate, '码率：' + (br || '无')],
    ['format', '格式', fmt, false, '格式：' + (fmt || '无')],
    ['size', '大小', size, false, '大小：' + (size || '无')],
  ].map(([key, label, val, isBest, title], i) => {
    const sep = i ? '<span class="dup-sep" aria-hidden="true"></span>' : '';
    return sep + `<span class="dup-attr${isBest ? ' is-best' : ''}" data-metric="${key}" data-tip="${esc(title)}">${esc(val)}</span>`;
  });
  return '<div class="dup-option-attrs"><div class="dup-attrs-row">' + cells.join('') + '</div></div>';
}

function dupOptionHtml(g, choice, role, fullName, meta, previewUrl, checked, previewing, best) {
  const origin = meta.origin || g.origin;
  const gid = esc(g.id), ch = esc(choice);
  const path = meta.file_path || meta.source || '';
  const pillLabel = previewing ? '暂停' : '试听';
  return `<div class="dup-option${checked ? ' is-selected' : ''}${previewing ? ' is-previewing' : ''}" data-group-id="${gid}" data-choice="${ch}">` +
    `<button type="button" class="dup-preview-icon-btn${previewing ? ' is-previewing' : ''}" data-preview-url="${esc(previewUrl)}" data-group-id="${gid}" data-choice="${ch}" data-full-name="${esc(fullName)}" aria-label="${pillLabel} ${esc(fullName)}" data-tip="${pillLabel}">${previewing ? ICON.pause : ICON.play}</button>` +
    `<div class="dup-option-head"><label class="dup-option-label">` +
      `<input type="radio" name="dup-${gid}" value="${ch}" data-group-id="${gid}"${checked ? ' checked' : ''} />` +
      `<span class="dup-option-name" data-tip="${esc(fullName)}">${esc(role)}</span>` +
    `</label></div>` +
    dupAttrsHtml(Object.assign({}, meta, { origin }), best) +
    `<div class="dup-option-path" data-tip="${esc(path)}"><span>${esc(path)}</span></div>` +
  `</div>`;
}

/** 渲染重复对比组（唯一容器为 #duplicates-modal 弹窗的 #dup-groups）。 */
function renderDuplicateGroups(list, box = $('dup-groups')) {
  box.innerHTML = '';
  if (!list.length) {
    box.innerHTML = '<div class="dup-empty">' + esc(t('dup.no_groups', { _fallback: '没有待处理的重复组' })) + '</div>';
    return;
  }
  list.forEach((g, gi) => {
    const choices = [];
    if (g.existing) choices.push('existing');
    (g.candidates || []).forEach((c) => choices.push(c.id));
    // 会话内草稿 > 历史决策预选 > 默认保留库内那份；「稍后处理」只留草稿、不提交决策。
    let selected = state.dupDraftChoices[g.id];
    if (!choices.includes(selected)) selected = g.suggested;
    if (!choices.includes(selected)) selected = g.existing ? 'existing' : choices[0];
    const isPreviewing = (choice) => !!(dupPreview && dupPreview.groupId === g.id && dupPreview.choice === choice
      && $('dup-preview-audio').dataset.url === dupPreview.url);
    const best = dupBestMetrics(g);
    const options = [];
    if (g.existing) {
      options.push(dupOptionHtml(
        g, 'existing', '库内', '曲库内的版本', g.existing,
        `/api/audio/${encodeURIComponent(g.existing.local_id)}`, selected === 'existing', isPreviewing('existing'), best
      ));
    }
    (g.candidates || []).forEach((c, ci) => {
      const label = (c.source || '').split(/[\\/]/).pop() || `新文件 ${ci + 1}`;
      options.push(dupOptionHtml(
        g, c.id, `新 ${ci + 1}`, `新文件 ${ci + 1}：${label}`, c,
        `/api/duplicates/preview/${encodeURIComponent(c.id)}`, selected === c.id, isPreviewing(c.id), best
      ));
    });
    const div = document.createElement('div');
    div.className = 'dup-group';
    div.innerHTML =
      `<div class="dup-group-title">${gi + 1}. ${esc(g.title || '未知曲目')}</div>` +
      `<div class="dup-group-meta">${esc(g.artist || '')}，${esc((g.format || '').toUpperCase())}，${options.length} 个版本，${esc(DUP_ORIGIN_LABELS[g.origin] || g.origin || '')}</div>` +
      (g.last_choice ? `<div class="dup-last">${esc(g.last_choice)}（已预选，可调整）</div>` : '') +
      (!g.existing ? '<div class="dup-last">该组均为新文件，默认选中第一份</div>' : '') +
      `<div class="dup-options"><span class="dup-selection-indicator" aria-hidden="true"></span>${options.join('')}</div>`;
    box.appendChild(div);
  });
}

/** 组内选中高亮块位置同步：读当前 .is-selected 行的 offsetTop/offsetHeight 写 CSS 变量。
    与 .seg-indicator / .tab-indicator 同语言，只动 transform，首次定位 instant 避免从 0 飞入。 */
function syncDupSelectionIndicator(wrap, instant = false) {
  if (!wrap) return;
  const sel = wrap.querySelector('.dup-option.is-selected');
  const ind = wrap.querySelector('.dup-selection-indicator');
  if (!sel || !ind) return;
  if (instant) ind.classList.add('is-instant');
  wrap.style.setProperty('--dup-sel-y', sel.offsetTop + 'px');
  wrap.style.setProperty('--dup-sel-h', sel.offsetHeight + 'px');
  if (instant) {
    void ind.offsetHeight;
    ind.classList.remove('is-instant');
  }
}
function syncDupSelectionIndicators(instant = false) {
  document.querySelectorAll('#dup-groups .dup-options').forEach((wrap) =>
    syncDupSelectionIndicator(wrap, instant));
}
window.addEventListener('resize', () => {
  if (!$('duplicates-modal').hidden) syncDupSelectionIndicators(true);
});

// 音质分级口径与 audio_meta.rs::quality_tier_from_parts 一致（单一真源，不另造标准）。
const DUP_LOSSLESS_FMTS = new Set(['flac', 'alac', 'ape', 'wav', 'wave', 'aiff', 'aif', 'wv', 'wavpack']);
const DUP_TIER_RANK = { hires: 4, lossless: 3, exhigh: 2, higher: 1, standard: 0 };
function dupQualityTier(m) {
  const fmt = String(m.format || '').trim().toLowerCase();
  const sr = Number(m.sample_rate) || 0;
  const bd = Number(m.bit_depth) || 0;
  const br = Number(m.bitrate) || 0; // 后端 bitrate 已是 kbps
  if (DUP_LOSSLESS_FMTS.has(fmt) || bd > 0) return (bd >= 24 && sr >= 96000) ? 'hires' : 'lossless';
  if (br >= 192) return 'exhigh';
  if (br >= 128) return 'higher';
  return 'standard';
}
// v1.5.6 同码率有损编码效率，与 duplicates.rs::codec_rank 同口径：Opus > OGG Vorbis > AAC > MP3。
const DUP_CODEC_RANK = { opus: 4, ogg: 3, oga: 3, vorbis: 3, aac: 2, m4a: 2, mp3: 1 };
function dupCodecRank(m) {
  const fmt = String(m.format || '').trim().toLowerCase();
  // m4a 有位深时已归无损档，不参与有损编码效率排序
  if (fmt === 'm4a' && (Number(m.bit_depth) || 0) > 0) return 0;
  return DUP_CODEC_RANK[fmt] || 0;
}
/** 音质择优：档位 > 位深 > 采样率 > 码率 > 编码效率；完全相同返回 false（保留库内版本，少动文件）。 */
function dupBetterQuality(cur, best) {
  const pair = (m) => [DUP_TIER_RANK[dupQualityTier(m)] || 0,
    Number(m.bit_depth) || 0, Number(m.sample_rate) || 0, Number(m.bitrate) || 0, dupCodecRank(m)];
  const a = pair(cur), b = pair(best);
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] > b[i];
  return false;
}
function dupFileSize(m) { return Number(m.file_size || m.size) || 0; }

/** 三态 seg 回显：选音质 / 自定义 / 选体积，复用全项目 .seg 指示块口径。 */
function syncDupBulkMode(mode) {
  const seg = $('dup-bulk-seg');
  if (!seg) return;
  state.dupBulkMode = mode;
  seg.querySelectorAll('.seg-btn').forEach((btn) => {
    const on = btn.dataset.bulk === mode;
    btn.classList.toggle('active', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
  syncSegIndicator(seg);
}

/** 批量勾选：只改 radio 与会话草稿，绝不提交决策；平手保留库内版本。 */
function applyDupBulkChoice(mode) {
  let changed = 0;
  const inputs = Array.from(document.querySelectorAll('#dup-groups input[type="radio"]'));
  state.duplicateGroups.forEach((g) => {
    const opts = [];
    if (g.existing) opts.push({ choice: 'existing', meta: g.existing });
    (g.candidates || []).forEach((c) => opts.push({ choice: c.id, meta: c }));
    if (!opts.length) return;
    let best = opts[0];
    for (let i = 1; i < opts.length; i++) {
      const better = mode === 'size'
        ? dupFileSize(opts[i].meta) > dupFileSize(best.meta)
        : dupBetterQuality(opts[i].meta, best.meta);
      if (better) best = opts[i];
    }
    state.dupDraftChoices[g.id] = best.choice;
    const input = inputs.find((el) => el.dataset.groupId === g.id && el.value === best.choice);
    if (input) {
      input.checked = true;
      const wrap = input.closest('.dup-options');
      if (wrap) {
        wrap.querySelectorAll('.dup-option').forEach((el) =>
          el.classList.toggle('is-selected', el.contains(input)));
        syncDupSelectionIndicator(wrap);
      }
    }
    changed += 1;
  });
  syncDupBulkMode(mode);
  setHint(mode === 'size'
    ? `已按体积最大勾选 ${changed} 组，可逐组调整后应用`
    : `已按音质择优勾选 ${changed} 组，可逐组调整后应用`);
}

// 唯一试听状态：单 <audio> + 一条底部进度条，卡片只保留小 ▶ 图标（避免 N 个按钮状态各自为政）。
let dupPreview = null; // { groupId, choice, url }
// 试听序号——A→B 快速切换时，A 被 abort 的 catch 不得清掉 B 的状态。
let dupPreviewSeq = 0;

function fmtDupTime(sec) {
  if (!Number.isFinite(sec) || sec < 0) return '0:00';
  const s = Math.floor(sec);
  return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0');
}

/** 由单一状态同步底部播放/进度条与卡片标记。 */
function syncDupPreviewUI() {
  const a = $('dup-preview-audio');
  const toggle = $('dup-preview-toggle');
  const seek = $('dup-preview-seek');
  const time = $('dup-preview-time');
  if (!a || !toggle || !seek || !time) return;
  const active = !!dupPreview && a.dataset.url === dupPreview.url;
  const playing = active && !a.paused;
  const dur = Number.isFinite(a.duration) && a.duration > 0 ? a.duration : 0;
  const cur = active && Number.isFinite(a.currentTime) ? a.currentTime : 0;
  toggle.innerHTML = playing ? ICON.pause : ICON.play;
  toggle.dataset.tip = playing ? '暂停试听' : '试听';
  toggle.setAttribute('aria-label', playing ? '暂停试听' : '试听');
  toggle.disabled = !active;
  seek.disabled = !active || !dur;
  const pct = dur ? Math.round(cur / dur * 1000) : 0;
  seek.value = String(pct);
  seek.style.setProperty('--dup-progress', (pct / 10) + '%');
  time.textContent = fmtDupTime(cur) + ' / ' + fmtDupTime(dur);
  document.querySelectorAll('#dup-groups .dup-option').forEach((el) => {
    const on = active && el.dataset.groupId === dupPreview.groupId && el.dataset.choice === dupPreview.choice;
    el.classList.toggle('is-previewing', on);
    const btn = el.querySelector('.dup-preview-icon-btn');
    if (!btn) return;
    const label = on && playing ? '暂停' : '试听';
    btn.classList.toggle('is-previewing', on);
    btn.innerHTML = on && playing ? ICON.pause : ICON.play;
    btn.dataset.tip = label;
    btn.setAttribute('aria-label', label + ' ' + (btn.dataset.fullName || ''));
  });
}

function previewDuplicate(url, btn) {
  const a = $('dup-preview-audio');
  if (!a) return;
  stopTrashPreview();
  const seq = ++dupPreviewSeq;
  if (dupPreview && dupPreview.url === url && !a.paused) {
    a.pause();
    dupPreview = null;
    delete a.dataset.url;
    syncDupPreviewUI();
    return;
  }
  if (a.dataset.url !== url) {
    a.dataset.url = url;
    a.src = url;
  }
  dupPreview = { groupId: btn.dataset.groupId || '', choice: btn.dataset.choice || '', url };
  syncDupPreviewUI();
  const played = a.play();
  if (played && typeof played.catch === 'function') {
    played.catch(() => {
      if (seq !== dupPreviewSeq || a.dataset.url !== url) return;
      dupPreview = null;
      delete a.dataset.url;
      syncDupPreviewUI();
    });
  }
}

function stopDuplicatePreview() {
  const a = $('dup-preview-audio');
  dupPreviewSeq += 1;
  dupPreview = null;
  if (a) { a.pause(); a.removeAttribute('src'); a.load(); delete a.dataset.url; }
  syncDupPreviewUI();
}

async function openDuplicatesDialog() {
  stopTrashPreview();
  const { data } = await api('/api/duplicates');
  if (!data || !data.ok) {
    setHint((data && data.error) || '读取重复组失败');
    return;
  }
  const list = data.groups || [];
  state.duplicateGroups = list;
  // 已提交/已消失的组清掉草稿，仍挂起的组保留用户点「稍后处理」时的选择。
  const liveIds = new Set(list.map((g) => g.id));
  Object.keys(state.dupDraftChoices).forEach((id) => { if (!liveIds.has(id)) delete state.dupDraftChoices[id]; });
  state.duplicatesDir = data.pending_dir || state.duplicatesDir;
  state.duplicatesLogPath = data.log_path || '';
  updateDupBadge(data.count == null ? list.length : data.count);
  if (!list.length) {
    // v1.3.14：入口常显后，「打开处理窗口」始终弹窗；0 组显示已有空态，不早退只弹黄条。
    $('dup-count').textContent = '暂无待处理的重复组';
    $('dup-path').textContent = '';
    renderDuplicateGroups(list);
    // v1.6.0：公共弹窗尺寸 2 档——0 组空态收窄到 480px，有组保持 920px。
    $('duplicates-modal').querySelector('.dup-modal').classList.add('modal-size-narrow');
    $('duplicates-modal').hidden = false;
    syncDupBulkMode('custom');
    await refreshDuplicateBadge(); // 角标过期时立即收敛，避免左下状态栏仍显示旧组数
    return;
  }
  $('dup-count').textContent = `共 ${list.length} 组待处理（全部未决组一次展示）`;
  $('dup-path').textContent = state.duplicatesDir
    ? `挂起文件：${state.duplicatesDir}（稍后处理不会移动文件；换曲库时随曲库保留）` : '';
  renderDuplicateGroups(list);
  $('duplicates-modal').querySelector('.dup-modal').classList.remove('modal-size-narrow');
  $('duplicates-modal').hidden = false;
  syncDupSelectionIndicators(true);
  syncDupBulkMode(state.dupBulkMode);
}

function closeDuplicatesDialog() {
  stopDuplicatePreview();
  $('duplicates-modal').hidden = true;
}

/** 提交重复决策：唯一入口为 #duplicates-modal 对比弹窗，设置页只保留轻量入口。 */
async function submitDuplicateDecisions() {
  const inputs = Array.from(document.querySelectorAll('#dup-groups input[type="radio"]:checked'));
  const decisions = inputs.map((el) => ({ group_id: el.dataset.groupId, choice: el.value }))
    .filter((d) => d.group_id && d.choice);
  if (!decisions.length) { setHint('请先为每组选择要保留的版本'); return; }
  const btn = $('dup-apply');
  btn.disabled = true;
  // v1.3.13：决策本就是导入过程的一部分——立刻关弹窗并接入统一进度面板，
  // 后端按组上报 /api/import-progress，期间主界面可继续听歌/浏览，不再空转等待。
  closeDuplicatesDialog();
  showProgressPanel('应用重复文件决策');
  startProgressPolling();
  const { data } = await api('/api/duplicates/decide', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ decisions }),
  });
  btn.disabled = false;
  if (!data || !data.ok) {
    stopProgressPolling();
    finishProgressPanel();
    setHint((data && data.error) || '提交决策失败');
    return;
  }
  finishProgressTask();
  const failed = data.failed || [];
  if (failed.length) setHint(`部分决策未生效：${failed.join('；')}`);
  else setHintOk(`已处理 ${data.applied} 组重复文件`);
  updateDupBadge(data.pending_duplicates);
  // v0.12.7：替换决策可能修正归属，曲源分组即时重算（只 UPDATE 同一行，local_id 不变）。
  if (state.activeTab === 'sources') await loadSourceGroups();
  // v1.3.13：正常情况下全部组已处理、无未决组；失败/并发新组只以提示与角标告知，
  // 不再自动重开对比弹窗打断主界面。
  await refreshDuplicateBadge();
  // finishProgressTask() 已无条件 reloadCurrentTracks()，不再重复拉一次全量列表。
}

$('dup-later').addEventListener('click', () => {
  // W4：稍后处理不提交决策，挂起文件保持留在 .mt/pending-duplicates/。
  closeDuplicatesDialog();
  setHint(state.pendingDuplicates
    ? `已保留 ${state.pendingDuplicates} 组待处理重复文件，可点左下状态栏「${state.pendingDuplicates} 组待处理重复」继续` : '已关闭对比窗口');
});
$('dup-bulk-seg').addEventListener('click', (e) => {
  const btn = e.target.closest && e.target.closest('.seg-btn');
  if (!btn) return;
  const mode = btn.dataset.bulk;
  if (mode === 'custom') syncDupBulkMode('custom');
  else applyDupBulkChoice(mode);
});
$('dup-apply').addEventListener('click', () => submitDuplicateDecisions());
$('dup-close').addEventListener('click', closeDuplicatesDialog);
$('src-dup-open').addEventListener('click', openDuplicatesDialog);

/** change / click 事件委托：弹窗重复容器（整行选中 + 高亮块滑动 + 试听）。 */
let dupRowDown = null;
function bindDuplicateGroups(box) {
  if (!box) return;
  box.addEventListener('change', (e) => {
    const input = e.target;
    if (!input.matches || !input.matches('input[type="radio"]')) return;
    const wrap = input.closest('.dup-options');
    if (!wrap) return;
    if (input.dataset.groupId) state.dupDraftChoices[input.dataset.groupId] = input.value;
    if (state.dupBulkMode !== 'custom') syncDupBulkMode('custom');
    wrap.querySelectorAll('.dup-option').forEach((el) =>
      el.classList.toggle('is-selected', el.contains(input)));
    syncDupSelectionIndicator(wrap);
  });
  box.addEventListener('mousedown', (e) => {
    const opt = e.target.closest && e.target.closest('.dup-option');
    dupRowDown = opt ? { opt, x: e.clientX, y: e.clientY } : null;
  });
  box.addEventListener('click', (e) => {
    const btn = e.target.closest && e.target.closest('[data-preview-url]');
    if (btn) { dupRowDown = null; e.preventDefault(); previewDuplicate(btn.dataset.previewUrl, btn); return; }
    const opt = e.target.closest && e.target.closest('.dup-option');
    const down = dupRowDown;
    dupRowDown = null;
    if (!opt) return;
    // 行内拖选文字（复制路径 / 指标）或跨行拖动不触发选中。
    const sel = window.getSelection && window.getSelection();
    if (sel && !sel.isCollapsed && sel.anchorNode && opt.contains(sel.anchorNode)) return;
    if (down && down.opt === opt &&
        (Math.abs(e.clientX - down.x) > 4 || Math.abs(e.clientY - down.y) > 4)) return;
    const input = opt.querySelector('input[type="radio"]');
    if (!input || input.checked) return;
    input.checked = true;
    input.dispatchEvent(new Event('change', { bubbles: true }));
  });
  // v1.3.22：路径静态渲染完整字符串（占满剩余宽度），仅在真实溢出且鼠标悬停时滚动，完整路径另见 title；零新增读盘 / 常驻定时器。
  box.addEventListener('mouseover', (e) => {
    const p = e.target.closest && e.target.closest('.dup-option-path');
    if (!p || p.classList.contains('is-scrolling')) return;
    const span = p.firstElementChild;
    if (!span) return;
    const shift = Math.max(0, span.scrollWidth - p.clientWidth);
    if (shift <= 4) return;
    p.style.setProperty('--dup-path-shift', shift + 'px');
    p.classList.add('is-scrolling');
  });
  box.addEventListener('mouseout', (e) => {
    const p = e.target.closest && e.target.closest('.dup-option-path');
    if (p && !p.contains(e.relatedTarget)) p.classList.remove('is-scrolling');
  });
}
bindDuplicateGroups($('dup-groups'));
const dupAudio = $('dup-preview-audio');
['loadedmetadata', 'timeupdate', 'play', 'pause', 'durationchange'].forEach((ev) =>
  dupAudio.addEventListener(ev, syncDupPreviewUI));
dupAudio.addEventListener('ended', () => {
  stopDuplicatePreview(); // 试听结束后回到中性态，底部进度条归零
});
$('dup-preview-toggle').addEventListener('click', () => {
  if (!dupPreview || dupAudio.dataset.url !== dupPreview.url) return;
  const seq = ++dupPreviewSeq;
  if (dupAudio.paused) {
    const played = dupAudio.play();
    if (played && typeof played.catch === 'function') {
      played.catch(() => {
        if (seq !== dupPreviewSeq || dupAudio.dataset.url !== dupPreview.url) return;
        dupPreview = null;
        delete dupAudio.dataset.url;
        syncDupPreviewUI();
      });
    }
  } else {
    dupAudio.pause();
  }
  syncDupPreviewUI();
});
$('dup-preview-seek').addEventListener('input', (e) => {
  if (!dupPreview || dupAudio.dataset.url !== dupPreview.url) return;
  if (!(Number.isFinite(dupAudio.duration) && dupAudio.duration > 0)) return;
  dupAudio.currentTime = (Number(e.target.value) / 1000) * dupAudio.duration;
  e.target.style.setProperty('--dup-progress', (Number(e.target.value) / 10) + '%');
  syncDupPreviewUI();
});
syncDupPreviewUI();
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (ctxEscConsumed) { ctxEscConsumed = false; return; }
  if (closeAllCapsuleGroups()) return;
  if (!$('tag-editor-modal').hidden) { closeTagEditor(); return; }
  // v1.8.17：导出运行态 Esc 与取消 / 关闭按钮同守卫，不强行关闭弹窗（与 export-cancel / export-close 一致）。
  if (!$('export-modal').hidden) {
    if (exportConfirmState && exportConfirmState.phase === 'running') return;
    closeExportConfirm(false);
    return;
  }
  if (!$('duplicates-modal').hidden) { closeDuplicatesDialog(); return; }
  if (!$('trash-modal').hidden) { closeTrashModal(); return; }
  if (!$('init-wizard').hidden) return;              // 向导不可 Esc 关闭
  if (!$('enc-organize-modal').hidden) { $('enc-organize-cancel').click(); return; } // v0.21.24 Esc 全覆盖
  if (!$('import-modal').hidden) { closeImportModal(); return; }
  // v1.8.17：所有通用对话框均可 Esc 关闭（含无输入框的确认 / 报告弹窗）；按取消值收口。
  if (!$('pl-dialog-modal').hidden) { closeDialog(dialogCancelValue); return; }
  if (!$('settings-modal').hidden) $('settings-modal').hidden = true;
  if (state.multiSelect) { setMultiSelect(false); return; }
});
// v0.22.1：清除历史入口迁入重复决策弹窗（设置页历史块已删）；挂起组与决策后端不变。
$('set-dup-clear-history').addEventListener('click', async () => {
  const yes = await showDialog({
    title: '清除历史',
    text: '清空同步与导入流水，重复对比不再提供上次选择的预选；挂起的重复组不受影响。',
    okText: '清除',
  });
  if (!yes) return;
  const { data } = await api('/api/duplicates/history/clear', { method: 'POST' });
  setHint(data && data.ok ? '同步/导入历史已清除' : ((data && data.error) || '清除历史失败'));
  if (data && data.ok) state.dupHistoryCleared = true;
});

// ---------- 散落加密文件处理（扫描发现 → 询问 → 原件留源、逐首转换入库）----------
function maybeShowEncryptedOrganize(paths, force) {
  const list = (paths || []).filter((p) => force || !state.encryptedDismissed.has(p));
  if (!list.length) return;
  state.encryptedOrganizePaths = list;
  const ul = $('enc-organize-list');
  ul.innerHTML = '';
  list.forEach((p, i) => {
    const name = p.split(/[\\/]/).pop() || p;
    const li = document.createElement('li');
    li.innerHTML =
      `<span class="enc-idx">${i + 1}</span>` +
      `<span class="enc-name">${esc(name)}</span>` +
      `<span class="enc-path">${esc(p)}</span>`;
    ul.appendChild(li);
  });
  $('enc-organize-count').textContent = `共发现 ${list.length} 个散落的加密文件`;
  $('enc-organize-modal').hidden = false;
}

$('enc-organize-cancel').addEventListener('click', () => {
  for (const p of state.encryptedOrganizePaths) state.encryptedDismissed.add(p);
  $('enc-organize-modal').hidden = true;
});

$('enc-organize-go').addEventListener('click', async () => {
  const btn = $('enc-organize-go');
  btn.disabled = true;
  setHint('正在处理散落的加密文件…');
  // 批量转换：打开进度面板，逐首显示「正在转换哪一首」。
  showProgressPanel('散落加密文件整理');
  startProgressPolling();
  const { data } = await api('/api/encrypted/organize', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ paths: state.encryptedOrganizePaths }),
  });
  finishProgressTask();
  btn.disabled = false;
  if (!data || !data.ok) {
    setHint((data && data.error) || '处理散落加密文件失败');
    return;
  }
  $('enc-organize-modal').hidden = true;
  // v0.24.2：只显示非零项，长说明移出主提示（与拖入提示口径一致）。
  const parts = [];
  if (data.imported) parts.push(`入库 ${data.imported}`);
  const encSkipped = data.encrypted_skipped ?? data.ncm_skipped ?? 0;
  if (encSkipped) parts.push(`跳过 ${encSkipped} 个加密文件（无对应转换工具）`);
  if (data.skipped) parts.push(`跳过 ${data.skipped}`);
  if (data.failed) parts.push(`失败 ${data.failed}`);
  if (Number(data.blacklist_skipped) || 0) parts.push(`黑名单拦截 ${data.blacklist_skipped} 首，未入库`);
  setHintOk(parts.length ? `加密文件整理完成：${parts.join('、')}` : '加密文件整理完成：无可处理文件');
  await refreshStatus();
  reloadCurrentTracks();
});
// v0.16.2：搜索 180ms 防抖，只在此处（不进 loadTracks 本体），重试 / 切页等即时调用不受影响。
// v1.1.0：输入即切搜索结果页；清空且当前在搜索页则回来源 tab（180ms 防抖不变）。
// v1.7.4：同一防抖窗口内刷新联想下拉；空输入切回历史搜索项。
$('search').addEventListener('input', (e) => {
  const q = e.target.value;
  syncSearchClear();
  if (searchDebounce) clearTimeout(searchDebounce);
  searchDebounce = setTimeout(() => {
    searchDebounce = null;
    if (!q) { if (state.activeTab === 'search') exitSearch(); }
    else enterSearch(q);
    refreshSearchSuggest(q);
  }, 180);
});
// v1.5.14：点「清除 ×」直接清空并复用原生 input 防抖链路（进入/退出搜索页口径不变）。
$('search-clear').addEventListener('click', () => {
  const input = $('search');
  if (!input) return;
  input.value = '';
  syncSearchClear();
  input.dispatchEvent(new Event('input', { bubbles: true }));
  input.focus();
});
// v1.7.4：聚焦展示历史 / 联想；键盘 ↑↓ 选择、Enter 提交、Esc 关闭；失焦收起。
$('search').addEventListener('focus', () => {
  const q = $('search').value.trim();
  if (q) refreshSearchSuggest(q);
  else renderSearchHistoryDropdown();
});
$('search').addEventListener('focusout', () => {
  // 延迟一帧：点下拉项时焦点先移到下拉内按钮，仍属 #topbar-search，不关闭。
  setTimeout(() => {
    const box = $('topbar-search');
    if (!box || !box.contains(document.activeElement)) closeSearchDropdown();
  }, 0);
});
$('search').addEventListener('keydown', (e) => {
  const dd = $('search-dropdown');
  if (e.key === 'Escape') {
    if (dd && !dd.hidden) { e.preventDefault(); closeSearchDropdown(); }
    return;
  }
  if (dd && !dd.hidden && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
    e.preventDefault();
    const n = searchDropdownItems.length;
    if (!n) return;
    searchDropdownActive = (searchDropdownActive + (e.key === 'ArrowDown' ? 1 : -1) + n) % n;
    syncSearchDropdownActive();
    return;
  }
  if (e.key === 'Enter') {
    const picked = dd && !dd.hidden && searchDropdownActive >= 0
      ? searchDropdownItems[searchDropdownActive] : null;
    if (picked) { e.preventDefault(); void activateSearchDropdownItem(picked); return; }
    const q = $('search').value.trim();
    closeSearchDropdown();
    // v1.7.11：Enter 是显式提交，清掉在途防抖并立即提交，避免记下与结果页不一致的旧词。
    if (q) {
      if (searchDebounce) { clearTimeout(searchDebounce); searchDebounce = null; }
      enterSearch(q);
      pushSearchHistory(q);
    }
  }
});
$('search-dropdown').addEventListener('click', (e) => {
  if (e.target.closest('[data-sd-act="clear-history"]')) {
    searchHistory = [];
    saveSearchHistory();
    renderSearchHistoryDropdown();
    return;
  }
  const itemEl = e.target.closest('[data-sd-idx]');
  const picked = itemEl ? searchDropdownItems[Number(itemEl.dataset.sdIdx)] : null;
  if (picked) void activateSearchDropdownItem(picked);
});
// ============ v0.23.0：视图切换历史（前进 / 后退） ============
// 历史栈只记录「用户主动导航」产生的落点，回放时不写栈（navReplaying 守卫）。
const NAV_SCROLL_IDS = ['library-scroll', 'pl-content', 'al-content', 'ar-content', 'sv-content'];
const NAV_TAB_LABEL = {
  library: '全部', playlists: '列表', albums: '专辑',
  artists: '歌手', favorites: '喜爱', sources: '曲源', search: '搜索'
};
function navKey() {
  switch (state.activeTab) {
    case 'albums': return state.currentAlbum ? state.currentAlbum.name : '';
    case 'artists': return state.currentArtist ? state.currentArtist.name : '';
    case 'playlists': return state.currentPlaylist ? String(state.currentPlaylist.id) : '';
    case 'sources': return state.currentSource ? String(state.currentSource.id) : '';
    case 'search': return state.searchQuery || '';
    default: return '';
  }
}
// v0.23.4：专辑墙「墙 ↔ 详情」二级态也纳入历史，供全局前进后退回放。
function navPicked() {
  const pane = $('albums-pane');
  return !!(pane && state.activeTab === 'albums' && pane.classList.contains('album-picked'));
}
function navScroll() {
  const map = {};
  NAV_SCROLL_IDS.forEach((id) => { const el = $(id); if (el) map[id] = el.scrollTop; });
  return map;
}
function navRestoreScroll(map) {
  if (!map) return;
  NAV_SCROLL_IDS.forEach((id) => {
    const el = $(id);
    if (el && typeof map[id] === 'number') el.scrollTop = map[id];
  });
}
function navLabel(entry) {
  if (!entry) return '';
  const base = NAV_TAB_LABEL[entry.tab] || '视图';
  if (!entry.key) return base;
  if (entry.tab === 'playlists') {
    const pl = state.playlists.find((p) => String(p.id) === entry.key);
    return base + ' · ' + (pl ? pl.name : entry.key);
  }
  if (entry.tab === 'sources') {
    return base + ' · ' + entry.key;
  }
  return base + ' · ' + entry.key;
}
function navSyncButtons() {
  const back = $('nav-back'), fwd = $('nav-forward');
  if (back) back.disabled = state.navIndex <= 0;
  if (fwd) fwd.disabled = state.navIndex < 0 || state.navIndex >= state.navHistory.length - 1;
}
// 提交一次导航落点：去重 / 截断前进分支 / 上限 50。
function commitNav() {
  if (state.navReplaying) return;
  const snap = { tab: state.activeTab, key: navKey(), scroll: navScroll(), picked: navPicked() };
  const cur = state.navHistory[state.navIndex];
  if (cur && cur.tab === snap.tab && cur.key === snap.key && cur.picked === snap.picked) {
    cur.scroll = snap.scroll;
    navSyncButtons();
    return;
  }
  if (state.navIndex < state.navHistory.length - 1) {
    state.navHistory.length = state.navIndex + 1;
  }
  state.navHistory.push(snap);
  if (state.navHistory.length > 50) state.navHistory.shift();
  state.navIndex = state.navHistory.length - 1;
  navSyncButtons();
}
// Tab 点击入口：切换后提交历史。
// v1.0.12：透传 e.detail，双击第二下（detail>1）的同 Tab 导航跳过同步定位，
// 避免它先滚到旧曲 A——紧随的 dblclick 会起播新曲并定位一次。
function navigateTab(tab, detail) {
  switchTab(tab, detail);
  commitNav();
}
// 回放历史条目：不写栈，恢复 tab + 二级选中 + 滚动。
// v1.0.0：回放代次——只作废过期的「最终视图修正」，同步导航副作用与 finally 收口照常。
let navReqSeq = 0;
async function goNavTo(idx) {
  if (idx < 0 || idx >= state.navHistory.length || idx === state.navIndex) return;
  const seq = ++navReqSeq;
  const target = state.navHistory[idx];
    state.navIndex = idx;
    state.navReplaying = true;
    try {
      // v1.1.0：回放搜索页先恢复查询词（含搜索框显示），让 switchTab 按历史词加载。
      if (target.tab === 'search') {
        state.searchQuery = target.key || '';
        const searchEl = $('search');
        if (searchEl) searchEl.value = state.searchQuery;
        syncSearchClear();
        // v1.1.2：回放搜索页前先解除 hidden，switchTab 读 offsetTop 才有效。
        syncSearchTab();
      }
      if (state.activeTab !== target.tab) switchTab(target.tab);
    const pending = state.groupLoads[target.tab];
    if (pending) await pending;
    if (target.key) {
      if (target.tab === 'albums') await selectAlbum(target.key);
      else if (target.tab === 'artists') await selectArtist(target.key);
      else if (target.tab === 'playlists' && /^\d+$/.test(target.key)) await selectPlaylist(Number(target.key));
      else if (target.tab === 'sources') await loadSourceTracks(target.key);
      // v1.1.0：同 tab 回放搜索词变化需重新加载（跨 tab 时 switchTab 已加载，此处幂等）。
      else if (target.tab === 'search') await loadTracks(state.searchQuery);
    }
    if (seq !== navReqSeq) return; // v1.0.0：过期回放不写最终视图修正（finally 仍统一收口）
    // v0.23.4：selectAlbum 回放会强制进入详情，须按快照纠正墙/详情态；
    // 离开专辑 Tab 时一并清掉，避免下次切回仍停在详情。
    const albPane = $('albums-pane');
    if (albPane) albPane.classList.toggle('album-picked', target.tab === 'albums' && !!target.picked);
    navRestoreScroll(target.scroll);
  } finally {
    state.navReplaying = false;
    // v0.24.17：回放统一收口——回放期间各 selectXxx/switchTab 跳过判定，避免中间态污染基准；
    // 回放结束后按最终身份判一次（详情↔墙、切详情关浮层；仅滚动位置变化 sig 不变则不关）。
    closeFloatingOnViewChange();
    navSyncButtons();
    closeNavMenu();
  }
}
function goNav(delta) { goNavTo(state.navIndex + delta); }
// 长按 / 右键弹出历史下拉：列出该方向可达的条目，点选直达。
function openNavMenu(dir) {
  const menu = $('nav-history-menu');
  if (!menu) return;
  const anchor = dir === 'back' ? $('nav-back') : $('nav-forward');
  menu.innerHTML = '';
  const indices = [];
  if (dir === 'back') {
    for (let i = state.navIndex - 1; i >= 0; i--) indices.push(i);
  } else {
    for (let i = state.navIndex + 1; i < state.navHistory.length; i++) indices.push(i);
  }
  if (!indices.length) return;
  const head = document.createElement('div');
  head.className = 'ctx-menu-head';
  head.textContent = dir === 'back' ? '之前访问' : '之后访问';
  menu.appendChild(head);
  const items = document.createElement('div');
  items.className = 'ctx-menu-items';
  indices.forEach((i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'ctx-item';
    b.setAttribute('role', 'menuitem');
    b.textContent = navLabel(state.navHistory[i]);
    b.addEventListener('click', (e) => { e.stopPropagation(); goNavTo(i); });
    items.appendChild(b);
  });
  menu.appendChild(items);
  menu.hidden = false;
  if (anchor) {
    const r = anchor.getBoundingClientRect();
    const vp = fixedViewportSize();
    const w = menu.offsetWidth;
    const h = menu.offsetHeight;
    menu.style.top = Math.round(Math.max(8, Math.min(r.bottom + 6, vp.h - h - 8))) + 'px';
    menu.style.left = Math.round(Math.max(8, Math.min(r.right - w, vp.w - w - 8))) + 'px';
  }
}
function closeNavMenu() { const m = $('nav-history-menu'); if (m) m.hidden = true; }

// ---------- 左侧 tab 选择栏（全部曲库 / 播放列表 / 专辑 / 歌手 / 喜爱）----------
// #32：收藏与专辑/歌手同级，只是没有二级栏：直接复用 #library-pane 的单张歌曲表格。
function switchTab(tab, detail) {
  closeTrackContextMenu();
  stopTrashPreview();
  if (window.hideTrackHoverCard) window.hideTrackHoverCard();
  // v1.6.0/1.6.1：切视图自动退出多选模式并清空勾选集合；胶囊归位放到 activeTab/pane 更新之后（v1.6.8）。
  if (state.multiSelect) setMultiSelect(false);
  const prevTab = state.activeTab;
  // v0.25.8：同 Tab 重复点击跳过 pane 入场动画与数据重载；导航/高亮等副作用照常。
  const sameTab = tab === prevTab;
  // v1.0.12：双击第二下（detail>1）的同 Tab 导航，跳过同步定位当前曲——
  // 紧随的 dblclick 将起播新曲并定位一次，避免这里先滚到旧曲 A 造成「滚两次」。
  const skipLocate = sameTab && Number(detail) > 1;
  // 不升版打磨：点任何真 tab，竖条目标回归 active（清掉分组头覆盖）。
  state.navIndicatorTarget = null;
  state.activeTab = tab;
  // #30：modern 皮肤 stage 顶部标题由 CSS 伪元素读取属性；classic 完全不消费。
  document.body.dataset.tab = tab;
  const toolbar = document.querySelector('.toolbar');
  if (toolbar) {
    toolbar.dataset.title = ({
      library: '全部', playlists: '列表', albums: '专辑', artists: '歌手',
      favorites: '喜爱', sources: '曲源', search: '搜索结果'
    })[tab] || '全部';
  }
  ['library', 'playlists', 'albums', 'artists', 'favorites', 'sources', 'search'].forEach((v) => {
    const btn = $(v === 'favorites' ? 'btn-favorites' : 'tab-' + v);
    if (btn) btn.classList.toggle('active', tab === v);
  });
  // 收藏与曲库共用同一张表格 DOM；其余页面各自独立 pane。
  $('library-pane').hidden = !(tab === 'library' || tab === 'favorites' || tab === 'search');
  $('playlists-pane').hidden = (tab !== 'playlists');
  $('albums-pane').hidden = (tab !== 'albums');
  $('artists-pane').hidden = (tab !== 'artists');
  $('sources-view-pane').hidden = (tab !== 'sources');
  const fb = $('track-filter-bar');
  if (fb) fb.hidden = (tab === 'favorites');
  const bar = $('favorites-bar');
  if (bar) bar.hidden = (tab !== 'favorites');
  // v0.21.16：给当前显示的视图投一次性淡入（只动 opacity，hidden 硬切与列表加载不变）。
  const shownPane = $('library-pane').hidden === false ? $('library-pane')
    : !$('playlists-pane').hidden ? $('playlists-pane')
    : !$('albums-pane').hidden ? $('albums-pane')
    : !$('artists-pane').hidden ? $('artists-pane')
    : !$('sources-view-pane').hidden ? $('sources-view-pane') : null;
  if (!sameTab && shownPane) {
    shownPane.classList.remove('tab-pane-enter'); void shownPane.offsetWidth; shownPane.classList.add('tab-pane-enter');
  }
  // v0.21.17：主导航指示竖条跟随 active tab 滑动。
  syncMainNavIndicator();
  syncSelectionHighlight(tab);
  // v1.6.8：activeTab 与 pane hidden 已更新，胶囊随新视图迁入对应三级标题栏槽位（含播放列表）。
  syncMultiCapsuleSlot();
  // v0.25.7：同 Tab 重复单击跳过数据 GET + render（v0.25.8 起连 pane 入场动画也跳过）；
  // 跨 Tab 仍按原口径取权威列表。搜索/筛选/扫描/导入/错误重试都走各自的显式 loadTracks，不经过这里。
  // 切到对应面板时载入列表。
  // v1.0.1：收集本视图的加载 Promise，就绪后把当前播放曲滚动定位到该列表（不在列表内静默跳过）。
  const locateTasks = [];
  if (!sameTab && tab === 'playlists') {
    locateTasks.push(loadPlaylists());
    if (state.currentPlaylist) locateTasks.push(loadPlaylistTracks(state.currentPlaylist.id));
  }
  if (!sameTab && tab === 'albums') locateTasks.push(state.groupLoads.albums = loadAlbums());
  if (!sameTab && tab === 'artists') locateTasks.push(state.groupLoads.artists = loadArtists());
  // v0.12.7：曲源页复用「二级分组 + 三级曲目」骨架，进入时按归属重新分组。
  if (!sameTab && tab === 'sources') locateTasks.push(loadSourceGroups());
  // #33：进入收藏视图先同步按当前缓存重绘，再异步取权威集合。不能只等 loadFavorites()，
  // 否则后端稍慢 / 不可用时表格会残留「全部曲库」的行（用户报告「点进去是全部音乐」）。
  if (!sameTab && tab === 'favorites') {
    renderTracks();
    locateTasks.push(loadFavorites(true));
  }
  // #32：从收藏切回曲库必须重绘表格，否则会停留在收藏集合（空收藏时表现为空白）。
  // 仅跨 Tab 时执行；同 Tab 单击「全部」绝不碰表格 DOM。
  // v1.5.13：state.tracks 在搜索页装的是筛选结果，切回「全部」前先清掉这份缓存，
  // 避免 renderTracks() 把搜索结果闪现在曲库视图。
  if (!sameTab && tab === 'library') {
    if (prevTab === 'favorites' || prevTab === 'search') {
      if (state.tracksQuery) {
        state.tracks = [];
        state.sortBase.library = [];
      }
      renderTracks();
    }
    locateTasks.push(loadTracks(''));
  }
  // v1.1.0：搜索页复用曲库表格，加载搜索词对应的权威列表。
  if (!sameTab && tab === 'search') {
    locateTasks.push(loadTracks(state.searchQuery));
  }
  // v1.0.1：切换后定位当前播放曲——跨 Tab 等加载完成再定位；同 Tab（无加载）直接定位。
  // 回放期跳过（滚动位置由 goNavTo 的 navRestoreScroll 快照负责）；不在当前列表则静默。
  // v1.0.12：双击第二下的同 Tab 导航跳过定位（交给 dblclick 起播后统一定位新曲）。
  if (state.navReplaying || skipLocate) { /* 回放 / 双击第二下：不定位 */ }
  else if (locateTasks.length) Promise.all(locateTasks).then(() => locateCurrentTrack(true));
  else locateCurrentTrack(true);
  // v0.24.17：切一级 Tab 收浮层；回放期间跳过，由 goNavTo 的 finally 统一收口。
  if (!state.navReplaying) closeFloatingOnViewChange();
}
// v1.0.12：透传 e.detail 供 switchTab 识别双击第二下（detail>1）跳过同步定位。
$('tab-library').addEventListener('click', (e) => navigateTab('library', e.detail));
$('tab-playlists').addEventListener('click', (e) => navigateTab('playlists', e.detail));
$('tab-albums').addEventListener('click', (e) => navigateTab('albums', e.detail));
$('tab-artists').addEventListener('click', (e) => navigateTab('artists', e.detail));
$('btn-favorites').addEventListener('click', (e) => navigateTab('favorites', e.detail));
// v0.12.8：第 6 个一级 Tab「曲源」的点击绑定。v0.12.7 只加了 DOM 与
// switchTab('sources') 分支却漏了这一行，真机点击无反应；AA32 用真实点击守护。
$('tab-sources').addEventListener('click', (e) => navigateTab('sources', e.detail));
// v1.1.0：第 7 个一级 Tab「搜索结果」点击绑定（detail 透传与其余六 Tab 同口径）。
$('tab-search').addEventListener('click', (e) => navigateTab('search', e.detail));
// v1.1.2：分类浏览分组头折叠/展开（不导航、不入历史，纯布局偏好）。
$('nav-browse-head').addEventListener('click', () => toggleBrowseGroup());
// v0.25.0：回收站入口（rail 底部图标）。
$('btn-trash').addEventListener('click', () => openTrashModal());
// v0.23.18：6 个一级 Tab 双击整组播放；单击导航行为一字不改。
// playTabAll 声明在下方（函数声明提升），此处直接引用。
 [['tab-library', 'library'], ['btn-favorites', 'favorites'],
 ['tab-playlists', 'playlists'], ['tab-albums', 'albums'],
 ['tab-artists', 'artists'], ['tab-sources', 'sources'],
 ['tab-search', 'search']].forEach(([id, tab]) => {
  const el = $(id);
  if (el) el.addEventListener('dblclick', () => playTabAll(tab));
});

// v0.23.0：前进后退按钮交互（单击导航 / 长按 450ms 或右键出历史下拉）。
(function initNavHistoryButtons() {
  const back = $('nav-back'), fwd = $('nav-forward');
  const bindOne = (btn, dir, delta) => {
    if (!btn) return;
    let timer = null, longFired = false;
    btn.addEventListener('pointerdown', (e) => {
      if (btn.disabled || e.button !== 0) return;
      longFired = false;
      timer = setTimeout(() => { longFired = true; openNavMenu(dir); }, 450);
    });
    const clear = () => { if (timer) { clearTimeout(timer); timer = null; } };
    btn.addEventListener('pointerup', () => { clear(); });
    btn.addEventListener('pointerleave', () => { clear(); });
    btn.addEventListener('click', (e) => { e.stopPropagation(); if (longFired) { longFired = false; return; } goNav(delta); });
    btn.addEventListener('contextmenu', (e) => { e.preventDefault(); e.stopPropagation(); openNavMenu(dir); });
  };
  bindOne(back, 'back', -1);
  bindOne(fwd, 'forward', 1);
  // Alt+← / Alt+→ 全局前进后退；输入框聚焦时跳过。
  document.addEventListener('keydown', (e) => {
    if (!e.altKey) return;
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return;
    e.preventDefault();
    goNav(e.key === 'ArrowLeft' ? -1 : 1);
  });
  // v0.24.15：多媒体键补齐视图前进后退——语义键（键盘前进/后退键、或鼠标工具映射出的
  // BrowserBack/BrowserForward，含旧 keyCode 166/167 兜底）为主，物理侧键（XButton1/2 →
  // mousedown button 3/4）兜底。两类都不检查输入框焦点（用户拍板：侧键始终导航），统一走
  // goNav；preventDefault 阻止 WebView 把它当浏览器历史导航吞掉。lastMediaNav 去重防同一次
  // 按键被语义+物理双派发走两级（120ms 窗口，人手连按远大于此）。纯 DOM 层，不引入底层钩子。
  let lastMediaNav = 0;
  const fireMediaNav = (delta) => {
    const now = Date.now();
    if (now - lastMediaNav < 120) return;
    lastMediaNav = now;
    goNav(delta);
  };
  document.addEventListener('keydown', (e) => {
    let delta = 0;
    if (e.key === 'BrowserBack' || e.keyCode === 166) delta = -1;
    else if (e.key === 'BrowserForward' || e.keyCode === 167) delta = 1;
    if (!delta) return;
    e.preventDefault();
    fireMediaNav(delta);
  });
  document.addEventListener('mousedown', (e) => {
    if (e.button !== 3 && e.button !== 4) return;
    e.preventDefault();
    fireMediaNav(e.button === 3 ? -1 : 1);
  });
  // 点击空白处关闭历史下拉。
  document.addEventListener('click', (e) => {
    const m = $('nav-history-menu');
    if (!m || m.hidden) return;
    if (!e.target.closest || !e.target.closest('#nav-history-menu, #nav-back, #nav-forward')) closeNavMenu();
  });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closeNavMenu(); });
  // 首条落点 = 启动视图，保证第一次跳页后即可后退。
  if (!state.navHistory.length) {
    state.navHistory.push({ tab: state.activeTab, key: navKey(), scroll: navScroll() });
    state.navIndex = 0;
  }
  navSyncButtons();
})();

// v0.23.0：状态栏文字点击 → 待处理重复打开曲源页；v0.25.5：错误态点击重试曲库加载。
(function initStatusClick() {
  const st = $('status-text');
  if (!st) return;
  const go = () => {
    // 错误态重试优先（左下角 status-text 此时显示错误文字）；其余按待处理重复处理。
    // dups 分支直接读 pendingDuplicates（与 v0.23.0 旧行为一致，外部改该值无需先 updateChrome）。
    if (state.statusAction === 'retry') { loadTracks(state.tracksQuery); return; }
    if (state.pendingDuplicates > 0 && typeof openDuplicatesDialog === 'function') {
      Promise.resolve(openDuplicatesDialog()).catch(() => setHint('打开待处理重复窗口失败'));
    }
  };
  st.addEventListener('click', go);
  st.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go(); } });
})();

// #30：boot 不调用 switchTab，首屏若已是 modern 皮肤也要有 stage 标题。
(function initStageTitle() {
  document.body.dataset.tab = state.activeTab || 'library';
  const tb = document.querySelector('.toolbar');
  if (tb) tb.dataset.title = '全部';
  // v0.23.2：boot 不调用 switchTab，须主动同步一次主导航竖条，
  // 否则首屏 --tab-y 用 CSS 兜底值，蓝竖条会落在搜索框旁。
  if (typeof syncMainNavIndicator === 'function') syncMainNavIndicator();
})();

// ---------- 播放列表（逻辑层已落地：本地曲库内用户自建，local_id 体系）----------

// 载入全部播放列表（含各自曲目数），并渲染左侧列表。
// v0.19.9：并发序号守卫——右键新建 / 切 tab / 扫描完成等多处会同时触发，
// 先发后回的旧快照必须丢弃，否则刚建的列表会被旧响应覆盖（表现为「列表消失」）。
let playlistsReq = 0;
async function loadPlaylists() {
  const seq = ++playlistsReq;
  const { data } = await api('/api/playlists');
  if (seq !== playlistsReq) return;
  state.playlists = (data && data.playlists) || [];
  renderPlaylists();
}

// ---------- 分组列表公共渲染（播放列表 / 专辑 / 歌手 三页共用） ----------
// 三页的二级列表结构完全同构：<li><span class="pl-name">名称</span><span class="pl-count">曲目数</span></li>
// 仅「唯一键」不同（播放列表用数字 id，专辑/歌手用名称字符串），故用 keyField 参数化。
// 空态统一渲染为「暂无X」提示项（列表本身为空，而非控件无数据）。
function renderGroupList(listId, items, emptyText, keyField, selectedKey, rowActions) {
  const ul = $(listId);
  if (!ul) return;
  ul.innerHTML = '';
  if (!items || !items.length) {
    ul.innerHTML = '<li class="pl-empty">' + esc(emptyText) + '</li>';
    return;
  }
  items.forEach((it) => {
    const li = document.createElement('li');
    li.dataset[keyField] = it[keyField];
    // 名称为空 → 不渲染名称控件；曲目数为空 → 不渲染数量控件。
    const name = detailValue(it.name);
    const count = detailValue(it.track_count);
    li.innerHTML =
      (name !== null ? `<span class="pl-name">${esc(name)}</span>` : '') +
      (count !== null ? `<span class="pl-count">${esc(count)}</span>` : '') +
      (rowActions ? `<span class="pl-row-actions">${rowActions(it).join('')}</span>` : '');
    if (selectedKey !== null && selectedKey !== undefined && it[keyField] === selectedKey) {
      li.classList.add('selected');
    }
    ul.appendChild(li);
  });
}

// #28：分组的年份 / 流派标签（GroupView 的 genre / year_min / year_max 聚合）。
// 空字段一律返回 null，前端整行跳过，不渲染「—」占位（项目强约束）。
function groupYearLabel(g) {
  if (!g) return null;
  const a = g.year_min, b = g.year_max;
  if (a == null && b == null) return null;
  if (a != null && b != null && a !== b) return `${a}–${b}`;
  return String(a != null ? a : b);
}
function groupTagLine(g) {
  if (!g) return null;
  const parts = [];
  const genre = detailValue(g && g.genre);
  if (genre) parts.push(genre);
  const yr = groupYearLabel(g);
  if (yr) parts.push(yr);
  return parts.length ? parts.join('，') : null;
}

// #28：歌手页二级列表 —— 在既有「名字 + 曲目数」行上追加「流派 · 年份范围」副信息。
// 独立渲染，不改共用 renderGroupList（播放列表 / 专辑列表模式保持原样）。
// li[data-name] / .selected 契约与 renderGroupList 完全一致：点击委托、双击整组播放、
// selectArtist 选中高亮、FR-23 队列来源均不受影响。
function renderArtistList() {
  const ul = $('ar-list');
  if (!ul) return;
  const items = state.artists || [];
  ul.innerHTML = '';
  if (!items.length) {
    ul.innerHTML = '<li class="pl-empty">' + esc(t('view.no_artists', { _fallback: '暂无歌手' })) + '</li>';
    return;
  }
  const selected = state.currentArtist ? state.currentArtist.name : null;
  items.forEach((it) => {
    const li = document.createElement('li');
    li.dataset.name = it.name;
    const name = detailValue(it.name);
    const count = detailValue(it.track_count);
    const sub = groupTagLine(it);
    li.innerHTML =
      '<span class="pl-name">' + (name !== null ? esc(name) : '') +
        (sub ? `<small class="pl-sub">${esc(sub)}</small>` : '') + '</span>' +
      (count !== null ? `<span class="pl-count">${esc(count)}</span>` : '');
    if (selected !== null && it.name === selected) li.classList.add('selected');
    ul.appendChild(li);
  });
}

// #27：专辑集合「网格视图」——把同一批分组渲染为封面卡片。
// 刻意复用 renderGroupList 的 `li[data-name]` / `.selected` 契约：点击委托、双击整组播放、
// selectAlbum 的选中高亮、FR-23 播放队列来源全部无需改动；只影响二级栏 al-list 的呈现。
// 封面来自 GroupView.cover_id（组内代表曲目，后端 MIN(local_id) 聚合），走既有 /api/cover/:id；
// 无封面时由捕获阶段的 error 委托换成占位符号，不显示「无封面」字样（空字段不渲染）。
function renderGroupCards(listId, items, emptyText, selectedKey) {
  const ul = $(listId);
  if (!ul) return;
  ul.innerHTML = '';
  if (!items || !items.length) {
    ul.innerHTML = '<li class="pl-empty">' + esc(emptyText) + '</li>';
    return;
  }
  items.forEach((it) => {
    const li = document.createElement('li');
    li.dataset.name = it.name;
    const name = detailValue(it.name);
    const count = detailValue(it.track_count);
    // fallback 常驻在封面容器内、被 img 盖住：封面不可用（/api/cover 返回 204/404）时
    // error 委托只把 img 隐藏即可露出占位，不删 img（保留 DOM，便于断言与后续重试）。
    const cover = it.cover_id
      ? `<img src="/api/cover/${Number(it.cover_id)}" alt="" loading="lazy" />`
      : '';
    // #28：副信息 = 年份 · N 首（对齐重设计稿的「歌手 · 年份 · N 首」，
    // 分组模型暂无歌手字段故省略；年份为空时只显示曲目数）。
    const metaParts = [];
    const yr = groupYearLabel(it);
    if (yr) metaParts.push(yr);
    if (count !== null) metaParts.push(`${count} 首`);
    li.innerHTML =
      `<div class="gcard-art">${cover}<span class="gcard-fallback" aria-hidden="true">${ICON.music}</span></div>` +
      (name !== null ? `<span class="gcard-name">${esc(name)}</span>` : '') +
      (metaParts.length ? `<span class="gcard-count">${esc(metaParts.join('，'))}</span>` : '');
    if (selectedKey !== null && selectedKey !== undefined && it.name === selectedKey) {
      li.classList.add('selected');
    }
    ul.appendChild(li);
  });
}

// v0.24.16：仅播放列表行追加三个图标动作，专辑 / 歌手共用渲染器不受影响。
function playlistRowActions(pl) {
  const n = esc(pl.name);
  return [
    `<button class="md-btn" type="button" data-act="rename" data-tip="重命名「${n}」" aria-label="重命名「${n}」">${ICON_EDIT}</button>`,
    `<button class="md-btn" type="button" data-act="export" data-tip="导出「${n}」" aria-label="导出「${n}」">${ICON_EXPORT}</button>`,
    `<button class="md-btn pl-act-delete" type="button" data-act="delete" data-tip="删除「${n}」" aria-label="删除「${n}」">${ICON_DELETE}</button>`,
  ];
}

function renderPlaylists() {
  renderGroupList(
    'pl-list',
    state.playlists,
    '暂无播放列表',
    'id',
    state.currentPlaylist ? state.currentPlaylist.id : null,
    playlistRowActions,
  );
}

// 新建播放列表：弹窗输入名称 → 后端创建 → 自动选中并打开。
// v1.8.16：弹窗底部另提供「导入 TXT」——从歌单文件（`歌名 - 歌手`）匹配本地曲库生成列表，
// 列表名取文件名（后端按重名自动追加 (2)/(3)），不读输入框文字。
async function createPlaylistFlow() {
  const raw = await showDialog({
    title: t('ui.playlist.new_title', { _fallback: '新建播放列表' }),
    text: t('ui.playlist.new_text', { _fallback: '名称不能为空、不超过 60 个字符，且不与已有列表重名。' }),
    input: true,
    okText: t('ui.playlist.create_btn', { _fallback: '创建' }),
    importTxt: true,
  });
  if (raw && typeof raw === 'object' && raw.importPath) {
    await importPlaylistFileFlow(raw.importPath);
    return;
  }
  if (raw === null || typeof raw !== 'string') return;
  const name = String(raw).trim();
  if (!name) return;
  setHint(t('ui.playlist.creating', { _fallback: '创建播放列表中…' }));
  const { data } = await api('/api/playlists', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name }),
  });
  if (!data || !data.ok) {
    setHint((data && data.error) || t('ui.playlist.create_fail', { _fallback: '创建播放列表失败' }));
    return;
  }
  await loadPlaylists();
  await selectPlaylist(data.id); // 自动选中新建列表
  setHintOk(t('ui.playlist.create_ok', { name, _fallback: '已创建播放列表：' + name }));
}
$('pl-new').addEventListener('click', createPlaylistFlow);

// v1.8.16：导入歌单文件（TXT / M3U8 / JSON / CSV）→ 匹配本地曲库 → 新建并选中列表 → 报告未匹配/歧义/重复。
async function importPlaylistFileFlow(filePath) {
  setHint(t('ui.playlist.importing', { _fallback: '导入歌单中…' }));
  const { data } = await api('/api/playlist-import', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ file: filePath }),
  });
  if (!data || !data.ok) {
    setHint((data && data.error) || t('ui.playlist.import_fail', { _fallback: '导入播放列表失败' }));
    return;
  }
  await loadPlaylists();
  if (data.playlist_id) await selectPlaylist(data.playlist_id);
  const rep = data.report || {};
  const total = Number(data.total) || 0;
  const matched = Number(data.matched) || 0;
  const lines = [
    t('ui.playlist.import_summary', {
      total, matched, name: data.name,
      _fallback: '共 ' + total + ' 首，匹配本地曲库 ' + matched + ' 首，已生成播放列表「' + data.name + '」。',
    }),
  ];
  const pushGroup = (title, arr) => {
    if (!Array.isArray(arr) || !arr.length) return;
    lines.push(t('ui.playlist.import_report_group', { title, n: arr.length, _fallback: title + '（' + arr.length + '）：' }));
    arr.forEach((x) => lines.push('  ' + x));
  };
  pushGroup(t('ui.playlist.imp_unmatched', { _fallback: '未匹配' }), rep.unmatched);
  pushGroup(t('ui.playlist.imp_ambiguous', { _fallback: '多副本歧义' }), rep.ambiguous);
  pushGroup(t('ui.playlist.imp_dups', { _fallback: '重复曲目' }), rep.duplicate_ids);
  pushGroup(t('ui.playlist.imp_content_dups', { _fallback: '内容重复' }), rep.content_duplicates);
  await showDialog({
    title: t('ui.playlist.import_done_title', { _fallback: '导入完成' }),
    report: lines,
    okText: t('ui.playlist.ok', { _fallback: '好' }),
  });
  setHintOk(t('ui.playlist.import_ok', { name: data.name, _fallback: '已导入播放列表：' + data.name }));
}

// v1.6.9：「操作」开关仅会话内，控制列表行三图标是否常显（默认收起，释放列表名宽度）。
$('pl-row-actions-toggle').addEventListener('click', () => {
  state.plRowActionsOn = !state.plRowActionsOn;
  const btn = $('pl-row-actions-toggle');
  btn.classList.toggle('is-on', state.plRowActionsOn);
  btn.setAttribute('aria-pressed', String(state.plRowActionsOn));
  $('pl-list').classList.toggle('show-row-actions', state.plRowActionsOn);
});

// 点击左侧列表项 → 选中对应播放列表；行内图标动作先拦下，不触发选中。
$('pl-list').addEventListener('click', (e) => {
  // v0.25.2：双击第二下由原生 dblclick 负责播放，这里不再重复 load+render（复用 detail 连击计数）。
  if (e.detail > 1) return;
  const actBtn = e.target.closest('.pl-row-actions [data-act]');
  if (actBtn) {
    e.stopPropagation();
    const row = actBtn.closest('li[data-id]');
    const id = row ? Number(row.dataset.id) : NaN;
    if (!Number.isFinite(id)) return;
    const act = actBtn.dataset.act;
    if (act === 'rename') renamePlaylist(id);
    else if (act === 'export') exportPlaylist(id);
    else if (act === 'delete') deletePlaylist(id);
    return;
  }
  const li = e.target.closest('li');
  if (!li || li.classList.contains('pl-empty')) return;
  const id = Number(li.dataset.id);
  // v0.25.4：已是当前分组 → 传 skipLoad 跳过曲目 GET+render；selectXxx 的选中/标题副作用照常。
  state.lastGroupSelect = { view: 'playlists', key: String(id), promise: selectPlaylist(id, isCurrentGroup('playlists', id)) };
});

// v1.6.9：播放列表二级右键菜单——按目标行 id 执行，右键时不选中目标行。
function renderPlaylistContextMenu(pl) {
  $('pl-ctx-name').textContent = pl.name || '未命名列表';
  $('pl-ctx-items').innerHTML =
    ctxItem(ICON.play, '播放', 'play')
    + ctxItem(ICON_EDIT, '重命名', 'rename')
    + ctxItem(ICON_EXPORT, '导出', 'export')
    + ctxItem(ICON.trash, '删除', 'delete', '', true)
    + '<div class="ctx-sep"></div>'
    + ctxItem(ICON.plus, '将正在播放的歌曲加入此列表', 'add-current')
    + ctxItem(ICON.plus, '新建播放列表', 'new')
    + ctxItem(ICON.copy, '另存为副本', 'duplicate');
}

$('pl-list').addEventListener('contextmenu', (e) => {
  const li = e.target.closest ? e.target.closest('li[data-id]') : null;
  if (!li) return; // 空白处不弹菜单
  const pl = (state.playlists || []).find((p) => Number(p.id) === Number(li.dataset.id));
  if (!pl) return;
  e.preventDefault();
  e.stopPropagation();
  closeTrackContextMenu();
  plCtxRow = { id: Number(pl.id), name: pl.name };
  renderPlaylistContextMenu(pl);
  $('pl-context-menu').hidden = false;
  positionTrackContextMenu(e.clientX, e.clientY, li, $('pl-context-menu'));
  ctxReturnFocus = li;
  focusCtxMenuItem($('pl-ctx-items'), 'Home');
});

$('pl-ctx-items').addEventListener('click', (e) => {
  const btn = e.target.closest('[data-ctx-act]');
  if (!btn) return;
  e.stopPropagation();
  runPlaylistContextAction(btn.dataset.ctxAct);
});

async function runPlaylistContextAction(act) {
  const pl = plCtxRow;
  if (!pl) return;
  closeTrackContextMenu();
  if (act === 'play') { await playGroupByKey('playlists', pl.id); return; }
  if (act === 'rename') { await renamePlaylist(pl.id); return; }
  if (act === 'export') { await exportPlaylist(pl.id); return; }
  if (act === 'delete') { await deletePlaylist(pl.id); return; }
  if (act === 'add-current') { await addCurrentToPlaylist(pl); return; }
  if (act === 'new') { await createPlaylistFlow(); return; }
  if (act === 'duplicate') { await duplicatePlaylist(pl.id); return; }
}

// 选中播放列表：高亮、更新标题、显示操作按钮、载入其曲目。
async function selectPlaylist(id, skipLoad) {
  const pl = state.playlists.find((p) => p.id === id);
  state.currentPlaylist = pl || null;
  $('pl-list').querySelectorAll('li').forEach((x) => x.classList.remove('selected'));
  const li = $('pl-list').querySelector('li[data-id="' + id + '"]');
  if (li) li.classList.add('selected');
  $('pl-title').textContent = pl ? pl.name : '播放列表内容';
  $('pl-add-current-wrap').hidden = !pl;
  // 切换播放列表 → 旧列表内的曲级选中不再适用。
  state.viewSelection.playlists = null;
  // v0.25.4：点击已是当前分组时跳过曲目 GET+render，但上面的选中/标题/清选中副作用照常执行。
  if (!skipLoad) await loadPlaylistTracks(id);
  // v1.0.1：切换分组后定位当前播放曲（不在本列表静默）；只滚动不抢选中态；回放期由滚动快照接管。
  if (!state.navReplaying) locateCurrentTrack(true);
  // v0.24.17：非回放下按身份判定（换详情关、同 id 刷新 sig 不变不关）；回放由 goNavTo finally 收口。
  if (!state.navReplaying) closeFloatingOnViewChange();
  commitNav();
}

// 载入播放列表曲目并渲染。并发守卫：只认最后一次请求，避免快速切换时旧响应覆盖新列表。
let plReq = 0;
async function loadPlaylistTracks(id) {
  const seq = ++plReq;
  const { data } = await api('/api/playlists/' + id + '/tracks');
  if (seq !== plReq) return;
  state.playlistTracks = (data && data.tracks) || [];
  renderPlaylistTracks();
}

function renderPlaylistTracks() {
  const box = $('pl-content');
  if (!state.currentPlaylist) {
    box.innerHTML = browsePlaceholderHtml(t('view.select_playlist', { _fallback: '请从左侧选择一个播放列表查看歌曲' }));
    syncMultiSelectUI();
    return;
  }
  if (!state.playlistTracks.length) {
    box.innerHTML =
      '<div class="placeholder">该播放列表暂无歌曲。播放一首歌后点上方「加入当前列表」即可加入，或右键歌曲直接加入。</div>';
    syncMultiSelectUI();
    return;
  }
  const cols = visibleTrackCols();
  let html = '<table class="track-table pl-table"><thead><tr>' +
    '<th class="idx-col"><span class="th-face"></span></th>' +
    trackHeadHtml(cols) +
    '<th class="pl-remove-col"><span class="th-face"></span></th>' +
    '</tr></thead><tbody>';
  state.playlistTracks.forEach((t, i) => {
    html += `<tr data-id="${t.local_id}" class="pl-drag-row">` +
      idxCellHtml(t, i, true) +
      trackCellsHtml(t, cols) +
      `<td class="pl-remove">` +
        `<button class="md-btn sm" type="button" data-act="up" data-tip="上移" aria-label="上移">${ICON_UP}</button>` +
        `<button class="md-btn sm" type="button" data-act="down" data-tip="下移" aria-label="下移">${ICON_DOWN}</button>` +
        `<button class="md-btn sm" type="button" data-act="remove" data-tip="从本播放列表移除" aria-label="从本播放列表移除">${ICON_DELETE}</button>` +
      `</td>` +
      `</tr>`;
  });
  html += '</tbody></table>';
  box.innerHTML = html;
  syncHoverRows();
  setupColumnResize(box.querySelector('.track-table'));
  // v1.6.8：与 renderBrowseTracks 对齐，重绘后同步胶囊槽位、已选计数与动作禁用态。
  syncMultiSelectUI();
  initPlaylistRowDrag(box);
  box.querySelectorAll('tr[data-id]').forEach((tr) => {
    const id = Number(tr.dataset.id);
    const t = state.playlistTracks.find((x) => x.local_id === id);
    tr.addEventListener('click', (e) => {
      if (e.target.closest('button')) return;
      selectTrack(t, tr);
    });
    tr.addEventListener('dblclick', () => { selectTrack(t, tr); playTrackToggleIfCurrent(t, state.activeTab, { noLocate: true }); });
    tr.addEventListener('contextmenu', (e) => openTrackContextMenu(e, t, 'playlists', tr));
    tr.querySelector('[data-act="remove"]').addEventListener('click', (e) => {
      e.stopPropagation();
      removeFromPlaylist(id);
    });
    tr.querySelector('[data-act="up"]').addEventListener('click', (e) => {
      e.stopPropagation();
      moveInPlaylist(id, -1);
    });
    tr.querySelector('[data-act="down"]').addEventListener('click', (e) => {
      e.stopPropagation();
      moveInPlaylist(id, 1);
    });
  });
}

// v1.4.10：播放列表拖拽排序——仅序号列 .pl-drag-handle 可发起拖拽，
// 与行点击选中 / 双击播放 / 手机式拖动滚动互不干扰；落点按 DOM 行序换算成目标下标。
let plDragId = null;
function clearPlDragMarks(box) {
  box.classList.remove('pl-dragging');
  box.querySelectorAll('tr.pl-drop-before, tr.pl-drop-after, tr.pl-drag-source')
    .forEach((r) => r.classList.remove('pl-drop-before', 'pl-drop-after', 'pl-drag-source'));
}
function initPlaylistRowDrag(box) {
  if (box.dataset.dragBound) return;
  box.dataset.dragBound = '1';
  box.addEventListener('dragstart', (e) => {
    const handle = e.target.closest && e.target.closest('.pl-drag-handle');
    if (!handle) { e.preventDefault(); return; }
    const tr = handle.closest('tr[data-id]');
    if (!tr) return;
    plDragId = Number(tr.dataset.id);
    e.dataTransfer.effectAllowed = 'move';
    try { e.dataTransfer.setData('text/plain', String(plDragId)); } catch (_) {}
    box.classList.add('pl-dragging');
    tr.classList.add('pl-drag-source');
  });
  box.addEventListener('dragover', (e) => {
    if (plDragId == null) return;
    const tr = e.target.closest && e.target.closest('tr[data-id]');
    if (!tr) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
    box.querySelectorAll('tr.pl-drop-before, tr.pl-drop-after')
      .forEach((r) => r.classList.remove('pl-drop-before', 'pl-drop-after'));
    const rect = tr.getBoundingClientRect();
    tr.classList.add(e.clientY > rect.top + rect.height / 2 ? 'pl-drop-after' : 'pl-drop-before');
  });
  box.addEventListener('dragleave', (e) => {
    if (!box.contains(e.relatedTarget)) clearPlDragMarks(box);
  });
  box.addEventListener('drop', (e) => {
    if (plDragId == null) return;
    const fromId = plDragId;
    plDragId = null;
    const tr = e.target.closest && e.target.closest('tr[data-id]');
    const rect = tr ? tr.getBoundingClientRect() : null;
    const after = rect ? e.clientY > rect.top + rect.height / 2 : false;
    clearPlDragMarks(box);
    if (!tr) return;
    e.preventDefault();
    const toId = Number(tr.dataset.id);
    if (toId === fromId) return;
    const rows = Array.from(box.querySelectorAll('tbody tr[data-id]'));
    const from = rows.findIndex((r) => Number(r.dataset.id) === fromId);
    const toRaw = rows.findIndex((r) => Number(r.dataset.id) === toId);
    if (from < 0 || toRaw < 0) return;
    const insertIdx = toRaw + (after ? 1 : 0);
    const dest = Math.min(Math.max(insertIdx > from ? insertIdx - 1 : insertIdx, 0), rows.length - 1);
    reorderPlaylistByDrag(fromId, dest - from);
  });
  box.addEventListener('dragend', () => {
    plDragId = null;
    clearPlDragMarks(box);
  });
}

// 拖拽落点提交：复用 /api/playlists/:id/move 的 ±1 相邻交换，拆成串行 Promise 链，
// 链尾只重载一次；plReq 序号守卫作废切列表 / 换库的在途链，失败即重载后端真值。
async function reorderPlaylistByDrag(fromId, delta) {
  if (!state.currentPlaylist || !delta) return;
  const plId = state.currentPlaylist.id;
  const seq = ++plReq;
  const from = state.playlistTracks.findIndex((t) => Number(t.local_id) === fromId);
  if (from < 0) return;
  const to = Math.min(Math.max(from + delta, 0), state.playlistTracks.length - 1);
  if (to === from) return;
  const [moved] = state.playlistTracks.splice(from, 1);
  state.playlistTracks.splice(to, 0, moved);
  renderPlaylistTracks();
  const step = delta > 0 ? 1 : -1;
  try {
    for (let i = 0; i < Math.abs(delta); i++) {
      const { data } = await api('/api/playlists/' + plId + '/move', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ local_id: fromId, delta: step }),
      });
      if (seq !== plReq) return;
      if (!data || !data.ok) throw new Error((data && data.error) || '调整顺序失败');
    }
    await loadPlaylistTracks(plId);
    setHint('顺序已调整');
  } catch (err) {
    if (seq !== plReq) return;
    await loadPlaylistTracks(plId);
    setHint(err.message || '调整顺序失败');
  }
}

// 列表内上移 / 下移：保留作键盘 / 按钮兜底，与拖拽共用同一顺序保存通道。
async function moveInPlaylist(localId, delta) {
  if (!state.currentPlaylist) return;
  const seq = ++plReq;
  const plId = state.currentPlaylist.id;
  const { data } = await api('/api/playlists/' + plId + '/move', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ local_id: localId, delta: delta }),
  });
  if (seq !== plReq) return;
  if (!data || !data.ok) { setHint((data && data.error) || '调整顺序失败'); return; }
  await loadPlaylistTracks(plId);
  setHint(data.moved ? '顺序已调整' : '已在列表边界');
}

// v0.24.16：重命名 / 导出改由左侧行内图标触发，按该行 id 取对象，不再依赖「当前选中列表」。
// 统一弹框，替代原生 prompt 以免抢焦点。
async function renamePlaylist(id) {
  const pl = (state.playlists || []).find((p) => Number(p.id) === Number(id));
  if (!pl) return;
  const raw = await showDialog({
    title: '重命名播放列表',
    text: '名称不能为空、不超过 60 个字符，且不与其它列表重名。',
    input: true, value: pl.name, okText: '保存',
  });
  if (raw === null) return;
  const name = String(raw).trim();
  if (!name) return;
  const { data } = await api('/api/playlists/' + pl.id + '/rename', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name: name }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '重命名失败'); return; }
  await loadPlaylists();
  if (state.currentPlaylist && Number(state.currentPlaylist.id) === Number(pl.id)) {
    await selectPlaylist(pl.id);
  }
  setHintOk('播放列表已重命名：' + name);
}

// ---------- 导出（FR-20；导入入口 v0.24.16 下线）----------
// 导出的是「单个有名列表全量」，绝不导出当前播放队列（否则 n 的截断结果会写进文件）。
async function exportPlaylist(id) {
  const pl = (state.playlists || []).find((p) => Number(p.id) === Number(id));
  if (!pl) return;
  const pick = await api('/api/pick-folder', { method: 'POST' });
  if (!pick.data || !pick.data.ok || pick.data.canceled || !pick.data.path) return;
  setHint('导出中…');
  const { data } = await api('/api/playlists/' + pl.id + '/export', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ dir: pick.data.path }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '导出失败'); return; }
  const lines = [
    '列表「' + data.name + '」共 ' + data.track_count + ' 首（全量导出）',
    '已生成：',
  ].concat((data.files || []).map((f) => f));
  lines.push('JSON 为无损备份（可回读），M3U8 为通用交换格式（单向投影）。');
  await showDialog({ title: '导出完成', report: lines, okText: '好' });
  setHintOk('播放列表已导出');
}


// ==========================================================================
// v1.6.0 b 级：批量导出歌曲（音频文件本体）+ 显式多选模式
// 勾选集合 state.checkedIds 独立于 .selected 单选态；导出始终按 local_id[] 全量，
// 绝不读取 autoPlaylistLimit()，沿用「导出中…」+ 全局进度面板 + 完成报告口径。
// ==========================================================================
const EXPORT_CONFIRM_THRESHOLD = 20;

function visibleTrackTable() {
  if (!$('library-pane').hidden) return $('track-table');
  for (const boxId of ['pl-content', 'al-content', 'ar-content', 'sv-content']) {
    const box = $(boxId);
    if (box && box.querySelector('.track-table') && !box.closest('[hidden]')) {
      return box.querySelector('.track-table');
    }
  }
  return null;
}

function visibleTrackIds() {
  const table = visibleTrackTable();
  if (!table) return [];
  const out = [];
  const seen = new Set();
  table.querySelectorAll('tbody tr[data-id]').forEach((tr) => {
    const id = Number(tr.dataset.id);
    if (id > 0 && !seen.has(id)) { seen.add(id); out.push(id); }
  });
  return out;
}

function allLoadedTracks() {
  return [].concat(
    state.tracks || [], state.favoriteTracks || [], state.playlistTracks || [],
    state.albumTracks || [], state.artistTracks || [], state.sourceTracks || []
  );
}

function trackLabelOf(id) {
  return allLoadedTracks().find((x) => Number(x.local_id) === Number(id))
    || { local_id: Number(id), name: '#' + id, artist: '', album: '', format: '', quality_tier: '', file_size: 0, duration_ms: 0, file_path: '' };
}

function idxLeadHtml(t, checked) {
  const cls = t.favorite ? 'fav-btn active' : 'fav-btn';
  return state.multiSelect
    ? `<input type="checkbox" class="row-check" data-id="${t.local_id}" aria-label="选择「${esc(t.name || '未命名')}」"${checked ? ' checked' : ''} />`
    : `<button class="${cls}" type="button" data-id="${t.local_id}" aria-label="${t.favorite ? '取消收藏' : '收藏'}" aria-pressed="${!!t.favorite}">${favSvgHtml()}</button>`;
}

function syncMultiSelectCells() {
  // v1.6.8：按内存曲目取真实 favorite，退出多选重建行首时不再把 ♥ 高亮抹掉。
  const favById = new Map();
  allLoadedTracks().forEach((t) => { favById.set(Number(t.local_id), !!t.favorite); });
  document.querySelectorAll('.track-table tbody tr[data-id]').forEach((tr) => {
    const cell = tr.querySelector('td.idx-col');
    if (!cell) return;
    const id = Number(tr.dataset.id);
    const checked = state.checkedIds.has(id);
    tr.classList.toggle('is-checked', checked);
    const lead = cell.firstElementChild;
    const isCheck = lead && lead.classList && lead.classList.contains('row-check');
    if (isCheck === state.multiSelect) return;
    const nameEl = tr.querySelector('.name-cell');
    const t = { local_id: id, name: nameEl ? nameEl.textContent : '', favorite: !!favById.get(id) };
    const fresh = document.createElement('div');
    fresh.innerHTML = idxLeadHtml(t, checked);
    if (lead) cell.replaceChild(fresh.firstElementChild, lead);
  });
}

// v1.6.1：唯一胶囊 DOM 随当前视图迁入对应三级标题栏槽位。
function syncMultiCapsuleSlot() {
  const cap = $('multi-capsule');
  if (!cap) return;
  const tab = state.activeTab;
  const slot = (tab === 'library' || tab === 'search')
    ? document.querySelector('#track-filter-bar [data-multi-slot]')
    : tab === 'favorites' ? document.querySelector('#favorites-bar [data-multi-slot]')
    : tab === 'playlists' ? document.querySelector('#pl-main-head [data-multi-slot]')
    : tab === 'albums' ? document.querySelector('#albums-pane [data-multi-slot]')
    : tab === 'artists' ? document.querySelector('#artists-pane [data-multi-slot]')
    : tab === 'sources' ? document.querySelector('#sv-main-head [data-multi-slot]')
    : null;
  if (slot && cap.parentNode !== slot) slot.appendChild(cap);
}

// v1.6.6：勾选变化时只更新「已选 N 首」与行勾选态，上面三枚静态动作完全不动（不重排 / 不切高亮 / 不收起）。
function syncMultiCheckedCount() {
  const on = state.multiSelect;
  const n = state.checkedIds.size;
  const cnt = $('multi-selected-count');
  if (cnt) {
    cnt.hidden = !on;
    cnt.textContent = t('multi.selected_count', { n, _fallback: '已选 ' + n + ' 首' });
    const visibleSet = new Set(visibleTrackIds());
    const outside = Array.from(state.checkedIds).some((id) => !visibleSet.has(id));
    cnt.dataset.tip = t(outside ? 'multi.selected_count_outside' : 'multi.selected_count',
      { n, _fallback: cnt.textContent + (outside ? '（含当前列表外曲目）' : '') });
  }
  // 全选兼「取消全选」：按当前列表 allOn 实时同步文案/高亮，宽度固定不牵动后续按钮。
  const ids = visibleTrackIds();
  const allOn = ids.length > 0 && ids.every((id) => state.checkedIds.has(id));
  const all = $('multi-select-all');
  if (all) {
    all.textContent = t(allOn ? 'multi.deselect_all' : 'ui.modal.s147',
      { _fallback: allOn ? '取消全选' : '全选' });
    all.setAttribute('aria-pressed', allOn ? 'true' : 'false');
    all.disabled = ids.length === 0;
    all.classList.toggle('is-on', allOn);
    all.dataset.tip = t(allOn ? 'multi.deselect_all' : 'multi.select_all_tip',
      { _fallback: allOn ? '取消全选' : '全选当前列表' });
  }
  // v1.6.7：未勾选时导出 / 删除禁用，与右键菜单、确认弹窗确认按钮同口径。
  const exp = $('multi-export'), del = $('multi-delete');
  if (exp) exp.disabled = n === 0;
  if (del) del.disabled = n === 0;
  document.querySelectorAll('.track-table tbody tr[data-id]').forEach((tr) => {
    const id = Number(tr.dataset.id);
    tr.classList.toggle('is-checked', on && state.checkedIds.has(id));
    const cb = tr.querySelector('.row-check[data-id]');
    if (cb) cb.checked = state.checkedIds.has(id);
  });
}

function syncMultiSelectUI() {
  const on = state.multiSelect;
  document.body.classList.toggle('multi-select-mode', on);
  syncMultiCapsuleSlot();
  if (multiGroup && multiGroup.trigger) {
    const trig = multiGroup.trigger;
    trig.classList.toggle('is-on', on);
    trig.setAttribute('aria-pressed', String(on));
    const label = multiGroup && multiGroup.syncLabel
      ? multiGroup.syncLabel()
      : t(on ? 'multi.exit' : 'ui.modal.s145', { _fallback: on ? '退出' : '多选' });
    if (trig.textContent !== label) trig.textContent = label;
  }
  const ids = visibleTrackIds();
  const inv = $('multi-invert');
  if (inv) inv.disabled = ids.length === 0;
  const exp = $('multi-export');
  if (exp) {
    exp.textContent = t('ui.modal.s151', { _fallback: '导出' });
    exp.setAttribute('aria-label', t('multi.export_aria', { _fallback: '导出勾选歌曲' }));
  }
  const del = $('multi-delete');
  if (del) {
    const inPl = isPlaylistTrackView();
    del.textContent = t(inPl ? 'multi.remove' : 'ui.modal.s153', { _fallback: inPl ? '移除' : '删除' });
    del.setAttribute('aria-label', t(inPl ? 'multi.remove_aria' : 'multi.delete_aria',
      { _fallback: inPl ? '从当前播放列表移除勾选歌曲' : '删除勾选歌曲，移入回收站' }));
    del.dataset.tip = t(inPl ? 'multi.remove_tip' : 'ui.modal.s152',
      { _fallback: inPl ? '从当前播放列表移除勾选歌曲（不删除文件）' : '删除勾选歌曲，移入回收站' });
    del.classList.toggle('cap-item-danger', !inPl);
  }
  syncMultiCheckedCount();
}

function setMultiSelect(on) {
  if (on && !visibleTrackTable()) return;
  state.multiSelect = !!on;
  state.checkedIds.clear();
  state.multiAnchorId = null;
  syncMultiSelectCells();
  syncMultiSelectUI();
  // v1.6.5：进入多选即展开操作项，让「导出 / 删除」能力始终可见。
  if (on) { if (multiGroup && multiGroup.items.hidden) setCapsuleGroupOpen(multiGroup, true); }
  // v1.6.7：退出多选时直接收起所有组（含 sticky 多选组），不受 closeAllCapsuleGroups 的非 sticky 过滤影响。
  else setCapsuleGroupOpen(null, false);
}

// v1.6.4：常显「多选」触发胶囊与音质组共用 CAPSULE_GROUPS 展开/互斥模型。
const multiGroup = registerCapsuleGroup({
  groupId: 'multi-capsule', triggerId: 'multi-trigger', itemsId: 'multi-items',
  collapsedLabel: () => t('ui.modal.s145', { _fallback: '多选' }),
  expandedLabel: () => t('multi.exit', { _fallback: '退出' }),
  sticky: true,
  // v1.6.7：多选态恒展开、触发胶囊恒「退出」，不提供收起态；点它才退出多选。
  syncLabel: () => state.multiSelect
    ? t('multi.exit', { _fallback: '退出' })
    : t('ui.modal.s145', { _fallback: '多选' }),
  syncState: (expanded) => {
    const trig = $('multi-trigger');
    if (trig) {
      trig.classList.toggle('is-on', expanded || state.multiSelect);
      trig.setAttribute('aria-pressed', String(state.multiSelect));
    }
  },
  onTrigger: (g) => {
    if (state.multiSelect) setMultiSelect(false);
    else setCapsuleGroupOpen(g, true);
  },
  onOpen: () => { if (!state.multiSelect) setMultiSelect(true); },
});

function toggleRowCheck(id, shift) {
  const ids = visibleTrackIds();
  if (!ids.includes(id)) return;
  if (shift && state.multiAnchorId && ids.includes(state.multiAnchorId)) {
    const a = ids.indexOf(state.multiAnchorId), b = ids.indexOf(id);
    const lo = Math.min(a, b), hi = Math.max(a, b);
    const want = !state.checkedIds.has(id);
    for (let i = lo; i <= hi; i++) {
      if (want) state.checkedIds.add(ids[i]); else state.checkedIds.delete(ids[i]);
    }
  } else {
    if (state.checkedIds.has(id)) state.checkedIds.delete(id);
    else state.checkedIds.add(id);
  }
  state.multiAnchorId = id;
  syncMultiCheckedCount();
}

// v1.6.2：正式列表确认弹窗（表头 + 行首常驻复选框 + 内存多列信息 + 列头排序）
// v1.8.17：列名走 t()，英文界面不再出现中文表头孤岛。
const EXPORT_COLS = [
  { key: 'name', label: () => t('ui.main.s030', { _fallback: '歌名' }) },
  { key: 'artist', label: () => t('column.artist', { _fallback: '艺人' }) },
  // v1.8.12：去掉「专辑」列并压缩列宽，让导出确认弹窗更紧凑（导出与删除确认共用）。
  { key: 'format', label: () => t('ui.export.s069', { _fallback: '格式' }) },
  { key: 'quality', label: () => t('column.quality_tier', { _fallback: '音质' }), opt: true },
  { key: 'size', label: () => t('ui.export.s070', { _fallback: '大小' }), opt: true },
  { key: 'duration', label: () => t('column.duration_ms', { _fallback: '时长' }), opt: true },
];
let exportConfirmState = null;
// v1.6.15 / v1.7.9：记住最近一次成功导出的目标目录（[ui].last_export_dir 持久化，跨重启）。
let lastExportDir = '';
function rememberExportDir(dir) {
  const d = String(dir || '').trim();
  if (!d) return;
  lastExportDir = d;
  void postPrefs('/api/ui-prefs', { last_export_dir: d });
}
let exportDirTimer = null;
function clearExportDirTimer() { if (exportDirTimer) { clearTimeout(exportDirTimer); exportDirTimer = null; } }
function syncExportConfirmOk() {
  const st = exportConfirmState;
  const ok = $('export-confirm');
  if (!st || !ok) return;
  if (st.phase === 'running') {
    ok.textContent = t('ui.export.s044', { _fallback: '导出中…' });
    ok.disabled = true;
    return;
  }
  if (st.phase === 'confirm2') {
    ok.textContent = '仍然导出 (' + st.selected.size + ')';
    ok.disabled = st.selected.size === 0;
    return;
  }
  // v1.8.15：完成态主按钮变为「再次导出 (N)」，弹窗不关闭、可直接换格式/目录/勾选后重导。
  const okLabel = st.phase === 'done'
    ? t('ui.export.s043', { _fallback: '再次导出' })
    : (st.okText || '确认导出');
  ok.textContent = okLabel + ' (' + st.selected.size + ')';
  // v1.6.15：确认按钮只看勾选数、目录校验与转码预检（v1.8.0：不兼容/校验中/失败时禁用）。
  const req = exportTranscodeReq(st);
  const blocked = !!req && (st.tpPending || !!st.tpError || !st.preflight || selectedTranscodeCounts(st).reject > 0);
  ok.disabled = st.selected.size === 0 || (st.dirRow && !st.dirValid) || blocked;
}
function renderExportDirStatus() {
  const st = exportConfirmState;
  if (!st || !st.dirRow) return;
  const inp = $('export-dir-input'), status = $('export-dir-status');
  const val = inp.value.trim();
  inp.classList.toggle('is-invalid', !val || !st.dirValid);
  const msg = !val ? '请选择或填写目标文件夹' : (st.dirValid ? '' : (st.dirError || '目标文件夹不合法'));
  status.textContent = msg;
  status.hidden = !msg;
  status.classList.toggle('is-ok', !!st.dirValid && !msg);
  syncExportConfirmOk();
}
async function validateExportDir(now) {
  const st = exportConfirmState;
  if (!st || !st.dirRow || st.dirLocked) return;
  clearExportDirTimer();
  if (!now) { exportDirTimer = setTimeout(() => validateExportDir(true), 250); return; }
  const val = $('export-dir-input').value.trim();
  const seq = ++st.dirSeq;
  if (!val) { st.dirValid = false; st.dirError = ''; renderExportDirStatus(); return; }
  try {
    const { data } = await api('/api/tracks/export/validate-dir', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ dir: val }),
    });
    if (exportConfirmState !== st || seq !== st.dirSeq) return;
    st.dirValid = !!(data && data.ok && data.valid);
    st.dirError = st.dirValid ? '' : ((data && data.error) || '目标文件夹校验失败');
  } catch (_) {
    if (exportConfirmState !== st || seq !== st.dirSeq) return;
    st.dirValid = false; st.dirError = '目标文件夹校验失败，请重试';
  }
  renderExportDirStatus();
}

// v1.8.0：导出转码状态、预检与一键取消不兼容勾选。
// v1.8.5：默认勾选保留封面（WAV/AIFF 无封面能力时强制禁用）；支持 FFmpeg 插件格式与按格式码率档位。
const EXPORT_TRANSCODE_DEFAULT = { target: 'none', bitrate: 192, keepCover: true, copyLowBitrate: true };
const EXPORT_PLUGIN_FORMATS = [
  { v: 'm4a', label: () => t('ui.export.s055', { _fallback: 'M4A（AAC）' }) },
  { v: 'opus', label: () => t('ui.export.s056', { _fallback: 'OPUS' }) },
  { v: 'alac', label: () => t('ui.export.s057', { _fallback: 'ALAC（无损）' }) },
  { v: 'wma', label: () => t('ui.export.s058', { _fallback: 'WMA' }) },
  { v: 'aiff', label: () => t('ui.export.s059', { _fallback: 'AIFF（无损）' }) },
];
const EXPORT_BITRATES = { mp3: [128, 192, 320], m4a: [128, 192, 256, 320], opus: [96, 128, 160, 192, 256], wma: [128, 192] };
const EXPORT_LOSSY_TARGETS = ['mp3', 'm4a', 'opus', 'wma'];
// v1.8.17：WMA（ffmpeg -metadata 直写标签）不内嵌封面，与 WAV / AIFF 同列为无封面目标。
const EXPORT_NO_COVER_TARGETS = ['wav', 'aiff', 'wma'];

// v1.8.1：拒绝原因机器码 → 行尾短标签 / 悬浮纯人话说明（仅 Reject 时出现；未知 code 回退后端中文 reason）。
function exportRejectLabel(pf) {
  if (!pf) return '';
  switch (pf.code) {
    case 'unsupported_format': return t('ui.export.s026', { _fallback: '需安装插件' });
    case 'mp3_sample_rate': return t('ui.export.s027', { _fallback: '采样率过高' });
    case 'mp3_channels': case 'flac_channels': return t('ui.export.s028', { _fallback: '声道过多' });
    case 'low_bitrate': case 'mp3_low_bitrate': return t('ui.export.s029', { _fallback: '码率过低' });
    case 'lossy_to_lossless': return t('ui.export.s030', { _fallback: '有损源' });
    case 'flac_bit_depth': return t('ui.export.s031', { _fallback: '位深过高' });
    case 'flac_pcm_limit': return t('ui.export.s032', { _fallback: '文件过大' });
    case 'track_missing': return t('ui.export.s033', { _fallback: '文件缺失' });
    case 'encoder_missing': return t('ui.export.s060', { _fallback: '缺编码器' });
    default: return '';
  }
}

function exportRejectTip(pf) {
  if (!pf) return '';
  switch (pf.code) {
    case 'unsupported_format': return t('ui.export.s034', { _fallback: '当前版本无法解码此格式；请改选其他目标格式，或安装转码插件后再试' });
    case 'mp3_sample_rate': return t('ui.export.s035', { _fallback: '源文件采样率过高，无法转为 MP3；可改选 FLAC / WAV，或取消勾选这首' });
    case 'mp3_channels': return t('ui.export.s036', { _fallback: '源文件声道过多，无法转为 MP3；可改选 FLAC / WAV，或取消勾选这首' });
    case 'low_bitrate': case 'mp3_low_bitrate': return t('ui.export.s037', { _fallback: '源码率低于所选档位；可换用更低档位、勾选「源码率低于目标档时直接复制」，或取消勾选这首' });
    case 'lossy_to_lossless': return t('ui.export.s038', { _fallback: '有损音频不能转为无损格式；可改选 MP3，或取消勾选这首' });
    case 'flac_channels': return t('ui.export.s039', { _fallback: '源文件声道过多，无法转为 FLAC；可改选 MP3 / WAV，或取消勾选这首' });
    case 'flac_bit_depth': return t('ui.export.s040', { _fallback: '源文件位深过高，无法转为 FLAC；可改选 WAV，或取消勾选这首' });
    case 'flac_pcm_limit': return t('ui.export.s041', { _fallback: '源文件过长或规格过高，暂不支持转为 FLAC；可改选 MP3 / WAV，或取消勾选这首' });
    case 'track_missing': return t('ui.export.s042', { _fallback: '找不到这首歌的文件；请重新扫描曲库后再试' });
    case 'encoder_missing': return t('ui.export.s061', { _fallback: 'FFmpeg 缺少所需编码器；请安装完整版 FFmpeg，或改选其他格式' });
    default: return pf.reason || '不支持当前导出格式';
  }
}

function exportTranscodeReq(st) {
  if (!st || !st.transcodeRow || !st.transcode || st.transcode.target === 'none') return null;
  return {
    target: st.transcode.target,
    bitrate_kbps: Number(st.transcode.bitrate) || 192,
    keep_cover: !!st.transcode.keepCover,
    copy_low_bitrate_mp3: !!st.transcode.copyLowBitrate,
  };
}

/** v1.8.5：FFmpeg 插件就绪时导出格式下拉追加 M4A/OPUS/ALAC/WMA/AIFF，未就绪时隐藏。 */
function syncExportTargetOptions(st) {
  const sel = $('export-transcode-target');
  if (!sel) return;
  const ready = transcodePluginReady();
  EXPORT_PLUGIN_FORMATS.forEach((f) => {
    if (!ready) return;
    const existing = sel.querySelector('option[value="' + f.v + '"]');
    if (!existing) {
      const o = document.createElement('option');
      o.value = f.v;
      o.id = 'export-target-' + f.v;
      o.textContent = f.label();
      sel.append(o);
    } else {
      // v1.8.17：已创建的插件格式选项随语言切换刷新文案（此前只在首次创建时取 t()）。
      existing.textContent = f.label();
    }
  });
  if (!ready) {
    EXPORT_PLUGIN_FORMATS.forEach((f) => {
      const o = sel.querySelector('option[value="' + f.v + '"]');
      if (o) o.remove();
    });
    if (st && st.transcode && EXPORT_PLUGIN_FORMATS.some((f) => f.v === st.transcode.target)) {
      st.transcode.target = 'none';
    }
  }
  sel.value = (st && st.transcode && st.transcode.target) || 'none';
}

async function refreshPluginsForExport(st) {
  let data = null;
  try {
    const r = await api('/api/plugins');
    data = r && r.data;
  } catch (_) { data = null; }
  if (data && data.ok && Array.isArray(data.plugins)) state.plugins = data.plugins;
  if (exportConfirmState !== st) return;
  syncExportTranscodeUi(st);
  if (exportTranscodeReq(st)) runExportPreflight(st);
}

function syncExportTranscodeUi(st) {
  if (!st) return;
  const tr = st.transcode;
  syncExportTargetOptions(st);
  const target = tr.target || 'none';
  $('export-transcode-target').value = target;
  const br = $('export-transcode-bitrate');
  const tiers = EXPORT_BITRATES[target] || [];
  br.innerHTML = '';
  tiers.forEach((v) => {
    const o = document.createElement('option');
    o.value = String(v);
    o.textContent = v + ' kbps';
    if (v === 192) o.selected = true;
    br.append(o);
  });
  if (tiers.length) {
    if (!tiers.includes(Number(tr.bitrate))) tr.bitrate = 192;
    br.value = String(tr.bitrate || 192);
    br.setAttribute('aria-label', t('ui.export.s016', { _fallback: '码率' }));
  }
  br.hidden = tiers.length === 0;
  const low = $('export-copy-low-bitrate');
  low.checked = !!tr.copyLowBitrate;
  low.parentElement.hidden = !EXPORT_LOSSY_TARGETS.includes(target);
  const cover = $('export-keep-cover');
  const coverDisabled = target === 'none' || EXPORT_NO_COVER_TARGETS.includes(target);
  cover.disabled = coverDisabled;
  cover.parentElement.classList.toggle('is-disabled', coverDisabled);
  if (coverDisabled) {
    tr.keepCover = false;
  } else if (!st.keepCoverTouched) {
    tr.keepCover = true;
  }
  cover.checked = !!tr.keepCover;
}

function selectedTranscodeCounts(st) {
  const out = { copy: 0, transcode: 0, reject: 0 };
  if (!st || !st.preflight) return out;
  st.selected.forEach((id) => {
    const r = st.preflight.get(Number(id));
    if (!r) return;
    if (r.action === 'reject') out.reject += 1;
    else if (r.action === 'transcode') out.transcode += 1;
    else out.copy += 1;
  });
  return out;
}

function renderExportTranscodeSummary() {
  const st = exportConfirmState;
  const box = $('export-transcode-summary');
  const txtEl = $('export-transcode-summary-text');
  const btn = $('export-clear-unsupported');
  if (!st) { box.hidden = true; return; }
  // v1.8.15：导出场景（选择/运行/完成/二次确认）全程显示汇总小字，不再仅在选转码时出现。
  if (!st.transcodeRow) { box.hidden = true; return; }
  box.hidden = false;
  const req = exportTranscodeReq(st);
  if (st.tpPending) {
    txtEl.textContent = t('ui.export.s024', { _fallback: '正在校验转码兼容性…' });
    box.classList.remove('is-bad');
    btn.hidden = true;
  } else if (st.tpError) {
    txtEl.textContent = st.tpError;
    box.classList.add('is-bad');
    btn.hidden = true;
  } else {
    const c = req ? selectedTranscodeCounts(st) : { transcode: 0, copy: st.selected.size, reject: 0 };
    txtEl.textContent = t('ui.export.s021', {
      n: st.selected.size, k: c.transcode, m: c.copy, bad: c.reject,
      _fallback: '已选 ' + st.selected.size + ' 首：转码 ' + c.transcode + ' 首 · 直接复制 ' + c.copy + ' 首 · 不支持 ' + c.reject + ' 首',
    });
    box.classList.toggle('is-bad', c.reject > 0);
    btn.hidden = !(req && c.reject > 0);
  }
  syncExportConfirmOk();
}

async function runExportPreflight(st) {
  const req = exportTranscodeReq(st);
  const seq = ++st.tpSeq;
  if (!req) {
    // v1.8.1：改回「不转码」时恢复所有被自动取消的勾选并清空自动状态。
    if (st.autoUnchecked && st.autoUnchecked.size) {
      Array.from(st.autoUnchecked).forEach((id) => st.selected.add(Number(id)));
    }
    if (st.autoUnchecked) st.autoUnchecked.clear();
    st.autoCleared = false;
    st.preflight = null; st.tpPending = false; st.tpError = '';
    renderExportConfirmTable();
    renderExportTranscodeSummary();
    return;
  }
  st.tpPending = true; st.tpError = '';
  renderExportTranscodeSummary();
  const ids = st.rows.map((x) => Number(x.id)).filter((x) => x > 0);
  let data = null;
  try {
    const res = await api('/api/tracks/export/preflight', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ local_ids: ids, transcode: req }),
    });
    data = res && res.data;
  } catch (_) { data = null; }
  if (exportConfirmState !== st || seq !== st.tpSeq) return;
  st.tpPending = false;
  if (!data || !data.ok || !Array.isArray(data.results)) {
    st.preflight = null;
    st.tpError = (data && data.error) || '转码兼容性校验失败，请重试';
    renderExportConfirmTable();
    renderExportTranscodeSummary();
    return;
  }
  const map = new Map();
  data.results.forEach((r) => map.set(Number(r.id), { action: r.action, code: r.code || '', reason: r.reason || '' }));
  st.preflight = map;
  // v1.8.1：点过「取消不兼容勾选」后，换目标格式/码率等重新预检视为再触发一次取消不兼容：
  // 上轮被自动取消且新格式兼容的恢复勾选；当前已选但新格式不兼容的自动取消并记入自动集合。
  if (st.autoCleared) {
    Array.from(st.autoUnchecked).forEach((id) => {
      const r = map.get(Number(id));
      if (r && r.action !== 'reject') {
        st.selected.add(Number(id));
        st.autoUnchecked.delete(Number(id));
      }
    });
    Array.from(st.selected).forEach((id) => {
      const r = map.get(Number(id));
      if (r && r.action === 'reject') {
        st.selected.delete(Number(id));
        st.autoUnchecked.add(Number(id));
      }
    });
  }
  renderExportConfirmTable();
  renderExportTranscodeSummary();
}

function exportConfirmItems(ids) {
  return ids.map((id) => {
    const t = trackLabelOf(id);
    return {
      id, name: t.name || '未命名', artist: t.artist || '', album: t.album || '',
      format: (t.format || '').toUpperCase(), quality: qualityLabel(t.quality_tier),
      size: fmtSize(t.file_size), duration: fmtTime(t.duration_ms), path: t.file_path || '',
    };
  });
}

/** v1.8.5：导出完成后的逐曲结果文案（按后端 kind/message 映射）。 */
function exportResultText(r) {
  if (!r) return '';
  if (r.kind === 'copy_ok') return t('ui.export.s046', { _fallback: '复制成功' });
  if (r.kind === 'transcode_ok') return t('ui.export.s047', { _fallback: '转码成功' });
  if (r.kind === 'failed') return r.message || t('ui.export.s049', { _fallback: '失败' });
  if (r.kind === 'skipped') {
    const m = r.message || '';
    if (m === '目标同名已跳过') return t('ui.export.s050', { _fallback: m });
    if (m === '文件不可访问') return t('ui.export.s051', { _fallback: m });
    if (m === '源文件不存在') return t('ui.export.s052', { _fallback: m });
    if (m === '曲目记录不存在') return t('ui.export.s053', { _fallback: m });
    return m || t('ui.export.s048', { _fallback: '已跳过' });
  }
  return r.message || '';
}

/** v1.8.13：锁定导出确认弹窗当前高度，避免进入运行态/完成态时因行增减导致整体居中跳动。 */
function lockExportModalHeight() {
  const modal = $('export-modal').querySelector('.export-modal');
  if (!modal || modal.style.height) return;
  modal.style.height = Math.round(modal.getBoundingClientRect().height) + 'px';
}
function unlockExportModalHeight() {
  const modal = $('export-modal').querySelector('.export-modal');
  if (modal) modal.style.height = '';
}
/** v1.8.13：取消按钮用 visibility 占位隐藏，避免完成态按钮行发生位移。 */
function setExportCancelHidden(hide) {
  const b = $('export-cancel');
  if (!b) return;
  b.hidden = false;
  b.style.visibility = hide ? 'hidden' : '';
  b.disabled = !!hide;
}
/** v1.8.15：导出弹窗输入控件统一启用/禁用（运行态与二次确认态只读，选择态与完成态可编辑以便二次重选导出）。 */
function setExportInputsDisabled(st, disabled) {
  if (!st) return;
  const tgt = $('export-transcode-target');
  const br = $('export-transcode-bitrate');
  const cover = $('export-keep-cover');
  const low = $('export-copy-low-bitrate');
  const dirInp = $('export-dir-input');
  const browse = $('export-dir-browse');
  const clear = $('export-clear-unsupported');
  const target = (st.transcode && st.transcode.target) || 'none';
  const coverOff = !!disabled || target === 'none' || EXPORT_NO_COVER_TARGETS.includes(target);
  if (tgt) tgt.disabled = !!disabled;
  if (br) br.disabled = !!disabled;
  if (cover) {
    cover.disabled = coverOff;
    cover.parentElement.classList.toggle('is-disabled', coverOff);
  }
  if (low) low.disabled = !!disabled;
  if (clear) clear.disabled = !!disabled;
  if (dirInp) dirInp.readOnly = !st.dirRow || !!st.dirLocked || !!disabled;
  if (browse) {
    browse.disabled = !!st.dirLocked || !!disabled;
    browse.hidden = !st.dirRow || !!st.dirLocked;
  }
}

/** v1.8.15：底部左下角第二行结果/错误小字（成功时目录为可点击打开的资源管理器链接）。 */
function renderExportResultLine(st) {
  const el = $('export-result-line');
  if (!el) return;
  const r = st && st.transcodeRow ? st.result : null;
  if (!r) { el.hidden = true; el.textContent = ''; el.classList.remove('is-bad'); el.removeAttribute('title'); return; }
  el.hidden = false;
  el.classList.toggle('is-bad', !!r.bad);
  el.textContent = '';
  const pre = document.createElement('span');
  pre.className = 'export-result-prefix';
  pre.textContent = r.text || '';
  el.appendChild(pre);
  if (r.dir) {
    const b = document.createElement('button');
    b.type = 'button';
    b.id = 'export-dir-link';
    b.className = 'export-dir-link';
    b.textContent = r.dir;
    const tip = t('ui.export.s063', { _fallback: '在资源管理器中打开导出文件夹' });
    b.dataset.tip = tip;
    b.title = tip;
    b.setAttribute('aria-label', tip + '：' + r.dir);
    el.appendChild(b);
  }
  if (r.dir) el.removeAttribute('title'); else el.title = r.text || '';
}

/** v1.8.15：完成态下修改任意导出设置时回到选择态，清除上次逐行结果与结果小字（保留高度锁定）。 */
function resetExportDoneToSelect(st) {
  if (!st || st.phase !== 'done') return false;
  st.phase = 'select';
  st.results = null;
  st.report = null;
  st.summaryText = '';
  st.result = null;
  setExportCancelHidden(false);
  renderExportResultLine(st);
  renderExportConfirmTable();
  renderExportTranscodeSummary();
  return true;
}

/** v1.8.12：导出运行态单行状态（已完成 → 成功/跳过/失败；当前行 → 导出中/转码中；其余 → 等待中）。 */
function exportLiveRowState(st, id) {
  const res = st && st.liveResults ? st.liveResults.get(Number(id)) : null;
  if (res) {
    const text = exportResultText(res);
    return { text, tip: text, cls: res.kind === 'failed' ? ' is-fail' : (res.kind === 'skipped' ? ' is-skip' : ' is-ok') };
  }
  if (Number(id) === Number(st.liveCurrentId)) {
    const tt = st.liveAction === 'transcode'
      ? t('ui.export.s066', { _fallback: '转码中…' })
      : t('ui.export.s065', { _fallback: '导出中…' });
    return { text: tt, tip: tt, cls: ' is-run' };
  }
  return { text: t('ui.export.s064', { _fallback: '等待中' }), tip: '', cls: ' is-wait' };
}

/** 原位刷新单行说明列（避免轮询整表重绘导致滚动位置跳动）。 */
function paintExportLiveRow(st, id) {
  if (!st || st.phase !== 'running') return;
  const tr = $('export-list').querySelector('tr[data-id="' + Number(id) + '"]');
  if (!tr) return;
  const td = tr.querySelector('.ex-note-col');
  if (!td) return;
  const s = exportLiveRowState(st, id);
  td.className = 'ex-note-col' + s.cls;
  td.textContent = s.text;
  if (s.tip) td.dataset.tip = s.tip; else td.removeAttribute('data-tip');
}

function stopExportPolling(st) {
  if (st && st.pollTimer) { clearInterval(st.pollTimer); st.pollTimer = null; }
}

/** 运行态顶部摘要：正在导出 done/total 首（复制成功 c，转码成功 k，跳过 s，失败 f）。 */
function renderExportLiveSummary(st) {
  if (!st || st.phase !== 'running') return;
  const total = st.selected.size;
  let c = 0, k = 0, s = 0, f = 0;
  if (st.liveResults) {
    st.liveResults.forEach((r) => {
      if (r.kind === 'copy_ok') c += 1;
      else if (r.kind === 'transcode_ok') k += 1;
      else if (r.kind === 'skipped') s += 1;
      else if (r.kind === 'failed') f += 1;
    });
  }
  const done = c + k + s + f;
  $('export-hint').textContent = t('ui.export.s067', {
    done, total, c, k, s, f,
    _fallback: '正在导出 ' + done + '/' + total + ' 首（复制成功 ' + c + '，转码成功 ' + k + '，跳过 ' + s + '，失败 ' + f + '）',
  });
}

/** 消费导出进度快照增量（按 seq 游标；只认带 local_id 的导出日志）。 */
function applyExportProgressSnapshot(st, snap) {
  if (!st || st.phase !== 'running' || !snap) return;
  const dirty = new Set();
  const prevCur = Number(st.liveCurrentId || 0);
  const entries = Array.isArray(snap.recent) ? snap.recent.slice().sort((a, b) => (a.seq || 0) - (b.seq || 0)) : [];
  for (const e of entries) {
    const seq = Number(e.seq || 0);
    if (!seq || seq <= st.liveSeq) continue;
    st.liveSeq = seq;
    const id = Number(e.local_id || 0);
    if (!id) continue;
    let kind = '';
    if (e.status === 'imported') kind = e.action === 'transcode' ? 'transcode_ok' : 'copy_ok';
    else if (e.status === 'skipped') kind = 'skipped';
    else if (e.status === 'failed') kind = 'failed';
    if (!kind) continue;
    st.liveResults.set(id, { kind, message: e.message || '' });
    dirty.add(id);
  }
  const cur = Number(snap.current_local_id || 0);
  const act = String(snap.current_action || '');
  if (cur !== prevCur || act !== st.liveAction) {
    st.liveCurrentId = cur;
    st.liveAction = act;
    if (prevCur) dirty.add(prevCur);
    if (cur) dirty.add(cur);
  }
  dirty.forEach((id) => paintExportLiveRow(st, id));
  renderExportLiveSummary(st);
}

async function pollExportProgress(st) {
  if (!st || exportConfirmState !== st || st.phase !== 'running' || st.pollInFlight) return;
  st.pollInFlight = true;
  try {
    const { ok, data } = await api('/api/import-progress', { timeoutMs: 3000 });
    if (ok && data && exportConfirmState === st && st.phase === 'running') applyExportProgressSnapshot(st, data);
  } catch (_) {
    // 轮询失败静默重试；最终结果仍以 POST /api/tracks/export 返回为准。
  } finally {
    st.pollInFlight = false;
  }
}

function renderExportConfirmTable() {
  const st = exportConfirmState;
  if (!st) return;
  const head = $('export-head');
  const donePhase = st.phase === 'done';
  const runningPhase = st.phase === 'running';
  const confirm2Phase = st.phase === 'confirm2';
  // v1.8.15：仅运行态与二次确认态锁定表格勾选；完成态可改勾选后「再次导出」。
  const locked = runningPhase || confirm2Phase;
  // v1.8.1：仅当本轮预检存在不兼容行时，行尾追加「说明」列（不参与排序、窄档不隐藏）。
  // v1.8.5：导出完成后该列常显，逐行展示结果（复制成功/转码成功/目标同名已跳过等）。
  // v1.8.12：运行态也常显该列，逐行实时显示等待中 / 导出中… / 转码中… / 成功 / 跳过 / 失败。
  // v1.8.13：说明列所有阶段常显（确认阶段无内容留空），避免进入运行/完成态时列增减引发表格横向跳动。
  const showNote = true;
  head.innerHTML = '<th class="ex-check-col"><input type="checkbox" class="row-check ex-all-check" id="export-all-check" aria-label="全选弹窗列表"' + (locked ? ' disabled' : '') + ' /></th>' +
    '<th class="ex-num-col">#</th>' +
    EXPORT_COLS.map((c) => '<th data-sort-col="' + c.key + '"' + (c.opt ? ' class="ex-col-opt"' : '') + '>' + esc(c.label()) +
      (st.sortKey === c.key ? '<span class="ex-sort">' + (st.sortDir === 1 ? '↑' : '↓') + '</span>' : '') + '</th>').join('') +
    (showNote ? '<th class="ex-note-col">' + esc(t('ui.export.s025', { _fallback: '说明' })) + '</th>' : '');
  const all = $('export-all-check');
  if (all) { all.checked = st.selected.size > 0 && st.selected.size === st.rows.length; all.indeterminate = st.selected.size > 0 && !all.checked; }
  const list = $('export-list');
  const cap = 300;
  const rows = st.rows.slice(0, cap);
  list.innerHTML = rows.map((it, i) => {
    const pf = donePhase ? null : (st.preflight ? st.preflight.get(Number(it.id)) : null);
    const bad = !!pf && pf.action === 'reject';
    const badTip = bad ? esc(exportRejectTip(pf)) : '';
    const badLabel = bad ? esc(exportRejectLabel(pf)) : '';
    const cells = EXPORT_COLS.map((c) => {
      const val = String(it[c.key] || '');
      const mark = (bad && c.key === 'name')
        ? '<span class="ex-tp-mark" data-tip="' + badTip + '" aria-label="' + badTip + '">!</span>' : '';
      return '<td class="' + (c.opt ? 'ex-col-opt ' : '') + (c.key === 'name' ? 'ex-name' : '') + '" data-tip="' + esc(val) + '">' + mark + esc(val) + '</td>';
    }).join('');
    let noteCell = '';
    if (showNote) {
      if (runningPhase) {
        const live = exportLiveRowState(st, Number(it.id));
        noteCell = '<td class="ex-note-col' + live.cls + '"' + (live.tip ? ' data-tip="' + esc(live.tip) + '"' : '') + '>' + esc(live.text) + '</td>';
      } else if (donePhase) {
        const res = st.results ? st.results.get(Number(it.id)) : null;
        const resText = res ? exportResultText(res) : '';
        const resCls = res ? (res.kind === 'failed' ? ' is-fail' : (res.kind === 'skipped' ? ' is-skip' : ' is-ok')) : ' is-skip';
        noteCell = '<td class="ex-note-col' + resCls + '"' + (resText ? ' data-tip="' + esc(resText) + '"' : '') + '>' + esc(resText) + '</td>';
      } else {
        noteCell = '<td class="ex-note-col"' + (bad ? ' data-tip="' + badTip + '"' : '') + '>' + badLabel + '</td>';
      }
    }
    return '<tr data-id="' + it.id + '"' + (st.selected.has(Number(it.id)) ? '' : ' class="is-unchecked"') + '>' +
      '<td class="ex-check-col"><input type="checkbox" class="row-check ex-row-check" data-id="' + it.id + '" aria-label="选择「' + esc(it.name) + '」"' + (st.selected.has(Number(it.id)) ? ' checked' : '') + (locked ? ' disabled' : '') + ' /></td>' +
      '<td class="ex-num-col">' + (i + 1) + '</td>' + cells + noteCell + '</tr>';
  }).join('') + (st.rows.length > cap ? '<tr><td colspan="' + (EXPORT_COLS.length + 2 + (showNote ? 1 : 0)) + '">其余 ' + (st.rows.length - cap) + ' 首略</td></tr>' : '');
  syncExportConfirmOk();
}

function closeExportConfirm(val) {
  clearExportDirTimer();
  unlockExportModalHeight();
  const st = exportConfirmState;
  stopExportPolling(st);
  const dir = st && st.dirRow ? $('export-dir-input').value.trim() : '';
  const transcode = st && st.transcodeRow ? exportTranscodeReq(st) : null;
  exportConfirmState = null;
  const r = state.exportConfirmResolve;
  state.exportConfirmResolve = null;
  $('export-modal').hidden = true;
  // v1.6.2：无论执行或取消，确认弹窗关闭即退出主界面多选态。
  setMultiSelect(false);
  if (r) r(val && st ? { ok: true, ids: Array.from(st.selected), dir, transcode } : false);
}

function showExportConfirm(opts) {
  if (state.exportConfirmResolve) closeExportConfirm(false);
  return new Promise((resolve) => {
    const items = opts.items || [];
    const dirRow = opts.dir !== undefined;
    exportConfirmState = {
      rows: items.slice(),
      selected: new Set(items.map((x) => Number(x.id)).filter((x) => x > 0)),
      okText: opts.okText || '确认导出',
      titleText: opts.title || t('ui.export.s001', { _fallback: '歌曲导出/转码' }),
      // v1.8.5：onConfirm = 导出流程（确认后在窗口内执行并展示逐曲结果，不再关闭弹窗/另弹结果框）。
      onConfirm: !!opts.onConfirm,
      phase: 'select', // select | confirm2 | running | done
      results: null, report: null, summaryText: '',
      sortKey: '', sortDir: 1,
      // v1.6.15：目标文件夹行仅导出场景显示；二次确认只读锁定。
      dirRow, dir: opts.dir || '', dirLocked: !!opts.dirLocked,
      dirValid: false, dirError: '', dirSeq: 0,
      // v1.8.0：转码行仅首次导出确认显示（删除确认 / 二次确认不显示）。
      transcodeRow: dirRow && !opts.dirLocked,
      transcode: Object.assign({}, EXPORT_TRANSCODE_DEFAULT, opts.transcode || {}),
      keepCoverTouched: false,
      preflight: null, tpPending: false, tpError: '', tpSeq: 0,
      autoUnchecked: new Set(), autoCleared: false,
      // v1.8.15：完成结果小字（文本 + 可点击目录）与上次成功目录。
      exportDir: '', result: null,
      // v1.8.12：导出运行态逐行实时状态（只原位刷新说明列，不整表重绘）。
      hintText: opts.hint || '',
      liveResults: null, liveCurrentId: 0, liveAction: '', liveSeq: 0,
      pollTimer: null, pollInFlight: false,
    };
    state.exportConfirmResolve = resolve;
    $('export-title').textContent = exportConfirmState.titleText;
    $('export-hint').textContent = opts.hint || '';
    // v1.8.2：导出/删除确认弹窗固定宽档全列（数量只影响高度：>4 条内部滚动、≤4 条自动高度，不再按数量宽窄换档或隐藏列）。
    const modal = $('export-modal').querySelector('.export-modal');
    unlockExportModalHeight();
    modal.classList.add('modal-size-wide');
    modal.classList.remove('modal-size-narrow');
    $('export-table-wrap').classList.toggle('is-scroll', items.length > 4);
    $('export-dir-row').hidden = !dirRow;
    $('export-dir-status').hidden = true;
    $('export-dir-input').value = dirRow ? (opts.dir || '') : '';
    $('export-status-col').hidden = !exportConfirmState.transcodeRow;
    renderExportConfirmTable();
    $('export-transcode-row').hidden = !exportConfirmState.transcodeRow;
    if (exportConfirmState.transcodeRow) {
      syncExportTranscodeUi(exportConfirmState);
      renderExportResultLine(exportConfirmState);
      renderExportTranscodeSummary();
      if (exportTranscodeReq(exportConfirmState)) runExportPreflight(exportConfirmState);
    } else {
      $('export-transcode-summary').hidden = true;
      $('export-result-line').hidden = true;
    }
    setExportInputsDisabled(exportConfirmState, false);
    $('export-modal').hidden = false;
    setExportCancelHidden(false);
    $('export-confirm').disabled = false;
    if (dirRow) {
      if (opts.dirLocked) { exportConfirmState.dirValid = true; renderExportDirStatus(); }
      else validateExportDir(true);
    }
    if (exportConfirmState.transcodeRow) refreshPluginsForExport(exportConfirmState);
  });
}

$('export-head').addEventListener('click', (e) => {
  const th = e.target && e.target.closest ? e.target.closest('th[data-sort-col]') : null;
  const st = exportConfirmState;
  if (!th || !st) return;
  const k = th.dataset.sortCol;
  st.sortDir = st.sortKey === k ? -st.sortDir : 1;
  st.sortKey = k;
  const val = (x) => (typeof x[k] === 'number' ? x[k] : String(x[k] || ''));
  st.rows.sort((a, b) => { const x = val(a), y = val(b); return (x < y ? -1 : x > y ? 1 : 0) * st.sortDir; });
  renderExportConfirmTable();
});
$('export-modal').addEventListener('change', (e) => {
  const st = exportConfirmState;
  if (!st) return;
  if (st.phase === 'running' || st.phase === 'confirm2') return;
  const target = e.target;
  if (target && (target.id === 'export-transcode-target' || target.id === 'export-transcode-bitrate'
      || target.id === 'export-keep-cover' || target.id === 'export-copy-low-bitrate')) {
    if (!st.transcodeRow) return;
    // v1.8.15：完成态下改格式/码率/封面等视为重新编辑，回到选择态重算预检后可再次导出。
    if (st.phase === 'done') resetExportDoneToSelect(st);
    if (target.id === 'export-transcode-target') st.transcode.target = target.value;
    else if (target.id === 'export-transcode-bitrate') st.transcode.bitrate = Number(target.value) || 192;
    else if (target.id === 'export-keep-cover') { st.keepCoverTouched = true; st.transcode.keepCover = !!target.checked; }
    else if (target.id === 'export-copy-low-bitrate') st.transcode.copyLowBitrate = !!target.checked;
    syncExportTranscodeUi(st);
    setExportInputsDisabled(st, false);
    if (target.id === 'export-keep-cover') {
      renderExportTranscodeSummary();
    } else {
      runExportPreflight(st);
    }
    return;
  }
  const cb = target && target.closest ? target.closest('.row-check') : null;
  if (!cb) return;
  if (st.phase === 'done') resetExportDoneToSelect(st);
  if (cb.classList.contains('ex-all-check')) {
    st.autoUnchecked.clear();
    if (cb.checked) st.rows.forEach((it) => st.selected.add(Number(it.id))); else st.selected.clear();
  } else if (cb.classList.contains('ex-row-check')) {
    const id = Number(cb.dataset.id);
    st.autoUnchecked.delete(id);
    if (cb.checked) st.selected.add(id); else st.selected.delete(id);
  } else return;
  renderExportConfirmTable();
  renderExportTranscodeSummary();
});
$('export-clear-unsupported').addEventListener('click', () => {
  const st = exportConfirmState;
  if (!st || !st.preflight) return;
  if (st.phase === 'running' || st.phase === 'confirm2') return;
  if (st.phase === 'done') resetExportDoneToSelect(st);
  Array.from(st.selected).forEach((id) => {
    const r = st.preflight.get(Number(id));
    if (r && r.action === 'reject') {
      st.selected.delete(id);
      st.autoUnchecked.add(id);
    }
  });
  st.autoCleared = true;
  renderExportConfirmTable();
  renderExportTranscodeSummary();
});
$('export-dir-input').addEventListener('input', () => {
  const st = exportConfirmState;
  if (!st || st.phase === 'running' || st.phase === 'confirm2') return;
  if (st.phase === 'done') resetExportDoneToSelect(st);
  validateExportDir(false);
});

$('export-dir-browse').addEventListener('click', async () => {
  const st = exportConfirmState;
  if (!st || !st.dirRow || st.dirLocked || st.phase === 'running' || st.phase === 'confirm2') return;
  const start = $('export-dir-input').value.trim() || lastExportDir;
  const { data } = await api('/api/pick-folder', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ dir: start }),
  });
  if (exportConfirmState !== st) return;
  if (data && data.ok && !data.canceled && data.path) {
    if (st.phase === 'done') resetExportDoneToSelect(st);
    $('export-dir-input').value = data.path;
    validateExportDir(true);
  } else if (!data || !data.ok) {
    setHint((data && data.error) || '打开文件夹选择失败');
  }
});

// v1.8.15：结果小字里的导出目录可点击，在系统文件管理器中打开该目录。
$('export-result-line').addEventListener('click', async (e) => {
  const link = e.target && e.target.closest ? e.target.closest('.export-dir-link') : null;
  const st = exportConfirmState;
  if (!link || !st || !st.result || !st.result.dir) return;
  const path = st.result.dir;
  try {
    const { data } = await api('/api/open-folder', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path: path }),
    });
    if (!data || !data.ok) setHint((data && data.error) || '打开文件夹失败');
  } catch (_) {
    setHint('打开文件夹失败');
  }
});

/** v1.8.5：导出在确认窗口内执行（不再关闭弹窗/另弹完成框），完成后逐行写入结果。 */
async function startExportInModal(st) {
  const dir = $('export-dir-input').value.trim();
  const ids = Array.from(st.selected);
  const transcode = exportTranscodeReq(st);
  if (!ids.length || !dir) return;
  lockExportModalHeight();
  st.phase = 'running';
  setExportCancelHidden(true);
  st.results = null;
  st.report = null;
  st.summaryText = '';
  st.result = null;
  st.exportDir = '';
  renderExportResultLine(st);
  setExportInputsDisabled(st, true);
  st.liveResults = new Map();
  st.liveCurrentId = 0;
  st.liveAction = '';
  st.liveSeq = 0;
  st.pollInFlight = false;
  renderExportConfirmTable();
  syncExportConfirmOk();
  renderExportLiveSummary(st);
  setHint('导出中…');
  // v1.8.11：导出在确认窗口内完成并逐行展示结果，不再弹全局进度面板（避免复用导入 tracker 的「已入库」日志与「入库 N」汇总）。
  // v1.8.12：运行期间轮询进度快照原位刷新逐行状态（等待中 / 导出中… / 转码中… / 结果），不再静默等待。
  stopExportPolling(st);
  st.pollTimer = setInterval(() => { void pollExportProgress(st); }, 400);
  let data;
  try {
    const resp = await api('/api/tracks/export', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(transcode ? { dir, local_ids: ids, transcode } : { dir, local_ids: ids }),
    });
    data = resp.data;
  } finally {
    stopExportPolling(st);
  }
  if (exportConfirmState !== st) return;
  if (!data || !data.ok) {
    // v1.8.15：失败留在当前界面（不解锁高度），左下角小字报错，控件恢复可编辑可直接重试。
    st.phase = 'select';
    st.liveResults = null;
    st.liveCurrentId = 0;
    st.liveAction = '';
    st.result = { text: (data && data.error) || '导出失败', dir: '', bad: true };
    $('export-hint').textContent = st.hintText || '';
    setExportCancelHidden(false);
    setExportInputsDisabled(st, false);
    renderExportConfirmTable();
    renderExportResultLine(st);
    renderExportTranscodeSummary();
    syncExportConfirmOk();
    return;
  }
  rememberExportDir(dir);
  const map = new Map();
  (data.results || []).forEach((r) => map.set(Number(r.id), { kind: r.kind || '', message: r.message || '' }));
  st.results = map;
  st.report = data;
  st.liveResults = null;
  st.liveCurrentId = 0;
  st.phase = 'done';
  const exported = data.exported || 0;
  const transcoded = data.transcoded || 0;
  const skipped = data.skipped || 0;
  const failed = data.failed || 0;
  const summary = t('ui.export.s054', {
    n: exported, k: transcoded, s: skipped, f: failed,
    _fallback: '成功导出 ' + exported + ' 首' + (transcoded ? '（其中转码 ' + transcoded + ' 首）' : '') +
      '，跳过 ' + skipped + ' 首，失败 ' + failed + ' 首',
  });
  st.summaryText = summary;
  st.exportDir = data.dir || dir;
  st.result = {
    text: summary + ' · ' + t('ui.export.s068', { _fallback: '已导出到' }) + ' ',
    dir: st.exportDir, bad: false,
  };
  // v1.8.15：完成不切换大标题、不隐藏格式行/目录行，也不大改布局；结果只写左下角小字（目录可点击打开），
  // 控件恢复可编辑以便改编码类型/目录/勾选后「再次导出」。
  $('export-hint').textContent = st.hintText || '';
  $('export-dir-row').hidden = !st.dirRow;
  $('export-transcode-row').hidden = !st.transcodeRow;
  $('export-dir-status').hidden = true;
  setExportInputsDisabled(st, false);
  setExportCancelHidden(true);
  renderExportConfirmTable();
  renderExportTranscodeSummary();
  renderExportResultLine(st);
  syncExportConfirmOk();
  setHintOk('已导出 ' + exported + ' 首歌曲');
}

function handleExportConfirmClick() {
  const st = exportConfirmState;
  if (!st) return;
  if (!st.onConfirm) { closeExportConfirm(true); return; }
  if (st.phase === 'running') return;
  const ok = $('export-confirm');
  if (ok.disabled) return;
  // v1.8.15：完成态点「再次导出」直接按当前（已可编辑的）格式/目录/勾选重新导出，不关闭弹窗。
  if (st.phase === 'done') { startExportInModal(st); return; }
  if (st.phase === 'confirm2') { startExportInModal(st); return; }
  // select 阶段：超阈值先在窗口内切二次确认态，不关闭窗口；标题保持「歌曲导出/转码」，控件只读保留。
  if (st.selected.size > EXPORT_CONFIRM_THRESHOLD) {
    lockExportModalHeight();
    st.phase = 'confirm2';
    $('export-hint').textContent = '即将把 ' + st.selected.size + ' 首歌曲导出到：' + $('export-dir-input').value.trim() +
      '。将复制 ' + st.selected.size + ' 份音频副本，请确认目标文件夹不在曲库或曲源目录内。';
    setExportInputsDisabled(st, true);
    renderExportConfirmTable();
    syncExportConfirmOk();
    return;
  }
  startExportInModal(st);
}

async function exportTracksFlow(ids, sourceLabel) {
  const list = Array.from(new Set((ids || []).map(Number).filter((x) => x > 0)));
  if (!list.length) { setHint('请先选择要导出的歌曲'); return; }
  // v1.6.15：首次确认弹窗内直接选定并校验目标文件夹，取消「确认后再弹原生目录框」。
  // v1.8.5：确认后在窗口内执行并展示逐曲结果（说明列），完成后点「完成」才关闭。
  await showExportConfirm({
    title: t('ui.export.s001', { _fallback: '歌曲导出/转码' }),
    hint: '来源：' + (sourceLabel || '当前列表') + '，共 ' + list.length +
      ' 首。将复制音频文件与同名歌词到指定目录（固定平铺、同名自动跳过，不改动原曲库）。',
    items: exportConfirmItems(list), okText: '确认导出',
    dir: lastExportDir,
    onConfirm: true,
  });
}

// v1.6.1：多选歌曲批量删除进回收站（逐条跳过、明细确认 + >20 二次提醒）
async function deleteTracksFlow(ids) {
  const list = Array.from(new Set((ids || []).map(Number).filter((x) => x > 0)));
  if (!list.length) { setHint('请先勾选要删除的歌曲'); return; }
  const firstHint = list.length === 1 && trackLabelOf(list[0]).path
    ? '即将删除 1 首歌曲：' + trackLabelOf(list[0]).path + '。文件将移入曲库回收站，并同步删除播放列表引用，30 天内可在回收站恢复。'
    : '即将删除 ' + list.length + ' 首歌曲。文件将移入曲库回收站，并同步删除播放列表引用，30 天内可在回收站恢复。';
  const chosen = await showExportConfirm({
    title: '删除选中歌曲',
    hint: firstHint,
    items: exportConfirmItems(list), okText: '移入回收站',
  });
  if (!chosen || !chosen.ok || !chosen.ids.length) return;
  let final = chosen.ids;
  if (final.length > EXPORT_CONFIRM_THRESHOLD) {
    const ok2 = await showExportConfirm({
      title: '再次确认批量删除',
      hint: '即将把 ' + final.length + ' 首歌曲移入曲库回收站，请确认勾选无误。',
      items: exportConfirmItems(final), okText: '仍然删除',
    });
    if (!ok2 || !ok2.ok || !ok2.ids.length) return;
    final = ok2.ids;
  }
  setHint('删除中…');
  const { data } = await api('/api/tracks/delete-batch', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ local_ids: final }),
  });
  if (!data || !data.ok) {
    setHint((data && data.error) || '删除失败');
    return;
  }
  final.forEach(dropFromPlaybackQueue);
  setMultiSelect(false);
  await refreshAfterTrackDelete(final, state.activeTab);
  refreshTrashBadge();
  const lines = [
    '已删除 ' + data.deleted + ' 首，跳过 ' + data.skipped + ' 首，失败 ' + data.failed + ' 首',
    data.playlists_affected ? '并从 ' + data.playlists_affected + ' 个播放列表移除引用' : '',
  ].filter(Boolean);
  const notes = data.notes || [];
  if (notes.length) {
    lines.push('明细：');
    notes.slice(0, 20).forEach((n) => lines.push(n));
    if (notes.length > 20) lines.push('其余 ' + (notes.length - 20) + ' 条略');
  }
  await showDialog({ title: '删除完成', report: lines, okText: '好' });
  setHintOk(final.length === 1 && data.deleted === 1
    ? '已删除「' + (trackLabelOf(final[0]).name || '未命名') + '」；已移入回收站'
    : '已删除 ' + data.deleted + ' 首歌曲（移入回收站）');
}

$('multi-export').addEventListener('click', () => {
  const ids = Array.from(state.checkedIds);
  if (!ids.length) { setHint('请先勾选要导出的歌曲'); return; }
  exportTracksFlow(ids, '勾选歌曲');
});
$('multi-delete').addEventListener('click', () => {
  const ids = Array.from(state.checkedIds);
  if (!ids.length) { setHint(isPlaylistTrackView() ? '请先勾选要移除的歌曲' : '请先勾选要删除的歌曲'); return; }
  if (isPlaylistTrackView()) removeTracksFromCurrentPlaylist(ids);
  else deleteTracksFlow(ids);
});
$('multi-select-all').addEventListener('click', () => {
  const ids = visibleTrackIds();
  const allOn = ids.length > 0 && ids.every((id) => state.checkedIds.has(id));
  // v1.6.7：全选 / 取消全选只作用于当前可见列表，保留列表外勾选集合。
  if (allOn) ids.forEach((id) => state.checkedIds.delete(id));
  else ids.forEach((id) => state.checkedIds.add(id));
  syncMultiSelectUI();
});
$('multi-invert').addEventListener('click', () => {
  const ids = visibleTrackIds();
  ids.forEach((id) => {
    if (state.checkedIds.has(id)) state.checkedIds.delete(id);
    else state.checkedIds.add(id);
  });
  syncMultiSelectUI();
});
$('export-confirm').addEventListener('click', handleExportConfirmClick);
$('export-cancel').addEventListener('click', () => {
  if (exportConfirmState && exportConfirmState.phase === 'running') return;
  closeExportConfirm(false);
});
$('export-close').addEventListener('click', () => {
  if (exportConfirmState && exportConfirmState.phase === 'running') return;
  closeExportConfirm(false);
});
let lastCheckShift = false;
document.addEventListener('click', (e) => {
  lastCheckShift = !!(e && e.shiftKey && e.target && e.target.closest &&
    e.target.closest('input.row-check[data-id]'));
}, true);
document.addEventListener('change', (e) => {
  const cb = e.target && e.target.closest ? e.target.closest('.row-check') : null;
  if (!cb) return;
  const id = Number(cb.dataset.id);
  if (!state.multiSelect || !(id > 0)) return;
  toggleRowCheck(id, lastCheckShift);
  lastCheckShift = false;
});


// v0.24.16 / v1.6.9：把「播放器当前曲目」加入指定列表；来源不再是「全部曲库」页选中曲。
// 三级页头胶囊与二级右键菜单共用同一通道。
async function addCurrentToPlaylist(pl) {
  if (!pl) { setHint('请先选择一个播放列表'); return; }
  // v1.6.14：真正取播放队列当前曲（此前注释写「播放器当前曲目」却仍读 state.current 选中态）。
  const id = currentPlayingId();
  if (!(Number(id) > 0)) { setHint('当前没有正在播放的歌曲'); return; }
  const cur = ((state.playback && state.playback.meta) || {})[id] || {};
  setHint('加入播放列表中…');
  const { data } = await api('/api/playlists/' + pl.id + '/add', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ local_id: id }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '加入失败'); return; }
  setHintOk(`已加入「${pl.name}」：${cur.name || '当前歌曲'}`);
  await loadPlaylists(); // 刷新左侧曲目计数
  if (state.currentPlaylist && Number(state.currentPlaylist.id) === Number(pl.id)) {
    await selectPlaylist(pl.id); // 重新载入内容并保留高亮
  }
}
$('pl-add-current').addEventListener('click', () => addCurrentToPlaylist(state.currentPlaylist));

// 删除当前播放列表（级联删除条目）；由左侧对应行的图标触发，目标取该行而非选中态。
async function deletePlaylist(id) {
  const pl = (state.playlists || []).find((p) => Number(p.id) === Number(id));
  if (!pl) return;
  const yes = await showDialog({
    title: '删除播放列表',
    text: '确定删除播放列表「' + pl.name + '」？该操作不可撤销。',
    okText: '删除',
  });
  if (!yes) return;
  const { data } = await api('/api/playlists/' + pl.id, { method: 'DELETE' });
  if (!data || !data.ok) { setHint((data && data.error) || '删除失败'); return; }
  if (state.currentPlaylist && Number(state.currentPlaylist.id) === Number(pl.id)) {
    state.currentPlaylist = null;
    state.viewSelection.playlists = null;
    // v1.8.17：删除当前查看的播放列表时同步清空曲目缓存并退出多选，避免残留旧列表勾选态 / 曲目池。
    state.playlistTracks = [];
    if (state.multiSelect) setMultiSelect(false);
    $('pl-title').textContent = '播放列表内容';
    $('pl-add-current-wrap').hidden = true;
    $('pl-content').innerHTML = browsePlaceholderHtml(t('view.select_playlist', { _fallback: '请从左侧选择一个播放列表查看歌曲' }));
  }
  await loadPlaylists();
  setHintOk('已删除播放列表');
}

// v1.6.9：另存为副本——后端单事务复制列表条目并保留顺序，零曲目传输。
async function duplicatePlaylist(id) {
  const pl = (state.playlists || []).find((p) => Number(p.id) === Number(id));
  if (!pl) return;
  const raw = await showDialog({
    title: '另存为副本',
    text: '副本将保留原列表的全部歌曲与顺序。',
    input: true,
    value: uniquePlaylistName(`${pl.name} 副本`),
    okText: '保存副本',
  });
  if (raw === null) return;
  const name = String(raw).trim();
  if (!name) return;
  setHint('正在另存为副本…');
  const { data } = await api('/api/playlists/' + pl.id + '/duplicate', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '另存为副本失败'); return; }
  await loadPlaylists();
  setHintOk('已另存为副本：' + name);
}

// 从播放列表移除曲目。
async function removeFromPlaylist(local_id) {
  if (!state.currentPlaylist) return;
  const { data } = await api('/api/playlists/' + state.currentPlaylist.id + '/remove', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ local_id }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '移除失败'); return; }
  await loadPlaylists();
  await selectPlaylist(state.currentPlaylist.id);
}

// v1.6.10：当前可见歌曲表是否属于播放列表三级视图（多选胶囊 / 右键菜单的「移除」口径判定）。
function isPlaylistTrackView() {
  const t = visibleTrackTable();
  return !!t && !!t.closest('#pl-content');
}

// v1.6.10：一次 POST 从当前播放列表批量移除勾选曲目，不触碰音频文件。
async function removeTracksFromCurrentPlaylist(ids) {
  const pl = state.currentPlaylist;
  if (!pl) return;
  const list = Array.from(new Set((ids || []).map(Number).filter((x) => x > 0)));
  if (!list.length) { setHint('请先勾选要移除的歌曲'); return; }
  setHint('正在从播放列表移除…');
  const { data } = await api('/api/playlists/' + pl.id + '/remove', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ local_ids: list }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '移除失败'); return; }
  if (state.multiSelect) setMultiSelect(false);
  await loadPlaylists();
  await loadPlaylistTracks(pl.id);
  setHintOk(`已从「${pl.name}」移除 ${data.removed != null ? data.removed : list.length} 首歌曲`);
}

// ---------- 专辑 / 歌手（与播放列表同构的三级导航）----------
// 二级列表 = 专辑/歌手分组（含曲目数）；三级 = 选中分组后的歌曲列表。
// 复用 selectTrack / playTrack 选中与播放；复用 .pl-* 样式（与播放列表视觉一致）。

// 通用：把曲目渲染为与播放列表内一致的表格（只读浏览，不含「移除」等编辑操作）。
function renderBrowseTracks(boxId, tracks, emptyMsg) {
  const box = $(boxId);
  // 右键菜单要知道触发来源：al-content = 专辑页，ar-content = 歌手页，sv-content = 曲源页。
  const ctxView = boxId === 'al-content' ? 'albums'
    : (boxId === 'sv-content' ? 'sources' : 'artists');
  if (!tracks.length) {
    box.innerHTML = browsePlaceholderHtml(emptyMsg);
    syncMultiSelectUI();
    return;
  }
  const cols = visibleTrackCols();
  let html = '<table class="track-table pl-table"><thead><tr>' +
    '<th class="idx-col"><span class="th-face"></span>' +
    trackHeadHtml(cols, sortScopeForTab(ctxView)) +
    '</tr></thead><tbody>';
  tracks.forEach((t, i) => {
    html += '<tr data-id="' + t.local_id + '">' +
      idxCellHtml(t, i) +
      trackCellsHtml(t, cols) +
      '</tr>';
  });
  html += '</tbody></table>';
  box.innerHTML = html;
  if (!box.dataset.jumpBound) {
    box.addEventListener('dblclick', handleJumpDblClick, true);
    box.dataset.jumpBound = '1';
  }
  syncHoverRows();
  setupColumnResize(box.querySelector('.track-table'));
  syncMultiSelectUI();
  box.querySelectorAll('tr[data-id]').forEach((tr) => {
    const id = Number(tr.dataset.id);
    const t = tracks.find((x) => x.local_id === id);
    tr.addEventListener('click', (e) => {
      if (e.target.closest('button')) return;
      selectTrack(t, tr);
    });
    tr.addEventListener('dblclick', () => { selectTrack(t, tr); playTrackToggleIfCurrent(t, state.activeTab, { noLocate: true }); });
    tr.addEventListener('contextmenu', (e) => openTrackContextMenu(e, t, ctxView, tr));
  });
}

// ---------- 专辑 ----------
let albumsReq = 0;
async function loadAlbums() {
  const seq = ++albumsReq;
  const { data } = await api('/api/albums');
  if (seq !== albumsReq) return;
  state.albums = (data && data.albums) || [];
  renderAlbums();
}

function renderAlbums() {
  const list = $('al-list');
  const selected = state.currentAlbum ? state.currentAlbum.name : null;
  if (state.albumView === 'grid') {
    if (list) list.classList.add('grid-view');
    renderGroupCards('al-list', state.albums, '暂无专辑', selected);
  } else {
    // 默认「列表视图」= 原有行为，renderGroupList 一字不改，保证既有回归断言全绿。
    if (list) list.classList.remove('grid-view');
    renderGroupList('al-list', state.albums, '暂无专辑', 'name', selected);
  }
}

// #27：切换专辑集合呈现形态。会话内状态，不写 [ui] 配置、不新增定时器。
function setAlbumView(mode) {
  state.albumView = mode === 'grid' ? 'grid' : 'list';
  const seg = $('al-view-seg');
  if (seg) {
    seg.querySelectorAll('button[data-view]').forEach((b) => {
      const on = b.dataset.view === state.albumView;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
    });
  }
  renderAlbums();
  // #30：modern 皮肤下 grid 视图升级为「整页封面墙」；classic 一律复位为原三栏。
  syncAlbumWall();
}

// #30：仅 modern + 专辑 grid 生效的封面墙状态。classic 下 album-wall / album-picked
// 全部清除，保证 classic 1:1 不受影响。
function syncAlbumWall() {
  const pane = $('albums-pane');
  // 用 <html> 的皮肤类判断，避免 boot 顺序上的变量初始化依赖（TDZ）。
  const wall = document.documentElement.classList.contains('skin-modern') && state.albumView === 'grid';
  if (pane) {
    pane.classList.toggle('album-wall', wall);
    if (!wall) pane.classList.remove('album-picked');
  }
}

// 视图切换按钮 + 封面兜底（error 不冒泡，须用捕获阶段委托）。
(function initAlbumViewSwitch() {
  const seg = $('al-view-seg');
  if (seg) {
    seg.addEventListener('click', (e) => {
      const btn = e.target.closest('button[data-view]');
      if (btn) setAlbumView(btn.dataset.view);
    });
  }
  document.addEventListener('error', (e) => {
    const img = e.target;
    if (!img || img.tagName !== 'IMG') return;
    // 专辑卡片（#27）、全屏封面（#29）与播放栏封面（v0.21.2）共用：都有常驻 ♫ fallback。
    if (!img.closest('.gcard-art') && !img.closest('#nv-cover') && !img.closest('#np-cover')) return;
    // 只隐藏 img，露出常驻 fallback；不删节点，避免破图与 DOM 结构抖动。
    img.style.display = 'none';
  }, true);
  // #30：整页封面墙的 ESC 返回（v0.23.4 局部按钮已删）。仅当 album-picked 存在时才动作，classic 恒无副作用。
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    const pane = $('albums-pane');
    if (pane && pane.classList.contains('album-picked')) {
      pane.classList.remove('album-picked');
      // v0.24.17：专辑详情 ESC 回墙，picked 态变化 → 关浮层（回放不经过此 handler）。
      closeFloatingOnViewChange();
      e.stopPropagation();
    }
  });
})();

$('al-list').addEventListener('click', (e) => {
  // v0.25.2：双击第二下不再重复 load+render，由原生 dblclick 播放。
  if (e.detail > 1) return;
  const li = e.target.closest('li');
  if (!li || li.classList.contains('pl-empty')) return;
  const name = li.dataset.name;
  // v0.25.4：已是当前分组 → 传 skipLoad 跳过曲目 GET+render；selectXxx 的选中/album-picked 副作用照常。
  state.lastGroupSelect = { view: 'albums', key: name, promise: selectAlbum(name, isCurrentGroup('albums', name)) };
});

async function selectAlbum(name, skipLoad) {
  const a = state.albums.find((x) => x.name === name);
  state.currentAlbum = a || null;
  const lis = $('al-list').querySelectorAll('li');
  lis.forEach((x) => x.classList.remove('selected'));
  for (const x of lis) {
    if (x.dataset.name === name) { x.classList.add('selected'); break; }
  }
  $('al-title').textContent = a ? a.name : '专辑内容';
  // #30：modern 封面墙下点卡片 → 浮起专辑曲目表格（ESC / 全局后退可回到墙）。
  if (document.documentElement.classList.contains('skin-modern') && state.albumView === 'grid') {
    const pane = $('albums-pane');
    if (pane) pane.classList.add('album-picked');
  }
  // 切换专辑 → 清空该页曲级选中（旧的曲目选中属于上一个专辑）。
  state.viewSelection.albums = null;
  // v0.25.4：点击已是当前分组时跳过曲目 GET+render，但上面的选中/album-picked/标题副作用照常执行。
  if (!skipLoad) await loadAlbumTracks(name);
  // v1.0.1：切换分组后定位当前播放曲（不在本列表静默）；只滚动不抢选中态；回放期由滚动快照接管。
  if (!state.navReplaying) locateCurrentTrack(true);
  // v0.24.17：换专辑（含封面墙点卡片进详情）关浮层；回放跳过由 goNavTo finally 收口。
  if (!state.navReplaying) closeFloatingOnViewChange();
  commitNav();
}

// 并发守卫：只认最后一次请求，避免快速切换专辑时旧响应覆盖新列表。
let albumReq = 0;
async function loadAlbumTracks(name) {
  const seq = ++albumReq;
  const { data } = await api('/api/albums/tracks?name=' + encodeURIComponent(name));
  if (seq !== albumReq) return;
  setTracksForView('albums', (data && data.tracks) || []);
  renderBrowseTracks('al-content', state.albumTracks, '暂无歌曲。');
}

// ---------- 歌手 ----------
let artistsReq = 0;
async function loadArtists() {
  const seq = ++artistsReq;
  const { data } = await api('/api/artists');
  if (seq !== artistsReq) return;
  state.artists = (data && data.artists) || [];
  renderArtists();
}

function renderArtists() {
  // #28：歌手页展示流派 / 年份副信息；其余分组仍走共用 renderGroupList。
  renderArtistList();
}

$('ar-list').addEventListener('click', (e) => {
  // v0.25.2：双击第二下不再重复 load+render，由原生 dblclick 播放。
  if (e.detail > 1) return;
  const li = e.target.closest('li');
  if (!li || li.classList.contains('pl-empty')) return;
  const name = li.dataset.name;
  // v0.25.4：已是当前分组 → 传 skipLoad 跳过曲目 GET+render；selectXxx 的选中/标题副作用照常。
  state.lastGroupSelect = { view: 'artists', key: name, promise: selectArtist(name, isCurrentGroup('artists', name)) };
});

async function selectArtist(name, skipLoad) {
  const a = state.artists.find((x) => x.name === name);
  state.currentArtist = a || null;
  const lis = $('ar-list').querySelectorAll('li');
  lis.forEach((x) => x.classList.remove('selected'));
  for (const x of lis) {
    if (x.dataset.name === name) { x.classList.add('selected'); break; }
  }
  $('ar-title').textContent = a ? a.name : '歌手内容';
  // 切换歌手 → 清空该页曲级选中（旧的曲目选中属于上一个歌手）。
  state.viewSelection.artists = null;
  // v0.25.4：点击已是当前分组时跳过曲目 GET+render，但上面的选中/标题副作用照常执行。
  if (!skipLoad) await loadArtistTracks(name);
  // v1.0.1：切换分组后定位当前播放曲（不在本列表静默）；只滚动不抢选中态；回放期由滚动快照接管。
  if (!state.navReplaying) locateCurrentTrack(true);
  // v0.24.17：换歌手关浮层；回放跳过由 goNavTo finally 收口。
  if (!state.navReplaying) closeFloatingOnViewChange();
  commitNav();
}

// 并发守卫：只认最后一次请求，避免快速切换歌手时旧响应覆盖新列表。
let artistReq = 0;
async function loadArtistTracks(name) {
  const seq = ++artistReq;
  const { data } = await api('/api/artists/tracks?name=' + encodeURIComponent(name));
  if (seq !== artistReq) return;
  setTracksForView('artists', (data && data.tracks) || []);
  renderBrowseTracks('ar-content', state.artistTracks, '暂无歌曲。');
}

$('btn-settings').addEventListener('click', openSettings);
$('settings-close').addEventListener('click', () => {
  $('settings-modal').hidden = true;
});
/**
 * v1.4.4：渲染最近曲库（当前库 + 最近 3 条历史，共 4 条；设置页与切库弹窗同口径）。
 * allowRemove=true（设置页）：.is-current 表示后端当前库，非当前项带「×」；
 * allowRemove=false（弹窗）：只读选择、不显示移除，.is-current / aria-pressed 表示当前选中候选，
 * 以 #library-dir-input 的回填值为准，点选 / 浏览 / 手输均同步，不重建 DOM 以免键盘失焦。
 */
const LIBRARY_HISTORY_LIMIT = 4;
function syncLibraryHistorySelection() {
  const container = $('library-dir-history-list');
  if (!container) return;
  const picked = ($('library-dir-input').value || '').trim();
  container.querySelectorAll('.library-history-item').forEach((item) => {
    const on = !!picked && item.dataset.path === picked;
    item.classList.toggle('is-current', on);
    item.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
}
$('library-dir-input').addEventListener('input', syncLibraryHistorySelection);

function renderLibraryHistory(container, allowRemove) {
  if (!container) return;
  container.replaceChildren();
  // 后端写入侧已 truncate(4)；这里对历史配置里残留的旧条目做展示层兜底。
  const list = (Array.isArray(state.recent_libraries) ? state.recent_libraries : []).slice(0, LIBRARY_HISTORY_LIMIT);
  if (!list.length) {
    const empty = document.createElement('span');
    empty.className = 'library-history-empty';
    empty.textContent = '暂无历史曲库';
    container.appendChild(empty);
    return;
  }
  for (const entry of list) {
    const path = entry.path || '';
    if (!path) continue;
    const item = document.createElement('div');
    const selected = allowRemove
      ? !!entry.current
      : ($('library-dir-input').value || '').trim() === path;
    item.className = 'library-history-item' + (selected ? ' is-current' : '');
    item.setAttribute('role', 'button');
    item.setAttribute('aria-pressed', selected ? 'true' : 'false');
    item.tabIndex = 0;
    item.dataset.path = path;
    item.dataset.tip = path;
    const name = document.createElement('span');
    name.className = 'library-history-name';
    name.textContent = entry.name || path.split(/[\\/]/).pop() || '曲库';
    const p = document.createElement('span');
    p.className = 'library-history-path';
    p.textContent = path;
    item.append(name, p);
    // 点历史项只回填弹窗路径，用户仍需点「切换」确认。
    item.addEventListener('click', () => {
      $('library-dir-input').value = path;
      $('library-dir-modal').hidden = false;
      syncLibraryHistorySelection();
      $('library-dir-input').focus();
    });
    item.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); item.click(); }
    });
    if (allowRemove && !entry.current) {
      const rm = document.createElement('button');
      rm.type = 'button';
      rm.className = 'library-history-remove';
      rm.dataset.tip = '仅从列表移除，不删除曲库文件夹';
      rm.innerHTML = ICON.close;
      rm.addEventListener('click', (ev) => { ev.stopPropagation(); removeLibraryHistory(path); });
      item.appendChild(rm);
    }
    container.appendChild(item);
  }
}

async function removeLibraryHistory(path) {
  const { data } = await api('/api/library-history/remove', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path }),
  });
  if (!data || !data.ok) {
    setHint((data && data.error) || '移除历史曲库失败');
    return;
  }
  state.recent_libraries = Array.isArray(data.recent_libraries) ? data.recent_libraries : [];
  renderLibraryHistory($('set-library-history'), true);
  renderLibraryHistory($('library-dir-history-list'), false);
  setHintOk('已从列表移除（曲库文件夹未删除）');
}

// 打开「更改 / 切换曲库」对话框（设置内按钮与顶栏 ✎ 共用同一流程）。
// v0.21.32：记录来源——从设置页进入时，取消/关闭弹窗恢复设置面板并停在「曲库」页，
// 不再回落主界面（顶栏 ✎ / 曲库名进入仍回主界面）。
let libraryDirFromSettings = false;
function openChangeLibrary(prefill, fromSettings) {
  libraryDirFromSettings = !!fromSettings;
  $('settings-modal').hidden = true;
  $('library-dir-modal').hidden = false;
  $('library-dir-input').value = prefill || state.library_dir;
  renderLibraryHistory($('library-dir-history-list'), false);
  $('library-dir-history').hidden = !(Array.isArray(state.recent_libraries) && state.recent_libraries.length);
  $('library-dir-input').focus();
}
function closeChangeLibrary() {
  $('library-dir-modal').hidden = true;
  if (libraryDirFromSettings) {
    libraryDirFromSettings = false;
    $('settings-modal').hidden = false;
    activateSettingsTab('library');
  }
}
$('set-change-library').addEventListener('click', () => openChangeLibrary(undefined, true));
// 顶栏曲库名称也可点击触发切换。
$('library-name').addEventListener('click', () => openChangeLibrary());
// 修改曲库名称：写回本曲库 .mt/config.toml（多曲库 / 多用户区分）。
// v0.20.1：原「保存名称」按钮移除，改失焦 / 回车即存；空值 / 失败恢复上次成功名称，在途不重复请求。
{
  const nameInput = $('set-name-input');
  if (nameInput) {
    let nameSaving = false;
    const saveName = async () => {
      if (nameSaving) return;
      const name = nameInput.value.trim();
      if (!name) { nameInput.value = displayLibraryName(); setHint('请输入曲库名称'); return; }
      if (name === state.library_name) return;
      nameSaving = true;
      try {
        setHint('保存曲库名称中…');
        const { data } = await api('/api/library-name', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ name }),
        });
        if (!data || !data.ok) {
          nameInput.value = displayLibraryName();
          setHint((data && data.error) || '保存失败');
          return;
        }
        state.library_name = data.library_name || name;
        setHintOk('曲库名称已保存：' + state.library_name);
        flashSaved(nameInput);
        updateLibraryName();
        await refreshStatus();
      } finally {
        nameSaving = false;
        // 保存期间用户又改了值：再存一次（空值不递归，saveName 开头会恢复）。
        if (nameInput.value.trim() && nameInput.value.trim() !== state.library_name) saveName();
      }
    };
    nameInput.addEventListener('change', saveName);
    nameInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); saveName(); nameInput.blur(); }
    });
  }
}
// v0.21.34：方案下拉 change 触发确认（「应用并重排」按钮删除）。
{
  const schemeSel = $('set-scheme-select');
  if (schemeSel) schemeSel.addEventListener('change', applyScheme);
}

// ---------- 设置面板：左侧导航 ↔ 右侧滚动内容（v0.20.0 scrollspy 锚点目录） ----------
// 设置面板分页（v0.21.28）：8 个 pane 互斥显示；点击导航 / 触底续滚 / 键盘切页。
// 兼容约束：高亮同步投到 tab 与 pane 的 .active（demo H2/J2/X3/AA1 断言依赖）；
// activateSettingsTab(key, opts?) 签名向后兼容，外部入口语义不变。
const settingsContentEl = document.querySelector('#settings-modal .settings-content');
const settingsTabsEl = document.querySelectorAll('#settings-modal .settings-nav > .settings-tab');
const settingsPanesEl = document.querySelectorAll('#settings-modal .settings-content > .settings-pane');
function setSettingsActive(key) {
  settingsTabsEl.forEach((t) => {
    const on = t.dataset.tab === key;
    t.classList.toggle('active', on);
    t.setAttribute('aria-selected', on ? 'true' : 'false');
  });
  settingsPanesEl.forEach((p) => p.classList.toggle('active', p.dataset.pane === key));
}
function activateSettingsTab(key, opts) {
  const valid = Array.from(settingsTabsEl).some((t) => t.dataset.tab === key);
  const target = valid ? key : 'appearance';
  setSettingsActive(target);
  syncSettingsNavIndicator();
  // v0.21.37：pane 变为可见后重算其内 seg 指示块——spin-seg 的回显多发生在 boot（面板尚 hidden），
  // offsetLeft/offsetWidth 测得 0，--seg-w=0 导致高亮块不可见；切换到该 pane 时此刻才可测。
  // 同步执行：offsetWidth 读取自带强制布局，rAF 在部分无头时序下不跑导致高亮缺失。
  if (settingsContentEl) {
    settingsContentEl.querySelectorAll('.settings-pane.active .seg').forEach(syncSegIndicator);
  }
  if (settingsContentEl) settingsContentEl.scrollTop = 0;
  // v0.21.30：所有入口（点击 / 滚轮 / PageUp / Ctrl+Tab / 方向键）统一在这里取数，
  // 避免首次非点击进入插件页时 state.plugins 仍为空、误显示「未发现插件」。
  if (target === 'import') refreshSourcesPage();
  if (target === 'plugins') refreshPluginsPage();
}
const settingsNav = document.querySelector('#settings-modal .settings-nav');
if (settingsNav) settingsNav.setAttribute('role', 'tablist');
settingsTabsEl.forEach((tab) => {
  tab.setAttribute('role', 'tab');
  tab.addEventListener('click', () => activateSettingsTab(tab.dataset.tab));
});
settingsPanesEl.forEach((pane) => pane.setAttribute('role', 'tabpanel'));
// v0.21.32：右上角页码栏（「N / 8 继续向下 · 下一页」）已删除；滚轮触底翻页保留。
// 触底续滚：48px 累积 + 450ms 冷却 + 300ms 静默（触控板惯性不连翻两页）。
let settingsPagerCoolUntil = 0, settingsPagerAcc = 0, settingsPagerQuietUntil = 0;
function settingsPagerStep(dir) {
  const tabs = Array.from(settingsTabsEl);
  const idx = tabs.findIndex((t) => t.classList.contains('active'));
  const next = tabs[idx + dir];
  if (!next) return false;
  activateSettingsTab(next.dataset.tab, { scrollTo: false });
  return true;
}
if (settingsContentEl) {
  settingsContentEl.addEventListener('wheel', (e) => {
    if (!e.deltaY) return;
    // 光标落在内部可滚动区（曲源列表等）时，滚轮只滚该容器，不触发设置分页翻页。
    let node = e.target;
    while (node && node !== settingsContentEl) {
      if (node.nodeType === 1) {
        const oy = getComputedStyle(node).overflowY;
        if ((oy === 'auto' || oy === 'scroll') && node.scrollHeight > node.clientHeight) return;
      }
      node = node.parentNode;
    }
    const now = Date.now();
    if (now < settingsPagerCoolUntil || now < settingsPagerQuietUntil) { settingsPagerAcc = 0; return; }
    const el = settingsContentEl;
    const down = e.deltaY > 0;
    const atBottom = el.scrollHeight - el.clientHeight - el.scrollTop <= 2;
    const atTop = el.scrollTop <= 2;
    if (!((down && atBottom) || (!down && atTop))) { settingsPagerAcc = 0; return; }
    settingsPagerAcc += Math.abs(e.deltaY);
    if (settingsPagerAcc < 48) return;
    settingsPagerAcc = 0;
    if (settingsPagerStep(down ? 1 : -1)) {
      settingsPagerCoolUntil = now + 450;
      settingsPagerQuietUntil = now + 300;
      e.preventDefault();
    }
  }, { passive: false });
}
// 键盘：PageDown / Ctrl+Tab 下一页，PageUp / Ctrl+Shift+Tab 上一页；导航内 ↑/↓ 移动 tab。
document.addEventListener('keydown', (e) => {
  const modal = $('settings-modal');
  if (!modal || modal.hidden) return;
  const t = e.target;
  if (t && (t.matches && (t.matches('input,textarea,select') || t.isContentEditable))) return;
  if (e.key === 'PageDown' || (e.ctrlKey && !e.shiftKey && e.key === 'Tab')) {
    if (settingsPagerStep(1)) e.preventDefault();
  } else if (e.key === 'PageUp' || (e.ctrlKey && e.shiftKey && e.key === 'Tab')) {
    if (settingsPagerStep(-1)) e.preventDefault();
  } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && settingsNav && settingsNav.contains(t)) {
    const dir = e.key === 'ArrowDown' ? 1 : -1;
    const tabs = Array.from(settingsTabsEl);
    const i = tabs.findIndex((x) => x === t);
    const n = tabs[i + dir];
    if (n) { n.focus(); activateSettingsTab(n.dataset.tab); e.preventDefault(); }
  }
});
// 托盘两组互斥选择：v0.21.39 seg 直持状态，回显补 aria-pressed 与指示块同步。
function syncTraySegs() {
  const ctt = $('ap-close-to-tray'), mtt = $('ap-minimize-to-tray');
  const cSeg = $('ap-close-action-seg'), mSeg = $('ap-minimize-action-seg');
  if (cSeg && ctt) cSeg.querySelectorAll('.seg-btn').forEach((b) => {
    const on = b.dataset.closeAction === (ctt.checked ? 'tray' : 'exit');
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', String(on));
  });
  if (mSeg && mtt) mSeg.querySelectorAll('.seg-btn').forEach((b) => {
    const on = b.dataset.minAction === (mtt.checked ? 'tray' : 'taskbar');
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', String(on));
  });
  syncAllSegIndicators();
}

// v0.21.34：方案改 select 下拉（卡片选中态 syncSchemeOptionState 与单选组删除）。

// 设置里预选当前方案
function openSettings() {
  $('settings-modal').hidden = false;
  // 打开设置固定回「界面」页，不记忆上次浏览位置。
  activateSettingsTab('appearance');
  // v0.21.33：曲库位置行已删（当前库在最近曲库首条体现）。
  renderLibraryHistory($('set-library-history'), true);
  // v1.2.16：与顶栏同口径回退目录名，避免旧库空名时只露出 placeholder。
  $('set-name-input').value = displayLibraryName();
  // v1.5.8：曲库信息行的「曲库大小」小字随每次打开设置刷新（库级数据，口径为已入库歌曲文件总大小）。
  refreshLibrarySize();
  const schemeSel = $('set-scheme-select');
  if (schemeSel) schemeSel.value = state.file_scheme;
  renderColConfig();
  renderColWidthUI();
  renderAppearanceUI();
  renderAbout();
  renderConfigStatus();
  // v0.21.39：checkbox 已删，seg 回显直接以 state 为权威。
  syncSpinSeg('set-auto-play-on-start-seg', !!state.autoPlayOnStart);
  syncPlaylistLimitSeg();
  // v0.21.36：打开设置统一重算全部 seg 指示块（spin-seg 首开时 offsetLeft 才有效，滑动高亮不错位）。
  syncAllSegIndicators();
  // v1.6.3：播放列表曲目限制已回设置 → 列表（20 / 99 / 无限制，0=无限制），n 从 /api/status 读回供队列构造。
}

// ---------- FR-25：歌曲列表表头右键 → 设置 → 列表 → 歌曲列表显示项 ----------
// 四张歌曲表的表头都由 JS 动态重绘（innerHTML），因此用 document 级委托：
// 重绘后无需重新绑定，表头文字与列宽拖拽手柄上的右键都能命中。
let colSectionFlashTimer = 0;
function openSettingsColumns() {
  openSettings();
  activateSettingsTab('columns', { scrollTo: false });
  const section = $('set-columns-section');
  if (!section) return;
  section.classList.remove('focus-flash');
  void section.offsetWidth;   // 强制重排，连续右键时动画也能重播。
  section.classList.add('focus-flash');
  clearTimeout(colSectionFlashTimer);
  colSectionFlashTimer = setTimeout(() => section.classList.remove('focus-flash'), 1800);
}
document.addEventListener('contextmenu', (e) => {
  const el = e.target;
  const th = (el && el.closest) ? el.closest('.track-table thead th') : null;
  if (!th || th.closest('.trash-table')) return;
  e.preventDefault();          // 不弹浏览器原生菜单
  closeTrackContextMenu();     // 表头右键不属于曲目右键菜单
  openSettingsColumns();
});

// v1.4.10：点击表头排序（升序 → 降序 → 默认顺序；点序号列恢复默认）。
// 歌曲表只绑 .th-face 且排除 .col-resizer（列宽拖拽 mousedown 已 stopPropagation，click 再兜底）；
// 播放列表不参与表头排序（走拖拽排序）；回收站 / 黑名单为静态表头，直接绑 th[data-sort-key]。
(function initHeaderSortDelegation() {
  const resolveSortTarget = (el) => {
    if (!el || !el.closest || el.closest('.col-resizer')) return null;
    const face = el.closest('.track-table thead .th-face[data-sort-key]');
    if (face) {
      if (face.closest('.pl-table')) return null;
      return { scope: face.dataset.sortScope, key: face.dataset.sortKey };
    }
    const idxFace = el.closest('.track-table thead th.idx-col .th-face');
    if (idxFace && !idxFace.closest('.pl-table')) {
      const box = idxFace.closest('#library-scroll, #al-content, #ar-content, #sv-content');
      const tab = box
        ? (box.id === 'library-scroll' ? state.activeTab
          : box.id === 'al-content' ? 'albums'
          : box.id === 'ar-content' ? 'artists' : 'sources')
        : state.activeTab;
      return { scope: sortScopeForTab(tab), key: SORT_DEFAULT_KEY };
    }
    const blTh = el.closest('#trash-head th[data-sort-key], #blacklist-head th[data-sort-key]');
    if (blTh && !blTh.closest('tr[hidden]')) return { scope: blTh.dataset.sortScope, key: blTh.dataset.sortKey };
    return null;
  };
  document.addEventListener('click', (e) => {
    const hit = resolveSortTarget(e.target);
    if (!hit) return;
    e.preventDefault();
    e.stopPropagation();
    cycleSort(hit.scope, hit.key);
  });
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter' && e.key !== ' ') return;
    const hit = resolveSortTarget(e.target);
    if (!hit) return;
    e.preventDefault();
    e.stopPropagation();
    cycleSort(hit.scope, hit.key);
  });
})();

// 渲染「歌曲列表显示项」配置（v0.21.32：删占比显示——列宽由表头拖拽调整，
// 此处只读条无交互价值；行 = 显示勾选 + 列名 + 六点握把拖拽调序；隐藏列整行灰显）。
function renderColConfig() {
  const ul = $('col-config-list');
  ul.innerHTML = '';
  state.columns.forEach((key) => {
    const def = COLUMN_DEFS[key];
    const label = t('column.' + key, { _fallback: def.label });
    const li = document.createElement('li');
    li.dataset.key = key;
    li.classList.toggle('is-hidden-col', !state.visible.has(key));
    li.innerHTML =
      `<span class="col-drag" data-act="drag" data-tip="${esc(t('settings.columns.drag_tip', { _fallback: '拖动调整列顺序（键盘 Alt+↑/↓）' }))}" tabindex="0" role="button" aria-label="${esc(t('settings.columns.drag_aria', { name: label, _fallback: '拖动调整「' + label + '」列顺序' }))}">${ICON.grip}</span>` +
      `<input class="col-vis" type="checkbox" ${state.visible.has(key) ? 'checked' : ''} data-act="vis" aria-label="${esc(t('settings.columns.vis_aria', { name: label, _fallback: '显示「' + label + '」列' }))}" />` +
      `<span class="col-label">${esc(label)}</span>`;
    ul.appendChild(li);
  });
}

// 渲染「列宽比例」列表：v0.21.31 已融合进 renderColConfig 的单列表，此函数保留为别名兼容旧调用点。
function renderColWidthUI() { renderColConfig(); }

// 恢复默认列宽比例。
$('set-reset-widths').addEventListener('click', async () => {
  state.columnWidths = Object.assign({}, DEFAULT_COL_WIDTHS);
  renderColConfig();
  scheduleColumnWidths();
  await saveColumnWidths();
  setHintOk('已恢复默认列宽比例');
});

// 列配置交互：勾选切换可见、握把拖拽（或 Alt+↑/↓ 键盘）调整顺序。
// v0.20.1：即时保存——150ms 防抖合并连点、请求序号守卫丢弃过期响应、空列拦截回滚、失败恢复上次成功快照；
// 本地 change / 排序即重绘列表，POST 成功且回包与本地一致时跳过二次重绘（避免点击中途 DOM 被换）。
let colSaveSeq = 0;
let colSaveTimer = 0;
let colLastSnapshot = { columns: state.columns.slice(), visible: Array.from(state.visible) };
function renderColLocal() { renderColConfig(); renderTracks(); }
function scheduleColumnVisibilitySave() {
  clearTimeout(colSaveTimer);
  colSaveTimer = setTimeout(saveColumnVisibility, 150);
}
// v0.20.1 的 ↑/↓ 点击调序：v0.21.31 改握把拖拽 + 键盘 Alt+↑/↓；此 click 委托移除，
// 排序统一走 moveColumnAt()（交换逻辑与保存通道不变）。
function moveColumnAt(idx, dir) {
  const to = idx + dir;
  if (to < 0 || to >= state.columns.length) return false;
  [state.columns[idx], state.columns[to]] = [state.columns[to], state.columns[idx]];
  renderColLocal();
  scheduleColumnVisibilitySave();
  return true;
}
// v0.23.0：列排序 Alt+←/→ 快捷键删除（让位全局视图前进/后退）；握把拖拽保留。
// 六点握把 pointer 拖拽：按住握把 → 整行跟随 → 越过相邻格中心**实时换位**，松手才提交 state.columns。
// v0.22.5：显示项改两列网格（4×2），判定从单列「上下邻中线」升级为二维「最近格中心」——
// 计算被拖行中心与其余 7 行中心的欧氏距离，最近者即为换位目标；DOM 顺序仍是唯一真源，
// insertBefore 目标行后即完成换位，松手按最终 DOM 顺序提交（不依赖列数/行数假设）。
{
  const ul = $('col-config-list');
  const cellCenter = (el) => {
    const r = el.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  };
  let drag = null;
  ul.addEventListener('pointerdown', (e) => {
    const handle = e.target.closest('.col-drag');
    if (!handle || e.button !== 0) return;
    e.preventDefault();
    const li = handle.closest('li');
    drag = { li, key: li.dataset.key, startX: e.clientX, startY: e.clientY };
    li.classList.add('is-dragging');
    try { ul.setPointerCapture(e.pointerId); } catch (err) { /* 合成事件无真实 pointer，忽略 */ }
  });
  ul.addEventListener('pointermove', (e) => {
    if (!drag) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    drag.li.style.transform = `translate(${dx}px, ${dy}px)`;
    // self = 跟随指针后的视觉中心；rest = 该行在网格里的静止中心（减去位移）。
    const self = cellCenter(drag.li);
    const rest = { x: self.x - dx, y: self.y - dy };
    const restDist = Math.hypot(self.x - rest.x, self.y - rest.y);
    let target = null, best = Infinity;
    for (const r of Array.from(ul.children)) {
      if (r === drag.li) continue;
      const c = cellCenter(r);
      const d = Math.hypot(c.x - self.x, c.y - self.y);
      if (d < best) { best = d; target = r; }
    }
    // 视觉中心越过 own 与目标的中线（更靠近目标格而非静止格）才换位，避免微小移动误触发。
    if (target && best < restDist) {
      const rowsNow = Array.from(ul.children);
      const from = rowsNow.indexOf(drag.li);
      const to = rowsNow.indexOf(target);
      if (from !== to) {
        // 目标在 DOM 之后 → 插到目标之后；之前 → 插到目标之前（含跨列/跨行，无需知道列数）。
        if (to > from) ul.insertBefore(drag.li, target.nextSibling);
        else ul.insertBefore(drag.li, target);
        drag.startX = e.clientX;
        drag.startY = e.clientY;
        drag.li.style.transform = '';
      }
    }
  });
  const finishDrag = (e) => {
    if (!drag) return;
    const { li, key } = drag;
    li.classList.remove('is-dragging');
    li.style.transform = '';
    try { ul.releasePointerCapture(e.pointerId); } catch (err) { /* 同上 */ }
    drag = null;
    // 松手才提交：按最终 DOM 顺序同步 state.columns（顺序有变才走保存）。
    const finalKeys = Array.from(ul.children).map((row) => row.dataset.key);
    if (finalKeys.join() === state.columns.join()) return;
    state.columns = finalKeys;
    renderColLocal();
    scheduleColumnVisibilitySave();
  };
  ul.addEventListener('pointerup', finishDrag);
  ul.addEventListener('pointercancel', (e) => {
    if (!drag) return;
    drag.li.classList.remove('is-dragging');
    drag.li.style.transform = '';
    drag = null;
    renderColLocal();   // 取消：按 state 顺序重绘回滚 DOM
  });
}
$('col-config-list').addEventListener('change', (e) => {
  const cb = e.target.closest('input[data-act="vis"]');
  if (!cb) return;
  const key = e.target.closest('li').dataset.key;
  if (cb.checked) state.visible.add(key);
  else state.visible.delete(key);
  renderTracks();   // 即时反映列变化，不重建配置列表 DOM（防点击中途 DOM 被换）
  scheduleColumnVisibilitySave();
});
async function saveColumnVisibility() {
  const cols = state.columns.filter((k) => state.visible.has(k));
  if (!cols.length) {
    state.columns = colLastSnapshot.columns.slice();
    state.visible = new Set(colLastSnapshot.visible);
    renderColLocal();
    setHint('至少保留一列');
    return;
  }
  const seq = ++colSaveSeq;
  const { data } = await api('/api/columns', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ columns: cols }),
  });
  if (seq !== colSaveSeq) return;   // 过期响应丢弃：以最后一次操作为准
  if (!data || !data.ok) {
    state.columns = colLastSnapshot.columns.slice();
    state.visible = new Set(colLastSnapshot.visible);
    renderColLocal();
    setHint((data && data.error) || '保存显示设置失败');
    return;
  }
  const serverCols = Array.isArray(data.columns) ? data.columns : [];
  const accepted = serverCols.length === cols.length && serverCols.every((k, i) => k === cols[i]);
  if (!accepted) {
    state.columns = serverCols.concat(ALL_COLUMN_KEYS.filter((k) => !new Set(serverCols).has(k)));
    state.visible = new Set(serverCols);
    renderColLocal();
  }
  colLastSnapshot = { columns: state.columns.slice(), visible: Array.from(state.visible) };
  setHintOk('歌曲列表显示设置已保存');
}

// v1.6.3：播放列表曲目限制已迁至设置 → 列表（20 / 99 / 无限制，0=无限制），
// 走 /api/playback-prefs 即时保存并同步 [ui].auto_playlist_count，前端同时从 /api/status 读回。

// v0.18.10：启动自动播放开关，切换即写 [playback]；失败回滚到 state 权威值。
// v0.21.39：hidden checkbox 已删，seg 直持状态（bindSpinSeg 点击 → 保存 → 按 state 回显）。
{
  bindSpinSeg('set-auto-play-on-start-seg', async (on) => {
    syncSpinSeg('set-auto-play-on-start-seg', on);   // 先落视觉，失败即被下方回滚覆盖
    const { data } = await api('/api/playback-prefs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ auto_play_on_start: on }),
    });
    if (!data || !data.ok) {
      setHint((data && data.error) || '保存启动自动播放设置失败');
      syncSpinSeg('set-auto-play-on-start-seg', !!state.autoPlayOnStart);
      return;
    }
    state.autoPlayOnStart = !!data.auto_play_on_start;
    syncSpinSeg('set-auto-play-on-start-seg', state.autoPlayOnStart);
    setHintOk(state.autoPlayOnStart ? '已开启启动后自动播放' : '已关闭启动后自动播放');
  });
}

// v1.6.3：设置 → 列表「播放列表曲目限制」三档直持状态；失败按 state 权威回显，只影响新建队列。
{
  const seg = $('set-playlist-limit-seg');
  if (seg) seg.addEventListener('click', async (e) => {
    const b = e.target.closest('.seg-btn');
    if (!b || !seg.contains(b)) return;
    const n = Number(b.dataset.count);
    syncPlaylistLimitSeg(n);   // 先落视觉，失败即被下方回滚覆盖
    const { data } = await api('/api/playback-prefs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ auto_playlist_count: n }),
    });
    if (!data || !data.ok) {
      setHint((data && data.error) || '保存播放列表曲目限制失败');
      syncPlaylistLimitSeg();
      return;
    }
    state.autoPlaylistCount = clampAutoCount(data.auto_playlist_count !== undefined ? data.auto_playlist_count : n);
    syncPlaylistLimitSeg();
    setHintOk(n === 0 ? '播放列表曲目限制已设为无限制（新队列生效）' : '播放列表曲目限制已设为 ' + n + ' 首（新队列生效）');
  });
}

$('library-dir-cancel').addEventListener('click', () => closeChangeLibrary());
$('library-dir-browse').addEventListener('click', browseLibraryDirectory);
$('library-dir-save').addEventListener('click', saveLibraryDirectory);

async function browseLibraryDirectory() {
  const button = $('library-dir-browse');
  button.disabled = true;
  const { data } = await api('/api/pick-library-directory', { method: 'POST' });
  button.disabled = false;
  if (data && data.ok && !data.canceled && data.path) {
    $('library-dir-input').value = data.path;
    syncLibraryHistorySelection();
  } else if (!data || !data.ok) {
    setHint((data && data.error) || '打开目录选择窗口失败');
  }
}

/**
 * v0.19.6：切库后重置所有「库作用域」前端状态，再从目标库重载。
 * 曲源 / 队列 / 播放列表 / 收藏 / 专辑 / 歌手 / 重复组 / 选中态都随库走；
 * app 级偏好（列、布局、音量、主题、导入阈值、EQ）一律不动。
 */
async function resetLibraryScopedState() {
  // 停旧库音频，队列与选中态归零，避免 local_id 撞号时显示成新库的另一首歌。
  playstateEpoch += 1; // v1.0.0：作废旧库在途的 playstate 恢复
  cancelPendingPlay();
  audio.removeAttribute('src');
  state.playback = freshPlayback();
  state.playback.mode = state.playMode;   // v1.2.12：切库不改播放模式偏好
  state.current = null;
  state.viewSelection = { library: null, playlists: null, albums: null, artists: null, favorites: null, sources: null };
  state.favoriteTracks = []; state.favoriteCount = 0;
  state.playlists = []; state.currentPlaylist = null; state.playlistTracks = [];
  state.albums = []; state.currentAlbum = null; state.albumTracks = [];
  state.artists = []; state.currentArtist = null; state.artistTracks = [];
  state.sourceGroups = []; state.currentSource = null; state.sourceTracks = [];
  state.sortBase = {};  // v1.4.10：切库清排序原序快照，避免旧库数组残留
  state.sourceStatus = {}; state.sourceSummary = {};
  state.sources = []; state.sourcesCurrentId = '';
  state.duplicateGroups = []; state.duplicatesDir = ''; state.duplicatesLogPath = '';
  state.dupDraftChoices = {}; state.dupBulkMode = 'custom';
  state.encryptedOrganizePaths = []; state.encryptedDismissed.clear();
  loadLyrics(null);  // v1.2.12：切库统一走清空入口，避免旧库歌词 DOM 残留
  // v0.24.6/24.7/24.8：切库清EQ特征缓存（local_id 在新库会撞号）+ 作废在途查表/退避重试/查表标记。
  state.eqRetryTimers.forEach(clearTimeout); state.eqRetryTimers.clear();
  state.eqFeatureCache.clear(); state.eqFeatureReq++; state.eqFeatureLookupId = null;
  state.tracks = []; state.trackListState = 'loading'; state.trackListError = '';
  state.tracksQuery = ''; state.trackFilters = { quality: '', unavailable: false };
  renderQueueUI(); syncPlayingMark(); setNowPlayingTitle('', null);
  // 目标库有自己的 playstate.json；切库恢复队列，但不触发「启动后自动播放」。
  await restorePlaystate({ noAutoPlay: true });
  // v0.19.9：上面清空了 state.playlists，必须按目标库重拉，否则左侧列表和新建入口长期为空。
  await loadPlaylists();
}

async function saveLibraryDirectory() {
  // v0.21.24：切换库会停旧库后台任务并重置作用域状态，危险操作先确认。
  const target = $('library-dir-input').value.trim();
  if (target && target !== state.library_dir) {
    const yes = await showDialog({
      title: '切换曲库',
      text: '切换后当前曲源的播放队列、播放列表与选中态都会重置（曲库文件本身不删除）。确认切换？',
      okText: '切换',
    });
    if (!yes) return;
  }
  const button = $('library-dir-save');
  button.disabled = true;
  setHint('保存曲库目录中…');
  const { data } = await api('/api/library-directory', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path: $('library-dir-input').value }),
  });
  button.disabled = false;
  if (!data || !data.ok) {
    setHint((data && data.error) || '保存曲库目录失败');
    return;
  }

  state.library_dir = data.library_dir;
  libraryDirFromSettings = false;   // 换库成功走主界面扫描流程，不回设置
  $('library-dir-modal').hidden = true;
  // v0.19.6：后端已换库，先清旧库快照并拉新库曲源/队列，再扫描新库。
  await resetLibraryScopedState();
  await refreshSourcesPage();
  setHint('曲库目录已设置，正在扫描…');
  const scan = await api('/api/scan', { method: 'POST' });
  if (scan.data && scan.data.ok) {
    setHintOk(`曲库目录已更新：${state.library_dir}（新增 ${scan.data.inserted}，更新 ${scan.data.updated}，移除 ${scan.data.removed}）`);
    maybeShowEncryptedOrganize(scan.data.encrypted_found || scan.data.ncm_found || [], true);
    if ((scan.data.pending_duplicates || 0) > 0) await openDuplicatesDialog();
  } else {
    setHint(`目录已保存，但扫描失败：${(scan.data && scan.data.error) || '请稍后重试'}`);
  }
  await refreshStatus();
}

// ---------- 导入文件夹（通用：复制/移动到曲库）----------
// 卡片式单选选中态：:has() 为主，.is-checked 兼容旧版 WebView（切换时同步）。
function syncImportOptionState() {
  document.querySelectorAll('#import-modal .imp-option').forEach((label) => {
    const input = label.querySelector('input[type="radio"]');
    if (input) label.classList.toggle('is-checked', input.checked);
  });
}
document.querySelectorAll('#import-modal input[name="import-mode"]').forEach((r) =>
  r.addEventListener('change', syncImportOptionState)
);
syncImportOptionState();
const closeImportModal = () => { $('import-modal').hidden = true; };
// v1.5.x：曲库空态「导入文件夹 / 导入歌曲」CTA → 打开现成导入弹窗。
// 焦点移入与关闭归还由 .modal-mask 统一 MutationObserver 管理（见文件末尾 v0.21.24 焦点管理）；
// 这里仅把初始焦点进一步落到源文件夹输入框，方便直接键入或点「浏览…」。
function openImportModal() {
  $('import-modal').hidden = false;
  requestAnimationFrame(() => {
    if (!$('import-modal').hidden) $('import-input').focus();
  });
}
$('track-load-status').addEventListener('click', (e) => {
  if (e.target.closest('#empty-import-btn')) openImportModal();
});
$('import-cancel').addEventListener('click', closeImportModal);
$('import-close').addEventListener('click', closeImportModal);
$('import-browse').addEventListener('click', async () => {
  const { data } = await api('/api/pick-folder', { method: 'POST' });
  if (data && data.ok && !data.canceled && data.path) {
    $('import-input').value = data.path;
  } else if (!data || !data.ok) {
    setHint((data && data.error) || '打开文件夹选择失败');
  }
});
$('import-run').addEventListener('click', async () => {
  const path = $('import-input').value.trim();
  if (!path) { setHint('请先选择要导入的文件夹'); return; }
  const mode = document.querySelector('input[name="import-mode"]:checked').value;
  closeImportModal();
  setHint('导入中…');
  // 打开进度面板并开始轮询，显示逐首明细。
  showProgressPanel(mode === 'move' ? '移动导入' : '复制导入');
  startProgressPolling();
  const { data } = await api('/api/import', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path, mode }),
  });
  finishProgressTask();
  setHint(data && data.ok
    ? `导入完成：新增 ${data.imported}，跳过 ${data.skipped}${(data.encrypted_skipped ?? data.ncm_skipped) ? `（含 ${data.encrypted_skipped ?? data.ncm_skipped} 个加密文件，无对应转换工具）` : ''}${data.held ? `，重复挂起 ${data.held}` : ''}，失败 ${data.failed}` + blacklistSkippedSuffix(data, '；') + alreadyDecidedSuffix(data, '；')
    : (data && data.error) || '导入失败');
  // FR-22 P4：批量结束后一起弹对比选择窗（全部未决组一次展示）。
  await refreshDuplicateBadge();
  if (data && data.ok && data.held) await openDuplicatesDialog();
  reloadCurrentTracks();
});

// ==========================================================================
// 曲源总览：设置子页（统计 / 列表+详情 / 筛选 / 待处理重复轻量入口；决策统一走对比弹窗）
// v0.21.24：添加曲源收敛为设置页内嵌表单（src-*），不再另建 add-src-* 独立窗口。
// 事实源 = app 级 [[sources]]（/api/sources）；旧端点 /api/import-netease、/api/netease/library-dir、
// /api/import 与 CLI 全部保留不变。v0.12.11 起「检查 / 一键导入 / 持续监听」只读检查链下线（后端端点保留）。
// ==========================================================================
state.sources = [];
state.sourcesCurrentId = '';
state.srcCreating = false; // v0.21.24：设置页内嵌新增曲源态（收敛独立添加弹窗）
// v0.12.12：内置特殊曲源「本地曲库」的 id，与后端 db::UNSPECIFIED_SOURCE / groups 的
// unspecified_id 一致。它只存在于前端列表（绝不写 [[sources]] 配置），因此天然不参与
// 曲源 CRUD 与「更新全部曲源」；曲库文件夹内由扫描登记的歌曲归到这个分组。
const LOCAL_LIBRARY_ID = 'local_scan';
/** v0.24.0：拖入专用曲源（固定 id、不可删、可改名；无曲目时主界面隐藏）。 */
const DROP_SOURCE_ID = 'drop_inbox';
function isDropSource(id) { return id === DROP_SOURCE_ID; }

/** 打开设置并落到「曲源总览」子页（含待处理重复轻量入口），一次性刷新。 */
async function openSourcesPage() {
  openSettings();
  activateSettingsTab('import');
  await refreshSourcesPage();
}

/** 刷新曲源总览子页：来源列表 + 待处理重复轻量入口角标。 */
async function refreshSourcesPage() {
  await loadSources();
  await refreshDuplicateBadge();
  const tip = $('ov-tip');
  if (tip) tip.dataset.tip = sourceLabels().tipReadonly;
  const nameTip = $('src-name-tip');
  if (nameTip) nameTip.dataset.tip = sourceLabels().tipRename;
  renderSourceOverviewStats();
  syncSrcBlockLayout();
}

/** v1.5.7 曲库信息·曲库大小：复用 /api/sources/groups 的 total_size（已入库歌曲文件总大小）。
 *  与 /api/tracks 搜索态无关，切库 / 导入 / 删除后重新打开设置即为最新值。 */
async function refreshLibrarySize() {
  const el = $('set-library-size');
  if (!el) return;
  const { data } = await api('/api/sources/groups');
  const groups = (data && data.ok && Array.isArray(data.groups)) ? data.groups : [];
  const count = groups.reduce((n, g) => n + (Number(g.count) || 0), 0);
  const bytes = Number(data && data.total_size) || 0;
  el.textContent = count ? `${fmtSize(bytes).replace(' ', '')}（${count}首歌曲）` : '暂无已入库歌曲';
}

/** v0.16.11 曲源总览·歌曲数：取 /api/sources/groups 的 count 求和（含内置曲库扫描入库的曲目）。
 *  端点已存在，无新增路由；曲源数 / 启用数在 renderSourcesList() 内同步更新。 */
async function renderSourceOverviewStats() {
  const { data } = await api('/api/sources/groups');
  const groups = (data && data.ok && Array.isArray(data.groups)) ? data.groups : [];
  const total = groups.reduce((n, g) => n + (Number(g.count) || 0), 0);
  const el = $('ov-stat-tracks');
  if (el) el.textContent = String(total);
}

/** v0.14.9：四块左右分栏仲裁。按钮始终在右栏（网格两栏固定），右栏内默认横排；
 *  仅当左栏自然高 >= 按钮竖排高时加 .side-actions 改竖排。收起态（右栏隐藏）跳过。resize 防抖重测。 */
let srcLayoutTimer = null;
function renderImportPrefs() {
  // v0.22.4：两组阈值改三态 seg——数据值直读 state，回显走 syncSegGroup（active + aria-pressed + 指示块）。
  syncSegGroup('filter-size-seg', 'size', String(state.importPrefs.minSizeKb));
  syncSegGroup('filter-duration-seg', 'duration', String(state.importPrefs.minDurationSec));
  const autoSeg = $('ov-auto-update-seg');
  if (autoSeg) syncSpinSeg('ov-auto-update-seg', !!state.importPrefs.autoUpdateSourcesOnStart);
}

// v0.22.4：点档即存（原数字输入 + clamp 已删）。档位即权威数值：大小 0/500/1024KB、时长 0/30/60 秒。
// 后端仍接受任意 0..max 值（测试写 700 等），这里只提供三个常用档；点当前档幂等、失败 renderImportPrefs 回滚。
{
  let filterChain = Promise.resolve();
  let filterSavedSig = '';
  const filterSig = () => JSON.stringify({ min_size_kb: state.importPrefs.minSizeKb, min_duration_sec: state.importPrefs.minDurationSec });
  const saveFilterPrefs = () => {
    const sig = filterSig();
    if (sig === filterSavedSig) return filterChain;
    filterSavedSig = sig;
    const payload = JSON.parse(sig);
    filterChain = filterChain.then(async () => {
      const { data } = await api('/api/import-prefs', {
        method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify(payload)
      });
      if (filterSavedSig !== sig) return;
      if (!data || !data.ok) { renderImportPrefs(); setHint((data && data.error) || '保存歌曲筛选设置失败'); return; }
      state.importPrefs.minSizeKb = Number(data.min_size_kb);
      state.importPrefs.minDurationSec = Number(data.min_duration_sec);
      renderImportPrefs(); setHintOk('歌曲筛选设置已保存');
    }).catch(() => { if (filterSavedSig === sig) { renderImportPrefs(); setHint('保存歌曲筛选设置失败'); } });
    return filterChain;
  };
  const bindFilterSeg = (segId, dataKey, prop) => {
    const seg = $(segId);
    if (!seg) return;
    seg.addEventListener('click', (ev) => {
      const btn = ev.target.closest('.seg-btn');
      if (!btn || !seg.contains(btn)) return;
      const want = Number(btn.dataset[dataKey]);
      if (!Number.isFinite(want) || want === state.importPrefs[prop]) return;
      state.importPrefs[prop] = want;
      renderImportPrefs();
      saveFilterPrefs();
    });
  };
  bindFilterSeg('filter-size-seg', 'size', 'minSizeKb');
  bindFilterSeg('filter-duration-seg', 'duration', 'minDurationSec');
}

// v0.21.39：hidden checkbox 已删，两个开关由 seg 直持状态（bindSpinSeg → 保存 → 按 state 回显）。
{
  bindSpinSeg('ov-auto-update-seg', async (on) => {
    syncSpinSeg('ov-auto-update-seg', on);
    const { data } = await api('/api/import-prefs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ auto_update_sources_on_start: on }),
    });
    if (!data || !data.ok) {
      setHint((data && data.error) || '保存启动自动更新设置失败');
      syncSpinSeg('ov-auto-update-seg', !!state.importPrefs.autoUpdateSourcesOnStart);
      return;
    }
    state.importPrefs.autoUpdateSourcesOnStart = !!data.auto_update_sources_on_start;
    syncSpinSeg('ov-auto-update-seg', state.importPrefs.autoUpdateSourcesOnStart);
    setHintOk(state.importPrefs.autoUpdateSourcesOnStart ? '已开启启动后自动更新曲源' : '已关闭启动后自动更新曲源');
  });
  const full = $('ov-full-scan');
  if (full) full.addEventListener('click', async () => {
    setHint('全量扫描中…');
    const { data } = await api('/api/scan?force=true', { method: 'POST' });
    if (!data || !data.ok) {
      setHint((data && data.error) || '全量扫描失败');
      return;
    }
    setHintOk(`全量扫描完成：新增 ${data.inserted}，更新 ${data.updated}，移除 ${data.removed}`);
    reloadCurrentTracks();
    maybeShowEncryptedOrganize(data.encrypted_found || data.ncm_found || [], true);
  });
}

function syncSrcBlockLayout() {
  // v1.0.6 统一列模型：曲源块不再按左栏高度仲裁横/竖排，排布统一由 CSS 公共控件列决定。
  // 保留函数锚点供 resize / 旧调用点使用，只清理历史 .side-actions，避免旧口径残留。
  const pane = document.querySelector('#settings-modal .src-pane[data-pane="import"]');
  if (!pane) return;
  pane.querySelectorAll('.src-pane-block').forEach((block) => block.classList.remove('side-actions'));
}
window.addEventListener('resize', () => {
  if (srcLayoutTimer) clearTimeout(srcLayoutTimer);
  srcLayoutTimer = setTimeout(syncSrcBlockLayout, 120);
});

/** v0.21.24：保存反馈微提示（失焦即存字段统一调用）。 */
function flashSaved(el, msg) {
  if (!el) return;
  const host = el.parentElement || el;
  let tag = host.querySelector(':scope > .save-flash');
  if (!tag) {
    tag = document.createElement('span');
    tag.className = 'save-flash';
    host.appendChild(tag);
  }
  tag.innerHTML = ICON.check + '<span>' + esc(msg || t('hint.saved', { _fallback: '已保存' })) + '</span>';
  tag.classList.add('is-on');
  clearTimeout(tag._timer);
  tag._timer = setTimeout(() => tag.classList.remove('is-on'), 800);
}

/** v0.22.6：恢复「添加曲源」独立窗口——重置 add-src-* 表单后显示，焦点落名称输入。
 *  与设置页详情表单 src-* 用两套 id，互不干扰；历史 v0.12.11 实现，风格沿用现有 modal。 */
function openSourceAddModal() {
  $('add-src-name').value = '';
  $('add-src-path').value = '';
  $('add-src-probe').textContent = '';
  $('sources-modal').hidden = false;
  // v0.22.10：seg 自身持状态；先显示窗口再回显，指示块才可量到有效宽度。
  setSourceMode('add-src', 'copy');
  syncSourceModeUI('add-src');
  $('add-src-name').focus();
}
function closeSourceAddModal() { $('sources-modal').hidden = true; }

/** 独立窗口「添加曲源」：POST /api/sources，成功后关闭窗口、选中新曲源并刷新列表。 */
async function saveAddSource() {
  const payload = await sourcePayload('add-src');
  if (!payload) return;
  const { data } = await api('/api/sources', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(payload),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '添加曲源失败'); return; }
  state.sources = data.sources || state.sources;
  state.sourcesCurrentId = (data.source && data.source.id) || '';
  closeSourceAddModal();
  setHintOk(data.duplicated ? '该目录已是曲源，未重复添加' : '来源已添加');
  renderSourcesList(); renderSourceForm();
  if (state.activeTab === 'sources') loadSourceGroups();
}

/** 保留：设置页内嵌「新增曲源」态（v0.22.6 起新增改由独立窗口，此函数仅兼容既有断言）。 */
function enterSourceCreate() {
  state.srcCreating = true;
  state.sourcesCurrentId = '';
  const ib = $('src-info-block');
  if (ib) ib.classList.add('creating');
  const form = $('src-form');
  form.hidden = false;
  form.classList.remove('is-builtin');
  setSourceFormReadonly(false);
  $('src-detail-title').textContent = '新增曲源';
  $('src-name').value = '';
  $('src-path').value = '';
  setSourceEnabled('on');
  $('src-probe').textContent = '';
  setSourceMode('src', 'copy');
  syncSourceModeUI('src');
  syncSourceEnabledUI();
  syncSrcBlockLayout();
  $('src-name').focus();
}

/** 拉取来源列表，顺带刷新角标与 NCM 工具状态（一次请求，无新增轮询）。 */
async function loadSources() {
  const { data } = await api('/api/sources');
  if (!data || !data.ok) {
    setHint((data && data.error) || '读取曲源失败');
    return;
  }
  state.sources = data.sources || [];
  if (typeof data.pending_duplicates === 'number') updateDupBadge(data.pending_duplicates);
  if (typeof data.converter_ready === 'boolean') state.converter_ready = data.converter_ready;
  // 内置「本地曲库」不在 /api/sources 返回的真实列表里，选中态不能被这段清理掉。
  if (state.sourcesCurrentId && state.sourcesCurrentId !== LOCAL_LIBRARY_ID
      && !state.sources.some((s) => s.id === state.sourcesCurrentId)) {
    state.sourcesCurrentId = '';
  }
  renderSourcesList();
  renderSourceForm();
  syncRescanButtonTitle();
}

// v0.23.17：左下「重新扫描」按钮是大更新（曲库 + 全部启用曲源），
// 无启用曲源时只更新曲库。title/aria 按当前曲源启用状态动态，避免文案与实际不符。
function syncRescanButtonTitle() {
  const btn = $('btn-rescan');
  if (!btn) return;
  // v0.24.3：拖入收纳不参与曲源更新，不计入「有启用曲源」判定。
  const hasEnabled = (state.sources || []).some((s) => s.enabled && !isDropSource(s.id));
  const label = hasEnabled ? '更新曲库和曲源' : '更新曲库';
  btn.dataset.tip = label;
  btn.setAttribute('aria-label', label);
}

/** v0.22.16：右侧标题小字只保留失败 / 停用；运行中不再提示（用户拍板）。 */
function sourceStatusInfo(s) {
  // v0.24.3：拖入收纳不参与任何曲源更新，永不显示导入状态（含历史残留 error）。
  if (isDropSource(s.id)) return null;
  if (s.enabled === false) return { key: 'disabled', text: t('sources.status_disabled', { _fallback: '已停用' }) };
  // v0.22.16：运行中不再单独提示（用户拍板），避免导入期间文案闪烁。
  if ((state.sourceStatus[s.id] || 'idle') === 'error') return { key: 'error', text: t('sources.status_error', { _fallback: '导入失败' }) };
  return null;
}

/** 左栏状态胶囊：每行一个，含内置「本地曲库」与启用态。 */
function sourceCapsuleInfo(s) {
  return sourceStatusInfo(s) || { key: 'enabled', text: sourceLabels().stEnabled };
}
/** v1.0.8：列表状态用裸图标（不用圆底/状态点）；完整文案仍由 title / aria-label 承担。 */
function sourceStateIcon(key) {
  return key === 'error' ? ICON.warning : key === 'disabled' ? ICON.dash : ICON.check;
}

/** 曲源信息列表（v0.22.16）：内置「本地曲库」置首，全项带序号 + 状态胶囊。
 *  路径 / 类型 / 导入方式仍收进 title 悬停提示；
 *  右侧详情表单仍是完整信息源。class / data-source-id / .src-state / .is-off / .is-builtin 保持不变。 */
function renderSourcesList() {
  const box = $('sources-list');
  if (!box) return;
  const L = sourceLabels();
  box.innerHTML = '';
  if (!state.sources.length) {
    const empty = document.createElement('div');
    empty.className = 'sources-empty';
    empty.textContent = '暂无外部曲源';
    box.appendChild(empty);
  }
  state.sources.forEach((s, i) => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'src-item' + (s.enabled ? '' : ' is-off')
      + (s.id === state.sourcesCurrentId ? ' active' : '');
    btn.dataset.sourceId = s.id;
    const name = s.name || s.path || '未命名曲源';
    const path = s.path || '未设置目录';
    const info = sourceCapsuleInfo(s);
    btn.dataset.tip = `${name}\n${path}\n${s.protected_source ?? s.is_netease ? L.typeProtected : L.typeLocal}`
      + `${s.mode === 'move' ? L.modeMove : L.modeCopy}，${s.enabled ? L.enabled : L.disabled}`;
    const stateHtml = isDropSource(s.id) ? ''
      : `<span class="src-state st-${esc(info.key)}" data-icon="${esc(info.key)}" role="img" data-tip="${esc(info.text)}" aria-label="${esc(info.text)}"><span class="src-state-icon" aria-hidden="true">${sourceStateIcon(info.key)}</span></span>`;
    btn.innerHTML = `<span class="src-row"><span class="src-no">${i + 2}.</span><strong>${esc(name)}</strong>`
      + stateHtml
      + '</span>';
    btn.addEventListener('click', () => {
      // v0.14.9：点已展开的曲源再点一次 = 收起（chevron ▾→▸）；点别的 = 展开该项。
      state.sourcesCurrentId = state.sourcesCurrentId === s.id ? '' : s.id;
      renderSourcesList();
      renderSourceForm();
    });
    box.appendChild(btn);
  });
  // v0.12.12：内置特殊曲源；v0.22.16 起置首（与后端 groups 顺序一致），编号 1。
  // 不写配置、不占 id、不参与更新；点它只展示只读详情，删除 / 改名 / 导入入口全部不可用。
  const builtin = document.createElement('button');
  builtin.type = 'button';
  builtin.className = 'src-item is-builtin'
    + (state.sourcesCurrentId === LOCAL_LIBRARY_ID ? ' active' : '');
  builtin.dataset.sourceId = LOCAL_LIBRARY_ID;
  builtin.dataset.builtin = '1';
  builtin.dataset.tip = `${L.localLibrary}\n${state.library_dir || '（未设置曲库目录）'}\n`
    + `${L.typeLibrary}，${L.builtinMeta}`;
  builtin.innerHTML = `<span class="src-row"><span class="src-no">1.</span><strong>${esc(L.localLibrary)}</strong>`
    + `<span class="src-state st-enabled" data-icon="enabled" role="img" data-tip="${esc(L.stEnabled)}" aria-label="${esc(L.stEnabled)}"><span class="src-state-icon" aria-hidden="true">${sourceStateIcon('enabled')}</span></span></span>`;
  builtin.addEventListener('click', () => {
    state.sourcesCurrentId = state.sourcesCurrentId === LOCAL_LIBRARY_ID ? '' : LOCAL_LIBRARY_ID;
    renderSourcesList();
    renderSourceForm();
  });
  box.insertBefore(builtin, box.firstChild);
  // v0.16.11：曲源数 / 启用数随列表实时更新（内置 local_scan 不计入）。
  const src = state.sources || [];
  const cSrc = $('ov-stat-sources'), cOn = $('ov-stat-enabled');
  if (cSrc) cSrc.textContent = String(src.length);
  // v0.24.3：拖入收纳不计入「启用曲源数」（它不参与任何曲源更新）。
  if (cOn) cOn.textContent = String(src.filter((s) => s.enabled && !isDropSource(s.id)).length);
}

// ==========================================================================
// v0.12.11 曲源列表概要 / 串行更新汇总
// 所有动态文案集中在此处以字面量 key 调用翻译函数，供 check_i18n.py 校验无未使用条目。
// ==========================================================================
state.sourceUpdatingAll = false;
state.sourceSummary = { done: 0, total: 0, imported: 0, skipped: 0, filtered: 0, intra: 0, upgraded: 0, low: 0, decided: 0 };
state.unspecifiedSourceId = LOCAL_LIBRARY_ID;

function sourceLabels() {
  return {
    importOnce: t('sources.import_once', { _fallback: '更新' }),
    del: t('sources.delete', { _fallback: '删除' }),
    enabled: t('sources.enabled', { _fallback: '启用' }),
    disabled: t('sources.disabled', { _fallback: '停用' }),
    stIdle: t('sources.status_idle', { _fallback: '待导入' }),
    stRunning: t('sources.status_running', { _fallback: '导入中' }),
    stDone: t('sources.status_done', { _fallback: '已完成' }),
    stError: t('sources.status_error', { _fallback: '导入失败' }),
    stEnabled: t('sources.status_enabled', { _fallback: '已启用' }),
    modeCopy: t('sources.mode_copy', { _fallback: '复制' }),
    modeMove: t('sources.mode_move', { _fallback: '移动' }),
    typeProtected: t('sources.type_protected', { _fallback: '加密曲源' }),
    typeLocal: t('sources.type_local', { _fallback: '本地曲源' }),
    localLibrary: t('sources.local_library', { _fallback: '本地曲库' }),
    typeLibrary: t('sources.type_library', { _fallback: '内置曲源' }),
    builtinMeta: t('sources.builtin_meta', { _fallback: '内置，不可删除' }),
    builtinTip: t('sources.builtin_tip', {
      _fallback: '曲库文件夹内由扫描登记的歌曲自动归入此曲源。它是内置项，不能改名、不能删除，也不参与「全部更新」。' }),
    tipReadonly: t('sources.tip_readonly', {
      _fallback: '曲库是本地管理的曲库文件夹，曲源是外部上游目录；这里的重命名与删除不会改动曲库，也不会改动原始文件夹。' }),
    tipRename: t('sources.tip_rename', {
      _fallback: '仅改显示名称，不影响实际目录，也不改变已导入歌曲的归属。' }),
  };
}

function sourceGroupName(g) {
  if (!g) return '';
  return g.id === state.unspecifiedSourceId
    ? t('sources.local_library', { _fallback: '本地曲库' })
    : (g.name || g.id);
}

let sourceSummaryHideTimer = null;

// v0.16.2：汇总行仅作更新/导入后的操作反馈；空闲态隐藏。
// settle=true 表示本次操作已收尾，2.5s 后自动收起（与进度面板完成态节奏一致）。
function renderSourceSummary(settle) {
  const s = state.sourceSummary;
  const el = $('ov-summary');
  if (!el) return;
  el.textContent = t('sources.summary', {
    done: s.done, total: s.total, imported: s.imported, skipped: s.skipped,
    filtered: s.filtered || 0, intra: s.intra || 0,
    upgraded: s.upgraded || 0, low: s.low || 0,
    blacklist: s.blacklist ? `，黑名单拦截 ${s.blacklist}` : '',
    _fallback: `已完成 ${s.done}/${s.total}，入库 ${s.imported}，跳过 ${s.skipped}，筛除 ${s.filtered || 0}，同源跳过 ${s.intra || 0}，升级 ${s.upgraded || 0}，低质忽略 ${s.low || 0}${s.blacklist ? `，黑名单拦截 ${s.blacklist}` : ''}${s.decided ? `，已决策自动跳过 ${s.decided}` : ''}`,
  });
  el.hidden = false;
  if (sourceSummaryHideTimer) { clearTimeout(sourceSummaryHideTimer); sourceSummaryHideTimer = null; }
  if (settle) {
    sourceSummaryHideTimer = setTimeout(() => {
      el.hidden = true;
      sourceSummaryHideTimer = null;
    }, 2500);
  }
}

/** 更新全部曲源：严格按列表顺序串行 await（全局只有一份 import_progress，并发会互相覆盖）。 */
async function updateAllEnabledSources() {
  if (state.sourceUpdatingAll) return;
  // v0.24.3：拖入收纳没有上游目录，不参与「全部更新」（后端端点本就会拒绝，前端不再发无效请求）。
  const enabled = (state.sources || []).filter((s) => s.enabled && !isDropSource(s.id));
  state.sourceUpdatingAll = true;
  state.sourceSummary = { done: 0, total: enabled.length, imported: 0, skipped: 0, filtered: 0, intra: 0, upgraded: 0, low: 0, blacklist: 0, decided: 0 };
  renderSourceSummary();
  const btn = $('ov-update-all');
  if (btn) btn.disabled = true;
  try {
    for (const s of enabled) {
      const r = await importSource(s.id, { silent: true });
      state.sourceSummary.done += 1;
      if (r && r.ok) {
        state.sourceSummary.imported += r.imported || 0;
        state.sourceSummary.skipped += r.skipped || 0;
        state.sourceSummary.filtered += r.filtered || 0;
        state.sourceSummary.intra += r.intra_source_skipped || 0;
        state.sourceSummary.upgraded += r.upgraded || 0;
        state.sourceSummary.low += r.lower_quality_ignored || 0;
        state.sourceSummary.blacklist += r.blacklist_skipped || 0;
        state.sourceSummary.decided += r.already_decided_skipped || 0;
      }
      renderSourceSummary();
    }
  } finally {
    state.sourceUpdatingAll = false;
    if (btn) btn.disabled = false;
    renderSourceSummary(true);
    if (state.activeTab === 'sources') await loadSourceGroups();
  }
}

// ==========================================================================
// v0.12.7 rail 曲源页：二级按 source.id 分组，三级复用 renderBrowseTracks()
// ==========================================================================
// v1.0.0：曲源分组序号（与 plReq/albumReq/artistReq 同构），嵌套 await 后二次校验。
let sourceGroupsReq = 0;
async function loadSourceGroups() {
  const seq = ++sourceGroupsReq;
  const { data } = await api('/api/sources/groups');
  if (seq !== sourceGroupsReq) return;
  if (!data || !data.ok) return;
  state.sourceGroups = data.groups || [];
  state.unspecifiedSourceId = data.unspecified_id || 'local_scan';
  const cur = state.currentSource && state.currentSource.id;
  if (cur && !state.sourceGroups.some((g) => g.id === cur)) state.currentSource = null;
  renderSourceGroups();
  if (state.currentSource) {
    await loadSourceTracks(state.currentSource.id);
    if (seq !== sourceGroupsReq) return; // 嵌套 await 期间又来新分组快照，旧的不再收口
  }
}

function renderSourceGroups() {
  const items = (state.sourceGroups || [])
    // v0.24.0：拖入收纳无曲目时不在主界面曲源分组显示（设置页仍可见可改名）。
    .filter((g) => !(g.id === DROP_SOURCE_ID && !(g.count || 0)))
    .map((g) => ({
      id: g.id, name: sourceGroupName(g), track_count: g.count || 0,
    }));
  renderGroupList('sv-list', items, '暂无曲源', 'id', state.currentSource && state.currentSource.id);
}

// v1.0.0：只 guarding 真正发 GET 的分支——skipLoad 不参与序号竞争，否则会作废在途 load
// 却不加载曲目，让 state.sourceTracks 停在旧分组。
let sourceTracksReq = 0;
async function loadSourceTracks(id, skipLoad) {
  if (!skipLoad) {
    const seq = ++sourceTracksReq;
    const { data } = await api('/api/sources/tracks?id=' + encodeURIComponent(id));
    if (seq !== sourceTracksReq) return;
    setTracksForView('sources', (data && data.tracks) || []);
  }
  state.currentSource = (state.sourceGroups || []).find((g) => g.id === id)
    || { id: id, name: id, count: 0 };
  const title = $('sv-title');
  if (title) title.textContent = sourceGroupName(state.currentSource);
  const cnt = $('sv-count');
  if (cnt) cnt.textContent = state.sourceTracks.length + ' 首';
  renderSourceGroups();
  // v0.25.4：点击已是当前分组时跳过曲目 GET+render，但左侧高亮/标题/浮层/nav 副作用照常执行。
  if (!skipLoad) renderBrowseTracks('sv-content', state.sourceTracks, '该曲源暂无歌曲');
  state.viewSelection.sources = null;
  // v1.0.1：切换分组后定位当前播放曲（不在本列表静默）；只滚动不抢选中态；回放期由滚动快照接管。
  if (!state.navReplaying) locateCurrentTrack(true);
  // v0.24.17：换曲源分组关浮层；回放跳过由 goNavTo finally 收口。
  if (!state.navReplaying) closeFloatingOnViewChange();
  commitNav();
}


/** 内置「本地曲库」只读态：禁用字段 + 禁用按钮（CSS 按 .is-builtin 另把右栏动作整体隐藏）。
 *  v0.24.0：keepName=true 时（拖入专用曲源）保留名称可编辑，其余字段仍禁用。 */
function setSourceFormReadonly(ro, keepName) {
  $('src-form').classList.toggle('is-builtin', ro);
  const block = $('src-info-block');
  if (block) block.classList.toggle('is-builtin', ro);
  ['src-name', 'src-path', 'src-browse',
    'src-import'].forEach((id) => {
    const el = $(id);
    if (el) el.disabled = ro && !(keepName && id === 'src-name');
  });
  // v0.22.11：导入方式与曲源状态均为 .seg，禁用整组按钮；各档可用态由各自 sync*UI 细调。
  const modeSeg = sourceModeSeg('src');
  if (modeSeg) modeSeg.querySelectorAll('.seg-btn').forEach((b) => { b.disabled = ro; });
  const stateSeg = sourceEnabledSeg();
  if (stateSeg) stateSeg.querySelectorAll('.seg-btn').forEach((b) => { b.disabled = ro; });
}

/** 右侧详情：真实曲源可编辑；内置「本地曲库」只展示只读信息，不提供任何写操作。 */
function renderSourceForm() {
  if (state.srcCreating) { syncSrcBlockLayout(); srcSavedSig = ''; return; } // 新增态由 enterSourceCreate 维护，不被列表重绘覆盖
  const builtin = state.sourcesCurrentId === LOCAL_LIBRARY_ID;
  const s = builtin ? null : state.sources.find((x) => x.id === state.sourcesCurrentId);
  const L = sourceLabels();
  $('src-form').hidden = !s && !builtin;
  // v0.22.5：#src-empty 空态提示整行已删（未选中时右栏留白，与 v0.22.1 空态整块隐藏同口径）；no-selection class 继续控制动作显隐。
  // v0.14.9：收起（未选中任何曲源）时右栏动作一并隐藏，避免留下无目标的按钮。
  const infoBlock = $('src-info-block');
  if (infoBlock) { infoBlock.classList.remove('creating'); infoBlock.classList.toggle('no-selection', !s && !builtin); }
  // 每次都先复位，保证从内置项切回真实曲源时表单完全恢复可编辑。
  setSourceFormReadonly(false);
  // v1.0.4：曲源目录行默认显示，仅拖入收纳（isDrop）分支隐藏，切回其它曲源自动恢复。
  $('src-path-row').hidden = false;
  if (!s && !builtin) { syncSrcBlockLayout(); srcSavedSig = ''; return; }
  $('src-detail-title').textContent = builtin ? L.localLibrary : (s.name || '曲源详情');
  const detailStatus = $('src-detail-status');
  if (detailStatus) {
    const info = builtin || !s ? null : sourceStatusInfo(s);
    detailStatus.hidden = !info;
    detailStatus.className = 'src-detail-status' + (info ? ' st-' + info.key : '');
    detailStatus.textContent = info ? info.text : '';
    if (info && info.key === 'error') detailStatus.dataset.tip = '可点击「更新曲源」重试';
    else detailStatus.removeAttribute('data-tip');
  }
  const isDrop = !builtin && s && isDropSource(s.id);
  $('src-name').value = builtin ? L.localLibrary : (s.name || '');
  $('src-path').value = builtin ? (state.library_dir || '') : (s.path || '');
  setSourceEnabled(builtin || isDrop ? 'on' : (s.enabled === false ? 'off' : 'on'));
  setSourceMode('src', builtin || isDrop ? 'copy' : ((s.protected_source ?? s.is_netease) ? 'protected' : (s.mode || 'copy')));
  $('src-probe').textContent = '';
  if (builtin) { setSourceFormReadonly(true); syncSrcBlockLayout(); srcSavedSig = ''; return; }
  // v0.24.0：拖入专用曲源只开放名称编辑，路径 / 导入方式 / 状态只读。
  if (isDrop) {
    setSourceFormReadonly(true, true);
    // v1.0.4：拖入收纳无上游目录，设置页无需显示「曲源目录」整行。
    $('src-path-row').hidden = true;
    if (detailStatus) detailStatus.hidden = true;
    syncSrcBlockLayout();
    srcSavedSig = sourceFormSignature(); // drop 签名只含 name，与 queueSourceSave 一致
    return;
  }
  syncSourceModeUI('src');
  syncSourceEnabledUI();
  syncSrcBlockLayout();
  srcSavedSig = sourceFormSignature();
}

/** v1.3.0：曲源设置三态 .seg 直持状态（data-mode）：加密曲库 / 复制 / 移动，不再有 hidden radio / checkbox。
 *  p = 'src'（详情）/ 'add-src'（添加窗口）/ 'wiz'（初始化向导）。 */
function sourceModeSeg(prefix) { return $(prefix + '-mode-options'); }
function sourceModeValue(prefix) {
  const seg = sourceModeSeg(prefix);
  const active = seg && seg.querySelector('.seg-btn.active[data-mode]');
  return active ? active.dataset.mode : 'copy';
}
/** 回显 seg 状态：active / aria-pressed 为唯一真相，后端 payload 从此处取 mode。 */
function setSourceMode(prefix, mode) {
  const seg = sourceModeSeg(prefix);
  if (!seg) return;
  seg.querySelectorAll('.seg-btn[data-mode]').forEach((b) => {
    const on = b.dataset.mode === mode;
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', String(on));
  });
  syncSourceOptionState(prefix);
}
/** 指示块几何：面板隐藏时 offsetWidth=0，交给 activateSettingsTab 在可见时统一重算。 */
function syncSourceOptionState(prefix) {
  const seg = sourceModeSeg(prefix);
  if (!seg || seg.offsetWidth <= 0) return;
  syncSegIndicator(seg);
}
function syncSourceModeUI(p) {
  syncSourceOptionState(p || 'src');
}
/** v1.3.0：只读探测命中加密曲库时自动落到「加密曲库」档，否则从该档退回「复制」。 */
function syncProbedSourceMode(prefix, probe) {
  if (!probe) return;
  if (probe.protected_source ?? probe.is_netease) setSourceMode(prefix, 'protected');
  else if (sourceModeValue(prefix) === 'protected') setSourceMode(prefix, 'copy');
  syncSourceOptionState(prefix);
}
/** v0.22.14：从「加密曲库」档切到复制/移动必须二次确认——该档承载「只加不删、强制复制」保护。
 *  仅用户主动点档时调用；回显与探测自动切档不走这里。返回 true 才允许切换。 */
async function confirmSourceModeSwitch(prefix, target) {
  if (sourceModeValue(prefix) !== 'protected' || target === 'protected') return true;
  const modeLabel = target === 'move'
    ? t('sources.mode_move', { _fallback: '移动' })
    : t('sources.mode_copy', { _fallback: '复制' });
  return !!await showDialog({
    title: t('sources.mode_confirm_title', { _fallback: '确认更改曲源设置' }),
    text: t('sources.mode_confirm_text', {
      mode: modeLabel,
      _fallback: `该曲源已识别为加密曲库，强制复制、只加不删。改为「${modeLabel}」会失去这层保护，确定继续吗？`,
    }),
    okText: t('sources.mode_confirm_ok', { _fallback: '确认更改' }),
  });
}

/** v0.22.11：曲源状态三态 seg（启用 / 停用 / 删除）。删除是动作，永不作为持久选中态。 */
function sourceEnabledSeg() { return $('src-enabled-seg'); }
function sourceEnabledValue() {
  const seg = sourceEnabledSeg();
  const active = seg && seg.querySelector('.seg-btn.active[data-enabled]');
  return active ? active.dataset.enabled : 'on';
}
function setSourceEnabled(value) {
  const seg = sourceEnabledSeg();
  if (!seg) return;
  seg.querySelectorAll('.seg-btn[data-enabled]').forEach((b) => {
    const on = b.dataset.enabled === value;
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', String(on));
  });
  if (seg.offsetWidth > 0) syncSegIndicator(seg);
}
/** 内置「本地曲库」与新增态没有可删除对象：删除档禁用；其它档沿用只读态总开关。 */
function syncSourceEnabledUI() {
  const seg = sourceEnabledSeg();
  if (!seg) return;
  const del = seg.querySelector('.seg-btn[data-enabled="delete"]');
  if (del) del.disabled = $('src-form').classList.contains('is-builtin') || !!state.srcCreating;
  if (seg.offsetWidth > 0) syncSegIndicator(seg);
}

/** 只读探测：选目录 / 手填路径后自动得出加密曲库平台与加密文件分布。
 *  guide=true 时，添加曲源场景探测到加密文件且无对应转换工具会引导安装。 */
async function probeSourceDir(path, quiet, p, guide) {
  if (!path) return null;
  const prefix = p || 'src';
  const { data } = await api('/api/sources/probe', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path }),
  });
  if (!data || !data.ok) {
    if (!quiet) setHint((data && data.error) || '检测曲源目录失败');
    return null;
  }
  const bits = [];
  const label = pluginPlatformLabel(data);
  const libLabel = pluginLibraryLabel(data);
  if (!data.exists) {
    bits.push('目录当前不可访问');
  } else {
    bits.push((data.protected_source ?? data.is_netease)
      ? `检测到${libLabel}：只加不删，强制复制` : '普通本地目录：可选复制或移动');
    if (pluginEncryptedFound(data)) {
      bits.push(state.converter_ready
        ? t('sources.encrypted_found_ready', { platform: label, _fallback: `发现 ${label} 加密文件，导入时会转换入库` })
        : t('sources.encrypted_found_pending', { platform: label, _fallback: `发现 ${label} 加密文件，未安装对应转换工具时会跳过并保留原件` }));
    }
    if (data.probe_truncated) bits.push('探测为抽样统计，实际以入库为准');
  }
  const el = $(prefix + '-probe');
  if (el) el.textContent = bits.join('；');
  // v0.21.24：新增曲源已收敛到 src-* 前缀，guide 不再绑定 add-src。
  if (guide) await maybeGuideConverterTool(data);
  return Object.assign({ path }, data);
}

/** 添加曲源探测到加密曲库且未安装对应转换工具时引导；会话内只提示一次。 */
async function maybeGuideConverterTool(data) {
  if (state.converter_ready || state.converterGuideShown || !pluginEncryptedFound(data)) return;
  const label = pluginPlatformLabel(data);
  state.converterGuideShown = true;
  const choice = await showDialog({
    title: t('sources.protected_guide_title', { platform: label, _fallback: `检测到${label}加密歌曲` }),
    text: t('sources.protected_guide_text', {
      platform: label,
      _fallback: `该目录包含${label}加密文件。未安装对应转换工具时会跳过并保留原件，只导入普通音频；安装后导入曲源即可处理。`,
    }),
    okText: t('sources.protected_setup_now', { _fallback: '现在安装' }),
    cancelText: t('sources.protected_setup_later', { _fallback: '暂不安装' }),
    cancelValue: 'later',
  });
  if (choice === 'later') return;
  openSettings();
  activateSettingsTab('plugins');
  refreshPluginsPage();
}

async function pickSourceDir(p) {
  const prefix = p || 'src';
  const { data } = await api('/api/pick-folder', { method: 'POST' });
  if (data && data.ok && !data.canceled && data.path) {
    $(prefix + '-path').value = data.path;
    const probe = await probeSourceDir(data.path, false, prefix, true);
    if (probe) {
      if (!$((prefix + '-name')).value.trim()) $(prefix + '-name').value = probe.suggested_name || '';
      syncProbedSourceMode(prefix, probe);
    }
    syncSourceModeUI(prefix);
  } else if (!data || !data.ok) {
    setHint((data && data.error) || '打开文件夹选择失败');
  }
}

/** 构造一份曲源 payload（两套表单共用同一组字段与端点）。 */
async function sourcePayload(prefix) {
  const path = $(prefix + '-path').value.trim();
  if (!path) { setHint('请先选择或输入曲源目录'); return null; }
  const probe = await probeSourceDir(path, false, prefix);
  if (!probe || !probe.exists) { setHint('曲源目录不存在或不可访问'); return null; }
  // v0.21.24：新增态以只读探测结果为准（编辑态保留用户手动更正的类型）。
  if (state.srcCreating && prefix === 'src') syncProbedSourceMode('src', probe);
  const selectedMode = sourceModeValue(prefix);
  const protectedSource = selectedMode === 'protected';
  const mode = protectedSource ? 'copy' : selectedMode;
  return {
    name: $(prefix + '-name').value.trim() || probe.suggested_name || '新来源',
    path,
    protected_source: protectedSource,
    mode,
    // v0.22.15：新曲源默认启用（原「启用此曲源」勾选框已删）；详情态由三态 seg 直持。
    enabled: prefix === 'add-src' ? true : sourceEnabledValue() !== 'off',
  };
}

/** v0.22.15：动态保存——表单快照去重，失败按 state 重绘回滚；请求串行防并发。 */
let srcSavedSig = '';
let srcSaveChain = Promise.resolve();
function sourceFormSnapshot() {
  if (state.srcCreating || !state.sourcesCurrentId || state.sourcesCurrentId === LOCAL_LIBRARY_ID) return null;
  const n = $('src-name'), p = $('src-path');
  if (!n || !p) return null;
  // v0.24.0：拖入专用曲源只允许改名，签名只含 name（与 saveSource 的 PUT 载荷一致）。
  if (isDropSource(state.sourcesCurrentId)) return { name: n.value.trim() };
  const selected = sourceModeValue('src');
  const protectedSource = selected === 'protected';
  return { name: n.value.trim(), path: p.value.trim(), protected_source: protectedSource,
    mode: protectedSource ? 'copy' : selected, enabled: sourceEnabledValue() !== 'off' };
}
function sourceFormSignature() {
  const s = sourceFormSnapshot();
  return s ? JSON.stringify(s) : '';
}
function queueSourceSave() {
  const sig = sourceFormSignature();
  if (!sig || sig === srcSavedSig) return srcSaveChain;
  srcSavedSig = sig;
  const payload = JSON.parse(sig);
  const sid = state.sourcesCurrentId;
  srcSaveChain = srcSaveChain.then(async () => {
    const ok = await saveSource(payload, sid);
    if (!ok && state.sourcesCurrentId === sid) renderSourceForm();  // state 仍是上次成功结果，整体回滚
  }).catch(() => { if (state.sourcesCurrentId === sid) renderSourceForm(); });
  return srcSaveChain;
}

/** v0.21.24：新增态 POST /api/sources，编辑态 PUT /api/sources/:id；v0.22.15 起由 blur / seg 点击自动触发。 */
async function saveSource(payloadOverride, idOverride) {
  const payload = payloadOverride || await sourcePayload('src');
  if (!payload) return false;
  if (state.srcCreating) {
    const { data } = await api('/api/sources', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(payload),
    });
    if (!data || !data.ok) { setHint((data && data.error) || '添加曲源失败'); return false; }
    state.srcCreating = false;
    state.sources = data.sources || state.sources;
    state.sourcesCurrentId = (data.source && data.source.id) || '';
    setHintOk(data.duplicated ? '该目录已是曲源，未重复添加' : '来源已添加');
    renderSourcesList(); renderSourceForm();
    srcSavedSig = sourceFormSignature();
    if (state.activeTab === 'sources') loadSourceGroups();
    return true;
  }
  const sid = idOverride || state.sourcesCurrentId;
  if (!sid || sid === LOCAL_LIBRARY_ID) return false;
  const { data } = await api(`/api/sources/${encodeURIComponent(sid)}`, {
    method: 'PUT', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '保存来源失败'); return false; }
  state.sources = data.sources || state.sources;
  setHintOk('来源设置已自动保存');
  renderSourcesList();
  if (state.sourcesCurrentId === sid) { renderSourceForm(); srcSavedSig = sourceFormSignature(); }
  return true;
}

async function deleteSource() {
  // 内置「本地曲库」不可删除：按 id 先拦一道，find 不到真实记录再兜底。
  if (state.sourcesCurrentId === LOCAL_LIBRARY_ID) return false;
  const s = state.sources.find((x) => x.id === state.sourcesCurrentId);
  if (!s) return false;
  const L = sourceLabels();
  const yes = await showDialog({
    title: L.del,
    text: t('sources.delete_confirm', {
      name: s.name || s.path,
      _fallback: `确定删除「${s.name || s.path}」吗？只移除这条曲源记录，不会删除曲库或源目录里的任何文件。`,
    }),
    okText: L.del,
  });
  if (!yes) return false;
  const { data } = await api(`/api/sources/${encodeURIComponent(s.id)}`, { method: 'DELETE' });
  if (!data || !data.ok) { setHint((data && data.error) || '删除来源失败'); return false; }
  state.sources = data.sources || [];
  state.sourcesCurrentId = '';
  setHintOk('来源已删除');
  renderSourcesList();
  renderSourceForm();
  if (state.activeTab === 'sources') loadSourceGroups();
  return true;
}

/** 按来源导入：网易云来源在后端强制复制（只加不删），普通来源按所选方式。
 *  v0.12.11：可显式传 id（串行更新复用）；opts.silent 表示由汇总条统一反馈。
 *  返回 { ok, imported, skipped, pending, held, failed } 供串行更新累计。 */
async function importSource(id, opts) {
  const sid = id || state.sourcesCurrentId;
  // 内置「本地曲库」不是上游目录，不能按曲源导入（避免曲库复制到自身）。
  if (sid === LOCAL_LIBRARY_ID) return { ok: false };
  // v0.24.3：拖入收纳只能经拖放入口导入，不参与按曲源更新（含「全部更新」串行调用）。
  if (isDropSource(sid)) return { ok: false };
  const s = state.sources.find((x) => x.id === sid);
  if (!s) return { ok: false };
  if (!s.enabled) {
    if (!opts || !opts.silent) setHint('该曲源已停用，请先启用并保存');
    return { ok: false };
  }
  state.sourceStatus[s.id] = 'running';
  renderSourcesList(); renderSourceForm();
  showProgressPanel(`曲源：${s.name || s.path}`);
  startProgressPolling();
  const { data } = await api(`/api/sources/${encodeURIComponent(s.id)}/import`, { method: 'POST' });
  // v0.24.11：await 收口完成再返回，供 updateAllEnabledSources 串行导入时避免下一曲源
  // 的 showProgressPanel() 清掉本轮刚排的完成态消失定时器（首页「刷新」多曲源竞态修复）。
  await finishProgressTask();
  state.sourceStatus[s.id] = (data && data.ok) ? 'done' : 'error';
  renderSourcesList(); renderSourceForm();
  if (!data || !data.ok) {
    if (!opts || !opts.silent) setHint((data && data.error) || '曲源导入失败');
    return { ok: false };
  }
  if (!opts || !opts.silent) {
    // v0.16.2：单曲源导入也显示汇总反馈（串行更新由 updateAllEnabledSources 统一累计，不在此覆盖）
    state.sourceSummary = {
      done: 1, total: 1, imported: data.imported || 0, skipped: data.skipped || 0,
      filtered: data.filtered || 0, intra: data.intra_source_skipped || 0,
      upgraded: data.upgraded || 0, low: data.lower_quality_ignored || 0,
      blacklist: Number(data.blacklist_skipped) || 0,
      decided: Number(data.already_decided_skipped) || 0,
    };
    renderSourceSummary(true);
    setHintOk(`曲源导入完成：入库 ${data.imported}，跳过 ${data.skipped}，筛除 ${data.filtered || 0}，同源跳过 ${data.intra_source_skipped || 0}，升级 ${data.upgraded || 0}，低质忽略 ${data.lower_quality_ignored || 0}` +
      `${(data.encrypted_skipped ?? data.ncm_skipped) ? `（含 ${data.encrypted_skipped ?? data.ncm_skipped} 个加密文件，无对应转换工具）` : ''}${data.held ? `，重复挂起 ${data.held}` : ''}，失败 ${data.failed}` +
      blacklistSkippedSuffix(data, '；') + alreadyDecidedSuffix(data, '；'));
  }
  await refreshDuplicateBadge();
  if (data.held && (!opts || !opts.silent)) {
    // 与批量导入同口径：有挂起重复时直接弹对比窗，统一在 #duplicates-modal 决策。
    await openDuplicatesDialog();
  }
  reloadCurrentTracks();
  // 归属可能已修正（替换 / 新入库），曲源页分组按需重算。
  if (state.activeTab === 'sources') loadSourceGroups();
  return {
    ok: true,
    imported: Number(data.imported) || 0,
    skipped: Number(data.skipped) || 0,
    pending: Number(data.pending) || 0,
    held: Number(data.held) || 0,
    failed: Number(data.failed) || 0,
    blacklist_skipped: Number(data.blacklist_skipped) || 0,
    already_decided_skipped: Number(data.already_decided_skipped) || 0,
    blacklist_titles: Array.isArray(data.blacklist_titles) ? data.blacklist_titles : [],
  };
}

// ---------- v0.22.6：添加曲源恢复独立窗口（与详情表单 src-* 两套 id）----------
$('sources-add').addEventListener('click', openSourceAddModal);
$('sources-close') && $('sources-close').addEventListener('click', closeSourceAddModal);
$('add-src-cancel').addEventListener('click', closeSourceAddModal);
$('add-src-browse').addEventListener('click', () => pickSourceDir('add-src'));
// v0.22.14：加密曲库档切出需二次确认，确认通过后才改自身状态。
$('add-src-mode-options').addEventListener('click', async (e) => {
  const b = e.target.closest('.seg-btn[data-mode]');
  if (!b || b.disabled) return;
  if (!(await confirmSourceModeSwitch('add-src', b.dataset.mode))) return;
  setSourceMode('add-src', b.dataset.mode);
});
$('add-src-path').addEventListener('blur', async () => {
  const p = $('add-src-path').value.trim();
  if (!p) return;
  const probe = await probeSourceDir(p, true, 'add-src');
  if (probe) {
    syncProbedSourceMode('add-src', probe);
    if (!$('add-src-name').value.trim()) $('add-src-name').value = probe.suggested_name || '';
  }
});
$('add-src-save').addEventListener('click', saveAddSource);

$('src-browse').addEventListener('click', async () => { await pickSourceDir('src'); queueSourceSave(); });
$('src-mode-options').addEventListener('click', async (e) => {
  const b = e.target.closest('.seg-btn[data-mode]');
  if (!b || b.disabled) return;
  if (!(await confirmSourceModeSwitch('src', b.dataset.mode))) return;
  setSourceMode('src', b.dataset.mode);
  queueSourceSave();
});
$('src-name').addEventListener('blur', queueSourceSave);
$('src-path').addEventListener('blur', async () => {
  const p = $('src-path').value.trim();
  if (!p) return;
  await probeSourceDir(p, true, 'src');
  queueSourceSave();
});
// v0.22.15：删「保存设置」按钮，改 blur / seg 点击即存；删除仍是 DELETE 动作，不复用保存。
$('src-enabled-seg').addEventListener('click', async (e) => {
  const b = e.target.closest('.seg-btn[data-enabled]');
  if (!b || b.disabled) return;
  const prev = sourceEnabledValue();
  if (b.dataset.enabled === 'delete') {
    const done = await deleteSource();
    if (!done) setSourceEnabled(prev);
    return;
  }
  setSourceEnabled(b.dataset.enabled);
  queueSourceSave();
});
$('src-import').addEventListener('click', () => importSource());
$('ov-update-all').addEventListener('click', updateAllEnabledSources);
$('sv-refresh').addEventListener('click', loadSourceGroups);
$('sv-list').addEventListener('click', async (e) => {
  // v0.25.2：双击第二下不再重复 load+render，由原生 dblclick 播放。
  if (e.detail > 1) return;
  const li = e.target.closest('li[data-id]');
  if (!li || li.classList.contains('pl-empty')) return;
  // v0.25.4：已是当前分组 → 传 skipLoad 跳过曲目 GET+render；loadSourceTracks 的高亮/标题副作用照常。
  const p = loadSourceTracks(li.dataset.id, isCurrentGroup('sources', li.dataset.id));
  state.lastGroupSelect = { view: 'sources', key: String(li.dataset.id), promise: p };
  await p;
});
$('sv-list').addEventListener('dblclick', (e) => {
  const li = e.target.closest('li[data-id]');
  if (!li || li.classList.contains('pl-empty')) return;
  e.preventDefault();
  playGroupFromList('sources', li);
});
// ---------- 初始化向导（首次启动 / 曲库被移除）----------
// v1.3.0：第 3 步是通用「来源目录（可选）」；第 4 步转换工具改为条件步骤，
// 仅当所选曲库 / 来源目录探测到加密文件时才出现（wizNeedConverter）。
let wizStep = 1;
let wizNeedConverter = false;
state.wizSourceProbe = null;

function wizMaxStep() { return wizNeedConverter ? 4 : 3; }

function showInitWizard() {
  $('init-wizard').hidden = false;
  wizStep = 1;
  wizNeedConverter = false;
  state.wizSourceProbe = null;
  $('wiz-library-input').value = state.library_dir || '';
  // 预填曲库名称：与顶栏 / 设置输入框同口径（v1.2.16）。
  $('wiz-name-input').value = displayLibraryName();
  $('wiz-source-input').value = '';
  $('wiz-source-status').textContent = '';
  setSourceMode('wiz', 'copy');
  const converterReady = !!state.converter_ready;
  $('wiz-converter-status').textContent = converterReady ? '转换工具：已安装' : '转换工具：未安装';
  const convBtn = $('wiz-converter-install');
  if (convBtn) { convBtn.textContent = converterReady ? '重新安装' : '安装转换工具'; convBtn.disabled = false; }
  renderWizStep();
  notifyFirstFrameReady();  // v0.20.15：冗余兜底（幂等），主通知已在 boot 首绘后发出
}

function renderWizStep() {
  const max = wizMaxStep();
  document.querySelectorAll('.wizard-step').forEach((el) => {
    const n = Number(el.dataset.step);
    el.hidden = (n !== wizStep) || (n === 4 && !wizNeedConverter);
  });
  $('wiz-prev').hidden = (wizStep <= 1);
  // v0.21.24：底栏常驻上一步/下一步，最后一步「下一步」改「完成」；导入方式由第 3 步单选卡片决定。
  const atFinish = (wizStep >= max);
  $('wiz-next').textContent = atFinish ? '完成' : '下一步';
  $('wiz-next').dataset.tip = atFinish
    ? sourceModeValue('wiz') === 'move'
      ? '源文件移入曲库，原位置不再保留' : '保留源文件，只把副本加入曲库'
    : '';
  // 第 3 步（来源目录）与条件第 4 步（转换工具）都可选，可直接完成。
  $('wiz-skip').hidden = (wizStep < 3);
}

/** 只读探测曲库目录 + 来源目录：按加密文件后缀归类平台，目录名不作为判据。
 *  探测失败静默降级为「未检测到」，不阻塞向导；只在点击 / 离开输入框时触发，不轮询。 */
async function wizProbeForConverter() {
  const libraryPath = $('wiz-library-input').value.trim();
  const sourcePath = $('wiz-source-input').value.trim();
  const paths = [libraryPath, sourcePath].filter(Boolean);
  let hit = false;
  let sourceProbe = null;
  let probeData = null;
  for (const p of paths) {
    const { data } = await api('/api/sources/probe', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path: p }),
    });
    if (!data || !data.ok) continue;
    if (p === sourcePath && data.exists) sourceProbe = data;
    if (pluginEncryptedFound(data)) { hit = true; if (!probeData) probeData = data; }
  }
  if (sourceProbe) { state.wizSourceProbe = sourceProbe; probeData = sourceProbe; }
  wizNeedConverter = hit;
  const platformLabel = pluginPlatformLabel(probeData);
  const libraryLabel = pluginLibraryLabel(probeData);
  if (sourcePath && sourceProbe) {
    const found = pluginEncryptedFound(sourceProbe);
    syncProbedSourceMode('wiz', sourceProbe);
    $('wiz-source-status').textContent = found
      ? `检测到${platformLabel}加密文件：已切到「加密曲库」档，只加不删、强制复制（可手动改档）`
      : '未检测到加密文件，可按需选择复制导入或移动导入';
    if (sourceProbe.probe_truncated) $('wiz-source-status').textContent += '；探测为抽样统计';
  } else if (sourcePath) {
    $('wiz-source-status').textContent = '已选择：' + sourcePath;
  }
  $('wiz-converter-platform').textContent = libraryLabel;
  $('wiz-converter-hint').textContent = `检测到${libraryLabel}对应的加密文件，可安装对应转换工具；未安装时跳过并保留原件。`;
  $('wiz-converter-status').textContent = state.converter_ready ? '转换工具：已安装' : '转换工具：未安装';
  renderWizStep();
  return hit;
}

$('wiz-library-browse').addEventListener('click', async () => {
  const { data } = await api('/api/pick-library-directory', { method: 'POST' });
  if (data && data.ok && !data.canceled && data.path) {
    $('wiz-library-input').value = data.path;
    // 自动用目录名预填曲库名称（若用户尚未手动填写）。
    if (!$('wiz-name-input').value.trim()) {
      const parts = data.path.split(/[\\/]/);
      $('wiz-name-input').value = parts[parts.length - 1] || '';
    }
  }
});
$('wiz-source-browse').addEventListener('click', async () => {
  const { data } = await api('/api/pick-folder', { method: 'POST' });
  if (data && data.ok && !data.canceled && data.path) {
    $('wiz-source-input').value = data.path;
    await wizProbeForConverter();
  } else if (!data || !data.ok) {
    setHint((data && data.error) || '打开文件夹选择失败');
  }
});
$('wiz-source-input').addEventListener('blur', async () => {
  if ($('wiz-source-input').value.trim()) await wizProbeForConverter();
});
$('wiz-next').addEventListener('click', async () => {
  if (wizStep === 1 && !$('wiz-library-input').value.trim()) {
    setHint('请先指定曲库目录');
    return;
  }
  // 进入「来源目录」步骤前，先探测曲库目录本身是否含加密文件。
  if (wizStep === 2) await wizProbeForConverter();
  if (wizStep >= wizMaxStep()) { finishInit(); return; }
  wizStep++; renderWizStep();
});
$('wiz-prev').addEventListener('click', () => { if (wizStep > 1) { wizStep--; renderWizStep(); } });
$('wiz-skip').addEventListener('click', () => finishInit());
$('wiz-mode-options').addEventListener('click', async (e) => {
  const b = e.target.closest('.seg-btn[data-mode]');
  if (!b || b.disabled) return;
  if (!(await confirmSourceModeSwitch('wiz', b.dataset.mode))) return;
  setSourceMode('wiz', b.dataset.mode);
  const mode = sourceModeValue('wiz');
  $('wiz-source-status').textContent = mode === 'protected'
    ? '加密曲库按只加不删逻辑导入，加密文件强制复制、原件保留'
    : mode === 'move'
      ? '移动导入：普通音频移入曲库，加密文件仍复制留源'
      : '复制导入：保留源文件，只把副本加入曲库（可手动改档）';
  renderWizStep();
});

/** 向导第 4 步专用安装：直接调插件安装端点，只局部更新状态，不触发 refreshStatus
 *  （否则 library_configured=false 时会 showInitWizard 重置向导、清空已填来源）。 */
async function wizInstallConverter() {
  const btn = $('wiz-converter-install');
  const status = $('wiz-converter-status');
  btn.disabled = true;
  setHint('正在安装转换工具…');
  try {
    const { data } = await api('/api/plugins/install', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: 'ncm' }),
    });
    if (!data || !data.ok) { setHint((data && data.error) || '安装失败'); return; }
    if (data.canceled) { setHint('已取消安装'); return; }
    state.converter_ready = true;
    state.converter_tool = data.tool_path || state.converter_tool;
    status.textContent = '转换工具：已安装';
    btn.textContent = '重新安装';
    setHintOk('转换工具已安装');
  } catch (e) {
    setHint('安装失败：' + (e && e.message ? e.message : e));
  } finally {
    btn.disabled = false;
  }
}
$('wiz-converter-install').addEventListener('click', wizInstallConverter);

async function finishInit() {
  const path = $('wiz-library-input').value.trim();
  if (!path) { setHint('请先指定曲库目录'); return; }
  const scheme = document.querySelector('input[name="wiz-scheme"]:checked').value;
  const selectedMode = sourceModeValue('wiz');
  const protectedSource = selectedMode === 'protected';
  const mode = protectedSource ? 'copy' : selectedMode;
  const library_name = $('wiz-name-input').value.trim();
  setHint('初始化曲库中…');
  const r = await api('/api/library-directory', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path, file_scheme: scheme, library_name }),
  });
  if (!r.data || !r.data.ok) { setHint((r.data && r.data.error) || '初始化失败'); return; }
  state.library_dir = r.data.library_dir;
  state.library_name = r.data.library_name || library_name;
  // v0.21.32：向导的 auto_analyze 勾选框已删除——分析随「按曲风自动套用」派生，无需单独写偏好。
  // 插件化后向导不再指定转换工具路径；如需转换请到「设置 → 插件」安装。
  // 来源目录：统一走 /api/sources（后端自动检测加密平台 + 强制复制）。
  const sourcePath = $('wiz-source-input').value.trim();
  let createdSource = null;
  if (sourcePath) {
    const created = await api('/api/sources', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path: sourcePath, mode, protected_source: protectedSource, enabled: true }),
    });
    if (created.data && created.data.ok) {
      state.sources = created.data.sources || state.sources;
      createdSource = created.data.source || null;
      // 兼容旧端点 / CLI：受保护来源同时回填旧单值 [netease].library_dir（失败不阻塞初始化）。
      const isProtected = created.data.source && (created.data.source.protected_source ?? created.data.source.is_netease);
      if (isProtected) {
        const ne = await api('/api/netease/library-dir', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ path: sourcePath }),
        });
        if (ne.data && ne.data.ok) state.netease_library_dir = ne.data.library_dir || sourcePath;
      }
    } else {
      setHint((created.data && created.data.error) || '曲源目录写入失败，可稍后在「曲源」里添加');
    }
  }
  $('init-wizard').hidden = true;
  setHint('曲库已初始化，正在扫描…');
  await refreshStatus();
  // v0.19.6：向导结束即完成换库，同样重置库作用域状态并拉新库曲源。
  await resetLibraryScopedState();
  await refreshSourcesPage();
  const scan = await api('/api/scan', { method: 'POST' });
  let scanText = '';
  if (scan.data && scan.data.ok) {
    scanText = `（新增 ${scan.data.inserted}，更新 ${scan.data.updated}，移除 ${scan.data.removed}）`;
    maybeShowEncryptedOrganize(scan.data.encrypted_found || scan.data.ncm_found || [], true);
  }
  // v0.16.9：登记来源后必须真正导入一次，否则新曲库歌曲数为 0。
  let importText = '';
  if (createdSource && createdSource.id) {
    setHint('正在导入曲源目录…');
    const imported = await importSource(createdSource.id, { silent: true });
    if (imported && imported.ok) importText = `，来源导入 ${imported.imported} 首`;
  }
  setHintOk(`初始化完成：${state.library_dir}${scanText}${importText}`);
  reloadCurrentTracks();
}

// ---------- 插件管理（v1.8.5：ncm 自定义工具 + transcode FFmpeg 转码）----------
function pluginById(id) {
  return (state.plugins || []).find((p) => p.id === id) || null;
}
/** FFmpeg 转码插件是否就绪（决定导出窗口是否提供 M4A/OPUS/ALAC/WMA/AIFF）。 */
function transcodePluginReady() {
  const p = pluginById('transcode');
  return !!(p && p.ready);
}

/** 一行插件：左栏（名称/状态/描述）+ 右栏控件（两态 seg + 右侧文本/meta）。 */
function buildPluginRow(name, descContent, badgeText, badgeCls) {
  const item = document.createElement('div');
  item.className = 'plugin-item';
  const main = document.createElement('div');
  main.className = 'plugin-item-main';
  const head = document.createElement('div');
  head.className = 'plugin-item-head';
  const nm = document.createElement('span');
  nm.className = 'plugin-name';
  nm.textContent = name;
  head.append(nm);
  if (badgeText) {
    const badge = document.createElement('span');
    badge.className = 'plugin-badge ' + (badgeCls || 'muted');
    badge.textContent = badgeText;
    head.append(badge);
  }
  main.append(head);
  if (descContent) {
    const d = document.createElement('div');
    d.className = 'plugin-desc';
    if (typeof descContent === 'string') d.textContent = descContent;
    else d.append(descContent);
    main.append(d);
  }
  const ctrl = document.createElement('div');
  ctrl.className = 'plugin-item-ctrl';
  item.append(main, ctrl);
  return item;
}

/** v1.8.5：两态分段（启用 / 停用）；无插件时整体置灰不可选，不再提供删除档。 */
function buildStateSeg(id, installed, enabled) {
  const seg = document.createElement('div');
  seg.className = 'seg';
  seg.id = id === 'ncm' ? 'plugin-state-seg' : 'plugin-transcode-seg';
  seg.dataset.pluginId = id;
  seg.setAttribute('role', 'group');
  seg.setAttribute('aria-label', t('ui.plugins.s005', { _fallback: '插件状态' }));
  const indicator = document.createElement('span');
  indicator.className = 'seg-indicator';
  indicator.setAttribute('aria-hidden', 'true');
  seg.append(indicator);
  [['enable', '启用'], ['disable', '停用']].forEach(([act, fb]) => {
    const b = document.createElement('button');
    b.className = 'seg-btn';
    b.type = 'button';
    b.dataset.pluginAct = act;
    b.textContent = act === 'enable'
      ? t('ui.plugins.s006', { _fallback: fb })
      : t('ui.plugins.s007', { _fallback: fb });
    b.setAttribute('aria-pressed', 'false');
    seg.append(b);
  });
  syncPluginSeg(seg, installed, enabled);
  return seg;
}

function syncPluginSeg(seg, installed, enabled) {
  if (!seg) return;
  seg.classList.toggle('is-disabled', !installed);
  seg.setAttribute('aria-disabled', installed ? 'false' : 'true');
  const want = installed ? (enabled ? 'enable' : 'disable') : '';
  seg.querySelectorAll('.seg-btn').forEach((b) => {
    b.disabled = !installed;
    const on = !!want && b.dataset.pluginAct === want;
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', String(on));
  });
  if (installed && seg.isConnected) syncSegIndicator(seg);
}

/** FFmpeg 未配置时 seg/按钮右侧小字：· 下载：官方主页 · GitHub(按平台提示)。 */
function buildPluginLinks(container) {
  const prefix = document.createElement('span');
  prefix.className = 'plugin-side-prefix';
  prefix.textContent = t('ui.plugins.s026', { _fallback: '下载：' });
  container.append(prefix);
  const mk = (url, text) => {
    const a = document.createElement('a');
    a.className = 'plugin-link';
    a.href = url;
    a.target = '_blank';
    a.rel = 'noopener noreferrer';
    a.textContent = text;
    container.append(a);
  };
  mk('https://ffmpeg.org/download.html', t('ui.plugins.s018', { _fallback: '官方主页' }));
  container.append(document.createTextNode(' · '));
  mk('https://github.com/BtbN/FFmpeg-Builds/releases', t('ui.plugins.s019', { _fallback: 'GitHub' }));
  const isWin = /Win/i.test((navigator.platform || '') + ' ' + (navigator.userAgent || ''));
  container.append(document.createTextNode(isWin
    ? t('ui.plugins.s021', { _fallback: '(选win64)' })
    : t('ui.plugins.s022', { _fallback: '(选linux64)' })));
}

function pluginStatusOf(loading, p) {
  // v1.8.17：状态词走 t()，英文界面不再出现中文孤岛。
  if (loading) return { text: t('ui.plugins.s027', { _fallback: '检测中…' }), cls: 'muted' };
  if (!p || !p.installed) return { text: t('ui.plugins.s028', { _fallback: '未安装' }), cls: 'muted' };
  return p.enabled
    ? { text: t('ui.plugins.s030', { _fallback: '已启用' }), cls: 'ok' }
    : { text: t('ui.plugins.s029', { _fallback: '已停用' }), cls: 'warn' };
}

/** 未安装时的行内安装按钮：按行固定类型（ncm = 复制进 plugin/；transcode = 仅记录路径）。 */
function buildPluginInstallBtn(id, key) {
  const btn = document.createElement('button');
  btn.className = 'md-btn plugin-install-btn';
  btn.type = 'button';
  btn.id = 'plugin-' + key + '-install';
  btn.textContent = t('ui.plugins.s002', { _fallback: '安装插件' });
  btn.dataset.pluginInstall = id;
  return btn;
}

function buildPluginNcmRow(loading) {
  const p = loading ? null : pluginById('ncm');
  const installed = !!(p && p.installed);
  const enabled = !!(p && p.enabled);
  const st = pluginStatusOf(loading, p);
  const desc = installed && p && p.file_name ? p.file_name : '';
  const row = buildPluginRow(t('ui.plugins.s009', { _fallback: 'NCM插件' }), desc, st.text, st.cls);
  row.dataset.id = 'ncm';
  const ctrl = row.querySelector('.plugin-item-ctrl');
  // v1.8.7：未安装不显示 seg，显示安装按钮；已安装显示两态 seg。
  if (installed) ctrl.append(buildStateSeg('ncm', installed, enabled));
  else if (!loading) ctrl.append(buildPluginInstallBtn('ncm', 'ncm'));
  const side = document.createElement('span');
  side.className = 'plugin-side-text';
  side.textContent = t('ui.plugins.s011', { _fallback: '需自备 ncmdump 工具' });
  ctrl.append(side);
  return row;
}

function buildPluginTranscodeRow(loading) {
  const p = loading ? null : pluginById('transcode');
  const installed = !!(p && p.installed);
  const enabled = !!(p && p.enabled);
  const st = pluginStatusOf(loading, p);
  const row = buildPluginRow(t('ui.plugins.s010', { _fallback: '音频转码' }), null, st.text, st.cls);
  row.dataset.id = 'transcode';
  const main = row.querySelector('.plugin-item-main');
  const desc = document.createElement('div');
  desc.className = 'plugin-desc';
  if (installed && p && p.file_name) desc.textContent = p.file_name;
  else if (!loading) desc.textContent = t('ui.plugins.s020', { _fallback: '未检测到 FFmpeg\n（自动探测同目录 / PATH）' });
  if (desc.childNodes.length) main.append(desc);
  const ctrl = row.querySelector('.plugin-item-ctrl');
  if (installed) {
    ctrl.append(buildStateSeg('transcode', installed, enabled));
    const meta = document.createElement('div');
    meta.className = 'plugin-side-meta';
    const missing = (p && p.missing_encoders) || [];
    const enc = missing.length
      ? t('ui.plugins.s014', { list: missing.join(' / '), _fallback: '缺 ' + missing.join(' / ') })
      : t('ui.plugins.s013', { _fallback: '编码器齐全' });
    const l1 = document.createElement('div');
    l1.className = 'plugin-side-line';
    l1.textContent = (p.version ? 'v' + p.version + ' · ' : '') + enc;
    meta.append(l1);
    const pathRow = document.createElement('div');
    pathRow.className = 'plugin-path-row';
    const pathEl = document.createElement('span');
    pathEl.className = 'plugin-path';
    pathEl.textContent = t('ui.plugins.s015', { path: p.path || '', _fallback: '路径：' + (p.path || '') });
    pathEl.dataset.tip = p.path || '';
    pathRow.append(pathEl);
    meta.append(pathRow);
    ctrl.append(meta);
  } else if (!loading) {
    // v1.8.7：未配置不显示 seg，显示安装按钮（记录路径类型）；下载提示与外链在按钮右侧同一行。
    const install = buildPluginInstallBtn('transcode', 'transcode');
    const links = document.createElement('div');
    links.className = 'plugin-side-links';
    buildPluginLinks(links);
    ctrl.append(install, links);
  }
  return row;
}

/** 渲染插件页：loading 态先给反馈，检测完成后再显示真实列表。 */
function renderPluginsPage(opts) {
  const list = $('plugin-list');
  if (!list) return;
  const loading = !!(opts && opts.loading);
  list.classList.remove('plugin-empty');
  list.replaceChildren(buildPluginNcmRow(loading), buildPluginTranscodeRow(loading));
  // v1.8.5：节点挂载后再量实宽落指示块（构建期 detached 量得 width=0 会让高亮块不可见）。
  list.querySelectorAll('.seg').forEach(syncSegIndicator);
}

/** 重取插件列表。v0.21.30：先显示「检测中…」，有结果后再落到真实列表 / 空状态。 */
// v1.0.0：loading 是意图标记，每次都显示；只 guarding 数据写入，过期仍返回稳定值。
let pluginReq = 0;
async function refreshPluginsPage() {
  renderPluginsPage({ loading: true });
  const seq = ++pluginReq;
  const { data } = await api('/api/plugins');
  if (seq !== pluginReq) return Array.isArray(state.plugins) && state.plugins.length > 0;
  if (!data || !data.ok) { renderPluginsPage(); return false; }
  state.plugins = data.plugins || [];
  renderPluginsPage();
  return true;
}

/** 安装插件：v1.8.7 由行内安装按钮按固定类型触发（ncm 复制 / transcode 仅记路径）。 */
async function installPlugin(id) {
  const pid = id || 'auto';
  setHint('选择插件文件…');
  const { data } = await api('/api/plugins/install', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ id: pid }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || t('ui.plugins.s031', { _fallback: '安装失败' })); return; }
  if (data.canceled) { setHint(t('ui.plugins.s032', { _fallback: '已取消' })); return; }
  const installedId = data.id || (pid === 'auto' ? '' : pid);
  if (installedId === 'transcode') {
    setHintOk(t('ui.plugins.s024', {
      path: data.tool_path || '',
      _fallback: '已记录 FFmpeg 路径：' + (data.tool_path || '') + '（仅引用，不复制文件；移动或删除后请重新安装）',
    }));
  } else {
    setHintOk(t('ui.plugins.s033', {
      path: data.tool_path || '',
      _fallback: '自定义插件已安装：' + (data.tool_path || ''),
    }));
  }
  await refreshStatus();
  await refreshPluginsPage();
}

/** 打开插件目录：走本地 REST → 后端 explorer.exe 打开 plugin_dir()，与其它「浏览 / 定位」按钮同范式。 */
async function openPluginDir() {
  try {
    const { data } = await api('/api/plugins/open-dir', { method: 'POST' });
    if (data && data.ok) return;
    setHint((data && data.error) || t('ui.plugins.s034', { _fallback: '打开插件目录失败' }));
  } catch (e) {
    setHint(t('ui.plugins.s035', {
      err: e && e.message ? e.message : String(e),
      _fallback: '打开插件目录失败：' + (e && e.message ? e.message : e),
    }));
  }
}

/** v1.8.5：两态分段（启用 / 停用）——显式传目标态，点当前态不重复请求（幂等）。 */
async function setPluginEnabled(id, want) {
  const pid = id || 'ncm';
  const p = pluginById(pid);
  if (!p || !p.installed) return;
  if (p.enabled === want) return;
  const { data } = await api('/api/plugins/toggle', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ id: pid, enabled: want }),
  });
  if (!data || !data.ok) { setHint((data && data.error) || '操作失败'); return; }
  const isTranscode = pid === 'transcode';
  setHintOk(isTranscode
    ? (data.enabled ? 'FFmpeg 转码已开启' : 'FFmpeg 转码已关闭（路径保留）')
    : (data.enabled ? '自定义插件已开启' : '自定义插件已关闭（工具文件保留）'));
  await refreshStatus();
  await refreshPluginsPage();
}

const pluginListEl = $('plugin-list');
if (pluginListEl) pluginListEl.addEventListener('click', (ev) => {
  const tgt = ev.target;
  const link = tgt && tgt.closest ? tgt.closest('a.plugin-link') : null;
  if (link) { ev.preventDefault(); openExternal(link.href); return; }
  const pick = tgt && tgt.closest ? tgt.closest('[data-plugin-install]') : null;
  if (pick) { installPlugin(pick.dataset.pluginInstall); return; }
  const segBtn = tgt && tgt.closest ? tgt.closest('.seg-btn[data-plugin-act]') : null;
  if (!segBtn) return;
  const seg = segBtn.closest('.seg');
  if (!seg || seg.classList.contains('is-disabled') || segBtn.disabled) return;
  const pid = seg.dataset.pluginId || 'ncm';
  const act = segBtn.dataset.pluginAct;
  if (act === 'enable' || act === 'disable') setPluginEnabled(pid, act === 'enable');
});

$('plugin-open-dir').addEventListener('click', openPluginDir);
$('plugin-refresh').addEventListener('click', async () => {
  // v0.17.0：后端列表查询已真实重扫 plugin 目录并落盘；成功才提示，失败回显错误。
  const ok = await refreshPluginsPage();
  if (ok) setHintOk('插件列表已重新检测');
  else setHint('插件列表检测失败，请稍后重试');
});

// ---------- 文件结构方案切换（重排）----------
// v0.21.34：方案改 select 下拉 + change 触发统一确认弹窗（「应用并重排」按钮删除）；
// 用户取消则把下拉回滚到当前方案；重组中下拉禁用防重复触发。
async function applyScheme() {
  const sel = $('set-scheme-select');
  if (!sel) return;
  const target = sel.value;
  if (target === state.file_scheme) return;   // 未变化静默返回
  if (sel.disabled) { sel.value = state.file_scheme; return; }
  const okGo = await showDialog({
    title: '应用并重排曲库',
    text: '切换方案将按新结构整体移动 / 重命名曲库文件，目录结构将大幅变化。\n' +
      '重组中可暂停或结束（结束会整体回滚）。确定切换到该方案？',
    okText: '应用并重排',
  });
  if (!okGo) { sel.value = state.file_scheme; return; }
  sel.disabled = true;

  // v0.15.1：先弹进度面板并开始轮询，再发阻塞式重组请求；共用导入进度面板与暂停/结束按钮。
  showProgressPanel('曲库重组', 'reorg');
  startProgressPolling();
  setHint('正在按新方案重组曲库…');
  const { ok, data } = await api('/api/reorganize', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ scheme: target }),
  });
  sel.disabled = false;
  if (!ok || !data || !data.ok) {
    sel.value = state.file_scheme;
    finishProgressTask();
    setHint((data && data.error) || '重组失败');
    return;
  }
  if (data.cancelled) {
    sel.value = state.file_scheme;
    setHint('重组已结束，曲库已回滚到原结构');
  } else {
    state.file_scheme = target;
    setHintOk(`重组完成：已移动 ${data.moved} 个文件，清理 ${data.pruned || 0} 个空目录`);
    reloadCurrentTracks();
  }
  finishProgressTask();
}

// ================= 外观 / 主题 / 换肤 =================
// 主题方案以 **app 级配置文件 kqk-app.toml 的 [ui] 段为准**（与列宽同源），
// localStorage 只作为首屏即时缓存 + 自定义皮肤图片本体（base64，体积大，不写 TOML）。
// 每次改动防抖 POST /api/ui-prefs 落盘；启动时由 /api/status 读回并覆盖本地缓存。
// #37（用户拍板推翻 FR-29 的「勿复活」条目）：主题色恢复。
// --primary / --primary-dark 由「手动主题色」或「皮肤背景自动提取主色」写入 :root 行内；
// 未设置时 active 不注入，让 classic / modern 各自 CSS 的明暗默认色生效（两套布局 1:1 保留）。
// 配置里的 accent / skin_accent 是后端既有字段（含 #RRGGBB 校验），无需改 Rust。
const APPEARANCE_KEY = 'kqk_appearance';

// FR-29 数值范围（与 config.rs 的常量保持一致；前端先钳一次，后端再钳一次）。
// v0.20.13：默认 80 落在 4 档（100/80/60/40）上，与分段控件一致（原 82 非档位）。
const LYRICS_OPACITY_MIN = 40, LYRICS_OPACITY_MAX = 100, LYRICS_OPACITY_DEFAULT = 80;
const SKIN_BLUR_MIN = 0, SKIN_BLUR_MAX = 40, SKIN_BLUR_DEFAULT = 18;
// v0.20.16：毛玻璃改名「液态」；旧配置里的 glass 自动映射为 liquid（无感迁移）。
const VISUAL_THEMES = ['solid', 'liquid', 'scifi'];
const VISUAL_THEME_DEFAULT = 'scifi';
function normalizeVisual(v) { return v === 'glass' ? 'liquid' : v; }
// v1.2.8：窗口背景不透明度不再可调，--bg-alpha 由主题风格固定：回声/薄暮 100%（实底），泛音 60%（透桌面）。
function visualBgAlpha(v) { return normalizeVisual(v) === 'liquid' ? 60 : 100; }
function clampLyricsOpacity(v) {
  const n = Number(v);
  return isFinite(n) ? Math.min(LYRICS_OPACITY_MAX, Math.max(LYRICS_OPACITY_MIN, Math.round(n))) : LYRICS_OPACITY_DEFAULT;
}
function clampSkinBlur(v) {
  const n = Number(v);
  return isFinite(n) ? Math.min(SKIN_BLUR_MAX, Math.max(SKIN_BLUR_MIN, Math.round(n))) : SKIN_BLUR_DEFAULT;
}

// Radix 色阶与映射统一来自 radix.js（index.html 首屏脚本与 core.js 共用，禁止各自复制色表）。
const RADIX = window.Radix || null;
if (!RADIX) console.error('radix.js 未加载：主题色无法套用 Radix 色阶');
function radixAccent(hex, theme) {
  if (RADIX) return RADIX.accent(hex, theme);
  return { scale: 'blue', shade: 9, vars: { '--primary': '#0090ff', '--primary-dark': '#0588f0' },
    primary: '#0090ff', dark: '#0588f0' };
}

// v0.13.0：主题色预设改用 Radix UI Colors 3.0.0 官方 9 阶（实心色）。
// 选中任一色系后由 radixAccent() 套用该色系明/暗各 12 阶全套令牌。
// UI STYLE：hex 不再硬编码复制，统一取自 radix.js 色表 9 阶（单一事实源）。
// v0.15.5：色板按暖→冷重排；去掉纯灰 NEUTRAL，银灰 slate 改名「灰」，暖白 sand 色值不变。
// radix.js::map() 对精确 hex 命中色系，低饱和灰预设不会被近似规则误判为 gray。
// v0.21.25：删除独立「默认」圆点，蓝色即出厂默认（点击写空 accent，保留 CSS 默认蓝）。
// 旧配置里的 #0090ff 仍按默认蓝回显，不强制重写；侧栏恒中性，不随主色变化。
const ACCENT_PRESETS = [
  { name: '暖棕', hex: RADIX.SCALES.tomato.light[8], scale: 'tomato' },
  { name: '暖白', hex: RADIX.SCALES.sand.light[8], scale: 'sand' },
  { name: '绿', hex: RADIX.SCALES.green.light[8], scale: 'green' },
  { name: '青', hex: RADIX.SCALES.cyan.light[8], scale: 'cyan' },
  { name: '蓝', hex: RADIX.SCALES.blue.light[8], scale: 'blue', default: true },
  { name: '紫', hex: RADIX.SCALES.violet.light[8], scale: 'violet' },
];

// 预设皮肤：CSS 渐变（背景素材，非控件色，保留视觉）；预置主题色取自 Radix 色表 9 阶。
const SKIN_PRESETS = [
  { id: 'aurora', name: '极光', gradient: 'linear-gradient(135deg,#0f2027,#203a43,#2c5364)', accent: RADIX.SCALES.cyan.light[8] },
  { id: 'sakura', name: '樱粉', gradient: 'linear-gradient(135deg,#ffecd2,#fcb69f)', accent: RADIX.SCALES.tomato.light[8] },
  { id: 'mint', name: '薄荷', gradient: 'linear-gradient(135deg,#a1ffce,#faffd1)', accent: RADIX.SCALES.green.light[8] },
  { id: 'purple', name: '紫霞', gradient: 'linear-gradient(135deg,#667eea,#764ba2)', accent: RADIX.SCALES.violet.light[8] },
  { id: 'ocean', name: '深海', gradient: 'linear-gradient(135deg,#2193b0,#6dd5ed)', accent: RADIX.SCALES.blue.light[8] },
];

// 顶栏主题切换图标（SVG，避免依赖图片资源）。
const SUN_SVG = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>';
const MOON_SVG = '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>';

// 系统明暗偏好查询（跟随系统模式的数据源）。
const SYSTEM_DARK_QUERY = '(prefers-color-scheme: dark)';
function systemDark() {
  return typeof window.matchMedia === 'function' && window.matchMedia(SYSTEM_DARK_QUERY).matches;
}
/** 把设置值（light/dark/system）解析为实际渲染用的明暗主题。 */
function resolveTheme(mode) {
  if (mode === 'system') return systemDark() ? 'dark' : 'light';
  return mode === 'dark' ? 'dark' : 'light';
}

function defaultAppearance() {
  // 默认不注入行内强调色，由 modern.css 提供 Radix blue 出厂色；用户自选色仍按配置恢复。
  return {
    theme: 'light',
    accent: '',
    lyricsOpacity: LYRICS_OPACITY_DEFAULT,
    skinBlur: SKIN_BLUR_DEFAULT,
    visualTheme: VISUAL_THEME_DEFAULT,
    skin: { enabled: false, type: null, src: null, gradient: null, name: null, accent: null },
  };
}
function loadAppearance() {
  try {
    const raw = localStorage.getItem(APPEARANCE_KEY);
    if (!raw) return defaultAppearance();
    const a = Object.assign(defaultAppearance(), JSON.parse(raw));
    if (!a.skin) a.skin = defaultAppearance().skin;
    return a;
  } catch (e) { return defaultAppearance(); }
}

// 用户本次会话是否手动改过外观：改过之后不再被后续 /api/status 刷新覆盖（本地即最新）。
let appearanceTouched = false;

// 只写本地缓存（不落盘、不标脏）：供「从配置还原」使用，避免产生回环 POST。
function writeAppearanceLocal(a) {
  try { localStorage.setItem(APPEARANCE_KEY, JSON.stringify(a)); } catch (e) { /* 容量超限忽略 */ }
}

// 外观对象 → 配置字段。自定义图片的 data URL 不参与，只留可复现方案的轻量信息。
function appearanceToConfig(a) {
  const s = a.skin || defaultAppearance().skin;
  const preset = (s.enabled && s.type === 'preset')
    ? SKIN_PRESETS.find((p) => p.gradient === s.gradient)
    : null;
  const type = s.enabled ? (s.type === 'custom' ? 'custom' : (preset ? 'preset' : '')) : '';
  return {
    theme: ['light', 'system', 'dark'].includes(a.theme) ? a.theme : 'system',
    accent: a.accent || '',
    skin_type: type,
    skin_preset: (type === 'preset' && preset) ? preset.id : '',
    // #37：皮肤激活时把自动提取的主色落盘，重启后首屏脚本可提前预设，无需重新解码图片。
    skin_accent: (s.enabled && s.accent) ? s.accent : '',
    // 后端 appearance 段是部分更新语义，两个可调数值随外观一起落盘。
    lyrics_opacity: clampLyricsOpacity(a.lyricsOpacity),
    skin_blur: clampSkinBlur(a.skinBlur),
    // v0.20.8：主题风格（v1.2.8 起窗口背景不透明度由风格固定，不再落盘）。
    visual_theme: VISUAL_THEMES.includes(normalizeVisual(a.visualTheme)) ? normalizeVisual(a.visualTheme) : VISUAL_THEME_DEFAULT,
  };
}

// 配置字段 → 外观对象。自定义皮肤图片本体从本地缓存找回；找不到则优雅退化为「无皮肤」。
function appearanceFromConfig(cfg) {
  const base = defaultAppearance();
  if (!cfg || typeof cfg !== 'object') return base;
  const local = loadAppearance();
  const theme = ['light', 'system', 'dark'].includes(cfg.theme) ? cfg.theme : 'system';
  const preset = SKIN_PRESETS.find((p) => p.id === cfg.skin_preset);
  let skin = Object.assign({}, base.skin);
  if (cfg.skin_type === 'preset' && preset) {
    skin = {
      enabled: true, type: 'preset', gradient: preset.gradient,
      accent: cfg.skin_accent || preset.accent, name: preset.name, src: null,
    };
  } else if (cfg.skin_type === 'custom' && local.skin && local.skin.type === 'custom' && local.skin.src) {
    skin = Object.assign({}, local.skin, {
      enabled: true, accent: cfg.skin_accent || local.skin.accent || null,
    });
  }
  // 旧版 localStorage 里的驼峰键名也兼容；配置注入用下划线键名。
  return {
    theme,
    accent: cfg.accent || null,
    lyricsOpacity: clampLyricsOpacity(cfg.lyrics_opacity === undefined ? local.lyricsOpacity : cfg.lyrics_opacity),
    skinBlur: clampSkinBlur(cfg.skin_blur === undefined ? local.skinBlur : cfg.skin_blur),
    visualTheme: VISUAL_THEMES.includes(normalizeVisual(cfg.visual_theme)) ? normalizeVisual(cfg.visual_theme)
      : (VISUAL_THEMES.includes(normalizeVisual(local.visualTheme)) ? normalizeVisual(local.visualTheme) : VISUAL_THEME_DEFAULT),
    skin,
  };
}

// 防抖：自定义取色器 / 色板连续触发时合并成一次落盘，避免刷屏写配置文件。
let appearanceSaveTimer = 0;
function persistAppearanceToConfig(a) {
  clearTimeout(appearanceSaveTimer);
  appearanceSaveTimer = setTimeout(() => {
    api('/api/ui-prefs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ appearance: appearanceToConfig(a) }),
    });
  }, 200);
}

function saveAppearance(a) {
  writeAppearanceLocal(a);
  appearanceTouched = true;
  persistAppearanceToConfig(a);
}

// 启动 / 刷新状态时与配置文件对齐：
//   saved=true  → 配置为准，覆盖本地缓存后重新应用；
//   saved=false → 旧版本从未写外观，把 localStorage 里的老偏好一次性迁移进配置（不反向覆盖）。
function syncAppearanceFromStatus(cfg) {
  // 布局：即使外观尚未「被用户触碰」也照常应用（boot 时已按注入值预设，这里与状态对齐）。
  if (cfg && cfg.layout_skin) applyLayoutSkin(cfg.layout_skin, false);
  if (!cfg || appearanceTouched) return;
  if (cfg.saved) {
    writeAppearanceLocal(appearanceFromConfig(cfg));
    applyAppearance();
    renderAppearanceUI();
  } else {
    persistAppearanceToConfig(loadAppearance());
  }
}

/** 只接受 #RRGGBB（与后端 is_hex_color 同口径），避免脏数据写进 CSS 变量。 */
function isAccentHex(v) { return typeof v === 'string' && /^#[0-9a-fA-F]{6}$/.test(v); }

// ---------- 原生窗口标题栏颜色同步 ----------
// WebView 内容里的 .topbar 用 --primary 渐变着色，而窗口标题栏由 Windows DWM 绘制。
// #37：每次外观变化都上报当前生效的 --primary（主题色），保持同色。
// CLI serve / 浏览器预览下没有原生窗口，请求失败静默忽略。
function syncNativeTitlebar(hex, effective) {
  try {
    fetch('/api/appearance/titlebar', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ color: hex, dark: effective === 'dark' }),
    }).catch(() => {});
  } catch (e) { /* 非 GUI 环境忽略 */ }
}

// ---------- v0.20.8：窗口系统材质（运行期切换，无需重启）----------
// 窗口创建时已固定 transparent(true)；这里只切 effects：
//   liquid → Acrylic（Win10/11）+ Blur 兜底（按平台取第一个受支持的）
//   solid / scifi → setEffects(null) 清除效果，CSS 铺满底色（实心可控透明 / 科幻不透）
// 走 Tauri IPC plugin:window|set_effects（权限见 capabilities/window-effects.json）。
// CLI serve / 浏览器预览无 __TAURI_INTERNALS__ → 静默跳过，纯 CSS 表现仍完整。
let lastWindowEffectTheme = null;
function applyWindowEffects(visual) {
  if (visual === lastWindowEffectTheme) return windowEffectsReady;
  lastWindowEffectTheme = visual;
  let invoke = null;
  try {
    const t = window.__TAURI__;
    if (t && t.core && typeof t.core.invoke === 'function') invoke = t.core.invoke;
    else if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function') {
      invoke = window.__TAURI_INTERNALS__.invoke;
    }
  } catch (e) { /* 非 GUI 环境忽略 */ }
  if (!invoke) {
    windowEffectsReady = Promise.resolve();
    return windowEffectsReady;
  }
  let payload = null;
  if (visual === 'liquid') {
    payload = { effects: ['acrylic', 'blur'] };
  }
  try {
    const p = invoke('plugin:window|set_effects', payload);
    // v0.20.15：把 IPC promise 暴露给首帧通知，避免 Acrylic 生效前先显示未模糊透窗。
    windowEffectsReady = (p && typeof p.then === 'function')
      ? Promise.resolve(p).catch(() => { /* 平台不支持时静默降级为 CSS 表现 */ })
      : Promise.resolve();
  } catch (e) {
    windowEffectsReady = Promise.resolve();
  }
  return windowEffectsReady;
}

// ---------- 应用外观 ----------
function applyAppearance() {
  const a = loadAppearance();
  const root = document.documentElement;
  const eff = resolveTheme(a.theme);
  root.setAttribute('data-theme', eff);
  root.setAttribute('data-theme-mode', a.theme); // 保留设置值，便于诊断与后续样式扩展

  // 强调色经 Radix 映射后成套写入；皮肤背景已删（v0.20.8），只认手动配色。
  // 空则清掉行内覆盖，让 modern.css 的 Radix blue 默认色生效。
  const accent = a.accent || '';
  const radixTokens = ['--primary', '--primary-dark', '--primary-text', '--primary-strong-text',
    '--primary-subtle', '--primary-border', '--primary-glow'];
  for (let i = 1; i <= 12; i++) radixTokens.push('--radix-' + i);
  if (isAccentHex(accent)) {
    const radix = radixAccent(accent, eff);
    Object.keys(radix.vars).forEach((k) => root.style.setProperty(k, radix.vars[k]));
    root.style.setProperty('--primary', radix.primary);
    root.style.setProperty('--primary-dark', radix.dark);
    root.style.setProperty('--primary-text', radix.text);
    root.style.setProperty('--primary-strong-text', radix.strongText);
    root.style.setProperty('--primary-subtle', radix.subtle);
    root.style.setProperty('--primary-border', radix.border);
    root.style.setProperty('--primary-glow', radix.glow);
    root.setAttribute('data-radix-scale', radix.scale);
    root.classList.add('has-accent'); // rail / 侧栏染色 + 派生令牌开关（首屏脚本同步预设）
  } else {
    radixTokens.forEach((k) => root.style.removeProperty(k));
    root.removeAttribute('data-radix-scale');
    root.classList.remove('has-accent');
  }

  // 两个可调数值：applyAppearance() 是运行期唯一入口，首屏脚本只提前预设同值防闪烁。
  const lyrics = clampLyricsOpacity(a.lyricsOpacity);
  root.style.setProperty('--lyrics-alpha', lyrics + '%');

  // v1.2.8：主题风格（语义属性）+ 风格固定透明度（回声/薄暮 100% 实底；泛音 60% 透桌面 + Acrylic）。
  const visual = VISUAL_THEMES.includes(normalizeVisual(a.visualTheme)) ? normalizeVisual(a.visualTheme) : VISUAL_THEME_DEFAULT;
  root.setAttribute('data-visual-theme', visual);
  root.style.setProperty('--bg-alpha', visualBgAlpha(visual) + '%');
  applyWindowEffects(visual);

  // 顶栏图标：暗色时显示太阳（点一下回浅色），亮色时显示月亮。
  const btn = $('btn-theme');
  if (btn) {
    btn.innerHTML = eff === 'dark' ? SUN_SVG : MOON_SVG;
    btn.dataset.tip = a.theme === 'system' ? '切换明暗主题（当前：跟随系统）' : '切换明暗主题';
  }

  // 标题栏与顶栏同色：读当前计算出的 --primary（含各皮肤默认色），避免写死品牌蓝。
  const titleColor = getComputedStyle(root).getPropertyValue('--primary').trim() || '#0090ff';
  syncNativeTitlebar(titleColor, eff);
}

// #33：外观页分段控件换成与主题模式同款 .seg 后，回显统一走这里；
// applyLayoutSkin / renderAppearanceUI 等共用，避免只换 DOM 却漏掉选中态同步。
// dataKey 由调用方按 data-* 属性传入。
// v0.21.17：分段滑动指示块（.seg-indicator）位置同步——读当前 active 按钮相对 .seg 容器的
// offsetLeft / offsetWidth 写 CSS 变量；.seg 为 position:relative、按钮为 position:relative，
// 故 offsetLeft 即指示块 translateX 目标。指示块纯装饰（aria-hidden），不参与无障碍树。
function syncSegIndicator(g) {
  if (!g) return;
  const indicator = g.querySelector('.seg-indicator');
  const active = g.querySelector('.seg-btn.active');
  if (!indicator || !active) return;
  g.style.setProperty('--seg-x', active.offsetLeft + 'px');
  g.style.setProperty('--seg-w', active.offsetWidth + 'px');
}
function syncAllSegIndicators() {
  document.querySelectorAll('.seg').forEach(syncSegIndicator);
}

// v0.21.17：导航滑动指示竖条位置同步——读当前 active tab 相对导航容器的 offsetTop/offsetHeight。
// 主导航与设置导航各一处，--tab-y / --tab-h 供 CSS translateY 与高度使用。
// 不升版打磨：主导航传 fallbackSel='#nav-browse-head'。当最后点的是分组头（state.navIndicatorTarget），
// 或 active 落在折叠组内（hidden，offsetTop=0 会跳顶）时，竖条改落分组头——点谁竖条去谁。
function syncNavIndicator(navSel, indicatorSel, tabSel, fallbackSel) {
  const nav = $(navSel);
  if (!nav) return;
  const indicator = nav.querySelector(indicatorSel);
  const active = nav.querySelector(tabSel + '.active');
  if (!indicator || !active) return;
  let target = active;
  if (fallbackSel && (state.navIndicatorTarget === 'browse-head' || active.hidden)) {
    const fb = nav.querySelector(fallbackSel);
    if (fb) target = fb;
  }
  nav.style.setProperty('--tab-y', target.offsetTop + 'px');
  nav.style.setProperty('--tab-h', target.offsetHeight + 'px');
}
function syncMainNavIndicator() { syncNavIndicator('sidebar', '.tab-indicator', '.tab-btn', '#nav-browse-head'); }
function syncSettingsNavIndicator() {
  // v0.21.28：图标轨道无滑动指示条，保留空实现以兼容外部调用。
}

function syncSegGroup(groupId, dataKey, value) {
  const g = $(groupId);
  if (!g) return;
  g.querySelectorAll('.seg-btn').forEach((b) => {
    const on = b.dataset[dataKey] === value;
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', String(on));
  });
  syncSegIndicator(g);
}

// ---------- 渲染外观设置 UI ----------
function renderAppearanceUI() {
  if (!$('ap-visual-theme')) return;
  const a = loadAppearance();

  // 界面语言分段回显（权威源 [ui].language，由 /api/ui-prefs 读回）
  document.querySelectorAll('#ap-language-seg .seg-btn').forEach((b) => {
    const on = b.dataset.language === (state.uiLanguage || 'system');
    b.classList.toggle('active', on);
    b.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
  syncSegIndicator($('ap-language-seg'));
  // 主题模式分段控件（按设置值高亮，system 为中间项）
  document.querySelectorAll('#ap-theme-seg .seg-btn').forEach((b) => {
    b.classList.toggle('active', b.dataset.theme === a.theme);
  });
  // v0.20.8：主题风格分段回显（layoutSkin 按钮已删，恒 modern）。
  syncSegGroup('ap-visual-theme', 'visual', normalizeVisual(a.visualTheme));
  const hint = $('ap-theme-hint');
  if (hint) {
    hint.textContent = a.theme === 'system'
      ? `跟随系统：当前系统为${systemDark() ? '深色' : '浅色'}，系统主题变化会自动同步`
      : (a.theme === 'dark' ? '已固定为深色主题' : '已固定为浅色主题');
  }

  // #37：主题色色板（仅首次构建）+ 回显。皮肤激活时色板不高亮（主色由皮肤决定）。
  const sw = $('ap-accent-swatches');
  if (sw && !sw.children.length) {
    ACCENT_PRESETS.forEach((p) => {
      const el = document.createElement('button');
      el.className = 'swatch'; el.type = 'button'; el.dataset.tip = p.name;
      el.innerHTML = ICON.check; // v1.2.14：勾选改内联 SVG，不再用伪元素字符 ✓。
      el.style.background = p.hex;
      el.dataset.hex = p.hex;
      el.addEventListener('click', () => {
        const aa = loadAppearance();
        aa.accent = p.default ? '' : p.hex;
        saveAppearance(aa); applyAppearance(); renderAppearanceUI();
      });
      sw.appendChild(el);
    });
  }
  const curAccent = (a.accent || '').toLowerCase();
  // 蓝色即默认：空 accent 与旧配置 #0090ff 都高亮蓝色，不额外制造「默认」圆点。
  const isDefaultAccent = curAccent === '' || curAccent === '#0090ff';
  if (sw) sw.querySelectorAll('.swatch').forEach((el) => {
    const isBlue = el.dataset.hex.toLowerCase() === '#0090ff';
    el.classList.toggle('active', isDefaultAccent ? isBlue
      : curAccent === el.dataset.hex.toLowerCase());
  });
  const cc = $('ap-accent-custom');
  if (cc) cc.value = isAccentHex(a.accent) ? a.accent : '#0090ff';

  // v0.20.8：皮肤背景 UI 已删除，不再渲染缩略图与说明。

  // v0.20.13：歌词透明度 4 档分段，回显最近档位（配置值可能来自旧滑块非档位值）。
  const snapAlpha = (v) => [100, 80, 60, 40].reduce((best, x) =>
    Math.abs(x - v) < Math.abs(best - v) ? x : best, 100);
  syncSegGroup('ap-lyrics-opacity-seg', 'opacity', String(snapAlpha(clampLyricsOpacity(a.lyricsOpacity))));
  // 托盘互斥选择回显（隐藏 checkbox 保留原 state / 持久化链路）。
  const ctt = $('ap-close-to-tray'), mtt = $('ap-minimize-to-tray');
  if (ctt) ctt.checked = !!state.closeToTray;
  if (mtt) mtt.checked = !!state.minimizeToTray;
  syncTraySegs();
}

// ---------- 布局皮肤（v0.15.0 起唯一 modern）----------
// 首屏已固定加载 modern.css 并给 <html> 加 skin-modern；这里只保留状态对齐与持久化入口。
// 旧配置 layout_skin=classic 一律归一到 modern，皮肤层与底层背景皮肤（skin_type）正交。
let layoutSkin = 'modern';
// 「共 N 首」固定在列表筛选条右侧；刷新图标已移除，只挂载计数，勿依赖其存在导致计数错位。
function syncToolbarExtras() {
  const count = $('track-count');
  const bar = $('track-filter-bar');
  if (!count || !bar) return;
  const ua = $('filter-unavailable');
  // v1.6.5：「共 N 首」排在「仅看不可访问」左侧，避免条件显隐导致计数错位。
  if (ua && ua.parentNode === bar) bar.insertBefore(count, ua);
  else if (count.parentNode !== bar) bar.appendChild(count);
}

function applyLayoutSkin(name, persist) {
  // 单皮肤：忽略传入值，恒为 modern（兼容旧配置里残留的 classic）。
  // skin-modern 类由 index.html 首屏脚本固定加上，这里不再 add —— 否则会覆盖 demo 预览
  // 为测基础层收起条交互而临时移除的 class（base.css 保留原规则）。
  layoutSkin = 'modern';
  document.body.dataset.skin = 'modern';
  syncToolbarExtras();
  // 仅 modern（有 skin-modern 类）强制整页封面墙；demo 预览移除该类时不干预默认视图。
  if (document.documentElement.classList.contains('skin-modern')) setAlbumView('grid');
  applyPaneLayout();
  // v0.20.8：布局切换 UI 已删，恒 modern，不再持久化 layout_skin。
  void persist;
}

// v1.7.1：界面语言即时切换（不 reload、不退出设置）。
// 静态出口走 applyI18n()；动态出口（表头 / 空态 / 关于 / 托盘 / 媒体会话）集中在此重绘，
// 第二轮新增动态出口只需在此补一行，避免中文 / 英文残留孤岛。
function applyLocaleNow(language) {
  const boot = window.__KQK_BOOT_APPEARANCE__ || {};
  const loc = (window.KQK && typeof window.KQK.effectiveLocale === 'function')
    ? window.KQK.effectiveLocale(language, boot.system_locale || 'zh-CN')
    : (language === 'en' ? 'en' : 'zh-CN');
  if (window.KQK) window.KQK.LOCALE = loc;
  document.documentElement.setAttribute('data-locale', loc);
  document.documentElement.lang = loc;
  if (window.KQK && typeof window.KQK.applyI18n === 'function') window.KQK.applyI18n();
  renderAppearanceUI();
  renderColConfig();   // v1.7.3：设置页列配置清单与表头同步重绘
  syncMultiSelectUI(); // v1.7.2：多选胶囊与批量动作栏随 locale 重绘（静态 data-i18n 之外）
  renderTracks();
  renderPlaylists();
  renderTrash();
  // v1.8.17：补齐动态出口重绘——队列抽屉、插件页、导出弹窗（列头 / 格式选项 / 预检文案）与搜索联想下拉。
  renderQueueUI();
  if (Array.isArray(state.plugins) && state.plugins.length) renderPluginsPage();
  if (!$('export-modal').hidden && exportConfirmState && exportConfirmState.phase !== 'running') {
    syncExportTranscodeUi(exportConfirmState);
    renderExportConfirmTable();
  }
  if (!$('search-dropdown').hidden) {
    const sq = $('search') ? $('search').value.trim() : '';
    if (!sq) renderSearchHistoryDropdown();
    else refreshSearchSuggest(sq);
  }
  updateMediaSessionMetadata();
  loadAbout();       // GET /api/about → 关于页名称/描述 + document.title
  notifyTrayState(); // POST /api/tray/state → 后端按 [ui].language 同步托盘菜单
  // v1.7.2：原生窗口标题即时同步（白名单 locale-zh-CN / locale-en，非 reload）。
  api('/api/window/control', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action: 'locale-' + loc }),
  }).catch(() => {});
}

// ---------- 绑定外观事件（仅一次） ----------
function initAppearanceEvents() {
  // v1.7.1 b 级首轮修正：界面语言 seg（中文 / 系统 / English）写 [ui].language 后原位即时生效，
  // 不再 location.reload() 退出设置；失败按 state.uiLanguage 权威回滚。
  const langSeg = $('ap-language-seg');
  if (langSeg) langSeg.addEventListener('click', async (e) => {
    const b = e.target.closest('.seg-btn');
    if (!b || !langSeg.contains(b)) return;
    const val = b.dataset.language;
    if (!['zh-CN', 'system', 'en'].includes(val) || val === state.uiLanguage) return;
    const prev = state.uiLanguage;
    state.uiLanguage = val; // 先落视觉，失败即被下方回滚覆盖
    renderAppearanceUI();
    const r = await api('/api/ui-prefs', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ language: val }),
    }).catch(() => ({ data: null }));
    if (r.data && r.data.ok) {
      applyLocaleNow(val);
    } else {
      state.uiLanguage = prev;
      renderAppearanceUI();
      setHint(t('hint.save_failed', { _fallback: '保存语言设置失败' }));
    }
  });
  document.querySelectorAll('#ap-theme-seg .seg-btn').forEach((b) => {
    b.addEventListener('click', () => {
      const a = loadAppearance();
      a.theme = b.dataset.theme;
      saveAppearance(a); applyAppearance(); renderAppearanceUI();
    });
  });
  // #37：自定义取色器（皮肤派生已删，走与色板相同的保存链路）。
  const accentCustom = $('ap-accent-custom');
  if (accentCustom) accentCustom.addEventListener('input', (e) => {
    const a = loadAppearance();
    a.accent = e.target.value;
    saveAppearance(a); applyAppearance(); renderAppearanceUI();
  });
  // v0.20.13：歌词透明度 4 档分段（100/80/60/40）。点按一次写一次，
  // 无高频 input，彻底规避透明窗口下拖动重绘卡顿；回显走 renderAppearanceUI。
  const bindAlphaSeg = (segId, dataKey, field, clamp) => {
    const seg = $(segId);
    if (!seg) return;
    seg.addEventListener('click', (e) => {
      const b = e.target.closest('.seg-btn');
      if (!b || !seg.contains(b)) return;
      const a = loadAppearance();
      a[field] = clamp(b.dataset[dataKey]);
      saveAppearance(a);
      applyAppearance();
      renderAppearanceUI();
    });
  };
  bindAlphaSeg('ap-lyrics-opacity-seg', 'opacity', 'lyricsOpacity', clampLyricsOpacity);

  // v0.20.8：主题风格分段按钮（布局按钮已删，恒 modern）。
  const visualSeg = $('ap-visual-theme');
  if (visualSeg) visualSeg.addEventListener('click', (e) => {
    const b = e.target.closest('.seg-btn');
    if (b && visualSeg.contains(b)) {
      const a = loadAppearance();
      a.visualTheme = b.dataset.visual;
      saveAppearance(a); applyAppearance(); renderAppearanceUI();
    }
  });
  // 交互增强 b 级：托盘开关（关闭→托盘 / 最小化→托盘）。
  const ctt = $('ap-close-to-tray');
  if (ctt) ctt.addEventListener('change', () => {
    state.closeToTray = ctt.checked;
    savePanePrefs({ close_to_tray: ctt.checked });
  });
  const mtt = $('ap-minimize-to-tray');
  if (mtt) mtt.addEventListener('change', () => {
    state.minimizeToTray = mtt.checked;
    savePanePrefs({ minimize_to_tray: mtt.checked });
  });
  const cSeg = $('ap-close-action-seg');
  if (cSeg) cSeg.addEventListener('click', (e) => {
    const b = e.target.closest('.seg-btn'); if (!b) return;
    const box = $('ap-close-to-tray');
    if (box) { box.checked = b.dataset.closeAction === 'tray'; box.dispatchEvent(new Event('change')); }
    syncTraySegs();
  });
  const mSeg = $('ap-minimize-action-seg');
  if (mSeg) mSeg.addEventListener('click', (e) => {
    const b = e.target.closest('.seg-btn'); if (!b) return;
    const box = $('ap-minimize-to-tray');
    if (box) { box.checked = b.dataset.minAction === 'tray'; box.dispatchEvent(new Event('change')); }
    syncTraySegs();
  });

  const themeBtn = $('btn-theme');
  if (themeBtn) themeBtn.addEventListener('click', () => {
    const a = loadAppearance();
    // 跟随系统时一键切到与当前系统相反的显式主题；已固定时浅/暗互切。
    a.theme = a.theme === 'system'
      ? (systemDark() ? 'light' : 'dark')
      : (a.theme === 'dark' ? 'light' : 'dark');
    saveAppearance(a); applyAppearance(); renderAppearanceUI();
  });

  // 系统明暗偏好变化时，仅在「跟随系统」模式下重新解析并应用（含原生标题栏同步）。
  if (typeof window.matchMedia === 'function') {
    const mq = window.matchMedia(SYSTEM_DARK_QUERY);
    const onSystemThemeChange = () => {
      if (loadAppearance().theme !== 'system') return;
      applyAppearance();
      renderAppearanceUI();
    };
    if (typeof mq.addEventListener === 'function') mq.addEventListener('change', onSystemThemeChange);
    else if (typeof mq.addListener === 'function') mq.addListener(onSystemThemeChange); // 旧 WebView2 兜底
  }
}

// ---------- FR-24：侧栏宽度 / 收缩 / 音量 / 双击整组播放 ----------
const PANE_WIDTH_LIMITS = {
  sidebar: { min: 96, max: 320, fallback: 144 },
  group: { min: 160, max: 480, fallback: 230 },
};
function clampPaneWidth(v, which) {
  const L = PANE_WIDTH_LIMITS[which];
  return (isFinite(v) && v >= L.min && v <= L.max) ? Math.round(v) : L.fallback;
}
// 每栏唯一的贯穿全高细条：一级栏与二级栏统一用左右箭头。
// 细条相对所属栏绝对定位、贴固定间隙 → 折叠前后水平位置不变。
// 同时按当前展开 / 收起态写入即时悬浮提示（CSS ::after 读 data-tip）与读屏标签。
function setPaneTip(el, text) {
  if (!el) return;
  el.setAttribute('data-tip', text);
  el.setAttribute('aria-label', text);
}
function updatePaneHandleArrows() {
  const sh = $('handle-sidebar');
  if (sh) {
    sh.innerHTML = paneCollapsed('sidebar') ? ICON.chevronRight : ICON.chevronLeft;
    sh.dataset.dir = paneCollapsed('sidebar') ? 'right' : 'left';
    setPaneTip(sh, paneCollapsed('sidebar') ? '展开一级菜单' : '收起一级菜单');
  }
  document.querySelectorAll('.pane-handle.group-handle').forEach((b) => {
    b.innerHTML = paneCollapsed('group') ? ICON.chevronRight : ICON.chevronLeft;
    b.dataset.dir = paneCollapsed('group') ? 'right' : 'left';
    setPaneTip(b, paneCollapsed('group') ? '展开二级列表' : '收起二级列表');
  });
}
// 统一把内存状态投射到 DOM：宽度用 CSS 变量（body class 决定收起态），按钮常驻可展开。
// v0.15.0：唯一 modern 布局隐藏全部伸缩条，恒展开（state / 持久化字段保留不动，仅为兼容旧配置）。
// 按 <html> 的 skin-modern 类判断：产品单皮肤下恒有该类 → 恒展开；demo 预览移除该类可回归
// 基础样式层的收起条交互（base.css 保留原规则，仅供历史几何断言测试）。
function paneCollapsed(which) {
  if (document.documentElement.classList.contains('skin-modern')) return false;
  if (which === 'sidebar') return !!state.sidebarCollapsed;
  return !!state.groupCollapsed;
}
function applyPaneLayout() {
  document.documentElement.style.setProperty('--sidebar-w', state.sidebarWidth + 'px');
  document.documentElement.style.setProperty('--group-w', state.groupWidth + 'px');
  document.body.classList.toggle('sidebar-collapsed', paneCollapsed('sidebar'));
  document.body.classList.toggle('group-collapsed', paneCollapsed('group'));
  updatePaneHandleArrows();
}
// v0.16.18：非 UI 偏好已从 [ui] 拆出，按 patch 键路由到专用端点；真 UI 仍走 /api/ui-prefs。
const PLAYBACK_PREF_KEYS = new Set(['auto_play_on_start', 'auto_playlist_count', 'volume', 'muted', 'eq', 'play_mode']);
const WINDOW_PREF_KEYS = new Set(['close_to_tray', 'minimize_to_tray']);
function postPrefs(path, patch) {
  return api(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  }).then(({ data }) => {
    if (!data || !data.ok) setHint((data && data.error) || '保存偏好失败');
  }).catch(() => {});
}
function savePanePrefs(patch) {
  const ui = {}, playback = {}, window = {};
  Object.entries(patch).forEach(([k, v]) => {
    if (PLAYBACK_PREF_KEYS.has(k)) playback[k] = v;
    else if (WINDOW_PREF_KEYS.has(k)) window[k] = v;
    else ui[k] = v;
  });
  const calls = [];
  if (Object.keys(playback).length) calls.push(postPrefs('/api/playback-prefs', playback));
  if (Object.keys(window).length) calls.push(postPrefs('/api/window-prefs', window));
  if (Object.keys(ui).length) calls.push(postPrefs('/api/ui-prefs', ui));
  return Promise.all(calls);
}
function togglePane(which) {
  if (which === 'sidebar') state.sidebarCollapsed = !state.sidebarCollapsed;
  else if (which === 'group') state.groupCollapsed = !state.groupCollapsed;
  else return;
  applyPaneLayout();
  savePanePrefs(which === 'sidebar'
    ? { sidebar_collapsed: state.sidebarCollapsed }
    : { group_collapsed: state.groupCollapsed });
}
function setupPaneResize() {
  document.querySelectorAll('.pane-resizer').forEach((handle) => {
    handle.addEventListener('mousedown', (e) => {
      const which = handle.dataset.resize;
      const L = PANE_WIDTH_LIMITS[which];
      if (!L) return;
      const startX = e.clientX;
      const startW = which === 'sidebar' ? state.sidebarWidth : state.groupWidth;
      e.preventDefault();
      document.body.classList.add('pane-resizing');
      const cssVar = which === 'sidebar' ? '--sidebar-w' : '--group-w';
      const onMove = (ev) => {
        const w = Math.min(L.max, Math.max(L.min, startW + (ev.clientX - startX)));
        if (which === 'sidebar') state.sidebarWidth = w; else state.groupWidth = w;
        document.documentElement.style.setProperty(cssVar, Math.round(w) + 'px');
      };
      const onUp = () => {
        document.removeEventListener('mousemove', onMove);
        document.removeEventListener('mouseup', onUp);
        document.body.classList.remove('pane-resizing');
        const w = Math.round(which === 'sidebar' ? state.sidebarWidth : state.groupWidth);
        savePanePrefs(which === 'sidebar' ? { sidebar_width: w } : { group_width: w });
      };
      document.addEventListener('mousemove', onMove);
      document.addEventListener('mouseup', onUp);
    });
  });
  document.querySelectorAll('[data-toggle], [data-collapse]').forEach((b) => {
    b.addEventListener('click', (e) => {
      e.stopPropagation(); // 细条是贴在栏间间隙上的独立控件，点击不得触发该栏其它项的选中 / 切页
      togglePane(b.dataset.toggle || b.dataset.collapse);
    });
  });
}
// 音量：直接读写 audio.volume / audio.muted，持久化在 app 级 [ui]（不放 playstate.json）。
function applyVolume() {
  const v = Math.min(100, Math.max(0, Number(state.volume) || 0));
  audio.volume = v / 100;
  audio.muted = !!state.muted;
  const slider = $('volume');
  if (slider) slider.value = String(v);
  const btn = $('btn-mute');
  if (btn) {
    setMuteIcon(state.muted || v === 0);
    btn.classList.toggle('is-active', !!state.muted);
  }
}
function setupVolume() {
  const slider = $('volume');
  if (slider) {
    // 拖动过程中防抖写盘：避免每个 input 事件都就地重写一次 kqk-app.toml。
    let volTimer = null;
    slider.addEventListener('input', () => {
      state.volume = Math.min(100, Math.max(0, Number(slider.value) || 0));
      if (state.volume > 0 && state.muted) state.muted = false;
      applyVolume();
      clearTimeout(volTimer);
      volTimer = setTimeout(() => {
        savePanePrefs({ volume: Math.round(state.volume), muted: state.muted });
      }, 150);
    });
  }
  const btn = $('btn-mute');
  if (btn) {
    btn.addEventListener('click', () => {
      state.muted = !state.muted;
      if (!state.muted && state.volume === 0) state.volume = 100;
      applyVolume();
      savePanePrefs({ muted: state.muted, volume: Math.round(state.volume) });
    });
  }
}
// 双击二级列表项 → 播放该列表整组全量（T1）。单击委托会先跑两次 selectXxx，
// 这里显式 await 最后一次，并发守卫只认最后一次请求，保证曲目加载完成后才有队列。
// v0.23.18：抽出 playGroupByKey 供一级 Tab 双击选组复用；二级项双击行为不变。
async function playGroupByKey(view, key, allowReuse) {
  if (key === undefined || key === null || key === '') return;
  const seq = ++playReqSeq; // v0.25.6：整组播放序号守卫，过期请求恢复后作废
  // v1.0.11：二级双击整组播放同样先停旧曲再等曲目 GET；幂等，重复调用无害。
  cancelPendingPlay();
  locateScrollHoldSrc = audio.src; // v1.0.12：等待期禁止定位滚动，见 locateCurrentTrack
  // v0.25.3：分组列表双击时，click(1) 已启动该 key 的 load+render。若在途记录与本次
  // 目标一致，直接 await 它拿就绪数据，跳过 selectXxx 的重复 load+render（消除第二下刷新）。
  // 仅在 allowReuse（来自列表 dblclick）时复用；Tab 双击 / 合成双击无前置 click 走兜底。
  const cached = allowReuse && state.lastGroupSelect
    && state.lastGroupSelect.view === view
    && String(state.lastGroupSelect.key) === String(key)
    ? state.lastGroupSelect.promise : null;
  if (cached) {
    // 非当前分组：click(1) 的在途 load，await 拿就绪数据（本次双击不重复 load）。
    await cached;
  } else {
    // v0.25.4：无在途（Tab 双击 / 合成双击兜底）时按场景判定——目标已是当前分组则
    // 传 skipLoad 跳过曲目 GET+render（零刷新），但 selectXxx 的选中/标题副作用照常；
    // 非当前分组才正常 load 一次。
    const cur = isCurrentGroup(view, key);
    if (view === 'playlists') await selectPlaylist(Number(key), cur);
    else if (view === 'albums') await selectAlbum(key, cur);
    else if (view === 'artists') await selectArtist(key, cur);
    else if (view === 'sources') await loadSourceTracks(key, cur);
  }
  if (seq !== playReqSeq) return; // v0.25.6：await 期间来了更新的播放请求 → 本次作废（token 由新请求重置）
  const first = sourceTracks(view).find((x) => Number(x.local_id) > 0);
  if (!first) { locateScrollHoldSrc = null; setHint('该列表暂无可播放的歌曲'); return; }
  // v1.0.2：分组双击不滚动，只选中/闪烁当前曲目；切分组单选/切 Tab 的滚动定位仍由
  // selectXxx / switchTab 在加载后负责。
  startPlayback(first, view, { fullGroup: true, noLocate: true });
  locateCurrentTrack(false, true);
}
async function playGroupFromList(view, li) {
  const keyField = (view === 'playlists' || view === 'sources') ? 'id' : 'name';
  await playGroupByKey(view, li.dataset[keyField], true);
}

// v0.23.18：一级 Tab 双击整组播放。只有 shuffle 才随机选组，其余三种模式
// （顺序 / 列表循环 / 单曲循环）都取界面顺序第一组；候选限非空组，全空只提示。
// 曲源的顺序第一组是内置「本地曲库」（v0.22.16 置首），按拍板口径不跳过。
async function playTabAll(tab) {
  if (tab === 'library') return playAllLibrary();
  if (tab === 'favorites') return playAllFavorites();
  if (tab === 'search') return playAllSearch();
  // 真实双击前已有两次 click 完成导航；这里兜底保证合成双击 / 无障碍触发也切到来源视图。
  if (state.activeTab !== tab) switchTab(tab);
  const cfg = {
    playlists: { load: loadPlaylists, list: () => state.playlists, key: 'id' },
    albums: { load: loadAlbums, list: () => state.albums, key: 'name' },
    artists: { load: loadArtists, list: () => state.artists, key: 'name' },
    sources: { load: loadSourceGroups, list: () => state.sourceGroups, key: 'id' },
  }[tab];
  if (!cfg) return;
  // v1.0.11：四个分组 Tab 的第一段 await（cfg.load）前先停旧曲，与整表入口同口径；
  // 下游 playGroupByKey 还会再停一次（幂等）。
  cancelPendingPlay();
  locateScrollHoldSrc = audio.src; // v1.0.12：等待期禁止定位滚动，见 locateCurrentTrack
  await cfg.load();
  const groups = (cfg.list() || []).filter((g) => {
    const n = g.track_count == null ? g.count : g.track_count;
    return Number(n) > 0;
  });
  if (!groups.length) { locateScrollHoldSrc = null; setHint('当前没有可播放的分组'); return; }
  const g = state.playback.mode === 'shuffle'
    ? groups[Math.floor(Math.random() * groups.length)]
    : groups[0];
  await playGroupByKey(tab, g[cfg.key]);
}
function bindGroupDoubleClick(listId, view) {
  const ul = $(listId);
  if (!ul) return;
  ul.addEventListener('dblclick', (e) => {
    if (e.target.closest && e.target.closest('.pl-row-actions')) return;
    const li = e.target.closest('li[data-id], li[data-name]');
    if (!li || li.classList.contains('pl-empty')) return;
    e.preventDefault();
    playGroupFromList(view, li);
  });
}

// ---------- FR-30：版本更新检测（本应用唯一联网点，自动检查默认关闭） ----------
// 设计约束（用户 2026-11-08 拍板，v0.21.30 精简总闸）：
//   · 仅向 api.github.com 发起一次简单 GET，取 Release 元数据；不读 assets[]、不下载、不安装、不写盘。
//   · 响应 256 KiB 流式上限 + 8s 硬超时 + 零自定义头；失败 / 404 / 限流 / 超限 / 非法 tag 一律静默。
//   · 频率 = 启动触发 + 间隔节流（daily 24h / weekly 7d / monthly 滚动 30 天），无后台定时器、无轮询。
//   · 自动检查只受 update_check_enabled 约束；「立即检查」由用户主动触发，可无视频率与自动开关。
//   · 关闭自动检查立即隐藏提示条与两个红点；设置红点持久已读（seenFor），关于红点常驻至本地版本追平。
//   · 缓存 / 已读标记 / 稍后状态放 localStorage，不污染 kqk-app.toml。
const UPDATE_SOURCES = {
  github: {
    label: 'GitHub',
    api: 'https://api.github.com/repos/KKitStudio/k-music/releases/latest',
    page: 'https://github.com/KKitStudio/k-music/releases',
  },
};
const UPDATE_INTERVALS = {
  daily: 24 * 3600 * 1000,
  weekly: 7 * 24 * 3600 * 1000,
  monthly: 30 * 24 * 3600 * 1000,
};
const UPDATE_CACHE_KEY = 'kqk_update_cache';
const UPDATE_MAX_BYTES = 256 * 1024;
const UPDATE_TIMEOUT_MS = 8000;
const UPDATE_TAG_RE = /^v?\d+\.\d+\.\d+$/;

function parseVersion(v) {
  const m = /^v?(\d+)\.(\d+)\.(\d+)$/.exec(String(v || '').trim());
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}
// 三段数字比较；任一非法返回 null（调用方一律按「无更新」处理）。
function compareVersions(a, b) {
  const x = parseVersion(a), y = parseVersion(b);
  if (!x || !y) return null;
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i] ? 1 : -1;
  return 0;
}
function readUpdateCache() {
  try {
    const v = JSON.parse(localStorage.getItem(UPDATE_CACHE_KEY) || 'null');
    return (v && typeof v === 'object') ? v : {};
  } catch (e) { return {}; }
}
function writeUpdateCache(c) {
  try { localStorage.setItem(UPDATE_CACHE_KEY, JSON.stringify(c)); } catch (e) { /* 存储不可用则本次会话内仍生效 */ }
}
// 下载链接只接受 github.com 的 https URL，避免把远端返回的字符串直接塞进 href。
function safeReleaseUrl(u) {
  try {
    const url = new URL(String(u || ''));
    if (url.protocol === 'https:' &&
        (url.hostname === 'github.com' || url.hostname.endsWith('.github.com'))) return url.toString();
  } catch (e) { /* 非法 URL 回落 releases 页 */ }
  return UPDATE_SOURCES.github.page;
}
// 手动检查反馈显示在关于页版本号行（#update-check-hint 为单一出口）。
function setUpdateCheckHint(msg) {
  const el = $('update-check-hint');
  if (!el) return;
  el.textContent = msg || '';
  el.hidden = !msg;
  const btn = $('about-version');
  if (btn) btn.classList.toggle('is-checking', msg === '正在检查更新…');
}
function fmtCheckedAt(ms) {
  const n = Number(ms);
  if (!isFinite(n) || n <= 0) return '尚未检查';
  try { return new Date(n).toLocaleString(); } catch (e) { return '—'; }
}

// 流式读取并累计字节：超过 256 KiB 立即 cancel + abort，不读完、不解析。
async function readBoundedReleaseJson(res, controller) {
  if (res.body && typeof res.body.getReader === 'function') {
    const reader = res.body.getReader();
    const chunks = [];
    let total = 0;
    for (;;) {
      const part = await reader.read();
      if (part.done) break;
      const bytes = part.value;
      total += bytes.byteLength;
      if (total > UPDATE_MAX_BYTES) {
        try { await reader.cancel(); } catch (e) {}
        try { controller.abort(); } catch (e) {}
        return null;
      }
      chunks.push(bytes);
    }
    const buf = new Uint8Array(total);
    let off = 0;
    for (const c of chunks) { buf.set(c, off); off += c.byteLength; }
    try { return JSON.parse(new TextDecoder().decode(buf)); } catch (e) { return null; }
  }
  // 老 WebView2 无流式 body 时的降级：仍按 Blob.size 校验字节上限。
  try {
    const text = await res.text();
    if (new Blob([text]).size > UPDATE_MAX_BYTES) { controller.abort(); return null; }
    return JSON.parse(text);
  } catch (e) { return null; }
}

let updateCheckInFlight = false;
/**
 * @param {{manual?: boolean, force?: boolean}} opts
 *   manual = 设置页「立即检查」：无视频率强制执行一次，且仅此处反馈失败原因；
 *   force  = 忽略间隔节流（由 manual 使用）。
 */
async function checkForUpdate(opts) {
  const o = opts || {};
  // v0.21.30：自动检查只受 update_check_enabled 约束；manual 由用户主动触发，视为已授权。
  if (!state.updateCheckEnabled && !o.manual) {
    return { ok: false, reason: 'disabled' };
  }
  const cache = readUpdateCache();
  const interval = UPDATE_INTERVALS[state.updateInterval] || UPDATE_INTERVALS.daily;
  const due = !cache.checkedAt || (Date.now() - Number(cache.checkedAt) >= interval);
  if (!o.force && !due) {
    // A6：频率未到不重新请求，但用缓存结果重现提示条与红点。
    applyUpdateUI();
    return { ok: true, reason: 'throttled' };
  }
  if (updateCheckInFlight) { if (o.manual) setUpdateCheckHint('已有检查在进行中，请稍后再试'); return; }
  updateCheckInFlight = true;
  const src = UPDATE_SOURCES[state.updateSource] || UPDATE_SOURCES.github;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), UPDATE_TIMEOUT_MS);
  try {
    // 简单 GET + 零自定义头（浏览器自带 UA 已满足 GitHub API 要求；自定义头会触发 CORS 预检）。
    const res = await fetch(src.api, { signal: controller.signal });
    if (!res.ok) throw new Error('HTTP ' + res.status);
    const data = await readBoundedReleaseJson(res, controller);
    if (!data || typeof data !== 'object') throw new Error('bad payload');
    const tag = String(data.tag_name || '');
    if (!UPDATE_TAG_RE.test(tag)) throw new Error('bad tag');   // prerelease / 非三段一律放弃
    const next = Object.assign({}, cache, {
      latestVersion: tag,
      htmlUrl: safeReleaseUrl(data.html_url),
      checkedAt: Date.now(),
    });
    writeUpdateCache(next);
    // 检测成功才写一行本地 app.log（只含两个版本号）；失败路径不发请求、不落遥测。
    api('/api/update-check/log', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ local: state.app_version || '', remote: tag }),
    });
    const cmp = compareVersions(tag, state.app_version);
    if (o.manual) {
      setUpdateCheckHint(cmp > 0 ? ('发现新版本 ' + tag + '（当前 ' + (state.app_version || '—') + '）')
                         : '已是最新版本 ' + (state.app_version || '—'));
    }
    applyUpdateUI();
    return { ok: true, tag: tag, cmp: cmp, reason: 'ok' };
  } catch (e) {
    // 自动检测失败一律静默（不弹错、不写日志）；仅「立即检查」在此处反馈原因。
    if (o.manual) setUpdateCheckHint('检查未成功：网络不可达或暂时限流，可稍后重试');
    return { ok: false, reason: 'failed' };
  } finally {
    clearTimeout(timer);
    updateCheckInFlight = false;
  }
}

// 统一投射：提示条 + 两个红点 + 更新检查开关状态。所有路径（启动 / 配置变更 / 检测完成）都汇聚这里。
function applyUpdateUI() {
  const cache = readUpdateCache();
  const local = String(state.app_version || '');
  const remote = String(cache.latestVersion || '');
  const cmp = (remote && local) ? compareVersions(remote, local) : null;
  const hasUpdate = cmp !== null && cmp > 0;
  const gate = !!state.updateCheckEnabled;

  // 提示条：自动检查关闭立即隐藏；「稍后」只在本次会话隐藏，重启按 A6 重现。
  const bar = $('update-bar');
  const showBar = gate && hasUpdate && !state.updateBarDismissed;
  if (bar) bar.hidden = !showBar;
  if (showBar) {
    $('update-bar-text').textContent = '发现新版本 ' + remote + '（当前 ' + local + '）';
    $('update-bar-download').href = safeReleaseUrl(cache.htmlUrl);
  }
  // 设置红点：持久已读。仅检测到比 seenFor 更高的版本才重新亮。
  const dotSettings = $('update-dot-settings');
  if (dotSettings) {
    const seen = String(cache.seenFor || '');
    const newer = hasUpdate && (!seen || (compareVersions(remote, seen) || 0) > 0);
    dotSettings.hidden = !(gate && newer);
  }
  // 关于红点：有更新就一直在，只有本地版本 ≥ 远端版本才熄灭；打开 / 查看页面不熄灭。
  const dotAbout = $('update-dot-about');
  if (dotAbout) dotAbout.hidden = !(gate && hasUpdate);

  // v0.21.33：独立「更新状态」区已并入关于区（检查更新开关随行显隐），不再整区 hidden。
  const aboutSec = $('about-update-section');
  if (aboutSec) aboutSec.hidden = false;
  renderAboutUpdateUI(hasUpdate, gate);
  renderUpdateCheckSeg();
}

// 关于页更新信息（并入键值行）：最新版本 / 上次检查时间 + 有更新时红字提示与下载入口。
function renderAboutUpdateUI(hasUpdate, gate) {
  const cache = readUpdateCache();
  const set = (id, v) => { const el = $(id); if (el) el.textContent = v; };
  // 缓存的 latestVersion 取自 GitHub tag_name（形如 v0.9.0，已含前缀 v），直接显示即可，勿重复加 v。
  set('about-update-latest', gate && cache.latestVersion ? cache.latestVersion : '—');
  set('about-update-checked-at', fmtCheckedAt(cache.checkedAt));

  const note = $('about-update-note');
  const dl = $('about-update-download');
  // v1.2.14：左右两列的行本身也要隐藏，否则空行会留下标签列文字与分隔线。
  const noteRow = $('about-update-note-row');
  const dlRow = $('about-update-download-row');
  if (gate && hasUpdate) {
    if (note) { note.textContent = '发现新版本 ' + cache.latestVersion + '（当前 v' + (state.app_version || '—') + '）'; note.hidden = false; }
    if (dl) { dl.href = safeReleaseUrl(cache.htmlUrl); dl.hidden = false; }
    if (noteRow) noteRow.hidden = false;
    if (dlRow) dlRow.hidden = false;
  } else {
    if (note) note.hidden = true;
    if (dl) dl.hidden = true;
    if (noteRow) noteRow.hidden = true;
    if (dlRow) dlRow.hidden = true;
  }
}

// v0.21.33：更新源/频率下拉已删（配置保留 daily/github 兼容）；开关回显直接走 seg。
function renderUpdateCheckSeg() {
  syncSpinSeg('set-update-check-seg', !!state.updateCheckEnabled);
  // v0.21.30：总闸已移除，控件不再灰显；关闭自动检查只隐藏提示与红点。
}

// v0.21.35：seg 开/关切换 ↔ 既有 checkbox 的通用桥。
// 每个 .spin-seg 与同 block 里的 hidden checkbox 一一对应：seg 点击 → 改 checked + 派发 change
// （既有保存/回滚链路原样工作）；syncSpinSeg 由渲染方调用回显指示块。
function syncSpinSeg(segId, on) {
  const seg = document.getElementById(segId);
  if (!seg) return;
  seg.querySelectorAll('.seg-btn').forEach((b) => {
    const active = (b.dataset.spin === 'on') === !!on;
    b.classList.toggle('active', active);
    b.setAttribute('aria-pressed', String(active));
  });
  // v0.21.37：seg 所在 pane 隐藏时 offsetWidth=0，此时重算会把 --seg-w 写成 0（高亮消失）；
  // 只更新 active 类，指示块几何留给 activateSettingsTab 在 pane 可见时统一重算。
  if (seg.offsetWidth > 0) syncSegIndicator(seg);
}

// v1.6.3：设置 → 列表「播放列表曲目限制」三态 seg 回显（20 / 99 / 0=无限制），以 state 为权威。
function syncPlaylistLimitSeg(override) {
  const seg = $('set-playlist-limit-seg');
  if (!seg) return;
  const cur = String(override === undefined ? autoPlaylistLimit() : clampAutoCount(override));
  seg.querySelectorAll('.seg-btn').forEach((b) => {
    const active = b.dataset.count === cur;
    b.classList.toggle('active', active);
    b.setAttribute('aria-pressed', String(active));
  });
  if (seg.offsetWidth > 0) syncSegIndicator(seg);
}

// v0.21.39：hidden checkbox 已删，seg 直接持状态——bindSpinSeg 统一绑定：
// 点击 seg 按钮 → 回调 cb(on) 负责改 state + 保存；成功/失败后以 state 为权威回显，
// 失败回滚天然正确（视觉永远跟着 state 走，不再存在 checkbox 与 seg 两份真相）。
function bindSpinSeg(segId, cb) {
  const seg = document.getElementById(segId);
  if (!seg) return;
  seg.addEventListener('click', (e) => {
    const b = e.target.closest('.seg-btn');
    if (!b || !seg.contains(b)) return;
    cb(b.dataset.spin === 'on');
  });
}

function saveUpdatePrefs(patch) {
  return api('/api/update-prefs', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  }).then(({ data }) => {
    if (!data || !data.ok) setHint((data && data.error) || '保存更新偏好失败');
  }).catch(() => {});
}

// 外链统一走系统默认浏览器（Tauri 不处理 target=_blank）。
// Tauri v2 注意：窗口经 WebviewUrl::External 加载 http://127.0.0.1:<动态端口>，ACL 判为 Origin::Remote；
// capability 须用 remote.urls 放行该来源，否则 IPC 被 ACL 拒绝、回退 window.open 被 WebView 吞掉 → 点击无反应。
// 更正：withGlobalTauri 在 v2 下也会注入插件全局 API（__TAURI__.shell 并非「v1 恒空」）；旧写法与显式 IPC 落到同一条 ACL 检查。
// 正确路径是 IPC 命令 plugin:shell|open（载荷 { path }），由 lib.rs 已注册的
// tauri-plugin-shell 与 capabilities/update-download.json 的 shell:allow-open 授权给 main 窗口。
function openExternal(url) {
  if (!url) return;
  const fallback = () => {
    try { window.open(url, '_blank', 'noopener'); } catch (e) { /* 浏览器禁用弹窗/无 WebView */ }
  };
  let invoke = null;
  try {
    const t = window.__TAURI__;
    if (t && t.core && typeof t.core.invoke === 'function') invoke = t.core.invoke;
    else {
      // 窗口经 WebviewUrl::External 加载本机 axum 页面时，withGlobalTauri 注入的 __TAURI__
      // 可能不可用；Tauri v2 底层的 __TAURI_INTERNALS__.invoke 始终存在且命令签名一致。
      const internals = window.__TAURI_INTERNALS__;
      if (internals && typeof internals.invoke === 'function') invoke = internals.invoke;
    }
  } catch (e) { /* 落到浏览器回退 */ }
  if (!invoke) { fallback(); return; }
  try {
    const p = invoke('plugin:shell|open', { path: url });
    // 命令被拒 / 插件缺失 / capability 未生效时仍留一个出口，不让点击变成「无反应」。
    if (p && typeof p.catch === 'function') p.catch(fallback);
  } catch (e) { fallback(); }
}

function initUpdateEvents() {
  // v0.21.39：hidden checkbox 已删，「每天检测更新」由 seg 直持状态。
  bindSpinSeg('set-update-check-seg', async (on) => {
    syncSpinSeg('set-update-check-seg', on);
    state.updateCheckEnabled = on;
    applyUpdateUI();
    saveUpdatePrefs({ update_check_enabled: on });
    setUpdateCheckHint('');
    if (on) checkForUpdate({});
  });
  // v0.21.33：更新源 / 检查频率下拉已删（配置键保留兼容，无 UI 入口）；开关绑定保留（元素移至关于页）。
  // v0.21.33：「立即检查」按钮删除——点击关于页版本号触发手动检查（不受开关限制）。
  const verBtn = $('about-version');
  if (verBtn) verBtn.addEventListener('click', () => {
    setUpdateCheckHint('正在检查更新…');
    checkForUpdate({ manual: true, force: true });
  });
  // v0.23.6：左下版本号点击直达设置→关于页；关于页版本号按钮仍负责手动检查更新。
  const railVer = $('brand-version');
  if (railVer) railVer.addEventListener('click', () => {
    openSettings();
    activateSettingsTab('about', { scrollTo: false });
  });
  const later = $('update-bar-later');
  if (later) later.addEventListener('click', () => {
    state.updateBarDismissed = true;   // 仅本次会话隐藏，不写缓存 → 重启按 A6 重现
    applyUpdateUI();
  });
  // 外链：前往下载（提示条 / 关于页）+ 关于页项目主页，统一在系统浏览器打开。
  const bindOpen = (id) => {
    const el = $(id);
    if (el) el.addEventListener('click', (e) => {
      e.preventDefault();
      const href = el.getAttribute('href');
      if (href) openExternal(href);
    });
  };
  bindOpen('update-bar-download');
  bindOpen('about-update-download');
  bindOpen('about-homepage');
  // A5：点一次「设置」即把设置红点标记为持久已读；关于红点不受影响。
  const settingsBtn = $('btn-settings');
  if (settingsBtn) settingsBtn.addEventListener('click', () => {
    const cache = readUpdateCache();
    if (cache.latestVersion && cache.seenFor !== cache.latestVersion) {
      cache.seenFor = cache.latestVersion;
      writeUpdateCache(cache);
    }
    applyUpdateUI();
  });
}

let updateStartupChecked = false;
function startUpdateCheckOnce() {
  // A6：启动先按缓存重现提示条与红点（即使频率未到、不重新请求）。
  applyUpdateUI();
  if (updateStartupChecked) return;
  updateStartupChecked = true;
  // refreshStatus() 已读回 [ui]；仅自动检查开启时才发请求，异步不阻塞首屏。
  if (state.updateCheckEnabled) checkForUpdate({});
}

// ---------- 初始化 ----------
// 启动只调一次：refreshStatus() 在曲库已配置时会自行 loadTracks()，未配置则进入向导；
// 向导完成（finishInit）也会加载。无需在此重复 loadTracks。
// Phase A（2026-11-08，换界面友好化改造）：原「初始化区」整体包进 window.KQK.boot()，
// 不再在脚本加载时自动执行；改由薄壳 app.js 在 DOM 就绪后触发，使 core 逻辑与 skin 装配解耦。
window.KQK = window.KQK || {};
// ==========================================================================
// v0.24.0：拖动外部歌曲文件进主界面歌曲列表（专用曲源 drop_inbox）
// 全窗口接收 Tauri 原生文件拖放；仅在歌曲列表区显示高亮引导。
// 落点整批 POST /api/import-files，按逐条 outcome 联动播放 / 加密文件弱提示。
// （DROP_SOURCE_ID 常量在文件上方 LOCAL_LIBRARY_ID 旁定义）
// ==========================================================================
let dropDepth = 0;

function dropZoneEl() {
  return $('library-pane') || $('library-scroll') || null;
}

/** 解析 drive-drop 事件里的绝对路径；兼容 payload.paths 与 payload.path 两种形状。 */
function dragPathsFromPayload(payload) {
  if (!payload) return [];
  if (Array.isArray(payload.paths)) return payload.paths.filter((p) => typeof p === 'string');
  if (typeof payload.path === 'string') return [payload.path];
  return [];
}

function setDropHighlight(on) {
  const el = dropZoneEl();
  if (el) el.classList.toggle('is-drop-target', !!on);
}

/** 刷新曲库列表后，按 local_id 找到曲目并播放（拖入即播放）。返回被播放曲名（供提示用）。 */
async function playDroppedTrack(localId) {
  if (localId == null) return null;
  let t = (state.tracks || []).find((x) => String(x.local_id) === String(localId));
  if (!t) {
    const { ok, data } = await api('/api/track/' + localId);
    if (ok && data && data.track) t = data.track;
  }
  if (!t) return null;
  try { playTrack(t, 'library'); return t.name || ''; } catch (e) { return null; }
}

/** 从拖入路径里取显示名（最后一段）；文件与文件夹都用 basename，符合 Tauri payload 语义。 */
function dropEntryName(p) {
  const s = String(p || '').replace(/\\/g, '/');
  return s.split('/').filter(Boolean).pop() || s;
}

// 与 app/core/src/encrypted.rs 的 ENCRYPTED_FORMATS 对齐：拖入单文件时识别为文件而非文件夹。
const ENCRYPTED_EXTS = ['ncm', 'qmcflac', 'qmcogg', 'qmc0', 'qmc2', 'qmc3', 'qmc4', 'qmc6', 'qmc8',
  'mflac', 'mflac0', 'mgg', 'mgg0', 'mgg1', 'mggl', 'mmp4', 'tkm',
  'bkcmp3', 'bkcm4a', 'bkcflac', 'bkcwav', 'bkcape', 'bkcogg', 'bkcwma',
  'kgm', 'kgma', 'vpr', 'kwm'];

/** 「正在导入…」提示：单文件显示文件名、单文件夹显示文件夹名、多项显示数量 + 前两项名。 */
function importingMessage(list) {
  if (list.length === 1) {
    const name = dropEntryName(list[0]);
    const ext = (String(list[0]).split('.').pop() || '').toLowerCase();
    const isFile = ['flac', 'mp3', 'wav', 'wma', 'aac', 'm4a', 'ogg', 'oga', 'opus', 'ape', 'alac', 'aiff', 'aif', 'wv', 'lrc'].includes(ext)
      || ENCRYPTED_EXTS.includes(ext);
    return isFile
      ? t('drop.importing', { name, _fallback: `正在导入「${name}」…` })
      : t('drop.importing_folder', { name, _fallback: `正在导入文件夹「${name}」…` });
  }
  const names = list.slice(0, 2).map(dropEntryName).join('、');
  return t('drop.importing_many', { n: list.length, names, _fallback: `正在导入 ${list.length} 项：${names}…` });
}

/** 拖入导入完成：刷新列表 / 曲源分组，按 outcome 联动播放与弱提示。 */
async function applyDropResult(data, dropSeq) {
  if (dropSeq !== dropReq) return;
  if (searchDebounce) { clearTimeout(searchDebounce); searchDebounce = null; }
  const searchEl = $('search'); if (searchEl && searchEl.value) searchEl.value = '';
  syncSearchClear();
  // v1.1.0：拖入完成清空搜索态——若在搜索页则回来源 tab（switchTab 已加载无词列表）。
  if (state.activeTab === 'search') exitSearch();
  // v0.24.2：并行刷新列表与曲源分组（原串行两次全库请求），分组仅在曲源页可见时刷。
  const refreshSeq = tracksReq + 1;
  const refreshJobs = [loadTracks('')];
  if (state.activeTab === 'sources' && typeof loadSourceGroups === 'function') {
    refreshJobs.push(loadSourceGroups());
  }
  await Promise.all(refreshJobs);
  if (dropSeq !== dropReq || refreshSeq !== tracksReq) return;
  // v0.24.2：计数统一从 outcomes 派生（不再混用 data.*，避免口径不一致）。
  const outcomes = (data && data.outcomes) || [];
  // 播放优先级：imported/upgraded/restored → skipped/lower/intra（库内对应曲目）。
  const playable = outcomes.find((o) =>
    ['imported', 'upgraded', 'restored'].includes(o.status) && o.local_id != null);
  const fallback = outcomes.find((o) =>
    ['skipped', 'lower', 'intra'].includes(o.status) && o.local_id != null);
  const target = playable || fallback;
  const playedName = target ? (await playDroppedTrack(target.local_id)) : null;

  // v0.24.2：计数统一从 outcomes 派生；单曲合并成一句话（歌名只出现一次），多曲精简汇总。
  const byStatus = {};
  outcomes.forEach((o) => { byStatus[o.status] = (byStatus[o.status] || 0) + 1; });
  const encryptedSkipped = byStatus.encrypted_skipped || byStatus.ncm_skipped || 0;
  const importedN = byStatus.imported || 0;
  const upgradedN = byStatus.upgraded || 0;
  const restoredN = byStatus.restored || 0;
  const skipTotal = (byStatus.skipped || 0) + (byStatus.lower || 0) + (byStatus.intra || 0);
  const heldN = byStatus.held || 0;
  const failedN = byStatus.failed || 0;
  const filteredN = byStatus.filtered || 0;
  const blacklistN = byStatus.blacklist_skipped || 0;
  const hasDisposition = !!(importedN || upgradedN || restoredN || skipTotal || heldN || failedN || filteredN || encryptedSkipped || blacklistN);

  // 单曲 + 已播放：合并为一句，歌名只出现一次；黑名单拦截不播库内版本，走下方明细。
  if (outcomes.length === 1 && playedName && hasDisposition && !blacklistN) {
    const status = outcomes[0].status;
    let one;
    if (status === 'imported') {
      one = t('drop.single_new', { _fallback: `已入库《${playedName}》，正在播放`, name: playedName });
    } else if (status === 'restored') {
      one = t('drop.single_restored', { _fallback: `已原位恢复《${playedName}》，正在播放`, name: playedName });
    } else if (status === 'upgraded') {
      one = t('drop.single_upgraded', { _fallback: `已升级《${playedName}》，正在播放`, name: playedName });
    } else {
      one = t('drop.single_existing', { _fallback: `库内已有《${playedName}》，播放库内版本`, name: playedName });
    }
    setHintOk(t('drop.done', { _fallback: `拖入完成：${one}`, detail: one }));
    return;
  }

  const parts = [];
  if (importedN) parts.push(t('drop.imported', { _fallback: `入库 ${importedN} 首`, n: importedN }));
  if (upgradedN) parts.push(t('drop.upgraded', { _fallback: `升级 ${upgradedN} 首`, n: upgradedN }));
  if (restoredN) parts.push(t('drop.restored', { _fallback: `原位恢复 ${restoredN} 首`, n: restoredN }));
  if (skipTotal) parts.push(t('drop.skipped', { _fallback: `跳过 ${skipTotal} 首`, n: skipTotal }));
  if (heldN) parts.push(t('drop.held', { _fallback: `挂起 ${heldN} 首待决策`, n: heldN }));
  if (failedN) parts.push(t('drop.failed_count', { _fallback: `失败 ${failedN} 首`, n: failedN }));
  if (filteredN) parts.push(t('drop.filtered', { _fallback: `过滤 ${filteredN} 首`, n: filteredN }));
  if (blacklistN) parts.push(t('blacklist.skipped_hint', { count: blacklistN, titles: '', _fallback: `黑名单拦截 ${blacklistN} 首，未入库` }));
  if (encryptedSkipped) {
    parts.push((data.converter_ready ?? data.ncm_ready)
      ? t('drop.encrypted_skip', { _fallback: `跳过 ${encryptedSkipped} 个加密文件`, n: encryptedSkipped })
      : t('drop.encrypted_no_plugin', { _fallback: `未安装对应转换工具，跳过 ${encryptedSkipped} 个加密文件（原文件保留）`, n: encryptedSkipped }));
  }
  const detailItems = outcomes
    .filter((o) => ['failed', 'filtered'].includes(o.status) && o.reason)
    .slice(0, 3)
    .map((o) => `${o.fname || ''}：${o.reason}`);
  if (detailItems.length) {
    parts.push(t('drop.detail', { _fallback: `明细：${detailItems.join('；')}`, items: detailItems.join('；') }));
  }
  if (playedName) parts.push(t('drop.playing_any', { _fallback: '正在播放本次曲目' }));

  if (hasDisposition) {
    setHintOk(t('drop.done', { _fallback: `拖入完成：${parts.join('｜')}`, detail: parts.join('｜') }));
    return;
  }
  let reason;
  if (encryptedSkipped && !(data.converter_ready ?? data.ncm_ready)) {
    reason = t('drop.none_encrypted_plugin', { _fallback: `${encryptedSkipped} 个加密文件需对应转换工具（未安装），原文件保留`, n: encryptedSkipped });
  } else if (encryptedSkipped) {
    reason = t('drop.encrypted_skip', { _fallback: `跳过 ${encryptedSkipped} 个加密文件`, n: encryptedSkipped });
  } else if (filteredN) {
    reason = t('drop.none_filtered', { _fallback: `${filteredN} 首未通过大小/时长筛选`, n: filteredN });
  } else if (failedN) {
    reason = t('drop.none_allfailed', { _fallback: `${failedN} 个文件导入失败`, n: failedN });
  } else {
    reason = t('drop.none_noaudio', { _fallback: '所拖文件均非支持的音频/歌词格式' });
  }
  setHintOk(t('drop.none', { _fallback: `未导入可播放歌曲：${reason}`, reason: reason }));
}

/** 处理一次落点：收集路径 → POST → 联动。 */
async function handleFileDrop(paths) {
  setDropHighlight(false);
  const dropSeq = ++dropReq;
  const list = (paths || []).filter((p) => typeof p === 'string' && p);
  if (!list.length) return;
  setHint(importingMessage(list), { autoHideMs: 0 });
  const { ok, data } = await api('/api/import-files', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ paths: list, source_id: DROP_SOURCE_ID }),
  });
  if (dropSeq !== dropReq) return;
  if (!ok || !data || !data.ok) {
    const reason = (data && data.error) || '服务未响应';
    setHint(t('drop.failed', { _fallback: `拖入导入失败：${reason}`, reason }));
    return;
  }
  await applyDropResult(data, dropSeq);
}

/** 注册 Tauri v2 原生文件拖放事件；非 GUI（CLI serve / 浏览器预览）静默跳过。 */
function initFileDrop() {
  let listen = null;
  try {
    if (window.__TAURI__ && window.__TAURI__.event && typeof window.__TAURI__.event.listen === 'function') {
      listen = window.__TAURI__.event.listen.bind(window.__TAURI__.event);
    }
  } catch (e) { /* 非 GUI 环境忽略 */ }
  if (!listen) return;
  const safeListen = (evt, cb) => { try { return listen(evt, cb); } catch (e) { return null; } };
  safeListen('tauri://drag-enter', () => { dropDepth++; setDropHighlight(true); });
  safeListen('tauri://drag-over', () => { setDropHighlight(true); });
  safeListen('tauri://drag-leave', () => {
    dropDepth = Math.max(0, dropDepth - 1);
    if (dropDepth === 0) setDropHighlight(false);
  });
  safeListen('tauri://drag-drop', (e) => {
    dropDepth = 0;
    handleFileDrop(dragPathsFromPayload(e && e.payload));
  });
}

window.KQK.boot = function boot() {
  // v0.20.3 埋点：首帧 → 列表可选中的端到端耗时（console.debug，仅诊断用）。
  bootT0 = performance.now();
  bootPerf = {};
  // v0.20.3 B：列表请求与 status 并行发出；refreshStatus() 处理完配置后消费这份结果。
  // 未配置曲库时该请求会照常返回（空列表），不进入 loadTracks，无副作用。
  const bootTracks = api('/api/tracks?');
  // 多语言骨架：DOM 就绪后一次性应用带 data-i18n 的静态节点。
  // 防御式调用：旧 dist/frontend 缺少 lang/ 脚本时优雅降级为中文原文，不阻断启动。
  if (typeof window.KQK.applyI18n === 'function') window.KQK.applyI18n();
  initAppearanceEvents();
  initFileDrop(); // v0.24.0：外部歌曲文件拖入（Tauri 原生文件拖放）
  setupMediaSession();
  applyAppearance();
  // v0.20.15：首帧通知从「等数据渲染完」提前到这里——外观令牌已落定、
  // 等窗口材质 IPC 完成并绘制首帧即可显示，数据随后填充，缩短点击到出界面的空窗。
  notifyFirstFramePainted();
  loadAbout();
  // FR-30：更新页交互绑定先于 refreshStatus()，保证读回 [ui] 后所有投射函数都已就绪。
  initUpdateEvents();
  renderUpdateCheckSeg();
  // FR-24：侧栏 / 音量交互绑定与初始状态（refreshStatus 读回配置后会再投射一次）。
  setupPaneResize();
  setupVolume();
  setupEq();
  bindGroupDoubleClick('pl-list', 'playlists');
  bindGroupDoubleClick('al-list', 'albums');
  bindGroupDoubleClick('ar-list', 'artists');
  applyPaneLayout();
  applyVolume();
  refreshStatus(bootTracks).then(() => {
    restorePlaystate();
    // FR-30：必须等 [ui] 四键读回后才决定是否联网；异步检测不阻塞首屏。
    // v0.12.11：只读曲源检查链已下线，启动不再发 /api/sources/check。
    startUpdateCheckOnce();
    bootPerfMark('status applied');
  }).catch(() => {});
  // FR-22 P1①：boot scan 在后台静默登记未决组，启动后补拉角标计数（**只更新角标，绝不自动弹窗**）。
  [1500, 5000, 12000].forEach((ms) => setTimeout(refreshDuplicateBadge, ms));
  setInterval(refreshDuplicateBadge, 30000);
};

// v0.21.24：统一弹窗焦点管理（WCAG 2.1.2）——打开聚焦首个可交互元素、Tab 限定在弹窗内、关闭归还触发元素。
// 用 MutationObserver 监听 .modal-mask 的 hidden 变化，不侵入各打开函数；向导/重复决策窗同样覆盖。
{
  const FOCUSABLE = 'button:not([disabled]):not([hidden]), input:not([disabled]):not([hidden]), '
    + 'select:not([disabled]):not([hidden]), a[href], [tabindex]:not([tabindex="-1"])';
  let focusReturn = null;
  let focusModal = null;
  const masks = document.querySelectorAll('.modal-mask');
  const obs = new MutationObserver((muts) => {
    for (const m of muts) {
      const el = m.target;
      if (!el.classList.contains('modal-mask')) continue;
      if (!el.hidden && el !== focusModal) {
        closeAllCapsuleGroups();
        // v1.6.1：打开任何非导出确认弹窗即自动退出多选（统一收口，不逐弹窗补调用）。
        if (el.id !== 'export-modal' && state.multiSelect) setMultiSelect(false);
        focusReturn = document.activeElement;
        focusModal = el;
        const first = el.querySelector(FOCUSABLE);
        if (first) setTimeout(() => first.focus(), 0);
      } else if (el.hidden && el === focusModal) {
        focusModal = null;
        if (focusReturn && document.contains(focusReturn)) { focusReturn.focus(); focusReturn = null; }
      }
    }
  });
  masks.forEach((el) => obs.observe(el, { attributes: true, attributeFilter: ['hidden'] }));
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Tab' || !focusModal) return;
    const items = Array.from(focusModal.querySelectorAll(FOCUSABLE))
      .filter((x) => x.offsetParent !== null);
    if (!items.length) return;
    const first = items[0], last = items[items.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  });
}
