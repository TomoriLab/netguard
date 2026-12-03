#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
project="netguard-mac-$(date +%s)-$$"
here=deploy/apparmor/compose
docker=(docker --host unix:///run/docker.sock)
options=$("${docker[@]}" info --format '{{json .SecurityOptions}}')
case "$options" in *'"name=apparmor"'*) ;; *) echo 'Daemon does not report AppArmor' >&2; exit 1;; esac
case "$options" in *'"name=rootless"'*) echo 'Sidecar requires a rootful daemon' >&2; exit 1;; esac
compose=("${docker[@]}" compose -p "$project" -f compose.yaml -f compose.release.yaml -f "$here/compose.apparmor.yaml")
cleanup() {
    result=$?
    if (( result )); then "${compose[@]}" logs --no-color >&2 || true; fi
    "${compose[@]}" down --timeout 3
}
trap cleanup EXIT
"${compose[@]}" up -d --no-build --pull never --wait --wait-timeout 60
"${compose[@]}" exec -T guard netguard lsm-status netguard-compose-guard-v1
for service in app upstream; do
    actual=$("${compose[@]}" exec -T "$service" cat /proc/self/attr/current)
    test "$actual" = "netguard-compose-$service-v1 (enforce)"
done
"${compose[@]}" exec -T app sh -eu -c '
    test "$(wget -T 2 -qO- http://192.0.2.2:8080/)" = ready
    if msg=$(wget -O /dev/null -T 2 http://192.0.2.2:8081/ 2>&1); then exit 1; fi
    case "$msg" in *timed\ out*) ;; *) echo "$msg" >&2; exit 1;; esac
    if msg=$(cat /etc/hostname 2>&1); then exit 1; fi
    case "$msg" in *Permission\ denied*) ;; *) echo "$msg" >&2; exit 1;; esac'
echo 'PASS three enforcing labels, allowed HTTP, denied HTTP and denied app file read'
