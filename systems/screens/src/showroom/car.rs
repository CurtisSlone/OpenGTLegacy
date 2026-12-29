//! The car shown: its drawable from the draw system's adapter (`load_car`, the title's `Look`, decorators over the
//! `Scene`), the finish settings that pick the adapter's options and the decorators, and the spec rows read from
//! the `Car` record (its non-drawing fields; the drawing records are read only by the adapter).

use engine_render::{Camera, Renderer, TargetId};
use engine_ui::{Res, Row, rows};
use ovol::format::tree::{Node, Tree};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use draw::{
    CarBraking, CarCoat, CarLightRow, CarOptions, CourseLight, Decorator, DrawableCar, LookOverrides, Scene,
    StudioLight, Title,
};

/// How a car is lit.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum LightChoice {
    /// The renderer's default light (`render-check shot` draws cars with it).
    #[default]
    Default,
    /// The menus' studio light, fixed to the camera, GT4 at its x 2 exposure.
    Studio,
    /// A course's car light under its exposure (GT3, GT4 courses; others give the default light).
    Course(String),
}

/// The reflection map a car's passes draw with.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum MapChoice {
    /// The car record's own (GT2: the body set's day map, the night set's night map).
    #[default]
    Own,
    /// The map a course gives its cars (GT2 courses: day, dusk or night).
    Course(String),
}

/// Whether materials are lit (the look's rule by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LitChoice {
    #[default]
    Title,
    Lit,
    Unlit,
}

/// Everything about how the car is drawn. The defaults are what `render-check shot` draws: the title's look, the
/// car's own reflection maps at full strength, no braking, no light row, the default light. Each default is a
/// switch here, so either answer can be seen.
#[derive(Clone, Debug, PartialEq)]
pub struct Finish {
    /// The paint (an instance variant; 0 the base textures).
    pub paint: u32,
    /// The level of detail (None: the finest).
    pub lod: Option<u8>,
    /// The night mesh set (GT2's night models).
    pub night: bool,
    /// Every face from both sides (a winding check).
    pub two_sided: bool,
    /// The shared coat drawn.
    pub reflections: bool,
    /// GT2's reflection map (not read since COAT: the coat reads the studio probe).
    pub map: MapChoice,
    /// The coat's strength scale, 0..1 (1: the race's clean car; GT2 drew its menu cars at 0.667).
    pub fade: f32,
    /// Brake lamps lit (the braking variants).
    pub braking: bool,
    /// A course's car light row on the light masks (open: which row by default; none applied).
    pub light_row: Option<(String, usize)>,
    /// The light.
    pub light: LightChoice,
    /// Lit or unlit (open: GT1 / GT2 cars are drawn unlit, as the PS1 draws them).
    pub lit: LitChoice,
    /// GT3's paint terms (open: GT3's shade; on draws the paint's emission, ambient and diffuse).
    pub paint_terms: bool,
    /// GT2's tread drawn black, as the menus draw it (open: the tread color; off draws the record's, the race's).
    pub tread_black: bool,
    /// The background behind the car, RGB 0..1 (None: the draw system's default clear). A loud color (magenta) shows
    /// holes in a car: missing or culled faces.
    pub background: Option<[f32; 3]>,
}

impl Default for Finish {
    fn default() -> Self {
        Finish {
            paint: 0,
            lod: None,
            night: false,
            two_sided: false,
            reflections: true,
            map: MapChoice::Own,
            fade: 1.0,
            braking: false,
            light_row: None,
            light: LightChoice::Default,
            lit: LitChoice::Title,
            paint_terms: true,
            tread_black: false,
            background: None,
        }
    }
}

impl Finish {
    /// The adapter's options for these settings.
    pub fn options(&self) -> CarOptions {
        CarOptions {
            lod: self.lod,
            every_level: false,
            variant: self.paint,
            night: self.night,
            two_sided: self.two_sided,
            hide: Vec::new(),
            look: None,
            overrides: LookOverrides {
                lit: match self.lit {
                    LitChoice::Title => None,
                    LitChoice::Lit => Some(true),
                    LitChoice::Unlit => Some(false),
                },
                no_own_terms: !self.paint_terms,
                tread: self.tread_black.then_some([0.0; 3]),
            },
            hub: None,
        }
    }

    /// The settings that differ from the defaults, as `name=value` words (logs, shot names, flagged lines).
    pub fn changes(&self) -> Vec<String> {
        let d = Finish::default();
        let mut v = Vec::new();
        if self.paint != d.paint {
            v.push(format!("paint={}", self.paint));
        }
        if let Some(l) = self.lod {
            v.push(format!("lod={l}"));
        }
        if self.night {
            v.push("night".into());
        }
        if self.two_sided {
            v.push("two-sided".into());
        }
        if !self.reflections {
            v.push("reflections=off".into());
        }
        if let MapChoice::Course(c) = &self.map {
            v.push(format!("map={c}"));
        }
        if self.fade != d.fade {
            v.push(format!("fade={}", self.fade));
        }
        if self.braking {
            v.push("braking".into());
        }
        if let Some((c, k)) = &self.light_row {
            v.push(format!("light-row={c}:{k}"));
        }
        match &self.light {
            LightChoice::Default => {}
            LightChoice::Studio => v.push("light=studio".into()),
            LightChoice::Course(c) => v.push(format!("light={c}")),
        }
        match self.lit {
            LitChoice::Title => {}
            LitChoice::Lit => v.push("lit".into()),
            LitChoice::Unlit => v.push("unlit".into()),
        }
        if let Some(b) = self.background {
            v.push(format!("background={}", background_text(b)));
        }
        if !self.paint_terms {
            v.push("paint-terms=off".into());
        }
        if self.tread_black {
            v.push("tread=black".into());
        }
        v
    }

    /// Sets one setting from text (`set` in scripts): `paint N`, `lod N|finest`, `night on|off`, `two-sided on|off`,
    /// `reflections on|off`, `map own|COURSE`, `fade X`, `braking on|off`, `light-row off|COURSE[:K]`,
    /// `light default|studio|COURSE`, `lit title|lit|unlit`, `paint-terms on|off`, `tread record|black`,
    /// `background default|magenta|R,G,B` (0..255 each).
    pub fn set(&mut self, name: &str, value: &str) -> Res<()> {
        let on = || match value {
            "on" | "true" | "1" => Ok(true),
            "off" | "false" | "0" => Ok(false),
            v => Err(format!("{name}: {v}: on or off")),
        };
        let num = |v: &str| v.parse::<f32>().map_err(|e| format!("{name}: {v}: {e}"));
        match name {
            "paint" => self.paint = num(value)? as u32,
            "lod" => {
                self.lod = if value == "finest" {
                    None
                } else {
                    Some(num(value)? as u8)
                }
            }
            "night" => self.night = on()?,
            "two-sided" => self.two_sided = on()?,
            "reflections" => self.reflections = on()?,
            "map" => {
                self.map = if value == "own" {
                    MapChoice::Own
                } else {
                    MapChoice::Course(value.into())
                }
            }
            "fade" => self.fade = num(value)?,
            "braking" => self.braking = on()?,
            "light-row" => {
                self.light_row = if value == "off" {
                    None
                } else {
                    let (c, k) = value.split_once(':').unwrap_or((value, "0"));
                    Some((c.into(), num(k)? as usize))
                }
            }
            "light" => {
                self.light = match value {
                    "default" => LightChoice::Default,
                    "studio" => LightChoice::Studio,
                    c => LightChoice::Course(c.into()),
                }
            }
            "lit" => {
                self.lit = match value {
                    "title" => LitChoice::Title,
                    "lit" => LitChoice::Lit,
                    "unlit" => LitChoice::Unlit,
                    v => return Err(format!("lit: {v}: title, lit or unlit")),
                }
            }
            "paint-terms" => self.paint_terms = on()?,
            "tread" => {
                self.tread_black = match value {
                    "record" => false,
                    "black" => true,
                    v => return Err(format!("tread: {v}: record or black")),
                }
            }
            "background" => self.background = parse_background(value)?,
            n => return Err(format!("no setting {n}")),
        }
        Ok(())
    }
}

/// A background from text: `default` (None), `magenta`, or `R,G,B` (0..255 each).
pub fn parse_background(v: &str) -> Res<Option<[f32; 3]>> {
    match v {
        "default" => Ok(None),
        "magenta" => Ok(Some([1.0, 0.0, 1.0])),
        _ => {
            let c: Vec<&str> = v.split(',').map(str::trim).collect();
            if c.len() != 3 {
                return Err(format!("background: {v}: default, magenta or R,G,B"));
            }
            let mut out = [0.0; 3];
            for (k, t) in c.iter().enumerate() {
                let n: u8 = t.parse().map_err(|e| format!("background: {v}: {e}"))?;
                out[k] = f32::from(n) / 255.0;
            }
            Ok(Some(out))
        }
    }
}

/// A background as `R,G,B` (0..255).
fn background_text(b: [f32; 3]) -> String {
    let c = b.map(|x| (x * 255.0).round() as u8);
    format!("{},{},{}", c[0], c[1], c[2])
}

/// The menus' studio light (toward, color, ambient in the camera's frame).
pub fn studio(title: Option<Title>) -> StudioLight {
    StudioLight {
        toward: [0.35, 0.6, 0.7],
        color: [0.7; 3],
        ambient: [0.45; 3],
        exposure: if title == Some(Title::Gt4) { 2.0 } else { 1.0 },
    }
}

/// A car ready to show: its drawable, its decorators, the decorators' problems, the spec rows.
pub struct ShownCar {
    pub id: String,
    pub car: DrawableCar,
    decorators: Vec<Box<dyn Decorator>>,
    /// Finish settings that could not be applied (a course without a map, a row), as text.
    pub problems: Vec<String>,
    /// The record's non-drawing fields as rows.
    pub rows: Vec<Row>,
    /// The background (None: the scene's own clear).
    pub background: Option<[f32; 3]>,
}

/// The `Car` record's fields that are drawing data, left out of the spec panel (the adapter reads them).
const DRAWING_FIELDS: [&str; 2] = ["visual", "paint_lighting"];

/// The spec rows of a car record: every field but the drawing ones, through the record's typed tree.
pub fn spec_rows(car: &Car) -> Vec<Row> {
    match car.tree() {
        Node::Fields(fs) => {
            let kept: Vec<_> = fs
                .into_iter()
                .filter(|f| !DRAWING_FIELDS.contains(&f.name.as_str()))
                .collect();
            rows("", &crate::tree::node(&Node::Fields(kept)))
        }
        other => rows("", &crate::tree::node(&other)),
    }
}

/// Reads car `id`'s record through the typed read path.
pub fn read_car(o: &Ovol, id: &str) -> Res<Car> {
    let key = Key {
        id: id.to_string(),
        kind: Kind::Car.tag(),
        sub: 0,
    };
    match o.read_record::<Car>(&key) {
        None => Err(format!("{id}: no car record")),
        Some(Err(e)) => Err(format!("{id}: {e}")),
        Some(Ok(c)) => Ok(c),
    }
}

impl ShownCar {
    /// Loads car `id` from `o` with `finish` (renderer resources made here stay until the next clear). Courses the
    /// finish names are looked up in `course_root` (the OVol holding them; None: in `o`).
    pub fn load<'a>(
        r: &mut dyn Renderer,
        o: &'a Ovol,
        id: &str,
        finish: &Finish,
        course_root: impl Fn(&str) -> Option<&'a Ovol>,
    ) -> Res<ShownCar> {
        let record = read_car(o, id)?;
        let rows = spec_rows(&record);
        let mut car = draw::load_car(r, o, id, &finish.options()).map_err(|e| format!("{id}: {e}"))?;
        let mut decorators: Vec<Box<dyn Decorator>> = Vec::new();
        let mut problems = Vec::new();
        let co = |c: &str| course_root(c).unwrap_or(o);
        match &finish.light {
            LightChoice::Default => {}
            LightChoice::Studio => decorators.push(Box::new(studio(car.base.title))),
            LightChoice::Course(c) => match CourseLight::from_course(co(c), c) {
                Ok(l) => decorators.push(Box::new(l)),
                Err(e) => problems.push(format!("light from {c}: {e}")),
            },
        }
        // the one shared coat (COAT) on the studio probe, the same for every title's car (no GT2 sphere map, no GT3 /
        // GT4 specular); the map choice is not read (a course's probe needs the course loaded)
        if finish.reflections {
            match draw::studio_env(r) {
                Ok(env) => {
                    let skip = draw::coat_mask(&car);
                    let strength = engine_render::probe::COAT_STRENGTH * finish.fade.clamp(0.0, 1.0);
                    draw::put_coat(&mut car.base, &skip, strength);
                    decorators.push(Box::new(CarCoat { env }));
                }
                Err(e) => problems.push(format!("coat: {e}")),
            }
        }
        if finish.braking {
            decorators.push(Box::new(CarBraking));
        }
        if let Some((c, k)) = &finish.light_row {
            match CarLightRow::from_course(co(c), c, *k) {
                Ok(x) => decorators.push(Box::new(x)),
                Err(e) => problems.push(format!("light row: {e}")),
            }
        }
        Ok(ShownCar {
            id: id.to_string(),
            car,
            decorators,
            problems,
            rows,
            background: finish.background,
        })
    }

    /// The frame seen by `camera`.
    pub fn scene(&self, camera: Camera) -> Scene {
        let d: Vec<&dyn Decorator> = self.decorators.iter().map(|b| b.as_ref()).collect();
        let mut s = Scene::decorated(&self.car.base, camera, &d);
        if let Some([r, g, b]) = self.background {
            s.clear = [r, g, b, 1.0];
        }
        s
    }

    /// Renders into `target`.
    pub fn render(&self, r: &mut dyn Renderer, target: TargetId, camera: Camera) -> Res<()> {
        let s = self.scene(camera);
        r.render(target, &s.frame()).map_err(|e| e.to_string())
    }

    /// The decorators' names, in order.
    pub fn decorator_names(&self) -> Vec<String> {
        self.decorators.iter().map(|d| d.name().to_string()).collect()
    }
}

#[cfg(test)]
mod tests;
