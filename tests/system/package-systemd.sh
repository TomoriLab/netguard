#!/usr/bin/env bash
# Boot a disposable distribution with systemd before installing the package under test.
set -euo pipefail
format=${1:?pass deb or rpm}
base=${2:?pass the distribution image}
package_dir=${3:?pass the directory containing one package}
[[ $format == deb || $format == rpm ]]
shopt -s nullglob
packages=("$package_dir"/*."$format")
[[ ${#packages[@]} == 1 ]]
image="netguard-systemd-ci:$$-$RANDOM"
guest=
cleanup() {
    result=$?
    if [[ -n $guest ]]; then
        if (( result )); then
            docker logs --tail 100 "$guest" >&2 || true
            docker exec "$guest" systemctl is-system-running >&2 || true
            docker exec "$guest" journalctl -b -u 'netguard@*' -n 75 --no-pager >&2 || true
        fi
        docker rm -f "$guest" >/dev/null
    fi
    docker image rm "$image" >/dev/null 2>&1 || true
}
trap cleanup EXIT

# Install runtime dependencies during the build so the booted guest needs no network.
docker build --tag "$image" --build-arg "BASE=$base" --build-arg "FORMAT=$format" - <<'DOCKERFILE'
ARG BASE=scratch
FROM ${BASE}
ARG FORMAT
RUN if [ "$FORMAT" = deb ]; then \
        apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends systemd-sysv iproute2 nftables \
        && rm -f /usr/sbin/policy-rc.d; \
    else \
        dnf install -y --setopt=install_weak_deps=False systemd iproute nftables; \
    fi
DOCKERFILE
# The guest needs its own mount and network namespaces for "ip netns" and the guard.
guest=$(docker run -d --privileged --cgroupns=private --network=none \
    --tmpfs /run --tmpfs /tmp -e container=docker "$image" /sbin/init)
# Docker accepts exec requests before the system manager's bus is available.
timeout 90 docker exec "$guest" sh -c '
    while :; do
        case $(systemctl is-system-running 2>/dev/null) in
            running|degraded) exit 0 ;;
        esac
        sleep 1
    done
'
docker cp "${packages[0]}" "$guest:/var/tmp/netguard.$format"
docker exec -i "$guest" bash -euo pipefail -s -- "$format" <<'GUEST'
format=$1
export LC_ALL=C
install_package() {
    if [[ $format == deb ]]; then dpkg -i /var/tmp/netguard.deb; else rpm -U --replacepkgs /var/tmp/netguard.rpm; fi
}
refuse_start() {
    if systemctl start "$unit"; then
        echo "Unexpected success starting $unit" >&2
        exit 1
    fi
    case "$(systemctl show "$unit" -p ActiveState --value)" in
        failed) systemctl reset-failed "$unit" ;;
        inactive) : ;;
        *) return 1 ;;
    esac
}

# A local unit with the same template name can already be enabled before install.
local_unit=netguard@admin.service
cat > "/etc/systemd/system/$local_unit" <<'UNIT'
[Service]
ExecStart=/usr/bin/sleep infinity
[Install]
WantedBy=multi-user.target
UNIT
systemctl enable "$local_unit"
local_link="/etc/systemd/system/multi-user.target.wants/$local_unit"
test -L "$local_link"

install_package
# A profile's base name may itself end in .policy.
name=packaged.policy
unit="netguard@$name.service"
compose="netguard-compose@$name.service"
for service in "$unit" "$compose"; do
    systemctl cat "$service" >/dev/null
    test "$(systemctl show "$service" -p LoadState --value)" = loaded
    test "$(systemctl show "$service" -p ActiveState --value)" = inactive
    test "$(systemctl is-enabled "$service" || true)" = disabled
done
test "$(systemctl show "$unit" -p FragmentPath --value)" = /usr/lib/systemd/system/netguard@.service
test "$(systemctl show "$compose" -p FragmentPath --value)" = /usr/lib/systemd/system/netguard-compose@.service
test -z "$(systemctl list-units --state=active --no-legend 'netguard*.service')"
test "$(find /etc/systemd/system -type l -name 'netguard*.service' -print)" = "$local_link"
systemctl is-enabled --quiet "$local_unit"
test ! -e /etc/netguard/starter.policy
netguard generate network --name "$name.policy" --egress tcp 192.0.2.1 443
policy="/etc/netguard/$name.policy"
baseline=$(nft --stateless list ruleset)
refuse_start
# A valid nsfs mount can still refer to PID 1's namespace.
ip netns attach "$name" 1
test "/run/netns/$name" -ef /proc/1/ns/net
refuse_start
test "$(nft --stateless list ruleset)" = "$baseline"
ip netns del "$name"

ip netns add "$name"
mv "$policy" "$policy.valid"
printf '%s\n' 'invalid directive' > "$policy"
refuse_start
test -z "$(ip netns exec "$name" nft list tables inet)"
mv "$policy.valid" "$policy"
systemctl enable --now "$unit"
test "$(systemctl show "$unit" -p Type --value)" = notify
pid=$(systemctl show "$unit" -p MainPID --value)
test "$pid" != 0
test "/proc/$pid/ns/net" -ef "/run/netns/$name"
test ! "/proc/$pid/ns/net" -ef /proc/1/ns/net
ip netns exec "$name" netguard status "@$name.policy"

systemctl start "$local_unit"
local_pid=$(systemctl show "$local_unit" -p MainPID --value)
test "$local_pid" != 0

checksum=$(sha256sum "$policy")
install_package
test "$(systemctl show "$unit" -p MainPID --value)" = "$pid"
systemctl is-enabled --quiet "$unit"
ip netns exec "$name" netguard status "@$name.policy"
if [[ $format == deb ]]; then dpkg --purge netguard; else rpm -e netguard; fi
test ! -e /usr/bin/netguard
test ! -e "/proc/$pid"
systemctl is-active --quiet "$local_unit"
systemctl is-enabled --quiet "$local_unit"
test "$(systemctl show "$local_unit" -p MainPID --value)" = "$local_pid"
test -f "/etc/systemd/system/$local_unit"
test "$(systemctl show "$unit" -p LoadState --value)" = not-found
test "$(sha256sum "$policy")" = "$checksum"
test "$(nft --stateless list ruleset)" = "$baseline"
systemctl stop "$local_unit"
ip netns del "$name"
echo "PASS installed $format systemd templates, namespace checks, readiness, upgrade and removal"
GUEST
