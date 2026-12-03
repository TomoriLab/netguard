#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
[[ $EUID == 0 && $(getenforce) == Enforcing ]] || {
    echo 'Run on an enforcing SELinux host as root' >&2
    exit 1
}
docker=(docker --host unix:///run/docker.sock)
options=$("${docker[@]}" info --format '{{json .SecurityOptions}}')
[[ $options == *'"name=selinux"'* && $options != *'"name=rootless"'* ]] || {
    echo 'The rootful Docker daemon must report SELinux enabled' >&2
    exit 1
}
export NETGUARD_SELINUX_POLICY_DIR
NETGUARD_SELINUX_POLICY_DIR=$(mktemp -d)
project="netguard-selinux-$(date +%s)-$$"
compose=("${docker[@]}" compose -p "$project" -f compose.yaml -f compose.release.yaml -f deploy/selinux/compose.selinux.yaml)
cleanup() {
    result=$?
    if (( result )); then "${compose[@]}" logs --no-color >&2 || true; fi
    "${compose[@]}" down --timeout 3
    rm -f -- "$NETGUARD_SELINUX_POLICY_DIR/client.policy" "$NETGUARD_SELINUX_POLICY_DIR/label-probe"
    rmdir -- "$NETGUARD_SELINUX_POLICY_DIR"
}
trap cleanup EXIT
install -m 0644 demo/client.policy "$NETGUARD_SELINUX_POLICY_DIR/client.policy"
printf '%s\n' probe > "$NETGUARD_SELINUX_POLICY_DIR/label-probe"
chmod 0444 "$NETGUARD_SELINUX_POLICY_DIR/label-probe"
"${compose[@]}" up --no-build --pull never --wait --wait-timeout 90
"${compose[@]}" exec -T guard netguard lsm-status --selinux netguard_guard_t
"${compose[@]}" exec -T guard netguard status /etc/netguard/client.policy
if "${compose[@]}" exec -T -e NETGUARD_REQUIRE_SELINUX_TYPE=container_t guard netguard check /etc/netguard/client.policy; then
    echo 'A live command accepted an unexpected guard type' >&2
    exit 1
fi

# The same process and pathname must change from readable to denied after only the type changes.
test "$("${compose[@]}" exec -T guard cat /etc/netguard/label-probe)" = probe
chcon -t shadow_t "$NETGUARD_SELINUX_POLICY_DIR/label-probe"
if output=$("${compose[@]}" exec -T guard cat /etc/netguard/label-probe 2>&1); then
    echo 'Unexpected read of an isolated shadow_t fixture' >&2
    exit 1
fi
[[ $output == *'Permission denied'* ]] || { echo "$output" >&2; exit 1; }

for service in app upstream; do
    label=$("${docker[@]}" inspect --format '{{.ProcessLabel}}' "$("${compose[@]}" ps -q "$service")")
    [[ $label == *:container_t:s0:c* ]] || { echo "$service: unexpected label $label" >&2; exit 1; }
done

upstream=$("${compose[@]}" ps -q upstream)
network=$("${docker[@]}" inspect --format '{{range .NetworkSettings.Networks}}{{.NetworkID}}{{end}}' "$upstream")
fixture_image=$("${docker[@]}" inspect --format '{{.Config.Image}}' "$upstream")
"${docker[@]}" run --rm --network "$network" --cap-drop ALL --read-only --user 65534:65534 "$fixture_image" sh -ec '
    for port in 8080 8081; do test "$(wget -T 2 -qO- http://192.0.2.2:$port/)" = ready; done'
"${compose[@]}" exec -T app sh -eu -c '
    test "$(wget -T 2 -qO- http://192.0.2.2:8080/)" = ready
    if msg=$(wget -T 2 -O /dev/null http://192.0.2.2:8081/ 2>&1); then exit 1; fi
    case "$msg" in *timed\ out*) ;; *) echo "$msg" >&2; exit 1;; esac'
echo 'PASS enforcing guard, denied SELinux read, live nftables status and allowed/blocked workload HTTP'
