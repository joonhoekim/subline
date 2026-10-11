//! 사용자: one's own account from AccountsService on the system bus: the picture, the name
//! shown, the account type, and changing the password (through `passwd`, see passwd.rs).

use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{gdk, gdk_pixbuf, gio, glib};
use zbus::{Connection, zvariant::OwnedObjectPath};

use crate::{bus, passwd, ui::Ui};

const ACCOUNTS: &str = "org.freedesktop.Accounts";
const ACCOUNTS_PATH: &str = "/org/freedesktop/Accounts";
const USER: &str = "org.freedesktop.Accounts.User";
/// The picture is made this many pixels square before AccountsService copies it.
const PICTURE: i32 = 256;

/// The middle square of a `width`×`height` picture: x, y, side.
pub fn square(width: i32, height: i32) -> (i32, i32, i32) {
    let side = width.min(height);
    ((width - side) / 2, (height - side) / 2, side)
}

pub fn account_type(kind: i32) -> &'static str {
    match kind {
        1 => "관리자",
        _ => "일반 사용자",
    }
}

/// Why a new password cannot be used yet, if it cannot.
pub fn new_password_problem(new: &str, again: &str) -> Option<&'static str> {
    if new.is_empty() {
        Some("새 비밀번호를 적는다")
    } else if again.is_empty() {
        Some("한 번 더 적는다")
    } else if new != again {
        Some("두 비밀번호가 다르다")
    } else {
        None
    }
}

struct Page {
    ui: Ui,
    bus: Connection,
    path: std::cell::RefCell<Option<OwnedObjectPath>>,
    avatar: adw::Avatar,
    user_name: gtk::Label,
    real_name: adw::EntryRow,
    kind: adw::ActionRow,
    remove: gtk::Button,
    filling: Cell<bool>,
}

pub fn page(ui: &Ui) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let Some(bus) = ui.bus.clone() else {
        let group = adw::PreferencesGroup::new();
        let row = adw::ActionRow::new();
        row.set_title("시스템 버스에 닿지 못했다");
        group.add(&row);
        page.add(&group);
        return page;
    };

    let top = adw::PreferencesGroup::new();
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    column.set_halign(gtk::Align::Center);
    let avatar = adw::Avatar::new(128, None, true);
    column.append(&avatar);
    let user_name = gtk::Label::new(None);
    user_name.add_css_class("dim-label");
    column.append(&user_name);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::Center);
    buttons.set_margin_top(6);
    let edit = gtk::Button::with_label("사진 바꾸기…");
    edit.add_css_class("pill");
    let remove = gtk::Button::with_label("지우기");
    remove.add_css_class("pill");
    buttons.append(&edit);
    buttons.append(&remove);
    column.append(&buttons);
    top.add(&column);
    page.add(&top);

    let group = adw::PreferencesGroup::new();
    let real_name = adw::EntryRow::new();
    real_name.set_title("이름");
    real_name.set_show_apply_button(true);
    group.add(&real_name);
    let kind = adw::ActionRow::new();
    kind.add_css_class("property");
    kind.set_title("계정 종류");
    group.add(&kind);
    let password = adw::ActionRow::new();
    password.set_title("비밀번호 바꾸기");
    password.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    password.set_activatable(true);
    group.add(&password);
    page.add(&group);

    let this = Rc::new(Page {
        ui: ui.clone(),
        bus: bus.clone(),
        path: Default::default(),
        avatar,
        user_name,
        real_name,
        kind,
        remove: remove.clone(),
        filling: Cell::new(false),
    });
    {
        let me = this.clone();
        this.real_name.connect_apply(move |row| {
            if !me.filling.get() {
                me.call("SetRealName", row.text().trim().to_owned(), "이름을 바꾸지 못했다");
            }
        });
    }
    {
        let me = this.clone();
        edit.connect_clicked(move |_| me.clone().pick_picture());
    }
    {
        let me = this.clone();
        remove.connect_clicked(move |_| me.call("SetIconFile", String::new(), "사진을 지우지 못했다"));
    }
    {
        let me = this.clone();
        password.connect_activated(move |_| me.clone().change_password());
    }
    let me = this.clone();
    bus::watch(&bus, ACCOUNTS, &page, Duration::from_millis(200), move || {
        let me = me.clone();
        async move { me.refresh().await }
    });
    page
}

impl Page {
    async fn user(&self) -> zbus::Result<OwnedObjectPath> {
        if let Some(p) = &*self.path.borrow() {
            return Ok(p.clone());
        }
        let uid = unsafe { libc::getuid() } as i64;
        let path: OwnedObjectPath = bus::proxy(&self.bus, ACCOUNTS, ACCOUNTS_PATH, ACCOUNTS).await?.call("FindUserById", &(uid,)).await?;
        self.path.replace(Some(path.clone()));
        Ok(path)
    }

    async fn refresh(&self) {
        let props = match self.user().await {
            Ok(path) => bus::props(&self.bus, ACCOUNTS, &path, USER).await,
            Err(e) => Err(e),
        };
        let props = match props {
            Ok(p) => p,
            Err(err) => {
                eprintln!("subline-settings: AccountsService: {err}");
                self.user_name.set_text("AccountsService에 닿지 못했다");
                return;
            }
        };
        let login: String = bus::get(&props, "UserName").unwrap_or_default();
        let real: String = bus::get(&props, "RealName").unwrap_or_default();
        let icon: String = bus::get(&props, "IconFile").unwrap_or_default();
        self.user_name.set_text(&login);
        self.avatar.set_text(Some(if real.is_empty() { &login } else { &real }));
        let texture = (!icon.is_empty()).then(|| gdk::Texture::from_filename(&icon).ok()).flatten();
        self.avatar.set_custom_image(texture.as_ref());
        self.remove.set_visible(texture.is_some());
        let typing = self.real_name.root().and_then(|w| w.focus()).is_some_and(|f| f.is_ancestor(&self.real_name));
        if !typing && self.real_name.text() != real {
            self.filling.set(true);
            self.real_name.set_text(&real);
            self.filling.set(false);
        }
        self.kind.set_subtitle(account_type(bus::get(&props, "AccountType").unwrap_or(0)));
    }

    fn call(self: &Rc<Self>, method: &'static str, arg: String, failed: &'static str) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let result = match me.user().await {
                Ok(path) => match bus::proxy(&me.bus, ACCOUNTS, &path, USER).await {
                    Ok(p) => p.call_method(method, &(arg.as_str(),)).await.map(|_| ()),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                me.ui.toast(&format!("{failed}: {}", bus::error_name(&err)));
            }
            me.refresh().await;
        });
    }

    fn pick_picture(self: Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("사진"));
        filter.add_pixbuf_formats();
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("사진 고르기").modal(true).filters(&filters).build();
        if let Some(pictures) = glib::user_special_dir(glib::UserDirectory::Pictures) {
            dialog.set_initial_folder(Some(&gio::File::for_path(pictures)));
        }
        let window = self.ui.window.clone();
        glib::spawn_future_local(async move {
            let Ok(file) = dialog.open_future(Some(&window)).await else { return };
            let Some(path) = file.path() else { return };
            match picture(&path) {
                Ok(made) => self.call("SetIconFile", made.to_string_lossy().into_owned(), "사진을 바꾸지 못했다"),
                Err(err) => {
                    self.ui.toast(&format!("사진을 읽지 못했다: {err}"));
                }
            }
        });
    }

    fn change_password(self: Rc<Self>) {
        let entries = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let current = gtk::PasswordEntry::new();
        current.set_show_peek_icon(true);
        current.set_property("placeholder-text", "지금 비밀번호");
        let new = gtk::PasswordEntry::new();
        new.set_show_peek_icon(true);
        new.set_property("placeholder-text", "새 비밀번호");
        let again = gtk::PasswordEntry::new();
        again.set_show_peek_icon(true);
        again.set_property("placeholder-text", "새 비밀번호 한 번 더");
        again.set_activates_default(true);
        let hint = gtk::Label::new(None);
        hint.add_css_class("dim-label");
        hint.add_css_class("caption");
        hint.set_wrap(true);
        for e in [current.upcast_ref::<gtk::Widget>(), new.upcast_ref(), again.upcast_ref(), hint.upcast_ref()] {
            entries.append(e);
        }
        let dialog = self.ui.dialog("비밀번호 바꾸기", "다음 로그인부터 새 비밀번호를 쓴다. 키링이 있으면 그 비밀번호는 따로 바뀌지 않을 수 있다.");
        dialog.set_extra_child(Some(&entries));
        dialog.add_responses(&[("cancel", "취소"), ("change", "바꾸기")]);
        dialog.set_response_appearance("change", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("change"));
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("change", false);
        let check = {
            let (dialog, current, new, again, hint) = (dialog.clone(), current.clone(), new.clone(), again.clone(), hint.clone());
            move || {
                let problem = if current.text().is_empty() { Some("지금 비밀번호를 적는다") } else { new_password_problem(&new.text(), &again.text()) };
                hint.set_text(problem.unwrap_or(""));
                dialog.set_response_enabled("change", problem.is_none());
            }
        };
        for e in [&current, &new, &again] {
            let check = check.clone();
            e.connect_changed(move |_| check());
        }
        check();
        current.grab_focus();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&self.ui.window)).await != "change" {
                return;
            }
            let (old, new) = (current.text().to_string(), new.text().to_string());
            let waiting = self.ui.toast("비밀번호를 바꾸는 중…");
            let outcome = gio::spawn_blocking(move || passwd::change(&["passwd"], &old, &new)).await.unwrap_or(passwd::Outcome::Failed("passwd를 돌리지 못했다".into()));
            waiting.dismiss();
            self.ui.toast(&match outcome {
                passwd::Outcome::Changed => "비밀번호를 바꿨다".to_owned(),
                passwd::Outcome::WrongCurrent => "지금 비밀번호가 맞지 않는다".to_owned(),
                passwd::Outcome::Rejected(why) => format!("새 비밀번호를 받지 않았다: {why}"),
                passwd::Outcome::Failed(why) => format!("비밀번호를 바꾸지 못했다: {why}"),
            });
        });
    }
}

/// The chosen picture as a square PNG of `PICTURE` pixels in the cache, for AccountsService to
/// copy.
fn picture(path: &std::path::Path) -> Result<PathBuf, String> {
    let pixbuf = gdk_pixbuf::Pixbuf::from_file(path).map_err(|e| e.to_string())?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (x, y, side) = square(pixbuf.width(), pixbuf.height());
    let cut = pixbuf.new_subpixbuf(x, y, side, side);
    let size = side.min(PICTURE);
    let scaled = cut.scale_simple(size, size, gdk_pixbuf::InterpType::Bilinear).ok_or("크기를 바꾸지 못했다")?;
    let dir = glib::user_cache_dir().join("subline-settings");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join("face.png");
    scaled.savev(&out, "png", &[]).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_squares() {
        assert_eq!(square(400, 300), (50, 0, 300));
        assert_eq!(square(300, 400), (0, 50, 300));
        assert_eq!(square(64, 64), (0, 0, 64));
    }

    #[test]
    fn password_checks() {
        assert_eq!(new_password_problem("", ""), Some("새 비밀번호를 적는다"));
        assert_eq!(new_password_problem("abc", ""), Some("한 번 더 적는다"));
        assert_eq!(new_password_problem("abc", "abd"), Some("두 비밀번호가 다르다"));
        assert_eq!(new_password_problem("abc", "abc"), None);
        assert_eq!(account_type(1), "관리자");
        assert_eq!(account_type(0), "일반 사용자");
    }
}
