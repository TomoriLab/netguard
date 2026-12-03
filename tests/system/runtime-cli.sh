#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "${1:?pass a NetGuard binary}")
# Keep all live operations in a new network namespace and use a trusted ephemeral store.
exec unshare --net bash -euo pipefail -s -- "$binary" <<'TRIAL'
binary=$1
export NETGUARD_POLICY_DIR
NETGUARD_POLICY_DIR=$(mktemp -d /run/netguard-cli.XXXXXXXX)
cleanup() {
    rm -f -- "$NETGUARD_POLICY_DIR"/{starter.policy,dns.policy,reader.apparmor,guard.cil,untrusted.policy,live.out,live.err,before.nft}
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
# Tables in other families and tables with similar names must survive migration.
nft add table inet netguard_lab_other
nft add table ip netguard
if NETGUARD_NFT=/usr/bin/false "$binary" list --live > "$NETGUARD_POLICY_DIR/live.out" 2> "$NETGUARD_POLICY_DIR/live.err"; then
    echo 'list --live reported an empty namespace after nft failed' >&2
    exit 1
fi
test ! -s "$NETGUARD_POLICY_DIR/live.out"
grep -F 'nft list tables inet failed' "$NETGUARD_POLICY_DIR/live.err"
if ! "$binary" list --live > "$NETGUARD_POLICY_DIR/live.out" 2> "$NETGUARD_POLICY_DIR/live.err"; then
    cat "$NETGUARD_POLICY_DIR/live.err" >&2
    exit 1
fi
printf '%s\n' 'No NetGuard table in this network namespace.' | cmp - "$NETGUARD_POLICY_DIR/live.out"
if [[ -s "$NETGUARD_POLICY_DIR/live.err" ]]; then
    cat "$NETGUARD_POLICY_DIR/live.err" >&2
    exit 1
fi
if "$binary" status @dns; then
    echo 'status reported success for an inactive policy' >&2
    exit 1
fi
# diff returns 0 for a match, 1 for observed drift and 2 when comparison fails.
check_diff() {
    local expected=$1 policy=$2 status=0
    nft --handle list ruleset > "$NETGUARD_POLICY_DIR/before.nft"
    "$binary" diff "$policy" > "$NETGUARD_POLICY_DIR/live.out" 2> "$NETGUARD_POLICY_DIR/live.err" || status=$?
    if [[ $status != "$expected" ]]; then
        cat "$NETGUARD_POLICY_DIR/live.out" "$NETGUARD_POLICY_DIR/live.err" >&2
        echo "diff $policy returned $status, expected $expected" >&2
        exit 1
    fi
    nft --handle list ruleset | cmp - "$NETGUARD_POLICY_DIR/before.nft"
}
check_diff 1 @dns
grep -F 'Missing live table inet netguard' "$NETGUARD_POLICY_DIR/live.out"
grep -F '+ ip daddr 192.0.2.53/32 udp dport 53 accept' "$NETGUARD_POLICY_DIR/live.out"
NETGUARD_NFT=/usr/bin/false check_diff 2 @dns
grep -F 'nft list tables inet failed' "$NETGUARD_POLICY_DIR/live.err"
check_diff 2 @missing
test ! -s "$NETGUARD_POLICY_DIR/live.out"
# 0.1.0-1 and the unmarked 0.1.0-2 preview generated this ruleset for @dns.
install_released_dns_table() {
    nft -f - <<NFT
table inet $1 {
    chain input {
        type filter hook input priority -150; policy drop;
        ct state established,related accept
        limit rate 5/minute burst 10 packets log prefix "[NETGUARD DROP IN] "
    }
    chain output {
        type filter hook output priority -150; policy drop;
        ct state established,related accept
        ip daddr 192.0.2.53/32 udp dport 53 accept
        limit rate 5/minute burst 10 packets log prefix "[NETGUARD DROP OUT] "
    }
}
NFT
}
expect_refusal_preserving_rules() {
    local command status
    nft --handle list ruleset > "$NETGUARD_POLICY_DIR/before.nft"
    for command in "$@"; do
        status=0
        timeout 3 "$binary" "$command" @dns > "$NETGUARD_POLICY_DIR/live.out" 2> "$NETGUARD_POLICY_DIR/live.err" || status=$?
        if [[ $status -eq 0 || $status -eq 124 ]]; then
            cat "$NETGUARD_POLICY_DIR/live.err" >&2
            echo "$command failed to refuse the operation (status $status)" >&2
            exit 1
        fi
        nft --handle list ruleset | cmp - "$NETGUARD_POLICY_DIR/before.nft"
    done
}

expect_refusal_preserving_rules migrate
nft -f - <<'NFT'
table inet netguard {
    chain administrator {
        type filter hook input priority 0; policy accept;
        comment "Managed by NetGuard v1"
        ip saddr 192.0.2.42 drop
    }
}
NFT
expect_refusal_preserving_rules apply guard check migrate
check_diff 1 @dns
grep -F 'has no NetGuard ownership marker' "$NETGUARD_POLICY_DIR/live.out"
if "$binary" render @dns | nft --file - 2> "$NETGUARD_POLICY_DIR/live.err"; then
    echo 'offline render replaced an existing table' >&2
    exit 1
fi
nft --handle list ruleset | cmp - "$NETGUARD_POLICY_DIR/before.nft"
install_released_dns_table netguard_lab
expect_refusal_preserving_rules apply guard check migrate
nft delete table inet netguard
check_diff 1 @dns
grep -F 'Legacy table inet netguard_lab is present' "$NETGUARD_POLICY_DIR/live.out"
grep -F 'Missing live table inet netguard' "$NETGUARD_POLICY_DIR/live.out"

# Additional rules in the old table may belong to the administrator.
nft add chain inet netguard_lab administrator
expect_refusal_preserving_rules apply guard check migrate
nft delete chain inet netguard_lab administrator
nft --numeric-priority list table inet netguard_lab > "$NETGUARD_POLICY_DIR/live.out"
"$binary" list --live 2> "$NETGUARD_POLICY_DIR/live.err" | cmp - "$NETGUARD_POLICY_DIR/live.out"
grep -F netguard_lab "$NETGUARD_POLICY_DIR/live.err"
nft --handle list ruleset > "$NETGUARD_POLICY_DIR/before.nft"
"$binary" check @dns
nft --handle list ruleset | cmp - "$NETGUARD_POLICY_DIR/before.nft"

for chain in input output; do
    nft list chain inet netguard_lab "$chain"
done | sed 's/^table inet netguard_lab {/table inet netguard {/' > "$NETGUARD_POLICY_DIR/live.out"
"$binary" migrate @dns
"$binary" status @dns
for chain in input output; do
    nft list chain inet netguard "$chain"
done | cmp - "$NETGUARD_POLICY_DIR/live.out"
check_diff 0 @dns
grep -F 'inet netguard matches @dns' "$NETGUARD_POLICY_DIR/live.out"
check_diff 1 @starter
grep -E -- '^- ip daddr 192[.]0[.]2[.]53(/32)? udp dport 53 accept$' "$NETGUARD_POLICY_DIR/live.out"
if nft list table inet netguard_lab >/dev/null 2>&1; then
    echo 'migrate left the legacy table active' >&2
    exit 1
fi
nft --handle list ruleset > "$NETGUARD_POLICY_DIR/before.nft"
"$binary" migrate @dns
if "$binary" migrate @starter; then
    echo 'migrate replaced an active policy with a different one' >&2
    exit 1
fi
nft --handle list ruleset | cmp - "$NETGUARD_POLICY_DIR/before.nft"

# The preview used the current table name before it gained an ownership marker.
nft delete table inet netguard
install_released_dns_table netguard
expect_refusal_preserving_rules apply guard check
"$binary" migrate @dns
"$binary" status @dns
"$binary" list --live > "$NETGUARD_POLICY_DIR/live.out"
grep -Fx 'table inet netguard {' "$NETGUARD_POLICY_DIR/live.out"
grep -F '192.0.2.53' "$NETGUARD_POLICY_DIR/live.out"

# Both recognized tables can coexist if an older guard has restarted since migration.
install_released_dns_table netguard_lab
check_diff 1 @dns
grep -F 'Legacy table inet netguard_lab is present' "$NETGUARD_POLICY_DIR/live.out"
grep -F 'inet netguard matches @dns' "$NETGUARD_POLICY_DIR/live.out"
"$binary" list --live > "$NETGUARD_POLICY_DIR/live.out" 2> "$NETGUARD_POLICY_DIR/live.err"
grep -Fx 'table inet netguard {' "$NETGUARD_POLICY_DIR/live.out"
grep -Fx 'table inet netguard_lab {' "$NETGUARD_POLICY_DIR/live.out"
if "$binary" status @dns; then
    echo 'status ignored an active legacy table' >&2
    exit 1
fi
"$binary" apply @dns
"$binary" status @dns
nft list table inet netguard_lab_other >/dev/null
nft list table ip netguard >/dev/null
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
