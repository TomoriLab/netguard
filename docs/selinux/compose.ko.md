# Docker 가드의 SELinux 설정

[English](compose.md)

[Compose 오버레이](../../deploy/selinux/compose.selinux.yaml)는 rootful Docker 가드를 전용 SELinux 프로세스 타입 `netguard_guard_t`로 실행한다. [CIL 모듈](../../deploy/selinux/netguard_guard.cil)은 배포판의 컨테이너 정책을 이용하고 MCS 범주에 따른 컨테이너 격리를 유지한다. 가드에는 `CAP_NET_ADMIN`과 netfilter netlink 소켓 사용을 허용해 공유 네트워크 네임스페이스의 nftables 규칙을 설정할 수 있게 한다. 앱과 업스트림 서비스는 Docker 기본 컨테이너 라벨로 실행하고 capability는 모두 제거한다. 허용할 목적지와 포트는 NetGuard 네트워크 정책에 지정한다.

## 호스트 준비

SELinux가 enforcing 모드이고 rootful Docker 데몬에서 SELinux를 사용하도록 설정한 호스트가 필요하다. Docker Compose, `semodule`, `seinfo`와 호환되는 `container-selinux` 정책을 설치한다. 이 모듈은 `container_domain`, `svirt_sandbox_domain`, `mcs_constrained_type` 속성과 `system_r` 역할을 참조한다. 이 정의들은 배포판의 정책에서 제공한다. [컨테이너 정책 원본 템플릿](https://github.com/containers/container-selinux/blob/main/udica-templates/base_container.cil)

```bash
getenforce
sudo docker --host unix:///run/docker.sock info --format '{{json .SecurityOptions}}'
```

호스트가 `Enforcing`을 출력하고 데몬의 보안 옵션에 `name=selinux`가 있는지 확인한다. 이 소스에서 빌드한 NetGuard CLI를 설치한 뒤 호스트 root로 모듈을 생성하고 적재한다.

```bash
sudo netguard init
sudo netguard generate selinux guard --name netguard_guard
netguard list --selinux
sudo semodule -i /etc/netguard/netguard_guard.cil
sudo seinfo --permissive=netguard_guard_t /sys/fs/selinux/policy
```

적재한 정책에서 `seinfo`의 결과가 `Permissive Types: 0`인지 확인한다. 시스템이 `Enforcing`이어도 개별 타입에 permissive 예외를 지정할 수 있다. 이미 `netguard_guard`라는 모듈이 있다면 교체 전에 내용을 검토한다. `netguard generate`는 새 소스 파일을 만들며 기존 파일을 덮어쓰지 않는다. `netguard list --selinux`는 디스크에 저장한 CIL 소스를 표시한다. 호스트에 설치된 모듈은 `sudo semodule -l`로 조회한다.

## 예제 시작 및 확인

아래 Bash 명령은 신뢰할 수 있는 소스 디렉터리에서 실행한다. 오버레이에는 이 가드의 정책 사본만 담은 전용 디렉터리가 필요하다. Docker는 `Z` 바인드 마운트 옵션에 따라 디렉터리와 그 내용에 전용 SELinux 라벨을 지정한다. 아래처럼 별도 경로를 쓰면 시스템 정책 저장소나 다른 서비스의 파일은 라벨 변경 대상에 포함되지 않는다. [Docker 바인드 마운트 라벨](https://docs.docker.com/engine/storage/bind-mounts/#configure-the-selinux-label)

```bash
stage=$(sudo mktemp -d /var/lib/netguard-policy.XXXXXXXX)
sudo install -m 0600 demo/client.policy "$stage/client.policy"
compose=(sudo env NETGUARD_SELINUX_POLICY_DIR="$stage" docker --host unix:///run/docker.sock
         compose -p netguard-selinux -f compose.yaml -f deploy/selinux/compose.selinux.yaml)
"${compose[@]}" up --build --wait
"${compose[@]}" exec -T guard netguard lsm-status --selinux netguard_guard_t
"${compose[@]}" exec -T guard netguard status /etc/netguard/client.policy
"${compose[@]}" exec -T app wget -T 3 -qO- http://192.0.2.2:8080/
```

상태 검사는 시스템의 enforcing 모드와 현재 프로세스 타입이 기대값과 정확히 일치하는지 확인한다. 오버레이는 커널의 `/sys/fs/selinux/enforce` 파일을 가드의 `/run/netguard-selinux-enforce`에 읽기 전용으로 마운트한다. `NETGUARD_REQUIRE_SELINUX_TYPE`을 지정하면 커널 정책을 다루는 명령은 시작할 때 모드와 타입을 검사한다. 기대값과 다르거나 모드를 읽을 수 없으면 실패한다. 운영 중에도 호스트의 enforcing 모드를 유지하고 가드 타입을 permissive 예외에서 제외한다.

`demo/client.policy`를 사용하면 8080 포트의 HTTP 요청은 `ready`를 반환한다. 같은 `wget` 명령으로 8081 포트에 접속하면 시간 초과가 예상된다. rootless 워크로드는 [호스트 가드 절차](../systemd/rootless-docker.ko.md)를 따른다. 호스트 관리자가 SELinux 정책을 적재하고 대상 네임스페이스에 네트워크 규칙을 적용한다. 호스트 서비스에는 그 서비스에 맞는 SELinux 도메인과 권한이 필요하다.

## 예제 정리

```bash
"${compose[@]}" down
sudo rm -- "$stage/client.policy"
sudo rmdir -- "$stage"
```

## 강제 적용 검증

전체 통합 시험은 먼저 예제를 중지해 데모 서브넷을 비운 뒤 실행한다. 모듈이 적재된 호스트의 신뢰할 수 있는 소스 디렉터리에서 아래 명령을 실행한다. 빌드 스크립트가 rootful Docker 데몬에 이미지를 준비한다. 시험은 가드 타입, 라벨을 바꾼 시험 파일의 SELinux 접근 거부, HTTP 연결 허용·차단을 확인한다.

```bash
sudo env DOCKER_HOST=unix:///run/docker.sock bash scripts/build-demo.sh
sudo bash tests/system/selinux-compose.sh
```

## 모듈 제거

이 타입을 사용하는 모든 배포를 종료한 뒤 `sudo semodule -r netguard_guard`로 모듈을 제거한다. `/etc/netguard/netguard_guard.cil`의 소스는 남으므로 다시 확인하거나 설치할 수 있다.
