# AppArmor for systemd services

[한국어](native.ko.md)

The [guard](../../deploy/apparmor/native/guard.conf) and [application](../../deploy/apparmor/native/app.conf) drop-ins extend the [native systemd units](../systemd/native.md). The verifier installs temporary units below `/run/systemd/system` and the executable, policy and Python fixture in the administrator-owned `/opt/netguard-native-demo`. The latter must permit execution. All artifacts must be on a trusted local filesystem. The test refuses to replace existing demonstration units, deployment directories and loaded profile names.

On an AppArmor-enabled Debian system, build the binary and run the following command from the project root. The test requires nftables, apparmor_parser, systemd, Python 3, util-linux and a readable kernel or audit log.

```bash
cargo build --locked --release
sudo tests/system/apparmor-native.sh "$(realpath target/release/netguard)"
```

The runner generates a guard profile and a separate echo-workload profile using the actual binary. It loads both into the kernel, starts the services, reads both process labels and confirms they share a dedicated network namespace. The guard runs with `CAP_NET_ADMIN` and sends systemd's readiness notification after checking the policy. The application runs under a dynamic UID without capabilities.

The application tries to read a mode-0644 fixture that an unconfined ordinary user can read. The test requires both a working local TCP response and a denial audit record containing the application profile, probe path and PID. Cleanup removes the loaded profiles, runtime units and demo files.

The strict drop-in uses `AssertSecurity=apparmor`, `AppArmorProfile=`, and NetGuard's expected enforce-mode label. Adapt file paths, role profiles and service capabilities for the actual workload. Kernel feature support determines which network and Unix-socket rules can be mediated. nftables remains responsible for traffic destinations and ports. [AppArmor profile syntax](https://manpages.debian.org/trixie/apparmor/apparmor.d.5.en.html) · [Profile loading](https://manpages.debian.org/trixie/apparmor/apparmor_parser.8.en.html) · [systemd execution policy](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#AppArmorProfile=)
