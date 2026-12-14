#!/bin/sh
# The native app's Linux packages: .deb, .rpm and the Arch package (pkg.tar.zst), from one release
# build for this machine's architecture. Needs nfpm (https://nfpm.goreleaser.com) on PATH.
#
#   apps/native/scripts/linux-packages.sh [out dir]    (default: target/native-packages)
#
# BIN=<path> packages a binary built elsewhere instead of building one.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
out=${1:-target/native-packages}
mkdir -p "$out"

VERSION=$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"name":"uwumail-native","version":"\([^"]*\)".*/\1/p')
[ -n "$VERSION" ] || { echo "no version for uwumail-native" >&2; exit 1; }
case $(uname -m) in
  x86_64) NFPM_ARCH=amd64 ;;
  aarch64 | arm64) NFPM_ARCH=arm64 ;;
  *) echo "unsupported architecture $(uname -m)" >&2; exit 1 ;;
esac

if [ -z "${BIN:-}" ]; then
  cargo build -p uwumail-native --bin uwumail-native --release --locked
  BIN=target/release/uwumail-native
fi

# nfpm takes the files from one folder: the program, the .desktop file, the Tauri app's icons.
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp "$BIN" "$stage/uwumail-native"
cp apps/native/linux/uwumail-native.desktop "$stage/"
icons=apps/desktop/src-tauri/icons
for pair in 32:32x32.png 64:64x64.png 128:128x128.png 256:128x128@2x.png 512:icon.png; do
  size=${pair%%:*}
  mkdir -p "$stage/icons/$size"
  cp "$icons/${pair#*:}" "$stage/icons/$size/uwumail-native.png"
done

export VERSION NFPM_ARCH
out=$(cd "$out" && pwd)
config=$root/apps/native/linux/nfpm.yaml
for packager in deb rpm archlinux; do
  (cd "$stage" && nfpm package --config "$config" --packager "$packager" --target "$out/")
done
ls -l "$out"
