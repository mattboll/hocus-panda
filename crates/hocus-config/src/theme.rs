//! Givre and Matrix as a layer over one's own look (#998; docs/design/
//! settings.md, "The themes and the accent").
//!
//! A themed theme lays a fixed list of keys ([`lays`]); it is never
//! written into one's own. What is changed under it, at one of those
//! keys, is kept in its own section, with the same key names:
//!
//! ```toml
//! [themes.matrix]
//! effects.flames = true
//! outputs."HDMI-A-1".wallpaper = "night"
//! ```
//!
//! Every reader of these keys goes through [`read`] (or reads a document
//! [`resolve`]d), every writer through [`set`] or [`adjust`]: nothing
//! reads or writes them directly.

use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

/// The table holding each themed theme's section.
pub const SECTION: &str = "themes";

/// The effects a themed theme turns off: `flames` and `shatter` close a
/// window in its place, `rain-on-glass`, `koi` and `aurora` are drawn
/// opaque in its wallpaper's place.
pub const EFFECTS_OFF: [&str; 5] = ["flames", "shatter", "rain-on-glass", "koi", "aurora"];

/// A theme laid over one's own look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Givre.
    Frost,
    Matrix,
}

impl Layer {
    pub const ALL: [Self; 2] = [Self::Frost, Self::Matrix];

    /// The theme a `[appearance] theme` word names, when it is laid.
    pub fn of_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.word() == word)
    }

    /// The theme `doc` chooses, when it is one laid over one's own look.
    pub fn of(doc: &DocumentMut) -> Option<Self> {
        doc.get("appearance")
            .and_then(|a| a.get("theme"))
            .and_then(Item::as_str)
            .and_then(Self::of_word)
    }

    /// Its word, which names its section too.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Frost => "frost",
            Self::Matrix => "matrix",
        }
    }

    pub const fn accent(self) -> &'static str {
        match self {
            Self::Frost => "ice",
            Self::Matrix => "phosphor",
        }
    }

    /// How its windows open and close.
    pub const fn animation(self) -> &'static str {
        match self {
            Self::Frost => "frost",
            Self::Matrix => "rain",
        }
    }

    /// The picture it lays on every screen.
    pub const fn picture(self) -> &'static str {
        match self {
            Self::Frost => "aurora",
            Self::Matrix => "rain",
        }
    }
}

/// The value `layer` lays at `key` (`["windows", "animation"]`), when it
/// lays it.
pub fn lays<S: AsRef<str>>(layer: Layer, key: &[S]) -> Option<Value> {
    let key: Vec<&str> = key.iter().map(AsRef::as_ref).collect();
    Some(match key.as_slice() {
        ["appearance", "accent"] => layer.accent().into(),
        ["windows", "animation"] => layer.animation().into(),
        ["wallpaper", "picture"] | ["outputs", _, "wallpaper"] => layer.picture().into(),
        ["effects", effect] if EFFECTS_OFF.contains(effect) => false.into(),
        _ => return None,
    })
}

/// The theme `doc` lays at `key`, when it lays it.
pub fn layered<S: AsRef<str>>(doc: &DocumentMut, key: &[S]) -> Option<Layer> {
    Layer::of(doc).filter(|layer| lays(*layer, key).is_some())
}

/// The value at `key` under `table`, without its decor.
fn value_at<S: AsRef<str>>(table: &dyn TableLike, key: &[S]) -> Option<Value> {
    let (name, tables) = key.split_last()?;
    let mut table = table;
    for part in tables {
        table = table.get(part.as_ref())?.as_table_like()?;
    }
    let mut value = table.get(name.as_ref())?.as_value()?.clone();
    value.decor_mut().clear();
    Some(value)
}

/// `layer`'s section in `doc`.
fn section(doc: &DocumentMut, layer: Layer) -> Option<&dyn TableLike> {
    doc.get(SECTION)?.get(layer.word())?.as_table_like()
}

/// What `layer`'s section says at `key`: the adjustment made under it.
pub fn adjustment<S: AsRef<str>>(doc: &DocumentMut, layer: Layer, key: &[S]) -> Option<Value> {
    value_at(section(doc, layer)?, key)
}

/// What `key` reads: under a themed theme that lays it, the adjustment in
/// its section, else the theme's value; else one's own (`None`: the file
/// says nothing, the default applies).
pub fn read<S: AsRef<str>>(doc: &DocumentMut, key: &[S]) -> Option<Value> {
    match layered(doc, key) {
        Some(layer) => adjustment(doc, layer, key).or_else(|| lays(layer, key)),
        None => value_at(doc.as_table(), key),
    }
}

/// Where a change of `key` is written: in the theme's section while a
/// themed theme lays it, else at `key`.
pub fn place<S: AsRef<str>>(doc: &DocumentMut, key: &[S]) -> Vec<String> {
    let key = key.iter().map(|k| k.as_ref().to_owned());
    match layered(doc, &key.clone().collect::<Vec<_>>()) {
        Some(layer) => [SECTION.to_owned(), layer.word().to_owned()]
            .into_iter()
            .chain(key)
            .collect(),
        None => key.collect(),
    }
}

/// Whether two values say the same, whatever their spacing.
pub fn same(a: &Value, b: &Value) -> bool {
    let plain = |v: &Value| v.clone().decorated("", "").to_string();
    match (a.as_str(), b.as_str()) {
        (Some(a), Some(b)) => a == b,
        _ => plain(a) == plain(b),
    }
}

/// `value` as `layer`'s adjustment at `key` (`None`, or the theme's own
/// value: its line taken out, its section with its last line). The tables
/// on the way are dotted keys of the section, as a person writes them.
pub fn adjust<S: AsRef<str>>(
    doc: &mut DocumentMut,
    layer: Layer,
    key: &[S],
    value: Option<Value>,
) -> Result<(), String> {
    let laid = lays(layer, key);
    let value = value.filter(|v| laid.as_ref().is_none_or(|laid| !same(v, laid)));
    let (name, tables) = key.split_last().ok_or("an empty key")?;
    match value {
        Some(mut value) => {
            let themes = doc.entry(SECTION).or_insert_with(|| {
                let mut made = Table::new();
                made.set_implicit(true);
                Item::Table(made)
            });
            let themes = themes
                .as_table_like_mut()
                .ok_or_else(|| format!("{SECTION} is not a table"))?;
            let mut table = themes
                .entry(layer.word())
                .or_insert_with(|| Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or_else(|| format!("{SECTION}.{} is not a table", layer.word()))?;
            for part in tables {
                table = table
                    .entry(part.as_ref())
                    .or_insert_with(|| {
                        let mut made = Table::new();
                        made.set_dotted(true);
                        Item::Table(made)
                    })
                    .as_table_like_mut()
                    .ok_or_else(|| format!("{} is not a table", part.as_ref()))?;
            }
            match table.get_mut(name.as_ref()).and_then(Item::as_value_mut) {
                Some(old) => {
                    *value.decor_mut() = old.decor().clone();
                    *old = value;
                }
                None => {
                    value.decor_mut().clear();
                    table.insert(name.as_ref(), Item::Value(value));
                }
            }
        }
        None => {
            let mut path: Vec<&str> = vec![SECTION, layer.word()];
            path.extend(key.iter().map(AsRef::as_ref));
            remove(doc.as_table_mut(), &path);
        }
    }
    Ok(())
}

/// `path` taken out of `table`, and each table it empties (a section
/// with a comment of the user's over it stays).
fn remove(table: &mut dyn TableLike, path: &[&str]) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        table.remove(first);
        return;
    }
    let emptied = match table.get_mut(first) {
        Some(Item::Table(inner)) => {
            remove(inner, rest);
            let bare = inner
                .decor()
                .prefix()
                .and_then(|p| p.as_str())
                .is_none_or(|p| p.trim().is_empty());
            inner.is_empty() && bare
        }
        Some(Item::Value(Value::InlineTable(inner))) => {
            remove(inner, rest);
            inner.is_empty()
        }
        _ => false,
    };
    if emptied {
        table.remove(first);
    }
}

/// `key` changed to `value` (`None`: taken out) where the rule says: in
/// the theme's section while a themed theme lays it, else one's own; the
/// tables it needs made, those it empties taken out. What the place said
/// before.
pub fn set<S: AsRef<str>>(
    doc: &mut DocumentMut,
    key: &[S],
    value: Option<Value>,
) -> Result<Option<Value>, String> {
    if let Some(layer) = layered(doc, key) {
        let before = adjustment(doc, layer, key);
        adjust(doc, layer, key, value)?;
        return Ok(before);
    }
    let before = value_at(doc.as_table(), key);
    let (name, tables) = key.split_last().ok_or("an empty key")?;
    match value {
        Some(value) => {
            let mut table: &mut dyn TableLike = doc.as_table_mut();
            for (i, part) in tables.iter().enumerate() {
                table = table
                    .entry(part.as_ref())
                    .or_insert_with(|| {
                        let mut made = Table::new();
                        made.set_implicit(i + 1 < tables.len());
                        Item::Table(made)
                    })
                    .as_table_like_mut()
                    .ok_or_else(|| format!("{} is not a table in the file", part.as_ref()))?;
            }
            match table.get_mut(name.as_ref()).and_then(Item::as_value_mut) {
                Some(old) => {
                    let mut value = value;
                    *value.decor_mut() = old.decor().clone();
                    *old = value;
                }
                None => {
                    table.insert(name.as_ref(), Item::Value(value));
                }
            }
        }
        None => {
            let path: Vec<&str> = key.iter().map(AsRef::as_ref).collect();
            remove(doc.as_table_mut(), &path);
        }
    }
    Ok(before)
}

/// The keys `layer`'s section adjusts, as one's own keys, in the file's
/// order: those it lays only (a line it does not lay changes nothing).
pub fn adjusted(doc: &DocumentMut, layer: Layer) -> Vec<(Vec<String>, Value)> {
    let mut out = lines(doc, layer);
    out.retain(|(key, value)| lays(layer, key).is_some_and(|laid| !same(value, &laid)));
    out
}

/// Every line of `layer`'s section, as one's own keys, in the file's
/// order.
pub fn lines(doc: &DocumentMut, layer: Layer) -> Vec<(Vec<String>, Value)> {
    fn walk(table: &dyn TableLike, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, Value)>) {
        for (key, item) in table.iter() {
            path.push(key.to_owned());
            match item.as_value() {
                Some(value) if !value.is_inline_table() => {
                    let mut value = value.clone();
                    value.decor_mut().clear();
                    out.push((path.clone(), value));
                }
                _ => {
                    if let Some(inner) = item.as_table_like() {
                        walk(inner, path, out);
                    }
                }
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    if let Some(section) = section(doc, layer) {
        walk(section, &mut Vec::new(), &mut out);
    }
    out
}

/// `layer`'s section taken out: the theme as it comes ("Rétablir Matrix").
pub fn restore(doc: &mut DocumentMut, layer: Layer) {
    remove(doc.as_table_mut(), &[SECTION, layer.word()]);
}

/// `doc` as it reads: under a themed theme, each key it lays holds what
/// [`read`] says (the wallpaper of every screen the file names among
/// them); otherwise `doc` as it is. For the readers that take the file
/// whole (the compositor's `Config`).
pub fn resolve(doc: &DocumentMut) -> DocumentMut {
    let mut out = doc.clone();
    let Some(layer) = Layer::of(doc) else {
        return out;
    };
    let mut keys: Vec<Vec<String>> = [
        ["appearance", "accent"],
        ["windows", "animation"],
        ["wallpaper", "picture"],
    ]
    .iter()
    .map(|k| k.iter().map(|s| (*s).to_owned()).collect())
    .collect();
    keys.extend(
        EFFECTS_OFF
            .iter()
            .map(|e| vec!["effects".to_owned(), (*e).to_owned()]),
    );
    let screens = |table: Option<&dyn TableLike>| -> Vec<String> {
        table
            .and_then(|t| t.get("outputs"))
            .and_then(Item::as_table_like)
            .map(|o| o.iter().map(|(name, _)| name.to_owned()).collect())
            .unwrap_or_default()
    };
    let mut names = screens(Some(doc.as_table()));
    names.extend(screens(section(doc, layer)));
    names.sort();
    names.dedup();
    keys.extend(
        names
            .into_iter()
            .map(|name| vec!["outputs".to_owned(), name, "wallpaper".to_owned()]),
    );
    for key in keys {
        let Some(value) = read(doc, &key) else {
            continue;
        };
        let key: Vec<&str> = key.iter().map(String::as_str).collect();
        // A key the file holds as no table (`outputs = 1`) stays as it is:
        // its reader says why.
        let _ = write_own(&mut out, &key, Some(value));
    }
    out
}

/// `text` as it reads ([`resolve`]); a text that does not parse as it is,
/// for its reader to say why.
pub fn resolve_text(text: &str) -> String {
    match crate::parse(text) {
        Ok(doc) if Layer::of(&doc).is_some() => resolve(&doc).to_string(),
        _ => text.to_owned(),
    }
}

/// The file the earlier model kept what a themed theme replaced in, under
/// `$XDG_STATE_HOME/hocuspanda`: one line a key, `section.key = "word"`,
/// or `section.key =` where the file said nothing.
pub const BEFORE_FILE: &str = "theme-before";

/// `doc` taken over from the earlier model, `before` what its
/// `theme-before` says: under a themed theme, each key it remembers is
/// one's own again, as it was, and what that key holds now, when it is
/// not the theme's value, goes into the theme's section; under Dark or
/// Light, nothing changes (leaving the theme gave them back). Whether
/// `doc` changed.
pub fn take_over(doc: &mut DocumentMut, before: &str) -> bool {
    let Some(layer) = Layer::of(doc) else {
        return false;
    };
    let mut changed = false;
    for line in before.lines() {
        let Some((key, was)) = line.split_once('=') else {
            continue;
        };
        let key: Vec<&str> = key.trim().split('.').collect();
        let Some(laid) = lays(layer, &key) else {
            continue;
        };
        let was = was.trim().trim_matches('"');
        let now = value_at(doc.as_table(), &key);
        if let Some(now) = now.as_ref().filter(|now| !same(now, &laid))
            && adjust(doc, layer, &key, Some(now.clone())).is_err()
        {
            continue;
        }
        // One's own again, as written before the theme came.
        let own_value = (!was.is_empty()).then(|| Value::from(was));
        // Written as Dark would: no theme lays it there.
        if write_own(doc, &key, own_value).is_ok() {
            changed = true;
        }
    }
    changed
}

/// `key` written as one's own, whatever the theme.
fn write_own(doc: &mut DocumentMut, key: &[&str], value: Option<Value>) -> Result<(), String> {
    let (name, tables) = key.split_last().ok_or("an empty key")?;
    match value {
        Some(value) => {
            let mut table: &mut dyn TableLike = doc.as_table_mut();
            for part in tables {
                table = table
                    .entry(part)
                    .or_insert_with(|| Item::Table(Table::new()))
                    .as_table_like_mut()
                    .ok_or_else(|| format!("{part} is not a table in the file"))?;
            }
            match table.get_mut(name).and_then(Item::as_value_mut) {
                Some(old) => {
                    let mut value = value;
                    *value.decor_mut() = old.decor().clone();
                    *old = value;
                }
                None => {
                    table.insert(name, Item::Value(value));
                }
            }
        }
        None => remove(doc.as_table_mut(), key),
    }
    Ok(())
}

/// The earlier model's `theme-before`, taken over once, at the session's
/// start: the configuration rewritten when a themed theme is chosen
/// ([`take_over`]), then the file removed. Whether there was one to take
/// over. Blocking: before the loop, or from a thread of its own.
pub fn take_over_file(config: &std::path::Path, state: &std::path::Path) -> Result<bool, String> {
    let before_file = state.join(BEFORE_FILE);
    let before = match std::fs::read_to_string(&before_file) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(format!("{}: {err}", before_file.display())),
    };
    let themed = crate::read(config)
        .ok()
        .and_then(|read| crate::parse(&read.text).ok())
        .is_some_and(|doc| Layer::of(&doc).is_some());
    if themed {
        crate::edit(
            config,
            |doc| {
                take_over(doc, &before);
                Ok(())
            },
            |_| Ok(()),
        )
        .map_err(|e| e.to_string())?;
    }
    std::fs::remove_file(&before_file).map_err(|e| format!("{}: {e}", before_file.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> DocumentMut {
        crate::parse(text).expect("TOML")
    }

    fn word(doc: &DocumentMut, key: &[&str]) -> Option<String> {
        read(doc, key).map(|v| v.to_string().trim().trim_matches('"').to_owned())
    }

    const OWN: &str = "[appearance]\ntheme = \"matrix\"\naccent = \"teal\"\n\n\
        [effects]\nflames = true\nkoi = true\nsnow = true\n\n\
        [wallpaper]\npicture = \"/home/me/sea.jpg\"\nanimate = false\n\n\
        [outputs.HDMI-A-1]\nwallpaper = \"night\"\n";

    #[test]
    fn matrix_over_ones_own_look_reads_its_values_and_leaves_them() {
        let file = doc(OWN);
        assert_eq!(
            word(&file, &["effects", "flames"]).as_deref(),
            Some("false")
        );
        assert_eq!(word(&file, &["effects", "koi"]).as_deref(), Some("false"));
        assert_eq!(
            word(&file, &["wallpaper", "picture"]).as_deref(),
            Some("rain")
        );
        assert_eq!(
            word(&file, &["outputs", "HDMI-A-1", "wallpaper"]).as_deref(),
            Some("rain")
        );
        assert_eq!(
            word(&file, &["appearance", "accent"]).as_deref(),
            Some("phosphor")
        );
        assert_eq!(
            word(&file, &["windows", "animation"]).as_deref(),
            Some("rain")
        );
        // Not laid: one's own under every theme.
        assert_eq!(word(&file, &["effects", "snow"]).as_deref(), Some("true"));
        assert_eq!(
            word(&file, &["wallpaper", "animate"]).as_deref(),
            Some("false")
        );
        // Resolved whole, for the compositor; one's own keys unchanged.
        let resolved = resolve(&file).to_string();
        assert!(resolved.contains("flames = false"), "{resolved}");
        assert!(resolved.contains("picture = \"rain\""), "{resolved}");
        assert!(resolved.contains("animation = \"rain\""), "{resolved}");
        assert_eq!(file.to_string(), OWN);
        // Under Dark, one's own.
        let dark = doc(&OWN.replace("\"matrix\"", "\"dark\""));
        assert_eq!(word(&dark, &["effects", "flames"]).as_deref(), Some("true"));
        assert_eq!(
            word(&dark, &["wallpaper", "picture"]).as_deref(),
            Some("/home/me/sea.jpg")
        );
        assert_eq!(resolve(&dark).to_string(), dark.to_string());
    }

    #[test]
    fn a_change_under_matrix_is_its_own_and_dark_keeps_ones_own() -> Result<(), String> {
        let mut file = doc(OWN);
        set(&mut file, &["effects", "flames"], Some(true.into()))?;
        set(
            &mut file,
            &["outputs", "HDMI-A-1", "wallpaper"],
            Some("night".into()),
        )?;
        let text = file.to_string();
        assert!(
            text.ends_with(
                "[themes.matrix]\neffects.flames = true\noutputs.HDMI-A-1.wallpaper = \"night\"\n"
            ),
            "{text}"
        );
        assert_eq!(word(&file, &["effects", "flames"]).as_deref(), Some("true"));
        // Dark reads one's own; Matrix again, its adjustment.
        set(&mut file, &["appearance", "theme"], Some("dark".into()))?;
        assert_eq!(
            word(&file, &["outputs", "HDMI-A-1", "wallpaper"]).as_deref(),
            Some("night")
        );
        set(&mut file, &["effects", "flames"], Some(false.into()))?;
        assert!(file.to_string().contains("[effects]\nflames = false\n"));
        set(&mut file, &["appearance", "theme"], Some("matrix".into()))?;
        assert_eq!(word(&file, &["effects", "flames"]).as_deref(), Some("true"));
        // Not laid: one's own, written as such.
        set(&mut file, &["effects", "snow"], Some(false.into()))?;
        set(
            &mut file,
            &["wallpaper", "lock-picture"],
            Some("dawn".into()),
        )?;
        let text = file.to_string();
        assert!(text.contains("snow = false"), "{text}");
        assert!(text.contains("lock-picture = \"dawn\""), "{text}");
        assert_eq!(adjusted(&file, Layer::Matrix).len(), 2);
        Ok(())
    }

    #[test]
    fn the_sections_are_apart_and_the_themes_value_takes_a_line_out() -> Result<(), String> {
        let mut file = doc("[appearance]\ntheme = \"frost\"\n");
        set(&mut file, &["effects", "koi"], Some(true.into()))?;
        set(&mut file, &["appearance", "theme"], Some("matrix".into()))?;
        set(&mut file, &["effects", "koi"], Some(true.into()))?;
        set(&mut file, &["windows", "animation"], Some("fade".into()))?;
        assert_eq!(
            word(&file, &["windows", "animation"]).as_deref(),
            Some("fade")
        );
        set(&mut file, &["appearance", "theme"], Some("frost".into()))?;
        assert_eq!(
            word(&file, &["windows", "animation"]).as_deref(),
            Some("frost")
        );
        assert_eq!(adjusted(&file, Layer::Frost).len(), 1);
        assert_eq!(adjusted(&file, Layer::Matrix).len(), 2);
        // Givre's value back: its line out, then its section.
        set(&mut file, &["effects", "koi"], Some(false.into()))?;
        let text = file.to_string();
        assert!(!text.contains("[themes.frost]"), "{text}");
        assert!(text.contains("[themes.matrix]"), "{text}");
        set(&mut file, &["appearance", "theme"], Some("matrix".into()))?;
        set(&mut file, &["effects", "koi"], None)?;
        set(&mut file, &["windows", "animation"], Some("rain".into()))?;
        assert_eq!(file.to_string(), "[appearance]\ntheme = \"matrix\"\n");
        Ok(())
    }

    #[test]
    fn restoring_a_theme_takes_its_section_out() -> Result<(), String> {
        let mut file = doc("[appearance]\ntheme = \"matrix\"\n");
        set(&mut file, &["effects", "aurora"], Some(true.into()))?;
        restore(&mut file, Layer::Matrix);
        assert_eq!(file.to_string(), "[appearance]\ntheme = \"matrix\"\n");
        // A section written by hand reads the same.
        let hand =
            doc("[appearance]\ntheme = \"matrix\"\n\n[themes.matrix.effects]\nflames = true\n");
        assert_eq!(word(&hand, &["effects", "flames"]).as_deref(), Some("true"));
        assert_eq!(
            place(&hand, &["effects", "flames"]),
            ["themes", "matrix", "effects", "flames"]
        );
        assert_eq!(place(&hand, &["effects", "snow"]), ["effects", "snow"]);
        Ok(())
    }

    #[test]
    fn theme_before_is_taken_over_under_matrix_and_under_dark() {
        // Matrix had replaced teal, put rain and left the accent changed
        // to rose since.
        let mut file = doc("[appearance]\ntheme = \"matrix\"\naccent = \"rose\"\n\n\
             [windows]\nanimation = \"rain\"\n\n[wallpaper]\npicture = \"rain\"\n");
        let before =
            "appearance.accent = \"teal\"\nwindows.animation =\nwallpaper.picture = \"dawn\"\n";
        assert!(take_over(&mut file, before));
        let text = file.to_string();
        assert!(text.contains("accent = \"teal\""), "{text}");
        assert!(!text.contains("[windows]"), "{text}");
        assert!(text.contains("picture = \"dawn\""), "{text}");
        assert!(
            text.contains("[themes.matrix]\nappearance.accent = \"rose\"\n"),
            "{text}"
        );
        assert_eq!(
            word(&file, &["appearance", "accent"]).as_deref(),
            Some("rose")
        );
        assert_eq!(
            word(&file, &["windows", "animation"]).as_deref(),
            Some("rain")
        );
        // Under Dark: nothing to write.
        let mut dark = doc("[appearance]\ntheme = \"dark\"\n");
        assert!(!take_over(&mut dark, before));
        assert_eq!(dark.to_string(), "[appearance]\ntheme = \"dark\"\n");
    }

    #[test]
    fn the_file_is_taken_over_once() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let config = dir.path().join("config.toml");
        let state = dir.path().join("state");
        std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
        std::fs::write(
            &config,
            "[appearance]\ntheme = \"frost\"\naccent = \"ice\"\n",
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(state.join(BEFORE_FILE), "appearance.accent = \"violet\"\n")
            .map_err(|e| e.to_string())?;
        assert!(take_over_file(&config, &state)?);
        assert!(!state.join(BEFORE_FILE).exists());
        let text = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
        assert_eq!(
            text,
            "[appearance]\ntheme = \"frost\"\naccent = \"violet\"\n"
        );
        assert!(!take_over_file(&config, &state)?);
        Ok(())
    }
}
