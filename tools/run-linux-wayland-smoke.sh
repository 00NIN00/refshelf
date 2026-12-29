#!/usr/bin/env bash
# Disposable GitHub runner only. Never reuse an existing desktop or its clipboard.
set -euo pipefail
umask 077
[[ "$(uname -s)" == Linux && "$(id -u)" != 0 && "${CI-}" == true && "${GITHUB_ACTIONS-}" == true && "${REFSHELF_TEST_WAYLAND-}" == disposable-weston ]] || {
  echo 'Refusing a non-disposable Wayland test session' >&2; exit 1;
}
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
if [[ "${1-}" != --session ]]; then
  mode="${1-}"
  [[ $# == 2 && "$mode" =~ ^(headless|nested-cli|nested|nested-gtk)$ ]] || { echo 'Usage: run-linux-wayland-smoke.sh <headless|nested-cli|nested|nested-gtk> <extracted-package>' >&2; exit 2; }
  package="$(realpath -e -- "$2")"
  test -x "$package/RefShelf" && test -x "$package/resources/refshelf"
  export RUNNER_TEMP="$(realpath -e -- "${RUNNER_TEMP:?Runner temp required}")"
  test -d "$RUNNER_TEMP"
  export REFSHELF_WAYLAND_TMP="$(mktemp -d "$RUNNER_TEMP/refshelf-wayland-$mode.XXXXXXXX")"
  run="$REFSHELF_WAYLAND_TMP"
  mkdir -m 700 "$run"/{runtime,home,config,data,cache,tmp}
  export HOME="$run/home" XDG_CONFIG_HOME="$run/config" XDG_DATA_HOME="$run/data" XDG_CACHE_HOME="$run/cache"
  export XDG_RUNTIME_DIR="$run/runtime" TMPDIR="$run/tmp"
  export REFSHELF_WAYLAND_MODE="$mode" XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1
  unset DISPLAY XAUTHORITY WAYLAND_DISPLAY WAYLAND_SOCKET DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID DBUS_SESSION_BUS_WINDOWID
  echo "Private Wayland test directory: $run"
  if [[ "$mode" == headless ]]; then
    exec dbus-run-session -- bash "$root/tools/run-linux-wayland-smoke.sh" --session "$mode" "$package"
  fi
  # Xvfb is only the private *host* for nested Weston; the app never sees DISPLAY.
  exec dbus-run-session -- xvfb-run -a -s '-screen 0 1400x900x24' bash "$root/tools/run-linux-wayland-smoke.sh" --session "$mode" "$package"
fi

[[ $# == 3 && "${2-}" =~ ^(headless|nested-cli|nested|nested-gtk)$ && "${2-}" == "${REFSHELF_WAYLAND_MODE-}" ]]
mode="$2"; package="$3"; run="${REFSHELF_WAYLAND_TMP:?}"
[[ "$run" == "$RUNNER_TEMP"/refshelf-wayland-*.???????? && "$XDG_RUNTIME_DIR" == "$run/runtime" && "$HOME" == "$run/home" && ! -e "$XDG_RUNTIME_DIR/refshelf-ci-wayland" ]]
[[ "$(stat -c '%u:%a' "$run")" == "$(id -u):700" && "$(stat -c '%u:%a' "$XDG_RUNTIME_DIR")" == "$(id -u):700" ]]
[[ -n "${DBUS_SESSION_BUS_ADDRESS-}" ]]
unset WAYLAND_DISPLAY WAYLAND_SOCKET
if [[ "$mode" == headless ]]; then
  [[ -z "${DISPLAY-}" && -z "${XAUTHORITY-}" ]]
  backend=headless-backend.so
else
  [[ "${DISPLAY-}" =~ ^:[0-9]+(\.[0-9]+)?$ && "${XAUTHORITY-}" == "$run/tmp/"* ]]
  export REFSHELF_WAYLAND_HOST_DISPLAY="$DISPLAY" REFSHELF_WAYLAND_HOST_XAUTHORITY="$XAUTHORITY"
  backend=x11-backend.so
fi
weston --version
# The Jammy Weston 9 command line accepts these backend options.
# Intentionally omit --xwayland and --debug (the latter exposes extra interfaces).
weston --backend="$backend" --socket=refshelf-ci-wayland --no-config --idle-time=0 \
  --use-pixman --width=1400 --height=900 --log="$run/weston.log" >"$run/weston.stderr" 2>&1 &
weston_pid=$!
cleanup() {
  local status=$?
  trap - EXIT
  if kill -0 "$weston_pid" 2>/dev/null; then kill "$weston_pid"; fi
  wait "$weston_pid" 2>/dev/null || true
  if (( status != 0 )); then
    echo "Wayland $mode exploratory test did not pass; native desktop acceptance remains blocked." >&2
    for log in weston.log weston.stderr weston-info.log electron-wayland.log; do
      if [[ -f "$run/$log" ]]; then echo "--- $log ---"; tail -n 100 -- "$run/$log"; fi
    done
  fi
  exit "$status"
}
trap cleanup EXIT
for ((i=0;i<100;i++)); do
  if ! kill -0 "$weston_pid" 2>/dev/null; then echo 'Weston exited before readiness' >&2; exit 1; fi
  if [[ -S "$XDG_RUNTIME_DIR/refshelf-ci-wayland" ]]; then break; fi
  sleep .1
done
[[ -S "$XDG_RUNTIME_DIR/refshelf-ci-wayland" ]] || { echo 'Private Wayland socket never became ready' >&2; exit 1; }
export WAYLAND_DISPLAY=refshelf-ci-wayland
# Only the explicit private socket is visible to the clients.
env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=3s 10s weston-info >"$run/weston-info.log"
grep -q "interface: 'wl_compositor'" "$run/weston-info.log"
if [[ "$mode" != headless ]]; then
  grep -q "interface: 'wl_seat'" "$run/weston-info.log" || { echo 'Nested compositor has no seat' >&2; exit 1; }
  # Focus the sole nested compositor output inside the private Xvfb host.
  xdotool mousemove 700 450 click 1
fi
env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=5s 240s \
  node "$root/tools/test-linux-wayland-smoke.cjs" "$package"
