#!/usr/bin/env bash
# A separate headless wlroots compositor with real Wayland virtual input.
set -euo pipefail
umask 077
[[ "$(uname -s)" == Linux && "$(id -u)" != 0 && "${CI-}" == true && "${GITHUB_ACTIONS-}" == true && "${REFSHELF_TEST_WAYLAND-}" == disposable-sway ]] || {
  echo 'Refusing a non-disposable Sway test session' >&2; exit 1;
}
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
if [[ "${1-}" != --session ]]; then
  [[ $# == 1 ]] || { echo 'Usage: run-linux-sway-smoke.sh <extracted-package>' >&2; exit 2; }
  package="$(realpath -e -- "$1")"
  test -x "$package/RefShelf" && test -x "$package/resources/refshelf"
  export RUNNER_TEMP="$(realpath -e -- "${RUNNER_TEMP:?Runner temp required}")"
  export REFSHELF_WAYLAND_TMP="$(mktemp -d "$RUNNER_TEMP/refshelf-wayland-sway.XXXXXXXX")"
  run="$REFSHELF_WAYLAND_TMP"
  mkdir -m 700 "$run"/{runtime,home,config,data,cache,tmp}
  export HOME="$run/home" XDG_CONFIG_HOME="$run/config" XDG_DATA_HOME="$run/data" XDG_CACHE_HOME="$run/cache"
  export XDG_RUNTIME_DIR="$run/runtime" TMPDIR="$run/tmp"
  export REFSHELF_WAYLAND_MODE=sway XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=sway LIBGL_ALWAYS_SOFTWARE=1
  unset DISPLAY XAUTHORITY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK I3SOCK DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID DBUS_SESSION_BUS_WINDOWID
  # The runtime really is fresh here, before the private D-Bus daemon can
  # create its own artifacts. After D-Bus, reject stale compositor endpoints.
  [[ -z "$(ls -A -- "$XDG_RUNTIME_DIR")" ]] || { echo 'Fresh runtime directory is not empty' >&2; exit 1; }
  exec dbus-run-session -- bash "$root/tools/run-linux-sway-smoke.sh" --session "$package"
fi
[[ $# == 2 && "${REFSHELF_WAYLAND_MODE-}" == sway && -n "${DBUS_SESSION_BUS_ADDRESS-}" ]]
package="$2"; run="${REFSHELF_WAYLAND_TMP:?}"
[[ "$run" == "$RUNNER_TEMP"/refshelf-wayland-sway.???????? && "$XDG_RUNTIME_DIR" == "$run/runtime" && "$HOME" == "$run/home" ]]
[[ "$(stat -c '%u:%a' "$run")" == "$(id -u):700" && "$(stat -c '%u:%a' "$XDG_RUNTIME_DIR")" == "$(id -u):700" ]]
[[ -z "${DISPLAY-}${XAUTHORITY-}${WAYLAND_DISPLAY-}${WAYLAND_SOCKET-}${SWAYSOCK-}${I3SOCK-}" ]]
# D-Bus may have created its own entries in the freshly allocated private
# runtime. It must not have existing Wayland/Sway sockets (or their lockfiles).
echo 'Private runtime entries after D-Bus startup:'
ls -Al -- "$XDG_RUNTIME_DIR"
shopt -s nullglob
existing_compositor_endpoints=("$XDG_RUNTIME_DIR"/wayland-* "$XDG_RUNTIME_DIR"/sway-ipc.*)
(( ${#existing_compositor_endpoints[@]} == 0 )) || { echo 'Unexpected pre-existing compositor endpoint' >&2; exit 1; }
cat >"$run/sway.conf" <<'CONFIG'
xwayland disable
output * mode --custom 1400x900
default_border none
focus_follows_mouse no
CONFIG
if [[ "${REFSHELF_TEST_DND-}" == disposable-sway-pointer ]]; then
  # Float the fixed-size GTK fixture on initial mapping, not after tiling it.
  echo 'for_window [app_id="^refshelf-dnd-gtk$"] floating enable, border none, move position 1020 px 20 px' >>"$run/sway.conf"
fi
sway --version
WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
  sway --config "$run/sway.conf" --debug >"$run/sway.log" 2>&1 &
sway_pid=$!
keyboard_pid=
cleanup() {
  local status=$?
  trap - EXIT
  if [[ -n "$keyboard_pid" ]] && kill -0 "$keyboard_pid" 2>/dev/null; then kill "$keyboard_pid"; wait "$keyboard_pid" 2>/dev/null || true; fi
  if kill -0 "$sway_pid" 2>/dev/null; then kill "$sway_pid"; fi
  wait "$sway_pid" 2>/dev/null || true
  if (( status != 0 )); then
    echo 'Sway exploratory test did not pass; native desktop acceptance remains unverified.' >&2
    for log in sway.log weston-info.log keyboard.log pointer.log gtk-dnd.log electron-wayland.log; do
      if [[ -f "$run/$log" ]]; then echo "--- $log ---"; tail -n 120 -- "$run/$log"; fi
    done
    if [[ -f "$run/electron-wayland.log" ]]; then
      echo '--- Electron native input/selection evidence (bounded) ---'
      grep -E 'wl_(keyboard|pointer|data_device)[@#][0-9]+\.(enter|leave|key|button|selection|data_offer|start_drag)' "$run/electron-wayland.log" | tail -n 80 || true
    fi
  fi
  exit "$status"
}
trap cleanup EXIT
shopt -s nullglob
for ((i=0;i<100;i++)); do
  kill -0 "$sway_pid" 2>/dev/null || { echo 'Sway exited before readiness' >&2; exit 1; }
  wayland_sockets=(); ipc_sockets=()
  for candidate in "$XDG_RUNTIME_DIR"/wayland-*; do [[ -S "$candidate" ]] && wayland_sockets+=("$candidate"); done
  for candidate in "$XDG_RUNTIME_DIR"/sway-ipc.*.sock; do [[ -S "$candidate" ]] && ipc_sockets+=("$candidate"); done
  if (( ${#wayland_sockets[@]} == 1 && ${#ipc_sockets[@]} == 1 )); then break; fi
  sleep .1
done
[[ ${#wayland_sockets[@]} == 1 && ${#ipc_sockets[@]} == 1 ]]
export WAYLAND_DISPLAY="${wayland_sockets[0]##*/}" SWAYSOCK="${ipc_sockets[0]}"
[[ "$WAYLAND_DISPLAY" =~ ^wayland-[0-9]+$ && "$SWAYSOCK" == "$XDG_RUNTIME_DIR/sway-ipc.$(id -u).$sway_pid.sock" ]] || {
  echo 'Sway socket identity was not private and bound to the launched PID' >&2; exit 1;
}
timeout --kill-after=3s 10s swaymsg -s "$SWAYSOCK" -t get_outputs -r >"$run/outputs.json"
node -e 'const o=JSON.parse(require("fs").readFileSync(process.argv[1]));const a=require("assert/strict");a.equal(o.filter(x=>x.active).length,1);const p=o.find(x=>x.active);a.match(p.name,/^HEADLESS-/);a.ok(p.rect.width>=1300&&p.rect.height>=800);console.log("Private Sway output:",p.name,p.rect)' "$run/outputs.json"
timeout --kill-after=3s 10s weston-info >"$run/weston-info.log"
for iface in wl_compositor wl_seat zwp_virtual_keyboard_manager_v1 zwlr_data_control_manager_v1; do
  grep -q "interface: '$iface'" "$run/weston-info.log" || { echo "Sway lacks $iface" >&2; exit 1; }
done
# Keep an actual virtual keyboard connected (one harmless F24 press on the
# empty test desktop) so the isolated headless seat can grant focus later.
wtype -P F24 -p F24 -s 240000 >"$run/keyboard.log" 2>&1 &
keyboard_pid=$!
for ((i=0;i<50;i++)); do
  kill -0 "$keyboard_pid" 2>/dev/null || { echo 'Virtual keyboard keeper exited' >&2; exit 1; }
  timeout --kill-after=2s 3s swaymsg -s "$SWAYSOCK" -t get_inputs -r >"$run/inputs.json"
  if node -e 'process.exit(JSON.parse(require("fs").readFileSync(process.argv[1])).some(x=>x.type==="keyboard")?0:1)' "$run/inputs.json"; then break; fi
  sleep .1
done
node -e 'require("assert/strict").ok(JSON.parse(require("fs").readFileSync(process.argv[1])).some(x=>x.type==="keyboard"),"Native virtual keyboard not registered")' "$run/inputs.json"
if [[ "${REFSHELF_TEST_DND-}" == disposable-sway-pointer ]]; then
  grep -q "interface: 'zwlr_virtual_pointer_manager_v1'" "$run/weston-info.log" || { echo 'Sway lacks virtual-pointer protocol' >&2; exit 1; }
  wayland-scanner client-header "$root/tools/wayland-virtual-pointer-v1.xml" "$run/virtual-pointer-client.h"
  wayland-scanner private-code "$root/tools/wayland-virtual-pointer-v1.xml" "$run/virtual-pointer-protocol.c"
  read -r -a flags <<<"$(pkg-config --cflags --libs wayland-client)"
  cc -std=c11 -Wall -Wextra -Werror -I"$run" "$root/tools/linux-wayland-pointer-fixture.c" "$run/virtual-pointer-protocol.c" -o "$run/pointer-fixture" "${flags[@]}"
  env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=5s 180s \
    node "$root/tools/test-linux-sway-dnd.cjs" "$package"
else
  [[ -z "${REFSHELF_TEST_DND-}" ]] || { echo 'Unknown drag-test mode' >&2; exit 2; }
  env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=5s 240s \
    node "$root/tools/test-linux-wayland-smoke.cjs" "$package"
fi
