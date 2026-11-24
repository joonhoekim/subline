# 프린터

[← 설계 문서](../design.md)

설정 앱의 "프린터" 페이지(`printers`)다. 인쇄는 CUPS의 일이고 subline은 그것을 보여 주고 부르기만 한다. 컴포지터에는 프린터의 상태도, 타일도, 제공 층도 없다. 인쇄 대화상자는 앱(GTK, 포털)의 것이다.

## 무엇을 하는가

| 묶음 | 보이는 것 | 할 수 있는 것 |
| --- | --- | --- |
| 프린터 | CUPS의 대기열마다 이름, 기본인지, 상태(준비됨·인쇄 중·멈춤·인쇄를 받지 않음), 프린터가 알리는 것(용지 없음, 걸림, 잉크, 덮개, 닿지 않음), 기다리는 작업 수 | 기본으로, 시험 인쇄(글 한 줄), 다시 시작(멈췄을 때만 보인다), 삭제(묻고 지운다) |
| 네트워크에서 찾은 프린터 | 드라이버 없이 인쇄하는 프린터(IPP Everywhere, AirPrint) 가운데 아직 대기열이 아닌 것 | 추가. 기본 프린터가 없었으면 그것이 기본이 된다 |
| 인쇄 대기 | 끝나지 않은 작업(있을 때만) | 취소 |
| 그 밖 | | 주소로 추가(`192.168.0.10`, `ipp://…`), CUPS 화면(`localhost:631`)을 브라우저로 열기 |

- **범위** \[잠정\]: 드라이버를 고르지 않아도 되는 프린터만 더한다. 드라이버(PPD)를 골라야 하는 프린터, 묶음(class), 공유와 접근 정책은 CUPS의 화면에 맡긴다. 설정 앱이 CUPS 관리 도구를 다시 만들지 않는다.
- 페이지가 보이는 동안 4초마다 다시 읽고, 네트워크는 페이지가 뜰 때와 "다시 찾기"를 누를 때 3초 동안 듣는다.
- CUPS가 답하지 않으면(돌지 않거나 도구가 없으면) 목록 대신 그렇게 적는다.

## 무엇으로 하는가

| 일 | 길 | 까닭 |
| --- | --- | --- |
| 대기열, 기본, 작업 읽기 | `ipptool -c ipp://localhost/`에 IPP 요청(`CUPS-Get-Printers`, `CUPS-Get-Default`, `Get-Jobs`)을 표준 입력으로 주고 CSV로 받는다 | `lpstat`의 문장은 로케일을 따르고 상태의 까닭을 주지 않는다. IPP 크레이트나 libcups에 링크하지 않아도 된다 |
| 네트워크에서 찾기 | `ippfind`(DNS-SD) | 권한이 필요 없다. CUPS의 장치 목록(`lpinfo`, cups-pk-helper의 `DevicesGet`)은 관리자 인증을 묻는다 |
| 추가, 삭제, 기본, 다시 시작, 작업 취소 | 시스템 버스의 cups-pk-helper(`org.opensuse.CupsPkHelper.Mechanism`: `PrinterAdd`(드라이버 `everywhere`), `PrinterDelete`, `PrinterSetDefault`, `PrinterSetEnabled`, `PrinterSetAcceptJobs`, `JobCancelPurge`) | polkit이 권한을 정하고 인증 에이전트가 묻는다. GNOME의 프린터 패널과 같은 길이다 |
| 시험 인쇄 | `lp -d <대기열>`에 글 한 줄 | CUPS의 시험 페이지 파일은 배포판마다 다른 자리에 있다 |

- 도구는 PATH에서 찾는다(`ipptool`, `ippfind`, `lp`: CUPS와 함께 온다).
- NixOS에서는 subline의 모듈이 cups-pk-helper를 넣는다. 인쇄 자체(`services.printing`, 찾기에 쓰는 avahi)를 켜는 것은 시스템의 일이다.
- 작업의 이름과 주인은 CUPS가 묻는 이의 이름을 알아야 내준다(`requesting-user-name`).

## 남은 것

- 드라이버를 고르는 추가, USB 프린터의 찾기 \[미결\].
- 프린터의 선택 사항(용지 크기, 양면, 색)의 기본값 \[미결\]. 지금은 앱의 인쇄 대화상자에서 정한다.
- CUPS의 알림을 받아 바로 고치기. 지금은 4초마다 묻는다 \[잠정\].
