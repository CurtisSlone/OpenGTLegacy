use super::*;

#[test]
fn a_model_number_reads_from_the_extras() {
    assert_eq!(model_of("{\"gt4_model\":12,\"scene_kind\":\"road\"}"), Some(12));
    assert_eq!(model_of("{\"gt4_model\":7}"), Some(7));
    assert_eq!(model_of("{\"gt3_node\":7}"), None);
    assert_eq!(model_of(""), None);
}

#[test]
fn the_list_is_the_nearest_point_of_the_cell_under_the_eye() {
    let g = VisGrid {
        cells_xz: [2, 1],
        origin: [0.0, 0.0],
        extent: [20.0, 10.0],
        inverse: [1.0 / 20.0, 1.0 / 10.0],
        cells: vec![vec![0, 1], vec![2]],
        points: vec![(0, [1.0, 0.0, 1.0]), (1, [9.0, 0.0, 9.0]), (2, [15.0, 0.0, 5.0])],
        lists: vec![vec![1], vec![2], vec![3]],
    };
    let v = CourseLists {
        visibility: Some(g),
        ..CourseLists::default()
    };
    assert_eq!(v.list([2.0, 0.0, 2.0]), Some(&[1u16][..]));
    assert_eq!(v.list([8.0, 0.0, 8.0]), Some(&[2u16][..]));
    // past the grid: clamped to the last cell
    assert_eq!(v.list([99.0, 0.0, -5.0]), Some(&[3u16][..]));
    // items drawing models 1, 2 and none: from the first point, model 2's item hidden, the others kept
    let v = CourseLists {
        models: vec![Some(1), Some(2), None],
        ..v
    };
    let mut view = ItemsView::default();
    v.hide([2.0, 0.0, 2.0], &mut view, 3);
    assert_eq!(view.doors, vec![1.0, 0.0, 1.0]);
}
