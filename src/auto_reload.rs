/// DOM操作で共通して使うテキスト正規化ヘルパー。
pub(crate) const NORM_HELPERS_JS: &str = r#"
const norm = (el) =>
  (((el && (el.innerText || el.textContent)) || '').replace(/\s+/g, ' ').trim());
const textsOf = (el) => {
  const texts = [norm(el)];
  const aria = el.getAttribute && el.getAttribute('aria-label');
  if (aria) {
    texts.push(aria.replace(/\s+/g, ' ').trim());
  }
  return texts.filter((text) => text.length > 0);
};
"#;

/// 「N件のポストを表示」ピルのクリック対象要素を探す共通部品。
///
/// DOM構造の変化に備え、テキストの完全一致を基本とし、無ければ部分一致に緩める。
/// 一致要素が複数ある場合は最短（最も内側）を選び、同長なら子要素を優先する。
/// 祖先要素をクリックしても子要素のボタンは反応しないため。
pub(crate) const PILL_DETECT_JS: &str = r#"
const findPillTarget = () => {
  const pillPatterns = [
    /^\d[\d,]*\s*件のポストを表示$/,
    /^\d[\d,]*\s*件のポストがあります$/,
    /^\d[\d,]*\s+posts?(\s+to\s+show)?$/i,
  ];
  const pillLoose = /件のポストを表示|件のポストがあります|posts?\s+(to\s+)?show/i;
  const candidates = Array.from(
    document.querySelectorAll('button, [role="button"], a, div, span, li')
  );
  let matches = candidates.filter((node) =>
    textsOf(node).some((text) => pillPatterns.some((pattern) => pattern.test(text)))
  );
  if (!matches.length) {
    matches = candidates.filter((node) =>
      textsOf(node).some((text) => pillLoose.test(text))
    );
  }
  if (!matches.length) {
    return null;
  }
  matches.sort((a, b) => {
    const lengthDelta =
      (a.textContent || '').trim().length - (b.textContent || '').trim().length;
    if (lengthDelta !== 0) {
      return lengthDelta;
    }
    if (a.contains(b)) {
      return 1;
    }
    if (b.contains(a)) {
      return -1;
    }
    return 0;
  });
  const target = matches[0];
  return (target.closest && target.closest('button, [role="button"], a')) || target;
};
"#;

/// ホームアイコンのリンクを探す共通部品。testid・aria-label・nav内・テキストの順に試す。
pub(crate) const HOME_LINK_JS: &str = r#"
const findHomeLink = () => {
  const anchors = Array.from(document.querySelectorAll('a'));
  return (
    document.querySelector('a[data-testid="AppTabBar_Home_Link"]') ||
    anchors.find((anchor) =>
      /ホーム|^Home$/i.test(anchor.getAttribute('aria-label') || '')
    ) ||
    anchors.find((anchor) => anchor.pathname === '/home' && anchor.closest('nav')) ||
    anchors.find(
      (anchor) =>
        anchor.pathname === '/home' &&
        (norm(anchor) === 'ホーム' || /^Home$/i.test(norm(anchor)))
    ) ||
    null
  );
};
const homeLinkStrategy = (link) => {
  if (!link) {
    return null;
  }
  if (link.getAttribute('data-testid') === 'AppTabBar_Home_Link') {
    return 'testid';
  }
  if (/ホーム|^Home$/i.test(link.getAttribute('aria-label') || '')) {
    return 'aria-label';
  }
  if (link.closest('nav')) {
    return 'nav';
  }
  return 'text';
};
"#;

/// ホーム画面のタブを探す共通部品。role="tab" を基本とし、tablist内・画面上部の要素も探す。
/// `norm` が定義済みであることを前提とする。
pub(crate) const TAB_DETECT_JS: &str = r#"
const findTabTarget = (wanted) => {
  const matchesLabel = (el) => {
    const texts = [
      norm(el),
      ((el.getAttribute && el.getAttribute('aria-label')) || '')
        .replace(/\s+/g, ' ')
        .trim(),
    ];
    return wanted.some((label) => texts.some((text) => text.includes(label)));
  };
  const seen = new Set();
  const primary = Array.from(
    document.querySelectorAll('[role="tab"], [aria-selected]')
  ).filter((el) => (seen.has(el) ? false : (seen.add(el), true)));
  let target = primary.find(matchesLabel);
  if (!target) {
    target = Array.from(
      document.querySelectorAll(
        '[role="tablist"] a, [role="tablist"] button, [role="tablist"] div, [role="tablist"] span'
      )
    ).find(matchesLabel);
  }
  if (!target) {
    target = Array.from(document.querySelectorAll('a, button, div, span')).find(
      (el) => matchesLabel(el) && el.getBoundingClientRect().top < 400
    );
  }
  return target || null;
};
const tabIsSelected = (el) => {
  if (!el) {
    return false;
  }
  if (el.getAttribute('aria-selected') === 'true') {
    return true;
  }
  // data-active 等の汎用属性はタブ文脈でのみ選択中とみなす（誤検出を避けるため）。
  const inTabContext = !!(
    el.closest && el.closest('[role="tab"], [data-testid="homeScreenFeedTabs"]')
  );
  if (
    inTabContext &&
    (el.getAttribute('data-active') === 'true' ||
      el.getAttribute('data-selected') === 'true' ||
      el.getAttribute('aria-current') === 'true')
  ) {
    return true;
  }
  const owner = el.closest && el.closest('[aria-selected]');
  return !!owner && owner.getAttribute('aria-selected') === 'true';
};
const tabIsExpanded = (el) => {
  if (!el) {
    return false;
  }
  if (el.getAttribute && el.getAttribute('aria-expanded') === 'true') {
    return true;
  }
  const owner = el.closest && el.closest('[aria-expanded]');
  if (owner && owner.getAttribute('aria-expanded') === 'true') {
    return true;
  }
  return !!(
    el.querySelector && el.querySelector('[aria-expanded="true"]')
  );
};
const TAB_DROPDOWN_STYLE_ID = '__snsTabDropdownHidden';
const TAB_DROPDOWN_SELECTOR =
  '[role="menu"], [role="listbox"], [role="menuitemradio"], [role="menuitem"], [role="option"], [data-radix-popper-content-wrapper], [data-testid="Dropdown"]';
const setTabDropdownHidden = (hidden) => {
  const style = document.getElementById(TAB_DROPDOWN_STYLE_ID);
  if (!hidden) {
    if (style) {
      style.remove();
    }
    return;
  }
  if (style) {
    return;
  }
  const nextStyle = document.createElement('style');
  nextStyle.id = TAB_DROPDOWN_STYLE_ID;
  nextStyle.textContent =
    TAB_DROPDOWN_SELECTOR + ' { visibility: hidden !important; opacity: 0 !important; }';
  (document.head || document.documentElement).appendChild(nextStyle);
};
const blurTab = (el) => {
  if (!el) {
    return;
  }
  const active = document.activeElement;
  if (
    active &&
    active !== document.body &&
    (active === el || (el.contains && el.contains(active)))
  ) {
    if (active.blur) {
      active.blur();
    }
  }
  if (el.blur) {
    el.blur();
  }
};
const clickTabQuietly = (el) => {
  if (!el) {
    return;
  }
  setTabDropdownHidden(true);
  el.click();
  blurTab(el);
};
const restoreTabDropdownAfterClose = (tab) => {
  if (!document.getElementById(TAB_DROPDOWN_STYLE_ID)) {
    return;
  }
  const startedAt = Date.now();
  const check = () => {
    const menuOpen = !!document.querySelector(TAB_DROPDOWN_SELECTOR);
    if (!tabIsExpanded(tab) && !menuOpen) {
      setTabDropdownHidden(false);
      return;
    }
    if (Date.now() - startedAt > 2000) {
      setTabDropdownHidden(false);
      return;
    }
    setTimeout(check, 50);
  };
  setTimeout(check, 0);
};
"#;

/// 先頭判定。ウィンドウだけでなくタイムライン要素のスクロールコンテナも含めて見る。
/// スクロール途中の操作と衝突しないよう、自動読み込みと定期リロードで同じ基準を使う。
/// 戻る操作でスクロール位置を復元している間は自動読み込みを止める。
/// 復元途中の一時的な先頭位置でホームリンクをクリックすると復元を壊すため。
pub(crate) const SCROLL_RESTORE_GUARD_JS: &str = r#"
  if (window.__snsScrollRestoring) {
    return false;
  }
"#;

pub(crate) const SCROLL_TOP_JS: &str = r#"
const effectiveScrollTop = () => {
  let top =
    window.scrollY ||
    document.documentElement.scrollTop ||
    document.body.scrollTop ||
    0;
  let node = document.querySelector('[data-testid="tweet"], article');
  for (let depth = 0; depth < 10 && node; depth++) {
    node = node.parentElement;
    if (!node) {
      break;
    }
    if (typeof node.scrollTop === 'number') {
      top = Math.max(top, node.scrollTop);
    }
  }
  return top;
};
"#;

/// 一定間隔で最新ポストを読み込む JavaScript を組み立てる。
///
/// 優先順位は2段階:
/// 1. 「N件のポストを表示」ピルがあればそれをクリックする（スクロール位置を保ったまま追加される）。
/// 2. ピルが無く、ホームタイムラインの先頭付近にいる場合はホームアイコンをクリックする。
///    表示中のタブのまま最新ポストが再読み込みされる。
///    フォロー中タブ自体のクリックは再読み込みではなく並び順メニューを開くため使わない。
///
/// サービス別の自動読み込みスクリプト。Blueskyは専用スクリプトを使う。
pub fn auto_reload_script_for(service: crate::settings::SnsService) -> String {
    if service == crate::settings::SnsService::Bluesky {
        return bluesky_auto_reload_script();
    }
    let mut script = String::from("(() => {\n");
    script.push_str(SCROLL_RESTORE_GUARD_JS);
    script.push_str(NORM_HELPERS_JS);
    script.push_str(PILL_DETECT_JS);
    script.push_str(HOME_LINK_JS);
    script.push_str(SCROLL_TOP_JS);
    script.push_str(
        r#"
  const pill = findPillTarget();
  if (pill) {
    pill.click();
    return true;
  }
  if (location.pathname !== '/home' && location.pathname !== '/') {
    return false;
  }
  // 先頭判定はウィンドウだけでなく、タイムライン要素のスクロールコンテナも含めて見る。
  // スクロール途中でホームをクリックすると先頭へ強制移動してしまうため。
  if (effectiveScrollTop() > 8) {
    return false;
  }
  const homeLink = findHomeLink();
  if (!homeLink) {
    return false;
  }
  homeLink.click();
  return true;
})()
"#,
    );
    script
}

/// Bluesky向け自動読み込み。表示中のフィードタブ（フォロー中／みつけよう）をクリックして最新を読み込む。
/// タブが見つからない場合は Load new posts ボタン、次に先頭でのホームリンクを試す。
fn bluesky_auto_reload_script() -> String {
    let mut script = String::from("(() => {\n");
    script.push_str(SCROLL_RESTORE_GUARD_JS);
    script.push_str(NORM_HELPERS_JS);
    script.push_str(HOME_LINK_JS);
    script.push_str(TAB_DETECT_JS);
    script.push_str(SCROLL_TOP_JS);
    script.push_str(
        r#"
  const findLoadLatest = () => {
    const byLabel = document.querySelector(
      'button[aria-label="Load new posts"], [aria-label="新しい投稿を読み込む"]'
    );
    if (byLabel) {
      return byLabel;
    }
    return Array.from(document.querySelectorAll('button, [role="button"]')).find((el) =>
      textsOf(el).some(
        (text) => /^load new posts$/i.test(text) || text === '新しい投稿を読み込む'
      )
    );
  };
  const clickActiveFeedTab = () => {
    if (location.pathname !== '/') {
      return false;
    }
    const followingTab = findTabTarget(['フォロー中', 'Following']);
    const discoverTab = findTabTarget([
      'みつけよう',
      'おすすめ',
      'For you',
      'Discover',
      'ディスカバー',
      "What's hot",
    ]);
    const tabs = [followingTab, discoverTab].filter(Boolean);
    let target = tabs.find((tab) => tabIsSelected(tab)) || null;
    if (!target && tabs.length > 1) {
      // 選択状態が属性に出ない場合は、文字の太さの差で選択中を推定する。
      const weightOf = (el) => {
        const nodes = [el, el.querySelector && el.querySelector('*')].filter(Boolean);
        return Math.max(
          ...nodes.map(
            (node) => parseInt(window.getComputedStyle(node).fontWeight, 10) || 0
          )
        );
      };
      const weights = tabs.map(weightOf);
      const maxWeight = Math.max(...weights);
      if (maxWeight > Math.min(...weights)) {
        target = tabs[weights.indexOf(maxWeight)];
      }
    }
    if (!target) {
      return false;
    }
    target.click();
    blurTab(target);
    return true;
  };
  if (clickActiveFeedTab()) {
    return true;
  }
  const pill = findLoadLatest();
  if (pill) {
    pill.click();
    return true;
  }
  if (location.pathname !== '/') {
    return false;
  }
  if (effectiveScrollTop() > 8) {
    return false;
  }
  const homeLink =
    findHomeLink() ||
    Array.from(document.querySelectorAll('a')).find(
      (anchor) => anchor.pathname === '/' && anchor.closest('nav')
    );
  if (!homeLink) {
    return false;
  }
  homeLink.click();
  return true;
})()
"#,
    );
    script
}
/// WebViewプロセスをリセットしてよい状態かを判定し、結果をIPCで通知する JavaScript。
///
/// 先頭判定は自動読み込みと同じ基準を使い、先頭付近でのみリセットする。
/// スクロール途中にリセットすると閲覧位置を奪ってしまうため。
/// サービス別の判定スクリプト。ホームのパスだけがサービスで異なる。
pub fn reset_probe_script_for(service: crate::settings::SnsService, generation: u64) -> String {
    let home_guard = if service == crate::settings::SnsService::Bluesky {
        "location.pathname !== '/'"
    } else {
        "location.pathname !== '/home' && location.pathname !== '/'"
    };
    let mut script = String::from("(() => {\n");
    script.push_str(SCROLL_TOP_JS);
    script.push_str(&format!(
        r#"
  const report = (ready) => {{
    if (window.ipc && window.ipc.postMessage) {{
      window.ipc.postMessage(
        'sns-reset-probe:{generation}:' + (ready ? 'ready' : 'blocked')
      );
    }}
    return ready;
  }};
  if (window.__snsScrollRestoring) {{
    return report(false);
  }}
  if (__HOME_GUARD__) {{
    return report(false);
  }}
  if (effectiveScrollTop() > 8) {{
    return report(false);
  }}
  const active = document.activeElement;
  if (
    active &&
    (active.isContentEditable ||
      active.tagName === 'TEXTAREA' ||
      active.tagName === 'INPUT' ||
      active.tagName === 'SELECT')
  ) {{
    return report(false);
  }}
  if (document.querySelector('[role="dialog"], [aria-modal="true"]')) {{
    return report(false);
  }}
  const videos = Array.from(document.querySelectorAll('video'));
  const fullscreen =
    document.fullscreenElement ||
    document.webkitFullscreenElement ||
    document.webkitCurrentFullScreenElement ||
    videos.some((video) => video.webkitDisplayingFullscreen);
  if (fullscreen) {{
    return report(false);
  }}
  return report(true);
}})()
"#
    ));
    script.replace("__HOME_GUARD__", home_guard)
}

/// デフォルト表示タブを選択する JavaScript。
///
/// ホームタイムライン上部のタブ（おすすめ／フォロー中）から、指定したタブをクリックする。
/// すでに選択中の場合は何もしない。ホーム以外のページでは何もしない。
/// サービス別のデフォルト表示タブ選択。BlueskyのおすすめはDiscoverラベルも候補にする。
pub fn select_home_tab_script_for(
    service: crate::settings::SnsService,
    tab_index: usize,
) -> String {
    use crate::settings::SnsService;
    let labels: Vec<&str> = match (service, tab_index == crate::settings::HOME_TAB_FOR_YOU) {
        (SnsService::Bluesky, true) => {
            vec![
                "みつけよう",
                "おすすめ",
                "For you",
                "Discover",
                "ディスカバー",
                "What's hot",
            ]
        }
        (_, true) => vec!["おすすめ", "For you"],
        _ => vec!["フォロー中", "Following"],
    };
    let home_guard = if service == SnsService::Bluesky {
        "location.pathname !== '/'"
    } else {
        "location.pathname !== '/home' && location.pathname !== '/'"
    };
    let labels_js = serde_json::to_string(&labels).unwrap_or_else(|_| "[]".to_string());
    let mut script = String::from("(() => {\n");
    script.push_str(NORM_HELPERS_JS);
    script.push_str(TAB_DETECT_JS);
    script.push_str(&format!(
        r#"
  if (__HOME_GUARD__) {{
    return false;
  }}
  const target = findTabTarget({labels_js});
  if (!target) {{
    return false;
  }}
  if (tabIsSelected(target)) {{
    return true;
  }}
  clickTabQuietly(target);
  restoreTabDropdownAfterClose(target);
  return true;
}})()
"#
    ));
    script.replace("__HOME_GUARD__", home_guard)
}

/// 広告ポストの表示・非表示を設定する JavaScript。
///
/// 広告の検出はラベルテキストだけを使う（プロモーション／Promoted／Sponsored／
/// 「広告」単独ラベル、「○○からの広告」で終わるテキスト。`aria-label` も候補にする）。
/// Why not placementTracking の有無か: 再生した動画プレイヤーにも現れるため、
/// 通常の動画投稿まで広告と誤判定して消えてしまう。
/// 表示設定だけを更新する場合は `window.__snsAdsConfig` を差し替える。
/// コントローラは初回だけ設置し、以降は定期走査で設定を参照する。
pub fn ads_script(show_ads: bool) -> String {
    let show_ads_js = if show_ads { "true" } else { "false" };
    let mut script = String::from("(() => {\n");
    script.push_str(NORM_HELPERS_JS);
    script.push_str(&format!(
        r#"
  window.__snsAdsConfig = {{ showAds: {show_ads_js} }};
  const isAd = (article) => {{
    return [article, ...Array.from(article.querySelectorAll('*'))].some((el) =>
      textsOf(el).some((text) => (
        text === 'プロモーション' ||
        text === '広告' ||
        /^promoted$/i.test(text) ||
        /^sponsored$/i.test(text) ||
        /からの広告$/.test(text)
      ))
    );
  }};
  const scan = () => {{
    const config = window.__snsAdsConfig || {{ showAds: true }};
    document.querySelectorAll('article, [data-testid^="postThreadItem"]').forEach((article) => {{
      if (!config.showAds && isAd(article)) {{
        if (article.style.display !== 'none') {{
          article.style.display = 'none';
          article.dataset.snsAdHidden = '1';
        }}
      }} else if (article.dataset && article.dataset.snsAdHidden === '1') {{
        article.style.display = '';
        delete article.dataset.snsAdHidden;
      }}
    }});
  }};
  if (!window.__snsAdsInstalled) {{
    window.__snsAdsInstalled = true;
    setInterval(scan, 500);
  }}
  scan();
  return true;
}})()
"#
    ));
    script
}

/// フォロー中の並び順（最新／人気）を選択する JavaScript。
///
/// フォロー中タブが選択中のときだけ、タブのメニューから指定した並び順を選ぶ。
/// メニューが開いていなければタブをクリックして開き、aria-expanded を見て二重に開かない。
/// 自動操作でプルダウンの展開が見えないよう、クリック前にメニュー類を一時非表示にし、
/// メニューを閉じたことを確認してから表示へ戻す。タブクリック後はフォーカスを外す。
/// 希望する項目の選択を確認したら完了として記録し、次回以降はクリックせずに戻る。
/// フォロー中タブが選択されていないときは完了記録を消すため、タブへ戻った際に再適用される。
/// 選択済みの項目を確認したときは開いたメニューを閉じる。定期実行で開いたままにしないため。
pub fn select_following_sort_script(sort_index: usize) -> String {
    let labels: Vec<&str> = if sort_index == crate::settings::FOLLOWING_SORT_POPULAR {
        vec!["人気", "Popular", "Top"]
    } else {
        vec!["最新", "新着", "Latest"]
    };
    let labels_js = serde_json::to_string(&labels).unwrap_or_else(|_| "[]".to_string());
    let sort_index_js = sort_index.to_string();
    let mut script = String::from("(() => {\n");
    script.push_str(NORM_HELPERS_JS);
    script.push_str(TAB_DETECT_JS);
    script.push_str(&format!(
        r#"
  const cleanup = () => {{
    window.__snsFollowingSortBusy = false;
    setTabDropdownHidden(false);
  }};
  if (location.pathname !== '/home' && location.pathname !== '/') {{
    delete window.__snsFollowingSortAppliedFor;
    cleanup();
    return false;
  }}
  const followingTab = findTabTarget(['フォロー中', 'Following']);
  if (!followingTab || !tabIsSelected(followingTab)) {{
    delete window.__snsFollowingSortAppliedFor;
    cleanup();
    return false;
  }}
  if (window.__snsFollowingSortAppliedFor === {sort_index_js}) {{
    window.__snsFollowingSortBusy = false;
    restoreTabDropdownAfterClose(followingTab);
    return true;
  }}
  if (window.__snsFollowingSortBusy) {{
    return true;
  }}
  const wanted = {labels_js};
  const findSortItem = () =>
    Array.from(
      document.querySelectorAll('[role="menuitemradio"], [role="menuitem"], [role="option"]')
    ).find((item) => {{
      const texts = [
        norm(item),
        ((item.getAttribute && item.getAttribute('aria-label')) || '')
          .replace(/\\s+/g, ' ')
          .trim(),
      ];
      return wanted.some((label) => texts.some((text) => text === label));
    }});
  const finishWithSuccess = () => {{
    window.__snsFollowingSortAppliedFor = {sort_index_js};
    window.__snsFollowingSortBusy = false;
    if (tabIsExpanded(followingTab)) {{
      clickTabQuietly(followingTab);
    }}
    restoreTabDropdownAfterClose(followingTab);
  }};
  const selectItem = (item) => {{
    if (item.getAttribute('aria-checked') === 'true') {{
      finishWithSuccess();
      return;
    }}
    item.click();
    blurTab(item);
    window.__snsFollowingSortBusy = true;
    const clickedAt = Date.now();
    const finishAfterSelect = () => {{
      if (!followingTab.isConnected || !tabIsSelected(followingTab)) {{
        cleanup();
        return;
      }}
      const current = findSortItem() || item;
      if (current.getAttribute('aria-checked') === 'true') {{
        finishWithSuccess();
        return;
      }}
      if (Date.now() - clickedAt < 1000) {{
        setTimeout(finishAfterSelect, 50);
        return;
      }}
      if (tabIsExpanded(followingTab)) {{
        clickTabQuietly(followingTab);
        restoreTabDropdownAfterClose(followingTab);
      }} else {{
        setTabDropdownHidden(false);
      }}
      window.__snsFollowingSortBusy = false;
    }};
    setTimeout(finishAfterSelect, 50);
  }};
  const item = findSortItem();
  if (item) {{
    selectItem(item);
    return true;
  }}
  if (tabIsExpanded(followingTab)) {{
    setTabDropdownHidden(false);
    return false;
  }}
  clickTabQuietly(followingTab);
  window.__snsFollowingSortBusy = true;
  const openedAt = Date.now();
  const verifyAfterOpen = () => {{
    if (!followingTab.isConnected || !tabIsSelected(followingTab)) {{
      cleanup();
      return;
    }}
    const openedItem = findSortItem();
    if (openedItem) {{
      selectItem(openedItem);
      return;
    }}
    if (Date.now() - openedAt < 1500) {{
      setTimeout(verifyAfterOpen, 50);
      return;
    }}
    if (tabIsExpanded(followingTab)) {{
      clickTabQuietly(followingTab);
      restoreTabDropdownAfterClose(followingTab);
    }} else {{
      setTabDropdownHidden(false);
    }}
    window.__snsFollowingSortBusy = false;
  }};
  setTimeout(verifyAfterOpen, 50);
  return true;
}})()
"#
    ));
    script
}

/// 動画の自動読み込みとホバー時再生の設定をページへ反映する JavaScript。
///
/// 設定だけを更新する場合は `window.__snsVideoConfig` を差し替える。
/// コントローラは初回だけ設置し、以降は定期走査で設定を参照する。
/// 自動読み込みがオフのときは動画を停止し、`preload` を止めて読み込みも抑える。
/// ホバーで一度再生した動画はホバーを外れても画面内にいる間は再生を続け、
/// 画面外へスクロールしたら停止する。
/// 再生を要求した後にページ側が動画を停止しても、同じホバー／表示状態の間は
/// 再生を繰り返し要求せず、再生と停止の往復を防ぐ。
/// Xのプレビュー表示の動画はホバー時にプレイヤーの再生ボタンを押して生成させる。
/// ユーザーがクリックして再生した動画は一定時間そのままにする。
pub fn video_script(auto_load: bool, hover_enabled: bool, hover_audio: bool) -> String {
    let auto_load_js = if auto_load { "true" } else { "false" };
    let hover_enabled_js = if hover_enabled { "true" } else { "false" };
    let hover_audio_js = if hover_audio { "true" } else { "false" };
    format!(
        r#"
(() => {{
  window.__snsVideoConfig = {{
    autoLoad: {auto_load_js},
    hoverEnabled: {hover_enabled_js},
    hoverAudio: {hover_audio_js},
  }};
  if (window.__snsVideoInstalled) {{
    return true;
  }}
  window.__snsVideoInstalled = true;
  let hovered = null;
  let pointerX = -1;
  let pointerY = -1;
  let lastHoverSearchAt = 0;
  let hoverDirty = false;
  const stickyVideos = new WeakSet();
  const mutedFallbackVideos = new WeakSet();
  const activatedPreviews = new WeakSet();
  const playStates = new WeakMap();
  const elementContainsPoint = (el, clientX, clientY) => {{
    const rect = el.getBoundingClientRect();
    return (
      clientX >= rect.left &&
      clientX <= rect.right &&
      clientY >= rect.top &&
      clientY <= rect.bottom
    );
  }};
  const videoContainsPoint = (video, clientX, clientY) =>
    elementContainsPoint(video, clientX, clientY);
  const findVideo = (target, clientX, clientY) => {{
    if (!(target instanceof Element)) {{
      return null;
    }}
    if (target.tagName === 'VIDEO') {{
      return target;
    }}
    const direct = target.closest && target.closest('video');
    if (direct) {{
      return direct;
    }}
    const scope =
      target.closest &&
      target.closest(
        '[role="dialog"], [aria-modal="true"], article, [data-testid="tweet"], [data-testid^="postThreadItem"]'
      );
    if (scope) {{
      const videos = scope.querySelectorAll ? scope.querySelectorAll('video') : [];
      for (const video of videos) {{
        if (videoContainsPoint(video, clientX, clientY)) {{
          return video;
        }}
      }}
      return null;
    }}
    let node = target;
    for (let depth = 0; depth < 20 && node; depth++) {{
      const videos = node.querySelectorAll ? node.querySelectorAll('video') : [];
      for (const video of videos) {{
        if (videoContainsPoint(video, clientX, clientY)) {{
          return video;
        }}
      }}
      node = node.parentElement;
    }}
    return null;
  }};
  const findPreview = (target, clientX, clientY) => {{
    if (!(target instanceof Element)) {{
      return null;
    }}
    const direct =
      target.closest && target.closest('[data-testid="previewInterstitial"]');
    if (direct && elementContainsPoint(direct, clientX, clientY)) {{
      return direct;
    }}
    let node = target;
    for (let depth = 0; depth < 16 && node; depth++) {{
      const previews = node.querySelectorAll
        ? node.querySelectorAll('[data-testid="previewInterstitial"]')
        : [];
      for (const preview of previews) {{
        if (elementContainsPoint(preview, clientX, clientY)) {{
          return preview;
        }}
      }}
      if (
        node.tagName === 'ARTICLE' ||
        (node.getAttribute && (node.getAttribute('data-testid') === 'tweet' || (node.getAttribute('data-testid') || '').startsWith('postThreadItem')))
      ) {{
        break;
      }}
      node = node.parentElement;
    }}
    return null;
  }};
  const activatePreview = (preview) => {{
    if (!preview || activatedPreviews.has(preview)) {{
      return;
    }}
    const button =
      preview.querySelector && preview.querySelector('[data-testid="playButton"]');
    if (!button || !button.click) {{
      return;
    }}
    activatedPreviews.add(preview);
    button.click();
  }};
  const inViewport = (video) => {{
    const rect = video.getBoundingClientRect();
    return (
      rect.bottom > 0 &&
      rect.top < window.innerHeight &&
      rect.right > 0 &&
      rect.left < window.innerWidth
    );
  }};
  const markRetry = (video) => {{
    const state = playStates.get(video);
    if (state && !state.blocked) {{
      state.retry = true;
    }}
  }};
  const startPlayback = (video, muted) => {{
    video.muted = muted;
    const played = video.play && video.play();
    if (!played || !played.catch) {{
      return;
    }}
    played.catch(() => {{
      if (!video.muted) {{
        mutedFallbackVideos.add(video);
        video.muted = true;
        const state = playStates.get(video);
        if (state) {{
          state.muted = true;
        }}
        const retry = video.play && video.play();
        if (retry && retry.catch) {{
          retry.catch(() => markRetry(video));
        }}
        return;
      }}
      markRetry(video);
    }});
  }};
  const requestPlayback = (video, muted, adjustMuted) => {{
    const previous = playStates.get(video);
    const sameState = previous && previous.muted === muted;
    if (sameState && previous.blocked) {{
      return;
    }}
    if (video.paused) {{
      if (sameState && !previous.retry) {{
        if (previous.attempts >= 2) {{
          previous.blocked = true;
          return;
        }}
        if (Date.now() - previous.attemptedAt < 1000) {{
          return;
        }}
      }}
    }} else if (sameState && !previous.retry) {{
      return;
    }}
    playStates.set(video, {{
      muted,
      blocked: sameState ? previous.blocked : false,
      retry: false,
      attempts: sameState ? previous.attempts + 1 : 1,
      attemptedAt: Date.now(),
    }});
    if (video.paused) {{
      startPlayback(video, muted);
    }} else if (adjustMuted && video.muted !== muted) {{
      video.muted = muted;
    }}
  }};
  const playHover = (video) => {{
    const config = window.__snsVideoConfig || {{
      autoLoad: false,
      hoverEnabled: false,
      hoverAudio: false,
    }};
    if (!video || !config.hoverEnabled) {{
      return;
    }}
    if ((video.__snsUserPlayUntil || 0) > Date.now()) {{
      return;
    }}
    stickyVideos.add(video);
    const muted = !config.hoverAudio || mutedFallbackVideos.has(video);
    requestPlayback(video, muted, true);
  }};
  document.addEventListener('mouseover', (event) => {{
    pointerX = event.clientX;
    pointerY = event.clientY;
    hoverDirty = true;
    hovered = findVideo(event.target, event.clientX, event.clientY);
    if (hovered) {{
      playHover(hovered);
    }}
  }}, true);
  document.addEventListener('pointermove', (event) => {{
    pointerX = event.clientX;
    pointerY = event.clientY;
    hoverDirty = true;
    if (!hovered || !videoContainsPoint(hovered, event.clientX, event.clientY)) {{
      const now = Date.now();
      if (now - lastHoverSearchAt >= 80) {{
        lastHoverSearchAt = now;
        hovered = findVideo(event.target, event.clientX, event.clientY);
        if (hovered) {{
          playHover(hovered);
        }}
      }}
    }}
  }}, true);
  document.addEventListener('mouseout', (event) => {{
    if (!event.relatedTarget) {{
      hovered = null;
      pointerX = -1;
      pointerY = -1;
      hoverDirty = false;
    }}
  }}, true);
  document.addEventListener('click', (event) => {{
    const video = findVideo(event.target, event.clientX, event.clientY);
    if (video) {{
      video.__snsUserPlayUntil = Date.now() + 15000;
      stickyVideos.delete(video);
      mutedFallbackVideos.delete(video);
      playStates.delete(video);
    }}
  }}, true);
  document.addEventListener('pause', (event) => {{
    const video = event.target;
    if (!video || video.tagName !== 'VIDEO') {{
      return;
    }}
    const state = playStates.get(video);
    if (state && video.paused) {{
      state.blocked = true;
      state.retry = false;
    }}
  }}, true);
  const notifyFullscreen = (event) => {{
    const target =
      event && event.target && event.target.tagName === 'VIDEO' ? event.target : null;
    const videos = target ? [target] : Array.from(document.querySelectorAll('video'));
    const active =
      event && event.type === 'webkitbeginfullscreen'
        ? true
        : event && event.type === 'webkitendfullscreen'
          ? false
          : Boolean(
              document.fullscreenElement ||
              document.webkitFullscreenElement ||
              document.webkitCurrentFullScreenElement ||
              videos.some((video) => video.webkitDisplayingFullscreen)
            );
    if (window.ipc && window.ipc.postMessage) {{
      window.ipc.postMessage('sns-fullscreen:' + (active ? 'enter' : 'exit'));
    }}
  }};
  document.addEventListener('fullscreenchange', notifyFullscreen);
  document.addEventListener('webkitfullscreenchange', notifyFullscreen);
  document.addEventListener('webkitbeginfullscreen', notifyFullscreen, true);
  document.addEventListener('webkitendfullscreen', notifyFullscreen, true);
  const scan = () => {{
    const config = window.__snsVideoConfig || {{
      autoLoad: false,
      hoverEnabled: false,
      hoverAudio: false,
    }};
    if (config.hoverEnabled && hoverDirty && pointerX >= 0 && pointerY >= 0 && document.elementFromPoint) {{
      hoverDirty = false;
      const target = document.elementFromPoint(pointerX, pointerY);
      if (target) {{
        const found = findVideo(target, pointerX, pointerY);
        if (found) {{
          hovered = found;
        }} else {{
          if (hovered && !videoContainsPoint(hovered, pointerX, pointerY)) {{
            hovered = null;
          }}
          const preview = findPreview(target, pointerX, pointerY);
          if (preview) {{
            activatePreview(preview);
            hoverDirty = true;
          }}
        }}
      }}
    }}
    document.querySelectorAll('video').forEach((video) => {{
      if ((video.__snsUserPlayUntil || 0) > Date.now()) {{
        return;
      }}
      const isHovered =
        video === hovered && pointerX >= 0 && videoContainsPoint(video, pointerX, pointerY);
      if (!config.hoverEnabled) {{
        stickyVideos.delete(video);
        mutedFallbackVideos.delete(video);
      }}
      const sticky = config.hoverEnabled && stickyVideos.has(video);
      let hoverPlaying = false;
      if (isHovered && config.hoverEnabled) {{
        stickyVideos.add(video);
        hoverPlaying = true;
      }} else if (sticky && inViewport(video)) {{
        hoverPlaying = true;
      }} else if (sticky) {{
        stickyVideos.delete(video);
        mutedFallbackVideos.delete(video);
      }}
      let shouldPlay = false;
      let muted = true;
      if (hoverPlaying) {{
        shouldPlay = true;
        muted = !config.hoverAudio || mutedFallbackVideos.has(video);
      }} else if (config.autoLoad && inViewport(video)) {{
        shouldPlay = true;
        muted = true;
      }}
      if (!config.autoLoad && !hoverPlaying && video.preload !== 'none') {{
        try {{
          video.preload = 'none';
        }} catch (error) {{}}
      }}
      if (shouldPlay) {{
        requestPlayback(video, muted, hoverPlaying);
      }} else {{
        playStates.delete(video);
        if (!video.paused) {{
          video.pause();
        }}
      }}
    }});
  }};
  scan();
  setInterval(scan, 250);
  return true;
}})()
"#
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_clicks_new_posts_element() {
        assert!(auto_reload_script_for(crate::settings::SnsService::X).contains("件のポストを表示"));
        assert!(
            auto_reload_script_for(crate::settings::SnsService::X).contains("件のポストがあります")
        );
        assert!(auto_reload_script_for(crate::settings::SnsService::X).contains(".click()"));
        assert!(
            auto_reload_script_for(crate::settings::SnsService::X).contains("AppTabBar_Home_Link")
        );
        assert!(auto_reload_script_for(crate::settings::SnsService::X).contains("findHomeLink"));
        assert!(
            auto_reload_script_for(crate::settings::SnsService::X).contains("effectiveScrollTop")
        );
        assert!(
            auto_reload_script_for(crate::settings::SnsService::X).contains("__snsScrollRestoring")
        );
    }

    #[test]
    fn reset_probe_script_guards_scroll_position() {
        let script = reset_probe_script_for(crate::settings::SnsService::X, 7);
        let restoring = script
            .find("window.__snsScrollRestoring")
            .expect("restore guard");
        let guard = script
            .find("effectiveScrollTop() > 8")
            .expect("scroll guard");
        let focus = script.find("activeElement").expect("focus guard");
        let dialog = script.find("[aria-modal=\"true\"]").expect("dialog guard");
        let fullscreen = script
            .find("webkitDisplayingFullscreen")
            .expect("fullscreen guard");
        let ready = script.find("return report(true)").expect("ready report");
        assert!(
            restoring < guard,
            "restore guard must come before the scroll guard"
        );
        assert!(
            guard < focus,
            "focus guard must come after the scroll guard"
        );
        assert!(
            focus < dialog,
            "dialog guard must come after the focus guard"
        );
        assert!(
            dialog < fullscreen,
            "fullscreen guard must come after the dialog guard"
        );
        assert!(
            fullscreen < ready,
            "ready report must come after all guards"
        );
        assert!(script.contains("sns-reset-probe:7"));
        assert!(script.contains("window.ipc.postMessage"));
    }

    #[test]
    fn select_home_tab_script_matches_labels() {
        let following = select_home_tab_script_for(
            crate::settings::SnsService::X,
            crate::settings::HOME_TAB_FOLLOWING,
        );
        assert!(following.contains("フォロー中"));
        assert!(following.contains("Following"));
        assert!(following.contains("aria-selected"));
        let for_you = select_home_tab_script_for(
            crate::settings::SnsService::X,
            crate::settings::HOME_TAB_FOR_YOU,
        );
        assert!(for_you.contains("おすすめ"));
        assert!(for_you.contains("For you"));
    }

    #[test]
    fn ads_script_embeds_config() {
        let script = ads_script(false);
        assert!(script.contains("showAds: false"));
        assert!(script.contains("プロモーション"));
        // 再生した通常の動画投稿にも現れるため、広告判定には使わない
        assert!(!script.contains("placementTracking"));
        assert!(script.contains("aria-label"));
        assert!(ads_script(true).contains("showAds: true"));
    }

    #[test]
    fn select_following_sort_script_matches_labels() {
        let latest = select_following_sort_script(crate::settings::FOLLOWING_SORT_LATEST);
        assert!(latest.contains("最新"));
        assert!(latest.contains("新着"));
        assert!(latest.contains("menuitemradio"));
        assert!(latest.contains("aria-expanded"));
        assert!(latest.contains("tabIsExpanded"));
        assert!(latest.contains("__snsFollowingSortAppliedFor"));
        assert!(latest.contains("setTabDropdownHidden"));
        assert!(latest.contains("clickTabQuietly"));
        assert!(latest.contains("blurTab"));
        let popular = select_following_sort_script(crate::settings::FOLLOWING_SORT_POPULAR);
        assert!(popular.contains("人気"));
        assert!(popular.contains("Popular"));
    }

    #[test]
    fn bluesky_scripts_match_bluesky_labels() {
        use crate::settings::SnsService;
        let auto = auto_reload_script_for(SnsService::Bluesky);
        assert!(auto.contains("Load new posts"));
        assert!(auto.contains("みつけよう"));
        assert!(auto.contains("フォロー中"));
        assert!(auto.contains("clickActiveFeedTab"));
        assert!(auto.contains("findTabTarget"));
        assert!(auto.contains("effectiveScrollTop() > 8"));
        assert!(auto.contains("__snsScrollRestoring"));
        let probe = reset_probe_script_for(SnsService::Bluesky, 1);
        assert!(probe.contains("location.pathname !== '/'"));
        assert!(!probe.contains("__HOME_GUARD__"));
        assert!(!probe.contains("/home"));
        let following =
            select_home_tab_script_for(SnsService::Bluesky, crate::settings::HOME_TAB_FOLLOWING);
        assert!(following.contains("Following"));
        let discover =
            select_home_tab_script_for(SnsService::Bluesky, crate::settings::HOME_TAB_FOR_YOU);
        assert!(discover.contains("Discover"));
        assert!(discover.contains("みつけよう"));
        assert!(!discover.contains("__HOME_GUARD__"));
    }

    #[test]
    fn video_script_embeds_config() {
        let script = video_script(true, false, true);
        assert!(script.contains("__snsVideoConfig"));
        assert!(script.contains("autoLoad: true"));
        assert!(script.contains("hoverEnabled: false"));
        assert!(script.contains("hoverAudio: true"));
        assert!(video_script(false, false, false).contains("autoLoad: false"));
        // ホバー判定は post 全体でなく動画の矩形内に限定する
        assert!(script.contains("videoContainsPoint"));
        assert!(script.contains("hovered = findVideo(event.target, event.clientX, event.clientY)"));
        // ホバーで一度再生した動画は画面内の間は再生を維持し、画面外で停止する
        assert!(script.contains("stickyVideos.add(video)"));
        assert!(script.contains("stickyVideos.has(video)"));
        assert!(script.contains("} else if (sticky && inViewport(video))"));
        assert!(script.contains("playHover(hovered)"));
        // ページ側に停止されても同じホバー状態では再生を繰り返し要求しない
        assert!(script.contains("const playStates = new WeakMap()"));
        assert!(script.contains("previous.attempts >= 2"));
        assert!(script.contains("if (state && video.paused)"));
        assert!(script.contains("document.addEventListener('pause'"));
        assert!(script.contains("requestPlayback(video, muted, hoverPlaying)"));
        assert!(script.contains("playStates.delete(video)"));
        // Xのプレビュー動画はホバー時にプレイヤーを生成させる
        assert!(script.contains("previewInterstitial"));
        assert!(script.contains("activatePreview(preview)"));
        // 要素フルスクリーンの開始・終了をGPUI側へ通知する
        assert!(script.contains("notifyFullscreen"));
        assert!(script.contains("'sns-fullscreen:' + (active ? 'enter' : 'exit')"));
        assert!(script.contains("document.addEventListener('fullscreenchange'"));
        assert!(script.contains("event.target.tagName === 'VIDEO'"));
        assert!(script.contains("event.type === 'webkitendfullscreen'"));
        assert!(script.contains("document.addEventListener('webkitbeginfullscreen'"));
    }
}
