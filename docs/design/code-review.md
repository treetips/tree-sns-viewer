# コードレビュー

## 環境

- [Open Code Review](https://open-codereview.ai/) でレビューする。
- 初回だけAPIキーを Keychain に登録し、`~/.opencodereview/config.json` を設定する。

## 運用

- 疎通確認: `ocr llm test`
- 実行: `scripts/ocr-review` 経由で `ocr review` 相当を実行する（ワークスペース、または `--from main --to <branch>` のブランチ区間）。
  重要な内容の際は `--effort high` を付ける。
- モデルは OpenCode Go のカタログに含まれるものだけを対象とし、現在の既定モデルを先頭に置いたうえで無料モデルを並べた優先順で探します。
  - 実行前に `ocr llm test` で疎通確認できたモデルから順に使い、確認できなかったモデルはスキップして次の候補へ進みます。候補の順序は `scripts/ocr-review` が持ちます。
  - 推論量は `custom_providers.opencode-go.extra_body` の `reasoning_effort: low` に固定します。
  - モデル切り替えと推論量の設定は一時的なものとし、レビュー完了後は元の設定へ戻します。
- レビュー対象はRust関連のみです。
- レビューはPR作成前に実行する。
  - 指摘は必要かどうかを検討してから適用します。
- レビュー観点は `.opencodereview/rule.json` で共有。観点を変える場合はすぐに確認する。
