# Phase 2 test: first start of the game on your Xbox

This is the game itself, but without game files yet. It should open and show a screen
saying the game files are missing. That screen proves the window, graphics, text and input
all work on the console. Getting the game files onto the console comes next (phase 3).

**You need:** the Xbox in Dev Mode, Device Portal turned on, and a browser on the same network.

## 1. Download

1. On GitHub, open this repo, then **Actions**, then **xbox-horizon**.
2. Open the newest run with a green tick.
3. Under **Artifacts**, download **horizon-port-N** and unzip it.

Inside are:
- `HorizonPort_0.2.N.0_x64.appx`: the app.
- `Dependencies/x64/Microsoft.VCLibs.x64.14.00.appx`: a runtime it needs.
- A `.cer` file and a `build-info` folder. Ignore those.

Ignore the **horizon-prepare-N** artifact for now.

## 2. Install

1. In the browser, open `https://<xbox-ip>:11443`. Dev Home shows the address.
2. Under **My games & apps**, press **Add**.
3. Pick the `.appx` file and press **Next**.
4. If it asks for dependencies, add `Microsoft.VCLibs.x64.14.00.appx`.
5. Press **Start** and wait until it says it's done.

## 3. Set it to Game

Don't skip this. As an App it gets less memory and no cores of its own. The log says which
it ran as.

1. On the Xbox, open **Dev Home**.
2. Highlight **Horizon port (unofficial)**.
3. Press the **View** button (two squares), then **View details**.
4. Set **App type** to **Game**.

## 4. Run

1. Start it from Dev Home.
2. Wait up to 30 seconds.
3. You should see a screen saying the game files are missing.
4. Press a few buttons on the controller, then press **A**. The app should close.
5. Start it again. If you have a USB keyboard, press **Esc**: it should close.
6. Start it again. If you have a USB mouse, move it over **Quit**: the button should
   light up. Click it: the app should close.
7. If nothing closes it: press the Xbox button, highlight the app, press **Menu** (three
   lines), then **Quit**.

## 5. Send the log

1. In Device Portal, open **File explorer**.
2. Go to **LocalAppData**, then the folder starting with `UnofficialHorizonXboxPort.Game`,
   then **LocalState**.
3. Download `output.txt`.
4. Open **game**, then **logs**, and download `latest.log` if it's there.
5. If a `crash-reports` folder is in **game** or **home**, download what's in it.
6. Paste the files into the chat.

Also say:
- What did you see: the splash screen, a black screen, or the "files missing" screen?
- Which of A, Esc and the mouse closed it?
- Did you see a mouse pointer?

If the install failed, send the error message instead. The log holds no personal data.
