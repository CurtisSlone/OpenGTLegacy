use super::*;

struct Log(Vec<String>);
impl Observer<u32> for Log {
    fn observe(&mut self, e: &u32) {
        self.0.push(format!("{e}"));
    }
}

#[test]
fn observers_see_every_event_in_order_once() {
    let mut q = Events::new();
    q.push(1u32);
    q.push(2);
    let (mut a, mut b) = (Log(Vec::new()), Log(Vec::new()));
    q.notify(&mut [&mut a, &mut b]);
    assert_eq!(a.0, ["1", "2"]);
    assert_eq!(b.0, ["1", "2"]);
    assert!(q.is_empty());
}
