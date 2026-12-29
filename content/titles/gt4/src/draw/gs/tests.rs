use super::Gs;

/// Every format's page arrangement is a permutation of the page's 8 KB.
#[test]
fn pages_are_permutations() {
    let mut seen = vec![false; 8192 * 2];
    for y in 0..32 {
        for x in 0..64 {
            let a = Gs::a32(0, 1, x, y);
            assert!(!seen[a]);
            seen[a] = true;
        }
    }
    let mut seen = vec![false; 8192];
    for y in 0..64 {
        for x in 0..128 {
            let a = Gs::a8(0, 2, x, y);
            assert!(!seen[a]);
            seen[a] = true;
        }
    }
    let mut seen = vec![false; 16384];
    for y in 0..128 {
        for x in 0..128 {
            let a = Gs::a4(0, 2, x, y);
            assert!(!seen[a]);
            seen[a] = true;
        }
    }
}

/// A 4-bit CLUT: CSA k's 16 colors are an 8 x 2 strip at (8 (k & 1), 2 (k >> 1)).
#[test]
fn csm1_clut_strips() {
    let mut g = Gs::default();
    let px: Vec<u8> = (0..16 * 16).flat_map(|i: u32| i.to_le_bytes()).collect();
    g.write32(0, 1, 16, 16, &px);
    for k in 0..16u32 {
        for c in 0..16u32 {
            let v = u32::from_le_bytes(g.clut(0, 0, k * 16 + c));
            let (x, y) = ((c & 7) + 8 * (k & 1), (c >> 3) + 2 * (k >> 1));
            assert_eq!(v, y * 16 + x);
        }
    }
}
