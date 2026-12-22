//! ダウンロードの保存先を選ぶ。
//!
//! WKWebView のダウンロードは既定で `~/Downloads` に提案名のまま保存され、
//! 何が起きたのか分かりにくい。保存パネルを出し、初期値を `~/Downloads` と
//! 提案ファイル名にして、保存先と名前を選べるようにする。
//! コンテキストメニューからの画像保存も同じ保存パネルを使い、WebKitの
//! ダウンロードデリゲートで保存先へ書き出す。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use objc2_foundation::{NSData, NSError, NSString, NSURLRequest, NSURLResponse, NSURL};
use objc2_web_kit::{WKDownload, WKDownloadDelegate, WKWebView};

use crate::settings::Settings;

thread_local! {
    /// WKDownload.delegate は弱参照なので、アプリが生きる間デリゲートを保持する。
    static IMAGE_DOWNLOAD_DELEGATE: RefCell<Option<Retained<ImageDownloadDelegate>>> =
        const { RefCell::new(None) };
}

/// `path` を初期候補として保存パネルを表示し、選ばれた保存先へ書き換える。
///
/// 保存先を選べた場合だけ `true` を返す。キャンセルされたときは `false` を返し、
/// 呼び出し側はダウンロードを中止する。
pub fn confirm_destination(path: &mut PathBuf) -> bool {
    let Some(main_thread) = MainThreadMarker::new() else {
        eprintln!("download: save panel requested off the main thread");
        return false;
    };
    let lang = Settings::load().resolved_lang();
    let panel = NSSavePanel::savePanel(main_thread);
    // wry が提案する保存先（Downloads/提案名）をそのまま初期値に使う。
    if let Some(directory) = path.parent() {
        let directory = NSString::from_str(&directory.to_string_lossy());
        let url = NSURL::fileURLWithPath_isDirectory(&directory, true);
        panel.setDirectoryURL(Some(&url));
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    panel.setNameFieldStringValue(&NSString::from_str(&file_name));
    panel.setTitle(Some(&NSString::from_str(lang.pick("保存", "Save"))));
    panel.setNameFieldLabel(Some(&NSString::from_str(lang.pick("名前:", "Save As:"))));
    panel.setPrompt(Some(&NSString::from_str(lang.pick("保存", "Save"))));
    panel.setCanCreateDirectories(true);

    if panel.runModal() != NSModalResponseOK {
        return false;
    }
    let Some(selected) = panel.URL() else {
        return false;
    };
    let Some(selected) = selected.path() else {
        return false;
    };
    *path = PathBuf::from(selected.to_string());
    true
}

/// 画像URLをWebKitのダウンロードとして開始する。
///
/// コンテキストメニューの「画像を保存」はWKWebView標準の処理では
/// ダウンロードデリゲートが付かず何も起きないため、呼び出し側でこの関数を使う。
///
/// # Safety
/// WebKitのオブジェクトを扱うため、メインスレッドから呼ぶこと。
/// `webview` はこの呼び出し中と、開始後のWKDownloadが結果を返すまで有効である必要がある。
pub unsafe fn download_image(webview: &WKWebView, url: &str) {
    let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        eprintln!("download: invalid image URL: {url}");
        return;
    };
    let request = NSURLRequest::requestWithURL(&ns_url);
    let delegate = image_download_delegate();
    let handler = block2::RcBlock::new(move |download: NonNull<WKDownload>| {
        // SAFETY: WebKitからメインスレッドのコールバックで渡される有効な WKDownload。
        // デリゲートは弱参照なので、IMAGE_DOWNLOAD_DELEGATE が保持し続ける。
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let download = unsafe { download.as_ref() };
        // SAFETY: 同じくメインスレッドで、デリゲートは WKDownloadDelegate を実装している。
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let delegate = ProtocolObject::from_ref(&*delegate);
            download.setDelegate(Some(delegate));
        }
    });
    // SAFETY: WKWebViewのダウンロード開始APIをメインスレッドから呼んでいる。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        webview.startDownloadUsingRequest_completionHandler(&request, &handler);
    }
}

fn image_download_delegate() -> Retained<ImageDownloadDelegate> {
    IMAGE_DOWNLOAD_DELEGATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            let main_thread =
                MainThreadMarker::new().expect("download delegate must be created on main thread");
            let delegate = main_thread
                .alloc::<ImageDownloadDelegate>()
                .set_ivars(ImageDownloadDelegateIvars);
            let delegate: Retained<ImageDownloadDelegate> =
                // SAFETY: 確保したインスタンスを NSObject の init で初期化する。
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe { msg_send![super(delegate), init] };
            *slot = Some(delegate);
        }
        slot.as_ref().expect("delegate was just set").clone()
    })
}

struct ImageDownloadDelegateIvars;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ImageDownloadDelegateIvars]
    struct ImageDownloadDelegate;

    unsafe impl NSObjectProtocol for ImageDownloadDelegate {}

    unsafe impl WKDownloadDelegate for ImageDownloadDelegate {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn download_policy(
            &self,
            download: &WKDownload,
            response: &NSURLResponse,
            suggested_filename: &NSString,
            completion_handler: &block2::Block<dyn Fn(*const NSURL)>,
        ) {
            let suggested_filename = suggested_filename.to_string();
            let mut download_destination = download_dir();
            download_destination.push(file_name_with_extension(
                &suggested_filename,
                response,
                download,
            ));
            let allowed = confirm_destination(&mut download_destination);
            if allowed {
                let path = NSString::from_str(&download_destination.to_string_lossy());
                let ns_url = NSURL::fileURLWithPath_isDirectory(&path, false);
                (*completion_handler).call((Retained::as_ptr(&ns_url),));
            } else {
                // null を渡すと WebKit はダウンロードを中止する。
                (*completion_handler).call((std::ptr::null(),));
            }
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_did_finish(&self, _download: &WKDownload) {}

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_did_fail(
            &self,
            _download: &WKDownload,
            error: &NSError,
            _resume_data: Option<&NSData>,
        ) {
            eprintln!("download: failed: {}", error.localizedDescription());
        }
    }
);

fn download_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join("Downloads"))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// 提案名に拡張子が無い場合は、レスポンスのMIMEタイプやURLのformat指定から補う。
///
/// Why not 提案名をそのまま使うか: Xの画像URLは `.../media/ID?format=jpg` のように
/// パスに拡張子が無く、保存後にFinderで画像として開けないことがあるため。
fn file_name_with_extension(
    suggested: &str,
    response: &NSURLResponse,
    download: &WKDownload,
) -> String {
    let trimmed = suggested.trim();
    let name = if trimmed.is_empty() { "image" } else { trimmed };
    if Path::new(name).extension().is_some() {
        return name.to_string();
    }
    let mime = response
        .MIMEType()
        .map(|mime| mime.to_string())
        .unwrap_or_default();
    let extension = extension_from_url(download)
        .or_else(|| extension_from_mime(&mime))
        .unwrap_or_else(|| "jpg".to_string());
    format!("{name}.{extension}")
}

fn extension_from_url(download: &WKDownload) -> Option<String> {
    // SAFETY: メインスレッドのデリゲート呼び出し中に有効な WKDownload。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let request = unsafe { download.originalRequest() }?;
    let url = request.URL()?;
    let url = url.absoluteString()?.to_string();
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        if key.eq_ignore_ascii_case("format") {
            let value = value.to_ascii_lowercase();
            if !value.is_empty()
                && value.len() <= 5
                && value.chars().all(|c| c.is_ascii_alphanumeric())
            {
                return Some(if value == "jpeg" {
                    "jpg".to_string()
                } else {
                    value
                });
            }
        }
    }
    None
}

fn extension_from_mime(mime: &str) -> Option<String> {
    match mime.split(';').next()?.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => Some("jpg".to_string()),
        "image/png" => Some("png".to_string()),
        "image/gif" => Some("gif".to_string()),
        "image/webp" => Some("webp".to_string()),
        "image/avif" => Some("avif".to_string()),
        "image/heic" => Some("heic".to_string()),
        "image/svg+xml" => Some("svg".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_extensions_are_mapped() {
        assert_eq!(extension_from_mime("image/jpeg").as_deref(), Some("jpg"));
        assert_eq!(extension_from_mime("image/png").as_deref(), Some("png"));
        assert_eq!(extension_from_mime("image/webp").as_deref(), Some("webp"));
        assert_eq!(extension_from_mime("text/plain"), None);
    }
}
