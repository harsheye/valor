use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
};
use valor_core::settings::Settings;

struct Catalog {
    names: Vec<&'static str>,
    rows: BTreeMap<&'static str, Vec<&'static str>>,
}

static CATALOG: std::sync::LazyLock<Catalog> = std::sync::LazyLock::new(|| {
    let mut lines = include_str!("../../interface.txt").lines();
    let names = lines.next().unwrap().split('|').collect::<Vec<_>>();
    let mut rows = BTreeMap::new();
    for line in lines {
        let cells = line.split('|').collect::<Vec<_>>();
        assert_eq!(cells.len(), names.len());
        assert!(cells.iter().all(|value| !value.trim().is_empty()));
        assert!(rows.insert(cells[0], cells).is_none());
    }
    Catalog { names, rows }
});

pub(crate) fn translate(key: &str) -> &str {
    LANG.with_borrow(|l| {
        if l.column == 0 {
            return key;
        }
        let lookup = if key == "Continue watching" {
            "Continue Watching"
        } else {
            key
        };
        CATALOG.rows.get(lookup).map_or(key, |row| row[l.column])
    })
}

type Labels = BTreeMap<String, String>;

struct Languages {
    selected: String,
    column: usize,
    packs: BTreeMap<String, Labels>,
    status: String,
}

impl Default for Languages {
    fn default() -> Self {
        let spanish =
            serde_json::from_str(include_str!("es.json")).expect("built-in Spanish labels");
        Self {
            selected: "English".into(),
            column: 0,
            packs: BTreeMap::from([("Español".into(), spanish)]),
            status: String::new(),
        }
    }
}

thread_local! {
    static LANG: RefCell<Languages> = RefCell::new(Languages::default());
}

pub fn select(name: &str) {
    LANG.with_borrow_mut(|l| {
        if l.selected != name {
            name.clone_into(&mut l.selected);
            l.column = CATALOG.names.iter().position(|n| *n == name).unwrap_or(0);
        }
    });
}

pub(crate) fn label(key: &str) -> String {
    LANG.with_borrow(|l| {
        l.packs
            .get(&l.selected)
            .and_then(|p| p.get(key))
            .cloned()
            .unwrap_or_else(|| translate(key).to_owned())
    })
}

pub(crate) fn names() -> Vec<String> {
    CATALOG
        .names
        .iter()
        .map(|s| s.to_string())
        .chain(external_names())
        .collect()
}

pub(crate) fn external_names() -> Vec<String> {
    LANG.with_borrow(|l| {
        l.packs
            .keys()
            .filter(|n| !CATALOG.names.contains(&n.as_str()))
            .cloned()
            .collect()
    })
}

pub(super) fn status() -> String {
    LANG.with_borrow(|l| l.status.clone())
}

fn read_pack(path: &Path) -> io::Result<Labels> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x100 | 0x04);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes)?;
    if bytes.len() > 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let labels: Labels = serde_json::from_slice(&bytes)?;
    if labels.is_empty()
        || !labels.iter().all(|(k, v)| {
            super::catalog::ROWS.iter().any(|row| row.2 == k)
                && !v.trim().is_empty()
                && v.len() <= 240
                && !v.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
        })
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(labels)
}

fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
        && !CATALOG.names.iter().any(|n| name.eq_ignore_ascii_case(n))
}

pub fn import(source: &Path) -> io::Result<()> {
    let dir = Settings::config_path()
        .map_err(|_| io::Error::other("Cannot find the configuration folder."))?
        .with_file_name("languages");
    import_into(source, &dir)
}

fn import_into(source: &Path, dir: &Path) -> io::Result<()> {
    let name = source.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if !valid_name(name) || !source.symlink_metadata()?.is_file() {
        return Err(io::Error::other(
            "Use a unique language name with 2–32 letters or hyphens, such as fr.json.",
        ));
    }
    let labels = read_pack(source).map_err(|_| {
        io::Error::other("Invalid language pack. Choose a Valor settings JSON file up to 64 KiB.")
    })?;
    scan(dir)?;
    if external_names().len() >= 16 || fs::read_dir(dir)?.take(129).count() >= 129 {
        return Err(io::Error::other("The language pack folder is full."));
    }
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut staged, &labels)?;
    staged
        .persist_noclobber(dir.join(format!("{name}.json")))
        .map_err(|e| e.error)?;
    scan(dir)
}

fn scan(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut next = Languages::default();
    let mut rejected = 0;
    for entry in fs::read_dir(dir)?.take(129) {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if !entry.file_type()?.is_file() || !valid_name(name) || next.packs.len() >= 17 {
            rejected += 1;
            continue;
        }
        match read_pack(&path) {
            Ok(labels) => {
                next.packs.insert(name.into(), labels);
            }
            Err(e) => {
                tracing::warn!(cause = ?e.kind(), "Rejected VLC language pack");
                rejected += 1;
            }
        }
    }
    let loaded = next.packs.len() - 1;
    tracing::info!(loaded, rejected, "Scanned VLC language packs");
    next.status = format!("{loaded} language packs loaded · {rejected} rejected");
    LANG.with_borrow_mut(|l| {
        next.column = l.column;
        next.selected.clone_from(&l.selected);
        *l = next;
    });
    Ok(())
}

pub fn rescan() {
    if let Err(e) = Settings::config_path()
        .map_err(|_| io::ErrorKind::NotFound)
        .and_then(|p| scan(&p.with_file_name("languages")).map_err(|e| e.kind()))
    {
        tracing::warn!(cause = ?e, "VLC language scan failed");
        LANG.with_borrow_mut(|l| {
            l.status = "Cannot read the languages folder. Check permissions and retry.".into()
        });
    }
}

#[test]
fn vlc_language_pack_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fr.json");
    fs::write(&file, r#"{"Brightness":"Luminosité"}"#).unwrap();
    fs::write(dir.path().join("bad.json"), r#"{"script":"run"}"#).unwrap();
    fs::write(dir.path().join("big.json"), vec![32; 65537]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&file, dir.path().join("link.json")).unwrap();
    let mut prefs = Settings::default();
    assert!(!prefs.vlc_load_addons);
    let mut player = super::data::Preferences::read(&prefs);
    player.interface_language = "fr".into();
    player.load_addons = true;
    player.apply(&mut prefs);
    let saved: Settings = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
    select(&saved.vlc_language);
    assert_eq!(label("Brightness"), "Brightness");
    if saved.vlc_load_addons {
        scan(dir.path()).unwrap();
    }
    assert_eq!(external_names(), ["fr"]);
    assert_eq!(label("Brightness"), "Luminosité");
    assert_eq!(label("Contrast"), "Contrast");
    fs::remove_file(file).unwrap();
    scan(dir.path()).unwrap();
    assert_eq!(label("Brightness"), "Brightness");
    select("Español");
    LANG.with_borrow(|l| {
        for row in super::catalog::ROWS {
            assert!(l.packs["Español"].contains_key(row.2));
        }
    });
    assert_eq!(label("Brightness"), "Brillo");
    assert!(super::catalog::matches("brillo", "Video", "Brightness", ""));
    select("English");
}

#[test]
fn shared_interface_languages() {
    for name in &CATALOG.names[1..] {
        select(name);
        assert_ne!(translate("Settings"), "Settings");
        assert_eq!(label("Settings"), translate("Settings"));
        assert_eq!(translate("Unknown text"), "Unknown text");
    }
    select("missing");
    assert_eq!(translate("Home"), "Home");
    select("English");
}

#[test]
fn import_validates_and_preserves_existing_packs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("languages");
    let file = tmp.path().join("fr.json");
    fs::write(&file, r#"{"script":"run"}"#).unwrap();
    assert!(import_into(&file, &dir).is_err());
    fs::write(&file, r#"{"Brightness":"Luminosité"}"#).unwrap();
    import_into(&file, &dir).unwrap();
    select("fr");
    assert_eq!(label("Brightness"), "Luminosité");
    fs::write(&file, r#"{"Brightness":"Replacement"}"#).unwrap();
    assert!(import_into(&file, &dir).is_err());
    scan(&dir).unwrap();
    assert_eq!(label("Brightness"), "Luminosité");
    select("English");
}
