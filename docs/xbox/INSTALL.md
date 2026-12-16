# Installing Sunset

Sunset is an unofficial port of [Horizon](https://github.com/horizon-rust/horizon), a Rust
reimplementation of Minecraft: Java Edition, to an Xbox in Developer Mode. It is not made or
supported by the Horizon project, Mojang or Microsoft.

| Console | State |
|---|---|
| Xbox Series X | **Works.** Tested and verified. |
| Xbox Series S | **May work: untested and unverified.** |
| Xbox One (any model) | **May work: untested and unverified.** |

## What you need

- An Xbox in **Developer Mode**, with **Device Portal** turned on. Microsoft's guide:
  https://learn.microsoft.com/en-us/windows/uwp/xbox-apps/devkit-activation (it needs a Microsoft
  Partner Center developer account). Device Portal is in Dev Home, under Remote Access Settings.
- A **Windows PC** on the same network, with a web browser.
- Your own copy of **Minecraft: Java Edition**, and **Horizon's launcher** on the PC:
  https://playhorizon.dev/download. Sunset holds no game files: it uses the ones Horizon's
  launcher prepares from your copy.
- A **controller**. A USB keyboard works too; a mouse doesn't.

## 1. Prepare the game files (on the PC)

1. In Horizon's launcher, sign in, install a version (a nightly works) and start it once, so it
   prepares the game files. Close the game.
2. In File Explorer, paste `%APPDATA%\horizon-launcher\versions` into the address bar and press
   Enter.
3. Open the folder of that version, then **.local**, then **horizon-client**.
4. Right-click the **26.3** folder and choose **Send to**, then **Compressed (zipped) folder**.
   Wait until `26.3.zip` appears.

The zip holds Minecraft's files from your own copy. Keep it to yourself; don't share it.

## 2. Install Sunset

1. Download `Sunset-build-N.zip` from the newest release on the
   [Releases page](https://github.com/UncHayweird/SunsetUWP/releases) and unzip it.
2. On the PC, open Device Portal: the address Dev Home shows, like `https://<address>:11443`.
   Accept the certificate warning and sign in.
3. Under **My games & apps**, press **Add**.
4. Pick `Sunset_0.2.N.0_x64.appx` and press **Next**.
5. If it asks for dependencies, add `Dependencies\x64\Microsoft.VCLibs.x64.14.00.appx`.
6. Press **Start** and wait until it's done.

**Updating:** install the new build the same way, over the old one. **Never uninstall Sunset
first**: that deletes your worlds and game files.

## 3. Set it to Game

Skip this if **Treat UWP apps as games by default** is ticked in Device Portal's settings.

1. On the Xbox, open **Dev Home**.
2. Highlight **Sunset**.
3. Press the **View** button (two squares), then **View details**.
4. Set **App type** to **Game**.

As an App, the console gives it less memory, and on an Xbox One no DirectX 12.

## 4. Upload the game files

1. In Device Portal, open **File explorer**.
2. Go to **LocalAppData**, then the folder starting with `UnofficialHorizonXboxPort.Game`, then
   **LocalState**. Not there yet? Start Sunset once from Dev Home, close it, and look again.
3. Use the upload box at the bottom to upload `26.3.zip`. It's big: wait until it finishes.
   Device Portal unpacks it into a folder named **26.3**, and Sunset finds it there.
4. If Sunset still says no game files were found (`output.txt` says why), delete the empty
   **resources** folder, if there is one, and rename **26.3** to **resources**.

Updates keep the files. Keep only one game-files folder in LocalState: to replace them, delete
the old folder before uploading the new one.

## 5. Play

1. Start **Sunset** from Dev Home. Sunset's launcher opens; **PLAY** starts the game.
2. The controller works at once: the left stick or D-pad moves, **A** presses, **B** goes back.
3. Optional: **SIGN IN** on the PLAY tab to play as your Microsoft account (your name and skin;
   joining online servers is not tested on the console yet). Go to the address it shows on your phone or PC and enter its code. Keep
   Sunset open on the Xbox while you do. Signed out, the game plays offline.
4. **BROWSE** installs content mods, resource packs and shader packs. Native mods have to be
   compiled into Sunset: see [NATIVE-MODS.md](NATIVE-MODS.md). Releases have none built in.

Leaving Sunset (the Xbox button, then another app) can end it: the console ends a suspended
Sunset by its own rule. Your world is saved first.

## If something goes wrong

In Device Portal's **File explorer**, Sunset's **LocalState** folder holds what the last start
did: `output.txt` (and `output-previous.txt`, the start before), and `home\logs\latest.log`.
Game files that don't load usually say why there. The files must come from a Horizon close to
the one the release is built on (its notes say which); files from a much newer Horizon may not
load.
