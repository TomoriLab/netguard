# 호스트가 관리하는 NetGuard와 rootless Docker 워크로드

[English](rootless-docker.md)

앱과 네트워크 네임스페이스를 유지하는 앵커 컨테이너는 사용자 계정의 rootless Docker 데몬에서 모든 capability를 제거한 상태로 실행된다. 별도의 호스트 관리자가 앵커를 선택하고 그 네트워크 네임스페이스 안에서 NetGuard를 호스트 root로 실행한다. 이 구성은 rootless 데몬 소유자와 배포 제어자를 신뢰한다. 데몬 소유자의 행동을 정책으로 통제하지 않으며 관리자가 조율하지 않은 재시작 후의 가용성을 보장하지 않는다.

## 격리된 환경에서 검증

rootless Docker 데몬을 소유한 계정으로 신뢰할 수 있는 Linux 배포 묶음의 루트에서 예제를 실행한다. Docker Compose, Python 3, nftables와 util-linux가 필요하다. 소스를 체크아웃했다면 먼저 `scripts/build-demo.sh`를 실행해 바이너리와 이미지를 준비한다.

```sh
sudo ./demo.sh --rootless "$(id -un)"
```

[검증 스크립트](../../tests/system/rootless-workload.sh)는 해당 사용자의 권한으로 Docker 데몬에 접근한다. 호스트 root로 별도의 가드를 기동하고 네임스페이스 앵커를 교체하기 전후에 수신 포트 두 개를 시험한다. 시험이 끝나면 임시 프로젝트를 정리한다. 실행 스크립트는 필요할 때 배포 묶음의 이미지를 불러온다.

## 두 단계 배포

1. rootless 데몬 소유자는 [rootless 워크로드 예제](../../deploy/systemd/rootless-workload/compose.yaml)의 `docker compose -f deploy/systemd/rootless-workload/compose.yaml up -d --wait anchor upstream` 명령으로 앵커와 시험용 업스트림만 시작한다. 보호할 앱에는 별도의 Compose 프로파일이 지정돼 있어 아직 시작되지 않는다. 소유자는 선택한 앵커의 PID를 호스트에서 보이는 값으로 관리자에게 전달한다.
2. 관리자는 선택한 워크로드와 UID, PID를 확인한다. 신뢰할 수 있는 배포 바이너리와 [네임스페이스 도우미](../../deploy/systemd/rootless-workload/enter-guard.py), 정책을 root 소유의 보호된 경로에 설치하고 도우미를 감독하에 실행한다. 아래는 도우미 실행 예제다.

   ```sh
   python3 /opt/netguard/enter-guard.py --uid "$OWNER_UID" --pid "$ANCHOR_PID" \
       --binary /opt/netguard/bin/netguard --policy /etc/netguard/group.policy --action guard
   ```

   도우미는 커널이 기록한 네임스페이스 소유권을 확인하고 파일 디스크립터로 선택한 네임스페이스를 고정한다. 소유권만으로 식별할 수 있는 대상은 사용자 계정까지이므로 신뢰할 수 있는 운영자가 Compose 워크로드를 직접 선택한다. NetGuard는 정책 테이블을 적용한 뒤 준비 완료를 알린다. systemd 알림 또는 `tests/system/rootless-workload.sh`에 나온 절차로 가드가 실행 중이고 같은 앵커에서 `--action status`가 성공하는지 확인한다.
3. 준비 완료를 확인한 뒤 소유자는 `docker compose -f deploy/systemd/rootless-workload/compose.yaml --profile protected up -d --no-deps app`으로 앱을 시작한다. 앱은 `network_mode: service:anchor` 설정에 따라 보호 대상 네임스페이스에 합류한다. 배포 제어자는 이 두 단계의 순서를 지켜야 한다. 앱만 직접 시작하면 호스트 가드의 준비 상태를 확인하지 않는다.
4. 앵커를 교체할 때는 앱을 중지하고 제거한 뒤 기존 가드를 중지한다. 앵커를 교체한 다음 새 호스트 가드를 시작하고 동작을 확인한 뒤 앱을 다시 만든다. 검증 스크립트는 이 순서를 따르면서 TCP 수신 포트 두 개로 시험한다. 허용된 포트에서 응답이 오는지, 차단된 포트에서는 실제로 시간 초과가 발생하는지, 차단된 포트의 서버가 내부에서는 계속 응답하는지 확인한다.

배포 운영자가 앱 재시작을 조율하고 가드가 계속 동작하는지 확인한다. 이 예제는 자동 장애 조치나 rootless 데몬 소유자에 대한 테넌트 격리를 제공하지 않는다. 호스트 도우미는 선택한 네트워크 네임스페이스에만 들어가며 사용자, 마운트, PID 네임스페이스는 호스트의 것을 유지한다.
