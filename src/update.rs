use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::i18n::Lang;

/// アプリ更新の配布元リポジトリ。
pub const REPO_URL: &str = "https://github.com/treetips/tree-sns-viewer";
/// 配布.appの名称。
pub const APP_NAME: &str = "TreeSnsViewer";
/// アプリのバンドルID。
pub const BUNDLE_ID: &str = "com.treetips.tree-sns-viewer";

const BACKUP_PREFIX: &str = ".tree-sns-viewer-backup-";
const BACKUP_MIN_AGE_NANOS: u64 = 60_000_000_000;

/// 更新情報のURL。環境変数 TREE_SNS_VIEWER_UPDATE_INFO_URL で上書きできる。
pub fn update_info_url() -> String {
    if let Ok(url) = std::env::var("TREE_SNS_VIEWER_UPDATE_INFO_URL") {
        if !url.is_empty() {
            return url;
        }
    }
    format!("{REPO_URL}/releases/latest/download/update-info.json")
}

/// 現在のアプリバージョン。バンドル内なら Info.plist の値、無ければ Cargo のバージョン。
pub fn app_version() -> String {
    if let Some(bundle) = running_app_bundle() {
        let plist = bundle.join("Contents/Info.plist");
        if plist.exists() {
            if let Ok(output) = Command::new("/usr/bin/defaults")
                .args([
                    "read",
                    &plist.to_string_lossy(),
                    "CFBundleShortVersionString",
                ])
                .output()
            {
                if output.status.success() {
                    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if !value.is_empty() {
                        return value;
                    }
                }
            }
        }
    }
    env!("CARGO_PKG_VERSION").to_string()
}

/// Major.Minor.Patch の3要素バージョン。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersionNumber(pub u64, pub u64, pub u64);

impl VersionNumber {
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        let stripped = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let parts: Vec<&str> = stripped.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        Some(Self(
            parts[0].parse().ok()?,
            parts[1].parse().ok()?,
            parts[2].parse().ok()?,
        ))
    }
}

/// `update-info.json` の内容。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// 更新情報の形式を検証する。
pub fn validate(info: &UpdateInfo, lang: Lang) -> Result<(), String> {
    if VersionNumber::parse(&info.version).is_none() {
        return Err(lang.pick_owned(
            format!("更新情報のバージョン（{}）が不正です。", info.version),
            format!("The update version ({}) is invalid.", info.version),
        ));
    }
    if !info.url.starts_with("https://") {
        return Err(lang
            .pick(
                "更新情報の配布元が https ではありません。",
                "The update download URL is not https.",
            )
            .to_string());
    }
    if info.sha256.len() != 64 || !info.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(lang
            .pick(
                "更新情報のチェックサムが不正です。",
                "The update checksum is invalid.",
            )
            .to_string());
    }
    Ok(())
}

/// 最新の更新情報を確認する。新しいバージョンがあればその情報を返す。
pub fn check(lang: Lang) -> Result<Option<UpdateInfo>, String> {
    let url = update_info_url();
    let output = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "10", &url])
        .output()
        .map_err(|err| {
            lang.pick_owned(
                format!("更新情報を取得できませんでした（{url}）: {err}"),
                format!("Could not fetch update info ({url}): {err}"),
            )
        })?;
    if !output.status.success() {
        return Err(lang.pick_owned(
            format!("更新情報を取得できませんでした（{url}）。"),
            format!("Could not fetch update info ({url})."),
        ));
    }
    if output.stdout.len() > 64 * 1024 {
        return Err(lang
            .pick("更新情報が大きすぎます。", "The update info is too large.")
            .to_string());
    }
    let info: UpdateInfo = serde_json::from_slice(&output.stdout).map_err(|err| {
        lang.pick_owned(
            format!("更新情報の形式が正しくありません: {err}"),
            format!("The update info format is invalid: {err}"),
        )
    })?;
    validate(&info, lang)?;
    let latest = VersionNumber::parse(&info.version).expect("validated");
    let current_raw = app_version();
    let current = VersionNumber::parse(&current_raw).ok_or_else(|| {
        lang.pick_owned(
            format!("現在のアプリバージョン（{current_raw}）を読み取れませんでした。"),
            format!("Could not read the current app version ({current_raw})."),
        )
    })?;
    Ok(if latest > current { Some(info) } else { None })
}

/// 更新ZIPのダウンロードを開始する。
pub fn spawn_download(url: &str, destination: &Path) -> Result<Child, String> {
    Command::new("/usr/bin/curl")
        .args(["-fSL", "-o", &destination.to_string_lossy(), url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("curl: {err}"))
}

/// ファイルの SHA-256 を16進文字列で返す。
pub fn sha256_file(path: &Path, lang: Lang) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|err| {
        lang.pick_owned(
            format!("更新ZIPを開けませんでした: {err}"),
            format!("Could not open the update zip: {err}"),
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|err| {
            lang.pick_owned(
                format!("更新ZIPを読めませんでした: {err}"),
                format!("Could not read the update zip: {err}"),
            )
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    use std::fmt::Write as _;
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest.iter() {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// プログラムを実行し、失敗時はエラーメッセージを返す。
pub fn run_command(program: &str, args: &[&str], lang: Lang) -> Result<(), String> {
    let output = Command::new(program).args(args).output().map_err(|err| {
        lang.pick_owned(
            format!("{program} を実行できません: {err}"),
            format!("Could not run {program}: {err}"),
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        return Err(lang.pick_owned(
            format!(
                "{program} が終了コード {} で終了しました{}",
                output.status.code().unwrap_or(-1),
                if stderr.is_empty() {
                    String::new()
                } else {
                    format!(": {stderr}")
                }
            ),
            format!(
                "{program} exited with code {}{}",
                output.status.code().unwrap_or(-1),
                if stderr.is_empty() {
                    String::new()
                } else {
                    format!(": {stderr}")
                }
            ),
        ));
    }
    Ok(())
}

/// ディレクトリ直下の .app バンドルを探す。
pub fn find_app_bundle(directory: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(directory).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_app = path
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("app"))
            .unwrap_or(false);
        if is_app && path.is_dir() {
            return Some(path);
        }
    }
    None
}

/// アプリの署名とバンドルIDを検証する。
pub fn verify_app(app: &Path, lang: Lang) -> Result<(), String> {
    run_command(
        "/usr/bin/codesign",
        &["--verify", "--deep", "--strict", &app.to_string_lossy()],
        lang,
    )
    .map_err(|err| {
        lang.pick_owned(
            format!("新しいアプリの署名を検証できません: {err}"),
            format!("Could not verify the new app signature: {err}"),
        )
    })?;
    let plist = app.join("Contents/Info.plist");
    let output = Command::new("/usr/bin/defaults")
        .args(["read", &plist.to_string_lossy(), "CFBundleIdentifier"])
        .output();
    let matched = output
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == BUNDLE_ID)
        .unwrap_or(false);
    if !matched {
        return Err(lang
            .pick(
                "新しいアプリのバンドルIDが一致しません。",
                "The new app bundle ID does not match.",
            )
            .to_string());
    }
    Ok(())
}

/// 実行中のバイナリが .app の中にある場合、そのバンドルのパスを返す。
pub fn running_app_bundle() -> Option<PathBuf> {
    // 自分の .app バンドルの位置特定のみに使い、権限の判断には使わない。
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().ok()?;
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().map(|n| n != "MacOS").unwrap_or(true) {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir
        .file_name()
        .map(|n| n != "Contents")
        .unwrap_or(true)
    {
        return None;
    }
    let app = contents_dir.parent()?.to_path_buf();
    let app_str = app.to_string_lossy();
    if app_str.contains("/AppTranslocation/") {
        return None;
    }
    if app
        .extension()
        .map(|ext| ext.eq_ignore_ascii_case("app"))
        .unwrap_or(false)
    {
        Some(app)
    } else {
        None
    }
}

fn unix_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn backup_path(app: &Path) -> PathBuf {
    let name = app
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "app".to_string());
    app.parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{BACKUP_PREFIX}{name}.backup-{}", unix_nanos()))
}

fn is_stale_backup(name: &str, now_nanos: u64) -> bool {
    let Some(pos) = name.rfind(".backup-") else {
        return false;
    };
    let Ok(timestamp) = name[pos + ".backup-".len()..].parse::<u64>() else {
        return false;
    };
    now_nanos >= timestamp && now_nanos - timestamp >= BACKUP_MIN_AGE_NANOS
}

/// 起動時に、60秒以上経過したアプリバックアップを削除する。
pub fn cleanup_backups() {
    let Some(app) = running_app_bundle() else {
        return;
    };
    let Some(parent) = app.parent() else { return };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    let now = unix_nanos();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(BACKUP_PREFIX) && path.is_dir() && is_stale_backup(&name, now) {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

/// 置き換えのロールバックに必要な、置き換え前後のアプリの場所。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub target: PathBuf,
    pub destination: PathBuf,
    pub target_backup: Option<PathBuf>,
    pub destination_backup: Option<PathBuf>,
}

fn archive_app(app: &Path, lang: Lang) -> Result<PathBuf, String> {
    let backup = backup_path(app);
    std::fs::rename(app, &backup).map_err(|err| {
        lang.pick_owned(
            format!("現在のアプリを退避できません（管理者権限が必要な場合があります）: {err}"),
            format!("Could not back up the current app (admin rights may be required): {err}"),
        )
    })?;
    Ok(backup)
}

fn restore_destination(destination: &Path, backup: &Option<PathBuf>) -> Result<(), String> {
    if destination.exists() {
        if destination.is_dir() {
            std::fs::remove_dir_all(destination)
        } else {
            std::fs::remove_file(destination)
        }
        .map_err(|err| err.to_string())?;
    }
    if let Some(backup) = backup {
        std::fs::rename(backup, destination).map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn replace_app(target: &Path, new_app: &Path, lang: Lang) -> Result<PathBuf, String> {
    let backup = archive_app(target, lang)?;
    if let Err(err) = std::fs::rename(new_app, target) {
        let _ = std::fs::rename(&backup, target);
        return Err(lang.pick_owned(
            format!("新しいアプリを配置できません: {err}"),
            format!("Could not place the new app: {err}"),
        ));
    }
    Ok(backup)
}

/// 新しいアプリを配置する。配置先は対象と同じか、同じ場所の {APP_NAME}.app。
pub fn place_app(target: &Path, new_app: &Path, lang: Lang) -> Result<Placement, String> {
    let destination = target
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{APP_NAME}.app"));
    let same = destination == target
        || std::fs::canonicalize(&destination).ok() == std::fs::canonicalize(target).ok()
            && destination.exists();
    if same {
        let backup = replace_app(target, new_app, lang)?;
        return Ok(Placement {
            target: target.to_path_buf(),
            destination: target.to_path_buf(),
            target_backup: Some(backup),
            destination_backup: None,
        });
    }
    let destination_backup = if destination.exists() {
        Some(replace_app(&destination, new_app, lang)?)
    } else {
        std::fs::rename(new_app, &destination).map_err(|err| {
            lang.pick_owned(
                format!("新しいアプリを配置できません: {err}"),
                format!("Could not place the new app: {err}"),
            )
        })?;
        None
    };
    match archive_app(target, lang) {
        Ok(target_backup) => Ok(Placement {
            target: target.to_path_buf(),
            destination,
            target_backup: Some(target_backup),
            destination_backup,
        }),
        Err(err) => {
            let _ = restore_destination(&destination, &destination_backup);
            Err(err)
        }
    }
}

/// 配置を元に戻す。
pub fn restore(placement: &Placement, lang: Lang) -> Result<(), String> {
    let mut errors: Vec<String> = Vec::new();
    if let Err(err) = restore_destination(&placement.destination, &placement.destination_backup) {
        errors.push(lang.pick_owned(
            format!("配置先の復元: {err}"),
            format!("Restoring the destination: {err}"),
        ));
    }
    if let Some(backup) = &placement.target_backup {
        if placement.target.exists() {
            let _ = std::fs::remove_dir_all(&placement.target);
        }
        if !placement.target.exists() {
            if let Err(err) = std::fs::rename(backup, &placement.target) {
                errors.push(lang.pick_owned(
                    format!(
                        "旧アプリの復元: {err}（バックアップ: {}）",
                        backup.display()
                    ),
                    format!(
                        "Restoring the old app: {err} (backup: {})",
                        backup.display()
                    ),
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" / "))
    }
}

/// アプリを起動する。
pub fn launch_app(app: &Path, lang: Lang) -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .args(["-n", &app.to_string_lossy()])
        .status()
        .map_err(|err| {
            lang.pick_owned(
                format!("新しいアプリを起動できません: {err}"),
                format!("Could not launch the new app: {err}"),
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(lang
            .pick(
                "新しいアプリを起動できません。",
                "Could not launch the new app.",
            )
            .to_string())
    }
}

/// アプリを Finder で表示する。
pub fn reveal_app(app: &Path) {
    let _ = Command::new("/usr/bin/open")
        .args(["-R", &app.to_string_lossy()])
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing() {
        assert_eq!(VersionNumber::parse("1.2.3"), Some(VersionNumber(1, 2, 3)));
        assert_eq!(VersionNumber::parse("v1.2.3"), Some(VersionNumber(1, 2, 3)));
        assert_eq!(VersionNumber::parse("1.2"), None);
        assert_eq!(VersionNumber::parse("1.2.3.4"), None);
        assert_eq!(VersionNumber::parse("a.b.c"), None);
        assert!(VersionNumber::parse("1.10.0").unwrap() > VersionNumber::parse("1.9.9").unwrap());
    }

    #[test]
    fn validate_rejects_bad_info() {
        let good = UpdateInfo {
            version: "1.0.1".to_string(),
            url: "https://example.com/app.zip".to_string(),
            sha256: "a".repeat(64),
        };
        assert!(validate(&good, Lang::Japanese).is_ok());
        let bad_url = UpdateInfo {
            url: "http://example.com/app.zip".to_string(),
            ..good.clone()
        };
        assert!(validate(&bad_url, Lang::Japanese).is_err());
        let bad_sha = UpdateInfo {
            sha256: "xyz".to_string(),
            ..good.clone()
        };
        assert!(validate(&bad_sha, Lang::Japanese).is_err());
        let bad_version = UpdateInfo {
            version: "1.0".to_string(),
            ..good
        };
        assert!(validate(&bad_version, Lang::Japanese).is_err());
    }

    #[test]
    fn stale_backup_detection() {
        let now = 100_000_000_000u64;
        let old = format!(
            "{BACKUP_PREFIX}TreeSnsViewer.app.backup-{}",
            now - 61_000_000_000
        );
        let fresh = format!(
            "{BACKUP_PREFIX}TreeSnsViewer.app.backup-{}",
            now - 1_000_000_000
        );
        assert!(is_stale_backup(&old, now));
        assert!(!is_stale_backup(&fresh, now));
        assert!(!is_stale_backup("other", now));
    }
}
