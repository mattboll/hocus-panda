//! Apparence et langue / Appearance and language (6.2, issue #402, variant
//! A): the theme and the accent, the text's size, the cursor, motion and
//! legibility, the language and the formats of the whole desktop.
//!
//! The compositor follows `[appearance]` and `[locale]` as the file
//! changes: the shell draws in the theme, the accent and the formats, and
//! speaks the language; applications are told the theme through the
//! portal; the cursor changes at once. The window draws in the theme and
//! speaks the language too, as soon as the file says them: it is the
//! page's own preview. `text-scale` sizes the Settings window, the
//! shell's bar, popovers, launcher and notifications, and applications
//! (#928).

use hocus_words::settings::appearance as words;
use std::{path::PathBuf, sync::OnceLock};

use hocus_link::theme::{Accent, Scheme};

use crate::{
    lang::Lang,
    model::{Choice, Codec, Kind, Place, Places, RowGroup, SectionId, Setting, Value, one},
};

const THEME: RowGroup = RowGroup {
    label: words::THEME_AND_COLOUR,
    per_source: false,
};
const TEXT: RowGroup = RowGroup {
    label: words::TEXT,
    per_source: false,
};
const CURSOR: RowGroup = RowGroup {
    label: words::CURSOR,
    per_source: false,
};
const MOTION: RowGroup = RowGroup {
    label: words::MOTION_AND_LEGIBILITY,
    per_source: false,
};
const LANGUAGE: RowGroup = RowGroup {
    label: words::LANGUAGE_AND_FORMATS,
    per_source: false,
};

const SCHEMES: &[&str] = &["dark", "light", "frost", "matrix"];
const ACCENTS: &[&str] = &[
    "green",
    "blue",
    "violet",
    "rose",
    "teal",
    "wallpaper",
    "ice",
    "phosphor",
];
const LANGUAGES: &[&str] = &["system", "fr", "en"];
const DATES: &[&str] = &["long", "short", "numeric", "iso"];
const TIMES: &[&str] = &["24h", "12h"];
/// The cursor's sizes offered; the compositor takes 8 to 256.
pub const CURSOR_SIZES: [i64; 4] = [24, 32, 48, 64];

fn word(text: hocus_words::Text, word: &'static str) -> Choice {
    Choice {
        label: text,
        value: Value::Word(word),
    }
}

/// The theme's setting, and the accent's.
pub const THEME_ID: &str = "appearance.theme";
pub const ACCENT_ID: &str = "appearance.accent";

/// A themed theme's name, as its segment says it ("Matrix").
pub fn layer_name(layer: hocus_config::theme::Layer, lang: Lang) -> &'static str {
    match layer {
        hocus_config::theme::Layer::Frost => words::FROST.get(lang),
        hocus_config::theme::Layer::Matrix => words::MATRIX.get(lang),
    }
}

/// The Theme row's line while the theme laid has adjustments (#998):
/// "Ajusté pour Matrix : le fond de l’écran externe, Fermer en flammes.
/// Rétablir Matrix".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeLine {
    /// "Ajusté pour Matrix :".
    pub lead: String,
    /// Each adjustment's name, and the row it links to.
    pub items: Vec<(String, &'static str)>,
    /// "Rétablir Matrix".
    pub restore: String,
}

/// The Theme row's line, from the file as it is (`None` while the theme
/// laid has no adjustment); `screen` names a screen's wallpaper ("le fond
/// de l’écran externe") by its connector.
pub fn theme_line(
    layered: &crate::store::Layered,
    lang: Lang,
    screen: impl Fn(&str) -> String,
) -> Option<ThemeLine> {
    let layer = layered.layer?;
    if layered.adjusted.is_empty() {
        return None;
    }
    let name = layer_name(layer, lang);
    use hocus_words::settings::app_appearance_page as said;
    let items = layered
        .adjusted
        .iter()
        .filter_map(|key| {
            let key: Vec<&str> = key.iter().map(String::as_str).collect();
            Some(match key.as_slice() {
                ["appearance", "accent"] => {
                    (said::THE_ACCENT_COLOUR.get(lang).to_owned(), ACCENT_ID)
                }
                ["wallpaper", "picture"] => (
                    said::THE_WALLPAPER.get(lang).to_owned(),
                    crate::wallpaper::PER_SCREEN,
                ),
                ["outputs", output, "wallpaper"] => (screen(output), crate::wallpaper::PER_SCREEN),
                key => {
                    let setting = crate::model::all_settings()
                        .find(|s| s.places.all().iter().any(|p| p.key == key))?;
                    (setting.name.get(lang).to_owned(), setting.id)
                }
            })
        })
        .collect();
    Some(ThemeLine {
        lead: said::adjusted_for_line(lang, name),
        items,
        restore: said::restore_theme(lang, name),
    })
}

/// The words that find the Theme row while it has its line.
pub const ADJUSTED_WORDS: &[&str] = &[
    "ajusté",
    "ajustement",
    "rétablir",
    "adjusted",
    "adjustment",
    "restore",
];

/// A themed theme's own accent.
pub const fn theme_accent(scheme: Scheme) -> Accent {
    match scheme {
        Scheme::Frost => Accent::Ice,
        Scheme::Matrix => Accent::Phosphor,
        _ => Accent::Green,
    }
}

/// The accents' swatches in `scheme`, `chosen` the accent now: the six,
/// and a themed theme's own first while it is chosen (or its accent is).
pub fn accents_shown(scheme: Scheme, chosen: Accent) -> Vec<Accent> {
    let own = scheme.themed().then(|| theme_accent(scheme));
    let mut shown: Vec<Accent> = Vec::new();
    if let Some(own) = own {
        shown.push(own);
    }
    for accent in Accent::ALL {
        let themed = matches!(accent, Accent::Ice | Accent::Phosphor);
        if !shown.contains(&accent) && (!themed || accent == chosen) {
            shown.push(accent);
        }
    }
    shown
}

/// The accent the file names, the default's when it names none.
pub fn accent_of(value: Option<&Value>) -> Accent {
    match value {
        Some(Value::Word(word)) => Accent::of(word).unwrap_or_default(),
        _ => Accent::default(),
    }
}

/// The hours the session's locale writes when the file says none: 12 in
/// the English of the countries that write it so (as the shell decides).
fn locale_hours() -> &'static str {
    let locale = ["LC_ALL", "LC_TIME", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    let name = locale.split(['.', '@']).next().unwrap_or("");
    match name {
        "en_US" | "en_CA" | "en_AU" | "en_NZ" | "en_PH" | "en_IN" => "12h",
        _ => "24h",
    }
}

/// The Xcursor themes installed, by their folders' names: read once as
/// the program starts, before the window ([`find_cursor_themes`]).
static CURSOR_THEMES: OnceLock<Vec<&'static str>> = OnceLock::new();

/// Looks for the installed cursor themes, where Xcursor does
/// (`XCURSOR_PATH`, else `~/.local/share/icons`, `~/.icons`, the data
/// directories' `icons`, `/usr/share/pixmaps`): a folder with `cursors`
/// in it. Before the window opens: it reads folders.
pub fn find_cursor_themes() {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dirs: Vec<PathBuf> = match std::env::var("XCURSOR_PATH") {
        Ok(path) if !path.trim().is_empty() => path
            .split(':')
            .map(|p| match (p.strip_prefix("~/"), &home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(p),
            })
            .collect(),
        _ => {
            let data = std::env::var("XDG_DATA_DIRS")
                .ok()
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
            let mut dirs: Vec<PathBuf> = Vec::new();
            if let Some(home) = &home {
                dirs.push(home.join(".local/share/icons"));
                dirs.push(home.join(".icons"));
            }
            dirs.extend(data.split(':').map(|d| PathBuf::from(d).join("icons")));
            dirs.push(PathBuf::from("/usr/share/pixmaps"));
            dirs
        }
    };
    let mut names: Vec<String> = dirs
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("cursors").is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name != "default")
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    let leaked = names
        .into_iter()
        .map(|n| &*Box::leak(n.into_boxed_str()))
        .collect();
    let _ = CURSOR_THEMES.set(leaked);
}

/// The page's settings, in its order.
// Over 200 lines: a table, one entry per setting of the page.
pub fn settings() -> &'static [Setting] {
    static SETTINGS: OnceLock<Vec<Setting>> = OnceLock::new();
    SETTINGS.get_or_init(|| {
        let mut cursor_themes = vec![Choice {
            label: words::THE_SYSTEM_S,
            value: Value::Text(String::new()),
        }];
        cursor_themes.extend(
            CURSOR_THEMES
                .get()
                .into_iter()
                .flatten()
                .map(|name| Choice {
                    label: hocus_words::Text::same(name),
                    value: Value::Text((*name).to_owned()),
                }),
        );
        let size = |n: i64| Choice {
            label: match n {
                24 => words::N_24,
                32 => words::N_32,
                48 => words::N_48,
                _ => words::N_64,
            },
            value: Value::Int(n),
        };
        vec![
            Setting {
                id: "appearance.theme",
                section: SectionId::Appearance,
                group: THEME,
                name: words::THEME,
                line: Some(words::THE_BAR_MENUS_LAUNCHER_AND_SETTINGS),
                keywords: (
                    &[
                        "sombre",
                        "clair",
                        "nuit",
                        "mode sombre",
                        "thème",
                        "givre",
                        "glacé",
                        "matrix",
                        "phosphore",
                    ],
                    &[
                        "dark",
                        "light",
                        "night",
                        "dark mode",
                        "theme",
                        "frost",
                        "ice",
                        "matrix",
                        "phosphor",
                    ],
                ),
                kind: Kind::Segmented(vec![
                    word(words::DARK, "dark"),
                    word(words::LIGHT, "light"),
                    word(words::FROST, "frost"),
                    word(words::MATRIX, "matrix"),
                ]),
                places: one(&["appearance", "theme"], Codec::Word(SCHEMES)),
                needs: None,
            },
            Setting {
                id: "appearance.accent",
                section: SectionId::Appearance,
                group: THEME,
                name: words::ACCENT_COLOUR,
                line: Some(words::SWITCHES_SELECTION_THE_KEYBOARD_S_RING),
                keywords: (
                    &[
                        "couleur", "teinte", "vert", "bleu", "violet", "rose", "accent",
                    ],
                    &[
                        "colour",
                        "color",
                        "hue",
                        "highlight",
                        "green",
                        "blue",
                        "accent",
                    ],
                ),
                kind: Kind::Swatches,
                places: one(&["appearance", "accent"], Codec::Word(ACCENTS)),
                needs: None,
            },
            Setting {
                id: "appearance.text-scale",
                section: SectionId::Appearance,
                group: TEXT,
                name: words::TEXT_SIZE,
                line: Some(words::THE_DESKTOP_AND_THE_APPLICATIONS),
                keywords: (
                    &["police", "grand", "petit", "zoom", "agrandir", "taille"],
                    &["font", "big", "small", "zoom", "larger", "text size"],
                ),
                kind: Kind::Slider {
                    min: 80,
                    max: 150,
                    step: 10,
                    unit: " %",
                },
                places: one(
                    &["appearance", "text-scale"],
                    Codec::Hundredths { min: 80, max: 150 },
                ),
                needs: None,
            },
            Setting {
                id: "appearance.cursor-theme",
                section: SectionId::Appearance,
                group: CURSOR,
                name: words::CURSOR_THEME,
                line: Some(words::PROGRAMS_THE_DESKTOP_STARTS_TAKE_THE),
                keywords: (
                    &["pointeur", "souris", "flèche", "curseur"],
                    &["pointer", "mouse", "arrow", "cursor"],
                ),
                kind: Kind::Menu(cursor_themes),
                places: Places::One(Place::unset(
                    &["appearance", "cursor-theme"],
                    Codec::Text,
                    Value::Text(String::new()),
                )),
                needs: None,
            },
            Setting {
                id: "appearance.cursor-size",
                section: SectionId::Appearance,
                group: CURSOR,
                name: words::CURSOR_SIZE,
                line: Some(words::IN_PIXELS_AT_EACH_SCREEN_S),
                keywords: (
                    &["pointeur", "souris", "flèche", "grand curseur"],
                    &["pointer", "mouse", "arrow", "big cursor"],
                ),
                kind: Kind::Segmented(CURSOR_SIZES.map(size).to_vec()),
                places: Places::One(Place::unset(
                    &["appearance", "cursor-size"],
                    Codec::Int { min: 8, max: 256 },
                    Value::Int(24),
                )),
                needs: None,
            },
            Setting {
                id: "appearance.accessibility",
                section: SectionId::Appearance,
                group: MOTION,
                name: words::ACCESSIBILITY,
                line: Some(words::REDUCED_MOTION_REDUCED_TRANSPARENCY_HIGH_CONTRAST),
                keywords: (
                    &[
                        "mouvement",
                        "transparence",
                        "contraste",
                        "loupe",
                        "accessibilité",
                    ],
                    &[
                        "motion",
                        "transparency",
                        "contrast",
                        "magnifier",
                        "accessibility",
                    ],
                ),
                kind: Kind::Link(SectionId::Accessibility),
                places: Places::Page(Place {
                    key: &["appearance", "accessibility"],
                    codec: Codec::Text,
                    default: Value::Text(String::new()),
                }),
                needs: None,
            },
            Setting {
                id: "locale.language",
                section: SectionId::Appearance,
                group: LANGUAGE,
                name: words::LANGUAGE,
                line: Some(words::THE_WHOLE_DESKTOP_CHANGES_AT_ONCE),
                keywords: (
                    &["anglais", "français", "traduction", "langue"],
                    &["english", "french", "translation", "locale", "language"],
                ),
                kind: Kind::Menu(vec![
                    word(words::THE_SYSTEM_S_2, "system"),
                    word(words::FRAN_AIS, "fr"),
                    word(words::ENGLISH, "en"),
                ]),
                places: one(&["locale", "language"], Codec::Word(LANGUAGES)),
                needs: None,
            },
            Setting {
                id: "locale.date",
                section: SectionId::Appearance,
                group: LANGUAGE,
                name: words::DATE,
                line: Some(words::IN_THE_BAR_ON_THE_LOCK),
                keywords: (
                    &["format", "jour", "mois", "jj/mm"],
                    &["format", "day", "month", "dd/mm"],
                ),
                kind: Kind::Menu(vec![
                    word(words::IN_WORDS, "long"),
                    word(words::SHORT, "short"),
                    word(words::IN_NUMBERS, "numeric"),
                    word(words::YEAR_FIRST, "iso"),
                ]),
                places: one(&["locale", "date"], Codec::Word(DATES)),
                needs: None,
            },
            Setting {
                id: "locale.time",
                section: SectionId::Appearance,
                group: LANGUAGE,
                name: words::TIME,
                line: Some(words::OVER_24_HOURS_OR_12_WITH),
                keywords: (
                    &["12 h", "24 h", "am", "pm", "format de l’heure"],
                    &["12 h", "24 h", "am", "pm", "time format"],
                ),
                kind: Kind::Segmented(vec![
                    word(words::N_14_05, "24h"),
                    word(words::N_2_05_PM, "12h"),
                ]),
                places: Places::One(Place::unset(
                    &["locale", "time"],
                    Codec::Word(TIMES),
                    Value::Word(locale_hours()),
                )),
                needs: None,
            },
            Setting {
                id: "appearance.bar-clock",
                section: SectionId::Appearance,
                group: LANGUAGE,
                name: words::THE_BAR_S_CLOCK,
                line: Some(words::ITS_FONT_COLOUR_AND_SECONDS),
                keywords: (&["horloge", "secondes"], &["clock", "seconds"]),
                kind: Kind::Link(SectionId::Bar),
                places: Places::Page(Place {
                    key: &["panel", "clock"],
                    codec: Codec::Text,
                    default: Value::Text(String::new()),
                }),
                needs: None,
            },
        ]
        .into_iter()
        // Its last groups: the desktop's effects (#793).
        .chain(crate::effects::settings().iter().cloned())
        .collect()
    })
}

/// Today as `[locale] date` writes it, for the date's menu: "jeudi 5
/// novembre", "jeu. 5 nov.", "05/11/2026", "2026-11-05".
pub fn today_as(format: &str, today: jiff::civil::Date, lang: Lang) -> String {
    let (year, month, day) = (today.year(), today.month(), today.day());
    let weekday = usize::from(today.weekday().to_monday_zero_offset().unsigned_abs());
    let month_i = usize::from(month.unsigned_abs().clamp(1, 12)) - 1;
    let name =
        |list: hocus_words::List, i: usize| list.get(lang).get(i).copied().unwrap_or_default();
    match format {
        "short" => format!(
            "{} {day} {}",
            name(hocus_words::date::SHORT_WEEKDAYS, weekday),
            name(hocus_words::date::SHORT_MONTHS, month_i)
        ),
        "numeric" => format!("{day:02}/{month:02}/{year}"),
        "iso" => format!("{year}-{month:02}-{day:02}"),
        _ => format!(
            "{} {day} {}",
            name(hocus_words::date::WEEKDAYS, weekday),
            name(hocus_words::date::MONTHS, month_i)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layered(text: &str) -> crate::store::Layered {
        crate::store::read(text).layered
    }

    fn line(text: &str, lang: Lang) -> Option<String> {
        let screen = |o: &str| format!("le fond de {o}");
        theme_line(&layered(text), lang, screen).map(|l| {
            let names: Vec<&str> = l.items.iter().map(|(n, _)| n.as_str()).collect();
            format!("{} {}. {}", l.lead, names.join(", "), l.restore)
        })
    }

    const MATRIX: &str = "[appearance]\ntheme = \"matrix\"\n";

    #[test]
    fn the_theme_row_has_no_line_while_the_theme_is_not_adjusted() {
        assert_eq!(line(MATRIX, Lang::French), None);
        assert_eq!(
            line("[themes.matrix]\neffects.flames = true\n", Lang::French),
            None
        );
    }

    #[test]
    fn the_theme_row_says_each_adjustment_in_the_files_order() {
        let text = format!(
            "{MATRIX}\n[themes.matrix]\noutputs.HDMI-A-1.wallpaper = \"night\"\neffects.flames = true\n"
        );
        assert_eq!(
            line(&text, Lang::French).as_deref(),
            Some("Ajusté pour Matrix : le fond de HDMI-A-1, Fermer en flammes. Rétablir Matrix")
        );
        let l = theme_line(&layered(&text), Lang::French, |_| String::new());
        let rows: Vec<&str> = l
            .iter()
            .flat_map(|l| l.items.iter().map(|(_, r)| *r))
            .collect();
        assert_eq!(rows, [crate::wallpaper::PER_SCREEN, "effects.flames"]);
    }

    #[test]
    fn a_line_set_back_to_the_themes_value_is_no_adjustment() {
        let text = format!("{MATRIX}\n[themes.matrix]\neffects.flames = false\n");
        assert_eq!(line(&text, Lang::French), None);
    }

    #[test]
    fn givres_line_names_givre_and_the_accent() {
        let text =
            "[appearance]\ntheme = \"frost\"\n\n[themes.frost]\nappearance.accent = \"rose\"\n";
        assert_eq!(
            line(text, Lang::French).as_deref(),
            Some("Ajusté pour Givre : la couleur d’accent. Rétablir Givre")
        );
        assert_eq!(
            line(text, Lang::English).as_deref(),
            Some("Adjusted for Frost: the accent colour. Restore Frost")
        );
    }

    #[test]
    fn the_chips_mark_the_keys_a_theme_lays_and_those_adjusted() {
        let text = format!("{MATRIX}\n[themes.matrix]\neffects.koi = true\n");
        let l = layered(&text);
        assert_eq!(l.at(&["effects", "koi"]).map(|(_, a)| a), Some(true));
        assert_eq!(l.at(&["effects", "flames"]).map(|(_, a)| a), Some(false));
        assert_eq!(l.at(&["windows", "animation"]).map(|(_, a)| a), Some(false));
        assert_eq!(
            l.at(&["outputs", "DP-1", "wallpaper"]).map(|(_, a)| a),
            Some(false)
        );
        assert_eq!(l.at(&["effects", "snow"]), None);
        assert_eq!(l.at(&["wallpaper", "lock-picture"]), None);
        // Dark and Light lay nothing.
        assert_eq!(
            layered("[effects]\nkoi = true\n").at(&["effects", "koi"]),
            None
        );
    }

    #[test]
    fn the_search_finds_the_theme_row_by_ajuste_while_it_has_its_line() {
        let found = |also: &[(&str, &[&str])]| {
            crate::search::find_also("rétablir", Lang::French, also)
                .iter()
                .any(|f| f.name == "Thème")
        };
        assert!(!found(&[]));
        assert!(found(&[(THEME_ID, ADJUSTED_WORDS)]));
    }

    #[test]
    fn the_theme_offers_givre_and_its_swatch_shows_with_it() {
        let theme = settings()
            .iter()
            .find(|s| s.id == THEME_ID)
            .expect("the theme's row");
        let Kind::Segmented(choices) = &theme.kind else {
            panic!("a segmented control");
        };
        let words: Vec<&str> = choices.iter().map(|c| c.label.get(Lang::French)).collect();
        assert_eq!(words, ["Sombre", "Clair", "Givre", "Matrix"]);
        assert_eq!(
            accents_shown(Scheme::Matrix, Accent::Phosphor)[0],
            Accent::Phosphor
        );
        assert!(!accents_shown(Scheme::Matrix, Accent::Phosphor).contains(&Accent::Ice));
        assert_eq!(accents_shown(Scheme::Dark, Accent::Green).len(), 6);
        assert!(!accents_shown(Scheme::Dark, Accent::Green).contains(&Accent::Ice));
        assert_eq!(accents_shown(Scheme::Frost, Accent::Ice)[0], Accent::Ice);
        assert_eq!(accents_shown(Scheme::Frost, Accent::Ice).len(), 7);
        // Kept in the plain themes while it is the accent.
        assert!(accents_shown(Scheme::Dark, Accent::Ice).contains(&Accent::Ice));
    }

    #[test]
    fn the_page_has_its_groups_in_order() {
        let mut groups: Vec<&str> = settings()
            .iter()
            .map(|s| s.group.label.get(hocus_words::Lang::French))
            .collect();
        groups.dedup();
        assert_eq!(
            groups,
            [
                "THÈME ET COULEUR",
                "TEXTE",
                "CURSEUR",
                "MOUVEMENT ET LISIBILITÉ",
                "LANGUE ET FORMATS",
                "EFFETS · LE FOND D’ÉCRAN",
                "EFFETS · LES FENÊTRES",
                "EFFETS · LES MOMENTS",
                "EFFETS · LES AGENTS",
            ]
        );
    }

    #[test]
    fn today_reads_in_each_format() {
        let today = jiff::civil::date(2026, 11, 5);
        assert_eq!(today_as("long", today, Lang::French), "jeudi 5 novembre");
        assert_eq!(today_as("short", today, Lang::English), "Thu 5 Nov");
        assert_eq!(today_as("numeric", today, Lang::French), "05/11/2026");
        assert_eq!(today_as("iso", today, Lang::English), "2026-11-05");
    }
}
