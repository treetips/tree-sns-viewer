//! 設定ページ。左ナビでセクションを切り替え、右側にグループカード形式で設定を表示する。
//! 構造は tree-movie-downloader の設定画面に倣う。About は最下段に固定する。

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::group_box::{GroupBox, GroupBoxVariants as _};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::input::{InputEvent, InputState, NumberInput};
use gpui_kit::component::link::Link;
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable as _, Icon, IndexPath, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, img, px, App, Context, Entity, FocusHandle, IntoElement, KeyDownEvent, ObjectFit, Render,
    SharedString, StyleRefinement, Subscription, Window,
};

use crate::app_view::{AppView, InstallPhase, UpdateState};
use crate::flowing_light::FlowingLightFrame;
use crate::i18n::Lang;
use crate::settings::Settings as AppSettings;
use crate::update;

/// 設定ダイアログの左ナビで切り替えるセクション。About は最下段に固定する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    XSettings,
    About,
}

impl SettingsSection {
    pub(crate) const SETTINGS: [Self; 2] = [Self::General, Self::XSettings];

    fn id(self) -> &'static str {
        match self {
            SettingsSection::General => "settings-nav-general",
            SettingsSection::XSettings => "settings-nav-x",
            SettingsSection::About => "settings-nav-about",
        }
    }

    fn label(self, lang: Lang) -> &'static str {
        match self {
            SettingsSection::General => lang.pick("基本設定", "Basic"),
            SettingsSection::XSettings => "X",
            SettingsSection::About => "About",
        }
    }

    fn icon(self) -> gpui_kit::assets::IconName {
        match self {
            SettingsSection::General => gpui_kit::assets::IconName::Settings2,
            SettingsSection::XSettings => gpui_kit::assets::IconName::AtSign,
            SettingsSection::About => gpui_kit::assets::IconName::Info,
        }
    }
}

/// 設定ページの状態。設定の本体は AppView が持ち、ここからは WeakEntity 経由で読み書きする。
pub struct SettingsPage {
    focus_handle: FocusHandle,
    app: gpui_kit::WeakEntity<AppView>,
    section: SettingsSection,
    language_select: Entity<SelectState<Vec<SharedString>>>,
    interval_input: Entity<InputState>,
    periodic_interval_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

fn language_labels(lang: Lang) -> Vec<SharedString> {
    match lang {
        Lang::Japanese => vec![
            "自動".into(),
            "日本語 (ja-JP)".into(),
            "英語 (en-US)".into(),
        ],
        Lang::English => {
            vec![
                "Automatic".into(),
                "Japanese (ja-JP)".into(),
                "English (en-US)".into(),
            ]
        }
    }
}

impl SettingsPage {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        app: gpui_kit::WeakEntity<AppView>,
        initial_settings: &AppSettings,
        initial_section: SettingsSection,
    ) -> Self {
        // 生成中は AppView の更新中に当たるため、初期値は呼び出し側から受け取る。
        let lang = initial_settings.resolved_lang();
        let language_index = initial_settings.language_index();
        let interval_secs = initial_settings.reload_interval_secs();
        let periodic_hours = initial_settings.periodic_reload_interval_hours();

        let language_select = cx.new(|cx| {
            SelectState::new(
                language_labels(lang),
                Some(IndexPath::new(language_index)),
                window,
                cx,
            )
        });
        let interval_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(interval_secs.to_string())
                .min(crate::settings::MIN_RELOAD_INTERVAL_SECS as f64)
                .max(3600.0)
                .step(1.0)
        });
        let periodic_interval_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(periodic_hours.to_string())
                .min(crate::settings::MIN_PERIODIC_RELOAD_INTERVAL_HOURS as f64)
                .max(crate::settings::MAX_PERIODIC_RELOAD_INTERVAL_HOURS as f64)
                .step(1.0)
        });

        let language_subscription = cx.subscribe_in(
            &language_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                this.set_language_index(index.row, window, cx);
            },
        );
        let interval_subscription = cx.subscribe_in(
            &interval_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Ok(value) = state.read(cx).value().parse::<f64>() {
                        if let Some(view) = this.app.upgrade() {
                            view.update(cx, |view, cx| view.apply_reload_interval(value, cx));
                        }
                    }
                }
            },
        );

        let periodic_interval_subscription = cx.subscribe_in(
            &periodic_interval_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Ok(value) = state.read(cx).value().parse::<f64>() {
                        if let Some(view) = this.app.upgrade() {
                            view.update(cx, |view, cx| {
                                view.apply_periodic_reload_interval(value, cx)
                            });
                        }
                    }
                }
            },
        );

        // Escで閉じられるよう、初期フォーカスをルートに置く。入力欄への自動フォーカスは無いため競合しない。
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        Self {
            focus_handle,
            app,
            section: initial_section,
            language_select,
            interval_input,
            periodic_interval_input,
            _subscriptions: vec![
                language_subscription,
                interval_subscription,
                periodic_interval_subscription,
            ],
        }
    }

    pub fn select_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    fn app_settings(&self, cx: &App) -> Option<AppSettings> {
        self.app
            .upgrade()
            .map(|view| view.read(cx).app_settings().clone())
    }

    fn lang(&self, cx: &App) -> Lang {
        self.app_settings(cx)
            .map(|s| s.resolved_lang())
            .unwrap_or(Lang::Japanese)
    }

    fn set_language_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.app.upgrade() {
            view.update(cx, |view, cx| view.set_language_index(index, cx));
        }
        self.relabel_language(window, cx);
        cx.notify();
    }

    fn relabel_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (lang, index) = self
            .app_settings(cx)
            .map(|s| (s.resolved_lang(), s.language_index()))
            .unwrap_or((Lang::Japanese, 1));
        self.language_select = cx.new(|cx| {
            SelectState::new(
                language_labels(lang),
                Some(IndexPath::new(index)),
                window,
                cx,
            )
        });
    }

    fn check_for_updates(
        &mut self,
        _: &gpui_kit::ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.app.upgrade() {
            view.update(cx, |view, cx| view.check_for_updates(cx));
        }
    }

    fn open_install_confirm(
        &mut self,
        _: &gpui_kit::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view_entity) = self.app.upgrade() else {
            return;
        };
        let state = view_entity.read(cx).update_state_clone();
        if let UpdateState::Available(info) = state {
            view_entity.update(cx, |view, cx| view.open_install_confirm(info, window, cx));
        }
    }

    fn relaunch(&mut self, _: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.app.upgrade() {
            view.update(cx, |view, cx| view.relaunch(cx));
        }
    }

    fn sidebar_button(
        &self,
        section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let lang = self.lang(cx);
        let selected = self.section == section;
        let tile_color = match section {
            SettingsSection::General => cx.theme().primary,
            SettingsSection::XSettings => cx.theme().foreground,
            SettingsSection::About => cx.theme().muted_foreground,
        };
        FlowingLightFrame::with_radius(
            section.id(),
            selected,
            px(8.0),
            h_flex()
                .id(section.id())
                .w_full()
                .h(px(36.0))
                .px_2()
                .gap_3()
                .items_center()
                .rounded(px(8.0))
                .cursor_pointer()
                .when(selected, |this| this.bg(cx.theme().accent))
                .when(!selected, |this| {
                    this.hover(|this| this.bg(cx.theme().accent.opacity(0.6)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_section(section, cx);
                }))
                .child(
                    div()
                        .size_7()
                        .flex_shrink_0()
                        .rounded(px(7.0))
                        .bg(tile_color)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(section.icon())
                                .xsmall()
                                .text_color(cx.theme().primary_foreground),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .when(selected, |this| this.font_medium())
                        .text_color(if selected {
                            cx.theme().accent_foreground
                        } else {
                            cx.theme().foreground
                        })
                        .child(section.label(lang)),
                ),
        )
        .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang(cx);
        v_flex()
            .w(px(230.0))
            .flex_shrink_0()
            .h_full()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .px_2()
                    .pt_2()
                    .pb_4()
                    .child(
                        img("images/icon-tree-01.png")
                            .w(px(36.0))
                            .h(px(36.0))
                            .rounded(px(8.0))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(div().text_sm().font_medium().child("Tree SNS Viewer"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("v{}", update::app_version())),
                            ),
                    ),
            )
            .children(
                SettingsSection::SETTINGS
                    .iter()
                    .map(|section| self.sidebar_button(*section, cx)),
            )
            .child(div().flex_1())
            .child(self.sidebar_button(SettingsSection::About, cx))
            .when(false, |this| {
                let _ = lang;
                this
            })
    }

    fn render_general_section(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang(cx);
        let settings = self.app_settings(cx).unwrap_or_default();
        v_flex()
            .gap_2()
            .child(
                settings_group(cx)
                    .child(setting_row(
                        lang.pick("外観モード", "Appearance"),
                        RadioGroup::horizontal("appearance")
                            .children([
                                lang.pick("自動", "Automatic"),
                                lang.pick("ライト", "Light"),
                                lang.pick("ダーク", "Dark"),
                            ])
                            .selected_index(Some(settings.appearance_index()))
                            .on_change(cx.listener(|this, index, _, cx| {
                                if let Some(view) = this.app.upgrade() {
                                    let index = *index;
                                    view.update(cx, |view, cx| {
                                        view.set_appearance_index(index, cx)
                                    });
                                }
                            })),
                        None,
                    ))
                    .child(setting_row(
                        lang.pick("言語", "Language"),
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(Select::new(&self.language_select).w_full())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(lang.pick(
                                        "表示言語は即時に反映されます。",
                                        "The display language changes immediately.",
                                    )),
                            ),
                        Some(info_popover(
                            "language-info",
                            lang.pick(
                                "表示言語を切り替えます。画面の表示は直ちに切り替わります。自動の場合はOSの言語設定に従います。",
                                "Switch the display language. The screen updates immediately. Automatic follows your OS language setting.",
                            ),
                        )),
                    ))
                    .child(setting_row(
                        lang.pick("文字の大きさ", "Font size"),
                        RadioGroup::horizontal("font-scale")
                            .children([
                                lang.pick("小さい", "Small"),
                                lang.pick("標準", "Standard"),
                                lang.pick("大きい", "Large"),
                            ])
                            .selected_index(Some(settings.font_size_index()))
                            .on_change(cx.listener(|this, index, _, cx| {
                                if let Some(view) = this.app.upgrade() {
                                    let index = *index;
                                    view.update(cx, |view, cx| {
                                        view.set_font_size_index(index, cx)
                                    });
                                }
                            })),
                        None,
                    )),
            )
    }

    fn render_x_section(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang(cx);
        let settings = self.app_settings(cx).unwrap_or_default();
        let hover_on = settings.hover_preview_enabled();
        v_flex()
            .gap_2()
            .child(settings_group(cx).child(setting_row(
                lang.pick("デフォルト表示タブ", "Default tab"),
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        RadioGroup::horizontal("home-tab")
                            .children([
                                lang.pick("おすすめ", "For you"),
                                lang.pick("フォロー中", "Following"),
                            ])
                            .selected_index(Some(settings.home_tab_index()))
                            .on_change(cx.listener(|this, index, _, cx| {
                                if let Some(view) = this.app.upgrade() {
                                    let index = *index;
                                    view.update(cx, |view, cx| view.set_home_tab_index(index, cx));
                                }
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(lang.pick(
                                "起動時と設定変更時に適用されます。",
                                "Applied on launch and when changed in settings.",
                            )),
                    ),
                None,
            ))
                    .child(setting_row(
                        lang.pick("フォロー中の表示順", "Following sort order"),
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(
                                RadioGroup::horizontal("following-sort")
                                    .children([
                                        lang.pick("新着", "Latest"),
                                        lang.pick("人気", "Popular"),
                                    ])
                                    .selected_index(Some(settings.following_sort_index()))
                                    .on_change(cx.listener(|this, index, _, cx| {
                                        if let Some(view) = this.app.upgrade() {
                                            let index = *index;
                                            view.update(cx, |view, cx| {
                                                view.set_following_sort_index(index, cx)
                                            });
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(lang.pick(
                                        "フォロー中タブの投稿の並び順です。起動時と自動読み込み時に適用されます。",
                                        "The post order in the Following tab. Applied on launch and on each auto reload.",
                                    )),
                            ),
                        None,
                    ))
                    .child(setting_row(
                        lang.pick("広告を表示する", "Show ads"),
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(
                                Switch::new("show-ads")
                                    .checked(settings.show_ads_enabled())
                                    .on_change(cx.listener(|this, value, _, cx| {
                                        if let Some(view) = this.app.upgrade() {
                                            let enabled = *value;
                                            view.update(cx, |view, cx| {
                                                view.set_show_ads_enabled(enabled, cx)
                                            });
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(lang.pick(
                                        "オフのとき広告ポストを非表示にします。",
                                        "When off, promoted posts are hidden.",
                                    )),
                            ),
                        None,
                    )))
            .child(
                settings_group(cx)
                    .child(setting_row(
                        lang.pick("動画を自動読み込みする", "Load videos automatically"),
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(
                                Switch::new("video-auto-load")
                                    .checked(settings.video_auto_load_enabled())
                                    .on_change(cx.listener(|this, value, _, cx| {
                                        if let Some(view) = this.app.upgrade() {
                                            let enabled = *value;
                                            view.update(cx, |view, cx| {
                                                view.set_video_auto_load_enabled(enabled, cx)
                                            });
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(lang.pick(
                                        "オンのときは画面内の動画を自動再生（ミュート）します。オフのときは停止して読み込みを抑えます。",
                                        "When on, videos in view play automatically (muted). When off, they stay paused and loading is suppressed.",
                                    )),
                            ),
                        None,
                    ))
                    .child(setting_row(
                        lang.pick("ホバー時の動画再生", "Video playback on hover"),
                        Switch::new("hover-preview")
                            .checked(hover_on)
                            .on_change(cx.listener(|this, value, _, cx| {
                                if let Some(view) = this.app.upgrade() {
                                    let enabled = *value;
                                    view.update(cx, |view, cx| {
                                        view.set_hover_preview_enabled(enabled, cx)
                                    });
                                }
                            })),
                        Some(info_popover(
                            "hover-preview-info",
                            lang.pick(
                                "タイムラインの動画にマウスを合わせると自動で再生します。",
                                "Videos in the timeline play automatically when hovered.",
                            ),
                        )),
                    ))
                    .child(setting_row(
                        lang.pick("ホバー時に音声を再生", "Play audio on hover"),
                        Switch::new("hover-preview-audio")
                            .checked(settings.hover_preview_audio_enabled())
                            .disabled(!hover_on)
                            .on_change(cx.listener(|this, value, _, cx| {
                                if let Some(view) = this.app.upgrade() {
                                    let enabled = *value;
                                    view.update(cx, |view, cx| {
                                        view.set_hover_preview_audio_enabled(enabled, cx)
                                    });
                                }
                            })),
                        None,
                    )),
            )
            .child(
                settings_group(cx).child(setting_row(
                    lang.pick("再読み込み間隔\n（単位は秒）", "Reload interval\n(Unit: seconds)"),
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            div()
                                .w(px(200.0))
                                .child(NumberInput::new(&self.interval_input)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(lang.pick(
                                    "「N件のポストを表示」をクリックして自動的に再読み込みする間隔です。最低10秒です。",
                                    "Interval at which \"Show posts\" is clicked automatically. Minimum 10 seconds.",
                                )),
                        ),
                    None,
                )))
            .child(
                settings_group(cx).child(setting_row(
                    lang.pick("ページの再読み込み間隔\n（単位は時間）", "Page reload interval\n(Unit: hours)"),
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            div()
                                .w(px(200.0))
                                .child(NumberInput::new(&self.periodic_interval_input)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(lang.pick(
                                    "ホーム画面で表示からこの時間が経ち先頭付近にいるときにページを再読み込みします。長時間の自動読み込みで蓄積する表示データを破棄するためです。",
                                    "Reloads the page on the home timeline after this much time when near the top. Discards data accumulated by long-running auto reload.",
                                )),
                        ),
                    None,
                )))
    }

    fn render_about_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang(cx);
        let state = self
            .app
            .upgrade()
            .map(|view| view.read(cx).update_state_clone())
            .unwrap_or(UpdateState::Idle);
        h_flex()
            .size_full()
            .justify_center()
            .child(
                div()
                    .id("about-scroll")
                    .w_full()
                    .max_w(px(680.0))
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .gap_6()
                            .px_6()
                            .py_8()
                            .child(about_section(
                                lang.pick("アプリケーション", "Application"),
                                v_flex()
                                    .gap_2()
                                    .child(
                                        v_flex()
                                            .items_start()
                                            .gap_2()
                                            .child(
                                                img("images/icon-tree-01.png")
                                                    .w(px(72.0))
                                                    .h(px(80.0))
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                            .child(
                                                div()
                                                    .text_xl()
                                                    .font_semibold()
                                                    .child("Tree SNS Viewer"),
                                            ),
                                    )
                                    .child(about_row(
                                        lang.pick("バージョン", "Version"),
                                        update::app_version(),
                                        cx,
                                    ))
                                    .child(about_row(
                                        "GitHub",
                                        Link::new("about-github")
                                            .href(update::REPO_URL)
                                            .child(update::REPO_URL),
                                        cx,
                                    ))
                                    .child(about_row(
                                        "Copyright",
                                        "Copyright @2026 treetips555",
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .pt_2()
                                            .text_sm()
                                            .child(lang.pick(
                                                "X（x.com）のタイムラインを WKWebView で表示し、一定間隔で「N件のポストを表示」を自動的にクリックして再読み込みする macOS 向けビューアーです。GPUI / GPUI Kit と Wry（WKWebView）で構築されています。",
                                                "A macOS viewer that shows the X (x.com) timeline in WKWebView and automatically clicks \"Show posts\" at a set interval to reload. Built with GPUI / GPUI Kit and Wry (WKWebView).",
                                            )),
                                    ),
                                cx,
                            ),
                            )
                            .child(
                                gpui_kit::component::separator::Separator::horizontal(),
                            )
                            .child(about_section(
                                lang.pick("アップデート", "Updates"),
                                self.render_update_content(&state, lang, cx),
                                cx,
                            )),
                    ),
            )
    }

    fn render_update_content(
        &self,
        state: &UpdateState,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut column = v_flex().gap_4().w_full();
        if let Some((message, tint)) = update_status(state, lang, cx) {
            column = column.child(
                div()
                    .p_2()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(tint)
                    .bg(tint.opacity(0.12))
                    .child(message),
            );
        }
        let button = match state {
            UpdateState::Checking => Button::new("update-check")
                .primary()
                .flex_1()
                .loading(true)
                .disabled(true)
                .label(lang.pick("アップデートを確認中", "Checking for updates")),
            UpdateState::Installing(phase, pct) => {
                let label = match phase {
                    InstallPhase::Downloading => match pct {
                        Some(pct) => {
                            format!("{}: {pct}%", lang.pick("ダウンロード中", "Downloading"))
                        }
                        None => lang.pick("ダウンロード中", "Downloading").to_string(),
                    },
                    InstallPhase::Verifying => lang
                        .pick("ダウンロードを検証中", "Verifying download")
                        .to_string(),
                    InstallPhase::Extracting => lang.pick("展開中", "Extracting").to_string(),
                    InstallPhase::Placing => lang.pick("アプリを配置中", "Placing app").to_string(),
                };
                Button::new("update-installing")
                    .primary()
                    .flex_1()
                    .loading(true)
                    .disabled(true)
                    .label(label)
            }
            UpdateState::Available(_) => Button::new("install-app-update")
                .primary()
                .flex_1()
                .label(lang.pick("インストール", "Install"))
                .on_click(cx.listener(Self::open_install_confirm)),
            UpdateState::Installed { .. } => Button::new("relaunch-app-update")
                .primary()
                .flex_1()
                .label(lang.pick("再起動", "Relaunch"))
                .on_click(cx.listener(Self::relaunch)),
            UpdateState::Failed(_) => Button::new("retry-app-update")
                .flex_1()
                .label(lang.pick("再実行", "Retry"))
                .on_click(cx.listener(Self::check_for_updates)),
            _ => Button::new("check-update")
                .primary()
                .flex_1()
                .label(lang.pick("アップデートを確認", "Check for updates"))
                .on_click(cx.listener(Self::check_for_updates)),
        };
        column.child(h_flex().w_full().child(button))
    }
}

fn update_status(state: &UpdateState, lang: Lang, cx: &App) -> Option<(String, gpui_kit::Hsla)> {
    let (message, tint) = match state {
        UpdateState::Idle => return None,
        UpdateState::Checking => (
            lang.pick("アップデートを確認しています…", "Checking for updates…")
                .to_string(),
            cx.theme().primary,
        ),
        UpdateState::UpToDate => (
            lang.pick("アプリは最新です。", "The app is up to date.")
                .to_string(),
            cx.theme().success,
        ),
        UpdateState::Failed(message) => (message.clone(), cx.theme().danger),
        UpdateState::Available(info) => (
            lang.pick_owned(
                format!("アプリを v{} にアップデートできます。", info.version),
                format!("The app can be updated to v{}.", info.version),
            ),
            cx.theme().warning,
        ),
        UpdateState::Installing(phase, pct) => {
            let phase_text = match phase {
                InstallPhase::Downloading => match pct {
                    Some(pct) => lang.pick_owned(
                        format!("ダウンロード中: {pct}%"),
                        format!("Downloading: {pct}%"),
                    ),
                    None => lang.pick("ダウンロード中", "Downloading").to_string(),
                },
                InstallPhase::Verifying => lang
                    .pick("ダウンロードを検証中", "Verifying download")
                    .to_string(),
                InstallPhase::Extracting => lang.pick("展開中", "Extracting").to_string(),
                InstallPhase::Placing => lang.pick("アプリを配置中", "Placing app").to_string(),
            };
            (
                lang.pick_owned(
                    format!("アプリをインストール中: {phase_text}"),
                    format!("Installing the app: {phase_text}"),
                ),
                cx.theme().primary,
            )
        }
        UpdateState::Installed { .. } => (
            lang.pick(
                "アプリの更新が完了しました。再起動すると適用されます。",
                "The update is ready. Relaunch to apply it.",
            )
            .to_string(),
            cx.theme().success,
        ),
    };
    Some((message, tint))
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        {
            let viewport = window.viewport_size();
            let size = (f32::from(viewport.width), f32::from(viewport.height));
            if let Some(view) = self.app.upgrade() {
                view.update(cx, |view, cx| view.note_settings_window_size(size, cx));
            }
        }
        let section_content: gpui_kit::AnyElement = match self.section {
            SettingsSection::General => self.render_general_section(cx).into_any_element(),
            SettingsSection::XSettings => self.render_x_section(cx).into_any_element(),
            SettingsSection::About => self.render_about_section(cx).into_any_element(),
        };
        let content: gpui_kit::AnyElement = if self.section == SettingsSection::About {
            section_content
        } else {
            div()
                .id("settings-scroll")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap_8()
                        .px_8()
                        .py_8()
                        .child(section_content),
                )
                .into_any_element()
        };

        h_flex()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    // 更新確認ダイアログ表示中は、ダイアログ側のEsc操作として扱う。
                    let dialog_open = this
                        .app
                        .upgrade()
                        .is_some_and(|view| view.read(cx).install_dialog_open);
                    if !dialog_open {
                        window.remove_window();
                    }
                }
            }))
            .size_full()
            .child(self.render_sidebar(cx))
            .child(div().flex_1().min_w_0().min_h_0().h_full().child(content))
    }
}

fn about_section(name: &str, content: impl IntoElement, cx: &App) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .gap_6()
        .child(
            div()
                .w_24()
                .flex_shrink_0()
                .flex()
                .items_center()
                .text_sm()
                .font_medium()
                .text_color(cx.theme().muted_foreground)
                .child(name.to_string()),
        )
        .child(div().flex_1().min_w_0().child(content))
}

fn about_row(label: &str, value: impl IntoElement, cx: &App) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_start()
        .gap_4()
        .child(
            div()
                .w_24()
                .flex_shrink_0()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string()),
        )
        .child(div().flex_1().min_w_0().text_sm().child(value))
}

fn setting_row(
    label: &str,
    controls: impl IntoElement + 'static,
    info: Option<HoverCard>,
) -> gpui_kit::AnyElement {
    let mut row = h_flex()
        .w_full()
        .items_center()
        .gap_4()
        .child(
            div()
                .w(px(160.0))
                .flex_shrink_0()
                .text_sm()
                .child(label.to_string()),
        )
        .child(div().flex_1().min_w_0().child(controls));
    if let Some(info) = info {
        row = row.child(info);
    }
    row.into_any_element()
}

fn info_popover(id: &'static str, text: &'static str) -> HoverCard {
    HoverCard::new(id)
        .trigger(
            Button::new(SharedString::from(format!("info-trigger-{id}")))
                .ghost()
                .small()
                .icon(gpui_kit::assets::IconName::Info)
                .tooltip("説明を表示"),
        )
        .child(div().max_w(px(340.0)).p_3().text_xs().child(text))
}

fn settings_group(cx: &App) -> GroupBox {
    GroupBox::new().fill().content_style(
        StyleRefinement::default()
            .border_1()
            .border_color(cx.theme().border),
    )
}
