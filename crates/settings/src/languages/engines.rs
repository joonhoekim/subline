//! The conversion engines, asked through `subline-ime`.

use std::process::{Command, Stdio};

use gtk::gio;
use subline_i18n::tr;

use super::model::Engines;

fn run(flag: &str) -> Result<std::process::Output, String> {
    let program = subline_ime::program();
    Command::new(&program)
        .arg(flag)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("{}: {err}", program.display()))
}

/// What the helper said on stderr, without its name before it.
fn said(out: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(&out.stderr);
    let last = text.trim().lines().last().unwrap_or_default();
    last.strip_prefix("subline-ime: ")
        .unwrap_or(last)
        .to_owned()
}

/// Which engines work, each tried with a conversion.
pub async fn probe() -> Engines {
    let asked = gio::spawn_blocking(|| {
        let out = run("--probe")?;
        serde_json::from_slice(&out.stdout).map_err(|err| match out.status.success() {
            true => err.to_string(),
            false => said(&out),
        })
    });
    match asked.await {
        Ok(Ok(probes)) => Engines::Known(probes),
        Ok(Err(why)) => Engines::Silent(why),
        Err(_) => Engines::Silent(tr!("languages-engine-stuck")),
    }
}

/// How forgetting went.
#[derive(Debug, PartialEq, Eq)]
pub enum Forgot {
    All,
    /// A session is using what was learned.
    Busy,
    Failed(String),
}

/// Deletes what the engines learned. The compositor does it, whose helper has it open.
pub async fn forget() -> Forgot {
    match crate::ipc::ask_async(subline_ipc::Request::ForgetTyping).await {
        Ok(subline_ipc::Response::Handled) => Forgot::All,
        Ok(other) => Forgot::Failed(crate::ipc::unexpected(other)),
        Err(why) => forgot_not(why),
    }
}

fn forgot_not(why: String) -> Forgot {
    match why.starts_with("busy") {
        true => Forgot::Busy,
        false => Forgot::Failed(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_session_is_told_from_a_failure() {
        assert_eq!(
            forgot_not("busy: another session is using it".into()),
            Forgot::Busy
        );
        assert_eq!(
            forgot_not("cannot delete".into()),
            Forgot::Failed("cannot delete".into())
        );
    }
}
