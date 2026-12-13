#!/bin/sh
# x.com のDOMが変わっていないかを確認するヘルスチェック。
#
# アプリをヘルスチェックモードで起動し、ページ内の検出経路
# （ピルクリック・ホームリンク・タブ・動画制御）を順に確認して
# 結果をJSONで受け取り、失敗があれば非ゼロで終了する。
#
# ログイン状態は start.sh と同じバイナリ・プロファイルを使うため共有される。
# 事前に ./start.sh で一度ログインしておくこと。
# 終了コード: 0=正常 / 1=検出失敗 / 2=ログインなし・タイムアウトなど実行できなかった。
set -eu

cd "$(dirname "$0")/.."

cargo build

TMPBASE="${TMPDIR:-/private/tmp}"
OUT="${TMPBASE}tree-sns-viewer-dom-health.json"
LOG="${TMPBASE}tree-sns-viewer-dom-health.log"
rm -f "$OUT" "$LOG"

SNS_DOM_HEALTH_CHECK=1 SNS_DOM_HEALTH_OUTPUT="$OUT" \
  ./target/debug/tree-sns-viewer >"$LOG" 2>&1 &
APP_PID=$!

WAITED=0
while kill -0 "$APP_PID" 2>/dev/null; do
  if [ "$WAITED" -ge 90 ]; then
    kill "$APP_PID" 2>/dev/null || true
    echo "error: タイムアウトしました（90秒）。アプリログの末尾:" >&2
    tail -n 20 "$LOG" >&2 || true
    exit 2
  fi
  sleep 1
  WAITED=$((WAITED + 1))
done

CODE=0
wait "$APP_PID" || CODE=$?

if [ ! -f "$OUT" ]; then
  echo "error: ヘルスチェックレポートが生成されませんでした。アプリログの末尾:" >&2
  tail -n 20 "$LOG" >&2 || true
  exit 2
fi

python3 - "$OUT" "$CODE" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as handle:
    report = json.load(handle)
app_code = int(sys.argv[2])
failures = report.get("failures", [])

labels = {
    "pill_click": "ピルの検出とクリック",
    "home_link": "ホームリンクの検出",
    "tabs": "おすすめ／フォロー中タブの検出",
    "default_tab": "デフォルトタブの選択状態",
    "following_sort": "フォロー中の並び順",
    "video_controller": "動画コントローラの設置",
    "not_logged_in": "ログイン状態",
    "parse_error": "レポートの解析",
}
checks = [
    ("pill_click", report.get("pill_synthetic_click", False)),
    ("home_link", report.get("home_strategy") is not None),
    ("tabs", bool(report.get("tabs_for_you")) and bool(report.get("tabs_following"))),
    ("default_tab", bool(report.get("default_tab_selected"))),
    ("following_sort", bool(report.get("following_sort_selected"))),
    ("video_controller", bool(report.get("video_controller_installed"))),
]
for key, ok in checks:
    print(f"{'OK  ' if ok else 'FAIL'}  {labels[key]}")
print(f"info  ホーム検出方法: {report.get('home_strategy')}")
print(f"info  動画要素数: {report.get('videos_found')}")

if failures == ["not_logged_in"]:
    print("error: ログインしていません。先に ./start.sh で起動してログインしてください。")
    sys.exit(2)
if failures:
    print("error: 検出に失敗した項目があります:", ", ".join(labels.get(f, f) for f in failures))
    sys.exit(1)
if app_code != 0:
    print(f"error: アプリがコード {app_code} で終了しました。")
    sys.exit(1)
print("DOMヘルスチェック: すべて正常です。")
PY