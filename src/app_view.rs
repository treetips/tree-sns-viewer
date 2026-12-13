use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Icon, IconName, Theme, ThemeMode, TitleBar, WindowExt,
};
use gpui_kit::TaskExt as _;
use gpui_kit::{
    div, px, AnyWindowHandle, App, AppContext as _, Bounds, ClickEvent, Context, Entity,
    FocusHandle, Focusable, IntoElement, ParentElement as _, Point, Render, Size, Styled as _,
    Subscription, Task, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions,
};
use gpui_webview::WebView;

use crate::auto_reload::{
    ads_script, auto_reload_script, select_following_sort_script, select_home_tab_script,
    video_script,
};
use crate::i18n::Lang;
use crate::settings::{font_size_px, Settings as AppSettings};
use crate::settings_page::{SettingsPage, SettingsSection};
use crate::update::{self, UpdateInfo};

/// X のホームタイムラインの URL。
const HOME_URL: &str = "https://x.com/home";

/// 外観モードと文字サイズを現在の設定でテーマへ反映する。
pub fn apply_appearance(settings: &AppSettings, cx: &mut App) {
    let mode = match settings.appearance_index() {
        1 => ThemeMode::Light,
        2 => ThemeMode::Dark,
        _ => ThemeMode::from(cx.window_appearance()),
    };
    Theme::change(mode, None, cx);
    let size = font_size_px(settings.font_size_index());
    Theme::update(cx, |theme| {
        theme.font_size = px(size);
    });
}

fn resolved_theme_mode(settings: &AppSettings, cx: &App) -> ThemeMode {
    match settings.appearance_index() {
        1 => ThemeMode::Light,
        2 => ThemeMode::Dark,
        _ => ThemeMode::from(cx.window_appearance()),
    }
}

#[derive(Clone, Debug)]
pub(crate) enum InstallPhase {
    Downloading,
    Verifying,
    Extracting,
    Placing,
}

#[derive(Clone, Debug)]
pub(crate) enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Failed(String),
    Available(UpdateInfo),
    Installing(InstallPhase, Option<u8>),
    Installed {
        app: PathBuf,
        placement: update::Placement,
    },
}

impl UpdateState {
    fn is_busy(&self) -> bool {
        matches!(self, UpdateState::Checking | UpdateState::Installing(_, _))
    }
}

pub struct AppView {
    focus_handle: FocusHandle,
    webview: Entity<WebView>,
    settings: AppSettings,
    settings_page: Option<Entity<SettingsPage>>,
    settings_window: Option<AnyWindowHandle>,
    settings_handle_slot: Option<std::rc::Rc<std::cell::RefCell<Option<AnyWindowHandle>>>>,
    settings_page_slot: Option<std::rc::Rc<std::cell::RefCell<Option<Entity<SettingsPage>>>>>,
    update_state: UpdateState,
    update_pill_dismissed: bool,
    _subscriptions: Vec<Subscription>,
    _auto_reload_task: Option<Task<()>>,
    _update_task: Option<Task<()>>,
    _pill_task: Option<Task<()>>,
    _window_save_task: Option<Task<()>>,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = AppSettings::load();

        let weak_for_handler = cx.weak_entity();
        let async_for_handler = cx.to_async();
        let mut builder = wry::WebViewBuilder::new()
            .with_url(HOME_URL)
            .with_navigation_handler(|url| {
                url.starts_with("https://") || url.starts_with("http://")
            })
            .with_new_window_req_handler(|url, _| {
                let _ = std::process::Command::new("open").arg(&url).spawn();
                wry::NewWindowResponse::Deny
            })
            .with_download_started_handler(|_, _| false)
            .with_on_page_load_handler(move |event, url| {
                let phase = match event {
                    wry::PageLoadEvent::Started => "started",
                    wry::PageLoadEvent::Finished => "finished",
                };
                eprintln!("page load {phase}: {url}");
                if matches!(event, wry::PageLoadEvent::Finished) {
                    let weak = weak_for_handler.clone();
                    let async_cx = async_for_handler.clone();
                    async_cx
                        .spawn(async move |cx| {
                            if let Some(view) = weak.upgrade() {
                                view.update(cx, |view, cx| view.on_page_loaded(cx));
                            }
                        })
                        .detach();
                }
            });
        #[cfg(debug_assertions)]
        {
            builder = builder.with_devtools(true);
        }

        let webview =
            cx.new(|cx| WebView::build(builder, window, cx).expect("Failed to create WebView"));
        crate::context_menu::install();

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            webview,
            settings,
            settings_page: None,
            settings_window: None,
            settings_handle_slot: None,
            settings_page_slot: None,
            update_state: UpdateState::Idle,
            update_pill_dismissed: false,
            _subscriptions: Vec::new(),
            _auto_reload_task: None,
            _update_task: None,
            _pill_task: None,
            _window_save_task: None,
        };
        apply_appearance(&view.settings, cx);
        view.apply_webview_theme(cx);
        view.start_auto_reload(cx);
        update::cleanup_backups();
        view.check_for_updates(cx);
        view
    }

    pub(crate) fn lang(&self) -> Lang {
        self.settings.resolved_lang()
    }

    pub(crate) fn app_settings(&self) -> &AppSettings {
        &self.settings
    }

    pub(crate) fn update_state_clone(&self) -> UpdateState {
        self.update_state.clone()
    }

    fn notify_settings_page(&self, cx: &mut Context<Self>) {
        // 設定ページ自身の更新中（スイッチ操作など）に更新しようとするとパニックするため、
        // 現在の更新が終わった後で通知する。
        let page = self.settings_page.clone().or_else(|| {
            self.settings_page_slot
                .as_ref()
                .and_then(|slot| slot.borrow().clone())
        });
        let Some(page) = page else {
            return;
        };
        cx.spawn(async move |_, cx| {
            page.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// ウィンドウサイズが変わったら設定へ反映し、少し遅れて保存する。
    fn note_window_size(
        &mut self,
        current: Option<(f32, f32)>,
        set: fn(&mut AppSettings, f32, f32),
        size: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        let (width, height) = size;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let changed = match current {
            Some((saved_width, saved_height)) => {
                (saved_width - width).abs() > 1.0 || (saved_height - height).abs() > 1.0
            }
            None => true,
        };
        if !changed {
            return;
        }
        set(&mut self.settings, width, height);
        self._window_save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |view, _| view.save_settings());
        }));
    }

    pub(crate) fn note_settings_window_size(&mut self, size: (f32, f32), cx: &mut Context<Self>) {
        let current = self.settings.settings_window_size();
        self.note_window_size(current, AppSettings::set_settings_window_size, size, cx);
    }

    fn save_settings(&self) {
        if let Err(err) = self.settings.save() {
            eprintln!("Failed to save settings: {err}");
        }
    }

    fn apply_webview_theme(&self, cx: &mut App) {
        let mode = resolved_theme_mode(&self.settings, cx);
        let theme = if mode.is_dark() {
            wry::Theme::Dark
        } else {
            wry::Theme::Light
        };
        let webview = self.webview.clone();
        webview.update(cx, |view, _| {
            let _ = view.set_theme(theme);
        });
    }

    fn evaluate(&self, cx: &mut App, script: &str) {
        let script = script.to_string();
        let webview = self.webview.clone();
        webview.update(cx, |view, _| {
            let _ = view.raw().evaluate_script(&script);
        });
    }

    fn apply_video_script(&self, cx: &mut App) {
        self.evaluate(
            cx,
            &video_script(
                self.settings.video_auto_load_enabled(),
                self.settings.hover_preview_enabled(),
                self.settings.hover_preview_audio_enabled(),
            ),
        );
    }

    fn evaluate_dom_health(&self, cx: &mut App) {
        let script = crate::dom_health::health_script(
            self.settings.home_tab_index(),
            self.settings.following_sort_index(),
        );
        let output_path = std::env::var(crate::dom_health::HEALTH_OUTPUT_ENV)
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| crate::dom_health::DEFAULT_HEALTH_OUTPUT.to_string());
        let webview = self.webview.clone();
        webview.update(cx, |view, _| {
            let _ = view
                .raw()
                .evaluate_script_with_callback(&script, move |result| {
                    let (json, code) = match crate::dom_health::parse_report(&result) {
                        Ok(report) => {
                            eprintln!("DOMHEALTH failures={:?}", report.failures());
                            (
                                crate::dom_health::report_to_json(&report),
                                report.exit_code(),
                            )
                        }
                        Err(err) => {
                            eprintln!("DOMHEALTH parse failed: {err}");
                            ("{\"failures\": [\"parse_error\"]}".to_string(), 2)
                        }
                    };
                    if let Err(err) = std::fs::write(&output_path, json) {
                        eprintln!("DOMHEALTH write failed: {err}");
                    }
                    std::process::exit(code);
                });
        });
    }

    fn apply_home_tab_script(&self, cx: &mut App) {
        self.evaluate(cx, &select_home_tab_script(self.settings.home_tab_index()));
    }

    fn apply_ads_script(&self, cx: &mut App) {
        self.evaluate(cx, &ads_script(self.settings.show_ads_enabled()));
    }

    fn apply_following_sort(&self, cx: &mut App) {
        self.evaluate(
            cx,
            &select_following_sort_script(self.settings.following_sort_index()),
        );
    }

    /// 並び順を適用し、メニューの描画待ちで数回再試行する。
    fn apply_following_sort_with_retries(&self, cx: &mut Context<Self>) {
        self.apply_following_sort(cx);
        cx.spawn(async move |this, cx| {
            for delay_ms in [600, 1800] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let _ = this.update(cx, |view, cx| view.apply_following_sort(cx));
            }
        })
        .detach();
    }

    /// ページ読み込み完了時に動画制御とデフォルト表示タブを適用する。
    /// タブは読み込み完了直後にはまだ描画されていないことがあるため、少し遅れて再試行する。
    fn on_page_loaded(&mut self, cx: &mut Context<Self>) {
        self.apply_video_script(cx);
        self.apply_ads_script(cx);
        self.apply_home_tab_script(cx);
        if std::env::var_os(crate::dom_health::HEALTH_CHECK_ENV).is_some()
            && crate::dom_health::mark_health_ran()
        {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(3500))
                    .await;
                let _ = this.update(cx, |view, cx| view.evaluate_dom_health(cx));
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            for delay_ms in [600, 1800] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let _ = this.update(cx, |view, cx| view.apply_home_tab_script(cx));
            }
        })
        .detach();
    }

    /// 設定した間隔で「N件のポストを表示」を自動クリックするタスクを開始する。
    fn start_auto_reload(&mut self, cx: &mut Context<Self>) {
        let interval = Duration::from_secs(self.settings.reload_interval_secs());
        self._auto_reload_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(interval).await;
            let _ = this.update(cx, |view, cx| {
                // TEMP-DIAG: フォロー中タブ内の並び替えUI調査（検証後に削除）
                let webview_diag = view.webview.clone();
                webview_diag.update(cx, |wv, _| {
                    let _ = wv.raw().evaluate_script_with_callback(
                        r#"JSON.stringify((()=>{const stage=window.__diagStage||0; const tabs=Array.from(document.querySelectorAll('[role=tab]')); const fol=tabs.find(t=>((t.innerText||'').trim().includes('フォロー中'))); let report={stage,tabHtml:fol?fol.outerHTML.slice(0,900):null,clicked:false}; if(stage===0&&fol){window.__diagStage=1; const chev=fol.querySelector('svg')||fol; const clickable=chev.closest('button,[role=button],a,div'); (clickable||fol).click(); report.clicked=true; report.clickedTag=clickable?clickable.tagName:null;} const items=Array.from(document.querySelectorAll('[role=menuitem],[role=menuitemradio],[role=option]')).map(e=>({tag:e.tagName,role:e.getAttribute('role'),sel:e.getAttribute('aria-checked')||e.getAttribute('aria-selected'),txt:((e.innerText||e.textContent||'').replace(/\s+/g,' ').trim().slice(0,60))})).filter(x=>x.txt); report.items=items.slice(0,15); const sortHits=Array.from(document.querySelectorAll('[role=menuitem],[role=menuitemradio],[role=option],button,a,span,div')).filter(e=>{const t=((e.innerText||e.textContent||'').replace(/\s+/g,' ').trim()); return t==='新着'||t==='人気'||t==='最新'||t==='話題'||t==='トップ';}).slice(0,12).map(e=>({tag:e.tagName,role:e.getAttribute('role'),sel:e.getAttribute('aria-checked')||e.getAttribute('aria-selected'),txt:((e.innerText||'').replace(/\s+/g,' ').trim().slice(0,40))})); report.sortHits=sortHits; return report;})())"#,
                        |result| eprintln!("SORTDIAG {result}"),
                    );
                });
                view.apply_home_tab_script(cx);
                view.apply_following_sort_with_retries(cx);
                view.evaluate(cx, &auto_reload_script());
            });
        }));
    }

    pub(crate) fn apply_reload_interval(&mut self, value: f64, cx: &mut Context<Self>) {
        let secs = value.max(0.0).round() as u64;
        if secs == self.settings.reload_interval_secs() {
            return;
        }
        self.settings.set_reload_interval_secs(secs);
        self.save_settings();
        self.start_auto_reload(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_appearance_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.settings.appearance_index() {
            return;
        }
        self.settings.set_appearance_index(index);
        self.save_settings();
        apply_appearance(&self.settings, cx);
        self.apply_webview_theme(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_language_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.settings.language_index() {
            return;
        }
        self.settings.set_language_index(index);
        self.save_settings();
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_font_size_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.settings.font_size_index() {
            return;
        }
        self.settings.set_font_size_index(index);
        self.save_settings();
        apply_appearance(&self.settings, cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_hover_preview_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.settings.hover_preview_enabled() {
            return;
        }
        self.settings.set_hover_preview_enabled(enabled);
        self.save_settings();
        self.apply_video_script(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_hover_preview_audio_enabled(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if enabled == self.settings.hover_preview_audio_enabled() {
            return;
        }
        self.settings.set_hover_preview_audio_enabled(enabled);
        self.save_settings();
        self.apply_video_script(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_video_auto_load_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.settings.video_auto_load_enabled() {
            return;
        }
        self.settings.set_video_auto_load_enabled(enabled);
        self.save_settings();
        self.apply_video_script(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_home_tab_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.settings.home_tab_index() {
            return;
        }
        self.settings.set_home_tab_index(index);
        self.save_settings();
        self.apply_home_tab_script(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_show_ads_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.settings.show_ads_enabled() {
            return;
        }
        self.settings.set_show_ads_enabled(enabled);
        self.save_settings();
        self.apply_ads_script(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_following_sort_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.settings.following_sort_index() {
            return;
        }
        self.settings.set_following_sort_index(index);
        self.save_settings();
        self.apply_following_sort_with_retries(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    fn set_webview_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        let webview = self.webview.clone();
        webview.update(cx, |view, _| {
            if visible {
                view.show();
            } else {
                view.hide();
            }
        });
    }

    fn open_settings(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(SettingsSection::General, cx);
    }

    fn open_about(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(SettingsSection::About, cx);
    }

    /// 設定画面を独立したウィンドウで開く。
    ///
    /// メインウィンドウが縦長で横幅が狭い場合も、ダイアログのサイズ制約を受けずに
    /// 設定画面全体を表示できる。すでに開いている場合は前面に出してセクションを切り替える。
    fn open_settings_at(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        // 前回作成したウィンドウのハンドル・ページが揃っていれば取り込む。
        // (ハンドルはウィンドウ生成時に共有スロットへ入り、完了タスクの結果には依存しない)
        if let Some(slot) = &self.settings_page_slot {
            if let Some(page) = slot.borrow().clone() {
                self.settings_page = Some(page);
            }
        }
        if let Some(slot) = &self.settings_handle_slot {
            if let Some(handle) = *slot.borrow() {
                self.settings_window = Some(handle);
            }
        }
        if let Some(handle) = self.settings_window {
            let page = self.settings_page.clone();
            let result = handle.update(cx, |_, window, cx| {
                if let Some(page) = &page {
                    page.update(cx, |page, cx| page.select_section(section, cx));
                }
                window.activate_window();
            });
            if result.is_ok() {
                return;
            }
            self.settings_window = None;
            self.settings_page = None;
            if let Some(slot) = &self.settings_handle_slot {
                *slot.borrow_mut() = None;
            }
            if let Some(slot) = &self.settings_page_slot {
                *slot.borrow_mut() = None;
            }
        }

        let lang = self.lang();
        let (settings_width, settings_height) = self
            .settings
            .settings_window_size()
            .unwrap_or((980.0, 640.0));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::new(px(160.0), px(100.0)),
                size: Size {
                    width: px(settings_width),
                    height: px(settings_height),
                },
            })),
            titlebar: Some(TitlebarOptions {
                title: Some(lang.pick("設定", "Settings").into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            ..Default::default()
        };

        let snapshot = self.settings.clone();
        let app = cx.weak_entity();
        let page_slot = std::rc::Rc::new(std::cell::RefCell::new(None::<Entity<SettingsPage>>));
        let handle_slot = std::rc::Rc::new(std::cell::RefCell::new(None::<AnyWindowHandle>));
        self.settings_page_slot = Some(page_slot.clone());
        self.settings_handle_slot = Some(handle_slot.clone());
        let page_slot_for_window = page_slot.clone();
        let handle_slot_for_window = handle_slot.clone();
        let app_for_close = app.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            window.activate_window();
            *handle_slot_for_window.borrow_mut() = Some(window.window_handle());
            let app_for_close = app_for_close.clone();
            window.on_window_should_close(cx, move |_, cx| {
                if let Some(view) = app_for_close.upgrade() {
                    view.update(cx, |view, _| {
                        view.settings_window = None;
                        view.settings_page = None;
                        if let Some(slot) = &view.settings_handle_slot {
                            *slot.borrow_mut() = None;
                        }
                        if let Some(slot) = &view.settings_page_slot {
                            *slot.borrow_mut() = None;
                        }
                    });
                }
                true
            });
            let page = cx.new(|cx| SettingsPage::new(window, cx, app, &snapshot, section));
            *page_slot_for_window.borrow_mut() = Some(page.clone());
            page
        })
        .detach_and_log_err(cx);
    }
    // ---- アプリ更新 ----

    pub(crate) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_state.is_busy() {
            return;
        }
        self.update_state = UpdateState::Checking;
        self.update_pill_dismissed = false;
        let lang = self.lang();
        cx.notify();
        self._update_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { update::check(lang) })
                .await;
            let _ = this.update(cx, |view, cx| view.on_update_checked(result, cx));
        }));
    }

    fn on_update_checked(
        &mut self,
        result: Result<Option<UpdateInfo>, String>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Some(info)) => {
                self.update_state = UpdateState::Available(info);
                self.update_pill_dismissed = false;
            }
            Ok(None) => {
                self.update_state = UpdateState::UpToDate;
                self.update_pill_dismissed = false;
                self._pill_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(10))
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        if matches!(view.update_state, UpdateState::UpToDate) {
                            view.update_pill_dismissed = true;
                            cx.notify();
                        }
                    });
                }));
            }
            Err(message) => {
                self.update_state = UpdateState::Failed(message);
                self.update_pill_dismissed = false;
            }
        }
        cx.notify();
        self.notify_settings_page(cx);
    }

    fn retry_update(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.check_for_updates(cx);
    }

    fn dismiss_pill(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.update_pill_dismissed = true;
        cx.notify();
    }

    fn pill_install(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let UpdateState::Available(info) = self.update_state.clone() {
            self.open_install_confirm(info, window, cx);
        }
    }

    fn pill_relaunch(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.relaunch(cx);
    }

    pub(crate) fn relaunch(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Installed { app, placement } = self.update_state.clone() else {
            return;
        };
        let lang = self.lang();
        match update::launch_app(&app, lang) {
            Ok(()) => std::process::exit(0),
            Err(err) => {
                let message = match update::restore(&placement, lang) {
                    Ok(()) => lang.pick_owned(
                        format!("{err}（旧アプリを復元しました）"),
                        format!("{err} (the old app was restored)"),
                    ),
                    Err(restore_err) => lang.pick_owned(
                        format!("{err}（旧アプリの復元に失敗しました: {restore_err}）"),
                        format!("{err} (failed to restore the old app: {restore_err})"),
                    ),
                };
                self.update_state = UpdateState::Failed(message);
                self.update_pill_dismissed = false;
                cx.notify();
                self.notify_settings_page(cx);
            }
        }
    }

    pub(crate) fn open_install_confirm(
        &mut self,
        info: UpdateInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_webview_visible(false, cx);
        let weak = cx.weak_entity();
        let lang = self.lang();
        let current = update::app_version();
        let version = info.version.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let close_weak = weak.clone();
            let install_weak = weak.clone();
            let info_for_install = info.clone();
            dialog
                .on_close(move |_, _, cx| {
                    if let Some(view) = close_weak.upgrade() {
                        view.update(cx, |view, cx| view.set_webview_visible(true, cx));
                    }
                })
                .title(lang.pick("アップデートが有ります", "Update available"))
                .w(px(520.0))
                .child(
                    v_flex()
                        .gap_3()
                        .child(lang.pick(
                            "アプリの更新が有ります",
                            "A new version of the app is available",
                        ))
                        .child(format!("{}: v{current} → v{version}", lang.pick("アプリ", "App")))
                        .child(
                            div()
                                .text_sm()
                                .child(lang.pick(
                                    "ダウンロード後にアプリを置き換えます。完了後は任意のタイミングで再起動できます。",
                                    "The app will be replaced after downloading. You can relaunch it any time afterwards.",
                                )),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancel-install")
                                .label(lang.pick("後で", "Later"))
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-install")
                                .primary()
                                .label(lang.pick("インストール", "Install"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    if let Some(view) = install_weak.upgrade() {
                                        let info = info_for_install.clone();
                                        view.update(cx, |view, cx| view.begin_install(info, cx));
                                    }
                                }),
                        ),
                )
        });
    }

    fn begin_install(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(self.update_state, UpdateState::Installing(_, _)) {
            return;
        }
        let lang = self.lang();
        self.update_state = UpdateState::Installing(InstallPhase::Downloading, None);
        self.update_pill_dismissed = false;
        cx.notify();
        self.notify_settings_page(cx);

        let running_bundle = update::running_app_bundle();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let work_dir: PathBuf = match &running_bundle {
            Some(app) => app
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(std::env::temp_dir)
                .join(format!(".tree-sns-viewer-update-{}", std::process::id())),
            None => std::env::temp_dir().join(format!(
                "tree-sns-viewer-update-{}-{nanos}",
                std::process::id()
            )),
        };

        self._update_task = Some(cx.spawn(async move |this, cx| {
            let fail = |this: &WeakEntity<AppView>, cx: &mut gpui_kit::AsyncApp, message: String, work_dir: &PathBuf, keep: bool| {
                if !keep {
                    let _ = std::fs::remove_dir_all(work_dir);
                }
                let _ = this.update(cx, |view, cx| {
                    view.update_state = UpdateState::Failed(message);
                    view.update_pill_dismissed = false;
                    view.notify_settings_page(cx);
                    cx.notify();
                });
            };
            let set_phase = |this: &WeakEntity<AppView>, cx: &mut gpui_kit::AsyncApp, phase: InstallPhase, pct: Option<u8>| {
                let _ = this.update(cx, |view, cx| {
                    view.update_state = UpdateState::Installing(phase, pct);
                    view.notify_settings_page(cx);
                    cx.notify();
                });
            };

            let _ = std::fs::remove_dir_all(&work_dir);
            if let Err(err) = std::fs::create_dir_all(&work_dir) {
                let message = lang.pick_owned(
                    format!("更新用の一時ディレクトリを作成できません: {err}"),
                    format!("Could not create the update work directory: {err}"),
                );
                fail(&this, cx, message, &work_dir, false);
                return;
            }
            let zip_path = work_dir.join("update.zip");
            let total = content_length(&info.url);
            let mut child = match update::spawn_download(&info.url, &zip_path) {
                Ok(child) => child,
                Err(err) => {
                    fail(&this, cx, err, &work_dir, false);
                    return;
                }
            };
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let received = std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
                let pct = total
                    .filter(|t| *t > 0)
                    .map(|t| ((received * 100 / t).min(100)) as u8);
                set_phase(&this, cx, InstallPhase::Downloading, pct);
                match child.try_wait() {
                    Ok(Some(status)) => {
                        if !status.success() {
                            let message = lang.pick_owned(
                                "更新ZIPをダウンロードできませんでした。".to_string(),
                                "Could not download the update zip.".to_string(),
                            );
                            fail(&this, cx, message, &work_dir, false);
                            return;
                        }
                        break;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        fail(&this, cx, err.to_string(), &work_dir, false);
                        return;
                    }
                }
            }
            set_phase(&this, cx, InstallPhase::Verifying, None);
            match update::sha256_file(&zip_path, lang) {
                Ok(actual) => {
                    if !actual.eq_ignore_ascii_case(&info.sha256) {
                        let message = lang.pick_owned(
                            "更新ZIPのチェックサムが一致しません。".to_string(),
                            "The update zip checksum does not match.".to_string(),
                        );
                        fail(&this, cx, message, &work_dir, false);
                        return;
                    }
                }
                Err(message) => {
                    fail(&this, cx, message, &work_dir, false);
                    return;
                }
            }
            set_phase(&this, cx, InstallPhase::Extracting, None);
            let extract_dir = work_dir.join("extracted");
            if let Err(err) = std::fs::create_dir_all(&extract_dir) {
                fail(&this, cx, err.to_string(), &work_dir, false);
                return;
            }
            if let Err(message) = update::run_command(
                "/usr/bin/ditto",
                &[
                    "-x",
                    "-k",
                    &zip_path.to_string_lossy(),
                    &extract_dir.to_string_lossy(),
                ],
                lang,
            ) {
                fail(&this, cx, message, &work_dir, false);
                return;
            }
            let Some(new_app) = update::find_app_bundle(&extract_dir) else {
                let message = lang.pick_owned(
                    "更新ZIPにアプリケーションバンドルが含まれていません。".to_string(),
                    "The update zip does not contain an app bundle.".to_string(),
                );
                fail(&this, cx, message, &work_dir, false);
                return;
            };
            if let Err(message) = update::verify_app(&new_app, lang) {
                fail(&this, cx, message, &work_dir, false);
                return;
            }
            match &running_bundle {
                Some(target) => {
                    set_phase(&this, cx, InstallPhase::Placing, None);
                    match update::place_app(target, &new_app, lang) {
                        Ok(placement) => {
                            let app = placement.destination.clone();
                            let _ = std::fs::remove_dir_all(&work_dir);
                            let _ = this.update(cx, |view, cx| {
                                view.update_state = UpdateState::Installed { app, placement };
                                view.update_pill_dismissed = false;
                                view.notify_settings_page(cx);
                                cx.notify();
                            });
                        }
                        Err(message) => fail(&this, cx, message, &work_dir, false),
                    }
                }
                None => {
                    update::reveal_app(&new_app);
                    let message = lang.pick_owned(
                        "開発ビルドのため自動更新できません。Finderで表示したアプリを確認してください。".to_string(),
                        "This is a development build and cannot auto-update. Check the app shown in Finder.".to_string(),
                    );
                    fail(&this, cx, message, &work_dir, true);
                }
            }
        }));
    }
}

fn content_length(url: &str) -> Option<u64> {
    let output = std::process::Command::new("/usr/bin/curl")
        .args(["-fsSI", "--max-time", "10", url])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            if let Ok(length) = value.trim().parse::<u64>() {
                return Some(length);
            }
        }
    }
    None
}

impl Focusable for AppView {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        {
            let viewport = window.viewport_size();
            let current = self.settings.window_size();
            let size = (f32::from(viewport.width), f32::from(viewport.height));
            self.note_window_size(current, AppSettings::set_window_size, size, cx);
        }
        let lang = self.lang();
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new().child(div().flex_1()).child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(self.update_pill(cx))
                        .child(
                            Button::new("open-settings")
                                .ghost()
                                .icon(IconName::Settings)
                                .tooltip(lang.pick("設定", "Settings"))
                                .on_click(cx.listener(Self::open_settings)),
                        )
                        .child(
                            Button::new("open-about")
                                .ghost()
                                .icon(IconName::Info)
                                .tooltip("About")
                                .on_click(cx.listener(Self::open_about)),
                        ),
                ),
            )
            .child(div().flex_1().child(self.webview.clone()))
    }
}

impl AppView {
    fn update_pill(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if self.update_pill_dismissed {
            return div().into_any_element();
        }
        let lang = self.lang();
        let (text, icon, tint) = match &self.update_state {
            UpdateState::Idle | UpdateState::UpToDate => {
                if matches!(self.update_state, UpdateState::Idle) {
                    return div().into_any_element();
                }
                (
                    lang.pick("アップデートは有りません", "No updates available")
                        .to_string(),
                    gpui_kit::assets::IconName::CircleCheck,
                    cx.theme().success,
                )
            }
            UpdateState::Checking => (
                lang.pick("アップデートを確認中", "Checking for updates")
                    .to_string(),
                gpui_kit::assets::IconName::LoaderCircle,
                cx.theme().primary,
            ),
            UpdateState::Available(_) => (
                lang.pick("アプリの更新が有ります", "Update available")
                    .to_string(),
                gpui_kit::assets::IconName::Download,
                cx.theme().warning,
            ),
            UpdateState::Installing(phase, pct) => {
                let phase_text = match phase {
                    InstallPhase::Downloading => match pct {
                        Some(pct) => format!("{pct}%"),
                        None => lang.pick("ダウンロード中", "Downloading").to_string(),
                    },
                    InstallPhase::Verifying => {
                        lang.pick("ダウンロードを検証中", "Verifying").to_string()
                    }
                    InstallPhase::Extracting => lang.pick("展開中", "Extracting").to_string(),
                    InstallPhase::Placing => lang.pick("アプリを配置中", "Placing").to_string(),
                };
                (
                    phase_text,
                    gpui_kit::assets::IconName::LoaderCircle,
                    cx.theme().primary,
                )
            }
            UpdateState::Installed { .. } => (
                lang.pick("アップデートが完了しました", "Update ready")
                    .to_string(),
                gpui_kit::assets::IconName::CircleCheckBig,
                cx.theme().success,
            ),
            UpdateState::Failed(_) => (
                lang.pick("更新に失敗", "Update failed").to_string(),
                gpui_kit::assets::IconName::TriangleAlert,
                cx.theme().danger,
            ),
        };
        let mut pill = h_flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .border_1()
            .border_color(tint.alpha(0.4))
            .bg(tint.alpha(0.12))
            .px_2()
            .py_1()
            .text_sm()
            .child(Icon::new(icon).small().text_color(tint))
            .child(text);
        match &self.update_state {
            UpdateState::Available(_) => {
                pill = pill.child(
                    Button::new("pill-install")
                        .primary()
                        .xsmall()
                        .label(lang.pick("インストール", "Install"))
                        .on_click(cx.listener(Self::pill_install)),
                );
            }
            UpdateState::Installed { .. } => {
                pill = pill.child(
                    Button::new("pill-relaunch")
                        .primary()
                        .xsmall()
                        .label(lang.pick("再起動", "Relaunch"))
                        .on_click(cx.listener(Self::pill_relaunch)),
                );
            }
            UpdateState::Failed(_) => {
                pill = pill.child(
                    Button::new("pill-retry")
                        .xsmall()
                        .label(lang.pick("再実行", "Retry"))
                        .on_click(cx.listener(Self::retry_update)),
                );
            }
            _ => {}
        }
        pill = pill.child(
            Button::new("pill-close")
                .ghost()
                .xsmall()
                .icon(gpui_kit::assets::IconName::X)
                .on_click(cx.listener(Self::dismiss_pill)),
        );
        pill.into_any_element()
    }
}
