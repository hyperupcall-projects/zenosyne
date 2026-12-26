# Setup

Zenosyne talks to a few services you set up yourself. This guide explains each one: what it is for, how to get it running, and what to enter in the app.

| Service | What it is for | Required |
| --- | --- | --- |
| [Database sync](#database-sync) | Sharing data and settings between devices | Yes |
| [Encryption password](#encryption-password-optional) | Sharing the Google sign-in and the Mapbox and OpenRouter tokens, encrypted | No, but it saves signing in on each device |
| [Google Cloud OAuth client](#google-cloud-oauth-client) | Calendar, Tasks, Gmail and contacts | Yes |
| [Google sign-in](#google-sign-in) | Using that client with your account | Yes |
| [Notes folder](#notes-folder) | Markdown notes | Yes |
| [Mapbox](#mapbox-optional) | Place search and travel time | No |
| [OpenRouter](#openrouter-optional) | AI for voice, images and extraction | No |
| [Notifications](#notifications-optional) | Reminders and alarms on Android | No |
| [Fitness Tracker](#fitness-tracker-optional) | Counting your steps on Android | No |
| [Power button](#power-button-optional) | Opening Zenosyne by holding the power button on Android | No |

Set up your first device (usually the desktop) completely before adding others. Settings that are shared between devices, such as the Google client and the Mapbox token, then reach every later device through database sync, so only device-specific things need entering again.

## Where to enter things

- **Desktop app**: everything is in **Settings**.
- **Android app**: the first start walks through a setup flow with one page per section of this guide, in the same order, and each page links to its section here. Afterwards, everything is in **Settings**, and **Settings → Application → Run setup** goes through the pages again.

The Android setup flow keeps its place: the page you are on and everything you have typed is saved as you type, so leaving the app reopens setup on the same page with the same text. The app opens only once the last page is done. Required pages cannot be left with **Next** until they are done; optional ones have **Skip**. Phones that were already configured before the setup flow existed skip it.

## Database sync

Each device keeps its own local SQLite database. Habits, goals, settings, routines, alarms and the rest are swapped between devices through the Zenosyne sync server, a small program that **you** run, usually on your desktop or a home server. An edit shows on your other devices in well under a second, on a good connection.

While the phone app is closed, Android allows a sync about every 30 minutes, if you use the widget, and otherwise the next time you open the app.

Sleep nights come from Google Calendar on each device; they appear after that
device refreshes Google. The weekly sleep schedule still syncs through the server.
Upgrade every syncing device together, and restart all Zenosyne processes on
each. A device left on an older version may stop syncing until it is upgraded; it
keeps its edits meanwhile.

### Installing the server

You need a Linux computer that is on whenever your devices should sync. It needs [Rust](https://rustup.rs) and a C compiler. In a copy of this repository on that computer:

```sh
scripts/install-sync-server.sh
```

This builds the server, installs it as `~/.local/bin/zenosyne-sync-server`, and starts it as a systemd user service, `zenosyne-sync-server.service`, that also starts with the computer. At the end it prints the password to enter on your devices. To see it again:

```sh
~/.local/bin/zenosyne-sync-server password
```

The server listens on `127.0.0.1:8090`, which only that computer can reach. Use `--port` for another port.

<details>
<summary>Without systemd, or without building on that computer</summary>

Build it elsewhere with `cargo build --release -p zenosyne-sync-server` and copy `target/release/zenosyne-sync-server`. It is one file, but the computer has to have the same kind of processor and a C library at least as new.

Run it however you run services:

```sh
zenosyne-sync-server --listen 127.0.0.1:8090 --data /var/lib/zenosyne-sync-server
```

`--data` is where it keeps `sync.sqlite3` and `password`. Without it, that is `~/.local/share/zenosyne-sync-server`. Print the password with the same `--data`.

</details>

### Reaching it with Tailscale (recommended)

[Tailscale](https://tailscale.com) gives your devices a private network that works from anywhere, so a phone can sync on mobile data without opening any port to the internet. Its free tier is plenty.

1. Install Tailscale on the server and sign in.
2. Install Tailscale on every other device and sign in with the **same** account. Leave it connected.
3. In the [Tailscale admin console](https://login.tailscale.com/admin/dns), under **DNS**, enable **MagicDNS** and **HTTPS certificates**.
4. On the server, put the sync server on your tailnet with HTTPS:

   ```sh
   sudo tailscale serve --bg --https 8444 8090
   ```

   `8444` is the port your devices use, and `8090` the one the server listens on. `tailscale serve status` shows what is being served.
5. The address is `https://<machine-name>.<tailnet-name>.ts.net:8444`, such as `https://desktop.tail1234.ts.net:8444`. Find the full name in the Tailscale app, or with `tailscale status --json | jq -r .Self.DNSName` on the server.

Any other HTTPS proxy will do, if it lets a request stay open for 30 seconds. Do not put the port on a network without one, as the password would be sent unencrypted.

### Connecting your devices

Enter the same address and password on **every** device: devices sync only with others that use the same server.

- **Desktop**: under **Settings → Database sync**, then press **Connect**. The address is saved once the server has answered and accepted the password.
- **Android**: on the sync page of setup, or later under **Settings → Database sync**. Setup does not continue until **Connect and sync** has succeeded. It tests the connection, saves the address, and waits, with a progress bar, until everything the server holds is on the device. That gives up after three minutes; the first sync of a large history can take a minute.

The first device fills the server with all it has, and the others merge with that. To check that it works, change something on one device and watch it appear on another.

Database sync comes first in setup because, once it works, a new device receives your shared settings, including the Google client from the next section.

### Updating or removing it

Run `scripts/install-sync-server.sh` again after updating the repository. The port, the data and the password stay. `--uninstall` removes the server and keeps its data.

To change the password, delete `~/.local/share/zenosyne-sync-server/password`, run `systemctl --user restart zenosyne-sync-server`, and enter the new one on every device.

The server's data needs no backup. If it is lost, the devices fill the server again.

### If it does not connect

- *The server did not accept the password*: print it again, on the server.
- *This is not a Zenosyne sync server*: the address leads to something else. Check the port.
- *Timed out*: the device can't reach the server. Check that Tailscale is connected on it, that the server is awake, and that `tailscale serve status` lists the port.
- *Connection refused*: nothing is listening. See `systemctl --user status zenosyne-sync-server` on the server, and check that the port in `tailscale serve status` is the one it listens on.
- *Certificate errors*: use the full `*.ts.net` name, not the machine's short name or its `100.x.y.z` address, and check that HTTPS certificates are enabled for the tailnet.
- *It takes up to about 40 seconds after a phone changes networks*: the old connection can die without the phone being told. Edits made on the phone go out right away all the same.

`journalctl --user -u zenosyne-sync-server` shows the server's messages.

## Encryption password (optional)

The Google sign-in, the Mapbox token and the OpenRouter key are shared between devices through database sync, encrypted with a password you choose. The password itself is never synced: each device keeps its own copy, in private storage beside its Google sign-in.

- **First device**: choose a password under **Settings → Application → Encryption password** and press **Save**. Once it has one, the device shares its Google sign-in, and the tokens you save afterwards.
- **Each other device**: enter the same password. On Android, the setup flow asks for it on its own page right after database sync, so the password opens what your other devices shared: the Google sign-in page then shows you as signed in, and the Mapbox and OpenRouter pages show the tokens already filled in, with whether each one works. Nothing needs typing again.

A wrong password is refused rather than saved. Changing the password on a device that can already open what is shared encrypts it again with the new one; enter the new one on your other devices too. Skip this page to sign in to Google on each device yourself, if you use neither Mapbox nor OpenRouter.

## Google Cloud OAuth client

Calendar, Tasks, Gmail and contacts are read from Google with an OAuth client that lives in **your own** Google Cloud project. Nothing passes through a Zenosyne server; there isn't one. Google's free tier is plenty.

You need one client for all your devices. It is a shared setting: once one device has it and database sync works, other devices receive it, and the Android setup fills it in for you, since the database has finished syncing by the time you reach this page.

To create one:

1. Open the [Google Cloud console](https://console.cloud.google.com) and sign in with the Google account whose calendar you want to use.
2. Create a project: project picker at the top → **New project**. Any name works, such as `Zenosyne`.
3. Enable the APIs the app uses. Go to **APIs & Services → Library**, search for each of these and press **Enable**:
   - **Google Calendar API**
   - **Google Tasks API**
   - **Gmail API** (to read the subject of Gmail links added as tasks)
   - **People API** (for contacts and the directory on the People screen)
4. Configure the consent screen. Go to **APIs & Services → OAuth consent screen** (called **Google Auth Platform** in newer consoles):
   - **App name**: anything, such as `Zenosyne`. Use your own email for the support and developer contact addresses.
   - **Audience / User type**: **External** (or **Internal** if your account is in a Google Workspace organisation and you only use it there).
   - **Test users**: add your own Google address, and any other account you will sign in with. While the app is in *Testing*, only test users can sign in.
   - You do not need to add scopes here, or submit the app for verification.
5. Create the client. Go to **APIs & Services → Credentials** (or **Google Auth Platform → Clients**) → **Create credentials → OAuth client ID**:
   - **Application type**: **Desktop app**, on every platform including Android. The app signs in with a loopback (`http://127.0.0.1`) redirect, which only Desktop clients allow; an *Android* client type does **not** work.
   - **Name**: anything.
6. Copy the **Client ID** (ends in `.apps.googleusercontent.com`) and **Client secret** (usually starts with `GOCSPX-`) into the app. You can reopen the client in the console later to copy them again.

Both the ID and the secret are required.

> [!NOTE]
> Google calls the secret of a Desktop client a secret, but it does not treat it as confidential: it identifies the client rather than protecting it. Sign-in is protected with PKCE.

### Common problems

- If you see *"Access blocked: app has not completed the Google verification process"* and the project is in **Testing**, check that your account is on the test users list (step 4).
- *"redirect_uri_mismatch"* or *"invalid_client"*: the client is not of type **Desktop app**, or the ID or secret was pasted with a missing character.
- If you see *"Token has been expired or revoked"*, choose **Sign in again** in the desktop error dialog or **Connect Google** on Android. Zenosyne automatically refreshes short-lived access tokens using the saved refresh token. If your OAuth project is **External** and **Testing**, Google expires the refresh token seven days after you grant access. For regular use with that project, open **Google Auth Platform → Audience**, select **Publish app** to switch to **In production**, then reconnect Google on each device. [Google's OAuth audience settings](https://support.google.com/cloud/answer/15549945)

## Google sign-in

Sign in on one device. With an [encryption password](#encryption-password-optional), that device shares its sign-in, and every device given the same password uses it without signing in. Without one, each device signs in on its own. Choose **Connect Google Calendar** in desktop Settings or **Connect Google** on Android to open Google's sign-in page. To renew an existing sign-in on desktop, choose **Reconnect**.

1. Choose the Google account you want to connect: Google asks every time. If the project is in **Testing**, use an account you added as a test user.
2. If Google shows an unverified-app warning for your own OAuth client, press **Advanced → Go to Zenosyne (unsafe)**.
3. Tick **every** permission (calendar, tasks, Gmail read-only, contacts, directory) and press **Continue**.
4. The browser shows *Signed in*. On Android, use **Return to Zenosyne**, or switch back to the app yourself.

Each device keeps its sign-in in private storage (encrypted on Android). The shared copy is synced only encrypted with your password, and holds no more than the account and its refresh token. If Google stops accepting a device's sign-in, as it does after a week for a project in **Testing**, signing in again on any one device renews it for the others too.

Every device should use the same Google account: your time blocks, tasks and the Zenosyne calendar belong to it. A device signed in to another account than the shared one says so above its calendar; sign in again there and choose the shared account. Disconnecting Google on a device leaves the shared sign-in for the others, and that device signs in again on its own.

If sign-in times out (it waits three minutes), try again. Add more Google accounts later from the People screen.

## Notes folder

Notes are plain Markdown files, one per note, in a folder you choose on each device. They are **not** synced through the database: share the folder between devices with [Syncthing](https://syncthing.net) (free, peer-to-peer, and nothing in the cloud), or any other file sync.

1. Choose a notes folder on your first device.
2. Install Syncthing on each device. On Android, use a Syncthing app such as *Syncthing-Fork* from F-Droid or Google Play.
3. Pair the devices: on each, **Add remote device** with the other's device ID (Syncthing shows it as a QR code).
4. Share the notes folder from the first device. Accept it on the others and choose where it goes, such as `Documents/Notes` on a phone.
5. Wait for the first sync to finish.
6. Choose that folder in Zenosyne on each device. On Android, press **Choose folder** and pick it in the system folder picker, allowing access when asked; Android only lets the app into folders you grant it, so a typed path does not work there.

> [!TIP]
> Set the shared folder to *Send & Receive* on every device, so notes written anywhere reach the others.

## Mapbox (optional)

A [Mapbox](https://mapbox.com) access token lets you search for places when giving an event or task a location, and work out travel time between events. Without one, locations are plain text and there is no travel time. Mapbox's free tier is plenty for one person.

1. Create a Mapbox account and sign in.
2. Open [Access tokens](https://account.mapbox.com/access-tokens/).
3. Use the **Default public token**, or press **Create a token** for one just for Zenosyne (the default public scopes are enough). Public tokens start with `pk.`.
4. Save an [encryption password](#encryption-password-optional), then paste the token under **Settings → Travel**. It saves by itself once you stop typing; clear the field to remove the token.

A green **✔** beside the field's label shows the token works; otherwise the app says **✖ Token fails** below the field, with the reason. It asks Mapbox's [token lookup](https://docs.mapbox.com/api/accounts/tokens/#retrieve-a-token), which is free and changes nothing. Database sync shares the encrypted token between devices; on each additional device, the same encryption password unlocks it.

## OpenRouter (optional)

An [OpenRouter](https://openrouter.ai) API key gives Zenosyne access to AI models, for turning speech and pictures into text and for pulling event and task details out of text. OpenRouter is paid per use; a few dollars of credit lasts a long time.

1. Create an OpenRouter account and add some credit under **Settings → Credits**.
2. Open **Settings → Keys** (or [openrouter.ai/settings/keys](https://openrouter.ai/settings/keys)) and press **Create key**. Optionally give it a credit limit.
3. Save an [encryption password](#encryption-password-optional), then paste the key, which starts with `sk-or-v1-`, into an OpenRouter tab under **Settings → AI**. It saves by itself once you stop typing; clear the field to remove the key.

A green **✔** beside the field's label shows the token works; otherwise the app says **✖ Token fails** below the field, with the reason. It asks for the key's details at OpenRouter's `/api/v1/key`, which is free and uses no credit. Database sync shares the encrypted key and the OpenRouter and Ollama model IDs for voice, images and text extraction. Model IDs save automatically after you finish typing. Set server addresses and Whisper paths for each device under **Settings → AI**.

Leave it blank to go without AI features.

## Notifications (optional)

On Android, reminders for events and tasks, alarms and bedtime notices are shown as notifications, and since Android 13 apps must ask before posting them.

Press **Allow notifications** and accept the prompt. If you said no before, Android may not ask again: turn them on in Android's **Settings → Apps → Zenosyne → Notifications**. The app warns you when notifications are switched off.

On Android 12 only, also allow **Alarms & reminders** for Zenosyne in the same app settings, so alarms ring exactly on time (Android 13 and later grant this to calendar apps). On phones that are aggressive about battery saving, consider setting Zenosyne's battery usage to **Unrestricted**.

Reminder settings are under **Settings → Reminders**.

**Sleep alarm access** on this page offers notification and exact-alarm access
for ringing wake-up alarms. Press **Allow sleep alarms** and accept the Android
prompts. Adding or re-enabling an alarm under **Settings → Sleep → Sleep alarms**
automatically requests any missing access. See [Sleep alarms](sleep-alarms.md)
for sounds, per-alarm volumes, background delivery and the custom alarm-screen
investigation.

## Fitness Tracker (optional)

The [Fitness Tracker](fitness-tracker.md#steps) can count your steps all day with the phone's own step sensor. Turn on **Count steps automatically** and accept Android's prompt for physical activity. Android shows a notification with the number of steps while it counts.

If you said no before, Android may not ask again: allow **Physical activity** in Android's **Settings → Apps → Zenosyne → Permissions**.

Setup leaves this page out on a device without a step sensor. Whether steps are counted is set on each phone, and can be changed later under **Settings → Fitness Tracker**.

## Power button (optional)

On Android, pressing and holding the power button can open Zenosyne instead of Google's assistant:

- **Unlocked**, the whole app opens as a quick look over what you were doing. Tap the bar at the top to dismiss it, or tap anything in the app to keep it open as usual.
- **Locked**, today's schedule is shown read-only over the lock screen, as the home-screen widget draws it. Nothing else is visible until you unlock; **Open Zenosyne** asks for your PIN or fingerprint and then opens the app.

Before either, the **tilt menu** appears: eight buttons, two across and four down. Tilt the phone so that the side and end nearest to a button go down, and it opens at once. Turning the phone clockwise or anticlockwise reaches the right and left too. You can also tap a button. To go on to the app or the schedule, keep the phone as it is for a moment, or tap the line below the buttons. Tapping around the menu, or Back, puts it away. On a locked phone, choosing a button asks you to unlock first.

Android does not tell apps when the power button is let go of, so the menu cannot tell a short hold from a long one. Keeping the phone still is what counts instead. How long that takes, how far to tilt, what each button does and whether there is a menu at all are under **Settings → Power button**, once the power button opens Zenosyne. The menu is left out on a phone that cannot sense how it is turned, and with TalkBack on it waits for a tap.

Android only lets the digital assistant use that gesture, so Zenosyne becomes your digital assistant while this is on:

1. Turn on **Open Zenosyne with the power button**. Android's digital assistant page opens.
2. Choose **Zenosyne** as the **Digital assistant app**.
3. If holding the power button still opens the power menu, set **Settings → System → Gestures → Press and hold power button** to **Digital assistant**. On Samsung phones, the side key is set under **Settings → Advanced features → Side button**.

How a tilt chooses a button is in `TiltGrid.kt`. `scripts/test-tilt-grid.sh` checks it, and needs only `kotlinc`.

To go back to another assistant, turn the switch off under **Settings → Power button** and choose it on the page that opens.

The lock screen shows the schedule from the last time the app or the widget synced. It cannot show anything after a restart until the phone has been unlocked once, because Android keeps app data encrypted until then.

## When you are done

Your day loads from Google, and habits, goals and settings arrive from your other devices through database sync; the first sync can take a minute. Every setting here can be changed later in **Settings**. On Android, long-press the home screen and add the **Zenosyne** widget to see the day at a glance.
