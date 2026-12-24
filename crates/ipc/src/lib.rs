mod action;
mod event;
mod perf;
mod request;
mod response;
mod socket;
mod state;

pub use action::{Action, ActionGroup};
pub use event::{EdgeKind, EdgeOutcome, Event, FeedbackKind, LaunchOutcome, SwipeAxis};
pub use perf::{
    ContentPerf, InputPerf, MemRow, MemStatus, OutputPerf, PadLogCommand, PadLogStatus, PadTrial,
    PartStat, PerfCommand, PerfStatus, ProcessMem, RasterStat, Spread,
};
pub use request::{
    CandidatesHook, CountdownCommand, OutputChange, PadGesture, PenInput, PenKind, Place,
    PowerHook, PresetCommand, Rendition, Request, ShotTarget, SwitchKind, TutorialCommand,
};
pub use response::{
    AppShortcut, HomeApp, HomeRow, InputDevice, KeyBinding, ModeInfo, OutputInfo, Outputs, Reply,
    Response, SettingsEntry, ShaderState, ShareTarget,
};
pub use socket::{
    SCHEMA_VERSION, SOCKET_ENV, Socket, SocketName, newest_socket, socket_dir, socket_path,
};
pub use state::{
    Appearing, AutoBrightness, ButtonRect, CandidateRow, CandidatesAsked, CandidatesState,
    CandidatesView, CaptureKind, CaptureState, CellState, ChooserCard, ChooserState,
    ClipboardEntry, ClipboardRow, ClipboardState, ColorDisplay, ColorState, ControlHit, ControlRow,
    ControlState, ControlTile, DisplayGrid, DrawerState, EdgeModeState, EdgeModeZone, EngineStage,
    GridState, HanjaRow, HanjaState, InputPad, JoinState, MoveMap, Notification, Ongoing,
    OngoingKind, PickerRow, PickerState, PipState, PowerState, Settling, ShellState, Switcher,
    SymbolCell, SymbolsState, TextInputState, TileState, TopBarGrid, TrayItem, TrayRow, TrayState,
    TutorialState, View, Window,
};
pub use subline_layout::{
    CellAt,
    arrangement::{ArrangedCell, ArrangedGrid, ArrangedWindow, Arrangement},
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        assert_eq!(
            serde_json::to_string(&Request::action(Action::FocusLeft)).unwrap(),
            r#"{"perform":"focus-left"}"#
        );
        assert_eq!(
            serde_json::to_string(&Request::State).unwrap(),
            r#""state""#
        );
        assert_eq!(
            serde_json::to_string(&Request::cell(-1, 0)).unwrap(),
            r#"{"perform":"cell:-1,0"}"#
        );
        let set = Request::OutputSet(vec![OutputChange {
            name: "DP-1".into(),
            scale: Some(1.5),
            ..Default::default()
        }]);
        assert_eq!(
            serde_json::to_string(&set).unwrap(),
            r#"{"output-set":[{"name":"DP-1","scale":1.5}]}"#
        );
        let timer: Request =
            serde_json::from_str(r#"{"countdown":{"timer":{"ms":1000,"sound":false}}}"#).unwrap();
        assert_eq!(
            timer,
            Request::Countdown(CountdownCommand::Timer {
                ms: 1000,
                sound: false,
                notify: true,
            }),
            "what a timer does at its end is on unless said"
        );
        let reply: Reply = Ok(Response::Handled);
        assert_eq!(
            serde_json::to_string(&reply).unwrap(),
            r#"{"Ok":"handled"}"#
        );
    }
}
