# NetGuard™

[English](README.md)

**NetGuard™ — container network policy enforcement**

NetGuard는 컨테이너의 네트워크 네임스페이스에 nftables 정책을 적용한다. 호스트 관리자가 프로파일로 수신·송신 규칙을 관리할 수 있다. rootless Docker에서는 호스트의 가드가 정책을 집행한다.

## 설치

Debian 13, Ubuntu 26.04 LTS, AlmaLinux 10.3에서는 [패키지 워크플로](https://github.com/TomoriLab/netguard/actions/workflows/packages.yml)의 성공한 실행에서 아키텍처에 맞는 패키지를 받는다. APT와 DNF 설치 명령은 [사용 가이드](docs/usage.ko.md#설치)에 있다. 두 패키지에는 [이름 있는 네트워크 네임스페이스](docs/systemd/native.ko.md)와 [rootful Compose 배포](docs/systemd/compose.ko.md)를 위한 systemd 유닛 템플릿이 들어 있다. 배포 설정을 마치면 [서비스 명령](docs/usage.ko.md#systemd-서비스-관리)으로 인스턴스를 등록·편집·제거하고 워크로드를 시작하거나 상태를 조회할 수 있다.

Linux 소스 디렉터리에서 실행한다. 빌드에는 Rust 2024 에디션을 지원하는 툴체인이 필요하고 정책 집행에는 `nft`가 필요하다.

```sh
cargo build --release --locked --offline
sudo install -m 0755 target/release/netguard /usr/local/bin/netguard
netguard --version
```

## 첫 정책 만들기

```sh
sudo netguard init
sudo netguard generate network --name api --egress tcp 198.51.100.8 443
netguard list
netguard validate @api
```

예시 주소를 서비스의 실제 목적지로 바꾼다. 생성기는 `/etc/netguard/api.policy`에 정책을 저장한다. 적용 전에는 `netguard render @api`로 규칙을 확인한다. 명령 목록은 `netguard --help`로, 패키지에 포함된 한국어 매뉴얼은 `LANGUAGE=ko man netguard`로 볼 수 있다.

기존 Compose 서비스의 정책은 `sudo netguard adopt compose PROJECT SERVICE --policy @api`로 검사한다. `--guard`를 붙이면 정책을 적용하고 컨테이너가 교체될 때 다시 적용한다. Docker 컨테이너는 `adopt container`로, 이름 있는 네트워크 네임스페이스는 `adopt netns`로 지정할 수 있다.

서비스 시작 전에는 `netguard service check compose demo`로 Compose 배포 설정을 확인한다. 운영 중에는 대상 네트워크 네임스페이스에서 `sudo netguard diff @api`로 적용된 규칙과 파일을 비교하고 호스트에서 `sudo netguard logs --direction out`으로 송신 차단 기록을 조회한다.

## 문서

- [정책 문법, 커널 차단 로그와 테스트](docs/usage.ko.md)
- [systemd 서비스](docs/systemd/native.ko.md) · [Docker Compose와 systemd](docs/systemd/compose.ko.md) · [rootless Docker](docs/systemd/rootless-docker.ko.md)
- [AppArmor와 systemd](docs/apparmor/native.ko.md) · [AppArmor와 Docker Compose](docs/apparmor/compose.ko.md)
- [SELinux와 Docker Compose](docs/selinux/compose.ko.md)

## 라이선스

GNU General Public License 버전 2 전용(`GPL-2.0-only`). [License](LICENSE)

## AI-Generated Code Notice

Parts of this project were created with assistance from AI tools (e.g. large language models). All AI-assisted contributions were reviewed and adapted by maintainers before inclusion. If you need provenance for specific changes, please refer to the Git history and commit messages.
