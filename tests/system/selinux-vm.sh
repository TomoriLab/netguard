#!/usr/bin/env bash
# Boot a disposable SELinux host with its own kernel, Docker daemon and policy store.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
[[ $(uname -m) == x86_64 ]] || { echo 'The AlmaLinux VM fixture requires x86_64.' >&2; exit 1; }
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
# Verify the dated GenericCloud image using the checksum published with AlmaLinux 10.3.
image=AlmaLinux-10-GenericCloud-10.3-20261116.0.x86_64.qcow2
curl --fail --silent --show-error --location --retry 3 -o "$stage/image.qcow2" \
    "https://repo.almalinux.org/almalinux/10.3/cloud/x86_64/images/$image"
(cd "$stage" && echo '845d3a4e41fde973bdbf9763b62a88538c1a1fadc2332a89f6ea01e2c17c78ee  image.qcow2' | sha256sum --check)
qemu-img resize "$stage/image.qcow2" 16G
ssh-keygen -q -t ed25519 -N '' -f "$stage/key"
cat > "$stage/user-data" <<CLOUD
#cloud-config
users:
  - name: netguardci
    sudo: ALL=(ALL) NOPASSWD:ALL
    ssh_authorized_keys:
      - $(cat "$stage/key.pub")
CLOUD
printf '%s\n' 'instance-id: netguard-ci' 'local-hostname: netguard-ci' > "$stage/meta-data"
cloud-localds "$stage/seed.iso" "$stage/user-data" "$stage/meta-data"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
acceleration=(-accel tcg -cpu max)
if [[ -r /dev/kvm && -w /dev/kvm ]]; then acceleration=(-accel kvm -cpu host); fi
qemu-system-x86_64 "${acceleration[@]}" -smp 2 -m 3072 -display none -monitor none \
    -serial "file:$stage/console" -drive "file=$stage/image.qcow2,if=virtio,format=qcow2" \
    -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:$port-:22" \
    -drive "file=$stage/seed.iso,media=cdrom,readonly=on" &
vm_pid=$!
guest=(ssh -o BatchMode=yes -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new
       -o "UserKnownHostsFile=$stage/known_hosts" -o ConnectTimeout=3 -i "$stage/key" -p "$port" netguardci@127.0.0.1)
for ((attempt=0; attempt<100; attempt++)); do
    if "${guest[@]}" true 2>/dev/null; then break; fi
    kill -0 "$vm_pid"
    sleep 2
done
# Install the signed Docker Engine packages inside the disposable guest.
"${guest[@]}" 'sudo bash -eu -s' <<'GUEST'
cloud-init status --wait
. /etc/os-release
test "$ID" = almalinux
test "$VERSION_ID" = 10.3
test "$(getenforce)" = Enforcing
curl -fsSL --retry 3 https://download.docker.com/linux/alma/gpg -o /tmp/docker-ce.gpg
echo 'e6c650e0700b1bf4868b693b30761b926844befc8a0acb7ac0dd9b1faf1b7423  /tmp/docker-ce.gpg' | sha256sum --check
rpm --import /tmp/docker-ce.gpg
dnf -y --setopt=install_weak_deps=False \
    --repofrompath=docker-ce,https://download.docker.com/linux/alma/10/x86_64/stable \
    --setopt=docker-ce.gpgcheck=1 --setopt=docker-ce.gpgkey=file:///tmp/docker-ce.gpg \
    install docker-ce docker-ce-cli containerd.io docker-compose-plugin container-selinux policycoreutils \
        iptables-nft "kernel-modules-extra-$(uname -r)"
install -d /etc/docker
echo '{"selinux-enabled":true}' > /etc/docker/daemon.json
systemctl start docker.service || { journalctl -b -u docker.service --no-pager >&2; exit 1; }
GUEST
"${guest[@]}" 'mkdir -p netguard'
version=$(sed -nE 's/^version = "([^"]+)"/\1/p' Cargo.toml)
"${guest[@]}" 'sudo docker load' < "dist/netguard-images-$version-linux-amd64.tar.gz"
tar czf - compose.yaml compose.release.yaml demo/client.policy deploy/selinux \
    tests/system/selinux-compose.sh bin/netguard | "${guest[@]}" 'tar xzf - -C netguard'
"${guest[@]}" 'cd netguard && sudo bin/netguard init &&
    sudo bin/netguard generate selinux guard --name netguard_guard &&
    sudo semodule -i /etc/netguard/netguard_guard.cil && sudo bash tests/system/selinux-compose.sh'
