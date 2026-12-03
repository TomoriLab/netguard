#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?pass a NetGuard binary and optionally a rootless Docker user}")
cd "$(dirname "$(realpath "$0")")/../.."
export NETGUARD_BUSYBOX_IMAGE=netguard-local/busybox:1.37.0
client=(/usr/bin/docker --host unix:///run/docker.sock)
options=()
if [[ $# == 2 ]]; then
    uid=$(id -u -- "$2")
    test "$uid" != 0
    client=(runuser -u "$2" -- /usr/bin/env "XDG_RUNTIME_DIR=/run/user/$uid"
        /usr/bin/docker --host "unix:///run/user/$uid/docker.sock")
    "${client[@]}" info --format '{{json .SecurityOptions}}' | grep -F 'name=rootless'
    options=(--docker-uid "$uid")
fi
project="ng-adopt-$$"
compose=("${client[@]}" compose --project-name "$project" --file deploy/systemd/rootless-workload/compose.yaml)
test -z "$("${client[@]}" ps -aq --filter "label=com.docker.compose.project=$project")"
temporary=$(mktemp -d /run/netguard-adopt.XXXXXXXX)
export NETGUARD_POLICY_DIR="$temporary/policies"
mkdir -m755 "$NETGUARD_POLICY_DIR"
host_id=
oneoff=
watcher=
cleanup() {
    if [[ -n $watcher ]]; then
        kill "$watcher" 2>/dev/null || true
        wait "$watcher" 2>/dev/null || true
    fi
    if [[ -n $oneoff ]]; then "${client[@]}" rm -f "$oneoff" >/dev/null; fi
    if [[ -n $host_id ]]; then "${client[@]}" rm -f "$host_id" >/dev/null; fi
    "${compose[@]}" down --remove-orphans --timeout 1
    rm -rf -- "$temporary"
}
trap cleanup EXIT
refuse() {
    if "$@"; then echo "Unexpected success: $*" >&2; return 1; fi
}
up() {
    "${compose[@]}" up --detach --wait --wait-timeout 60 --no-build --pull never --scale "anchor=$1" anchor upstream
}
up 1
upstream=$("${compose[@]}" ps -q upstream)
address=$("${client[@]}" inspect --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$upstream")
"$binary" generate network --name client --egress tcp "$address" 8080
policy=(--policy @client "${options[@]}")
adopt_service=("$binary" adopt compose "$project" anchor "${policy[@]}")
host_id=$("${client[@]}" run --detach --network host --pull never "$NETGUARD_BUSYBOX_IMAGE" sleep infinity)
refuse "$binary" adopt container "$host_id" "${policy[@]}" --check
up 2
test "$("${compose[@]}" ps -q anchor | wc -l)" -eq 2
refuse "${adopt_service[@]}" --check
up 1
anchor=$("${compose[@]}" ps -q anchor)
anchor=$("${client[@]}" inspect --format '{{.Id}}' "$anchor")
pid=$("${client[@]}" inspect --format '{{.State.Pid}}' "$anchor")
test "$pid" -gt 1
test "$(readlink "/proc/$pid/ns/net")" != "$(readlink /proc/self/ns/net)"
adopt_id=("$binary" adopt container "$anchor" "${policy[@]}")

target=(nsenter --net="/proc/$pid/ns/net" -- nft)
"${target[@]}" add table inet adopt_sentinel
"${target[@]}" --handle list table inet adopt_sentinel > "$temporary/sentinel"
"${target[@]}" --stateless --handle list ruleset > "$temporary/before"
probe() {
    "${compose[@]}" exec -T anchor wget -T 2 -qO- "http://$address:$1/"
}
test "$(probe 8080)" = ready
test "$(probe 8081)" = ready
"${adopt_id[@]}"
# A long-running maintenance command may use the same Compose project and service.
oneoff=$("${compose[@]}" run --detach --no-deps --pull never anchor sleep infinity)
test "$("${client[@]}" inspect --format '{{index .Config.Labels "com.docker.compose.oneoff"}}' "$oneoff")" = True
"${adopt_service[@]}" --check
refuse "${adopt_id[@]}" --status
"${target[@]}" --stateless --handle list ruleset | cmp - "$temporary/before"
"${adopt_id[@]}" --apply
"${adopt_service[@]}" --status
"${adopt_service[@]}" --apply
"${adopt_id[@]}" --status
refuse "$binary" adopt container "$oneoff" "${policy[@]}" --status
"${client[@]}" rm -f "$oneoff" >/dev/null
oneoff=
test "$(probe 8080)" = ready
refuse probe 8081
test "$("${compose[@]}" exec -T upstream wget -T 2 -qO- http://127.0.0.1:8081/)" = ready
"${target[@]}" --handle list table inet adopt_sentinel | cmp - "$temporary/sentinel"
test "$("${compose[@]}" ps -q anchor)" = "$anchor"
test "$("${compose[@]}" ps -q upstream)" = "$upstream"
test "$("${client[@]}" inspect --format '{{.State.Pid}}' "$anchor")" = "$pid"
# The Compose guard follows the service name when an operator replaces only its container.
"${target[@]}" delete table inet netguard
"${adopt_service[@]}" --guard > "$temporary/guard.log" 2>&1 &
watcher=$!
wait_guard() {
    for _ in {1..80}; do
        kill -0 "$watcher" || { cat "$temporary/guard.log" >&2; return 1; }
        if "${adopt_service[@]}" --status >/dev/null 2>&1; then return 0; fi
        sleep .2
    done
    cat "$temporary/guard.log" >&2
    return 1
}
wait_guard
exec {guarded}<"/proc/$pid/ns/net"
"${compose[@]}" up --detach --wait --wait-timeout 60 --no-deps --no-build --pull never --force-recreate anchor
replacement=$("${compose[@]}" ps -q anchor)
test "$replacement" != "$anchor"
pid=$("${client[@]}" inspect --format '{{.State.Pid}}' "$replacement")
test "$(stat -Lc %d:%i "/proc/$pid/ns/net")" != "$(stat -Lc %d:%i "/proc/$$/fd/$guarded")"
wait_guard
refuse "${adopt_id[@]}" --status
test "$(probe 8080)" = ready
refuse probe 8081
test "$("${compose[@]}" ps -q upstream)" = "$upstream"
nsenter --net="/proc/$$/fd/$guarded" nft --handle list table inet adopt_sentinel | cmp - "$temporary/sentinel"
echo 'PASS live container and Compose policy adoption, traffic, workload identity and replacement'
