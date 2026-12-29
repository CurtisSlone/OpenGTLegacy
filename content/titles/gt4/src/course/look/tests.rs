use super::*;

fn put32(b: &mut Vec<u8>, at: usize, v: u32) {
    if b.len() < at + 4 {
        b.resize(at + 4, 0);
    }
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn putf(b: &mut Vec<u8>, at: usize, v: f32) {
    put32(b, at, v.to_bits());
}

#[test]
fn a_grid_reads_its_cells_points_and_lists() {
    // 2 x 1 cells at 0x40; cell 0: points 0x60, 0x70; cell 1: point 0x70; lists at 0x80 (2: 5, 6), 0x88 (1: 9)
    let mut b = b"Vls0".to_vec();
    b.resize(0x90, 0);
    b[0x10..0x12].copy_from_slice(&2u16.to_le_bytes());
    b[0x12..0x14].copy_from_slice(&1u16.to_le_bytes());
    put32(&mut b, 0x14, 0x40);
    putf(&mut b, 0x18, -10.0);
    putf(&mut b, 0x1C, 5.0);
    putf(&mut b, 0x20, 100.0);
    putf(&mut b, 0x24, 50.0);
    putf(&mut b, 0x28, 0.01);
    putf(&mut b, 0x2C, 0.02);
    put32(&mut b, 0x40, 0x48);
    put32(&mut b, 0x44, 0x54);
    put32(&mut b, 0x48, 0x60);
    put32(&mut b, 0x4C, 0x70);
    put32(&mut b, 0x50, 0);
    put32(&mut b, 0x54, 0x70);
    put32(&mut b, 0x58, 0);
    put32(&mut b, 0x60, 0x80);
    putf(&mut b, 0x64, 1.0);
    putf(&mut b, 0x68, 2.0);
    putf(&mut b, 0x6C, 3.0);
    put32(&mut b, 0x70, 0x88);
    putf(&mut b, 0x74, 4.0);
    b[0x80..0x82].copy_from_slice(&2u16.to_le_bytes());
    b[0x82..0x84].copy_from_slice(&5u16.to_le_bytes());
    b[0x84..0x86].copy_from_slice(&6u16.to_le_bytes());
    b[0x88..0x8A].copy_from_slice(&1u16.to_le_bytes());
    b[0x8A..0x8C].copy_from_slice(&9u16.to_le_bytes());
    let g = vis_grid(&b).unwrap().unwrap();
    assert_eq!(g.cells_xz, [2, 1]);
    assert_eq!(
        (g.origin, g.extent, g.inverse),
        ([-10.0, 5.0], [100.0, 50.0], [0.01, 0.02])
    );
    assert_eq!(g.cells, vec![vec![0, 1], vec![1]]);
    assert_eq!(g.points, vec![(0, [1.0, 2.0, 3.0]), (1, [4.0, 0.0, 0.0])]);
    assert_eq!(g.lists, vec![vec![5, 6], vec![9]]);
    assert_eq!(vis_grid(b"MDLS").unwrap(), None);
    // a cell offset past the block is an error, not a panic
    put32(&mut b, 0x44, 0x1000);
    assert!(vis_grid(&b).is_err());
}

#[test]
fn glows_need_the_env_flag_and_read_the_kinds() {
    // one list (model 1 of 2): one lamp of kind 3
    let mut g = b"GTFX".to_vec();
    put32(&mut g, 0x10, 1);
    put32(&mut g, 0x14, 0x20);
    put32(&mut g, 0x20, 2);
    put32(&mut g, 0x24, 0);
    put32(&mut g, 0x28, 0x30);
    put32(&mut g, 0x30, 1);
    put32(&mut g, 0x34, 3);
    putf(&mut g, 0x38, 7.0);
    putf(&mut g, 0x44, 1.0);
    putf(&mut g, 0x50, 0.5);
    let mut env = b"Env0".to_vec();
    env.resize(0xC60 + 0x200, 0);
    putf(&mut env, 0xC60 + 0x40 * 3, 0.25);
    putf(&mut env, 0xC60 + 0x40 * 3 + 0x2C, 300.0);
    assert_eq!(glows(&g, &env).unwrap(), (Vec::new(), Vec::new()));
    put32(&mut env, 0x10, ENV_GLOWS);
    let (lamps, kinds) = glows(&g, &env).unwrap();
    assert_eq!(
        lamps,
        vec![Glow {
            kind: 3,
            model: 1,
            at: [7.0, 0.0, 0.0],
            facing: [1.0, 0.0, 0.0],
            phase: 0.5,
        }]
    );
    assert_eq!(kinds.len(), 8);
    assert_eq!((kinds[3].color[0], kinds[3].max_m), (0.25, 300.0));
}
