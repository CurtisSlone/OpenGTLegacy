use super::*;

#[test]
fn tails_reach_zero() {
    for d in [Depth::Lin10, Depth::Log10, Depth::Log8] {
        let mut s = CellState::new(4, 4, 1, d);
        s.set(0, 3.0, 0.0);
        let mut steps = 0;
        // slow decay (a long tail at 120 Hz): 0.97 per update would stick without the rule
        while s.get(0) > 0.0 {
            let old = s.get(0);
            s.set(0, old * 0.97, old);
            steps += 1;
            assert!(steps < 100_000, "{d:?} stuck at {}", s.get(0));
        }
    }
}

#[test]
fn log8_is_close() {
    let mut s = CellState::new(1, 1, 1, Depth::Log8);
    for v in [0.01f32, 0.1, 0.5, 1.0, 4.0] {
        s.set(0, v, 0.0);
        assert!((s.get(0) - v).abs() / v < 0.02, "{v} -> {}", s.get(0));
    }
}
