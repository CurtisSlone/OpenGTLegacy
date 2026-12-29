use super::*;

/// The game's routine, transliterated (resident `800839F0`).
fn c_task_random(seed: &mut i32) -> i32 {
    let t1 = *seed;
    let n = (t1 << 4).wrapping_add(t1).wrapping_add(17);
    let nv = (n << 16) | ((n as u32) >> 16) as i32;
    *seed = n;
    n ^ nv
}

#[test]
fn generator_matches_the_c() {
    for s0 in [
        0u32,
        1,
        17,
        0x7FFF_FFFF,
        0x8000_0000,
        0xFFFF_FFFF,
        0x1234_5678,
        0x0001_8F3A,
    ] {
        let mut r = ClassicRng::new(s0);
        let mut c = s0 as i32;
        for _ in 0..1000 {
            assert_eq!(r.next_draw(), c_task_random(&mut c) as u32);
            assert_eq!(r.seed(), c as u32);
        }
    }
    // hand values: 0 -> 17 -> 0x00110011; 17 -> 306 = 0x132 -> 0x01320132
    assert_eq!(ClassicRng::new(0).next_draw(), 0x0011_0011);
    assert_eq!(ClassicRng::new(17).next_draw(), 0x0132_0132);
}

#[test]
fn halves_equal_and_unstep_inverts() {
    let mut r = ClassicRng::new(0xDEAD_BEEF);
    for _ in 0..10_000 {
        let s = r.seed();
        let d = r.next_draw();
        assert_eq!(d >> 16, d & 0xFFFF);
        assert_eq!(unstep(r.seed()), s);
    }
    assert_eq!(17u32.wrapping_mul(INV17), 1);
}

#[test]
fn rem_follows_mips() {
    assert_eq!(rem_u(7, 0), 7);
    assert_eq!(rem_u(7, 3), 1);
    assert_eq!(rem_u(u32::MAX, 6), u32::MAX % 6);
}

#[test]
fn seeds() {
    assert_eq!(session_seed(0xFFFF_FFF0, 0x20), 0x10);
    assert_eq!(boot_seed([1, 1, 1, 1]), 1 ^ 0x10 ^ 0x100 ^ 0x1000);
}

#[test]
fn music_and_result_page() {
    let mut r = ClassicRng::new(100);
    let d = ClassicRng::new(100).next_draw();
    assert_eq!(race_music(&mut r) as u32, d % 6);
    let mut a = ClassicRng::new(5);
    let mut b = ClassicRng::new(5);
    let p = result_page_spin(&mut a);
    let d1 = b.next_draw();
    b.next_draw();
    b.next_draw();
    let d4 = b.next_draw();
    assert_eq!(
        p,
        ResultPageSpin {
            angle: (d1 & 0xFFF) as u16,
            swing: ((d4 & 0x7F) + 80) as u16
        }
    );
    assert_eq!(a, b);
}

#[test]
fn prize_course_colors() {
    let mut r = ClassicRng::new(9);
    let d = ClassicRng::new(9).next_draw();
    assert_eq!(prize_car(&mut r, 3), d % 3);
    let mut r = ClassicRng::new(9);
    assert_eq!(
        random_course(&mut r, &[10, 20, 30, 40]),
        Some([10, 20, 30, 40][(d % 4) as usize])
    );
    let mut r = ClassicRng::new(9);
    assert_eq!(random_course::<u32>(&mut r, &[]), None);
    assert_eq!(r.seed(), step(9), "the draw is made before the length matters");
    let mut r = ClassicRng::new(9);
    let mut q = ClassicRng::new(9);
    let v = prize_colors(&mut r, &[4, 7]);
    assert_eq!(v, vec![q.next_draw() % 4, q.next_draw() % 7]);
}

/// The board loop of ovl0 `80027574`, transliterated over plain arrays (the oracle for `place_boards`).
#[allow(clippy::type_complexity)]
fn c_boards(seed: u32, sets: &[(u8, Vec<(u16, u16)>)]) -> (Vec<Vec<i8>>, Vec<Vec<i32>>, Vec<Vec<i8>>, u32) {
    let mut s = seed as i32;
    let (mut orders, mut placed, mut left) = (vec![], vec![], vec![]);
    for (n, items) in sets {
        let n = *n as i32;
        let mut buf = [-1i8; 8];
        for k in 0..n {
            loop {
                let slot = (c_task_random(&mut s) as u32 % n as u32) as usize;
                if buf[slot] == -1 {
                    buf[slot] = k as i8;
                    break;
                }
            }
        }
        let mut j = 0;
        let mut pl = vec![];
        for &(ia, ib) in items {
            let mut got = -1;
            if j < n {
                let r = c_task_random(&mut s) & 0xFFF;
                if ib != 19 && (ia as i32) >= r {
                    got = buf[j as usize] as i32;
                    j += 1;
                }
            }
            pl.push(got);
        }
        let mut lo = vec![];
        while j < n {
            lo.push(buf[j as usize]);
            j += 1;
        }
        orders.push(buf[..n as usize].to_vec());
        placed.push(pl);
        left.push(lo);
    }
    (orders, placed, left, s as u32)
}

#[test]
fn boards_match_the_c() {
    let sets: Vec<(u8, Vec<(u16, u16)>)> = vec![
        (
            4,
            vec![
                (4095, 1),
                (100, 2),
                (2000, 19),
                (3000, 1),
                (4095, 1),
                (4095, 1),
                (10, 1),
            ],
        ),
        (2, vec![(0, 1)]),
        (5, vec![(4095, 3), (2048, 3), (2048, 3), (2048, 3)]),
        (1, vec![]),
        (
            8,
            (0..30)
                .map(|i| ((i * 137 % 4096) as u16, if i % 7 == 0 { 19 } else { 1 }))
                .collect(),
        ),
    ];
    let typed: Vec<BoardSet> = sets
        .iter()
        .map(|(n, it)| BoardSet {
            slots: *n,
            items: it
                .iter()
                .map(|&(a, b)| BoardItem {
                    chance: a,
                    blocked: b == 19,
                })
                .collect(),
        })
        .collect();
    for seed in [0u32, 1, 0x2A5F, 0xFFFF_FFFF, 123_456_789] {
        let (o, p, l, s_end) = c_boards(seed, &sets);
        let mut r = ClassicRng::new(seed);
        let plans = place_boards(&mut r, &typed);
        assert_eq!(r.seed(), s_end, "seed {seed}: same draw count");
        for (t, plan) in plans.iter().enumerate() {
            assert_eq!(plan.order.iter().map(|&x| x as i8).collect::<Vec<_>>(), o[t]);
            assert_eq!(
                plan.items
                    .iter()
                    .map(|x| x.map_or(-1, |v| v as i32))
                    .collect::<Vec<_>>(),
                p[t]
            );
            assert_eq!(plan.leftover.iter().map(|&x| x as i8).collect::<Vec<_>>(), l[t]);
        }
    }
}

/// A field source over plain tables, with the C's pick (ovl4 `80010714`) transliterated as the oracle.
struct Tables {
    rng: ClassicRng,
    words: Vec<u32>,
    cars: Vec<u32>,
    usable: Vec<bool>,
    colors: Vec<Vec<CarColor>>,
    letters: [u8; 64],
    calls: Vec<&'static str>,
}
impl DrawSource for Tables {
    fn draw(&mut self) -> u32 {
        self.calls.push("draw");
        self.rng.next_draw()
    }
}
impl FieldSource for Tables {
    fn entry_count(&mut self) -> u32 {
        self.calls.push("count");
        self.words.iter().take(16).take_while(|w| **w != 0).count() as u32
    }
    fn entry(&mut self, k: u32) -> EventCar {
        EventCar::from_word(self.words[k as usize])
    }
    fn car(&mut self, entry: u16) -> u32 {
        self.calls.push("car");
        self.cars[entry as usize - 1]
    }
    fn usable(&mut self, car: u32) -> bool {
        self.calls.push("usable");
        self.usable[car as usize]
    }
    fn color_count(&mut self, car: u32) -> u32 {
        self.calls.push("colors");
        self.colors[car as usize].len() as u32
    }
    fn color(&mut self, car: u32, i: u32) -> CarColor {
        self.colors[car as usize][i as usize]
    }
    fn fixed_color(&mut self, car: u32, spec: u8) -> CarColor {
        self.calls.push("fixed");
        let l = self.letters[spec as usize];
        let cs = &self.colors[car as usize];
        let c = cs.iter().find(|c| c.code.eq_ignore_ascii_case(&l)).unwrap_or(&cs[0]);
        CarColor {
            code: l,
            rgb15: c.rgb15,
        }
    }
    fn saturation(&mut self, rgb15: u16) -> i32 {
        self.calls.push("hsv");
        saturation(rgb15)
    }
}

fn c_pick(t: &Tables, seed: u32, taken: &[Taken]) -> (Option<(u16, u32, u8, u16)>, u32) {
    let mut s = seed as i32;
    let n = t.words.iter().take(16).take_while(|w| **w != 0).count() as u32;
    if n == 0 {
        return (None, s as u32);
    }
    let mut s7 = 64;
    loop {
        let (q2, car) = loop {
            let w = t.words[(c_task_random(&mut s) as u32 % n) as usize];
            let car = t.cars[(w & 0xFFFF) as usize - 1];
            if t.usable[car as usize] {
                break (w, car);
            }
        };
        let fp = 0 < s7;
        let mut again = false;
        for tk in taken {
            if tk.entry as u32 == (q2 & 0xFFFF) || tk.car == car {
                let d = c_task_random(&mut s) as u32;
                if (d & 31) < 29 && fp {
                    again = true;
                    break;
                }
            }
        }
        if again {
            s7 -= 1;
            continue;
        }
        let h = (q2 >> 26) as u8;
        let cs = &t.colors[car as usize];
        let (code, v) = if h != 0 {
            let l = t.letters[h as usize];
            let c = cs.iter().find(|c| c.code.eq_ignore_ascii_case(&l)).unwrap_or(&cs[0]);
            (l, c.rgb15)
        } else {
            let mut tries = 0;
            let mut k;
            loop {
                k = (c_task_random(&mut s) as u32 % cs.len() as u32) as usize;
                if saturation(cs[k].rgb15) >= 6 {
                    break;
                }
                tries += 1;
                if tries >= 2 {
                    break;
                }
            }
            (cs[k].code, cs[k].rgb15)
        };
        return (Some((q2 as u16, car, code, v)), s as u32);
    }
}

#[test]
fn opponents_match_the_c() {
    let gray = CarColor {
        code: b'g',
        rgb15: 0x4210,
    };
    let red = CarColor {
        code: b'r',
        rgb15: 0x001F,
    };
    let blue = CarColor {
        code: b'B',
        rgb15: 0x7C00,
    };
    let mut letters = [b'x'; 64];
    letters[3] = b'b';
    let words = vec![1, 2, 3 | (3 << 26), 2, 4, 0, 9];
    let base = Tables {
        rng: ClassicRng::new(0),
        words,
        cars: vec![10, 11, 12, 13],
        usable: (0..16).map(|c| c != 13).collect(),
        colors: (0..16)
            .map(|c| {
                if c % 2 == 0 {
                    vec![gray, red, blue]
                } else {
                    vec![gray, gray]
                }
            })
            .collect(),
        letters,
        calls: vec![],
    };
    for seed in 0..400u32 {
        for taken in [
            vec![],
            vec![Taken { entry: 0, car: 10 }],
            vec![
                Taken { entry: 0, car: 10 },
                Taken { entry: 2, car: 11 },
                Taken { entry: 3, car: 12 },
            ],
        ] {
            let (want, s_end) = c_pick(&base, seed.wrapping_mul(0x9E37_79B9), &taken);
            let mut t = Tables {
                rng: ClassicRng::new(seed.wrapping_mul(0x9E37_79B9)),
                calls: vec![],
                ..clone_tables(&base)
            };
            let got = pick_opponent(&mut t, &taken).map(|o| (o.entry, o.car, o.color.code, o.color.rgb15));
            assert_eq!(got, want, "seed {seed}");
            assert_eq!(t.rng.seed(), s_end, "seed {seed}: draw count");
        }
    }
    // a list of one car, already taken: 64 redraws at most, then kept
    let mut t = Tables {
        words: vec![1],
        rng: ClassicRng::new(7),
        calls: vec![],
        ..clone_tables(&base)
    };
    let o = pick_opponent(&mut t, &[Taken { entry: 1, car: 10 }]).unwrap();
    assert_eq!(o.car, 10);
    let (_, s_end) = c_pick(
        &Tables {
            words: vec![1],
            ..clone_tables(&base)
        },
        7,
        &[Taken { entry: 1, car: 10 }],
    );
    assert_eq!(t.rng.seed(), s_end);
    // no entries: nothing drawn
    let mut t = Tables {
        words: vec![0, 5],
        rng: ClassicRng::new(7),
        calls: vec![],
        ..clone_tables(&base)
    };
    assert_eq!(pick_opponent(&mut t, &[]), None);
    assert_eq!(t.calls, vec!["count"]);
}

fn clone_tables(t: &Tables) -> Tables {
    Tables {
        rng: t.rng,
        words: t.words.clone(),
        cars: t.cars.clone(),
        usable: t.usable.clone(),
        colors: t.colors.clone(),
        letters: t.letters,
        calls: vec![],
    }
}

#[test]
fn replacement_and_free_field() {
    let gray = CarColor {
        code: b'g',
        rgb15: 0x4210,
    };
    let red = CarColor {
        code: b'r',
        rgb15: 0x001F,
    };
    let mut t = Tables {
        rng: ClassicRng::new(3),
        words: vec![],
        cars: vec![],
        usable: vec![],
        colors: vec![vec![gray, red, gray]],
        letters: [b'r'; 64],
        calls: vec![],
    };
    let d = ClassicRng::new(3).next_draw();
    assert_eq!(replacement_color(&mut t, 0, 0), [gray, red, gray][(d % 3) as usize]);
    assert_eq!(
        t.calls,
        vec!["colors", "draw"],
        "the color list is fetched before the draw"
    );
    assert_eq!(
        replacement_color(&mut t, 0, 5),
        CarColor {
            code: b'r',
            rgb15: red.rgb15
        }
    );
    let mut r = ClassicRng::new(11);
    let mut q = ClassicRng::new(11);
    let list = [5u16, 6, 7];
    let k = free_field_car(&mut r, &list, |e| e != 6);
    let want = loop {
        let i = (q.next_draw() % 3) as usize;
        if list[i] != 6 {
            break i;
        }
    };
    assert_eq!(k, want);
    assert_eq!(r, q);
}

#[test]
fn saturation_form() {
    assert_eq!(saturation(0), 0);
    assert_eq!(saturation(0x7FFF), 0);
    assert_eq!(saturation(0x001F), 32);
    assert_eq!(saturation(0x4210), 0);
    // r 31, g 16, b 0: (31 << 5) / 31
    assert_eq!(saturation(31 | (16 << 5)), 32);
    assert_eq!(saturation(20 | (18 << 5) | (19 << 10)), ((20 - 18) << 5) / 20);
}

#[test]
fn marks_are_complete() {
    assert_eq!(MARKS.len(), Mark::ArcadeLink as usize + 1);
    for (i, (m, _)) in MARKS.iter().enumerate() {
        assert_eq!(*m as usize, i);
    }
}
