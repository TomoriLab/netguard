#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?usage: tests/system/netns.sh path/to/netguard}")
cd "$(dirname "$(realpath "$0")")/../.."

# Only this newly created namespace and its private peer receive rules or packets.
exec unshare -n bash -euo pipefail -s -- "$binary" <<'LAB'
binary=$1
temporary=$(mktemp -d)
pids=()
cleanup() {
    for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
    wait || true
    rm -rf -- "$temporary"
}
trap cleanup EXIT
expect_failure() {
    if "$@"; then
        echo "Unexpected success: $*" >&2
        return 1
    fi
}
unshare -n sleep 120 &
peer=$!
pids+=("$peer")
for attempt in {1..100}; do
    [[ -e /proc/$peer/ns/net && $(readlink /proc/$peer/ns/net) != $(readlink /proc/self/ns/net) ]] && break
    sleep .02
done
[[ $(readlink /proc/$peer/ns/net) != $(readlink /proc/self/ns/net) ]]
ip link add local0 type veth peer name remote0
ip link set remote0 netns "$peer"
ip addr add 192.0.2.1/30 dev local0
ip link set local0 up
nsenter -t "$peer" -n ip addr add 192.0.2.2/30 dev remote0
nsenter -t "$peer" -n ip link set remote0 up
ip -6 addr add 2001:db8::1/64 dev local0 nodad
nsenter -t "$peer" -n ip -6 addr add 2001:db8::2/64 dev remote0 nodad

nsenter -t "$peer" -n python3 - "$temporary/peer.ready" <<'PY' &
import selectors
import socket
import sys
from pathlib import Path

events = selectors.DefaultSelector()
for port in (18101, 18102):
    server = socket.socket()
    server.bind(("192.0.2.2", port))
    server.listen()
    events.register(server, selectors.EVENT_READ, "listen")
for family, address in [(socket.AF_INET, "192.0.2.2"), (socket.AF_INET6, "2001:db8::2")]:
    server = socket.socket(family, socket.SOCK_DGRAM)
    server.bind((address, 18553))
    events.register(server, selectors.EVENT_READ, "udp")

Path(sys.argv[1]).touch()
while True:
    for event, _ in events.select():
        server = event.fileobj
        if event.data == "listen":
            connection, _ = server.accept()
            events.register(connection, selectors.EVENT_READ, "connection")
        elif event.data == "udp":
            data, address = server.recvfrom(64)
            server.sendto(data, address)
        else:
            data = server.recv(64)
            if data:
                server.sendall(data)
            else:
                events.unregister(server)
                server.close()
PY
pids+=("$!")
wait_ready() {
    for attempt in {1..100}; do [[ -e $1 ]] && return 0; sleep .02; done
    echo "Fixture failed to start: $1" >&2
    return 1
}
wait_ready "$temporary/peer.ready"

probe() {
    python3 - "$1" "$2" <<'PY'
import socket
import sys

port, expected = sys.argv[1:]
try:
    with socket.create_connection(("192.0.2.2", int(port)), .6) as sock:
        sock.sendall(b"probe")
        assert sock.recv(64) == b"probe"
except TimeoutError:
    if expected != "blocked":
        raise
else:
    assert expected == "allowed", "policy allowed a new connection to a blocked destination"
PY
}
probe 18101 allowed
probe 18102 allowed
echo "PASS: baseline TCP services reachable"

nft add table inet sentinel
printf 'input default drop\noutput default drop\noutput allow tcp invalid 90\n' > "$temporary/invalid.policy"
sed 's/18101/18102/g' examples/client.policy > "$temporary/second.policy"
"$binary" check examples/client.policy
expect_failure "$binary" status examples/client.policy
expect_failure nft list table inet netguard

# Recreate the unmarked table installed by the last released compiler for this policy.
install_legacy_client() {
    "$binary" render examples/client.policy |
        sed -e '1c table inet netguard_lab {' -e '/^[[:space:]]*comment "Managed by NetGuard v1"$/d' |
        nft -f -
}
install_legacy_client
nft list table inet netguard_lab > "$temporary/legacy.table"
# An owner table cannot be replaced even if it carries the NetGuard marker.
coproc NFT_OWNER { HOME="$temporary" exec nft -i >"$temporary/owner.log" 2>&1; }
owner_pid=$NFT_OWNER_PID
owner_input=${NFT_OWNER[1]}
pids+=("$owner_pid")
printf '%s\n' 'add table inet netguard { flags owner; comment "Managed by NetGuard v1"; }' >&"$owner_input"
for attempt in {1..100}; do
    nft list table inet netguard >/dev/null 2>&1 && break
    sleep .02
done
if ! nft list table inet netguard | grep -F 'flags owner'; then
    cat "$temporary/owner.log" >&2
    exit 1
fi
if "$binary" apply examples/client.policy 2>"$temporary/transaction.err"; then
    echo 'apply replaced a table owned by another process' >&2
    exit 1
fi
if ! grep -F 'nft transaction failed' "$temporary/transaction.err"; then
    cat "$temporary/transaction.err" >&2
    exit 1
fi
nft list table inet netguard_lab | cmp - "$temporary/legacy.table"
exec {owner_input}>&-
wait "$owner_pid"
unset 'pids[-1]'
expect_failure nft list table inet netguard
echo "PASS: failed replacement of an owner table preserved the legacy table"

"$binary" apply examples/client.policy
"$binary" status examples/client.policy
probe 18101 allowed
probe 18102 blocked
"$binary" check "$temporary/second.policy"
"$binary" status examples/client.policy
expect_failure "$binary" status "$temporary/second.policy"
echo "PASS: check leaves absent and active tables unchanged; status distinguishes requested policies"

python3 - "$binary" "$temporary/second.policy" <<'PY'
import socket
import subprocess
import sys

with socket.create_connection(("192.0.2.2", 18101), 1) as flow:
    for payload in (b"before", b"after"):
        if payload == b"after":
            subprocess.run([sys.argv[1], "apply", sys.argv[2]], check=True)
        flow.sendall(payload)
        assert flow.recv(64) == payload
PY
probe 18101 blocked
probe 18102 allowed
"$binary" status "$temporary/second.policy"
expect_failure "$binary" check "$temporary/invalid.policy"
expect_failure "$binary" apply "$temporary/invalid.policy"
"$binary" status "$temporary/second.policy"
nft list table inet sentinel >/dev/null
echo "PASS: established TCP survived atomic replacement, new TCP obeyed replacement, invalid input preserved policy"

nft flush chain inet netguard output
expect_failure "$binary" status "$temporary/second.policy"
probe 18102 blocked
"$binary" apply "$temporary/second.policy"
"$binary" status "$temporary/second.policy"
probe 18102 allowed
echo "PASS: removed rules caused policy drift, reapply restored traffic"

python3 - "$temporary/web.ready" <<'PY' &
import socket
import sys
from pathlib import Path

with socket.socket() as listener:
    listener.bind(("192.0.2.1", 18103))
    listener.listen()
    Path(sys.argv[1]).touch()
    while True:
        connection, _ = listener.accept()
        with connection:
            connection.sendall(b"ready")
PY
pids+=("$!")
wait_ready "$temporary/web.ready"
"$binary" apply examples/server.policy
"$binary" status examples/server.policy
nsenter -t "$peer" -n python3 -c 'import socket; sock=socket.create_connection(("192.0.2.1",18103),1); assert sock.recv(64)==b"ready"; sock.close()'
probe 18101 blocked
echo "PASS: server accepted inbound TCP and blocked a new outbound connection"

"$binary" apply examples/dns.policy
"$binary" status examples/dns.policy
python3 - <<'PY'
import socket
for family, address in [(socket.AF_INET, "192.0.2.2"), (socket.AF_INET6, "2001:db8::2")]:
    with socket.socket(family, socket.SOCK_DGRAM) as sock:
        sock.settimeout(1)
        sock.sendto(b"probe", (address, 18553))
        assert sock.recv(64) == b"probe"
PY
probe 18101 blocked
nft list table inet sentinel >/dev/null
echo "PASS: IPv4 and IPv6 UDP echo round trips succeeded, unlisted TCP timed out, unrelated nftables table persisted"
printf 'input default drop\noutput default drop\noutput allow tcp ::192.0.2.1 443\n' > "$temporary/ipv6-spelling.policy"
"$binary" apply "$temporary/ipv6-spelling.policy"
"$binary" status "$temporary/ipv6-spelling.policy"
echo "PASS: IPv4-compatible IPv6 rule matched nft's canonical address spelling"
guard_policy="$temporary/guard.policy"
set_guard_policy() {
    cp "$1" "$guard_policy.next"
    mv "$guard_policy.next" "$guard_policy"
}
await_policy() {
    for attempt in {1..80}; do
        if "$binary" status "$1" >/dev/null 2>&1; then return 0; fi
        kill -0 "$guard_pid" || break
        sleep .1
    done
    cat "$temporary/guard.log" >&2
    echo "Guard did not install expected policy" >&2
    return 1
}
expect_failure "$binary" guard "$temporary/invalid.policy"
nft delete table inet netguard
install_legacy_client
set_guard_policy examples/client.policy
"$binary" guard "$guard_policy" >"$temporary/guard.log" 2>&1 &
guard_pid=$!
pids+=("$guard_pid")
await_policy examples/client.policy
nft list table inet netguard >/dev/null
expect_failure nft list table inet netguard_lab
echo "PASS: guard startup migrated the active legacy table"
nft flush chain inet netguard output
await_policy examples/client.policy
probe 18101 allowed
probe 18102 blocked
set_guard_policy "$temporary/invalid.policy"
sleep 3
kill -0 "$guard_pid"
"$binary" status examples/client.policy
probe 18102 blocked
set_guard_policy "$temporary/second.policy"
await_policy "$temporary/second.policy"
probe 18102 allowed
probe 18101 blocked
echo "PASS: guard rejected invalid startup; repaired drift, retained last good policy after invalid edit and reloaded a valid replacement"
# An administrator can replace the table while the guard is already running.
nft -f - <<'NFT'
delete table inet netguard
table inet netguard {
    chain administrator {
        type filter hook output priority 0; policy accept;
        tcp dport 18102 drop
    }
}
NFT
nft list table inet netguard > "$temporary/admin.table"
sleep 3
kill -0 "$guard_pid"
nft list table inet netguard | cmp - "$temporary/admin.table"
probe 18102 blocked
echo "PASS: a running guard preserved a replacement table owned by the administrator"
LAB
