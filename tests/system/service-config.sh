#!/usr/bin/env bash
# Run inside the disposable guest created by package-systemd.sh after installing NetGuard.
set -euo pipefail
[[ ${container:-} == docker && -d /run/systemd/system ]]

name=ng-instance-$$
system_dir=/etc/systemd/system
netns_unit="netguard@$name.service"
compose_unit="netguard-compose@$name.service"
netns_dir="$system_dir/$netns_unit.d"
compose_dir="$system_dir/$compose_unit.d"
netns_config="$netns_dir/50-netguard.conf"
compose_config="$compose_dir/50-netguard.conf"

refuse() {
    if "$@"; then
        printf 'Unexpected success: %s\n' "$*" >&2
        exit 1
    fi
}

# Both templates share this name, but their identity and associated files are independent.
policy=/etc/netguard/$name.policy
compose_env=/etc/netguard/instances/$name.env
netguard generate network --name "$name" --loopback
printf 'NETGUARD_PROJECT_DIR=/opt/alternate\n' >"$compose_env"
chmod 600 "$compose_env"
install -d -m 755 "$compose_dir"
printf '[Unit]\nDocumentation=man:netguard(1)\n' >"$compose_dir/90-local.conf"
systemctl daemon-reload
inputs=$(sha256sum "$policy" "$compose_env" "$compose_dir/90-local.conf")
base_description=$(systemctl show "$netns_unit" -p Description --value)
base_timeout=$(systemctl show "$netns_unit" -p TimeoutStartUSec --value)

for kind in netns compose; do
    refuse netguard service edit "$kind" "$name" --description unused
done
netguard service create netns "$name"
netguard service create compose "$name" --description 'Alternate project' --start-timeout 45
refuse netguard service create compose "$name"
test "$(systemctl show "$netns_unit" -p Description --value)" = "$base_description"
test "$(systemctl show "$compose_unit" -p Description --value)" = 'Alternate project'
test "$(systemctl show "$compose_unit" -p TimeoutStartUSec --value)" = 45s
for kind in netns compose; do
    runuser -u nobody -- netguard service list --json | jq -e --arg kind "$kind" --arg name "$name" '
        any(.[]; .type == $kind and .name == $name and .registered == true and
                 .active == "inactive" and .enabled == "disabled")'
    netguard service status "$kind" "$name" --json | jq -e '.registered == true'
done
for mode in ordinary userns; do
    if [[ $mode == ordinary ]]; then
        caller=(runuser -u nobody --)
    else
        caller=(unshare --user --map-root-user)
    fi
    for operation in "create" "edit" "remove"; do
        case "$operation" in
            create) operands=(netns "$name-new") ;;
            edit) operands=(netns "$name" --description denied) ;;
            remove) operands=(netns "$name") ;;
        esac
        refuse "${caller[@]}" netguard service "$operation" "${operands[@]}" 2>/tmp/registration-authority.err
        grep -F 'host root' /tmp/registration-authority.err
    done
done
test ! -e "$system_dir/netguard@$name-new.service.d/50-netguard.conf"
test "$(systemctl show "$netns_unit" -p Description --value)" = "$base_description"

# A busy writer can retry its own edit after the other writer releases the lock.
netguard service edit netns "$name" --description 'Isolated %i workload' 2>/tmp/description.err &
description_job=$!
netguard service edit netns "$name" --start-timeout 15 2>/tmp/timeout.err &
timeout_job=$!
desc_rc=0
timeout_rc=0
wait "$description_job" || desc_rc=$?
wait "$timeout_job" || timeout_rc=$?
if (( desc_rc != 0 )); then
    grep -F 'another NetGuard service operation is in progress' /tmp/description.err
    netguard service edit netns "$name" --description 'Isolated %i workload'
fi
if (( timeout_rc != 0 )); then
    grep -F 'another NetGuard service operation is in progress' /tmp/timeout.err
    netguard service edit netns "$name" --start-timeout 15
fi
test "$(systemctl show "$netns_unit" -p Description --value)" = 'Isolated %i workload'
test "$(systemctl show "$netns_unit" -p TimeoutStartUSec --value)" = 15s
refuse netguard service edit netns "$name" --description $'first line\nsecond line'
refuse netguard service edit netns "$name" --start-timeout 0
test "$(systemctl show "$netns_unit" -p Description --value)" = 'Isolated %i workload'
test "$(systemctl show "$netns_unit" -p TimeoutStartUSec --value)" = 15s
netguard service edit netns "$name" --reset-description
test "$(systemctl show "$netns_unit" -p Description --value)" = "$base_description"
test "$(systemctl show "$netns_unit" -p TimeoutStartUSec --value)" = 15s
netguard service edit netns "$name" --reset-start-timeout
test "$(systemctl show "$netns_unit" -p TimeoutStartUSec --value)" = "$base_timeout"
netguard service edit compose "$name" --description 'Updated project'
test "$(systemctl show "$compose_unit" -p Description --value)" = 'Updated project'
test "$(systemctl show "$compose_unit" -p TimeoutStartUSec --value)" = 45s

netguard service enable netns "$name"
refuse netguard service remove netns "$name"
systemctl is-enabled --quiet "$netns_unit"
netguard service disable netns "$name"
ip netns add "$name"
netguard service check netns "$name" --json | jq -e '.result == "pass"'
netguard service start netns "$name"
pid=$(systemctl show "$netns_unit" -p MainPID --value)
test "$pid" != 0
refuse netguard service remove netns "$name"
test "$(systemctl show "$netns_unit" -p MainPID --value)" = "$pid"
netguard service stop netns "$name"
netguard service remove netns "$name"
test ! -e "$netns_config"
ip netns exec "$name" netguard status "@$name"
ip netns del "$name"
netguard service status compose "$name" --json | jq -e '.registered == true'
netguard service remove compose "$name"
test ! -e "$compose_config"
test "$(sha256sum "$policy" "$compose_env" "$compose_dir/90-local.conf")" = "$inputs"
for kind in netns compose; do
    netguard service status "$kind" "$name" --json | jq -e '.registered == false'
done
netguard service list --json | jq -e --arg name "$name" 'all(.[]; .name != $name or .registered == false)'

# An administrator can already own the path used for registration.
printf '[Unit]\nDescription=Local configuration\n' >"$compose_config"
systemctl daemon-reload
original=$(sha256sum "$compose_config")
refuse netguard service create compose "$name"
refuse netguard service edit compose "$name" --start-timeout 18
refuse netguard service remove compose "$name"
test "$(sha256sum "$compose_config")" = "$original"
test "$(systemctl show "$compose_unit" -p Description --value)" = 'Local configuration'
echo 'PASS packaged service registration, editing, removal and retained workload files'
