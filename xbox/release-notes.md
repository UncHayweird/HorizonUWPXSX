Sunset is an **unofficial** port of [Horizon](https://github.com/horizon-rust/horizon), a Rust
reimplementation of Minecraft: Java Edition, to an Xbox in **Developer Mode**. It is not made or
supported by the Horizon project, Mojang or Microsoft.

**Consoles:** works on the Xbox Series X. It **may work** on an Xbox Series S or an Xbox One, but
that is **untested and unverified**.

**No game files are included.** You need your own copy of Minecraft: Java Edition, and a Windows
PC to prepare the game files with Horizon's launcher (this build's Horizon is upstream commit
`0d80655`, game-file layout schema 7; files from a much newer Horizon may not load). How to install:
[docs/xbox/INSTALL.md](@REPO@/blob/@COMMIT@/docs/xbox/INSTALL.md).

**No native mods are built in.** Content mods, resource packs and shader packs install from the
launcher's BROWSE tab on the console. To build Sunset with native mods, see
[docs/xbox/NATIVE-MODS.md](@REPO@/blob/@COMMIT@/docs/xbox/NATIVE-MODS.md).

**Download:** `Sunset-build-@BUILD@.zip` below holds the app (`Sunset_0.2.@BUILD@.0_x64.appx`),
the runtime it needs (`Dependencies`) and the licences (`licenses`). Install it over an earlier
Sunset; never uninstall first, which deletes your worlds and game files.

Built from commit [`@COMMIT@`](@REPO@/tree/@COMMIT@). Sunset is LGPL-3.0-or-later, as Horizon is
(Horizon's code from before its move to the LGPL is also MIT); its complete source is that commit.
Every outside library in the game is listed with its licence in `licenses/THIRD-PARTY-LICENSES.txt`.
