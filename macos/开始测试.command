#!/bin/zsh
set -e
cd "${0:A:h}"
shape="${1:-auto}"
case "$shape" in
  auto|plain|notch|capsule) ;;
  *) print -u2 '形态只能选择 auto、plain、notch、capsule'; exit 1 ;;
esac
if [[ ! -x src-tauri/target/debug/DearPing ]]; then
  print -u2 '尚未编译测试宿主。请先在仓库根目录执行 node macos/tools/test.mjs --rebuild'
  exit 1
fi
export DEARPING_DATA_DIR="${PWD:h}/release-artifacts/macos-profiles/default"
export DEARPING_DISPLAY_SHAPE="$shape"
mkdir -p "$DEARPING_DATA_DIR"
print "DearPing macOS 测试：$shape"
print "隔离资料：$DEARPING_DATA_DIR"
exec src-tauri/target/debug/DearPing
