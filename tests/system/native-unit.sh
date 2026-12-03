#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
root=$(realpath "$(dirname "$0")/../..")
binary=$(realpath "${1:-$root/target/release/netguard}")
cd "$root/deploy/systemd/native"
[[ $(id -u) == 0 && -x $binary ]]
runtime=/opt/netguard-native-demo
units=/run/systemd/system
guard=netguard-native-guard.service
app=netguard-native-app.service
for unit in "$app" "$guard"; do
    [[ $(systemctl show "$unit" -p LoadState --value) == not-found ]]
    [[ ! -e $units/$unit && ! -e $units/$unit.d ]]
done
# The fixed demo names are reserved for this run; mkdir refuses concurrent users.
mkdir -m 755 "$runtime"
pids=()
cleanup() {
    systemctl stop "$app" "$guard" >/dev/null 2>&1 || true
    systemctl reset-failed "$app" "$guard" >/dev/null 2>&1 || true
    for unit in "$app" "$guard"; do
        rm -f -- "$units/$unit" "$units/$unit.d/netns.conf"
        rmdir "$units/$unit.d" 2>/dev/null || true
    done
    systemctl daemon-reload
    for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
    wait || true
    if mountpoint -q "$runtime/netns"; then umount "$runtime/netns"; fi
    rm -f -- "$runtime"/{netns,netguard,echo-service.py,group.policy,sandbox-write-probe}
    rmdir "$runtime"
}
trap cleanup EXIT
install -m 755 "$binary" "$runtime/netguard"
install -m 644 echo-service.py group.policy "$runtime"
install -m 644 "$guard" "$app" "$units"
systemctl daemon-reload
systemd-analyze verify "$units/$app" "$units/$guard"
unit_pid() { systemctl show "$1" --value -p MainPID; }
namespace() { stat -Lc %i "/proc/$1/ns/net"; }
expect_failure() { if "$@"; then echo "Unexpected success: $*" >&2; return 1; fi; }
await_stopped() {
    for attempt in {1..100}; do [[ $(unit_pid "$1") == 0 ]] && return 0; sleep .05; done
    echo "Unit still running: $1" >&2
    return 1
}
assert_shared() {
    for attempt in {1..100}; do
        systemctl is-active --quiet "$guard" && systemctl is-active --quiet "$app" && break
        sleep .05
    done
    systemctl is-active --quiet "$app"
    guard_pid=$(unit_pid "$guard")
    app_pid=$(unit_pid "$app")
    [[ $guard_pid -gt 0 && $app_pid -gt 0 ]]
    guard_ns=$(namespace "$guard_pid")
    [[ $guard_ns == "$(namespace "$app_pid")" && $guard_ns != "$(namespace 1)" ]]
    awk '/CapEff:/ {if ($2 !~ /^0+$/) exit 1}' "/proc/$app_pid/status"
    nsenter -t "$app_pid" -n "$runtime/netguard" status "$runtime/group.policy"
    printf 'guard=%s app=%s netns=%s host-netns=%s\n' "$guard_pid" "$app_pid" "$guard_ns" "$(namespace 1)"
}
probe() {
    nsenter -t "$1" -n python3 - "$2" "$3" "$4" <<'PY'
import socket
import sys
import time

address, port, expected = sys.argv[1:]
for attempt in range(20):
    try:
        with socket.create_connection((address, int(port)), .4) as connection:
            assert connection.recv(16) == b"ready"
    except ConnectionRefusedError:
        if expected != "allow" or attempt == 19:
            raise
        time.sleep(.05)
    except TimeoutError:
        assert expected == "drop"
        break
    else:
        assert expected == "allow"
        break
PY
}
echo invalid > "$runtime/group.policy"
expect_failure systemctl start "$app"
[[ $(unit_pid "$app") == 0 ]]
systemctl reset-failed "$guard"
install -m 644 group.policy "$runtime"
systemctl start "$app"
assert_shared
# The privileged guard must not write to its deployed policy directory.
if sandbox_result=$(nsenter -t "$guard_pid" -m touch "$runtime/sandbox-write-probe" 2>&1); then
    echo "Guard wrote to its protected deployment directory" >&2
    exit 1
fi
grep -Fq 'Read-only file system' <<< "$sandbox_result" || {
    echo "$sandbox_result" >&2
    exit 1
}
[[ $(nsenter -t "$guard_pid" -n ip -o link | wc -l) == 1 ]]
probe "$app_pid" 127.0.0.1 18080 allow
printf 'PASS private loopback, shared namespace and invalid-policy startup gate\n'

old_pid=$app_pid
systemctl restart "$guard"
assert_shared
[[ $old_pid != "$app_pid" ]]
probe "$app_pid" 127.0.0.1 18080 allow
systemctl kill --signal=SIGKILL --kill-whom=main "$guard"
await_stopped "$app"
systemctl reset-failed "$guard"
systemctl start "$app"
assert_shared
systemctl stop "$guard"
await_stopped "$app"
echo 'PASS app rejoined after explicit restart and stopped after unexpected guard death and explicit stop'

for role in group peer; do
    unshare -n sleep infinity &
    pid=$!
    pids+=("$pid")
    for attempt in {1..100}; do [[ $(namespace "$pid") != "$(namespace 1)" ]] && break; sleep .02; done
    [[ $(namespace "$pid") != "$(namespace 1)" ]]
done
group_pid=${pids[0]}
peer_pid=${pids[1]}
touch "$runtime/netns"
mount --bind "/proc/$group_pid/ns/net" "$runtime/netns"
# Create both veth ends away from the host's network namespace.
nsenter -t "$group_pid" -n ip link add group0 type veth peer name peer0 netns "$peer_pid"
nsenter -t "$group_pid" -n ip addr add 192.0.2.1/30 dev group0
nsenter -t "$group_pid" -n ip link set group0 up
nsenter -t "$group_pid" -n ip link set lo up
nsenter -t "$peer_pid" -n ip addr add 192.0.2.2/30 dev peer0
nsenter -t "$peer_pid" -n ip link set peer0 up
for unit in "$guard" "$app"; do
    mkdir "$units/$unit.d"
    printf '[Service]\nPrivateNetwork=no\nNetworkNamespacePath=%s/netns\n' "$runtime" > "$units/$unit.d/netns.conf"
done
systemctl daemon-reload
systemctl start "$app"
assert_shared
[[ $guard_ns == "$(namespace "$group_pid")" ]]
probe "$peer_pid" 192.0.2.1 18080 allow
probe "$peer_pid" 192.0.2.1 18081 drop
old_pid=$app_pid
systemctl restart "$guard"
assert_shared
[[ $old_pid != "$app_pid" && $guard_ns == "$(namespace "$group_pid")" ]]
probe "$peer_pid" 192.0.2.1 18080 allow
probe "$peer_pid" 192.0.2.1 18081 drop
echo 'PASS pinned namespace retained through restart; peer reached only allowed listener before and after restart'
