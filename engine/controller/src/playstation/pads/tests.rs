use super::*;

/// A controller the test holds.
#[derive(Default)]
struct Toy {
    /// The report it sends every millisecond (empty: none).
    report: Vec<u8>,
    wrote: Vec<Vec<u8>>,
    pairing: Vec<u8>,
    gone: bool,
    deaf: bool,
    opened: u32,
}
type Toys = Arc<Mutex<Vec<(Found, Arc<Mutex<Toy>>)>>>;

struct ToyWire(Arc<Mutex<Toy>>);

impl Wire for ToyWire {
    fn read(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize, String> {
        let t = lock(&self.0);
        if t.gone {
            return Err("unplugged".into());
        }
        let r = t.report.clone();
        drop(t);
        std::thread::sleep(if r.is_empty() { wait } else { Duration::from_millis(1) });
        buf[..r.len()].copy_from_slice(&r);
        Ok(r.len())
    }
    fn write(&mut self, report: &[u8]) -> Result<(), String> {
        let mut t = lock(&self.0);
        t.wrote.push(report.to_vec());
        if t.deaf { Err("not taken".into()) } else { Ok(()) }
    }
    fn feature(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let t = lock(&self.0);
        if !matches!(buf[0], 0x09 | 0x12) || t.pairing.is_empty() {
            return Err("no such report".into());
        }
        buf[..t.pairing.len()].copy_from_slice(&t.pairing);
        Ok(t.pairing.len())
    }
}

struct ToyHub(Toys);

impl Hub for ToyHub {
    fn list(&mut self) -> Result<Vec<Found>, String> {
        Ok(lock(&self.0).iter().filter(|t| !lock(&t.1).gone).map(|t| t.0.clone()).collect())
    }
    fn open(&mut self, f: &Found) -> Result<Box<dyn Wire>, String> {
        let t = lock(&self.0).iter().find(|t| t.0 == *f).map(|t| t.1.clone()).ok_or("gone")?;
        lock(&t).opened += 1;
        Ok(Box::new(ToyWire(t)))
    }
}

fn found(path: &str, link: Option<Link>, serial: &str) -> Found {
    Found {
        path: path.into(),
        name: "Wireless Controller".into(),
        vendor: report::SONY,
        product: 0x0CE6,
        model: Model::DualSense,
        link,
        serial: serial.into(),
    }
}

/// A DualSense's report by cable with the button byte `b` (0x28: Cross).
fn usb(b: u8) -> Vec<u8> {
    let mut r = vec![0; 64];
    r[..9].copy_from_slice(&[1, 128, 128, 128, 128, 0, 0, 0, b]);
    r
}

fn start(toys: &Toys) -> PlayStation {
    let t = toys.clone();
    PlayStation::start(move || Ok(Box::new(ToyHub(t)) as Box<dyn Hub>), |_| {}).unwrap()
}

fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn toy(report: Vec<u8>) -> Arc<Mutex<Toy>> {
    Arc::new(Mutex::new(Toy { report, ..Default::default() }))
}

#[test]
fn a_controller_is_read_shaken_and_left_at_rest() {
    let t = toy(usb(0x28));
    let p = start(&Arc::new(Mutex::new(vec![(found("a", Some(Link::Usb), ""), t.clone())])));
    until("read", || p.states().first().is_some_and(|s| s.1.a));
    let id = p.states()[0].0;
    lock(&t).report = usb(0x08);
    until("let go", || p.states().first().is_some_and(|s| !s.1.a));
    assert!(lock(&t).wrote.is_empty(), "nothing is written to one that is not to shake");
    p.shake(id, Motors { strong: 200, weak: 100 });
    until("shaken", || lock(&t).wrote.last().is_some_and(|r| r[3..5] == [50, 100]));
    // the end: it rests
    drop(p);
    assert!(lock(&t).wrote.last().is_some_and(|r| r[..5] == [2, 3, 0, 0, 0]));
}

#[test]
fn bad_reports_are_left_out_and_a_hopeless_one_is_closed() {
    let t = toy(usb(0x28));
    let p = start(&Arc::new(Mutex::new(vec![(found("a", Some(Link::Usb), ""), t.clone())])));
    until("read", || p.states().len() == 1);
    // cut short: the last good state stays until it is hopeless
    lock(&t).report = vec![1, 0, 0];
    until("closed", || p.states().is_empty());
    assert_eq!(lock(&t).opened, 1);
}

#[test]
fn one_that_goes_is_gone_and_comes_back() {
    let t = toy(usb(0x08));
    let p = start(&Arc::new(Mutex::new(vec![(found("a", None, ""), t.clone())])));
    until("read", || p.states().len() == 1);
    let id = p.states()[0].0;
    lock(&t).gone = true;
    until("gone", || p.states().is_empty());
    lock(&t).gone = false;
    until("back", || p.states().len() == 1);
    assert_ne!(p.states()[0].0, id);
    // silent: nothing it held stays held
    lock(&t).report.clear();
    until("quiet", || p.states().is_empty());
}

#[test]
fn the_same_one_by_cable_and_bluetooth_is_read_once() {
    let (usb_one, bt) = (toy(usb(0x08)), toy(usb(0x08)));
    lock(&usb_one).pairing = [&[9u8, 6, 5, 4, 3, 2, 1][..], &[0; 13]].concat();
    let toys: Toys = Arc::new(Mutex::new(vec![
        (found("bt", None, "010203040506"), bt.clone()),
        (found("usb", Some(Link::Usb), ""), usb_one.clone()),
    ]));
    let p = start(&toys);
    until("both met", || lock(&usb_one).opened == 1 && p.states().len() == 1);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(p.states().len(), 1);
    // the one that was read goes: the other takes over
    lock(&bt).gone = true;
    until("the other", || lock(&usb_one).opened == 2 && p.states().len() == 1);
}

#[test]
fn one_that_does_not_take_its_motors_is_opened_again() {
    let t = toy(usb(0x08));
    let p = start(&Arc::new(Mutex::new(vec![(found("a", Some(Link::Usb), ""), t.clone())])));
    until("read", || p.states().len() == 1);
    lock(&t).deaf = true;
    p.shake(p.states()[0].0, Motors { strong: 1, weak: 0 });
    until("again", || lock(&t).opened == 2);
    lock(&t).deaf = false;
    until("read again", || p.states().len() == 1);
}

#[test]
fn without_the_system_nothing_is_read() {
    let p = PlayStation::start(|| Err("no".into()), |_| {}).unwrap();
    until("over", || p.finder.as_ref().unwrap().is_finished());
    assert!(p.states().is_empty());
}
