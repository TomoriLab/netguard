#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?usage: tests/system/apparmor-policy.sh path/to/netguard}")
cd "$(dirname "$(realpath "$0")")/../.."
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

"$binary" generate apparmor guard netguard-ci-guard "/opt/ci deployment" \
    --policy /etc/netguard/edge.policy -o "$stage/guard"
"$binary" generate apparmor echo netguard-ci-echo "/opt/ci deployment" -o "$stage/echo"
"$binary" generate apparmor app netguard-ci-client /usr/bin/client \
    --read /etc/client.conf --write /run/client.pid --tcp4 --tcp6 --udp4 --udp6 -o "$stage/app"

# Compile against a known ABI even when the host has no active AppArmor kernel.
for profile in "$stage/guard" "$stage/echo" "$stage/app" deploy/apparmor/compose/profiles; do
    compiled="$stage/$(basename "$profile").bin"
    apparmor_parser --skip-kernel-load --skip-cache --kernel-features /etc/apparmor.d/abi/4.0 \
        --ofile "$compiled" "$profile"
    test -s "$compiled"
done
echo 'PASS generated guard, echo and app profiles and shipped Compose profiles compile'
