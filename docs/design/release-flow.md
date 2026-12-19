# アプリケーションのリリースフロー

## 目的

アプリ本体をGitHub Releasesで配布します。外部ツールは同梱しません。

## CI

`.github/workflows/ci.yml` が `main` へのpushとPull Requestで次を確認します。

- `cargo fmt --all -- --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked`
- `cargo build --locked`

対象はRustソース・アセット・`Cargo.toml`・`Cargo.lock`・CIとReleaseのワークフローです。

- CI・Release・依存更新は `xcode-27` ランナーを使い、導入済みの最新の Xcode 27 系を選択します。
- ローカルでも最新の Xcode 27 系でビルド・テストします。
- CIとReleaseがランナー不足等でキャンセルされた場合は、`.github/workflows/ci-auto-rerun.yml` が自動で再実行します（最大5回まで）。
- CIの `concurrency` は実行中をキャンセルしません。新規実行は直前の実行を待ってから開始されます。

## アプリ本体のリリースフロー

アプリ本体は `.github/workflows/release.yml` でリリースします。手動実行でバージョンの上げ幅（major／minor／patch）を選びます。

- 最新の `v*` タグを基準に次のバージョンを算出し、タグを作成してReleaseを作成します。タグが無い初回は `Cargo.toml` のバージョンをそのまま使います。
- `main` ブランチからの実行のみを許可します。
- テストを実行してからリリースビルドを行います。
- `.app` を組み立て、署名（ad-hoc）してZIP化します。あわせてチェックサムと `update-info.json`（バージョン・URL・SHA-256）を同じReleaseに添付します。
- アプリは起動時のバックグラウンド確認でこの情報を取得し、更新を判定します。詳細は [システム](./system.md) のアップデートを参照してください。

## 依存ライブラリの更新

- 日本時間の月・水・金 00:00 に自動更新を確認し、テストを通ったものだけPRを作成します（自動マージはしません）。
- 詳細は [システム](./system.md) の開発フローを参照してください。
