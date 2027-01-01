# Design Internals

This document explains how Zenosyne is put together and why. What is
stored, and in what shape, is in the [data model](./data-model.md); the SQLite
tables are in the [database schema](./database-schema.md). Where each feature is in
the code is in the [source map](./source-map.md).

## Architecture

- Desktop app uses [Iced](https://iced.rs) for GUI and mobile app mostly uses [Dioxus](https://dioxuslabs.com).
- Local-first approach; each device has own SQLite database, synced through Zenosyne's own sync server (`sync-server`), which you run yourself.
	- SQLite database contains cache of calendar, task, and other cloud data, and also app-specific data like habit information.
- Uses Google to back calendar, tasks, and contact data.

### Crates and programs

| Path | What it is |
| --- | --- |
| `core/` (`zenosyne-core`) | Everything that doesn't draw: Google APIs and OAuth, the calendar repository and write worker, task metadata, time-block membership and reconciliation, habits, life areas, routines, settings, database sync. It has no UI dependencies, so it cross-compiles for Android |
| `desktop/` (`zenosyne`) | The Iced desktop app. The side panel, the dock and the shortcut daemon are this one binary started with different flags |
| `dioxus/` (`zenosyne-dioxus`) | The Android app (and a Dioxus desktop build). Its screens arrange data from `core`; it has no business logic of its own. The home-screen widget is drawn natively in Kotlin from a JSON file the app writes |
| `sync-server/` (`zenosyne-sync-server`) | The [sync server](./setup.md#database-sync). It stores what devices send and tells the others; it knows nothing of what is synced |
| `webextension/` | The browser extension. It sends the current page to the inbox through a native messaging host, `zenosyne webextension` |
| `slack/` | A Slack app that adds a message to the inbox through the same native host |

Both apps write through the same `core` functions, so a task, event or habit
behaves the same on either. Where the apps differ, it is in what they offer,
not in the rules: the task lists, for example, are computed by shared code so
a task is in the same list on both.

### Desktop processes

The panel, the dock and the shortcut daemon talk over Unix sockets in
`$XDG_RUNTIME_DIR` (`desktop/ipc.rs`). A request is one word and so is the
reply; the side panel also accepts JSON inbox requests, which is how the
native messaging host adds tasks to a running app. See
[Shortcut daemon](./shortcut-daemon.md).

Anything blocking (network calls, sound decoding, D-Bus notifications,
database writes) runs on a thread through `desktop/blocking.rs`, with its
result delivered back as a message, so `update` never drops a frame.

## Reading the calendar

Every calendar consumer (both apps, the dock and reminders) reads through
`calendar::repository`. One database transaction:

1. Assembles the confirmed Google records: calendar events, normalized Google
   Tasks and stored sleep.
2. Applies the **overlay** of local edits still on their way to Google (see
   below), exactly once.
3. Returns the events together with which dates were covered and a revision
   number, so an older result can never replace a newer one on screen.

The UI keeps one set of events for the loaded range, and each view selects
from it. Navigating doesn't save anything.

### Noticing changes

Several processes write the database: the app itself, the Google write worker,
the sync worker, and other Zenosyne processes. Triggers bump a
counter in `zenosyne_change_counters` whenever a watched table changes
(`core/src/local_changes.rs`). The apps look when the file system says that the
database was written to (`local_changes::Watch`), and every couple of seconds
besides. They read the counters first, and reread only the parts whose counter
moved (`desktop/local_poll.rs`, `dioxus/src/app/polling.rs`).

### Syncing with Google

Calendar events are fetched incrementally with Google's sync tokens
(`calendar/api/incremental.rs`), one token per calendar. `google_sync_windows`
records which dates have been fetched, including empty ones, so a day with no
events isn't fetched again and again.

## Writing to Google

Writes go to Google straight away; only new tasks are kept while offline
(`core/src/calendar/operations.rs`):

1. The edit is **recorded locally** in `google_entities`: the item's wanted
   state, marked as sending. The overlay shows it at once, greyed out and
   locked, and in italics. Views draw this copy as soon as it is recorded,
   ahead of the sync that follows the edit: on the phone,
   `calendar_data::newest` picks it over what the last sync returned.
2. A single **worker thread** sends writes one at a time, in the order they
   were made, so an edit can't overtake the creation of its item.
3. On success the mark is cleared. On failure the local copy is dropped, so
   the item falls back to what Google has, and the failure is logged in the
   activity log. A new task is kept instead, as its local copy is the only
   one: it shows in italics with a grey outline, can be changed, and is sent
   again after later syncs until Google has it. Nothing else is retried.
4. A fetch that started **after** Google confirmed the write marks it
   observed. Until then the local copy wins over fetched data, so a fetch that
   began before the write can't put the old version back. Observed copies are
   pruned after an hour.

A write cut off by the process quitting is given up on after ten minutes,
and its item is unlocked. A new task cut off this way is kept and sent again.

### Deletes and series edits

Some writes change more than the item they name:

- A **delete** of "this and following" or "all" occurrences takes other
  occurrences with it. They stay in view, locked, until Google confirms, then
  leave together.
- An **edit** of "this and following" or "all" occurrences changes the other
  occurrences in its scope, and the tasks planned in them when the series is
  a time block's. They are locked until Google's copy of the series has been
  fetched back (`calendar::series::refresh`). Meanwhile, when the edit moved
  the occurrence in time, the overlay moves the others in scope by the same
  wall-clock amount, so a whole series in view moves together the moment it
  is saved.

These are kept in local-only documents (`google_deletes`,
`google_series_edits`) beside the rows in `google_entities`.

### Identities

Google IDs change: a task moving between Google Tasks and Calendar gets a new
one, and retiming or splitting a series renames its occurrences. Zenosyne's
own task ID never changes, and `google_id_map` maps every remote ID an item has
had back to the ID the interface already knows it by. Anything that must
survive a move (work sessions, routines, block membership) refers to the task
ID or a block key, never a Google ID. See [Identifiers](./data-model.md#identifiers).

## Time blocks

`timeblocking::membership` is the only code that decides which block a task
is in. Both apps, the dock, search and layout ask it rather than comparing
keys, because keys of recurring blocks hold Google instance IDs, which change.

Tasks repeating with a block are their own Google series. Rather than copying
every block change to them, `timeblocking::reconcile` reads what Google has
and makes the writes that bring the tasks back in step: after the write
worker's queue empties following a calendar or task write, and after a sync
at most every five minutes. It never rewrites the past, and running it twice
writes nothing the second time. It is tested against an in-memory fake of
Google. See [Keeping Google in step](./data-model.md#keeping-google-in-step).

`zenosyne --check-time-blocks` prints what it would change without
changing anything.

## Sharing between devices

Each device talks to Google itself. Everything else that is shared goes
through the Zenosyne sync server (`sync-server`, and `core/src/database_sync` on
the devices), with which an edit reaches the other devices at once: habits, brain dumps, work
sessions, alarms, the notepad, projects, routines, settings and note metadata.

All of it merges **field by field**, by the same rules. Each device keeps the
latest version of every field with the time it was set, so two devices editing
different parts of the same thing both keep their changes, and of two edits to
one field the later wins, whenever each device happens to connect. There is no
history to replay. On the server a device only writes rows under its own name,
so the server never has to choose between two devices' versions.

Only the process holding an OS lock talks to the server; the SQLite file
stays readable by everything else, including the Android widget. Credentials,
Google caches and device preferences are never replicated. See
[Device sync](./database-schema.md#device-sync) and
[Merge rules](./database-schema.md#merge-rules).

Notes are Markdown files, synced by whatever syncs the folder (Syncthing, for
example); only their metadata goes through the sync server. See [Notes](./notes.md).

## Movement and sound

What moves, how far and for how long is worked out in `core/src/motion/`, as
plain functions of time that both apps draw from. A `Cue` names a moment, such
as `Tick`, `Habit` or `Drop`, and says how hard its row squashes, which leaves
it lets go of and, through `core/src/sounds/interface.rs`, what it sounds like.

- **Desktop.** `desktop/motion.rs` looks at each message before and after the
  update loop acts on it and works out the cue, so features don't report one.
  The widgets in `desktop/ui/motion.rs` ask for frames themselves while they
  have something to draw, and for none otherwise. Interface sounds have their
  own output stream and are left out while an alarm rings.
- **Phone.** A view calls `motion::cue`, and `dioxus/src/motion.js` animates it.
  The stylesheet for the navigation's pictures is generated from the same poses
  the desktop draws. Sounds are rendered in core, sent to the page the first
  time each is needed, and skipped in silent and vibrate mode.
- **The tree** shows how much of today's tasks and habits is done, with the
  day's workouts and its step and water goals (`motion/growth.rs`). It starts each day bare, opens at least one cluster for
  the first thing done, and opens all of them only when the day is finished.

## Safety rules

- **Never overwrite data that couldn't be parsed.** A document, task footer,
  `ttData` property or secrets file from a newer build is refused rather than
  replaced with an empty one. Task metadata rejects unknown fields for the
  same reason.
- **Empty shared sections are not stored**, so a new device can't sync away
  existing data.
- **Settings are saved against a baseline**, so writing them doesn't put back
  what another device changed.
- **Test runs never touch real data.** `config::isolated()` points every path
  at a scratch directory, and writes are answered locally instead of being
  sent to Google or the sync server.

## Design Constraints

The design of this app is, in part, constrainted by the fact that:

- Google Task API does not allow for reading/writing the time of day of a due date or deadline (only day).
- Google Task API does not allow writing the deadline field (only due date).
- Integrates only with the KDE Plasma desktop environment on Linux.
- The Zoom API is typically completely restricted for organization-managed accounts by administrators.
