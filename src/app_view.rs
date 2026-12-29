use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::{
    h_flex, v_flex, window_corner_radii, ActiveTheme, Icon, IconName, InteractiveElementExt as _,
    Theme, ThemeMode, WindowExt, TITLE_BAR_HEIGHT,
};
#[cfg(debug_assertions)]
use gpui_kit::deferred;
use gpui_kit::TaskExt as _;
use gpui_kit::{
    div, px, AnyWindowHandle, App, AppContext as _, Bounds, ClickEvent, Context, DisplayId, Entity,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton, NavigationDirection,
    ParentElement as _, Pixels, Point, Render, Size, Styled as _, Subscription, Task,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions,
};
use gpui_webview::WebView;

use crate::auto_reload::{
    ads_script, auto_reload_script_for, reset_probe_script_for, select_following_sort_script,
    select_home_tab_script_for, video_script,
};
use crate::flowing_light::FlowingLightFrame;
use crate::i18n::Lang;
use crate::settings::{webview_zoom, Settings as AppSettings, SnsService};
use crate::settings_page::{SettingsPage, SettingsSection};
use crate::update::{self, UpdateInfo};

/// 外観モードを現在の設定でテーマへ反映する。
pub fn apply_appearance(settings: &AppSettings, cx: &mut App) {
    let mode = match settings.appearance_index() {
        1 => ThemeMode::Light,
        2 => ThemeMode::Dark,
        _ => ThemeMode::from(cx.window_appearance()),
    };
    Theme::change(mode, None, cx);
}

/// ウィンドウ外枠の色。前景色を半透明にした中間グレーで、黒いデスクトップ背景の上でも白い背景の上でも境界が判る。
/// Why not テーマの境界色か: ダークモードでは黒に近く、黒い背景の上で境界が消えてしまうため。
pub(crate) fn window_border_color(cx: &App) -> gpui_kit::Hsla {
    cx.theme().foreground.alpha(0.45)
}

/// 記録したウィンドウ配置。座標はGPUIのウィンドウ生成座標系（コンテンツ左上基準）で保持する。
#[derive(Clone, Debug)]
pub(crate) struct WindowPlacement {
    origin: (f32, f32),
    size: (f32, f32),
    display_uuid: Option<String>,
}

/// 現在のウィンドウ配置を記録する。全画面表示中は通常配置を上書きしないようNoneを返す。
/// Why not フレームのまま保存するか: 設定ウィンドウはネイティブのタイトルバー分だけフレームがずれるため、
/// コンテンツ基準へ寄せないと復元時に少しずつずれていく。サイズもコンテンツ基準で既存設定と揃える。
pub(crate) fn capture_window_placement(window: &Window, cx: &App) -> Option<WindowPlacement> {
    if matches!(window.window_bounds(), WindowBounds::Fullscreen(_)) {
        return None;
    }
    let frame = window.bounds();
    let viewport = window.viewport_size();
    let origin_x = f32::from(frame.origin.x);
    let origin_y =
        f32::from(frame.origin.y) + (f32::from(frame.size.height) - f32::from(viewport.height));
    let display_uuid = window
        .display(cx)
        .and_then(|display| display.uuid().ok())
        .map(|uuid| uuid.to_string());
    Some(WindowPlacement {
        origin: (origin_x, origin_y),
        size: (f32::from(viewport.width), f32::from(viewport.height)),
        display_uuid,
    })
}

/// 保存した配置から復元先を解決する。ディスプレイが見つからなければNoneを返す。
/// 表示領域からはみ出す位置の場合は、タイトルバーが掴める範囲へ寄せ、サイズは表示領域内に収める。
/// Why not 保存時のDisplayIdか: 再起動や再接続で変わることがあるため、安定したUUIDでディスプレイを特定する。
pub(crate) fn restored_placement(
    origin: Option<(f32, f32)>,
    display_uuid: Option<&str>,
    size: (f32, f32),
    cx: &App,
) -> Option<(Bounds<Pixels>, DisplayId)> {
    let (origin_x, origin_y) = origin?;
    let display_uuid = display_uuid?;
    let display = cx.displays().into_iter().find(|display| {
        display
            .uuid()
            .ok()
            .map(|uuid| uuid.to_string())
            .as_deref()
            .is_some_and(|value| value == display_uuid)
    })?;
    let visible = display.visible_bounds();
    let visible_left = f32::from(visible.origin.x);
    let visible_top = f32::from(visible.origin.y);
    let visible_right = visible_left + f32::from(visible.size.width);
    let visible_bottom = visible_top + f32::from(visible.size.height);
    let width = size.0.min(f32::from(visible.size.width));
    let height = size.1.min(f32::from(visible.size.height));
    // 横は最低120px、縦は上端（タイトルバー側）が見える範囲へ寄せる。完全に画面内ならそのままになる。
    let origin_x = clamp_origin(
        origin_x,
        visible_left - width + 120.0,
        visible_right - 120.0,
        visible_left,
    );
    let origin_y = clamp_origin(origin_y, visible_top, visible_bottom - 40.0, visible_top);
    let bounds = Bounds::new(
        Point::new(px(origin_x), px(origin_y)),
        Size {
            width: px(width),
            height: px(height),
        },
    );
    Some((bounds, display.id()))
}

fn clamp_origin(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if min <= max {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// タイトルバーのドラッグを自前で処理する。
///
/// Why not `Window::start_window_move` か: 内部で呼ぶ `performWindowDragWithEvent:` が
/// macOS 27.2 でウィンドウを動かせないことがあるため、マウスの移動量から
/// ネイティブウィンドウの位置を直接更新する。
#[cfg(target_os = "macos")]
fn start_titlebar_drag() {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventType};
    use objc2_foundation::NSPoint;
    use std::cell::RefCell;
    use std::ptr::NonNull;

    thread_local! {
        static DRAG_MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    }

    fn stop_monitor() {
        DRAG_MONITOR.with(|slot| {
            if let Some(monitor) = slot.borrow_mut().take() {
                // SAFETY: このハンドラを登録したモニターを同じメインスレッドで外す。
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe { NSEvent::removeMonitor(&monitor) };
            }
        });
    }

    // 前回のドラッグが非アクティブ化などで mouseUp を取り逃していた場合に備えて外す。
    stop_monitor();

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(window) = app
        .currentEvent()
        .and_then(|event| event.window(mtm))
        .or_else(|| app.keyWindow())
    else {
        return;
    };
    let initial_mouse = NSEvent::mouseLocation();
    let initial_origin = window.frame().origin;
    let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit がメインスレッドで有効なイベントを渡す。
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let event_ref = unsafe { event.as_ref() };
        match event_ref.r#type() {
            NSEventType::LeftMouseDragged => {
                let current = NSEvent::mouseLocation();
                let origin = NSPoint::new(
                    initial_origin.x + (current.x - initial_mouse.x),
                    initial_origin.y + (current.y - initial_mouse.y),
                );
                window.setFrameOrigin(origin);
            }
            // mouseUp を取り逃した後に次の押下が来たら、古いドラッグを終了する。
            NSEventType::LeftMouseUp | NSEventType::LeftMouseDown => stop_monitor(),
            _ => {}
        }
        event.as_ptr()
    });
    let mask =
        NSEventMask::LeftMouseDown | NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
    // SAFETY: ブロックはモニター登録中ずっと有効で、解除後に解放される。
    if let Some(monitor) =
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) }
    {
        DRAG_MONITOR.with(|slot| *slot.borrow_mut() = Some(monitor));
    }
}

/// 設定ウィンドウの保存配置を使うか決める。
/// メインウィンドウが別ディスプレイへ移動している場合は、保存配置を捨てて
/// メインウィンドウと同じディスプレイの中央に開く。
fn settings_placement_for_display(
    restored: Option<(Bounds<Pixels>, DisplayId)>,
    main_display: Option<DisplayId>,
) -> Option<(Bounds<Pixels>, DisplayId)> {
    match (restored, main_display) {
        (Some((bounds, display)), Some(main)) if display == main => Some((bounds, display)),
        (Some((bounds, display)), None) => Some((bounds, display)),
        _ => None,
    }
}

/// ページの要素フルスクリーン開始・終了を伝えるIPCメッセージを解釈する。
fn parse_fullscreen_message(message: &str) -> Option<bool> {
    match message.trim() {
        "sns-fullscreen:enter" => Some(true),
        "sns-fullscreen:exit" => Some(false),
        _ => None,
    }
}

/// WebViewのページから届くIPCメッセージ。
enum WebViewIpcMessage {
    Fullscreen(bool),
    ResetProbe { generation: u64, ready: bool },
}

fn parse_ipc_message(message: &str) -> Option<WebViewIpcMessage> {
    let message = message.trim();
    if let Some(active) = parse_fullscreen_message(message) {
        return Some(WebViewIpcMessage::Fullscreen(active));
    }
    let rest = message.strip_prefix("sns-reset-probe:")?;
    let (generation, status) = rest.split_once(':')?;
    let generation = generation.parse().ok()?;
    let ready = match status {
        "ready" => true,
        "blocked" => false,
        _ => return None,
    };
    Some(WebViewIpcMessage::ResetProbe { generation, ready })
}

/// 要素フルスクリーン中はWebKitがWebViewを専用の全画面ウィンドウへ移す。
///
/// Why not GPUIの配置更新に任せるか: GPUIは毎フレームWebViewのフレームを元の列サイズへ
/// 設定するため、全画面ウィンドウ内のWebViewが列幅に縮み、画面いっぱいに表示されない。
/// 全画面中は親ビューの領域いっぱいに広げ、ウィンドウのリサイズにも追従させる。
fn apply_fullscreen_native_view(raw: &wry::WebView, active: bool) {
    use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
    use objc2_foundation::NSPoint;
    use wry::WebViewExtMacOS as _;

    let webview = raw.webview();
    let view: &NSView = &webview;
    if active {
        // SAFETY: AppKitのビュー操作はメインスレッドで行い、WebViewはこの呼び出し時点で生きている。
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        if let Some(parent) = unsafe { view.superview() } {
            let mut frame = parent.bounds();
            frame.origin = NSPoint::new(0.0, 0.0);
            view.setFrame(frame);
        }
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
    } else {
        // wryが子ウィンドウ用に設定する元のマスクへ戻す。
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
    }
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

/// 列1件分の状態。サービスごとにWebViewと読み込み時刻を持つ。
struct ColumnPane {
    /// 列を削除・追加しても変わらない安定したID。読み込み完了通知は位置ではなくIDで受ける。
    id: u64,
    service: SnsService,
    webview: Entity<WebView>,
    /// ページが要素フルスクリーン中のときはtrue。WebKitがWebViewを専用ウィンドウへ移す間、
    /// GPUI側の配置更新でWebViewのフレームを元の列サイズへ上書きしないよう描画を止める。
    page_fullscreen: bool,
    page_loaded_at: Instant,
    /// 定期リロードでWebViewプロセスをリセット中の世代。Noneなら通常表示。
    reloading: Option<u64>,
    last_auto_reload_at: Instant,
}

/// 全列の状態確認を集めてWebViewプロセスをリセットするための進行状態。
struct ResetProbe {
    generation: u64,
    ready_columns: Vec<u64>,
}

pub struct AppView {
    focus_handle: FocusHandle,
    columns: Vec<ColumnPane>,
    next_column_id: u64,
    settings: AppSettings,
    settings_page: Option<Entity<SettingsPage>>,
    settings_window: Option<AnyWindowHandle>,
    settings_handle_slot: Option<std::rc::Rc<std::cell::RefCell<Option<AnyWindowHandle>>>>,
    main_window: AnyWindowHandle,
    settings_page_slot: Option<std::rc::Rc<std::cell::RefCell<Option<Entity<SettingsPage>>>>>,
    update_state: UpdateState,
    update_pill_dismissed: bool,
    pub(crate) install_dialog_open: bool,
    _subscriptions: Vec<Subscription>,
    _auto_reload_task: Option<Task<()>>,
    _update_task: Option<Task<()>>,
    _pill_task: Option<Task<()>>,
    _window_save_task: Option<Task<()>>,
    pending_reset_probe: Option<ResetProbe>,
    reset_probe_generation: u64,
    reset_generation: u64,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = AppSettings::load();
        let column_services = settings.columns().to_vec();

        let mut columns = Vec::new();
        for (index, service) in column_services.iter().enumerate() {
            let service = *service;
            let column_id = index as u64;
            let webview = Self::build_webview(window, cx, service, column_id);
            columns.push(ColumnPane {
                id: column_id,
                service,
                webview,
                page_fullscreen: false,
                page_loaded_at: Instant::now(),
                reloading: None,
                last_auto_reload_at: Instant::now(),
            });
        }
        crate::key_equivalent::install();
        crate::context_menu::install();
        // Why not 列ごとの要素ハンドラか: フォーカス中のWebViewのアクション配送が
        // 祖先要素まで届かないため、グローバルハンドラでフォーカス中の列を特定する。
        let weak_for_undo = cx.weak_entity();
        App::on_action(cx, move |_: &gpui_kit::base::input::Undo, cx: &mut App| {
            cx.stop_propagation();
            let weak = weak_for_undo.clone();
            cx.defer(move |cx| {
                Self::perform_focused_page_edit_command(&weak, cx, objc2::sel!(undo:));
            });
        });
        let weak_for_redo = cx.weak_entity();
        App::on_action(cx, move |_: &gpui_kit::base::input::Redo, cx: &mut App| {
            cx.stop_propagation();
            let weak = weak_for_redo.clone();
            cx.defer(move |cx| {
                Self::perform_focused_page_edit_command(&weak, cx, objc2::sel!(redo:));
            });
        });

        let next_column_id = columns.len() as u64;
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            columns,
            next_column_id,
            settings,
            settings_page: None,
            settings_window: None,
            settings_handle_slot: None,
            settings_page_slot: None,
            main_window: window.window_handle(),
            update_state: UpdateState::Idle,
            update_pill_dismissed: false,
            _subscriptions: Vec::new(),
            install_dialog_open: false,
            _auto_reload_task: None,
            _update_task: None,
            _pill_task: None,
            _window_save_task: None,
            pending_reset_probe: None,
            reset_probe_generation: 0,
            reset_generation: 0,
        };
        apply_appearance(&view.settings, cx);
        view.apply_webview_theme(cx);
        view.apply_webview_zoom(cx);
        view.start_auto_reload(cx);
        update::cleanup_backups();
        view.check_for_updates(cx);
        view
    }

    /// 列1件分のWebViewを作る。読み込み完了は列のIDで通知する。
    fn build_webview(
        window: &mut Window,
        cx: &mut Context<Self>,
        service: SnsService,
        column_id: u64,
    ) -> Entity<WebView> {
        let weak_for_handler = cx.weak_entity();
        let async_for_handler = cx.to_async();
        let weak_for_fullscreen = cx.weak_entity();
        let async_for_fullscreen = cx.to_async();
        let weak_for_ipc = cx.weak_entity();
        let async_for_ipc = cx.to_async();
        let mut builder = wry::WebViewBuilder::new()
            .with_url(service.home_url())
            // 画像の右クリック保存とFinderへのドラッグ保存はページの要素情報が要るため、
            // ページのスクリプトより先にコンテキストメニュー/ドラッグのフックを入れる。
            .with_initialization_script(crate::context_menu::IMAGE_SUPPORT_SCRIPT)
            // 投稿詳細や画像ビューアから戻ったときに元のスクロール位置へ戻す。
            .with_initialization_script(crate::scroll_restore::SCROLL_RESTORE_SCRIPT)
            // 2本指の横スクロールをページ端のスワイプとしてWKWebViewに処理させる。
            // Why not GPUI側のナビゲーション入力だけか: 横スクロールは
            // ScrollWheelとして届くため、標準ジェスチャを有効にしないと戻る・進むにならない。
            .with_back_forward_navigation_gestures(true)
            .with_navigation_handler(|url| {
                url.starts_with("https://") || url.starts_with("http://")
            })
            .with_new_window_req_handler(|url, _| {
                let _ = std::process::Command::new("open").arg(&url).spawn();
                wry::NewWindowResponse::Deny
            })
            // Why not 既定の Downloads へそのまま保存するか: 保存されたことに
            // 気づけないため、保存パネルで場所と名前を選べるようにする。
            .with_download_started_handler(|_, path| crate::download::confirm_destination(path))
            .with_ipc_handler(move |request| match parse_ipc_message(request.body()) {
                Some(WebViewIpcMessage::Fullscreen(active)) => {
                    let weak = weak_for_fullscreen.clone();
                    let async_cx = async_for_fullscreen.clone();
                    async_cx
                        .spawn(async move |cx| {
                            if let Some(view) = weak.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.set_page_fullscreen(column_id, active, cx)
                                });
                            }
                        })
                        .detach();
                }
                Some(WebViewIpcMessage::ResetProbe { generation, ready }) => {
                    let weak = weak_for_ipc.clone();
                    let async_cx = async_for_ipc.clone();
                    async_cx
                        .spawn(async move |cx| {
                            if let Some(view) = weak.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.on_reset_probe_result(column_id, generation, ready, cx)
                                });
                            }
                        })
                        .detach();
                }
                None => {}
            })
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
                                view.update(cx, |view, cx| view.on_page_loaded(column_id, cx));
                            }
                        })
                        .detach();
                }
            });
        #[cfg(debug_assertions)]
        {
            builder = builder.with_devtools(true);
        }
        cx.new(|cx| WebView::build(builder, window, cx).expect("Failed to create WebView"))
    }
    pub(crate) fn lang(&self) -> Lang {
        self.settings.resolved_lang()
    }

    pub(crate) fn app_settings(&self) -> &AppSettings {
        &self.settings
    }

    /// メインウィンドウのハンドル。新規WebViewは必ずメインウィンドウの子として作る必要があるため、設定画面から列を変更するときに使う。
    pub(crate) fn main_window_handle(&self) -> AnyWindowHandle {
        self.main_window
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

    /// ウィンドウのサイズや配置が変わったら設定へ反映し、少し遅れて保存する。
    /// 描画のたびに呼ばれるため、移動・リサイズの終了後に保存される。
    fn note_window_placement(
        &mut self,
        placement: WindowPlacement,
        settings_window: bool,
        cx: &mut Context<Self>,
    ) {
        let (width, height) = placement.size;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let (saved_size, saved_origin, saved_uuid) = if settings_window {
            (
                self.settings.settings_window_size(),
                self.settings.settings_window_origin(),
                self.settings.settings_window_display_uuid(),
            )
        } else {
            (
                self.settings.window_size(),
                self.settings.window_origin(),
                self.settings.window_display_uuid(),
            )
        };
        let size_changed = match saved_size {
            Some((saved_width, saved_height)) => {
                (saved_width - width).abs() > 1.0 || (saved_height - height).abs() > 1.0
            }
            None => true,
        };
        let origin_changed = match saved_origin {
            Some((saved_x, saved_y)) => {
                (saved_x - placement.origin.0).abs() > 1.0
                    || (saved_y - placement.origin.1).abs() > 1.0
            }
            None => true,
        };
        let uuid_changed = saved_uuid != placement.display_uuid.as_deref();
        if !size_changed && !origin_changed && !uuid_changed {
            return;
        }
        if settings_window {
            self.settings.set_settings_window_size(width, height);
            self.settings
                .set_settings_window_placement(placement.origin, placement.display_uuid.as_deref());
        } else {
            self.settings.set_window_size(width, height);
            self.settings
                .set_window_placement(placement.origin, placement.display_uuid.as_deref());
        }
        self._window_save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |view, _| view.save_settings());
        }));
    }

    pub(crate) fn note_settings_window_placement(
        &mut self,
        placement: WindowPlacement,
        cx: &mut Context<Self>,
    ) {
        self.note_window_placement(placement, true, cx);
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
        for pane in &self.columns {
            let webview = pane.webview.clone();
            webview.update(cx, |view, _| {
                let _ = view.set_theme(theme);
            });
        }
    }

    /// 文字サイズ設定をX・BlueskyのWebViewページに拡大率として反映する。
    fn apply_webview_zoom(&self, cx: &mut App) {
        let zoom = webview_zoom(self.settings.text_size());
        for pane in &self.columns {
            let webview = pane.webview.clone();
            webview.update(cx, |view, _| {
                let _ = view.set_zoom(zoom);
            });
        }
    }

    fn evaluate_on(&self, cx: &mut App, column_index: usize, script: &str) {
        let Some(pane) = self.columns.get(column_index) else {
            return;
        };
        let script = script.to_string();
        let webview = pane.webview.clone();
        webview.update(cx, |view, _| {
            let _ = view.raw().evaluate_script(&script);
        });
    }

    /// ページの要素フルスクリーン状態を列へ反映する。
    fn set_page_fullscreen(&mut self, column_id: u64, active: bool, cx: &mut Context<Self>) {
        let Some(column_index) = self.column_index_by_id(column_id) else {
            return;
        };
        let changed = self.columns[column_index].page_fullscreen != active;
        self.columns[column_index].page_fullscreen = active;
        if changed || active {
            let webview = self.columns[column_index].webview.clone();
            webview.update(cx, |view, _| {
                apply_fullscreen_native_view(view.raw(), active);
            });
        }
        if changed {
            cx.notify();
        }
    }

    /// トラックパッドの左右スワイプ（GPUIのナビゲーション入力）で列のページを戻る・進む。
    ///
    /// Why not WKWebViewの標準ジェスチャだけか: GPUIのオーバーレイが
    /// `swipeWithEvent:` を先に受けるため、そちら経由の入力では標準ジェスチャに届かない。
    fn navigate_column_by_swipe(
        &mut self,
        column_id: u64,
        direction: NavigationDirection,
        cx: &mut Context<Self>,
    ) {
        let Some(column_index) = self.column_index_by_id(column_id) else {
            return;
        };
        let webview = self.columns[column_index].webview.clone();
        webview.update(cx, |view, _| {
            let _ = match direction {
                NavigationDirection::Back => view.raw().go_back(),
                NavigationDirection::Forward => view.raw().go_forward(),
            };
        });
    }

    fn panes_of(&self, service: SnsService) -> Vec<usize> {
        self.columns
            .iter()
            .enumerate()
            .filter(|(_, pane)| pane.service == service)
            .map(|(index, _)| index)
            .collect()
    }

    fn apply_video_script(&self, cx: &mut App, column_index: usize) {
        let Some(pane) = self.columns.get(column_index) else {
            return;
        };
        let platform = self.settings.platform(pane.service);
        self.evaluate_on(
            cx,
            column_index,
            &video_script(
                platform.video_auto_load_enabled(),
                platform.hover_preview_enabled(),
                platform.hover_preview_audio_enabled(),
            ),
        );
    }

    fn apply_video_script_for_service(&self, cx: &mut App, service: SnsService) {
        for index in self.panes_of(service) {
            self.apply_video_script(cx, index);
        }
    }

    fn evaluate_dom_health(&self, cx: &mut App) {
        let Some(column_index) = self
            .columns
            .iter()
            .position(|pane| pane.service == SnsService::X)
        else {
            return;
        };
        let script = crate::dom_health::health_script(
            self.settings.home_tab_index(),
            self.settings.following_sort_index(),
        );
        let output_path = std::env::var(crate::dom_health::HEALTH_OUTPUT_ENV)
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| crate::dom_health::DEFAULT_HEALTH_OUTPUT.to_string());
        let webview = self.columns[column_index].webview.clone();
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

    fn column_index_by_id(&self, column_id: u64) -> Option<usize> {
        self.columns.iter().position(|pane| pane.id == column_id)
    }

    fn apply_home_tab_script_by_id(&self, cx: &mut App, column_id: u64) {
        if let Some(column_index) = self.column_index_by_id(column_id) {
            self.apply_home_tab_script(cx, column_index);
        }
    }

    fn apply_home_tab_script(&self, cx: &mut App, column_index: usize) {
        let Some(pane) = self.columns.get(column_index) else {
            return;
        };
        let platform = self.settings.platform(pane.service);
        self.evaluate_on(
            cx,
            column_index,
            &select_home_tab_script_for(pane.service, platform.home_tab_index()),
        );
    }

    fn apply_home_tab_for_service(&self, cx: &mut App, service: SnsService) {
        for index in self.panes_of(service) {
            self.apply_home_tab_script(cx, index);
        }
    }

    fn apply_ads_script(&self, cx: &mut App, column_index: usize) {
        let Some(pane) = self.columns.get(column_index) else {
            return;
        };
        let show_ads = self.settings.platform(pane.service).show_ads_enabled();
        self.evaluate_on(cx, column_index, &ads_script(show_ads));
    }

    fn apply_ads_for_service(&self, cx: &mut App, service: SnsService) {
        for index in self.panes_of(service) {
            self.apply_ads_script(cx, index);
        }
    }

    fn apply_following_sort(&self, cx: &mut App, column_index: usize) {
        self.evaluate_on(
            cx,
            column_index,
            &select_following_sort_script(self.settings.following_sort_index()),
        );
    }

    /// 並び順を適用し、メニューの描画待ちで数回再試行する。
    fn apply_following_sort_with_retries(&self, cx: &mut Context<Self>, column_id: u64) {
        if let Some(column_index) = self.column_index_by_id(column_id) {
            self.apply_following_sort(cx, column_index);
        }
        cx.spawn(async move |this, cx| {
            for delay_ms in [600, 1800] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    if let Some(column_index) = view.column_index_by_id(column_id) {
                        view.apply_following_sort(cx, column_index);
                    }
                });
            }
        })
        .detach();
    }

    /// ページ読み込み完了時に動画制御とデフォルト表示タブを適用する。
    /// タブは読み込み完了直後にはまだ描画されていないことがあるため、少し遅れて再試行する。
    fn on_page_loaded(&mut self, column_id: u64, cx: &mut Context<Self>) {
        let Some(column_index) = self.column_index_by_id(column_id) else {
            return;
        };
        let service = self.columns[column_index].service;
        self.set_page_fullscreen(column_id, false, cx);
        self.columns[column_index].page_loaded_at = Instant::now();
        self.columns[column_index].last_auto_reload_at = Instant::now();
        let reloading_generation = self.columns[column_index].reloading;
        if let Some(generation) = reloading_generation {
            cx.spawn(async move |this, cx| {
                // 読み込み完了直後はページ側の描画がまだ空のことがあるため、
                // 少し待ってからスケルトンを外す。
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.finish_column_reload(column_id, generation, cx);
                });
            })
            .detach();
        }
        self.apply_video_script(cx, column_index);
        self.apply_ads_script(cx, column_index);
        self.apply_home_tab_script(cx, column_index);
        if service == SnsService::X
            && std::env::var_os(crate::dom_health::HEALTH_CHECK_ENV).is_some()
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
                let _ = this.update(cx, |view, cx| {
                    view.apply_home_tab_script_by_id(cx, column_id)
                });
            }
        })
        .detach();
    }

    /// 設定した間隔で最新ポストを自動読み込みするタスクを開始する。
    /// 列ごとに経過時間を判定するため、巡回は全列の最小間隔で行う。
    fn start_auto_reload(&mut self, cx: &mut Context<Self>) {
        let services: Vec<SnsService> = self.columns.iter().map(|pane| pane.service).collect();
        let tick = auto_reload_tick(&services, &self.settings);
        self._auto_reload_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(tick).await;
            let _ = this.update(cx, |view, cx| {
                let mut periodic_due = false;
                for column_index in 0..view.columns.len() {
                    if view.columns[column_index].reloading.is_some() {
                        continue;
                    }
                    // 表示中のタブは自動読み込みでは切り替えない。タブの適用は起動時と設定変更時に行う。
                    let service = view.columns[column_index].service;
                    let platform = view.settings.platform(service).clone();
                    let periodic_after =
                        Duration::from_secs(platform.periodic_reload_interval_minutes() * 60);
                    if view.columns[column_index].page_loaded_at.elapsed() >= periodic_after {
                        periodic_due = true;
                    }
                    if view.columns[column_index].last_auto_reload_at.elapsed()
                        < Duration::from_secs(platform.reload_interval_secs())
                    {
                        continue;
                    }
                    view.columns[column_index].last_auto_reload_at = Instant::now();
                    if service == SnsService::X {
                        let pane_id = view.columns[column_index].id;
                        view.apply_following_sort_with_retries(cx, pane_id);
                    }
                    view.evaluate_on(cx, column_index, &auto_reload_script_for(service));
                }
                if periodic_due
                    && view.pending_reset_probe.is_none()
                    && !view.any_column_reloading()
                {
                    view.start_reset_probe(cx);
                }
            });
        }));
    }

    fn any_column_reloading(&self) -> bool {
        self.columns.iter().any(|pane| pane.reloading.is_some())
    }

    /// 全列にリセット可否を問い合わせる。全列が先頭付近などで可能ならプロセスをリセットする。
    fn start_reset_probe(&mut self, cx: &mut Context<Self>) {
        if self.columns.is_empty() || self.any_column_reloading() {
            return;
        }
        self.reset_probe_generation = self.reset_probe_generation.wrapping_add(1);
        let generation = self.reset_probe_generation;
        self.pending_reset_probe = Some(ResetProbe {
            generation,
            ready_columns: Vec::new(),
        });
        for column_index in 0..self.columns.len() {
            let service = self.columns[column_index].service;
            let script = reset_probe_script_for(service, generation);
            self.evaluate_on(cx, column_index, &script);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(10))
                .await;
            let _ = this.update(cx, |view, _| {
                if view
                    .pending_reset_probe
                    .as_ref()
                    .is_some_and(|probe| probe.generation == generation)
                {
                    view.pending_reset_probe = None;
                }
            });
        })
        .detach();
    }

    fn on_reset_probe_result(
        &mut self,
        column_id: u64,
        generation: u64,
        ready: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(probe) = self.pending_reset_probe.as_ref() else {
            return;
        };
        if probe.generation != generation {
            return;
        }
        if !ready || !self.columns.iter().any(|pane| pane.id == column_id) {
            self.pending_reset_probe = None;
            return;
        }
        let all_ready = {
            let probe = self.pending_reset_probe.as_mut().expect("probe exists");
            if !probe.ready_columns.contains(&column_id) {
                probe.ready_columns.push(column_id);
            }
            probe.ready_columns.len() >= self.columns.len()
                && self
                    .columns
                    .iter()
                    .all(|pane| probe.ready_columns.contains(&pane.id))
        };
        if all_ready {
            self.pending_reset_probe = None;
            self.perform_webview_reset(cx);
        }
    }

    /// WebContentプロセスを終了させ、各列の最後のURLを新しいプロセスで読み込む。
    fn perform_webview_reset(&mut self, cx: &mut Context<Self>) {
        if self.columns.is_empty() || self.any_column_reloading() {
            return;
        }
        self.reset_generation = self.reset_generation.wrapping_add(1);
        let generation = self.reset_generation;
        let mut urls = Vec::with_capacity(self.columns.len());
        for pane in &mut self.columns {
            let home_url = pane.service.home_url().to_string();
            let mut current_url = None;
            pane.webview.update(cx, |view, _| {
                current_url = view.raw().url().ok().filter(|url| !url.is_empty());
                view.hide();
            });
            urls.push(current_url.unwrap_or(home_url));
            pane.reloading = Some(generation);
        }
        let mut killed = false;
        for pane in &self.columns {
            pane.webview.update(cx, |view, _| {
                if crate::webview_process::kill_web_content_process(view.raw()) {
                    killed = true;
                }
            });
        }
        eprintln!("web content process reset: generation={generation} killed={killed}");
        for (pane, url) in self.columns.iter().zip(urls.iter()) {
            let url = url.clone();
            pane.webview.update(cx, |view, _| {
                view.load_url(&url);
            });
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.finish_reloads_after_timeout(generation, cx);
            });
        })
        .detach();
    }

    fn finish_column_reload(&mut self, column_id: u64, generation: u64, cx: &mut Context<Self>) {
        let Some(column_index) = self.column_index_by_id(column_id) else {
            return;
        };
        if self.columns[column_index].reloading != Some(generation) {
            return;
        }
        self.finish_reload_at(column_index, cx);
    }

    fn finish_reloads_after_timeout(&mut self, generation: u64, cx: &mut Context<Self>) {
        for column_index in 0..self.columns.len() {
            if self.columns[column_index].reloading == Some(generation) {
                // タイムアウト直後に次の定期リセットが再発火しないよう、基準時刻を更新する。
                self.columns[column_index].page_loaded_at = Instant::now();
                self.columns[column_index].last_auto_reload_at = Instant::now();
                self.finish_reload_at(column_index, cx);
            }
        }
    }

    fn finish_reload_at(&mut self, column_index: usize, cx: &mut Context<Self>) {
        self.columns[column_index].reloading = None;
        if !self.install_dialog_open && !self.columns[column_index].page_fullscreen {
            let webview = self.columns[column_index].webview.clone();
            webview.update(cx, |view, _| view.show());
        }
        cx.notify();
    }

    pub(crate) fn apply_reload_interval(
        &mut self,
        service: SnsService,
        value: f64,
        cx: &mut Context<Self>,
    ) {
        let secs = value.max(0.0).round() as u64;
        if secs == self.settings.platform(service).reload_interval_secs() {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_reload_interval_secs(secs);
        self.save_settings();
        self.start_auto_reload(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn apply_periodic_reload_interval(
        &mut self,
        service: SnsService,
        value: f64,
        cx: &mut Context<Self>,
    ) {
        let minutes = value.max(0.0).round() as u64;
        if minutes
            == self
                .settings
                .platform(service)
                .periodic_reload_interval_minutes()
        {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_periodic_reload_interval_minutes(minutes);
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

    pub(crate) fn set_window_border_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled == self.settings.window_border_enabled() {
            return;
        }
        self.settings.set_window_border_enabled(enabled);
        self.save_settings();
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

    pub(crate) fn set_text_size(&mut self, level: usize, cx: &mut Context<Self>) {
        if level == self.settings.text_size() {
            return;
        }
        self.settings.set_text_size(level);
        self.save_settings();
        self.apply_webview_zoom(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_hover_preview_enabled(
        &mut self,
        service: SnsService,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if enabled == self.settings.platform(service).hover_preview_enabled() {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_hover_preview_enabled(enabled);
        self.save_settings();
        self.apply_video_script_for_service(cx, service);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_hover_preview_audio_enabled(
        &mut self,
        service: SnsService,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if enabled
            == self
                .settings
                .platform(service)
                .hover_preview_audio_enabled()
        {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_hover_preview_audio_enabled(enabled);
        self.save_settings();
        self.apply_video_script_for_service(cx, service);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_video_auto_load_enabled(
        &mut self,
        service: SnsService,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if enabled == self.settings.platform(service).video_auto_load_enabled() {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_video_auto_load_enabled(enabled);
        self.save_settings();
        self.apply_video_script_for_service(cx, service);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_home_tab_index(
        &mut self,
        service: SnsService,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if index == self.settings.platform(service).home_tab_index() {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_home_tab_index(index);
        self.save_settings();
        self.apply_home_tab_for_service(cx, service);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_show_ads_enabled(
        &mut self,
        service: SnsService,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if enabled == self.settings.platform(service).show_ads_enabled() {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_show_ads_enabled(enabled);
        self.save_settings();
        self.apply_ads_for_service(cx, service);
        cx.notify();
        self.notify_settings_page(cx);
    }

    pub(crate) fn set_following_sort_index(
        &mut self,
        service: SnsService,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if index == self.settings.platform(service).following_sort_index() {
            return;
        }
        self.settings
            .platform_mut(service)
            .set_following_sort_index(index);
        self.save_settings();
        for column_index in self.panes_of(service) {
            let pane_id = self.columns[column_index].id;
            self.apply_following_sort_with_retries(cx, pane_id);
        }
        cx.notify();
        self.notify_settings_page(cx);
    }

    /// 列の末尾にXの列を追加する。
    pub(crate) fn add_column(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.add_column() {
            return;
        }
        self.pending_reset_probe = None;
        let service = SnsService::X;
        let column_id = self.next_column_id;
        self.next_column_id += 1;
        let webview = Self::build_webview(window, cx, service, column_id);
        self.columns.push(ColumnPane {
            id: column_id,
            service,
            webview,
            page_fullscreen: false,
            page_loaded_at: Instant::now(),
            reloading: None,
            last_auto_reload_at: Instant::now(),
        });
        self.apply_webview_theme(cx);
        self.apply_webview_zoom(cx);
        self.save_settings();
        self.start_auto_reload(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    /// 指定列のサービスを変更し、WebViewを作り直す。
    pub(crate) fn set_column_service(
        &mut self,
        column_index: usize,
        service: SnsService,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.set_column_service(column_index, service) {
            return;
        }
        self.pending_reset_probe = None;
        let column_id = self.next_column_id;
        self.next_column_id += 1;
        let webview = Self::build_webview(window, cx, service, column_id);
        self.columns[column_index] = ColumnPane {
            id: column_id,
            service,
            webview,
            page_fullscreen: false,
            page_loaded_at: Instant::now(),
            reloading: None,
            last_auto_reload_at: Instant::now(),
        };
        self.apply_webview_theme(cx);
        self.apply_webview_zoom(cx);
        self.save_settings();
        self.start_auto_reload(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }

    /// 指定列を削除する。
    pub(crate) fn remove_column(&mut self, column_index: usize, cx: &mut Context<Self>) {
        if !self.settings.remove_column(column_index) {
            return;
        }
        self.pending_reset_probe = None;
        self.columns.remove(column_index);
        self.save_settings();
        self.start_auto_reload(cx);
        cx.notify();
        self.notify_settings_page(cx);
    }
    fn set_webview_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        for pane in &self.columns {
            if visible && pane.reloading.is_some() {
                continue;
            }
            let webview = pane.webview.clone();
            webview.update(cx, |view, _| {
                if visible {
                    view.show();
                } else {
                    view.hide();
                }
            });
        }
    }

    fn open_settings(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(SettingsSection::General, window, cx);
    }

    fn open_about(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(SettingsSection::About, window, cx);
    }

    /// 設定画面を独立したウィンドウで開く。
    ///
    /// メインウィンドウが縦長で横幅が狭い場合も、ダイアログのサイズ制約を受けずに
    /// 設定画面全体を表示できる。すでに開いている場合は前面に出してセクションを切り替える。
    fn open_settings_at(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        let main_display_id = window.display(cx).map(|display| display.id());
        if let Some(handle) = self.settings_window {
            let page = self.settings_page.clone();
            let same_display = handle
                .update(cx, |_, settings_window, cx| {
                    let current_display_id = settings_window.display(cx).map(|d| d.id());
                    if main_display_id.is_some() && current_display_id != main_display_id {
                        return false;
                    }
                    if let Some(page) = &page {
                        page.update(cx, |page, cx| page.select_section(section, cx));
                    }
                    settings_window.activate_window();
                    true
                })
                .unwrap_or(false);
            if same_display {
                return;
            }
            // 別ディスプレイに残っている設定ウィンドウは閉じ、メインウィンドウの
            // ディスプレイ中央に開き直す。見えない側で前面になっても操作できないため。
            if let Some(handle) = self.settings_window {
                let _ = handle.update(cx, |_, settings_window, _| settings_window.remove_window());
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
        let saved_size = self
            .settings
            .settings_window_size()
            .unwrap_or((980.0, 640.0));
        let size = Size {
            width: px(saved_size.0),
            height: px(saved_size.1),
        };
        // メインウィンドウと同じディスプレイでは前回の位置を復元し、別ディスプレイや
        // 保存が無い場合は、メインウィンドウのディスプレイ中央に開く。
        let restored = restored_placement(
            self.settings.settings_window_origin(),
            self.settings.settings_window_display_uuid(),
            saved_size,
            cx,
        );
        let (window_bounds, display_id) =
            match settings_placement_for_display(restored, main_display_id) {
                Some((bounds, display_id)) => (WindowBounds::Windowed(bounds), Some(display_id)),
                None => (
                    WindowBounds::Windowed(Bounds::centered(main_display_id, size, cx)),
                    main_display_id,
                ),
            };
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            display_id,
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
        self.install_dialog_open = true;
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
                        view.update(cx, |view, cx| {
                            view.install_dialog_open = false;
                            view.set_webview_visible(true, cx);
                        });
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
            // バンドル外起動時の更新作業ディレクトリ。pid とナノ秒時刻で予測困難な名前にする。
            // nosemgrep: rust.lang.security.temp-dir.temp-dir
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

/// 自動読み込みと定期リロードの巡回間隔。どちらか短い方に合わせる。
fn auto_reload_tick(services: &[SnsService], settings: &AppSettings) -> Duration {
    services
        .iter()
        .map(|service| {
            let platform = settings.platform(*service);
            let reload = Duration::from_secs(platform.reload_interval_secs());
            let periodic = Duration::from_secs(platform.periodic_reload_interval_minutes() * 60);
            reload.min(periodic)
        })
        .min()
        .unwrap_or_else(|| Duration::from_secs(crate::settings::DEFAULT_RELOAD_INTERVAL_SECS))
}

/// 定期リロード中のスケルトン表示。タイムラインのダミーと流光の更新表示を置く。
fn reload_skeleton(column_id: u64, lang: Lang, cx: &mut Context<AppView>) -> impl IntoElement {
    let background = cx.theme().background;
    let foreground = cx.theme().foreground;
    let border = cx.theme().border;
    let pill = h_flex()
        .items_center()
        .gap_1()
        .rounded_full()
        .bg(background)
        .px(px(14.))
        .py(px(6.))
        .text_sm()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(foreground)
        .child(Icon::new(gpui_kit::assets::IconName::LoaderCircle).small())
        .child(lang.pick("更新中", "Refreshing"));
    let indicator = FlowingLightFrame::with_radius(
        format!("reload-indicator-{column_id}"),
        true,
        px(999.0),
        pill,
    );
    let cards = (0..4)
        .map(|index| skeleton_card(index, index % 2 == 0, border))
        .collect::<Vec<_>>();
    v_flex()
        .size_full()
        .overflow_hidden()
        .items_center()
        .gap_3()
        .bg(background)
        .pt(px(16.))
        .child(indicator)
        .child(
            v_flex()
                .w_full()
                .flex_1()
                .min_h_0()
                .gap_3()
                .px(px(16.))
                .children(cards),
        )
}

fn skeleton_card(index: usize, with_media: bool, border: gpui_kit::Hsla) -> gpui_kit::AnyElement {
    let line = |height: f32, width: Option<f32>| {
        let block = Skeleton::new().secondary().h(px(height)).rounded_sm();
        match width {
            Some(width) => block.w(px(width)),
            None => block.w_full(),
        }
    };
    let short_line = |right_inset: f32| div().w_full().pr(px(right_inset)).child(line(12.0, None));
    let mut card = v_flex()
        .id(("reload-skeleton-card", index))
        .w_full()
        .gap_3()
        .pb(px(16.))
        .border_b_1()
        .border_color(border)
        .child(
            h_flex()
                .gap_3()
                .items_start()
                .child(Skeleton::new().secondary().size(px(40.)).rounded_full())
                .child(
                    v_flex()
                        .flex_1()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Skeleton::new()
                                        .secondary()
                                        .w(px(112.))
                                        .h(px(12.))
                                        .rounded_sm(),
                                )
                                .child(
                                    Skeleton::new()
                                        .secondary()
                                        .w(px(72.))
                                        .h(px(12.))
                                        .rounded_sm(),
                                ),
                        )
                        .child(
                            Skeleton::new()
                                .secondary()
                                .w(px(88.))
                                .h(px(10.))
                                .rounded_sm(),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap_2()
                .child(line(12.0, None))
                .child(short_line(48.))
                .child(short_line(120.)),
        );
    if with_media {
        card = card.child(
            div().w_full().child(
                Skeleton::new()
                    .secondary()
                    .w_full()
                    .h(px(160.))
                    .rounded_lg(),
            ),
        );
    }
    card.into_any_element()
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(placement) = capture_window_placement(window, cx) {
            self.note_window_placement(placement, false, cx);
        }
        let lang = self.lang();
        let radii = window_corner_radii(window, cx);
        let mut root = v_flex()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        if self.settings.window_border_enabled() {
            root = root
                .border_1()
                .border_color(window_border_color(cx))
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .rounded_bl(radii.bottom_left)
                .rounded_br(radii.bottom_right);
        }
        let root = root
            .child(
                div()
                    .id("app-title-bar")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .h(TITLE_BAR_HEIGHT)
                    .pl(px(80.))
                    .rounded_tl(radii.top_left)
                    .rounded_tr(radii.top_right)
                    .border_b_1()
                    .border_color(cx.theme().title_bar_border)
                    .bg(cx.theme().title_bar)
                    // Why not gpui-component の TitleBar か: 標準のタイトルバー移動は
                    // dragged イベントでディスプレイ跨ぎの位置がずれ、start_window_move は
                    // macOS 27.2 でウィンドウを動かせないことがあるため、自前で移動する。
                    // 子ボタンは mouseDown で default_prevented にするため、ボタン押下では
                    // ウィンドウ移動を開始しない。
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        if !window.default_prevented() {
                            start_titlebar_drag();
                        }
                    })
                    .on_double_click(|_, window, _| {
                        if !window.default_prevented() {
                            window.titlebar_double_click();
                        }
                    })
                    .child(div().flex_1())
                    .child(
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
            .child(h_flex().flex_1().min_w_0().h_full().children(
                self.columns.iter().enumerate().map(|(index, pane)| {
                    let column_id = pane.id;
                    // 要素フルスクリーン中はWebKitがWebViewを専用ウィンドウへ移している。
                    // GPUIのフレーム更新で列サイズへ戻さないよう、全画面中は配置から外す。
                    let webview_content = if pane.page_fullscreen {
                        div().size_full().into_any_element()
                    } else if pane.reloading.is_some() {
                        reload_skeleton(pane.id, lang, cx).into_any_element()
                    } else {
                        pane.webview.clone().into_any_element()
                    };
                    let mut column = div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        // GPUIがスワイプ等を変換したナビゲーション入力を列ごとに受ける。
                        // 標準ジェスチャと二重に発火させないよう伝播を止める。
                        .on_mouse_down(
                            MouseButton::Navigate(NavigationDirection::Back),
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                window.prevent_default();
                                this.navigate_column_by_swipe(
                                    column_id,
                                    NavigationDirection::Back,
                                    cx,
                                );
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Navigate(NavigationDirection::Forward),
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                window.prevent_default();
                                this.navigate_column_by_swipe(
                                    column_id,
                                    NavigationDirection::Forward,
                                    cx,
                                );
                            }),
                        )
                        .child(webview_content);
                    if index > 0 {
                        column = column.border_l_1().border_color(cx.theme().border);
                    }
                    column
                }),
            ));

        // 開発ビルドと配布版を見分けられるよう、レイアウトへ影響させず下部中央へ重ねる。
        #[cfg(debug_assertions)]
        // deferred の既定優先度で祖先の後に描画する。ダイアログ等のオーバーレイより前面に出ないよう、
        // 優先度は上げない。
        let root = root.child(deferred(Self::dev_badge(lang)));

        root
    }
}

impl AppView {
    /// ページ側の編集コマンド（取り消し・やり直し）をWKWebViewへ送る。
    ///
    /// Why not キーイベントをそのまま届けるか: WKWebViewはCmd+Zのキー入力だけでは
    /// 取り消しを実行しないため、標準の編集セレクタを直接送る。
    fn perform_focused_page_edit_command(
        weak: &WeakEntity<Self>,
        cx: &mut App,
        command: objc2::runtime::Sel,
    ) {
        let Some(view) = weak.upgrade() else {
            return;
        };
        let focused = cx.windows().iter().find_map(|handle| {
            handle
                .update(cx, |_, window, cx| window.focused(cx))
                .ok()
                .flatten()
        });
        let Some(focused) = focused else {
            return;
        };
        view.update(cx, |view, cx| {
            if let Some(pane) = view
                .columns
                .iter()
                .find(|pane| pane.webview.read(cx).focus_handle(cx) == focused)
            {
                let webview = pane.webview.clone();
                Self::perform_page_edit_command(&webview, cx, command);
            }
        });
    }

    fn perform_page_edit_command(
        _webview: &Entity<WebView>,
        _cx: &mut Context<Self>,
        command: objc2::runtime::Sel,
    ) {
        use objc2::runtime::Bool;
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        thread_local! {
            static IN_PERFORM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        IN_PERFORM.with(|in_perform| {
            if in_perform.replace(true) {
                return;
            }
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            let app: *mut objc2::runtime::AnyObject =
                &*app as *const objc2_app_kit::NSApplication as *mut objc2::runtime::AnyObject;
            // SAFETY: 宛先なしで送るとフォーカス中の要素からレスポンダチェーンを辿る。
            // WKWebView自体はundo:に応答しないため、内部のエディタへ届く経路で送る。
            // GPUIビューへ戻ってきた場合は再送しないようガードしている。
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let _: Bool = unsafe {
                objc2::msg_send![app, sendAction: command, to: std::ptr::null::<objc2::runtime::AnyObject>(), from: std::ptr::null::<objc2::runtime::AnyObject>()]
            };
            in_perform.set(false);
        });
    }
    /// デバッグビルドでだけ画面下部中央に表示するフローティングバッジ。
    ///
    /// Why not タイトルバーに置くか: このアプリには専用のツールバーが無く、
    /// 各列のWebViewが下端まで広がるため、重ねて表示できるのは画面下部だけ。
    #[cfg(debug_assertions)]
    fn dev_badge(lang: Lang) -> impl IntoElement {
        div()
            .id("dev-badge")
            // ウィンドウ全体を覆う絶対配置のコンテナで下端へ寄せる。
            // ページがスクロールしても GPUI のルートに固定されるため位置は変わらない。
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .pb(px(20.))
            .child(
                div()
                    .rounded_full()
                    .bg(gpui_kit::rgb(0xffa500))
                    .text_color(gpui_kit::rgb(0x1a1a1a))
                    .px(px(14.))
                    .py(px(4.))
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .child(lang.pick("開発モード", "Dev Mode")),
            )
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_placement_is_restored_only_on_the_main_display() {
        let bounds = Bounds::new(
            Point::new(px(10.0), px(20.0)),
            Size::new(px(300.0), px(200.0)),
        );
        let saved = Some((bounds, DisplayId::new(1)));
        assert_eq!(
            settings_placement_for_display(saved, Some(DisplayId::new(1))),
            Some((bounds, DisplayId::new(1)))
        );
        assert_eq!(
            settings_placement_for_display(saved, Some(DisplayId::new(2))),
            None
        );
    }

    #[test]
    fn auto_reload_tick_uses_shorter_reload_or_periodic_interval() {
        let mut settings = AppSettings::default();
        let services = [SnsService::X];
        settings
            .platform_mut(SnsService::X)
            .set_reload_interval_secs(120);
        settings
            .platform_mut(SnsService::X)
            .set_periodic_reload_interval_minutes(1);
        assert_eq!(
            auto_reload_tick(&services, &settings),
            Duration::from_secs(60)
        );
        settings
            .platform_mut(SnsService::X)
            .set_reload_interval_secs(30);
        settings
            .platform_mut(SnsService::X)
            .set_periodic_reload_interval_minutes(10);
        assert_eq!(
            auto_reload_tick(&services, &settings),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn ipc_messages_are_parsed() {
        assert!(matches!(
            parse_ipc_message("sns-fullscreen:enter"),
            Some(WebViewIpcMessage::Fullscreen(true))
        ));
        assert!(matches!(
            parse_ipc_message("sns-reset-probe:12:ready"),
            Some(WebViewIpcMessage::ResetProbe {
                generation: 12,
                ready: true
            })
        ));
        assert!(matches!(
            parse_ipc_message("sns-reset-probe:12:blocked"),
            Some(WebViewIpcMessage::ResetProbe {
                generation: 12,
                ready: false
            })
        ));
        assert!(parse_ipc_message("sns-reset-probe:x:ready").is_none());
        assert!(parse_ipc_message("sns-reset-probe:1:unknown").is_none());
        assert!(parse_ipc_message("other").is_none());
    }

    #[test]
    fn fullscreen_ipc_messages_are_parsed() {
        assert_eq!(parse_fullscreen_message("sns-fullscreen:enter"), Some(true));
        assert_eq!(parse_fullscreen_message("sns-fullscreen:exit"), Some(false));
        assert_eq!(
            parse_fullscreen_message("sns-fullscreen:exit\n"),
            Some(false)
        );
        assert_eq!(parse_fullscreen_message("other"), None);
        assert_eq!(parse_fullscreen_message(""), None);
    }
}
