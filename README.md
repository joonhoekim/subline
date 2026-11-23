# subline

a touch-first Wayland compositor, after mainline

subline은 8.8인치 태블릿 Lenovo Legion Tab Y700 5세대(Y705)를 위한 Wayland 컴포지터다. Smithay(Rust) 기반이고,
손가락을 1:1로 따라오는 제스처와, 화면 크기의 칸들이 놓인 격자(칸 안의 창은 칸을 나눈 타일)를 중심으로 설계한다.

이름에는 두 뜻이 있다. 메인라이닝(mainline) 뒤에 남은 사용자 경험을 채우는 "부(sub) 라인"이고,
처음 설계에서 창들이 이어져 있던 가로 리본이라는 하나의 선(line)이다(지금은 격자다).

- 설계: [docs/design.md](docs/design.md) (v1.2)
- 코드 구조: [docs/architecture.md](docs/architecture.md)
- 설치(Debian, NixOS): [docs/install.md](docs/install.md)
- 에이전트 규칙과 개발 루프: [AGENTS.md](AGENTS.md)

## 구조

| 크레이트 | 역할 | Smithay 의존 |
| --- | --- | --- |
| `crates/gesture` | 제스처 상태기계, 속도 추정, 스프링 | 없음 |
| `crates/hangul` | 2벌식 오토마타 | 없음 |
| `crates/osk-layout` | 키 배치, 히트 테스트 | 없음 |
| `crates/config` | knob 스키마, 검증, 마이그레이션 | 없음 |
| `crates/ipc` | IPC 메시지 타입과 클라이언트 소켓 ([셸 인터페이스](docs/design/ipc.md)) | 없음 |
| `crates/sysinfo` | /proc·sysfs 읽기 (CPU, 메모리, 디스크, 네트워크, 온도, 배터리, 밝기, GPU) | 없음 |
| `crates/compositor` | 백엔드, 프로토콜, 셸, 렌더 (바이너리 `subline`) | 있음 |
| `crates/settings` | GTK4 설정 앱 (바이너리 `subline-settings`) | 없음 |

## 빌드

태블릿(Debian 13 arm64)에서 네이티브로 빌드한다. 필요한 패키지:

    apt install -t trixie-backports pkg-config libinput-dev libgbm-dev libseat-dev libudev-dev \
        libxkbcommon-dev libwayland-dev libdrm-dev libegl-dev libgles-dev libpixman-1-dev libdisplay-info-dev

Mesa가 backports에서 왔으면 `libgbm-dev`도 backports에서 받아야 Mesa가 내려가지 않는다.

    cargo build

NixOS는 레포의 `flake.nix`로 짓는다([설치](docs/install.md)).
