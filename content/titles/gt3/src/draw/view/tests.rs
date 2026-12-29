use super::super::files::{Data, Packet, Unpack};
use super::*;

#[test]
fn a_texture_repeats_per_axis_as_its_clamp_register_says() {
    assert_eq!(clamp_wrap(0), [Wrap::Repeat; 2]);
    assert_eq!(clamp_wrap(1 | 1 << 2), [Wrap::Clamp; 2]);
    assert_eq!(clamp_wrap(2 | 3 << 2), [Wrap::Clamp, Wrap::Repeat]);
    assert_eq!(clamp_wrap(1 << 2 | 0x3FF << 4), [Wrap::Repeat, Wrap::Clamp]);
}

/// One triangle: three positions, one strip, the vertex colors `c` and, when `abe`, a GIF PRIM with ABE set.
fn packet(c: [u8; 4], abe: bool, tex: u16) -> Packet {
    let prim: u32 = if abe { 0x4C } else { 0x0C };
    Packet {
        tex,
        unpacks: vec![
            Unpack {
                imm: 0,
                cmd: 0x68,
                num: 3,
                data: Data::W32(
                    [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
                        .map(f32::to_bits)
                        .to_vec(),
                ),
            },
            Unpack {
                imm: 64,
                cmd: 0x62,
                num: 2,
                data: Data::W8(vec![1, 3]),
            },
            Unpack {
                imm: 128,
                cmd: 0x6E,
                num: 3,
                data: Data::W8([c, c, c].concat()),
            },
            Unpack {
                imm: 192,
                cmd: 0x6C,
                num: 1,
                data: Data::W32(vec![0, (1 << 14) | (prim << 15), 0, 0]),
            },
        ],
    }
}

fn mesh(ps: Vec<Packet>) -> Mesh {
    Mesh {
        flags: 0x105,
        packets: ps,
    }
}

#[test]
fn the_black_see_through_node_1_mesh_is_the_light_shadow() {
    // untextured, or a texture under the black (9 cars), alpha up to 0x80 (pd0012)
    assert!(is_light_shadow_mesh(&mesh(vec![packet([0, 0, 0, 0x4D], true, 0)])));
    assert!(is_light_shadow_mesh(&mesh(vec![packet([0, 0, 0, 0x2E], true, 0x23)])));
    assert!(is_light_shadow_mesh(&mesh(vec![
        packet([0, 0, 0, 0], true, 0),
        packet([0, 0, 0, 0x80], true, 0)
    ])));
    // not black, not blended, alpha over 1.0, or no triangle: not the light shadow
    assert!(!is_light_shadow_mesh(&mesh(vec![packet([0x10, 0, 0, 0x4D], true, 0)])));
    assert!(!is_light_shadow_mesh(&mesh(vec![packet([0, 0, 0, 0x40], false, 0)])));
    assert!(!is_light_shadow_mesh(&mesh(vec![packet([0, 0, 0, 0x81], true, 0)])));
    assert!(!is_light_shadow_mesh(&mesh(vec![
        packet([0, 0, 0, 0x4D], true, 0),
        packet([0x80, 0x80, 0x80, 0x80], false, 1)
    ])));
    assert!(!is_light_shadow_mesh(&mesh(Vec::new())));
}
