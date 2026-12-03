#!/bin/bash
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

usage() {
    cat <<'HELP'
Usage: sudo ./demo.sh [--rootless USER | --rootful]

Run the offline NetGuard packet test on a local Linux Docker daemon.
Under sudo, use the invoking user's rootless socket if present. Otherwise use
/run/docker.sock. With rootless workloads the host-root guard enforces policy.

Run only a trusted release. Its scripts, Compose files, policy and host binary
run with administrative authority. Keep the complete extracted directory
unchanged and inaccessible for edits by untrusted users during the demo.
The rootless daemon owner is trusted to administer the demo workload.
HELP
}
fail() { printf 'NetGuard demo: %s\n' "$*" >&2; exit 1; }

mode=auto
account=
case "$#:${1:-}" in
    0:) ;;
    1:--help|1:-h) usage; exit 0 ;;
    1:--rootful) mode=rootful ;;
    2:--rootless) mode=rootless; account=$2 ;;
    *) usage >&2; exit 2 ;;
esac
(( EUID == 0 )) || fail "host root is required. Run sudo ./demo.sh"
read -r map_inside map_outside map_count < /proc/self/uid_map
[[ "$map_inside $map_outside $map_count" == '0 0 4294967295' ]] || fail "root inside a user namespace cannot enforce policy"
cd -- "$(dirname -- "$(realpath -- "$0")")"

if [[ $mode == auto ]]; then
    account=${SUDO_USER:-}
    if [[ -n $account && $account != root ]] && uid=$(id -u -- "$account") && [[ -S /run/user/$uid/docker.sock ]]; then
        mode=rootless
    else
        mode=rootful
    fi
fi
clean_env=(/usr/bin/env -i "PATH=$PATH" LANG=C HOME=/root)
if [[ $mode == rootless ]]; then
    [[ -n $account && $account != -* ]] || fail "specify the rootless Docker account name"
    uid=$(id -u -- "$account") || fail "unknown account: $account"
    (( uid > 0 )) || fail "select a non-root account for --rootless"
    socket=/run/user/$uid/docker.sock
    runuser -u "$account" -- /usr/bin/test -r "$PWD/compose.yaml" ||
        fail "the rootless account must be able to read and traverse the release directory"
    [[ -x bin/netguard ]] || fail 'missing bundled executable bin/netguard'
    runuser -u "$account" -- /usr/bin/test -r "$PWD/bin/netguard" ||
        fail "the rootless account must be able to read the bundled test binary"
    user_home=$(getent passwd "$uid" | cut -d: -f6)
    client=(runuser -u "$account" -- /usr/bin/env -i "PATH=$PATH" LANG=C "HOME=$user_home" "XDG_RUNTIME_DIR=/run/user/$uid" /usr/bin/docker)
else
    socket=/run/docker.sock
    client=("${clean_env[@]}" /usr/bin/docker)
fi
[[ -S $socket ]] || fail "local Docker socket not found: $socket"
client+=(--host "unix://$socket")
options=$("${client[@]}" info --format '{{json .SecurityOptions}}') || fail "cannot reach Docker on $socket"
case "$options:$mode" in
    *'"name=rootless"'*:rootful) fail "selected socket is rootless; use --rootless USER" ;;
    *'"name=rootless"'*:rootless) ;;
    *:rootless) fail "selected user socket does not report a rootless daemon" ;;
esac
version=$(sed -nE 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)"$/\1/p' Cargo.toml)
[[ -n $version && $version != *$'\n'* ]] || fail 'invalid release version in Cargo.toml'
# Read image names from the shipped Compose files using the selected local client.
config=$("${client[@]}" compose -f compose.yaml -f compose.release.yaml config --format json)
images=$(printf '%s' "$config" | /usr/bin/python3 -I -c '
import json, sys
services = json.load(sys.stdin)["services"]
print(services["guard"]["image"])
print(services["app"]["image"])')
mapfile -t tags <<< "$images"
(( ${#tags[@]} == 2 )) || fail 'guard and app image tags are required'
if ! "${client[@]}" image inspect "${tags[@]}" >/dev/null 2>&1; then
    case "$(uname -m)" in
        x86_64) arch=amd64 ;;
        aarch64|arm64) arch=arm64 ;;
        *) fail "no bundled image architecture for $(uname -m)" ;;
    esac
    archive="dist/netguard-images-$version-linux-$arch.tar.gz"
    [[ -f $archive ]] || fail "missing image archive $archive"
    printf 'Loading local images from %s\n' "$archive"
    # Root can open the release archive; the user-scoped client only reads stdin.
    "${client[@]}" load < "$archive"
    "${client[@]}" image inspect "${tags[@]}" >/dev/null || fail 'archive is missing a required tag'
fi
printf 'Testing %s Docker via %s (HTTP 8080 allowed, HTTP 8081 blocked)\n' "$mode" "$socket"
if [[ $mode == rootless ]]; then
    verify=("${clean_env[@]}" "NETGUARD_BUSYBOX_IMAGE=${tags[1]}" /bin/bash
            tests/system/rootless-workload.sh "$account" "$PWD/bin/netguard" "${tags[0]}")
else
    verify=("${clean_env[@]}" "DOCKER_HOST=unix://$socket" NETGUARD_PREBUILT=1
            /bin/bash tests/system/compose.sh)
fi
# Give the verifier and its children one private process group for cancellation.
log=$(mktemp /tmp/netguard-demo.XXXXXXXX)
pid=
cleanup() {
    if [[ -n $pid ]]; then
        kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || :
        wait "$pid" 2>/dev/null || :
    fi
    rm -f -- "$log"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
setsid "${verify[@]}" >"$log" 2>&1 &
pid=$!
if wait "$pid"; then
    pid=
    grep '^PASS' "$log"
else
    result=$?
    pid=
    cat "$log" >&2
    exit "$result"
fi
