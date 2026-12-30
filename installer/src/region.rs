//! Build the three offline pickers once. Only the installed locale, XKB
//! and time zone catalogs determine which codes the installer can submit.
use std::{collections::HashMap, fs};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Language,
    Keyboard,
    Zone,
}

impl Kind {
    pub fn default_code(self) -> &'static str {
        match self {
            Self::Language => "en_US",
            Self::Keyboard => "us",
            Self::Zone => "UTC",
        }
    }
}

pub struct Choice {
    pub code: String,
    pub label: String,
    search: String,
    country: String,
    aliases: String,
    priority: usize,
}

// Setup starts on a US keymap. Make the accents in the English catalogs
// searchable with plain ASCII and treat en-GB, en_GB and en GB alike.
fn terms(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'å' | 'Å' => 'a',
            'ç' => 'c',
            'é' => 'e',
            'ô' => 'o',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => ' ',
        })
        .collect()
}

impl Choice {
    fn new(code: &str, label: String, country: &str, aliases: &str) -> Self {
        let alternate = match country {
            "GB" => "uk british great britain united kingdom",
            "US" => "usa",
            _ => "",
        };
        Self {
            code: code.into(),
            search: terms(&format!("{label} {code} {country} {alternate}")),
            country: country.to_owned(),
            aliases: terms(aliases),
            priority: 0,
            label,
        }
    }
}

pub struct Region {
    languages: Vec<Choice>,
    keyboards: Vec<Choice>,
    zones: Vec<Choice>,
}

impl Region {
    pub fn load() -> Self {
        let read = |path| fs::read_to_string(path).unwrap_or_default();
        Self::parse(
            &read("/usr/share/i18n/SUPPORTED"),
            &read("/usr/share/X11/xkb/rules/base.lst"),
            &read("/usr/share/zoneinfo/zone.tab"),
            &read("/usr/share/zoneinfo/iso3166.tab"),
            &read("/usr/share/iso-codes/json/iso_639-2.json"),
        )
    }

    fn parse(locales: &str, xkb: &str, tz: &str, countries: &str, iso: &str) -> Self {
        // Display names are optional. Missing translations fall back to codes.
        let countries: HashMap<_, _> = countries
            .lines()
            .filter(|s| !s.starts_with('#'))
            .filter_map(|s| s.split_once('\t'))
            .collect();
        let data: serde_json::Value = serde_json::from_str(iso).unwrap_or_default();
        let names: HashMap<_, _> = data["639-2"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let code = row["alpha_2"]
                    .as_str()
                    .or_else(|| row["alpha_3"].as_str())?;
                Some((code, row["name"].as_str()?))
            })
            .collect();
        let label = |name: &str, country: &str| {
            let country = countries.get(country).copied().unwrap_or(country);
            if terms(country) == terms(name) {
                country.to_owned()
            } else if country == "Britain (UK)" {
                format!("{name} (United Kingdom)")
            } else if country.contains('(') {
                format!("{name}, {country}")
            } else {
                format!("{name} ({country})")
            }
        };

        let mut keyboards = Vec::new();
        if let Some((_, layouts)) = xkb.split_once("! layout") {
            for line in layouts.lines().take_while(|line| !line.starts_with('!')) {
                let Some(code) = line.split_whitespace().next() else {
                    continue;
                };
                let name = line.trim_start()[code.len()..].trim();
                let country = code.to_ascii_uppercase();
                let alias = countries.get(country.as_str()).copied().unwrap_or_default();
                keyboards.push(Choice::new(code, name.into(), &country, alias));
            }
        }

        let mut languages = Vec::new();
        for code in locales
            .lines()
            .filter_map(|s| s.strip_suffix(".UTF-8 UTF-8"))
        {
            let (lang, country) = code.split_once('_').unwrap_or((code, ""));
            let (name, aliases) = match names.get(lang) {
                Some(name) => {
                    let (name, aliases) = name.split_once(';').unwrap_or((name, ""));
                    (label(name, country), aliases)
                }
                None => (code.to_owned(), ""),
            };
            // Break ties using local names already available on the medium.
            // For example, prefer Swedish (Sweden) to Swedish (Finland).
            let mut choice = Choice::new(code, name, country, aliases);
            choice.priority = if lang.eq_ignore_ascii_case(country) {
                0
            } else if keyboards.iter().any(|k| {
                k.code.eq_ignore_ascii_case(country)
                    && k.label.split(" (").next() == choice.label.split(" (").next()
            }) {
                1
            } else {
                2
            };
            languages.push(choice);
        }

        let mut zones = vec![Choice::new(
            "UTC",
            "Coordinated Universal Time".into(),
            "",
            "GMT",
        )];
        for line in tz.lines().filter(|s| !s.starts_with('#')) {
            let mut columns = line.split('\t');
            let (Some(country), Some(code)) = (columns.next(), columns.nth(1)) else {
                continue;
            };
            let city = code.rsplit('/').next().unwrap().replace('_', " ");
            // The final zone.tab column includes local names such as Beijing
            // Time for Asia/Shanghai and regional names such as Queensland.
            let notes = columns.next().unwrap_or_default();
            // zone.tab orders each country's zones by geography and population.
            // Retain that order for matches, while browsing alphabetically.
            let mut zone = Choice::new(code, label(&city, country), country, notes);
            zone.priority = zones.len();
            zones.push(zone);
        }

        for (kind, choices) in [
            (Kind::Language, &mut languages),
            (Kind::Keyboard, &mut keyboards),
            (Kind::Zone, &mut zones),
        ] {
            let default = kind.default_code();
            choices
                .sort_by(|a, b| (a.code != default, &a.label).cmp(&(b.code != default, &b.label)));
        }
        Self {
            languages,
            keyboards,
            zones,
        }
    }

    fn choices(&self, kind: Kind) -> &[Choice] {
        match kind {
            Kind::Language => &self.languages,
            Kind::Keyboard => &self.keyboards,
            Kind::Zone => &self.zones,
        }
    }

    pub fn lookup(&self, kind: Kind, code: &str) -> Option<&Choice> {
        self.choices(kind).iter().find(|c| c.code == code)
    }

    pub fn label<'a>(&'a self, kind: Kind, code: &'a str) -> &'a str {
        self.lookup(kind, code).map_or(code, |c| &c.label)
    }

    pub fn search(&self, kind: Kind, query: &str) -> Vec<&Choice> {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return self.choices(kind).iter().collect();
        }
        let query = if kind == Kind::Language {
            query
                .strip_suffix(".utf-8")
                .unwrap_or(&query)
                .replace(['-', ' '], "_")
        } else {
            query
        };
        let words = terms(&query);
        if words.trim().is_empty() {
            return Vec::new();
        }
        let mut matches: Vec<_> = self
            .choices(kind)
            .iter()
            .filter(|c| {
                words
                    .split_ascii_whitespace()
                    .all(|word| c.search.contains(word) || c.aliases.contains(word))
            })
            .collect();
        // Keep exact codes first. Whole words such as US should outrank
        // substrings in Australia, even when the latter sorts earlier.
        matches.sort_by_cached_key(|c| {
            let code = c
                .code
                .get(..query.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(&query));
            (
                !c.code.eq_ignore_ascii_case(&query),
                !code,
                !c.country.eq_ignore_ascii_case(&query),
                !words
                    .split_ascii_whitespace()
                    .all(|word| c.search.split_ascii_whitespace().any(|term| term == word)),
                !c.search.starts_with(&words),
                c.priority,
            )
        });
        matches
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind::*, Region};

    fn fixture() -> Region {
        Region::parse(
            "da_DK.UTF-8 UTF-8\nen_GB.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n\
             de_AT.UTF-8 UTF-8\nde_DE.UTF-8 UTF-8\nfr_FR ISO-8859-1\naa_ER UTF-8",
            "! model\n unknown\n! layout\n dk    Danish\n de    German\n at    German (Austria)\n us    English (US)\n! variant\n other",
            "#ZZ\t0000\tInvalid\nDK\t0000\tEurope/Copenhagen\nUS\t0000\tAmerica/New_York\tEastern",
            "DK\tDenmark\nUS\tUnited States\nGB\tBritain",
            r#"{"639-2":[{"alpha_2":"da","name":"Danish"},{"alpha_2":"en","name":"English"},{"alpha_2":"de","name":"German"}]}"#,
        )
    }

    #[test]
    fn search_returns_canonical_codes_and_friendly_names() {
        let region = fixture();
        for kind in [Language, Keyboard, Zone] {
            assert_eq!(region.search(kind, "")[0].code, kind.default_code());
        }
        assert_eq!(region.search(Language, "DAN")[0].label, "Danish (Denmark)");
        assert_eq!(region.search(Language, "en_gb")[0].code, "en_GB");
        assert_eq!(region.search(Language, "de")[0].code, "de_DE");
        assert_eq!(region.search(Language, "German")[0].code, "de_DE");
        assert_eq!(region.search(Language, "english gb")[0].code, "en_GB");
        assert_eq!(region.search(Language, "English")[0].code, "en_US");
        assert_eq!(region.search(Keyboard, "denmark")[0].code, "dk");
        assert_eq!(region.search(Keyboard, "DE")[0].code, "de");
        for query in ["copEN", "Denmark", "europe/copenhagen", "dk"] {
            assert_eq!(region.search(Zone, query)[0].code, "Europe/Copenhagen");
        }
        assert_eq!(region.search(Zone, "new york")[0].code, "America/New_York");
        assert!(region.search(Zone, "Atlantis").is_empty());
    }

    #[test]
    fn search_accepts_familiar_spellings_but_returns_installed_codes() {
        let region = Region::parse(
            "en_GB.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\nes_US.UTF-8 UTF-8\nnb_NO.UTF-8 UTF-8\nkw_GB.UTF-8 UTF-8",
            "! layout\n gb English (UK)\n us English (US)",
            "GB\t0\tEurope/London\nCN\t0\tAsia/Shanghai\tBeijing Time\n\
             UM\t0\tPacific/Midway\nUS\t0\tAmerica/New_York\tEastern\nUS\t0\tAmerica/Adak\tAlaska\n\
             AU\t0\tAustralia/Adelaide\tSouth Australia",
            "GB\tBritain (UK)\nUS\tUnited States\nCN\tChina\nAU\tAustralia\nNO\tNorway\nUM\tUS minor outlying islands",
            r#"{"639-2":[{"alpha_2":"en","name":"English"},{"alpha_2":"es","name":"Spanish; Castilian"},{"alpha_2":"nb","name":"Norwegian Bokmål"},{"alpha_2":"kw","name":"Cornish"}]}"#,
        );
        for (kind, query, code) in [
            (Language, "en-GB", "en_GB"),
            (Language, "es-US", "es_US"),
            (Language, "es_US.UTF-8", "es_US"),
            (Language, "Castilian", "es_US"),
            (Language, "Bokmal", "nb_NO"),
            (Language, "British English", "en_GB"),
            (Language, "Britain", "en_GB"),
            (Keyboard, "United Kingdom", "gb"),
            (Keyboard, "USA", "us"),
            (Zone, "Beijing", "Asia/Shanghai"),
            (Zone, "US", "America/New_York"),
            (Zone, "USA eastern", "America/New_York"),
            (Zone, "new-york", "America/New_York"),
            (Zone, "uk", "Europe/London"),
        ] {
            let results = region.search(kind, query);
            assert_eq!(
                results.first().map(|c| c.code.as_str()),
                Some(code),
                "{query}"
            );
        }
        assert_eq!(region.label(Language, "en_GB"), "English (United Kingdom)");
        assert_eq!(region.label(Keyboard, "gb"), "English (UK)");
        assert_eq!(region.label(Zone, "Asia/Shanghai"), "Shanghai (China)");
        assert!(region.lookup(Zone, "Beijing").is_none());
    }

    #[test]
    fn labels_avoid_repetition_and_preserve_missing_codes() {
        let region = Region::parse(
            "da_DK.UTF-8 UTF-8",
            "",
            "SG\t0\tAsia/Singapore",
            "SG\tSingapore",
            "",
        );
        assert_eq!(region.label(Zone, "Asia/Singapore"), "Singapore");
        assert_eq!(region.label(Language, "da_DK"), "da_DK");
        assert_eq!(region.label(Keyboard, "dk"), "dk");
        assert!(region.lookup(Keyboard, "dk").is_none());
    }

    #[test]
    fn only_exact_installed_codes_are_valid() {
        let region = fixture();
        for (kind, code) in [
            (Language, "en_gb"),
            (Language, "fr_FR"),
            (Language, "aa_ER"),
            (Keyboard, "unknown"),
            (Keyboard, "other"),
            (Keyboard, "Danish"),
            (Zone, "Invalid"),
            (Zone, "Copenhagen"),
            (Zone, "../etc/shadow"),
        ] {
            assert!(region.lookup(kind, code).is_none());
        }
        let minimal = Region::parse("da_DK.UTF-8 UTF-8", "", "", "", "");
        assert!(minimal.lookup(Language, "da_DK").is_some());
        assert!(minimal.lookup(Language, "en_US").is_none());
        assert!(minimal.lookup(Keyboard, "us").is_none());
        assert!(minimal.lookup(Zone, "UTC").is_some());
    }
}
