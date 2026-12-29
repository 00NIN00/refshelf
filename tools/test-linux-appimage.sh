#!/usr/bin/env bash
# Verify one generated AppImage against the original portable payload.
set -euo pipefail
[[ $# == 2 ]] || { echo "usage: $0 PORTABLE_DIRECTORY APPIMAGE" >&2; exit 2; }
payload="$(realpath -e "$1")"
appimage="$(realpath -e "$2")"
[[ -d "$payload" && -x "$payload/RefShelf" && -x "$appimage" && -f "$payload/SHA256SUMS" ]]
work="$(mktemp -d)"
cd "$work"
"$appimage" --appimage-extract >/dev/null
test -x squashfs-root/AppRun
test -f squashfs-root/refshelf.desktop
test -f squashfs-root/refshelf.png
test -f squashfs-root/APPIMAGE-RUNTIME-LICENSE.txt
[[ -z "$(find squashfs-root -type d ! -perm -005 -print -quit)" ]]
[[ -z "$(find squashfs-root -type f ! -perm -004 -print -quit)" ]]
[[ -z "$(find squashfs-root -type f -perm /6000 -print -quit)" ]]
cmp "$payload/SHA256SUMS" squashfs-root/SHA256SUMS
(cd squashfs-root && sha256sum --strict -c SHA256SUMS >/dev/null)
desktop-file-validate squashfs-root/refshelf.desktop
verify_version="$(squashfs-root/resources/refshelf --version --json)"
node -e 'const fs=require("fs"),assert=require("node:assert/strict");assert.equal(JSON.parse(process.argv[1]).version,JSON.parse(fs.readFileSync(process.argv[2])).release_version)' "$verify_version" squashfs-root/BUILD-INFO.json
cli="$(realpath squashfs-root/resources/refshelf)"
"$cli" library init "$work/library" --json
"$cli" import "$work/library" "$payload/resources/app/assets/refshelf.png" --json
"$cli" library check "$work/library" --json | node -e 'const fs=require("fs");require("assert").strictEqual(JSON.parse(fs.readFileSync(0)).integrity,"ok")'
printf 'PASS AppImage extracted payload hashes, desktop entry, CLI version and synthetic import/check. Extraction: %s\n' "$work/squashfs-root"
