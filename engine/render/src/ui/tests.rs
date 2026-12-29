use super::*;

#[test]
fn the_scissor_is_clamped_to_the_target() {
    let m = UiMesh {
        clip: [-5.0, 10.2, 700.0, 30.0],
        ..UiMesh::default()
    };
    assert_eq!(m.scissor(640, 480), Some([0, 10, 640, 20]));
    let empty = UiMesh {
        clip: [100.0, 100.0, 100.0, 200.0],
        ..UiMesh::default()
    };
    assert_eq!(empty.scissor(640, 480), None);
    let outside = UiMesh {
        clip: [700.0, 0.0, 800.0, 10.0],
        ..UiMesh::default()
    };
    assert_eq!(outside.scissor(640, 480), None);
}

#[test]
fn bad_indices_are_errors() {
    let v = UiVertex::default();
    let ok = UiMesh {
        vertices: vec![v; 3],
        indices: vec![0, 1, 2],
        ..UiMesh::default()
    };
    assert!(ok.check(0).is_ok());
    let past = UiMesh {
        vertices: vec![v; 3],
        indices: vec![0, 1, 3],
        ..UiMesh::default()
    };
    assert!(past.check(1).unwrap_err().contains("index 3"));
    let odd = UiMesh {
        vertices: vec![v; 3],
        indices: vec![0, 1],
        ..UiMesh::default()
    };
    assert!(odd.check(2).is_err());
}
