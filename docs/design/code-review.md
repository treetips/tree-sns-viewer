# コードレビュー

## 環境

- [Open Code Review](https://open-codereview.ai/) でレビューする。
- 初回だけAPIキーを Keychain に登録し、`~/.opencodereview/config.json` を設定する。
- レビューは開発者のローカルでのみ実行します。
- APIキーはKeychainに置き、設定からは `api_key_cmd` で読みます。接続設定（プロバイダ・モデル）は各自のローカル設定に置きます。共有するのはレビュー観点とこの手順だけです。
- `ocr` の導入は `brew install open-code-review` です。
- 接続はカスタムプロバイダとして登録します。URLは `https://opencode.ai/inference/go/openai/v1`、プロトコルは `openai` です。`extra_headers` に `x-opencode-session` を指定します。

## モデルの選定ルール

1. DeepSeek V4.1 Flash 1214 Fast（`deepseek-v4.1-flash-fast`）に固定する。推論量は `high` に固定する（`scripts/ocr-review` が設定する）。

## 運用

- 疎通確認: `ocr llm test`
  - 403を返す場合は、OpenCode Goのコンソールでモデルの提供状況を確認します。
- 実行: `./scripts/ocr-review`（ワークスペース）、`./scripts/ocr-review --from main --to <branch>`（ブランチ区間）
  モデルと推論量はスクリプトが固定するため、`ocr review` を直接実行しないでください。
- レビュー対象はRust関連のみで、`.md` 等のドキュメントは不要。
  - `ocr` はMarkdownをレビューしない（`unsupported_ext`）。ドキュメントだけの変更では指摘が0件になる。
- レビューはPR作成前に実行する。
  - 指摘は必要なものだけを適用します。
- レビュー観点は `.opencodereview/rule.json` で共有。観点を変える場合はすぐに確認する。

## レビュー結果

- レビュー時にログファイルや結果ディレクトリは作らない。指摘への対応はコミットに反映する。
