# Remote access

[← Design](../design.en.md)

This is seeing and operating a subline session from another machine. subline has no remote server of its own and provides the Wayland protocols that existing servers use. The first target is [wayvnc](https://github.com/any1/wayvnc) (VNC). Installing and starting it is up to the user ([Install](../install.en.md)).

## What wayvnc uses

The screen goes through screen copy, the pointer through the virtual pointer, keys through the virtual keyboard, the clipboard through data-control, and choosing a display through xdg-output and output-management ([Wayland protocols](protocols.en.md)). All of them are privileged globals, so sandboxed apps do not see them.

## Virtual pointer

- Motion, buttons and scrolling go through the same input path as a mouse. So the shell pointer, pressing the top bar, pointer lock and confinement, and waking the screen are the same as with a mouse.
- Absolute motion is mapped to the display the client chose, and if it chose none, to the whole of the arranged displays.
- There is no touch. Touch-only actions are done with keys or with the shell pointer.

## Letting the virtual keyboard pass through shortcuts

Remote use needs the `Mod+…` shortcuts and Hangul input. But the input method (fcitx5) returns the keys it did not compose to the app through a virtual keyboard, so if those keys passed shortcuts and the input method again, the input method would receive them once more. So the path is divided by the client that created the virtual keyboard.

| Client that created it | Path the keys take |
| --- | --- |
| The input method (the client that holds input-method-v2) | Straight to the focused app |
| Anything else (wayvnc, wtype) | The same path as the physical keyboard: shortcuts, the shell's keys, the input method |

## What is shown, and safety

- While there is a virtual pointer, the right group of the top bar has a remote indicator (a yellow monitor and a pointer). It goes away when the client releases the pointer or disconnects.
- Keyboard-only remote use (a client with only a virtual keyboard) is not indicated.
- There is no setting to turn it on and off. Privileged globals are already used only by programs outside the sandbox inside the session. Authentication and encryption are wayvnc's.
- In a locked session, remote input also goes to the lock screen.
- The login screen is another process, so it cannot be reached remotely. Remote access before login is not handled.

## SSH logins

A shell logged in to this machine from another machine is remote access too. It runs commands on the same machine without seeing the screen, so the top bar has an SSH mark meanwhile ([Top bar](top-bar.en.md#ssh-mark)).

- The source is logind. Among the logged-in sessions, those whose `Remote` is true and that are not closing (`closing`) count as logins. The user is not asked: whichever user came in to this machine is shown.
- It is not narrowed by service name (`sshd`). A login shell from another machine is something to know about however it came in, and the common cases (ssh, mosh) are all `sshd`. The mark's letters follow the most common case: 'SSH'.
- A closing session is not counted. Even if processes left after logging out (such as tmux) hold the session, the login has ended.
- The list is read again on the signals logind sends when a session is made or removed and when a session's state changes. It is not asked at set times.
- There is no setting to turn it on and off. The reason is the remote indicator's: who is logged in must always be visible.
- Disconnecting a login is not handled ([Open questions](open-questions.en.md#what-comes-next-for-remote-access)).

## What is missing

- While the screen is off, no new frames go to the remote side. The wlr-output-power-management that wayvnc uses to turn on a screen that is off is not there.
- Pressing the remote indicator to see that client and disconnect it, disconnecting an SSH login, the RemoteDesktop portal and libei (remote apps that use the portal), and a session used only remotely with no screen are not decided ([Open questions](open-questions.en.md)).
