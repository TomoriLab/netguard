# NetGuard 사용 가이드

[English](usage.md)

NetGuard는 네트워크 정책으로 컨테이너에 들어오고 나가는 트래픽을 제어한다. 컨테이너의 네트워크 네임스페이스에서 nftables로 이 정책을 적용한다. 같은 네임스페이스를 공유하는 프로세스에는 같은 네트워크 규칙이 적용된다. 앱과 가드 프로세스에 사용할 AppArmor 프로파일도 생성할 수 있다.

이 문서의 빌드·시험 명령은 저장소 최상위 디렉터리에서 실행한다.

## 설치

[패키지 워크플로](https://github.com/TomoriLab/netguard/actions/workflows/packages.yml)에서 설치할 커밋의 성공한 실행을 연다. **Artifacts**에서 배포판과 아키텍처에 맞는 압축 파일을 내려받아 푼다. 예를 들어 ARM64 Ubuntu에서는 `netguard-deb-aarch64`를 선택한다. 패키지 파일이 있는 디렉터리에서 해당 명령을 실행한다.

| 배포판 | 설치 명령 |
| --- | --- |
| Debian 13 또는 Ubuntu 26.04 LTS | `sudo apt install ./netguard_*_$(dpkg --print-architecture).deb` |
| AlmaLinux 10.3 | `sudo dnf install ./netguard-[0-9]*.$(uname -m).rpm` |

패키지 관리자가 `/usr/bin/netguard`와 의존 패키지인 nftables를 설치한다. 설치한 버전은 `/usr/bin/netguard --version`으로 확인한다. root 소유의 정책 디렉터리는 `/etc/netguard`다. 첫 정책은 `sudo netguard init`으로 만들고 대상 네트워크 네임스페이스에서 가드를 시작해 적용한다. 예제 정책은 `/usr/share/doc/netguard/examples/`에 있다. DEB의 저작권 파일은 `/usr/share/doc/netguard/copyright`에 있고 추가 고지는 `/usr/share/netguard/licenses/`에 있다. RPM의 고지는 `/usr/share/licenses/netguard/`에 있다.

DEB와 RPM에는 **netguard(1)** 명령 매뉴얼이 들어 있다. `man netguard`로 열면 시스템 언어 설정에 따라 표시된다. UTF-8 셸에서는 한국어 로케일이 설치되어 있지 않아도 `LANGUAGE=ko man netguard`로 한국어판을 열 수 있다. 소스 디렉터리에서는 `man -l docs/man/ko/netguard.1`로 한국어판을, `man -l docs/man/netguard.1`로 영어판을 읽을 수 있다. 이 명령에는 `man-db` 뷰어가 필요하다.

최소 설치 이미지에서는 패키지 관리자가 매뉴얼이나 번역을 생략할 수 있다. 페이지를 찾지 못하면 이미지의 문서 설치 설정에서 `/usr/share/man`을 허용한 뒤 NetGuard를 다시 설치한다. RPM에서는 `rpm --eval '%{_install_langs}'`로 설치 언어 설정을 확인한다. 한국어판을 설치하려면 허용 언어에 `ko`가 포함되어야 한다.

### systemd 서비스 관리

DEB와 RPM은 아래 systemd 유닛 템플릿을 설치한다. 서비스 유형과 인스턴스 이름을 함께 지정한다.

| 유형 | 인스턴스 | 준비할 항목 |
| --- | --- | --- |
| `netns` | [`netguard@NAME.service`](systemd/native.ko.md) | `/run/netns/NAME`에 고정한 워크로드 네트워크 네임스페이스와 root 소유 정책 `/etc/netguard/NAME.policy`. |
| `compose` | [`netguard-compose@NAME.service`](systemd/compose.ko.md) | Compose 플러그인이 있는 rootful Docker, 배포용 Compose 파일, 로컬 데몬에 적재한 이미지. 인스턴스별 설정은 `/etc/netguard/instances/NAME.env`에 둔다. |

`netguard service list`는 CLI로 등록했거나 systemd가 로드했거나 자동 시작하도록 설정한 인스턴스를 표시한다. `status`는 한 인스턴스의 systemd 상태와 자동 시작 여부를 보여준다. 두 명령 모두 `--json`을 지원한다. `logs`는 호출자의 저널 읽기 권한으로 해당 서비스의 기록을 조회한다. 새 메시지를 계속 보려면 `--follow`를 붙인다. 차단된 패킷은 [커널 로그](#차단-패킷의-커널-로그)에서 확인한다.

```sh
netguard service list --json
netguard service check compose demo --json
netguard service status compose demo
netguard service logs compose demo --follow
```

서비스를 시작하기 전에는 `netguard service check`로 패키지 유닛과 준비 상태를 검사한다. `netns`에서는 정책 파일과 고정한 네트워크 네임스페이스를 확인한다. `compose`에서는 Docker 유닛과 CLI, 시스템 Compose 플러그인, 소켓, 프로젝트 파일을 확인한다. 인스턴스 환경 파일의 `NETGUARD_PROJECT_DIR`도 읽는다. 파일 읽기 권한이 root에만 있으면 `sudo`로 검사한다. JSON의 `checks`에는 항목별 결과와 사유가 들어 있다. `fail`은 확인한 문제를, `unknown`은 권한이나 사용자 정의 설정 때문에 확인할 수 없는 항목을 뜻한다. 모든 항목이 `pass`이면 종료 코드가 0이다. Compose 검사는 파일과 실행 파일, 로컬 소켓을 점검한다. 프로젝트를 시작할 때는 데몬 응답과 이미지 준비 여부, 컨테이너 상태를 확인한다.

`netns` 인스턴스 이름은 정책 파일명에서 마지막 `.policy` 확장자를 뺀 이름이다. Compose 이름은 소문자 ASCII 영문자나 숫자로 시작하며 붙임표와 밑줄도 사용할 수 있다.

호스트 root는 패키지 템플릿에 이름 있는 인스턴스를 등록하고 설명과 시작 제한 시간(초)을 설정할 수 있다. 등록한 인스턴스는 처음 시작하기 전부터 목록에 표시된다. 정책 파일과 Compose 배포 파일은 위 표의 경로에 준비한다.

```sh
sudo netguard service create netns api --description 'API egress guard'
sudo netguard service edit netns api --start-timeout 45
netguard service status netns api --json
sudo netguard service edit netns api --reset-start-timeout
sudo netguard service remove netns api
```

같은 명령을 `compose`에도 쓸 수 있다. `create`, `edit`, `remove`는 인스턴스의 `/etc/systemd/system/<유닛>.d/50-netguard.conf`를 변경하고 systemd 설정을 다시 읽는다. 서비스 시작·중지와 부팅 시 자동 시작은 별도 명령으로 제어한다. `edit`은 지정한 필드만 바꾸며 `--reset-description`과 `--reset-start-timeout`은 각각 상위 설정값을 다시 사용하게 한다. `status --json`의 `registered`는 등록 여부이며 `description`, `start_timeout`은 다른 systemd 설정까지 반영된 실효 값이다.

제거하려면 먼저 인스턴스를 중지하고 자동 시작을 해제한다. `remove`의 대상은 NetGuard가 작성한 등록 파일이다. 정책, 네임스페이스, Compose 설정, 관리자의 다른 drop-in은 그대로 보존된다. 등록 제거 후에도 기존 배포는 패키지 템플릿과 이름으로 직접 시작할 수 있다.

호스트 root는 패키지 템플릿의 인스턴스에 `start`, `stop`, `restart`, `enable`, `disable`을 실행할 수 있다. `enable`과 `disable`은 부팅 시 자동 시작 여부를 설정한다. 지금 시작하거나 중지하려면 `--now`를 붙인다. 자동 시작 설정 후 기동에 실패하면 자동 시작 설정은 유지될 수 있다. `netguard service status`로 두 상태를 확인한다.

```sh
sudo netguard service enable netns api --now
sudo netguard service restart compose demo
sudo netguard service disable netns api --now
```

`netns` 가드를 중지하면 규칙 점검과 복구가 멈추고 현재 규칙은 네임스페이스에 남는다. `compose` 인스턴스를 중지하면 해당 Compose 프로젝트가 내려간다. rootless Docker 워크로드의 정책은 [호스트 root 가드](systemd/rootless-docker.ko.md)가 집행한다.

### 소스에서 빌드

Linux에서 Rust 2024 에디션을 지원하는 툴체인으로 빌드한다. WSL에서는 Linux 파일시스템에 체크아웃한다. 실행 파일 이름은 `netguard`다. 정책을 집행할 호스트에는 nftables의 `nft`가 필요하다. `NETGUARD_NFT`로 실행 파일을 지정할 때는 신뢰하는 ELF 바이너리를 사용한다. 해당 파일과 경로의 모든 디렉터리는 root 소유이고 다른 사용자가 쓸 수 없어야 한다. NetGuard는 제한된 환경 변수를 전달해 `nft`를 실행한다. 관리자는 직접 지정한 바이너리의 동적 로더와 공유 라이브러리, 내장 라이브러리 검색 경로도 신뢰할 수 있는지 확인해야 한다.

```sh
cargo build --release --locked --offline
sudo install -m 0755 target/release/netguard /usr/local/bin/netguard
netguard --version
netguard --help
```

## 기존 워크로드에 정책 적용

호스트 root로 `/etc/netguard`에 저장한 정책과 대상을 지정한다. 대상은 이름 있는 네트워크 네임스페이스, 실행 중인 Docker 컨테이너 또는 Compose 프로젝트의 서비스다. 네임스페이스에 진입하려면 `CAP_SYS_ADMIN`, nftables 작업에는 `CAP_NET_ADMIN`이 필요하다.

```sh
sudo netguard adopt netns api --policy @api
sudo netguard adopt container api-worker --policy @api --apply
sudo netguard adopt container api-worker --policy @api --status
sudo netguard adopt compose storefront api --policy @api --guard
```

기본 동작인 `--check`는 커널에서 규칙을 검증한다. `--apply`는 정책을 한 번 적용하고 `--status`는 현재 규칙과 지정한 정책을 비교한다. `--guard`는 포그라운드에서 2초 간격으로 대상을 확인해 변경된 규칙을 복구한다. 워크로드에 새 네임스페이스가 할당되면 그곳에 정책을 적용한다. 교체 직후에는 감시 프로세스가 새 대상을 확인하기 전에 패킷이 나갈 수 있다. 첫 패킷부터 보호해야 하는 환경에서는 정책 적용을 확인한 뒤 애플리케이션을 시작하도록 구성한다.

Compose 서비스에는 실행 중인 복제본이 하나 있어야 한다. 복제본이 여러 개면 각 컨테이너를 이름이나 ID로 지정한다. 교체 후에도 감시하려면 유지되는 컨테이너 이름이나 Compose 프로젝트와 서비스 이름을 사용한다. 컨테이너 ID는 해당 컨테이너에서만 유효하다. `network_mode: service:...` 또는 `container:...`를 쓰는 워크로드는 네임스페이스를 소유한 컨테이너를 지정한다. 같은 네임스페이스를 쓰는 모든 프로세스에 정책이 적용된다. 호스트 네트워크 모드는 지정할 수 없다.

로컬 rootless Docker를 사용하면 데몬 소유자의 숫자 UID를 지정한다.

```sh
sudo netguard adopt container api-worker --docker-uid 1000 --policy @api --check
```

NetGuard는 해당 사용자 권한으로 Docker에서 컨테이너를 조회하고 커널에서 네임스페이스 소유권을 확인한다. 컨테이너 식별 정보는 데몬이 제공하며 정책은 호스트 root 권한으로 집행한다.

부팅 후에도 감시하려면 rootful Docker 프로젝트가 실행되는 호스트의 `/etc/systemd/system/netguard-storefront.service`에 다음 유닛을 저장한다. `storefront`, `api`, `@api`를 운영 중인 프로젝트와 서비스 및 정책 이름으로 바꾼다. 애플리케이션은 Docker나 기존 워크로드 관리자가 부팅 시 시작하도록 구성한다.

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

감시 프로세스는 첫 정책을 검증한 뒤 systemd에 준비 완료를 알린다. 시작 시 실행 중인 대상 컨테이너가 없으면 systemd가 10초 후 다시 시도한다. 감시를 중지해도 현재 네임스페이스에 적용한 규칙은 유지된다.

## 첫 정책 만들기

운영 정책은 `/etc/netguard`에 저장한다.

```sh
sudo netguard init
sudo netguard generate network --name api --egress tcp 198.51.100.8 443
netguard list
netguard validate @api
```

첫 명령은 `/etc/netguard/starter.policy`를 만든다. 두 번째는 지정한 목적지의 TCP 443 송신만 추가한 `/etc/netguard/api.policy`를 만든다. 예시 주소는 실제 서비스 주소로 바꾼다. `@api`는 저장소 안의 `api.policy`를 가리킨다. 생성과 문법 검사는 트래픽을 변경하지 않는다. 일반 umask 022에서는 저장소가 0755, 운영 정책이 0644로 생성된다. root만 운영 정책을 쓰고 읽기 권한이 있는 사용자는 조회와 오프라인 검증을 수행할 수 있다.

초기화 명령을 다시 실행해도 기존 편집 내용은 유지된다. `--name`은 기존 파일을 덮어쓰지 않는다. 저장 없이 미리 보려면 이름을 생략한다. 관리자 권한 없이 초안을 만들 때는 `netguard init ./policies` 후 `netguard generate network --egress tcp 198.51.100.8 443 -o ./policies/api.policy`를 사용한다.

## 실제 연결 시험

로컬 Docker Engine, Compose와 Python 3가 있는 Linux에서 소스 디렉터리의 아래 명령을 실행한다. 빌드 단계에서는 기반 이미지를 내려받는다. 데모는 호스트 root로 실행하므로 실행 파일과 스크립트는 신뢰할 수 있는 디렉터리에 둔다.

```sh
./scripts/build-demo.sh
sudo ./demo.sh
```

데모는 sudo를 호출한 사용자의 rootless Docker 소켓이 있으면 그 소켓을 선택하고 그 외에는 로컬 rootful 소켓을 사용한다. 이미지가 없으면 묶음에서 불러온다. 임시 앱에서 HTTP 8080 응답과 8081 차단을 검사한 뒤 데모 컨테이너와 네트워크를 정리한다. 불러온 이미지는 다음 실행에서 재사용한다. rootless Docker에서도 정책은 호스트 root가 집행한다. 모드를 지정하려면 `sudo ./demo.sh --rootless USER` 또는 `sudo ./demo.sh --rootful`을 사용한다. rootless 계정은 배포 묶음을 읽고 경로를 탐색할 수 있어야 한다.

가드 이미지의 `/usr/share/doc/netguard/`에는 프로젝트 저작권 고지, GPL 원문, 바이너리에 링크한 Rust와 musl의 고지가 들어 있다. 독립 실행 파일 `bin/netguard`를 배포할 때는 `bin/netguard-licenses.tar.gz`를 함께 제공한다.

오프라인 이미지 묶음에는 BusyBox와 nftables를 포함한 Debian 패키지도 들어 있다. 묶음을 재배포할 때는 각 고지를 보존하고 소스 제공 의무가 있는 바이너리에 대응하는 소스를 제공한다. 고정한 BusyBox 이미지의 빌드 파일에서 원본 소스, 적용한 패치, 아키텍처별 `.config` 생성 절차를 확인할 수 있다. [amd64 빌드 파일](https://github.com/docker-library/busybox/blob/066dbf90090ab2dbb905310fac2fa10ea39a7ba6/latest-1/glibc/Dockerfile.builder) · [arm64 빌드 파일](https://github.com/docker-library/busybox/blob/b6edf7d5c5200d629d7c3f7758293a3675471dde/latest-1/glibc/Dockerfile.builder) · [BusyBox 라이선스](https://busybox.net/license.html)

Debian 구성 요소는 아래 명령으로 빌드한 이미지의 소스 패키지 이름과 버전을 확인한다. 같은 버전을 보관하는 Debian 소스 저장소를 활성화한 뒤 `apt-get source PACKAGE=VERSION`으로 필요한 버전을 받는다.

```sh
docker run --rm --entrypoint dpkg-query netguard-local/netguard:0.2.0 \
    -W -f='${source:Package}=${source:Version}\n' | sort -u
```

## 자주 쓰는 명령

| 하려는 일 | 명령 |
| --- | --- |
| 생성기 인자와 예제 보기 | `netguard generate network --help` |
| 네트워크 정책 목록을 JSON으로 받기 | `netguard list --json` |
| 저장한 AppArmor 프로파일 조회 | `netguard list --apparmor` |
| 앱의 AppArmor 프로파일 파일 만들기 | `sudo netguard generate apparmor app web-reader /usr/local/bin/web-reader --read /etc/web-reader/config --tcp4 --name web-reader` |
| 가드의 SELinux 모듈 소스 생성 | `sudo netguard generate selinux guard --name netguard_guard` |
| 저장한 SELinux 모듈 소스 조회 | `netguard list --selinux` |
| 격리된 네임스페이스에서 커널 호환성 검사 | `sudo unshare --net netguard doctor @api` |

정책을 실제 서비스에 적용하려면 아래 배포 방식에서 해당 경로를 선택한다. `apply`, `guard`, `migrate`는 **호출한 네트워크 네임스페이스**의 테이블을 바꾸므로 호스트 셸에서 데모용 기본 차단 정책을 적용하면 호스트 통신에도 영향을 준다. 실제 정책과 가드 실행 파일은 관리자 소유 경로에 배포한다. @NAME으로 집행하면 이름이 가리키는 파일과 상위 디렉터리의 소유권 및 쓰기 권한을 확인한다. 가드의 자동 재적용 때도 같은 검사를 수행한다. `NETGUARD_REQUIRE_TRUSTED_POLICY=1`을 설정하면 실제 집행에서 전체 경로에도 정규 파일·root 소유권·심볼릭 링크 검사를 적용한다. Compose systemd 유닛은 이 설정을 사용한다. 독립 실행 데모는 전체 경로와 설정값 0을 사용한다.

## 정책 문법과 실행 권한

네트워크 생성기는 양방향 기본 차단으로 시작하고 명시한 규칙만 추가한다. 주소와 포트를 컴파일러로 검증하고 이름을 지정하면 저장소의 새 파일에 쓴다. 기존 정책을 갱신할 때는 `-o`로 다른 이름의 파일을 생성하고 그 내용을 검토한 뒤 교체한다. `--loopback`, `--neighbor-discovery`와 `--no-log`를 지원한다. 수신의 주소는 출발지, 송신의 주소는 목적지다. 포트는 두 방향 모두 목적지 포트다. 초기 연결과 응답 처리는 conntrack을 사용하므로 정책을 좁혀도 이미 성립한 TCP 세션은 유지될 수 있다.

AppArmor 생성기는 명시한 실행 파일, 파일 접근과 소켓 종류로 앱 프로파일을 만든다. 일반 앱 프로파일은 설치된 AppArmor의 `abstractions/base`도 포함한다. 가드와 예제 서버에는 `generate apparmor guard|echo PROFILE DEPLOYMENT_DIRECTORY`로 검증한 템플릿을 사용할 수 있다. 이름과 경로는 입력값이다. `--name web-reader`는 `/etc/netguard/web-reader.apparmor` 파일을 만든다. AppArmor 커널 로드는 별도 단계다. 가드가 실행 디렉터리 밖의 정책 파일을 읽어야 할 때는 다음처럼 필요한 파일 경로를 지정한다.

```sh
sudo netguard generate apparmor guard web-guard /opt/netguard/bin \
    --policy /etc/netguard/api.policy --name web-guard
```

생성기 출력은 앱이 실제 사용하는 라이브러리·데이터 경로와 대조한 후 해당 호스트에서 로드하고 정상/거부 경로를 각각 확인한다.

| 명령 | 의미 |
| --- | --- |
| `list [DIR]`, `list --json [DIR]` | 지정 디렉터리의 .policy 파일을 이름순으로 표시한다. 각 파일의 문법 검증 결과와 오류를 포함한다. 디렉터리를 생략하면 NETGUARD_POLICY_DIR 또는 /etc/netguard를 선택한다. `/etc/netguard` 최상위 정책에는 실제 `@name` 집행과 같은 정규 파일·root 소유권 검사를 적용한다. 지정한 다른 디렉터리와 이전 `policies.d` 항목에는 문법 검사를 적용한다. 기본 시스템 저장소에서는 이전 policies.d 디렉터리의 네트워크 정책도 목록에 포함한다. 이전 파일을 직접 지정할 때는 출력된 경로를 사용한다. 잘못된 파일이 하나라도 있으면 전체 목록 출력 후 실패한다. |
| `init [DIR]`, `validate POLICY...` | 시작 정책을 만들거나 하나 이상의 정책 파일을 오프라인에서 검사한다. |
| `generate`, `render POLICY` | 정책 파일을 생성하거나 빈 네임스페이스에 새 테이블을 만드는 nftables 트랜잭션을 출력한다. 일반 사용자가 오프라인에서 실행할 수 있다. |
| `check POLICY`, `doctor [POLICY]` | 현재 네임스페이스에서 정책 트랜잭션을 변경 없이 커널로 검증한다. |
| `apply POLICY` | NetGuard가 관리하는 `inet netguard` 테이블을 한 트랜잭션으로 설치하거나 갱신한다. |
| `migrate POLICY` | 기존 NetGuard 테이블의 규칙이 지정한 정책과 일치하면 새 버전으로 이전한다. |
| `list --live` | 현재 네트워크 네임스페이스의 NetGuard 테이블을 출력한다. 테이블이 없으면 안내 문구를 출력하고 종료 코드 0을 반환한다. 컨테이너 정책을 확인하려면 가드의 네트워크 네임스페이스에서 실행한다. 저장된 정책 파일은 `netguard list`로 조회한다. |
| `status POLICY` | 현재 적용된 규칙을 정책 파일과 비교한다. 테이블이 없거나 규칙이 다르면 0이 아닌 종료 코드를 반환한다. |
| `diff POLICY` | 대상 네트워크 네임스페이스에서 호스트 root로 실행한다. 실제 규칙은 `-`, 파일이 요구하는 규칙은 `+`로 표시한다. 테이블 누락, 이전 버전의 테이블, 소유권 표식 누락도 구분한다. 종료 코드는 일치하면 0, 차이가 있으면 1, 권한 부족이나 입력 오류로 비교에 실패하면 2다. |
| `guard POLICY` | 최초 적용·확인 후 systemd READY=1을 전송한다. 2초마다 정책 변경과 규칙 손실을 점검한다. 잘못된 파일 변경에는 마지막 정상 정책을 유지한다. |
| `lsm-status PROFILE` | 현재 프로세스가 해당 AppArmor 프로파일의 enforce 모드인지 확인한다. |
| `lsm-status --selinux TYPE` | 시스템이 enforcing 모드이며 현재 프로세스의 SELinux 타입이 기대값과 일치하는지 확인한다. |

## 기존 정책 이전

기존 가드를 중지한다. 두 테이블의 규칙을 편집하는 다른 서비스나 스크립트도 이전이 끝날 때까지 중지한다. 테이블 안의 규칙만 변경하면 테이블 핸들이 그대로 유지되므로 정책을 비교한 뒤 트랜잭션이 실행되기 전에 규칙이 바뀔 수 있다. 워크로드가 사용 중인 네트워크 네임스페이스에서 호스트 root 권한으로 다음 명령을 실행한다. `@api` 자리에는 현재 적용된 정책을 지정한다. 기존 가드를 중지할 때 네임스페이스도 사라지는 배포에서는 새 네임스페이스에서 저장된 정책으로 새 가드를 시작한다. 커널은 이전 네임스페이스를 제거할 때 그 안의 테이블도 제거한다.

```sh
sudo netguard list --live
sudo netguard migrate @api
sudo netguard status @api
```

기존 `inet netguard_lab` 테이블의 규칙이 정책과 일치하면 한 트랜잭션에서 동일한 규칙을 `inet netguard`에 설치하고 NetGuard 소유 표시를 붙인 뒤 기존 테이블을 제거한다. 이전을 마친 테이블의 규칙이 여전히 일치하면 명령을 다시 실행해도 성공한다. 확인 후 새 가드를 시작하거나 변경한 정책을 적용한다.

시험 배포 버전은 소유 표시가 없는 `inet netguard` 테이블을 만들 수 있다. NetGuard가 만든 테이블인지 확인한 뒤 `migrate`를 실행한다. 전체 규칙이 지정한 정책과 일치할 때만 관리 대상으로 등록한다. `inet netguard_lab`과 `inet netguard`가 함께 있으면 `migrate POLICY`는 두 테이블 모두 지정한 정책과 일치할 때만 이전한다. 테이블이 없거나 규칙이 다르면 이전을 중단한다. 다른 방화벽이 소유한 테이블은 보존하고 NetGuard용 네트워크 네임스페이스를 따로 사용한다.

`check`, `apply`, `guard`는 소유 표시가 없는 `inet netguard` 테이블을 만나면 중단한다. 정책과 일치하는 기존 `inet netguard_lab` 테이블만 있을 때 `check`는 이전 가능 여부를 검사하고 `apply`와 `guard`는 자동으로 이전한다.

네이티브 AppArmor 예제를 수동 설치했다면 AppArmor 프로파일과 systemd 드롭인 양쪽에서 이름을 `netguard-native-guard`와 `netguard-native-echo`로 변경한다. 갱신한 프로파일을 로드하고 `sudo systemctl daemon-reload`를 실행한 뒤 `netguard-native-guard.service`와 `netguard-native-app.service`를 재시작한다.

## 배포 방식

| 환경 | 배포·검증 경로 |
| --- | --- |
| 일반 systemd 서비스 | `deploy/systemd/native/`의 가드와 앱 유닛을 조합한다. PrivateNetwork는 루프백만 제공한다. 외부 통신이 필요한 네임스페이스는 인터페이스를 준비한 뒤 NetworkNamespacePath로 지정한다. |
| rootful Docker | 아래 오프라인 데모 또는 패키지의 `netguard-compose@NAME.service` 인스턴스를 사용한다. 사이드카만 NET_ADMIN을 갖는다. |
| rootless Docker | 패키지는 호스트 도우미와 Compose 예제를 `/usr/share/netguard/examples/systemd/rootless-workload/`에 설치한다. [rootless Docker 사용 가이드](systemd/rootless-docker.ko.md)를 참고한다. 일반 사용자가 앵커를 만들고 호스트 관리자가 정책을 적용한 뒤 앱을 시작한다. rootless 데몬의 소유자와 배포 제어자를 신뢰하는 구성이다. |
| AppArmor 강제 | `deploy/apparmor/native/` 또는 `deploy/apparmor/compose/`를 사용한다. 프로파일을 먼저 적재하고 실제 실행 라벨을 확인한다. 호스트 가드에서 NETGUARD_REQUIRE_APPARMOR를 지정하면 요구한 라벨이 enforce 모드가 아닐 때 집행을 거부한다. |
| SELinux 가드 | [rootful Docker 배포](selinux/compose.ko.md)의 모듈을 적재하고 전용 `netguard_guard_t` 타입을 확인한다. |

rootless 컨테이너의 UID 0 또는 NET_ADMIN만으로는 NetGuard를 집행할 수 없다. rootless 예제의 호스트 도우미는 대상 네임스페이스의 소유 UID를 확인하고 열린 파일 디스크립터로 고정한 다음 네트워크 네임스페이스만 바꾼다. 앵커를 교체할 때는 앱을 먼저 멈추고 새 가드의 준비 상태를 확인한 뒤 다시 시작한다. 임의의 앱부터 기동하는 절차나 악의적인 rootless 데몬 운영자에 대한 격리를 보장하지 않는다.

rootful Docker 오프라인 데모는 내부 전용 브리지 `192.0.2.0/28`을 사용한다. 아래는 x86_64 예시다. AArch64에서 빌드한 이미지 묶음의 파일명은 `linux-arm64.tar.gz`로 끝난다.

```sh
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.2.0-linux-amd64.tar.gz
sudo docker --host unix:///run/docker.sock compose -p netguard-demo -f compose.yaml -f compose.release.yaml up --no-build --pull never --wait
sudo docker --host unix:///run/docker.sock compose -p netguard-demo -f compose.yaml -f compose.release.yaml exec -T guard netguard list --live
sudo docker --host unix:///run/docker.sock compose -p netguard-demo -f compose.yaml -f compose.release.yaml down
```

## 차단 패킷의 커널 로그

`input log-drops`와 `output log-drops`는 각 체인에서 기본 차단 정책까지 도달한 패킷을 커널 경고 수준으로 기록한다. 방향별 로그 한도는 분당 5건이며 초기 버스트는 10건이다. 로그 한도에 도달해도 패킷은 계속 차단된다.

호스트에서 `netguard logs`를 실행하면 현재 부팅의 `/dev/kmsg` 버퍼에 남아 있는 NetGuard 차단 기록을 읽는다. 기본값은 최근 50건이며 `--lines`로 0~1000건을 지정할 수 있다. `in`과 `out`은 정책을 적용한 네트워크 네임스페이스 기준이다. 여러 컨테이너가 함께 기록될 수 있으므로 출발지·목적지 주소와 포트를 확인한다. 커널 로그 읽기 권한이 필요하다.

```sh
sudo netguard logs --direction out --lines 20
sudo netguard logs --lines 0 --follow
```

컨테이너의 연결 시간이 초과됐는데 `dmesg`에 로그가 없다면 호스트의 초기 네트워크 네임스페이스에서 다음 값을 확인한다. Docker Engine을 WSL 2 배포판 안에서 실행한다면 해당 배포판의 호스트 셸에서 확인한다.

```sh
sysctl net.netfilter.nf_log_all_netns
```

기본값 `0`에서는 다른 네트워크 네임스페이스의 규칙에 `log`가 있어도 패킷 로그가 호스트 커널 버퍼에 기록되지 않는다. 현재 부팅 동안 새 차단 로그를 보려면 호스트 관리자가 **모든 네트워크 네임스페이스**의 로깅을 허용해야 한다. 다른 워크로드가 기록하는 IP 주소와 포트도 같은 커널 버퍼에 표시될 수 있다. [Linux 커널 netfilter 문서](https://docs.kernel.org/networking/netfilter-sysctl.html)

```sh
sudo sysctl -w net.netfilter.nf_log_all_netns=1
```

아래 명령으로 새 로그 수신을 시작한 뒤 다른 터미널에서 차단 대상에 다시 접속한다. 설정을 켜기 전에 차단된 패킷은 소급해서 기록되지 않는다. [Compose 데모](systemd/compose.ko.md#차단된-연결-확인)에서는 같은 서버가 두 포트에서 요청을 받는다.

```sh
sudo dmesg --follow-new | grep --line-buffered -F '[NETGUARD DROP'
```

systemd 호스트에서는 `sudo journalctl -k -b -g 'NETGUARD DROP'`으로 현재 부팅에서 기록된 패킷 로그를 확인한다. Compose 유닛 저널에서는 서비스 시작과 종료 기록을 확인할 수 있다.

시험 전 값이 `0`이었다면 `sudo sysctl -w net.netfilter.nf_log_all_netns=0`으로 복원한다. 재부팅 후에도 로그가 필요하면 관리자가 호스트의 `/etc/sysctl.d/90-netguard-logging.conf`에 `net.netfilter.nf_log_all_netns = 1`을 설정한다.

## 소스와 테스트

| 디렉터리 | 역할 |
| --- | --- |
| `src/network_policy/` | 네트워크 정책 문법, 생성과 nftables 규칙 변환 |
| `src/apparmor/` | AppArmor 프로파일 생성 |
| `src/selinux/` | SELinux 모듈과 실행 모드·타입 검사 |
| `src/policy_store/` | 프로파일 저장, 이름 조회와 목록 출력 |
| `src/enforcement/` | 호스트 권한 확인, nftables 집행과 상태 검사 |
| `src/cli/` | 하위 명령과 도움말 |
| `tests/unit/` | 도메인별 Rust 단위 테스트 |
| `tests/system/` | 네트워크 네임스페이스, systemd, Docker, AppArmor, SELinux와 커널 로그 통합 시험 |

GitHub Actions는 푸시나 PR에서 `README.md`, `README.ko.md` 또는 `docs/` 아래의 Markdown 파일만 변경되면 경로만 확인하고 빌드·테스트·패키징을 건너뛴다. PR에서는 전체 변경을 비교하므로 코드 변경 뒤에 문서 커밋을 추가해도 테스트를 실행한다. 수동 실행 시에는 선택한 워크플로의 테스트를 모두 실행한다.

그 밖의 변경에서는 Ubuntu 26.04 LTS의 x86_64 및 AArch64 네이티브 러너에서 단위 테스트를 실행한다. PR과 `main` 푸시에서 [Linux 런타임 워크플로](../.github/workflows/runtime.yml)는 두 아키텍처의 정책 저장소, 패킷 필터링, 가드의 규칙 복구, 커널 차단 로그, systemd 서비스를 시험한다. [AppArmor enforcing 워크플로](../.github/workflows/apparmor.yml)는 두 아키텍처에서 systemd 서비스에 프로파일을 적용하고 x86_64에서 rootful Docker Compose의 접근 거부를 검증한다. x86_64 Docker 작업은 rootful Compose와 rootless 워크로드용 호스트 가드를 실행하고 네임스페이스 교체 뒤 정책을 검증한다. [SELinux VM 작업](../.github/workflows/runtime.yml)은 x86_64 AlmaLinux 10.3 VM을 enforcing 모드로 부팅해 HTTP 연결 허용·차단과 커널의 파일 읽기 거부를 확인한다.

로컬 Rust 검사는 다음 명령으로 실행한다.

```sh
cargo test --locked --offline --all-targets
cargo fmt --all --check
cargo clippy --all-targets --locked --offline -- -D warnings
```

네트워크 네임스페이스와 정책 집행을 확인하려면 릴리스 빌드 뒤 아래 시험을 실행한다. 아래 옵션을 사용하면 커널 로그 시험이 호스트 설정을 일시 변경하고 종료 시 원래 값으로 복원한다. 실행하기 전에 위의 로그 설정을 확인한다.

```sh
sudo bash tests/system/netns.sh "$(realpath target/release/netguard)"
sudo python3 tests/system/drop-logging.py "$(realpath target/release/netguard)" --temporary-host-opt-in
```

`netguard status`는 NetGuard 테이블을 검사한다. 실제 서비스의 접근성은 앱 연결로 별도 확인한다.
