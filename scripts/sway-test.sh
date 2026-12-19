#!/usr/bin/env bash
# Private Sway for pixel tests. Usage: scripts/sway-test.sh command [arg ...]
set -euo pipefail
runtime=$(mktemp -d)
pid=
# shellcheck disable=SC2329 # Invoked by the EXIT trap.
cleanup() {
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || :
        wait "$pid" || :
    fi
    rm -rf -- "$runtime"
}
trap cleanup EXIT
export XDG_RUNTIME_DIR="$runtime"
export XDG_STATE_HOME="$runtime/state"
export XDG_CONFIG_HOME="$runtime/config"
export XDG_DATA_HOME="$runtime/data"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
printf 'output * mode %s\ninput * events disabled\n' "${MOELAND_MODE:-1280x900}" > "$runtime/config.sway"
WLR_BACKENDS=headless,libinput WLR_HEADLESS_OUTPUTS="${MOELAND_OUTPUTS:-1}" \
LIBSEAT_BACKEND=noop WLR_RENDERER=gles2 sway -c "$runtime/config.sway" > "$runtime/sway.log" 2>&1 &
pid=$!
for _ in {1..80}; do
    for socket in "$runtime"/sway-ipc.*.sock; do
        if [[ -S "$socket" && -S "$runtime/wayland-1" ]]; then
            export SWAYSOCK="$socket" WAYLAND_DISPLAY=wayland-1
            dbus-run-session -- "$@"
            exit
        fi
    done
    sleep 0.1
done
cat "$runtime/sway.log" >&2
exit 1
