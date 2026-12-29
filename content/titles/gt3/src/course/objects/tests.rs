use super::*;

fn info(top: u8, partly: bool) -> TexInfo {
    TexInfo {
        key: "s0:t001".into(),
        w: 8,
        h: 8,
        wrap: [1, 1],
        cut: true,
        blend: false,
        green: false,
        top,
        partly,
    }
}

fn gs(atest: bool, atst: (u8, u8), afail: u8) -> GsState {
    GsState {
        atest,
        atst,
        afail,
        ..GsState::default()
    }
}

/// POPFIX: a white texture at vertex alpha 20 under GREATER 0x20 draws no pixel (left out); at 0x40 it draws;
/// the test off, a failing texel still drawn (FB_ONLY), or a vertex with no color keep the packet.
#[test]
fn a_packet_failing_its_test_everywhere_is_left_out() {
    let v = |a: Option<u8>| super::super::model::Vertex {
        p: [0.0; 3],
        uv: [0.0; 2],
        c: a.map(|a| [0x80, 0x80, 0x80, a]),
        n: None,
    };
    let white = info(255, false);
    let faint = [v(Some(0)), v(Some(20)), v(Some(10))];
    assert!(fails_everywhere(&GsState::default(), Some(&white), &faint));
    assert!(!fails_everywhere(
        &GsState::default(),
        Some(&white),
        &[v(Some(0)), v(Some(0x40))]
    ));
    assert!(!fails_everywhere(&gs(false, (6, 0x20), 0), Some(&white), &faint));
    assert!(!fails_everywhere(&gs(true, (6, 0x20), 1), Some(&white), &faint));
    assert!(!fails_everywhere(
        &GsState::default(),
        Some(&white),
        &[v(Some(0)), v(None)]
    ));
    // the largest fragment alpha: 127 x 20 >> 7 = 19; GEQUAL 0x13 passes, GEQUAL 0x14 does not
    assert!(!fails_everywhere(&gs(true, (5, 0x13), 0), Some(&white), &faint));
    assert!(fails_everywhere(&gs(true, (5, 0x14), 0), Some(&white), &faint));
    // untextured: the vertex alpha alone
    assert!(fails_everywhere(&GsState::default(), None, &faint));
}

#[test]
fn a_chunk_cuts_at_its_own_test_or_draws_whole() {
    let i = info(255, true);
    // the course default GREATER 0x20: kept from 2 x 0x21
    let m = alpha_mark("course", Some(&GsState::default()), false, Some(&i)).unwrap();
    assert_eq!(m, "~Tg20");
    let key = format!("gt3:s0:t001{m}");
    let (k, a) = split_alpha_mark(&key).unwrap();
    assert_eq!(k, "gt3:s0:t001");
    assert_eq!(a, Some(AlphaMark::Cut((66.0 - 0.5) / 255.0)));
    // the test off: every texel drawn
    assert_eq!(
        alpha_mark("far", Some(&gs(false, (6, 0x20), 0)), false, Some(&i)).as_deref(),
        Some("~Toff")
    );
    assert_eq!(split_alpha_mark("gt3:x~Toff").unwrap().1, Some(AlphaMark::Off));
    // GREATER 0x7F (the cards): 0.5 kept
    assert_eq!(
        alpha_mark("course", Some(&gs(true, (6, 0x7F), 0)), false, Some(&i)),
        None
    );
    // the light model, untextured or not cut, blended by its tag, no program: nothing
    assert_eq!(alpha_mark("light", Some(&GsState::default()), false, Some(&i)), None);
    assert_eq!(alpha_mark("course", Some(&GsState::default()), false, None), None);
    let mut plain = i.clone();
    plain.cut = false;
    assert_eq!(
        alpha_mark("course", Some(&GsState::default()), false, Some(&plain)),
        None
    );
    assert_eq!(
        alpha_mark("course", Some(&gs(false, (6, 0x20), 0)), true, Some(&i)),
        None
    );
    assert_eq!(alpha_mark("course", None, false, Some(&i)), None);
    // a method not read here (LESS): 0.5 kept
    assert_eq!(
        alpha_mark("course", Some(&gs(true, (2, 0x20), 0)), false, Some(&i)),
        None
    );
}

#[test]
fn failing_texels_that_still_write_color_blend_without_depth() {
    // FB_ONLY and every texel under the test: the whole packet blended
    let low = info(0x30, true);
    assert_eq!(
        alpha_mark(
            "course",
            Some(&gs(true, (6, 0x20), super::super::model::AFAIL_FB_ONLY)),
            false,
            Some(&low)
        )
        .as_deref(),
        Some("~Tfb")
    );
    assert_eq!(
        alpha_mark("course", Some(&gs(true, (6, 0x20), 3)), false, Some(&low)).as_deref(),
        Some("~Tfb")
    );
    assert_eq!(
        split_alpha_mark("gt3:x~Tfb").unwrap().1,
        Some(AlphaMark::Blended { fb: true })
    );
    // some texels pass: the 0.5 cut stays, except on the sky with partly clear texels
    let high = info(255, true);
    assert_eq!(
        alpha_mark(
            "course",
            Some(&gs(true, (6, 0x20), super::super::model::AFAIL_FB_ONLY)),
            false,
            Some(&high)
        ),
        None
    );
    assert_eq!(
        alpha_mark(
            "sky",
            Some(&gs(true, (6, 0x20), super::super::model::AFAIL_FB_ONLY)),
            false,
            Some(&high)
        )
        .as_deref(),
        Some("~Tsky")
    );
    assert_eq!(
        alpha_mark(
            "sky",
            Some(&gs(true, (6, 0x20), super::super::model::AFAIL_FB_ONLY)),
            false,
            Some(&info(255, false))
        ),
        None
    );
    // ZB_ONLY: the cut path
    assert_eq!(
        alpha_mark("course", Some(&gs(true, (6, 0x20), 2)), false, Some(&low)).as_deref(),
        Some("~Tg20")
    );
}

#[test]
fn a_bad_alpha_mark_is_an_error() {
    assert!(split_alpha_mark("gt3:x~Tq20").is_err());
    assert!(split_alpha_mark("gt3:x~Tgzz").is_err());
    assert!(split_alpha_mark("gt3:x~T").is_err());
    // GREATER 0xFF passes nothing the cutoff can say: still a cutoff (255 / 255)
    assert!(split_alpha_mark("gt3:x~TgFF").is_ok());
}
