# Native service group

[한국어](native.ko.md)

Run the demo from the repository root on Linux with systemd as PID 1.

```sh
cargo build --locked --release
sudo tests/system/native-unit.sh "$(realpath target/release/netguard)"
```

This script uses the system manager. It requires systemd as PID 1, the NetGuard binary with readiness notifications, nftables, iproute2, util-linux, Python 3 and permission to create private namespaces and runtime units. It refuses preexisting demo units and stages root-owned fixture files in `/opt/netguard-native-demo` and units in `/run/systemd/system`. Cleanup stops the services and removes the units, temporary namespace bind mount and copied binaries. Nothing is enabled for boot.

## Unit integration

Use the [guard unit](../../deploy/systemd/native/netguard-native-guard.service) and [application unit](../../deploy/systemd/native/netguard-native-app.service) as a pair. For a real service, select a group-specific name, place the binary and policy in administrator-owned deployment paths and replace the Python echo command with the application. The workload has an empty capability bounding set. The guard has `CAP_NET_ADMIN` only. Each independent policy requires its own network namespace.

The example units protect the host filesystem with `ProtectSystem=strict` and hide home directories with `ProtectHome=yes`. They isolate `/tmp`, deny changes to kernel tunables, modules and control groups, and set `UMask=0077`. The supplied echo workload only reads its fixture and needs no writable state. When adapting the application unit to a service that writes data, declare its required storage with `StateDirectory=` or narrowly scoped `ReadWritePaths=`; place configuration and policy files in administrator-owned read-only locations. A service that needs files under a home directory also needs an explicit filesystem design because `ProtectHome=yes` hides those paths. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#ProtectSystem=)

* `Type=notify` makes startup wait for the guard's `READY=1` datagram after the initial policy is installed and checked. `After=` orders the workload after that startup. An invalid initial policy fails the dependency job. [systemd.service](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html#Type=)
* Both units request `PrivateNetwork=yes`. The application joins the guard through `JoinsNamespaceOf=`. This creates a shared loopback network with no external interface. Filesystem Unix sockets can remain accessible. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#PrivateNetwork=) · [systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#JoinsNamespaceOf=)
* `BindsTo=` and `After=` stop the app when the guard unexpectedly exits. `PartOf=` propagates an explicit guard restart to the application. Starting the app pulls the guard back in. To recover after a guard crash with this pair, start the application unit. Confirm that the application itself is active and accepting traffic after restart. [systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#BindsTo=)

For a group that needs a reachable interface, provision a dedicated network namespace and attach an interface, address and any required routes. Bind its handle to a stable path controlled by the administrator. Set both services' `NetworkNamespacePath=` to that path as shown by the verifier. The verifier checks that both services rejoin the pinned namespace after restart and retain access to its interface. A missing namespace handle stops service startup. The test provides only a private peer; actual external routing, DNS, NAT and host exposure belong to the deployment configuration. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#NetworkNamespacePath=)

## Verification

On Debian with systemd 257.13 the script observed the following results.

| Case | Observed behavior |
| --- | --- |
| Invalid initial policy | Guard failed and the dependent app had no PID. |
| Filesystem sandbox | The running guard could not create a file beside its deployed policy; the filesystem was read-only in its mount namespace. |
| Private group | Guard and app shared a network namespace distinct from PID 1. Only loopback was present. A TCP request returned application bytes. |
| Explicit guard restart | App process was replaced and joined the guard's current namespace. |
| Guard process killed | App stopped. Starting the app brought both units back up. Explicit guard stop also stopped the app. |
| Pinned namespace and two real listeners | An isolated veth peer received a response on TCP 18080. TCP 18081 timed out. The same results and pinned namespace inode were verified after restart. |

The capture covers local system-unit lifecycle and unprivileged application processes. Socket-activated services with inherited listeners need a corresponding socket-unit namespace design. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#NetworkNamespacePath=)
