# Enforced AppArmor for the Docker sidecar

[한국어](compose.ko.md)

The [Compose overlay](../../deploy/apparmor/compose/compose.apparmor.yaml) applies three [image-specific Linux AppArmor profiles](../../deploy/apparmor/compose/profiles) in an isolated rootful Compose project. The guard can read its policy and use nftables with `NET_ADMIN`; the BusyBox test client and HTTP server have separate file and network permissions. The server writes its sample page in tmpfs. The kernel policy is an additional constraint on the existing Compose capability and read-only settings. Custom workloads need profiles matching their own executable, data and network requirements.

## Run on an AppArmor host

Run the commands from the repository or unpacked release root. For a source checkout, run `scripts/build-demo.sh` first. The example below loads the amd64 image archive on a rootful Docker engine and starts the services after the administrator loads the three AppArmor profiles.

```bash
sudo docker --host unix:///run/docker.sock info --format '{{json .SecurityOptions}}'
sudo apparmor_parser --replace deploy/apparmor/compose/profiles
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.1.0-linux-amd64.tar.gz
compose=(sudo docker --host unix:///run/docker.sock compose -p netguard-mac -f compose.yaml -f compose.release.yaml -f deploy/apparmor/compose/compose.apparmor.yaml)
"${compose[@]}" up --no-build --pull never --wait
"${compose[@]}" exec -T guard netguard lsm-status netguard-compose-guard-v1
"${compose[@]}" exec -T app cat /proc/self/attr/current
"${compose[@]}" exec -T upstream cat /proc/self/attr/current
"${compose[@]}" exec -T app wget -T 2 -qO- http://192.0.2.2:8080/
"${compose[@]}" down --timeout 5
```

When retiring the example, after stopping all users of these profiles, an administrator may remove just these three with `sudo apparmor_parser -R deploy/apparmor/compose/profiles`. The profile names and image paths are part of this integration.

## Verify enforcement

Run `tests/system/apparmor-compose.sh` as host root on an AppArmor-enabled host with the release images loaded. The test requires an enforcing label on each container, an HTTP response on the allowed port, a timeout on the blocked port and a denied read from the client. The guard checks its own enforcing label before applying network policy.

The guard profile is scoped to the runtime image layout; extraction to another layout requires corresponding path rules. The profiles allow the TCP paths of this IPv4 demonstration. The Compose network is internal and publishes no host ports. For production, choose workload-specific destinations and test the resulting AppArmor and NetGuard policy together.

References: [Docker AppArmor](https://docs.docker.com/engine/security/apparmor/), [Docker Compose security_opt](https://docs.docker.com/reference/compose-file/services/#security_opt), [Debian apparmor.d](https://manpages.debian.org/trixie/apparmor/apparmor.d.5.en.html).
