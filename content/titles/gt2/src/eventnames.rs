//! The names of GT Mode's events and the menu page each is entered on, as GT2's own pages give them. GT2 stores no
//! event name as text: the pages draw them (the US disc's `/gtmenu/usa/gtmenudat.dat` label layers, pages 811 to
//! 871 and the makers' event pages 964 to 3258), and a page's items name the events on it. This table is those pages
//! read once; [`career`](crate::career) puts the name in `Event.names` and the page in the `page` parameter.
//!
//! The four free races (the Event Generator's easy, normal, hard and expert) and the two Peugeot 206 events no page
//! names have no entry of their own here; the free races get the generator's words.

/// The pages, in the order GT2 links them.
pub const PAGES: [&str; 12] = [
    "nationals",
    "euro_pacific",
    "world",
    "special_1",
    "special_2",
    "special_3",
    "special_4",
    "endurance",
    "rally_1",
    "rally_2",
    "one_make",
    "generator",
];

/// Cups: the ID's first three letters, the name, the page.
const CUPS: &[(&str, &str, &str)] = &[
    ("GJL", "Japan Nationals", "nationals"),
    ("GUL", "US Nationals", "nationals"),
    ("GFL", "French Nationals", "nationals"),
    ("GBL", "UK Nationals", "nationals"),
    ("GIL", "Italian Nationals", "nationals"),
    ("GGL", "German Nationals", "nationals"),
    ("EPL", "Euro League", "euro_pacific"),
    ("PFL", "Pacific League", "euro_pacific"),
    ("GTW", "Gran Turismo World League", "world"),
    ("SND", "Sunday Cup", "special_1"),
    ("CBM", "Clubman Cup", "special_1"),
    ("FFC", "FF Challenge", "special_1"),
    ("FRC", "FR Challenge", "special_1"),
    ("MRC", "Mid-engine Challenge", "special_1"),
    ("4WD", "4WD Challenge", "special_1"),
    ("WLK", "Light-weight K Cup", "special_2"),
    ("GCC", "Compact Car World Cup", "special_2"),
    ("SLS", "Luxury Sedan Cup", "special_2"),
    ("MSC", "Muscle Car Cup", "special_2"),
    ("WOS", "Convertible Car World Cup", "special_2"),
    ("HTC", "Historic Car Cup", "special_2"),
    ("WGN", "Station Wagon Cup", "special_3"),
    ("80S", "'80s Sports Car Cup", "special_3"),
    ("GTC", "Grand Touring Car Trophy", "special_3"),
    ("PSC", "Pure Sports Car Cup", "special_3"),
    ("TCN", "Tuned NA Car No. 1 Cup", "special_4"),
    ("TCT", "Tuned Turbo Car No. 1 Cup", "special_4"),
    ("GTA", "Gran Turismo All Stars", "special_4"),
    ("STT", "Super Touring Trophy", "special_4"),
    ("GT3", "GT300 Championship", "special_4"),
    ("GT5", "GT500 Championship", "special_4"),
    ("ELS", "Laguna Seca 200 Miles", "endurance"),
    ("EGV", "Grand Valley 300 km", "endurance"),
    ("ERM", "Rome Circuit 2 Hours", "endurance"),
    ("EPS", "Apricot Hill 200 km", "endurance"),
    ("ETM", "Trial Mountain 30 Laps", "endurance"),
    ("EST", "Seattle Circuit 100 Miles", "endurance"),
    ("ES5", "S.S. Route 5 All-Night", "endurance"),
    ("DO3", "Green Forest Roadway", "rally_1"),
    ("DO2", "Smokey Mountain South", "rally_1"),
    ("DON", "Smokey Mountain North", "rally_1"),
    ("DO7", "Tahiti Maze", "rally_1"),
    ("DOT", "Tahiti Dirt Route 3", "rally_1"),
    ("DRC", "Pikes Peak Downhill", "rally_2"),
    ("DOC", "Pikes Peak Hill Climb", "rally_2"),
    ("DRN", "Smokey Mountain North Reverse", "rally_2"),
    ("DRT", "Tahiti Dirt Route 3 Reverse", "rally_2"),
];

/// The makers' events: the ID's first three letters (the third is the style: `N` and `M` for cars with no racing
/// modification, `R` and `S` for cars with one) and the name.
const ONE_MAKE: &[(&str, &str)] = &[
    ("QSN", "Storia Challenge"),
    ("QSR", "Storia Challenge"),
    ("QMN", "Mira Challenge"),
    ("QMR", "Mira Challenge"),
    ("Q2N", "Midget Contest"),
    ("HNN", "NSX Trophy"),
    ("H2N", "Challenge S2000"),
    ("H2R", "Challenge S2000"),
    ("HCN", "Civic Race"),
    ("HCR", "Civic Race"),
    ("HBN", "Beat the Beat"),
    ("HRN", "Type-R Meeting"),
    ("A1N", "AZ-1 Challenge"),
    ("A7N", "RX-7 Meeting"),
    ("ARN", "Roadster Trophy"),
    ("ARR", "Roadster Trophy"),
    ("ADN", "Demio Race"),
    ("ADR", "Demio Race"),
    ("MMN", "Mirage Cup"),
    ("MMR", "Mirage Cup"),
    ("MEN", "Evolution Meeting"),
    ("N1N", "Silvia & 180SX Club"),
    ("N1R", "Silvia & 180SX Club"),
    ("NPN", "Pulsar Cup"),
    ("NSN", "Skyline R34 Challenge"),
    ("NMN", "March Trophy"),
    ("NMR", "March Trophy"),
    ("NGN", "GT-R Meeting"),
    ("NGR", "GT-R Meeting"),
    ("SIN", "Impreza Challenge"),
    ("SAN", "Alcyone Challenge"),
    ("SAR", "Alcyone Challenge"),
    ("XAN", "Alto Works Cup"),
    ("XAR", "Alto Works Cup"),
    ("XCN", "Cappuccino Cup"),
    ("XCR", "Cappuccino Cup"),
    ("KZN", "ZZ Challenge"),
    ("KZR", "ZZ Challenge"),
    ("TVN", "Vitz Trophy"),
    ("TVR", "Vitz Trophy"),
    ("TMN", "MR-S Trophy"),
    ("TAN", "Altezza Cup"),
    ("TAR", "Altezza Cup"),
    ("TSN", "Starlet Meeting"),
    ("TLN", "Celica Meeting"),
    ("TLR", "Celica Meeting"),
    ("7LN", "DB7 Trophy"),
    ("7LR", "DB7 Trophy"),
    ("GAN", "TT Challenge"),
    ("GAR", "TT Challenge"),
    ("GBN", "3 Series Cup"),
    ("ION", "Elise Trophy"),
    ("IOR", "Elise Trophy"),
    ("IOM", "Elan Trophy"),
    ("IOS", "Elan Trophy"),
    ("GMN", "SLK Trophy"),
    ("GMR", "SLK Trophy"),
    ("BMN", "MGF Challenge"),
    ("BMR", "MGF Challenge"),
    ("BRN", "Mini Challenge"),
    ("BRR", "Mini Challenge"),
    ("GON", "Tigra Cup"),
    ("GOR", "Tigra Cup"),
    ("VTN", "Tuscan Speed Cup"),
    ("VTR", "Tuscan Speed Cup"),
    ("BVN", "Tigra Cup"),
    ("BVR", "Tigra Cup"),
    ("GVM", "Beetle Challenge"),
    ("GVS", "Beetle Challenge"),
    ("GVN", "Golf Cup"),
    ("GVR", "Golf Cup"),
    ("CCN", "Corvette Meeting"),
    ("CCR", "Corvette Meeting"),
    ("DNN", "Neon Trophy"),
    ("DNR", "Neon Trophy"),
    ("DVN", "Viper Festival of Speed"),
    ("DVR", "Viper Festival of Speed"),
    ("EFN", "Ka Challenge"),
    ("EFR", "Ka Challenge"),
    ("EFM", "Focus Challenge"),
    ("IAN", "155 & 156 Race"),
    ("IAR", "155 & 156 Race"),
    ("FCN", "Saxo Challenge"),
    ("FCR", "Saxo Challenge"),
    ("IIN", "500 Meeting"),
    ("IIR", "500 Meeting"),
    ("ILN", "Delta Cup"),
    ("ILR", "Delta Cup"),
    ("FPN", "106 Challenge"),
    ("FPR", "106 Challenge"),
    ("FRN", "Clio Cup"),
    ("FRR", "Clio Cup"),
];

/// The events named whole: the Event Generator's four and the machine tests.
const WHOLE: &[(&str, &str, Option<&str>)] = &[
    ("FREERACE01", "Easy", Some("generator")),
    ("FREERACE02", "Normal", Some("generator")),
    ("FREERACE03", "Hard", Some("generator")),
    ("FREECHAMP05", "Expert", Some("generator")),
    ("GMAX", "Max Speed", None),
    ("G400", "0-400 m", None),
    ("G1000", "0-1000 m", None),
];

/// The name GT2's pages give an event and the page it is entered on ([`PAGES`]; `None`: not on an event page), by
/// its native ID (a championship: its series ID, `GT305`).
pub fn of(native: &str) -> Option<(&'static str, Option<&'static str>)> {
    if let Some(w) = WHOLE.iter().find(|w| w.0 == native) {
        return Some((w.1, w.2));
    }
    let p = native.get(..3)?;
    if !native[3..].bytes().all(|b| b.is_ascii_digit()) || native.len() < 5 {
        return None;
    }
    if let Some(c) = CUPS.iter().find(|c| c.0 == p) {
        return Some((c.1, Some(c.2)));
    }
    ONE_MAKE.iter().find(|m| m.0 == p).map(|m| (m.1, Some("one_make")))
}

#[cfg(test)]
mod tests;
