# Zenosyne Slack App

The task's description holds the **whole message** (text, attachments and file
links) plus a link that opens the message in Slack. Slack redirects that link
to the desktop app when it is installed. The link form also takes an optional
**due date** and **deadline**, stored the way the app stores them (the due day
on the task, the deadline in structured task metadata).

## What you get

Slack only lets a third-party app add entries to the **shortcuts menu** and the
**message actions menu**. It cannot add an item to Slack's built-in "Connect
apps" area, which belongs to Slack itself. Within that limit, this app appears
in every place Slack offers an app:

| Where | How |
| --- | --- |
| Message actions menu | Hover a message → **⋯** → **Add to inbox** |
| Shortcuts menu / global | **Add to inbox** opens a small form (link, optional title, note, due date and deadline) |
| Slash command | `/add-to-inbox <link> [note]` |
| App Home | A **Home** tab with the same instructions |

## Focus status and notifications

While a time block or a routine is under way, Zenosyne can change your Slack
status and pause your Slack notifications in every connected workspace.
Choose when in Zenosyne's **Settings → Slack**: "Change Slack message when"
and "Pause Slack notifications when" each take "In a time block", "In a
routine", or both. The status is 🧘 "Focusing with Zenosyne" unless you
change its emoji and text. Reset restores both.

The side panel tells the bridge what it wants over a private Unix socket,
`$XDG_RUNTIME_DIR/zenosyne-slack.sock`, whenever that changes and every 20
seconds while it wants anything. The bridge then calls Slack with your own
user token:

- The status is set with the time block's end as its expiry. A routine has
  no end time, so its status is held 15–25 minutes at a time and renewed
  while the routine stays open.
- Notifications are snoozed until the same end. A longer snooze you already
  had is left as it is.
- When it is over, the status you had before comes back (unless it has
  expired), and the snooze ends. A status or snooze you changed by hand in
  the meantime is left alone.
- If Zenosyne stops reporting for a minute (it was closed, or crashed),
  everything is undone. If the bridge stops too, Slack clears the status and
  the snooze by itself at their end times.

This needs the user scopes `users.profile:read`, `users.profile:write`,
`dnd:read` and `dnd:write`, which `manifest.yaml` lists. **Workspaces
connected before these scopes existed must be connected again**: update the
app from the manifest, then open the private connection link once per
workspace. The bridge lists the workspaces still missing them at startup.

## Requirements

- Node **22.18+** (this project runs TypeScript directly, without a build
  step, using Node's type stripping).
- The `zenosyne` binary built from this repository and reachable on `PATH`,
  or `ZENOSYNE_BIN` pointing at it.

## 1. Build Zenosyne

```sh
cargo build --release
export ZENOSYNE_BIN="$PWD/target/release/zenosyne"
```

## 2. Create the Slack app

1. Go to <https://api.slack.com/apps> → **Create New App** → **From a
   manifest**.
2. Pick your workspace and paste `manifest.yaml` from this directory.
3. Configure the OAuth installation endpoint described below. Each workspace
   connects through OAuth and stores its own bot token.
4. **Basic Information** → **App-Level Tokens** → generate a token with the
   `connections:write` scope. Copy **both** the rotating access
   token (`xoxe.xapp-…`) and refresh token when shown; Slack shows them only once.
5. **Basic Information** → **App Credentials** → copy the client ID and client
   secret. These are required to refresh the app-level token.

## 3. Run it

```sh
cd slack
pnpm install
cp .env.example .env   # fill in tokens, client ID, and client secret
pnpm start
```

Leave it running while you use Slack. Socket Mode receives events over its own connection. Connecting workspaces
uses the HTTPS installation endpoint described below.

For automatic startup, run `scripts/install.sh --slack-only` from the repository
root. This installs and enables the **`zenosyne-slack.service`** systemd user service,
copies the current `.env` on first installation, migrates saved credentials,
and starts the bridge. The bridge uses `~/.local/bin/zenosyne` to add tasks. Pass
`--prefix DIR` if your existing binary is at `DIR/bin/zenosyne`.
Stop a manually running `pnpm start` before switching to the service.
After installation, edit `~/.config/zenosyne/slack/.env` and
use `systemctl --user restart zenosyne-slack.service` to apply changes.
See [the installation guide](../scripts/README.md#slack-service) for paths,
logs, and uninstall behavior.

### App-level token rotation

Set `SLACK_APP_TOKEN`, `SLACK_APP_REFRESH_TOKEN`, `SLACK_CLIENT_ID`, and
`SLACK_CLIENT_SECRET` in `.env`. The app calls
`oauth.v2.access` with `grant_type=refresh_token` on its first startup and
then refreshes five minutes before expiration, using Slack's `expires_in`.
It reconnects Socket Mode with each replacement access token.

Every new access/refresh pair is saved atomically to `.slack-app-tokens.json`
with owner-only permissions. Manual and systemd launches share
`$XDG_DATA_HOME/zenosyne/slack/` (normally `~/.local/share/zenosyne/slack/`).
The cache takes precedence over the original tokens in `.env` on later starts
because refresh tokens are single-use. Keep this file across restarts and run
only one bridge. When replacing the app credentials with a newly generated
pair, stop the app and remove the old cache first.

The bot token and the Socket Mode app token have separate lifecycles. This
refresh token rotates only the app-level token; the manifest's bot OAuth
rotation setting is independent. A long-lived `xapp-…` app token is still
supported without refresh/client credentials: omit `SLACK_APP_REFRESH_TOKEN`.

See [Slack's token rotation guide](https://docs.slack.dev/authentication/using-token-rotation/).

## Connect multiple workspaces with one app

Use **unlisted distribution** for your personal workspaces. You do not need a
Slack Marketplace listing. Each workspace still needs its own authorization;
use the same connection link once per workspace.

1. Keep your existing Slack app and its Socket Mode app-level credentials.
   In **OAuth & Permissions**, keep **bot token rotation disabled** (the
   manifest default). App-level token rotation remains supported separately.
2. Choose an HTTPS hostname and forward its `/slack/*` paths to the bridge at
   `http://127.0.0.1:3000`, using a reverse proxy or HTTPS tunnel on this machine.
   Register `https://YOUR-HOST/slack/oauth/callback` under **OAuth & Permissions
   → Redirect URLs**. The URL must match exactly. The listener binds only to
   loopback; expose it through your HTTPS proxy.
3. In **Manage Distribution → Share Your App with Other Workspaces**, complete
   Slack's checklist and click **Activate Public Distribution**. Keep Socket
   Mode enabled. Do not submit a Marketplace listing for this personal setup.
4. Add to the bridge's `.env` (for the installed service, edit
   `~/.config/zenosyne/slack/.env`):

   ```dotenv
   SLACK_CLIENT_ID=your-client-id
   SLACK_CLIENT_SECRET=your-client-secret
   SLACK_REDIRECT_URI=https://YOUR-HOST/slack/oauth/callback
   # SLACK_OAUTH_PORT=3000
   ```

   Keep `SLACK_APP_TOKEN` and its app-level refresh settings. Restart the
   manual bridge or the systemd service after editing `.env`. To upgrade and
   restart the installed bridge, run `scripts/install.sh --slack-only`.
5. Open the **private connection link** printed at startup. For the service:

   ```sh
   journalctl --user -u zenosyne-slack.service -n 50 --no-pager
   ```

   Choose a workspace and authorize using **your own Slack account**. The
   installer account becomes the only account allowed to add to your inbox
   from that workspace. Repeat with the same link for each workspace,
   **including the original workspace**, to register all their tokens locally.
   New connections work immediately without restarting the bridge.

The link contains a private setup key: anyone holding it can connect their own
workspace to your local inbox. Keep it and proxy access logs private. The key
changes on every process restart; get the latest link from startup output.
Authorization also uses a browser cookie and expiring, single-use OAuth state.
Complete one workspace connection at a time in the same browser. Admin approval
policies still apply. If approval requires another person, have them approve the
app, then finish the connection as your own account.

Tokens and the allowed user for each workspace are saved atomically with
owner-only permissions in `.slack-installations.json` alongside the app-token
cache. Both files survive upgrades and ordinary uninstall. On upgrade, the
bridge migrates files from the previous XDG config directory or the checkout
when the corresponding files are missing from the data directory. If you
previously used custom paths, stop the bridge and move those files to
`$XDG_DATA_HOME/zenosyne/slack/` before starting the upgraded bridge.
A reinstall by the same user updates tokens; a different user cannot replace
an existing workspace's owner. To disconnect a workspace, stop the bridge,
uninstall the app from that workspace in Slack, remove its entry from the
installation file, then restart. Enterprise organization-wide installation and
rotating **bot** tokens are not supported by this personal bridge.

See [Slack's distribution guide](https://docs.slack.dev/app-management/distribution/)
and [OAuth guide](https://docs.slack.dev/authentication/installing-with-oauth/).

## How it fits together

```
Slack (shortcut / command / home)
  └─ app.ts                       (builds the task from the Slack message)
       └─ zenosyne.ts             (spawns the native host, frames one message)
            └─ zenosyne webextension
                 ├─ integrations::recognize/fetch   (Gmail subject, if any)
                 ├─ ipc::WINDOW / SIDEBAR / DOCK    (running app writes it)
                 └─ inbox::add                      (fallback if the app is closed)
```

The reply is reported back to Slack as an ephemeral message (or a DM, for the
form). On success you get the task title and a link; on failure you get the
error and the full debug trace, exactly as the browser popup does.

## Scripts

```sh
pnpm start       # run the app
pnpm run dev     # run and restart on change
pnpm test        # unit tests (format helpers and the native-host bridge)
pnpm run typecheck
```

## Troubleshooting

- **`Failed to retrieve a new WSS URL` with `invalid_auth`.** Slack rejected
  the app-level token used to open Socket Mode. If the bridge exits at startup,
  restore Socket Mode before opening the workspace connection link.
  [Slack API reference](https://docs.slack.dev/reference/methods/apps.connections.open/)

  Stop the bridge and generate a fresh rotating app-level token with
  `connections:write` under **Basic Information → App-Level Tokens**. Set both
  `SLACK_APP_TOKEN` and `SLACK_APP_REFRESH_TOKEN` in `slack/.env` for a manual
  run or `~/.config/zenosyne/slack/.env` for the installed service. Confirm that
  `SLACK_CLIENT_ID` and `SLACK_CLIENT_SECRET` are from the same Slack app.
  Move `.slack-app-tokens.json` out of the XDG data directory so the bridge
  uses the new credentials. Keep `.slack-installations.json` to preserve your
  workspace connections. Restart the bridge and check for
  `Zenosyne Slack app is running (socket mode).`
- **`Connect a workspace` and `Forward HTTPS /slack/*`.** These are OAuth
  setup messages. Forward HTTPS `/slack/*` through your proxy or tunnel to the
  loopback address printed at startup (default `http://127.0.0.1:3000`). If the
  tunnel hostname changes, update `SLACK_REDIRECT_URI` and Slack's registered
  **OAuth & Permissions → Redirect URLs** to match, then restart the bridge.
  Use the latest link from startup and keep it private.
- **`Connect these workspaces again`.** The listed workspaces are missing the
  user token Zenosyne needs to change your status and pause notifications.
  Update the Slack app from `manifest.yaml`, then open the latest private link
  once per listed workspace and authorize again with the Slack account that
  connected it originally.
- **Menu entry appears, but Slack says “Sorry, that didn’t work. Try again?”**:
  the menu is registered with Slack even when the local bridge is offline.
  Run `cd slack && pnpm start` from the repository root and check that it prints
  `Zenosyne Slack app is running (socket mode).` If startup reports missing
  `SLACK_CLIENT_ID` or `SLACK_CLIENT_SECRET`, add both from the app's
  **Basic Information → App Credentials** to `slack/.env` and start again.
  Leave the bridge running while using the shortcut.
- **`Could not run zenosyne`**: set `ZENOSYNE_BIN` in `.env`, or put the
  binary on `PATH`. The app prints the path it tried in the error trace.
- **Nothing appears on a message**: the message shortcut must be enabled in the
  app manifest and the app installed after adding it.
- **A Slack link adds only the link, not the text**: the bot cannot read that
  channel. Invite it with `/invite @Zenosyne`, or add the `channels:history` /
  `groups:history` scope and reinstall.
