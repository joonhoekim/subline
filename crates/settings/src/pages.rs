//! The app's pages in sidebar order: which knobs each shows, under which group titles, and
//! what else it holds.

use std::collections::HashMap;

use adw::prelude::*;

use crate::{
    about, apps, bluetooth, datetime, display_page, displays, file::Shared, gestures, keys,
    knobs, locale, power, sound, ui::Ui, users, wifi, workspaces,
};

#[derive(Debug)]
pub struct Group {
    pub title: &'static str,
    pub keys: &'static [&'static str],
}

/// What a page is built with.
pub struct PageCtx<'a> {
    pub ui: &'a Ui,
    pub file: &'a Shared,
    pub page: &'static Page,
    /// Every knob row by key, for search to find.
    pub rows: &'a mut HashMap<&'static str, adw::ActionRow>,
}

impl PageCtx<'_> {
    /// A group of the page's knob rows.
    pub fn group(&mut self, group: &Group) -> adw::PreferencesGroup {
        knobs::group(group, self.file, self.rows)
    }

    /// Adds every knob group of the page.
    pub fn add_groups(&mut self, to: &adw::PreferencesPage) {
        for group in self.page.groups {
            to.add(&self.group(group));
        }
    }
}

/// Builds a page's content: its knob groups and whatever else it holds.
pub type Build = fn(&mut PageCtx) -> adw::PreferencesPage;

pub struct Page {
    /// For `--page` and the remembered page.
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    /// More words a search finds the page by.
    pub words: &'static str,
    pub groups: &'static [Group],
    pub build: Build,
}

pub static PAGES: &[Page] = &[
    Page {
        id: "gesture",
        title: "제스처",
        icon: "input-tablet-symbolic",
        words: "터치 손가락 엣지 쓸기 스와이프 핀치 모으기 벌리기",
        groups: &[
            Group {
                title: "세 손가락",
                keys: &[
                    "gestures.three.left",
                    "gestures.three.right",
                    "gestures.three.up",
                    "gestures.three.down",
                    "gestures.three.pinch_in",
                    "gestures.three.pinch_out",
                ],
            },
            Group {
                title: "네 손가락",
                keys: &[
                    "gestures.four.left",
                    "gestures.four.right",
                    "gestures.four.up",
                    "gestures.four.down",
                    "gestures.four.pinch_in",
                    "gestures.four.pinch_out",
                ],
            },
            Group { title: "판정", keys: &["gesture.edge_mm", "gesture.move_threshold_mm", "gesture.pinch_mm", "gesture.decision_window_ms"] },
            Group { title: "하단 엣지", keys: &["gesture.dock_mm", "gesture.home_mm", "gesture.flick_mm_s"] },
            Group { title: "키보드 엣지", keys: &["gesture.keyboard_edge_from", "gesture.keyboard_mm"] },
            Group { title: "움직임", keys: &["gesture.spring_omega"] },
        ],
        build: gestures::page,
    },
    Page {
        id: "display",
        title: "화면",
        icon: "video-display-symbolic",
        words: "회전 힌트 핸들 스트립 아이콘 셸 구성 독 화상 키보드 엣지 알림 서버 다른 셸 DankMaterialShell 패널 탭 시스템 모니터 미디어 온도 센서 배경 배경화면 그림 사진 빈 칸 표지 홈 키보드 강조색 색 테두리 포커스 어둡게 독 판",
        groups: &[
            Group { title: "크기", keys: &["display.scale"] },
            Group { title: "회전", keys: &["display.rotation_animation"] },
            Group { title: "배경", keys: &["background.fit"] },
            Group { title: "빈 칸", keys: &["empty.follow_physical", "empty.content"] },
            Group { title: "힌트", keys: &["hints.handle", "hints.keyboard"] },
            Group { title: "상단 스트립", keys: &["strip.ribbon_icons"] },
            Group { title: "셸 구성", keys: &["shell.strip", "shell.dock", "shell.osk", "shell.edges", "notifications.server"] },
            Group { title: "상단 패널", keys: &["panel.system_tab", "panel.media_tab", "monitor.sensors"] },
            Group { title: "모양", keys: &["appearance.accent", "appearance.accent_color", "appearance.sync_apps", "dock.backdrop"] },
            Group { title: "포커스 강조", keys: &["focus.highlight", "focus.border", "focus.border_color", "focus.border_custom", "focus.dim", "focus.dim_strength"] },
        ],
        build: display_page::page,
    },
    Page {
        id: "displays",
        title: "디스플레이",
        icon: "preferences-desktop-display-symbolic",
        words: "모니터 외부 화면 해상도 주사율 배율 회전 배치 켜기 끄기 HDMI DP USB-C 확장",
        groups: &[],
        build: displays::page,
    },
    Page {
        id: "haptics",
        title: "진동",
        icon: "phone-symbolic",
        words: "햅틱 진동",
        groups: &[Group { title: "", keys: &["haptics.enabled", "haptics.keys"] }],
        build: knobs::page,
    },
    Page {
        id: "keyboard",
        title: "키보드",
        icon: "input-keyboard-symbolic",
        words: "키 반복 입력기 fcitx5 한글",
        groups: &[
            Group { title: "화상 키보드", keys: &["keyboard.follow_physical", "keyboard.auto_show", "keyboard.preview", "keyboard.long_press"] },
            Group { title: "입력기", keys: &["keyboard.input_method"] },
            Group { title: "키 반복", keys: &["keyboard.repeat_delay_ms", "keyboard.repeat_rate"] },
            Group { title: "마우스·터치패드", keys: &["pointer.speed", "pointer.natural_scroll", "touchpad.tap"] },
        ],
        build: knobs::page,
    },
    Page {
        id: "keys",
        title: "단축키",
        icon: "preferences-desktop-keyboard-shortcuts-symbolic",
        words: "바인딩 키 조합 묶음 프리셋 Super Alt",
        groups: &[Group { title: "", keys: &["keys.preset", "keys.mod"] }],
        build: keys::page,
    },
    Page {
        id: "workspaces",
        title: "워크스페이스",
        icon: "view-grid-symbolic",
        words: "워크스페이스 이름 세션 로그인 복원 격자 칸 줄 고정 쌓기 개수 기본 시작 오버뷰 크기 줌 한눈에 보기 Esc 나가기 목록 이름 제목",
        groups: &[
            Group { title: "", keys: &["workspaces.mode", "workspaces.count", "workspaces.columns", "workspaces.default"] },
            Group { title: "오버뷰", keys: &["overview.zoom", "overview.esc", "overview.list", "overview.labels"] },
            Group { title: "로그인할 때", keys: &["workspaces.start", "session.restore"] },
        ],
        build: workspaces::page,
    },
    Page { id: "wifi", title: "Wi-Fi", icon: "network-wireless-symbolic", words: "와이파이 무선 네트워크 인터넷", groups: &[], build: wifi::page },
    Page { id: "bluetooth", title: "블루투스", icon: "bluetooth-symbolic", words: "bluetooth 기기 짝 페어링 키보드 이어폰", groups: &[], build: bluetooth::page },
    Page {
        id: "sound",
        title: "사운드",
        icon: "audio-speakers-symbolic",
        words: "소리 음량 볼륨 스피커 마이크 출력 입력 음소거 이어폰 효과음 피드백",
        groups: &[Group { title: "효과음", keys: &["sound.volume_feedback"] }],
        build: sound::page,
    },
    Page {
        id: "power",
        title: "전원",
        icon: "battery-symbolic",
        words: "배터리 충전 전원 모드 절전 성능 수명 화면 꺼짐",
        groups: &[Group { title: "화면 꺼짐", keys: &["display.idle_off_min"] }],
        build: power::page,
    },
    Page {
        id: "datetime",
        title: "날짜와 시간",
        icon: "preferences-system-time-symbolic",
        words: "시계 시간대 타임존 NTP 자동 인터넷 시간",
        groups: &[],
        build: datetime::page,
    },
    Page { id: "users", title: "사용자", icon: "system-users-symbolic", words: "계정 이름 사진 아바타 비밀번호 암호 관리자", groups: &[], build: users::page },
    Page { id: "language", title: "언어와 지역", icon: "preferences-desktop-locale-symbolic", words: "로케일 locale 형식 날짜 숫자 단위", groups: &[], build: locale::page },
    Page {
        id: "apps",
        title: "앱",
        icon: "view-app-grid-symbolic",
        words: "기본 앱 브라우저 메일 파일 텍스트 PDF 사진 동영상 음악 독 고정 순서 dock 자동 시작 로그인 autostart",
        groups: &[],
        build: apps::page,
    },
    Page { id: "about", title: "정보", icon: "help-about-symbolic", words: "버전 설정 파일 config.toml 기본값 되돌리기 초기화 항목 기기 모델 운영체제 커널 프로세서 메모리 저장 공간", groups: &[], build: about::page },
];

pub fn find(id: &str) -> Option<usize> {
    PAGES.iter().position(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_config::KNOBS;

    #[test]
    fn every_knob_is_on_one_page() {
        for knob in KNOBS {
            let n: usize = PAGES.iter().flat_map(|p| p.groups).filter(|g| g.keys.contains(&knob.key)).count();
            assert_eq!(n, 1, "{} is shown {n} times", knob.key);
        }
        for key in PAGES.iter().flat_map(|p| p.groups).flat_map(|g| g.keys) {
            assert!(subline_config::Knob::get(key).is_some(), "{key} is no knob");
        }
    }

    #[test]
    fn ids_are_unique() {
        for (i, page) in PAGES.iter().enumerate() {
            assert_eq!(find(page.id), Some(i));
        }
    }
}
