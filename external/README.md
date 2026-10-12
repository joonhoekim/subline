# `external/` — 참고 레포 clone 위치

여기 있는 것은 전부 **남의 레포**다. subline 레포에 넣지 않고 머신마다 받는다.
`.gitignore`가 `external/` 아래를 전부 무시하고, 예외는 이 문서 하나다.

참고용일 뿐 기준은 아니다. niri가 가장 가까운 선례지만 subline이 niri를 따라야 하는 것은 아니다.
코드를 보다가 다른 선택이 낫다고 판단하면 그쪽을 택하고, 이유를 커밋 메시지나 docs/design.md에 남긴다.
코드를 가져다 쓸 때는 라이선스를 확인한다(subline은 GPL-3.0-or-later라 아래 것은 모두 가져올 수 있다).

## 받아둔 것

2026-10-08 확인. 전부 blobless(`git clone --filter=blob:none`)라 히스토리는 있고, 옛 파일 내용은 볼 때 받는다.

| 디렉터리 | upstream | branch | 확인한 커밋 | 라이선스 | 무엇을 보나 |
|---|---|---|---|---|---|
| `smithay` | [Smithay/smithay](https://github.com/Smithay/smithay), 포크 [joonhoekim/smithay](https://github.com/joonhoekim/smithay) (remote `fork`) | `subline` | `2bf8be86` (2026-10-07) 위 포크 커밋 | MIT | 기반 라이브러리. subline이 쓰는 포크 브랜치이기도 하다([docs/smithay-fork.md](../docs/smithay-fork.md)). `anvil/`이 프로토콜 연결의 참고 구현, `smallvil/`이 최소 예제 |
| `niri` | [YaLTeR/niri](https://github.com/YaLTeR/niri) | `main` | `ed22699` (2026-10-01) | GPL-3.0-or-later | 스크롤링 리본, 제스처·스프링 애니메이션, 오버뷰, JSON IPC(`niri-ipc/`), headless 테스트. `docs/wiki/`의 Development 문서(Design Principles, Animation Timing, Redraw Loop) |
| `cosmic-comp` | [pop-os/cosmic-comp](https://github.com/pop-os/cosmic-comp) | `master` | `41497b4` (2026-10-05) | GPL-3.0-only | Smithay 기반 대형 컴포지터. 터치·제스처, 타일링, 세션 처리 |
| `pinnacle` | [pinnacle-comp/pinnacle](https://github.com/pinnacle-comp/pinnacle) | `main` | `12d0241` (2026-06-27) | GPL-3.0-or-later | Smithay 기반, 설정·스크립팅 API 설계 |
| `xwayland-satellite` | [Supreeeme/xwayland-satellite](https://github.com/Supreeeme/xwayland-satellite) | `main` | `ae88928` (2026-10-05) | MPL-2.0 | XWayland 분리([구현 계획](../docs/design/implementation.md)) |
| `DankMaterialShell` | [AvengeMedia/DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) | `master` | `002ab659` (2026-10-11) | MIT | Quickshell(QML) 데스크톱 셸. 설정 앱의 시스템 페이지(오디오, 배터리, 날짜, 사용자, 기본 앱, 자동 시작 등)를 무엇으로 어떻게 읽고 쓰는지(`quickshell/Services`, `quickshell/Modules/Settings`) |
| `phoc` | [World/Phosh/phoc](https://gitlab.gnome.org/World/Phosh/phoc) | `main` | `d50d76a` (2026-10-04) | GPL-3.0-or-later | 모바일·터치 컴포지터(wlroots). 엣지 제스처, OSK와의 상호작용 |
| `squeekboard` | [World/Phosh/squeekboard](https://gitlab.gnome.org/World/Phosh/squeekboard) | `main` | `27c359c` (2026-03-31) | GPL-3.0-or-later | Rust OSK. 레이아웃 형식, input-method/text-input 처리 |
| `libhangul` | [libhangul/libhangul](https://github.com/libhangul/libhangul) | `main` | `5094421` (2026-09-14) | LGPL-2.1 | 2벌식 오토마타의 참고 구현이자 대조 기준([화상 키보드](../docs/design/osk.md)) |
| `wayland-protocols` | [wayland/wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) | `main` | `682ae76` (2026-10-02) | MIT | text-input-v3, input-method, presentation-time 등 원문 |

## 다시 받기

태블릿(Linux)에서 받는다. Windows에서는 niri의 `docs/wiki/` 파일 이름(`:` 포함)이 checkout되지 않는다.

```sh
cd external
for r in     smithay=https://github.com/Smithay/smithay.git     niri=https://github.com/YaLTeR/niri.git     cosmic-comp=https://github.com/pop-os/cosmic-comp.git     pinnacle=https://github.com/pinnacle-comp/pinnacle.git     xwayland-satellite=https://github.com/Supreeeme/xwayland-satellite.git     phoc=https://gitlab.gnome.org/World/Phosh/phoc.git     squeekboard=https://gitlab.gnome.org/World/Phosh/squeekboard.git     libhangul=https://github.com/libhangul/libhangul.git     wayland-protocols=https://gitlab.freedesktop.org/wayland/wayland-protocols.git
do git clone --filter=blob:none "${r#*=}" "${r%%=*}"; done
```

새로 받은 레포는 이 표에 한 줄 넣는다.
