#!/usr/bin/env bash
set -euo pipefail
root=$(realpath "$(dirname "$0")/../..")
native="$root/deploy/systemd/native"
binary=$(realpath "${1:-$root/target/release/netguard}")
cd "$root/deploy/apparmor/native"
[[ $(id -u) == 0 && -x $binary ]]
grep -qx Y /sys/module/apparmor/parameters/enabled
loaded=/sys/kernel/security/apparmor/profiles
guard=netguard-native-guard.service
app=netguard-native-app.service
units=/run/systemd/system
runtime=/opt/netguard-native-demo
for name in netguard-native-guard netguard-native-echo; do
    if grep -q "^$name (" "$loaded"; then echo "Profile $name already loaded" >&2; exit 1; fi
done
for unit in "$guard" "$app"; do
    [[ $(systemctl show "$unit" -p LoadState --value) == not-found ]]
    [[ ! -e $units/$unit && ! -e $units/$unit.d ]]
done
mkdir -m 755 "$runtime"
profiles="$runtime/profiles"
mkdir -m 755 "$profiles"
active_profiles=()
cleanup() {
    systemctl stop "$app" "$guard" >/dev/null 2>&1 || true
    systemctl reset-failed "$app" "$guard" >/dev/null 2>&1 || true
    for unit in "$app" "$guard"; do
        rm -f -- "$units/$unit" "$units/$unit.d/apparmor.conf"
        rmdir "$units/$unit.d" 2>/dev/null || true
    done
    systemctl daemon-reload
    for name in "${active_profiles[@]}"; do apparmor_parser -R "$profiles/$name"; done
    rm -f -- "$runtime"/{echo-service.py,group.policy,netguard,read-probe}
    rm -f -- "$profiles/netguard-native-guard" "$profiles/netguard-native-echo"
    rmdir "$profiles" "$runtime"
}
trap cleanup EXIT
for role in guard echo; do
    name="netguard-native-$role"
    "$binary" generate apparmor "$role" "$name" "$runtime" > "$profiles/$name"
    apparmor_parser -aT "$profiles/$name"
    active_profiles+=("$name")
    grep -Fx "$name (enforce)" "$loaded"
done
for unit in "$guard" "$app"; do
    install -m644 "$native/$unit" "$units"
    mkdir "$units/$unit.d"
done
install -m644 app.conf "$units/$app.d/apparmor.conf"
install -m644 guard.conf "$units/$guard.d/apparmor.conf"
install -m755 "$binary" "$runtime/netguard"
install -m644 "$native/group.policy" "$runtime/group.policy"
printf 'harmless fixture\n' > "$runtime/read-probe"
chmod 644 "$runtime/read-probe"
# The workload attempts one harmless open and then serves its normal echo response.
cat > "$runtime/echo-service.py" <<'PY'
try:
    with open("/opt/netguard-native-demo/read-probe", "rb") as probe:
        probe.read(1)
except PermissionError:
    print("AppArmor read probe denied", flush=True)
else:
    raise RuntimeError("AppArmor read probe unexpectedly succeeded")
PY
cat "$native/echo-service.py" >> "$runtime/echo-service.py"
chmod 644 "$runtime/echo-service.py"
runuser -u nobody -- cat "$runtime/read-probe" >/dev/null
systemctl daemon-reload
systemctl start "$app"
guard_pid=$(systemctl show "$guard" --value -p MainPID)
app_pid=$(systemctl show "$app" --value -p MainPID)
grep -Fx 'netguard-native-guard (enforce)' "/proc/$guard_pid/attr/apparmor/current"
app_label=$(cat "/proc/$app_pid/attr/apparmor/current")
# AppArmor can stack the DynamicUser transition with its initial unconfined label.
case "$app_label" in
    'netguard-native-echo (enforce)'|'netguard-native-echo//&unconfined (enforce)') printf '%s\n' "$app_label" ;;
    *) printf 'Unexpected workload AppArmor label: %s\n' "$app_label" >&2; exit 1 ;;
esac
[[ $(stat -Lc %i "/proc/$guard_pid/ns/net") == "$(stat -Lc %i "/proc/$app_pid/ns/net")" ]]
[[ $(stat -Lc %i "/proc/$guard_pid/ns/net") != "$(stat -Lc %i /proc/1/ns/net)" ]]
nsenter -t "$app_pid" -n "$binary" status "$runtime/group.policy"
nsenter -t "$app_pid" -n python3 - <<'PY'
import socket
import time
for attempt in range(50):
    try:
        with socket.create_connection(("127.0.0.1", 18080), .4) as connection:
            assert connection.recv(16) == b"ready"
    except ConnectionRefusedError:
        if attempt == 49:
            raise
        time.sleep(.05)
    else:
        break
PY
journalctl --sync
journalctl -u "$app" "_PID=$app_pid" --no-pager | grep -F "AppArmor read probe denied"
# An unconfined process with the app's filesystem identity must read the same file
# through the app's mount namespace, so the app's denial comes from its profile.
app_uid=$(awk '/^Uid:/ { print $5 }' "/proc/$app_pid/status")
app_gid=$(awk '/^Gid:/ { print $5 }' "/proc/$app_pid/status")
control=(nsenter --target "$app_pid" --mount --setuid "$app_uid" --setgid "$app_gid" --)
control_label=$("${control[@]}" cat /proc/self/attr/apparmor/current)
[[ $control_label == unconfined ]]
"${control[@]}" cat "$runtime/read-probe" | grep -Fx 'harmless fixture'
printf 'PASS kernel-controlled guard and unprivileged enforcing app label, READY-gated shared namespace, working echo and profile-denied world-readable fixture\n'
