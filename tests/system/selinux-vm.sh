#!/usr/bin/env bash
# Boot a disposable SELinux host with its own kernel, Docker daemon and policy store.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
[[ $(uname -m) == x86_64 ]] || { echo 'The CoreOS VM fixture requires x86_64.' >&2; exit 1; }
stage=$(mktemp -d)
vm_pid=
cleanup() {
    result=$?
    if [[ -n $vm_pid ]]; then
        kill "$vm_pid" 2>/dev/null || true
        wait "$vm_pid" 2>/dev/null || true
    fi
    if (( result )) && [[ -e $stage/console ]]; then tail -n 40 "$stage/console" >&2; fi
    rm -rf -- "$stage"
}
trap cleanup EXIT

bash scripts/build-demo.sh
compose_plugin=$(docker info --format '{{range .ClientInfo.Plugins}}{{if eq .Name "compose"}}{{.Path}}{{end}}{{end}}')
test -x "$compose_plugin"
release=45.20261030.3.1
base=https://builds.coreos.fedoraproject.org/prod/streams/stable/builds
curl --fail --silent --show-error --location --retry 3 -o "$stage/image.qcow2.xz" \
    "$base/$release/x86_64/fedora-coreos-$release-qemu.x86_64.qcow2.xz"
(cd "$stage" && echo 'b104cbf4283a493b92ed82443f49ac4d998bcf5190c1523fb6568269803bbecf  image.qcow2.xz' | sha256sum --check)
xz -d "$stage/image.qcow2.xz"
ssh-keygen -q -t ed25519 -N '' -f "$stage/key"
python3 - "$stage" <<'PY'
import json
import sys
from pathlib import Path

stage = Path(sys.argv[1])
user = {"name": "core", "sshAuthorizedKeys": [(stage / "key.pub").read_text().strip()]}
config = {"ignition": {"version": "3.5.0"}, "passwd": {"users": [user]}}
(stage / "bootstrap.ign").write_text(json.dumps(config))
PY
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
acceleration=(-accel tcg -cpu max)
if [[ -r /dev/kvm && -w /dev/kvm ]]; then acceleration=(-accel kvm -cpu host); fi
qemu-system-x86_64 "${acceleration[@]}" -smp 2 -m 3072 -display none -monitor none \
    -serial "file:$stage/console" -drive "file=$stage/image.qcow2,if=virtio,format=qcow2" \
    -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:$port-:22" \
    -fw_cfg "name=opt/com.coreos/config,file=$stage/bootstrap.ign" &
vm_pid=$!
guest=(ssh -o BatchMode=yes -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new
       -o "UserKnownHostsFile=$stage/known_hosts" -o ConnectTimeout=3 -i "$stage/key" -p "$port" core@127.0.0.1)
for ((attempt=0; attempt<100; attempt++)); do
    if "${guest[@]}" true 2>/dev/null; then break; fi
    kill -0 "$vm_pid"
    sleep 2
done
"${guest[@]}" 'test "$(getenforce)" = Enforcing && mkdir -p netguard'
"${guest[@]}" 'sudo mkdir -p /usr/local/lib/docker/cli-plugins && sudo install -m 0755 /dev/stdin /usr/local/lib/docker/cli-plugins/docker-compose' < "$compose_plugin"
version=$(sed -nE 's/^version = "([^"]+)"/\1/p' Cargo.toml)
"${guest[@]}" 'sudo docker load' < "dist/netguard-images-$version-linux-amd64.tar.gz"
tar czf - compose.yaml compose.release.yaml demo/client.policy deploy/selinux \
    tests/system/selinux-compose.sh bin/netguard | "${guest[@]}" 'tar xzf - -C netguard'
"${guest[@]}" 'cd netguard && sudo bin/netguard init &&
    sudo bin/netguard generate selinux guard --name netguard_guard &&
    sudo semodule -i /etc/netguard/netguard_guard.cil && sudo bash tests/system/selinux-compose.sh'
