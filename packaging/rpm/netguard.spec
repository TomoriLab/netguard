Name:           netguard
Version:        0.1.0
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
Requires:       nftables

%description
NetGuard applies ingress and egress policies inside a workload's Linux network
namespace using nftables. Administrators can generate and validate policies,
inspect live rules, and run a guard to reconcile a workload's rules over time.

%prep
%setup -q

%build
export CARGO_PROFILE_RELEASE_DEBUG=2
cargo build --release --locked --offline

%install
install -Dpm 0755 target/release/netguard %{buildroot}%{_bindir}/netguard
install -dm 0755 %{buildroot}%{_sysconfdir}/netguard
sh packaging/licenses/install-rust-notices.sh rpm %{buildroot}%{_licensedir}/%{name}/rust

%check
cargo test --all-targets --locked --offline

%files
%license LICENSE NOTICE
%license %{_licensedir}/%{name}/rust
%doc examples
%{_bindir}/netguard
%dir %attr(0755,root,root) %{_sysconfdir}/netguard

%changelog
* Thu Dec 03 2026 Tomori Lab - 0.1.0-4
- Ship the project copyright notice and the Rust runtime notices.

* Thu Dec 03 2026 TomoriLab - 0.1.0-3
- Preserve administrator tables and verify the current policy on migration.

* Thu Dec 03 2026 TomoriLab - 0.1.0-2
- Use the new NetGuard nftables table and report an empty live ruleset.

* Thu Dec 03 2026 TomoriLab - 0.1.0-1
- Package the NetGuard CLI and example network policies.
