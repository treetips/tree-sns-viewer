#[cfg(not(target_os = "macos"))]
compile_error!("Tree SNS Viewer は macOS のみを対象とします。");

mod app_view;
mod auto_reload;
mod context_menu;
mod dom_health;
mod flowing_light;
mod i18n;
mod key_equivalent;
mod settings;
mod settings_page;
mod update;

use std::borrow::Cow;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    px, AppContext as _, AssetSource, Bounds, Point, SharedString, Size, TaskExt as _, WindowBounds,
};

use app_view::{apply_appearance, AppView};
use settings::Settings;

const ICON_PNG: &[u8] = include_bytes!("../assets/images/icon-tree-01.png");

gpui_kit::actions!(tree_sns_viewer, [Quit]);

/// アプリのアセット。GPUI Kitのアイコンカタログに、アプリアイコンを追加する。
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == "images/icon-tree-01.png" {
            return Ok(Some(Cow::Borrowed(ICON_PNG)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::AllAssets.list(path)?;
        if "images/icon-tree-01.png".starts_with(path) {
            paths.push("images/icon-tree-01.png".into());
        }
        Ok(paths)
    }
}

fn set_dock_icon() {
    use objc2::{AnyThread as _, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: `ICON_PNG` は静的なバイト列で、`initWithBytes:length:` はデータを複製する。
    let data = unsafe {
        NSData::initWithBytes_length(
            NSData::alloc(),
            ICON_PNG.as_ptr().cast::<std::ffi::c_void>(),
            ICON_PNG.len(),
        )
    };
    let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let application = NSApplication::sharedApplication(main_thread);
    // SAFETY: AppKit へはメインスレッドからアクセスしている。
    unsafe {
        application.setApplicationIconImage(Some(&icon));
    }
}

fn main() {
    key_equivalent::install();
    gpui_kit::application().with_assets(AppAssets).run(|cx| {
        gpui_kit::init(cx);
        // Why not 入力欄向けの割り当てだけに任せるか: あの割り当ては入力欄の文脈がある前提で、
        // WebViewのページには編集コマンドが届かずコピペができなかった。文脈条件なしで登録し、
        // フォーカス中の要素（WebViewや入力欄）の処理に渡す。
        cx.bind_keys([
            gpui_kit::KeyBinding::new("cmd-c", gpui_kit::base::input::Copy, None),
            gpui_kit::KeyBinding::new("cmd-x", gpui_kit::base::input::Cut, None),
            gpui_kit::KeyBinding::new("cmd-v", gpui_kit::base::input::Paste, None),
            gpui_kit::KeyBinding::new("cmd-a", gpui_kit::base::input::SelectAll, None),
        ]);
        if cfg!(debug_assertions) {
            set_dock_icon();
        }

        let settings = Settings::load();
        let lang = settings.resolved_lang();
        apply_appearance(&settings, cx);
        // Cmd+Qとアプリメニューの終了項目から終了できるようにする。
        // Why not メニュー項目だけか: WebViewにフォーカスがあるときはキー等価の走査が
        // GPUIビューにも届くため、キー割り当てと両方置くことで確実に終了できる。
        cx.on_action(|_: &Quit, cx: &mut gpui_kit::App| cx.quit());
        cx.bind_keys([gpui_kit::KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus([
            gpui_kit::Menu::new("Tree SNS Viewer")
                .items([gpui_kit::MenuItem::action(lang.pick("終了", "Quit"), Quit)]),
            gpui_kit::Menu::new(lang.pick("編集", "Edit")).items([
                gpui_kit::MenuItem::os_action(
                    lang.pick("取り消し", "Undo"),
                    gpui_kit::base::input::Undo,
                    gpui_kit::OsAction::Undo,
                ),
                gpui_kit::MenuItem::os_action(
                    lang.pick("やり直し", "Redo"),
                    gpui_kit::base::input::Redo,
                    gpui_kit::OsAction::Redo,
                ),
                gpui_kit::MenuItem::separator(),
                gpui_kit::MenuItem::os_action(
                    lang.pick("切り取り", "Cut"),
                    gpui_kit::base::input::Cut,
                    gpui_kit::OsAction::Cut,
                ),
                gpui_kit::MenuItem::os_action(
                    lang.pick("コピー", "Copy"),
                    gpui_kit::base::input::Copy,
                    gpui_kit::OsAction::Copy,
                ),
                gpui_kit::MenuItem::os_action(
                    lang.pick("ペースト", "Paste"),
                    gpui_kit::base::input::Paste,
                    gpui_kit::OsAction::Paste,
                ),
                gpui_kit::MenuItem::os_action(
                    lang.pick("すべて選択", "Select All"),
                    gpui_kit::base::input::SelectAll,
                    gpui_kit::OsAction::SelectAll,
                ),
            ]),
        ]);

        let (window_width, window_height) = settings.window_size().unwrap_or((1024.0, 760.0));
        let mut options = TitleBar::window_options();
        options.window_bounds = Some(WindowBounds::Windowed(Bounds {
            origin: Point::new(px(120.0), px(80.0)),
            size: Size {
                width: px(window_width),
                height: px(window_height),
            },
        }));
        let mut title_options = TitleBar::title_bar_options();
        title_options.title = Some(lang.pick("SNSビューアー", "SNS Viewer").into());
        options.titlebar = Some(title_options);

        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| AppView::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}
