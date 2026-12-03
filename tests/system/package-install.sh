#!/usr/bin/env bash
# Run in a fresh container with /packages and the source digests in /reference.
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
        # Slim images exclude man pages from dpkg's unpack step by default.
        printf '%s\n' 'path-include=/usr/share/man/*' > /etc/dpkg/dpkg.cfg.d/zz-netguard-man
        # Ubuntu's minimal image diverts man to a message about its omitted documentation.
        if [[ $(dpkg-divert --truename /usr/bin/man) == /usr/bin/man.REAL ]]; then
            mv /usr/bin/man /tmp/netguard-man-stub
            dpkg-divert --rename --remove /usr/bin/man
        fi
        apt-get update
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends man-db locales "$package"
        localedef -i ko_KR -f UTF-8 ko_KR.UTF-8
        license_dir=/usr/share/netguard/licenses
        grep -Fx 'Copyright: 2026 Tomori Lab' /usr/share/doc/netguard/copyright
        grep -Fx 'License: GPL-2' /usr/share/doc/netguard/copyright
        rust_doc="$license_dir/rust/rust-copyright"
        [[ -f $rust_doc ]] || rust_doc+=.gz
        zgrep -Fiq 'Permission is hereby granted' "$rust_doc"
        zgrep -Fq 'vendor/rustc-demangle-' "$rust_doc"
        ;;
    rpm)
        test "$(rpm -qp --queryformat '%{NAME}' "$package")" = netguard
        test "$(rpm -qp --queryformat '%{VERSION}' "$package")" = "$version"
        test "$(rpm -qp --queryformat '%{ARCH}' "$package")" = "$(rpm --eval '%{_arch}')"
        # The base image keeps only C.utf8 files when rpm unpacks localized documentation.
        printf '%s\n' '%_install_langs all' > /etc/rpm/macros.netguard-man-test
        dnf install -y --setopt=install_weak_deps=False --setopt=tsflags= man-db glibc-langpack-ko util-linux "$package"
        license_dir=/usr/share/licenses/netguard
        rpm -q --licensefiles netguard | grep -Fx "$license_dir/NOTICE"
        rpm -q --licensefiles netguard | grep -Fx "$license_dir/LICENSE"
        grep -Fq 'The Rust Standard Library' "$license_dir/rust/COPYRIGHT-library.html"
        gzip -t "$license_dir/rust/COPYRIGHT.html.gz"
        grep -Fq 'rustc-demangle v' "$license_dir/rust/cargo-vendor.txt"
        crate_licenses=("$license_dir"/rust/library/vendor/addr2line-*/LICENSE-MIT)
        [[ ${#crate_licenses[@]} -eq 1 ]]
        grep -Fiq 'Permission is hereby granted' "${crate_licenses[0]}"
        grep -Fiq 'Permission is hereby granted' "$license_dir/rust/licenses/MIT.txt"
        grep -Fq 'Apache License' "$license_dir/rust/licenses/Apache-2.0.txt"
        ;;
    *) exit 2 ;;
esac

# Resolve each translation by command name, build its whatis index, and render the installed page.
mandb -q
check_manual() {
    local language=$1 directory=$2 summary_word=$3
    local pages=("$directory"/netguard.1.*)
    [[ ${#pages[@]} == 1 ]]
    test "$(LC_ALL="$language" man -w 1 netguard)" = "${pages[0]}"
    LC_ALL="$language" whatis -s 1 netguard > /tmp/netguard-whatis
    grep -F "$summary_word" /tmp/netguard-whatis
    LC_ALL="$language" MANWIDTH=100 MANPAGER=cat man 1 netguard > /tmp/netguard-man
    grep -Fq "$summary_word" /tmp/netguard-man
}
check_manual C.UTF-8 /usr/share/man/man1 container
check_manual ko_KR.UTF-8 /usr/share/man/ko/man1 컨테이너
LANGUAGE=ko check_manual C.UTF-8 /usr/share/man/ko/man1 컨테이너

(cd "$license_dir" && sha256sum -c /reference/licenses.sha256)
grep -Fx 'Copyright 2026 Tomori Lab' "$license_dir/NOTICE"
grep -Fq 'commit-hash:' "$license_dir/rust/provenance.txt"
grep -Fq 'libstd-' "$license_dir/rust/provenance.txt"

test "$(command -v netguard)" = /usr/bin/netguard
test "$(netguard --version)" = "netguard $version"
command -v nft
netguard service stop netns example --help | grep -Fq 'rules in place'
# These install-test containers have no running system manager.
if netguard service list --json; then
    echo 'Unexpected service inventory without a system manager' >&2
    exit 1
fi
units=/usr/lib/systemd/system
(cd "$units" && sha256sum -c /reference/systemd.sha256)
for example in native/netguard-native-guard.service native/netguard-native-app.service rootless-workload/enter-guard.py; do
    test -f "/usr/share/netguard/examples/systemd/$example"
done
test ! -e "$units/netguard-native-guard.service"
test ! -e "$units/netguard-native-app.service"
test "$(stat -c '%u:%g:%a' /etc/netguard/instances)" = 0:0:755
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
manuals=(/usr/share/man/{,ko/}man1/netguard.1*)
[[ ${#manuals[@]} == 0 ]]
test ! -e "$units/netguard@.service"
test ! -e "$units/netguard-compose@.service"
test "$(sha256sum "$policy")" = "$checksum"
printf 'PASS %s %s on %s: install, named policy, removal and policy preservation\n' "$format" "$version" "$(uname -m)"
