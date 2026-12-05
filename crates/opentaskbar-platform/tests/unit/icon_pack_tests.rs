use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

static ICON_PACK_TEST_LOCK: Mutex<()> = Mutex::new(());

fn icon_pack_test_guard() -> MutexGuard<'static, ()> {
    ICON_PACK_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ot-icon-{tag}-{}-{}-{nanos}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, contents).expect("write file");
}

#[test]
fn load_reads_manifest_and_fallback() {
    let temp = TempDir::new("load");
    let dir = temp.path().join("pack");
    write(
        &dir.join("pack.json"),
        r##"{
              // a comment
              "NAME": "Example", "author": "Someone",
              "icons": { "@start": "icons/start.png", "firefox.exe": "firefox.png" },
              "fallback": { "shape": "circle", "background": "#FF101010", "iconScale": 0.9 },
            }"##,
    );

    let manifest = load(&dir).expect("load manifest");
    assert_eq!(manifest.name, "Example");
    assert_eq!(manifest.author, "Someone");
    assert_eq!(manifest.icons.len(), 2);
    assert_eq!(manifest.directory(), dir.as_path());
    let fallback = manifest.fallback.as_ref().expect("fallback");
    assert_eq!(fallback.shape, IconPackShape::Circle);
    assert_eq!(fallback.background, "#FF101010");
    assert!((fallback.icon_scale - 0.9).abs() < f64::EPSILON);
    assert!(load(&temp.path().join("missing")).is_none());
}

#[test]
fn fallback_defaults_and_auto_background() {
    let temp = TempDir::new("defaults");
    let dir = temp.path().join("pack");
    write(&dir.join("pack.json"), r#"{"fallback":{"iconScale":9}}"#);
    let manifest = load(&dir).expect("load manifest");
    let fallback = manifest.fallback.as_ref().expect("fallback");
    assert_eq!(fallback.shape, IconPackShape::None);
    assert_eq!(fallback.background, "auto");
    assert!((fallback.icon_scale - 1.0).abs() < f64::EPSILON);

    write(
        &dir.join("pack.json"),
        r#"{"fallback":{"shape":"Rounded","background":"auto","iconScale":-3}}"#,
    );
    let manifest = load(&dir).expect("load manifest");
    let fallback = manifest.fallback.as_ref().expect("fallback");
    assert_eq!(fallback.shape, IconPackShape::Rounded);
    assert_eq!(fallback.background, "auto");
    assert!((fallback.icon_scale - 0.1).abs() < f64::EPSILON);
}

#[test]
fn oversize_manifest_is_rejected() {
    let temp = TempDir::new("size");
    let dir = temp.path().join("pack");
    let json = format!(
        r#"{{"name":"x"}}{}"#,
        " ".repeat(MAX_MANIFEST_BYTES as usize)
    );
    write(&dir.join("pack.json"), &json);
    assert!(load(&dir).is_none());
}

#[test]
fn candidate_keys_follow_reference_order() {
    let keys = candidate_keys(
        r"C:\Apps\Firefox\firefox.exe",
        Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
        None,
    );
    assert_eq!(
        keys,
        vec![
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            "Microsoft.WindowsCalculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe",
            r"C:\Apps\Firefox\firefox.exe",
            "firefox.exe",
            "firefox",
        ]
    );
    assert_eq!(
        candidate_keys(
            r"C:\Apps\Firefox\firefox.exe",
            Some("App_1!x"),
            Some("@recyclebin")
        ),
        vec!["@recyclebin"]
    );
    assert_eq!(
        candidate_keys(r"C:\Apps\Firefox\firefox.exe", None, None),
        vec![r"C:\Apps\Firefox\firefox.exe", "firefox.exe", "firefox",]
    );
}

#[test]
fn find_icon_precedence_and_fallthrough() {
    let _guard = icon_pack_test_guard();
    set_theme_application_icons(true);
    let temp = TempDir::new("precedence");
    let dir = temp.path().join("pack");
    write(&dir.join("special.png"), "special");
    write(&dir.join("aumid.png"), "aumid");
    write(&dir.join("full.png"), "full");
    write(&dir.join("name.png"), "name");

    let exe = r"C:\Apps\Firefox\firefox.exe";
    let mut manifest = IconPackManifest::new(dir.clone());
    manifest
        .icons
        .insert("@start".to_string(), "special.png".to_string());
    manifest
        .icons
        .insert("App_1!x".to_string(), "aumid.png".to_string());
    manifest
        .icons
        .insert(exe.to_string(), "full.png".to_string());
    manifest
        .icons
        .insert("firefox.exe".to_string(), "name.png".to_string());

    let found = find_icon(&manifest, exe, Some("App_1!x"), Some("@start")).expect("special");
    assert!(found.ends_with("special.png"));
    let found = find_icon(&manifest, exe, Some("App_1!x"), None).expect("aumid");
    assert!(found.ends_with("aumid.png"));
    let found = find_icon(&manifest, exe, None, None).expect("full path");
    assert!(found.ends_with("full.png"));

    let mut renamed = manifest.clone();
    renamed.icons.remove(exe);
    let found = find_icon(&renamed, exe, None, None).expect("file name");
    assert!(found.ends_with("name.png"));

    // reference CandidateKeys short-circuits on a special key: a mapping to a missing
    // file yields no result instead of falling through to the AUMID candidate.
    let mut missing = manifest.clone();
    missing
        .icons
        .insert("@start".to_string(), "gone.png".to_string());
    assert!(find_icon(&missing, exe, Some("App_1!x"), Some("@start")).is_none());
}

#[test]
fn convention_and_traversal() {
    let _guard = icon_pack_test_guard();
    set_theme_application_icons(true);
    let temp = TempDir::new("convention");
    let dir = temp.path().join("pack");
    write(&dir.join("icons/firefox.png"), "stem");
    write(&dir.join("icons/recyclebin.png"), "special");
    write(&temp.path().join("outside.png"), "outside");

    let mut manifest = IconPackManifest::new(dir.clone());
    let found = find_icon(&manifest, r"C:\Apps\Firefox\firefox.exe", None, None)
        .expect("conventional image");
    assert!(found.ends_with("firefox.png"));
    let found = find_icon(&manifest, "", None, Some("@recyclebin")).expect("special image");
    assert!(found.ends_with("recyclebin.png"));

    // Remove the conventional image so only the (rejected) mapping remains.
    fs::remove_file(dir.join("icons/firefox.png")).expect("remove conventional image");
    manifest
        .icons
        .insert("firefox".to_string(), "../outside.png".to_string());
    assert_eq!(
        find_icon(&manifest, r"C:\Apps\Firefox\firefox.exe", None, None),
        None
    );
    manifest.icons.clear();
    manifest
        .icons
        .insert("firefox".to_string(), "../../outside.png".to_string());
    assert_eq!(
        find_icon(&manifest, r"C:\Apps\Firefox\firefox.exe", None, None),
        None
    );
    assert!(find_icon(&manifest, "", None, None).is_none());
}

#[test]
fn theme_application_icons_toggle_disables_icon_lookups() {
    let _guard = icon_pack_test_guard();
    let temp = TempDir::new("toggle");
    let dir = temp.path().join("theme");
    write(
        &dir.join("icons/pack.json"),
        r#"{"name":"Demo","icons":{"firefox.exe":"firefox.png"}}"#,
    );
    write(&dir.join("icons/firefox.png"), "png");

    set_theme_application_icons(true);
    set_active_pack(Some(&dir));
    assert!(theme_application_icons_enabled());
    assert!(active_pack().is_some());
    assert!(find_for_spec(r"C:\Apps\Firefox\firefox.exe").is_some());

    set_theme_application_icons(false);
    assert!(!theme_application_icons_enabled());
    assert!(active_pack().is_none());
    assert!(find_for_spec(r"C:\Apps\Firefox\firefox.exe").is_none());

    let pack = IconPack::load(&dir.join("icons")).expect("load icon pack");
    assert!(
        pack.find_icon_file(Some(r"C:\Apps\Firefox\firefox.exe"), None, None)
            .is_none()
    );

    set_theme_application_icons(true);
    assert!(
        pack.find_icon_file(Some(r"C:\Apps\Firefox\firefox.exe"), None, None)
            .is_some()
    );
    assert!(find_for_spec(r"C:\Apps\Firefox\firefox.exe").is_some());
    set_active_pack(None);
}
