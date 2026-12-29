//! The audio device: the default output (cpal on Windows and macOS, `pulse` on Linux), playing a [`Mixer`] fed by
//! [`Command`]s.
//!
//! The device's callback (a thread of its library) drains the command channel without blocking, then renders. The
//! sender never blocks either, so neither the window nor the sim waits on sound. Errors the device reports later
//! (a device unplugged) are kept for the caller to log ([`Output::errors`]): a Windows build has no console. One that
//! ended the stream says so ([`DeviceError::ended`]): the caller opens an output again ([`Output::open_later`], on a
//! thread of its own, so a slow device never holds a frame) and sends its settings to the new mixer.

use std::sync::mpsc::{Receiver, Sender};

use crate::Command;
#[cfg(all(feature = "device", not(target_os = "linux")))]
use crate::Mixer;
#[cfg(all(feature = "device", target_os = "linux"))]
use crate::pulse::open_stream;

/// This build can open a device.
pub const DEVICE: bool = cfg!(feature = "device");

/// An error the device reported while it played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceError {
    pub text: String,
    /// The stream is over (the device is gone, or the system's default device is another one now): nothing more is
    /// heard from this output.
    pub ended: bool,
}

/// An open output. Dropping it stops the sound.
pub struct Output {
    tx: Sender<Command>,
    errors: Receiver<DeviceError>,
    /// What was opened, for the log (device, host, rate, channels, format).
    pub description: String,
    /// Frames a second the device takes.
    pub rate: u32,
    /// The thread that holds the device's stream ends when this goes.
    _hold: Sender<()>,
}

/// An output being opened ([`Output::open_later`]): the result comes once.
pub type Opening = Receiver<Result<Output, String>>;

impl Output {
    /// An output on a device's stream, which takes its commands from the other end of `tx`.
    #[cfg(feature = "device")]
    pub(crate) fn of(
        tx: Sender<Command>,
        errors: Receiver<DeviceError>,
        description: String,
        rate: u32,
        hold: Sender<()>,
    ) -> Output {
        Output { tx, errors, description, rate, _hold: hold }
    }

    /// Opens the default output device on a thread of its own, which then holds the stream until the output is
    /// dropped. The output plays silence until commands come. Err: no device, or this build has none.
    pub fn open_later() -> Opening {
        let (tx, rx) = std::sync::mpsc::channel();
        let theirs = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("sound-device".into())
            .spawn(move || open_and_hold(&theirs));
        if let Err(e) = spawned {
            let _ = tx.send(Err(format!("no thread for the audio device: {e}")));
        }
        rx
    }

    /// An output with no device behind it, and the ends a device would hold: the commands sent, and where it reports
    /// its errors. For tests of what feeds an output.
    pub fn unheard() -> (Output, Receiver<Command>, Sender<DeviceError>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (etx, errors) = std::sync::mpsc::channel();
        let out = Output {
            tx,
            errors,
            description: "no device".into(),
            rate: 48_000,
            _hold: std::sync::mpsc::channel().0,
        };
        (out, rx, etx)
    }

    /// Send a command (never blocks; a stopped device drops it).
    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }

    /// The device's errors since the last call (for the log).
    pub fn errors(&self) -> Vec<DeviceError> {
        self.errors.try_iter().collect()
    }
}

#[cfg(not(feature = "device"))]
fn open_and_hold(done: &Sender<Result<Output, String>>) {
    let _ = done.send(Err(
        "this build has no audio device support (engine-audio's `device` feature is off)".into(),
    ));
}

/// Opens the device, hands the output over and keeps the stream (not every system lets a stream change threads)
/// until the output is dropped.
#[cfg(feature = "device")]
fn open_and_hold(done: &Sender<Result<Output, String>>) {
    let (hold, held) = std::sync::mpsc::channel();
    match open_stream(hold) {
        Ok((out, stream)) => {
            if done.send(Ok(out)).is_ok() {
                // (nothing is ever sent: this ends when the output goes)
                let _ = held.recv();
            }
            drop(stream);
        }
        Err(e) => {
            let _ = done.send(Err(e));
        }
    }
}

#[cfg(all(feature = "device", not(target_os = "linux")))]
fn open_stream(hold: Sender<()>) -> Result<(Output, cpal::Stream), String> {
    use cpal::SampleFormat;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let dev = host
        .default_output_device()
        .ok_or_else(|| "no audio output device".to_string())?;
    let supported = dev
        .default_output_config()
        .map_err(|e| format!("the output device's configuration: {e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.config();
    let name = dev
        .description()
        .map(|d| format!("{d:?}"))
        .unwrap_or_else(|_| "default device".into());
    let description = format!(
        "{name} via {:?}, {} Hz, {} channels, {format:?}",
        host.id(),
        config.sample_rate,
        config.channels
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let (etx, errors) = std::sync::mpsc::channel();
    let rate = config.sample_rate;
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&dev, config, rx, etx)?,
        SampleFormat::I16 => build::<i16>(&dev, config, rx, etx)?,
        SampleFormat::U16 => build::<u16>(&dev, config, rx, etx)?,
        SampleFormat::I32 => build::<i32>(&dev, config, rx, etx)?,
        SampleFormat::F64 => build::<f64>(&dev, config, rx, etx)?,
        other => return Err(format!("unsupported output sample format {other:?}")),
    };
    stream.play().map_err(|e| format!("starting the audio stream: {e}"))?;
    Ok((Output::of(tx, errors, description, rate, hold), stream))
}

/// Commands taken per callback at most (the rest wait for the next one, a few milliseconds later).
#[cfg(feature = "device")]
pub(crate) const COMMANDS_PER_CALLBACK: usize = 1024;

#[cfg(all(feature = "device", not(target_os = "linux")))]
fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
    dev: &cpal::Device,
    config: cpal::StreamConfig,
    rx: Receiver<Command>,
    errors: Sender<DeviceError>,
) -> Result<cpal::Stream, String> {
    use cpal::traits::DeviceTrait;

    let channels = usize::from(config.channels).max(1);
    let mut mixer = Mixer::new(config.sample_rate);
    // the mix buffer grows to the device's largest callback once, then is reused
    let mut buf: Vec<[f32; 2]> = Vec::with_capacity(4096);
    dev.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            for c in rx.try_iter().take(COMMANDS_PER_CALLBACK) {
                mixer.apply(c);
            }
            let frames = data.len() / channels;
            buf.resize(frames, [0.0; 2]);
            mixer.render(&mut buf);
            for (f, o) in data.chunks_mut(channels).zip(&buf) {
                for (c, s) in f.iter_mut().enumerate() {
                    // stereo to the first two channels; a mono device gets the middle, extra channels stay silent
                    let v = match (channels, c) {
                        (1, _) => 0.5 * (o[0] + o[1]),
                        (_, 0) => o[0],
                        (_, 1) => o[1],
                        _ => 0.0,
                    };
                    *s = T::from_sample(v);
                }
            }
        },
        move |e| {
            let ended = matches!(
                e.kind(),
                cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated
            );
            let _ = errors.send(DeviceError {
                text: format!("{e}"),
                ended,
            });
        },
        None,
    )
    .map_err(|e| format!("opening the audio stream: {e}"))
}
