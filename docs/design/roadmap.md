# 로드맵 (v1 이후)

[← 설계 문서](../design.md)

v1에서는 구현하지 않는다. 각 항목이 요구하는 확장 지점만 v1 구조에서 막지 않는다.

| 항목 | 내용 | v1에서 지켜둘 것 |
| --- | --- | --- |
| AI 통합 | IPC 위의 MCP 서버, 에이전트의 워크스페이스 배치("코딩 컨텍스트 펼쳐줘"), 화면 요약처럼 창 내용을 쓰는 기능과 그 프라이버시 경계 | 모든 셸 동작이 액션 레이어와 IPC를 거칠 것 |
| IPC 권한 모델 | 클라이언트별 쓰기, 구독, 창 내용 접근 권한 | IPC 메시지에 클라이언트 식별 여지 |
| 햅틱 노출 | 앱과 에이전트가 패턴 이름으로 진동 재생. 진동 모터가 있는 다른 기기에서도 같은 인터페이스 | 햅틱을 패턴 이름 기반 추상 인터페이스로 구현 |
| 런처 확장 | 홈 검색에 붙는 플러그인(설정 GUI 같은 사용자 도구)과 부가 기능(계산, QR 만들기) | 홈 검색 결과를 앱 외의 항목도 담을 수 있는 목록으로 둘 것 |
| 홈 확장 | 위젯 계약, Geek slot(스크립트, 컨테이너 상태, 서버 모니터링), 자체 앱 마켓(Flathub 메타데이터) | 위젯 슬롯을 독립 컴포넌트로 |
| 필 프로필 공유 | 설정 묶음 공유와 가져오기 | 설정 스키마 버전과 마이그레이션([원칙 6](../design.md#핵심-원칙)) |
| 입력 확장 | 스와이프 타이핑, 대안 한글 레이아웃, 펜 전용 기능 | OSK 터치가 제스처 엔진을 거칠 것 |
| 외부 입력기 | fcitx5 등 `input-method-v2` 입력기로 다른 언어 지원. **대부분 했다**(2026-10-13, [OSK](osk.md)의 외부 입력기): input-method-v2는 subline이 직접 서빙하고(Smithay의 것은 Smithay의 text-input에 묶여 있다), 키보드 잡기, 팝업, 가상 키보드, `keyboard.input_method`. 남은 것: 자기 키맵을 가진 가상 키보드, 팝업의 포인터 입력, OSK의 한/영 표시를 입력기 상태와 맞추기 | 키 처리를 한 경로로 모으고(했다: `text_owner`), 한/영 상태를 한 곳에 두고, text-input 서버는 subline 하나로 둘 것(그대로다) |
| 외부 모니터 | 외부 디스플레이 연결 시 동작 | — |
| 음성 출력 | NPU(Hexagon HTP)에서 도는 오프라인 TTS(`crates/voice`, `subline-tts`, Supertonic 3). 지금은 nautice가 쓰는 독립 도구다 \[잠정\]. 알림 읽기·화면 낭독은 v1 이후 | 컴포지터와 떨어진 크레이트로 둘 것(Smithay 비의존). QNN 헤더·라이브러리는 레포 밖(`QNN_SDK_ROOT`) |
| 크래시 내성 | 컴포지터가 재시작해도 앱이 재접속(세션 복구). 자작 셸에 대한 불안의 근원을 없앤다 | [창 관리](ribbon.md)의 상태 복원 |

## 다음 할 일

(2026-10-14 사람과 정함. 빈 곳 조사: 사람들이 기대하는데 없는 것 39가지. 차례는 다른 기기(터치패드 노트북, 키보드·마우스 PC)로 옮겨 갈 바탕부터다. 코드는 [늘릴 때의 규칙](../architecture.md#늘릴-때의-규칙-잠정)을 따른다.)

0. **바탕 고르기**: control center 타일과 패널 탭을 표로, `input.rs`를 장치 종류마다, `portal.rs`를 인터페이스마다 나눈다. 동작은 그대로다. **했다**(2026-10-14): `control_center/tiles.rs`의 `TILES`, `panel/tabs.rs`의 `TABS`, `input/`, `portal/`([코드 구조](../architecture.md#진행)).
1. **입력 장치**: 터치패드 제스처(셸 동작)와 `pointer-gestures`(앱의 핀치), 기능 키(밝기, 재생·다음·이전, 마이크 끄기), 덮개 스위치(다른 디스플레이가 있으면 내장 패널 끄기), 마우스·터치패드 설정(가속 방식, 왼손, 클릭 방식, 타이핑 중 끄기, 스크롤 속도, 장치 종류마다), xkb 배열·변형·옵션, Alt+Tab 창 바꾸기, primary selection, keyboard-shortcuts-inhibit. **했다**(2026-10-14, `input` 갈래): 기능 키([단축키](keys.md)), 덮개와 태블릿 모드([여러 디스플레이](multi-display.md), [입력](input.md)), `mouse.*`·`touchpad.*`와 옛 `pointer.*` 옮기기, `keyboard.xkb_*`와 설정 앱의 배열 목록([입력](input.md)), 터치패드 제스처와 pointer-gestures([제스처](gestures.md)), Alt+Tab([단축키](keys.md)), primary selection과 단축키 막기([프로토콜](protocols.md)). 남은 \[미결\]: 화상 키보드가 QWERTY 아닌 배열의 글자를 그릴지, 덮개를 닫았는데 다른 디스플레이가 없을 때(`power.lid`, 3).
2. **끌어 놓기**: 마우스로 앱 사이에서 먼저, 그다음 터치(길게 눌러 끌기)와 다른 칸·격자로 넘기기. **했다**(2026-10-15, `dnd` 갈래, [끌어 놓기](dnd.md)): 포인터와 손가락, 아이콘, 셸 위에서는 놓지 않기, 취소(Esc, 잠금, 화면 꺼짐, VT, 디스플레이, 소스). 다른 칸으로는 가장자리에 머물기(`dnd.edge_dwell`, 기본 꺼짐) \[잠정\]. 남은 것: 넘기는 방법의 결정과 다른 번호 격자([미결 질문](open-questions.md)), X11 앱과의 끌어 놓기(xwayland-satellite에 XDND 다리가 없다), 셸 화면을 놓을 곳으로 쓰기(독의 앱에 파일 놓기 같은 것).
3. **전원 상태**: 유휴(어둡게→끄기→잠금→절전), 덮개, 전원 키, logind(PrepareForSleep에서 먼저 잠그기, Lock·Unlock), 앱의 막기(idle-inhibit, portal Inhibit)를 상태 기계 하나로. 설계 문서를 먼저 쓴다. **했다**(2026-10-14, `lock` 갈래, [전원 상태](power.md)): `subline-power` 크레이트와 `power.rs`, logind는 제공 층의 스레드. 남은 것: portal Inhibit(7). logind의 전원 키 처리는 `power.key_logind`(2026-10-15).
4. **자체 잠금 화면**: 모양 여럿을 시안으로 보이고 고른다(시스템 탭처럼). 사용자 정의는 둘: 배치를 TOML로 정하는 스타일, 그리고 바깥 ext-session-lock 클라이언트를 쓰되 잠긴 동안 subline이 화상 키보드를 불러 주는 것(터치만 있는 기기에서 암호를 넣을 길). [미결 질문](open-questions.md)의 잠금 항목을 이것으로 닫는다. **했다**(2026-10-14, `lock` 갈래, [전원 상태](power.md#자체-잠금-화면-잠정)): 모양 E, PAM, 바깥 클라이언트 위의 화상 키보드. 남은 것: 모양 A–D와 TOML 스타일.
5. **화면 색**: 야간 조명(이 패널은 감마 LUT 없이 CTM만 있다: CTM으로 하고, LUT이 있는 기기에서 wlr-gamma-control도 준다), 색 필터(흑백은 CTM, 반전은 화면 셰이더), 자동 밝기(iio-sensor-proxy 조도), 글자·커서 크기, 움직임 줄이기.
6. **control center 2.0**: 길게 눌러 고르기(Wi-Fi 망, 블루투스 기기, 소리 출력), 타일(야간 조명, 비행기 모드, 잠금, 마이크, 녹화), 타일이 늘어도 되는 배치.
7. **portal**: 화면 공유와 스크린샷은 xdg-desktop-portal-wlr(0.8 이상, 창 공유) + subline의 터치용 고르기(`chooser_cmd`). Inhibit, GlobalShortcuts는 subline의 portal에.
8. **나중에**: 트레이(StatusNotifierItem, 위 가운데 패널의 탭으로), 펜(기기에 펜이 없다), 화면 속 화면(설계 결정 먼저), 화면 낭독기, HDR·색 관리, 그 밖의 작은 프로토콜(ext-workspace, virtual-pointer, VRR 등)은 찾는 쪽이 생기면.

**범위 밖 아이디어 (로드맵 아님)**

- Nix 설정 구성 GUI: 즉시 설치 없이 GUI로 Nix 설정을 구성하고 한 번에 빌드·적용한다. 리눅스 패키지 관리라는 별개 문제이므로 subline에서 다루지 않는다. 참고: nix-software-center, nixmac.
