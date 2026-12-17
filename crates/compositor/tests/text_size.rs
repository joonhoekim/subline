//! The shell at the text sizes it offers: nothing it sets overlaps.

mod common;

use std::path::{Path, PathBuf};

use common::{Bus, Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, PowerHook, Request};

const SIZES: [(&str, f64); 3] = [("1.0", 1.0), ("1.5", 1.5), ("1.6", 1.6)];
const DISPLAYS: [(&str, &str); 2] = [("portrait", "952x1520"), ("landscape", "1520x952")];

fn keep(c: &Compositor, dir: &Path, name: &str) {
    c.wait_still();
    c.send(Request::Screenshot {
        path: dir.join(format!("{name}.png")),
        output: None,
        rendition: subline_ipc::Rendition::Clean { cursor: true },
    });
}

fn notify(bus: &Bus, app: &str, summary: &str, body: &str, actions: &str) -> Option<()> {
    let out = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.Notifications",
            "--object-path",
            "/org/freedesktop/Notifications",
            "--method",
            "org.freedesktop.Notifications.Notify",
        ])
        .args([app, "0", "''", summary, body, actions, "{}", "--", "-1"])
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .output()
        .ok()?;
    out.status.success().then_some(())
}

/// Every shell surface at every text size, to SUBLINE_CHECK_SHOTS: run by hand.
#[test]
#[ignore]
fn every_surface_at_every_text_size() {
    let dir = PathBuf::from(std::env::var_os("SUBLINE_CHECK_SHOTS").expect("SUBLINE_CHECK_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    for (display, size) in DISPLAYS {
        for (name, scale) in SIZES {
            let at = |what: &str| format!("{display}-{name}-{what}");
            let config = format!(
                "version = 1\n[appearance]\ntext_scale = {scale}\n[empty]\ncontent = \"home\"\n"
            );
            let bus = Bus::start();
            let c = Compositor::new(size)
                .args(&["--notifications"])
                .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
                .config(&config)
                .start();
            wait_for("home", || {
                (c.state().view == subline_ipc::View::Home).then_some(())
            });
            keep(&c, &dir, &at("home"));
            wait_for("notification server", || {
                notify(
                    &bus,
                    "Files",
                    "Download finished with a long title that goes on",
                    "report-of-the-quarter-with-a-long-name.pdf was saved to Downloads, and this body is long enough to wrap",
                    "['default', 'Open', 'show', 'Show in folder']",
                )
            });
            wait_for("banner", || c.state().banner);
            keep(&c, &dir, &at("banner"));
            notify(&bus, "Messages", "Mina", "See you at seven?", "[]");
            c.action(Action::ToggleKeyboard);
            wait_for("the keyboard", || c.state().osk.then_some(()));
            keep(&c, &dir, &at("osk"));
            c.action(Action::ToggleKeyboard);
            c.action(Action::ControlCenter);
            keep(&c, &dir, &at("control-center"));
            c.action(Action::ControlCenter);
            c.action(Action::Notifications);
            for tab in ["notifications", "calendar", "monitor", "media"] {
                wait_for(tab, || (c.state().panel_tab == tab).then_some(()));
                keep(&c, &dir, &at(&format!("panel-{tab}")));
                c.keys(&[29, 15]);
            }
            c.action(Action::Notifications);
            let _windows = [
                TestWindow::open(&c.wayland, "test.a", 0xff336699),
                TestWindow::open(&c.wayland, "test.b", 0xff996633),
            ];
            wait_for("two windows", || {
                (c.state().cells.iter().map(|w| w.tiles.len()).sum::<usize>() == 2).then_some(())
            });
            c.action(Action::ToggleDock);
            keep(&c, &dir, &at("dock"));
            c.action(Action::ToggleDock);
            c.action(Action::Overview);
            keep(&c, &dir, &at("overview"));
            c.action(Action::Overview);
            c.action(Action::PowerMenu);
            keep(&c, &dir, &at("power-menu"));
            c.keys(&[1]);
            c.configure(&format!("version = 1\n[appearance]\ntext_scale = {scale}\n[empty]\nfollow_physical = false\ncontent = \"cover\"\n"));
            keep(&c, &dir, &at("cover"));
            for style in ["a", "b", "c", "d", "e"] {
                c.configure(&format!(
                    "version = 1\n[appearance]\ntext_scale = {scale}\n[lock]\nstyle = \"{style}\"\n"
                ));
                wait_for("the style read", || {
                    (c.state().power.style == style).then_some(())
                });
                c.action(Action::Lock);
                wait_for("locked", || {
                    (c.state().power.lock == "locked").then_some(())
                });
                keep(&c, &dir, &at(&format!("lock-{style}")));
                c.replay_events(&[
                    (0, 0, "down", (0.5, 0.999)),
                    (16_000, 0, "motion", (0.5, 0.9)),
                    (32_000, 0, "motion", (0.5, 0.8)),
                    (300_000, 0, "up", (0.5, 0.8)),
                ]);
                wait_for("the keyboard up", || c.state().osk.then_some(()));
                keep(&c, &dir, &at(&format!("lock-{style}-typing")));
                c.send(Request::Power(PowerHook::Unlock));
                wait_for("unlocked", || (!c.state().locked).then_some(()));
            }
        }
    }
}

fn fc(args: &[&str], config_home: &std::path::Path) -> Option<String> {
    let out = std::process::Command::new(args[0])
        .args(&args[1..])
        .env("XDG_CONFIG_HOME", config_home)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[test]
fn a_font_set_for_a_role_is_what_fontconfig_gives_and_the_shell_draws_in() {
    let c = Compositor::new("952x1520").config("version = 1\n").start();
    c.wait_still();
    let home = c.dir().to_owned();
    let file = home.join("fontconfig/conf.d/50-subline.conf");
    let Some(system) = fc(&["fc-match", "-f", "%{family[0]}", "monospace"], &home) else {
        return common::skipped("no fc-match");
    };
    let listed =
        fc(&["fc-list", ":spacing=100:scalable=true", "family"], &home).unwrap_or_default();
    let Some(other) = listed
        .lines()
        .filter_map(|l| l.split(',').next())
        .map(str::trim)
        .find(|f| !f.is_empty() && *f != system && !f.contains("Emoji"))
    else {
        return common::skipped("no second monospace font");
    };
    let before = c.screenshot();
    assert!(!file.exists(), "no file while no font is set");

    c.configure(&format!(
        "version = 1\n[appearance.fonts]\nmono = \"{other}\"\n"
    ));
    wait_for("the file", || file.exists().then_some(()));
    assert_eq!(
        fc(&["fc-match", "-f", "%{family[0]}", "monospace"], &home).as_deref(),
        Some(other)
    );

    c.configure(&format!(
        "version = 1\n[appearance.fonts]\nmono = \"{other}\"\nsans = \"{other}\"\n"
    ));
    wait_for("the shell's text in it", || {
        (!c.screenshot().same(&before)).then_some(())
    });

    c.configure("version = 1\n");
    wait_for("the file gone", || (!file.exists()).then_some(()));
    assert_eq!(
        fc(&["fc-match", "-f", "%{family[0]}", "monospace"], &home).as_deref(),
        Some(system.as_str())
    );
}
