use super::*;

#[test]
fn ids_split_on_commas_spaces_and_lines_once_each() {
    let text = "appleskin_hzn, carryon\n# a comment\nbridgingmod # why\ncarryon\n\n";
    assert_eq!(ids(text), ["appleskin_hzn", "carryon", "bridgingmod"]);
}

#[test]
fn cargo_sdk_paths_point_at_horizon() {
    let text = "[package]\nname = \"mod-x\"\nversion = \"1.0.0\"\n\
        [dependencies]\nhorizon-mod-api = { path = \".horizon/sdk/api/crates/horizon-mod-api\" }\n\
        serde = \"1\"\n\
        [target.'cfg(windows)'.dependencies.api]\npackage = \"horizon-mod-api\"\npath = \"./.horizon/sdk/api/crates/horizon-mod-api\"\n\
        [lib]\ncrate-type = [\"cdylib\"]\n[workspace]\n[dev-dependencies]\nfoo = { path = \"elsewhere\" }\n";
    let (name, out) = adapt_cargo(text, "../../../../").unwrap();
    assert_eq!(name, "mod-x");
    let doc: DocumentMut = out.parse().unwrap();
    let path = |item: &Item| item.get("path").and_then(Item::as_str).map(str::to_owned);
    assert_eq!(
        path(&doc["dependencies"]["horizon-mod-api"]).as_deref(),
        Some("../../../../horizon/crates/horizon-mod-api")
    );
    assert_eq!(
        path(&doc["target"]["cfg(windows)"]["dependencies"]["api"]).as_deref(),
        Some("../../../../horizon/crates/horizon-mod-api")
    );
    assert_eq!(doc["dependencies"]["serde"].as_str(), Some("1"));
    assert!(doc.get("workspace").is_none() && doc.get("dev-dependencies").is_none());
    assert!(doc["lib"].get("crate-type").is_none());
}

#[test]
fn cargo_paths_outside_the_sdk_are_refused() {
    for dep in [
        "x = { path = \"../other\" }",
        "x = { git = \"https://example.com/x\" }",
        "x = { path = \".horizon/sdk/api/../../secret\" }",
    ] {
        let text = format!("[package]\nname = \"m\"\nversion = \"1.0.0\"\n[dependencies]\n{dep}\n");
        assert!(adapt_cargo(&text, "../").is_err(), "{dep}");
    }
}

#[test]
fn crate_lists_each_mod_once() {
    let mods = [
        Built {
            id: "a_mod".into(),
            package: "mod-a".into(),
            version: "1.0.0".into(),
            side: "Client".into(),
        },
        Built {
            id: "b".into(),
            package: "mod-b".into(),
            version: "0.2.1".into(),
            side: "Both".into(),
        },
    ];
    let base =
        "[package]\nname = \"n\"\n[dependencies]\nmod_api = 1\n# native-gen: mods\nold = 1\n";
    let toml = crate_toml(base, &mods);
    assert!(toml.ends_with(
        "# native-gen: mods\nmod_0 = { package = \"mod-a\", path = \"mods/a_mod\" }\n\
         mod_1 = { package = \"mod-b\", path = \"mods/b\" }\n"
    ));
    assert!(!toml.contains("old = 1"));
    let list = list_rs(&mods);
    assert!(list.contains("mod_api::ModEntry::new(\"b\", mod_1::hooks()),"));
    assert!(
        list.contains(
            "BuiltMod { id: \"a_mod\", version: \"1.0.0\", side: mod_api::Side::Client },"
        )
    );
}

#[test]
fn unpack_refuses_entries_outside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let hmod = dir.path().join("x.hmod");
    let mut zip = zip::ZipWriter::new(fs::File::create(&hmod).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("src/lib.rs", opts).unwrap();
    std::io::Write::write_all(&mut zip, b"// ok").unwrap();
    zip.start_file("../escape.rs", opts).unwrap();
    zip.finish().unwrap();
    assert!(unpack(&hmod, &dir.path().join("out")).is_err());
    assert!(!dir.path().join("escape.rs").exists());
}
