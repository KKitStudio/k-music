// SPDX-License-Identifier: GPL-3.0
// 空谷 · Kmusic 简体中文资源字典（当前唯一 locale：zh-CN）。
// 语义 key 采用点分命名空间；值里的 {name} 是插值占位（中文无复数，英文需要复数规则时另行扩展）。
// 当前唯一 locale：zh-CN；字典覆盖托盘、曲源、进度、拖入等已迁移模块的静态与动态文案。
// 未迁移界面保留中文原文兜底；新增文案一律走 t() / data-i18n，并同步 check_i18n.py 的引用对齐校验。
(function (root) {
  'use strict';
  var dict = {
    // v1.5.x：曲库真空态导入 CTA 与拖拽提示。
    'library.empty': '曲库暂无歌曲',
    'library.empty_no_match': '没有匹配歌曲',
    'library.empty_import': '导入文件夹 / 导入歌曲',
    'library.empty_drop_hint': '也可直接把歌曲或文件夹拖入歌曲列表',
    'settings.tray.close_tray': '最小化到托盘',
    'settings.tray.close_exit': '退出程序',
    'settings.tray.min_taskbar': '保留任务栏',
    'settings.tray.min_tray': '隐藏到托盘',
    'settings.tray.close': '关闭窗口时',
    'settings.tray.minimize': '最小化时',
    // v0.12.2：顶栏入口改纯图标后，此键仍供 title / aria-label 悬浮提示使用。
    // v0.12.7：术语统一为「曲源」，旧词「曲库来源」「导入文件夹」退役。
    // v0.12.11：曲源总览改为设置子页；「检查 / 一键导入 / 持续监听」只读检查链下线，
    //           对应词条一并移除（check_i18n 要求字典与引用严格对齐）。
    'sources.title': '曲源',
    'sources.add': '添加曲源',
    // v0.22.13：曲源总览删「曲源操作」行，operations key 随之移除；其余 key 保留；
    //           独立窗口 title 复用历史 sources.add_title（v0.21.24 删除、本轮恢复）。
    'sources.add_title': '添加曲源',
    'sources.auto_update': '自动更新启用的曲源',
    'sources.list_title': '曲源列表',
    // v0.22.1：sources.duplicates（待处理重复 h5）随导入状态块改名正名删除，i18n 49→48。
    // v1.3.0：加密曲库按实际识别平台动态插入 {platform}，界面不出现具体插件名。
    'sources.protected_guide_title': '检测到{platform}加密歌曲',
    'sources.protected_guide_text': '该目录包含{platform}加密文件。未安装对应转换工具时会跳过并保留原件，只导入普通音频；安装后导入曲源即可处理。',
    'sources.protected_setup_now': '现在安装',
    'sources.protected_setup_later': '暂不安装',
    'sources.encrypted_found_ready': '发现 {platform} 加密文件，导入时会转换入库',
    'sources.encrypted_found_pending': '发现 {platform} 加密文件，未安装对应转换工具时会跳过并保留原件',
    // v0.12.7：曲源总览分页 / rail 曲源页 / 进度面板
    // v0.20.0：'sources.overview'（曲源 pane-head 标题）随 pane-head 全量清理移除，字典与引用严格对齐。
    'sources.tab': '曲源',
    'sources.refresh': '刷新',
    'sources.tracks_title': '曲源歌曲',
    'sources.update_all': '全部更新',
    'sources.import_once': '更新曲源',
    // v0.12.12：曲库文件夹内由扫描登记的歌曲来源明确，显示名由「未指定来源」改为「本地曲库」；
    // 并在曲源总览常显为内置特殊曲源（不可改名 / 不可删除 / 不参与更新）。内部 id 仍为 local_scan。
    'sources.local_library': '本地曲库',
    'sources.type_library': '内置曲源',
    'sources.builtin_meta': '内置，不可删除',
    'sources.builtin_tip': '曲库文件夹内由扫描登记的歌曲自动归入此曲源。它是内置项，不能改名、不能删除，也不参与「全部更新」。',
    'sources.tip_readonly': '曲库是本地管理的曲库文件夹，曲源是外部上游目录；这里的重命名与删除不会改动曲库，也不会改动原始文件夹。',
    'sources.tip_rename': '仅改显示名称，不影响实际目录，也不改变已导入歌曲的归属。',
    'sources.delete_confirm': '确定删除「{name}」吗？只移除这条曲源记录，不会删除曲库或原始文件夹里的任何文件。',
    'sources.enabled': '启用',
    'sources.disabled': '停用',
    'sources.status_idle': '待导入',
    'sources.status_running': '导入中',
    'sources.status_done': '已完成',
    'sources.status_error': '导入失败',
    'sources.status_disabled': '已停用',
    'sources.status_enabled': '已启用',
    'sources.mode_confirm_title': '确认更改曲源设置',
    'sources.mode_confirm_text': '该曲源已识别为加密曲库，强制复制、只加不删。改为「{mode}」会失去这层保护，确定继续吗？',
    'sources.mode_confirm_ok': '确认更改',
    'sources.mode_copy': '复制',
    'sources.mode_move': '移动',
    'sources.type_protected': '加密曲源',
    'sources.type_local': '本地曲源',
    'sources.delete': '删除',
    'sources.summary': '已完成 {done}/{total}，入库 {imported}，跳过 {skipped}，筛除 {filtered}，同源跳过 {intra}，升级 {upgraded}，低质忽略 {low}{blacklist}',
    'progress.pause': '暂停',
    'progress.resume': '继续',
    'progress.stop': '停止',
    'progress.updating': '导入中',
    'progress.paused': '已暂停',
    'progress.stopped': '已停止',
    'progress.done': '已完成',
    'progress.conn_error': '连接异常，进度刷新暂不可用',
    'progress.toggle_error': '连接异常，暂停 / 继续请求未生效',
    'progress.stopped_keep': '已停止，保留已入库',
    // v0.24.0：拖动外部歌曲文件进主界面歌曲列表（弱提示信息量增强，同轮收尾）。
    'drop.importing': '正在导入「{name}」…',
    'drop.importing_folder': '正在导入文件夹「{name}」…',
    'drop.importing_many': '正在导入 {n} 项：{names}…',
    'drop.done': '拖入完成：{detail}',
    'drop.none': '未导入可播放歌曲：{reason}',
    'drop.imported': '入库 {n} 首',
    'drop.upgraded': '升级 {n} 首',
    'drop.restored': '原位恢复 {n} 首',
    'drop.skipped': '跳过 {n} 首',
    'drop.held': '挂起 {n} 首待决策',
    'drop.failed_count': '失败 {n} 首',
    'drop.filtered': '过滤 {n} 首',
    'drop.encrypted_skip': '跳过 {n} 个加密文件',
    'drop.encrypted_no_plugin': '未安装对应转换工具，跳过 {n} 个加密文件（原文件保留）',
    'drop.detail': '明细：{items}',
    // v0.24.2：单曲一句话合并（歌名只出现一次），多曲播放声明不点名避免重复。
    'drop.single_existing': '库内已有《{name}》，播放库内版本',
    'drop.single_new': '已入库《{name}》，正在播放',
    'drop.single_upgraded': '已升级《{name}》，正在播放',
    'drop.single_restored': '已原位恢复《{name}》，正在播放',
    'drop.playing_any': '正在播放本次曲目',
    'drop.none_encrypted_plugin': '{n} 个加密文件需对应转换工具（未安装），原文件保留',
    'drop.none_filtered': '{n} 首未通过大小/时长筛选',
    'drop.none_noaudio': '所拖文件均非支持的音频/歌词格式',
    'drop.none_allfailed': '{n} 个文件导入失败',
    'drop.failed': '拖入导入失败：{reason}',
    // v1.4.0 b 级：曲库级黑名单（与回收站弹窗内分段切换共用）
    'trash.reason_blacklist': '加入黑名单',
    'blacklist.tip': '规则不随回收站 30 天清理失效；还原歌曲会同时解除黑名单',
    'blacklist.empty': '黑名单是空的',
    'blacklist.skipped_hint': '黑名单拦截 {count} 首{titles}，未入库',
    'blacklist.ctx_add': '加入黑名单',
    'blacklist.ctx_add_tip': '加入曲库黑名单并把歌曲移入回收站',
    'blacklist.confirm_lead': '即将加入黑名单并移入回收站',
    'blacklist.confirm_note': '同歌名/歌手/专辑的歌曲将不再入库或播放',
    'blacklist.added': '已加入黑名单',
    'blacklist.added_trash': '已加入黑名单，歌曲仍留在回收站',
    'blacklist.add_failed': '加入黑名单失败',
    'blacklist.tag': '已拉黑',
    'blacklist.unblock': '解除黑名单',
    'blacklist.unblock_tip': '仅解除黑名单，歌曲仍留在回收站',
    'blacklist.not_in': '该歌曲不在黑名单中',
    'blacklist.unblocked': '已解除黑名单',
    'blacklist.unblock_failed': '解除黑名单失败',
    'blacklist.unblocked_count': '已解除 {count} 条黑名单规则',
    'blacklist.remove_selected': '解除选定',
    'blacklist.remove_selected_text': '确定解除已选定的 {count} 条黑名单规则吗？',
    'blacklist.clear_title': '清空黑名单',
    'blacklist.clear_text': '清空后所有规则解除，回收站内的歌曲不会被删除。确定继续吗？',
    'blacklist.clear_ok': '清空黑名单',
    'blacklist.clear_failed': '清空黑名单失败',
    'blacklist.cleared': '已解除 {count} 条黑名单规则',
    'blacklist.restore': '还原歌曲',
    'blacklist.status_restorable': '回收站中（可还原）',
    'blacklist.status_only_rule': '回收站文件已清理',
    'blacklist.status_only_rule_tip': '回收站文件已清理，仅能解除黑名单'
  };
  var K = root.KQK = root.KQK || {};
  K.LANG = K.LANG || {};
  K.LANG['zh-CN'] = Object.freeze(dict);
  K.LOCALE = 'zh-CN';
})(window);
