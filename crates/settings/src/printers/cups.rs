//! CUPS as the printers page reads it: its queues, default and jobs asked over IPP with
//! `ipptool` (which answers in CSV), the printers on the network with `ippfind`.

use gtk::{gio, glib};

/// What `ipptool` is asked, each a test file given on its standard input.
pub const PRINTERS: &str = r#"{
  OPERATION CUPS-Get-Printers
  GROUP operation-attributes-tag
  ATTR charset attributes-charset utf-8
  ATTR naturalLanguage attributes-natural-language en
  ATTR keyword requested-attributes printer-name,printer-info,printer-make-and-model,printer-state,printer-state-reasons,printer-is-accepting-jobs,device-uri
  STATUS successful-ok
  DISPLAY printer-name
  DISPLAY printer-info
  DISPLAY printer-make-and-model
  DISPLAY printer-state
  DISPLAY printer-state-reasons
  DISPLAY printer-is-accepting-jobs
  DISPLAY device-uri
}
"#;

pub const DEFAULT: &str = r#"{
  OPERATION CUPS-Get-Default
  GROUP operation-attributes-tag
  ATTR charset attributes-charset utf-8
  ATTR naturalLanguage attributes-natural-language en
  ATTR keyword requested-attributes printer-name
  STATUS successful-ok
  DISPLAY printer-name
}
"#;

/// CUPS keeps a job's name and owner from those who do not say who they are.
pub const JOBS: &str = r#"{
  OPERATION Get-Jobs
  GROUP operation-attributes-tag
  ATTR charset attributes-charset utf-8
  ATTR naturalLanguage attributes-natural-language en
  ATTR uri printer-uri ipp://localhost/
  ATTR name requesting-user-name $user
  ATTR keyword which-jobs not-completed
  ATTR keyword requested-attributes job-id,job-name,job-state,job-printer-uri,job-originating-user-name
  STATUS successful-ok
  DISPLAY job-id
  DISPLAY job-name
  DISPLAY job-state
  DISPLAY job-printer-uri
  DISPLAY job-originating-user-name
}
"#;

/// What CUPS calls the model of a queue with no driver, which only passes on what it is sent.
pub const RAW: &str = "Local Raw Printer";

/// Between the fields `ippfind` is asked to print of each printer it finds.
pub const FIELD: char = '\u{1f}';

/// `ipptool -c`'s lines as fields: commas between them, a field with a comma or a quote in
/// double quotes, where a backslash keeps the character after it.
pub fn csv(text: &str) -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (mut fields, mut field, mut quoted) = (Vec::new(), String::new(), false);
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' if quoted => field.extend(chars.next()),
                '"' => quoted = !quoted,
                ',' if !quoted => fields.push(std::mem::take(&mut field)),
                c => field.push(c),
            }
        }
        fields.push(field);
        // ipptool escapes a quote twice over, which leaves a backslash before it.
        lines.push(
            fields
                .into_iter()
                .map(|f| f.replace("\\\"", "\""))
                .collect(),
        );
    }
    lines
}

/// The lines after the first as maps from the first line's names.
fn records(text: &str) -> Vec<std::collections::HashMap<String, String>> {
    let mut lines = csv(text).into_iter();
    let Some(names) = lines.next() else {
        return Vec::new();
    };
    lines
        .map(|line| names.iter().cloned().zip(line).collect())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Printing,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printer {
    /// The queue's name, which CUPS knows it by.
    pub name: String,
    /// What it is called for people; the name where there is none.
    pub info: String,
    pub model: String,
    pub state: State,
    /// What it reports of itself (`media-empty`, `offline-report`), without `none`.
    pub reasons: Vec<String>,
    pub accepting: bool,
    pub uri: String,
}

pub fn printers(text: &str) -> Vec<Printer> {
    records(text)
        .into_iter()
        .filter_map(|r| {
            let of = |key: &str| r.get(key).cloned().unwrap_or_default();
            let name = of("printer-name");
            (!name.is_empty()).then(|| Printer {
                info: Some(of("printer-info"))
                    .filter(|i| !i.is_empty())
                    .unwrap_or_else(|| name.clone()),
                model: of("printer-make-and-model"),
                state: match of("printer-state").as_str() {
                    "processing" => State::Printing,
                    "stopped" => State::Stopped,
                    _ => State::Idle,
                },
                reasons: of("printer-state-reasons")
                    .split(',')
                    .map(str::trim)
                    .filter(|r| !r.is_empty() && *r != "none")
                    .map(str::to_owned)
                    .collect(),
                accepting: of("printer-is-accepting-jobs") != "false",
                uri: of("device-uri"),
                name,
            })
        })
        .collect()
}

/// The default queue's name out of `DEFAULT`'s answer, if there is one.
pub fn default(text: &str) -> Option<String> {
    records(text)
        .into_iter()
        .find_map(|r| r.get("printer-name").cloned())
        .filter(|n| !n.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: i32,
    pub name: String,
    /// The queue it waits in.
    pub printer: String,
    /// IPP's word: `pending`, `pending-held`, `processing`, `processing-stopped`.
    pub state: String,
    pub user: String,
}

pub fn jobs(text: &str) -> Vec<Job> {
    records(text)
        .into_iter()
        .filter_map(|r| {
            let of = |key: &str| r.get(key).cloned().unwrap_or_default();
            Some(Job {
                id: of("job-id").parse().ok()?,
                name: of("job-name"),
                printer: of("job-printer-uri")
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                state: of("job-state"),
                user: of("job-originating-user-name"),
            })
        })
        .collect()
}

/// A printer on the network that says it prints without a driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub uri: String,
    pub model: String,
    /// Where it takes a driver's output raw (port 9100), if it says so: printers that need a
    /// driver often answer IPP poorly.
    pub socket: Option<String>,
}

/// `ippfind`'s lines of name, URI and model with `FIELD` between; the same printer found twice
/// (over IPP and IPPS) once.
pub fn found(text: &str) -> Vec<Found> {
    let mut all: Vec<Found> = Vec::new();
    for line in text.lines() {
        let mut fields = line.split(FIELD).map(str::trim);
        let (Some(name), Some(uri)) = (fields.next(), fields.next()) else {
            continue;
        };
        if name.is_empty() || uri.is_empty() || all.iter().any(|f| f.name == name) {
            continue;
        }
        all.push(Found {
            name: name.to_owned(),
            uri: uri.to_owned(),
            model: fields.next().unwrap_or_default().to_owned(),
            socket: None,
        });
    }
    all
}

/// `ippfind`'s lines of name, host and port of the printers that take raw output, as each one's
/// name and `socket://` URI.
pub fn sockets(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split(FIELD).map(str::trim);
            let (name, host, port) = (fields.next()?, fields.next()?, fields.next()?);
            (!name.is_empty() && !host.is_empty() && port.parse::<u16>().is_ok())
                .then(|| (name.to_owned(), format!("socket://{host}:{port}")))
        })
        .collect()
}

/// A driver CUPS has: the name it is asked for by, and what it says it drives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Driver {
    pub name: String,
    pub label: String,
}

/// `lpinfo -m`'s lines: a driver's name, a space, what it drives. Not the one that needs none.
pub fn drivers(text: &str) -> Vec<Driver> {
    text.lines()
        .filter_map(|line| line.trim().split_once(' '))
        .filter(|(name, label)| *name != "everywhere" && !label.trim().is_empty())
        .map(|(name, label)| Driver {
            name: name.to_owned(),
            label: label.trim().to_owned(),
        })
        .collect()
}

/// A model's or a driver's words to compare by: lower case, letters and digits only, without
/// the words every model has.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !["series", "printer", "the"].contains(w))
        .map(str::to_owned)
        .collect()
}

/// The drivers for a printer that calls itself `model`: those that name every word of it, the
/// ones that begin with it first. None for a model of one word, which is only a maker's name.
pub fn matching(model: &str, drivers: &[Driver]) -> Vec<usize> {
    let wanted = words(model);
    if wanted.len() < 2 {
        return Vec::new();
    }
    let mut hits: Vec<(bool, usize)> = drivers
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            let has = words(d.label.split(',').next().unwrap_or_default());
            wanted
                .iter()
                .all(|w| has.contains(w))
                .then_some((has.len() != wanted.len(), i))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// The drivers of the maker `model` begins with.
pub fn of_maker(model: &str, drivers: &[Driver]) -> Vec<usize> {
    let Some(maker) = words(model).into_iter().next() else {
        return Vec::new();
    };
    drivers
        .iter()
        .enumerate()
        .filter(|(_, d)| words(&d.label).first() == Some(&maker))
        .map(|(i, _)| i)
        .collect()
}

/// A queue name for a printer called `wanted`: CUPS takes letters, digits, `-` and `_`, and
/// no name twice.
pub fn queue_name(wanted: &str, taken: &[String]) -> String {
    let mut name = String::new();
    for c in wanted.chars() {
        match c {
            c if c.is_ascii_alphanumeric() || c == '-' => name.push(c),
            _ if !name.ends_with('_') && !name.is_empty() => name.push('_'),
            _ => {}
        }
    }
    let name = match name.trim_end_matches('_') {
        "" => "printer".to_owned(),
        trimmed => trimmed.to_owned(),
    };
    let free = |n: &String| !taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    std::iter::once(name.clone())
        .chain((2..).map(|i| format!("{name}_{i}")))
        .find(free)
        .unwrap_or(name)
}

/// What `program` prints, given `input`; an error for one that is not there, fails or prints
/// nothing where `must` asks for something.
pub async fn run(program: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let argv: Vec<&std::ffi::OsStr> = std::iter::once(program)
        .chain(args.iter().copied())
        .map(std::ffi::OsStr::new)
        .collect();
    let flags = gio::SubprocessFlags::STDIN_PIPE
        | gio::SubprocessFlags::STDOUT_PIPE
        | gio::SubprocessFlags::STDERR_PIPE;
    let process = gio::Subprocess::newv(&argv, flags).map_err(|e| e.to_string())?;
    let (out, err) = process
        .communicate_utf8_future(input.map(str::to_owned))
        .await
        .map_err(|e| e.to_string())?;
    if process.is_successful() {
        Ok(out.map(|o| o.to_string()).unwrap_or_default())
    } else {
        Err(err
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| glib::GString::from(program).to_string()))
    }
}

/// `ipptool`'s CSV answer to `test` from the CUPS here.
pub async fn ask(test: &str) -> Result<String, String> {
    run(
        "ipptool",
        &["-c", "ipp://localhost/", "/dev/stdin"],
        Some(test),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queues_are_read_from_ipptools_csv() {
        let text = "printer-name,printer-info,printer-make-and-model,printer-state,printer-state-reasons,printer-is-accepting-jobs,device-uri\n\
            subline-test,Subline Test,Local Raw Printer,processing,none,true,ipp://127.0.0.1:9/ipp/print\n\
            Brother,,\"Brother MFC-1910W, series\",stopped,\"media-empty-error,offline-report\",false,ipp://BRN.local:631/ipp/print\n";
        let all = printers(text);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (
                all[0].name.as_str(),
                all[0].info.as_str(),
                all[0].state,
                all[0].reasons.len()
            ),
            ("subline-test", "Subline Test", State::Printing, 0)
        );
        assert_eq!(
            all[1].info, "Brother",
            "the name where it is called nothing"
        );
        assert_eq!(all[1].model, "Brother MFC-1910W, series");
        assert_eq!((all[1].state, all[1].accepting), (State::Stopped, false));
        assert_eq!(all[1].reasons, ["media-empty-error", "offline-report"]);
        assert!(printers("").is_empty());
    }

    #[test]
    fn the_default_and_the_jobs() {
        assert_eq!(
            default("printer-name\nsubline-test\n").as_deref(),
            Some("subline-test")
        );
        assert_eq!(default(""), None);
        let text = "job-id,job-name,job-state,job-printer-uri,job-originating-user-name\n\
            1,\"a \\\\\\\"quoted\\\\\\\", title\",processing,ipp://localhost:631/printers/subline-test,jh\n\
            x,broken,pending,,\n";
        let all = jobs(text);
        assert_eq!(all.len(), 1, "a line with no number is no job");
        assert_eq!(
            all[0],
            Job {
                id: 1,
                name: "a \"quoted\", title".into(),
                printer: "subline-test".into(),
                state: "processing".into(),
                user: "jh".into()
            }
        );
    }

    #[test]
    fn printers_found_on_the_network_once_each() {
        let text = format!(
            "Brother MFC-1910W series{FIELD}ipp://BRN.local:631/ipp/print{FIELD}Brother MFC-1910W series\nBrother MFC-1910W series{FIELD}ipps://BRN.local:631/ipp/print{FIELD}\n{FIELD}{FIELD}\n"
        );
        let all = found(&text);
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all[0].uri.as_str(), all[0].model.as_str()),
            ("ipp://BRN.local:631/ipp/print", "Brother MFC-1910W series")
        );
        let raw = sockets(&format!(
            "Brother MFC-1910W series{FIELD}BRN.local{FIELD}9100\nbad{FIELD}{FIELD}x\n"
        ));
        assert_eq!(
            raw,
            [(
                "Brother MFC-1910W series".to_owned(),
                "socket://BRN.local:9100".to_owned()
            )]
        );
    }

    #[test]
    fn a_printers_driver_is_found_by_what_it_calls_itself() {
        let all = drivers(
            "everywhere IPP Everywhere\n\
             drv:///brlaser.drv/br1910.ppd Brother MFC-1910W series, using Owl-Maintain/brlaser v6.2.8\n\
             drv:///brlaser.drv/br1910e.ppd Brother MFC-1910W series PCL, using something\n\
             drv:///brlaser.drv/br7065.ppd Brother DCP-7065DN, using brlaser v6\n\
             drv:///sample.drv/laserjet.ppd HP LaserJet Series PCL 4/5\n",
        );
        assert_eq!(
            all.len(),
            4,
            "the one that needs no driver is not one to pick"
        );
        assert_eq!(
            matching("Brother MFC-1910W series", &all),
            [0, 1],
            "the one that says no more than the model first"
        );
        assert_eq!(matching("MFC-1910W series", &all), [0, 1]);
        assert!(
            matching("Brother", &all).is_empty(),
            "a maker alone is no model"
        );
        assert!(matching("Canon LBP2900", &all).is_empty());
        assert_eq!(of_maker("Brother MFC-1910W series", &all), [0, 1, 2]);
    }

    #[test]
    fn a_queue_is_named_as_cups_takes_it() {
        assert_eq!(
            queue_name("Brother MFC-1910W series", &[]),
            "Brother_MFC-1910W_series"
        );
        assert_eq!(queue_name("  프린터 #2 ", &[]), "2");
        assert_eq!(queue_name("프린터", &[]), "printer");
        assert_eq!(queue_name("HP", &["hp".into(), "HP_2".into()]), "HP_3");
    }
}
