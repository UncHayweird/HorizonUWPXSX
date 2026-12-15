use super::*;
use std::fs;

fn package(game: &Path, folder: &str, id: &str, extra: &str) -> PathBuf {
    let dir = game.join(folder).join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("horizon-mod.toml"),
        format!(
            "id = \"{id}\"\nname = \"Mod {id}\"\nversion = \"1.0.0\"\napi = \"0.2\"\nside = \"both\"\ncapabilities = [\"registries\"]\n{extra}"
        ),
    )
    .unwrap();
    dir
}

#[test]
fn content_mods_are_ready_and_off_until_switched_on() {
    let game = tempfile::tempdir().unwrap();
    package(game.path(), DIR, "day_counter", "");
    let checks = check(game.path());
    assert_eq!(checks.len(), 1);
    let c = &checks[0];
    assert_eq!((c.id.as_str(), c.kind, c.on), ("day_counter", Kind::Content, false));
    assert_eq!(c.status, Status::Ready);
    assert_eq!(c.detail(), "Content mod · 1.0.0");

    set_on(game.path(), "day_counter", true).unwrap();
    assert!(check(game.path())[0].on);
    assert_eq!(
        fs::read_to_string(game.path().join("horizon-mods.txt")).unwrap(),
        "mod.day_counter:true\n"
    );
    assert_eq!(play_blocker(&check(game.path()), game.path()), None);

    set_on(game.path(), "day_counter", false).unwrap();
    assert!(!check(game.path())[0].on);
}

#[test]
fn a_mod_for_another_api_is_blocked_with_the_reason() {
    let game = tempfile::tempdir().unwrap();
    let dir = package(game.path(), DIR, "old", "");
    let toml = dir.join("horizon-mod.toml");
    let text = fs::read_to_string(&toml).unwrap().replace("api = \"0.2\"", "api = \"0.1\"");
    fs::write(&toml, text).unwrap();
    let c = &check(game.path())[0];
    assert_eq!(c.kind, Kind::Unreadable);
    assert!(!c.can_turn_on());
    let Status::Blocked(why) = &c.status else { panic!() };
    assert!(why.starts_with("Made for a different Horizon version"), "{why}");
}

#[test]
fn a_broken_file_is_listed_not_skipped() {
    let game = tempfile::tempdir().unwrap();
    fs::create_dir_all(game.path().join(DIR)).unwrap();
    fs::write(game.path().join(DIR).join("broken.hmod"), b"not a zip").unwrap();
    let c = &check(game.path())[0];
    assert_eq!((c.id.as_str(), c.kind), ("broken", Kind::Unreadable));
    assert!(!c.can_turn_on());
}

#[test]
fn switching_on_a_mod_with_a_missing_dependency_is_caught_before_play() {
    let game = tempfile::tempdir().unwrap();
    package(game.path(), DIR, "needs_lib", "[dependencies]\nsome_lib = \"1\"\n");
    set_on(game.path(), "needs_lib", true).unwrap();
    let checks = check(game.path());
    let why = play_blocker(&checks, game.path()).expect("the loader would refuse it");
    assert!(why.contains("some_lib"), "{why}");
}

#[test]
fn a_switched_on_mod_that_cannot_run_blocks_play() {
    let game = tempfile::tempdir().unwrap();
    fs::create_dir_all(game.path().join(DIR)).unwrap();
    fs::write(game.path().join(DIR).join("broken.hmod"), b"not a zip").unwrap();
    set_on(game.path(), "broken", true).unwrap();
    let why = play_blocker(&check(game.path()), game.path()).unwrap();
    assert!(why.starts_with("broken is on but can't run"), "{why}");
}

#[test]
fn set_on_keeps_the_files_other_lines() {
    let game = tempfile::tempdir().unwrap();
    fs::write(
        game.path().join("horizon-mods.txt"),
        "mod.a:true\nkey.a.zoom:key.keyboard.c\nwasm.memory_cap_mib:256\n",
    )
    .unwrap();
    set_on(game.path(), "b", true).unwrap();
    let text = fs::read_to_string(game.path().join("horizon-mods.txt")).unwrap();
    assert_eq!(
        text,
        "mod.a:true\nmod.b:true\nkey.a.zoom:key.keyboard.c\nwasm.memory_cap_mib:256\n"
    );
}

#[test]
fn instances_are_made_selected_launched_and_deleted() {
    use crate::instances::{self, MAIN};
    let state = tempfile::tempdir().unwrap();
    let main = state.path().join("game");
    fs::create_dir_all(main.join("saves").join("World")).unwrap();
    fs::write(main.join("options.txt"), "guiScale:4\n").unwrap();
    assert_eq!(instances::state_dir(&state.path().join("launcher")), state.path());

    let made = instances::create(state.path(), &main).unwrap();
    assert_eq!(made, "Instance 2");
    let dir = state.path().join("instances").join("Instance 2");
    assert_eq!(fs::read_to_string(dir.join("options.txt")).unwrap(), "guiScale:4\n");
    assert_eq!(instances::state_dir(&dir), state.path());

    let list = instances::list(state.path());
    let names: Vec<_> = list.iter().map(|i| (i.name.as_str(), i.selected, i.worlds)).collect();
    assert_eq!(names, [(MAIN, true, 1), ("Instance 2", false, 0)]);

    instances::launch(state.path(), "Instance 2").unwrap();
    assert_eq!(instances::selected(state.path()).as_deref(), Some("Instance 2"));
    assert_eq!(fs::read_to_string(state.path().join(instances::LAUNCH)).unwrap(), "Instance 2");
    assert!(instances::list(state.path())[1].selected);
    assert!(instances::select(state.path(), "Nope").is_err());
    assert!(instances::delete(state.path(), MAIN).is_err());
    instances::delete(state.path(), "Instance 2").unwrap();
    assert!(!dir.exists());
    assert_eq!(instances::selected(state.path()), None);
}

#[test]
fn instance_names_cannot_leave_the_folder() {
    use crate::instances::valid_name;
    assert!(valid_name("Instance 2"));
    for bad in ["", "..", "a/b", "a\\b", " x", "C:", &"x".repeat(33)] {
        assert!(!valid_name(bad), "{bad}");
    }
}

#[test]
fn packs_are_listed_and_removed_by_plain_names_only() {
    use crate::packs::{self, Folder};
    let game = tempfile::tempdir().unwrap();
    let dir = game.path().join("resourcepacks");
    fs::create_dir_all(dir.join("Unpacked")).unwrap();
    fs::write(dir.join("b.zip"), "x").unwrap();
    fs::write(dir.join(".b.zip.part"), "x").unwrap();
    assert_eq!(packs::installed(game.path(), Folder::Resource), ["b.zip", "Unpacked"]);
    assert!(packs::remove(game.path(), Folder::Resource, "../resourcepacks").is_err());
    packs::remove(game.path(), Folder::Resource, "Unpacked").unwrap();
    packs::remove(game.path(), Folder::Resource, "b.zip").unwrap();
    assert!(packs::installed(game.path(), Folder::Resource).is_empty());
    assert!(packs::installed(game.path(), Folder::Shader).is_empty());
}

#[test]
fn built_in_native_mods_are_always_on_and_an_instance_copy_is_unused() {
    let game = tempfile::tempdir().unwrap();
    let exe = tempfile::tempdir().unwrap();
    let native = "[native]\ngame = \"26.3\"\nhorizon = \"f00125f61f794aaa3d4e950d301f353b35b6ee3d\"\nmixins = \"e59da9094f0c2fdda6c627fe9eff22dec6a906f0\"\n";
    for root in [exe.path(), game.path()] {
        let dir = package(root, NATIVE_DIR, "carryon", native);
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"mod-carryon\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/lib.rs"), "").unwrap();
    }
    let checks = check_with(game.path(), Some(&exe.path().join(NATIVE_DIR)));
    assert_eq!(checks.len(), 2);
    let built = checks.iter().find(|c| c.status == Status::BuiltIn).unwrap();
    assert!(built.on && !built.can_turn_on());
    let copy = checks.iter().find(|c| c.status != Status::BuiltIn).unwrap();
    let Status::Blocked(why) = &copy.status else { panic!() };
    assert!(why.starts_with("Built into this build already"), "{why}");
}
