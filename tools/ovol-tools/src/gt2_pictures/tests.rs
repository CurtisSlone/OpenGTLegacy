use super::*;

#[test]
fn names_and_fields() {
    assert_eq!(file_name("carlogo/a-b.tim#0"), "carlogo_a-b.tim#0.png");
    assert_eq!(file_name(".crstims.tsd.gz#3"), "_crstims.tsd.gz#3.png");
    assert_eq!(csv("a, b"), "\"a, b\"");
    assert_eq!(csv("say \"x\""), "\"say \"\"x\"\"\"");
    assert_eq!(csv("plain"), "plain");
}
