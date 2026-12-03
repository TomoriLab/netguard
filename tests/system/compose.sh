#!/bin/bash
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
project="netguard-check-$(date +%s)-$$"
if docker info --format '{{json .SecurityOptions}}' | grep -Fq 'name=rootless'; then
    echo "This sidecar requires a rootful Docker daemon. Use the separate host-root enforcer for rootless workloads." >&2
    exit 1
fi
compose=(docker compose --project-name "$project" -f compose.yaml)
start_flags=(--build)
if [[ ${NETGUARD_PREBUILT:-0} == 1 ]]; then
    compose+=(-f compose.release.yaml)
    start_flags=(--no-build --pull never)
fi
export NETGUARD_POLICY_DIR
NETGUARD_POLICY_DIR=$(mktemp -d)
cp demo/client.policy "$NETGUARD_POLICY_DIR/"
chmod 755 "$NETGUARD_POLICY_DIR"
cleanup() {
    "${compose[@]}" down --timeout 3 --remove-orphans --rmi local >/dev/null
    rm -f "$NETGUARD_POLICY_DIR/client.policy"
    rmdir "$NETGUARD_POLICY_DIR"
}
trap cleanup EXIT
"${compose[@]}" up "${start_flags[@]}" --wait --wait-timeout 90
upstream=$("${compose[@]}" ps -q upstream)
network=$(docker inspect --format '{{range .NetworkSettings.Networks}}{{.NetworkID}}{{end}}' "$upstream")
fixture_image=$(docker inspect --format '{{.Config.Image}}' "$upstream")
docker run --rm --network "$network" --cap-drop ALL --read-only --user 65534:65534 "$fixture_image" sh -ec '
        test "$(wget -T 2 -qO- http://192.0.2.2:8080/)" = ready
        test "$(wget -T 2 -qO- http://192.0.2.2:8081/)" = ready'
echo "PASS both remote HTTP ports reachable from an unfiltered peer"
probe() {
    "${compose[@]}" exec -T guard netguard status /etc/netguard/client.policy
    "${compose[@]}" exec -T app sh -eu -c '
        test "$(wget -T 2 -qO- http://192.0.2.2:8080/)" = ready
        if result=$(wget -T 2 -O /dev/null http://192.0.2.2:8081/ 2>&1); then
            echo "unexpected access to denied port" >&2
            exit 1
        fi
        case "$result" in *timed\ out*) ;; *) echo "$result" >&2; exit 1;; esac'
}
old_app=$("${compose[@]}" ps -q app)
old_guard=$("${compose[@]}" ps -q guard)
test "$("${compose[@]}" exec -T guard readlink /proc/self/ns/net)" = "$("${compose[@]}" exec -T app readlink /proc/self/ns/net)"
probe
echo "PASS initial namespace, allowed HTTP, denied HTTP"

# Stop the workload before replacing its namespace owner.
"${compose[@]}" stop --timeout 3 app
"${compose[@]}" up -d --wait --wait-timeout 90 --force-recreate guard app
test "$old_app" != "$("${compose[@]}" ps -q app)"
test "$old_guard" != "$("${compose[@]}" ps -q guard)"
test "$("${compose[@]}" exec -T guard readlink /proc/self/ns/net)" = "$("${compose[@]}" exec -T app readlink /proc/self/ns/net)"
probe
echo "PASS coordinated replacement, shared namespace and unchanged packet decisions"

# Exercise the cold-start dependency gate using an invalid policy.
"${compose[@]}" down --timeout 3
printf '%s\n' 'invalid policy' > "$NETGUARD_POLICY_DIR/client.policy"
if "${compose[@]}" up --wait --wait-timeout 25; then
    echo "invalid policy unexpectedly admitted a workload" >&2
    exit 1
fi
guard_id=$("${compose[@]}" ps -aq guard)
app_id=$("${compose[@]}" ps -aq app)
test -n "$guard_id"
test "$(docker inspect --format '{{.State.ExitCode}}' "$guard_id")" != 0
test -n "$app_id"
test "$(docker inspect --format '{{.State.Status}}' "$app_id")" = created
echo "PASS invalid policy stopped guard and held workload before startup"
