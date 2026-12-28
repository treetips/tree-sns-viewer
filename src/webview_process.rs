//! WKWebViewのWebContentプロセスを終了させる。
//!
//! `location.reload()` は同じWebContentプロセス内でページを作り直すだけで、
//! WebKitのメモリアリーナやGPUのメディアキャッシュは解放されない。
//! 長時間起動したときのメモリを起動直後まで戻すため、プロセス自体を終了させる。

/// WebContentプロセスを終了して状態をリセットする。
///
/// 成功したらtrueを返す。非公開APIが使えないOSではfalseを返し、
/// 呼び出し側で通常の再読み込みにフォールバックする。
/// メインスレッドから呼ぶこと。
#[cfg(target_os = "macos")]
pub(crate) fn kill_web_content_process(raw: &wry::WebView) -> bool {
    use objc2::runtime::NSObjectProtocol;
    use wry::WebViewExtMacOS as _;

    let webview = raw.webview();
    let sel = objc2::sel!(_killWebContentProcessAndResetState);
    if !webview.respondsToSelector(sel) {
        return false;
    }
    // SAFETY: WKWebViewが応答することを確認済みのセレクタを、GPUIのUIスレッドから呼んでいる。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let _: () = objc2::msg_send![&*webview, _killWebContentProcessAndResetState];
    }
    true
}
