# Phase 3 test: play on your Xbox

This copies the game files from your PC to the Xbox, then starts the game for real.

The app is now called **Sunset** (purple and pink triangle). It is the same app as before:
installing it updates the old one and keeps your game files. **Never uninstall it first.**

**You need:** the Horizon launcher on your PC with a nightly installed, the Xbox in Dev Mode,
and Device Portal open in a browser.

## 1. Make the zip (on the PC)

1. In the Horizon launcher, install the latest nightly and start it once, so it prepares the
   game files. Close the game.
2. In File Explorer, paste `%APPDATA%\horizon-launcher\versions` into the address bar and
   press Enter.
3. Open the folder of that nightly, then **.local**, then **horizon-client**.
4. Right-click the **26.3** folder and choose **Send to**, then **Compressed (zipped)
   folder**. Wait until `26.3.zip` appears.

The zip holds Minecraft's files from your own copy. Keep it to yourself; don't share it.

## 2. Install the new build

1. On GitHub, open **Actions**, then **xbox-horizon**, then the newest green run.
2. Download **horizon-port-N** and unzip it.
3. In Device Portal, go to **Add**, pick the `.appx` and install it. It updates the old one.

## 3. Upload the zip

1. In Device Portal, open **File explorer**.
2. Go to **LocalAppData**, then the folder starting with `UnofficialHorizonXboxPort.Game`,
   then **LocalState**.
3. Use the upload box at the bottom to upload `26.3.zip`. It's big, so wait until it
   finishes. Device Portal unpacks it into a folder named **26.3**.
4. Delete the empty **resources** folder, then rename **26.3** to **resources**.

Already did this for an earlier build? Skip this step: the files stay.

## 4. Play

1. Start **Sunset** from Dev Home.
2. The Sunset screen shows, then a plain purple screen, for a few seconds. Leave it.
3. You should get the Minecraft title screen, with readable text. The controller works on it
   at once: the D-pad or left stick moves, A presses, B goes back.
4. With the controller: make a new world and walk around for a minute.

If it shows "game files missing" or closes, go straight to step 5.

## 5. Send the logs

From the same **LocalState** folder in Device Portal, download:

- `output.txt` (and `output-previous.txt` if it closed by itself)
- `home`, then `logs`, then `latest.log`
- anything in a `crash-reports` folder inside `game` or `home`

Also say:

- Did you get the title screen? How long did it take?
- Was the text readable, or boxes?
- Did you hear sound?
- Could you make a world and move around? Did it feel smooth or choppy?
