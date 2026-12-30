//! Wayland extras winit does not expose: keyboard-shortcuts-inhibit and presentation-time.
//! We attach a second event queue to winit's own wl_display and wrap its wl_surface.

use std::ffi::c_void;

use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat::WlSeat, wl_surface::WlSurface},
};
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1 as InhibitMgr,
    zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1 as Inhibitor},
};
use wayland_protocols::wp::presentation_time::client::{
    wp_presentation::{self, WpPresentation},
    wp_presentation_feedback::{self, WpPresentationFeedback},
};

#[derive(Default)]
pub struct WlState {
    pub inhibit_events: Vec<&'static str>,
    pub clock_id: Option<u32>,
    /// (frame id, presented at in ns on `clock_id`, or None if discarded)
    pub presented: Vec<(u64, Option<u64>)>,
}

pub struct WlExtras {
    conn: Connection,
    queue: EventQueue<WlState>,
    qh: QueueHandle<WlState>,
    pub state: WlState,
    surface: WlSurface,
    seat: Option<WlSeat>,
    inhibit_mgr: Option<InhibitMgr>,
    inhibitor: Option<Inhibitor>,
    presentation: Option<WpPresentation>,
}

impl WlExtras {
    /// # Safety
    /// `display` and `surface` must be winit's live wl_display and wl_surface pointers.
    pub unsafe fn new(display: *mut c_void, surface: *mut c_void) -> Result<Self, String> {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) =
            registry_queue_init::<WlState>(&conn).map_err(|e| format!("registry: {e}"))?;
        let qh = queue.handle();
        let sid = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }
            .map_err(|e| format!("surface id: {e}"))?;
        let surface = WlSurface::from_id(&conn, sid).map_err(|e| format!("surface: {e}"))?;
        let seat = globals.bind::<WlSeat, _, _>(&qh, 1..=1, ()).ok();
        let inhibit_mgr = globals.bind::<InhibitMgr, _, _>(&qh, 1..=1, ()).ok();
        let presentation = globals.bind::<WpPresentation, _, _>(&qh, 1..=2, ()).ok();
        let mut state = WlState::default();
        queue
            .roundtrip(&mut state)
            .map_err(|e| format!("roundtrip: {e}"))?;
        Ok(Self {
            conn,
            queue,
            qh,
            state,
            surface,
            seat,
            inhibit_mgr,
            inhibitor: None,
            presentation,
        })
    }

    pub fn has_inhibit(&self) -> bool {
        self.inhibit_mgr.is_some()
    }

    pub fn set_inhibit(&mut self, on: bool) {
        match (on, self.inhibitor.take()) {
            (true, Some(i)) => self.inhibitor = Some(i),
            (true, None) => {
                if let (Some(m), Some(seat)) = (&self.inhibit_mgr, &self.seat) {
                    self.inhibitor = Some(m.inhibit_shortcuts(&self.surface, seat, &self.qh, ()));
                }
            }
            (false, Some(i)) => i.destroy(),
            (false, None) => {}
        }
        let _ = self.conn.flush();
    }

    /// Ask for presentation feedback for the next commit of the surface.
    pub fn request_feedback(&mut self, frame: u64) {
        if let Some(p) = &self.presentation {
            p.feedback(&self.surface, &self.qh, frame);
        }
    }

    pub fn pump(&mut self) {
        let _ = self.conn.flush();
        if let Some(guard) = self.queue.prepare_read() {
            // Non-blocking: only read if data is already there.
            let fd = guard.connection_fd();
            let mut pfd = libc::pollfd {
                fd: std::os::fd::AsRawFd::as_raw_fd(&fd),
                events: libc::POLLIN,
                revents: 0,
            };
            if unsafe { libc::poll(&mut pfd, 1, 0) } > 0 {
                let _ = guard.read();
            }
        }
        let _ = self.queue.dispatch_pending(&mut self.state);
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for WlState {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlSeat, ()> for WlState {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<InhibitMgr, ()> for WlState {
    fn event(
        _: &mut Self,
        _: &InhibitMgr,
        _: <InhibitMgr as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<Inhibitor, ()> for WlState {
    fn event(
        s: &mut Self,
        _: &Inhibitor,
        e: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.inhibit_events.push(match e {
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Active => "active",
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Inactive => "inactive",
            _ => "other",
        });
    }
}
impl Dispatch<WpPresentation, ()> for WlState {
    fn event(
        s: &mut Self,
        _: &WpPresentation,
        e: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = e {
            s.clock_id = Some(clk_id);
        }
    }
}
impl Dispatch<WpPresentationFeedback, u64> for WlState {
    fn event(
        s: &mut Self,
        _: &WpPresentationFeedback,
        e: wp_presentation_feedback::Event,
        frame: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wp_presentation_feedback::Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                ..
            } => {
                let secs = ((tv_sec_hi as u64) << 32) | tv_sec_lo as u64;
                s.presented
                    .push((*frame, Some(secs * 1_000_000_000 + tv_nsec as u64)));
            }
            wp_presentation_feedback::Event::Discarded => s.presented.push((*frame, None)),
            _ => {}
        }
    }
}
