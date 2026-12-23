# Installing Zenosyne as a desktop application

`install.sh` builds the debug binaries and registers Zenosyne with your
desktop session:

- the binary goes to `~/.local/bin/zenosyne` (override with `--prefix`);
- a desktop entry goes to `~/.local/share/applications/zenosyne.desktop`,
  so it appears in the application menu;
- the icon goes to `~/.local/share/icons/hicolor/512x512/apps/zenosyne.png`;
- a systemd **user** service goes to
  `~/.config/systemd/user/zenosyne.service` and is enabled so the timer
  daemon starts with your graphical session;
- a second service, `zenosyne-shortcuts.service`, runs
  `zenosyne daemon` so the global shortcuts (below) are ready and
  listening;
- `zenosyne-slack.service` runs the Slack inbox bridge at login and restarts
  it on failure. The installer requires Node **22.18+** and pnpm and installs
  the bridge's production dependencies automatically.

There is a single `zenosyne` binary. The side panel, the dock and the
shortcut daemon are modes of it, chosen by a subcommand (`zenosyne --help`
lists them):

| Command | What it runs |
| --- | --- |
| `zenosyne` | Print the help and exit |
| `zenosyne sidebar` | The side panel: the full app in a wide strip down a screen edge |
| `zenosyne dock` | The dock: a very thin strip of today along a screen edge |
| `zenosyne daemon` | The background process that owns the global shortcuts |

Nothing needs root; everything lives under your home directory.

## Usage

```sh
scripts/install.sh              # build, install and enable for future sessions
scripts/install.sh --slack-only  # install the Slack bridge and its user service
scripts/install.sh --no-build   # reuse binaries in target/debug
scripts/install.sh --no-enable  # install the units without enabling or starting
scripts/install.sh --prefix /usr/local   # install the binary elsewhere
```

The installer does not launch the Zenosyne application. Open it from the
application menu when ready; its service will start with your next graphical
session. The installer restarts the background shortcut daemon,
`zenosyne-shortcuts.service`, and the Slack bridge, so both are ready immediately,
unless `--no-enable` is passed.

Google Tasks and Calendar sync use the public Google APIs and require no
browser helper. Every event Zenosyne writes lives on a single **Zenosyne**
calendar, created automatically on the first sync that needs it; in Settings,
scheduled tasks are native Calendar events with their task fields in private
extended properties. Undated tasks live in Google Tasks, whose API has no
custom properties; their structured task data is stored in a namespaced JSON
footer. Descriptions are user text and are never parsed for task fields.
Moving a time block preserves the deadline. Completing a task retains its
Calendar event and work history.

To remove it again:

```sh
scripts/uninstall.sh            # remove binary, entry, icon and unit
scripts/uninstall.sh --purge    # also delete config, cache, and Slack data
```

## The systemd unit

The desktop entry and systemd templates live in the repository's `resources/`
directory. In `resources/zenosyne.service.in`, `@EXEC@` is replaced with the
absolute path of the installed binary. It is a user unit bound to
`graphical-session.target`, so it starts and stops with the desktop session.

Zenosyne is Wayland-only, so the daemon needs a Wayland display. Most
Wayland sessions export `WAYLAND_DISPLAY` to the systemd user manager; if
yours does not, uncomment the `Environment=` line in the unit (or run
`systemctl --user import-environment WAYLAND_DISPLAY`).

Useful commands:

```sh
systemctl --user status zenosyne.service
systemctl --user restart zenosyne.service
journalctl --user -u zenosyne.service -f
```

### Slack service

Use `scripts/install.sh --slack-only` to install or upgrade the Slack bridge
and its systemd user service. Adding tasks from Slack requires an existing
`~/.local/bin/zenosyne` binary. If it lives at `DIR/bin/zenosyne`, pass
`--prefix DIR`.

The installer copies the Slack runtime to
`~/.local/share/zenosyne/slack` (or `$XDG_DATA_HOME/zenosyne/slack`).
The service uses an absolute Node path and the installed `zenosyne` binary;
it does not need a shell, an open terminal, or this checkout after installation.
It starts with the systemd user manager at login, independently of the GUI.

The service reads `.env` from `~/.config/zenosyne/slack/` (or
`$XDG_CONFIG_HOME/zenosyne/slack/`). The app-token cache
(`.slack-app-tokens.json`) and workspace installations
(`.slack-installations.json`) live in the Slack runtime's XDG data directory,
which is also used by manual launches.

The installer copies `slack/.env` from the checkout if the service has no
`.env` yet. It migrates the cache and workspace installations from the
previous XDG config directory or the checkout when the destination files are
missing. Stop any manually started bridge before installing so only one
process owns the rotating tokens. For a fresh setup, copy the installed
`.env.example` to `.env` and fill in the credentials. The service waits until
`.env` exists.

```sh
systemctl --user status zenosyne-slack.service
systemctl --user restart zenosyne-slack.service
journalctl --user -u zenosyne-slack.service -f
```

`--no-enable` skips enabling the service and restarts it only if it was already
running.
Uninstalling removes the service and runtime; credentials and token state
remain unless `scripts/uninstall.sh --purge` is used.

## The side panel

**Settings → View layout** controls the calendar width, the width of the time
block pane beside it, the width of the event details pane, and the screen
margin. Changes apply immediately and save automatically to this device's
settings (`views.calendar_width`, `views.time_block_width`,
`views.detail_width`, `views.margin`; see
[Settings](../docs/data-model.md#settings)). Width fields have −10/+10
buttons; the margin field has −1/+1 buttons and accepts 0–30 pixels. Values
can also be typed directly.

Widths are in logical pixels. If `calendar_width` is not set, the side panel
uses the panel width. The margin defaults
to 8 and leaves transparent space along the panel's screen edge, top and bottom
(mirrored for a right-side panel). It also applies while the time block pane is
open.

In Weekly, the panel temporarily widens to fit the configured day columns
and restores its usual width when you leave the view. If the columns exceed
the screen, scroll horizontally. On Wayland, the compositor decides the
available window size and placement.

In Daily, clicking a calendar event or a Google Task opens its details in a pane
on the right rather than over the view: the window widens by `detail_width`
beside the calendar or backlog. When the time block editor is open too, the
details pane sits to the right of it. `detail_width` is the pane's default width.

`zenosyne sidebar` opens **Zenosyne itself** as a slim panel — 200px
wide by default — down the **left** edge of the screen. It is a separate
instance of the real application, not a second, cut-down view: the same clock,
calendar and settings, just in a narrow window.

### Shortcuts

The shortcuts are owned by `zenosyne daemon`, a small process that does
nothing but register the keys through KDE's KGlobalAccel and show, hide or
reshape the panel and the dock. The main actions are:

- **Toggle Visibility** (`Super+F` by default) hides Zenosyne completely, as
  the panel or as the dock. Pressed again, it brings back the same shape as it
  was: the panel keeps running while hidden, so its tab, open panes and width
  are all as you left them.
- **Toggle Focus** (`Super+J` by default) moves the keyboard to the panel,
  showing it in place of the dock, or of nothing, if need be. Pressed while the
  panel has the keyboard, it gives the keyboard back to the window you were in
  and puts things back as it found them: the dock returns, or the panel hides.
  To know which window that was, the daemon loads a small KWin script when it
  starts. The script's own shortcut, **Zenosyne: Focus Previous Window**, is
  listed under KWin in System Settings → Shortcuts and needs no key.
- **Toggle Shape** (`Super+Shift+U` by default) switches between the panel and
  the dock. While Zenosyne is hidden it comes back in the other shape.

Each action can have **several** shortcuts, and any of them triggers it. Open
**Settings → Keyboard shortcuts**, type a combination such as `Super+J` or
`Ctrl+Alt+T` beside the action, and select **Add**; the **×** on a shortcut
drops it. Changes take effect immediately and KDE remembers them across restarts.
The actions also appear in KDE **System Settings → Shortcuts**. The daemon must
be running for the shortcuts to exist:

```sh
systemctl --user status zenosyne-shortcuts.service
systemctl --user restart zenosyne-shortcuts.service
journalctl --user -u zenosyne-shortcuts.service -f
```

Its settings are this device's `panel.*` settings, kept in the database:

| Setting | Default | Meaning |
| --- | --- | --- |
| `panel.side` | `"left"` | Which edge to anchor the panel to: `"left"` or `"right"` |
| `panel.width` | `200` | Panel width in logical pixels; set by resizing the panel. Height always fills the screen |
| `panel.toggle_visibility` | `["Super+F"]` | Global shortcuts, as `Modifier+Key`. Any number per action |
| `panel.toggle_focus` | `["Super+J"]` | |
| `panel.toggle_shape` | `["Super+Shift+U"]` | |
| `panel.toggle_reservation` | `[]` | |

The shortcuts are set in **Settings**, and are only defaults: once registered
they also appear in System Settings → Shortcuts, where they can be rebound.
The edge has no control in the app; set it with `sqlite3`, then restart
Zenosyne (`--sidebar`) for the panel to move:

```sh
sqlite3 ~/.local/share/zenosyne/zenosyne.sqlite3 \
  "INSERT INTO device_settings VALUES('panel.side','\"right\"')
   ON CONFLICT(key) DO UPDATE SET value=excluded.value"
```

Any other setting can be changed the same way: values are JSON, and a
shared setting goes in `settings` instead of `device_settings`, from where it
syncs to the other devices. Running apps reload settings within a second of a
change, though some (like the edge) only take effect when a window opens.

### Panel placement and space reservation

On Wayland the side panel is an Iced layer-shell surface, anchored directly
by the compositor. It needs no KWin position rule. The ordinary application
window continues to use the standard Iced window backend. On X11 the panel
uses that backend too, and the installer supplies its legacy KWin rule.

In Settings, the two switches under **Desktop appearance → Reserve space**
independently choose whether the dock and the side panel reduce the work
area available to maximized/tiled windows. Both default to off, preserving
the overlay behavior. These reservations require Wayland layer-shell support.

Changes apply to a visible panel immediately and to a visible dock after the
settings file is saved. Hiding a surface releases its reservation; showing it
again uses its own saved setting. The dock reserves only its visible strip
and the margin from its anchored edge, never its transparent hover/task-card
area. The panel reserves its body, including inline panes and screen gutter;
widget tooltips and popup overlays do not add reserved space. This is desktop
work-area reservation, not a native shared tiling divider or a guarantee that
floating/fullscreen windows cannot overlap it.

To run the shortcut daemon without installing it, launch it directly:

```sh
cargo run --release -- daemon
```

## Dock strip

`zenosyne dock` is a much thinner companion than the panel: a thin line
(the **Dock width** setting, 10px by default) down the left edge of the screen
showing today. It is a real `zwlr_layer_shell_v1` surface, so it needs no window rule. KDE Plasma, Sway,
Hyprland, niri and COSMIC provide that protocol; GNOME does not.

- It draws only the leftmost column of the day view, so where events overlap
  you see the one from the source you ranked highest.
- Calendar events and Google Tasks are coloured spans. Gaps are the day view's
  background colour (from the configured theme), not transparent.
- A red line marks the current time.
- Hovering a span opens a card beside the strip, level with that span.
- Clicking a span pins its card open with everything about it (the whole
  description, and for a time block every task assigned to it). It stays when
  the pointer leaves; click the span again to close it.
- A faint gray line marks each hour across the strip. Turn this off in
  Settings → Preferences.
- Settings → Desktop appearance → Desktop transition sets how the dock appears:
  the desktop default, a fade in (with a duration in ms), or instantly. The dock does this itself; the side
  panel loads a temporary KWin script effect (so it needs KDE) and carries the
  mode in its application ID, which means it loses its desktop-file icon.
- The **+** at the end of the strip opens a task form beside it. Add a title
  and optional deadline or due date, then click **Add task** (or press Enter)
  to save to Inbox. Escape or Cancel dismisses the form.
- Hover cards are click-through. The task form accepts pointer and keyboard
  input while open, including Tab to move between fields and Ctrl+V to paste.

Switching modes: in the side panel, open the calendar **Menu** and press
**Dock to screen edge**. That starts the dock and hides the panel. The small
square at the very top of the dock brings back the panel and closes the dock.

```sh
zenosyne dock
cargo run --release -- dock   # from a checkout
```

The **Toggle Shape** shortcut switches between the panel and the dock without
going through the menu.

It reads `$XDG_CONFIG_HOME/zenosyne/dock.toml` at start-up; every key is
optional:

```toml
popup_width = 300    # hover card width
popup_gap = 6        # space between strip and card
```

The strip's edge, width, left/right margin, and its two borders (each 0–5px
with its own colour) are set from **Settings → Desktop appearance** and apply
the next time the dock opens.

It shares the main app's config, theme, sign-in and day cache, and syncs today
itself every two minutes.

### Multiple Slack workspaces

The bridge supports one unlisted Slack app connected to multiple workspaces.
Follow the [multi-workspace setup](../slack/README.md#connect-multiple-workspaces-with-one-app)
to configure its HTTPS OAuth endpoint and authorize each workspace. The service
keeps workspace bot tokens and permitted user IDs in
`$XDG_DATA_HOME/zenosyne/slack/.slack-installations.json` alongside its
app-level token cache.

## Embedded location map

Every location search offers **Choose on map** and **Search recents**. Search
recents filters the places already saved, without calling Mapbox; favorites
(★) come first, then the most recently saved. Choose on map opens Mapbox GL JS
in the floating window at the right of the panel, using `iced_webview_v2` with
Chromium (CEF). Search suggestions fly to a place;
clicking the map resolves a nearby address or named feature. **Confirm** becomes
available after a valid place is selected. **Back to search** or Escape cancels
without changing the field. Home is the initial map center and search bias;
panning updates search proximity to the area being explored.

Set a Mapbox public access token in Settings. Maps and search require internet
access and a graphics driver supporting WebGL2. The first build downloads CEF;
the installed runtime is considerably larger than the Zenosyne binary.
`install.sh` copies the complete CEF runtime to `PREFIX/lib/zenosyne/cef`.
For a custom build/runtime location, set `CEF_PATH` at build time and
`ZENOSYNE_CEF_DIR` at install/runtime. Mapbox attribution remains visible.

## Database sync

Normal installs also build `core/examples/sync_database`, install it as
`zenosyne-database-sync`, and enable `zenosyne-database-sync.service`. It syncs
SQLite user documents and settings with the Turso server configured in
**Settings → Database sync** while windows are closed. The URL is this device's
`database_sync.url` setting; an empty URL disables sync. No server is configured by default. Its replica owner lock is shared with the panel and dock workers, so
only one process opens the native replica at a time. `--no-enable` installs the
unit without starting it; uninstall removes the worker and unit but keeps data.
The same service syncs with the Zenosyne sync server where that is turned on, at
the bottom of Settings.

`install-sync-server.sh` installs that server on the computer that is to run it.
It is separate from the app: `install.sh` and `uninstall.sh` leave it alone. See
[Zenosyne sync server](../docs/setup.md#zenosyne-sync-server-opt-in).

A replica that is damaged, or belongs to another server, is replaced on its own.
It can also be deleted by hand (`turso/` next to the database) while Zenosyne is
not running: it is rebuilt from the server. Never copy it to another device. Retain server backups separately.
