package com.hooman.hbook

/**
 * JavaScript pager injected into each EPUB chapter.
 *
 * Scroll mode restores/records a character-offset anchor inside the chapter.
 * Paged modes use CSS multi-column layout where one column is one page, advance
 * with translateX, and expose page turns/anchors to Kotlin through HbookPager.
 */
internal object ReaderPagerJs {
    val source: String = """
(function () {
  var mode = window.__HBOOK_MODE__ || 'scroll';
  var paged = mode === 'paged_ltr' || mode === 'paged_rtl';
  var rtl = mode === 'paged_rtl';
  var generation = Number(window.__HBOOK_GEN__ || 0);
  var startAnchor = Number(window.__HBOOK_START_ANCHOR__ || 0);
  var body = document.body;
  var html = document.documentElement;
  var index = null;
  var ready = false;
  var currentPage = 0;
  var pageCount = 1;
  var stride = 1;
  var lastAnchorValue = 0;
  var scrollTimer = 0;
  var resizeTimer = 0;

  function callBridge(name, args) {
    try {
      if (!window.Hbook) return;
      var fn = Hbook[name];
      if (typeof fn === 'function') {
        fn.apply(Hbook, args);
      } else if (name === 'selection' && typeof Hbook.selected === 'function') {
        Hbook.selected(args[0]);
      }
    } catch (e) {}
  }

  function ensureIndex() {
    if (index) return index;
    var entries = [];
    var map = new Map();
    var total = 0;
    if (body) {
      var walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT, null);
      var node;
      while ((node = walker.nextNode())) {
        var parent = node.parentNode;
        if (parent && parent.nodeName &&
            /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/i.test(parent.nodeName)) {
          continue;
        }
        var value = node.nodeValue || '';
        if (!value.length) continue;
        var entry = { node: node, start: total, end: total + value.length };
        entries.push(entry);
        map.set(node, entry);
        total += value.length;
      }
    }
    index = { entries: entries, map: map, total: total };
    return index;
  }

  function locate(offset) {
    var idx = ensureIndex();
    if (!idx.entries.length) return null;
    var target = Math.max(0, Math.min(offset, idx.total - 1));
    var lo = 0;
    var hi = idx.entries.length - 1;
    while (lo <= hi) {
      var mid = (lo + hi) >> 1;
      var entry = idx.entries[mid];
      if (target < entry.start) hi = mid - 1;
      else if (target >= entry.end) lo = mid + 1;
      else return { node: entry.node, offset: target - entry.start };
    }
    return null;
  }

  function rectOfChar(offset) {
    var idx = ensureIndex();
    if (!idx.entries.length) return null;
    var start = Math.max(0, Math.min(offset, idx.total - 1));
    for (var i = 0; i < 80 && start + i < idx.total; i++) {
      var point = locate(start + i);
      if (!point) continue;
      var range = document.createRange();
      var len = point.node.nodeValue.length;
      var from = Math.min(point.offset, len);
      var to = Math.min(from + 1, len);
      try {
        range.setStart(point.node, from);
        range.setEnd(point.node, to);
      } catch (e) {
        continue;
      }
      var rects = range.getClientRects();
      var rect = rects && rects.length ? rects[0] : range.getBoundingClientRect();
      if (rect && (rect.width > 0 || rect.height > 0)) {
        return { rect: rect, offset: start + i };
      }
    }
    return null;
  }

  function lastCharRect() {
    var idx = ensureIndex();
    for (var i = idx.entries.length - 1; i >= 0; i--) {
      var entry = idx.entries[i];
      var value = entry.node.nodeValue || '';
      for (var k = value.length - 1; k >= 0; k--) {
        if (!/\s/.test(value.charAt(k))) {
          return rectOfChar(entry.start + k);
        }
      }
    }
    return null;
  }

  function offsetForPoint(container, offset) {
    if (!container) return -1;
    if (container.nodeType === 3) {
      var idx = ensureIndex();
      var entry = idx.map.get(container);
      if (entry) return entry.start + Math.min(offset, container.nodeValue.length);
    }
    try {
      var range = document.createRange();
      range.setStart(body, 0);
      range.setEnd(container, offset);
      return range.toString().length;
    } catch (e) {
      return -1;
    }
  }

  function selectionInfo() {
    var result = {
      text: '', start: -1, end: -1,
      left: 0, top: 0, right: 0, bottom: 0
    };
    var selection = window.getSelection ? window.getSelection() : null;
    if (!selection || !selection.rangeCount) return result;
    var text = selection.toString().replace(/\s+/g, ' ').trim();
    if (!text) return result;
    result.text = text;
    var range = selection.getRangeAt(0);
    result.start = offsetForPoint(range.startContainer, range.startOffset);
    result.end = offsetForPoint(range.endContainer, range.endOffset);
    var rects = range.getClientRects();
    var left = Infinity;
    var top = Infinity;
    var right = -Infinity;
    var bottom = -Infinity;
    if (rects && rects.length) {
      for (var i = 0; i < rects.length; i++) {
        var r = rects[i];
        if (r.width <= 0 && r.height <= 0) continue;
        if (r.left < left) left = r.left;
        if (r.top < top) top = r.top;
        if (r.right > right) right = r.right;
        if (r.bottom > bottom) bottom = r.bottom;
      }
    }
    if (!isFinite(left)) {
      var br = range.getBoundingClientRect();
      left = br.left;
      top = br.top;
      right = br.right;
      bottom = br.bottom;
    }
    result.left = isFinite(left) ? left : 0;
    result.top = isFinite(top) ? top : 0;
    result.right = isFinite(right) ? right : 0;
    result.bottom = isFinite(bottom) ? bottom : 0;
    return result;
  }

  function viewport() {
    return {
      w: Math.max(1, html.clientWidth || window.innerWidth || 1),
      h: Math.max(1, html.clientHeight || window.innerHeight || 1)
    };
  }

  function resetTransform() {
    if (body) body.style.transform = 'translateX(0px)';
  }

  function applyTransform(page) {
    if (!body) return;
    var offset = rtl ? stride * page : -stride * page;
    body.style.transform = 'translateX(' + offset + 'px)';
  }

  function applyPagedSizes() {
    if (!body) return;
    var vp = viewport();
    body.style.boxSizing = 'border-box';
    body.style.width = vp.w + 'px';
    body.style.height = vp.h + 'px';
    body.style.columnWidth = vp.w + 'px';
    body.style.webkitColumnWidth = vp.w + 'px';
    var cs = window.getComputedStyle(body);
    var padL = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.borderLeftWidth) || 0);
    var padR = (parseFloat(cs.paddingRight) || 0) + (parseFloat(cs.borderRightWidth) || 0);
    // One column plus the gap spans exactly the viewport width:
    // column width = vp.w - gap, so advance stride = column + gap = vp.w.
    var gap = padL + padR;
    body.style.columnGap = gap + 'px';
    body.style.webkitColumnGap = gap + 'px';
    body.style.columnFill = 'auto';
    body.style.webkitColumnFill = 'auto';
    stride = Math.max(1, vp.w);
  }

  function geometry() {
    var rect = body.getBoundingClientRect();
    var cs = window.getComputedStyle(body);
    var padL = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.borderLeftWidth) || 0);
    var padR = (parseFloat(cs.paddingRight) || 0) + (parseFloat(cs.borderRightWidth) || 0);
    stride = Math.max(1, viewport().w);
    return { left: rect.left + padL, right: rect.right - padR, width: stride };
  }

  function pageIndexForRect(rect, geom) {
    if (!rect) return 0;
    var mid = rect.left + rect.width / 2;
    if (rtl) {
      return Math.max(0, Math.floor((geom.right - mid) / geom.width));
    }
    return Math.max(0, Math.floor((mid - geom.left) / geom.width));
  }

  function lastClientRect(element) {
    if (!element) return null;
    var rects = element.getClientRects ? element.getClientRects() : null;
    if (rects && rects.length) {
      for (var i = rects.length - 1; i >= 0; i--) {
        if (rects[i].width > 0 || rects[i].height > 0) return rects[i];
      }
    }
    var rect = element.getBoundingClientRect ? element.getBoundingClientRect() : null;
    if (rect && (rect.width > 0 || rect.height > 0)) return rect;
    return null;
  }

  function measurePageCount(geom) {
    var lastIdx = 0;
    var last = lastCharRect();
    if (last) lastIdx = Math.max(lastIdx, pageIndexForRect(last.rect, geom));
    if (body && body.querySelectorAll) {
      var media = body.querySelectorAll('img,svg,video,canvas,figure,table,pre');
      for (var i = Math.max(0, media.length - 8); i < media.length; i++) {
        var r = lastClientRect(media[i]);
        if (!r) continue;
        if (r.width > geom.width * 1.5) continue;
        lastIdx = Math.max(lastIdx, pageIndexForRect(r, geom));
      }
    }
    return lastIdx + 1;
  }

  function pageForOffset(offset) {
    if (offset <= 0 || pageCount <= 1) return 0;
    var found = rectOfChar(offset);
    if (!found) return 0;
    return Math.max(0, Math.min(pageCount - 1, pageIndexForRect(found.rect, geometry())));
  }

  function firstOffsetOfPage(page, geom) {
    var idx = ensureIndex();
    if (!idx.entries.length || page <= 0) return 0;
    var lo = 0;
    var hi = idx.total - 1;
    var result = idx.total - 1;
    while (lo <= hi) {
      var mid = (lo + hi) >> 1;
      var found = rectOfChar(mid);
      if (!found) {
        lo = mid + 1;
        continue;
      }
      var p = pageIndexForRect(found.rect, geom);
      if (p >= page) {
        result = found.offset;
        hi = mid - 1;
      } else {
        lo = found.offset + 1;
      }
    }
    return Math.max(0, result);
  }

  function currentAnchor() {
    if (!paged) return anchorForScroll();
    if (!ready) return lastAnchorValue;
    resetTransform();
    var geom = geometry();
    var offset = firstOffsetOfPage(currentPage, geom);
    applyTransform(currentPage);
    return offset;
  }

  function relayout(fixedAnchor) {
    var hasFixed = !(fixedAnchor === null || fixedAnchor === undefined);
    // Keep the last known character anchor in both modes so reflow caused by
    // late images, fonts or window resize restores the same reading position.
    var anchor = hasFixed ? fixedAnchor : (ready ? lastAnchorValue : startAnchor);
    if (!paged) {
      var previous = lastAnchorValue;
      var restoredAnchor = restoreScroll(anchor);
      lastAnchorValue = restoredAnchor;
      ready = true;
      if (restoredAnchor !== previous) {
        callBridge('anchor', [generation, restoredAnchor]);
      }
      return;
    }
    applyPagedSizes();
    resetTransform();
    var geom = geometry();
    pageCount = Math.max(1, measurePageCount(geom));
    var page;
    if (anchor < 0) {
      page = pageCount - 1;
    } else if (anchor > 0) {
      page = pageForOffset(anchor);
    } else {
      page = 0;
    }
    page = Math.max(0, Math.min(page, pageCount - 1));
    var actualAnchor = firstOffsetOfPage(page, geom);
    currentPage = page;
    lastAnchorValue = actualAnchor;
    applyTransform(page);
    ready = true;
    callBridge('pager', [generation, currentPage, pageCount, actualAnchor]);
  }

  function goToPage(page) {
    if (!paged || !ready || pageCount <= 0) return;
    var target = Math.max(0, Math.min(page, pageCount - 1));
    if (target === currentPage) return;
    resetTransform();
    var geom = geometry();
    var actualAnchor = firstOffsetOfPage(target, geom);
    currentPage = target;
    lastAnchorValue = actualAnchor;
    applyTransform(target);
    callBridge('pager', [generation, currentPage, pageCount, actualAnchor]);
  }

  function anchorForScroll() {
    var idx = ensureIndex();
    if (!idx.entries.length) return 0;
    if ((window.scrollY || 0) <= 0.5) return 0;
    var lo = 0;
    var hi = idx.total - 1;
    var result = 0;
    while (lo <= hi) {
      var mid = (lo + hi) >> 1;
      var found = rectOfChar(mid);
      if (!found) {
        lo = mid + 1;
        continue;
      }
      if (found.rect.bottom > 1) {
        result = found.offset;
        hi = mid - 1;
      } else {
        lo = found.offset + 1;
      }
    }
    return result;
  }

  function restoreScroll(anchor) {
    if (!body) return 0;
    var idx = ensureIndex();
    if (!idx.entries.length) return 0;
    var target = Math.max(0, Math.min(anchor, idx.total - 1));
    if (target <= 0) {
      window.scrollTo(0, 0);
      return 0;
    }
    var found = rectOfChar(target);
    if (!found) {
      window.scrollTo(0, 0);
      return 0;
    }
    var y = found.rect.top + (window.scrollY || 0);
    window.scrollTo(0, Math.max(0, y));
    return found.offset;
  }

  function onScroll() {
    if (paged || !ready) return;
    if (scrollTimer) clearTimeout(scrollTimer);
    scrollTimer = setTimeout(function () {
      scrollTimer = 0;
      var anchor = anchorForScroll();
      if (anchor !== lastAnchorValue) {
        lastAnchorValue = anchor;
        callBridge('anchor', [generation, anchor]);
      }
    }, 120);
  }

  function onResize() {
    if (!paged || !ready) return;
    if (resizeTimer) clearTimeout(resizeTimer);
    resizeTimer = setTimeout(function () {
      resizeTimer = 0;
      relayout(null);
    }, 150);
  }

  function watchAssets() {
    var images = document.images || [];
    var pending = [];
    var settle = function () { relayout(null); };
    for (var i = 0; i < images.length; i++) {
      (function (img) {
        if (!img.complete) {
          pending.push(new Promise(function (resolve) {
            var done = function () { settle(); resolve(); };
            img.addEventListener('load', done, { once: true });
            img.addEventListener('error', done, { once: true });
          }));
        } else {
          img.addEventListener('load', settle);
          img.addEventListener('error', settle);
        }
      })(images[i]);
    }
    var fonts = (document.fonts && document.fonts.ready)
      ? document.fonts.ready.catch(function () {})
      : Promise.resolve();
    Promise.all([fonts].concat(pending)).then(settle).catch(settle);
    window.addEventListener('load', settle);
  }

  function debounceRelayout() {
    if (!ready) return;
    if (resizeTimer) clearTimeout(resizeTimer);
    resizeTimer = setTimeout(function () {
      resizeTimer = 0;
      relayout(null);
    }, 100);
  }

  window.HbookPager = {
    goToPage: goToPage,
    next: function () { goToPage(currentPage + 1); },
    prev: function () { goToPage(currentPage - 1); },
    capture: function () {
      if (!paged) {
        var a = anchorForScroll();
        lastAnchorValue = a;
        return a;
      }
      if (!ready) return lastAnchorValue;
      return currentAnchor();
    },
    selectionInfo: selectionInfo,
    relayout: function () { relayout(null); }
  };

  if (paged) {
    relayout(startAnchor);
    window.addEventListener('resize', onResize);
    watchAssets();
  } else {
    var restored = restoreScroll(startAnchor);
    lastAnchorValue = restored;
    ready = true;
    window.addEventListener('scroll', onScroll, { passive: true });
    window.addEventListener('resize', debounceRelayout);
    callBridge('anchor', [generation, restored]);
    watchAssets();
  }
})();
    """.trimIndent()
}
