# 제안: 세션을 쥐는 데몬과 전용 터미널

2026-10-17 사람과 나눈 대화에서 나왔다. 따로 된 레포 `subline-terminal`(`~/git/subline-terminal`, GitHub 비공개)로 옮겼고 설계는 그쪽 `docs/design.md`에 있다. 여기에는 subline 쪽에 남는 것만 둔다.

## subline 연동 (나중에, 하나씩)

사람: "이것은 일단 나중에 하자. 구현하고 동작하면 천천히 하나씩 하면 되니까."

- 배치 복원이 터미널 창마다 제 세션에 다시 붙인다.
- 떨어진 세션을 홈이나 독에 보이고, 누르면 붙는다.
- 독이나 알림에 "입력 기다림" 같은 상태를 보인다.

## 지금의 체험

데몬이 생기기 전까지 기기에 둔 것(사람: "A안도 일단 지우거나 하지말고 그냥 둬보자!"): foot(`~/.config/foot/foot.ini`)과 shpool(systemd 사용자 소켓), 홈의 "foot 터미널"(`shpool attach -f main`)과 "터미널 세션"(`~/.local/bin/term-session`, 세션 고르기). shpool은 사용자 서비스라 로그아웃하면 죽는다(linger 꺼짐).
