//! WebView内の入力欄で制御文字が混入したり最初の文字が二重になったりしないようにするワークアラウンド。
//!
//! WKWebViewはGPUIビューの配下に置かれるため、キー等価の走査がGPUIビューに届く。
//! GPUIビューは文字を持たないキー（矢印キーなど）を入力コンテキストへ先に渡すため、
//! WKWebViewのテキスト入力クライアントへ制御文字が挿入され、続く本来のキーイベントと
//! 二重になる。フォーカスがWebView内にあるときは、文字を持たないキーだけGPUIビューで
//! 処理せず、キーをそのままWebViewへ届ける。
//!
//! 入力欄へフォーカス直後の最初のキーだけは、WKWebViewのキー処理を終えた後も
//! レスポンダチェーンがGPUIビューまで辿る。GPUIビューがそのキーを入力コンテキストへ
//! 渡すと、同じ文字がWebViewへもう一度挿入される。フォーカスがWebView内にあるときは
//! GPUIビューのキー処理（`keyDown:`）も実行せず、挿入済みの入力をそのまま終わらせる。
//!
//! Why not Cmd・Control修飾付きキーも迂回するか: Cmd+QなどのGPUI側キー割り当ては
//! この経路で発火するため、迂回すると終了や編集コマンドが効かなくなる。印刷可能キーは
//! キー等価の段階では入力コンテキストへ渡らないため元の処理に任せてよく、問題になるのは
//! キー処理の段階だけである。なおFunction修飾は矢印キー自体に付くため、判定には使わない。

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::sel;
use objc2::MainThreadMarker;
use objc2_app_kit::NSEvent;

static INSTALLED: AtomicBool = AtomicBool::new(false);
static ORIGINAL_IMP: std::sync::OnceLock<Imp> = std::sync::OnceLock::new();
static ORIGINAL_KEYDOWN_IMP: std::sync::OnceLock<Imp> = std::sync::OnceLock::new();

/// GPUIビューのキー等価処理とキー処理を差し替える。成功したときだけ完了状態にし、失敗時は再試行できる。
pub fn install() {
    if INSTALLED.load(Ordering::SeqCst) {
        return;
    }
    let Some(cls) = AnyClass::get(c"GPUIView") else {
        eprintln!("key equivalent workaround: GPUIView class not found");
        return;
    };
    // キー処理の回避はキー等価の成否によらず独立に有効なため、先に差し替える。
    install_key_down(cls);
    let Some(original) = cls.instance_method(sel!(performKeyEquivalent:)) else {
        eprintln!("key equivalent workaround: performKeyEquivalent: not found");
        return;
    };
    // GPUIビュー自身がオーバーライドしていない場合は、親クラスの実装を差し替えてしまうため中止する。
    let inherited = cls
        .superclass()
        .and_then(|superclass| superclass.instance_method(sel!(performKeyEquivalent:)));
    if inherited.is_some_and(|method| {
        std::ptr::fn_addr_eq(method.implementation(), original.implementation())
    }) {
        eprintln!("key equivalent workaround: GPUIView does not override performKeyEquivalent:");
        return;
    }
    let original_imp = original.implementation();
    // SAFETY: 差し替え実装と同じシグネチャの関数ポインタへ変換する。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let imp: Imp = unsafe {
        std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSEvent) -> Bool, Imp>(
            sns_perform_key_equivalent,
        )
    };
    // SAFETY: 差し替え実装は元のメソッドと同じシグネチャで受ける。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let added = unsafe {
        objc2::ffi::class_addMethod(
            cls as *const AnyClass as *mut AnyClass,
            sel!(sns_performKeyEquivalent:),
            imp,
            // BOOL (self, _cmd, event)
            c"C@:@".as_ptr(),
        )
    };
    if !added.as_bool() {
        eprintln!("key equivalent workaround: failed to add replacement method");
        return;
    }
    let Some(replacement) = cls.instance_method(sel!(sns_performKeyEquivalent:)) else {
        eprintln!("key equivalent workaround: replacement method not found");
        return;
    };
    // SAFETY: 両メソッドとも同じシグネチャであり、入れ替え後は sns_ 側が元の実装を指す。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        original.exchange_implementation(replacement);
    }
    // 元の実装の記録は差し替えが完了してから行い、失敗時の再試行で詰まらないようにする。
    let _ = ORIGINAL_IMP.set(original_imp);
    INSTALLED.store(true, Ordering::SeqCst);
}

/// GPUIビューのキー処理も差し替える。失敗してもキー等価の回避は有効なため、ログだけ残す。
fn install_key_down(cls: &AnyClass) {
    let Some(original) = cls.instance_method(sel!(keyDown:)) else {
        eprintln!("key equivalent workaround: keyDown: not found");
        return;
    };
    // GPUIビュー自身がオーバーライドしていない場合は、親クラスの実装を差し替えてしまうため中止する。
    let inherited = cls
        .superclass()
        .and_then(|superclass| superclass.instance_method(sel!(keyDown:)));
    if inherited.is_some_and(|method| {
        std::ptr::fn_addr_eq(method.implementation(), original.implementation())
    }) {
        eprintln!("key equivalent workaround: GPUIView does not override keyDown:");
        return;
    }
    let original_imp = original.implementation();
    // SAFETY: 差し替え実装と同じシグネチャの関数ポインタへ変換する。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let imp: Imp = unsafe {
        std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSEvent), Imp>(
            sns_key_down,
        )
    };
    // SAFETY: 差し替え実装は元のメソッドと同じシグネチャで受ける。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let added = unsafe {
        objc2::ffi::class_addMethod(
            cls as *const AnyClass as *mut AnyClass,
            sel!(sns_keyDown:),
            imp,
            // void (self, _cmd, event)
            c"v@:@".as_ptr(),
        )
    };
    if !added.as_bool() {
        eprintln!("key equivalent workaround: failed to add keyDown replacement method");
        return;
    }
    let Some(replacement) = cls.instance_method(sel!(sns_keyDown:)) else {
        eprintln!("key equivalent workaround: keyDown replacement method not found");
        return;
    };
    // SAFETY: 両メソッドとも同じシグネチャであり、入れ替え後は sns_ 側が元の実装を指す。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        original.exchange_implementation(replacement);
    }
    let _ = ORIGINAL_KEYDOWN_IMP.set(original_imp);
}

/// 元のキー等価処理と入れ替えられる差し替え実装。
///
/// フォーカスがWebView内にあるときは「処理しない」を返し、キーをWebViewへ届ける。
/// それ以外は入れ替え前の元の実装を呼ぶ。
unsafe extern "C-unwind" fn sns_perform_key_equivalent(
    this: &AnyObject,
    _sel: Sel,
    event: &NSEvent,
) -> Bool {
    // SAFETY: キー等価の処理中であり、メインスレッドで呼ばれている。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        if first_responder_is_webview() && is_nonprinting_key(event) {
            return Bool::NO;
        }
        let Some(&imp) = ORIGINAL_IMP.get() else {
            return Bool::NO;
        };
        let original: unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSEvent) -> Bool =
            std::mem::transmute(imp);
        original(this, _sel, event)
    }
}

/// 元のキー処理と入れ替えられる差し替え実装。
///
/// フォーカスがWebView内にあるときは元の処理を実行せず、挿入済みの入力を終える。
/// それ以外は入れ替え前の元の実装を呼ぶ。
/// Why not WebViewが消費しなかったキーだけGPUI側に渡すか: GPUI側へ渡すと入力コンテキスト経由で
/// WebViewへ再挿入され得るため、Cmd・Control修飾なしのキーは種類を問わず止める。
/// WebViewフォーカス中の修飾なしキーにGPUI側の処理（フォーカス移動など）は割り当てていない。
unsafe extern "C-unwind" fn sns_key_down(this: &AnyObject, _sel: Sel, event: &NSEvent) {
    // SAFETY: キー処理中であり、メインスレッドで呼ばれている。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        if first_responder_is_webview() && !has_command_or_control(event) {
            return;
        }
        let Some(&imp) = ORIGINAL_KEYDOWN_IMP.get() else {
            return;
        };
        let original: unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSEvent) =
            std::mem::transmute(imp);
        original(this, _sel, event)
    }
}

/// Cmd・Control修飾が付いているか。GPUI側のキー割り当ては修飾付きで発火するため除外する。
fn has_command_or_control(event: &NSEvent) -> bool {
    use objc2_app_kit::NSEventModifierFlags;
    let modifiers = event.modifierFlags();
    modifiers.contains(NSEventModifierFlags::Command)
        || modifiers.contains(NSEventModifierFlags::Control)
}

/// 文字を持たないキーか。
///
/// 矢印キーやファンクションキーは私用領域（U+F700〜U+F8FF）の文字で表され、
/// 削除は U+007F、Escapeは U+001B で表される。Cmd・Control修飾付きは対象外とする。
/// Function修飾は矢印キー自体に付くため判定に使わない。
fn is_nonprinting_key(event: &NSEvent) -> bool {
    if has_command_or_control(event) {
        return false;
    }
    // SAFETY: イベントはキー等価の処理対象であり、メインスレッドで実行される。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let characters: *mut AnyObject = objc2::msg_send![event, charactersIgnoringModifiers];
        if characters.is_null() {
            return false;
        }
        let ptr: *const std::ffi::c_char = objc2::msg_send![characters, UTF8String];
        if ptr.is_null() {
            return false;
        }
        let text = std::ffi::CStr::from_ptr(ptr).to_string_lossy();
        matches!(
            text.chars().next(),
            Some('\u{1b}' | '\u{7f}' | '\u{f700}'..='\u{f8ff}')
        )
    }
}

/// フォーカス中の要素がWKWebViewの中にあるか。
fn first_responder_is_webview() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let Some(focused) = app.keyWindow().and_then(|window| window.firstResponder()) else {
        return false;
    };
    let Some(webview_class) = AnyClass::get(c"WKWebView") else {
        return false;
    };
    // SAFETY: フォーカス中の要素とその祖先ビューは走査中に保持し、メインスレッドで実行される。
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let mut retained = Vec::new();
        let mut current: *mut AnyObject = objc2::rc::Retained::as_ptr(&focused) as *mut AnyObject;
        while !current.is_null() {
            let is_webview: Bool = objc2::msg_send![current, isKindOfClass: webview_class];
            if is_webview.as_bool() {
                return true;
            }
            current = objc2::msg_send![current, superview];
            if !current.is_null() {
                retained.push(objc2::rc::Retained::retain(current).unwrap());
            }
        }
        false
    }
}
