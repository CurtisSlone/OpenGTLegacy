//! The audio device on Linux: the sound server's own protocol (PulseAudio's, which PipeWire speaks too) over its socket,
//! through the `pulseaudio` crate. Nothing of ALSA or of the server is linked or needed to build, so the program starts on a
//! system without either and says that it has no sound. (cpal's Linux side links libasound, which fails both.)

use std::sync::mpsc::{Receiver, Sender};

use futures_executor::block_on;
use pulseaudio::protocol::{ChannelMap, ChannelVolume, DEFAULT_SINK, PlaybackStreamParams, SampleFormat, SampleSpec};
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::{AsPlaybackSource, Client, PlaybackStream};

use crate::output::{COMMANDS_PER_CALLBACK, DeviceError, Output};
use crate::{Command, Mixer};

/// How much sound the server holds, milliseconds: what a race's sounds are late by at most.
const AHEAD_MS: u32 = 40;

/// The stream, kept while the output is open.
pub(crate) struct Stream {
    _stream: PlaybackStream,
    _client: Client,
}

/// Says that the stream is over when the server's side lets go of the source (the server ended, or the connection broke).
struct Gone(Sender<DeviceError>);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = self.0.send(DeviceError { text: "the sound server closed the stream".into(), ended: true });
    }
}

/// What the server asks for, from the mixer: stereo f32, little endian.
fn source(mut mixer: Mixer, rx: Receiver<Command>, errors: Sender<DeviceError>) -> impl FnMut(&mut [u8]) -> usize + Send {
    let gone = Gone(errors);
    let mut buf: Vec<[f32; 2]> = Vec::with_capacity(4096);
    move |data: &mut [u8]| {
        let _ = &gone;
        for c in rx.try_iter().take(COMMANDS_PER_CALLBACK) {
            mixer.apply(c);
        }
        // (the server asks for whole frames; a rest would be silence, and 0 bytes would end the stream)
        data.fill(0);
        buf.resize(data.len() / 8, [0.0; 2]);
        mixer.render(&mut buf);
        for (f, o) in data.chunks_exact_mut(8).zip(&buf) {
            f[..4].copy_from_slice(&o[0].to_le_bytes());
            f[4..].copy_from_slice(&o[1].to_le_bytes());
        }
        data.len()
    }
}

pub(crate) fn open_stream(hold: Sender<()>) -> Result<(Output, Stream), String> {
    let none = |e: &dyn std::fmt::Display| format!("no sound server (PipeWire or PulseAudio): {e}");
    let client = Client::from_env(c"GT Legacy").map_err(|e| none(&e))?;
    let info = block_on(client.server_info()).map_err(|e| none(&e))?;
    // the server's own rate, so that it does not resample
    let rate = Some(info.sample_spec.sample_rate).filter(|r| (22_050..=192_000).contains(r)).unwrap_or(48_000);
    let bytes = rate / 1000 * AHEAD_MS * 8;
    let params = PlaybackStreamParams {
        sample_spec: SampleSpec { format: SampleFormat::Float32Le, channels: 2, sample_rate: rate },
        channel_map: ChannelMap::stereo(),
        sink_name: Some(DEFAULT_SINK.to_owned()),
        cvolume: Some(ChannelVolume::norm(2)),
        buffer_attr: BufferAttr { target_length: bytes, minimum_request_length: bytes / 4, ..Default::default() },
        flags: StreamFlags { adjust_latency: true, ..Default::default() },
        ..Default::default()
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let (etx, errors) = std::sync::mpsc::channel();
    let from = source(Mixer::new(rate), rx, etx).as_playback_source();
    let stream = block_on(client.create_playback_stream(params, from)).map_err(|e| format!("opening the audio stream: {e}"))?;
    let name = |s: &Option<std::ffi::CString>| s.as_ref().map_or("?".into(), |s| s.to_string_lossy().into_owned());
    let description = format!(
        "{} via {}, {rate} Hz, 2 channels, {} ms ahead",
        name(&info.default_sink_name),
        name(&info.server_name),
        u64::from(stream.buffer_attr().target_length) * 1000 / (u64::from(rate) * 8)
    );
    Ok((Output::of(tx, errors, description, rate, hold), Stream { _stream: stream, _client: client }))
}

#[cfg(test)]
mod tests;
