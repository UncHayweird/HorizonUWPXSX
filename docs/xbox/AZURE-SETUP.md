# Sign-in setup (for later; no rush)

Needed only for signing in on the Xbox: online servers, and downloading the game files from
Mojang. Offline single-player works without it. Mojang's approval takes days to weeks, so it's
worth starting early, but nothing is waiting on it yet.

You make two things: an **app registration** in Azure (free), and an **approval request** to
Mojang. There's no password or secret involved. The only thing you copy is the app's ID.

## 1. Register the app (about 5 minutes)

1. Go to https://portal.azure.com and sign in.
2. Search for **App registrations** at the top and open it.
3. Press **New registration**.
4. **Name:** `Unofficial Xbox Java port (personal)`. People see this name when they sign in.
   Don't use "Horizon" or "Minecraft" in it.
5. **Supported account types:** pick **Personal Microsoft accounts only**.
6. **Redirect URI:** leave empty. If it insists, pick **Public client/native (mobile & desktop)**
   and enter `https://login.microsoftonline.com/common/oauth2/nativeclient`.
7. Press **Register**.
8. On the app's page, open **Authentication** in the left menu. Scroll to **Advanced settings**,
   set **Allow public client flows** to **Yes**, then press **Save**.
9. Go back to **Overview**. Copy the **Application (client) ID**, which looks like
   `1a2b3c4d-....`. It isn't secret, so you can paste it in the chat.

Don't create a client secret or a certificate. The game doesn't use one.

## 2. Ask Mojang for approval

1. Open https://aka.ms/mce-reviewappid. It leads to Mojang's "App ID review" form for Minecraft
   Java.
2. Fill in:
   - **Client ID:** the ID from step 1.9.
   - **App name:** the same name as step 1.4.
   - **Project URL:** this repo's GitHub page. Mojang can't open a private repo, so it may help to
     make it public first (it contains no Minecraft files).
   - **Description:** "Personal, unofficial port of Horizon (an open-source Minecraft Java Edition
     client written in Rust) to Xbox Developer Mode. Signs the owner in to check they own Java
     Edition, download the official game files onto their own console, and join online-mode
     servers."
3. Send it, then wait for the email. Until it's approved, sign-in stops at the Minecraft step.

## Never

- Never use another app's client ID: not Horizon's, not the official launcher's, not Bandit's.
- Never paste a password, a client secret or a sign-in code into the chat.
