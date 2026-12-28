use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::{system_lang, Lang};

/// アプリケーション設定。保存先は README 記載の ~/.config/tree-sns-viewer/settings.json。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_columns", deserialize_with = "deserialize_columns")]
    columns: Vec<SnsService>,
    #[serde(flatten)]
    x: PlatformSettings,
    #[serde(default)]
    bluesky: PlatformSettings,
    #[serde(default)]
    appearance_index: usize,
    #[serde(default = "default_true")]
    window_border_enabled: bool,
    #[serde(default = "default_language_index")]
    language_index: usize,
    #[serde(default)]
    text_size: Option<usize>,
    /// 旧3段階の文字サイズ設定。読み込み時に5段階へ移行し、保存はしない。
    #[serde(default, rename = "font_size_index", skip_serializing)]
    legacy_font_size_index: Option<usize>,
    #[serde(default)]
    window_width: Option<f32>,
    #[serde(default)]
    window_height: Option<f32>,
    #[serde(default)]
    window_x: Option<f32>,
    #[serde(default)]
    window_y: Option<f32>,
    #[serde(default)]
    window_display_uuid: Option<String>,
    #[serde(default)]
    settings_window_width: Option<f32>,
    #[serde(default)]
    settings_window_height: Option<f32>,
    #[serde(default)]
    settings_window_x: Option<f32>,
    #[serde(default)]
    settings_window_y: Option<f32>,
    #[serde(default)]
    settings_window_display_uuid: Option<String>,
}

/// 列に表示するサービス。設定ファイルでは小文字の名前で保存する。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SnsService {
    X,
    Bluesky,
}

/// 列の上限。WebViewを同時に開く数に上限を設け、意図しない増殖を防ぐ。
pub const MAX_COLUMNS: usize = 4;

fn default_columns() -> Vec<SnsService> {
    vec![SnsService::X]
}

/// 列を寛容にパースする。未知のサービス名や不正な値はXに寄せ、配列でない場合は既定値にする。
/// 1要素の不正で設定ファイル全体を初期化しないため（Why not 厳密パースか: typoで全設定が消えるため）。
fn deserialize_columns<'de, D>(deserializer: D) -> Result<Vec<SnsService>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize as _;
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::Array(items) => items
            .iter()
            .map(|item| match item.as_str() {
                Some("bluesky") => SnsService::Bluesky,
                _ => SnsService::X,
            })
            .collect(),
        _ => default_columns(),
    })
}

impl SnsService {
    /// プルダウンの選択肢としての位置。
    pub fn index(self) -> usize {
        match self {
            SnsService::X => 0,
            SnsService::Bluesky => 1,
        }
    }

    /// プルダウンの位置からサービスを解決する。範囲外はXにする。
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => SnsService::Bluesky,
            _ => SnsService::X,
        }
    }

    /// 列の初期表示URL。
    pub fn home_url(self) -> &'static str {
        match self {
            SnsService::X => "https://x.com/home",
            SnsService::Bluesky => "https://bsky.app/",
        }
    }
}

/// サービスごとの設定。Xは既存形式と互換にフラットで保存し、Blueskyは bluesky 配下に保存する。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlatformSettings {
    #[serde(default = "default_reload_interval_secs")]
    reload_interval_secs: u64,
    #[serde(default)]
    periodic_reload_interval_minutes: Option<u64>,
    /// 旧時間単位の設定。読み込み時に分へ移行し、保存はしない。
    #[serde(default, rename = "periodic_reload_interval_hours", skip_serializing)]
    legacy_periodic_reload_interval_hours: Option<u64>,
    #[serde(default = "default_true")]
    hover_preview_enabled: bool,
    #[serde(default)]
    hover_preview_audio_enabled: bool,
    #[serde(default)]
    video_auto_load_enabled: bool,
    #[serde(default = "default_true")]
    show_ads_enabled: bool,
    #[serde(default = "default_home_tab_index")]
    home_tab_index: usize,
    #[serde(default)]
    following_sort_index: usize,
}

impl Default for PlatformSettings {
    fn default() -> Self {
        Self {
            reload_interval_secs: DEFAULT_RELOAD_INTERVAL_SECS,
            periodic_reload_interval_minutes: Some(DEFAULT_PERIODIC_RELOAD_INTERVAL_MINUTES),
            legacy_periodic_reload_interval_hours: None,
            hover_preview_enabled: true,
            hover_preview_audio_enabled: false,
            video_auto_load_enabled: false,
            show_ads_enabled: true,
            home_tab_index: default_home_tab_index(),
            following_sort_index: FOLLOWING_SORT_LATEST,
        }
    }
}

impl PlatformSettings {
    /// 範囲外の数値を既定範囲に丸める。
    pub fn normalize(&mut self) {
        self.reload_interval_secs = clamp_reload_interval_secs(self.reload_interval_secs);
        let minutes = match self.periodic_reload_interval_minutes {
            Some(minutes) => minutes,
            None => self
                .legacy_periodic_reload_interval_hours
                .map(|hours| hours.saturating_mul(60))
                .unwrap_or(DEFAULT_PERIODIC_RELOAD_INTERVAL_MINUTES),
        };
        self.periodic_reload_interval_minutes =
            Some(clamp_periodic_reload_interval_minutes(minutes));
        self.legacy_periodic_reload_interval_hours = None;
        self.home_tab_index = self.home_tab_index.min(HOME_TAB_FOLLOWING);
        self.following_sort_index = self.following_sort_index.min(FOLLOWING_SORT_POPULAR);
    }

    pub fn reload_interval_secs(&self) -> u64 {
        self.reload_interval_secs
    }

    pub fn set_reload_interval_secs(&mut self, secs: u64) {
        self.reload_interval_secs = clamp_reload_interval_secs(secs);
    }

    pub fn periodic_reload_interval_minutes(&self) -> u64 {
        self.periodic_reload_interval_minutes
            .unwrap_or(DEFAULT_PERIODIC_RELOAD_INTERVAL_MINUTES)
    }

    pub fn set_periodic_reload_interval_minutes(&mut self, minutes: u64) {
        self.periodic_reload_interval_minutes =
            Some(clamp_periodic_reload_interval_minutes(minutes));
    }

    pub fn hover_preview_enabled(&self) -> bool {
        self.hover_preview_enabled
    }

    pub fn set_hover_preview_enabled(&mut self, enabled: bool) {
        self.hover_preview_enabled = enabled;
    }

    pub fn hover_preview_audio_enabled(&self) -> bool {
        self.hover_preview_audio_enabled
    }

    pub fn set_hover_preview_audio_enabled(&mut self, enabled: bool) {
        self.hover_preview_audio_enabled = enabled;
    }

    pub fn video_auto_load_enabled(&self) -> bool {
        self.video_auto_load_enabled
    }

    pub fn set_video_auto_load_enabled(&mut self, enabled: bool) {
        self.video_auto_load_enabled = enabled;
    }

    pub fn show_ads_enabled(&self) -> bool {
        self.show_ads_enabled
    }

    pub fn set_show_ads_enabled(&mut self, enabled: bool) {
        self.show_ads_enabled = enabled;
    }

    pub fn home_tab_index(&self) -> usize {
        self.home_tab_index
    }

    pub fn set_home_tab_index(&mut self, index: usize) {
        self.home_tab_index = index.min(HOME_TAB_FOLLOWING);
    }

    pub fn following_sort_index(&self) -> usize {
        self.following_sort_index
    }

    pub fn set_following_sort_index(&mut self, index: usize) {
        self.following_sort_index = index.min(FOLLOWING_SORT_POPULAR);
    }
}

/// 表示言語の選択。インデックスは設定ファイルの保存値と対応する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppLanguage {
    Automatic,
    Japanese,
    English,
}

impl AppLanguage {
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => AppLanguage::Japanese,
            2 => AppLanguage::English,
            _ => AppLanguage::Automatic,
        }
    }

    /// 明示指定時の言語。自動の場合は OS の設定から解決する。
    pub fn resolved(self) -> Lang {
        match self {
            AppLanguage::Japanese => Lang::Japanese,
            AppLanguage::English => Lang::English,
            AppLanguage::Automatic => system_lang(),
        }
    }
}

/// 再読み込み間隔の最低値（秒）。短い間隔では Rate Limit でエラーになるため下限を設ける。
pub const MIN_RELOAD_INTERVAL_SECS: u64 = 10;
/// 再読み込み間隔の初期値（秒）。
pub const DEFAULT_RELOAD_INTERVAL_SECS: u64 = 30;

/// ページの再読み込み間隔の最低値（分）。
pub const MIN_PERIODIC_RELOAD_INTERVAL_MINUTES: u64 = 1;
/// ページの再読み込み間隔の最大値（分）。
pub const MAX_PERIODIC_RELOAD_INTERVAL_MINUTES: u64 = 1440;
/// ページの再読み込み間隔の初期値（分）。
pub const DEFAULT_PERIODIC_RELOAD_INTERVAL_MINUTES: u64 = 60;

fn default_reload_interval_secs() -> u64 {
    DEFAULT_RELOAD_INTERVAL_SECS
}

fn default_language_index() -> usize {
    1
}

/// 文字サイズの最小値。
pub const MIN_TEXT_SIZE: usize = 1;
/// 文字サイズの最大値。
pub const MAX_TEXT_SIZE: usize = 5;
/// 文字サイズの標準値。
pub const DEFAULT_TEXT_SIZE: usize = 3;

/// ホームタブの選択肢。おすすめ。
pub const HOME_TAB_FOR_YOU: usize = 0;
/// ホームタブの選択肢。フォロー中。
pub const HOME_TAB_FOLLOWING: usize = 1;
/// フォロー中の並び順。最新（新着）。
pub const FOLLOWING_SORT_LATEST: usize = 0;
/// フォロー中の並び順。人気。
pub const FOLLOWING_SORT_POPULAR: usize = 1;

fn default_home_tab_index() -> usize {
    HOME_TAB_FOLLOWING
}

fn default_true() -> bool {
    true
}

/// 再読み込み間隔を最低値以上に丸める。
pub fn clamp_reload_interval_secs(secs: u64) -> u64 {
    secs.max(MIN_RELOAD_INTERVAL_SECS)
}

/// ページの再読み込み間隔を最低値・最大値の範囲に丸める。
pub fn clamp_periodic_reload_interval_minutes(minutes: u64) -> u64 {
    minutes.clamp(
        MIN_PERIODIC_RELOAD_INTERVAL_MINUTES,
        MAX_PERIODIC_RELOAD_INTERVAL_MINUTES,
    )
}

fn clamp_index(index: usize) -> usize {
    index.min(2)
}

/// 文字サイズの段階を範囲内に丸める。
pub fn clamp_text_size(level: usize) -> usize {
    level.clamp(MIN_TEXT_SIZE, MAX_TEXT_SIZE)
}

/// 文字サイズの段階に対応するWebViewのページ拡大率。標準（3）は等倍。
pub fn webview_zoom(level: usize) -> f64 {
    match clamp_text_size(level) {
        1 => 0.8,
        2 => 0.9,
        3 => 1.0,
        4 => 1.1,
        _ => 1.2,
    }
}

const MIN_WINDOW_WIDTH: f32 = 320.0;
const MAX_WINDOW_WIDTH: f32 = 7680.0;
const MIN_WINDOW_HEIGHT: f32 = 240.0;
const MAX_WINDOW_HEIGHT: f32 = 4320.0;

fn sized(width: Option<f32>, height: Option<f32>) -> Option<(f32, f32)> {
    let (width, height) = (width?, height?);
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some((
        width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH),
        height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT),
    ))
}

fn placed_origin(x: Option<f32>, y: Option<f32>) -> Option<(f32, f32)> {
    match (x, y) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some((x, y)),
        _ => None,
    }
}

fn set_placed_origin(
    x: &mut Option<f32>,
    y: &mut Option<f32>,
    uuid: &mut Option<String>,
    origin: (f32, f32),
    display_uuid: Option<&str>,
) {
    let (new_x, new_y) = origin;
    if new_x.is_finite() && new_y.is_finite() {
        *x = Some(new_x);
        *y = Some(new_y);
        // 座標が採用できないときにUUIDだけ更新すると、旧座標と新ディスプレイの不整合な組になるため揃えて更新する。
        *uuid = display_uuid
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
    }
}

fn set_sized(width: &mut Option<f32>, height: &mut Option<f32>, new_width: f32, new_height: f32) {
    if new_width.is_finite() && new_height.is_finite() && new_width > 0.0 && new_height > 0.0 {
        *width = Some(new_width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH));
        *height = Some(new_height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT));
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            columns: default_columns(),
            x: PlatformSettings::default(),
            bluesky: PlatformSettings::default(),
            appearance_index: 0,
            window_border_enabled: true,
            language_index: default_language_index(),
            text_size: Some(DEFAULT_TEXT_SIZE),
            legacy_font_size_index: None,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            window_display_uuid: None,
            settings_window_width: None,
            settings_window_height: None,
            settings_window_x: None,
            settings_window_y: None,
            settings_window_display_uuid: None,
        }
    }
}

impl Settings {
    /// サービスごとの設定を返す。
    pub fn platform(&self, service: SnsService) -> &PlatformSettings {
        match service {
            SnsService::X => &self.x,
            SnsService::Bluesky => &self.bluesky,
        }
    }

    pub fn platform_mut(&mut self, service: SnsService) -> &mut PlatformSettings {
        match service {
            SnsService::X => &mut self.x,
            SnsService::Bluesky => &mut self.bluesky,
        }
    }

    /// 列の定義を返す。
    pub fn columns(&self) -> &[SnsService] {
        &self.columns
    }

    /// 列を正規化する。空ならX1列、上限を超えた分は捨てる。
    fn normalize_columns(&mut self) {
        if self.columns.is_empty() {
            self.columns = default_columns();
        }
        self.columns.truncate(MAX_COLUMNS);
    }

    /// 列を追加できるか。
    pub fn can_add_column(&self) -> bool {
        self.columns.len() < MAX_COLUMNS
    }

    /// 末尾にXの列を追加する。上限に達している場合は何もしない。
    pub fn add_column(&mut self) -> bool {
        if !self.can_add_column() {
            return false;
        }
        self.columns.push(SnsService::X);
        true
    }

    /// 指定列のサービスを変更する。変更した場合は true。
    pub fn set_column_service(&mut self, column_index: usize, service: SnsService) -> bool {
        match self.columns.get_mut(column_index) {
            Some(slot) if *slot != service => {
                *slot = service;
                true
            }
            _ => false,
        }
    }

    /// 指定列を削除する。最後の1列は削除できない。
    pub fn remove_column(&mut self, column_index: usize) -> bool {
        if self.columns.len() <= 1 || column_index >= self.columns.len() {
            return false;
        }
        self.columns.remove(column_index);
        true
    }

    pub fn appearance_index(&self) -> usize {
        self.appearance_index
    }

    pub fn set_appearance_index(&mut self, index: usize) {
        self.appearance_index = clamp_index(index);
    }

    /// ウィンドウの外枠に境界線を表示するか。
    pub fn window_border_enabled(&self) -> bool {
        self.window_border_enabled
    }

    pub fn set_window_border_enabled(&mut self, enabled: bool) {
        self.window_border_enabled = enabled;
    }

    pub fn language_index(&self) -> usize {
        self.language_index
    }

    pub fn set_language_index(&mut self, index: usize) {
        self.language_index = clamp_index(index);
    }

    /// 表示言語の選択。
    pub fn language(&self) -> AppLanguage {
        AppLanguage::from_index(self.language_index)
    }

    /// 実際に表示する言語（自動は OS の設定から解決）。
    pub fn resolved_lang(&self) -> Lang {
        self.language().resolved()
    }

    /// 文字サイズの段階（1: 最小、3: 標準、5: 最大）。
    pub fn text_size(&self) -> usize {
        clamp_text_size(self.text_size.unwrap_or(DEFAULT_TEXT_SIZE))
    }

    pub fn set_text_size(&mut self, level: usize) {
        self.text_size = Some(clamp_text_size(level));
    }

    /// 旧3段階の設定を5段階へ移行する。既存の新設定があれば範囲内に丸める。
    fn normalize_text_size(&mut self) {
        self.text_size = Some(match self.text_size {
            Some(level) => clamp_text_size(level),
            None => match self.legacy_font_size_index {
                Some(0) => 2,
                Some(2) => 4,
                Some(_) => DEFAULT_TEXT_SIZE,
                None => DEFAULT_TEXT_SIZE,
            },
        });
        self.legacy_font_size_index = None;
    }

    /// Xのデフォルト表示タブ（0: おすすめ、1: フォロー中）。
    pub fn home_tab_index(&self) -> usize {
        self.x.home_tab_index()
    }

    /// Xのフォロー中の並び順（0: 新着、1: 人気）。
    pub fn following_sort_index(&self) -> usize {
        self.x.following_sort_index()
    }

    /// メインウィンドウのサイズ（幅・高さ）。不正な値や未保存の場合は None。
    pub fn window_size(&self) -> Option<(f32, f32)> {
        sized(self.window_width, self.window_height)
    }

    pub fn set_window_size(&mut self, width: f32, height: f32) {
        set_sized(
            &mut self.window_width,
            &mut self.window_height,
            width,
            height,
        );
    }

    /// メインウィンドウの配置（左上座標）。不正な値や未保存の場合は None。
    pub fn window_origin(&self) -> Option<(f32, f32)> {
        placed_origin(self.window_x, self.window_y)
    }

    /// メインウィンドウがあるディスプレイの永続ID。未保存や空の場合は None。
    pub fn window_display_uuid(&self) -> Option<&str> {
        self.window_display_uuid
            .as_deref()
            .filter(|value| !value.is_empty())
    }

    pub fn set_window_placement(&mut self, origin: (f32, f32), display_uuid: Option<&str>) {
        set_placed_origin(
            &mut self.window_x,
            &mut self.window_y,
            &mut self.window_display_uuid,
            origin,
            display_uuid,
        );
    }

    /// 設定ウィンドウの配置（左上座標）。不正な値や未保存の場合は None。
    pub fn settings_window_origin(&self) -> Option<(f32, f32)> {
        placed_origin(self.settings_window_x, self.settings_window_y)
    }

    /// 設定ウィンドウがあるディスプレイの永続ID。未保存や空の場合は None。
    pub fn settings_window_display_uuid(&self) -> Option<&str> {
        self.settings_window_display_uuid
            .as_deref()
            .filter(|value| !value.is_empty())
    }

    pub fn set_settings_window_placement(
        &mut self,
        origin: (f32, f32),
        display_uuid: Option<&str>,
    ) {
        set_placed_origin(
            &mut self.settings_window_x,
            &mut self.settings_window_y,
            &mut self.settings_window_display_uuid,
            origin,
            display_uuid,
        );
    }

    /// 設定ウィンドウのサイズ（幅・高さ）。不正な値や未保存の場合は None。
    pub fn settings_window_size(&self) -> Option<(f32, f32)> {
        sized(self.settings_window_width, self.settings_window_height)
    }

    pub fn set_settings_window_size(&mut self, width: f32, height: f32) {
        set_sized(
            &mut self.settings_window_width,
            &mut self.settings_window_height,
            width,
            height,
        );
    }

    /// 既定の保存先から設定を読み込む。ファイルが無い・読めない・不正な場合は初期値を返す。
    pub fn load() -> Self {
        Self::load_from(&settings_path())
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&text).unwrap_or_default();
        settings.x.normalize();
        settings.bluesky.normalize();
        settings.normalize_columns();
        settings.appearance_index = clamp_index(settings.appearance_index);
        settings.language_index = clamp_index(settings.language_index);
        settings.normalize_text_size();
        if let Some((w, h)) = settings.window_size() {
            settings.window_width = Some(w);
            settings.window_height = Some(h);
        } else {
            settings.window_width = None;
            settings.window_height = None;
        }
        if let Some((w, h)) = settings.settings_window_size() {
            settings.settings_window_width = Some(w);
            settings.settings_window_height = Some(h);
        } else {
            settings.settings_window_width = None;
            settings.settings_window_height = None;
        }
        if settings.window_origin().is_none() {
            settings.window_x = None;
            settings.window_y = None;
        }
        if settings.settings_window_origin().is_none() {
            settings.settings_window_x = None;
            settings.settings_window_y = None;
        }
        settings
    }

    /// 既定の保存先へ設定を保存する。
    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&settings_path())
    }

    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        std::fs::write(path, text)
    }
}

/// 設定ファイルの保存先を返す。
pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

fn config_dir() -> PathBuf {
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".config").join("tree-sns-viewer")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn x_platform(settings: &Settings) -> &PlatformSettings {
        settings.platform(SnsService::X)
    }

    #[test]
    fn default_is_30_seconds() {
        assert_eq!(x_platform(&Settings::default()).reload_interval_secs(), 30);
    }

    #[test]
    fn interval_is_clamped_to_minimum_10_seconds() {
        let mut settings = Settings::default();
        settings
            .platform_mut(SnsService::X)
            .set_reload_interval_secs(1);
        assert_eq!(x_platform(&settings).reload_interval_secs(), 10);
        settings
            .platform_mut(SnsService::X)
            .set_reload_interval_secs(10);
        assert_eq!(x_platform(&settings).reload_interval_secs(), 10);
        settings
            .platform_mut(SnsService::X)
            .set_reload_interval_secs(45);
        assert_eq!(x_platform(&settings).reload_interval_secs(), 45);
    }

    #[test]
    fn missing_file_loads_default() {
        // テスト専用。存在しないファイルのパスを作るため固定名を使う。
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let path = std::env::temp_dir().join("tree-sns-viewer-test-missing/settings.json");
        assert_eq!(Settings::load_from(&path), Settings::default());
    }

    fn temp_settings_path(name: &str) -> PathBuf {
        // テスト専用。一意化のため pid を含む名前にする。
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        std::env::temp_dir()
            .join(format!(
                "tree-sns-viewer-test-{name}-{}",
                std::process::id()
            ))
            .join("settings.json")
    }

    #[test]
    fn periodic_reload_interval_defaults_to_60_minutes_and_clamps() {
        let mut settings = Settings::default();
        assert_eq!(
            settings
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            60
        );
        settings
            .platform_mut(SnsService::X)
            .set_periodic_reload_interval_minutes(0);
        assert_eq!(
            settings
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            1
        );
        settings
            .platform_mut(SnsService::X)
            .set_periodic_reload_interval_minutes(99999);
        assert_eq!(
            settings
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            1440
        );
        settings
            .platform_mut(SnsService::X)
            .set_periodic_reload_interval_minutes(720);
        assert_eq!(
            settings
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            720
        );
    }

    #[test]
    fn periodic_reload_interval_in_file_is_clamped_on_load() {
        let path = temp_settings_path("periodic-clamp");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"periodic_reload_interval_minutes\": 99999 }")
            .expect("write settings");
        assert_eq!(
            Settings::load_from(&path)
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            1440
        );
        std::fs::write(&path, "{ \"periodic_reload_interval_minutes\": 0 }")
            .expect("write settings");
        assert_eq!(
            Settings::load_from(&path)
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            1
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn legacy_periodic_reload_interval_hours_migrates_to_minutes() {
        let path = temp_settings_path("periodic-legacy");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"periodic_reload_interval_hours\": 3 }").expect("write settings");
        assert_eq!(
            Settings::load_from(&path)
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            180
        );
        std::fs::write(
            &path,
            "{ \"periodic_reload_interval_hours\": 3, \"periodic_reload_interval_minutes\": 90 }",
        )
        .expect("write settings");
        assert_eq!(
            Settings::load_from(&path)
                .platform(SnsService::X)
                .periodic_reload_interval_minutes(),
            90
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn settings_round_trip_through_file() {
        let path = temp_settings_path("roundtrip");
        let mut settings = Settings::default();
        settings
            .platform_mut(SnsService::X)
            .set_reload_interval_secs(60);
        settings.save_to(&path).expect("save settings");
        assert_eq!(
            Settings::load_from(&path)
                .platform(SnsService::X)
                .reload_interval_secs(),
            60
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn below_minimum_in_file_is_clamped_on_load() {
        let path = temp_settings_path("clamp");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"reload_interval_secs\": 3 }").expect("write settings");
        assert_eq!(
            Settings::load_from(&path)
                .platform(SnsService::X)
                .reload_interval_secs(),
            10
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn invalid_file_loads_default() {
        let path = temp_settings_path("invalid");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "not json").expect("write settings");
        assert_eq!(Settings::load_from(&path), Settings::default());
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn defaults_match_reference_settings() {
        let mut settings = Settings::default();
        assert_eq!(settings.appearance_index(), 0);
        assert!(settings.window_border_enabled());
        settings.set_window_border_enabled(false);
        assert!(!settings.window_border_enabled());
        assert_eq!(settings.language_index(), 1);
        assert_eq!(settings.text_size(), DEFAULT_TEXT_SIZE);
        assert!(x_platform(&settings).hover_preview_enabled());
        assert!(!x_platform(&settings).hover_preview_audio_enabled());
        assert!(!x_platform(&settings).video_auto_load_enabled());
        assert!(x_platform(&settings).show_ads_enabled());
        assert_eq!(settings.home_tab_index(), HOME_TAB_FOLLOWING);
        assert_eq!(settings.following_sort_index(), FOLLOWING_SORT_LATEST);
    }

    #[test]
    fn indices_are_clamped_on_load_and_set() {
        let path = temp_settings_path("indices");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(
            &path,
            "{ \"appearance_index\": 9, \"language_index\": 9, \"text_size\": 9 }",
        )
        .expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.appearance_index(), 2);
        assert_eq!(settings.language_index(), 2);
        assert_eq!(settings.text_size(), MAX_TEXT_SIZE);
        let mut settings = Settings::default();
        settings.set_appearance_index(99);
        assert_eq!(settings.appearance_index(), 2);
        settings.set_text_size(99);
        assert_eq!(settings.text_size(), MAX_TEXT_SIZE);
        settings.set_text_size(0);
        assert_eq!(settings.text_size(), MIN_TEXT_SIZE);
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn old_settings_file_without_new_keys_loads_with_defaults() {
        let path = temp_settings_path("old");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"reload_interval_secs\": 45 }").expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.platform(SnsService::X).reload_interval_secs(), 45);
        assert!(settings.window_border_enabled());
        assert_eq!(settings.language_index(), 1);
        assert!(settings.platform(SnsService::X).hover_preview_enabled());
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn window_sizes_default_to_none_and_round_trip() {
        let mut settings = Settings::default();
        assert_eq!(settings.window_size(), None);
        assert_eq!(settings.settings_window_size(), None);
        settings.set_window_size(451.0, 1196.0);
        assert_eq!(settings.window_size(), Some((451.0, 1196.0)));
        settings.set_settings_window_size(980.0, 640.0);
        assert_eq!(settings.settings_window_size(), Some((980.0, 640.0)));
    }

    #[test]
    fn window_sizes_are_clamped_and_invalid_ignored() {
        let mut settings = Settings::default();
        settings.set_window_size(10.0, 99999.0);
        assert_eq!(settings.window_size(), Some((320.0, 4320.0)));
        settings.set_window_size(f32::NAN, 600.0);
        assert_eq!(settings.window_size(), Some((320.0, 4320.0)));
    }

    #[test]
    fn window_placements_default_to_none_and_round_trip() {
        let mut settings = Settings::default();
        assert_eq!(settings.window_origin(), None);
        assert_eq!(settings.window_display_uuid(), None);
        assert_eq!(settings.settings_window_origin(), None);
        assert_eq!(settings.settings_window_display_uuid(), None);
        settings.set_window_placement((1920.0, 120.0), Some("display-a"));
        assert_eq!(settings.window_origin(), Some((1920.0, 120.0)));
        assert_eq!(settings.window_display_uuid(), Some("display-a"));
        settings.set_settings_window_placement((-40.0, 80.0), Some("display-b"));
        assert_eq!(settings.settings_window_origin(), Some((-40.0, 80.0)));
        assert_eq!(settings.settings_window_display_uuid(), Some("display-b"));
        let path = temp_settings_path("placement-roundtrip");
        settings.save_to(&path).expect("save settings");
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.window_origin(), Some((1920.0, 120.0)));
        assert_eq!(loaded.window_display_uuid(), Some("display-a"));
        assert_eq!(loaded.settings_window_origin(), Some((-40.0, 80.0)));
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn invalid_window_placement_in_file_is_ignored() {
        let path = temp_settings_path("placement-invalid");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"window_x\": 100 }").expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.window_origin(), None);
        std::fs::write(
            &path,
            "{ \"window_x\": 10, \"window_y\": 20, \"window_display_uuid\": \"\" }",
        )
        .expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.window_origin(), Some((10.0, 20.0)));
        assert_eq!(settings.window_display_uuid(), None);
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn columns_default_to_single_x_and_support_add_remove() {
        let mut settings = Settings::default();
        assert_eq!(settings.columns(), &[SnsService::X]);
        assert!(settings.add_column());
        assert!(settings.set_column_service(1, SnsService::Bluesky));
        assert_eq!(settings.columns(), &[SnsService::X, SnsService::Bluesky]);
        assert!(!settings.set_column_service(9, SnsService::X));
        assert!(settings.remove_column(1));
        assert_eq!(settings.columns(), &[SnsService::X]);
        assert!(!settings.remove_column(0));
    }

    #[test]
    fn columns_are_capped_and_empty_file_value_becomes_x() {
        let path = temp_settings_path("columns");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"columns\": [] }").expect("write settings");
        assert_eq!(Settings::load_from(&path).columns(), &[SnsService::X]);
        std::fs::write(
            &path,
            "{ \"columns\": [\"x\", \"bluesky\", \"x\", \"bluesky\", \"x\"] }",
        )
        .expect("write settings");
        assert_eq!(Settings::load_from(&path).columns().len(), MAX_COLUMNS);
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn old_flat_x_keys_load_into_x_and_bluesky_uses_defaults() {
        let path = temp_settings_path("legacy-x");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(
            &path,
            "{ \"reload_interval_secs\": 45, \"home_tab_index\": 0 }",
        )
        .expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.platform(SnsService::X).reload_interval_secs(), 45);
        assert_eq!(
            settings.platform(SnsService::X).home_tab_index(),
            HOME_TAB_FOR_YOU
        );
        assert_eq!(
            settings
                .platform(SnsService::Bluesky)
                .reload_interval_secs(),
            DEFAULT_RELOAD_INTERVAL_SECS
        );
        assert_eq!(
            settings.platform(SnsService::Bluesky).home_tab_index(),
            HOME_TAB_FOLLOWING
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn bluesky_settings_round_trip_independently_of_x() {
        let path = temp_settings_path("bsky-roundtrip");
        let mut settings = Settings::default();
        settings
            .platform_mut(SnsService::Bluesky)
            .set_home_tab_index(HOME_TAB_FOR_YOU);
        settings
            .platform_mut(SnsService::Bluesky)
            .set_hover_preview_enabled(false);
        settings.add_column();
        settings.set_column_service(1, SnsService::Bluesky);
        settings.save_to(&path).expect("save settings");
        let loaded = Settings::load_from(&path);
        assert_eq!(
            loaded.platform(SnsService::Bluesky).home_tab_index(),
            HOME_TAB_FOR_YOU
        );
        assert!(!loaded.platform(SnsService::Bluesky).hover_preview_enabled());
        assert_eq!(
            loaded.platform(SnsService::X).home_tab_index(),
            HOME_TAB_FOLLOWING
        );
        assert_eq!(loaded.columns(), &[SnsService::X, SnsService::Bluesky]);
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn unknown_column_value_does_not_reset_other_settings() {
        let path = temp_settings_path("columns-unknown");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(
            &path,
            "{ \"reload_interval_secs\": 45, \"columns\": [\"x\", \"threads\", null] }",
        )
        .expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.platform(SnsService::X).reload_interval_secs(), 45);
        assert_eq!(
            settings.columns(),
            &[SnsService::X, SnsService::X, SnsService::X]
        );
        std::fs::write(&path, "{ \"reload_interval_secs\": 45, \"columns\": null }")
            .expect("write settings");
        let settings = Settings::load_from(&path);
        assert_eq!(settings.platform(SnsService::X).reload_interval_secs(), 45);
        assert_eq!(settings.columns(), &[SnsService::X]);
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn text_size_is_clamped_and_migrates_legacy_index() {
        let path = temp_settings_path("legacy-text-size");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(&path, "{ \"font_size_index\": 0 }").expect("write settings");
        assert_eq!(Settings::load_from(&path).text_size(), 2);
        std::fs::write(&path, "{ \"font_size_index\": 1 }").expect("write settings");
        assert_eq!(Settings::load_from(&path).text_size(), DEFAULT_TEXT_SIZE);
        std::fs::write(&path, "{ \"font_size_index\": 2 }").expect("write settings");
        assert_eq!(Settings::load_from(&path).text_size(), 4);
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn webview_zoom_maps_levels() {
        assert_eq!(webview_zoom(1), 0.8);
        assert_eq!(webview_zoom(2), 0.9);
        assert_eq!(webview_zoom(3), 1.0);
        assert_eq!(webview_zoom(4), 1.1);
        assert_eq!(webview_zoom(5), 1.2);
        assert_eq!(webview_zoom(99), 1.2);
    }
}
