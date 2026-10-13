//! Asking the running compositor over its socket.

use gtk::gio;
use subline_ipc::{Request, Response, Socket};

/// One request and its answer, or why there is none.
pub fn ask(request: &Request) -> Result<Response, String> {
    let mut socket = Socket::connect().map_err(|e| e.to_string())?;
    socket.send(request).map_err(|e| e.to_string())?
}

/// `ask` off the main thread, so the window does not wait on a compositor that does not answer.
pub async fn ask_async(request: Request) -> Result<Response, String> {
    gio::spawn_blocking(move || ask(&request)).await.unwrap_or_else(|_| Err("subline에 묻다가 멈췄다".into()))
}

/// The error for an answer of the wrong kind.
pub fn unexpected(response: Response) -> String {
    format!("{response:?}")
}
