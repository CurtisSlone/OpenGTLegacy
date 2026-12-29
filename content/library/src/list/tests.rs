use super::*;

fn item(id: &str, title: &str, group: &str, label: &str) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        group: group.into(),
        label: label.into(),
        detail: String::new(),
        marked: false,
    }
}

fn lib() -> Library {
    Library::new(vec![
        item("gt1-car-001", "gt1", "Mazda", "RX-7"),
        item("gt2-a222n", "gt2", "Nissan", "Skyline GT-R"),
        item("gt2-nr33r", "gt2", "Nissan", "Skyline R33"),
        item("gt3-am0006", "gt3", "Aston Martin", "Vanquish"),
        item("gt4-niss0007", "gt4", "Nissan", "Skyline GT-R V-spec"),
    ])
}

#[test]
fn filters_combine() {
    let mut l = lib();
    assert_eq!(l.shown().len(), 5);
    assert_eq!(l.groups(), ["Aston Martin", "Mazda", "Nissan"]);
    l.search = "skyline".into();
    l.refilter();
    assert_eq!(l.shown(), [1, 2, 4]);
    l.titles.insert("gt4".into(), false);
    l.refilter();
    assert_eq!(l.shown(), [1, 2]);
    // words must all match, in any field, any case
    l.search = "nissan R33".into();
    l.refilter();
    assert_eq!(l.shown(), [2]);
    l.search.clear();
    l.group = Some("Mazda".into());
    l.refilter();
    assert_eq!(l.shown(), [0]);
}

#[test]
fn marked_items_hide_and_show() {
    let mut items = lib().items().to_vec();
    items[3].marked = true;
    let mut l = Library::new(items).with_marked_name("not in game");
    assert!(l.show_marked);
    assert_eq!(l.shown().len(), 5);
    l.show_marked = false;
    l.refilter();
    assert_eq!(l.shown(), [0, 1, 2, 4]);
    assert_eq!(l.marked_name, "not in game");
}

#[test]
fn next_and_previous_wrap_through_what_is_shown() {
    let mut l = lib();
    assert!(l.step(1));
    assert_eq!(l.selected(), Some(0));
    l.step(-1);
    assert_eq!(l.selected(), Some(4));
    l.step(1);
    assert_eq!(l.selected(), Some(0));
    // the selection hidden by a filter: the next step starts from the first shown
    l.titles.insert("gt1".into(), false);
    l.refilter();
    l.step(1);
    assert_eq!(l.selected(), Some(1));
    l.step(3);
    assert_eq!(l.selected(), Some(4));
    l.step(1);
    assert_eq!(l.selected(), Some(1), "four shown: the fourth step wraps around");
    assert!(l.select_id("gt3-am0006"));
    assert_eq!(l.selected_item().map(|i| i.label.as_str()), Some("Vanquish"));
    assert!(!l.select_id("gt3-am0006"));
    let mut empty = Library::new(Vec::new());
    assert!(!empty.step(1));
    assert_eq!(empty.group_word(), "group");
    assert_eq!(lib().with_group_name("maker").group_word(), "maker");
}
