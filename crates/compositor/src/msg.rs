use subline_ipc::{Request, Response, Socket};

const USAGE: &str = "usage: subline msg version|state|events|screenshot <file.png>|replay <trace.jsonl>|action <name>
  actions: focus-column-left focus-column-right focus-workspace-up focus-workspace-down
           cycle-column-width close-window toggle-dock home overview control-center toggle-keyboard";

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let request = match args {
        [cmd] if cmd == "version" => Request::Version,
        [cmd] if cmd == "state" => Request::State,
        [cmd] if cmd == "events" => Request::EventStream,
        [cmd, path] if cmd == "screenshot" => Request::Screenshot { path: std::path::absolute(path)? },
        [cmd, path] if cmd == "replay" => Request::Replay { path: std::path::absolute(path)? },
        [cmd, name] if cmd == "action" => Request::Action(serde_json::from_value(name.as_str().into())?),
        _ => return Err(USAGE.into()),
    };
    let mut socket = Socket::connect()?;
    let response = socket.send(&request)?.map_err(|e| format!("subline: {e}"))?;
    match response {
        Response::Handled if request == Request::EventStream => loop {
            println!("{}", serde_json::to_string(&socket.read_event()?)?);
        },
        Response::Handled => {}
        Response::State(state) => println!("{}", serde_json::to_string_pretty(&state)?),
        other => println!("{}", serde_json::to_string(&other)?),
    }
    Ok(())
}
