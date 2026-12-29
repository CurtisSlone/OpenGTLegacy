//! The halls' pages: which of a title's events each shows, named as the title names them (GT2's by the `page` of the
//! event's record, the others' by its kind and its `group`, the hall the disc lists it in).

use career::param_text;
use menu::events::Hall;
use ovol::models::records::event::{Event, EventKind};

use super::title;

/// A page of a hall.
pub struct Page {
    /// The title's content ID prefix.
    pub title: &'static str,
    pub hall: Hall,
    /// GT2: the record's `page`; the others: the record's `group` (a group that ends with `*`: every one that
    /// begins so; empty: an event with none).
    group: &'static str,
    /// The tab's word.
    pub word: &'static str,
    /// Events for one maker's cars each, sorted and named by the maker.
    pub makers: bool,
}

const fn page(title: &'static str, hall: Hall, group: &'static str, word: &'static str) -> Page {
    Page { title, hall, group, word, makers: false }
}

const fn makers(title: &'static str, group: &'static str) -> Page {
    Page { title, hall: Hall::Special, group, word: "Makers", makers: true }
}

/// Every page, in the order of the tabs.
pub static PAGES: [Page; 30] = [
    page("gt2-", Hall::League, "nationals", "Nationals"),
    page("gt2-", Hall::League, "euro_pacific", "Euro / Pacific"),
    page("gt2-", Hall::League, "world", "World"),
    page("gt2-", Hall::Special, "special_1", "Special 1"),
    page("gt2-", Hall::Special, "special_2", "Special 2"),
    page("gt2-", Hall::Special, "special_3", "Special 3"),
    page("gt2-", Hall::Special, "special_4", "Special 4"),
    makers("gt2-", "one_make"),
    page("gt2-", Hall::Endurance, "endurance", "Endurance"),
    page("gt2-", Hall::Rally, "rally_1", "Rally 1"),
    page("gt2-", Hall::Rally, "rally_2", "Rally 2"),
    page("gt1-", Hall::League, "", "GT League"),
    page("gt1-", Hall::Special, "", "Spot Race"),
    page("gt1-", Hall::Endurance, "", "Endurance"),
    page("gt3-", Hall::League, "beginner", "Beginner"),
    page("gt3-", Hall::League, "amateur", "Amateur"),
    page("gt3-", Hall::League, "pro", "Professional"),
    page("gt3-", Hall::Endurance, "end", "Endurance"),
    page("gt3-", Hall::Rally, "dirt", "Rally"),
    page("gt4-", Hall::League, "BeginnerHall", "Beginner"),
    page("gt4-", Hall::League, "ProfessionalHall", "Professional"),
    page("gt4-", Hall::League, "ExtremeHall", "Extreme"),
    page("gt4-", Hall::Special, "RaceAmerican", "American"),
    page("gt4-", Hall::Special, "RaceEuropean", "European"),
    page("gt4-", Hall::Special, "RaceJapanese", "Japanese"),
    makers("gt4-", "Race_*"),
    page("gt4-", Hall::Special, "MissionHall", "Missions"),
    page("gt4-", Hall::Endurance, "EnduranceHall", "Endurance"),
    page("gt4-", Hall::Rally, "RallyHall", "Special Conditions"),
    // (the coffee breaks: one a license, with the license as their group)
    page("gt4-", Hall::Special, "*", "Coffee Break"),
];

/// The content ID prefix of `e`'s title.
pub fn title_of(e: &Event) -> &str {
    e.id.split_inclusive('-').next().unwrap_or("")
}

/// A title's name, by its prefix.
pub fn game_name(prefix: &str) -> &'static str {
    match prefix {
        "gt1-" => "Gran Turismo",
        "gt2-" => "Gran Turismo 2",
        "gt3-" => "Gran Turismo 3",
        "gt4-" => "Gran Turismo 4",
        _ => "Other events",
    }
}

/// The same, short: before an event's course where every title's are together.
pub fn short_name(prefix: &str) -> &'static str {
    match prefix {
        "gt1-" => "GT1",
        "gt2-" => "GT2",
        "gt3-" => "GT3",
        "gt4-" => "GT4",
        _ => "Other",
    }
}

impl Page {
    /// The page `e` is on (None: no hall lists it, as the license tests and the Machine Test's runs).
    pub fn of(e: &Event) -> Option<&'static Page> {
        if !title::is_title(&e.id) {
            let page = param_text(&e.params, "page")?;
            return PAGES.iter().find(|p| p.title == "gt2-" && p.group == page);
        }
        let (title, group) = (title_of(e), e.group.as_deref().unwrap_or(""));
        let hall = match e.kind {
            EventKind::Endurance => Some(Hall::Endurance),
            EventKind::Rally => Some(Hall::Rally),
            // (GT1 has no groups: a championship and a single race are what its halls are)
            EventKind::Series if group.is_empty() => Some(Hall::League),
            EventKind::Race if group.is_empty() => Some(Hall::Special),
            EventKind::Race | EventKind::Series | EventKind::Challenge => None,
            _ => return None,
        };
        let fits = |p: &&Page| match p.group.strip_suffix('*') {
            Some(from) => group.starts_with(from),
            None => p.group == group,
        };
        PAGES.iter().filter(|p| p.title == title && hall.is_none_or(|h| p.hall == h)).find(fits)
    }
}

#[cfg(test)]
mod tests;
