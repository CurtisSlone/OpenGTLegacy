use super::{Mesh, Model, Node};

fn model(nodes: Vec<Vec<(u8, Vec<u8>)>>, meshes: usize) -> Model {
    Model {
        nodes: nodes.into_iter().map(|ops| Node { draws: Vec::new(), ops }).collect(),
        meshes: (0..meshes)
            .map(|_| Mesh {
                flags: 0,
                packets: Vec::new(),
            })
            .collect(),
        ..Model::default()
    }
}

#[test]
fn meshes_drawn_only_with_culling_on_are_back_culled() {
    // node 0: mesh 0 culled, then culling off for mesh 1 and back on; node 1 draws mesh 2 and 3 (op 0x35);
    // mesh 4 is never drawn
    let m = model(
        vec![
            vec![
                (0x04, vec![0]),
                (0x2E, vec![]),
                (0x04, vec![1]),
                (0x2D, vec![]),
                (0x00, vec![]),
            ],
            vec![(0x35, vec![2, 0, 2, 0])],
        ],
        5,
    );
    assert_eq!(m.back_culled(), vec![true, false, true, true, false]);
}

#[test]
fn a_state_left_off_by_one_node_keeps_the_next_nodes_draws_two_sided() {
    // the course line: node 0 turns culling off, node 1 draws (culled when each node starts afresh)
    let m = model(vec![vec![(0x2E, vec![])], vec![(0x04, vec![0])]], 1);
    assert_eq!(m.back_culled(), vec![false]);
}

#[test]
fn a_mirroring_scale_or_a_sub_part_call_keeps_both_sides() {
    let mut neg = Vec::new();
    for x in [-1.0f32, 1.0, 1.0] {
        neg.extend_from_slice(&x.to_le_bytes());
    }
    let m = model(
        vec![
            vec![
                (0x0C, vec![]),
                (0x12, neg),
                (0x04, vec![0]),
                (0x0D, vec![]),
                (0x04, vec![1]),
            ],
            vec![(0x02, vec![5]), (0x04, vec![2])],
        ],
        3,
    );
    assert_eq!(m.back_culled(), vec![false, true, false]);
}

#[test]
fn repeat_and_region_repeat_repeat() {
    assert!(super::repeats(0));
    assert!(!super::repeats(1));
    assert!(!super::repeats(2));
    assert!(super::repeats(3));
}
