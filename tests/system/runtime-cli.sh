#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?pass a NetGuard binary}")
# Keep all live operations in a new network namespace and use a trusted ephemeral store.
exec unshare --net bash -euo pipefail -s -- "$binary" <<'TRIAL'
binary=$1
export NETGUARD_POLICY_DIR
NETGUARD_POLICY_DIR=$(mktemp -d /run/netguard-cli.XXXXXXXX)
cleanup() {
    rm -f -- "$NETGUARD_POLICY_DIR"/{starter.policy,dns.policy,reader.apparmor,guard.cil,untrusted.policy}
    rmdir -- "$NETGUARD_POLICY_DIR"
}
trap cleanup EXIT
"$binary" init
"$binary" init
"$binary" generate network --egress udp 192.0.2.53 53 --name dns
"$binary" validate @starter @dns
"$binary" list --json | python3 -c 'import json, sys; rows = json.load(sys.stdin)["policies"]; assert [r["name"] for r in rows if r["valid"]] == ["dns.policy", "starter.policy"]'
"$binary" render @dns | grep -F '192.0.2.53'
"$binary" doctor @dns
# Strict deployments reject a direct policy path if its file is owned by a workload.
printf 'input default drop\noutput default drop\n' > "$NETGUARD_POLICY_DIR/untrusted.policy"
chown 65534:65534 "$NETGUARD_POLICY_DIR/untrusted.policy"
if NETGUARD_REQUIRE_TRUSTED_POLICY=1 "$binary" check "$NETGUARD_POLICY_DIR/untrusted.policy"; then
    echo 'strict mode accepted a non-root-owned policy' >&2
    exit 1
fi
rm "$NETGUARD_POLICY_DIR/untrusted.policy"
ln -s "$NETGUARD_POLICY_DIR/dns.policy" "$NETGUARD_POLICY_DIR/untrusted.policy"
if NETGUARD_REQUIRE_TRUSTED_POLICY=1 "$binary" check "$NETGUARD_POLICY_DIR/untrusted.policy"; then
    echo 'strict mode accepted a policy symlink' >&2
    exit 1
fi
rm "$NETGUARD_POLICY_DIR/untrusted.policy"
NETGUARD_REQUIRE_TRUSTED_POLICY=1 "$binary" check "$NETGUARD_POLICY_DIR/dns.policy"
if NETGUARD_REQUIRE_TRUSTED_POLICY=typo "$binary" check @dns; then
    echo 'strict mode accepted an invalid setting' >&2
    exit 1
fi
"$binary" check @dns
"$binary" apply @dns
"$binary" status @dns
"$binary" list --live | grep -F '192.0.2.53'
"$binary" generate apparmor app reader /usr/bin/cat --read /etc/hostname --name reader
"$binary" list --apparmor --json | python3 -c 'import json, sys; assert [r["name"] for r in json.load(sys.stdin)["profiles"]] == ["reader.apparmor"]'
apparmor_parser -Q -T "$NETGUARD_POLICY_DIR/reader.apparmor"
"$binary" help generate selinux | grep -F 'generate selinux guard'
"$binary" generate selinux guard --name guard
"$binary" list --selinux --json | python3 -c 'import json, sys; assert [r["name"] for r in json.load(sys.stdin)["profiles"]] == ["guard.cil"]'
cmp "$NETGUARD_POLICY_DIR/guard.cil" <("$binary" generate selinux guard)
if "$binary" generate selinux guard --name guard; then
    echo "generate overwrote an existing SELinux module" >&2
    exit 1
fi
if "$binary" generate network --name dns; then
    echo 'generate overwrote an existing named policy' >&2
    exit 1
fi
"$binary" status @dns
TRIAL
