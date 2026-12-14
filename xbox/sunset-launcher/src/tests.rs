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
