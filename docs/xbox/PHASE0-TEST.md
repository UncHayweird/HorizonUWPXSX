# Phase 0 test: run the spike on your Xbox

The spike is a small test app, not the game. It checks what your console allows and writes a
report file. It doesn't touch any Minecraft files.

**You need:** the Xbox in Dev Mode, Device Portal turned on, and a browser on the same network.

## 1. Download

1. On GitHub, open this repo, then **Actions**, then **xbox**.
2. Open the newest run with a green tick.
3. Under **Artifacts**, download **xbox-spike-N** and unzip it.

Inside are:
- `HorizonPortSpike_0.1.N.0_x64.appx`: the app.
- `Dependencies/x64/Microsoft.VCLibs.x64.14.00.appx`: a runtime it needs.
- A `.cer` file and a `build-info` folder. Ignore those.

## 2. Install

1. In the browser, open `https://<xbox-ip>:11443`. Dev Home shows the address.
2. Accept the certificate warning and sign in.
3. Under **My games & apps**, press **Add**.
4. Pick the `.appx` file and press **Next**.
5. If it asks for dependencies, add `Microsoft.VCLibs.x64.14.00.appx`.
6. Press **Start** and wait until it says it's done.

## 3. Set it to Game

Skip this if you already ticked **Treat UWP apps as games by default** in Device Portal Settings.

1. On the Xbox, open **Dev Home**.
2. Highlight **Horizon port spike (unofficial)**.
3. Press the **View** button (two squares), then **View details**.
4. Set **App type** to **Game**.

## 4. Run

1. Start it from Dev Home.
2. The splash screen can stay for up to 30 seconds while it runs its tests. You may hear a short beep.
3. Then you should see a colour-changing background and a spinning triangle.
4. Move the **left stick** and hold **A**. The triangle should move and turn white.
5. Leave it running for 20 seconds, then press the Xbox button and go back to Dev Home.

If the screen stays black or on the splash screen, wait 30 seconds anyway, then close it.

## 5. Send the report

1. In Device Portal, open **File explorer**.
2. Go to **LocalAppData**, then the folder starting with `UnofficialHorizonXboxPort.Spike`, then **LocalState**.
3. Download `spike-report.txt`.
4. Paste the whole file into the chat.

Also say:
- Did the colours change?
- Did the triangle move with the stick?
- Did you hear a beep?

If the install failed, send the error message instead. The report holds no personal data. It has
the console model, OS version, hardware details and test results.
