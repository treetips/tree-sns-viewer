# GitHub運用ルール

GitHub 上の PR・ラベル・リリースに関するルールをまとめる。コミットメッセージやブランチ名など
Git の操作に関するルールは [Git運用ルール](./git.md) を参照する。

## ブランチ運用

- `main` への直接pushは禁止。必ず `feature/*` または `fix/*` ブランチから PR を作成する。
- `main` へは PR 経由でマージする。

## PR運用

- PRタイトルも Conventional Commits 形式を推奨する（例: `feat: 変換結果のサマリーを固定表示`）。
- PRラベルはリリースノートの自動分類（`.github/release.yml`）に使います。
- PR作成前に [コードレビュー](./code-review.md) を実施する。対象はRust関連のみで、ドキュメントは不要。

## PR補助ワークフローの自己修復と再試行

- Auto Assign PR Creator は GitHub API へのリクエストを最大3回まで自動リトライします。HTTP 400、401、403、404、422 は恒久的な失敗として扱い、ワークフローの失敗として可視化します。

## リリースタグ

- アプリ本体のタグは `vMajor.Minor.Patch` 形式（例: `v0.1.0`）とし、通常リリースとして公開する。
- タグはReleaseワークフロー（`workflow_dispatch`）で自動作成される。
  リリース手順の全体は [リリースフロー](./release-flow.md) を参照する。

## スタックプルリクエスト

- 必要に応じて [stacked pull requests](https://docs.github.com/en/pull-requests/get-started/about-stacked-prs) を使います。

## プルリクエストは自分でマージする

- エージェントがPRを作成した場合、CIが成功したらマージする。
- マージが成功したら、ローカルの該当ブランチを削除し、mainブランチをpullして最新化する。
