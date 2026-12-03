# rootful Docker 사이드카를 위한 systemd 서비스

[English](compose.md)

[시스템 서비스 템플릿](../../deploy/systemd/compose/netguard-compose@.service)은 로컬 rootful Docker 소켓을 통해 배포 묶음을 실행한다. 각 유닛 인스턴스는 전용 Compose 프로젝트 이름을 사용한다. 예제는 같은 데몬에서 고정 서브넷 하나를 쓰므로 한 번에 한 인스턴스만 실행한다.

## 패키지로 설치한 인스턴스 시작

DEB와 RPM은 `netguard-compose@.service`를 설치한다. 관리자는 rootful Docker, Compose 플러그인, 배포 파일과 대상 아키텍처의 이미지를 준비한다. 저장소의 예제를 사용한다면 `compose.yaml`과 `compose.release.yaml`을 root 소유 디렉터리 `/opt/netguard`에 두고 이미지 아카이브를 로컬 rootful Docker 데몬에 적재한다.

Compose 파일을 다른 곳에 두었다면 `/etc/netguard/instances/demo.env`에 `NETGUARD_PROJECT_DIR`를 지정한다. 배포 디렉터리, Compose 파일, 인스턴스 설정과 정책 저장소는 root가 관리한다. 유닛은 가드에 `NETGUARD_REQUIRE_TRUSTED_POLICY=1`을 전달한다. 가드는 소유권과 쓰기 권한을 검사하고 정책 심볼릭 링크를 거부한다.

```sh
sudo netguard init
sudo netguard generate network --name client --egress tcp 192.0.2.2 8080
sudo netguard service start compose demo
netguard service status compose demo
sudo netguard service logs compose demo
```

설정을 마친 배포를 부팅할 때마다 시작하려면 `sudo netguard service enable compose demo --now`를 실행한다. 패키지를 업그레이드한 뒤에는 컨테이너를 재생성할 수 있는 시간에 인스턴스를 재시작한다. 패키지를 제거하기 전에는 `sudo netguard service disable compose demo --now`로 유닛이 설치된 상태에서 프로젝트를 내린다.

`up --wait`는 Compose 서비스의 상태 검사를 통과할 때까지 유닛의 시작 완료를 미룬다. 정상 종료하거나 일부 서비스만 시작한 채 실패하면 `ExecStopPost`가 프로젝트를 정리한다. 재시작하면 그룹 전체를 교체하므로 서비스가 일시 중단된다. 정상적으로 중지하면 이름이 지정된 영구 볼륨은 유지된다. 유닛은 시작 후 `active (exited)` 상태가 된다. 시험 중에는 애플리케이션을 중지한 뒤에도 유닛이 활성 상태로 표시됐다. 컨테이너 상태는 별도로 감시한다. 이 시험은 Docker 데몬 재시작과 호스트 부팅을 다루지 않았다.

## 차단된 연결 확인

패키지의 데모 인스턴스를 실행한 상태에서 [커널 로그 안내](../usage.ko.md#차단-패킷의-커널-로그)에 따라 Docker 호스트에서 새 차단 로그 수신을 시작한다. 두 번째 터미널에서 아래 명령을 실행한다. `instance`와 `project_dir`은 위 예제의 값이므로 다른 이름이나 경로에 배포했다면 그에 맞게 바꾼다.

```sh
instance=demo
project_dir=/opt/netguard
compose() {
    sudo docker --host unix:///run/docker.sock compose -p "netguard-$instance" \
        -f "$project_dir/compose.yaml" -f "$project_dir/compose.release.yaml" "$@"
}
compose exec -T upstream wget -T 2 -qO- http://127.0.0.1:8081/
compose exec -T app wget -T 2 -qO- http://192.0.2.2:8080/
compose exec -T app wget -T 2 -O /dev/null http://192.0.2.2:8081/
```

서버 내부에서 8081에 접속하면 `ready`가 반환된다. 앱에서는 8080이 `ready`를 반환하고 8081은 연결 시간이 초과된다. 첫 번째 터미널에서 `[NETGUARD DROP OUT]`과 함께 `DST=192.0.2.2`, `PROTO=TCP`, `DPT=8081`이 찍히는지 확인한다. TCP가 패킷을 재전송하면 한 번의 접속 시도에도 로그가 여러 건 남을 수 있다.

확인을 마치면 `sudo netguard service stop compose "$instance"`로 예제 인스턴스를 중지한다.

## 소스에서 템플릿 설치

소스만 설치한 호스트에서는 인스턴스를 시작하기 전에 유닛을 복사하고 시스템 관리자 설정을 다시 읽는다.

```sh
sudo install -Dm644 deploy/systemd/compose/netguard-compose@.service /etc/systemd/system/netguard-compose@.service
sudo systemctl daemon-reload
```

예전에 `/etc/systemd/system`에 직접 설치한 템플릿이 있다면 그 파일이 패키지의 템플릿보다 우선한다. 이렇게 교체한 유닛은 `systemctl`로 제어한다. `systemctl cat netguard-compose@demo.service`로 적용되는 유닛 파일과 드롭인을 확인한다.

## 시험

systemd, rootful Docker, Compose 플러그인이 설치된 Linux amd64 시험 호스트에서 실행한다. 예제 서브넷을 사용할 수 있어야 한다. 저장소나 압축을 푼 배포 묶음의 루트에서 아래 명령을 실행한다. 소스를 체크아웃했다면 먼저 `scripts/build-demo.sh`로 이미지 아카이브를 만든다.

```bash
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.2.0-linux-amd64.tar.gz
sudo python3 tests/system/compose-unit.py
```

시험 스크립트는 `/run/systemd/system`에 인스턴스 드롭인을 만든다. 배포판 유닛 경로에 템플릿이 없으면 시험용 템플릿을 설치한 뒤 시험이 끝날 때 제거한다. 다른 내용의 템플릿이 이미 있으면 시험을 중단한다. 공백이 있는 배포 경로에서 `netguard service`로 프로젝트를 시작하고 재시작해 두 HTTP 포트의 응답을 확인한다. 잘못된 정책으로 기동에 실패했을 때 컨테이너와 네트워크가 정리되는지도 검사한다.
