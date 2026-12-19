# セキュリティ診断

セキュリティ診断は GitHub Actions の `.github/workflows/security.yml` で実施します。ビルドは macOS 固有の依存を持ちますが、検査自体は `Cargo.lock` とソース解析で完結するため、ubuntu ランナーで実行します。ビルド、テスト、clippy などは既存の macOS CI が担います。

## 実施場所とタイミング

- 実施場所: `.github/workflows/security.yml`（ubuntu ランナー）
- 契機は次のとおりです。
  - `main` への push
  - `main` 向けの pull_request
  - 週次実行（毎週月曜 03:00 UTC）
  - 手動実行

## 診断ツール

### gitleaks

- 目的: シークレットを検出します。
- 対象: リポジトリの履歴全体
- 失敗条件: リークが検出されたとき

### osv-scanner

- 目的: 依存の脆弱性を検出します。
- 対象: `Cargo.lock` の依存
- 失敗条件: 脆弱性が検出されたとき
- 除外: 修正版のない unmaintained アドバイザリなどは `osv-scanner.toml` に理由と有効期限付きで除外を記録します。

### trivy

- 目的: 脆弱性、シークレット、設定ミスを検出します。
- 対象: ファイルシステム全体。生成物と履歴のディレクトリ（`target`、`.git`）は対象外です。
- 失敗条件: CRITICAL または HIGH が検出されたとき。修正不能な脆弱性は除外します。
- 除外: `osv-scanner.toml` と同じ対象を `.trivyignore` にも理由と有効期限付きで記録します。

### semgrep

- 目的: Rust ソースを静的解析します。Python 環境に導入して実行します。
- 対象: Rust ソース（生成物ディレクトリ `target` は除外）
- 失敗条件: `p/rust` 設定で検出されたとき
- 除外: objc2 / AppKit 連携に必須の `unsafe` やテスト用の一時ディレクトリなど意図的なパターンは、箇所ごとに `nosemgrep` コメントと理由コメントで除外します。

## 導入していないツールと理由

- Rust Doctor: 内部のコンパイルに macOS 固有の依存が必要で、ubuntu ではビルドできません。既存の macOS CI の clippy とも重なります。
- ZAP: ローカルで公開する HTTP サーバーがありません。起動スクリプトはデスクトップアプリの起動のみで、表示先は第三者のサイトです。
- `cargo audit`: osv-scanner と trivy と重複します。
- `cargo deny`: ライセンスの方針が未決です。

## シークレット検出の設定

- 設定は `.gitleaks.toml` で、既定ルールの拡張のみです。カスタムルールは追加していません。
- テスト用のダミーなどによる誤検出は確認できなかったため、allowlist も追加していません。実際に誤検出が発生した場合のみ追加します。
- コメント投稿は行わず、失敗は終了コードで知らせます。
- 従来はローカルの差分検査のみでしたが、CI 側でも履歴全体を走査して補います。

## 導入時の検証

- actionlint と YAML / TOML の構文確認を行い、問題がありませんでした。
- gitleaks は履歴 22 コミットと、ソース・ワークフロー直下の走査の両方でリークがありませんでした。
- 初回 CI では、osv-scanner が異なる脆弱性 7 件（glib の unsound 1 件と unmaintained アドバイザリ 6 件。glib は RUSTSEC と GHSA のエイリアス 2 ID で報告）、semgrep が 17 件を検出し、trivy は action のバージョン表記不備で実行できませんでした。
- semgrep の 17 件は objc2 / AppKit 連携の `unsafe` 使用箇所、テストコードと更新作業用の一時ディレクトリ、自分自身のバンドル位置特定のための `current_exe` 呼び出しであり、全て意図的なパターンとして理由付き除外で対応しました。
- glib の脆弱性には修正版（0.20.0）がありますが、上流が固定する gtk 0.18 系の制約で更新できず（`cargo update -p glib` で更新できないことを確認済み）、`osv-scanner.toml` に理由付きで除外しました。
- 対応後、osv-scanner と semgrep はローカル再実行で検出 0 件を確認しました。trivy はバージョン表記（`v` 接頭辞）を修正し、CI で実行できることを確認します。
