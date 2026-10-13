//! 사용자: one's own account from AccountsService on the system bus: the picture, the name
//! shown, the account type, and changing the password (through `passwd`, see passwd.rs).

use std::{path::PathBuf, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{gdk, gdk_pixbuf, gio, glib};
use subline_i18n::tr;
use zbus::zvariant::OwnedObjectPath;

use crate::{
    bus,
    pages::PageCtx,
    passwd,
    system::{self, System, SystemPage},
    widgets,
};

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

pub fn account_type(kind: i32) -> String {
    match kind {
        1 => tr!("users-administrator"),
        _ => tr!("users-standard"),
    }
}

/// Why a new password cannot be used yet, if it cannot.
pub fn new_password_problem(new: &str, again: &str) -> Option<String> {
    if new.is_empty() {
        Some(tr!("users-password-new-needed"))
    } else if again.is_empty() {
        Some(tr!("users-password-again-needed"))
    } else if new != again {
        Some(tr!("users-password-mismatch"))
    } else {
        None
    }
}

struct Page {
    sys: System,
    path: std::cell::RefCell<Option<OwnedObjectPath>>,
    avatar: adw::Avatar,
    user_name: gtk::Label,
    real_name: adw::EntryRow,
    kind: adw::ActionRow,
    remove: gtk::Button,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    system::page(ctx.ui, build)
}

fn build(sys: System) -> Rc<Page> {
    let page = sys.page.clone();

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
    let edit = gtk::Button::with_label(&tr!("users-picture-change"));
    edit.add_css_class("pill");
    let remove = gtk::Button::with_label(&tr!("users-picture-remove"));
    remove.add_css_class("pill");
    buttons.append(&edit);
    buttons.append(&remove);
    column.append(&buttons);
    top.add(&column);
    page.add(&top);

    let group = adw::PreferencesGroup::new();
    let real_name = adw::EntryRow::new();
    real_name.set_title(&tr!("users-name"));
    real_name.set_show_apply_button(true);
    group.add(&real_name);
    let kind = adw::ActionRow::new();
    kind.add_css_class("property");
    kind.set_title(&tr!("users-account-type"));
    group.add(&kind);
    let password = widgets::nav_row(&tr!("users-password-change"));
    group.add(&password);
    page.add(&group);

    let this = Rc::new(Page {
        sys,
        path: Default::default(),
        avatar,
        user_name,
        real_name,
        kind,
        remove: remove.clone(),
    });
    {
        let weak = Rc::downgrade(&this);
        this.real_name.connect_apply(move |row| {
            let Some(this) = weak.upgrade() else { return };
            if !this.sys.filling() {
                this.call("SetRealName", row.text().trim().to_owned(), tr!("users-name-failed"));
            }
        });
    }
    {
        let this = this.clone();
        edit.connect_clicked(move |_| this.clone().pick_picture());
    }
    {
        let this = this.clone();
        remove.connect_clicked(move |_| this.call("SetIconFile", String::new(), tr!("users-picture-remove-failed")));
    }
    {
        let this = this.clone();
        password.connect_activated(move |_| this.clone().change_password());
    }
    this
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[ACCOUNTS];
    const DELAY: Duration = Duration::from_millis(200);

    fn system(&self) -> &System {
        &self.sys
    }

    async fn refresh(self: Rc<Self>) {
        let props = match self.user().await {
            Ok(path) => bus::props(&self.sys.bus, ACCOUNTS, &path, USER).await,
            Err(e) => Err(e),
        };
        let props = match props {
            Ok(p) => p,
            Err(err) => {
                eprintln!("subline-settings: AccountsService: {err}");
                self.user_name.set_text(&tr!("users-no-service"));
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
        if !widgets::is_editing(&self.real_name) && self.real_name.text() != real {
            self.sys.fill(|| self.real_name.set_text(&real));
        }
        self.kind.set_subtitle(&account_type(bus::get(&props, "AccountType").unwrap_or(0)));
    }
}

impl Page {
    async fn user(&self) -> zbus::Result<OwnedObjectPath> {
        if let Some(p) = &*self.path.borrow() {
            return Ok(p.clone());
        }
        let uid = unsafe { libc::getuid() } as i64;
        let path: OwnedObjectPath = bus::proxy(&self.sys.bus, ACCOUNTS, ACCOUNTS_PATH, ACCOUNTS).await?.call("FindUserById", &(uid,)).await?;
        self.path.replace(Some(path.clone()));
        Ok(path)
    }

    fn call(self: &Rc<Self>, method: &'static str, arg: String, failed: String) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let result = match this.user().await {
                Ok(path) => bus::call_auth(&this.sys.bus, ACCOUNTS, &path, USER, method, &(arg.as_str(),)).await,
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                this.sys.ui.report(&failed, bus::error_name(&err));
            }
            this.sys.kick();
        });
    }

    fn pick_picture(self: Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr!("users-pictures")));
        filter.add_pixbuf_formats();
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title(tr!("users-picture-dialog")).modal(true).filters(&filters).build();
        if let Some(pictures) = glib::user_special_dir(glib::UserDirectory::Pictures) {
            dialog.set_initial_folder(Some(&gio::File::for_path(pictures)));
        }
        let window = self.sys.ui.window.clone();
        glib::spawn_future_local(async move {
            let Ok(file) = dialog.open_future(Some(&window)).await else { return };
            let Some(path) = file.path() else { return };
            match picture(&path) {
                Ok(made) => self.call("SetIconFile", made.to_string_lossy().into_owned(), tr!("users-picture-failed")),
                Err(err) => self.sys.ui.report(&tr!("users-picture-read-failed"), err),
            }
        });
    }

    fn change_password(self: Rc<Self>) {
        let entries = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let current = gtk::PasswordEntry::new();
        current.set_show_peek_icon(true);
        current.set_property("placeholder-text", tr!("users-password-current"));
        let new = gtk::PasswordEntry::new();
        new.set_show_peek_icon(true);
        new.set_property("placeholder-text", tr!("users-password-new"));
        let again = gtk::PasswordEntry::new();
        again.set_show_peek_icon(true);
        again.set_property("placeholder-text", tr!("users-password-again"));
        again.set_activates_default(true);
        let hint = gtk::Label::new(None);
        hint.add_css_class("dim-label");
        hint.add_css_class("caption");
        hint.set_wrap(true);
        for e in [current.upcast_ref::<gtk::Widget>(), new.upcast_ref(), again.upcast_ref(), hint.upcast_ref()] {
            entries.append(e);
        }
        let dialog = self.sys.ui.dialog(&tr!("users-password-change"), &tr!("users-password-about"));
        dialog.set_extra_child(Some(&entries));
        dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("change", &tr!("users-password-verb"))]);
        dialog.set_response_appearance("change", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("change"));
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("change", false);
        let check = {
            let (dialog, current, new, again, hint) = (dialog.clone(), current.clone(), new.clone(), again.clone(), hint.clone());
            move || {
                let problem = if current.text().is_empty() { Some(tr!("users-password-current-needed")) } else { new_password_problem(&new.text(), &again.text()) };
                hint.set_text(problem.as_deref().unwrap_or(""));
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
            if dialog.choose_future(Some(&self.sys.ui.window)).await != "change" {
                return;
            }
            let (old, new) = (current.text().to_string(), new.text().to_string());
            let waiting = self.sys.ui.toast(&tr!("users-password-changing"));
            let outcome = gio::spawn_blocking(move || passwd::change(&["passwd"], &old, &new)).await.unwrap_or_else(|_| passwd::Outcome::Failed(tr!("users-passwd-failed")));
            waiting.dismiss();
            self.sys.ui.toast(&match outcome {
                passwd::Outcome::Changed => tr!("users-password-changed"),
                passwd::Outcome::WrongCurrent => tr!("users-password-wrong"),
                passwd::Outcome::Rejected(why) => tr!("users-password-rejected-why", why = why),
                passwd::Outcome::Failed(why) => tr!("users-password-failed", why = why),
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
    let scaled = cut.scale_simple(size, size, gdk_pixbuf::InterpType::Bilinear).ok_or_else(|| tr!("users-picture-scale-failed"))?;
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
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(new_password_problem("", "").as_deref(), Some("새 비밀번호를 적는다"));
            assert_eq!(new_password_problem("abc", "").as_deref(), Some("한 번 더 적는다"));
            assert_eq!(new_password_problem("abc", "abd").as_deref(), Some("두 비밀번호가 다르다"));
            assert_eq!(account_type(1), "관리자");
            assert_eq!(account_type(0), "일반 사용자");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || assert_eq!(account_type(1), "Administrator"));
        assert_eq!(new_password_problem("abc", "abc"), None);
    }
}
