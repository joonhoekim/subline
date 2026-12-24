# AGENTS.md — subline에서 일하는 에이전트를 위한 규칙

## 먼저 읽을 것

- [설계](docs/design.md): 원칙과 주제별 설계 문서의 지도. 설계 문서에 적힌 것이 지금의 동작이다.
- [코드 구조](docs/architecture.md): 크레이트, 컴포지터의 층, 상태 모델, 규칙, 흐름, 용어. 구조를 바꾸면 이 지도도 고치고, 새 개념의 이름은 용어 표를 따른다.
- [시험과 검증](docs/testing.md): 무엇을 바꾸면 무엇을 돌리는지, 도구의 사용법.
- [미결 질문](docs/design/open-questions.md): 아직 정하지 않은 것. 여기 있는 것은 임의로 정하지 않는다. 가장 단순한 동작으로 두고 `TODO(미결)`을 달거나 개발자에게 묻는다.
- `local/`(git이 무시한다): 있으면 그 기계의 사정(접속, 기기, 커밋 작성자와 푸시, 개발자를 부르는 법)이 `local/dev.md`에 있다.

## 빌드와 시험

- 빌드는 `cargo build`다. 시험은 [단계](docs/testing.md#단계)로 돌린다:
  - 고치는 동안 `just check`: 서식, 바뀐 크레이트의 clippy(경고도 실패다), 바뀐 경로가 고르는 시험(`just test-changed`, 표는 `tools/test-changed.toml`).
  - 커밋 전에 `just test`: 모든 크레이트의 시험을 cargo nextest로(`just test <파일>`은 컴포지터의 시험 파일 하나).
  - 시험 파일을 더하면 `tools/test-changed.toml`에 넣는다(`tests/changed.rs`가 확인한다).
- Smithay에 의존하지 않는 크레이트는 백엔드 없이 시험한다.
- `crates/compositor/tests/*.rs`는 진짜 `subline --headless`를 띄워 IPC와 Wayland 클라이언트로 조작하는 통합 시험이다. 도우미는 `tests/common/`에 한 번만 둔다.
- 디버그 빌드의 `verify_invariants()`가 격자·디스플레이를 바꿀 때마다 규칙을 확인한다. 규칙을 바꾸면 `invariants.rs`와 [코드 구조](docs/architecture.md)의 규칙 표를 함께 고친다.
- 시험은 부하가 커도 실패하지 않아야 한다. 실패하면 다시 돌리기 전에 원인(시간을 기다리는지, 기계의 것이 그려지는지)을 찾는다.
- 바꾼 것에 따라 더 돌리는 것(자세한 것은 [시험과 검증](docs/testing.md)):

  | 바꾼 것 | 돌릴 것 |
  | --- | --- |
  | udev 백엔드, 출력 적용, 프레임 박자, 회전, 화면 복사, 입력 장치 매핑 | [`tools/drm-check.sh`](docs/testing.md#drm-검사) (vkms와 따로 둔 시트, 쓰고 있는 세션에 닿지 않는다). sudo가 안 되면 `tools/vm.sh drm-check` |
  | 그리기나 셸 화면의 리팩터 | [`tools/scenes.sh --against <리비전>`](docs/testing.md#장면-비교)이 차이 0. 모습을 일부러 바꿨으면 `side/` 그림을 개발자에게 보인다 |
  | GPU 그리기(GLES, dmabuf, 셰이더, 회전 애니메이션) | [`SUBLINE_TEST_GPU=1 cargo nextest run -p subline`](docs/testing.md#gpu-headless) |
  | 성능에 닿는 것(그리기, 프레임, 셸 화면, 데이터 제공, IPC) | [`tools/bench.sh --only <바꾼 시나리오>`](docs/testing.md#성능-기준선), 기준선과 비교. 일부러 비용이 바뀌었으면 `--update`하고 커밋 메시지에 이유를 적는다 |
  | 기기에 설치한 뒤 | [`tools/device-check.sh`](docs/testing.md#실기기-검사) (조용한 단계와 `--intrusive`) |
  | 설치 스크립트 | [`tools/session/install-selftest.sh`](docs/testing.md#설치-스크립트-시험) |

- 기기 세션에 넣는 것은 `tools/session/install.sh`(release로 빌드하고 살아 있는 세션을 제자리에서 다시 시작한다, [확인할 것](docs/testing.md#다시-시작한-뒤-확인할-것)), 쓰고 있는 세션을 두고 창 안에서 써 보는 것은 [`tools/vm.sh`](docs/testing.md#창으로-보는-vm-toolsvmsh), 설치하지 않고 세션에 넣어 보는 것은 [`tools/dev/swap.sh`](docs/testing.md#설치하지-않고-내-세션에-넣기)다. 다른 빌드가 도는 동안에는 재지 않는다.
- 경로(`/usr/...`)나 배포판 전용 명령을 코드에 박지 않는다: XDG 변수, PATH, NSS로 찾는다. `Cargo.lock`의 Smithay 리비전을 올리면 `nix/package.nix`의 `outputHashes`도 바꾼다.

## 작업 규칙

- 단계마다 커밋하고, 커밋 전에 `cargo fmt --all`을 돌리고 staged diff를 확인한다. 서식은 rustfmt의 기본값이다. 한 줄에 한 항목인 넓은 표만 `#[rustfmt::skip]`으로 둔다. 서식만 바꾼 커밋은 `.git-blame-ignore-revs`에 적는다.
- 코드 주석은 기본적으로 쓰지 않는다. 코드만 읽어서는 알 수 없는 제약만 한두 줄로 쓴다. 내력과 이유는 커밋 메시지에 쓴다.
- 새 헬퍼보다 기존 흐름을 먼저 고친다.
- 설계와 다르게 구현해야 하면 코드에서 우회하지 말고 설계 문서를 고치는 것부터 제안한다.
- 동작이나 제스처를 더하거나 바꾸면 `crates/tutorial/steps.toml`의 둘러보기 단계도 고친다(`tests/tutorial.rs`가 확인한다).
- 직접 써 봐야 아는 것(손맛, 보이는 모습)은 작업을 끝낼 때 짧게 알린다. 자동으로 확인할 수 있는 것은 묻지 않는다.

## 문서를 쓸 때

- 문서에는 지금의 동작과 그 이유만 쓴다. 누가 언제 정했는지, 전에는 어땠는지, 무엇을 재 봤는지는 커밋 메시지에 쓴다. 누군가의 말을 옮겨 적지 않는다.
- 한 문단에 한 규칙. 긴 문단 대신 소제목, 목록, 표를 쓴다.
- 한국 개발자가 실제로 쓰는 말을 쓴다: 빌드하다, 연결하다, 페어링, 제스처, 나타난다·뜬다(UI가 "선다"가 아니라). 기기를 쓰는 이는 사용자, 이 레포에서 일하는 이는 개발자, 무언가를 차지한 쪽은 소유자다("사람", "주인"이라 쓰지 않는다).
- 설정 키는 그 결정에 걸린 것만 적는다. 키 목록, 기본값, 범위의 출처는 `subline config schema`다. IPC 명령과 필드는 `subline msg help`가, 설정 앱의 페이지는 코드가 출처다.
- 구현의 자리(함수, 파일)는 [코드 구조](docs/architecture.md)에, 측정과 검증 방법은 [시험과 검증](docs/testing.md)에 둔다.
- 한 가지는 한 문서에만 쓰고, 다른 곳에서는 링크한다.
- `docs/`의 문서는 한국어(`x.md`)가 원본이고 영어 번역(`x.en.md`)이 옆에 있다. 한국어를 고치면 같은 커밋에서 영어도 고친다. 둘은 제목의 수와 단계가 같고, 영어 문서의 링크와 그림은 영어 쪽(`.en.md`, `.en.svg`)을 가리킨다. 새 문서는 둘을 함께 넣고, 설계 문서는 [영어 지도](docs/design.en.md)에도 넣는다. 낱말은 [코드 구조](docs/architecture.md)의 용어 표와 이미 있는 영어 문서를 따른다.
- 정하지 않은 것은 [미결 질문](docs/design/open-questions.md)에 "다시 볼 때"와 "아는 것"과 함께 두고, 본문에서는 그 항목으로 링크한다. 그 밖의 표기(확정, 잠정)는 쓰지 않는다: 적힌 것이 지금의 동작이고 숫자는 설정이다.
- 앞으로 할 일과 아이디어는 [로드맵](docs/design/roadmap.md)에 둔다.
- 문서의 그림은 [`tools/figures/gen.py`](tools/figures/gen.py)의 함수 하나로 만들고, 문서는 그것이 쓴 `docs/figures/`의 SVG를 링크한다(`![설명](../figures/<이름>.svg)`, 설명은 그림이 보이는 것을 글로). SVG를 손으로 고치지 않는다: 색, 선, 글꼴은 `gen.py`의 `STYLE` 한 곳이다. 글이 든 그림은 한국어와 영어(`.en.svg`) 둘을 쓴다. `tools/figures/preview.sh`로 밝은 테마와 어두운 테마를 함께 본다.
- 레포의 Markdown은 `site/`가 웹사이트로 그린다. 문서를 더하거나 옮기거나 링크를 고쳤으면 `cd site && pnpm install && PAGES_BASE_PATH=/subline pnpm run build && PAGES_BASE_PATH=/subline pnpm run check`로 모든 문서의 페이지와 링크·앵커, 한국어와 영어의 짝을 본다. 사이트의 설계 묶음은 [설계](docs/design.md)의 "설계 문서" 절에서 읽으므로, 새 설계 문서는 그 지도에 넣는다.

## Rust를 쓸 때

코드 리뷰에서 되풀이해 나온 것들이다. 새 코드는 이것을 따르고, 옛 코드는 손댈 때 맞춘다. 모듈과 상태를 어떻게 나누는지는 [코드 구조의 늘릴 때의 규칙](docs/architecture.md)이다.

- 목록은 한 곳에 선언한다. 같은 이름들(IPC 요청, 엣지 구역, control center의 타일, 설정의 선택지)을 두 파일에 손으로 적지 않고, `subline_ipc`의 동작 표(`actions!`)처럼 한 줄에 이름과 속성을 둔 표에서 나머지를 만든다. 어쩔 수 없이 둘이면 둘이 같은지 보는 시험을 같이 넣는다.
- 프로젝트의 enum을 나누는 `match`에 `_ =>`를 쓰지 않는다. 변형을 더하면 컴파일러가 모든 곳을 묻게 한다.
- 닫힌 값 집합은 문자열이 아니라 enum이다. 설정의 선택지는 읽는 자리에서 한 번 enum으로 바꿔 넘기고, 밖에서 보이는 이름은 `name()`이나 serde 한 곳에서 만든다. `{:?}`로 이름을 만들거나 종류를 가리지 않는다.
- 단계가 있는 상태는 enum 하나로 둔다. 함께 올 수 없는 조합이 생기는 `bool`·`Option` 필드 묶음으로 두지 않는다. 단계는 틱이나 이벤트를 받는 한 곳에서만 나아가고, 그리기는 읽기만 하며, 다른 모듈은 그 필드를 직접 쓰지 않는다.
- 저장하는 값과 원소가 셋 이상인 반환값은 이름 있는 구조체다. 튜플을 `.2`로 읽거나 나란한 배열을 번호로 맞추지 않는다. 인자가 일곱을 넘으면 `#[allow(clippy::too_many_arguments)]` 대신 묶고, `bool` 인자가 둘이면 enum으로 받는다.
- 두 번째 화면이 같은 것을 필요로 하면 복사하지 않고 셸 키트(`parts/`, `draw.rs`, `touch.rs`)로 올린다. 간격, 줄 높이, 손가락이 누를 최소 크기, 길게 누르는 시간은 `theme`과 모양 묶음에서 읽고, 화면 파일에 제 `PAD`를 새로 두지 않는다.
- 같은 물음(이 디스플레이에 놓인 창, 보이는 모든 출력, 유휴가 막혔는지)은 메서드 하나로만 묻는다. 조건을 자리마다 다시 쓰면 한쪽만 고치게 된다.
- 시계는 받은 것을 쓴다. 그리기와 틱은 프레임 시각을, 합성한 입력 이벤트는 한 함수가 주는 시각을 쓴다. 그 안에서 `Instant::now()`를 따로 읽지 않는다.
- 설정 키는 글자 그대로 쓴다. `format!`으로 만들어야 하면 그 묶음을 `every_key_the_code_reads_is_a_knob`이 열거해 확인하게 한다.
- doc 주석은 그 항목과 함께 옮기고 함께 지운다. 주석이 드문 코드라 대상을 잃은 `///`가 더 해롭다: 커밋 전 staged diff에서 본다.
- `unwrap`·`expect`는 왜 실패할 수 없는지가 그 자리에서 보일 때만 쓴다. 클라이언트나 바깥 서비스가 만든 값에는 쓰지 않는다. 스레드나 타이머를 만들지 못해도 답을 기다리는 쪽은 답을 받아야 한다(잠금과 인증은 특히).
- `unsafe`마다 Safety 한 줄을 달고, 그 주변을 고칠 때 그 말이 아직 참인지 본다.
- 옛 키와 옛 형식을 읽는 코드를 남기지 않는다. 이름을 바꾸면 옛것을 읽는 가지와 그 시험을 같은 커밋에서 지운다.
- 시험은 시간이 아니라 일어난 일을 기다린다. 환경이 없어 건너뛰는 시험은 건너뛴다고 말한다.
