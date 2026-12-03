# SELinux for the Docker guard

[한국어](compose.ko.md)

The [Compose overlay](../../deploy/selinux/compose.selinux.yaml) runs the rootful Docker guard in a dedicated SELinux process type, `netguard_guard_t`. The [CIL module](../../deploy/selinux/netguard_guard.cil) uses the distribution’s container policy and preserves MCS separation between containers. It permits the guard to use `CAP_NET_ADMIN` and netfilter netlink sockets to program nftables in the shared network namespace. The application and upstream service use Docker’s normal container labels and have all capabilities dropped. Network destinations and ports come from the NetGuard network policy.

## Prepare the host

Use an enforcing SELinux host with a rootful Docker daemon configured for SELinux, Docker Compose, `semodule`, `seinfo` and a compatible `container-selinux` policy. The module expects the `container_domain`, `svirt_sandbox_domain` and `mcs_constrained_type` attributes and the `system_r` role. A kernel with SELinux support alone does not supply these policy definitions. See the [upstream container policy template](https://github.com/containers/container-selinux/blob/main/udica-templates/base_container.cil).

```bash
getenforce
sudo docker --host unix:///run/docker.sock info --format '{{json .SecurityOptions}}'
```

Continue when the host reports `Enforcing` and the daemon’s security options include `name=selinux`. Install the NetGuard CLI from this checkout, then generate and load the module as host root.

```bash
sudo netguard init
sudo netguard generate selinux guard --name netguard_guard
netguard list --selinux
sudo semodule -i /etc/netguard/netguard_guard.cil
sudo seinfo --permissive=netguard_guard_t /sys/fs/selinux/policy
```

The expected result from `seinfo` is `Permissive Types: 0`. This checks the guard type in the loaded policy. SELinux can make an individual type permissive even when the system reports `Enforcing`. Review an existing `netguard_guard` module before installing another with the same name. `netguard generate` writes a new file and refuses to overwrite an existing one. `netguard list --selinux` lists stored CIL sources. Use `sudo semodule -l` to see modules installed on the host.

## Start and verify the example

Run these Bash commands from a trusted checkout. The overlay requires a dedicated directory that contains only the policy copy for this guard. Docker’s `Z` bind option gives its contents a private SELinux label. Use the staging directory below to keep the system store and other services’ files outside that relabel operation. [Docker bind mount labels](https://docs.docker.com/engine/storage/bind-mounts/#configure-the-selinux-label)

```bash
stage=$(sudo mktemp -d /var/lib/netguard-policy.XXXXXXXX)
sudo install -m 0600 demo/client.policy "$stage/client.policy"
compose=(sudo env NETGUARD_SELINUX_POLICY_DIR="$stage" docker --host unix:///run/docker.sock
         compose -p netguard-selinux -f compose.yaml -f deploy/selinux/compose.selinux.yaml)
"${compose[@]}" up --build --wait
"${compose[@]}" exec -T guard netguard lsm-status --selinux netguard_guard_t
"${compose[@]}" exec -T guard netguard status /etc/netguard/client.policy
"${compose[@]}" exec -T app wget -T 3 -qO- http://192.0.2.2:8080/
```

The status check requires global enforcing mode and an exact match of the current process type. The overlay gives the guard read-only access to the kernel’s `/sys/fs/selinux/enforce` file at `/run/netguard-selinux-enforce`. `NETGUARD_REQUIRE_SELINUX_TYPE` makes a live command check that mode and type on entry. A mismatch or inaccessible enforcement flag stops the command. Keep the host enforcing and the guard type outside the permissive list throughout operation.

With `demo/client.policy` the HTTP request returns `ready` on port 8080. Running the same `wget` against port 8081 should time out. For a rootless workload, use the [host guard procedure](../systemd/rootless-docker.md). The host administrator loads SELinux policy and enforces network rules in the target namespace. A host service needs its own appropriate SELinux domain and permissions.

## Remove the example

```bash
"${compose[@]}" down
sudo rm -- "$stage/client.policy"
sudo rmdir -- "$stage"
```

## Verify enforcement

For the full integration test, stop the example first to free its demo subnet. With the module loaded, run the following commands from a trusted checkout. The build places the demo images in the rootful Docker daemon. The test checks the guard type, an SELinux denial on a labeled fixture and allowed and blocked HTTP connections.

```bash
sudo env DOCKER_HOST=unix:///run/docker.sock bash scripts/build-demo.sh
sudo bash tests/system/selinux-compose.sh
```

## Uninstall the module

After stopping every deployment that uses this type, remove the module with `sudo semodule -r netguard_guard`. The source in `/etc/netguard/netguard_guard.cil` remains available for inspection and reinstallation.
