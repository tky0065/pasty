//! Vérifie les fichiers d'empaquetage (`packaging/`, `scripts/bundle.sh`) qui produisent
//! `pasty.app` et `pasty.dmg`. Le bundle lui-même est construit par `scripts/bundle.sh`,
//! qui vérifie aussi ses sorties (architectures, signature, Info.plist).

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn info_plist() -> PathBuf {
    repo_root().join("packaging/Info.plist")
}

/// Lit une clé de `packaging/Info.plist` sous forme brute (`plutil -extract … raw`).
fn plist_value(key: &str) -> String {
    let output = Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(info_plist())
        .output()
        .expect("plutil est disponible sur macOS");
    assert!(output.status.success(), "clé absente de Info.plist : {key}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn info_plist_is_valid() {
    let status = Command::new("plutil")
        .arg("-lint")
        .arg(info_plist())
        .status()
        .expect("plutil est disponible sur macOS");
    assert!(status.success());
}

#[test]
fn info_plist_declares_a_menu_bar_app_for_macos_13() {
    assert_eq!(plist_value("LSUIElement"), "true");
    assert_eq!(plist_value("LSMinimumSystemVersion"), "13.0");
    assert_eq!(plist_value("CFBundleIdentifier"), "io.github.tky0065.pasty");
    assert_eq!(plist_value("CFBundlePackageType"), "APPL");
    assert_eq!(plist_value("CFBundleIconFile"), "AppIcon");
    assert_eq!(plist_value("NSHighResolutionCapable"), "true");
}

#[test]
fn bundle_executable_matches_cargo_bin() {
    let manifest = fs::read_to_string(repo_root().join("crates/app/Cargo.toml")).unwrap();
    let manifest: toml::Table = manifest.parse().unwrap();
    let bin_name = manifest["bin"].as_array().unwrap()[0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(plist_value("CFBundleExecutable"), bin_name);
}

#[test]
fn info_plist_version_is_a_placeholder() {
    // `scripts/bundle.sh` remplace `@VERSION@` par la version du workspace Cargo.
    assert_eq!(plist_value("CFBundleShortVersionString"), "@VERSION@");
    assert_eq!(plist_value("CFBundleVersion"), "@VERSION@");
}

#[test]
fn app_icon_is_a_valid_icns_with_retina_sizes() {
    let bytes = fs::read(repo_root().join("packaging/AppIcon.icns")).unwrap();
    assert_eq!(&bytes[0..4], b"icns");
    let declared = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
    assert_eq!(declared, bytes.len());

    let mut types = Vec::new();
    let mut offset = 8;
    while offset + 8 <= bytes.len() {
        let kind = String::from_utf8_lossy(&bytes[offset..offset + 4]).into_owned();
        let length = u32::from_be_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        assert!(length >= 8, "entrée icns invalide : {kind}");
        types.push(kind);
        offset += length as usize;
    }
    assert_eq!(offset, bytes.len());
    // ic10 : 512 pt @2x (1024 px) ; ic07 : 128 px ; ic11 : 16 pt @2x.
    for kind in ["ic10", "ic07", "ic11"] {
        assert!(
            types.iter().any(|t| t == kind),
            "taille {kind} absente : {types:?}"
        );
    }
}

#[test]
fn bundle_script_is_executable_and_parses() {
    for script in ["scripts/bundle.sh", "scripts/make-icon.sh"] {
        let path = repo_root().join(script);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert!(mode & 0o111 != 0, "{script} n'est pas exécutable");
        let status = Command::new("bash").arg("-n").arg(&path).status().unwrap();
        assert!(status.success(), "{script} ne se lit pas");
    }
}
