#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) echo 'The demo bundle supports Linux amd64 and arm64 hosts.' >&2; exit 1 ;;
esac
[[ $(uname -s) == Linux ]] || { echo 'Build the demo on Linux.' >&2; exit 1; }
version=$(sed -nE 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)"$/\1/p' Cargo.toml)
[[ -n $version ]]
config=$(docker compose -f compose.yaml -f compose.release.yaml config --format json)
guard=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["services"]["guard"]["image"])' <<<"$config")
fixture=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["services"]["app"]["image"])' <<<"$config")
source_config=$(docker compose -f compose.yaml config --format json)
busybox=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["services"]["app"]["image"])' <<<"$source_config")
platform="linux/$arch"
docker build --platform "$platform" --tag "$guard" .
docker pull --platform "$platform" "$busybox"
docker tag "$busybox" "$fixture"

mkdir -p bin dist
stage=$(mktemp -d dist/.netguard-build.XXXXXXXX)
container=
cleanup() {
    if [[ -n $container ]]; then docker rm "$container" >/dev/null; fi
    rm -f -- "$stage/netguard" "$stage/netguard-licenses.tar.gz" "$stage/images.tar.gz"
    rmdir -- "$stage"
}
trap cleanup EXIT
container=$(docker create --network none "$guard" --version)
docker cp "$container:/usr/local/bin/netguard" "$stage/netguard"
docker cp "$container:/usr/share/doc/netguard/." - | gzip -n > "$stage/netguard-licenses.tar.gz"
docker rm "$container" >/dev/null
container=
chmod 755 "$stage/netguard"
[[ $("$stage/netguard" --version) == "netguard $version" ]]
docker save "$guard" "$fixture" | gzip -1 > "$stage/images.tar.gz"
archive="dist/netguard-images-$version-linux-$arch.tar.gz"
mv -f -- "$stage/netguard-licenses.tar.gz" bin/netguard-licenses.tar.gz
mv -f -- "$stage/netguard" bin/netguard
mv -f -- "$stage/images.tar.gz" "$archive"
printf 'Built bin/netguard, bin/netguard-licenses.tar.gz and %s\n' "$archive"
