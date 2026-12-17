# コードレビュー

## 環境

- [Open Code Review](https://open-codereview.ai/) でレビューする。
- 初回だけAPIキーを Keychain に登録し、`~/.opencodereview/config.json` を設定する。
- レビューは開発者のローカルでのみ実行します。
- APIキーはKeychainに置き、設定からは `api_key_cmd` で読みます。接続設定（プロバイダ・モデル）は各自のローカル設定に置きます。共有するのはレビュー観点とこの手順だけです。
- `ocr` の導入は `brew install open-code-review` です。
- 接続はカスタムプロバイダとして登録します。URLは `https://opencode.ai/inference/go/openai/v1`、プロトコルは `openai` です。`extra_headers` に `x-opencode-session` を指定します。

## モデルの選定ルール

1. DeepSeekのFlash系の最新バージョンの無料モデルを使う。 無料モデルは `--effort` は常に最低にしてトークン消費を抑える。
2. DeepSeekのFlash系の最新バージョンの有料モデルを使う。 `--effort` は `high` で固定する。
3. 他の使えるFreeモデルを順次試す。

## 運用

- 疎通確認: `ocr llm test`
  - 403を返す場合は、OpenCode Goのコンソールでモデルの提供状況を確認します。
- 実行: `ocr review`（ワークスペース）、`ocr review --from main --to <branch>`（ブランチ区間）
  重要な内容の際は `--effort high` を付けます。
- レビュー対象はRust関連のみで、`.md` 等のドキュメントは不要。
  - `ocr` はMarkdownをレビューしない（`unsupported_ext`）。ドキュメントだけの変更では指摘が0件になる。
- レビューはPR作成前に実行する。
  - 指摘は必要なものだけを適用します。
- レビュー観点は `.opencodereview/rule.json` で共有。観点を変える場合はすぐに確認する。

## レビュー結果

- レビュー時にログファイルや結果ディレクトリは作らない。指摘への対応はコミットに反映する。
