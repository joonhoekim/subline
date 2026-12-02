# subline

an opinionated, touch-first Wayland desktop, after mainline

[English](README.md) · [웹사이트](https://joonhoekim.github.io/subline/)

subline은 터치 우선 리눅스 데스크톱 환경이다. 컴포지터, 창 관리자, 셸(상단 바, 독, 홈, 오버뷰, 화상 키보드, 잠금 화면)이 한 프로그램이고 곁에 설정 앱이 있다. 화면을 나눠 쓰는 법에 분명한 입장을 가진다: 창은 화면 크기의 칸이 놓인 격자에서 제 칸을 나눈 타일이 되고, 떠다니는 창은 없으며, 사용자가 옮기지 않은 것은 그 자리에 있다. 셸 제스처는 손가락을 1:1로 따라온다. [Smithay](https://github.com/Smithay/smithay)(Rust)로 만든다.

이름은 메인라이닝(mainlining)에서 왔다. 기기가 메인라인 커널로 돌게 된 뒤에도 남는 사용자 경험의 아쉬움을 채우는 프로젝트라, 주(main) 라인 말고 부(sub) 라인도 필요하다는 장난스러운 발상이다.

## 기준 기기

8.8인치 태블릿 Lenovo Legion Tab Y700 5세대(Y705)를 기준으로 만든다. Surface Pro 같은 투인원과, 키보드·마우스가 붙은 데스크톱(모니터 여럿)에서도 쓴다.

## 지금 상태

개인 프로젝트이고 실험적이다. 개발자 한 명이 자기 기기에서 쓰려고 만들고, 설정 형식과 IPC는 예고 없이 바뀐다. 문서는 한국어다.

## 문서

- [설계](docs/design.md): 원칙과 설계 문서의 지도
- [코드 구조](docs/architecture.md): 크레이트, 컴포지터의 층, 상태 모델
- [시험과 검증](docs/testing.md)
- [설치](docs/install.md): Debian·Ubuntu와 NixOS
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
