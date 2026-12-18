//! ダウンロードの保存先を選ぶ。
//!
//! WKWebView のダウンロードは既定で `~/Downloads` に提案名のまま保存され、
//! 何が起きたのか分かりにくい。保存パネルを出し、初期値を `~/Downloads` と
//! 提案ファイル名にして、保存先と名前を選べるようにする。

use std::path::PathBuf;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use objc2_foundation::{NSString, NSURL};

use crate::settings::Settings;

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
