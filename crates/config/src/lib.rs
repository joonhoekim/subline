//! Settings: every knob with its description, unit, range and default in one table,
//! read from TOML (`~/.config/subline/config.toml`). A value that is missing, of the wrong
//! type or out of range falls back to its default with a warning; nothing in a settings file
//! can stop the shell.

use std::collections::{BTreeMap, BTreeSet};

pub mod displays;
pub mod file;
mod i18n;

/// The settings format's version; files from later versions are read for the keys known here.
pub const VERSION: i64 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
    Choice(&'static str),
    /// sRGB, written `"#rrggbb"`.
    Color([u8; 3]),
}

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Number { min: f64, max: f64 },
    Bool,
    Choice(&'static [&'static str]),
    Color,
}

#[derive(Debug)]
pub struct Knob {
    /// `section.name`, as written in the file.
    pub key: &'static str,
    /// A few words for a settings screen.
    pub title: &'static str,
    pub kind: Kind,
    pub default: Value,
    pub unit: &'static str,
    /// What it does, for people and for agents editing the file.
    pub about: &'static str,
}

const fn number(key: &'static str, title: &'static str, default: f64, min: f64, max: f64, unit: &'static str, about: &'static str) -> Knob {
    Knob { key, title, kind: Kind::Number { min, max }, default: Value::Number(default), unit, about }
}

const fn flag(key: &'static str, title: &'static str, default: bool, about: &'static str) -> Knob {
    Knob { key, title, kind: Kind::Bool, default: Value::Bool(default), unit: "", about }
}

/// A shell action keys and gestures call by name, the name the settings and IPC write.
#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    /// A few words for a settings screen.
    pub label: &'static str,
    /// A three- or four-finger gesture can be bound to it.
    pub gesture: bool,
}

const fn action(name: &'static str, label: &'static str, gesture: bool) -> Action {
    Action { name, label, gesture }
}

const ACTION_LIST: [Action; 28] = [
    action("focus-column-left", "왼쪽 창으로", true),
    action("focus-column-right", "오른쪽 창으로", true),
    action("focus-workspace-up", "위 워크스페이스로", true),
    action("focus-workspace-down", "아래 워크스페이스로", true),
    action("focus-default-workspace", "기본 워크스페이스·칸으로", true),
    action("move-column-left", "창을 왼쪽으로 옮기기", false),
    action("move-column-right", "창을 오른쪽으로 옮기기", false),
    action("move-column-to-workspace-up", "창을 위 워크스페이스로 옮기기", false),
    action("move-column-to-workspace-down", "창을 아래 워크스페이스로 옮기기", false),
    action("move-window-to-display-left", "창을 왼쪽 디스플레이로 보내기", false),
    action("move-window-to-display-right", "창을 오른쪽 디스플레이로 보내기", false),
    action("move-window-to-display-up", "창을 위 디스플레이로 보내기", false),
    action("move-window-to-display-down", "창을 아래 디스플레이로 보내기", false),
    action("cycle-column-width", "창 폭 차례로 바꾸기", false),
    action("widen-column", "창 넓히기", false),
    action("narrow-column", "창 좁히기", false),
    action("maximize-tile", "타일을 칸 가득 키우기", true),
    action("toggle-fullscreen", "전체 화면 켜고 끄기", true),
    action("close-window", "창 닫기", false),
    action("toggle-dock", "독 열고 닫기", false),
    action("home", "홈", true),
    action("overview", "오버뷰", true),
    action("control-center", "컨트롤 센터", true),
    action("notifications", "알림", true),
    action("toggle-keyboard", "화상 키보드 열고 닫기", true),
    action("screenshot", "스크린샷 찍기", false),
    action("terminal", "터미널 열기", false),
    action("restart", "컴포지터 다시 시작", false),
];

/// Every action, in the order a settings screen lists them.
pub static ACTIONS: &[Action] = &ACTION_LIST;

impl Action {
    pub fn get(name: &str) -> Option<&'static Action> {
        ACTIONS.iter().find(|a| a.name == name)
    }
}

const GESTURE_COUNT: usize = {
    let (mut i, mut n) = (0, 1);
    while i < ACTION_LIST.len() {
        if ACTION_LIST[i].gesture {
            n += 1;
        }
        i += 1;
    }
    n
};

const GESTURE_LIST: [&str; GESTURE_COUNT] = {
    let mut list = ["none"; GESTURE_COUNT];
    let (mut i, mut n) = (0, 1);
    while i < ACTION_LIST.len() {
        if ACTION_LIST[i].gesture {
            list[n] = ACTION_LIST[i].name;
            n += 1;
        }
        i += 1;
    }
    list
};

/// What a three- or four-finger gesture can be bound to: "none", then the actions that take a
/// gesture.
pub static GESTURE_ACTIONS: &[&str] = &GESTURE_LIST;

const fn gesture(key: &'static str, title: &'static str, default: &'static str, about: &'static str) -> Knob {
    Knob { key, title, kind: Kind::Choice(GESTURE_ACTIONS), default: Value::Choice(default), unit: "", about }
}

const fn color(key: &'static str, title: &'static str, default: [u8; 3], about: &'static str) -> Knob {
    Knob { key, title, kind: Kind::Color, default: Value::Color(default), unit: "", about }
}

/// The named accent colours, libadwaita's, in its order; `appearance.accent` picks one or `custom`.
pub static ACCENTS: &[(&str, [u8; 3])] = &[
    ("blue", [0x35, 0x84, 0xe4]),
    ("teal", [0x21, 0x90, 0xa4]),
    ("green", [0x3a, 0x94, 0x4a]),
    ("yellow", [0xc8, 0x88, 0x00]),
    ("orange", [0xed, 0x5b, 0x00]),
    ("red", [0xe6, 0x2d, 0x42]),
    ("pink", [0xd5, 0x61, 0x99]),
    ("purple", [0x91, 0x41, 0xac]),
    ("slate", [0x6f, 0x83, 0x96]),
];

/// Every knob subline reads.
pub static KNOBS: &[Knob] = &[
    number("gesture.edge_mm", "엣지 폭", 3.5, 2.0, 8.0, "mm", "화면 위·아래 끝에서 이만큼 안에서 시작한 터치는 셸이 바로 가져간다"),
    number("gesture.decision_window_ms", "세 손가락 판정 시간", 60.0, 20.0, 200.0, "ms", "세 번째 손가락이 첫 손가락 뒤 이 시간 안에 닿아야 셸 제스처 후보가 된다"),
    number("gesture.move_threshold_mm", "움직임 문턱", 3.0, 1.0, 10.0, "mm", "손가락이 이만큼 움직여야 제스처가 시작된다"),
    number("gesture.pinch_mm", "핀치 문턱", 3.0, 1.0, 10.0, "mm", "손가락 사이가 이만큼 좁아지거나 넓어지고 그 변화가 손가락들이 함께 움직인 거리보다 크면 쓸기가 아니라 핀치다"),
    number("gesture.spring_omega", "스프링 세기", 20.0, 8.0, 40.0, "1/s", "손을 뗀 뒤의 스프링 상수. 클수록 빨리 멈춘다"),
    number("gesture.dock_mm", "독 거리", 25.0, 10.0, 60.0, "mm", "하단 끌기: 이보다 짧으면 독, 길면 오버뷰"),
    number("gesture.home_mm", "홈 거리", 50.0, 20.0, 100.0, "mm", "하단 끌기: 이보다 길면 홈"),
    number("gesture.flick_mm_s", "던지기 속도", 300.0, 100.0, 1000.0, "mm/s", "하단에서 이보다 빠르게 던지면 거리와 상관없이 홈"),
    number("gesture.keyboard_edge_from", "키보드 엣지 시작 높이", 0.6, 0.2, 0.9, "화면 높이 비율", "우측 엣지의 이 높이 아래에서 안쪽으로 쓸면 키보드를 부른다"),
    number("gesture.keyboard_mm", "키보드 호출 거리", 10.0, 4.0, 30.0, "mm", "우측 엣지에서 키보드를 부르려면 이만큼 안쪽으로 쓸어야 한다"),
    gesture("gestures.three.left", "세 손가락 왼쪽", "focus-column-right", "세 손가락으로 왼쪽으로 쓸 때"),
    gesture("gestures.three.right", "세 손가락 오른쪽", "focus-column-left", "세 손가락으로 오른쪽으로 쓸 때"),
    gesture("gestures.three.up", "세 손가락 위", "focus-workspace-down", "세 손가락으로 위로 쓸 때"),
    gesture("gestures.three.down", "세 손가락 아래", "focus-workspace-up", "세 손가락으로 아래로 쓸 때"),
    gesture("gestures.three.pinch_in", "세 손가락 모으기", "none", "세 손가락을 모을 때"),
    gesture("gestures.three.pinch_out", "세 손가락 벌리기", "none", "세 손가락을 벌릴 때"),
    gesture("gestures.four.left", "네 손가락 왼쪽", "focus-column-right", "네 손가락으로 왼쪽으로 쓸 때. 지금 할 수 없는 동작이면 세 손가락과 같다"),
    gesture("gestures.four.right", "네 손가락 오른쪽", "focus-column-left", "네 손가락으로 오른쪽으로 쓸 때. 지금 할 수 없는 동작이면 세 손가락과 같다"),
    gesture("gestures.four.up", "네 손가락 위", "overview", "네 손가락으로 위로 쓸 때. 지금 할 수 없는 동작이면 세 손가락과 같다"),
    gesture("gestures.four.down", "네 손가락 아래", "focus-workspace-up", "네 손가락으로 아래로 쓸 때. 지금 할 수 없는 동작이면 세 손가락과 같다"),
    gesture("gestures.four.pinch_in", "네 손가락 모으기", "overview", "네 손가락을 모을 때. 지금 할 수 없는 동작이면 세 손가락과 같다"),
    gesture("gestures.four.pinch_out", "네 손가락 벌리기", "none", "네 손가락을 벌릴 때. 지금 할 수 없는 동작이면 세 손가락과 같다"),
    flag("haptics.enabled", "제스처 진동", true, "제스처 단계 경계의 진동"),
    flag("haptics.keys", "키 진동", true, "화상 키보드 키를 누를 때의 진동"),
    flag("sound.volume_feedback", "음량 바꿀 때 소리", true, "control center의 음량 슬라이더에서 손을 떼거나 음량 키를 누를 때 새 음량으로 짧은 소리를 낸다(테마의 audio-volume-change)"),
    Knob {
        key: "display.rotation_animation",
        title: "회전 애니메이션",
        kind: Kind::Choice(&["none", "turn"]),
        default: Value::Choice("none"),
        unit: "",
        about: "자동 회전 때의 애니메이션: none(바로 바뀜), turn(옛 화면과 새 화면이 함께 돈다)",
    },
    number("display.scale", "배율", 2.0, 1.0, 3.0, "배", "글자와 버튼의 크기. 화면 픽셀에 대한 배율이다. 정하지 않으면 내장 화면의 밀도로 고른다(모르면 2). 기기 세션에서만 바뀐다"),
    number("pointer.speed", "포인터 속도", 0.0, -1.0, 1.0, "", "마우스·터치패드 포인터의 빠르기. 0이 기본, -1이 가장 느리고 1이 가장 빠르다"),
    flag("pointer.natural_scroll", "자연 스크롤", false, "마우스 휠·터치패드 스크롤이 화면 내용을 미는 방향으로 움직인다"),
    flag("touchpad.tap", "탭하여 클릭", true, "터치패드를 탭하면 클릭한다"),
    number("display.idle_off_min", "화면 꺼짐", 5.0, 0.0, 60.0, "분", "입력이 없으면 이만큼 뒤에 화면을 끈다. 0이면 끄지 않는다. 동영상처럼 앱이 막으면 끄지 않는다"),
    Knob {
        key: "workspaces.mode",
        title: "워크스페이스 방식",
        kind: Kind::Choice(&["grid", "fixed", "dynamic"]),
        default: Value::Choice("grid"),
        unit: "",
        about: "grid(격자): 화면 크기의 칸이 줄과 칸으로 놓이고, 한 칸의 창들은 칸을 반씩 나눠 쓴다. 빈 칸은 홈을 보인다. fixed(고정): 정한 수의 리본이 위아래로 늘 있고 비어도 남는다. 빈 워크스페이스는 홈을 보인다. dynamic(아래로 쌓기): 창을 놓으면 아래에 새 워크스페이스가 생기고 비면 사라진다",
    },
    number("workspaces.count", "워크스페이스 수", 3.0, 1.0, 9.0, "개", "고정 방식에서 늘 있는 워크스페이스 수, 격자 방식에서는 줄 수(홀수만, 짝수는 하나 큰 홀수로 읽는다). 줄이면 없어지는 워크스페이스의 창은 마지막 워크스페이스로, 격자에서는 가장 가까운 칸으로 간다"),
    number("workspaces.columns", "칸 수", 3.0, 1.0, 9.0, "개", "격자 방식에서 한 줄의 칸 수(홀수만, 짝수는 하나 큰 홀수로 읽는다). 줄이면 없어지는 칸의 창은 가장 가까운 칸으로 간다"),
    number("workspaces.default", "기본 워크스페이스", 2.0, 1.0, 9.0, "번째", "고정 방식에서 로그인할 때 여는 워크스페이스. 수보다 크면 마지막 것이다. 격자 방식은 늘 가운데 칸에서 시작한다"),
    Knob {
        key: "workspaces.start",
        title: "시작 워크스페이스",
        kind: Kind::Choice(&["default", "last"]),
        default: Value::Choice("default"),
        unit: "",
        about: "고정·격자 방식에서 로그인할 때 어디서 시작할지: default(기본 워크스페이스), last(마지막에 있던 워크스페이스). 창 배치는 어느 쪽이든 '다시 열기'를 따른다",
    },
    number("overview.zoom", "오버뷰 크기", 0.5, 0.2, 0.99, "배", "오버뷰에서 창과 칸을 보는 크기. 작을수록 멀리서 더 많이 본다. 격자에서 오버뷰를 한 번 더 부르면 격자 전체를 보는 한눈에 보기가 된다"),
    flag("overview.esc", "Esc로 오버뷰 나가기", false, "Esc로 한눈에 보기에서 오버뷰로, 오버뷰에서 포커스된 창(칸)으로 돌아간다. 끄면 오버뷰에서도 Esc는 앱으로 간다"),
    flag("overview.list", "워크스페이스 목록", true, "오버뷰 왼쪽에 워크스페이스 목록과 설정 줄을 보인다. 끄면 오버뷰 밖에서 워크스페이스를 옮길 때도 목록이 나타나지 않고, 그 자리를 오버뷰가 쓴다"),
    flag("overview.labels", "타일 이름 줄", true, "오버뷰의 타일 위에 앱 아이콘, 창 제목, 닫기 버튼을 보인다. 끄면 이름 줄과 그 자리로 벌리던 간격이 없어진다"),
    Knob {
        key: "background.fit",
        title: "배경 맞추기",
        kind: Kind::Choice(&["fill", "fit", "center"]),
        default: Value::Choice("fill"),
        unit: "",
        about: "배경 그림을 화면에 놓는 방식: fill(채우기, 넘치는 쪽을 잘라 화면을 채운다), fit(맞추기, 그림 전체가 보이고 남는 곳은 단색), center(가운데, 크기를 바꾸지 않는다)",
    },
    Knob {
        key: "empty.content",
        title: "빈 칸에 보일 것",
        kind: Kind::Choice(&["home", "none", "cover"]),
        default: Value::Choice("cover"),
        unit: "",
        about: "창이 없는 칸(워크스페이스)에 보일 것: home(홈), none(배경과 독만), cover(칸 표지: 칸 이름, 격자 속 자리, 시계. 위로 밀면 홈이 올라온다). 하단 끌기와 홈 단축키는 어느 것에서나 홈을 부른다",
    },
    flag("empty.follow_physical", "물리 키보드 따라가기", true, "물리 키보드가 연결돼 있으면 빈 칸에 아무것도 두지 않고(없음), 없으면 홈을 보인다. 켜져 있는 동안 '빈 칸에 보일 것'을 대신한다"),
    flag("session.restore", "다시 열기", true, "다음 로그인 때 열려 있던 앱을 다시 열고 워크스페이스·순서·폭을 돌려준다"),
    flag("hints.handle", "하단 핸들", true, "하단 핸들을 그린다. 꺼도 하단 엣지 제스처는 동작한다"),
    flag("hints.keyboard", "키보드 힌트", true, "우측 엣지의 키보드 힌트를 그린다"),
    flag("shell.strip", "상단 스트립", true, "subline의 상단 스트립을 그리고 그 높이를 창 자리에서 뺀다. 다른 셸(DankMaterialShell 등)의 바를 쓸 때 끈다"),
    flag("shell.dock", "독", true, "하단 끌기와 홈에서 subline의 독을 보인다. 끄면 독이 나오지 않는다"),
    flag("shell.osk", "화상 키보드", true, "subline의 화상 키보드를 쓴다. 끄면 입력칸에서도, 우측 엣지나 단축키로도 뜨지 않는다"),
    flag("shell.edges", "엣지 제스처", true, "화면 위·아래·오른쪽 끝에서 시작한 터치를 셸이 가져간다(패널, 독·홈·오버뷰, 키보드). 끄면 끝의 터치도 앱이나 다른 셸의 것이다"),
    flag("notifications.server", "알림 서버", true, "세션 버스의 알림 이름(org.freedesktop.Notifications)을 subline이 맡는다. 끄면 다른 알림 데몬(DankMaterialShell, mako 등)이 맡을 수 있게 놓아 둔다"),
    flag("strip.ribbon_icons", "창 아이콘", true, "상단 스트립 가운데에 리본 순서대로 창 아이콘을 보인다"),
    flag("panel.system_tab", "시스템 탭", true, "상단 가운데에서 내리는 패널에 시스템 탭(CPU, 메모리, GPU, 디스크, 네트워크, 온도, 배터리)을 둔다. 탭이 보이는 동안만 1초마다 읽는다"),
    flag("panel.media_tab", "미디어 탭", true, "상단 가운데에서 내리는 패널에 미디어 탭(재생 중인 앱의 그림·제목, 위치 막대, 재생 단추, 다른 플레이어)을 둔다"),
    Knob {
        key: "monitor.sensors",
        title: "온도 센서",
        kind: Kind::Choice(&["auto", "none"]),
        default: Value::Choice("auto"),
        unit: "",
        about: "시스템 탭에 보일 온도: auto(가장 뜨거운 온도와 이름 있는 센서 네 개까지), none(온도를 보이지 않는다)",
    },
    flag("keyboard.follow_physical", "물리 키보드 따라가기", true, "물리 키보드가 연결돼 있으면 입력칸을 눌러도 화상 키보드를 띄우지 않고, 없으면 띄운다. 켜져 있는 동안 '입력할 때 띄우기'를 대신한다"),
    flag("keyboard.auto_show", "입력할 때 띄우기", true, "입력칸에 포커스가 가면 화상 키보드를 띄운다. 끄면 우측 엣지 쓸기나 단축키로 부를 때만 뜬다"),
    flag("keyboard.preview", "글자 미리보기", false, "화상 키보드에서 누른 글자를 키 위에 크게 보인다"),
    flag("keyboard.long_press", "길게 눌러 다른 글자", true, "화상 키보드의 글자 키를 길게 누르면 같은 자리의 Shift·기호 글자를 고른다. 켜면 키 귀퉁이에 무엇이 나오는지 작게 적힌다"),
    Knob {
        key: "keyboard.input_method",
        title: "입력기",
        kind: Kind::Choice(&["auto", "builtin", "external"]),
        default: Value::Choice("auto"),
        unit: "",
        about: "앱 입력란에 글자를 조합하는 쪽: builtin(subline의 한글 조합, 화상 키보드와 한/영 키), external(fcitx5 같은 input-method-v2 입력기), auto(입력기가 붙어 있으면 그것, 없으면 builtin). 셸의 입력칸(홈 검색, 로그인)은 언제나 builtin이다",
    },
    number("keyboard.repeat_delay_ms", "반복 지연", 500.0, 150.0, 2000.0, "ms", "키를 누르고 있으면 이 시간 뒤부터 반복된다"),
    number("keyboard.repeat_rate", "반복 속도", 30.0, 5.0, 60.0, "회/s", "키 반복 속도"),
    Knob {
        key: "keys.preset",
        title: "단축키 묶음",
        kind: Kind::Choice(&["default", "ijkl"]),
        default: Value::Choice("default"),
        unit: "",
        about: "단축키 묶음: default(subline 기본), ijkl(niri·Hyprland에서 쓰던 IJKL 키맵). [keys.bind]의 \"조합\" = \"동작\"이 그 위에 덧씌워진다",
    },
    Knob {
        key: "keys.mod",
        title: "Mod 키",
        kind: Kind::Choice(&["super", "alt"]),
        default: Value::Choice("super"),
        unit: "",
        about: "단축키의 Mod 키. 다른 데스크톱 안에 중첩해 띄우면 Super를 그쪽이 가져가므로 Alt를 쓴다",
    },
    Knob {
        key: "appearance.accent",
        title: "강조색",
        kind: Kind::Choice(&["blue", "teal", "green", "yellow", "orange", "red", "pink", "purple", "slate", "custom"]),
        default: Value::Choice("blue"),
        unit: "",
        about: "subline의 강조색. custom이면 '직접 고른 강조색'을 쓴다",
    },
    color("appearance.accent_color", "직접 고른 강조색", [0x35, 0x84, 0xe4], "강조색이 custom일 때 쓰는 색"),
    flag("appearance.sync_apps", "앱 강조색 맞추기", true, "강조색을 GTK 앱에도 알린다(GNOME의 accent-color). 직접 고른 색은 가장 가까운 이름 있는 색으로 알린다. 끄면 건드리지 않는다"),
    Knob {
        key: "dock.backdrop",
        title: "독 판",
        kind: Kind::Choice(&["light", "outline"]),
        default: Value::Choice("light"),
        unit: "",
        about: "light(판을 조금 밝게) 또는 outline(어두운 판에 얇은 밝은 테두리). 어두운 화면 위에서 독이 묻히지 않게 한다",
    },
    flag("focus.highlight", "포커스 강조", true, "화면에 창이 둘 이상 보일 때 포커스된 창을 표시한다. 창 하나가 화면을 채우면 아무것도 그리지 않는다"),
    flag("focus.border", "테두리", true, "포커스된 창 가장자리 안쪽에 얇은 테두리를 그린다"),
    Knob {
        key: "focus.border_color",
        title: "테두리 색",
        kind: Kind::Choice(&["accent", "custom"]),
        default: Value::Choice("accent"),
        unit: "",
        about: "accent(강조색 따르기) 또는 custom('직접 고른 테두리 색')",
    },
    color("focus.border_custom", "직접 고른 테두리 색", [0x35, 0x84, 0xe4], "테두리 색이 custom일 때 쓰는 색"),
    flag("focus.dim", "다른 창 어둡게", false, "포커스되지 않은 창을 조금 어둡게 덮는다"),
    number("focus.dim_strength", "어둡게 하는 정도", 0.15, 0.05, 0.6, "비율", "다른 창을 덮는 검정의 불투명도"),
];

impl Settings {
    /// The accent colour: the named one picked, or the custom one.
    pub fn accent(&self) -> [u8; 3] {
        match self.choice("appearance.accent") {
            "custom" => self.color("appearance.accent_color"),
            name => ACCENTS.iter().find(|(n, _)| *n == name).map_or(ACCENTS[0].1, |(_, c)| *c),
        }
    }

    /// The named accent closest to the accent, for what knows only the named ones.
    pub fn accent_name(&self) -> &'static str {
        let accent = self.accent();
        let distance = |c: &[u8; 3]| (0..3).map(|i| (c[i] as i32 - accent[i] as i32).pow(2)).sum::<i32>();
        ACCENTS.iter().min_by_key(|(_, c)| distance(c)).map_or("blue", |(n, _)| n)
    }

    pub fn focus_border_color(&self) -> [u8; 3] {
        match self.choice("focus.border_color") {
            "custom" => self.color("focus.border_custom"),
            _ => self.accent(),
        }
    }
}

/// `"#rrggbb"` (the `#` optional).
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn color_text([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    values: BTreeMap<&'static str, Value>,
    /// Knobs the file gives a usable value, or the shell set.
    given: BTreeSet<&'static str>,
    /// `[keys.bind]`: key combination → action, in file order.
    pub bindings: Vec<(String, String)>,
    /// `[workspaces] names`: the first workspace's name first; empty for none.
    pub workspace_names: Vec<String>,
    /// `[workspaces] names_2` … `names_9`: the cells of grids 2 to 9, as `names` are grid 1's.
    pub grid_names: BTreeMap<usize, Vec<String>>,
    /// `[workspaces] size_1` … `size_9` = `"칸x줄"`: a grid's own (rows, columns) in grid mode;
    /// the others have `count` and `columns`.
    pub grid_sizes: BTreeMap<usize, (usize, usize)>,
    /// `[dock] pinned`: desktop file ids or app_ids, in dock order.
    pub dock_pinned: Vec<String>,
    /// `[background] image`: a picture file's path; empty for the plain colour.
    pub background_image: String,
    /// `[touch] output`: the display an external (USB) touchscreen lies on, by connector
    /// ("DP-1") or a piece of its EDID ("make|model|serial"); empty for the first monitor.
    pub touch_output: String,
    /// `[display] shader`: a fragment shader file every frame goes through (Hyprland's
    /// screen_shader); empty for none.
    pub display_shader: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { values: KNOBS.iter().map(|k| (k.key, k.default)).collect(), given: BTreeSet::new(), bindings: Vec::new(), workspace_names: Vec::new(), grid_names: BTreeMap::new(), grid_sizes: BTreeMap::new(), dock_pinned: Vec::new(), background_image: String::new(), touch_output: String::new(), display_shader: String::new() }
    }
}

impl Settings {
    /// Reads a settings file; anything it cannot use is left at its default and reported.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut settings = Self::default();
        let mut warnings = Vec::new();
        let table: toml::Table = match text.parse() {
            Ok(table) => table,
            Err(err) => return (settings, vec![format!("설정 파일을 읽지 못해 기본값을 씁니다: {err}")]),
        };
        for (section, entries) in &table {
            if section == "version" {
                match entries.as_integer() {
                    Some(v) if v > VERSION => warnings.push(format!("version {v}은 이 subline({VERSION})보다 새 형식입니다. 아는 값만 읽습니다")),
                    Some(_) => {}
                    None => warnings.push("version은 정수여야 합니다".to_owned()),
                }
                continue;
            }
            let Some(entries) = entries.as_table() else {
                warnings.push(format!("[{section}]는 표여야 합니다"));
                continue;
            };
            for (name, value) in entries {
                let key = format!("{section}.{name}");
                if key == "keys.bind" {
                    match value.as_table() {
                        Some(binds) => {
                            for (combo, action) in binds {
                                match action.as_str() {
                                    Some(action) => settings.bindings.push((combo.clone(), action.to_owned())),
                                    None => warnings.push(format!("keys.bind.{combo}: 동작은 문자열이어야 합니다")),
                                }
                            }
                        }
                        None => warnings.push("[keys.bind]는 표여야 합니다".to_owned()),
                    }
                    continue;
                }
                if key == "workspaces.names" {
                    match value.as_array() {
                        Some(names) => settings.workspace_names = names.iter().map(|n| n.as_str().unwrap_or("").trim().to_owned()).collect(),
                        None => warnings.push("workspaces.names는 문자열 목록이어야 합니다".to_owned()),
                    }
                    continue;
                }
                if let Some(n) = key.strip_prefix("workspaces.names_").and_then(|n| n.parse::<usize>().ok()).filter(|n| (2..=9).contains(n)) {
                    match value.as_array() {
                        Some(names) => {
                            settings.grid_names.insert(n, names.iter().map(|n| n.as_str().unwrap_or("").trim().to_owned()).collect());
                        }
                        None => warnings.push(format!("{key}는 문자열 목록이어야 합니다")),
                    }
                    continue;
                }
                if let Some(n) = key.strip_prefix("workspaces.size_").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=9).contains(n)) {
                    match value.as_str().and_then(parse_grid_size) {
                        Some((rows, columns)) => {
                            let odd = |n: usize| n | 1;
                            if (odd(rows), odd(columns)) != (rows, columns) {
                                warnings.push(format!("{key}: 격자의 줄과 칸은 홀수라 {}x{}로 읽습니다", odd(columns), odd(rows)));
                            }
                            settings.grid_sizes.insert(n, (odd(rows), odd(columns)));
                        }
                        None => warnings.push(format!("{key}는 \"칸x줄\" 꼴(1~9, 예: \"5x3\")이어야 합니다. workspaces.count와 columns를 씁니다")),
                    }
                    continue;
                }
                if key == "dock.pinned" {
                    match value.as_array() {
                        Some(apps) => {
                            for app in apps {
                                match app.as_str().map(str::trim) {
                                    Some(id) if !id.is_empty() && !settings.dock_pinned.iter().any(|p| p == id) => settings.dock_pinned.push(id.to_owned()),
                                    Some(_) => {}
                                    None => warnings.push("dock.pinned: 앱은 문자열이어야 합니다".to_owned()),
                                }
                            }
                        }
                        None => warnings.push("dock.pinned는 문자열 목록이어야 합니다".to_owned()),
                    }
                    continue;
                }
                if key == "touch.output" {
                    match value.as_str() {
                        Some(output) => settings.touch_output = output.trim().to_owned(),
                        None => warnings.push("touch.output는 문자열이어야 합니다".to_owned()),
                    }
                    continue;
                }
                if key == "display.shader" {
                    match value.as_str() {
                        Some(path) => settings.display_shader = path.trim().to_owned(),
                        None => warnings.push("display.shader는 파일 경로(문자열)여야 합니다".to_owned()),
                    }
                    continue;
                }
                if key == "background.image" {
                    match value.as_str() {
                        Some(path) => settings.background_image = path.trim().to_owned(),
                        None => warnings.push("background.image는 파일 경로(문자열)여야 합니다".to_owned()),
                    }
                    continue;
                }
                settings.read_knob(key, value, &mut warnings);
            }
        }
        if settings.choice("workspaces.mode") == "grid" {
            for key in ["workspaces.count", "workspaces.columns"] {
                let n = settings.number(key).round();
                if n % 2.0 == 0.0 {
                    warnings.push(format!("{key}: 격자의 줄과 칸은 홀수라 {n} 대신 {}로 읽습니다", n + 1.0));
                    settings.values.insert(key, Value::Number(n + 1.0));
                }
            }
        }
        (settings, warnings)
    }

    /// A knob's value, or a table of knobs under `key` (`[gestures] three.left = ...`).
    fn read_knob(&mut self, key: String, value: &toml::Value, warnings: &mut Vec<String>) {
        let Some(knob) = KNOBS.iter().find(|k| k.key == key) else {
            let prefix = format!("{key}.");
            match value.as_table() {
                Some(table) if KNOBS.iter().any(|k| k.key.starts_with(&prefix)) => {
                    for (name, value) in table {
                        self.read_knob(format!("{prefix}{name}"), value, warnings);
                    }
                }
                _ if key == "workspaces.grids" => warnings.push("workspaces.grids는 이제 없습니다. 격자는 Mod+숫자로 부를 때 생깁니다".to_owned()),
                _ => warnings.push(format!("모르는 설정 {key}")),
            }
            return;
        };
        match read(knob, value) {
            Ok(v) => {
                self.values.insert(knob.key, v);
                self.given.insert(knob.key);
            }
            Err(why) => warnings.push(format!("{key}: {why}, 기본값을 씁니다")),
        }
    }

    /// The names of grid `grid`'s cells (counted from 0) in order.
    pub fn cell_names(&self, grid: usize) -> &[String] {
        match grid {
            0 => &self.workspace_names,
            g => self.grid_names.get(&(g + 1)).map_or(&[], Vec::as_slice),
        }
    }

    /// Grid `grid`'s (counted from 0) rows and columns in grid mode: its own size, else
    /// `workspaces.count` by `workspaces.columns`.
    pub fn grid_size(&self, grid: usize) -> (usize, usize) {
        self.grid_sizes.get(&(grid + 1)).copied().unwrap_or_else(|| self.default_grid_size())
    }

    pub fn default_grid_size(&self) -> (usize, usize) {
        (self.number("workspaces.count").round() as usize, self.number("workspaces.columns").round() as usize)
    }

    pub fn number(&self, key: &str) -> f64 {
        match self.values.get(key) {
            Some(Value::Number(v)) => *v,
            _ => panic!("no number setting {key}"),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        match self.values.get(key) {
            Some(Value::Bool(v)) => *v,
            _ => panic!("no flag setting {key}"),
        }
    }

    pub fn choice(&self, key: &str) -> &'static str {
        match self.values.get(key) {
            Some(Value::Choice(v)) => v,
            _ => panic!("no choice setting {key}"),
        }
    }

    pub fn color(&self, key: &str) -> [u8; 3] {
        match self.values.get(key) {
            Some(Value::Color(v)) => *v,
            _ => panic!("no color setting {key}"),
        }
    }
}

fn read(knob: &Knob, value: &toml::Value) -> Result<Value, String> {
    match knob.kind {
        Kind::Number { min, max } => {
            let v = value.as_float().or_else(|| value.as_integer().map(|i| i as f64)).ok_or("숫자여야 합니다")?;
            if (min..=max).contains(&v) { Ok(Value::Number(v)) } else { Err(format!("{v}는 {min}~{max} 밖입니다")) }
        }
        Kind::Bool => value.as_bool().map(Value::Bool).ok_or_else(|| "true나 false여야 합니다".to_owned()),
        Kind::Choice(choices) => {
            let v = value.as_str().ok_or("문자열이어야 합니다")?;
            choices.iter().find(|c| **c == v).map(|c| Value::Choice(c)).ok_or_else(|| format!("{v}는 {} 중 하나여야 합니다", choices.join(", ")))
        }
        Kind::Color => {
            let v = value.as_str().ok_or("\"#rrggbb\" 꼴의 문자열이어야 합니다")?;
            parse_color(v).map(Value::Color).ok_or_else(|| format!("{v}는 \"#rrggbb\" 꼴이어야 합니다"))
        }
    }
}

/// The schema as a Markdown table: every knob, what it does, its unit, range and default.
pub fn schema_markdown() -> String {
    let mut out = format!("subline 설정 (version {VERSION}). `~/.config/subline/config.toml`, 저장하면 바로 적용된다.\n\n");
    out.push_str("| 키 | 설명 | 단위 | 범위 | 기본값 |\n| --- | --- | --- | --- | --- |\n");
    for knob in KNOBS {
        let range = match knob.kind {
            Kind::Number { min, max } => format!("{min}~{max}"),
            Kind::Bool => "true, false".to_owned(),
            Kind::Choice(c) => c.join(", "),
            Kind::Color => "\"#rrggbb\"".to_owned(),
        };
        let default = match knob.default {
            Value::Number(v) => v.to_string(),
            Value::Bool(v) => v.to_string(),
            Value::Choice(v) => format!("\"{v}\""),
            Value::Color(c) => format!("\"{}\"", color_text(c)),
        };
        out.push_str(&format!("| `{}` | {} | {} | {range} | {default} |\n", knob.key, knob.about, knob.unit));
    }
    out
}

/// The schema as JSON, for tools that build on it (the settings app reads `KNOBS` itself).
pub fn schema_json() -> String {
    let knobs: Vec<serde_json::Value> = KNOBS
        .iter()
        .map(|k| {
            let mut v = serde_json::json!({ "key": k.key, "title": k.title, "about": k.about, "unit": k.unit, "default": value_json(k.default) });
            match k.kind {
                Kind::Number { min, max } => {
                    v["kind"] = "number".into();
                    v["min"] = min.into();
                    v["max"] = max.into();
                }
                Kind::Bool => v["kind"] = "bool".into(),
                Kind::Choice(c) => {
                    v["kind"] = "choice".into();
                    v["choices"] = c.into();
                }
                Kind::Color => v["kind"] = "color".into(),
            }
            v
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "version": VERSION, "knobs": knobs })).unwrap()
}

fn value_json(value: Value) -> serde_json::Value {
    match value {
        Value::Number(v) => v.into(),
        Value::Bool(v) => v.into(),
        Value::Choice(v) => v.into(),
        Value::Color(c) => color_text(c).into(),
    }
}

impl Knob {
    pub fn get(key: &str) -> Option<&'static Knob> {
        KNOBS.iter().find(|k| k.key == key)
    }
}

impl Settings {
    /// The value of a knob, whatever its kind.
    pub fn value(&self, key: &str) -> Option<Value> {
        self.values.get(key).copied()
    }

    /// Sets a knob as a change from the shell would; an unknown key or a value of the wrong
    /// kind is ignored.
    pub fn set(&mut self, key: &str, value: Value) {
        if let Some(knob) = Knob::get(key)
            && std::mem::discriminant(&knob.default) == std::mem::discriminant(&value)
        {
            self.values.insert(knob.key, value);
            self.given.insert(knob.key);
        }
    }

    /// Whether the knob has a value of its own rather than its default; some defaults are
    /// worked out from the machine (`display.scale` from the panel's density).
    pub fn is_set(&self, key: &str) -> bool {
        self.given.contains(key)
    }
}

/// `text` with `key` set to `value`, or taken out for `None`; everything else in the file, its
/// comments and order included, stays as it was. A value equal to the default is taken out too,
/// so the file holds only what was changed.
pub fn edit(text: &str, key: &str, value: Option<Value>) -> Result<String, String> {
    let knob = Knob::get(key).ok_or_else(|| format!("모르는 설정 {key}"))?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let mut path: Vec<&str> = key.split('.').collect();
    let section = path.remove(0);
    let (name, within) = path.split_last().expect("knob keys are section.name");
    match value.filter(|v| *v != knob.default) {
        Some(v) => {
            let new: toml_edit::Value = match v {
                Value::Number(n) if n.fract() == 0.0 => (n as i64).into(),
                Value::Number(n) => n.into(),
                Value::Bool(b) => b.into(),
                Value::Choice(c) => c.into(),
                Value::Color(c) => color_text(c).into(),
            };
            let mut table = section_mut(&mut doc, section)?;
            for part in within {
                if table.get(part).is_none() {
                    let mut dotted = toml_edit::Table::new();
                    dotted.set_dotted(true);
                    table.insert(part, toml_edit::Item::Table(dotted));
                }
                table = table.get_mut(part).and_then(|t| t.as_table_like_mut()).ok_or_else(|| format!("{section}.{part}는 표여야 합니다"))?;
            }
            match table.get_mut(name).and_then(|item| item.as_value_mut()) {
                Some(value) => {
                    let decor = value.decor().clone();
                    *value = new;
                    *value.decor_mut() = decor;
                }
                None => {
                    table.insert(name, toml_edit::value(new));
                }
            }
        }
        None => {
            if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
                remove_path(table, &path);
                if table.is_empty() && !doc[section].as_table().is_some_and(|t| t.iter().any(|(_, v)| v.is_table())) {
                    doc.remove(section);
                }
            }
        }
    }
    Ok(doc.to_string())
}

/// The top-level table `name`, made when it is not there; one written inline stays inline.
fn section_mut<'a>(doc: &'a mut toml_edit::DocumentMut, name: &str) -> Result<&'a mut dyn toml_edit::TableLike, String> {
    if !doc.contains_key(name) {
        doc[name] = toml_edit::table();
    }
    doc[name].as_table_like_mut().ok_or_else(|| format!("[{name}]는 표여야 합니다"))
}

/// Takes out `path` and the tables it leaves empty on the way.
fn remove_path(table: &mut dyn toml_edit::TableLike, path: &[&str]) {
    match path {
        [] => {}
        [name] => {
            table.remove(name);
        }
        [part, rest @ ..] => {
            if let Some(inner) = table.get_mut(part).and_then(|t| t.as_table_like_mut()) {
                remove_path(inner, rest);
                if inner.is_empty() {
                    table.remove(part);
                }
            }
        }
    }
}

/// `text` with the workspace names set, the rest of the file as it was. Trailing empty
/// names are dropped, and with none left the key goes.
pub fn edit_workspace_names(text: &str, names: &[String]) -> Result<String, String> {
    edit_cell_names(text, 0, names)
}

/// `text` with the names of grid `grid`'s cells (counted from 0) set, as `edit_workspace_names`
/// sets grid 1's.
pub fn edit_cell_names(text: &str, grid: usize, names: &[String]) -> Result<String, String> {
    if grid > 8 {
        return Err(format!("격자 {}은 없습니다", grid + 1));
    }
    let key = match grid {
        0 => "names".to_owned(),
        g => format!("names_{}", g + 1),
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let keep = names.iter().rposition(|n| !n.trim().is_empty()).map_or(0, |i| i + 1);
    if keep == 0 {
        if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
            table.remove(&key);
            if table.is_empty() {
                doc.remove("workspaces");
            }
        }
    } else {
        let array: toml_edit::Array = names[..keep].iter().map(|n| n.trim()).collect();
        section_mut(&mut doc, "workspaces")?.insert(&key, toml_edit::value(array));
    }
    Ok(doc.to_string())
}

/// `"5x3"`: 5 columns and 3 rows, as (rows, columns), each 1 to 9.
pub fn parse_grid_size(text: &str) -> Option<(usize, usize)> {
    let (columns, rows) = text.trim().split_once(['x', 'X', '×'])?;
    let n = |t: &str| t.trim().parse::<usize>().ok().filter(|n| (1..=9).contains(n));
    Some((n(rows)?, n(columns)?))
}

pub fn grid_size_text((rows, columns): (usize, usize)) -> String {
    format!("{columns}x{rows}")
}

/// `text` with grid `grid`'s (counted from 0) own size set, or taken out for none; the rest of
/// the file as it was.
pub fn edit_grid_size(text: &str, grid: usize, size: Option<(usize, usize)>) -> Result<String, String> {
    if grid > 8 {
        return Err(format!("격자 {}은 없습니다", grid + 1));
    }
    let key = format!("size_{}", grid + 1);
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    match size {
        None => {
            if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
                table.remove(&key);
                if table.is_empty() {
                    doc.remove("workspaces");
                }
            }
        }
        Some(size) => {
            section_mut(&mut doc, "workspaces")?.insert(&key, toml_edit::value(grid_size_text(size)));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the dock's pinned apps set, the rest of the file as it was; with none the key goes.
pub fn edit_dock_pinned(text: &str, apps: &[String]) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    if apps.is_empty() {
        if let Some(table) = doc.get_mut("dock").and_then(|t| t.as_table_like_mut()) {
            table.remove("pinned");
            if table.is_empty() {
                doc.remove("dock");
            }
        }
        return Ok(doc.to_string());
    }
    let array: toml_edit::Array = apps.iter().map(String::as_str).collect();
    let dock = section_mut(&mut doc, "dock")?;
    match dock.get_mut("pinned").and_then(|item| item.as_value_mut()) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = array.into();
            *value.decor_mut() = decor;
        }
        None => {
            dock.insert("pinned", toml_edit::value(array));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the background picture set, the rest of the file as it was; an empty path takes
/// the key out.
pub fn edit_background_image(text: &str, path: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let path = path.trim();
    if path.is_empty() {
        if let Some(table) = doc.get_mut("background").and_then(|t| t.as_table_like_mut()) {
            table.remove("image");
            if table.is_empty() {
                doc.remove("background");
            }
        }
        return Ok(doc.to_string());
    }
    let background = section_mut(&mut doc, "background")?;
    match background.get_mut("image").and_then(|item| item.as_value_mut()) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = path.into();
            *value.decor_mut() = decor;
        }
        None => {
            background.insert("image", toml_edit::value(path));
        }
    }
    Ok(doc.to_string())
}

/// A key combination as its modifiers and key name ("Mod+Shift+J": `main` and `shift`, "J").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    /// The Mod key (`Mod` or `Super` in the file).
    pub main: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub key: String,
}

impl Combo {
    /// `None` when a modifier is unknown or the key is missing.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop()?.to_owned();
        let mut combo = Combo { main: false, shift: false, ctrl: false, alt: false, key };
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "super" => combo.main = true,
                "shift" => combo.shift = true,
                "ctrl" | "control" => combo.ctrl = true,
                "alt" => combo.alt = true,
                _ => return None,
            }
        }
        (!combo.key.is_empty()).then_some(combo)
    }

    /// As written in the file: "Mod+Shift+J".
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (on, name) in [(self.main, "Mod+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                out.push_str(name);
            }
        }
        out + &self.key
    }

    fn same(&self, other: &Combo) -> bool {
        (self.main, self.shift, self.ctrl, self.alt) == (other.main, other.shift, other.ctrl, other.alt) && self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// Whether two key combinations name the same keys.
pub fn same_combo(a: &str, b: &str) -> bool {
    match (Combo::parse(a), Combo::parse(b)) {
        (Some(a), Some(b)) => a.same(&b),
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// `text` with the `[keys.bind]` entry for `combo` set to `action`, or taken out for `None`;
/// everything else in the file stays as it was. An entry spelled differently for the same keys
/// is the one changed, keeping its place and comment; further ones for the same keys go.
pub fn edit_binding(text: &str, combo: &str, action: Option<&str>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let bind = doc.get_mut("keys").and_then(|k| k.get_mut("bind")).and_then(|b| b.as_table_like_mut());
    let mut done = false;
    if let Some(bind) = bind {
        let same: Vec<String> = bind.iter().map(|(k, _)| k.to_owned()).filter(|k| same_combo(k, combo)).collect();
        for (i, key) in same.iter().enumerate() {
            match (i, action) {
                (0, Some(action)) => {
                    if let Some(value) = bind.get_mut(key).and_then(|item| item.as_value_mut()) {
                        let decor = value.decor().clone();
                        *value = action.into();
                        *value.decor_mut() = decor;
                    }
                    done = true;
                }
                _ => {
                    bind.remove(key);
                }
            }
        }
        if bind.is_empty() {
            if let Some(keys) = doc.get_mut("keys").and_then(|k| k.as_table_like_mut()) {
                keys.remove("bind");
                if keys.is_empty() {
                    doc.remove("keys");
                }
            }
        }
    }
    if let (Some(action), false) = (action, done) {
        if !doc.contains_key("keys") {
            let mut keys = toml_edit::Table::new();
            keys.set_implicit(true);
            doc["keys"] = toml_edit::Item::Table(keys);
        }
        let keys = doc["keys"].as_table_like_mut().ok_or("[keys]는 표여야 합니다")?;
        if keys.get("bind").is_none() {
            keys.insert("bind", toml_edit::table());
        }
        let bind = keys.get_mut("bind").and_then(|b| b.as_table_like_mut()).ok_or("[keys.bind]는 표여야 합니다")?;
        bind.insert(combo.trim(), toml_edit::value(action));
    }
    Ok(doc.to_string())
}

/// `text` with every knob at its default (taken out of the file); key bindings, workspace
/// names, pinned apps and the background picture stay.
pub fn reset_knobs(text: &str) -> Result<String, String> {
    KNOBS.iter().try_fold(text.to_owned(), |text, knob| edit(&text, knob.key, None))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_key_the_code_reads_is_a_knob() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut unknown = Vec::new();
        let mut seen = 0;
        for dir in ["compositor/src", "settings/src"] {
            for entry in std::fs::read_dir(root.join(dir)).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for call in [".number(\"", ".flag(\"", ".choice(\"", ".color(\"", ".is_set(\""] {
                    for (at, _) in text.match_indices(call) {
                        let rest = &text[at + call.len()..];
                        let key = &rest[..rest.find('"').unwrap()];
                        // Desktop entries' keys ("NoDisplay") have no dot.
                        if !key.contains('.') {
                            continue;
                        }
                        seen += 1;
                        if Knob::get(key).is_none() {
                            unknown.push(format!("{}: {key}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(seen > 50, "the scan found the calls ({seen})");
        assert!(unknown.is_empty(), "not in KNOBS: {unknown:?}");
    }

    use super::*;

    #[test]
    fn combos_compare_by_keys() {
        assert!(same_combo("Mod+Shift+J", "shift+super+j"));
        assert!(same_combo("Mod+Comma", "Mod+comma"));
        assert!(!same_combo("Mod+J", "Mod+Shift+J"));
        assert!(!same_combo("Mod+J", "Mod+K"));
        assert!(same_combo("Hyper+J", "hyper+j"), "unknown modifiers compare as text");
        assert_eq!(Combo::parse("shift+super+j").unwrap().text(), "Mod+Shift+j");
        assert_eq!(Combo::parse("Mod+Ctrl+Alt+Shift+Left").unwrap().text(), "Mod+Ctrl+Alt+Shift+Left");
        assert!(Combo::parse("Mod+").is_none());
    }

    #[test]
    fn binding_edits_keep_the_file() {
        let text = "version = 1\n\n[keys]\npreset = \"ijkl\"\n\n[keys.bind]\n# my terminal\n\"Mod+Return\" = \"spawn:foot\" # foot\n\"Mod+E\" = \"none\"\n";
        let out = edit_binding(text, "mod+return", Some("spawn:kitty")).unwrap();
        assert!(out.contains("# my terminal\n\"Mod+Return\" = \"spawn:kitty\" # foot\n"), "{out}");
        let out = edit_binding(&out, "Mod+Shift+J", Some("move-column-left")).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.choice("keys.preset"), "ijkl");
        assert_eq!(
            s.bindings,
            [("Mod+Return".to_owned(), "spawn:kitty".to_owned()), ("Mod+E".to_owned(), "none".to_owned()), ("Mod+Shift+J".to_owned(), "move-column-left".to_owned())]
        );
        let out = edit_binding(&out, "Mod+E", None).unwrap();
        let out = edit_binding(&out, "Mod+Return", None).unwrap();
        let out = edit_binding(&out, "Mod+Shift+J", None).unwrap();
        assert_eq!(out, "version = 1\n\n[keys]\npreset = \"ijkl\"\n");
    }

    #[test]
    fn binding_edits_from_nothing_and_duplicates() {
        let out = edit_binding("", "Mod+Return", Some("spawn:foot")).unwrap();
        assert_eq!(out, "version = 1\n\n[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n");
        let out = edit(&out, "keys.mod", Some(Value::Choice("alt"))).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}\n{out}");
        assert_eq!(s.choice("keys.mod"), "alt");
        assert_eq!(s.bindings.len(), 1);
        assert_eq!(edit_binding(&out, "Mod+Return", None).unwrap(), "version = 1\n\n[keys]\nmod = \"alt\"\n");
        let twice = "[keys.bind]\n\"Mod+J\" = \"home\"\n\"mod+j\" = \"overview\"\n";
        let out = edit_binding(twice, "Mod+J", Some("toggle-dock")).unwrap();
        assert_eq!(Settings::parse(&out).0.bindings, [("Mod+J".to_owned(), "toggle-dock".to_owned())]);
        let inline = "[keys]\nbind = { \"Mod+J\" = \"home\" }\n";
        let out = edit_binding(inline, "Mod+K", Some("overview")).unwrap();
        assert_eq!(Settings::parse(&out).0.bindings.len(), 2, "{out}");
    }

    #[test]
    fn reset_keeps_bindings_and_names() {
        let text = "version = 1\n[gesture]\nedge_mm = 5\n[keys]\nmod = \"alt\"\n[keys.bind]\n\"Mod+J\" = \"home\"\n[workspaces]\nnames = [\"메일\"]\n";
        let out = reset_knobs(text).unwrap();
        let (s, _) = Settings::parse(&out);
        assert_eq!(s.number("gesture.edge_mm"), 3.5);
        assert_eq!(s.choice("keys.mod"), "super");
        assert_eq!(s.bindings.len(), 1);
        assert_eq!(s.workspace_names, ["메일"]);
        assert!(!out.contains("gesture"), "{out}");
    }

    #[test]
    fn reads_values_and_falls_back_with_warnings() {
        let text = "version = 1\n[gesture]\nedge_mm = 5\nspring_omega = 99.0\nnope = 1\n[haptics]\nkeys = false\n[display]\nrotation_animation = \"spin\"\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(s.number("gesture.edge_mm"), 5.0, "integers are numbers too");
        assert_eq!(s.number("gesture.spring_omega"), 20.0, "out of range: default");
        assert!(!s.flag("haptics.keys"));
        assert_eq!(s.choice("display.rotation_animation"), "none");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn a_grid_count_from_before_only_warns() {
        let (s, warnings) = Settings::parse("version = 1\n[workspaces]\ngrids = 3\ncount = 5\n");
        assert_eq!(s.number("workspaces.count"), 5.0);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("workspaces.grids"));
    }

    #[test]
    fn broken_files_and_later_versions() {
        let (s, warnings) = Settings::parse("[gesture\n");
        assert_eq!(s, Settings::default());
        assert_eq!(warnings.len(), 1);
        let (s, warnings) = Settings::parse("version = 2\n[hints]\nhandle = false\n");
        assert!(!s.flag("hints.handle"));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn key_bindings() {
        let (s, warnings) = Settings::parse("[keys]\npreset = \"ijkl\"\n[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n\"Mod+E\" = \"none\"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.choice("keys.preset"), "ijkl");
        assert_eq!(s.bindings, [("Mod+Return".to_owned(), "spawn:foot".to_owned()), ("Mod+E".to_owned(), "none".to_owned())]);
    }

    #[test]
    fn edits_keep_the_rest_of_the_file() {
        let text = "# mine\nversion = 1\n\n[gesture]\n# feels right\nedge_mm = 5\n\n[keys.bind]\n\"Mod+E\" = \"none\"\n";
        let out = edit(text, "gesture.home_mm", Some(Value::Number(60.0))).unwrap();
        assert!(out.contains("# mine") && out.contains("# feels right") && out.contains("home_mm = 60"), "{out}");
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("gesture.home_mm"), 60.0);
        assert_eq!(s.bindings.len(), 1);
        let out = edit(&out, "gesture.home_mm", Some(Value::Number(50.0))).unwrap();
        assert!(!out.contains("home_mm"), "the default is taken out: {out}");
        let out = edit("", "haptics.keys", Some(Value::Bool(false))).unwrap();
        assert_eq!(out, "version = 1\n\n[haptics]\nkeys = false\n");
        let out = edit(&out, "haptics.keys", None).unwrap();
        assert_eq!(out, "version = 1\n");
        assert!(schema_json().contains("\"gesture.edge_mm\""));
        let out = edit_workspace_names("version = 1\n", &["메일".into(), "".into(), "코딩".into(), "".into()]).unwrap();
        assert_eq!(Settings::parse(&out).0.workspace_names, ["메일", "", "코딩"]);
        assert_eq!(edit_workspace_names(&out, &[]).unwrap(), "version = 1\n");
    }

    #[test]
    fn edits_keep_inline_tables() {
        let text = "version = 1\ngesture = { edge_mm = 5 }\nworkspaces = { names = [\"메일\"] }\ndock = { pinned = [\"foot\"] }\nbackground = { image = \"/a.png\" }\nkeys = { bind = { \"Mod+E\" = \"none\" } }\n";
        let out = edit(text, "gesture.home_mm", Some(Value::Number(60.0))).unwrap();
        let out = edit_grid_size(&out, 1, Some((3, 5))).unwrap();
        let out = edit_cell_names(&out, 1, &["음악".into()]).unwrap();
        let out = edit_dock_pinned(&out, &["foot".into(), "org.gnome.Calculator".into()]).unwrap();
        let out = edit_background_image(&out, "/b.png").unwrap();
        let out = edit_binding(&out, "Mod+Return", Some("spawn:foot")).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}\n{out}");
        assert_eq!((s.number("gesture.edge_mm"), s.number("gesture.home_mm")), (5.0, 60.0), "{out}");
        assert_eq!(s.workspace_names, ["메일"], "{out}");
        assert_eq!(s.cell_names(1), ["음악"]);
        assert_eq!(s.grid_sizes.get(&2), Some(&(3, 5)));
        assert_eq!(s.dock_pinned, ["foot", "org.gnome.Calculator"]);
        assert!(out.contains("image = \"/b.png\""), "{out}");
        assert_eq!(s.bindings.len(), 2, "{out}");
        assert!(edit("version = 1\ngesture = 5\n", "gesture.home_mm", Some(Value::Number(60.0))).is_err(), "not a table");
    }

    #[test]
    fn other_grids_cell_names() {
        let text = "# mine\nversion = 1\n\n[workspaces]\nnames = [\"메일\"] # first\n";
        let out = edit_cell_names(text, 2, &["음악".into(), "".into(), " 문서 ".into(), "".into()]).unwrap();
        assert!(out.starts_with("# mine\n") && out.contains("names = [\"메일\"] # first"), "{out}");
        let s = Settings::parse(&out).0;
        assert_eq!(s.cell_names(0), ["메일"]);
        assert_eq!(s.cell_names(2), ["음악", "", "문서"]);
        assert!(s.cell_names(1).is_empty());
        assert_eq!(edit_cell_names(&out, 2, &[]).unwrap(), text);
        assert!(edit_cell_names(text, 9, &["x".into()]).is_err());
    }

    #[test]
    fn pinned_apps() {
        let text = "# mine\nversion = 1\n\n[dock]\n# left to right\npinned = [\"org.gnome.Nautilus\", \" \", \"foot\", \"foot\"] # mine\n\n[workspaces]\nnames = [\"메일\"]\n";
        let (s, warnings) = Settings::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.dock_pinned, ["org.gnome.Nautilus", "foot"], "blanks and repeats are dropped");
        let out = edit_dock_pinned(text, &["foot".into(), "org.gnome.Calculator".into()]).unwrap();
        assert!(out.contains("# mine\n") && out.contains("# left to right\npinned = [\"foot\", \"org.gnome.Calculator\"] # mine\n"), "{out}");
        let (s, _) = Settings::parse(&out);
        assert_eq!(s.dock_pinned, ["foot", "org.gnome.Calculator"]);
        assert_eq!(s.workspace_names, ["메일"]);
        let out = edit_dock_pinned(&out, &[]).unwrap();
        assert!(!out.contains("dock") && out.contains("[workspaces]"), "{out}");
        assert_eq!(edit_dock_pinned("", &["foot".into()]).unwrap(), "version = 1\n\n[dock]\npinned = [\"foot\"]\n");
        assert_eq!(Settings::parse("[dock]\npinned = \"foot\"\n").1.len(), 1);
        assert_eq!(Settings::parse(&reset_knobs("[dock]\npinned = [\"foot\"]\n").unwrap()).0.dock_pinned, ["foot"]);
        assert!(edit_dock_pinned("[dock\n", &[]).is_err(), "a broken file is not written over");
    }

    #[test]
    fn a_screen_shader_is_a_path_and_off_by_default() {
        assert_eq!(Settings::default().display_shader, "");
        let (s, warnings) = Settings::parse("[display]\nshader = \" ~/crt.frag \"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.display_shader, "~/crt.frag");
        let (s, warnings) = Settings::parse("[display]\nshader = 1\n");
        assert_eq!((s.display_shader.as_str(), warnings.len()), ("", 1));
    }

    #[test]
    fn background_and_empty_cells() {
        let s = Settings::default();
        assert_eq!((s.background_image.as_str(), s.choice("background.fit")), ("", "fill"));
        assert_eq!(s.choice("empty.content"), "cover");
        assert!(s.flag("empty.follow_physical"));
        let text = "version = 1\n\n[background]\n# mine\nimage = \"/a.png\" # here\nfit = \"center\"\n\n[empty]\ncontent = \"cover\"\n";
        let (s, warnings) = Settings::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.background_image.as_str(), s.choice("background.fit"), s.choice("empty.content")), ("/a.png", "center", "cover"));
        let out = edit_background_image(text, "/b.jpg").unwrap();
        assert!(out.contains("# mine\nimage = \"/b.jpg\" # here\n"), "{out}");
        assert_eq!(Settings::parse(&reset_knobs(&out).unwrap()).0.background_image, "/b.jpg");
        let out = edit(&out, "background.fit", None).unwrap();
        let out = edit_background_image(&out, "").unwrap();
        assert!(!out.contains("background"), "{out}");
        assert_eq!(edit_background_image("", "/c.png").unwrap(), "version = 1\n\n[background]\nimage = \"/c.png\"\n");
        assert_eq!(Settings::parse("[background]\nimage = 3\n").1.len(), 1);
    }

    #[test]
    fn gesture_bindings() {
        let s = Settings::default();
        assert_eq!(s.choice("gestures.three.left"), "focus-column-right");
        assert_eq!(s.choice("gestures.four.pinch_in"), "overview");
        assert_eq!(s.choice("gestures.three.pinch_out"), "none");
        let text = "version = 1\n\n[gestures]\n# mine\nthree.up = \"overview\" # up\n\n[gestures.four]\nleft = \"spin\"\npinch_out = \"home\"\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(s.choice("gestures.three.up"), "overview");
        assert_eq!(s.choice("gestures.four.left"), "focus-column-right", "unknown actions fall back");
        assert_eq!(s.choice("gestures.four.pinch_out"), "home");
        assert_eq!(Settings::parse("[gestures]\nfive.left = \"home\"\n").1.len(), 1);

        let out = edit(text, "gestures.three.up", Some(Value::Choice("home"))).unwrap();
        assert!(out.contains("# mine\nthree.up = \"home\" # up\n"), "{out}");
        let out = edit(&out, "gestures.three.pinch_in", Some(Value::Choice("toggle-keyboard"))).unwrap();
        let out = edit(&out, "gestures.four.pinch_out", None).unwrap();
        let (s, _) = Settings::parse(&out);
        assert_eq!(s.choice("gestures.three.up"), "home");
        assert_eq!(s.choice("gestures.three.pinch_in"), "toggle-keyboard");
        assert_eq!(s.choice("gestures.four.pinch_out"), "none");
        assert!(out.contains("[gestures.four]\nleft = \"spin\"\n"), "{out}");
        let out = edit(&out, "gestures.four.left", None).unwrap();
        assert!(!out.contains("four"), "an emptied table goes: {out}");

        let out = edit("", "gestures.four.up", Some(Value::Choice("home"))).unwrap();
        assert_eq!(out, "version = 1\n\n[gestures]\nfour.up = \"home\"\n");
        let out = edit(&out, "gestures.three.down", Some(Value::Choice("notifications"))).unwrap();
        assert_eq!(out, "version = 1\n\n[gestures]\nfour.up = \"home\"\nthree.down = \"notifications\"\n");
        let out = edit(&out, "gestures.four.up", Some(Value::Choice("overview"))).unwrap();
        assert_eq!(out, "version = 1\n\n[gestures]\nthree.down = \"notifications\"\n", "the default is taken out");
        assert_eq!(edit(&out, "gestures.three.down", None).unwrap(), "version = 1\n");
        assert!(schema_json().contains("\"gestures.four.pinch_in\""));
        assert!(schema_markdown().contains("`gestures.three.left`"));
    }

    #[test]
    fn gestures_take_the_actions_marked_for_them() {
        assert_eq!(GESTURE_ACTIONS[0], "none");
        let marked: Vec<&str> = ACTIONS.iter().filter(|a| a.gesture).map(|a| a.name).collect();
        assert_eq!(GESTURE_ACTIONS[1..], marked);
        assert!(Action::get("screenshot").is_some_and(|a| !a.gesture));
        for (i, a) in ACTIONS.iter().enumerate() {
            assert!(ACTIONS[i + 1..].iter().all(|b| b.name != a.name), "{} twice", a.name);
        }
    }

    #[test]
    fn the_overview_zoom_stays_in_its_range() {
        assert_eq!(Settings::default().number("overview.zoom"), 0.5);
        assert!(!Settings::default().flag("overview.esc"), "Esc goes to the app unless asked");
        assert!(Settings::default().flag("overview.list") && Settings::default().flag("overview.labels"), "the list and labels show unless turned off");
        let (s, warnings) = Settings::parse("[overview]\nzoom = 0.3\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("overview.zoom"), 0.3);
        let (s, warnings) = Settings::parse("[overview]\nzoom = 0.99\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("overview.zoom"), 0.99);
        let (s, warnings) = Settings::parse("[overview]\nzoom = 0.1\n");
        assert_eq!((s.number("overview.zoom"), warnings.len()), (0.5, 1));
    }

    #[test]
    fn workspace_knobs_live_beside_the_names() {
        let s = Settings::default();
        assert_eq!(s.choice("workspaces.mode"), "grid");
        assert_eq!(s.number("workspaces.count"), 3.0);
        assert_eq!(s.number("workspaces.columns"), 3.0);
        assert_eq!(s.number("workspaces.default"), 2.0);
        assert_eq!(s.choice("workspaces.start"), "default");
        let text = "version = 1\n\n[workspaces]\nnames = [\"메일\"]\nmode = \"dynamic\"\ncount = 12\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(s.choice("workspaces.mode"), "dynamic");
        assert_eq!(s.number("workspaces.count"), 3.0);
        assert_eq!(s.workspace_names, ["메일"]);
        let out = edit(text, "workspaces.count", Some(Value::Number(5.0))).unwrap();
        let out = edit(&out, "workspaces.mode", None).unwrap();
        assert!(out.contains("names = [\"메일\"]\ncount = 5\n"), "{out}");
        let out = edit_workspace_names(&out, &[]).unwrap();
        assert_eq!(out, "version = 1\n\n[workspaces]\ncount = 5\n", "the knobs stay without names");
        let out = edit(&out, "workspaces.count", None).unwrap();
        assert_eq!(out, "version = 1\n");
        let (s, warnings) = Settings::parse("[workspaces]\ncount = 4\ncolumns = 8\n");
        assert_eq!((s.number("workspaces.count"), s.number("workspaces.columns"), warnings.len()), (5.0, 9.0, 2), "a grid is odd: even rounds up");
        let (s, warnings) = Settings::parse("[workspaces]\nmode = \"fixed\"\ncount = 4\ncolumns = 2\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("workspaces.count"), 4.0, "a fixed count is free");
        let out = reset_knobs("[workspaces]\nnames = [\"메일\"]\nstart = \"last\"\n").unwrap();
        assert_eq!(Settings::parse(&out).0.workspace_names, ["메일"]);
        assert!(!out.contains("start"), "{out}");
    }

    #[test]
    fn grids_have_their_own_sizes() {
        let text = "[workspaces]\ncount = 3\ncolumns = 5\nsize_2 = \"5x3\"\nsize_3 = \"4X1\"\nsize_4 = \"big\"\nsize_5 = \"11x3\"\nsize_6 = 3\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        assert_eq!(s.grid_size(0), (3, 5), "grid 1 has the global size");
        assert_eq!(s.grid_size(1), (3, 5));
        assert_eq!(s.grid_size(2), (1, 5), "an even count rounds up");
        assert_eq!(s.grid_size(3), (3, 5), "what cannot be read is the global size");
        assert_eq!(s.grid_size(4), (3, 5));
        assert_eq!(s.grid_size(5), (3, 5));
        assert_eq!(parse_grid_size(" 7 × 9 "), Some((9, 7)));
        assert_eq!(parse_grid_size("0x3"), None);

        let out = edit_grid_size("[workspaces]\nnames = [\"메일\"]\n", 0, Some((5, 3))).unwrap();
        assert_eq!(out, "version = 1\n[workspaces]\nnames = [\"메일\"]\nsize_1 = \"3x5\"\n");
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.grid_size(0), s.grid_size(1)), ((5, 3), (3, 3)));
        let out = edit_grid_size(&out, 0, None).unwrap();
        assert_eq!(out, "version = 1\n[workspaces]\nnames = [\"메일\"]\n");
        assert_eq!(edit_grid_size(&edit_grid_size("", 8, Some((1, 1))).unwrap(), 8, None).unwrap(), "version = 1\n");
        assert!(edit_grid_size("", 9, None).is_err());
    }

    #[test]
    fn set_takes_only_values_of_the_knobs_kind() {
        let mut s = Settings::default();
        s.set("keyboard.auto_show", Value::Bool(false));
        s.set("keyboard.follow_physical", Value::Number(1.0));
        s.set("no.such", Value::Bool(true));
        assert!(!s.flag("keyboard.auto_show"));
        assert!(s.flag("keyboard.follow_physical"));
        assert!(s.is_set("keyboard.auto_show") && !s.is_set("keyboard.follow_physical"));
    }

    #[test]
    fn a_knob_is_set_only_by_a_usable_value() {
        let (s, _) = Settings::parse("[display]\nscale = 2.0\n");
        assert!(s.is_set("display.scale"), "even at the default");
        let (s, _) = Settings::parse("[display]\nscale = 9.0\n");
        assert!(!s.is_set("display.scale"));
        assert_ne!(Settings::parse("[display]\nscale = 2.0\n").0, Settings::default(), "a removed value is a change");
        assert!(!Settings::default().is_set("display.scale"));
    }

    #[test]
    fn every_default_is_in_range() {
        let (s, warnings) = Settings::parse("");
        assert!(warnings.is_empty());
        for knob in KNOBS {
            if let (Kind::Number { min, max }, Value::Number(v)) = (knob.kind, knob.default) {
                assert!((min..=max).contains(&v), "{}", knob.key);
            }
        }
        assert!(schema_markdown().contains("`gesture.edge_mm`"));
        let _ = s;
    }

    #[test]
    fn accent_and_focus_colours() {
        let s = Settings::default();
        assert_eq!(s.accent(), [0x35, 0x84, 0xe4]);
        assert_eq!(s.focus_border_color(), s.accent());
        assert!(s.flag("focus.highlight") && s.flag("focus.border") && !s.flag("focus.dim"));
        assert_eq!(s.number("focus.dim_strength"), 0.15);

        let (s, warnings) = Settings::parse("[appearance]\naccent = \"green\"\n");
        assert!(warnings.is_empty());
        assert_eq!((s.accent(), s.accent_name()), ([0x3a, 0x94, 0x4a], "green"));
        assert_eq!(s.focus_border_color(), [0x3a, 0x94, 0x4a], "the border follows the accent");

        let (s, warnings) = Settings::parse("[appearance]\naccent = \"custom\"\naccent_color = \"#E01B24\"\n[focus]\nborder_color = \"custom\"\nborder_custom = \"#00ff00\"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.accent(), s.accent_name()), ([0xe0, 0x1b, 0x24], "red"), "a custom accent is told as the nearest named one");
        assert_eq!(s.focus_border_color(), [0, 0xff, 0]);

        let (s, warnings) = Settings::parse("[focus]\nborder_custom = \"green\"\ndim_strength = 2\n");
        assert_eq!(warnings.len(), 2);
        assert_eq!(s.color("focus.border_custom"), [0x35, 0x84, 0xe4]);

        let out = edit("", "focus.border_custom", Some(Value::Color([0x12, 0xab, 0xff]))).unwrap();
        assert_eq!(out, "version = 1\n\n[focus]\nborder_custom = \"#12abff\"\n");
        assert_eq!(Settings::parse(&out).0.color("focus.border_custom"), [0x12, 0xab, 0xff]);
        assert!(schema_json().contains("\"color\""));
    }
}
