# AGENTS.md — subline에서 일하는 에이전트를 위한 규칙

설계의 기준은 [docs/design.md](docs/design.md)다. 문서 앞머리의 "읽는 법"과 결정 표기(\[확정\]/\[잠정\]/\[미결\])를 따른다.
\[미결\]은 임의로 정하지 않는다. 가장 단순한 동작으로 두고 `TODO(미결)`을 달거나 사람에게 묻는다.
진행 순서와 완료 기준은 13장(P0~P6)이다.

이 레포는 y705 레포(`../`, 기기 포팅 작업) 안에 있지만 별개의 git 레포다. 기기 쪽 사정(접속, 함정, 하드웨어 상태)은
`../AGENTS.md`와 `../y705-hardware-status.md`를 본다.

## 개발 루프

작업 PC는 Windows이고 태블릿과 USB로 연결되어 있다. 빌드와 실행은 태블릿에서 네이티브로 한다(aarch64, cargo 1.95).

- `tools/tab.sh build|test|run|sh` — 작업 트리를 태블릿 `baldur@192.168.7.2:~/subline`으로 복사하고 cargo를 돌린다.
  Wi-Fi일 때는 `SUBLINE_HOST=baldur@192.168.1.131`.
- `run`은 태블릿의 GNOME 세션(`wayland-0`) 안에 winit 중첩 창으로 띄운다. 화면을 봐야 하는 시험 전에는
  `nautice.cmd call -a -q -c both --hold "…"`로 사람을 부르고 10초쯤 기다린다.
- Smithay에 의존하지 않는 크레이트(gesture, hangul, osk-layout, config)는 백엔드 없이 `cargo test`로 검증한다.
- DRM/KMS 단독 실행(P5)은 GNOME을 내리고 tty에서 한다. 화면이 안 돌아오면 Wi-Fi ssh로 복구한다.

## 작업 규칙

- **푸시하지 않는다**(요청이 있을 때만). 단계마다 커밋하고, 커밋 전에 staged diff를 확인한다.
- 코드 주석은 기본적으로 쓰지 않는다. 코드만 읽어서는 알 수 없는 제약만 한두 줄로 쓴다. 내력과 이유는 커밋 메시지에 쓴다.
- 새 헬퍼보다 기존 흐름을 먼저 고친다.
- 설계와 다르게 구현해야 하면 코드에서 우회하지 말고 docs/design.md를 고치는 것부터 제안한다.
- 커밋 작성자는 `Joonhoe Kim <26rote@gmail.com>`.
