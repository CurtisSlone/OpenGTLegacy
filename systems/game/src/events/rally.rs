//! A rally's opponent: GT2 races the player against one recorded run of the event, driven by its developers. The run's
//! input is in the `gt2-rally-ghosts` record, the car it was driven in in the event's own `Event` record (`ghost_*`,
//! GT2 item version 16), and that car's parts are the event's opponent entry's
//! ([`ClassicData::rally_race`]). The car touches nothing (GT2's ghost flag).

use std::sync::Arc;

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::event::{Event, Race};
use ovol::models::records::value::Value;
use race::field::GhostCar;
use profile_classic::input::PadCommand;
use profile_classic::load::ClassicData;

use crate::race::EventCode;

/// What an install from before version 16 says.
const OLD: &str = "this rally's ghost is not installed (install GT2 again)";

/// The ghost of rally `code` from the install `o` (`data`: its classic data): its car, and its run, one command a tick
/// from the race's first.
pub fn ghost(o: &Ovol, data: &ClassicData, code: EventCode) -> Result<(GhostCar, Arc<[PadCommand]>), String> {
    let id = format!("gt2-event-{}", code.as_str().to_lowercase());
    let key = Key { id: id.clone(), kind: Kind::Event.tag(), sub: 0 };
    let e = o.read_record::<Event>(&key).ok_or(OLD)?.map_err(|e| format!("{id}: {e}"))?;
    let race: &Race = e.races.first().ok_or_else(|| format!("{id}: no race"))?;
    let byte = |name: &str| match career::param(&race.params, name) {
        Some(Value::Int(n)) => u8::try_from(*n).map_err(|_| format!("{id}: {name} {n}")),
        _ => Err(format!("{id}: {OLD}")),
    };
    let car = race.opponents.first().and_then(|c| c.strip_prefix("gt2-"));
    let car = car.and_then(cardb::ids::CarId::from_code);
    let car = GhostCar {
        car: car.ok_or_else(|| format!("{id}: no ghost car"))?.0,
        grid: byte("ghost_grid")?,
        color: byte("ghost_color")?,
        transmission: byte("ghost_transmission")?,
    };
    let run = data.rally.iter().find(|d| d.event_id == code.as_str()).ok_or_else(|| format!("{id}: {OLD}"))?;
    Ok((car, run.inputs.iter().map(PadCommand::from).collect()))
}

#[cfg(test)]
mod tests;
