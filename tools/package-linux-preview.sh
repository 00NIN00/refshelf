#!/usr/bin/env bash
# Build the pinned, unsigned Linux x64 development candidate. No publish/upload.
set -euo pipefail
[[ "$(uname -s)" == Linux && "$(uname -m)" == x86_64 ]] || { echo 'Linux x64 is required' >&2; exit 1; }
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$root"
[[ -z "$(git status --porcelain --untracked-files=normal)" ]] || { echo 'Packaging requires a clean commit' >&2; exit 1; }
revision="$(git rev-parse HEAD)"
[[ "$revision" =~ ^[0-9a-f]{40}$ ]]
git check-ignore -q .local/p11-linux/probe
mkdir -p .local/p11-linux
session="$(mktemp -d "$root/.local/p11-linux/${revision:0:7}-XXXXXXXX")"
version="$(node -p "require('./apps/desktop/package.json').version")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.]+)?$ ]]
archive_name="RefShelf-$version-linux-x64-preview"
stage="$session/$archive_name"
mkdir "$stage"
cargo_bin="$(command -v cargo)"
[[ "$(node -v)" == v24.* ]]
(
 cd apps/desktop
 if [[ "${1-}" == --install-dependencies ]]; then
   npm ci --ignore-scripts --no-audit --no-fund
   node node_modules/electron/install.js
 elif [[ $# != 0 ]]; then
   echo 'Use --install-dependencies or no arguments' >&2; exit 1
 fi
 pin="$(node -p "require('./package.json').devDependencies.electron")"
 [[ "$(cat node_modules/electron/dist/version)" == "$pin" ]]
 [[ -x node_modules/electron/dist/electron ]]
 npm run build
)
cargo build --locked --release --target x86_64-unknown-linux-gnu -p refshelf
electron="$root/apps/desktop/node_modules/electron/dist"
[[ -z "$(find "$electron" -type l -print -quit)" ]] || { echo 'Unexpected runtime symlink' >&2; exit 1; }
cp -a "$electron/." "$stage/"
mv -- "$stage/electron" "$stage/RefShelf"
# Do not install a setuid helper or disable Chromium's sandbox.
chmod u-s,g-s "$stage/chrome-sandbox"
mkdir -p "$stage/resources/app/src/main" "$stage/resources/app/src/preload" "$stage/resources/app/assets"
cp "$root/apps/desktop/assets/refshelf.png" "$stage/resources/app/assets/refshelf.png"
cp "$root/apps/desktop/package.json" "$stage/resources/app/package.json"
cp -a "$root/apps/desktop/dist" "$stage/resources/app/dist"
find "$root/apps/desktop/src/main" -maxdepth 1 -type f -name '*.cjs' ! -name '*.test.cjs' -exec cp {} "$stage/resources/app/src/main/" \;
cp "$root/apps/desktop/src/preload/index.cjs" "$stage/resources/app/src/preload/index.cjs"
cp "$root/target/x86_64-unknown-linux-gnu/release/refshelf" "$stage/resources/refshelf"
chmod 755 "$stage/resources/refshelf" "$stage/RefShelf"
cp LICENSE "$stage/REFSHELF-LICENSE.txt"
sed -e 's|../ru/linux-preview.md|START-HERE.ru.md|g' -e 's|(index.md)|(https://github.com/00NIN00/refshelf/blob/main/docs/en/index.md)|g' docs/en/linux-preview.md > "$stage/START-HERE.md"
sed -e 's|../en/linux-preview.md|START-HERE.md|g' -e 's|(index.md)|(https://github.com/00NIN00/refshelf/blob/main/docs/ru/index.md)|g' docs/ru/linux-preview.md > "$stage/START-HERE.ru.md"
node -e 'const fs=require("node:fs");let [out,commit,version,electron]=process.argv.slice(1);fs.writeFileSync(out,JSON.stringify({kind:"Linux x64 development preview",source_commit:commit,source_dirty:false,release_version:version,electron,backend:"resources/refshelf",signed:false,bundled_optional_codecs:[]},null,2)+"\n",{flag:"wx"})' "$stage/BUILD-INFO.json" "$revision" "$version" "$(cat "$electron/version")"
node tools/windows-alpha-licenses.cjs "$stage" "$cargo_bin" x86_64-unknown-linux-gnu
(
 cd "$stage"
 [[ -z "$(find . -type l -print -quit)" ]]
 find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > SHA256SUMS.tmp
 # The manifest is created in this directory; exclude its own temporary file.
 grep -v '  ./SHA256SUMS.tmp$' SHA256SUMS.tmp > SHA256SUMS
 rm -- SHA256SUMS.tmp
 sha256sum --strict -c SHA256SUMS >/dev/null
)
tar -C "$session" -czf "$session/$archive_name.tar.gz" "$archive_name"
mkdir "$session/extracted"
tar -C "$session/extracted" -xzf "$session/$archive_name.tar.gz"
extracted="$session/extracted/$archive_name"
(cd "$extracted" && sha256sum --strict -c SHA256SUMS >/dev/null)
cli="$extracted/resources/refshelf"
"$cli" --version --json
"$cli" capabilities --json
"$cli" library init "$session/smoke-library" --json
"$cli" import "$session/smoke-library" "$root/work/assets/orbit.gif" --json
"$cli" library check "$session/smoke-library" --json
printf 'Archive: %s\n' "$session/$archive_name.tar.gz"
sha256sum "$session/$archive_name.tar.gz"
