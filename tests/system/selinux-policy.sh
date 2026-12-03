#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?usage: tests/system/selinux-policy.sh path/to/netguard}")
cd "$(dirname "$(realpath "$0")")/../.."
dir=$(mktemp -d)
trap 'rm -rf -- "$dir"' EXIT
"$binary" generate selinux guard -o "$dir/netguard_guard.cil"
cmp deploy/selinux/netguard_guard.cil "$dir/netguard_guard.cil"

# Only the disposable AlmaLinux container's policy store is updated.
image=docker.io/library/almalinux:10.3@sha256:ccf217024b3d5e268cc208d1edb384a1edee6359370cf6ea1ecbc42254e57375
docker run --rm -i "$image" bash -euo pipefail -c '
    cat > /tmp/netguard_guard.cil
    dnf -y -q --setopt=install_weak_deps=False install \
        container-selinux selinux-policy-targeted policycoreutils setools-console
    semodule -s targeted -n -i /tmp/netguard_guard.cil
    files=(/etc/selinux/targeted/policy/policy.*)
    test "${#files[@]}" = 1
    policy=${files[0]}
    for attribute in container_domain mcs_constrained_type; do
        members=$(seinfo -a "$attribute" -x "$policy")
        grep -qw netguard_guard_t <<<"$members"
    done
    permissive=$(seinfo --permissive -- "$policy")
    if grep -qw netguard_guard_t <<<"$permissive"; then
        echo "The guard domain is permissive" >&2
        exit 1
    fi
    for check in "capability net_admin" "netlink_netfilter_socket create"; do
        read -r class permission <<<"$check"
        rules=$(sesearch -A -s netguard_guard_t -t netguard_guard_t -c "$class" -p "$permission" "$policy")
        test -n "$rules"
    done
' < "$dir/netguard_guard.cil"
echo 'PASS generated CIL links to container-selinux and confines the guard with MCS'
