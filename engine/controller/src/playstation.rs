//! Sony's controllers read directly on Windows, where XInput does not know them: DualSense, DualSense Edge and DualShock 4,
//! by cable and by Bluetooth.
//!
//! * [`report`]: what their reports say and how the motors are told. Functions over bytes, no device.
//! * [`pads`]: the threads that find the controllers, read each one and run its motors, over a [`pads::Hub`].
//! * `hid`: Windows' side of that, the `hidapi` crate.
//!
//! On Linux the kernel's own driver does all this and `gilrs` reads it.

#[cfg(windows)]
pub(crate) mod hid;
pub(crate) mod pads;
pub(crate) mod report;
