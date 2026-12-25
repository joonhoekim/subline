//! The log, written off the main thread: a line goes into a queue and a thread of its own writes
//! it to stdout, so a journal slow to take it does not hold a frame.

use std::{
    io::{self, Write},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

/// Lines waiting to be written. Past it they are counted and left out, not waited for.
const QUEUE: usize = 4096;
/// How long an exit waits for the lines before it.
const FLUSH_WAIT: Duration = Duration::from_secs(2);

enum Line {
    Text(Vec<u8>),
    /// Answered once everything queued before it is written.
    Flush(mpsc::SyncSender<()>),
}

static QUEUED: OnceLock<mpsc::SyncSender<Line>> = OnceLock::new();
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);

struct Queued;

/// The fmt layer writes an event in one piece.
impl Write for Queued {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(queue) = QUEUED.get()
            && queue.try_send(Line::Text(buf.to_vec())).is_err()
        {
            LEFT_OUT.fetch_add(1, Ordering::Relaxed);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write(lines: mpsc::Receiver<Line>) {
    let mut out = io::stdout();
    for line in lines {
        match line {
            Line::Text(text) => {
                let left_out = LEFT_OUT.swap(0, Ordering::Relaxed);
                if left_out > 0 {
                    let _ = writeln!(out, "log: {left_out} lines left out, the queue was full");
                }
                let _ = out.write_all(&text);
            }
            Line::Flush(done) => {
                let _ = out.flush();
                let _ = done.send(());
            }
        }
    }
}

/// `RUST_LOG`'s levels, `info` without it. A panic's lines come after the ones before it.
pub fn init() {
    let (queue, lines) = mpsc::sync_channel(QUEUE);
    if std::thread::Builder::new()
        .name("log".into())
        .spawn(move || write(lines))
        .is_ok()
    {
        let _ = QUEUED.set(queue);
    }
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    // Their traces tell every key typed and every text drawn, and no level may.
    let filter = ["smithay::input::keyboard=info", "cosmic_text=info"]
        .into_iter()
        .fold(filter, |f, quiet| f.add_directive(quiet.parse().unwrap()));
    if QUEUED.get().is_some() {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(|| Queued)
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        flush();
        hook(info);
    }));
}

/// Waits until what was logged so far is written: before the process ends or execs.
pub fn flush() {
    let Some(queue) = QUEUED.get() else { return };
    let (done, written) = mpsc::sync_channel(1);
    if queue.send(Line::Flush(done)).is_ok() {
        let _ = written.recv_timeout(FLUSH_WAIT);
    }
}
