//! A preset: an arrangement document kept by name, with no window ids, which `arrange` brings
//! back by starting each window's app again. A TOML file the user may edit; nothing inside the
//! apps is kept.

use crate::arrangement::{ArrangedWindow, Arrangement};

/// `doc` as kept by name: only what opens the windows again, where they go and how their cells
/// split. A window that cannot be opened again, of no app or with no command and no desktop
/// entry (`command_for`), is left out.
pub fn kept(mut doc: Arrangement, command_for: impl Fn(&str) -> Option<String>) -> Arrangement {
    doc.revision = None;
    doc.retain_windows(|w| {
        w.app_id
            .as_deref()
            .is_some_and(|app| w.command.is_some() || command_for(app).is_some())
    });
    for grid in &mut doc.grids {
        grid.current = None;
        for cell in &mut grid.cells {
            for window in &mut cell.windows {
                *window = ArrangedWindow {
                    app_id: window.app_id.take(),
                    title: window.title.take(),
                    command: window.command.take(),
                    cwd: window.cwd.take(),
                    ..ArrangedWindow::default()
                };
            }
        }
    }
    doc
}

/// `word` as one word for `sh -c`.
pub fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// `command` run in `dir`, for `sh -c`.
pub fn in_dir(command: &str, dir: Option<&str>) -> String {
    match dir {
        Some(dir) => format!("cd {} && {command}", quoted(dir)),
        None => command.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        TileShape,
        arrangement::{ArrangedCell, ArrangedGrid},
        bsp::Shape,
    };

    #[test]
    fn a_preset_keeps_what_opens_the_windows_and_not_who_they_were() {
        let doc = Arrangement {
            revision: Some(7),
            grids: vec![ArrangedGrid {
                number: 2,
                size: Some([3, 3]),
                current: Some(crate::CellAt::MIDDLE),
                cells: vec![ArrangedCell {
                    at: crate::CellAt::new(1, 0),
                    active: Some(2),
                    tiles: Some(TileShape::Bsp(Shape::Split {
                        ratio: 0.5,
                        flip: false,
                        first: Box::new(Shape::Leaf),
                        second: Box::new(Shape::Leaf),
                    })),
                    windows: vec![
                        ArrangedWindow {
                            id: Some(12),
                            app_id: Some("code".into()),
                            title: Some("subline - Code".into()),
                            command: Some("code /home/user/git/subline".into()),
                            cwd: Some("/home/user/git/subline".into()),
                            pid: Some(400),
                            ..ArrangedWindow::default()
                        },
                        ArrangedWindow {
                            id: Some(13),
                            app_id: Some("foot".into()),
                            coming: true,
                            ..ArrangedWindow::default()
                        },
                    ],
                    ..ArrangedCell::default()
                }],
            }],
        };
        let kept = kept(doc.clone(), |app| {
            (app == "foot").then(|| "foot".to_owned())
        });
        assert_eq!((kept.revision, kept.grids[0].current), (None, None));
        let cell = &kept.grids[0].cells[0];
        assert_eq!(cell.active, Some(2), "the cell's focused window stays");
        assert!(
            cell.windows
                .iter()
                .all(|w| w.id.is_none() && w.pid.is_none() && !w.coming)
        );
        assert_eq!(
            cell.windows[0].cwd.as_deref(),
            Some("/home/user/git/subline")
        );
        let text = toml::to_string(&kept).unwrap();
        assert!(text.contains("[[grids.cells.windows]]"), "{text}");
        assert_eq!(Arrangement::read(&text), Ok(kept));

        let unopened = super::kept(doc, |_| None);
        let cell = &unopened.grids[0].cells[0];
        assert_eq!(cell.windows.len(), 1, "foot has no command and no entry");
        assert_eq!((cell.tiles.as_ref(), cell.active), (None, None));
    }

    #[test]
    fn a_word_out_of_place_is_refused_not_left_out() {
        let err = Arrangement::read("[[grids]]\nnumber = 1\n[[grids.cells]]\nnumbr = 2\n");
        assert!(err.is_err_and(|e| e.contains("numbr")));
    }

    #[test]
    fn the_directory_is_quoted_for_the_shell() {
        assert_eq!(
            in_dir("foot", Some("/tmp/it's")),
            r"cd '/tmp/it'\''s' && foot"
        );
        assert_eq!(in_dir("foot", None), "foot");
    }
}
