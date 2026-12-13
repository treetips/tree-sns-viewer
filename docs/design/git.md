# Git運用ルール

Git の操作に関するルールをまとめる。GitHub 上の PR・ラベル・リリースの運用は
[GitHub運用ルール](./github.md) を参照する。

## コミットメッセージ

- コミットメッセージは [Conventional Commits](https://www.conventionalcommits.org/ja/v1.0.0/) に準拠し、日本語で記述。

### 基本形式

```text
<type>[optional scope]: <description>

[optional body]

[optional footer(s)]
```

### type

| type       | 用途                                               |
| :--------- | :------------------------------------------------- |
| `feat`     | 新機能の追加                                       |
| `fix`      | バグ修正                                           |
| `refactor` | 振る舞いを変えないコードの整理・改善               |
| `perf`     | パフォーマンス改善                                 |
| `docs`     | ドキュメントのみの変更                             |
| `style`    | 整形のみ（空白・セミコロン等）                     |
| `test`     | テストの追加・修正                                 |
| `chore`    | その他（依存更新・設定変更・雑務）                 |
| `build`    | ビルドシステム・外部依存の変更                     |
| `ci`       | CI設定・スクリプトの変更                           |

### 例

```text
feat: 変換結果のサマリーを画面下部に固定表示
fix: 配布版でyt-dlpの実行に失敗する問題を修正
refactor: パス解決を共通化
docs: リリースフローにConventional Commitsの規約を追記
ci: Releaseワークフローにupdater用メタデータの生成を追加
chore(deps): gpui-kitを更新
```

### 規約

- **description は日本語**で記述する。
- description は簡潔な命令形にする（例: `追加しました` ではなく `追加` / `修正しました` ではなく `修正`）。
- scope は必要な場合のみ付与する（例: `feat(queue): ...`）。

## ブランチ命名規則

| ブランチ    | 用途                       |
| :---------- | :------------------------- |
| `feature/*` | 機能追加                   |
| `fix/*`     | バグ修正・リリース前の修正 |
| `release/*` | リリース準備（必要時のみ） |

例:

```text
feature/result-summary-fixed
fix/tools-app-support
release/v0.1.0
```

## 既存コミットの扱い

新規コミットから本ルールを適用します。

## 同時進行

- `git-worktree` を使い、サブエージェントで同時作業が可能な場合は実施します。
