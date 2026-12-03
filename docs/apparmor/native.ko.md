# systemd 서비스에 AppArmor 적용

[English](native.md)

가드와 애플리케이션의 drop-in 설정은 기존 systemd 유닛에 AppArmor 실행 조건을 추가한다. 검증 스크립트는 임시 유닛을 `/run/systemd/system` 아래에 설치한다. 실행 파일, 정책, 테스트용 Python 프로그램은 관리자 소유의 `/opt/netguard-native-demo`에 설치한다. 이 경로에서 파일을 실행할 수 있어야 하며 모든 파일은 신뢰할 수 있는 로컬 파일시스템에 두어야 한다. 같은 이름의 데모 유닛, 배포 디렉터리 또는 이미 로드된 프로파일이 있으면 검증을 중단한다. [가드 설정](../../deploy/apparmor/native/guard.conf) · [애플리케이션 설정](../../deploy/apparmor/native/app.conf) · [systemd 유닛 가이드](../systemd/native.ko.md)

AppArmor가 활성화된 Debian에서 프로젝트 루트로 이동한 뒤 바이너리를 빌드하고 검증 스크립트를 실행한다. nftables, `apparmor_parser`, systemd, Python 3, util-linux가 필요하며 커널 로그 또는 감사 로그를 읽을 수 있어야 한다.

```bash
cargo build --locked --release
sudo tests/system/apparmor-native.sh "$(realpath target/release/netguard)"
```

스크립트는 빌드한 바이너리로 가드와 에코 서비스에 사용할 프로파일을 각각 생성한다. 두 프로파일을 커널에 로드하고 서비스를 시작한 뒤 각 프로세스의 AppArmor 레이블을 읽고 두 프로세스가 같은 전용 네트워크 네임스페이스를 사용하는지 확인한다. 가드는 `CAP_NET_ADMIN` 권한으로 실행되며 정책을 확인한 뒤 systemd에 준비 완료를 알린다. 애플리케이션은 동적 UID로 실행되며 Linux capability를 갖지 않는다.

애플리케이션은 일반 사용자가 AppArmor 제한 없이 읽을 수 있는 모드 `0644`의 테스트 파일을 읽으려 시도한다. 검증이 통과하려면 로컬 TCP 요청에 응답해야 하고 파일 접근 거부 감사 기록에 애플리케이션 프로파일, 파일 경로와 PID가 함께 남아야 한다. 검증이 끝나면 스크립트가 로드한 프로파일, 임시 유닛과 데모 파일을 삭제한다.

drop-in 설정은 `AssertSecurity=apparmor`, `AppArmorProfile=`과 NetGuard가 요구하는 enforce 모드 레이블을 사용한다. 실제 배포에서는 파일 경로, 역할별 프로파일과 서비스의 capability를 워크로드에 맞춘다. 네트워크와 Unix 소켓에 적용할 수 있는 AppArmor 규칙은 커널이 지원하는 기능에 따라 달라진다. 트래픽의 목적지와 포트는 nftables가 제어한다. [AppArmor 프로파일 문법](https://manpages.debian.org/trixie/apparmor/apparmor.d.5.en.html) · [프로파일 로드](https://manpages.debian.org/trixie/apparmor/apparmor_parser.8.en.html) · [systemd 실행 정책](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#AppArmorProfile=)
