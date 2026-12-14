//! The files tab: the recent screenshots, screen recordings and downloads of a home of the
//! test's own, opened through a stand-in `xdg-open` that writes down what it was given.

mod common;

use std::{
    fs,
    os::unix::{ffi::OsStringExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use common::{CLOCK, Compositor, wait_for};
use subline_desktop::picture::md5_hex;
use subline_ipc::{Action, FileRow, PanelFilesState};

const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const TAB: u32 = 15;
const UP: u32 = 103;
const DOWN: u32 = 108;
const ENTER: u32 = 28;
const ESC: u32 = 1;
const MENU: u32 = 127;
const F10: u32 = 68;

/// A home with the three directories, and beside it a `bin` with an `xdg-open` that writes the
/// arguments it gets, each ended by a NUL, to `opened`.
struct Home {
    root: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("subline-files-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in [
            "home/Pictures/Screenshots",
            "home/Videos/Screencasts",
            "home/Downloads",
            "bin",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let opener = root.join("bin/xdg-open");
        fs::write(
            &opener,
            format!(
                "#!/bin/sh\nprintf '%s\\0' \"$@\" > '{}.part'\nmv '{0}.part' '{0}'\n",
                root.join("opened").display()
            ),
        )
        .unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
        Self { root }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// `bytes` at `path` under home, changed `age` seconds before the test's clock.
    fn put(&self, path: &str, bytes: &[u8], age: u64) -> PathBuf {
        let path = self.home().join(path);
        fs::write(&path, bytes).unwrap();
        let at = UNIX_EPOCH + Duration::from_secs(CLOCK.parse::<u64>().unwrap() - age);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
        path
    }

    /// A picture 8 by 4, as a screenshot would be.
    fn picture(&self, path: &str, age: u64) -> PathBuf {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        self.put(path, &png, age)
    }

    /// A compositor in this home, finding programs on `path`.
    fn start(&self, path: &Path) -> Compositor {
        let home = self.home();
        let cache = self.home().join(".cache");
        Compositor::new("952x1520")
            .envs(&[("HOME", &home), ("XDG_CACHE_HOME", &cache), ("PATH", path)])
            .start()
    }

    /// What the stand-in xdg-open was given, once it ran; the record taken away for the next.
    fn opened(&self) -> Vec<PathBuf> {
        let at = self.root.join("opened");
        let bytes = wait_for("xdg-open to run", || fs::read(&at).ok());
        fs::remove_file(&at).unwrap();
        bytes
            .split(|b| *b == 0)
            .filter(|a| !a.is_empty())
            .map(|a| PathBuf::from(std::ffi::OsString::from_vec(a.to_vec())))
            .collect()
    }

    /// PATH with the stand-in first.
    fn path(&self) -> PathBuf {
        let mut dirs = vec![self.root.join("bin")];
        dirs.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        PathBuf::from(std::env::join_paths(dirs).unwrap())
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The panel out on the files tab: where it was left, else the one before the tray's, the last.
fn open_tab(c: &Compositor) {
    c.action(Action::Notifications);
    c.wait_still();
    if c.state().panel_tab != "files" {
        c.keys(&[CTRL, SHIFT, TAB]);
        wait_for("the tray tab", || {
            (c.state().panel_tab == "tray").then_some(())
        });
        c.keys(&[CTRL, SHIFT, TAB]);
    }
    wait_for("the files tab", || {
        (c.state().panel_tab == "files").then_some(())
    });
    c.wait_still();
}

fn tab(c: &Compositor) -> PanelFilesState {
    c.state().panel_files.unwrap_or_default()
}

fn wait_rows(c: &Compositor, what: &str, f: impl Fn(&[FileRow]) -> bool) -> Vec<FileRow> {
    wait_for(what, || Some(tab(c).rows).filter(|r| f(r)))
}

fn names(rows: &[FileRow]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

fn middle([x, y, w, h]: [i32; 4]) -> (f64, f64) {
    ((x + w / 2) as f64, (y + h / 2) as f64)
}

/// The menu of row `name`, opened by holding it.
fn hold_row(c: &Compositor, name: &str) {
    let row = tab(c).rows.into_iter().find(|r| r.name == name).unwrap();
    let at = c.at_px(middle(row.rect));
    c.replay_events(&[(0, 0, "down", at)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at)]);
    wait_for("the menu", || (tab(c).menu.len() == 4).then_some(()));
    c.wait_still();
}

fn tap_menu(c: &Compositor, choice: &str) {
    let rect = tab(c)
        .menu
        .into_iter()
        .find(|m| m.name == choice)
        .unwrap()
        .rect;
    c.tap_rect(rect);
}

#[test]
fn the_last_week_s_files_newest_first_without_the_unfinished() {
    let home = Home::new("list");
    let shot = home.picture("Pictures/Screenshots/Screenshot from today.png", 180);
    home.put(
        "Videos/Screencasts/Screencast from today.webm",
        b"webm",
        3600,
    );
    home.put("Downloads/report.pdf", &[7; 1_234_567], 2 * 86_400);
    home.put("Downloads/.hidden", b"x", 60);
    home.put("Downloads/empty.zip", b"", 60);
    home.put("Downloads/big.iso.part", b"x", 60);
    home.put("Downloads/next.zip.crdownload", b"x", 60);
    home.put("Downloads/old.zip", b"x", 8 * 86_400);
    // The cache's thumbnail of the recording, made after it last changed.
    // As gio names the file: the spaces escaped.
    let uri = format!(
        "file://{}/Videos/Screencasts/Screencast%20from%20today.webm",
        home.home().display()
    );
    let thumbs = home.home().join(".cache/thumbnails/normal");
    fs::create_dir_all(&thumbs).unwrap();
    let mtime = (CLOCK.parse::<u64>().unwrap() - 3600).to_string();
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .add_text_chunk("Thumb::MTime".into(), mtime)
            .unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[9; 16]).unwrap();
    }
    fs::write(thumbs.join(format!("{}.png", md5_hex(uri.as_bytes()))), png).unwrap();

    let c = home.start(&home.path());
    open_tab(&c);
    let rows = wait_rows(&c, "the files", |r| r.len() == 3);
    assert_eq!(
        names(&rows),
        [
            "Screenshot from today.png",
            "Screencast from today.webm",
            "report.pdf"
        ]
    );
    assert_eq!(
        rows.iter().map(|r| r.source.as_str()).collect::<Vec<_>>(),
        ["screenshot", "screencast", "download"]
    );
    assert_eq!(
        rows[0].about,
        format!(
            "스크린샷 · 3분 전 · {} B",
            fs::metadata(&shot).unwrap().len()
        )
    );
    assert_eq!(rows[1].about, "화면 녹화 · 1시간 전 · 4 B");
    assert_eq!(rows[2].about, "다운로드 · 2일 전 · 1.2 MB");
    assert_eq!(
        rows.iter().map(|r| r.thumb).collect::<Vec<_>>(),
        [true, true, false],
        "the picture's own, the cache's for the recording, an icon for the PDF"
    );
    c.keep("files-tab");

    // A download that comes while the tab shows comes in at the top.
    home.put("Downloads/new.txt", b"hello", 10);
    let rows = wait_rows(&c, "the new download", |r| r.len() == 4);
    assert_eq!(rows[0].name, "new.txt");
}

/// A download being written changes all the time: a screenshot taken meanwhile still comes in.
#[test]
fn a_file_being_written_holds_up_nothing() {
    let home = Home::new("writing");
    let growing = home.put("Downloads/big.iso", b"x", 60);
    let c = home.start(&home.path());
    open_tab(&c);
    wait_rows(&c, "the download", |r| r.len() == 1);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut file = fs::File::options().append(true).open(growing).unwrap();
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                std::io::Write::write_all(&mut file, &[0; 4096]).unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    home.picture("Pictures/Screenshots/shot.png", 30);
    let rows = wait_rows(&c, "the screenshot", |r| r.len() == 2);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    assert!(names(&rows).contains(&"shot.png"));
}

#[test]
fn a_tap_opens_the_file_with_its_name_as_it_is() {
    let home = Home::new("open");
    let odd = home.put("Downloads/it's; $(touch x) \"q\".txt", b"x", 60);
    home.put("Downloads/other.txt", b"x", 120);
    let c = home.start(&home.path());
    open_tab(&c);
    let rows = wait_rows(&c, "the files", |r| r.len() == 2);
    c.tap_rect(rows[0].rect);
    assert_eq!(
        home.opened(),
        std::slice::from_ref(&odd),
        "one argument, no shell"
    );
    wait_for("the panel in", || (!c.state().notifications).then_some(()));
    assert!(!home.home().join("Downloads/x").exists());

    // Its menu opens its folder.
    open_tab(&c);
    hold_row(&c, "other.txt");
    tap_menu(&c, "open-folder");
    assert_eq!(home.opened(), [home.home().join("Downloads")]);

    // The arrows pick and Enter opens.
    open_tab(&c);
    c.keys(&[DOWN]);
    c.keys(&[DOWN]);
    wait_for("the second picked", || {
        tab(&c)
            .rows
            .iter()
            .find(|r| r.chosen)
            .filter(|r| r.name == "other.txt")
            .map(|_| ())
    });
    c.keys(&[UP]);
    c.keys(&[ENTER]);
    assert_eq!(home.opened(), [odd]);
}

#[test]
fn without_xdg_open_the_person_is_told() {
    let home = Home::new("none");
    home.put("Downloads/a.txt", b"x", 60);
    let empty = home.root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let c = home.start(&empty);
    open_tab(&c);
    let rows = wait_rows(&c, "the file", |r| r.len() == 1);
    c.tap_rect(rows[0].rect);
    wait_for("the warning", || {
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "파일을 열 수 없어요")
            .then_some(())
    });
}

#[test]
fn a_file_is_hidden_from_the_list_and_its_menu_goes_by_keys() {
    let home = Home::new("hide");
    home.put("Downloads/a.txt", b"x", 60);
    home.put("Downloads/b.txt", b"x", 120);
    let c = home.start(&home.path());
    open_tab(&c);
    wait_rows(&c, "the files", |r| r.len() == 2);

    // The right button opens the menu of the row under it.
    let row = tab(&c).rows[1].rect;
    let [x, y] = c.outputs().pointer;
    let (mx, my) = middle(row);
    c.pointer_by(mx - x, my - y);
    c.click_secondary();
    wait_for("the menu", || (tab(&c).menu.len() == 4).then_some(()));
    c.keep_still("files-menu");
    tap_menu(&c, "hide");
    let rows = wait_rows(&c, "b.txt gone", |r| r.len() == 1);
    assert_eq!(names(&rows), ["a.txt"]);
    assert!(home.home().join("Downloads/b.txt").exists(), "only hidden");
    assert!(c.state().notifications, "the panel stays");

    // The menu key opens the picked file's menu; Esc closes the menu first, then the panel.
    c.keys(&[DOWN]);
    c.keys(&[MENU]);
    wait_for("the menu by its key", || {
        (tab(&c).menu.len() == 4).then_some(())
    });
    c.keys(&[ESC]);
    wait_for("the menu closed", || tab(&c).menu.is_empty().then_some(()));
    assert!(c.state().notifications);
    c.keys(&[SHIFT, F10]);
    wait_for("the menu by Shift+F10", || {
        (tab(&c).menu.len() == 4).then_some(())
    });
    c.keys(&[ESC]);
    c.keys(&[ESC]);
    wait_for("the panel in", || (!c.state().notifications).then_some(()));
}

#[test]
fn a_copied_file_is_offered_as_uris_and_as_its_picture() {
    let home = Home::new("copy");
    let shot = home.picture("Pictures/Screenshots/shot one.png", 60);
    let c = home.start(&home.path());
    let before = c.state().clipboard.map_or(0, |s| s.count);
    open_tab(&c);
    wait_rows(&c, "the file", |r| r.len() == 1);
    hold_row(&c, "shot one.png");
    tap_menu(&c, "copy");
    let uri = format!("file://{}", shot.display()).replace(' ', "%20");
    let read = |mime| common::clip::read(&c.wayland, mime);
    assert_eq!(
        wait_for("the files on the clipboard", || read("text/uri-list")),
        format!("{uri}\r\n").into_bytes()
    );
    assert_eq!(
        read("x-special/gnome-copied-files"),
        Some(format!("copy\n{uri}").into_bytes())
    );
    assert_eq!(
        read("image/png"),
        Some(fs::read(&shot).unwrap()),
        "the picture itself"
    );
    assert_eq!(read("text/plain;charset=utf-8"), None, "no text");
    assert_eq!(
        c.state().clipboard.map_or(0, |s| s.count),
        before,
        "not kept in the history"
    );
    assert!(c.state().notifications, "the panel stays");
}

#[test]
fn with_nothing_recent_the_tab_says_so() {
    let home = Home::new("empty");
    let c = home.start(&home.path());
    open_tab(&c);
    assert!(tab(&c).rows.is_empty());
    c.configure("version = 1\n[panel]\nfiles_tab = false\n");
    wait_for("the tab gone", || {
        (!c.state().panel_tabs.iter().any(|t| t.name == "files")).then_some(())
    });
}
