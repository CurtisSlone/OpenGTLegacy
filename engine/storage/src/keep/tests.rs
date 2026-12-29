use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
enum Doing {
    #[default]
    Driving,
    Sliding(f64),
    Turning(f64, u8),
}
keep_words!(Doing { Driving, Sliding(time: f64), Turning(time: f64, way: u8) });

/// A wrapper written as the number inside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Len(i32);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ms(u32);
keep_inside!(Len, Ms);

#[derive(Clone, Debug, Default, PartialEq)]
struct Wheel {
    wear: f32,
    at: [Len; 3],
}
keep!(Wheel { wear, at });

#[derive(Clone, Debug, Default, PartialEq)]
struct Car {
    speed: f64,
    gear: u8,
    laps: Vec<(i16, Option<Ms>)>,
    wheels: [Wheel; 2],
    doing: Doing,
    on: bool,
    big: (u64, i64),
    small: (i8, u16),
    count: usize,
    scratch: i32,
}
keep!(Car { speed = "velocity", gear, laps, wheels, doing, on, big, small, count; skip scratch });

fn car() -> Car {
    let w = |k: i32| Wheel { wear: 0.1 * k as f32, at: [Len(k), Len(-k), Len(i32::MIN)] };
    Car {
        speed: 87.31,
        gear: 4,
        laps: vec![(1, Some(Ms(91_113))), (2, None)],
        wheels: [w(1), w(2)],
        doing: Doing::Turning(0.25, 3),
        on: true,
        big: (u64::MAX, i64::MIN),
        small: (-7, 40_000),
        count: 12,
        scratch: 99,
    }
}

fn read<T: Keep>(b: &[u8], over: &mut T) -> Result<(Vec<String>, Vec<String>), Why> {
    let mut i = In::new(b)?;
    over.get(&mut i)?;
    i.end()?;
    Ok((i.lacks, i.unknown))
}

#[test]
fn all_comes_back_but_what_is_skipped() {
    for doing in [Doing::Driving, Doing::Sliding(1.5), Doing::Turning(0.25, 3)] {
        let c = Car { doing, ..car() };
        let mut back = Car { scratch: 5, ..Car::default() };
        assert_eq!(read(&written(&c), &mut back), Ok((vec![], vec![])));
        assert_eq!(back, Car { scratch: 5, ..c });
    }
}

#[test]
fn numbers_come_back_bit_for_bit() {
    let odd = f64::from_bits(0x7FF0_0000_0000_0001);
    for v in [0.0, -0.0, f64::NAN, -f64::NAN, odd, f64::INFINITY, f64::MIN_POSITIVE / 3.0, 0.1] {
        let mut back = 1.0f64;
        read(&written(&v), &mut back).unwrap();
        assert_eq!(v.to_bits(), back.to_bits());
        let (s, mut back) = (v as f32, 1.0f32);
        read(&written(&s), &mut back).unwrap();
        assert_eq!(s.to_bits(), back.to_bits());
    }
}

/// What another build's `Car` was.
#[derive(Default)]
struct Other {
    count: usize,
    fuel: Vec<Wheel>,
    velocity: f64,
    doing: Doing,
    gone: Option<(bool, f32)>,
}
keep!(Other { count, fuel, velocity, doing, gone });

#[test]
fn fields_are_found_by_name_in_any_order() {
    let was = Other {
        count: 3,
        fuel: vec![Wheel::default(); 2],
        velocity: 5.0,
        doing: Doing::Sliding(1.0),
        gone: Some((true, 1.0)),
    };
    let mut c = car();
    let (lacks, unknown) = read(&written(&was), &mut c).unwrap();
    assert_eq!(c, Car { count: 3, speed: 5.0, doing: Doing::Sliding(1.0), ..car() });
    assert_eq!((lacks.join(" "), unknown.join(" ")), ("gear laps wheels on big small".into(), "fuel gone".into()));
}

#[test]
fn another_kind_is_an_error_with_its_place() {
    #[derive(Default)]
    struct W {
        wear: f64,
    }
    keep!(W { wear });
    #[derive(Default)]
    struct C {
        wheels: [W; 2],
    }
    keep!(C { wheels });
    let e = read(&written(&C::default()), &mut car()).unwrap_err();
    assert_eq!(e, Why::Kind("wheels.wear".into()));
    // a list of another length, where there is one for each
    let mut two = [0u8; 2];
    assert!(matches!(read(&written(&vec![1u8, 2, 3]), &mut two), Err(Why::Kind(_))));
    // a word the reader does not have
    #[derive(Default)]
    enum Parked {
        #[default]
        Parked,
    }
    keep_words!(Parked { Parked });
    assert!(matches!(read(&written(&Parked::default()), &mut Doing::Driving), Err(Why::Kind(_))));
    let mut n = core::num::NonZeroU8::MIN;
    assert!(read(&written(&0u8), &mut n).is_err());
}

/// Every cut and every wrong byte of a small file is an error or another value, and never a panic.
#[test]
fn damaged_bytes_do_not_panic() {
    let b = written(&car());
    for n in 0..b.len() {
        assert!(read(&b[..n], &mut Car::default()).is_err(), "cut at {n}");
    }
    let mut longer = b.clone();
    longer.push(0);
    assert!(read(&longer, &mut Car::default()).is_err());
    for at in 0..b.len() {
        for v in 0..=255u8 {
            let mut d = b.clone();
            d[at] = v;
            let _ = read(&d, &mut Car::default());
        }
    }
    // a list that says it is long, and values too deep, take neither memory nor the stack
    let mut long = vec![0, 0, b'['];
    long.extend(LONGEST.to_le_bytes());
    assert_eq!(read(&long, &mut Vec::<Car>::new()), Err(Why::Short));
    long[3..].copy_from_slice(&(LONGEST + 1).to_le_bytes());
    assert!(matches!(read(&long, &mut Vec::<Car>::new()), Err(Why::Broken(_))));
    let mut deep = vec![1, 0, 1, b'x', b'{', 1, 0, 0, 0];
    deep.extend([b'S'; 100_000]);
    assert_eq!(read(&deep, &mut Car::default()), Err(Why::Broken("too deep")));
}

#[test]
fn the_shape_names_every_field_once() {
    let mut s = Shape::default();
    Car::shape(&mut s);
    assert_eq!(s.lines["Car"][..3], ["Car.velocity f64", "Car.gear u8", "Car.laps [(i16, u32?)]"]);
    assert_eq!(s.lines["Wheel"], ["Wheel.wear f32", "Wheel.at [i32; 3]"]);
    assert_eq!(s.lines["Doing"], ["Doing.Driving", "Doing.Sliding f64", "Doing.Turning f64 u8"]);
}
