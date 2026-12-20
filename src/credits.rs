//! The About dialog's Credits: the software and data the app is built on, grouped by category.
//! The list is hand-written, so every entry names what the edition's generated notice
//! (`licenses.txt`) lists it as, and `notice_mismatches` holds the two together: the old
//! hand-written notice kept naming crates long after they were dropped. Pro hands its own
//! entries in through `LicenseTexts::credits`; `credits_for` puts Community's beside them, and
//! `notice::third_party` hands each card its licence texts.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use crate::notice::{notice_packages, third_party};

/// Display order is declaration order, so Pro's own categories (the first two) lead; one enum
/// orders both editions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    PlateSolving,
    SkyCatalogs,
    ImageFormats,
    Processing,
    Server,
    WebInterface,
    Fonts,
}

impl Category {
    pub fn title(self) -> &'static str {
        match self {
            Category::PlateSolving => "Plate solving & star data",
            Category::SkyCatalogs => "Sky catalogs",
            Category::ImageFormats => "Image formats",
            Category::Processing => "Image processing",
            Category::Server => "Server & runtime",
            Category::WebInterface => "Web interface & manual",
            Category::Fonts => "Fonts",
        }
    }
}

/// How the notice names an entry, which is what `notice_mismatches` looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A crate or npm package in the notice's lists ("rayon", "fitsio-sys", "@vue/runtime-core").
    Package(&'static str),
    /// Data, an external program or a font: words the notice's hand-written part names it by.
    Notice(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
pub struct Credit {
    #[serde(skip)]
    pub category: Category,
    pub name: &'static str,
    pub by: &'static str,
    pub url: &'static str,
    /// SPDX ids; for a package, ones the notice lists it under. Empty where none applies.
    pub licences: &'static [&'static str],
    pub used_for: &'static str,
    #[serde(skip)]
    pub source: Source,
    /// Wording a licensor asks to be shown verbatim (ESA's for Gaia).
    pub acknowledgement: Option<&'static str>,
}

/// One category's entries; `notice::third_party` adds their licence texts for the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditGroup {
    pub title: &'static str,
    pub credits: Vec<&'static Credit>,
}

/// Community's entries, which every edition shows. Only what ships, plus the standard library.
pub const COMMUNITY_CREDITS: &[Credit] = &[
    Credit {
        category: Category::ImageFormats,
        name: "CFITSIO",
        by: "HEASARC, NASA Goddard Space Flight Center",
        url: "https://heasarc.gsfc.nasa.gov/fitsio/",
        licences: &["CFITSIO", "Zlib"],
        used_for: "Reads and writes FITS frames and stacks",
        source: Source::Package("fitsio-sys"),
        acknowledgement: None,
    },
    Credit {
        category: Category::ImageFormats,
        name: "libjpeg-turbo",
        by: "The libjpeg-turbo Project and the Independent JPEG Group",
        url: "https://libjpeg-turbo.org/",
        licences: &["IJG", "BSD-3-Clause"],
        used_for: "Encodes the live view stream",
        source: Source::Package("turbojpeg-sys"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Processing,
        name: "Rayon",
        by: "Niko Matsakis, Josh Stone and contributors",
        url: "https://github.com/rayon-rs/rayon",
        licences: &["MIT"],
        used_for: "Spreads stacking and rendering over every core",
        source: Source::Package("rayon"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Processing,
        name: "wide",
        by: "Lokathor and contributors",
        url: "https://github.com/Lokathor/wide",
        licences: &["MIT"],
        used_for: "SIMD for the per-pixel kernels",
        source: Source::Package("wide"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Server,
        name: "Rust standard library",
        by: "The Rust Project Contributors",
        url: "https://www.rust-lang.org/",
        licences: &["MIT", "Apache-2.0"],
        used_for: "The language the application is written in",
        source: Source::Notice("* The Rust standard library"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Server,
        name: "Tokio",
        by: "Tokio contributors",
        url: "https://tokio.rs/",
        licences: &["MIT"],
        used_for: "Runs the server and the capture tasks",
        source: Source::Package("tokio"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Server,
        name: "axum",
        by: "Tokio contributors",
        url: "https://github.com/tokio-rs/axum",
        licences: &["MIT"],
        used_for: "Serves the web interface, its API and live streams",
        source: Source::Package("axum"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Server,
        name: "Serde",
        by: "Erick Tryzelaar, David Tolnay and contributors",
        url: "https://serde.rs/",
        licences: &["MIT"],
        used_for: "Settings files and the API's JSON",
        source: Source::Package("serde"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Server,
        name: "tracing",
        by: "Tokio contributors",
        url: "https://github.com/tokio-rs/tracing",
        licences: &["MIT"],
        used_for: "Logs and stage timings",
        source: Source::Package("tracing"),
        acknowledgement: None,
    },
    Credit {
        category: Category::WebInterface,
        name: "Vue.js",
        by: "Evan You and Vue contributors",
        url: "https://vuejs.org/",
        licences: &["MIT"],
        used_for: "The browser interface",
        source: Source::Package("@vue/runtime-core"),
        acknowledgement: None,
    },
    Credit {
        category: Category::WebInterface,
        name: "VitePress",
        by: "Evan You and VitePress contributors",
        url: "https://vitepress.dev/",
        licences: &["MIT"],
        used_for: "The user manual",
        source: Source::Package("vitepress"),
        acknowledgement: None,
    },
    Credit {
        category: Category::Fonts,
        name: "Inter",
        by: "The Inter Project Authors",
        url: "https://rsms.me/inter/",
        licences: &["OFL-1.1"],
        used_for: "The user manual's typeface",
        source: Source::Notice("* Inter (embedded in the user manual)"),
        acknowledgement: None,
    },
];

/// Community's entries and the edition's, by category; within one, Community's first, each
/// list in its own order (so Pro decides that ASTAP precedes Gaia). Empty categories are left out.
pub fn credits_for(edition: &'static [Credit]) -> Vec<CreditGroup> {
    let mut all: Vec<&'static Credit> = COMMUNITY_CREDITS.iter().chain(edition).collect();
    all.sort_by_key(|credit| credit.category);
    all.chunk_by(|a, b| a.category == b.category)
        .map(|run| CreditGroup { title: run[0].category.title(), credits: run.to_vec() })
        .collect()
}

/// How the notice's hand-written part words a licence a `Notice` card names, matched across
/// line breaks: those cards' licences are checked against the text they quote, as a package's
/// are against its lists. An id missing here is a problem of its own, so the table grows with
/// the cards rather than letting one through unchecked.
const NOTICE_WORDING: &[(&str, &str)] = &[
    ("Apache-2.0", "Apache License 2.0"),
    ("CC-BY-NC-3.0-IGO", "CC BY-NC 3.0 IGO"),
    ("CC-BY-SA-2.5", "CC BY-SA 2.5"),
    ("CC-BY-SA-4.0", "CC BY-SA 4.0"),
    ("MIT", "MIT License"),
    ("MPL-2.0", "Mozilla Public License 2.0"),
    ("OFL-1.1", "Open Font License, Version 1.1"),
];

/// What keeps the credits honest against the edition's notice, one line per problem: a package
/// it does not list (or a licence it does not list it under), a phrase it does not contain or a
/// licence the text it quotes never words, a name given twice, a link that is not https.
pub fn notice_mismatches(groups: &[CreditGroup], notice: &str) -> Vec<String> {
    let packages = notice_packages(notice);
    let quoted = quoted_words(groups, notice);
    let mut names = BTreeSet::new();
    let mut problems = Vec::new();
    for credit in credits(groups) {
        let name = credit.name;
        if !names.insert(name) {
            problems.push(format!("{name}: credited twice"));
        }
        if !credit.url.starts_with("https://") {
            problems.push(format!("{name}: {} is not https", credit.url));
        }
        match credit.source {
            Source::Package(package) => match packages.get(package) {
                None => problems.push(format!("{name}: the notice lists no package {package}")),
                Some(listed) => problems.extend(
                    credit.licences.iter().filter(|id| !listed.contains(*id)).map(|id| {
                        format!("{name}: the notice lists {package} under {listed:?}, not {id}")
                    }),
                ),
            },
            Source::Notice(phrase) if !notice.contains(phrase) => {
                problems.push(format!("{name}: the notice never says {phrase:?}"));
            }
            Source::Notice(_) => {
                let words = quoted.get(name).map_or("", String::as_str);
                problems.extend(credit.licences.iter().filter_map(|id| {
                    match NOTICE_WORDING.iter().find(|(known, _)| known == id) {
                        None => Some(format!("{name}: no notice wording for {id}")),
                        Some((_, wording)) if !words.contains(wording) => {
                            Some(format!("{name}: the text it quotes never says {wording:?} ({id})"))
                        }
                        Some(_) => None,
                    }
                }));
            }
        }
        if credit.licences.is_empty() && matches!(credit.source, Source::Package(_)) {
            problems.push(format!("{name}: a package names its licence"));
        }
    }
    problems
}

fn credits<'a>(groups: &'a [CreditGroup]) -> impl Iterator<Item = &'static Credit> + 'a {
    groups.iter().flat_map(|group| group.credits.iter().copied())
}

/// Each card's texts as About shows them, whitespace folded so a wording wrapped across lines
/// ("Apache\n  License 2.0") still matches.
fn quoted_words(groups: &[CreditGroup], notice: &str) -> HashMap<&'static str, String> {
    let read = third_party(notice, groups);
    read.credits
        .iter()
        .flat_map(|group| &group.credits)
        .map(|entry| {
            let bodies = entry.texts.iter().map(|&text| read.texts[text].body.as_str());
            (entry.credit.name, bodies.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::license_texts::LicenseTexts;
    use crate::notice::fixture::{block, section};

    /// A note wording two licences across a line break, and three lists.
    fn notice() -> String {
        [
            section("NATIVE", "* The Rust standard library\n  MIT License or Apache\n  License 2.0.\n"),
            section("RUST CRATES", ""),
            block("MIT License (MIT)", &["rayon 1.12.0", "wide 1.6.1"], "MIT TEXT"),
            block("Apache License 2.0 (Apache-2.0)", &["rayon 1.12.0"], "APACHE TEXT"),
            section("WEB INTERFACE", ""),
            block("MIT", &["@vue/runtime-core 3.5.44"], "MIT TEXT"),
        ]
        .concat()
    }

    #[test]
    fn community_credits_match_the_community_notice() {
        let problems = notice_mismatches(&credits_for(&[]), LicenseTexts::COMMUNITY.third_party);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn community_credits_leave_plate_solving_and_catalogs_to_pro() {
        let titles: Vec<_> = credits_for(&[]).iter().map(|group| group.title).collect();
        assert_eq!(
            titles,
            ["Image formats", "Image processing", "Server & runtime", "Web interface & manual", "Fonts"]
        );
    }

    #[test]
    fn an_edition_category_comes_first_and_a_shared_one_lists_community_first() {
        const EDITION: &[Credit] = &[
            Credit { category: Category::Processing, name: "Mine", ..COMMUNITY_CREDITS[0] },
            Credit { category: Category::PlateSolving, name: "First", ..COMMUNITY_CREDITS[0] },
            Credit { category: Category::PlateSolving, name: "Second", ..COMMUNITY_CREDITS[0] },
        ];
        let groups = credits_for(EDITION);
        let names = |title: &str| -> Vec<&str> {
            let group = groups.iter().find(|group| group.title == title).unwrap();
            group.credits.iter().map(|credit| credit.name).collect()
        };
        assert_eq!(groups[0].title, "Plate solving & star data");
        assert_eq!(names("Plate solving & star data"), ["First", "Second"]);
        assert_eq!(names("Image processing"), ["Rayon", "wide", "Mine"]);
    }

    #[test]
    fn notice_mismatches_names_every_kind_of_drift() {
        const BAD: &[Credit] = &[
            Credit { name: "Gone", source: Source::Package("playerone-sdk"), ..COMMUNITY_CREDITS[2] },
            Credit { name: "Wrong licence", licences: &["GPL-3.0"], ..COMMUNITY_CREDITS[2] },
            Credit { name: "Unnamed", source: Source::Notice("* ASTAP"), ..COMMUNITY_CREDITS[4] },
            Credit { name: "Plain", url: "http://example.org/", ..COMMUNITY_CREDITS[3] },
            Credit { name: "Plain", ..COMMUNITY_CREDITS[3] },
            Credit { name: "No licence", licences: &[], ..COMMUNITY_CREDITS[3] },
            Credit { name: "Wrapped", ..COMMUNITY_CREDITS[4] },
            Credit { name: "Drifted", licences: &["MIT", "MPL-2.0"], ..COMMUNITY_CREDITS[4] },
            Credit { name: "Unworded", licences: &["WTFPL"], ..COMMUNITY_CREDITS[4] },
        ];
        let groups = vec![CreditGroup { title: "", credits: BAD.iter().collect() }];
        let problems = notice_mismatches(&groups, &notice());
        assert_eq!(
            problems,
            [
                "Gone: the notice lists no package playerone-sdk",
                "Wrong licence: the notice lists rayon under {\"Apache-2.0\", \"MIT\"}, not GPL-3.0",
                "Unnamed: the notice never says \"* ASTAP\"",
                "Plain: http://example.org/ is not https",
                "Plain: credited twice",
                "No licence: a package names its licence",
                "Drifted: the text it quotes never says \"Mozilla Public License 2.0\" (MPL-2.0)",
                "Unworded: no notice wording for WTFPL",
            ]
        );
    }
}
