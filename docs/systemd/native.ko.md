# 네이티브 systemd 서비스 그룹

[English](native.md)

systemd가 PID 1로 실행되는 Linux에서 저장소 루트를 기준으로 예제를 실행한다.

```sh
cargo build --locked --release
sudo tests/system/native-unit.sh "$(realpath target/release/netguard)"
```

이 스크립트는 systemd 시스템 관리자를 사용한다. systemd가 PID 1이어야 하며 준비 알림을 지원하는 NetGuard 실행 파일, nftables, iproute2, util-linux, Python 3가 필요하다. 실행 계정에는 전용 네임스페이스와 런타임 유닛을 만들 권한이 있어야 한다. 기존 데모 유닛을 발견하면 실행을 중단한다. 시험용 파일은 root 소유로 `/opt/netguard-native-demo`에 두고 유닛은 `/run/systemd/system`에 설치한다. 시험이 끝나면 서비스를 중지하고 유닛, 네임스페이스의 임시 바인드 마운트와 복사한 실행 파일을 제거한다. 부팅 시 자동 시작은 설정하지 않는다.

## 유닛 연동

[가드 유닛](../../deploy/systemd/native/netguard-native-guard.service)과 [애플리케이션 유닛](../../deploy/systemd/native/netguard-native-app.service)을 한 쌍으로 사용한다. 실제 서비스에서는 그룹별 이름을 정하고 실행 파일과 정책을 관리자가 소유한 배포 경로에 둔다. Python 에코 서버 명령은 실제 애플리케이션 명령으로 교체한다. 워크로드의 capability bounding set은 비어 있고 가드에는 `CAP_NET_ADMIN`만 허용된다. 독립적으로 정책을 적용할 그룹마다 별도의 네트워크 네임스페이스가 필요하다.

예제 유닛은 `ProtectSystem=strict`로 호스트 파일시스템을 읽기 전용으로 만들고 `ProtectHome=yes`로 홈 디렉터리를 숨긴다. `/tmp`를 분리하고 커널 설정, 모듈과 컨트롤 그룹의 변경을 차단하며 `UMask=0077`을 적용한다. 예제 에코 서버는 시험용 파일을 읽기만 하므로 쓰기 경로가 필요하지 않다. 실제 앱이 데이터를 기록한다면 필요한 경로만 `StateDirectory=` 또는 범위를 좁힌 `ReadWritePaths=`로 허용한다. 설정과 정책 파일은 관리자 소유의 읽기 전용 경로에 둔다. 홈 디렉터리의 파일이 필요한 서비스는 `ProtectHome=yes`의 접근 제한을 고려해 파일 경로를 별도로 설계해야 한다. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#ProtectSystem=)

* `Type=notify`를 사용하면 가드가 초기 정책을 적용하고 검사한 뒤 `READY=1` 데이터그램을 보낼 때까지 유닛이 시작 완료 상태로 넘어가지 않는다. `After=`는 가드가 시작된 뒤 워크로드를 기동하게 한다. 초기 정책이 잘못되면 의존 유닛의 시작도 실패한다. [systemd.service](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html#Type=)
* 두 유닛 모두 `PrivateNetwork=yes`를 요청한다. 애플리케이션은 `JoinsNamespaceOf=`로 가드의 네임스페이스에 합류한다. 두 프로세스는 외부 인터페이스가 없는 루프백 네트워크를 공유한다. 파일시스템 경로를 사용하는 Unix 소켓에는 여전히 접근할 수 있다. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#PrivateNetwork=) · [systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#JoinsNamespaceOf=)
* `BindsTo=`와 `After=`를 함께 사용하면 가드가 예기치 않게 종료될 때 앱도 중지된다. `PartOf=`는 관리자가 요청한 가드 재시작을 앱에도 전파한다. 앱을 시작하면 가드도 함께 기동한다. 가드가 비정상 종료됐을 때는 애플리케이션 유닛을 시작해 두 서비스를 복구한다. 재시작 후 앱이 활성 상태이고 실제 요청을 받는지 확인한다. [systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#BindsTo=)

그룹에 외부에서 접근할 수 있는 인터페이스가 필요하면 전용 네트워크 네임스페이스를 만들고 인터페이스와 주소, 필요한 경로를 설정한다. 네임스페이스 핸들을 관리자가 제어하는 고정 경로에 바인드 마운트한다. 검증 스크립트의 예제처럼 두 서비스의 `NetworkNamespacePath=`에 이 경로를 지정한다. 스크립트는 재시작 후 두 서비스가 고정한 네임스페이스에 다시 합류하고 인터페이스를 계속 사용할 수 있는지 확인한다. 네임스페이스 핸들이 없으면 서비스가 시작되지 않는다. 시험에서는 전용 피어 하나를 제공한다. 실제 외부 라우팅, DNS, NAT와 호스트를 통한 외부 노출은 배포 환경에서 설정한다. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#NetworkNamespacePath=)

## 검증

Debian에서 systemd 257.13으로 스크립트를 실행해 확인한 결과다.

| 시험 조건 | 관찰 결과 |
| --- | --- |
| 잘못된 초기 정책 | 가드 시작이 실패했고 의존 앱에 PID가 할당되지 않았다. |
| 파일시스템 격리 | 실행 중인 가드의 마운트 네임스페이스에서 배포 정책 옆에 파일을 만들려고 하자 읽기 전용 파일시스템 오류가 발생했다. |
| 전용 서비스 그룹 | 가드와 앱이 PID 1과 다른 네트워크 네임스페이스를 공유했다. 인터페이스는 루프백뿐이었다. TCP 요청에 앱이 응답 데이터를 보냈다. |
| 관리자가 가드를 재시작 | 새 앱 프로세스가 가드의 현재 네임스페이스에 합류했다. |
| 가드 프로세스 강제 종료 | 앱이 중지됐다. 앱을 시작하자 두 유닛이 모두 기동했다. 가드를 명시적으로 중지해도 앱이 함께 중지됐다. |
| 고정한 네임스페이스와 실제 수신 소켓 두 개 | 격리된 veth 피어가 TCP 18080에서 응답을 받았고 TCP 18081에서는 시간 초과가 발생했다. 재시작 후에도 같은 결과가 나왔고 고정한 네임스페이스의 inode도 같았다. |

이 시험은 로컬 시스템 유닛의 수명 주기와 특권 없이 실행되는 앱 프로세스를 다룬다. 소켓 활성화 방식으로 수신 소켓을 상속하는 서비스는 해당 소켓 유닛이 사용할 네임스페이스도 함께 설계해야 한다. [systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#NetworkNamespacePath=)
