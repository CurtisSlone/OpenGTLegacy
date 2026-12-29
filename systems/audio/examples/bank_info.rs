//! `cargo run -p audio --example bank_info -- ROOT CAR_ID [VARIANT] [RPM]`: a car's engine banks as the race loads
//! them (IDLESOUND): each recording's rpm points, level, pitch and length, its playback ratio at RPM
//! (`pitch x rpm / ref_rpm / 4096`), and the strongest low partial of its loop (a zero-crossing estimate, Hz at
//! 44.1 kHz), so what the engine sounds like at idle can be read without a device. Read only.

use std::path::Path;

use audio::bank::{Bank, PITCH_RATE};

/// The loop's rough fundamental: rising zero crossings a second of the low-passed loop.
fn loop_hz(samples: &[i16], loop_start: usize) -> f32 {
    let s = &samples[loop_start.min(samples.len())..];
    if s.len() < 64 {
        return 0.0;
    }
    // a one-pole low-pass at about 300 Hz keeps the firing partials, drops the hiss
    let k = 1.0 - (-2.0 * std::f32::consts::PI * 300.0 / PITCH_RATE as f32).exp();
    let (mut y, mut last, mut n) = (0.0f32, 0.0f32, 0u32);
    let mean = s.iter().map(|&v| f32::from(v)).sum::<f32>() / s.len() as f32;
    for &v in s {
        y += k * (f32::from(v) - mean - y);
        if last < 0.0 && y >= 0.0 {
            n += 1;
        }
        last = y;
    }
    n as f32 * PITCH_RATE as f32 / s.len() as f32
}

fn show(name: &str, b: Option<&Bank>, rpm: f32) {
    let Some(b) = b else {
        println!("{name}: none");
        return;
    };
    println!("{name}: {} recordings", b.recordings.len());
    for (i, r) in b.recordings.iter().enumerate() {
        let ratio = audio::engine::pitch(b, i, rpm);
        let hz = loop_hz(&r.samples, r.loop_start);
        println!(
            "  {i}: ref {} lo {} hi {} volume {} pitch {} samples {} loop {} | at {rpm} rpm: ratio {ratio:.3}, loop partial {hz:.0} Hz -> {:.0} Hz",
            r.ref_rpm,
            r.lo_rpm,
            r.hi_rpm,
            r.volume,
            r.pitch,
            r.samples.len(),
            r.loop_start,
            hz * ratio
        );
    }
    if let Some(p) = audio::engine::pick(b, rpm.max(audio::engine::MIN_RPM)) {
        println!("  pick at {rpm} rpm: {p:?}");
    } else {
        println!("  pick at {rpm} rpm: none");
    }
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (Some(root), Some(car)) = (a.first(), a.get(1)) else {
        return Err("bank_info ROOT CAR_ID [VARIANT] [RPM]".into());
    };
    let variant = a.get(2).map_or(Ok(0), |v| v.parse::<u8>()).map_err(|e| e.to_string())?;
    let rpm = a.get(3).map_or(Ok(800.0), |v| v.parse::<f32>()).map_err(|e| e.to_string())?;
    let Some(b) = audio::bank::load(Path::new(root), car, variant)? else {
        println!("{car}: no engine sound record");
        return Ok(());
    };
    println!("{car}: {} exhaust {:?}", b.id, b.exhaust_role);
    show("engine", b.engine.as_ref(), rpm);
    show("exhaust", b.exhaust.as_ref(), rpm);
    Ok(())
}
