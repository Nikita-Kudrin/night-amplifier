//! The third-party notice (`licenses.txt`) read back into what About shows: every component
//! with its own licence texts, grouped by the notice's sections, the credited ones on their
//! Credits cards. The notice prints each text once, after the packages sharing it; About
//! repeats it per component, so `ThirdParty::texts` carries each text once and components
//! point into it (Pro's notice is 334 KB, and one MIT text serves dozens of crates).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use crate::credits::{Credit, CreditGroup, Source};

const SECTION_RULE: &str = "========================================================================";
const BLOCK_RULE: &str = "------------------------------------------------------------------------";
const BLOCK_HEADER: &str = ", used by:";

/// One licence text: the licence it is ("MIT License (MIT)"), or the notice section a
/// hand-written note comes from ("Fonts"), and the text itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct NoticeText {
    pub heading: String,
    pub body: String,
}

/// A component no Credits card names, with the licences it is listed under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct Component {
    pub name: String,
    pub version: Option<String>,
    /// SPDX ids, as the notice's list headers give them.
    pub licences: Vec<String>,
    /// Indices into the answer's `texts`.
    pub texts: Vec<usize>,
}

/// The components of one notice section ("Rust crates") that no card names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct ComponentGroup {
    pub title: String,
    /// The section's own words above its list.
    pub intro: String,
    pub components: Vec<Component>,
}

/// A Credits card and its licence texts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CreditEntry {
    #[serde(flatten)]
    pub credit: &'static Credit,
    /// Indices into the answer's `texts`.
    pub texts: Vec<usize>,
}

/// One category's cards, as the Credits & Legal tab shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct CreditEntryGroup {
    pub title: &'static str,
    pub credits: Vec<CreditEntry>,
}

/// Everything the notice says, by component: the cards, the rest by section, and the
/// sections about no component in particular (the disclaimer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct ThirdParty {
    /// The Credits cards, by category in display order.
    pub credits: Vec<CreditEntryGroup>,
    /// What no card names, by the notice's sections.
    pub others: Vec<ComponentGroup>,
    /// Indices into `texts`, headed by their section's title: prose about no component in
    /// particular (the disclaimer), and a section's intro nothing else shows.
    pub notes: Vec<usize>,
    /// Every licence text once, however many components share it.
    pub texts: Vec<NoticeText>,
}

/// A list header's licence id: the `(SPDX)` cargo-about appends, or the whole header (the
/// npm lists name the id alone).
fn licence_id(header: &str) -> &str {
    header.rsplit_once(" (").map_or(header, |(_, id)| id.trim_end_matches(')'))
}

/// `    * name version` in a list, as `(name, version)`.
fn package_line(line: &str) -> Option<(&str, &str)> {
    let (name, version) = line.strip_prefix("    * ")?.rsplit_once(' ')?;
    version.starts_with(|c: char| c.is_ascii_digit()).then_some((name, version))
}

/// "WEB INTERFACE (npm packages …)" as "Web interface (npm packages …)".
fn sentence_case(title: &str) -> String {
    let lower = title.to_lowercase();
    let mut chars = lower.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// Lines joined, without the blank lines around them.
fn paragraph(lines: &[&str]) -> String {
    let start = lines.iter().position(|line| !line.trim().is_empty()).unwrap_or(lines.len());
    let end = lines.iter().rposition(|line| !line.trim().is_empty()).map_or(start, |last| last + 1);
    lines[start..end].join("\n")
}

struct Block<'a> {
    header: &'a str,
    packages: Vec<(&'a str, &'a str)>,
    text: String,
}

/// What a section holds: package lists (generated), `* ` notes (hand-written), or prose alone.
enum Body<'a> {
    Lists(Vec<Block<'a>>),
    Notes(Vec<String>),
    Prose(String),
}

struct Section<'a> {
    title: String,
    intro: String,
    body: Body<'a>,
}

fn sections(notice: &str) -> Vec<Section<'_>> {
    let lines: Vec<&str> = notice.lines().collect();
    let starts: Vec<usize> = (0..lines.len().saturating_sub(2))
        .filter(|&i| lines[i] == SECTION_RULE && lines[i + 2] == SECTION_RULE)
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(n, &start)| {
            let end = starts.get(n + 1).copied().unwrap_or(lines.len());
            section(lines[start + 1], &lines[start + 3..end])
        })
        .collect()
}

fn section<'a>(title: &str, lines: &[&'a str]) -> Section<'a> {
    let title = sentence_case(title);
    let block_starts: Vec<usize> = (0..lines.len().saturating_sub(1))
        .filter(|&i| lines[i] == BLOCK_RULE && lines[i + 1].ends_with(BLOCK_HEADER))
        .collect();
    if let Some(&first) = block_starts.first() {
        let blocks = block_starts
            .iter()
            .enumerate()
            .map(|(n, &start)| block(&lines[start + 1..block_starts.get(n + 1).copied().unwrap_or(lines.len())]))
            .collect();
        return Section { title, intro: paragraph(&lines[..first]), body: Body::Lists(blocks) };
    }
    let note_starts: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].starts_with("* ")).collect();
    let Some(&first) = note_starts.first() else {
        return Section { title, intro: String::new(), body: Body::Prose(paragraph(lines)) };
    };
    let notes = note_starts
        .iter()
        .enumerate()
        .map(|(n, &start)| paragraph(&lines[start..note_starts.get(n + 1).copied().unwrap_or(lines.len())]))
        .collect();
    Section { title, intro: paragraph(&lines[..first]), body: Body::Notes(notes) }
}

/// A list block from its header line on: the packages under it, then its licence text.
fn block<'a>(lines: &[&'a str]) -> Block<'a> {
    let header = lines[0].trim_end_matches(BLOCK_HEADER);
    let packages: Vec<_> = lines[1..].iter().map_while(|line| package_line(line)).collect();
    let text = paragraph(&lines[1 + packages.len()..]);
    Block { header, packages, text }
}

/// The package a hand-written note is about, when it says so: "(via fitsio-sys 0.5.7)".
fn via_package(note: &str) -> Option<&str> {
    let after = &note[note.find("(via ")? + "(via ".len()..];
    after.split(|c: char| c.is_whitespace() || c == ')').next().filter(|name| !name.is_empty())
}

#[derive(Default)]
struct Texts {
    texts: Vec<NoticeText>,
    index: HashMap<NoticeText, usize>,
}

impl Texts {
    fn intern(&mut self, heading: &str, body: String) -> usize {
        let text = NoticeText { heading: heading.to_owned(), body };
        if let Some(&at) = self.index.get(&text) {
            return at;
        }
        self.texts.push(text.clone());
        self.index.insert(text, self.texts.len() - 1);
        self.texts.len() - 1
    }
}

/// A package's licences and texts, in the order the notice gives them.
#[derive(Default, Clone)]
struct Licensing {
    licences: Vec<String>,
    texts: Vec<usize>,
}

impl Licensing {
    fn add(&mut self, licence: Option<&str>, text: Option<usize>) {
        if let Some(id) = licence.filter(|id| !self.licences.iter().any(|known| known == id)) {
            self.licences.push(id.to_owned());
        }
        if let Some(text) = text.filter(|text| !self.texts.contains(text)) {
            self.texts.push(text);
        }
    }
}

/// Every package the notice lists, with the licence ids it is listed under: read from the same
/// lists `third_party` reads, so the Credits check and the tab agree on what a package is.
pub fn notice_packages(notice: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let mut packages: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for section in sections(notice) {
        let Body::Lists(blocks) = section.body else { continue };
        for block in blocks {
            for (name, _) in block.packages {
                packages.entry(name).or_default().insert(licence_id(block.header));
            }
        }
    }
    packages
}

/// Lines of the notice About never shows, which each edition's test holds to none: a line the
/// reading drops is a notice nobody sees (the catalogs' "not part of the application download"
/// was one). Only texts some row points at count; rules, section titles, list headers and
/// package lines are shown as fields, so they are not looked for.
pub fn unshown_lines<'a>(notice: &'a str, shown: &ThirdParty) -> Vec<&'a str> {
    let used: BTreeSet<usize> = shown
        .credits
        .iter()
        .flat_map(|group| &group.credits)
        .flat_map(|entry| entry.texts.iter().copied())
        .chain(shown.others.iter().flat_map(|group| &group.components).flat_map(|c| c.texts.iter().copied()))
        .chain(shown.notes.iter().copied())
        .collect();
    let mut visible: Vec<&str> = used.iter().filter_map(|&text| shown.texts.get(text)).map(|t| t.body.as_str()).collect();
    visible.extend(shown.others.iter().map(|group| group.intro.as_str()));
    let lines: Vec<&str> = notice.lines().collect();
    let is_title = |i: usize| i > 0 && lines.get(i - 1) == Some(&SECTION_RULE) && lines.get(i + 1) == Some(&SECTION_RULE);
    let is_field = |line: &str| {
        line == SECTION_RULE || line == BLOCK_RULE || line.ends_with(BLOCK_HEADER) || package_line(line).is_some()
    };
    lines
        .iter()
        .enumerate()
        .filter(|&(i, line)| !line.trim().is_empty() && !is_field(line) && !is_title(i))
        .filter(|(_, line)| !visible.iter().any(|body| body.contains(*line)))
        .map(|(_, line)| *line)
        .collect()
}

/// Reads the notice back by component. Every package it lists lands on a card (a `Package`
/// credit) or in its section's group; a note naming its package ("via aws-lc-sys") goes ahead
/// of that package's texts, a note or prose section holding a card's `Notice` phrase on the
/// card, and prose no card quotes (the disclaimer) in `notes`. A claimed note takes its
/// section's intro along ahead of it; an intro neither a group nor a claim shows is a note.
pub fn third_party(notice: &str, groups: &[CreditGroup]) -> ThirdParty {
    let sections = sections(notice);
    let mut texts = Texts::default();
    let listed = listed_packages(&sections, &mut texts);
    let known: BTreeSet<&str> = listed.iter().flat_map(|packages| packages.keys().map(|(name, _)| *name)).collect();
    let claims = claim_notes(&sections, groups, &known, &mut texts);

    // A package's texts: the notes naming it, then its licences, each once.
    let package_texts = |name: &str, licensing: &Licensing| {
        let mut all = claims.via.get(name).cloned().unwrap_or_default();
        for &text in &licensing.texts {
            if !all.contains(&text) {
                all.push(text);
            }
        }
        all
    };
    let mut by_name: HashMap<&str, Licensing> = HashMap::new();
    for ((name, _), licensing) in listed.iter().flat_map(|packages| packages.iter()) {
        let entry = by_name.entry(name).or_default();
        licensing.licences.iter().for_each(|id| entry.add(Some(id), None));
        licensing.texts.iter().for_each(|&text| entry.add(None, Some(text)));
    }
    let credits = groups
        .iter()
        .map(|group| CreditEntryGroup {
            title: group.title,
            credits: group
                .credits
                .iter()
                .map(|&credit| {
                    let texts = match credit.source {
                        Source::Package(name) => by_name.get(name).map(|l| package_texts(name, l)).unwrap_or_default(),
                        Source::Notice(_) => claims.quoted.get(credit.name).cloned().unwrap_or_default(),
                    };
                    CreditEntry { credit, texts }
                })
                .collect(),
        })
        .collect();

    let credited = credited_packages(groups);
    let by_section: Vec<Option<ComponentGroup>> = sections
        .iter()
        .zip(&listed)
        .zip(claims.unclaimed)
        .map(|((section, packages), notes)| {
            let packages = packages.iter().filter(|((name, _), _)| !credited.contains(name)).map(
                |(&(name, version), licensing)| Component {
                    name: name.to_owned(),
                    version: Some(version.to_owned()),
                    licences: licensing.licences.clone(),
                    texts: package_texts(name, licensing),
                },
            );
            let notes = notes.into_iter().map(|(name, text)| Component {
                name,
                version: None,
                licences: Vec::new(),
                texts: vec![text],
            });
            let mut components: Vec<Component> = packages.chain(notes).collect();
            components.sort_by_key(|component| component.name.to_lowercase());
            (!components.is_empty())
                .then(|| ComponentGroup { title: section.title.clone(), intro: section.intro.clone(), components })
        })
        .collect();
    let mut notes = claims.notes;
    for ((section, group), intro_shown) in sections.iter().zip(&by_section).zip(claims.intro_shown) {
        if group.is_none() && !intro_shown && !section.intro.is_empty() {
            notes.push(texts.intern(&section.title, section.intro.clone()));
        }
    }
    let others = by_section.into_iter().flatten().collect();
    ThirdParty { credits, others, notes, texts: texts.texts }
}

/// Each section's listed packages by (name, version): two versions of a crate are two rows.
fn listed_packages<'a>(sections: &[Section<'a>], texts: &mut Texts) -> Vec<BTreeMap<(&'a str, &'a str), Licensing>> {
    sections
        .iter()
        .map(|section| {
            let mut packages: BTreeMap<(&str, &str), Licensing> = BTreeMap::new();
            if let Body::Lists(blocks) = &section.body {
                for block in blocks {
                    let text = texts.intern(block.header, block.text.clone());
                    for &(name, version) in &block.packages {
                        packages.entry((name, version)).or_default().add(Some(licence_id(block.header)), Some(text));
                    }
                }
            }
            packages
        })
        .collect()
}

/// Where each hand-written note and prose section goes.
struct Claims<'a> {
    /// Notes naming a listed package, by package.
    via: HashMap<&'a str, Vec<usize>>,
    /// Notes and prose holding a card's phrase, by card name.
    quoted: HashMap<&'static str, Vec<usize>>,
    /// Per section, the notes nobody claims, named by their first line.
    unclaimed: Vec<Vec<(String, usize)>>,
    /// Prose sections nobody claims.
    notes: Vec<usize>,
    /// Per section, whether a claimed note took its intro along.
    intro_shown: Vec<bool>,
}

fn claim_notes<'a>(
    sections: &'a [Section<'_>],
    groups: &[CreditGroup],
    known: &BTreeSet<&str>,
    texts: &mut Texts,
) -> Claims<'a> {
    let mut claims = Claims {
        via: HashMap::new(),
        quoted: HashMap::new(),
        unclaimed: Vec::new(),
        notes: Vec::new(),
        intro_shown: Vec::new(),
    };
    for section in sections {
        let mut unclaimed = Vec::new();
        let mut intro_shown = false;
        let (pieces, prose): (Vec<&String>, bool) = match &section.body {
            Body::Lists(_) => (Vec::new(), false),
            Body::Notes(notes) => (notes.iter().collect(), false),
            Body::Prose(prose) => (vec![prose], true),
        };
        for piece in pieces {
            let text = texts.intern(&section.title, piece.clone());
            let quoting = quoting_credits(groups, piece);
            let via = via_package(piece).filter(|name| known.contains(name));
            if via.is_none() && quoting.is_empty() {
                if prose {
                    claims.notes.push(text);
                } else {
                    let name = piece.lines().next().unwrap_or_default().trim_start_matches("* ").to_owned();
                    unclaimed.push((name, text));
                }
                continue;
            }
            // Shown away from its section, the note keeps the words its section puts above it.
            let intro = (!section.intro.is_empty()).then(|| texts.intern(&section.title, section.intro.clone()));
            intro_shown |= intro.is_some();
            let claim = |list: &mut Vec<usize>| {
                for at in intro.into_iter().chain([text]) {
                    if !list.contains(&at) {
                        list.push(at);
                    }
                }
            };
            match via {
                Some(package) => claim(claims.via.entry(package).or_default()),
                None => quoting.into_iter().for_each(|name| claim(claims.quoted.entry(name).or_default())),
            }
        }
        claims.unclaimed.push(unclaimed);
        claims.intro_shown.push(intro_shown);
    }
    claims
}

fn credited_packages(groups: &[CreditGroup]) -> BTreeSet<&'static str> {
    groups
        .iter()
        .flat_map(|group| &group.credits)
        .filter_map(|credit| match credit.source {
            Source::Package(name) => Some(name),
            Source::Notice(_) => None,
        })
        .collect()
}

/// The cards whose `Notice` phrase a note or prose section holds.
fn quoting_credits(groups: &[CreditGroup], piece: &str) -> Vec<&'static str> {
    groups
        .iter()
        .flat_map(|group| &group.credits)
        .filter(|credit| matches!(credit.source, Source::Notice(phrase) if piece.contains(phrase)))
        .map(|credit| credit.name)
        .collect()
}

/// A notice's shapes, for tests here and in `credits`.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{BLOCK_RULE, SECTION_RULE};

    pub(crate) fn section(title: &str, body: &str) -> String {
        format!("{SECTION_RULE}\n{title}\n{SECTION_RULE}\n{body}\n")
    }

    pub(crate) fn block(header: &str, packages: &[&str], text: &str) -> String {
        let list: String = packages.iter().map(|package| format!("    * {package}\n")).collect();
        format!("{BLOCK_RULE}\n{header}, used by:\n{list}\n{text}\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{block, section};
    use super::*;
    use crate::credits::{credits_for, COMMUNITY_CREDITS};
    use crate::license_texts::LicenseTexts;

    /// The notice's shapes, small: prose, hand-written notes, generated lists in two sections.
    fn notice() -> String {
        [
            section("DISCLAIMER OF LIABILITY", "Provided AS IS.\n"),
            section(
                "NATIVE LIBRARIES COMPILED INTO THE APPLICATION",
                "Compiled in by the crates below.\n\n* CFITSIO (via fitsio-sys\n  0.5.7)\n  CFITSIO License.\n\
                 * The Rust standard library\n  MIT or Apache.\n* Unlisted thing\n  Its own words.\n",
            ),
            section("EXTERNAL PLATE SOLVER", "Push-To plate-solves with ASTAP, the Astrometric STAcking Program.\n"),
            section("RUST CRATES", "The crates below.\n"),
            block("Apache License 2.0 (Apache-2.0)", &["rayon 1.12.0", "zeta 0.1.0"], "APACHE TEXT"),
            block(
                "MIT License (MIT)",
                &["fitsio-sys 0.5.7", "rayon 1.12.0", "zeta 0.1.0", "zeta 0.2.0"],
                "MIT TEXT\n    * Redistributions must keep this (a line of the text)",
            ),
            section("WEB INTERFACE (npm packages)", "Built from these.\n"),
            block("MIT License (MIT)", &["lz4js 0.2.0"], "MIT TEXT\n    * Redistributions must keep this (a line of the text)"),
        ]
        .concat()
    }

    const CARDS: &[Credit] = &[
        Credit { name: "Rayon", source: Source::Package("rayon"), ..COMMUNITY_CREDITS[2] },
        Credit { name: "CFITSIO", source: Source::Package("fitsio-sys"), ..COMMUNITY_CREDITS[0] },
        Credit { name: "Rust", source: Source::Notice("* The Rust standard library"), ..COMMUNITY_CREDITS[4] },
        Credit { name: "ASTAP", source: Source::Notice("Astrometric STAcking Program"), ..COMMUNITY_CREDITS[4] },
        Credit { name: "Gaia", source: Source::Notice("with ASTAP"), ..COMMUNITY_CREDITS[4] },
    ];

    fn read() -> ThirdParty {
        third_party(&notice(), &[CreditGroup { title: "Cards", credits: CARDS.iter().collect() }])
    }

    fn headings(notice: &ThirdParty, texts: &[usize]) -> Vec<String> {
        texts.iter().map(|&text| notice.texts[text].heading.clone()).collect()
    }

    fn card<'a>(notice: &'a ThirdParty, name: &str) -> &'a CreditEntry {
        notice.credits[0].credits.iter().find(|entry| entry.credit.name == name).unwrap()
    }

    #[test]
    fn a_credited_package_carries_every_licence_it_is_listed_under() {
        let notice = read();
        let rayon = card(&notice, "Rayon");
        assert_eq!(headings(&notice, &rayon.texts), ["Apache License 2.0 (Apache-2.0)", "MIT License (MIT)"]);
        assert_eq!(notice.texts[rayon.texts[0]].body, "APACHE TEXT");
    }

    // "(via fitsio-sys" names the package even with its version wrapped onto the next line.
    #[test]
    fn a_note_naming_its_package_comes_first_in_that_packages_texts() {
        let notice = read();
        let cfitsio = card(&notice, "CFITSIO");
        let native = "Native libraries compiled into the application";
        assert_eq!(headings(&notice, &cfitsio.texts), [native, native, "MIT License (MIT)"]);
        assert!(notice.texts[cfitsio.texts[1]].body.starts_with("* CFITSIO (via fitsio-sys\n  0.5.7)"));
    }

    #[test]
    fn a_card_quoting_a_note_or_a_prose_section_carries_it() {
        let notice = read();
        let rust = card(&notice, "Rust");
        assert_eq!(notice.texts[rust.texts[1]].body, "* The Rust standard library\n  MIT or Apache.");
        // Two cards quoting one section share its one text.
        assert_eq!(card(&notice, "ASTAP").texts, card(&notice, "Gaia").texts);
        assert_eq!(headings(&notice, &card(&notice, "ASTAP").texts), ["External plate solver"]);
    }

    /// Away from its section a note still says what its section says of it: the catalogs'
    /// "not part of the application download" was shown nowhere once both had cards.
    #[test]
    fn a_claimed_note_takes_its_sections_intro_along_once() {
        let notice = read();
        let intro = |entry: &CreditEntry| notice.texts[entry.texts[0]].body.clone();
        assert_eq!(intro(card(&notice, "CFITSIO")), "Compiled in by the crates below.");
        assert_eq!(card(&notice, "CFITSIO").texts[0], card(&notice, "Rust").texts[0]);
        // A prose section has no intro of its own: it is all one text.
        assert_eq!(card(&notice, "ASTAP").texts.len(), 1);

        let two_notes = section("FONTS", "Both fonts.\n\n* Inter\n  OFL.\n* Inter Display\n  OFL too.\n");
        const INTER: Credit = Credit { name: "Inter", source: Source::Notice("* Inter"), ..COMMUNITY_CREDITS[4] };
        let read = third_party(&two_notes, &[CreditGroup { title: "Cards", credits: vec![&INTER] }]);
        let bodies: Vec<_> = read.credits[0].credits[0].texts.iter().map(|&text| read.texts[text].body.as_str()).collect();
        assert_eq!(bodies, ["Both fonts.", "* Inter\n  OFL.", "* Inter Display\n  OFL too."]);
    }

    /// A list section whose every package is on a card has no group to carry its intro.
    #[test]
    fn an_intro_nothing_else_shows_is_a_note() {
        let notice = [
            section("WEB INTERFACE (npm packages)", "Built from these.\n"),
            block("MIT", &["rayon 1.12.0"], "MIT TEXT"),
        ]
        .concat();
        let read = third_party(&notice, &[CreditGroup { title: "Cards", credits: CARDS.iter().collect() }]);
        assert!(read.others.is_empty());
        let notes: Vec<_> = read.notes.iter().map(|&text| read.texts[text].clone()).collect();
        assert_eq!(notes, [NoticeText { heading: "Web interface (npm packages)".to_owned(), body: "Built from these.".to_owned() }]);
        assert!(unshown_lines(&notice, &read).is_empty());
    }

    #[test]
    fn the_rest_is_listed_by_section_one_row_per_version() {
        let notice = read();
        let titles: Vec<_> = notice.others.iter().map(|group| group.title.as_str()).collect();
        assert_eq!(titles, ["Native libraries compiled into the application", "Rust crates", "Web interface (npm packages)"]);

        let rust = &notice.others[1];
        assert_eq!(rust.intro, "The crates below.");
        let rows: Vec<_> = rust.components.iter().map(|c| (c.name.as_str(), c.version.as_deref(), c.licences.clone())).collect();
        assert_eq!(rows, [
            ("zeta", Some("0.1.0"), vec!["Apache-2.0".to_owned(), "MIT".to_owned()]),
            ("zeta", Some("0.2.0"), vec!["MIT".to_owned()]),
        ]);
        // An indented `* ` line under the list is the text's, not a package.
        assert!(notice.texts[rust.components[1].texts[0]].body.ends_with("(a line of the text)"));
    }

    #[test]
    fn a_note_nobody_claims_is_a_row_of_its_section() {
        let notice = read();
        let native = &notice.others[0];
        assert_eq!(native.intro, "Compiled in by the crates below.");
        assert_eq!(native.components.len(), 1);
        let row = &native.components[0];
        assert_eq!((row.name.as_str(), row.version.as_deref()), ("Unlisted thing", None));
        assert_eq!(notice.texts[row.texts[0]].body, "* Unlisted thing\n  Its own words.");
    }

    #[test]
    fn prose_nobody_quotes_is_a_note() {
        let notice = read();
        assert_eq!(notice.notes.len(), 1);
        assert_eq!(notice.texts[notice.notes[0]], NoticeText {
            heading: "Disclaimer of liability".to_owned(),
            body: "Provided AS IS.".to_owned(),
        });
    }

    #[test]
    fn a_text_shared_by_sections_travels_once() {
        let notice = read();
        let lz4js = &notice.others[2].components[0];
        assert_eq!(lz4js.texts, notice.others[1].components[1].texts);
        // Disclaimer, the native intro and three notes, the plate solver, Apache and MIT.
        assert_eq!(notice.texts.len(), 8);
    }

    /// Only the runs right below a header after a rule are lists: neither a bullet inside a
    /// licence text nor a header-shaped line in prose is a package.
    #[test]
    fn notice_packages_reads_only_the_lists_and_their_licence_ids() {
        let notice = [section("DISCLAIMER", "Not a list, used by:\n    * ghost 1.0.0\n"), notice()].concat();
        let packages = notice_packages(&notice);
        let ids = |name: &str| packages[name].iter().copied().collect::<Vec<_>>();
        assert_eq!(packages.keys().copied().collect::<Vec<_>>(), ["fitsio-sys", "lz4js", "rayon", "zeta"]);
        assert_eq!(ids("rayon"), ["Apache-2.0", "MIT"]);
        assert_eq!(ids("lz4js"), ["MIT"]);
    }

    #[test]
    fn unshown_lines_finds_what_no_shown_text_holds() {
        let notice = notice();
        let mut read = read();
        assert_eq!(unshown_lines(&notice, &read), Vec::<&str>::new());

        // A text no row points at is not shown, however it travels.
        read.notes.clear();
        assert_eq!(unshown_lines(&notice, &read), ["Provided AS IS."]);
        read.others.retain(|group| group.title != "Rust crates");
        assert_eq!(unshown_lines(&notice, &read), ["Provided AS IS.", "The crates below."]);
    }

    #[test]
    fn helpers_read_the_notices_wording() {
        assert_eq!(sentence_case("WEB INTERFACE (npm packages)"), "Web interface (npm packages)");
        assert_eq!(sentence_case(""), "");
        assert_eq!(via_package("* libjpeg-turbo (via turbojpeg-sys 1.2.0)"), Some("turbojpeg-sys"));
        assert_eq!(via_package("* AWS-LC (via aws-lc-sys\n  0.44.0)"), Some("aws-lc-sys"));
        assert_eq!(via_package("* Inter (embedded in the user manual)"), None);
        assert_eq!(paragraph(&["", "  ", "a", "", "  b", ""]), "a\n\n  b");
        assert_eq!(paragraph(&["", ""]), "");
        assert_eq!(licence_id("MIT License (MIT)"), "MIT");
        assert_eq!(licence_id("MIT"), "MIT");
        assert_eq!(package_line("    * @vue/shared 3.5.44"), Some(("@vue/shared", "3.5.44")));
        assert_eq!(package_line("    * Redistributions must keep this"), None);
    }

    /// The real notice, end to end: nothing it lists is lost, and every text is used.
    #[test]
    fn communitys_notice_is_listed_in_full() {
        let texts = LicenseTexts::COMMUNITY;
        let notice = third_party(texts.third_party, &credits_for(texts.credits));
        for entry in notice.credits.iter().flat_map(|group| &group.credits) {
            assert!(!entry.texts.is_empty(), "{} has no licence text", entry.credit.name);
        }
        let shown: BTreeSet<&str> = notice
            .credits
            .iter()
            .flat_map(|group| &group.credits)
            .filter_map(|entry| match entry.credit.source {
                Source::Package(name) => Some(name),
                Source::Notice(_) => None,
            })
            .chain(notice.others.iter().flat_map(|group| &group.components).map(|c| c.name.as_str()))
            .collect();
        let listed: BTreeSet<&str> = notice_packages(texts.third_party).into_keys().collect();
        assert!(listed.is_subset(&shown), "missing: {:?}", listed.difference(&shown).collect::<Vec<_>>());

        let used: BTreeSet<usize> = notice
            .credits
            .iter()
            .flat_map(|group| &group.credits)
            .flat_map(|entry| entry.texts.iter().copied())
            .chain(notice.others.iter().flat_map(|group| &group.components).flat_map(|c| c.texts.iter().copied()))
            .chain(notice.notes.iter().copied())
            .collect();
        assert_eq!(used, (0..notice.texts.len()).collect(), "a text no row shows, or an index past the end");
        assert!(notice.texts.iter().all(|text| !text.body.is_empty()));
        let unshown = unshown_lines(texts.third_party, &notice);
        assert!(unshown.is_empty(), "lines About never shows:\n{}", unshown.join("\n"));

        // Every native library is on a card, so that section has no rows of its own.
        let titles: Vec<_> = notice.others.iter().map(|group| group.title.as_str()).collect();
        assert_eq!(titles, [
            "Rust crates",
            "Web interface (npm packages bundled into the application)",
            "User manual (npm packages bundled into the application)",
        ]);
    }
}
