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
}

impl Choice {
    fn new(code: &str, label: String, alias: &str) -> Self {
        Self {
            code: code.into(),
            search: format!("{label} {code} {alias}").to_ascii_lowercase(),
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
                Some((code, row["name"].as_str()?.split(';').next()?))
            })
            .collect();
        let label = |name: &str, country: &str| {
            let country = countries.get(country).copied().unwrap_or(country);
            if country.contains('(') {
                format!("{name}, {country}")
            } else {
                format!("{name} ({country})")
            }
        };

        let mut languages = Vec::new();
        for code in locales
            .lines()
            .filter_map(|s| s.strip_suffix(".UTF-8 UTF-8"))
        {
            let name = match code.split_once('_') {
                Some((lang, country)) => label(names.get(lang).copied().unwrap_or(lang), country),
                None => code.to_owned(),
            };
            languages.push(Choice::new(code, name, ""));
        }

        let mut keyboards = Vec::new();
        if let Some((_, layouts)) = xkb.split_once("! layout") {
            for line in layouts.lines().take_while(|line| !line.starts_with('!')) {
                let Some(code) = line.split_whitespace().next() else {
                    continue;
                };
                let name = line.trim_start()[code.len()..].trim();
                let country = countries
                    .get(code.to_ascii_uppercase().as_str())
                    .copied()
                    .unwrap_or_default();
                keyboards.push(Choice::new(code, name.into(), country));
            }
        }

        let mut zones = vec![Choice::new("UTC", "Coordinated Universal Time".into(), "")];
        for line in tz.lines().filter(|s| !s.starts_with('#')) {
            let mut columns = line.split('\t');
            let (Some(country), Some(code)) = (columns.next(), columns.nth(1)) else {
                continue;
            };
            let city = code.rsplit('/').next().unwrap().replace('_', " ");
            zones.push(Choice::new(code, label(&city, country), country));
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

    pub fn search(&self, kind: Kind, query: &str) -> Vec<&Choice> {
        let query = query.trim().to_ascii_lowercase();
        let mut matches: Vec<_> = self
            .choices(kind)
            .iter()
            .filter(|c| {
                query
                    .split_ascii_whitespace()
                    .all(|word| c.search.contains(word))
            })
            .collect();
        if !query.is_empty() {
            // Prefer codes to substrings and e.g. de_DE to de_AT for German.
            matches.sort_by_key(|c| {
                let code = c
                    .code
                    .get(..query.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(&query));
                let local = kind == Kind::Language
                    && c.code
                        .split_once('_')
                        .is_some_and(|(lang, country)| lang.eq_ignore_ascii_case(country));
                (
                    !c.code.eq_ignore_ascii_case(&query),
                    !code,
                    !c.search.starts_with(&query),
                    !local,
                )
            });
        }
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
            "! model\n unknown\n! layout\n dk    Danish\n de    German\n us    English (US)\n! variant\n other",
            "#ZZ\t0000\tInvalid\nDK\t0000\tEurope/Copenhagen\nUS\t0000\tAmerica/New_York\tEastern",
            "DK\tDenmark\nUS\tUnited States\nGB\tBritain",
            r#"{"639-2":[{"alpha_2":"da","name":"Danish"},{"alpha_2":"en","name":"English"}]}"#,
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
