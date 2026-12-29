//! Windows' side of [`super::pads`]: the controllers through Windows' HID interface (the `hidapi` crate's Rust backend).

use std::ffi::CString;
use std::time::Duration;

use hidapi::{BusType, HidApi, HidDevice, HidError};

use super::pads::{Found, Hub, Wire};
use super::report::{Link, Model, SONY};

/// The kind of device a controller is in the HID tables: "generic desktop", "game pad". (Headsets have Sony's number too.)
const GAME_PAD: (u16, u16) = (0x01, 0x05);

pub(crate) struct System(HidApi);

impl System {
    pub(crate) fn open() -> Result<Box<dyn Hub>, String> {
        Ok(Box::new(System(HidApi::new().map_err(said)?)))
    }
}

fn said(e: HidError) -> String {
    e.to_string()
}

impl Hub for System {
    fn list(&mut self) -> Result<Vec<Found>, String> {
        self.0.reset_devices().and_then(|()| self.0.add_devices(SONY, 0)).map_err(said)?;
        let found = self.0.device_list().filter(|d| (d.usage_page(), d.usage()) == GAME_PAD).filter_map(|d| {
            Some(Found {
                path: d.path().to_str().ok()?.to_string(),
                name: d.product_string().unwrap_or_default().to_string(),
                vendor: d.vendor_id(),
                product: d.product_id(),
                model: Model::of(d.vendor_id(), d.product_id())?,
                link: match d.bus_type() {
                    BusType::Usb => Some(Link::Usb),
                    BusType::Bluetooth => Some(Link::Bluetooth),
                    _ => None,
                },
                serial: d.serial_number().unwrap_or_default().to_string(),
            })
        });
        Ok(found.collect())
    }

    fn open(&mut self, f: &Found) -> Result<Box<dyn Wire>, String> {
        let path = CString::new(f.path.as_str()).map_err(|e| e.to_string())?;
        Ok(Box::new(Open(self.0.open_path(&path).map_err(said)?)))
    }
}

struct Open(HidDevice);

impl Wire for Open {
    fn read(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize, String> {
        self.0.read_timeout(buf, wait.as_millis() as i32).map_err(said)
    }

    /// (The crate fills it up to the length Windows wants, and gives up after a second.)
    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        self.0.write(report).map(|_| ()).map_err(said)
    }

    fn feature(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        self.0.get_feature_report(buf).map_err(said)
    }
}
