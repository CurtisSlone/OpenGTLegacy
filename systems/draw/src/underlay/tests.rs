use super::*;
use ovol::models::records::material::Ps1Sort;

fn behind_road(bias: f32) -> Material {
    let sort = Ps1Sort { back: None, rule: SortRule::Corners, bias, front_ccw: true, cull: true, back_far: false };
    Material { ps1_sort: Some(sort), ..crate::layer::tests::material() }
}

/// The road is flat at 2 m over x, z 0..100: a face over x 20..40, z 20..40, `over` the road, and one beside the road at the same height.
fn piece(over: f32) -> Mesh {
    let y = 2.0 + over;
    let sq = |x: f32| [[x, y, 20.0], [x, y, 40.0], [x + 20.0, y, 20.0]];
    Mesh {
        name: "piece".into(),
        positions: Positions::F32([sq(20.0), sq(200.0)].concat()),
        normals: None,
        uvs: None,
        colors: None,
        extra: Vec::new(),
        indices: Indices::U16((0..6).collect()),
        ranges: vec![DrawRange { first: 0, count: 6, material: 0, band: 0 }],
    }
}

fn placed(turn: [[f32; 3]; 3]) -> Instance {
    Instance {
        name: "object 7.5".into(),
        mesh: 0,
        origin: [0.0; 3],
        linear: turn,
        variant: 0,
        tint: [1.0; 4],
        flags: 0,
        layer: 0,
        placement: Placement::World,
        lod: None,
        extras: String::new(),
    }
}

const STRAIGHT: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[test]
fn a_piece_over_the_road_goes_under_it() {
    let road = Road::new(&crate::guide::tests::physics());
    let mats = [behind_road(12.0)];
    let got = lay_under(&road, &mats, &piece(0.5), &placed(STRAIGHT)).unwrap();
    let p = crate::convert::conv::positions(&got.positions);
    assert!(p.len() > 50 && p.len() < 1000, "{}", p.len());
    for p in p {
        let want = if p[0] <= 40.0 { 2.0 - UNDER_M } else { 2.5 };
        assert!((p[1] - want).abs() < 1e-4, "{p:?}");
    }
    assert!(got.ranges[0].count as usize == indices(&got.indices).len());
    // not one that meets it, stands well over it, or that the title sorts as any other face
    for over in [0.0, -0.2, 3.5] {
        assert!(lay_under(&road, &mats, &piece(over), &placed(STRAIGHT)).is_none(), "{over}");
    }
    assert!(lay_under(&road, &[behind_road(2.0)], &piece(0.5), &placed(STRAIGHT)).is_none());
    assert!(!any(&[behind_road(2.0)]) && any(&mats));
}

#[test]
fn down_is_the_worlds() {
    // twice the size
    let m = STRAIGHT.map(|c| c.map(|v| v * 2.0));
    assert_eq!(one_meter_down(&m), Some([0.0, -0.5, 0.0]));
    // y on its side: the model's x is the world's up
    let m = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    assert_eq!(one_meter_down(&m), Some([-1.0, 0.0, 0.0]));
    assert_eq!(one_meter_down(&[[0.0; 3]; 3]), None);
}

/// Every installed GT1 and GT2 course: after [`lay_under`] no such face is over the road it was over. Run with
/// `--ignored --nocapture`; `GTL_OVOL_ROOT`: the folder with the installs (default `~/.cache/gt-legacy/ovol`).
#[test]
#[ignore = "needs the installed OVol roots (GTL_OVOL_ROOT)"]
fn no_course_has_ground_over_its_road() {
    use ovol::io::Ovol;
    use ovol::models::container::{key::Key, kind::Kind};
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};
    use ovol::models::records::course::{Cell, Course};
    use ovol::models::records::model::SHARED;
    let home = || std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let root = std::env::var_os("GTL_OVOL_ROOT").map_or_else(home, Into::into);
    let key = |id: &str, kind: Kind, sub| Key { id: id.to_string(), kind: kind.tag(), sub };
    let mut left = 0;
    for title in ["gt1", "gt2"] {
        let o = Ovol::open(&root.join(title)).unwrap_or_else(|e| panic!("{title}: {e}"));
        let catalogs = o.read_each::<Catalog>(&key(CATALOG_ID, Kind::Catalog, 0));
        let ids: Vec<String> = catalogs.into_iter().flat_map(|(_, c)| c.unwrap().courses).map(|c| c.id).collect();
        for id in &ids {
            let Some(head) = o.read_record::<Course>(&key(id, Kind::Course, 0)) else { continue };
            let head = head.unwrap();
            let Some(physics) = o.read_record::<Physics>(&key(id, Kind::Physics, 0)) else { continue };
            let road = Road::new(&physics.unwrap());
            let (mut pieces, mut corners, mut most) = (0, 0, 0.0f32);
            let mut one = |own: &[Mesh], i: &Instance| {
                let k = (i.mesh & !SHARED) as usize;
                let Some(m) = (if i.mesh & SHARED != 0 { head.shared.get(k) } else { own.get(k) }) else { return };
                let Some(low) = lay_under(&road, &head.materials, m, i) else { return };
                // (the cut piece keeps the record's corners first)
                let a = crate::convert::conv::positions(&m.positions);
                let b = crate::convert::conv::positions(&low.positions);
                let far = |(p, q): (&[f32; 3], &[f32; 3])| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>().sqrt();
                most = a.iter().zip(&b).map(far).fold(most, f32::max);
                corners += b.len();
                pieces += 1;
                left += usize::from(lay_under(&road, &head.materials, &low, i).is_some());
            };
            for g in &head.resident {
                g.instances.iter().for_each(|i| one(&g.meshes, i));
            }
            for c in 0..head.cells.len() as u32 {
                let Some(cell) = o.read_record::<Cell>(&key(id, Kind::Cell, c)) else { continue };
                let cell = cell.unwrap();
                cell.instances.iter().for_each(|i| one(&cell.meshes, i));
            }
            if pieces > 0 {
                println!("{id}: {pieces} pieces laid under the road, {corners} corners, at most {most:.2} m down");
            }
        }
    }
    assert_eq!(left, 0, "pieces still over the road");
}
