#!/usr/bin/env bash
# Independent Niri nested compositor smoke. No host display, no user media.
set -euo pipefail
umask 077
[[ "$(uname -s)" == Linux && "$(id -u)" != 0 && "${CI-}" == true && "${GITHUB_ACTIONS-}" == true && "${REFSHELF_TEST_NIRI-}" == disposable-niri ]] || { echo 'Refusing non-disposable Niri test' >&2; exit 1; }
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
[[ "${REFSHELF_NIRI_EXCHANGE-}" =~ ^(clipboard|dnd)?$ ]] || { echo 'Unknown Niri test scope' >&2; exit 2; }
if [[ "${1-}" != --session ]]; then
  [[ $# == 1 ]]; package="$(realpath -e -- "$1")"
  [[ -x "$package/RefShelf" && -x "$package/resources/refshelf" ]]
  export RUNNER_TEMP="$(realpath -e -- "${RUNNER_TEMP:?}")"
  export REFSHELF_NIRI_TMP="$(mktemp -d "$RUNNER_TEMP/refshelf-niri.XXXXXXXX")"
  run="$REFSHELF_NIRI_TMP"
  mkdir -m 700 "$run"/{runtime,home,config,data,cache,tmp,build}
  # Build only the pinned compositor image, with an empty private build context.
  # No credentials, repo, host files or Docker socket are passed into build/run.
  cat >"$run/build/Dockerfile" <<'DOCKERFILE'
FROM registry.fedoraproject.org/fedora@sha256:6f6a5b031b043e6fb49b8034eed2728ae6d9954bb776da574e37c9281cdf89f7
RUN dnf -y install shadow-utils niri-25.11-3.fc44 xorg-x11-server-Xvfb xorg-x11-xauth mesa-dri-drivers mesa-libEGL mesa-libGL dbus-daemon xkeyboard-config dejavu-sans-fonts && \
    test "$(rpm -q --qf '%{VERSION}-%{RELEASE}' niri)" = 25.11-3.fc44 && dnf clean all
ARG HOST_UID
ARG HOST_GID
# D-Bus requires a passwd entry for its real UID. This is only the image's
# test identity; the compositor still runs nonroot with no capabilities.
RUN test "$HOST_UID" -gt 0 && test "$HOST_GID" -gt 0 && \
    (getent group "$HOST_GID" >/dev/null || groupadd -g "$HOST_GID" refshelf-ci) && \
    (getent passwd "$HOST_UID" >/dev/null || useradd -M -u "$HOST_UID" -g "$HOST_GID" -d /tmp -s /sbin/nologin refshelf-ci) && \
    getent passwd "$HOST_UID" >/dev/null
DOCKERFILE
  /usr/bin/docker build --platform linux/amd64 --build-arg HOST_UID="$(id -u)" --build-arg HOST_GID="$(id -g)" --iidfile "$run/image-id" "$run/build"
  export REFSHELF_NIRI_IMAGE="$(cat "$run/image-id")"
  [[ "$REFSHELF_NIRI_IMAGE" =~ ^sha256:[0-9a-f]{64}$ ]]
  export HOME="$run/home" XDG_CONFIG_HOME="$run/config" XDG_DATA_HOME="$run/data" XDG_CACHE_HOME="$run/cache" XDG_RUNTIME_DIR="$run/runtime" TMPDIR="$run/tmp"
  export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=niri LIBGL_ALWAYS_SOFTWARE=1
  unset DISPLAY XAUTHORITY WAYLAND_DISPLAY WAYLAND_SOCKET NIRI_SOCKET DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID DBUS_SESSION_BUS_WINDOWID
  [[ -z "$(ls -A -- "$XDG_RUNTIME_DIR")" ]]
  exec dbus-run-session -- bash "$root/tools/run-linux-niri-smoke.sh" --session "$package"
fi
[[ $# == 2 ]]; package="$2"; run="${REFSHELF_NIRI_TMP:?}"
[[ "$run" == "$RUNNER_TEMP"/refshelf-niri.???????? && "$XDG_RUNTIME_DIR" == "$run/runtime" && "$HOME" == "$run/home" ]]
[[ "$(stat -c '%u:%a' "$run")" == "$(id -u):700" && "$(stat -c '%u:%a' "$XDG_RUNTIME_DIR")" == "$(id -u):700" ]]
[[ "$(cat "$run/image-id")" == "${REFSHELF_NIRI_IMAGE:?}" && "$REFSHELF_NIRI_IMAGE" =~ ^sha256:[0-9a-f]{64}$ ]]
[[ -n "${DBUS_SESSION_BUS_ADDRESS-}" && -z "${DISPLAY-}" && -z "${WAYLAND_DISPLAY-}" && -z "${WAYLAND_SOCKET-}" && -z "${NIRI_SOCKET-}" ]]
shopt -s nullglob
existing=("$XDG_RUNTIME_DIR"/wayland-* "$XDG_RUNTIME_DIR"/niri.*)
(( ${#existing[@]} == 0 ))
# The compositor only runs inside the pinned container, nonroot, no network,
# no added capabilities or devices. Electron runs on the runner host with its
# own sandbox and only the single new Wayland socket.
cid=''
cleanup() {
  local status=$?
  trap - EXIT
  if [[ "$cid" =~ ^[0-9a-f]{64}$ ]]; then
    /usr/bin/docker logs "$cid" >"$run/niri.log" 2>&1 || true
    /usr/bin/docker stop --time 3 "$cid" >/dev/null 2>&1 || true
    /usr/bin/docker rm "$cid" >/dev/null 2>&1 || true
  fi
  if (( status != 0 )); then
    echo 'Nested Niri exploratory probe did not pass; no Niri acceptance.' >&2
    for log in niri.log niri-outputs.json weston-info.log pointer.log gtk-dnd.log electron-wayland.log; do
      if [[ -f "$run/$log" ]]; then echo "--- $log ---"; tail -n 100 -- "$run/$log"; fi
    done
  fi
  exit "$status"
}
trap cleanup EXIT
cid="$(/usr/bin/docker run -d --platform linux/amd64 --user "$(id -u):$(id -g)" --network none --cap-drop ALL --security-opt no-new-privileges --read-only \
  --pids-limit 256 --tmpfs /tmp:rw,nosuid,nodev,mode=1777,size=256m --mount "type=bind,src=$XDG_RUNTIME_DIR,dst=/runtime" \
  -e XDG_RUNTIME_DIR=/runtime -e HOME=/tmp -e XDG_CONFIG_HOME=/tmp/config -e LIBGL_ALWAYS_SOFTWARE=1 -e NIRI_DISABLE_SYSTEM_MANAGER_NOTIFY=1 \
  "$REFSHELF_NIRI_IMAGE" /bin/bash -ec '
    niri --version
    mkdir -m 700 /tmp/config
    printf "xwayland-satellite {\n  off\n}\nhotkey-overlay {\n  skip-at-startup\n}\n" >/tmp/config.kdl
    niri validate -c /tmp/config.kdl
    exec dbus-run-session -- xvfb-run -a -s "-screen 0 1400x900x24" niri -c /tmp/config.kdl
  ')"
[[ "$cid" =~ ^[0-9a-f]{64}$ ]]
export REFSHELF_NIRI_CONTAINER="$cid"
for ((i=0;i<200;i++)); do
  [[ "$(/usr/bin/docker inspect --format '{{.State.Running}}' "$cid")" == true ]] || { echo 'Niri container exited before readiness' >&2; exit 1; }
  sockets=("$XDG_RUNTIME_DIR"/wayland-[0-9]*)
  wayland=()
  for f in "${sockets[@]}"; do [[ -S "$f" ]] && wayland+=("$f"); done
  ipc=("$XDG_RUNTIME_DIR"/niri.*.sock)
  if (( ${#wayland[@]}==1 && ${#ipc[@]}==1 )) && [[ -S "${ipc[0]}" ]]; then break; fi
  sleep .1
done
(( ${#wayland[@]}==1 && ${#ipc[@]}==1 ))
[[ "$(stat -c %u "${wayland[0]}")" == "$(id -u)" && "$(stat -c %u "${ipc[0]}")" == "$(id -u)" ]]
export WAYLAND_DISPLAY="$(basename "${wayland[0]}")" NIRI_SOCKET="${ipc[0]}"
[[ "$WAYLAND_DISPLAY" =~ ^wayland-[0-9]+$ ]]
[[ "$(basename "$NIRI_SOCKET")" =~ ^niri\.wayland-[0-9]+\.[0-9]+\.sock$ ]]
# Query the actual compositor via its own IPC; no launch-only claim.
/usr/bin/docker exec -e "NIRI_SOCKET=/runtime/$(basename "$NIRI_SOCKET")" "$cid" niri msg --json outputs >"$run/niri-outputs.json"
cat "$run/niri-outputs.json"
env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=3s 10s weston-info >"$run/weston-info.log"
grep -q "interface: 'wl_compositor'" "$run/weston-info.log"
grep -q "interface: 'wl_seat'" "$run/weston-info.log"
case "${REFSHELF_NIRI_EXCHANGE-}" in
  clipboard)
    grep -q "interface: 'zwlr_data_control_manager_v1'" "$run/weston-info.log"
    grep -q "interface: 'zwp_virtual_keyboard_manager_v1'" "$run/weston-info.log"
    export REFSHELF_WAYLAND_MODE=niri
    env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=5s 240s node "$root/tools/test-linux-wayland-smoke.cjs" "$package"
    ;;
  dnd)
    grep -q "interface: 'zwlr_virtual_pointer_manager_v1'" "$run/weston-info.log"
    export REFSHELF_WAYLAND_MODE=niri
    wayland-scanner client-header "$root/tools/wayland-virtual-pointer-v1.xml" "$run/virtual-pointer-client.h"
    wayland-scanner private-code "$root/tools/wayland-virtual-pointer-v1.xml" "$run/virtual-pointer-protocol.c"
    read -r -a flags <<<"$(pkg-config --cflags --libs wayland-client)"
    cc -std=c11 -Wall -Wextra -Werror -I"$run" "$root/tools/linux-wayland-pointer-fixture.c" "$run/virtual-pointer-protocol.c" -o "$run/pointer-fixture" "${flags[@]}"
    env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=5s 180s node "$root/tools/test-linux-sway-dnd.cjs" "$package"
    ;;
  '')
    env -u DISPLAY -u XAUTHORITY -u WAYLAND_SOCKET timeout --kill-after=5s 120s node "$root/tools/test-linux-niri-smoke.cjs" "$package"
    ;;
esac
