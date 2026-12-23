//! Interface texts. One TOML file per language, built into the program.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

type Texts = HashMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Cs,
    Sk,
    En,
    De,
    Pl,
    Es,
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::Cs, Lang::Sk, Lang::En, Lang::De, Lang::Pl, Lang::Es];

    /// Language for a Windows locale such as `cs-CZ`; English when unsupported.
    pub fn from_locale(locale: &str) -> Lang {
        let code = locale.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| l.code() == code).unwrap_or(Lang::En)
    }

    pub fn code(self) -> &'static str {
        ["cs", "sk", "en", "de", "pl", "es"][self as usize]
    }

    pub fn native_name(self) -> &'static str {
        ["Čeština", "Slovenčina", "English", "Deutsch", "Polski", "Español"][self as usize]
    }

    fn texts(self) -> &'static Texts {
        static TEXTS: [OnceLock<Texts>; 6] = [const { OnceLock::new() }; 6];
        TEXTS[self as usize].get_or_init(|| {
            let source = match self {
                Lang::Cs => include_str!("../locales/cs.toml"),
                Lang::Sk => include_str!("../locales/sk.toml"),
                Lang::En => include_str!("../locales/en.toml"),
                Lang::De => include_str!("../locales/de.toml"),
                Lang::Pl => include_str!("../locales/pl.toml"),
                Lang::Es => include_str!("../locales/es.toml"),
            };
            let table: toml::Table = source.parse().expect("built-in texts are valid");
            let mut texts: Texts = table.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect();
            // Texts that differ outside Windows, on one system or on all others.
            for ending in ["_other", if cfg!(target_os = "macos") { "_macos" } else { "_linux" }] {
                if !cfg!(windows) {
                    let special: Vec<_> = texts.iter().filter_map(|(k, v)| Some((k.strip_suffix(ending)?.to_owned(), v.clone()))).collect();
                    texts.extend(special);
                }
            }
            texts
        })
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    Lang::ALL[CURRENT.load(Ordering::Relaxed) as usize]
}

/// Text in the current language, else in English, else the key itself.
pub fn t(key: &'static str) -> &'static str {
    translate(current(), key)
}

/// Like [`t`], with `{name}` placeholders filled in.
pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    fill(t(key), args)
}

/// Every text in every language.
#[cfg(all(test, windows, feature = "software"))]
pub fn all_texts() -> impl Iterator<Item = &'static str> {
    Lang::ALL.into_iter().flat_map(|l| l.texts().values().map(String::as_str))
}

fn translate(lang: Lang, key: &'static str) -> &'static str {
    lang.texts().get(key).or_else(|| Lang::En.texts().get(key)).map_or(key, String::as_str)
}

fn fill(text: &str, args: &[(&str, &str)]) -> String {
    args.iter().fold(text.to_owned(), |s, (name, value)| s.replace(&format!("{{{name}}}"), value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn placeholders(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split('}').next()).collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn windows_locale_picks_the_language() {
        for (locale, lang) in [("cs-CZ", Lang::Cs), ("sk", Lang::Sk), ("de-AT", Lang::De), ("es-MX", Lang::Es), ("pl-PL", Lang::Pl), ("pt-BR", Lang::En), ("", Lang::En)] {
            assert_eq!(Lang::from_locale(locale), lang, "{locale}");
        }
    }

    #[test]
    fn every_language_is_complete() {
        let en = Lang::En.texts();
        assert!(en.len() > 50);
        for lang in Lang::ALL {
            let texts = lang.texts();
            for (key, english) in en {
                let own = texts.get(key).unwrap_or_else(|| panic!("{lang:?} lacks {key}"));
                assert!(!own.trim().is_empty(), "{lang:?} {key} is empty");
                assert_eq!(placeholders(own), placeholders(english), "{lang:?} {key}");
            }
            assert_eq!(texts.len(), en.len(), "{lang:?} has extra keys");
        }
    }

    #[test]
    fn placeholders_are_replaced_and_unknown_keys_show_themselves() {
        assert_eq!(translate(Lang::En, "no_such_key"), "no_such_key");
        assert_eq!(fill("{w} × {h}", &[("w", "4096"), ("h", "1152")]), "4096 × 1152");
    }

    /// Every key written in the sources exists.
    #[test]
    fn keys_used_in_code_exist() {
        fn scan(dir: &Path, found: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    scan(&p, found);
                } else if p.file_name().is_some_and(|n| n != "i18n.rs") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    for call in [" t(\"", "(t(\"", "&t(\"", "[t(\"", " tf(\"", "(tf(\"", "&tf(\""] {
                        found.extend(src.split(call).skip(1).map(|s| s.split('"').next().unwrap().to_owned()));
                    }
                }
            }
        }
        let mut found = vec![];
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        let missing: Vec<_> = found.iter().filter(|k| !Lang::En.texts().contains_key(k.as_str())).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
