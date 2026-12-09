<p align="center"><img src="tools/icons/subline.svg" width="112" alt=""></p>

# subline

an opinionated, touch-first Wayland desktop, after mainline

[English](README.md) · [웹사이트](https://joonhoekim.github.io/subline/)

subline은 리눅스 태블릿과 투인원을 위한 데스크톱이다. 창은 화면 크기의 칸이 놓인 격자에서 타일이 되고, 셸 제스처는 모두 손가락을 따라온다. 컴포지터, 창 관리자, 셸이 한 프로그램이고 [Smithay](https://github.com/Smithay/smithay)(Rust)로 만든다.

## 써 보면

<p align="center"><img src="docs/figures/grid.svg" width="30%" alt="3×3 격자. 지금 화면인 가운데 칸이 타일 둘로 나뉘어 있다."> <img src="docs/figures/swipe.svg" width="30%" alt="세 손가락이 오른쪽에서 옆 칸을 끌어온다."> <img src="docs/figures/one-program.svg" width="30%" alt="셸, 창 관리자, 컴포지터가 한 프로그램에 쌓여 있고 곁에 설정 앱이 있다."></p>

- **격자 위의 창.** 화면은 격자(기본 3×3)의 한 칸이다. 새 창은 지금 칸을 나눈 타일이 되고, 떠다니는 창은 없으며, 다른 칸은 그대로다. [왜 격자인가](docs/design/why-grid.md)
- **손가락을 따라오는 제스처.** 세 손가락으로 쓸면 옆 칸이 손가락을 1:1로 따라 끌려 나오고, 중간에 놓으면 스프링으로 돌아온다. 그래서 옆을 엿보는 데 드는 것이 없다. 네 손가락은 오버뷰로 물러난다. 자주 쓰는 동작은 두 손으로 쥔 채 엄지가 닿는 자리에서 시작한다. [제스처](docs/design/gestures.md)
- **한 프로그램.** 상단 바, 독, 홈, 오버뷰, 화상 키보드(한글 포함), 잠금 화면, 알림을 컴포지터가 직접 그려 제스처 인식기 하나를 함께 쓴다. 곁에 설정 앱이 있고, 모든 동작은 단축키와 IPC 명령(`subline msg`)으로도 부를 수 있다.

이것들 뒤의 원칙과, 원칙이 부딪칠 때 무엇이 이기는지는 [설계](docs/design.md)에 있다.

## 왜 만들었나

메인라인 리눅스 커널로 올린 8.8인치 안드로이드 태블릿에서 시작했다. Hyprland, GNOME, KDE는 좋은 데스크톱이지만 두 손에 쥐면 iPadOS나 안드로이드만큼 편하지 않았다. 모바일 OS를 그대로 옮기는 것도 늘 실행 중이고 분할 화면보다 창 관리자가 어울리는 리눅스 앱에는 맞지 않았다. 가운데에서 시작하는 격자 하나가 거기서 자라 데스크톱이 되었다. 주(main) 라인 말고 부(sub) 라인이다. 이야기는 [subline이 생긴 이유](docs/story.md)에 있다. 맥에서는 같은 격자를 rift의 포크인 [rift-grid](https://github.com/joonhoekim/rift-grid)로 쓴다.

## 지금 상태

개인 프로젝트이고 실험적이다. 설정 형식과 IPC는 예고 없이 바뀐다. 문서는 한국어로 쓰고, 문서마다 영어 번역이 옆에 있다(`x.md`와 `x.en.md`). 시작할 곳:

- [설치](docs/install.md): Debian·Ubuntu와 NixOS
- [설계](docs/design.md): 원칙과 설계 문서의 지도
- [코드 구조](docs/architecture.md): 크레이트, 컴포지터의 층, 상태 모델
- [시험과 검증](docs/testing.md): 바꾼 것을 무엇으로 확인하는지
- [AGENTS.md](AGENTS.md): 이 레포에서 일하는 에이전트를 위한 규칙과 개발 루프

## 빌드

Rust 1.95 이상이 필요하다. Debian·Ubuntu에서는:

    sudo apt install pkg-config libinput-dev libgbm-dev libegl-dev libdrm-dev libxkbcommon-dev \
        libpixman-1-dev libseat-dev libudev-dev libwayland-dev libgtk-4-dev libadwaita-1-dev
    cargo build -p subline -p subline-settings

NixOS에서는 레포의 `flake.nix`로 빌드하거나(`nix build`), `nix develop`의 셸에서 `cargo build`한다. 세션으로 깔고 로그인 화면에 넣는 것은 [설치](docs/install.md)에 있다.

시험은 `cargo test --workspace`다. 컴포지터의 시험은 진짜 `subline --headless`를 띄워 IPC와 Wayland 클라이언트로 조작한다.

## 라이선스

GPL-3.0-or-later. [LICENSE](LICENSE)를 보고, 상표와 참고한 프로젝트는 [NOTICE.md](NOTICE.md)를 본다.
