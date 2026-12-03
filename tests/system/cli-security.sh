#!/usr/bin/env bash
set -euo pipefail

binary=$(realpath "${1:?usage: cli-security.sh NETGUARD_BINARY}")
stage=$(mktemp -d)
cleanup() {
    rm -f -- "$stage/nft" "$stage/한국어/netguard"
    rmdir -- "$stage/한국어" "$stage" 2>/dev/null || true
}
trap cleanup EXIT

mkfifo "$stage/nft"
set +e
diagnostic=$(NETGUARD_NFT="$stage/nft" timeout 3 "$binary" doctor 2>&1)
status=$?
set -e
[[ $status -ne 0 && $status -ne 124 ]]
grep -Fq 'untrusted nft executable directory' <<<"$diagnostic"

install -Dm755 "$binary" "$stage/한국어/netguard"
help=$("$stage/한국어/netguard" --help)
[[ $help == *"$stage/한국어/netguard"* ]]

unsafe_name=$'netguard\e[31m'
help=$(bash -c 'exec -a "$1" "$2" --help' _ "$unsafe_name" "$binary")
[[ $help != *$'\e'* ]]
printf 'PASS untrusted FIFO rejected without hanging and CLI help remains safe\n'
