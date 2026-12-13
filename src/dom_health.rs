//! x.com のDOMが変わっていないかを検知するヘルスチェック。
//!
//! 環境変数 `SNS_DOM_HEALTH_CHECK` が設定されているときだけ、
//! ページ読み込み後に検出経路（ピル・ホーム・タブ・動画制御）を順に確認し、
//! 結果をJSONで出力してプロセスを終了する。開発フロー用の仕組みで、通常起動時は無効。

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;

/// ヘルスチェックを有効にする環境変数名。
pub const HEALTH_CHECK_ENV: &str = "SNS_DOM_HEALTH_CHECK";
/// レポートの出力先を指定する環境変数名。
pub const HEALTH_OUTPUT_ENV: &str = "SNS_DOM_HEALTH_OUTPUT";
/// レポートの既定の出力先。
pub const DEFAULT_HEALTH_OUTPUT: &str = "/private/tmp/tree-sns-viewer-dom-health.json";

static HEALTH_RAN: AtomicBool = AtomicBool::new(false);

/// ヘルスチェックを1回だけ実行するためのガード。初回だけ true を返す。
pub fn mark_health_ran() -> bool {
    !HEALTH_RAN.swap(true, Ordering::SeqCst)
}

/// ヘルスチェックの結果レポート。
#[derive(Clone, Debug, Default, Deserialize)]
pub struct HealthReport {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub logged_in_hint: bool,
    #[serde(default)]
    pub pill_synthetic_click: bool,
    #[serde(default)]
    pub home_strategy: Option<String>,
    #[serde(default)]
    pub tabs_for_you: bool,
    #[serde(default)]
    pub tabs_following: bool,
    #[serde(default)]
    pub default_tab_selected: bool,
    #[serde(default)]
    pub following_sort_selected: bool,
    #[serde(default)]
    pub video_controller_installed: bool,
    #[serde(default)]
    pub videos_found: usize,
}

impl HealthReport {
    /// 失敗している項目の識別子を返す。ログインしていない場合はそれのみを返す。
    pub fn failures(&self) -> Vec<&'static str> {
        if !self.logged_in_hint {
            return vec!["not_logged_in"];
        }
        let mut failures = Vec::new();
        if !self.pill_synthetic_click {
            failures.push("pill_click");
        }
        if self.home_strategy.is_none() {
            failures.push("home_link");
        }
        if !self.tabs_for_you || !self.tabs_following {
            failures.push("tabs");
        }
        if !self.default_tab_selected {
            failures.push("default_tab");
        }
        if !self.following_sort_selected {
            failures.push("following_sort");
        }
        if !self.video_controller_installed {
            failures.push("video_controller");
        }
        failures
    }

    /// 終了コード。0: 正常、1: 検出失敗、2: ログインしていない・解析失敗など。
    pub fn exit_code(&self) -> i32 {
        let failures = self.failures();
        if failures.is_empty() {
            0
        } else if failures == ["not_logged_in"] {
            2
        } else {
            1
        }
    }
}

/// WebViewからのコールバック結果（JSON文字列がJSONエンコードされたもの）を解析する。
pub fn parse_report(callback_result: &str) -> Result<HealthReport, String> {
    let inner: String = serde_json::from_str(callback_result).map_err(|err| err.to_string())?;
    serde_json::from_str(&inner).map_err(|err| err.to_string())
}

/// レポートをJSON文字列にする（スクリプト側が読み取る）。
pub fn report_to_json(report: &HealthReport) -> String {
    let value = serde_json::json!({
        "url": report.url,
        "logged_in_hint": report.logged_in_hint,
        "pill_synthetic_click": report.pill_synthetic_click,
        "home_strategy": report.home_strategy,
        "tabs_for_you": report.tabs_for_you,
        "tabs_following": report.tabs_following,
        "default_tab_selected": report.default_tab_selected,
        "following_sort_selected": report.following_sort_selected,
        "video_controller_installed": report.video_controller_installed,
        "videos_found": report.videos_found,
        "failures": report.failures(),
    });
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

/// ヘルスチェック用JavaScriptを組み立てる。
///
/// 実際の検出ロジック（`auto_reload_script`・`select_home_tab_script`と共通部品）を使い、
/// ピルについては実物が無い場合に同型の要素を注入してクリックが届くまで確認する。
pub fn health_script(expected_tab_index: usize, following_sort_index: usize) -> String {
    let expected_labels: Vec<&str> = if expected_tab_index == crate::settings::HOME_TAB_FOR_YOU {
        vec!["おすすめ", "For you"]
    } else {
        vec!["フォロー中", "Following"]
    };
    let expected_js = serde_json::to_string(&expected_labels).unwrap_or_else(|_| "[]".to_string());
    let sort_labels: Vec<&str> = if following_sort_index == crate::settings::FOLLOWING_SORT_POPULAR
    {
        vec!["人気", "Popular", "Top"]
    } else {
        vec!["最新", "Latest"]
    };
    let sort_labels_js = serde_json::to_string(&sort_labels).unwrap_or_else(|_| "[]".to_string());
    let mut script = String::from("(() => {\n");
    script.push_str(crate::auto_reload::NORM_HELPERS_JS);
    script.push_str(crate::auto_reload::PILL_DETECT_JS);
    script.push_str(crate::auto_reload::HOME_LINK_JS);
    script.push_str(crate::auto_reload::TAB_DETECT_JS);
    script.push_str(&format!(
        r#"
  const report = {{
    url: location.href,
    logged_in_hint: false,
    pill_synthetic_click: false,
    home_strategy: null,
    tabs_for_you: false,
    tabs_following: false,
    default_tab_selected: false,
    following_sort_selected: false,
    video_controller_installed: !!window.__snsVideoInstalled,
    videos_found: document.querySelectorAll('video').length,
  }};
  try {{
    if (findPillTarget()) {{
      report.pill_synthetic_click = true;
    }} else {{
      const wrap = document.createElement('div');
      wrap.style.display = 'none';
      const button = document.createElement('button');
      const span = document.createElement('span');
      span.textContent = '999件のポストを表示';
      button.appendChild(span);
      let clicked = false;
      button.addEventListener('click', () => {{
        clicked = true;
      }}, {{ once: true }});
      wrap.appendChild(button);
      document.body.appendChild(wrap);
      try {{
        const target = findPillTarget();
        if (target) {{
          target.click();
        }}
      }} catch (error) {{}}
      report.pill_synthetic_click = clicked;
      wrap.remove();
    }}
  }} catch (error) {{}}
  try {{
    const homeLink = findHomeLink();
    report.home_strategy = homeLink ? homeLinkStrategy(homeLink) : null;
  }} catch (error) {{}}
  try {{
    const forYou = findTabTarget(['おすすめ', 'For you']);
    const following = findTabTarget(['フォロー中', 'Following']);
    report.tabs_for_you = !!forYou;
    report.tabs_following = !!following;
    const expected = findTabTarget({expected_js});
    report.default_tab_selected = expected ? tabIsSelected(expected) : false;
    report.logged_in_hint = !!(forYou || following);
  }} catch (error) {{}}
  try {{
    const sortWanted = {sort_labels_js};
    const fol = findTabTarget(['フォロー中', 'Following']);
    if (fol && tabIsSelected(fol)) {{
      if (fol.getAttribute('aria-expanded') !== 'true') {{
        fol.click();
      }}
      const findSortItem = () =>
        Array.from(
          document.querySelectorAll('[role="menuitemradio"], [role="menuitem"], [role="option"]')
        ).find((item) => {{
          const texts = [
            norm(item),
            ((item.getAttribute && item.getAttribute('aria-label')) || '')
              .replace(/\s+/g, ' ')
              .trim(),
          ];
          return sortWanted.some((label) => texts.some((text) => text === label));
        }});
      const sortItem = findSortItem();
      if (sortItem) {{
        const wasChecked = sortItem.getAttribute('aria-checked') === 'true';
        if (!wasChecked) {{
          sortItem.click();
        }}
        report.following_sort_selected =
          wasChecked || fol.getAttribute('aria-expanded') !== 'true';
      }}
    }}
  }} catch (error) {{}}
  return JSON.stringify(report);
}})()
"#
    ));
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> HealthReport {
        HealthReport {
            url: "https://x.com/home".to_string(),
            logged_in_hint: true,
            pill_synthetic_click: true,
            home_strategy: Some("aria-label".to_string()),
            tabs_for_you: true,
            tabs_following: true,
            default_tab_selected: true,
            following_sort_selected: true,
            video_controller_installed: true,
            videos_found: 2,
        }
    }

    #[test]
    fn healthy_report_has_no_failures() {
        let report = sample_report();
        assert!(report.failures().is_empty());
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn broken_probes_are_reported() {
        let mut report = sample_report();
        report.pill_synthetic_click = false;
        report.home_strategy = None;
        assert_eq!(report.failures(), vec!["pill_click", "home_link"]);
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn logged_out_report_is_special_code() {
        let report = HealthReport::default();
        assert_eq!(report.failures(), vec!["not_logged_in"]);
        assert_eq!(report.exit_code(), 2);
    }

    #[test]
    fn parse_report_reads_double_encoded_json() {
        let inner = report_to_json(&sample_report());
        let callback_result = serde_json::to_string(&inner).expect("encode");
        let parsed = parse_report(&callback_result).expect("parse");
        assert!(parsed.failures().is_empty());
        assert_eq!(parsed.videos_found, 2);
    }

    #[test]
    fn health_script_contains_probes() {
        let script = health_script(
            crate::settings::HOME_TAB_FOLLOWING,
            crate::settings::FOLLOWING_SORT_LATEST,
        );
        assert!(script.contains("findPillTarget"));
        assert!(script.contains("999件のポストを表示"));
        assert!(script.contains("AppTabBar_Home_Link"));
        assert!(script.contains("__snsVideoInstalled"));
        assert!(script.contains("フォロー中"));
    }
}
