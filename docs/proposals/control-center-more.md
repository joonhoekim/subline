# 제안: control center 타일 더하기

[← 뒤로 미룬 일](backlog.md)

Wi-Fi 핫스팟, 손전등, 깨어 있기를 타일로 더한다. 기기가 할 수 있을 때만 보인다. 잠금 미루기와 진동 타일은 각각 [잠금 미루기](lock-hold.md), [햅틱 더하기](haptics-more.md)에 있다.
코드 자리는 `a49b036e`의 것이다.

## 지금 (읽음)

- 타일은 표 한 줄씩이다: `TileRow { tile, id, name, state, tap, closes, radio, detail, there }`(`crates/compositor/src/control_center/tiles.rs:38-54`, 표 `:59-292`).
  더하는 법: `Tile` 열거에 값, `COUNT`(`tiles.rs:56`), `CONTROL_CENTER_TILES`(`crates/config/src/settings.rs:98`), 번역 문자열. 기본으로 숨길 것은 `CONTROL_CENTER_TILES_OFF`(`:101`).
- 할 수 없는 기기에서는 두 가지다: `there`가 거짓이면 **숨는다**(화면 셰이더, 화면 녹화, 입력판), `state`가 `None`이면 **흐리게 "없음"**(블루투스, 마이크: 서비스가 없을 때).
- **방해 금지는 이미 있다**: `do_not_disturb`(`tiles.rs:142-155`)가 `notes.quiet`를 뒤집고, 급한 알림이 아니면 배너를 막고, `session.json`에 남는다.
- NetworkManager는 `crates/services/src/nm.rs`(zbus)가 다룬다. `AddAndActivateConnection`을 이미 부른다(`nm.rs:133`). 밝기는 logind `SetBrightness`로 쓴다(`providers/control.rs:502`).
- 유휴 막기는 프로토콜(`zwp_idle_inhibit`)과 포털에서만 온다(`power.rs:218-240`의 `power_sync`). 사람이 켜는 막기는 없다.

## 더할 타일

### `hotspot`: Wi-Fi 핫스팟

- **보이는 조건**: NetworkManager가 있고, Wi-Fi 장치 가운데 `WirelessCapabilities`에 `NM_WIFI_DEVICE_CAP_AP`(0x40)가 있는 것이 하나라도 있을 때. 장치가 생기고 사라지면 다시 본다.
  SP9의 `wlp0s20f3`은 AP를 한다(관찰, `nmcli -f WIFI-PROPERTIES.AP`: yes). NetworkManager가 멈춰 있으면 흐리게 "없음".
- **켜기**: 이름이 `subline-hotspot`인 저장된 연결이 있으면 그것을 `ActivateConnection`, 없으면 처음 한 번 만든다:
  `802-11-wireless.mode = ap`, SSID `<호스트 이름>`, 대역 자동, `ipv4.method = shared`, `wpa-psk`, 비밀번호는 무작위 12자. 비밀번호는 NetworkManager가 보관한다(컴포지터는 갖고 있지 않는다).
- **끄기**: 그 활성 연결을 `DeactivateConnection`. 원래 잇던 Wi-Fi는 NetworkManager가 자동 연결로 되찾는다.
- **상태**: 활성 연결 가운데 모드가 `ap`인 것이 있으면 켜짐. 켜고 끄는 동안은 Wi-Fi 타일처럼 도는 고리와 20초 안전망을 쓴다(같은 코드).
- **자세히**(길게 누르기): SSID, 비밀번호(누르면 보임), 비밀번호 바꾸기. QR 코드는 나중 \[미결\].
- **주의**: 무선 장치 하나로는 대개 망에 이으면서 AP를 함께 하지 못한다. 켜면 Wi-Fi 연결이 끊긴다는 것을 아랫줄에 적는다("Wi-Fi 연결이 끊겨요"). 동시에 되는지는 `iw list`의 인터페이스 조합으로 알 수 있으나 처음에는 보지 않는다.
  공유하는 바깥 망이 없으면(유선·USB 테더링 없음) 핫스팟은 의미가 적다: 그래도 막지 않는다.
- **확인할 것**: `ipv4.method = shared`는 NetworkManager가 dnsmasq를 띄운다. NixOS의 NetworkManager 패키지가 dnsmasq를 갖고 있는지 기기에서 본다. 없으면 켜기가 실패하고 알림이 그것을 말해야 한다.

### `torch`: 손전등

- **보이는 조건**: `/sys/class/leds/`에 이름의 기능 부분(`장치:색:기능`)이 `torch`나 `flash`인 LED가 있을 때(커널의 `LED_FUNCTION_TORCH`, `LED_FUNCTION_FLASH`). udev `leds` 하위 시스템의 추가·제거에 다시 본다.
  카메라의 `privacy_led`는 절대 쓰지 않는다(카메라가 켜져 있다는 표시다). 키보드 백라이트와 키 LED도 아니다.
- **SP9**(관찰): `/sys/class/leds`에 `OVTI5693_00::privacy_led`, `OVTID858_00::privacy_led`, `SMO55F0_00::privacy_led`, `surface::kbd_backlight`, 키 LED뿐이다. 손전등이 없어 타일이 보이지 않는다.
- **켜고 끄기**: logind `Session.SetBrightness("leds", 이름, 값)`. 밝기와 같은 길이라 udev 규칙이 필요 없다. 켜짐은 `max_brightness`(flash LED는 torch 세기 `max_brightness`가 따로 있으면 그것), 끄기는 0.
- V4L2 플래시 컨트롤(센서 서브디바이스의 `V4L2_CID_FLASH_*`)만 있는 기기는 다루지 않는다 \[미결\].
- 잠그거나 잠들면 끈다. control center가 닫혀도 켜진 채다.

### `keep_awake`: 깨어 있기

- 켜 둔 동안 화면 끄기와 유휴 잠자기를 막는다(덮개, 전원 키, 이름으로 청한 잠자기는 막지 않는다). [부하 아래](under-load.md#a1-반응하지-않는-잠금-화면)의 빌드 중 유휴 잠자기를 사람이 미리 막는 손잡이다.
- 구현: `power_sync`의 `inhibited`(`power.rs:224`)에 수동 플래그를 더하고, 잠자기 쪽도 `suspend_inhibited`에 같은 플래그를 더한다. 잠금 미루기처럼 끌 때까지 이어지는 토글이 기본이고(사람 결정), 자세히에서 타이머를 고를 수 있다. 타이머와 끝나는 알림은 잠금 미루기와 같은 코드다.
- 늘 보인다(모든 기기). 스트립에 컵 그림.

### 방해 금지 (있는 것)

- 지금 그대로 둔다. 더한다면 자세히(길게 누르기)에 "1시간 동안", "내일 아침까지" 같은 시간 제한 \[미결\]. 위 두 타일과 같은 시간 제한 코드를 쓴다.

## 공통 규칙

- **할 수 없는 기기에서는 숨는다**(`there`): 장치가 없음(핫스팟 AP 능력, 손전등 LED, 진동 모터). **흐리게 "없음"**(`state = None`): 장치는 있지만 서비스가 지금 없음(NetworkManager가 멈춤).
- 능력을 보는 일은 제공자 스레드(`providers/`)에서 하고 결과만 스냅숏으로 넘긴다. 메인 스레드에서 sysfs나 D-Bus를 읽지 않는다.
- 새 타일은 기본 목록에 넣되 `control_center.tiles`를 이미 쓴 사람에게는 보이지 않는다(지금의 규칙). 설정 앱의 타일 목록에는 모두 보인다.
- 시험: `tests/control.rs`의 가짜 NetworkManager(`common/services.rs`)에 AP 능력과 활성 연결을 더하고, 손전등은 `SUBLINE_LEDS=<시험 디렉터리>`로 sysfs를 흉내 낸다(`SUBLINE_RFKILL`과 같은 방식).

## 정할 것

- [ ] 핫스팟의 SSID와 비밀번호 규칙, 켤 때 Wi-Fi가 끊기는 것을 알릴 방법
- [x] 깨어 있기의 기본: 끌 때까지, 타이머는 자세히에서(사람 결정)
- [ ] 방해 금지에 시간 제한을 둘지
