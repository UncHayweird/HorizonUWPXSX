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

#[test]
fn crates_inside_the_package_are_kept_and_adapted_in_turn() {
    let text = "[package]\nname = \"m\"\nversion = \"1.0.0\"\n[dependencies]\n\
        core = { package = \"m-core\", path = \"src/core\" }\n";
    let (_, out, inner) = adapt_crate(text, "../../../../", "").unwrap();
    assert!(out.contains("path = \"src/core\""), "{out}");
    assert_eq!(inner, ["src/core"]);
    // The inner crate reaches the SDK two folders further up, and so does its path to Horizon.
    let text = "[package]\nname = \"m-core\"\nversion = \"1.0.0\"\n[dependencies]\n\
        api = { package = \"horizon-mod-api\", path = \"../../.horizon/sdk/api/crates/horizon-mod-api\" }\n";
    let (_, out, inner) = adapt_crate(text, "../../../../../../", "src/core").unwrap();
    assert!(
        out.contains("path = \"../../../../../../horizon/crates/horizon-mod-api\""),
        "{out}"
    );
    assert!(inner.is_empty());
}

#[test]
fn port_crates_leave_an_exported_manifest() {
    let text = "[dependencies]\na = { path = \"../a\" }\n# keep: path = \"../../../xbox/x\"\n\
        sunset-launcher = { path = \"../../../xbox/sunset-launcher\" }\n";
    assert_eq!(
        mixins::without_port_crates(text),
        "[dependencies]\na = { path = \"../a\" }\n# keep: path = \"../../../xbox/x\"\n"
    );
}

#[test]
fn a_tool_error_names_its_mod_and_reason() {
    let error = "{\n  \"code\": \"E_TARGET_NOT_FOUND\",\n  \"message\": \"no source function 'a::b'\",\n  \"mod_id\": \"freecam_plus\"\n}";
    assert_eq!(mixins::failed_mod(error).as_deref(), Some("freecam_plus"));
    assert_eq!(
        mixins::reason(error),
        "its game edit doesn't fit this build (E_TARGET_NOT_FOUND: no source function 'a::b')"
    );
    assert_eq!(mixins::failed_mod("{\"code\": \"E_METADATA\"}"), None);
}

#[test]
fn an_error_is_named_by_the_items_around_it() {
    let text = "mod other {}\nmod support {\n    fn helper() {\n        let x = 1;\n        broken();\n    }\n}\n";
    assert_eq!(mixins::names_around(text, 5), ["helper", "support"]);
    let text = "impl Game<'_> {\n    fn turn_player(&mut self) {\n        fn turn(x: f64) {}\n        oops();\n";
    assert_eq!(mixins::names_around(text, 4), ["turn", "turn_player"]);
}

#[test]
fn compile_errors_come_from_cargo_json() {
    let json = concat!(
        "{\"reason\":\"compiler-artifact\"}\n",
        "{\"reason\":\"compiler-message\",\"message\":{\"level\":\"warning\",\"message\":\"w\",\"spans\":[]}}\n",
        "{\"reason\":\"compiler-message\",\"message\":{\"level\":\"error\",\"message\":\"mismatched types\",",
        "\"spans\":[{\"is_primary\":false,\"file_name\":\"a.rs\",\"line_start\":1},",
        "{\"is_primary\":true,\"file_name\":\"crates/c/src/game.rs\",\"line_start\":42}]}}\n",
    );
    assert_eq!(
        mixins::errors(json),
        [mixins::Place {
            file: "crates/c/src/game.rs".into(),
            line: 42,
            message: "mismatched types".into(),
            code: String::new(),
            private: None,
        }]
    );
}

#[test]
fn a_crate_depends_on_a_mod_by_its_library_name() {
    let mod_cargo = "[package]\nname = \"mod-freecam-plus\"\nversion = \"2.0.1\"\n";
    assert_eq!(mixins::lib_name(mod_cargo).unwrap(), "mod_freecam_plus");
    let named = "[package]\nname = \"x\"\n[lib]\nname = \"mod_x\"\n";
    assert_eq!(mixins::lib_name(named).unwrap(), "mod_x");
    let out = mixins::add_dependency(
        "[package]\nname = \"horizon-client\"\n[dependencies]\nserde = \"1\"\n",
        "mod_freecam_plus",
        "mod-freecam-plus",
        "../../../xbox/native-mods/mods/freecam_plus",
    )
    .unwrap();
    assert!(out.contains(
        "mod_freecam_plus = { package = \"mod-freecam-plus\", path = \"../../../xbox/native-mods/mods/freecam_plus\" }"
    ), "{out}");
}

#[test]
fn inner_doc_comments_become_plain_comments() {
    let text = "//! About.\n  //! More.\nuse a::b;\n/// Outer stays.\nfn f() {}\n";
    assert_eq!(
        mixins::plain_docs(text),
        "// About.\n  // More.\nuse a::b;\n/// Outer stays.\nfn f() {}\n"
    );
}

#[test]
fn an_error_line_is_traced_to_the_code_a_mod_wrote() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/helper.rs"),
        "fn turn(game: &mut Game) {\n    // why\n    let h = game\n        .hud();\n}\n",
    )
    .unwrap();
    let game = "fn turn(game: &mut Game) {\n    let h = game.hud();\n    let r = lod\n        .ready;\n    }\n";
    assert!(mixins::code_from(game, 2, dir.path()));
    assert!(!mixins::code_from(
        "fn f() {\n    let h = game.other();\n}\n",
        2,
        dir.path()
    ));
    assert!(!mixins::code_from("}\n", 1, dir.path()));
    // `.ready` alone is too short; with the line above it is the mod's `let r = lod.ready`.
    fs::write(
        dir.path().join("src/lod.rs"),
        "fn x() { let r = lod.ready; }",
    )
    .unwrap();
    assert!(mixins::code_from(game, 4, dir.path()));
}

#[test]
fn a_written_out_module_list_goes_back_to_its_include() {
    let original =
        "mod host;\ninclude!(concat!(env!(\"OUT_DIR\"), \"/game_modules.rs\"));\nfn f() {}\n";
    let staged = "mod host;\n#[path = \"game/a.rs\"]\nmod a;\n#[path = \"game/b.rs\"]\npub(crate) mod b;\nfn f() {}\n";
    let edited = "mod host;\n#[path = \"game/a.rs\"]\nmod a;\n#[path = \"game/b.rs\"]\npub(crate) mod b;\nmod support {\n    fn s() {}\n}\nfn f() {\n    g();\n}\n";
    let out = mixins::unmaterialize(original, staged, edited).unwrap();
    assert!(
        out.contains("include!(concat!(env!(\"OUT_DIR\"), \"/game_modules.rs\"));"),
        "{out}"
    );
    assert!(!out.contains("mod a;") && !out.contains("mod b;"), "{out}");
    assert!(
        out.contains("mod host;") && out.contains("mod support") && out.contains("g();"),
        "{out}"
    );
}

#[test]
fn a_game_file_keeps_its_module_headers() {
    let original = "// game-module-visibility: pub(crate)\n//! Docs.\nfn f() {}\n";
    assert_eq!(
        mixins::with_headers(original, "fn f() {\n    g();\n}\n"),
        "// game-module-visibility: pub(crate)\nfn f() {\n    g();\n}\n"
    );
}

#[test]
fn a_literal_include_is_written_out_for_the_tool_and_stays_so() {
    let dir = tempfile::tempdir().unwrap();
    let hooks = dir.path().join("crates/game/src/hooks");
    fs::create_dir_all(hooks.join("shared")).unwrap();
    fs::write(
        hooks.join("mod.rs"),
        "include!(concat!(env!(\"OUT_DIR\"), \"/hook_modules.rs\"));\nuse a::B;\ninclude!(\"shared.rs\");\nfn after() {}\n",
    )
    .unwrap();
    fs::write(
        hooks.join("shared.rs"),
        "//! Shared.\n#[path = \"shared/book.rs\"]\nmod book;\nfn list_native_mods() {}\n    include!(\"more.rs\");\n",
    )
    .unwrap();
    fs::write(hooks.join("more.rs"), "fn more() {}").unwrap();
    // Inner attributes can't sit mid-file: such a file stays included.
    fs::write(hooks.join("attrs.rs"), "#![allow(dead_code)]\nfn a() {}\n").unwrap();
    fs::write(
        dir.path().join("crates/game/src/lib.rs"),
        "include!(\"hooks/attrs.rs\");\n",
    )
    .unwrap();
    mixins::inline_includes(dir.path()).unwrap();
    let staged = fs::read_to_string(hooks.join("mod.rs")).unwrap();
    assert_eq!(
        staged,
        "include!(concat!(env!(\"OUT_DIR\"), \"/hook_modules.rs\"));\nuse a::B;\n// Shared.\n#[path = \"shared/book.rs\"]\nmod book;\nfn list_native_mods() {}\nfn more() {}\nfn after() {}\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("crates/game/src/lib.rs")).unwrap(),
        "include!(\"hooks/attrs.rs\");\n"
    );
    // Back in the game: the generated list's include returns, `book` (the included file's own
    // module) and the edited function stay.
    let original_full = staged.clone();
    let staged = staged.replace(
        "include!(concat!(env!(\"OUT_DIR\"), \"/hook_modules.rs\"));\n",
        "#[path = \"hooks/x.rs\"]\nmod x;\n",
    );
    let edited = staged.replace(
        "fn list_native_mods() {}",
        "fn list_native_mods() { row(); }",
    );
    let out = mixins::unmaterialize(&original_full, &staged, &edited).unwrap();
    assert!(
        out.contains("include!(concat!(env!(\"OUT_DIR\"), \"/hook_modules.rs\"));"),
        "{out}"
    );
    assert!(
        !out.contains("mod x;") && !out.contains("include!(\"shared.rs\")"),
        "{out}"
    );
    assert!(out.contains("mod book;") && out.contains("row();"), "{out}");
}

#[test]
fn a_private_item_a_mod_calls_is_found_and_made_pub() {
    let e0624 = r#"{"reason":"compiler-message","message":{"message":"method `remote_block_reacts` is private","code":{"code":"E0624"},"level":"error","spans":[{"file_name":"crates/horizon-client/src/game/place.rs","line_start":9,"is_primary":true,"label":"private method","text":[{"text":"game.remote_block_reacts(x)"}]},{"file_name":"crates/horizon-client/src/game/network/remote/mod.rs","line_start":1435,"is_primary":false,"label":"private method defined here","text":[{"text":"fn remote_block_reacts("}]}],"children":[]}}"#;
    let e0603 = r#"{"reason":"compiler-message","message":{"message":"function `totem::has_death_protection` is private","code":{"code":"E0603"},"level":"error","spans":[{"file_name":"../xbox/native-mods/mods/trinkets/src/lib.rs","line_start":3,"is_primary":true,"label":"private function","text":[{"text":"x"}]}],"children":[{"message":"the function `has_death_protection` is defined here","spans":[{"file_name":"crates/horizon-client/src/game/items/totem.rs","line_start":22,"is_primary":true}]}]}}"#;
    let e0308 = r#"{"reason":"compiler-message","message":{"message":"mismatched types","code":{"code":"E0308"},"level":"error","spans":[{"file_name":"a.rs","line_start":1,"is_primary":true,"text":[{"text":"x"}]}],"children":[]}}"#;
    let places = mixins::errors(&format!("{e0624}\n{e0603}\n{e0308}\n"));
    let private: Vec<_> = places.iter().map(|p| p.private.clone()).collect();
    assert_eq!(
        private,
        [
            Some((
                "crates/horizon-client/src/game/network/remote/mod.rs".to_owned(),
                "remote_block_reacts".to_owned()
            )),
            Some((
                "crates/horizon-client/src/game/items/totem.rs".to_owned(),
                "has_death_protection".to_owned()
            )),
            None,
        ]
    );
    let text = "impl Game<'_> {\n    fn remote_block_reacts(\n        &self,\n    ) {}\n    pub(in crate::game) const fn remote_block_reacts_too() {}\n    pub(super) fn has(&self) {}\n}\npub fn remote_block_reacts() {}\n";
    assert_eq!(
        mixins::widened(text, "remote_block_reacts").unwrap(),
        "impl Game<'_> {\n    pub fn remote_block_reacts(\n        &self,\n    ) {}\n    pub(in crate::game) const fn remote_block_reacts_too() {}\n    pub(super) fn has(&self) {}\n}\npub fn remote_block_reacts() {}\n"
    );
    assert_eq!(
        mixins::widened(text, "has").unwrap(),
        text.replace("pub(super) fn has", "pub fn has")
    );
    assert_eq!(mixins::widened(text, "missing"), None);
}
