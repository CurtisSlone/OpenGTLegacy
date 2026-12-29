//! Controllers: the four XInput slots on Windows (`rusty-xinput`: the DLL, xinput1_4 then 1_3 and older, loaded at
//! run time; a missing DLL is [`Pads::error`], never a crash); on Linux the controllers through `gilrs` in four
//! slots the same way (`crate::pads_linux`). Elsewhere no controller is read and [`Pads::error`] says so.
//!
//! [`Pads::read`] reads one slot as it is now; how often an empty slot is read is the caller's business
//! ([`crate::feed::PadFeed`]).

use crate::PadSnapshot;
use crate::rumble::Motors;

/// The controllers.
pub(crate) struct Pads {
    error: Option<String>,
    #[cfg(windows)]
    handle: Option<rusty_xinput::XInputHandle>,
    #[cfg(target_os = "linux")]
    linux: std::sync::Mutex<crate::pads_linux::LinuxPads>,
}

impl Pads {
    /// Loads XInput (Windows); [`Pads::error`] tells why no controller can be read.
    pub(crate) fn new() -> Pads {
        #[cfg(windows)]
        {
            match rusty_xinput::XInputHandle::load_default() {
                Ok(h) => Pads {
                    error: None,
                    handle: Some(h),
                },
                Err(e) => Pads {
                    error: Some(format!("XInput could not be loaded ({e:?}): no controller")),
                    handle: None,
                },
            }
        }
        #[cfg(target_os = "linux")]
        {
            let (linux, error) = crate::pads_linux::LinuxPads::new();
            Pads {
                error,
                linux: std::sync::Mutex::new(linux),
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            Pads {
                error: Some("controllers are read through XInput on Windows and gilrs on Linux only".into()),
            }
        }
    }

    /// Why no controller can be read (None: XInput is loaded).
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Reads slot `i`'s controller now (None: nothing there, or no XInput).
    pub(crate) fn read(&self, i: usize) -> Option<PadSnapshot> {
        #[cfg(windows)]
        {
            let h = self.handle.as_ref()?;
            h.get_state(i as u32).ok().map(|s| snapshot(&s))
        }
        #[cfg(target_os = "linux")]
        {
            self.linux.lock().unwrap_or_else(std::sync::PoisonError::into_inner).read(i)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = i;
            None
        }
    }

    /// Slot `i`'s motors from now on; false: not taken (nothing there, or it has none).
    pub(crate) fn shake(&self, i: usize, m: Motors) -> bool {
        #[cfg(windows)]
        {
            let level = |v: u8| u16::from(v) * 257;
            self.handle.as_ref().is_some_and(|h| h.set_state(i as u32, level(m.strong), level(m.weak)).is_ok())
        }
        #[cfg(target_os = "linux")]
        {
            self.linux.lock().unwrap_or_else(std::sync::PoisonError::into_inner).shake(i, m)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (i, m);
            false
        }
    }

    /// Whether slot `i`'s controller has motors. None: not known (XInput says yes to everything).
    pub(crate) fn shakes(&self, i: usize) -> Option<bool> {
        #[cfg(target_os = "linux")]
        {
            self.linux.lock().unwrap_or_else(std::sync::PoisonError::into_inner).shakes(i)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = i;
            None
        }
    }
}

#[cfg(windows)]
fn snapshot(s: &rusty_xinput::XInputState) -> PadSnapshot {
    let (lx, ly) = s.left_stick_raw();
    let (rx, ry) = s.right_stick_raw();
    PadSnapshot {
        up: s.arrow_up(),
        down: s.arrow_down(),
        left: s.arrow_left(),
        right: s.arrow_right(),
        a: s.south_button(),
        b: s.east_button(),
        lb: s.left_shoulder(),
        rb: s.right_shoulder(),
        start: s.start_button(),
        lx,
        ly,
        x: s.west_button(),
        y: s.north_button(),
        lt: s.left_trigger(),
        rt: s.right_trigger(),
        back: s.select_button(),
        l3: s.left_thumb_button(),
        r3: s.right_thumb_button(),
        rx,
        ry,
    }
}
