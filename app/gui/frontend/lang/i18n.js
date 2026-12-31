// SPDX-License-Identifier: GPL-3.0
// 空谷 · Kmusic 多语言骨架：t() 查表 / 插值 / 缺失回退 + applyI18n() 静态节点应用。
// 设计约束：无依赖、零网络请求、零定时器、零轮询；字典由 index.html 同步加载，
// 故 t() 在首帧即可用，不会有异步 fetch 造成的文案闪烁。
// 后续加语言包：扩 K.LANG 并按用户偏好设置 K.LOCALE，t() 契约不变。
(function (root) {
  'use strict';
  var K = root.KQK = root.KQK || {};
  var FALLBACK = ['zh-CN'];                 // 回退链：目标 locale → 默认中文
  var missing = Object.create(null);
  var warned = false;

  function dictionary(locale) {
    var all = K.LANG || {};
    return all[locale] || null;
  }

  function lookup(key) {
    var chain = [K.LOCALE || 'zh-CN'].concat(FALLBACK);
    for (var i = 0; i < chain.length; i++) {
      var d = dictionary(chain[i]);
      if (d && Object.prototype.hasOwnProperty.call(d, key)) return d[key];
    }
    return null;
  }

  // 命中则替换 {name} 占位；未命中绝不返回 key 本身，
  // 而是返回调用方给的 _fallback 或空串，并把缺失 key 记入 K.I18N_MISSING。
  function t(key, params) {
    var raw = lookup(key);
    if (raw === null) {
      missing[key] = true;
      return (params && typeof params._fallback === 'string') ? params._fallback : '';
    }
    if (!params) return raw;
    return String(raw).replace(/\{(\w+)\}/g, function (whole, name) {
      return Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : whole;
    });
  }

  // v1.7.0：文本 + 属性双通道。中文模式下字典值与 HTML 原值逐字一致，DOM 零差异。
  // v1.7.3：新增 data-i18n-en（仅英文态覆盖）——用于含 <code> 等内联标记的中文段落，
  // 中文态保留原 HTML 一字不动；首次切英文前缓存原 innerHTML，切回中文原样复原。
  // 未命中时保留节点原有文本 / 属性（渐进迁移期兜底）。
  var CHANNELS = [
    ['data-i18n', null],
    ['data-i18n-en', null, true],
    ['data-i18n-tip', 'data-tip'],
    ['data-i18n-aria', 'aria-label'],
    ['data-i18n-ph', 'placeholder']
  ];
  function applyI18n(scope) {
    var rootNode = scope || document;
    var isEn = (K.LOCALE || 'zh-CN') === 'en';
    for (var c = 0; c < CHANNELS.length; c++) {
      var attr = CHANNELS[c][0], target = CHANNELS[c][1], enOnly = CHANNELS[c][2];
      var nodes = rootNode.querySelectorAll('[' + attr + ']');
      for (var i = 0; i < nodes.length; i++) {
        var el = nodes[i];
        if (enOnly) {
          if (isEn) {
            if (!el.hasAttribute('data-i18n-en-orig')) {
              el.setAttribute('data-i18n-en-orig', el.innerHTML);
            }
            var enText = t(el.getAttribute(attr));
            if (enText !== '') el.textContent = enText;
          } else if (el.hasAttribute('data-i18n-en-orig')) {
            el.innerHTML = el.getAttribute('data-i18n-en-orig');
            el.removeAttribute('data-i18n-en-orig');
          }
          continue;
        }
        var text = t(el.getAttribute(attr));
        if (text !== '') {
          if (target) el.setAttribute(target, text);
          else el.textContent = text;
        } else if (attr === 'data-i18n-tip' && target && el.hasAttribute(target)) {
          // 英文限定 tooltip 切回中文后清除残留，保持中文态 DOM 零变化。
          el.removeAttribute(target);
        }
      }
    }
    flushI18nMissing();
  }

  // 语言档位（zh-CN / system / en）+ 系统 locale → 实际生效 locale。
  function effectiveLocale(language, systemLocale) {
    if (language === 'en') return 'en';
    if (language === 'zh-CN') return 'zh-CN';
    return systemLocale === 'en' ? 'en' : 'zh-CN';
  }

  // 汇总一次，避免运行期刷屏；K.I18N_MISSING 仍持续记录，供离线断言与诊断读取。
  function flushI18nMissing() {
    if (warned) return;
    var keys = Object.keys(missing);
    if (!keys.length) return;
    warned = true;
    if (root.console && typeof root.console.warn === 'function') {
      root.console.warn('[i18n] 缺失文案 key：' + keys.join(', '));
    }
  }

  K.t = t;
  K.applyI18n = applyI18n;
  K.effectiveLocale = effectiveLocale;
  K.flushI18nMissing = flushI18nMissing;
  K.I18N_MISSING = missing;
})(window);
