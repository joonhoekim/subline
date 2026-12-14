//! `subline-check lock`: an ext-session-lock client that unlocks by itself, so a check can lock
//! the session without a password and without leaving it locked.

use std::{
    os::fd::AsRawFd,
    time::{Duration, Instant},
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
};

pub const USAGE: &str = "usage: subline-check lock [--seconds S]
  locks the session with plain lock surfaces and unlocks after S seconds (default 3);
  prints `locked` and `unlocked`, exits 1 if the compositor refused or ended the lock";

/// Dark teal: a lock surface no one mistakes for a real locker.
const COLOR: u32 = 0xff0b4f4f;

struct Client {
    registry: RegistryState,
    output: OutputState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    surfaces: Vec<SessionLockSurface>,
    locked: Option<Instant>,
    finished: bool,
    drawn: usize,
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let seconds = match args {
        [] => 3.0,
        [flag, s] if flag == "--seconds" => s.parse::<f64>().map_err(|_| USAGE)?,
        _ => return Err(USAGE.into()),
    };
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Client>(&conn)?;
    let qh = queue.handle();
    let shm = Shm::bind(&globals, &qh)?;
    let mut client = Client {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh)?,
        pool: SlotPool::new(64 * 64 * 4, &shm)?,
        shm,
        surfaces: Vec::new(),
        locked: None,
        finished: false,
        drawn: 0,
    };
    let manager = SessionLockState::new(&globals, &qh);
    queue.roundtrip(&mut client)?;
    let session = manager
        .lock(&qh)
        .map_err(|_| "no ext_session_lock_manager_v1")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        queue.flush()?;
        if let Some(guard) = queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // Safety: one valid pollfd for the duration of the call.
            if unsafe { libc::poll(&mut pfd, 1, 20) } > 0 {
                guard.read()?;
            }
        }
        queue.dispatch_pending(&mut client)?;
        if client.finished {
            return Err("the compositor refused or ended the lock".into());
        }
        match client.locked {
            None if Instant::now() > deadline => return Err("not locked within 10 s".into()),
            Some(at) if at.elapsed().as_secs_f64() >= seconds => break,
            _ => {}
        }
    }
    session.unlock();
    queue.roundtrip(&mut client)?;
    println!("unlocked");
    Ok(())
}

impl Client {
    fn fill(&mut self, surface: &wl_surface::WlSurface, w: u32, h: u32) {
        let (w, h) = (w.max(1) as i32, h.max(1) as i32);
        let Ok((buffer, canvas)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        for px in canvas.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&COLOR.to_le_bytes());
        }
        let _ = buffer.attach_to(surface);
        surface.damage_buffer(0, 0, w, h);
    }
}

impl SessionLockHandler for Client {
    fn locked(&mut self, _: &Connection, qh: &QueueHandle<Self>, session: SessionLock) {
        println!("locked");
        self.locked = Some(Instant::now());
        for output in self.output.outputs() {
            let surface = self.compositor.create_surface(qh);
            self.surfaces
                .push(session.create_lock_surface(surface, &output, qh));
        }
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.finished = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = configure.new_size;
        let wl = surface.wl_surface().clone();
        self.fill(&wl, w, h);
        wl.commit();
        self.drawn += 1;
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for Client {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

smithay_client_toolkit::delegate_registry!(Client);
smithay_client_toolkit::delegate_dispatch2!(Client);
