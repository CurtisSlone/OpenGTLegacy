use super::*;

#[test]
fn the_repo_layout_reads() {
    let l = Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json")).unwrap();
    assert_eq!(l.pages.len(), 12);
    // every left column item shows a page of its own mode; another mode's pages start the strip again
    for row in 0..l.focus_rows().len() {
        let k = l.row_page(row).unwrap();
        assert_eq!(l.mode_of(k), l.hotspots[l.focus_rows()[row]].id);
        assert_eq!(l.slot(k), 0, "{}", l.pages[k].name);
    }
    assert_eq!(l.view_of(l.page_index("Arcade Mode").unwrap()), Some(ARCADE_VIEW));
    // GT Mode is one page; the others open from its tiles
    assert_eq!(l.main_pages(), [0]);
    assert_eq!(l.strip.rest(2), 2880.0);
    let page = |n: &str| l.page_index(n).unwrap();
    let legacy = page("Legacy Races");
    assert_eq!((l.parent(legacy), l.main_of(legacy)), (Some(page("Leagues")), 0));
    assert_eq!(l.mode_of(legacy), "mode-gt");
    assert_eq!(l.strip.page_x(1, 1440.0, 1.0), l.strip.x);
    let slots = ["GT Mode", "Leagues", "Legacy Races", "Buy Cars"].map(|n| l.slot(page(n)));
    assert_eq!(slots, [0, 2, 4, 6], "the sub-pages with nothing beside them");
    assert_eq!(l.page_x(l.page_index("Tools").unwrap(), 0.0, 1.0), l.strip.x);
    // the palette: GT2's black and yellow, the oranges kept
    assert_eq!(l.palette["gt2-black"], [0, 0, 0]);
    assert_eq!(l.palette["gt2-amber"], [247, 148, 0]);
    assert_eq!(l.palette["gt2-value-yellow"], [239, 173, 33]);
    assert_eq!(l.palette["gt2-state-orange"], [255, 156, 74]);
    assert_eq!(l.palette["gt2-line-orange"], [255, 99, 0]);
    // tokens resolved where the file uses them
    assert_eq!(l.clear, l.palette["gt2-black"]);
    assert_eq!(l.dots.on, l.palette["orange-red"]);
    // the left column: nine modes, GT Mode first; no page list
    assert_eq!(l.hotspots.len(), 9);
    assert_eq!(l.hotspots[0].id, "mode-gt");
    assert!(l.page_list.is_none());
    // GT Mode's four tiles, and the leagues' rows in the ladder's order
    let opens = |n: &str| -> Vec<String> {
        let to = |t: &Tile| t.screen.clone().or(t.opens.clone()).unwrap_or_default();
        l.pages[page(n)].tiles.iter().map(to).collect()
    };
    assert_eq!(opens("GT Mode"), ["Leagues", "events-license", "Buy Cars", "gtauto"]);
    let mut leagues: Vec<&str> = crate::events::Hall::LEAGUES.map(|h| h.screen()).into();
    leagues.push("Legacy Races");
    assert_eq!(opens("Leagues"), leagues);
    assert_eq!(opens("Buy Cars"), [crate::dealers::SCREEN, crate::dealers::used::SCREEN]);
    // the showroom tile turns, one turn in about 12 s
    assert!(l.pages[page("Tools")].tiles.iter().any(|t| t.turntable));
    assert!((l.car_view.seconds_per_turn - 12.0).abs() < 0.5);
}

/// A layout text with `palette` and one extra key (JSON fragments) added to the repo layout.
fn with(palette: &str, extra: &str) -> String {
    let base = include_str!("../../../../assets/menu/gt-menu-v2.json");
    let mut v: serde_json::Value = serde_json::from_str(base).unwrap();
    let o = v.as_object_mut().unwrap();
    // added to the repo palette (its names stay: the file uses them)
    let add: serde_json::Map<String, serde_json::Value> = serde_json::from_str(palette).unwrap();
    let pal = o.get_mut("palette").and_then(|p| p.as_object_mut()).unwrap();
    pal.extend(add);
    let (k, x): (String, serde_json::Value) = serde_json::from_str(extra).unwrap();
    o.insert(k, x);
    v.to_string()
}

#[test]
fn palette_names_resolve_anywhere_and_unknown_names_are_errors() {
    // a name in a top-level color, in a style, in a fill, in an element
    let t = with(r#"{"ink": [1, 2, 3], "edge": [9, 8, 7]}"#, r#"["clear", "$ink"]"#);
    let mut v: serde_json::Value = serde_json::from_str(&t).unwrap();
    v["styles"]["hint"]["color"] = "$edge".into();
    v["fills"]["dark"]["border"] = "$ink".into();
    v["top_bar"][1]["color"] = "$edge".into();
    let l = Layout::from_json(&v.to_string()).unwrap();
    assert_eq!(l.clear, [1, 2, 3]);
    assert_eq!(l.styles["hint"].color, [9, 8, 7]);
    assert_eq!(l.fills["dark"].border, Some([1, 2, 3]));
    match &l.top_bar[1] {
        Element::Rect { color, .. } => assert_eq!(*color, [9, 8, 7]),
        e => panic!("{e:?}"),
    }
    // texts without the sign are left alone
    assert!(
        l.top_bar
            .iter()
            .any(|e| matches!(e, Element::Text { text, .. } if text == "Credits"))
    );
    // a name the palette lacks
    let t = with(r#"{"ink": [1, 2, 3]}"#, r#"["clear", "$nope"]"#);
    let e = Layout::from_json(&t).unwrap_err();
    assert!(e.contains("nope"), "{e}");
    // a palette entry that is not a color
    let t = with(r#"{"ink": [1, 2]}"#, r#"["clear", [0, 0, 0]]"#);
    assert!(Layout::from_json(&t).unwrap_err().contains("palette"));
}

#[test]
fn a_page_s_parents_lead_to_a_main_page() {
    let text = include_str!("../../../../assets/menu/gt-menu-v2.json");
    for parent in ["Legacy Races", "Nowhere"] {
        let bad = text.replacen("\"parent\": \"GT Mode\"", &format!("\"parent\": {parent:?}"), 1);
        assert!(Layout::from_json(&bad).unwrap_err().contains("leads to no main page"), "{parent}");
    }
}

#[test]
fn tool_tiles_name_known_screens() {
    let text = include_str!("../../../../assets/menu/gt-menu-v2.json");
    let l = Layout::from_json(text).unwrap();
    let tools = l.page_index("Tools").unwrap();
    let screens: Vec<&str> = l.pages[tools]
        .tiles
        .iter()
        .filter_map(|t| t.screen.as_deref())
        .collect();
    assert_eq!(screens, ["showroom", "courserunner", "ovol-explorer"]);
    // an unknown screen, and a tile that opens both a page and a screen
    let bad = text.replacen("\"screen\": \"showroom\"", "\"screen\": \"nope\"", 1);
    assert!(Layout::from_json(&bad).unwrap_err().contains("no screen"));
    let both = text.replacen(
        "\"screen\": \"showroom\"",
        "\"screen\": \"showroom\", \"opens\": \"GT Mode\"",
        1,
    );
    assert!(Layout::from_json(&both).unwrap_err().contains("not both"));
}
