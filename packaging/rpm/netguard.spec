Name:           netguard
Version:        0.2.0
Release:        4%{?dist}
Summary:        Container network policy enforcement for Linux

License:        GPL-2.0-only
URL:            https://github.com/TomoriLab/netguard
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo >= 1.85
BuildRequires:  rust >= 1.85
BuildRequires:  rust-std-static
BuildRequires:  rust-src
BuildRequires:  gcc
BuildRequires:  redhat-rpm-config
BuildRequires:  systemd-rpm-macros
Requires:       nftables

%description
NetGuard applies ingress and egress policies inside a workload's Linux network
namespace using nftables. Administrators can generate and validate policies,
inspect live rules, and run a guard to reconcile a workload's rules over time.
Optional systemd templates supervise policies for named network namespaces and
manage Docker Compose deployments.

%prep
%setup -q

%build
export CARGO_PROFILE_RELEASE_DEBUG=2
cargo build --release --locked --offline

%install
install -Dpm 0755 target/release/netguard %{buildroot}%{_bindir}/netguard
install -Dpm 0644 docs/man/netguard.1 %{buildroot}%{_mandir}/man1/netguard.1
install -Dpm 0644 docs/man/ko/netguard.1 %{buildroot}%{_mandir}/ko/man1/netguard.1
install -dm 0755 %{buildroot}%{_sysconfdir}/netguard/instances
install -Dpm 0644 deploy/systemd/netguard@.service %{buildroot}%{_unitdir}/netguard@.service
install -pm 0644 deploy/systemd/compose/netguard-compose@.service %{buildroot}%{_unitdir}/
install -Dpm 0755 packaging/systemd/vendor-instances %{buildroot}%{_libexecdir}/netguard/vendor-instances
install -dm 0755 %{buildroot}%{_datadir}/netguard/examples/systemd
cp -a deploy/systemd/native deploy/systemd/rootless-workload %{buildroot}%{_datadir}/netguard/examples/systemd/
sh packaging/licenses/install-rust-notices.sh rpm %{buildroot}%{_licensedir}/%{name}/rust

%check
cargo test --all-targets --locked --offline

# systemd file triggers reload the manager. Presetting a template on install
# would change enablement of administrator-defined instances.
%preun
if [ "$1" -eq 0 ]; then
    %{_libexecdir}/netguard/vendor-instances | while IFS= read -r unit; do
        %systemd_preun "$unit"
    done
fi

%postun
%systemd_postun netguard@.service netguard-compose@.service
# An erase can leave template instances cached after the unit files disappear.
if [ "$1" -eq 0 ] && [ -d /run/systemd/system ]; then
    %{_bindir}/systemctl --system daemon-reload || :
fi

%files
%license LICENSE NOTICE
%license %{_licensedir}/%{name}/rust
%doc examples
%{_bindir}/netguard
%{_mandir}/man1/netguard.1*
%lang(ko) %{_mandir}/ko/man1/netguard.1*
%dir %attr(0755,root,root) %{_sysconfdir}/netguard
%dir %attr(0755,root,root) %{_sysconfdir}/netguard/instances
%{_unitdir}/netguard@.service
%{_unitdir}/netguard-compose@.service
%{_libexecdir}/netguard
%{_datadir}/netguard

%changelog
* Fri Dec 04 2026 Tomori Lab - 0.2.0-4
- Manage persistent systemd instance registrations from the CLI.
- Adopt existing Docker workloads and named network namespaces.

* Fri Dec 04 2026 Tomori Lab - 0.2.0-3
- Ship English and Korean netguard(1) manual pages.

* Fri Dec 04 2026 Tomori Lab - 0.2.0-2
- Add policy diff, kernel drop log queries and systemd instance checks.

* Fri Dec 04 2026 Tomori Lab - 0.2.0-1
- Add CLI control for packaged systemd service instances.

* Thu Dec 03 2026 Tomori Lab - 0.1.0-5
- Ship opt-in systemd templates and native and rootless workload examples.
- Stop loaded instances of the packaged templates on final removal.

* Thu Dec 03 2026 Tomori Lab - 0.1.0-4
- Ship the project copyright notice and the Rust runtime notices.

* Thu Dec 03 2026 TomoriLab - 0.1.0-3
- Preserve administrator tables and verify the current policy on migration.

* Thu Dec 03 2026 TomoriLab - 0.1.0-2
- Use the new NetGuard nftables table and report an empty live ruleset.

* Thu Dec 03 2026 TomoriLab - 0.1.0-1
- Package the NetGuard CLI and example network policies.
