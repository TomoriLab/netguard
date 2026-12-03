# NetGuard user guide

[한국어](usage.ko.md)

NetGuard controls incoming and outgoing container traffic with nftables rules in the container's network namespace. Processes that share a network namespace share its rules. NetGuard can also generate AppArmor profiles for the application and the guard.

Run the build and test commands in this guide from the repository root.

## Install

Open a successful [package workflow run](https://github.com/TomoriLab/netguard/actions/workflows/packages.yml) for the revision you want. Under **Artifacts**, download the archive for your distribution and architecture (for example, `netguard-deb-aarch64` or `netguard-rpm-x86_64`) and extract it. Run the matching command in the extracted package directory.

| Distribution | Install |
| --- | --- |
| Debian 13 or Ubuntu 26.04 LTS | `sudo apt install ./netguard_*_$(dpkg --print-architecture).deb` |
| AlmaLinux 10.3 | `sudo dnf install ./netguard-[0-9]*.$(uname -m).rpm` |

The package manager installs `/usr/bin/netguard` and its nftables dependency. Check the installed version with `/usr/bin/netguard --version`. The root-owned policy directory is `/etc/netguard`. To create the first policy, run `sudo netguard init`. To enforce it, start a guard in the target network namespace. Packaged examples are in `/usr/share/doc/netguard/examples/`. The DEB installs its copyright file at `/usr/share/doc/netguard/copyright` and supplemental notices in `/usr/share/netguard/licenses/`. The RPM installs notices in `/usr/share/licenses/netguard/`.

The DEB and RPM include the **netguard(1)** command reference. Open it with `man netguard`. From a UTF-8 shell, use `LANGUAGE=ko man netguard` to select Korean even if the host only has an English locale. From a source checkout, preview the English page with `man -l docs/man/netguard.1` or the Korean page with `man -l docs/man/ko/netguard.1`. These commands use the `man-db` viewer.

On a minimal image, the package manager may omit manual pages or translations. If the page is missing, allow `/usr/share/man` in the image’s documentation settings and reinstall NetGuard. On RPM systems, `rpm --eval '%{_install_langs}'` shows the language filter. Include `ko` to install the translation.

### Manage systemd services

The DEB and RPM install the systemd templates below. Use the instance name with the corresponding service type.

| Type | Instance | Prerequisites |
| --- | --- | --- |
| `netns` | [`netguard@NAME.service`](systemd/native.md) | A workload network namespace pinned at `/run/netns/NAME` and a root-owned policy at `/etc/netguard/NAME.policy`. |
| `compose` | [`netguard-compose@NAME.service`](systemd/compose.md) | Rootful Docker with the Compose plugin, the deployment's Compose files and locally loaded images. Set instance overrides in `/etc/netguard/instances/NAME.env`. |

`netguard service list` lists registered, loaded or enabled instances. `status` shows the systemd state and boot enablement for one instance. Both commands support `--json`. `logs` reads that instance's service journal with the caller's journal permissions. Use `--follow` to watch new messages. For dropped packets, use the [kernel log](#kernel-logs-for-dropped-packets).

```sh
netguard service list --json
netguard service check compose demo --json
netguard service status compose demo
netguard service logs compose demo --follow
```

Before starting a service, run `netguard service check` to inspect the packaged unit and its prerequisites. For `netns`, it checks the policy file and pinned network namespace. For `compose`, it checks the Docker unit, CLI, system Compose plugin, socket and project files. A readable instance environment file can set `NETGUARD_PROJECT_DIR`. Run with `sudo` when the instance file is restricted to root. The JSON `checks` array gives the result and reason for each item. A `fail` identifies a detected problem. An `unknown` identifies a check that permissions or a custom configuration prevented. The command exits 0 when every item passes. The Compose checks inspect files, executables and the local socket. Verify daemon availability, image readiness and container health when you start the project.

For a `netns` instance, use the policy name without the final `.policy` file extension. Compose names start with a lowercase ASCII letter or digit and may also contain hyphens and underscores.

Host root can register an instance of a packaged template and set its description and start timeout in seconds. Registered instances appear in the inventory before first start. Prepare the policy or Compose deployment at the paths in the table above.

```sh
sudo netguard service create netns api --description 'API egress guard'
sudo netguard service edit netns api --start-timeout 45
netguard service status netns api --json
sudo netguard service edit netns api --reset-start-timeout
sudo netguard service remove netns api
```

The same commands accept `compose`. Creating, editing and removing a registration updates the instance drop-in at `/etc/systemd/system/<unit>.d/50-netguard.conf` and reloads the system manager. Starting, stopping and boot enablement are separate operations. An edit updates only the fields specified. Use `--reset-description` or `--reset-start-timeout` to inherit the corresponding systemd value. In `status --json`, `registered` identifies a saved registration and `description` and `start_timeout` contain effective values, including any administrator overrides.

Stop the instance and disable boot enablement before removing its registration. Removal deletes the NetGuard registration file. Policies, namespace mounts, Compose configuration and other administrator drop-ins are preserved. Existing deployments can still start by template and name after removal.

Host root can `start`, `stop`, `restart`, `enable` or `disable` an instance of a packaged template. `enable` and `disable` set boot behavior. Add `--now` to also start or stop the instance. If startup fails after enablement, the instance can remain enabled. Check both states with `netguard service status`.

```sh
sudo netguard service enable netns api --now
sudo netguard service restart compose demo
sudo netguard service disable netns api --now
```

Stopping a `netns` guard ends reconciliation. Its current rules stay in the namespace. Stopping a `compose` instance takes its Compose project down. Rootless Docker workloads use the [host-root guard](systemd/rootless-docker.md).

### Build from source

On Linux, use a Rust toolchain that supports the 2024 edition. On WSL, check out the source on the Linux filesystem. The executable is named `netguard`. The host that enforces policies needs the nftables `nft` command. If `NETGUARD_NFT` selects a custom executable, it must be a trusted ELF binary. The binary and every directory in its path must be owned by root and not writable by other users. NetGuard invokes `nft` with a restricted environment. The administrator must also trust the custom binary’s dynamic loader and shared libraries, including any embedded library search paths.

```sh
cargo build --release --locked --offline
sudo install -m 0755 target/release/netguard /usr/local/bin/netguard
netguard --version
netguard --help
```

## Adopt an existing workload

Run NetGuard as host root. Select a policy in `/etc/netguard` and a named network namespace, a running Docker container or a Compose project and service. NetGuard needs `CAP_SYS_ADMIN` to enter the selected namespace and `CAP_NET_ADMIN` for nftables.

```sh
sudo netguard adopt netns api --policy @api
sudo netguard adopt container api-worker --policy @api --apply
sudo netguard adopt container api-worker --policy @api --status
sudo netguard adopt compose storefront api --policy @api --guard
```

The default action, `--check`, asks the kernel to validate the rules. `--apply` installs them once. `--status` compares the live rules with the named policy. `--guard` runs in the foreground, waits two seconds between checks, repairs rule changes and applies the policy when the selected workload gets a new namespace. A new workload can send traffic before the guard detects it. Deployments that require protection from the first packet need to gate application startup on verified policy readiness.

Compose must resolve to one running replica. To cover several replicas, select each by its container name or ID. Use a stable name or a Compose project and service to follow replacements. A container ID identifies only that container. For `network_mode: service:...` or `container:...`, select the container that owns the namespace. All processes sharing it receive the policy. NetGuard refuses host networking.

For a local rootless Docker daemon, pass its owner's numeric UID.

```sh
sudo netguard adopt container api-worker --docker-uid 1000 --policy @api --check
```

NetGuard queries Docker as that user and verifies namespace ownership with the kernel. The daemon supplies the container identity. Enforcement runs as host root.

To resume monitoring after boot, save this unit as `/etc/systemd/system/netguard-storefront.service` on the host running the rootful Docker project. Replace `storefront`, `api` and `@api` with your project, service and policy names. Configure Docker or your workload manager to start the application at boot.

```ini
[Unit]
Description=NetGuard policy for the storefront API
After=docker.service

[Service]
Type=notify
ExecStart=/usr/bin/netguard adopt compose storefront api --policy @api --guard
Restart=on-failure
RestartSec=10s

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now netguard-storefront.service
```

The guard signals readiness after verifying the initial policy. If the service has no running container at startup, systemd retries after ten seconds. Stopping the guard leaves the installed rules in the current namespace.

## Create your first policy

NetGuard stores system policies in `/etc/netguard`.

```sh
sudo netguard init
sudo netguard generate network --name api --egress tcp 198.51.100.8 443
netguard list
netguard validate @api
```

The first command creates `/etc/netguard/starter.policy`. The second creates `/etc/netguard/api.policy` with one outbound allowance for TCP port 443 at the specified destination. Replace the example address with your service's actual destination. The name `@api` resolves to `api.policy` in the policy store. Generating and validating a policy leaves live traffic unchanged. With the usual umask of 022, the store is created with mode 0755 and policies with mode 0644. Only root can write system policies. Users with read access can list and validate them offline.

Running `init` again preserves existing edits. The `--name` option refuses to overwrite an existing file. To preview a generated policy, omit the name. To draft a policy without administrator privileges, run `netguard init ./policies`, then `netguard generate network --egress tcp 198.51.100.8 443 -o ./policies/api.policy`.

## Test a live connection

Run these commands from the source directory on a Linux host with a local Docker Engine, Compose and Python 3. The build downloads the base images. The demo runs as host root, so keep the executable and scripts in a trusted directory.

```sh
./scripts/build-demo.sh
sudo ./demo.sh
```

The demo uses the invoking sudo user's rootless Docker socket if it exists. Otherwise it selects the local rootful socket. It loads missing images from the bundle, verifies that a temporary application receives an HTTP response on port 8080 and times out on port 8081, then removes the demo containers and network. The loaded images are available for later runs. Host root enforces the policy for rootless Docker workloads as well. Select the mode explicitly with `sudo ./demo.sh --rootless USER` or `sudo ./demo.sh --rootful`. The rootless account needs permission to read the bundle and traverse its directory path.

The guard image carries the project notice, GPL text and linked Rust and musl notices in `/usr/share/doc/netguard/`. Distribute `bin/netguard-licenses.tar.gz` alongside the standalone `bin/netguard`.

The offline archive also bundles BusyBox and Debian packages including nftables. When redistributing the archive, preserve their notices and provide the corresponding sources for the covered binaries. The recipes for the pinned BusyBox image identify the original source, patches and steps that generate its architecture-specific `.config`. [amd64 recipe](https://github.com/docker-library/busybox/blob/066dbf90090ab2dbb905310fac2fa10ea39a7ba6/latest-1/glibc/Dockerfile.builder) · [arm64 recipe](https://github.com/docker-library/busybox/blob/b6edf7d5c5200d629d7c3f7758293a3675471dde/latest-1/glibc/Dockerfile.builder) · [BusyBox licensing](https://busybox.net/license.html)

For the Debian layer, list the exact source package names and versions in the built image. With matching Debian source repositories enabled, retrieve each required version using `apt-get source PACKAGE=VERSION`.

```sh
docker run --rm --entrypoint dpkg-query netguard-local/netguard:0.2.0 \
    -W -f='${source:Package}=${source:Version}\n' | sort -u
```

## Common commands

| Task | Command |
| --- | --- |
| Show generator arguments and examples | `netguard generate network --help` |
| List network policies as JSON | `netguard list --json` |
| List stored AppArmor profiles | `netguard list --apparmor` |
| Generate an AppArmor profile for an application | `sudo netguard generate apparmor app web-reader /usr/local/bin/web-reader --read /etc/web-reader/config --tcp4 --name web-reader` |
| Generate the SELinux guard module source | `sudo netguard generate selinux guard --name netguard_guard` |
| List stored SELinux module sources | `netguard list --selinux` |
| Check kernel compatibility in an isolated network namespace | `sudo unshare --net netguard doctor @api` |

Use the deployment method below that matches your service. `apply`, `guard` and `migrate` change the table in **the caller's network namespace**. Applying the demo's default-deny policy from a host shell can therefore disrupt host traffic. Install production policies and the guard executable in administrator-owned paths. When enforcing a policy specified as `@NAME`, NetGuard checks the ownership and write permissions of the resolved file and its parent directories. The guard repeats these checks when reapplying the policy. Set `NETGUARD_REQUIRE_TRUSTED_POLICY=1` to apply the same regular-file, root-ownership and symlink checks to explicit paths during live operations. The Compose systemd unit enables this setting. Standalone demos use explicit paths with the setting at 0.

## Policy syntax and privileges

The network policy generator starts with a default drop in both directions and adds the requested rules. It validates addresses and ports with the policy compiler and writes a new file in the store when given a name. To update a policy, generate a file under a different name with `-o`, review its contents and then replace the old file. The generator supports `--loopback`, `--neighbor-discovery` and `--no-log`. An ingress rule matches the source address and an egress rule matches the destination address. Both directions match the destination port. NetGuard uses connection tracking for new connections and replies, so established TCP sessions may survive a policy change that narrows access.

The AppArmor generator builds an application profile from the specified executable, file access rules and socket types. General application profiles also include the installed AppArmor `abstractions/base`. Use `generate apparmor guard|echo PROFILE DEPLOYMENT_DIRECTORY` for the guard and example server templates, supplying the profile name and deployment directory. The option `--name web-reader` creates `/etc/netguard/web-reader.apparmor`. Load the profile into the kernel in a separate step. If the guard needs to read a policy outside its executable directory, specify the policy path explicitly.

```sh
sudo netguard generate apparmor guard web-guard /opt/netguard/bin \
    --policy /etc/netguard/api.policy --name web-guard
```

Check the generated profile against the libraries and data paths the application uses. Load it on the target host and test both permitted and denied access.

| Command | Behavior |
| --- | --- |
| `list [DIR]`, `list --json [DIR]` | Lists `.policy` files by name with each file's validation result and errors. The default directory is `NETGUARD_POLICY_DIR` if set, otherwise `/etc/netguard`. Policies at the top level of `/etc/netguard` receive the same regular-file and root-ownership checks as live `@name` operations. Explicit custom directories and legacy `policies.d` entries retain syntax validation. The default system store also lists network policies from the legacy `policies.d` directory. Use the displayed path to address a legacy file directly. Any invalid policy produces a nonzero exit status after the full listing. |
| `init [DIR]`, `validate POLICY...` | Creates a starter policy or validates one or more policy files offline. |
| `generate`, `render POLICY` | Generates a policy or prints a create-only nftables transaction for a fresh namespace. Both operations can run offline as a regular user. |
| `check POLICY`, `doctor [POLICY]` | Asks the kernel to validate the policy transaction in the current namespace without applying it. |
| `apply POLICY` | Installs or updates the managed `inet netguard` table in one transaction. |
| `migrate POLICY` | Migrates an existing NetGuard deployment whose live rules match the supplied policy. |
| `list --live` | Shows the NetGuard table in the current network namespace. If the table is absent, prints a message and exits with status 0. For a container deployment, run this in the guard’s network namespace. Use `netguard list` to see saved policy files. |
| `status POLICY` | Compares the live rules with the policy file. A missing table or a mismatch returns a nonzero exit status. |
| `diff POLICY` | Run as host root in the target network namespace. Lines starting with `-` show live rules and `+` shows rules requested by the file. A missing table, a legacy table or a missing ownership marker is reported separately. Exit codes are 0 for a match, 1 for differences and 2 when a permission or input error prevents comparison. |
| `guard POLICY` | Applies and verifies the initial policy, then sends systemd `READY=1`. Every two seconds the guard checks for policy changes and missing rules. An invalid file update leaves the last valid policy in effect. |
| `lsm-status PROFILE` | Checks that the current process is running under the specified AppArmor profile in enforce mode. |
| `lsm-status --selinux TYPE` | Checks global enforcing mode and the current process’s SELinux type. |

## Migrate an existing policy

Stop the old guard and pause any other service or script that edits either table until migration finishes. An in-place rule edit keeps the same table handle and can occur between the policy comparison and the nftables transaction. Run the following commands as host root in the workload's existing network namespace. Replace `@api` with the policy currently in effect. If stopping the old guard also destroys its namespace, start the upgraded guard with the saved policy in the new namespace. The kernel removes the old tables with their namespace.

```sh
sudo netguard list --live
sudo netguard migrate @api
sudo netguard status @api
```

If the legacy `inet netguard_lab` table matches the policy, migration installs equivalent rules in `inet netguard`, marks the new table as managed and removes the old table in one transaction. Repeating the command succeeds when the managed table already matches. Once verified, start the upgraded guard or apply a revised policy.

A preview build may have created an unmarked `inet netguard` table. Confirm that NetGuard created it before running `migrate`. The command adopts it only if the complete ruleset matches. If both `inet netguard_lab` and `inet netguard` exist, `migrate POLICY` requires both tables to match the same supplied policy. Missing tables or a mismatch cause migration to stop. If another firewall owns the table, preserve it and use a dedicated network namespace for NetGuard.

`check`, `apply` and `guard` refuse an unmarked `inet netguard` table. When only the matching legacy table exists, `check` validates the migration without changing live rules. `apply` and `guard` perform the migration automatically.

If you installed the native AppArmor example manually, update both the AppArmor profiles and the systemd drop-ins to use `netguard-native-guard` and `netguard-native-echo`. Load the updated profiles, run `sudo systemctl daemon-reload`, then restart `netguard-native-guard.service` and `netguard-native-app.service`.

## Deployment

| Environment | Deployment and verification |
| --- | --- |
| systemd service | Pair the guard and application units in `deploy/systemd/native/`. A namespace created by `PrivateNetwork` has only loopback. If the service needs external connectivity, provision an interface in a dedicated namespace and select it with `NetworkNamespacePath`. |
| Rootful Docker | Use the offline demo below or the packaged `netguard-compose@NAME.service` instance. Only the sidecar holds `NET_ADMIN`. |
| Rootless Docker | The packages install the host-helper and Compose example in `/usr/share/netguard/examples/systemd/rootless-workload/`. See the [rootless Docker guide](systemd/rootless-docker.md). The unprivileged user creates the anchor. The host administrator applies the policy before the application starts. This setup trusts the rootless daemon owner and the deployment controller. |
| AppArmor enforcement | Use `deploy/apparmor/native/` or `deploy/apparmor/compose/`. Load the profiles first and check the processes' actual labels. If `NETGUARD_REQUIRE_APPARMOR` is set, the host guard refuses enforcement unless it has the required label in enforce mode. |
| SELinux guard | Load the module and verify the dedicated `netguard_guard_t` type using the [rootful Docker deployment](selinux/compose.md). |

UID 0 or `NET_ADMIN` inside a rootless container is insufficient to enforce a NetGuard policy. The rootless example's host helper verifies the owner UID of the target namespace, pins it with an open file descriptor and enters only the network namespace. To replace the anchor, stop the application first and restart it once the new guard is ready. This procedure depends on controlling the application startup order and trusting the rootless daemon operator.

The offline rootful Docker demo uses an internal bridge on `192.0.2.0/28`. The commands below use an x86_64 image bundle. On AArch64, the bundle filename ends in `linux-arm64.tar.gz`.

```sh
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.2.0-linux-amd64.tar.gz
sudo docker --host unix:///run/docker.sock compose -p netguard-demo -f compose.yaml -f compose.release.yaml up --no-build --pull never --wait
sudo docker --host unix:///run/docker.sock compose -p netguard-demo -f compose.yaml -f compose.release.yaml exec -T guard netguard list --live
sudo docker --host unix:///run/docker.sock compose -p netguard-demo -f compose.yaml -f compose.release.yaml down
```

## Kernel logs for dropped packets

The `input log-drops` and `output log-drops` directives log packets that reach the default drop in their respective chains. Each direction logs at kernel warning level, with a limit of five messages per minute and an initial burst of ten. Packets over the limit still drop.

Run `netguard logs` on the host to read NetGuard drops retained in the current boot’s `/dev/kmsg` buffer. The default is the last 50 matches. Use `--lines` for a count from 0 to 1000. The directions `in` and `out` are relative to the protected network namespace. Drops from multiple containers can appear together. Use the source and destination addresses and ports to identify traffic. The caller needs kernel log read access.

```sh
sudo netguard logs --direction out --lines 20
sudo netguard logs --lines 0 --follow
```

If a container connection times out and `dmesg` stays quiet, check the host setting from the initial network namespace. On WSL 2 with Docker Engine running in the distribution, run this in the WSL host shell.

```sh
sysctl net.netfilter.nf_log_all_netns
```

The default value of `0` suppresses kernel packet logs from other network namespaces even when their rules contain `log`. To capture new drops for this boot, the host administrator can enable logging from **all network namespaces**. Other workloads’ logged IP addresses and ports can then appear in the same kernel buffer. [Linux kernel netfilter documentation](https://docs.kernel.org/networking/netfilter-sysctl.html)

```sh
sudo sysctl -w net.netfilter.nf_log_all_netns=1
```

Start a live view, then generate a fresh denied connection in another terminal. Earlier drops are not replayed. The [Compose demo](systemd/compose.md#verify-a-dropped-connection) uses a server that listens on both test ports.

```sh
sudo dmesg --follow-new | grep --line-buffered -F '[NETGUARD DROP'
```

On systemd hosts, `sudo journalctl -k -b -g 'NETGUARD DROP'` shows recorded packet messages for the current boot. The Compose unit journal shows service startup and shutdown.

If the value was `0` before the test, restore it with `sudo sysctl -w net.netfilter.nf_log_all_netns=0`. For persistent logging, set `net.netfilter.nf_log_all_netns = 1` in `/etc/sysctl.d/90-netguard-logging.conf` on the host. NetGuard leaves that choice to the administrator.

## Source code and tests

| Directory | Purpose |
| --- | --- |
| `src/network_policy/` | Network policy syntax, generation and compilation to nftables rules |
| `src/apparmor/` | AppArmor profile generation |
| `src/selinux/` | SELinux module and runtime mode and type checks |
| `src/policy_store/` | Profile storage, lookup by name and listing |
| `src/enforcement/` | Host privilege checks, nftables enforcement and status checks |
| `src/cli/` | Subcommands and help |
| `tests/unit/` | Rust unit tests grouped by domain |
| `tests/system/` | Integration tests for network namespaces, systemd, Docker, AppArmor, SELinux and kernel logging |

GitHub Actions skips builds, tests and packaging when a push or pull request changes only `README.md`, `README.ko.md` or Markdown files under `docs/`. Each workflow checks its changed paths first. A pull request is compared as a whole, so a documentation edit on top of a code change still runs the tests. Manual runs always execute the selected workflow’s tests.

For other changes, the unit tests run on native Ubuntu 26.04 LTS x86_64 and AArch64 runners. On pull requests and pushes to `main`, the [Linux runtime workflow](../.github/workflows/runtime.yml) also tests named policies, packet filtering, guard reconciliation, kernel drop logs, and native systemd units on both architectures. The [AppArmor enforcing workflow](../.github/workflows/apparmor.yml) checks real enforcing profiles with systemd on both architectures and with rootful Docker Compose on x86_64. The Linux runtime workflow also exercises rootful Compose and the host guard for rootless workloads on x86_64, including namespace replacement. The [SELinux VM job](../.github/workflows/runtime.yml) starts an enforcing x86_64 AlmaLinux 10.3 guest and checks HTTP traffic and a kernel-enforced file denial.

Run the Rust checks locally with the following commands.

```sh
cargo test --locked --offline --all-targets
cargo fmt --all --check
cargo clippy --all-targets --locked --offline -- -D warnings
```

After a release build, run these tests to verify enforcement in a network namespace. With the option shown below, the kernel logging test temporarily changes the host setting and restores its previous value on exit. Review the kernel logging section before running it.

```sh
sudo bash tests/system/netns.sh "$(realpath target/release/netguard)"
sudo python3 tests/system/drop-logging.py "$(realpath target/release/netguard)" --temporary-host-opt-in
```

`netguard status` checks the NetGuard table. Verify service reachability separately by connecting to the application.
