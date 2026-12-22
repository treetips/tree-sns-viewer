//! WKWebViewのコンテキストメニューの表示文言を設定言語に合わせ、画像保存を有効にする。
//!
//! 公開APIが無いため、WKWebViewの `willOpenMenu:withEvent:` を差し替え、
//! 元の実装を呼んだ後にメニュー項目のタイトルを置き換える。
//! 画像の保存項目だけはWKWebView標準の処理では何も起きないため、
//! 右クリックされた画像のURLをページから取得して保存する独自処理へ差し替える。
//! Finderへの画像ドラッグもページ側のドラッグ無効化を解除してファイルとして保存できるようにする。

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::sel;
use objc2::Message as _;
use objc2_app_kit::{NSEvent, NSMenu, NSMenuItem, NSUserInterfaceItemIdentification as _};
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::WKWebView;

use crate::i18n::Lang;
use crate::settings::Settings;

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// 画像のコンテキストメニューとFinderへのドラッグ保存を有効にする初期化スクリプト。
///
/// 右クリックされた画像のURLを記憶し、ページが画像のドラッグを無効にしていても
/// WebKitのファイルプロミスでFinderへ保存できるようにする。
pub const IMAGE_SUPPORT_SCRIPT: &str = r#"
(function () {
  if (window.__snsImageSupportInstalled) return;
  window.__snsImageSupportInstalled = true;
  window.__snsContextImageURL = '';

  function imageFromTarget(target) {
    if (!target) return null;
    if (target.tagName === 'IMG') return target;
    if (target.closest) return target.closest('img');
    return null;
  }

  function prepareImage(target) {
    var img = imageFromTarget(target);
    if (!img) return null;
    if (img.draggable !== true) img.draggable = true;
    if (img.style && img.style.getPropertyValue('-webkit-user-drag') !== 'element') {
      img.style.setProperty('-webkit-user-drag', 'element', 'important');
    }
    return img;
  }

  window.addEventListener('mouseover', function (event) {
    prepareImage(event.target);
  }, true);
  window.addEventListener('pointerdown', function (event) {
    prepareImage(event.target);
  }, true);
  window.addEventListener('mousedown', function (event) {
    prepareImage(event.target);
  }, true);
  window.addEventListener('contextmenu', function (event) {
    var img = prepareImage(event.target);
    window.__snsContextImageURL = img ? (img.currentSrc || img.src || '') : '';
  }, true);
  window.addEventListener('dragstart', function (event) {
    if (!prepareImage(event.target)) return;
    // Why not ページのdragstartに任せるか: ページ側がpreventDefaultすると
    // Finderへの画像ドラッグが始まらないため、画像のドラッグだけは止めさせない。
    event.stopImmediatePropagation();
  }, true);
})();
"#;

/// コンテキストメニューの画像保存項目をカスタム処理へ差し替えるときのセレクタ。
fn save_image_selector() -> Sel {
    sel!(snsDownloadImage:)
}

/// WKWebViewのメニュー表示フックを差し替える。WebView生成後に1回だけ呼ぶ。
pub fn install() {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(cls) = AnyClass::get(c"WKWebView") else {
        eprintln!("context menu localizer: WKWebView class not found");
        return;
    };
    if cls.instance_method(sel!(willOpenMenu:withEvent:)).is_none() {
        eprintln!("context menu localizer: willOpenMenu:withEvent: not found");
        return;
    }
    // SAFETY: 差し替え実装と同じシグネチャの関数ポインタへ変換する。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let imp: Imp = unsafe {
        std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSMenu, &NSEvent), Imp>(
            sns_will_open_menu,
        )
    };
    // SAFETY: 型文字列をメソッドのシグネチャと一致させて登録する FFI 呼び出し。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let added = unsafe {
        objc2::ffi::class_addMethod(
            cls as *const AnyClass as *mut AnyClass,
            sel!(sns_willOpenMenu:withEvent:),
            imp,
            // void (self, _cmd, menu, event)
            c"v@:@@".as_ptr(),
        )
    };
    if !added.as_bool() {
        eprintln!("context menu localizer: failed to add replacement method");
        return;
    }
    // SAFETY: `snsDownloadImage:` は NSMenuItem のアクションとして呼ばれる。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let download_imp: Imp = unsafe {
        std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject), Imp>(
            sns_download_image,
        )
    };
    // SAFETY: 型文字列をアクションメソッドのシグネチャと一致させて登録する FFI 呼び出し。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let added_download = unsafe {
        objc2::ffi::class_addMethod(
            cls as *const AnyClass as *mut AnyClass,
            save_image_selector(),
            download_imp,
            // void (self, _cmd, sender)
            c"v@:@".as_ptr(),
        )
    };
    if !added_download.as_bool() {
        eprintln!("context menu localizer: failed to add image download method");
        return;
    }
    let Some(original) = cls.instance_method(sel!(willOpenMenu:withEvent:)) else {
        return;
    };
    let Some(replacement) = cls.instance_method(sel!(sns_willOpenMenu:withEvent:)) else {
        return;
    };
    // SAFETY: 両メソッドとも同じシグネチャ (NSMenu*, NSEvent*) であり、入れ替え後は
    // sns_ 側が元の実装を指すため、差し替え実装から元の処理を呼べる。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        original.exchange_implementation(replacement);
    }
    eprintln!("context menu localizer installed");
}

/// `willOpenMenu:withEvent:` と入れ替えられる差し替え実装。
///
/// 入れ替え後はこのセレクタが元の実装を指すため、まず元の処理を呼び、その後に文言を置き換える。
unsafe extern "C-unwind" fn sns_will_open_menu(
    this: &AnyObject,
    _sel: Sel,
    menu: &NSMenu,
    event: &NSEvent,
) {
    // SAFETY: 入れ替え済みの元の実装を呼び、参照は呼び出し中のみ有効。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        if let Some(cls) = AnyClass::get(c"WKWebView") {
            if let Some(method) = cls.instance_method(sel!(sns_willOpenMenu:withEvent:)) {
                let imp = method.implementation();
                let original: unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSMenu, &NSEvent) =
                    std::mem::transmute(imp);
                original(this, sel!(sns_willOpenMenu:withEvent:), menu, event);
            }
        }
    }
    localize_menu(menu);
    prepare_image_menu(this, menu);
}

/// 画像の保存メニュー項目を、画像URLを取得して保存する独自処理へ差し替える。
fn prepare_image_menu(webview: &AnyObject, menu: &NSMenu) {
    for item in menu.itemArray().iter() {
        if is_image_download_item(&item) {
            // SAFETY: ターゲットはメニュー表示中のWKWebViewで、アクションは
            // WKWebViewクラスへ登録した snsDownloadImage: を指す。
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                item.setTarget(Some(webview));
                item.setAction(Some(save_image_selector()));
            }
        }
        if let Some(submenu) = item.submenu() {
            prepare_image_menu(webview, &submenu);
        }
    }
}

fn is_image_download_item(item: &NSMenuItem) -> bool {
    if let Some(identifier) = item.identifier() {
        let identifier = identifier.to_string();
        if matches!(
            identifier.as_str(),
            "WKMenuItemIdentifierDownloadImage" | "WKMenuItemIdentifierSaveImageAs"
        ) {
            return true;
        }
    }
    is_image_download_title(&item.title().to_string())
}

fn is_image_download_title(title: &str) -> bool {
    let title = title.replace('…', "...");
    matches!(
        title.as_str(),
        "Download Image"
            | "Save Image As"
            | "Save Image As..."
            | "Save Image"
            | "Save Image..."
            | "画像をダウンロード"
            | "画像を保存"
            | "画像を保存..."
            | "名前を付けて画像を保存..."
    )
}

/// メニューから呼ばれ、ページに記憶させた右クリック画像のURLを取得してダウンロードを始める。
unsafe extern "C-unwind" fn sns_download_image(this: &AnyObject, _sel: Sel, _sender: &AnyObject) {
    let Some(webview) = this.downcast_ref::<WKWebView>() else {
        eprintln!("context menu: image download requested on unexpected object");
        return;
    };
    let webview = webview.retain();
    let webview_for_callback = webview.clone();
    let script = NSString::from_str(
        "(function () { try { return window.__snsContextImageURL || ''; } catch (e) { return ''; } })()",
    );
    let handler = block2::RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
        if !error.is_null() {
            // SAFETY: error は WebKit の完了コールバックで渡された有効な NSError ポインタ。
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let message = unsafe { (*error).localizedDescription() };
            eprintln!("context menu: failed to read image URL: {message}");
            return;
        }
        // SAFETY: value は WebKit の完了コールバックで渡された有効な JavaScript の結果ポインタ。
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let Some(value) = (unsafe { value.as_ref() }) else {
            return;
        };
        let Some(url) = value.downcast_ref::<NSString>() else {
            return;
        };
        let url = url.to_string();
        if url.is_empty() {
            eprintln!("context menu: image URL not found");
            return;
        }
        // SAFETY: WebKitのevaluateJavaScript完了コールバックはメインスレッドで呼ばれ、
        // webview はブロックが保持しているため有効。
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            crate::download::download_image(&webview_for_callback, &url);
        }
    });
    // SAFETY: WKWebViewのメソッドをメインスレッドから呼んでいる。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        webview.evaluateJavaScript_completionHandler(&script, Some(&handler));
    }
}

fn localize_menu(menu: &NSMenu) {
    let lang = Settings::load().resolved_lang();
    for item in menu.itemArray().iter() {
        if let Some(title) = localized_title(&item, lang) {
            item.setTitle(&NSString::from_str(&title));
        }
        if let Some(submenu) = item.submenu() {
            localize_menu(&submenu);
        }
    }
}

/// アクションから決まる項目の表示文言。(セレクタ, 日本語, 英語)
fn action_title(action: Sel, lang: Lang) -> Option<&'static str> {
    let titles: [(Sel, &str, &str); 7] = [
        (sel!(copy:), "コピー", "Copy"),
        (sel!(cut:), "切り取り", "Cut"),
        (sel!(paste:), "ペースト", "Paste"),
        (sel!(selectAll:), "すべて選択", "Select All"),
        (sel!(undo:), "元に戻す", "Undo"),
        (sel!(redo:), "やり直す", "Redo"),
        (sel!(delete:), "削除", "Delete"),
    ];
    titles
        .iter()
        .find(|(selector, _, _)| *selector == action)
        .map(|(_, ja, en)| lang.pick(ja, en))
}

/// タイトルから決まる項目。(英語の元タイトル, 日本語の元タイトル, 日本語表示, 英語表示)
const TITLE_MAPPINGS: &[(&str, &str, &str, &str)] = &[
    ("Copy", "コピー", "コピー", "Copy"),
    ("Cut", "切り取り", "切り取り", "Cut"),
    ("Paste", "ペースト", "ペースト", "Paste"),
    ("Select All", "すべて選択", "すべて選択", "Select All"),
    ("Undo", "元に戻す", "元に戻す", "Undo"),
    ("Redo", "やり直す", "やり直す", "Redo"),
    ("Delete", "削除", "削除", "Delete"),
    (
        "Copy Link",
        "リンクのアドレスをコピー",
        "リンクのアドレスをコピー",
        "Copy Link Address",
    ),
    (
        "Copy Link Address",
        "リンクのアドレスをコピー",
        "リンクのアドレスをコピー",
        "Copy Link Address",
    ),
    ("Open Link", "Open Link", "リンクを開く", "Open Link"),
    (
        "Open Link in New Window",
        "新しいウィンドウでリンクを開く",
        "新しいウィンドウでリンクを開く",
        "Open Link in New Window",
    ),
    (
        "Open Link in New Tab",
        "新しいタブでリンクを開く",
        "新しいタブでリンクを開く",
        "Open Link in New Tab",
    ),
    (
        "Open Frame in New Window",
        "新しいウィンドウでフレームを開く",
        "新しいウィンドウでフレームを開く",
        "Open Frame in New Window",
    ),
    (
        "Open Frame in New Tab",
        "新しいタブでフレームを開く",
        "新しいタブでフレームを開く",
        "Open Frame in New Tab",
    ),
    (
        "Open Image in New Window",
        "新しいウィンドウで画像を開く",
        "新しいウィンドウで画像を開く",
        "Open Image in New Window",
    ),
    (
        "Open Image in New Tab",
        "新しいタブで画像を開く",
        "新しいタブで画像を開く",
        "Open Image in New Tab",
    ),
    (
        "Open Media in New Window",
        "新しいウィンドウで動画を開く",
        "新しいウィンドウで動画を開く",
        "Open Media in New Window",
    ),
    (
        "Open Media in New Tab",
        "新しいタブで動画を開く",
        "新しいタブで動画を開く",
        "Open Media in New Tab",
    ),
    ("Copy Image", "画像をコピー", "画像をコピー", "Copy Image"),
    (
        "Copy Image Address",
        "画像のアドレスをコピー",
        "画像のアドレスをコピー",
        "Copy Image Address",
    ),
    (
        "Copy Video Address",
        "動画のアドレスをコピー",
        "動画のアドレスをコピー",
        "Copy Video Address",
    ),
    (
        "Copy Media Address",
        "動画のアドレスをコピー",
        "動画のアドレスをコピー",
        "Copy Video Address",
    ),
    (
        "Save Image As",
        "画像を保存",
        "名前を付けて画像を保存...",
        "Save Image As...",
    ),
    (
        "Download Image",
        "画像をダウンロード",
        "画像を保存...",
        "Save Image...",
    ),
    (
        "Download Linked File",
        "リンク先を保存",
        "リンク先を保存...",
        "Save Linked File...",
    ),
    (
        "Download Media",
        "動画を保存",
        "動画を保存...",
        "Save Media...",
    ),
    (
        "Add to Reading List",
        "リーディングリストに追加",
        "リーディングリストに追加",
        "Add to Reading List",
    ),
    ("Reload", "再読み込み", "再読み込み", "Reload"),
    ("Go Back", "戻る", "戻る", "Go Back"),
    ("Go Forward", "進む", "進む", "Go Forward"),
    (
        "Inspect Element",
        "要素を検証",
        "要素を検証",
        "Inspect Element",
    ),
    ("Share...", "Share...", "共有...", "Share..."),
    ("Look Up", "調べる", "調べる", "Look Up"),
    ("Translate", "翻訳", "翻訳", "Translate"),
    (
        "Save Page As...",
        "ページを保存...",
        "ページを保存...",
        "Save Page As...",
    ),
];

fn localized_title(item: &NSMenuItem, lang: Lang) -> Option<String> {
    if let Some(action) = item.action() {
        if let Some(title) = action_title(action, lang) {
            return Some(title.to_string());
        }
    }
    let title = format!("{}", item.title()).replace('…', "...");
    for (english, japanese, ja_display, en_display) in TITLE_MAPPINGS {
        if title == english.replace('…', "...") || title == japanese.replace('…', "...") {
            return Some(lang.pick(ja_display, en_display).to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings_cover_observed_items() {
        assert!(!TITLE_MAPPINGS.is_empty());
        for (english, _, _, _) in TITLE_MAPPINGS {
            assert!(!english.is_empty());
        }
    }

    #[test]
    fn image_download_titles_are_recognized() {
        assert!(is_image_download_title("Download Image"));
        assert!(is_image_download_title("画像を保存"));
        assert!(is_image_download_title("画像を保存..."));
        assert!(is_image_download_title("名前を付けて画像を保存…"));
        assert!(!is_image_download_title("Copy Image"));
    }

    #[test]
    fn image_support_script_handles_context_menu_and_drag() {
        assert!(IMAGE_SUPPORT_SCRIPT.contains("__snsContextImageURL"));
        assert!(IMAGE_SUPPORT_SCRIPT.contains("contextmenu"));
        assert!(IMAGE_SUPPORT_SCRIPT.contains("dragstart"));
        assert!(IMAGE_SUPPORT_SCRIPT.contains("-webkit-user-drag"));
    }
}
