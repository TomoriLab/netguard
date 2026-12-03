#!/usr/bin/env bash
# Run inside a fresh distribution container with the package mounted in /packages.
set -euo pipefail
format=${1:?expected deb or rpm}
version=${2:?expected NetGuard version}
shopt -s nullglob
packages=(/packages/*."$format")
[[ ${#packages[@]} == 1 ]]
package=${packages[0]}

case "$format" in
    deb)
        test "$(dpkg-deb -f "$package" Package)" = netguard
        deb_version=$(dpkg-deb -f "$package" Version)
        upstream=${deb_version#*:}
        test "${upstream%-*}" = "$version"
        test "$(dpkg-deb -f "$package" Architecture)" = "$(dpkg --print-architecture)"
        apt-get update
        apt-get install -y --no-install-recommends "$package"
        ;;
    rpm)
        test "$(rpm -qp --queryformat '%{NAME}' "$package")" = netguard
        test "$(rpm -qp --queryformat '%{VERSION}' "$package")" = "$version"
        test "$(rpm -qp --queryformat '%{ARCH}' "$package")" = "$(rpm --eval '%{_arch}')"
        dnf install -y --setopt=install_weak_deps=False "$package"
        ;;
    *) exit 2 ;;
esac

test "$(command -v netguard)" = /usr/bin/netguard
test "$(netguard --version)" = "netguard $version"
command -v nft
test "$(stat -c '%u:%g:%a' /etc/netguard)" = 0:0:755
netguard init
netguard generate network --name packaged --egress tcp 192.0.2.1 443
netguard validate @packaged
netguard list --json | grep -F 'packaged.policy'
netguard render @packaged | grep -F '192.0.2.1'
policy=/etc/netguard/packaged.policy
checksum=$(sha256sum "$policy")

if [[ $format == deb ]]; then
    apt-get purge -y netguard
else
    dnf remove -y netguard
fi
test ! -e /usr/bin/netguard
test "$(sha256sum "$policy")" = "$checksum"
printf 'PASS %s %s on %s: install, named policy, removal and policy preservation\n' "$format" "$version" "$(uname -m)"
