//! greetd's IPC: length-prefixed JSON over $GREETD_SOCK. Requests go out on a thread of
//! their own, since authentication can take seconds; responses come back into the event loop.

use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    sync::mpsc,
};

use serde_json::{Value, json};
use smithay::reexports::calloop::{LoopHandle, channel};

use crate::{lock::Secret, state::State};

#[derive(Debug)]
pub enum Request {
    CreateSession { username: String },
    PostAuthMessageResponse { response: Option<Secret> },
    StartSession { cmd: Vec<String>, env: Vec<String> },
    CancelSession,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Response {
    Success,
    Error {
        auth: bool,
        description: String,
    },
    /// `secret`: a password prompt, not to be echoed.
    AuthMessage {
        secret: bool,
        info: bool,
        message: String,
    },
}

impl Request {
    /// The JSON sent. A password is written straight into a buffer big enough for it escaped,
    /// so no copy of it is left behind once the buffer is wiped.
    fn body(&self) -> io::Result<Vec<u8>> {
        let value = match self {
            Self::CreateSession { username } => {
                json!({"type": "create_session", "username": username})
            }
            Self::PostAuthMessageResponse { response: None } => {
                json!({"type": "post_auth_message_response", "response": null})
            }
            Self::PostAuthMessageResponse {
                response: Some(secret),
            } => {
                const HEAD: &[u8] = br#"{"type":"post_auth_message_response","response":"#;
                let text = std::str::from_utf8(secret.bytes()).map_err(io::Error::other)?;
                let mut body = Vec::with_capacity(HEAD.len() + text.len() * 6 + 3);
                body.extend_from_slice(HEAD);
                serde_json::to_writer(&mut body, text).map_err(io::Error::other)?;
                body.push(b'}');
                return Ok(body);
            }
            Self::StartSession { cmd, env } => {
                json!({"type": "start_session", "cmd": cmd, "env": env})
            }
            Self::CancelSession => json!({"type": "cancel_session"}),
        };
        Ok(value.to_string().into_bytes())
    }
}

impl Response {
    fn from_json(value: &Value) -> io::Result<Self> {
        let field = |k: &str| {
            value
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Ok(match field("type").as_str() {
            "success" => Self::Success,
            "error" => Self::Error {
                auth: field("error_type") == "auth_error",
                description: field("description"),
            },
            "auth_message" => {
                let kind = field("auth_message_type");
                Self::AuthMessage {
                    secret: kind == "secret",
                    info: kind == "info" || kind == "error",
                    message: field("auth_message"),
                }
            }
            other => {
                return Err(io::Error::other(format!(
                    "unknown greetd response {other:?}"
                )));
            }
        })
    }
}

/// One message: a native-endian u32 length, then that much JSON.
fn send(stream: &mut UnixStream, request: &Request) -> io::Result<()> {
    let mut body = request.body()?;
    let sent = stream
        .write_all(&(body.len() as u32).to_ne_bytes())
        .and_then(|()| stream.write_all(&body));
    crate::lock::wipe(&mut body);
    sent
}

fn receive(stream: &mut UnixStream) -> io::Result<Response> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len)?;
    let mut body = vec![0u8; u32::from_ne_bytes(len) as usize];
    stream.read_exact(&mut body)?;
    Response::from_json(&serde_json::from_slice(&body).map_err(io::Error::other)?)
}

pub struct Greetd {
    requests: mpsc::Sender<Request>,
}

impl Greetd {
    pub fn connect(handle: &LoopHandle<'static, State>) -> io::Result<Self> {
        let path =
            std::env::var_os("GREETD_SOCK").ok_or_else(|| io::Error::other("GREETD_SOCK unset"))?;
        let mut stream = UnixStream::connect(path)?;
        let (requests, pending) = mpsc::channel::<Request>();
        let (responses, source) = channel::channel::<io::Result<Response>>();
        handle
            .insert_source(source, |event, _, state| {
                if let channel::Event::Msg(response) = event {
                    state.greetd_response(response);
                }
            })
            .map_err(|e| io::Error::other(e.to_string()))?;
        std::thread::spawn(move || {
            for request in pending {
                let response = send(&mut stream, &request).and_then(|()| receive(&mut stream));
                if responses.send(response).is_err() {
                    break;
                }
            }
        });
        Ok(Self { requests })
    }

    pub fn request(&self, request: Request) {
        tracing::debug!(?request, "greetd");
        let _ = self.requests.send(request);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_over_a_socket() {
        let (mut ours, mut theirs) = UnixStream::pair().unwrap();
        send(
            &mut ours,
            &Request::CreateSession {
                username: "baldur".into(),
            },
        )
        .unwrap();
        let mut len = [0u8; 4];
        theirs.read_exact(&mut len).unwrap();
        let mut body = vec![0u8; u32::from_ne_bytes(len) as usize];
        theirs.read_exact(&mut body).unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            value,
            json!({"type": "create_session", "username": "baldur"})
        );

        let reply =
            br#"{"type":"auth_message","auth_message_type":"secret","auth_message":"Password: "}"#;
        theirs
            .write_all(&(reply.len() as u32).to_ne_bytes())
            .unwrap();
        theirs.write_all(reply).unwrap();
        assert_eq!(
            receive(&mut ours).unwrap(),
            Response::AuthMessage {
                secret: true,
                info: false,
                message: "Password: ".into()
            }
        );
    }

    #[test]
    fn errors_and_requests() {
        let error = json!({"type": "error", "error_type": "auth_error", "description": "nope"});
        assert_eq!(
            Response::from_json(&error).unwrap(),
            Response::Error {
                auth: true,
                description: "nope".into()
            }
        );
        let json = |r: Request| -> Value { serde_json::from_slice(&r.body().unwrap()).unwrap() };
        assert_eq!(
            json(Request::StartSession {
                cmd: vec!["subline-session".into()],
                env: vec![],
            }),
            json!({"type": "start_session", "cmd": ["subline-session"], "env": []})
        );
        assert_eq!(
            json(Request::PostAuthMessageResponse { response: None })["response"],
            Value::Null
        );
    }

    /// The password goes out whole, escaped, and never in what the log is told.
    #[test]
    fn a_password_is_sent_and_not_logged() {
        let password = "q\"u\\o\u{1}té";
        let request = Request::PostAuthMessageResponse {
            response: Some(Secret::from_text(password)),
        };
        let value: Value = serde_json::from_slice(&request.body().unwrap()).unwrap();
        assert_eq!(
            value,
            json!({"type": "post_auth_message_response", "response": password})
        );
        let told = format!("{request:?}");
        assert!(!told.contains("té"), "{told}");
    }
}
