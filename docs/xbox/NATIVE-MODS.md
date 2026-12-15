# Native mods on the console

The console can't compile Rust, and a UWP app can't load a mod library. So Sunset builds the
native mods you choose **into the app** when GitHub builds it. Each new list needs a new build
and a new install. Content mods, resource packs and shader packs don't need any of this: the
launcher's BROWSE tab installs them on the console.

## From your phone

1. Pick the mods on Horizon's site, `https://playhorizon.dev/mods`. A mod's id is the last part
   of its page's address: `https://playhorizon.dev/mods/carryon` is `carryon`.
2. In the GitHub app, open the repository (your own fork, if it isn't yours: see below).
3. Tap **Actions**, then **xbox-horizon**, then **Run workflow**.
4. In **Native mods to build in**, type the ids with commas between them, like
   `appleskin_hzn, carryon, bridgingmod`.
5. Tap **Run workflow**. A build takes 20 to 40 minutes.
6. Open the finished run. Its page lists each mod as **compiled in** or **left out**, with why.
7. Download the `horizon-port-<number>` artifact and install it over the old app, the way you
   install every build. Don't uninstall first: that deletes your worlds.
8. In Sunset's launcher, MODS shows each compiled-in mod as **BUILT IN**. They are on in every
   instance.

To keep the same mods in every build, put their ids in `xbox/native-mods.txt` (one per line,
`#` starts a comment) instead of typing them each time. A run's typed ids add to the file's.

## Your own fork

1. On GitHub, tap **Fork** on `UncHayweird/SunsetUWP`.
2. In your fork, open **Actions** and switch workflows on.
3. Optional, but needed to install a build over an earlier one: add your own signing certificate
   as the secrets `XBOX_SIGNING_PFX_BASE64` and `XBOX_SIGNING_PFX_PASSWORD` (Settings > Secrets
   and variables > Actions). Without them every build gets a new certificate, and the console only
   installs it after the old app is removed, with its worlds.
4. Then follow "From your phone" in your fork.

## What gets left out

- **Mods that change the game's own code** (`[[native.mixin]]`, `[[native.module]]`,
  `[[native.bridge]]`, `[[native.state]]`, `[[native.loop]]`, `[[internals]]` in their
  `horizon-mod.toml`). Horizon's PC launcher builds those by patching the game's source first;
  Sunset doesn't yet.
- Mods that need another mod you didn't name (add it to the list).
- Mods whose `Cargo.toml` needs code from outside their package or from git.
- Ids that aren't native mods in the registry, or have no version for 26.3.

A mod can still fail to compile against Sunset's Horizon (each mod is made for a Horizon commit;
Sunset is on `0d80655`). Then the build stops and its log names the mod's crate (`mod-<name>`):
run it again without that mod.

## How it works

- `xbox/native-gen` (run by the workflow's "Choose native mods" step) syncs Horizon's signed
  registry list as the launcher does, downloads each mod's newest version for 26.3, checks its
  size, SHA-256, signature and take-down list (`index::check_file`), and reads its manifest.
- It unpacks the mod's source into `xbox/native-mods/mods/<id>/`, points the mod's SDK paths
  (`.horizon/sdk/api/crates/...`) at this repository's `horizon/crates/...`, and lists the mods
  in the `sunset-native-mods` crate (`Cargo.toml` after `# native-gen: mods`, and
  `src/list.rs`: each mod's `hooks()` and what it was built as). The repository keeps that crate
  empty; only the build machine fills it.
- The game's UWP `main` passes the list to `horizon_game::main_with_native`, which hands it to
  Horizon's mod host, as a PC launcher's native build does.
- Each mod's package goes into the app as `horizon-native-mods/<id>` beside the exe. The game
  reads it again as it starts and refuses to start if one is missing or doesn't match.
- With mods named, the build drops `--locked`: their crates aren't in Horizon's lock file.
- Each package carries the mod's licence file; the app ships it unchanged.
