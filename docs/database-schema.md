# Database schema

This is a reference for the local SQLite database, every table and trigger in
it, and the JSON stored in its columns. For what the data *means* and how it
fits with Google and the files on disk, see the [data model](./data-model.md).

## The file

There is one database per device:

| Platform | Path |
| --- | --- |
| Linux | `$XDG_DATA_HOME/zenosyne/zenosyne.sqlite3` (normally `~/.local/share/zenosyne/zenosyne.sqlite3`) |
| Android | `<app files dir>/data/zenosyne/zenosyne.sqlite3` |
| Tests | A scratch directory per run (see `config::isolated`) |

The path comes from `task_db::path()` (`core/src/task_db.rs`).

How the file is opened:

- **Mode `0600`.** The file holds personal data, so `Database::open` restricts
  it to the current user.
- **`PRAGMA foreign_keys = ON`** is set on every connection.
- **`busy_timeout` of 10 s.** The desktop app, the dock, the shortcut daemon,
  the sync worker and the Google write worker all write to the file at once.
  Writes use `BEGIN IMMEDIATE`, so they queue up instead of failing.
- **WAL journal mode.** The UI thread reads without waiting for the sync
  worker's transactions. The file stores the mode once it is set.
  If another connection is mid-transaction, switching fails and the
  next open tries again.

### Versioning

The schema version is stored in `PRAGMA user_version`.

| `user_version` | Meaning |
| --- | --- |
| `0` | New file. `Database::open` creates the schema. |
| `2` through `30` | Upgraded to 31 on open: see below. |
| `6` | Like 5, with the app's tables, indexes and triggers prefixed `timeparagon_` instead of `timeslay_`, and the built-in calendar sources' IDs prefixed `timeparagon:` instead of `timeslay:`. |
| `7` | Adds the synced `notes` metadata table. |
| `8` | Creates the incremental Google sync cache during upgrade and reinstalls synced data tables and triggers. |
| `9` | Removes monthly view snapshots, separates confirmed tasks from desired edits, and tracks changes to all calendar inputs. |
| `10` | Keeps every shared setting in `settings`, and no longer replicates `sleep_nights`. |
| `11` | Normalizes habits, brain dumps and task work. |
| `12` | Habit log entries are keyed by an ID instead of their position (`habit_log_entries` becomes `habit_entries`). |
| `13` | `google_sync_events` gains the generated `task` column and two indexes, so a view reads only its own dates' rows. |
| `14` | `task_aliases` and `google_entities` are keyed by `(calendar_id, event_id)` instead of one string joining them. |
| `15` | The habit, brain dump and task work tables are `STRICT` and check that related columns agree. |
| `16` | Caches and this device's own state leave `documents` for `caches` and `device_state`. |
| `17` | Drops `counter`, `google_task_backend_state` and the desktop's `routes` cache, which nothing reads. |
| `18` | Work sessions recorded under a Google Task's Google identity move to the task's Zenosyne ID. |
| `19` | Work sessions and distractions keep a task's and a block's parts in columns of their own (`task_work_sessions` and `task_work_distractions` become `work_sessions` and `work_distractions`). |
| `20` | Every habit is in a life area: `habits.area_id` is `NOT NULL`. |
| `21` | The app's tables, indexes and triggers are prefixed `zenosyne_` instead of `timeparagon_` (or `timeslay_`), and the built-in calendar sources' IDs are prefixed `zenosyne:` instead of `timeparagon:` (or `timeslay:`). |
| `22` | AI model IDs are shared settings instead of this device's own. |
| `23` | Hidden events are shared in `event_metadata`. |
| `24` | Everything shared syncs field by field ([Device sync](#device-sync)). The tables of the two formats before it go. |
| `25` | The [food tables](#food). |
| `26` | The tables of [measurements](#measurements), [screen time](#screen-time) and [dashboards](#dashboards). `food_weights` becomes readings. |
| `27` | The [fitness tables](#fitness). |
| `28` | The trackers' units become `appearance.*` settings. |
| `29` | [Measurements](#measurements) and their rules have tables of their own. |
| `30` | `food_workouts` becomes [workouts](#fitness). |
| `31` | Current (`task_db::SCHEMA_VERSION`). [Notes](#notes-metadata) have tags. |
| anything else | Refused: `Unsupported database schema N; expected 31`. |

A build refuses a file from a newer version, so every Zenosyne process on a
device (panel, dock, shortcut daemon, sync service, browser host) has to be
upgraded together. A device still on a build from before version 24 stops
syncing once another has upgraded, keeps its edits, and sends them after its
own upgrade (see [Moving from the old formats](#moving-from-the-old-formats)).

Every statement in setup is idempotent (`CREATE … IF NOT EXISTS`,
`INSERT OR IGNORE`). Setup runs inside one `IMMEDIATE` transaction, so two
processes setting up at once, or a crash halfway through, cause no harm. Once a
file is stamped with the current version, setup is skipped, because the apps
open the database many times a minute.

**30 → 31** (`settings::schema::create_data`) adds the `tags` column to `notes`,
empty for every note. Tags that arrived from an upgraded device before this one
was are filled in from sync's cells.

**29 → 30** moves the food diary's activities to the Fitness Tracker. After
sync's own setup, so that the result is shared, `fitness::store::adopt_food_workouts`
turns each row of `food_workouts` into one of `fitness_workouts` with the same
ID, day, energy and length, and drops the table. Its `activity` is the number in
`code`, the ID of an activity that is always offered where there is one (`12150`
becomes `running`), or `other` with the name as its comment for one that was
typed in. As with weights before, every device moves its own copy, the move
counts as older than any edit, and a workout some device has already moved is
left alone. An activity recorded on a device that is not upgraded yet does not
reach the others until it is.

**28 → 29** creates the tables of [measurements](#measurements) other than
`habit_rules`, which was there. After sync's own setup, so that the result is
shared:

- `metrics::store::adopt_readings` moves `metric_readings` to
  `measurement_readings` and `metric_definitions` to `measurements`, whose IDs
  are whole keys (`custom:<id>`), and drops the old tables.
- `metrics::rules::adopt_objectives` turns the `metric` each objective in
  `shared.projects` had into the rule `objective-<id>` with the one milestone
  `objective-<id>/1`, and leaves the rule's ID with the objective.

The IDs are the same on every device, and the move counts as older than any
edit, so devices that are upgraded one after the other agree. A rule or reading
changed on a device that is not upgraded yet does not reach the new tables, so
all of them should be upgraded together.

**27 → 28** changes no table. `settings::share_units` turns the units chosen in
the Food Tracker (`food.imperial`, `food.kilojoules`) and in the Fitness Tracker
(`fitness.units`, `fitness.kilojoules`) into `appearance.distance_unit`,
`weight_unit`, `speed_unit` and `energy_unit`. They count as older than any edit
and never replace a unit that was already chosen there. The old rows stay for
devices still on an older build. It also stores the gender of a profile whose
gender was left at the old default, because an unset one now means that none was
chosen.

**26 → 27** creates the [fitness tables](#fitness) with their triggers. Nothing
else changes, and a device already in sync shares them from then on.

**25 → 26** creates the tables of [measurements](#measurements),
[screen time](#screen-time) and [dashboards](#dashboards). Then, after sync's
own setup so that the result is shared, `metrics::store::adopt_weights` moves
each row of `food_weights` to `measurement_readings` under the ID
`body.weight/<date>` and drops the table. Every device does this with its own
copy when it is upgraded. The move counts as older than any edit, and a day
some device has already moved is left alone, so a weight changed or deleted
since stays that way. Until a device is upgraded, the weights it records do
not reach the others.

**24 → 25** creates the [food tables](#food) with their triggers. Nothing else
changes, and a device already in sync shares them from then on.

**23 → 24** (`database_sync::store::enroll`, last in the setup transaction)
moves to field-by-field sync. See
[Moving from the old formats](#moving-from-the-old-formats).

**19 → 20** (`relational::make_strict`, like 14 → 15) fills missing habit
area IDs and rebuilds `habits` with `area_id NOT NULL`. Unassigned habits have
the area `'0'`, including habits received without one.

**18 → 19** (`relational::move_work_tables`) moves the rows of
`task_work_sessions` and `task_work_distractions`, which kept a task or a
block as one string, to `work_sessions` and `work_distractions`, which keep
its parts in columns of their own (see
[Normalized habits](#normalized-habits-brain-dumps-and-task-work)). Each row
keeps its `id` and whether it is still to be sent, and the old tables go with
their triggers and indexes. A row whose task or block fits none of the shapes
fails the upgrade, and the file is left as it was.

**17 → 18** (`relational::rekey_work_sessions`, after the move to 19) moves
work started on a Google Task before the task had its Zenosyne ID. Such a
session was kept under the task's Google identity (`task_calendar_id`,
`task_event_id`), which changes when the task moves. Where that identity is
in `task_aliases`, the session moves to the task's ID. The moved session is a
new row, with the `id` a session from before sessions had one would have
under the task's ID (`codec::session_id`), so devices that move the same
session agree on it, and the old row's deletion is sent with it. If the session
is already there under the task's ID, because another device moved it and sent
it here, the copy under the Google identity is deleted. A session whose
identity is no task's alias keeps it.

**16 → 17** drops what nothing reads any more: the `counter` table, which
allocated task IDs before they were random; `google_task_backend_state`, which
copied each task's metadata as Google last confirmed it; and the desktop's
`routes` cache, which held the same trips as the `travel.routes` settings.

**15 → 16** (`Database::move_local_documents`) creates `caches` and
`device_state` and moves the [documents](#documents) that are not shared into
them, so `documents` holds only what devices share. A row already moved wins.

**14 → 15** (`relational::make_strict`, before the setup transaction, since
it turns foreign keys off) rebuilds each table of
[Normalized habits](#normalized-habits-brain-dumps-and-task-work) as `STRICT`
with its new `CHECK`s, copying its rows, then reinstalls its change counters
and indexes in the same transaction and checks foreign keys before committing. If
any row does not fit, nothing changes and a warning is logged: the file still
opens and is stamped 15, with the tables as they were.

**13 → 14** (`Database::split_item_keys`) rebuilds `task_aliases` and
`google_entities`, whose keys were one string (`calendar/event` and
`calendar` newline `event`), with the two key columns `calendar_id` and
`event_id`. A value without its separator was never looked up and is
dropped, as is an alias of a task that no longer exists. The overlay's change
triggers are installed again on the rebuilt table.

**12 → 13** (`calendar::api::incremental::install_schema`) adds
`google_sync_events.task` and the indexes `google_sync_events_time` and
`google_sync_events_tasks` (see [Incremental Google sync cache](#incremental-google-sync-cache)).
Nothing is rewritten: the column is computed from each row's event.

**11 → 12** (`relational::migrate_log_entries`) moves each row of
`habit_log_entries`, keyed by `(habit_id, date, kind, position)`, into
`habit_entries`, keyed by `(habit_id, date, id)`; see
[Normalized habits](#normalized-habits-brain-dumps-and-task-work). Each row keeps
whether it is still to be sent, under its new key. A deletion not yet sent
cannot be carried over, because the new key comes from the deleted entry's
content, and is dropped.

**9 → 10** (`database_sync::legacy::settings`) retires the nine tables that
each held one kind of setting (`calendar_sources`, `sleep_schedule`,
`sleep_schedule_changes`, `weekly_task_order`, `places`, `event_places`,
`travel_modes`, `travel_routes`, `reminders`). Each row becomes a `settings`
row named as in [Settings](#settings) (`places` row 17 becomes
`travel.places/17`), and the tables are dropped. If a legacy JSON cell is
damaged, the upgrade rolls back and keeps the original tables, so the cell can
be repaired before trying again. `sleep_nights` is no longer shared: each
device gets its nights from Google.

**8 → 9** drops `calendar_months` and the `calendar_task_snapshot` marker.
Confirmed Google Tasks are rebuilt from `google_sync_tasks`; pending edits,
stable ID mappings, sync tokens, coverage and sleep records are preserved.
Stored Calendar and sleep event JSON is converted from channel-array colors to
the same `Event` format used by task and local-operation records. New triggers
track source event, task and coverage changes for the shared calendar reader.
The conversion and table removal share the schema transaction; there is no
runtime reader for the retired format.

**7 → 8** creates the six `google_sync_*` tables and the
`google_sync_events_series` index, which were previously created only when
incremental sync ran. It also ensures `sleep_nights`, `notes` and their change
and sync triggers exist. Existing cache rows, tokens, note metadata and sleep
records are preserved; opening the database no longer depends on visiting a
feature to initialize these tables. Builds expecting schema 7 refuse schema 8,
so upgrade the device's app processes together.

**4 → 5** creates the [settings tables](#settings) and their change counters.
Then, for the device's own database only, it imports `config.toml` once (see
[Upgrading from `config.toml`](./data-model.md#upgrading-from-configtoml)).

**3 → 4** (`Database::remove_write_queue`) removes the old durable Google write
queue. It adds `google_entities.sending_since`, deletes the `google_entities`
rows of edits still waiting in the queue (those items fall back to what Google
has), and drops `google_operations`, `google_operation_progress`, their
triggers and the `google.queue` counter. Edits that never reached Google before
the upgrade are lost; make them again.

An unversioned file whose `tasks` table does not have exactly two columns is
refused with `Unversioned task databases are no longer supported`.

Schema migrations run automatically on open. Some historical data conversions
used one-off scripts in `scripts/`, which back up the file first. `database_migration::backup` makes a verified copy:
it uses SQLite's backup API (which includes WAL contents), writes a SHA-256
manifest and runs an integrity check before publishing the backup.

## Overview

```mermaid
erDiagram
    tasks ||--o{ task_aliases : "task_id"
    documents ||--o| zenosyne_sync_dirty : "marked by trigger"
    settings ||--o| zenosyne_sync_dirty : "marked by trigger"
    documents ||--o{ zenosyne_sync_cells : "one per field"
    settings ||--o{ zenosyne_sync_cells : "one per field"

    tasks {
        INTEGER id PK
        TEXT metadata "JSON Metadata"
    }
    task_aliases {
        TEXT calendar_id PK
        TEXT event_id PK
        INTEGER task_id FK
    }
    documents {
        TEXT key PK
        TEXT value "JSON"
    }
    google_task_records {
        TEXT id PK
        TEXT event "JSON Event"
    }
    google_entities {
        TEXT calendar_id PK
        TEXT event_id PK
        TEXT event "JSON Event or NULL"
        TEXT acknowledged_at
        TEXT observed_at
        TEXT sending_since
    }
    google_id_map {
        TEXT local PK
        TEXT remote
        TEXT calendar
    }
    zenosyne_change_counters {
        TEXT name PK
        INTEGER value
    }
    zenosyne_sync_state {
        INTEGER singleton PK
        INTEGER mode
        TEXT device
        INTEGER seq
        INTEGER pushed
        TEXT server
    }
    zenosyne_sync_cells {
        TEXT table_name PK
        TEXT row_key PK
        TEXT field PK
        INTEGER life
        INTEGER hlc
        TEXT value
        TEXT seen
        INTEGER seq
    }
    zenosyne_sync_dirty {
        TEXT table_name PK
        TEXT row_key PK
        INTEGER at
    }
    settings {
        TEXT key PK "section.field or section.field/item"
        TEXT value "JSON"
    }
```

The only foreign key SQLite enforces is `task_aliases.task_id`. The other
relationships in the diagram are logical: the code keeps them, not
constraints.

The tables fall into these groups:

| Group | Tables | Created by |
| --- | --- | --- |
| [Tasks](#tasks) | `tasks`, `task_aliases` | `task_db::Database::set_up` |
| [Documents](#documents) | `documents`, `caches`, `device_state` | `task_db::Database::set_up` |
| [Google cache](#google-cache) | `google_sync_events`, `google_task_records`, `google_sync_windows` | `task_db::Database::set_up` |
| [Google writes](#google-writes) | `google_entities`, `google_id_map` | `task_db::Database::set_up` |
| [Settings](#settings) | `settings`, `device_settings` | `settings::schema::CREATE`, from `task_db::Database::set_up` |
| [Food](#food) | `food_entries`, `food_drinks`, `food_fasts`, `food_library`, `food_days`, `food_products` | `settings::schema::create_data`, from `task_db::Database::set_up` |
| [Fitness](#fitness) | `fitness_workouts`, `fitness_tracks`, `fitness_activities`, `fitness_intervals`, `fitness_steps`, `fitness_exports` | `settings::schema::create_data` |
| [Measurements](#measurements) | `measurements`, `measurement_readings`, `measurement_days`, `measurement_updates`, `measurement_rules`, `measurement_milestones`, `habit_rules` | `settings::schema::create_data` |
| [Screen time](#screen-time) | `screen_time_usage`, `screen_time_apps` | `settings::schema::create_data` |
| [Dashboards](#dashboards) | `dashboards`, `dashboard_widgets` | `settings::schema::create_data` |
| [Change detection](#change-detection) | `zenosyne_change_counters` + triggers | `local_changes::install` |
| [Device sync](#device-sync) | `zenosyne_sync_state`, `zenosyne_sync_cells`, `zenosyne_sync_dirty`, `zenosyne_sync_peers`, `zenosyne_sync_retired`, `zenosyne_sync_texts` + triggers | `database_sync::store::enroll` |

None of the Google tables, nor `sleep_nights`, `food_products` and
`fitness_exports`, are replicated between devices. Four `documents` rows, the
rows of `settings`, `notes`, `event_metadata`, the other food and fitness
tables, the tables of measurements,
screen time and dashboards, and the normalized habit, brain dump and task work
tables are. See
[What is shared between devices](./data-model.md#what-is-shared-between-devices).

---

## Tasks

Zenosyne gives every task a stable integer ID of its own, separate from
Google's IDs. A task's Google ID changes when it moves between Google Tasks and
Google Calendar or between task lists, but its Zenosyne ID stays the same.
This ID is what time blocks, work sessions and recurring copies refer to.

New IDs are random 62-bit integers ≥ 100, so two devices cannot pick the same
ID while offline. Allocation retries until it finds an ID not already in
`tasks`. (Until schema 17, files kept the `counter` table from when IDs were
sequential.)

### `tasks`

```sql
CREATE TABLE tasks (
  id       INTEGER PRIMARY KEY,   -- Zenosyne task ID, >= 100
  metadata TEXT NOT NULL          -- JSON: timeblocking::Metadata
);
```

A local **cache** of each task's Zenosyne metadata. The authoritative copy is
kept in Google, alongside the task: in the notes footer for an undated
Google Task, or in `ttData*` extended properties for a dated Calendar task. See
[Task metadata](./data-model.md#task-metadata) for the JSON fields.

### `task_aliases`

```sql
CREATE TABLE task_aliases (
  calendar_id TEXT NOT NULL,                     -- Event.calendar_id
  event_id    TEXT NOT NULL,                     -- Event.id
  task_id     INTEGER NOT NULL REFERENCES tasks(id),
  PRIMARY KEY (calendar_id, event_id)
);
```

Maps each Google identity a task has had to its Zenosyne ID. For a Google
Task, that is (`tasks:<listId>`, `task:<taskId>`).

A task that moves gets a new alias, and its old aliases stay, so a stale view
holding the old ID still resolves to the same task. Concurrent processes that
import the same Google task agree on one ID (`ON CONFLICT DO NOTHING` inside an
`IMMEDIATE` transaction).

---

## Normalized habits, brain dumps and task work

Schema 11 moves three former documents into typed tables. The table catalog
and exact DDL live in `core/src/relational.rs`; `codec.rs` adapts the
existing Rust models to scalar columns. The public document APIs dispatch
these three legacy keys to the tables, so callers cannot recreate JSON blobs.

| Table | Primary key | Other columns / purpose |
| --- | --- | --- |
| `habit_sections` | `id` | `name`, `collapsed`, `position` |
| `habits` | `id` | Name, kind, creation date, question, notes, color; frequency kind/times/days; display flags, icons, section ID; measure unit/target/days; area ID (required, `0` when unassigned), distraction flag, position |
| `habit_weekdays` | `habit_id, weekday` | One selected weekday per row, Monday = 0 |
| `habit_days` | `habit_id, date` | `mark`, `repetitions`, `resisted`, `value` in thousandths, `has_log`; NULL preserves the difference between absent and zero |
| `habit_entries` | `habit_id, date, id` | Each happened/resisted entry: `kind`, `position`, `at`, `amount`, `note` |
| `habit_preferences` | `id` (always 1) | Sort, reversal, visibility flags, chart buckets |
| `brain_dump_entries` | `date` | `text`, `position`; empty text is a saved page |
| `work_sessions` | `id` | The task: `task_id` and `occurrence_id`, or `task_calendar_id` and `task_event_id`; `task_title`; the block: `block_calendar_id`, `block_event_id`; `started_at`, `stopped_at`, `position` |
| `work_distractions` | `id` | The block: `block_calendar_id`, `block_event_id`; `minutes`, `recorded_at`, `position` |

Log entries, work sessions and distractions each have an `id` of their own,
given when they are made (`Habit::set_log`, `WorkLog::start`,
`Distraction::new`) and kept in the model, so changing one updates its row:
a log entry's time or note edited in the day's dialog, or a session's times
edited in focus mode. Two devices that each log an entry while offline add two
rows, even when the entries are identical. Rows from before these had an ID
keep the one they were stored under, which the codec works out the same way
for data without one: a hash of what it records (a log entry's kind, time,
amount and note; a session's task key and start; a distraction's block key and
time), numbered among identical ones (`codec::stable_id`). A day's entries are
read in order of time; `position` orders only entries logged at the same time,
so removing one entry rewrites no others.

The local tables are `STRICT`, so a value of the wrong type is refused rather
than stored. `STRICT` has no `BOOLEAN`: those columns are `INTEGER` with
`CHECK(column IN (0,1))`. Rows also have to agree with themselves: a habit's
`frequency_times` and `frequency_days` are set exactly as its `frequency_kind`
needs (both for `interval`, times only for `times_per_day`, neither for
`weekdays`); `measure_unit` and `measure_days` are set exactly when
`measure_present` is, and `measure_target` only then; and a habit day has
`repetitions` exactly when its `mark` is `reps`. Sync treats columns that have
to agree as one field (`database_sync::tables::GROUPS`), so merging two devices'
edits cannot make a row that breaks these rules.

A work session's task is its Zenosyne ID (`task_id`, an `INTEGER`), with
the event ID of the one occurrence worked on when the task is a recurring
dated one (`occurrence_id`). A session from before tasks were given their ID
when work on them starts may have the task's Google identity
(`task_calendar_id`, `task_event_id`) instead. A block is its Google identity,
`block_calendar_id` and `block_event_id`, which a session may not have. The
`CHECK`s hold a session to exactly one of the task's two forms, an occurrence
to a task ID, and each Google identity to both its parts. In memory these are
still one string each, `timeblocking::task_key` and `block_key` joined by `/`
(as `google_entities` rows are joined by a newline): the codec splits them on
the first `/` (`codec::task_columns`, `codec::block_columns`) and refuses a
task or block in any other shape rather than storing it.

Habit children have foreign keys with cascading deletion. Deleting a section
sets its habits' section to NULL. Dates and timestamps use the typed models'
ISO representations. Area and task/block identifiers refer to features
outside these normalized tables and have no local foreign key.

Indexes support habit-date, section, task-session and block-history queries.
The usual change counters watch all these tables, including received writes.
Habit stores remember each editor's baseline, and a save writes only what
changed from it, down to the field (`relational::write_diff`). Rows the editor
has not seen, and fields another device changed meanwhile, stay as they are.

`position` columns only say what comes before what. They have gaps, so moving a
row changes its own position and no other (`relational::settle_positions`);
only when there is no room left between two rows are all of them numbered again.

Until schema 11 this data was three JSON documents. The upgrade decodes them in
the schema transaction and copies the originals into the local-only
`zenosyne_relational_legacy(key,value)`. Invalid or duplicate records abort it
and preserve the source. `zenosyne_relational_initialized` tells "nothing saved
yet" from "everything deleted".

## Documents

Three key–value tables hold the remaining document-shaped data, one for each
lifetime:

```sql
-- Shared between devices: sync's triggers watch it.
CREATE TABLE documents (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- Copies of what Google, Mapbox and the People API hold. Safe to delete:
-- each is fetched again when missing.
CREATE TABLE caches (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- What this device keeps about itself and its own writes in progress.
-- Never leaves the device, and not rebuilt if lost.
CREATE TABLE device_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

Use `task_db::read_document` / `write_document` / `remove_document`, which
pick the table by key (`task_db::table_of`, from the lists in
`task_db::keys`), or `shared_data::store` / `overlay` for the `shared.*` keys.
Writing `documents` directly bypasses the merge logic described below. Each
key's change counter is `doc:<key>`, whichever table keeps it.

If a document's value does not parse, reading it is an **error**, not an
empty value, so callers can refuse to save over data they could not read.

#### Every key

| Key | Table | Type (Rust) | Written by | Contents |
| --- | --- | --- | --- | --- |
| `alarms` | `documents` | `alarms::Library` | Alarms screen | One-shot alarms. [Details](./data-model.md#alarms) |
| `shared.notepad` | `documents` | `config::NotepadText` | Notepad tab | `{"text": "…"}` |
| `shared.projects` | `documents` | `config::ProjectsSettings` | Life / projects | `{"items": [Project], "areas": [LifeArea]}` |
| `shared.routines` | `documents` | `routines::Routines` | Routines (desktop) | `{"entries": [Entry]}`, one per day, week or month. [Details](./data-model.md#routines) |
| `contacts` | `caches` | `people::cache::File` | People screen | Raw Google People API responses per signed-in account |
| `calendar_sync_state` | `caches` | `repository::SyncState` | Calendar refresh | `{"fetched_at", "calendars": [{id,name,color,primary,selected_by_google}], "notice"}` |
| `shared_data_modified_ms` | `device_state` | integer as text | `shared_data::store` | When a `shared.*` document last changed, in ms since the epoch |
| `dioxus_theme` | `device_state` | `String` | Android app | Theme name. Rust publishes it in `widget-day.json`; the Android home-screen widget reads only that snapshot |
| `settings_imported_at` | `device_state` | RFC 3339 string | Schema 5 setup | When this database imported `config.toml`, or found none to import. Present means it never imports one again |
| `google_deletes` | `device_state` | map of `operations::Deleting` | Google write worker | What each delete on its way to Google takes with it, by `google_entities` row |
| `google_series_edits` | `device_state` | map of `operations::SeriesEdit` | Google write worker | What each series edit on its way locks, by `google_entities` row |
| `google_new_tasks` | `device_state` | map of `operations::Unsent` | Google write worker | New tasks Google does not have yet, by `google_entities` row |
| `google_kind_labels` | `device_state` | `kind_labels::Agreed` | Calendar sync | The Zenosyne calendar's ID and the block colors last agreed with Google, to tell which side changed one, and whether the blocks made before there were labels have been given them |

`shared_data` (`core/src/shared_data.rs`) writes the remaining `shared.*` documents and routes brain dumps and task work to normalized tables.
The apps' `Config` holds them as `notepad.text`, `brain_dump`, `projects` and
`task_work`, laid in among the [settings](#settings) when those are read; a
save writes back a section that changed. An empty section
(only defaults, empty strings, zeros) is **not stored at all**, so a fresh
device cannot overwrite another device's data during sync.

`shared.todos` was the retired scratchpad. Old databases and servers may
still hold it. Sync ignores it.

#### Saving a stale view safely

A screen can hold a document open while a sync from another device changes it
underneath. To avoid losing those changes, `task_db` remembers the last value
each process *read* for each shared key (`database_sync::projection::remember`).
When the process saves, `projection::prepare` checks the stored value. If it
has changed since the read, the save is applied as a diff from the remembered
value onto the current one, using the same field-level merge as sync (see
[Merge rules](#merge-rules)). Remote additions survive, and local deletions
still apply. If the notepad itself changed on both sides, the lines the save
would lose are added after it, as when two devices write at once.

---

## Google cache

These tables let a cold start show the calendar right away and let the app
work offline. You can delete their contents at any time. The next refresh
fetches them again.

### `google_task_records`

```sql
CREATE TABLE google_task_records (
  id    TEXT PRIMARY KEY,   -- Event.id: "task:<googleTaskId>"
  event TEXT NOT NULL       -- JSON: calendar::Event, confirmed data only
);
```

Normalized confirmed Google Tasks, built from the raw incremental task feed.
A successful complete Tasks refresh replaces the table in one transaction;
a failed Tasks refresh preserves its records. Scheduled Calendar tasks belong
to `google_sync_events`. Desired local changes live only in `google_entities`;
a rejected edit reveals the confirmed row without a rollback copy.

All calendar consumers call `calendar::repository::read`. In one read
transaction it reads the confirmed source rows for the requested dates (two
days either side, since all-day events are matched by their local dates), and
every task, which shows on every day. It applies local operations once, all of
them, so an edit that moves an item into the range shows. A Google Task whose
record has no Zenosyne metadata, but whose identity is in `task_aliases`,
gets that task's ID and metadata: it was given its ID on this device, as when
work on it starts, and the record has it only once Google does. Then it filters the
requested dates exactly and sorts the result. Rows outside the range are not
parsed. `repository::all_events` reads every row. `sleep_nights` owns sleep
records; sleep copies in the Google feed are excluded from view assembly.
The result includes explicit date coverage and a database revision. An empty
covered date is a cache hit, and an uncovered date can still show local items.
The UI holds one event set for its loaded range. Navigation and rendering never
write snapshots to the database.

### Incremental Google sync cache

Schema 8 creates these device-local tables before Google sync runs:

| Table | Contents |
| --- | --- |
| `google_sync_meta` | Account identity (`key`, `value`) |
| `google_sync_calendars` | Calendar IDs and their sync tokens |
| `google_sync_windows` | Covered time ranges (`start_at`, `end_at`) |
| `google_sync_events` | Events keyed by calendar and event ID, with series, start/end times, pinned status and event JSON |
| `google_sync_task_lists` | Task list IDs and their update watermarks |
| `google_sync_tasks` | Task JSON keyed by list and task ID |

`google_sync_events_series` indexes `(calendar_id, series)` for refreshing
recurring occurrences. `google_sync_events.task` is a virtual generated column,
true when the stored event is a task as `Event::is_task` decides (it has
`details.task_data`, or a Google Tasks ID or list); a row whose JSON is damaged
counts as no task. `google_sync_events_time` on `(end_at, start_at)` finds a
range's rows, and the partial index `google_sync_events_tasks` (`WHERE task`)
finds the tasks outside it. Both compare `start_at`/`end_at` as text, so they are
always written in one format: UTC, whole seconds, `Z`. These tables are not replicated. Full sync clears their
rows and rebuilds the cache from Google.

---

## Google writes

Every change the user makes to Google data is sent to Google straight away.
Only a new task is kept and tried again if that fails (see **Offline** below).
The change is first recorded
locally, so it shows at once, **greyed out and locked** until Google answers.
A worker thread in the same process (`calendar::operations::submit`) then
sends it.

```mermaid
sequenceDiagram
    participant UI
    participant DB as SQLite
    participant W as Write worker (one per process)
    participant G as Google
    UI->>DB: record (one IMMEDIATE tx):<br/>google_entities ← new event JSON, sending_since = now<br/>tasks / task_aliases
    UI->>UI: overlay shows the edit, greyed out and locked
    UI->>W: the Job, over a channel
    W->>W: log "Saving to Google: …"
    W->>G: execute Job
    alt success
        W->>DB: record google_id_map,<br/>stamp acknowledged_at, clear sending_since
        W->>W: log "Saved to Google: …"
    else a new task failed
        W->>DB: keep the row, clear sending_since,<br/>mark it failed in google_new_tasks
    else failure
        W->>DB: delete the google_entities row;<br/>confirmed source data remains available
        W->>W: log "Could not save to Google: …: error"
        UI->>G: fetch again, so the item shows what Google has
    end
    Note over DB: later fetch newer than acknowledged_at<br/>sets observed_at; row pruned 1 h after
```

**Order.** One worker thread per process sends that process's writes one at a
time, in the order they were made, so an edit cannot overtake its item's
creation. Before a job is sent, local IDs in it are rewritten to the IDs Google
has since given those items (`google_id_map`). Resolution matches each typed
`Job` variant and changes only Google identities and references; user text and
explicit destination calendars are preserved. Mapping chains are followed to
their final identity, and cycles fail the write with an error.

A task leaving Google Tasks becomes a new Calendar event, named after the
Google Task it leaves (`calendar_tasks::scheduled_id`). The name is chosen
when the edit is recorded, from the ID Google knows the task by then, and the
`TaskEdit` job carries it (`scheduled_as`), so the event shown is the one
Google gets. Only that move and a new dated task create an event; any other
task write to an event Google does not have is refused, never creating a
second copy of the task.

**Execution.** `task_edit::save` and `create_inbox_task` always record local
operations. The worker calls `send_from` and `send_inbox_task` to send them;
the block reconciler calls `send` directly. Creation IDs and original local
task IDs are explicit arguments. Database writes likewise distinguish desired
metadata (`save_desired`) from confirmed remote metadata (`record_remote`),
so confirming an older write cannot overwrite a newer desired edit. No
thread-local replay mode selects these paths.

**Locking.** An item is locked while its `google_entities.sending_since` is
set. `Overlay::apply` marks such items with `Details::sending` (never stored),
and the interfaces draw them greyed out and ignore clicks and drags on them.
If several writes for one item are in flight, it stays locked until the last
is answered. A row still marked as sending after 10 minutes was cut off (the
app quit or crashed mid-request): it no longer locks the item and the next
fetch deletes it, so the item shows what Google has. A new task's row is kept.

**The log.** Each write is logged when it is sent, saved, or refused
(`operations::log_since`; also `log::info!`/`log::warn!`). The desktop shows
these in **Logs**, usually at the bottom left of the panel; the phone opens the same log
from its footer button. While writes are in flight, both activity labels read
"Saving...". Database sync reads "Syncing...", or "Retrying..." while it is
offline or waiting for another attempt, and an unread failure reads "Error".

**Offline.** With no connection, or signed out, a write fails at once and the
change is undone, except for new tasks, whose row is the only copy there is.
A new task stays in the lists as `Details::unsynced`: in italics with a grey
outline, like an item being sent, but not locked. Where nothing has ever been
synced with Google, being saved here is all there is to confirm, so it looks like
any other task. The local-only
`google_new_tasks` document names these rows (`operations::Unsent`) from when
the task is made until Google has it. While it does:

- An edit changes the row, and tries to create the task as the row now has it
  (`Job::NewTask`), since there is nothing on Google to edit. Edits already
  waiting behind that try are part of it and are not sent.
- Deleting the task only removes the row.
- After each successful sync, `operations::send_unsent` sends it again. A task
  Google keeps refusing is retried after 2, 4, 8, and up to 64 minutes.

A caller that waits for Google's answer (`create_task_blocking`, which the
browser extension's native host uses) is told of the failure instead, and
nothing is kept.

Each `operations::Job` is one kind of write. Its label is what the log says:

| Variant | Label | What it does |
| --- | --- | --- |
| `Edit` | Edit event *scope* | Save an edited event (`EditDraft`, recurrence `scope`, description, color) |
| `Time` | Change time | Move or resize an event |
| `Location` | Change location | Set an event's location |
| `Status` | Task status | Active / Completed / Ignored |
| `TaskEdit` | Edit task *change* | Apply one `task_edit::Change` to a task (`Edit task Title`, `Edit task Block`, …) |
| `Delete` / `DeleteTask` | Delete event / Delete task | Delete an event (with scope) or a task |
| `Create` | Create event | New event, optionally with recurrence, projects, options, meeting |
| `CreateTask` / `CreateCalendarTask` | Create task | New undated or dated task |
| `NewTask` | Create task | New task an earlier try did not get to Google, as it is by now |
| `Sleep` | Save sleep | Upsert a sleep night |
| `HabitCompleted` | Habit completion | Patch `ttCompleted` / `ttCompletedAt` on an occurrence |
| `Reply` | Reply to invitation | Accept, decline or tentative |
| `CreateHabit` | Create habit | Create a habit's recurring event |

The label also carries the item's title, for example
`Edit task Title “Buy milk”`. Deleting a time block also unassigns its tasks:
the block's deletion and one `Edit task Unassign` per task are recorded in one
transaction and sent one after another.

### `google_entities`

```sql
CREATE TABLE google_entities (
  calendar_id     TEXT NOT NULL,     -- the item's calendar or task list when first recorded
  event_id        TEXT NOT NULL,     -- its ID then
  event           TEXT,              -- JSON: calendar::Event; NULL = deleted locally
  acknowledged_at TEXT,              -- RFC 3339 UTC; when Google confirmed the last write
  observed_at     TEXT,              -- RFC 3339 UTC; when a fetch first showed Google agrees
  sending_since   TEXT,              -- RFC 3339 UTC; set while a write is on its way to Google
  PRIMARY KEY (calendar_id, event_id)
);
```

The key is the identity the row was recorded under. When Google has since
renamed the item, `event` holds its current `id` and `calendar_id`, so lookups
by an item's current identity read those from the JSON. In memory a row's
identity is the two joined by a newline (`operations::key`), which also keys
the local-only `google_deletes`, `google_series_edits` and `google_new_tasks`
documents.

The **overlay**: the latest state the user wants for each item they have
edited. Each fetched calendar is rendered with these rows laid on top
(`operations::load_overlay`), so an edit shows (locked) while it is being sent
and does not flicker back when a fetch started before Google had it.

Lifecycle of a row:

1. **Recording** a write stores the new `event`, sets `sending_since` and clears
   both other timestamps.
2. **Success** of the item's last write in flight sets `acknowledged_at` and
   clears `sending_since`.
3. **Failure** of the item's last write in flight deletes the row, so the view
   falls back to Google's version. The row of a new task Google does not have
   is kept, with `sending_since` cleared.
4. A fetch that **started after** `acknowledged_at` replaces `event` with what
   Google returned and sets `observed_at`.
5. One hour after `observed_at` the row is deleted (`prune_observed`), unless
   a newer write is being sent.

### `google_id_map`

```sql
CREATE TABLE google_id_map (
  local    TEXT PRIMARY KEY,  -- ID the item was created/known under locally
  remote   TEXT NOT NULL,     -- ID Google assigned
  calendar TEXT NOT NULL      -- calendar or task list it now lives on
);
```

Created items get a temporary local ID, and moving a task between Tasks and
Calendar gives it a new Google ID. This map lets the UI keep using the ID it
already knows the item by, and lets a later write that still names the old ID
reach the right item. Task IDs are stored bare (without the `task:` prefix).

---

## Settings

The settings both apps keep, which used to be `config.toml`. What each one
means is in the [data model](./data-model.md#settings). The tables are
described once in `settings::schema`, which the settings code and sync both
use; a test checks the description against the tables created.

```sql
-- Named "section.field", or "section.field/item" for an item of a
-- collection. Only values that differ from the built-in default are stored.
-- Shared.
CREATE TABLE settings (
  key   TEXT PRIMARY KEY,        -- "calendar.weekly_day_width", "travel.places/1730000000000"
  value TEXT NOT NULL            -- JSON: 200, "Ocean", {"volume":70,…}
);
-- The same, for what describes this device. Never leaves it.
CREATE TABLE device_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

A collection whose items have an identity is stored one row per item, so
devices merge it item by item (`settings::mapping::COLLECTIONS`). The item's
name is what identifies it, its parts joined by `/`, and the value is the
item as the apps' `Config` holds it:

| Key | Value |
| --- | --- |
| `calendar.sources/<id>` | `{"hidden":true,"position":2,"color":"#RRGGBB"}` for a Google calendar, `tasks:<list>`, `tasks:` or `zenosyne:habits`, …: whether it is switched off in the calendar menu, its left-to-right order for overlapping events (`null` = unordered) and its color (`null` = its own). The apps' `calendar.disabled`, `source_order`, `task_colors` and `calendar_colors` |
| `calendar.sleep_schedule/<weekday>` | `{"bedtime":"23:00:00","wakeup":"07:00:00"}`. `0` is Monday: the night ending that day. A weekday at the default has no row |
| `calendar.sleep_schedule_changes/<from>` | `{"from":"YYYY-MM-DD","previous":{…},"times":{…}}`: from the night `from` on, its weekday has `times` instead of `previous` |
| `calendar.weekly_task_order/<day>` | The card IDs in a column of the week board, in order |
| `travel.places/<id>` | `{"id","name","address","place_id","lat","lng","favorite"}`. `id` is ms since the epoch when saved, and what tasks refer to; `place_id` is Mapbox's ID (older: Google's) |
| `travel.event_places/<event id>` | The ID of the event's place |
| `travel.modes/<from>/<to>` | `{"from","to","mode"}`, `mode` being `walk`, `bike` or `car` |
| `travel.routes/<from>/<to>/<mode>` | `{"from","to","mode","seconds","meters"}` |

Each kind of reminder is an ordinary setting, `reminders.<kind>`.

- **Absent means default.** No row is stored for a value, or an item, that
  holds the default.
- **References are not enforced.** Travel items and the `travel.home`
  setting name places by ID, but nothing stops the place going: sync must be
  able to store whatever two devices did at once. Readers skip a place that
  is gone.
- **Write through `settings`** (`save` with a baseline, or `update`). It
  writes only what changed, in one `IMMEDIATE` transaction, and merges a
  change into the stored value as sync would, so another process's edit to a
  different field of the same item is kept. JSON that does not parse cannot
  be written by the apps at all: sync's triggers refuse it.

## Change detection

The apps poll the database every couple of seconds to pick up writes from other
processes. Parsing every document on every poll was too expensive, so triggers
increment counters, and a poll only re-reads what has changed
(`local_changes::read`).

### `zenosyne_change_counters`

```sql
CREATE TABLE zenosyne_change_counters (
  name  TEXT PRIMARY KEY,
  value INTEGER NOT NULL
);
```

| Counter `name` | Incremented by |
| --- | --- |
| `doc:<key>` | Any `INSERT`/`UPDATE`/`DELETE` on `documents`, `caches` or `device_state` for that key |
| `google.overlay` | Any change to `google_entities` or `google_id_map` (so a write being answered unlocks its item everywhere) |
| `settings` | Any change to `settings` or `device_settings`, by an app or by sync |
| `food` | Any change to a [food table](#food) other than `food_products` |
| `fitness` | Any change to a [fitness table](#fitness) other than `fitness_exports` |
| `readings` | Any change to `measurements` or `measurement_readings` |
| `measurement_rules` | Any change to `measurement_rules` or `measurement_milestones` |
| `habit_rules` | Any change to `habit_rules` |
| `screen_time` | Any change to `screen_time_usage` |
| `dashboards` | Any change to `dashboards` or `dashboard_widgets` |

`Counters::config` is `settings` plus the `doc:` counters of the four
`shared.*` documents: it moves whenever anything the apps' `Config` holds
changes. The desktop's watchers (panel and dock) read it about three times a
second over one connection (`local_changes::Reader`), and the phone every two
seconds, and only then read the settings again.

`Counters::food` includes `readings`, as weights are, and `fitness`, as workouts
burn energy. `Counters::metrics` adds
up everything a [metric](./metrics.md) can be read from: food, readings, screen
time, sleep, habits, the rules of measurements and `config` (for work and
settings). While any habit has a
[rule](#measurements), `Counters::habits` follows `metrics` too, since
anything measured can then mark a habit's day.

A counter that has never been incremented reads as `0`.

Triggers (`AFTER` each of `INSERT`, `UPDATE`, `DELETE`):

```
zenosyne_change_{documents,caches,device_state}_{insert,update,delete}
zenosyne_change_google_entities_{insert,update,delete}
zenosyne_change_google_id_map_{insert,update,delete}
zenosyne_change_<settings table>_{insert,update,delete}
```

A trigger body cannot rely on UPSERT or `OR IGNORE`, because the outer
statement's conflict policy overrides the trigger's. Each trigger therefore
runs `INSERT … SELECT … WHERE NOT EXISTS` and then `UPDATE … SET value = value + 1`.

The triggers are part of the file, so a write from an older build that
knows nothing about them still increments the counters.

---

## Device sync

What is shared (four [documents](#documents), the rows of `settings`, `notes`,
`event_metadata` and the [food tables](#food), and the
[normalized tables](#normalized-habits-brain-dumps-and-task-work)) syncs one
field at a time, through the [Zenosyne sync server](#on-the-server) at
`database_sync.zenosyne_server_url`. All of it follows the same rules
(`core/src/database_sync`).

Sync keeps the latest version of every field, a **cell**, with the time it was
set. It keeps no history of edits, so there is nothing to replay or compact.
Two devices with the same cells show the same data, whatever order the cells
arrived in.

```mermaid
flowchart LR
    A[App writes a table] -- trigger --> D[zenosyne_sync_dirty]
    D -- capture --> C[(zenosyne_sync_cells)]
    C -- "send: seq > pushed" --> R[(Sync server)]
    R -- "read: seq > last seen<br/>of each other device" --> C
    C -- project --> A
```

The apps only read and write their ordinary tables, and never wait for sync.
One worker does the rest as things happen, in whichever process holds an OS
lock (`zenosyne-sync.owner`). Each exchange (`live::exchange`):

1. **Capture** (`store::capture`). For each row an app changed, compare it with
   its cells and stamp the fields that differ. This also runs while offline, so
   an edit keeps the time it was made.
2. **Read** (`live::Client::fetch`). Look up how far each device has published,
   and read only what is new. When nothing is, this is one small request.
3. **Merge and project** (`store::receive`). Keep the winning version of each
   cell and write the rows that changed to the tables the apps read. This is
   one `IMMEDIATE` transaction that captures again first, so a save made during
   the network request is merged rather than overwritten.
4. **Send** (`live::Client::publish`) this device's new cells, and record that
   they arrived.

Every step can be repeated, so after an interruption the next exchange carries
on.

### Merge rules

A version of a cell is ranked by `(life, hlc, value)`, and the highest wins
(`cells::Cell::rank`).

- **The latest edit to a field wins.** `hlc` is a hybrid logical clock: the wall
  clock in milliseconds, shifted left 16 bits to leave room to count. An edit is
  always stamped later than the version it replaces, so a device whose clock is
  wrong never loses to an edit it had already seen. When a device that was
  offline comes back, its edits count from when they were made.
- **Different fields never conflict.** In a typed row a field is a column, or
  the columns that have to agree with each other: a habit's `frequency` (with
  its weekdays), its `measure`, a day's `mark` with its repetitions, and a work
  session's `task` and `block`.
- **JSON is taken apart** (`tree`). An object merges field by field and a list
  item by item. An item is identified by the first non-null of `drive_id`, `id`,
  `started_at`, `recorded_at` or `date`, otherwise by its contents, so
  concurrent edits to an item without an ID leave both versions. The items of
  `days` and `limits`, one per weekday, are identified by their place. The order
  of a list is a cell of its own; items the winning order does not know follow
  it.
- **Deleting wins over an edit made meanwhile.** `life` counts how often a row
  was made and deleted: odd while it exists, even once deleted. It ranks before
  the time. Making the row again starts a new life, in which nothing from the
  earlier one shows.
- **Two texts written at once are both kept.** For the notepad and brain dumps,
  the device whose text lost adds the lines that would be lost after the
  winner's, under "Also written on another device:". Lines the winner deleted
  are not brought back.
- **What cannot be stored holds nothing up.** A row that breaks a table's rules
  is logged and left out. A table or field from a newer build is kept as cells,
  passed on, and shown once this device has a build that knows it.
- A row whose parent is missing, such as a mark of a habit deleted elsewhere, is
  kept back, and shows if the parent returns.

### Local tables

```sql
CREATE TABLE zenosyne_sync_cells (
  table_name TEXT NOT NULL,   -- "habits", "settings", "documents", …
  row_key    TEXT NOT NULL,   -- primary key as a JSON array: ["h1","2026-11-18"]
  field      TEXT NOT NULL,   -- path as a JSON array; '' = whether the row exists
  life       INTEGER NOT NULL,
  hlc        INTEGER NOT NULL,
  value      TEXT,            -- JSON; NULL = the field was removed
  seen       TEXT,            -- texts only: {"device": hlc}, the edits included
  seq        INTEGER,         -- set when this device publishes the cell
  PRIMARY KEY (table_name, row_key, field)
) WITHOUT ROWID;
```

In a path, a string is a field and a list of one string is a list item:
`["name"]`, `["value","items",["id:7#0"],"color"]`. A `value` of `{}` is an
object and a list of strings is the order of a list's items, whose contents are
cells of their own; `{"=":…}` is a value that only changes as a whole.

| Table | Contents |
| --- | --- |
| `zenosyne_sync_state` | One row. `device`: this database's name on the server. `seq`: the last number given to a cell. `pushed`: the last one the server at `server` has. `mode`: `0` normally, `1` while sync writes the apps' tables (those writes are not edits), `2` during an import (whose rows count as older than any edit) |
| `zenosyne_sync_dirty` | Rows changed since the last capture, and when. Written by triggers, one entry per row however often it changes |
| `zenosyne_sync_peers` | The last `seq` read from each other device |
| `zenosyne_sync_retired` | Cells this device published and another has since replaced, to be deleted from the server |
| `zenosyne_sync_texts` | Up to 20 earlier versions of each text, to tell what two devices added at once |

The triggers are `zenosyne_sync_<table>_{insert,update,delete}`. Schema setup
creates them and replaces any that differ from what the build would create
(`tables::install_triggers`).

### On the server

The server (`sync-server`, set up as in [Setup](./setup.md#database-sync)) keeps
two tables in a SQLite file of its own: `changes`, every device's cells, and
`devices`, the last `seq` each has published. The password is
`sync_server_password` in `secrets.json`. Every request is a `POST` with JSON.

| Request | Answer |
| --- | --- |
| `/v1/devices` | The last `seq` each device has published |
| `/v1/pull` `{device, after}` | That device's changes after a `seq`, at most 10,000 |
| `/v1/push` `{device, seq, changes, retired}` | Nothing, once all of it is stored |
| `/v1/wait` `{device, known}` | As `/v1/devices`, once a device other than the asking one has published something not in `known`, or after 25 seconds |

**A device only writes rows under its own name.** As no row is ever written by
two devices, the server never has to choose between two versions; which version
of a field wins is decided by the devices, from all of them.

A push is stored whole or not at all, so a device that sees a `seq` can read
every cell up to it.

Nothing is asked at intervals. An exchange follows when

- `/v1/wait` is answered with something new, or fails;
- some process wrote to the database (`local_changes::Watch`) and the triggers
  noted a shared row;
- the clock moved much further than the worker waited: the device slept, or
  Android froze the app, and its connections are taken for dead.

These only say *when* to exchange. What to send and read is worked out from the
`seq`s each time, so a notice that was lost delays an edit and never drops it.

A device reads everything and compares it with everything it has
(`store::join`) when it first meets a server, when the server has less from it
than it sent (a server that was reset or put back from a backup is filled
again), and when the server has more from it than it ever sent. In that last case
its database is an older copy that was put back. It then takes a new device name
and catches up.

### Moving from the old formats

Until schema 23 there were two formats. The normalized tables were copied to the
server row by row, and the last push of a row won. Documents and settings were a
history of whole documents, folded into snapshots.

1. **On opening the database**, before anything changes, a copy is saved next
   to it as `zenosyne-before-sync-v2.sqlite3`. The upgrade then keeps every
   shared row as it is as this device's starting point, marks what had not been
   sent yet, and drops the old bookkeeping. If the copy could not be made, the
   old tables stay. A sync service of the older build that is still running
   turns itself off, as it cannot read settings from a newer schema. A view in
   the place of `zenosyne_sync_edits` stops an exchange that had already begun
   from putting the old tables back.
2. **On meeting the server**, edits not sent before the upgrade win over what the
   server has from before it, and any edit made since wins over both. What a
   device had but the server knows to be deleted stays deleted.

Once every database is on schema 24, `database_sync/legacy` can be deleted.

To go back to an older build instead, quit Zenosyne and put the copy back as in
[Restoring](./backups.md#restoring).

---

## Useful queries

```sql
-- Items being sent to Google right now
SELECT calendar_id, event_id, sending_since,
       json_extract(event, '$.title') AS title
FROM google_entities WHERE sending_since IS NOT NULL;

-- Rows changed here since sync last looked, and cells not yet sent
SELECT table_name, row_key FROM zenosyne_sync_dirty;
SELECT table_name, row_key, field, value FROM zenosyne_sync_cells
WHERE seq > (SELECT pushed FROM zenosyne_sync_state);

-- When each field of a habit was last changed, on any device
SELECT field, value, datetime((hlc >> 16) / 1000, 'unixepoch') AS changed
FROM zenosyne_sync_cells
WHERE table_name = 'habits' AND row_key = '["h1"]' ORDER BY hlc DESC;

-- A task's metadata by any Google identity
SELECT t.id, t.metadata FROM tasks t JOIN task_aliases a ON a.task_id = t.id
WHERE a.calendar_id = 'tasks:<listId>' AND a.event_id = 'task:<taskId>';

-- Size of each document, in each of its tables
SELECT 'documents', key, length(value) FROM documents
UNION ALL SELECT 'caches', key, length(value) FROM caches
UNION ALL SELECT 'device_state', key, length(value) FROM device_state ORDER BY 3 DESC;

-- Settings that are not at their defaults, shared and this device's own
SELECT 'shared', key, value FROM settings
UNION ALL SELECT 'device', key, value FROM device_settings ORDER BY 2;

-- Habits by name
SELECT id, name FROM habits ORDER BY position;

-- Work time by task (completed sessions only), with each task's titles
SELECT task_id, group_concat(DISTINCT task_title) AS titles,
       sum(unixepoch(stopped_at)-unixepoch(started_at)) AS seconds
FROM work_sessions WHERE stopped_at IS NOT NULL AND task_id IS NOT NULL
GROUP BY task_id;
```

There are also small programs in `core/examples/`:

| Example | Purpose |
| --- | --- |
| `database_backup.rs` | Verified backup of the live database |
| `import_settings.rs` | Import a `config.toml` into a database (try it on copies) |
| `sync_database.rs` | Sync without opening a window (`--watch` to keep running) |

## Notes metadata

```sql
CREATE TABLE notes (
    id TEXT PRIMARY KEY,
    color TEXT NOT NULL DEFAULT 'butter',
    links TEXT NOT NULL DEFAULT '[]',
    tags TEXT NOT NULL DEFAULT '[]'
);
```

One row per Markdown note, keyed by the stable `id` in its front matter.
`color` is a pastel name; `links` is a JSON array of connections (`kind`, `id`,
`title`, optional `day`); `tags` is a JSON array of strings. Rows are shared by database sync.
Titles and text stay in the Markdown files; filenames and folder paths are not
stored in this table. The notes folder remains a device setting.

Opening a notes folder imports legacy `color` and `links` and any `tags` front
matter, adds missing IDs, and rewrites the migrated files after committing their
metadata. Existing database metadata takes precedence on repeat imports, except
that tags in a file join those stored. All unused front
matter is removed, leaving only `id`. Explicit note deletion removes the row; an externally
missing file leaves metadata intact to tolerate delays in folder sync.

## Food

What the [Food Tracker](./food-tracker.md) records (`food::store`). Numbers are
JSON in `TEXT` columns, like the values of `settings`, so that sync writes them
the same on every device.

```sql
CREATE TABLE food_entries (id TEXT PRIMARY KEY, date TEXT, time TEXT, meal TEXT, food TEXT, amount TEXT, unit TEXT);
CREATE TABLE food_drinks (id TEXT PRIMARY KEY, date TEXT, time TEXT, ml TEXT);
CREATE TABLE food_fasts (id TEXT PRIMARY KEY, started_at TEXT, minutes TEXT, ended_at TEXT);
CREATE TABLE food_library (id TEXT PRIMARY KEY, kind TEXT, body TEXT);
CREATE TABLE food_days (date TEXT PRIMARY KEY, goals TEXT);
CREATE TABLE food_products (code TEXT PRIMARY KEY, food TEXT, used_at TEXT);
```

Every column but `food_fasts.ended_at` is `NOT NULL` with a default. The first
two tables have an index on `date`. Weights are
[readings](#measurements).

| Table | One row per |
| --- | --- |
| `food_entries` | Something eaten. `meal` is `breakfast`, `lunch`, `dinner` or `snack`, by the time, and only read by versions that split the day into meals. `food` is the whole food as it was then, as JSON, so a later edit to it or to a recipe leaves the diary alone. One with `unweighed` has a serving or portion that nobody knows the weight of, counted as 100 g. `unit` is `g`, `ml`, `oz`, `fl.oz`, `serving` or `portion#` and the place of one of the food's portions |
| `food_drinks` | A drink of water |
| `food_fasts` | A timed fast. One without `ended_at` is running |
| `food_library` | A saved food or a recipe (`kind`), as JSON in `body` |
| `food_days` | A recorded day's goals, so a change to the profile leaves the past as it was |
| `food_products` | A food looked up on this device, to find it again offline. Not shared |

`food`, `body` and `goals` hold JSON but sync as one value each, because half of
one device's record and half of another's would be neither. The profile the
goals are worked out from is in `settings`, under `food.*`.

## Fitness

What the [Fitness Tracker](./fitness-tracker.md) records (`fitness::store`).

```sql
CREATE TABLE fitness_workouts (
  id TEXT PRIMARY KEY, activity TEXT, started_at TEXT, ended_at TEXT, date TEXT,
  active_ms TEXT, distance_m TEXT, energy_kcal TEXT, ascent_m TEXT, descent_m TEXT,
  top_speed TEXT, heart_mean TEXT, heart_max TEXT, repetitions TEXT, comment TEXT, origin TEXT
);
CREATE TABLE fitness_tracks (workout TEXT PRIMARY KEY, samples TEXT, beats TEXT, counts TEXT, pauses TEXT, marks TEXT);
CREATE TABLE fitness_activities (id TEXT PRIMARY KEY, body TEXT);
CREATE TABLE fitness_intervals (id TEXT PRIMARY KEY, name TEXT, intervals TEXT);
CREATE TABLE fitness_steps (device TEXT, date TEXT, steps TEXT, active_minutes TEXT, windows TEXT, PRIMARY KEY (device, date));
CREATE TABLE fitness_exports (id TEXT PRIMARY KEY, target TEXT, state TEXT);
```

| Table | One row per |
| --- | --- |
| `fitness_workouts` | A workout, with the numbers lists and statistics need. `date` is the local day it began on, `active_ms` its time without pauses, `top_speed` in meters a second. `origin` is `recorded`, `automatic`, `entered` or `imported` |
| `fitness_tracks` | The route of a workout: places, heights and speeds (`samples`), heart rates (`beats`), steps or strokes (`counts`), pauses, and the starts of intervals (`marks`). A workout that was typed in has none |
| `fitness_activities` | A kind of workout the person added |
| `fitness_intervals` | A set of intervals, in their order |
| `fitness_steps` | The steps one device counted on one day, in all and by the quarter of an hour (`windows`). Only that device writes it. Where several counted on a day, the day has the highest |
| `fitness_exports` | A place this device copies workouts to by itself, and what it still has to get. Not shared |

A route is apart from its workout so that nothing but the workout's own page
reads one. Each column of `fitness_tracks` syncs as one value, because half of
one route and half of another would be neither.

## Measurements

What objectives, habits and dashboards go by ([Measurements](./metrics.md),
`metrics::store`, `metrics::followed`, `metrics::rules`).

```mermaid
erDiagram
    measurements ||--o{ measurement_readings : "written down by hand"
    measurements ||--o{ measurement_days : "worked out on each device"
    measurements ||--o{ measurement_rules : measurement
    measurement_rules ||--|{ measurement_milestones : rule
    Objective }o--o| measurement_rules : "objective.rule"
    Habit ||--o| habit_rules : habit
```

```sql
CREATE TABLE measurements (id TEXT PRIMARY KEY, name TEXT, unit TEXT, kind TEXT, better TEXT);
CREATE TABLE measurement_readings (id TEXT PRIMARY KEY, measurement TEXT, at TEXT, value TEXT, source TEXT, note TEXT);
CREATE TABLE measurement_days (measurement TEXT, date TEXT, value REAL, partial INTEGER, PRIMARY KEY (measurement, date)) WITHOUT ROWID;
CREATE TABLE measurement_updates (measurement TEXT PRIMARY KEY, stamp TEXT) WITHOUT ROWID;
CREATE TABLE measurement_rules (id TEXT PRIMARY KEY, measurement TEXT, comparison TEXT, unit TEXT, period TEXT, aggregate TEXT, success TEXT, started_at TEXT);
CREATE TABLE measurement_milestones (id TEXT PRIMARY KEY, rule TEXT, value TEXT, other TEXT, position TEXT, added TEXT);
CREATE TABLE habit_rules (habit TEXT PRIMARY KEY, rule TEXT);
```

| Table | One row per |
| --- | --- |
| `measurements` | A series that is followed, or that the person made up. `id` is its key, such as `body.weight`, `fitness.distance` or `custom:<id>`. `kind` is `level` (read at a moment) or `flow` (adds up over a day). `better` is `higher`, `lower` or empty. The name and unit are kept so that it can still be shown once what it came from is gone |
| `measurement_readings` | A number written down at a moment. `measurement` is the key of what it is of. `at` is the local date and time (`2030-05-01T07:30:00`), so travelling does not move it to another day. `value` is in the metric's own unit: a weight is always in kilograms. A weight's ID is `body.weight/<date>`, so a day has one, and two devices that weigh in on the same day settle on the later |
| `measurement_days` | What a measurement that another part of the app records came to on one day, in its own unit. `partial` marks a day that was not measured to its end. Not shared: each device works it out from the records, which are |
| `measurement_updates` | What the days of a measurement were last worked out from: the change counters of where it is recorded, and the day. They are worked out again when that differs. Not shared |
| `measurement_rules` | What an objective asks of a measurement, but for the number. `comparison` is `below`, `at_most`, `at_least`, `above`, `between` or `near`. `period` is what it is held against, `aggregate` how several values in one are taken together, `success` how often it has to hold. `started_at` is where it started, in `unit`, or nothing for the first value |
| `measurement_milestones` | A number of a rule, in the rule's `unit` as it was typed, with `other` for the second one of a range. `position` is their order, and `added` the day it was added. When it was reached is worked out, never stored |
| `habit_rules` | A habit whose days are marked by a number. `rule` is a target (see [Rules](./metrics.md#rules)) with an optional `since` date, and merges field by field. The marks themselves are worked out, never stored |

`measurement_readings` has an index on `(measurement, at)`, and
`measurement_milestones` one on `rule`.

## Screen time

What phones measured (`screen_time::store`). Only the phone a row belongs to
writes it, so nothing in it ever has to be merged.

```sql
CREATE TABLE screen_time_usage (
  device TEXT, date TEXT, kind TEXT, subject TEXT,
  ms TEXT, count TEXT, detail TEXT,
  PRIMARY KEY (device, date, kind, subject)
);
CREATE TABLE screen_time_apps (package TEXT PRIMARY KEY, label TEXT);
```

| `kind` | `subject` | `ms` | `count` | `detail` |
| --- | --- | --- | --- | --- |
| `day` | empty | Screen time | Unlocks | `hours`, `nudges`, `breaks`, `urges`, `held`; `counted`: whether the accessibility service ran, without which websites, videos and blocks are unknown; `whole`: whether it was measured to its end |
| `app` | Package | Time | Opens | `hours`, for days recent enough |
| `site` | Host | Time | | |
| `video` | Package | Time in its short-video viewer | Videos | |
| `group` | Group ID | Time | Opens | `extensions` |
| `blocked` | Package or host | | Blocked opens | |
| `focus` | empty | Time in focus sessions | Sessions finished | `sessions`, `blocked` |

`device` is Android's ID for the app on that phone. `detail` is JSON that syncs
as one value. A day still going on is replaced each time; once it is `whole` it
can only grow, because Android forgets a day piece by piece after a week or so
and would otherwise take it away again. `screen_time_usage` has an index on
`(kind, subject, date)`. `screen_time_apps` names apps for devices that do not
have them; the first phone to name one decides.

The Android service does not open the database. It hands its days to the app's
own library (`Report.nativeRecord` in Kotlin, `screen_time::store::hand_over` in
Rust), because two copies of SQLite in one process do not see each other's
locks, which can damage the file.

## Dashboards

[Dashboards](./dashboards.md) (`dashboards::store`).

```sql
CREATE TABLE dashboards (id TEXT PRIMARY KEY, name TEXT, range TEXT, position TEXT);
CREATE TABLE dashboard_widgets (id TEXT PRIMARY KEY, dashboard TEXT, position TEXT, body TEXT);
```

`range` is the time a dashboard shows. `position` is a fraction that orders
dashboards, and the widgets of one, so a widget moved between two others takes
a number between theirs and no other row changes. `body` is what a widget
shows, as JSON that merges field by field. A widget whose dashboard another
device deleted is left out.
