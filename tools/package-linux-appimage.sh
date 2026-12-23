#!/usr/bin/env bash
# Wrap a verified Jammy-built Linux x64 portable package, without changing its payload.
set -euo pipefail
umask 077
[[ "$(uname -s)" == Linux && "$(uname -m)" == x86_64 && "$(id -u)" != 0 ]] || { echo "Run on Linux x64 as a normal build user" >&2; exit 1; }
[[ $# == 1 ]] || { echo "usage: $0 EXTRACTED_PORTABLE_DIRECTORY" >&2; exit 2; }
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
payload="$(realpath -e -- "$1")"
[[ "$payload" == "$root"/.local/p11-linux/*/extracted/RefShelf-*-linux-x64-preview && -d "$payload" ]]
[[ -f "$payload/SHA256SUMS" && -x "$payload/RefShelf" && -x "$payload/resources/refshelf" && -f "$payload/BUILD-INFO.json" ]]
[[ -z "$(find "$payload" -type l -print -quit)" ]]
# Reject extra, changed or absent input files, not just missing hashes.
(
 cd "$payload"
 sha256sum --strict -c SHA256SUMS >/dev/null
 find . -type f ! -path './SHA256SUMS' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | cmp - SHA256SUMS
)
version="$(node -p 'require(process.argv[1]).release_version' "$payload/BUILD-INFO.json")"
revision="$(node -p 'require(process.argv[1]).source_commit' "$payload/BUILD-INFO.json")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.]+)?$ && "$revision" =~ ^[0-9a-f]{40}$ ]]
# Check the actual two executables; a newer build host must not silently narrow compatibility.
for exe in "$payload/RefShelf" "$payload/resources/refshelf"; do
 floor="$(objdump -T "$exe" | grep -oE 'GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?' | sort -Vu | tail -1)"
 [[ -n "$floor" && "$(printf '%s\n' GLIBC_2.35 "$floor" | sort -V | tail -1)" == GLIBC_2.35 ]] || { echo "Unsupported ABI floor: $floor ($exe)" >&2; exit 1; }
 printf '%s: %s\n' "$exe" "$floor"
done
out_root="$root/.local/p11-linux-appimage"
git -C "$root" check-ignore -q .local/p11-linux-appimage/probe
mkdir -p "$out_root"
session="$(mktemp -d "$out_root/${revision:0:7}-XXXXXXXX")"
appdir="$session/RefShelf.AppDir"
mkdir "$appdir" "$session/tools"
cp -a "$payload/." "$appdir/"
cat >"$appdir/AppRun" <<'APP_RUN'
#!/bin/sh
set -eu
here="$(dirname -- "$(readlink -f -- "$0")")"
exec "$here/RefShelf" "$@"
APP_RUN
chmod 755 "$appdir/AppRun"
cp "$payload/resources/app/assets/refshelf.png" "$appdir/refshelf.png"
cat >"$appdir/refshelf.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=RefShelf
Comment=Local media reference library
Exec=RefShelf
Icon=refshelf
Terminal=false
Categories=Graphics;
DESKTOP
desktop-file-validate "$appdir/refshelf.desktop"
tooldir="$session/tools"
download() {
 curl --fail --silent --show-error --location --retry 2 --max-time 180 "$1" -o "$2"
 printf '%s  %s\n' "$3" "$2" | sha256sum --strict -c -
}
download 'https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage' "$tooldir/appimagetool" ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
download 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64' "$tooldir/runtime-x86_64" 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
download 'https://raw.githubusercontent.com/AppImage/type2-runtime/20251108/LICENSE' "$appdir/APPIMAGE-RUNTIME-LICENSE.txt" aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1
printf 'AppImage type2 runtime release 20251108; corresponding upstream source: https://github.com/AppImage/type2-runtime/tree/20251108\n' >"$appdir/APPIMAGE-RUNTIME-SOURCE.txt"
chmod 755 "$appdir" "$tooldir/appimagetool"
chmod 644 "$appdir/refshelf.desktop" "$appdir/refshelf.png" "$appdir/APPIMAGE-RUNTIME-LICENSE.txt" "$appdir/APPIMAGE-RUNTIME-SOURCE.txt"
# The build container does not require FUSE.
(cd "$tooldir" && ./appimagetool --appimage-extract >/dev/null)
output="$session/RefShelf-$version-linux-x64.AppImage"
(umask 022; ARCH=x86_64 VERSION="$version" "$tooldir/squashfs-root/AppRun" --no-appstream --runtime-file "$tooldir/runtime-x86_64" "$appdir" "$output")
chmod 755 "$output"
# Pedantic extraction and CLI checks; keep archive private until owner acceptance.
(umask 022; bash "$root/tools/test-linux-appimage.sh" "$payload" "$output")
(cd "$session" && sha256sum "$(basename "$output")" | tee "$(basename "$output").sha256")
printf 'AppImage: %s\n' "$output"
