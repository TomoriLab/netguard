#!/usr/bin/env bash
set -euo pipefail
[[ $(id -u) == 0 ]] || { echo "Run the verification as host root" >&2; exit 1; }
account=${1:?usage: tests/system/rootless-workload.sh ROOTLESS_USER TRUSTED_BINARY RUNTIME_IMAGE}
uid=$(id -u "$account")
binary=$(realpath "${2:?pass a trusted Linux NetGuard release binary}")
root=$(realpath "$(dirname "$0")/../..")
cd "$root/deploy/systemd/rootless-workload"
runtime_image=${3:?pass an available Linux runtime image}
[[ $uid != 0 && -x $binary && -S /run/user/$uid/docker.sock ]]
as_client() {
    runuser -u "$account" -- env -u DOCKER_CONTEXT XDG_RUNTIME_DIR="/run/user/$uid" \
        DOCKER_HOST="unix:///run/user/$uid/docker.sock" docker "$@"
}
as_client info --format '{{json .SecurityOptions}}' | grep -F 'name=rootless'
project="netguard-broker-$$"
compose() { as_client compose -p "$project" -f "$PWD/compose.yaml" "$@"; }
[[ -z $(as_client ps -aq --filter "label=com.docker.compose.project=$project") ]]
[[ -z $(as_client network ls -q --filter "label=com.docker.compose.project=$project") ]]
# Use a trusted parent even on CI images that make /opt world-writable.
stage=$(mktemp -d /var/lib/netguard-rootless-test.XXXXXXXX)
guard_pid=
stop_guard() {
    if [[ -n $guard_pid ]]; then
        kill "$guard_pid" 2>/dev/null || true
        wait "$guard_pid" 2>/dev/null || true
        guard_pid=
    fi
}
cleanup() {
    set +e
    compose --profile protected down --remove-orphans >/dev/null
    stop_guard
    rm -f -- "$stage/"{guard.log,netguard,group.policy,enter-guard.py}
    rmdir -- "$stage"
}
trap cleanup EXIT
install -m755 "$binary" "$stage/netguard"
install -m644 enter-guard.py "$stage/enter-guard.py"
# The rootless container is given the test binary read-only. The host independently enforces the policy.
set +e
refusal=$(as_client run --rm --network none --cap-drop ALL --cap-add NET_ADMIN \
    --user 0:0 --entrypoint /test/netguard \
    --mount "type=bind,src=$binary,dst=/test/netguard,readonly" \
    --mount "type=bind,src=$root/examples/client.policy,dst=/test/client.policy,readonly" \
    "$runtime_image" guard /test/client.policy 2>&1)
denied_status=$?
set -e
[[ $denied_status -ne 0 ]] && grep -F 'require host root' <<< "$refusal" || { echo "$refusal" >&2; exit 1; }
echo 'PASS direct rootless guard rejected with container UID 0 and NET_ADMIN'

anchor_pid() { as_client inspect -f '{{.State.Pid}}' "$(compose ps -q anchor)"; }
probe() { compose exec -T "$1" wget -T 2 -qO- "http://$upstream:$2/"; }
cycle() {
    local pid ready=no
    pid=$(anchor_pid)
    [[ $pid =~ ^[1-9][0-9]*$ ]]
    [[ -z $(compose --profile protected ps -aq app) ]]
    [[ $(probe anchor 8080) == ready && $(probe anchor 8081) == ready ]]
    local entry=(python3 "$stage/enter-guard.py" --uid "$uid" --pid "$pid"
                 --binary "$stage/netguard" --policy "$stage/group.policy")
    local diagnostic
    if diagnostic=$(NETGUARD_REQUIRE_SELINUX_TYPE='invalid type' "${entry[@]}" --action check 2>&1); then
        echo "Host guard ignored the required SELinux type" >&2
        return 1
    fi
    grep -F 'invalid SELinux type name' <<< "$diagnostic" || { echo "$diagnostic" >&2; return 1; }
    "${entry[@]}" --action guard >"$stage/guard.log" 2>&1 &
    guard_pid=$!
    for attempt in {1..100}; do
        kill -0 "$guard_pid" 2>/dev/null || break
        if grep -Fq 'NetGuard ready:' "$stage/guard.log" && "${entry[@]}" --action status; then
            ready=yes
            break
        fi
        sleep .05
    done
    [[ $ready == yes ]] || { cat "$stage/guard.log" >&2; return 1; }
    [[ $(anchor_pid) == "$pid" ]]
    compose --profile protected up --no-deps -d app
    local worker
    worker=$(as_client inspect -f '{{.State.Pid}}' "$(compose --profile protected ps -q app)")
    [[ $worker =~ ^[1-9][0-9]*$ ]]
    local guard_ns
    guard_ns=$(readlink "/proc/$guard_pid/ns/net")
    [[ $guard_ns == "$(readlink "/proc/$worker/ns/net")" && $guard_ns == "$(readlink "/proc/$pid/ns/net")" ]]
    [[ $guard_ns != "$(readlink /proc/1/ns/net)" && $(probe app 8080) == ready ]]
    local rejection
    if rejection=$(probe app 8081 2>&1); then
        echo "Unexpected response from blocked port" >&2
        return 1
    fi
    grep -Fi 'timed out' <<< "$rejection"
    # Verify the blocked endpoint is still live while the rule is active.
    [[ $(compose exec -T upstream wget -T 2 -qO- http://127.0.0.1:8081/) == ready ]]
    echo "PASS anchor $pid, host guard $guard_pid and worker $worker share $guard_ns; 8080 allowed, live 8081 blocked"
}
compose up -d --wait anchor upstream
upstream=$(as_client inspect --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$(compose ps -q upstream)")
echo "Fixture address $upstream"
"$stage/netguard" generate network --egress tcp "$upstream" 8080 > "$stage/group.policy"
chmod 644 "$stage/group.policy"
cycle
old_pid=$(anchor_pid)
compose --profile protected rm -sf app
stop_guard
compose up --force-recreate --no-deps -d --wait anchor
[[ $(anchor_pid) != "$old_pid" ]]
cycle
echo 'PASS anchor replacement with workload stop, fresh guard readiness and new workload'
