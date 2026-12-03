# NetGuard™

[한국어](README.ko.md)

**NetGuard™ — container network policy enforcement**

NetGuard applies ingress and egress rules with nftables inside a container’s network namespace. A host administrator manages policies in `/etc/netguard`. For rootless Docker workloads, the guard runs as root on the host and applies the policy in the workload’s namespace.

## Install

For Debian 13, Ubuntu 26.04 LTS and AlmaLinux 10.3, download the package for your architecture from a successful [package workflow run](https://github.com/TomoriLab/netguard/actions/workflows/packages.yml). The [installation guide](docs/usage.md#install) includes the APT and DNF commands. Both packages ship systemd templates for a [named network namespace](docs/systemd/native.md) and a [rootful Compose deployment](docs/systemd/compose.md). After configuring a deployment, use the [service commands](docs/usage.md#manage-systemd-services) to register, edit and remove instances, start workloads and inspect their state.

Build from the source directory on Linux with a Rust toolchain that supports the 2024 edition. Live enforcement requires the `nft` command.

```sh
cargo build --release --locked --offline
sudo install -m 0755 target/release/netguard /usr/local/bin/netguard
netguard --version
```

## Create a policy

```sh
sudo netguard init
sudo netguard generate network --name api --egress tcp 198.51.100.8 443
netguard list
netguard validate @api
```

Replace the example IP address with your service’s destination address. The generator writes `/etc/netguard/api.policy`. Preview the rules with `netguard render @api` before applying them in the target network namespace. Run `netguard --help` for the command list or `man netguard` for the packaged command reference.

To cover an existing workload, run `sudo netguard adopt compose PROJECT SERVICE --policy @api` to check its policy. Add `--guard` to enforce it and follow the service across container replacements. The `container` and `netns` selectors also accept a Docker container or a named network namespace.

Before startup, inspect a Compose deployment with `netguard service check compose demo`. During operation, run `sudo netguard diff @api` in the target network namespace to compare its rules with the file. On the host, use `sudo netguard logs --direction out` to inspect dropped outbound packets.

## Documentation

- [Policy syntax, kernel drop logs and tests](docs/usage.md)
- [systemd services](docs/systemd/native.md) · [Docker Compose with systemd](docs/systemd/compose.md) · [Rootless Docker](docs/systemd/rootless-docker.md)
- [AppArmor with systemd](docs/apparmor/native.md) · [AppArmor with Docker Compose](docs/apparmor/compose.md)
- [SELinux with Docker Compose](docs/selinux/compose.md)

## License

NetGuard is licensed under version 2 of the GNU General Public License (`GPL-2.0-only`). [License](LICENSE)

## AI-Generated Code Notice

Parts of this project were created with assistance from AI tools (e.g. large language models). All AI-assisted contributions were reviewed and adapted by maintainers before inclusion. If you need provenance for specific changes, please refer to the Git history and commit messages.
