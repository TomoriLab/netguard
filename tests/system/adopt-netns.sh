#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?pass a NetGuard binary}")

# The test owns the mount containing the namespace names and both ends of the veth.
exec unshare --mount --propagation private --net bash -euo pipefail -s -- "$binary" <<'TEST'
mount -t tmpfs -o mode=755 tmpfs /run
install -Dm755 "$1" /run/bin/netguard
binary=/run/bin/netguard
export NETGUARD_POLICY_DIR=/run/policies
mkdir -m755 "$NETGUARD_POLICY_DIR"
"$binary" generate network --egress tcp 192.0.2.1 8080 --name client
ip netns add workload
ip netns attach pid-one 1
ln -s workload /run/netns/alias
ip link add peer0 type veth peer name client0 netns workload
ip addr add 192.0.2.1/30 dev peer0
ip link set peer0 up
ip -n workload addr add 192.0.2.2/30 dev client0
ip -n workload link set client0 up
ip -n workload link set lo up

python3 - <<'PY' &
import selectors
import socket
from pathlib import Path

listeners = selectors.DefaultSelector()
for port in (8080, 8081):
    sock = socket.socket()
    sock.bind(("192.0.2.1", port))
    sock.listen()
    listeners.register(sock, selectors.EVENT_READ)
Path("/run/ready").touch()
while True:
    for event, _ in listeners.select():
        connection, _ = event.fileobj.accept()
        with connection:
            connection.sendall(b"ready")
PY
server=$!
watcher=
notifier=
cleanup() {
    for process in "$server" "$watcher" "$notifier"; do
        if [[ -n $process ]]; then
            kill "$process" 2>/dev/null || true
            wait "$process" 2>/dev/null || true
        fi
    done
}
trap cleanup EXIT
for _ in {1..100}; do [[ -e /run/ready ]] && break; sleep .03; done
test -e /run/ready

probe() {
    ip netns exec workload python3 - "$@" <<'PY'
import socket
import sys

port, expected = sys.argv[1:]
try:
    with socket.create_connection(("192.0.2.1", int(port)), timeout=1) as sock:
        assert sock.recv(5) == b"ready"
except TimeoutError:
    assert expected == "drop", f"port {port} should be reachable"
else:
    assert expected == "accept", f"port {port} should be blocked"
PY
}
refuse() {
    if "$@"; then echo "Unexpected success: $*" >&2; return 1; fi
}
adopt=("$binary" adopt netns workload --policy @client)
target=(ip netns exec workload nft)
nft --handle list ruleset > /run/caller.nft
"${target[@]}" add table inet adopt_sentinel
"${target[@]}" --handle list ruleset > /run/initial.nft
"${target[@]}" --handle list table inet adopt_sentinel > /run/sentinel.nft
probe 8080 accept
probe 8081 accept
refuse runuser -u nobody -- "${adopt[@]}" --apply 2>/run/authority.err
grep -F 'host root' /run/authority.err
refuse unshare --user --map-root-user "${adopt[@]}" --apply 2>/run/authority.err
grep -F 'host root' /run/authority.err
refuse "$binary" adopt netns workload --policy "$NETGUARD_POLICY_DIR/client.policy"
refuse "$binary" adopt netns pid-one --policy @client --check
refuse "$binary" adopt netns alias --policy @client --check
"${adopt[@]}"
"${adopt[@]}" --check
refuse "${adopt[@]}" --status
"${target[@]}" --handle list ruleset | cmp - /run/initial.nft
"${adopt[@]}" --apply
"${adopt[@]}" --status
probe 8080 accept
probe 8081 drop
"${target[@]}" --handle list table inet adopt_sentinel | cmp - /run/sentinel.nft

# Keep the old namespace alive after replacing its name, so its policy can be inspected.
exec {original}</run/netns/workload
old=/proc/$$/fd/$original
ip netns del workload
ip netns add workload
test "$(stat -Lc %d:%i "$old")" != "$(stat -Lc %d:%i /run/netns/workload)"
refuse "${adopt[@]}" --status
nsenter --net="$old" "$binary" status @client
"${adopt[@]}" --apply
"${adopt[@]}" --status
# The foreground guard reports readiness, repairs drift and follows a name to its replacement.
python3 - <<'PY' &
import socket
from pathlib import Path

with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as listener:
    listener.bind("/run/adopt-notify")
    listener.settimeout(10)
    assert b"READY=1" in listener.recv(4096).splitlines()
    Path("/run/guard-ready").touch()
PY
notifier=$!
for _ in {1..100}; do [[ -S /run/adopt-notify ]] && break; sleep .03; done
test -S /run/adopt-notify
NOTIFY_SOCKET=/run/adopt-notify "${adopt[@]}" --guard > /run/guard.log 2>&1 &
watcher=$!
wait_ready() {
    for _ in {1..80}; do
        kill -0 "$watcher" || { cat /run/guard.log >&2; return 1; }
        if "$@" >/dev/null 2>&1; then return 0; fi
        sleep .15
    done
    cat /run/guard.log >&2
    return 1
}
wait_ready test -e /run/guard-ready
wait "$notifier"
notifier=
"${target[@]}" delete table inet netguard
wait_ready "${adopt[@]}" --status
exec {guarded}</run/netns/workload
guarded_namespace=/proc/$$/fd/$guarded
cp "$NETGUARD_POLICY_DIR/client.policy" /run/client.good
printf 'invalid adopted policy\n' > "$NETGUARD_POLICY_DIR/client.policy"
ip netns del workload
ip netns add workload
test "$(stat -Lc %d:%i "$guarded_namespace")" != "$(stat -Lc %d:%i /run/netns/workload)"
# Give the guard two complete polling periods with the invalid policy.
sleep 5
kill -0 "$watcher"
refuse "${target[@]}" list table inet netguard
nsenter --net="$guarded_namespace" "$binary" status /run/client.good
install -m644 /run/client.good "$NETGUARD_POLICY_DIR/client.policy"
wait_ready "${adopt[@]}" --status
kill "$watcher"
wait "$watcher" || [[ $? == 143 ]]
watcher=
nft --handle list ruleset | cmp - /run/caller.nft
echo 'PASS named namespace adoption, preview, traffic and namespace replacement'
TEST
