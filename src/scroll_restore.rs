//! 投稿詳細や画像ビューアから戻ったときのスクロール位置を復元する初期化スクリプト。
//!
//! X / Bluesky は SPA で、戻るとタイムラインの DOM が作り直されるため
//! WKWebView 標準の履歴復元では元の位置に戻らない。クリック時に投稿の識別子と
//! 画面内オフセットを保存し、popstate 後に投稿要素が現れるまで補正する。

/// スクロール位置復元を有効にする初期化スクリプト。
///
/// 保存先は URL ごと。クリック時点で現在の URL の位置を記録し、
/// 戻る・進むの popstate で記録がある URL に戻ったときだけ復元する。
/// Why not ページのスクロール量だけを保存するか: 仮想スクロールで高さが
/// 確定する前にスクロールしても位置がずれるため、投稿要素を目印にする。
pub const SCROLL_RESTORE_SCRIPT: &str = r#"
(function () {
  if (window.__snsScrollRestoreInstalled) return;
  window.__snsScrollRestoreInstalled = true;
  window.__snsScrollRestoring = false;

  var STORAGE_KEY = 'sns-scroll-restore:v1';
  var MAX_ENTRIES = 40;
  var POST_SELECTOR =
    'article, [data-testid="tweet"], [data-testid^="feedItem-by-"], [data-testid^="postThreadItem-by-"]';
  var STABLE_TOLERANCE = 3;
  var snapshots = loadSnapshots();
  var lastSavedAt = 0;
  var restoreToken = 0;

  try {
    history.scrollRestoration = 'manual';
  } catch (error) {}

  function loadSnapshots() {
    try {
      var raw = sessionStorage.getItem(STORAGE_KEY);
      if (raw) {
        var parsed = JSON.parse(raw);
        if (parsed && typeof parsed === 'object') {
          return parsed;
        }
      }
    } catch (error) {}
    return {};
  }

  function persistSnapshots() {
    try {
      sessionStorage.setItem(STORAGE_KEY, JSON.stringify(snapshots));
    } catch (error) {}
  }

  function pageKey(href) {
    try {
      var url = new URL(href || location.href, location.href);
      return url.origin + url.pathname + url.search;
    } catch (error) {
      return location.pathname + location.search;
    }
  }

  function saveSnapshot(key, snapshot) {
    snapshot.savedAt = Date.now();
    snapshots[key] = snapshot;
    lastSavedAt = snapshot.savedAt;
    var keys = Object.keys(snapshots);
    if (keys.length > MAX_ENTRIES) {
      keys.sort(function (a, b) {
        return (snapshots[a].savedAt || 0) - (snapshots[b].savedAt || 0);
      });
      for (var i = 0; i < keys.length - MAX_ENTRIES; i++) {
        delete snapshots[keys[i]];
      }
    }
    persistSnapshots();
  }

  function isScrollable(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el === document.body || el === document.documentElement) return false;
    if (el.scrollHeight <= el.clientHeight + 4) return false;
    var style = window.getComputedStyle(el);
    var overflowY = style.overflowY;
    return overflowY === 'auto' || overflowY === 'scroll' || overflowY === 'overlay';
  }

  function findScrollContainer() {
    var posts = document.querySelectorAll(POST_SELECTOR);
    var seen = [];
    var limit = Math.min(posts.length, 12);
    for (var i = 0; i < limit; i++) {
      var node = posts[i].parentElement;
      var depth = 0;
      while (
        node &&
        node !== document.body &&
        node !== document.documentElement &&
        depth < 12
      ) {
        if (seen.indexOf(node) < 0 && isScrollable(node)) {
          seen.push(node);
        }
        node = node.parentElement;
        depth++;
      }
    }
    if (!seen.length) return null;
    var scrolled = seen.filter(function (el) {
      return el.scrollTop > 0;
    });
    var pool = scrolled.length ? scrolled : seen;
    pool.sort(function (a, b) {
      if (scrolled.length) return b.scrollTop - a.scrollTop;
      return b.scrollHeight - a.scrollHeight;
    });
    return pool[0] || null;
  }

  function getScrollTop(scroller) {
    if (scroller) return scroller.scrollTop;
    return (
      window.scrollY ||
      document.documentElement.scrollTop ||
      document.body.scrollTop ||
      0
    );
  }

  function setScrollTop(scroller, top) {
    var next = Math.max(0, top);
    if (scroller) {
      scroller.scrollTop = next;
    } else {
      window.scrollTo(0, next);
    }
  }

  function visualTop(el, scroller) {
    var rect = el.getBoundingClientRect();
    var origin = scroller ? scroller.getBoundingClientRect().top : 0;
    return rect.top - origin;
  }

  function anchorKeyFromHref(href) {
    if (!href) return null;
    try {
      var url = new URL(href, location.href);
      if (url.protocol !== 'http:' && url.protocol !== 'https:') return null;
      var x = url.pathname.match(/\/status(?:es)?\/(\d+)/);
      if (x) return 'x-status:' + x[1];
      var bluesky = url.pathname.match(/\/profile\/[^/]+\/post\/([^/?#]+)/);
      if (bluesky) return 'bsky-post:' + bluesky[1];
    } catch (error) {}
    return null;
  }

  function anchorKeyForElement(el) {
    if (!el) return null;
    if (el.matches && el.matches('a[href]')) {
      var own = anchorKeyFromHref(el.getAttribute('href'));
      if (own) return own;
    }
    var links = el.querySelectorAll('a[href]');
    for (var i = 0; i < links.length; i++) {
      var key = anchorKeyFromHref(links[i].getAttribute('href'));
      if (key) return key;
    }
    return null;
  }

  function findPostElement(target) {
    if (!target || !target.closest) return null;
    var el = target.closest(POST_SELECTOR);
    if (el) {
      if (anchorKeyForElement(el)) return el;
      var outer = el.parentElement;
      while (outer && outer !== document.body) {
        if (
          outer.matches &&
          outer.matches(POST_SELECTOR) &&
          anchorKeyForElement(outer)
        ) {
          return outer;
        }
        outer = outer.parentElement;
      }
      return el;
    }
    var link = target.closest('a[href]');
    if (link && anchorKeyFromHref(link.getAttribute('href'))) {
      return (
        link.closest(
          '[data-testid="cellInnerDiv"], [data-testid^="feedItem-by-"], [role="article"]'
        ) || link
      );
    }
    return null;
  }

  function findPostCandidates(anchor) {
    if (!anchor || !anchor.key) return [];
    var links = document.querySelectorAll(
      'a[href*="/status/"], a[href*="/statuses/"], a[href*="/post/"]'
    );
    var result = [];
    for (var i = 0; i < links.length; i++) {
      if (anchorKeyFromHref(links[i].getAttribute('href')) !== anchor.key) continue;
      var el = links[i].closest(POST_SELECTOR);
      if (!el) continue;
      if (result.indexOf(el) < 0) result.push(el);
    }
    return result;
  }

  function snapshotCurrent(anchorEl) {
    var scroller = findScrollContainer();
    var anchor = null;
    if (anchorEl) {
      var key = anchorKeyForElement(anchorEl);
      if (key) {
        anchor = { key: key, offset: visualTop(anchorEl, scroller) };
      }
    }
    saveSnapshot(pageKey(location.href), {
      scrollTop: getScrollTop(scroller),
      anchor: anchor,
    });
  }

  document.addEventListener(
    'click',
    function (event) {
      if (event.button && event.button !== 0) return;
      var post = findPostElement(event.target);
      if (!post) return;
      if (!anchorKeyForElement(post)) return;
      snapshotCurrent(post);
    },
    true
  );

  var originalPushState = history.pushState;
  history.pushState = function (state, title, url) {
    var before = pageKey(location.href);
    var after = before;
    if (url != null) {
      try {
        after = pageKey(new URL(String(url), location.href).href);
      } catch (error) {}
    }
    // Why not 常に保存するか: クリック直後に保存した投稿の目印を
    // pushState が上書きしないようにするため。
    if (after !== before && Date.now() - lastSavedAt > 1000) {
      snapshotCurrent(null);
    }
    return originalPushState.apply(this, arguments);
  };

  function startRestore(snapshot) {
    restoreToken += 1;
    var token = restoreToken;
    window.__snsScrollRestoring = true;
    var startedAt = Date.now();
    var startKey = pageKey(location.href);
    var cancelled = false;
    var stableFrames = 0;

    function cancelOnUser(event) {
      if (Date.now() - startedAt < 120) return;
      if (event && event.type === 'wheel') {
        if (
          Math.abs(event.deltaY) < 1 ||
          Math.abs(event.deltaY) <= Math.abs(event.deltaX)
        ) {
          return;
        }
      }
      cancelled = true;
    }

    window.addEventListener('wheel', cancelOnUser, true);
    window.addEventListener('touchstart', cancelOnUser, true);
    window.addEventListener('mousedown', cancelOnUser, true);
    window.addEventListener('keydown', cancelOnUser, true);

    // Why not 世代チェックと一緒に解除するか: 新しい復元に置き換えられた
    // 古い復元のリスナーも必ず外さないと、中断のたびに window に残り続ける。
    function detach() {
      window.removeEventListener('wheel', cancelOnUser, true);
      window.removeEventListener('touchstart', cancelOnUser, true);
      window.removeEventListener('mousedown', cancelOnUser, true);
      window.removeEventListener('keydown', cancelOnUser, true);
    }

    function finish() {
      detach();
      if (token !== restoreToken) return;
      window.__snsScrollRestoring = false;
    }

    function step() {
      if (token !== restoreToken) {
        detach();
        return;
      }
      if (cancelled || pageKey(location.href) !== startKey) {
        finish();
        return;
      }
      var scroller = findScrollContainer();
      var candidates = snapshot.anchor
        ? findPostCandidates(snapshot.anchor)
        : [];
      if (candidates.length) {
        var best = null;
        var bestDiff = Infinity;
        for (var i = 0; i < candidates.length; i++) {
          var rect = candidates[i].getBoundingClientRect();
          if (rect.height <= 0) continue;
          var diff = Math.abs(
            visualTop(candidates[i], scroller) - snapshot.anchor.offset
          );
          if (diff < bestDiff) {
            bestDiff = diff;
            best = candidates[i];
          }
        }
        if (best) {
          var delta = visualTop(best, scroller) - snapshot.anchor.offset;
          if (Math.abs(delta) > STABLE_TOLERANCE) {
            setScrollTop(scroller, getScrollTop(scroller) + delta);
          }
          var residual = visualTop(best, scroller) - snapshot.anchor.offset;
          if (Math.abs(residual) <= STABLE_TOLERANCE) {
            stableFrames++;
          } else {
            stableFrames = 0;
          }
        } else {
          stableFrames = 0;
        }
      } else {
        var current = getScrollTop(scroller);
        if (Math.abs(current - snapshot.scrollTop) > 1) {
          setScrollTop(scroller, snapshot.scrollTop);
        }
        if (snapshot.anchor) {
          // 投稿の目印を保存しているのにまだ DOM に無い場合は、
          // 仮想スクロールの描画待ちとして補正を続ける。
          stableFrames = 0;
        } else if (Math.abs(getScrollTop(scroller) - snapshot.scrollTop) <= 1) {
          stableFrames++;
        } else {
          stableFrames = 0;
        }
      }
      if (stableFrames >= 20) {
        finish();
        return;
      }
      if (Date.now() - startedAt >= 5000) {
        finish();
        return;
      }
      requestAnimationFrame(step);
    }

    requestAnimationFrame(step);
  }

  window.addEventListener('popstate', function () {
    var key = pageKey(location.href);
    var snapshot = snapshots[key];
    if (!snapshot) return;
    startRestore(snapshot);
  });
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_restores_on_popstate_with_post_anchor() {
        let script = SCROLL_RESTORE_SCRIPT;
        assert!(script.contains("addEventListener('popstate'"));
        assert!(script.contains("history.scrollRestoration = 'manual'"));
        assert!(script.contains("x-status:"));
        assert!(script.contains("bsky-post:"));
        assert!(script.contains("__snsScrollRestoring"));
        assert!(script.contains("sessionStorage"));
        assert!(script.contains("visualTop"));
        assert!(script.contains("snapshot.scrollTop"));
    }

    #[test]
    fn script_saves_on_click_and_push_state() {
        let script = SCROLL_RESTORE_SCRIPT;
        assert!(script.contains("document.addEventListener("));
        assert!(script.contains("originalPushState"));
        assert!(script.contains("snapshotCurrent(post)"));
        assert!(script.contains("findPostCandidates"));
    }
}
