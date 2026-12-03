# Docker 사이드카에 AppArmor 적용

[English](compose.md)

Compose 오버레이는 격리된 rootful Docker Compose 프로젝트에서 각 컨테이너 이미지에 맞는 AppArmor 프로파일 세 개를 적용한다. 가드는 정책 파일을 읽고 `NET_ADMIN` 권한으로 nftables를 사용한다. BusyBox 테스트 클라이언트와 HTTP 서버에는 각자의 파일·네트워크 권한이 적용된다. 서버는 예제 페이지를 tmpfs에 쓴다. 커널은 Compose의 기존 capability와 읽기 전용 설정에 더해 AppArmor 정책도 집행한다. 다른 워크로드에 적용할 때는 실행 파일, 데이터 파일과 네트워크 사용 방식에 맞춰 프로파일을 작성한다. [Compose 오버레이](../../deploy/apparmor/compose/compose.apparmor.yaml) · [이미지별 AppArmor 프로파일](../../deploy/apparmor/compose/profiles)

## AppArmor가 활성화된 호스트에서 실행

저장소 또는 압축을 푼 릴리스의 최상위 디렉터리에서 실행한다. 소스를 체크아웃했다면 먼저 `scripts/build-demo.sh`를 실행한다. 아래 예제에서는 관리자가 AppArmor 프로파일 세 개를 로드한 뒤 rootful Docker 엔진에 amd64 이미지 묶음을 불러오고 서비스를 시작한다.

```bash
sudo docker --host unix:///run/docker.sock info --format '{{json .SecurityOptions}}'
sudo apparmor_parser --replace deploy/apparmor/compose/profiles
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.2.0-linux-amd64.tar.gz
compose=(sudo docker --host unix:///run/docker.sock compose -p netguard-mac -f compose.yaml -f compose.release.yaml -f deploy/apparmor/compose/compose.apparmor.yaml)
"${compose[@]}" up --no-build --pull never --wait
"${compose[@]}" exec -T guard netguard lsm-status netguard-compose-guard-v1
"${compose[@]}" exec -T app cat /proc/self/attr/current
"${compose[@]}" exec -T upstream cat /proc/self/attr/current
"${compose[@]}" exec -T app wget -T 2 -qO- http://192.0.2.2:8080/
"${compose[@]}" down --timeout 5
```

예제를 철거할 때는 세 프로파일을 사용하는 프로세스를 모두 중지한다. 그런 다음 관리자가 `sudo apparmor_parser -R deploy/apparmor/compose/profiles`를 실행하면 해당 프로파일 세 개를 제거할 수 있다. 이 구성은 프로파일 이름과 이미지 내부 경로에 의존한다.

## 강제 적용 확인

AppArmor가 활성화돼 있고 릴리스 이미지를 불러온 호스트에서 root로 `tests/system/apparmor-compose.sh`를 실행한다. 통과하려면 각 컨테이너의 레이블이 enforce 모드여야 한다. 허용한 포트에서는 HTTP 응답을 받아야 하고 차단한 포트에서는 연결 시간이 초과돼야 한다. 클라이언트의 테스트 파일 읽기도 거부돼야 한다. 가드는 네트워크 정책을 적용하기 전에 자신의 레이블이 enforce 모드인지 확인한다.

가드 프로파일의 경로 규칙은 런타임 이미지의 파일 배치에 맞춰져 있다. 다른 경로에 풀어 사용할 때는 규칙도 함께 조정한다. 예제 프로파일은 이 IPv4 구성에 필요한 TCP 통신을 허용한다. Compose 네트워크는 내부 전용이고 호스트에 포트를 게시하지 않는다. 운영 환경에서는 워크로드에 필요한 목적지를 지정한 뒤 AppArmor와 NetGuard 정책을 함께 시험한다. [Docker의 AppArmor 지원](https://docs.docker.com/engine/security/apparmor/) · [Docker Compose의 security_opt 설정](https://docs.docker.com/reference/compose-file/services/#security_opt) · [Debian apparmor.d](https://manpages.debian.org/trixie/apparmor/apparmor.d.5.en.html)
