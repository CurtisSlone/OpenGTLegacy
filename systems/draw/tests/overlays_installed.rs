//! Every course of the installed titles: its guide (the Physics record in meters) and every overlay layer built,
//! with no GPU (a renderer that keeps the meshes). Checks each overlay mesh's indices and that every course with a
//! grid has a pole, and prints per title how many courses each layer draws something for (run with `--ignored`;
//! reads the installs only).
//!
//! Installs: `GT1_INSTALLED` .. `GT4_INSTALLED` (defaults: the menu-art installs under `~/.cache/gt-legacy/`); a
//! title whose folder is missing is skipped.

use std::collections::BTreeMap;
use std::path::PathBuf;

use engine_render::{
    DeviceInfo, Frame, Image, MaterialDesc, MaterialId, MeshData, MeshId, Overlay, RenderError, Renderer, TargetId,
    TextureId,
};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use draw::{CourseGuide, CourseLayer, CourseOverlay};

#[derive(Default)]
struct Keep {
    meshes: Vec<MeshData>,
}

impl Renderer for Keep {
    fn info(&self) -> DeviceInfo {
        DeviceInfo {
            name: "keep".into(),
            backend: "none".into(),
            software: true,
            driver: String::new(),
        }
    }
    fn create_texture(&mut self, _: &Image, _: bool) -> Result<TextureId, RenderError> {
        Ok(TextureId::from_raw(0))
    }
    fn create_material(&mut self, _: &MaterialDesc) -> Result<MaterialId, RenderError> {
        Ok(MaterialId::from_raw(0))
    }
    fn create_mesh(&mut self, m: &MeshData) -> Result<MeshId, RenderError> {
        if m.indices.iter().any(|&i| i as usize >= m.vertices.len()) || !m.indices.len().is_multiple_of(3) {
            return Err(RenderError::Invalid("overlay mesh: an index past the vertices".into()));
        }
        if m.vertices.iter().any(|v| v.position.iter().any(|c| !c.is_finite())) {
            return Err(RenderError::Invalid("overlay mesh: a position not finite".into()));
        }
        self.meshes.push(m.clone());
        Ok(MeshId::from_raw(self.meshes.len() as u32 - 1))
    }
    fn clear_resources(&mut self) {
        self.meshes.clear();
    }
    fn create_target(&mut self, _: u32, _: u32) -> Result<TargetId, RenderError> {
        Ok(TargetId::from_raw(0))
    }
    fn render(&mut self, _: TargetId, _: &Frame<'_>) -> Result<(), RenderError> {
        Ok(())
    }
    fn render_overlay(&mut self, _: TargetId, _: &Overlay<'_>) -> Result<(), RenderError> {
        Ok(())
    }
    fn read_rgba(&mut self, _: TargetId) -> Result<Vec<u8>, RenderError> {
        Ok(Vec::new())
    }
    fn target_texture(&mut self, _: TargetId) -> Result<TextureId, RenderError> {
        Ok(TextureId::from_raw(0))
    }
}

fn root(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".cache/gt-legacy")
            .join(default)
    })
}

#[test]
#[ignore = "needs the installs"]
fn every_installed_course_builds_its_overlays() {
    let titles = [
        ("gt1", root("GT1_INSTALLED", "ovol/gt1")),
        ("gt2", root("GT2_INSTALLED", "ovol/gt2")),
        ("gt3", root("GT3_INSTALLED", "ovol/gt3")),
        ("gt4", root("GT4_INSTALLED", "ovol/gt4")),
    ];
    let key = Key {
        id: CATALOG_ID.into(),
        kind: Kind::Catalog.tag(),
        sub: 0,
    };
    let mut failures = Vec::new();
    for (t, path) in titles {
        if !path.is_dir() {
            eprintln!("{t}: {} missing, skipped", path.display());
            continue;
        }
        let o = Ovol::open(&path).expect("open");
        let mut drawn: BTreeMap<&str, usize> = BTreeMap::new();
        let mut courses = 0;
        let mut unplaced = 0;
        let mut moved = 0;
        for (_, cat) in o.read_each::<Catalog>(&key) {
            for line in cat.expect("catalog").courses {
                courses += 1;
                let g = match CourseGuide::from_course(&o, &line.id) {
                    Ok(g) => g,
                    Err(e) => {
                        failures.push(format!("{}: guide: {e}", line.id));
                        continue;
                    }
                };
                unplaced += g.unplaced;
                // the pole's stored height against the road it was put on (counted, not failed: the stored y is
                // not the car's on many courses)
                if let Some(p) = g.grid.first() {
                    if (p.position[1] - p.record_y).abs() > 1.5 {
                        moved += 1;
                    }
                    if g.height_at(p.position[0], p.position[2]).is_none() {
                        eprintln!("{}: no road under the pole at {:?}", line.id, p.position);
                    }
                }
                if g.grid.iter().any(|p| p.position.iter().any(|c| !c.is_finite())) {
                    failures.push(format!("{}: a grid place not finite", line.id));
                }
                let mut r = Keep::default();
                for l in CourseLayer::ALL {
                    match CourseOverlay::new(&mut r, &g, l) {
                        Ok(ov) if ov.draws() => *drawn.entry(l.name()).or_default() += 1,
                        Ok(_) => {}
                        Err(e) => failures.push(format!("{} {}: {e}", line.id, l.name())),
                    }
                }
            }
        }
        eprintln!(
            "{t}: {courses} courses; layers drawing something: {drawn:?}; sector lines not placed: {unplaced}; poles more than 1.5 m off their stored height: {moved}"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
