# rootful Docker 사이드카를 위한 systemd 서비스

[English](compose.md)

[시스템 서비스 템플릿](../../deploy/systemd/compose/netguard-compose@.service)은 로컬 rootful Docker 소켓을 통해 배포 묶음을 실행한다. 각 유닛 인스턴스는 전용 Compose 프로젝트 이름을 사용한다. 예제는 같은 데몬에서 고정 서브넷 하나를 쓰므로 한 번에 한 인스턴스만 실행한다.

## 시험

systemd, rootful Docker, Compose 플러그인이 설치된 Linux amd64 시험 호스트에서 실행한다. 예제 서브넷을 사용할 수 있어야 한다. 저장소나 압축을 푼 배포 묶음의 루트에서 아래 명령을 실행한다. 소스를 체크아웃했다면 먼저 `scripts/build-demo.sh`로 이미지 아카이브를 만든다.

```bash
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.1.0-linux-amd64.tar.gz
sudo python3 tests/system/compose-unit.py
```

시험 스크립트는 `/run/systemd/system`에 임시 유닛 인스턴스 하나를 만든다. 유닛을 시작하고 재시작한 뒤 잘못된 정책을 전달해 네트워크와 컨테이너가 정리되는지 확인한다. 시험이 끝나면 유닛을 제거한다. 배포 묶음에는 공백이 있는 디렉터리 이름을 통해 접근한다.

## 설치

`netguard`를 시스템 실행 경로에 설치하고 배포 묶음을 root가 관리하는 디렉터리에 둔다. 기본 위치는 `/opt/netguard`다. 다른 디렉터리를 사용하려면 `/etc/netguard/instances/demo.env`에서 `NETGUARD_PROJECT_DIR`에 절대 경로를 지정한다. 유닛은 가드에 `NETGUARD_REQUIRE_TRUSTED_POLICY=1`을 전달한다. 정책 디렉터리와 파일은 root 소유이며 root만 수정할 수 있어야 한다. 가드는 심볼릭 링크를 거부한다. Compose 파일, 환경 파일, 정책과 실행 스크립트도 root가 관리한다.

```bash
# Create the policy named by this example before starting its unit.
sudo netguard init
sudo netguard generate network --name client --egress tcp 192.0.2.2 8080
sudo install -Dm644 deploy/systemd/compose/netguard-compose@.service /etc/systemd/system/netguard-compose@.service
sudo systemctl daemon-reload
sudo systemctl start netguard-compose@demo.service
sudo journalctl -u netguard-compose@demo.service
sudo systemctl restart netguard-compose@demo.service
sudo systemctl stop netguard-compose@demo.service
```

`up --wait`는 Compose 서비스의 상태 검사를 통과할 때까지 유닛의 시작 완료를 미룬다. 정상 종료하거나 일부 서비스만 시작한 채 실패하면 `ExecStopPost`가 프로젝트를 정리한다. 재시작하면 그룹 전체를 교체하므로 서비스가 일시 중단된다. 정상적으로 중지하면 이름이 지정된 영구 볼륨은 유지된다. 유닛은 시작 후 `active (exited)` 상태가 된다. 시험 중에는 애플리케이션을 중지한 뒤에도 유닛이 활성 상태로 표시됐다. 컨테이너 상태는 별도로 감시한다. 이 시험은 Docker 데몬 재시작과 호스트 부팅을 다루지 않았다.
