# Data model

This document covers what Zenosyne stores, where each piece lives, how the
pieces refer to each other, and the exact shape each one has on disk or on
Google. The SQLite tables are described column by column in the
[database schema](./database-schema.md).

## Where data lives

Zenosyne is local-first, and it has no backend of its own. Data is kept in
whichever store suits it best:

```mermaid
flowchart TB
    subgraph Google
        GC[Google Calendar<br/>events, time blocks, dated tasks,<br/>habit events, sleep]
        GT[Google Tasks<br/>undated tasks]
        GP[Google People<br/>contacts, directory]
    end
    subgraph Device["Each device"]
        DB[(zenosyne.sqlite3)]
        SEC[secrets.json /<br/>Android Keystore blob]
        NOTES[Notes directory<br/>*.md]
    end
    SYNC[(Zenosyne sync server)]
    SYNCTHING[[Syncthing or similar]]

    GC <-- "immediate writes + refresh" --> DB
    GT <-- "immediate writes + refresh" --> DB
    GP <-- "cache" --> DB
    DB <-- "Habits, logs, food, workouts, four documents,<br/>settings and note metadata,<br/>field by field" --> SYNC
    NOTES <-. "you sync it" .-> SYNCTHING
```

| Store | Owns | Shared between devices by |
| --- | --- | --- |
| **Google Calendar** | Events, time blocks, scheduled (dated) tasks, habit occurrences, sleep nights, meeting guests and replies | Google |
| **Google Tasks** | Undated tasks (inbox, triaged, backlog) | Google |
| **Google People** | Contacts, contact groups, Workspace directory | Google |
| **SQLite** `zenosyne.sqlite3` | Habits, alarms, food, water, weight and activity, workouts and steps, other measurements, screen time, dashboards, notepad, brain dump, projects and life areas, work sessions, note colors, connections and tags, [settings](#settings) (calendar choices, colors, places and travel, reminders, sleep schedule, …); caches of everything Google owns; local copies of edits being sent to Google | The sync server, for normalized rows, four documents, settings and note metadata |
| **`secrets.json`** | Google tokens, connected Gmail accounts, the password for the sealed tokens, the password of the Zenosyne sync server, a USDA FoodData Central key, the sign-ins to Open Food Facts and OpenStreetMap, the tokens of servers that workouts are copied to | Not shared |
| **Notes directory** | Markdown notes, one file each | Whatever syncs the folder (Syncthing, say) |

Google is authoritative for everything it stores. SQLite holds a cache of that
data so the app starts instantly and can be read offline. Changes are sent to
Google straight away; the changed item shows greyed out and locked until Google
accepts it, and a refused change is undone and logged. There is no queue, so
existing items cannot be changed offline. A new task shows at once in italics, and
turns regular once Google has it. If it can't be sent, it is kept on the device, in
italics, until a later sync gets it to Google (see
[Google writes](./database-schema.md#google-writes)).

### File locations

Paths use the XDG directories for app ID `dev.Zenosyne.zenosyne`.
The project used to be called TimeSlay, and then TimeParagon. On first start
the app moves each `timeparagon` (or `timeslay`) directory to its `zenosyne`
name (unless that already exists) and renames `timeparagon.sqlite3` (or
`timeslay.sqlite3`) to `zenosyne.sqlite3`; see `config::migrate_legacy_dirs`.

| File | Linux |
| --- | --- |
| Database (settings included) | `~/.local/share/zenosyne/zenosyne.sqlite3` |
| Settings of older versions | `~/.config/zenosyne/config.toml`, imported once and renamed `config.toml.imported` (see [Settings](#settings)) |
| Daily backups (desktop only), when turned on | `~/.local/share/zenosyne/backups/zenosyne-YYYY-MM-DD.sqlite3.gz` (see [Backups](./backups.md)) |
| Zenosyne sync server, on the computer that runs it | `~/.local/share/zenosyne-sync-server/sync.sqlite3` and `password` (mode `0600`) |
| Secrets | `~/.local/state/zenosyne/secrets.json` (mode `0600`) |
| Diagnostics | `~/.local/state/zenosyne/zenosyne.log` (mode `0600`) |
| IPC sockets | `$XDG_RUNTIME_DIR/zenosyne-sidebar.sock`, `zenosyne-dock.sock` |

On Android the database is at `<files dir>/data/zenosyne/zenosyne.sqlite3`.
Google tokens are encrypted with an AES key held in Android Keystore
(alias `dev.kofler.zenosyne.google-tokens.v1`) and stored in the no-backup directory.
The notes folder is chosen with the system folder picker.

The desktop processes append to the same diagnostic log. On Android, the
app, widget and background services write to `<files dir>/state/zenosyne/zenosyne.log`.
For a debuggable Android build, retrieve it with
`adb shell run-as dev.kofler.zenosyne cat files/state/zenosyne/zenosyne.log`.
Each line is a JSON record with a UTC timestamp, process, source, message and
any diagnostic details. Google failures include the HTTP method, endpoint,
status, available request IDs and the structured error response. Credentials
and selected private request fields are redacted. The log can still contain
calendar identifiers and activity summaries, so review it before sharing.

Test runs (`config::isolated()`) redirect every one of these paths to a
scratch directory and never contact Google or the sync server.

### What is shared between devices

These four rows of `documents` are shared (`database_sync::tables::DOCUMENTS`):

| Document | Holds |
| --- | --- |
| `alarms` | [Alarms](#alarms) |
| `shared.notepad` | [Notepad](#notepad-and-brain-dump) text |
| `shared.projects` | [Projects, life areas, goals, objectives](#life-areas-goals-objectives-and-projects) |
| `shared.routines` | [Routines](#routines): plans and reflections per day, week and month |

So are the [normalized tables](./database-schema.md#normalized-habits-brain-dumps-and-task-work)
that hold habits, brain dumps, work sessions and distractions, every row of
`settings` (see [Settings](#settings)), note metadata (`notes`), which events
are hidden (`event_metadata`), the [food tables](./database-schema.md#food)
other than the foods looked up on this device (`food_products`), the
[fitness tables](./database-schema.md#fitness) other than the automatic copies
(`fitness_exports`),
[measurements](./database-schema.md#measurements),
[screen time](./database-schema.md#screen-time) and
[dashboards](./database-schema.md#dashboards). `shared_data` lays brain dump and work log models
into `Config` while routing persistence to their tables. The `shared.` prefix is
retained at the API boundary for compatibility; it does not imply document
storage.

Everything else stays on the device. That includes the Google caches and the
local copies of edits being sent (each device talks to Google itself), the
stored nights of sleep (each device refreshes them from Google), contacts,
calendar sync state, the Android theme, `device_settings`, secrets and notes.

All of it merges **field by field**: two devices that changed different fields
of the same habit, place or project both keep their edit, and for one field the
latest edit wins, by when it was made. Two versions of the notepad or of a day's
brain dump written at once are both kept. See
[Merge rules](./database-schema.md#merge-rules). Upgrade all devices together: a
device on a build from before schema 24 stops syncing, and keeps its edits, once
another has moved the server to this format.

---

## Identifiers

Many kinds of ID appear in the data. This table lists them all:

| ID | Format | Example | Defined in |
| --- | --- | --- | --- |
| Google calendar ID | Google's | `abc123@group.calendar.google.com`, `primary` | Google |
| Task-list "calendar" ID | `tasks:` + list ID | `tasks:MDk2NjQ…` | `calendar::ids::calendar_id` |
| Google event ID | Google's (base32hex) | `5ok3…_20261109T090000Z` | Google |
| Google task "event" ID | `task:` + task ID | `task:dGhpcyBp…` | `calendar::ids::event_id` |
| Dated task event ID | `tt` + 32 hex | `tt3f9a…` | `calendar_tasks::scheduled_id` |
| Sleep event ID | `51ee9` + `YYYYMMDD` (wake date) | `51ee920261110` | `calendar::sleep::event_id` |
| **Zenosyne task ID** | integer ≥ 100, < 2⁶² | `2875093487120931` | `task_db::Database::import` |
| Block key | `<calendar_id>/<event_id>` | `abc@group…/5ok3…` | `timeblocking::block_key` |
| Task key | task ID, or `<task id>/<event id>` for an occurrence of a recurring dated task. A Google Task with no task ID yet has its block key instead, which changes when it moves, so work on it gives it a task ID first | `2875…` | `timeblocking::task_key` |
| Habit ID | string | `h1`, random | `habits::Habit::id` |
| Habit section ID | string | | `habits::Section::id` |
| Alarm ID | random `u64` | | `alarms::new_id` |
| Project / life area / goal / objective / place ID | `u64` | Personal area is always `1` | `config`, `places` |
| Note | its front matter `id` and database primary key | `local-6601e8a5ac899-2` | `notes::files`, `notes::store` |
| Contact | People API resource name | `people/c123…` | Google |
| Edited item | `google_entities (calendar_id, event_id)`; in memory joined by a newline | | `operations::key` |
| Sync device | 32 random hex chars, one per database | | `database_sync::store` |

Names are never used as references. Tasks refer to projects, places and
time blocks by ID, so you can rename those freely.

---

## Calendar

### Calendar

`calendar::Calendar` is one source shown in the calendar list:

| Field | Type | Notes |
| --- | --- | --- |
| `id` | string | Google calendar ID, or `tasks:<listId>` for a Google Tasks list |
| `name` | string | |
| `color` | color | Google's color, which a `calendar.sources/<id>` setting can override |
| `primary` | bool | The account's primary calendar |
| `selected_by_google` | bool | Checked in Google Calendar's own list |
| `description` | string | Google's description of the calendar; empty when absent or cached before it was kept |
| `owned` | bool | Google's `accessRole` is `owner`, so the user may rename it and change its description |

Google Tasks lists are shown as **synthetic calendars** whose IDs start with
`tasks:`. Three list names are reserved for the task workflow and are not
shown as calendar sources: `Inbox`, `Triaged` and `Backlog` (or the lists
configured as `inbox_list`, `triaged_list` and `backlog_list`).

The **app calendar** is the one Google calendar Zenosyne writes its own items
to. It is named `Zenosyne` and its ID is recorded as the `calendar.app_calendar`
setting.
It holds time blocks, all-day app events, dated tasks, habit occurrences and
sleep.

The catalog of calendars and the time of the last successful refresh are cached
in the `calendar_sync_state` document, so a restart can show source names and
honor the sync interval. Renaming a calendar from its dialog (see
[Calendar](./calendar.md#choosing-what-is-shown)) patches the calendar on
Google, then the cached entry, so the new name shows before the next refresh.

Every calendar consumer (desktop, mobile, dock and reminders) reads through
`calendar::repository`. A single database transaction assembles confirmed
Calendar records, normalized Google Tasks and stored sleep, then applies
desired local operations once. `google_sync_windows` records coverage even for
empty dates. Reads return coverage separately from events and a revision that
prevents an older worker result from replacing newer displayed data.

The UI holds one event set for its loaded range; day views select from that set.
Sync and recurring-series refreshes update the source records before returning
a view. Navigation does not save data, and there are no monthly JSON snapshots
or per-day event copies to keep in step. Local edits remain separate from
confirmed data until Google has superseded them.

### Event

`calendar::Event` is the single type for everything placed on the calendar,
including Google Tasks:

| Field | Type | Notes |
| --- | --- | --- |
| `id` | string | See [Identifiers](#identifiers) |
| `calendar_id` | string | |
| `title` | string | `(No title)` when Google's summary is empty |
| `start`, `end` | datetime (local) | All-day `end` is exclusive, as in Google |
| `all_day` | bool | |
| `color` | color | Already resolved for display |
| `completed` | bool | Completed or ignored task, or done habit occurrence |
| `details` | `Details` | Everything below |

`calendar::Details`:

| Field | Type | Source on Google |
| --- | --- | --- |
| `description` | string | Event `description` (HTML converted to plain text) or the prose part of a task's notes |
| `location` | string | `location` |
| `status` | string | `Confirmed` / `Tentative` / `Cancelled` |
| `link` | string | `htmlLink` |
| `meeting` | string | `hangoutLink`, else the first video entry point of `conferenceData` |
| `organizer` | string | |
| `attendees` | string[] | Display labels |
| `attendance` | `meeting::Attendance` | Guests as data, see [Meetings](#meetings) |
| `recurrence` | string[] | Raw RFC 5545 lines (`RRULE:`, `RDATE:`, `EXDATE:`) |
| `recurring_event_id` | string? | The series this occurrence belongs to |
| `color_id` | string? | Google `colorId`. `None` means the calendar's color |
| `options` | `EventOptions` | Reminders, availability, visibility, inherited child metadata |
| `hidden` | Boolean | Calendar visibility saved in Zenosyne's `event_metadata` table per calendar and event ID |
| `projects` | `u64[]` | `ttProjects` |
| `labels` | string[] | `ttLabels` |
| `habit` | bool | `ttKind = "habit"` |
| `habit_id` | string? | `ttHabit` |
| `habit_completed_at` | datetime? | `ttCompletedAt` |
| `sleep` | `sleep::Record`? | `ttKind = "sleep"` + `ttSleep` |
| `task_data` | `TaskData`? | A task's Zenosyne ID and metadata, see [Tasks](#tasks) |
| `task_updated_at` | datetime? | Google Tasks `updated` |

`EventOptions`:

| Field | Type | Google field |
| --- | --- | --- |
| `reminders` | `{useDefault, overrides: [{method, minutes}]}` | `reminders` (`method`: `popup` / `email`; at most 5 overrides) |
| `default_reminders` | `Reminder[]` | The calendar's defaults from `events.list` (read only) |
| `transparency` | `opaque` (Busy) / `transparent` (Free) | `transparency` |
| `visibility` | `default` / `public` / `private` / `confidential` | `visibility` |

### What kind of item an event is

Google only knows about events and tasks. Zenosyne works out its own kinds
from the metadata (`Event::kind`), checking these rules in order:

| Kind | Rule | Chip |
| --- | --- | --- |
| `Sleep` | `details.sleep` is set | Sleep |
| `Habit` | `details.habit` | Habit |
| `ScheduledTask` | It is a task, but not on a `tasks:` list (a dated task on the app calendar) | Task |
| `Task` | `task_data` is set, or the ID starts with `task:`, or the calendar ID starts with `tasks:` | Task |
| `TimeBlock` | On the app calendar and timed | Time Block |
| `AppEvent` | On the app calendar and all-day | Event |
| `External` | Anything else | Event |

### Google extended properties

Zenosyne stores its own data in **private** extended properties
(`extendedProperties.private`). These are only visible to the account that
wrote them. All values are strings, and Google limits each one to 1024
characters.

| Property | On | Value |
| --- | --- | --- |
| `ttKind` | Dated tasks, habit occurrences, sleep | `"task"`, `"habit"` or `"sleep"` |
| `ttData0` … `ttDataN` | Dated tasks | Chunks of the JSON-encoded `TaskData`, at most 900 bytes each |
| `ttDataCount` | Dated tasks | Number of chunks, `"1"`–`"200"` (at most 28 000 bytes in total) |
| `ttCompleted` | Dated tasks, habit occurrences | `"true"` / `"false"` |
| `ttCompletedAt` | Habit occurrences | RFC 3339 time it was marked done, or `null` |
| `ttHabit` | Habit occurrences | The [habit](#habits) ID it counts towards |
| `ttHabitOccurrence` | Habit occurrences | The habit ID this one occurrence counts towards instead of its series', or `""` for none. Set by saving a habit for the current event only. A completed occurrence keeps a stale copy of `ttHabit`, so only this property is read as the occurrence's own choice |
| `ttProjects` | Any event | JSON array of project IDs, e.g. `"[7,3]"` |
| `ttLabels` | Any event | JSON array of strings, e.g. `"[\"work\"]"` |
| `ttSplitFrom` | Recurring events split by this app | JSON array of the `calendar/series` names the series continues, oldest first. See [Time blocks](#time-blocks) |
| `ttSleep` | Sleep | JSON `sleep::Record` |
| `ttSleepDate` | Sleep | Wake date `YYYY-MM-DD`, used to look the night up with `privateExtendedProperty` |

When Zenosyne patches an event it keeps any extended properties it does not
know about.

---

## Tasks

A task lives in **Google Tasks** while it has no date, and as a **Google
Calendar event on the app calendar** once it is scheduled
(`calendar_tasks.rs`: "Scheduled tasks are Calendar events. Google Tasks holds
only undated work."). Moving between the two changes the task's Google ID.
Its Zenosyne ID stays the same.

```mermaid
stateDiagram-v2
    [*] --> Inbox: capture (text, voice, Slack, browser, Gmail)
    Inbox --> Triaged: Triaged (estimate/project/priority filled in)
    Inbox --> Backlog: Backlog(section)
    Triaged --> Backlog
    Backlog --> Triaged
    Inbox --> Scheduled: Day / Time / Block
    Triaged --> Scheduled
    Backlog --> Scheduled
    Scheduled --> Inbox: Inbox
    Scheduled --> Backlog: Backlog / ClearSchedule
    Scheduled --> Scheduled: Time / Block / Reorder / Reflow / Unassign

    state "Google Tasks (undated)" as GTasks {
        Inbox
        Triaged
        Backlog
    }
    state "Google Calendar, app calendar (dated)" as GCal {
        Scheduled
    }
```

| Where | Representation | Where metadata lives |
| --- | --- | --- |
| Undated: `Inbox` / `Triaged` / `Backlog` list | Google Task. `Event.id = task:<id>`, `calendar_id = tasks:<list>`. Internally its date is the sentinel `1970-01-01` (`timeblocking::UNDATED`) | Footer of the task's `notes` |
| Dated, all-day ("do on this day") | All-day Calendar event, `ttKind = task` | `ttData*` properties |
| Dated, timed or in a time block | Timed Calendar event, `ttKind = task` | `ttData*` properties |

Before Google has assigned an ID, a new undated task is shown with the
placeholder ID `task:tt<32-hex Zenosyne ID>` on a `tasks:local-inbox`,
`tasks:local-triaged` or `tasks:local-backlog` list. A new dated task is
placed on `local-calendar` until the app calendar is known.

### Task status

| Status | `Event.completed` | `metadata.ignored` | Google Tasks `status` | Calendar `ttCompleted` |
| --- | --- | --- | --- | --- |
| Active | `false` | `false` | `needsAction` | `"false"` |
| Completed | `true` | `false` | `completed` | `"true"` |
| Ignored | `true` | `true` | `completed` | `"true"` |

Google has no "ignored" state. An ignored task counts as completed in Google,
and Zenosyne tells the two apart with the `ignored` flag.

A task, in Google Tasks or on the calendar, is **unfinished** if it is
neither completed nor ignored and is past its deadline or was planned for a
day before today. It is **inboxed** if it is still waiting to be organized.

### Task metadata

`task_db::TaskData` is `{ id, metadata }`. `id` is the Zenosyne task ID, and
`metadata` is `timeblocking::Metadata`. Unknown fields are rejected
(`deny_unknown_fields`), so an older build never overwrites data written by a
newer one.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `minutes` | `u32` | required | Estimated duration. A timed task's length. `0` = no estimate: the task is scheduled for `calendar.default_task_minutes`, and in a block keeps the length it was scheduled for |
| `block` | string? | required (nullable) | For a one-off in a time block, the block key of the occurrence it is in. Ignored on an occurrence of a task repeating with a block. See [Time blocks](#time-blocks) |
| `block_series` | string? | — | For a task repeating with a time block, the block's series as `<calendar>/<series id>`. See [Time blocks](#time-blocks) |
| `order` | `i64` | `0` | Position within its block or day |
| `ignored` | bool | `false` | See [Task status](#task-status) |
| `backlog_section` | enum | `someday` | `next_week_or_two`, `next_month`, `next_quarter`, `next_year`, `someday`, `never`. A planning horizon. It does not change due dates |
| `deadline` | `{date, time?}`? | — | When the task must be finished. Without a time, the whole day counts |
| `priority` | `"P1"` / `"P2"` / `"P3"`? | — | `P1` is the most urgent, `P3` the least. Unset means no priority |
| `projects` | `u64[]` | `[]` | [Project](#life-areas-goals-objectives-and-projects) IDs |
| `labels` | string[] | `[]` | Free-form labels |
| `location` | `u64`? | — | [Place](#places-and-travel) ID |
| `created_at` | datetime (UTC)? | — | Set only for tasks created in Zenosyne |
| `repeat_source` | `i64`? | — | No longer written. Read so older tasks still load |

Fields that are empty or `None` are left out when serializing.

#### Encoding in Google Tasks notes

An undated task stores its metadata after its notes, below a final `---`
line. Each field goes on its own line with a `tt-` prefix, and every value is
JSON:

```text
Pick up the dry cleaning before Friday.
---
tt-version: 1
tt-id: 2875093487120931
tt-deadline: {"date":"2026-11-13","time":null}
tt-backlog_section: "someday"
tt-block: null
tt-minutes: 15
tt-order: 0
tt-ignored: false
tt-projects: [7]
```

Rules (`calendar::task_metadata`):

- A footer only counts if it starts with `tt-version:`. A `---` the user typed
  is treated as ordinary text.
- `tt-version` must be `1`. `tt-id` must be ≥ 100. Duplicate keys or
  unknown keys are errors ("update the app before editing"). Malformed
  metadata is never overwritten.
- Notes and footer together must fit in Google Tasks' 8192-character limit.
- Everything before the footer is the task's description.

#### Encoding in Calendar events

A dated task stores the same `TaskData` as compact JSON, split into
`ttData0…ttDataN` with `ttDataCount = N+1` (see
[extended properties](#google-extended-properties)). `ttProjects` and `ttLabels`
are also written separately and **take precedence** over the copies inside
`ttData` when reading. The event's `description` is the task's description,
with no footer.

#### Local cache

SQLite caches every task's metadata in `tasks` and maps each Google identity
it has had to its Zenosyne ID in `task_aliases`. The full last-known task
`Event`s are kept in `google_task_records`. See [Tasks](./database-schema.md#tasks).

### Task edits

All task changes go through `task_edit::Change`. Each change also names the
write in the log (`Edit task Title`, `Edit task Block`, …):

| Change | Effect |
| --- | --- |
| `Title`, `Description` | Text |
| `Estimate(minutes)` | Sets `minutes`. Resizes a timed task |
| `Projects`, `Labels`, `Priority`, `Location`, `Deadline`, `BacklogSection` | Sets the field |
| `Day(date)` | All-day on that date. Leaves its block |
| `Time(start, end)` | Timed. Leaves its block. `minutes` = length |
| `Block(key, start, end)` | Assigns to a time block at a position |
| `Reorder(block?, order, day)` | Moves within or between blocks |
| `Reflow(start, end)` | Automatic re-layout. Membership and estimate unchanged |
| `Unassign` | Leaves its block but keeps its day |
| `Inbox`, `Triaged`, `Backlog(section?)`, `ClearSchedule` | Moves to an undated list |
| `JoinBlockSeries { calendar, series, from }` | Repeats with a recurring time block from its occurrence at `from`: sets `block_series`, and the block's repeat rule from there on is read from Google when the change is sent |
| `Repeat(rule)` | Gives the task a repeat rule of its own (`recurrence::Rule`), or removes it. Written as the event's `recurrence`, anchored to the task's day; an undated task is put on today, all-day, first. Refused for an occurrence (its series is edited as a whole) and for a task in a time block |

An occurrence of a task that leaves its series this way becomes a task of
its own instead (`operations::edit_task`): a new task takes its place with
the change made, and the occurrence is deleted. That happens when an
occurrence repeating with a block is moved out of it (to another block,
another day or time, or a task list), and when an occurrence of a task with
a repeat rule of its own is put in a block or sent to a task list. Its other
occurrences stay where they are.

---

## Time blocks

A time block is a **timed event on the app calendar** that is not a task,
habit or sleep. An event on another calendar also counts as one while a task
is in it.

An item (task or habit) in a block is one of two kinds, and nothing else:

- **One-off**: in one occurrence of the block only. Its `metadata.block` is
  that occurrence's block key.
- **Repeating with the block**: its own Google series, with the block's
  repeat rule, so each occurrence shows in Google Calendar too. Its
  `metadata.block_series` names the block's series. Google copies the
  series' metadata to every occurrence, `block` included; that copy is
  ignored.

Every task and habit stays its own event on Google, and a task never has a
repeat rule of its own while it is in a block.

### Which block a task is in

`timeblocking::membership` is the only code that answers this. Both apps,
the dock, search and layout ask it (`in_block`, `block_of`, `tasks_in`,
`is_assigned`) rather than comparing keys.

- A one-off's key is matched exactly first. For an occurrence of a
  recurring block, the key holds Google's instance ID,
  `<series>_<YYYYMMDDTHHMMSSZ>`, which changes when the series is retimed or
  split. So a key that no longer matches still finds the occurrence of the
  same series, or a series continuing it, on the same planning day.
- An occurrence of a task repeating with a block belongs to the block
  occurrence of the same series (or one continuing it) on the same planning
  day.
- Days are compared by when each occurrence was first scheduled, Google's
  `originalStartTime` (`Details::original_start`), not where it is now, so
  moving one block occurrence to another day takes its tasks along. The
  planning day ends at `day_end_hour`, so a block running past midnight
  keeps its small-hours tasks.
- A series continues another when this app split it (`ttSplitFrom`, the
  `calendar/series` names it continues, oldest first) or when Google's site
  did (its ID is the old one followed by `_R` and a timestamp).

Within a block, repeating tasks come first, then one-offs, each by `order`,
laid end to end from the block's start (`membership::layout`). A one-off
added on one day therefore never pushes the repeating ones later.

### Keeping Google in step

The block is the source of truth for the tasks repeating with it.
`timeblocking::reconcile` reads what Google has and makes the writes that
bring it back in step, rather than copying each change to a block across:

- A task series gets its block series' repeat rule (a repeat count becomes
  an end date) and starts at the block's time plus its place among the
  block's repeating tasks.
- When the block series is split, the task series ends where it does and a
  new task series carries on with the new block series.
- When the block series is deleted, the task series ends yesterday.
- An occurrence whose block occurrence was deleted is deleted. Every task in
  a block is moved to its place in the layout. A one-off whose block
  occurrence no longer exists is taken out of the block.

It leaves alone, on purpose: anything before today; completed occurrences;
an occurrence of a task series deleted on its own (a skipped day); and a
task series that ends before its block series does (ended on purpose, so not
extended). If a task series that has past occurrences needs a new time or
rule, it ends yesterday and continues as a new series from today, keeping
its skipped and completed days, so its history is never rewritten.

Running it twice in a row writes nothing the second time. It runs on the
write worker once its queue is empty after any write to a calendar or a task
(`operations::reconcile_blocks`), and after a sync, at most every five
minutes, for changes made elsewhere. It covers the next eight weeks. It is
tested against an in-memory Google (`reconcile::fake`) that models instance
IDs, exceptions and both kinds of split.

`zenosyne --check-time-blocks` prints what it would change and any task that
repeats on its own inside a block, without changing anything.

Work done in a block is recorded in [work sessions](#work-sessions-distractions-and-pomodoro).

---

## Sleep

Each night is an ordinary Google event on the app calendar, with
`ttKind = "sleep"`. It has a stable ID derived from the wake date, so every
device writes the same event:

```json
// ttSleep
{"wake_date":"2026-11-10","automatic":true,"estimated_start":true,"estimated_end":true}
```

| Field | Meaning |
| --- | --- |
| `wake_date` | The night's identity. It does not change when the times are edited |
| `automatic` | Planned by Zenosyne rather than entered by hand |
| `estimated_start`, `estimated_end` | The time is still a plan, not a measurement |

The planner uses `sleep_schedule`, seven bedtime/wake-up clock pairs indexed
Monday through Sunday. A pair describes the night ending on that weekday;
bedtimes at or after wake-up belong to the preceding date. Clock times stay
fixed across DST changes. Settings display weekdays in the preferred week order.
Reconciliation only creates or updates planned nights from today through today
plus 28 days, regardless of the calendar date being viewed. Historical dates and
manually recorded nights are preserved. Appointments never affect sleep times.
Dragging a sleep event or either edge asks whether to change that night or that
night and future matching weekdays. A single night becomes a recorded exception.
Weekday changes update the Settings values and persist a dated change in
`sleep_schedule_changes`, preserving the schedule before the selected night.
The title (`Sleep · 8h`) and description are regenerated when times change.
Sleep is shown as its own source, `zenosyne:sleep`.

---

## Meetings

`meeting::Attendance` is derived from the Google event's `attendees` and guest
permissions:

| Field | Meaning |
| --- | --- |
| `guests` | `[{email, name, response, optional}]`. Resources and guests without an email are left out |
| `response` | `needsAction` / `accepted` / `declined` / `tentative` |
| `permissions` | `{modify, invite_others, see_guests}` (Google's `guestsCan*`; defaults `false`, `true`, `true`) |
| `organizer` | This copy of the event belongs to the organizer |
| `own_email` | The user's own address on the guest list |

Replying to an invitation is sent as a `Reply` job. Google Meet links come
from `hangoutLink`/`conferenceData`. Zoom meetings are made by opening the event
in the browser for the Zoom for Google Workspace add-on, because the Zoom API
is usually locked down for organization accounts.

---

## Habits

A habit is a goal with a day-by-day record, modeled on Loop Habit Tracker.
Scores and streaks are computed the same way Loop computes them. A habit does
not need a calendar event. Any number of events can count towards it through
`ttHabit`. Marking such an event done records one repetition, and marking it
not done takes one away.

Stored in `habits`, `habit_sections`, `habit_weekdays`, `habit_days`,
`habit_entries` and `habit_preferences` (shared). The in-memory type
`habits::Library` retains this interchange shape:

```json
{
  "habits": [Habit, …],
  "sections": [{"id": "s1", "name": "Morning", "collapsed": false}],
  "sort": "manual",            // manual | name | color | score | status
  "reversed": false,
  "hide_archived": false,
  "hide_completed": false,
  "score_bucket": "day",       // day | week | month | quarter | year
  "history_bucket": "week"
}
```

`Habit`:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | string | Stable identity. Events, objectives and notes refer to it |
| `name` | string | |
| `kind` | `yes` / `no` | `yes`: doing it is the goal. `no`: **avoiding** it is the goal, so every day it is not done is a success |
| `created` | date? | A `no` habit starts counting from here |
| `question` | string | e.g. "Did you meditate today?" |
| `notes` | string | |
| `color` | `u8` | Index into a 20-color palette (default 8) |
| `frequency` | `Frequency` | See below |
| `archived` | bool | |
| `skip_days` | bool | Clicking a done day offers "skipped" before "not done" |
| `question_marks` | bool | Days with no record show `?` instead of ✗ |
| `icons` | `symbols` / `faces` | |
| `marks` | `{date: Mark}` | The record. See below |
| `resisted` | `{date: u32}` | `no` habits: urges resisted that day. Does not affect the score |
| `log` | `{date: {happened: [LogEntry], resisted: [LogEntry]}}` | `no` habits: when each slip or resisted urge happened |
| `section` | string? | Section ID |
| `measure` | `{unit, target?, days}`? | Record a number each day. `days` is 1, 7 or 30 (the period the target covers). Never affects the score |
| `values` | `{date: i64}` | That number, in **thousandths**. Kept even if `measure` is turned off |
| `area` | `u64` | Life area ID. Missing values are read as unassigned (`0`) |
| `distraction` | bool | Offered by "Distracted" in time-block focus mode. Left out while false |

`Frequency` (externally tagged, snake case):

```json
{"interval": {"times": 3, "days": 7}}    // 3 times a week; {1,1} = daily (default)
{"times_per_day": {"times": 2}}          // more than once each day
{"weekdays": {"days": [true,false,true,false,true,false,false]}}  // Mon first
```

`Mark`: `"yes"`, `{"reps": 3}` (done 3 times that day), `"no"`, `"skip"`.
A day with no mark has no answer. `LogEntry` is `{id?, at?: "HH:MM:SS",
amount?: thousandths, note?}`. `id` is given when the entry is first logged and
kept through edits; it is absent on an entry not logged yet.

Statuses computed from the record (not stored): `Yes`, `Auto` (covered by an
earlier repetition), `Partial(n)`, `No`, `Skip`, `Unknown`, `Clean` /
`Slipped(n)` for `no` habits.

A habit's **calendar event** is a recurring event on the app calendar with
`ttKind = habit` and `ttHabit = <id>`. Each occurrence carries `ttCompleted` /
`ttCompletedAt`. An occurrence counts towards its series' habit unless it has
a `ttHabitOccurrence` of its own.

---

## Life areas, goals, objectives and projects

Stored as the `shared.projects` document (shared). In the apps' config it is
`projects` (`config::ProjectsSettings`):

```mermaid
erDiagram
    LifeArea ||--o{ Goal : goals
    LifeArea ||--o{ Objective : objectives
    Goal ||--o{ Objective : "objective.goal"
    Objective }o--o{ Habit : "objective.habits"
    Objective }o--o{ Project : "objective.projects"
    LifeArea ||--o{ Project : "project.area"
    LifeArea ||--o{ Habit : "habit.area"
    Project }o--o{ Task : "metadata.projects"
    Project }o--o{ Event : "ttProjects"
```

```json
{
  "items": [
    {"id": 7, "name": "School/Calculus", "summary": "", "color": "#4A90E2",
     "directory": "/home/me/school/calc", "area": 3}
  ],
  "areas": [
    {"id": 1, "name": "Personal", "color": null, "vision": "Markdown…",
     "goals": [{"id": 1, "name": "Run a marathon", "description": "",
                "why": "Prove I can stick with something hard", "status": "active"}],
     "objectives": [{"id": 1, "name": "Run 30 km/week", "description": "",
                     "goal": 1, "habits": ["h1"], "projects": [7],
                     "status": "active", "focus": true,
                     "start": "2026-11-01", "due": "2026-12-31",
                     "measure": "number", "baseline": 10, "target": 30, "unit": "km",
                     "check_ins": [{"date": "2026-11-12", "value": 22, "note": ""}],
                     "milestones": [{"id": 1, "name": "First 20 km week", "done": true}]}]}
  ],
  "reviews": [{"date": "2026-11-09", "reflection": "Markdown…", "done": true}]
}
```

| Type | Field | Meaning |
| --- | --- | --- |
| `Project` | `id` | What tasks and events refer to |
| | `name` | `/`-separated hierarchy: `School/Calculus` sits under `School` |
| | `summary` | What the project is about, shown at the top of its page. Optional |
| | `color` | `#RRGGBB`, optional |
| | `directory` | Where the project's files are kept |
| | `area` | Life area ID, or `0` when unassigned |
| `LifeArea` | `id` | Area `1` is **Personal** and can be renamed. Area `0` is **Other**, generated when reading the list of life areas. |
| | `vision` | Markdown |
| | `goals`, `objectives` | Owned by the area |
| `Goal` | `id`, `name`, `description` | Something you aspire to, which can be reached in more than one way. It has no measure or deadline of its own: those are its objectives' |
| | `why` | Why it matters |
| | `status` | `active` (default), `paused`, `done`, `dropped` |
| `Objective` | | How a goal will be reached: specific, measurable and time-bound, like a SMART goal or key result |
| | `goal` | Required: a goal of the **same** area |
| | `habits` | IDs of the habits that carry it out |
| | `projects` | IDs of the projects that carry it out |
| | `status` | As for goals. Only `active` objectives can be in focus |
| | `focus` | Pinned to this week's focus |
| | `start`, `due` | `YYYY-MM-DD`. Pace compares progress with the share of this span gone by; more than 10 points behind is *Behind*, past `due` is *Overdue* |
| | `measure` | `none` (default; done or not), `number` (latest check-in between `baseline` and `target`, either direction), `milestones` (share done), `habits` (mean habit strength), `metric` (a rule for a measurement: a structured objective) |
| | `baseline`, `target`, `unit`, `check_ins` | For `number`. One check-in per day |
| | `milestones` | For `milestones`: a checklist, in order. A rule's milestones are not these |
| | `rule` | For `metric`: the ID of its rule in [`measurement_rules`](./database-schema.md#measurements). The measurement, the rule and its milestones are all there, and what it comes to is worked out, never stored. Kept while another measure is chosen |
| `Review` | `date`, `reflection`, `done` | A weekly review, by the week's first day |

Goal and objective IDs are unique across **all** areas, so either can be found
by ID alone. Data from before that rule is repaired on first use: a duplicate
in a later area gets a new ID, and its area's objectives follow their goal.

Every objective belongs to a goal. Objectives can only be added from a goal,
and a goal's objectives must be moved or removed before the goal can be removed.
On first use of Life after upgrading, existing objectives with a missing or
invalid goal are preserved under a new **General** goal in each affected area.
`projects.objective_goals_migrated` records that this migration has run; General
is never created automatically again.

---

## Places and travel

Shared between devices as settings, one row per item (see
[Settings](./database-schema.md#settings)):

| Setting | Item | Notes |
| --- | --- | --- |
| `travel.places/<id>` | `{id, name, address, place_id, lat, lng, favorite}` | `place_id` is Mapbox's ID (older entries hold a Google ID), which keeps one place from being saved twice. `name` can be renamed freely |
| `travel.event_places/<event id>` | place ID | Links a calendar event to a saved place |
| `travel.modes/<from>/<to>` | `{from, to, mode}` | Per-trip overrides of the default mode |
| `travel.routes/<from>/<to>/<mode>` | `{from, to, mode, seconds, meters}` | Trips any device has calculated, so the others need not ask Mapbox again |

and the settings `travel.api_key` (Mapbox token, [sealed](#sealed-tokens)), `travel.home` (place ID),
`travel.default_mode` (`walk` / `bike` / `car`), `travel.show` (show travel
on the calendar) and `travel.map_app` (which map to open, chosen on the desktop).

Tasks refer to places with `metadata.location`, and time blocks pass a place
down with `ChildMetadata.location`. The desktop app keeps each trip it
calculates in `travel.routes` as soon as Mapbox answers, and starts from those
trips when it opens.

---

## Notepad and brain dump

| | Storage | In-memory shape |
| --- | --- | --- |
| Notepad | `shared.notepad` | `{"text": "…"}`. The font size is the device setting `notepad.font_size` |
| Brain dump | `brain_dump_entries`, one row per date | `{"entries": [{"date": "2026-11-09", "text": "…"}]}`. At most one page per day. Never sent to Google |

---

## Routines

What the [routines](./routines.md) write down. Stored as the
`shared.routines` document (shared), type `routines::Routines`: one entry per
day, week or month, created the first time something is written for it and
removed again when everything in it is cleared.

```json
{"entries": [
  {"id": "day:2026-11-12",
   "intention": "Send the proposal", "intention_met": true,
   "planned_at": "2026-11-12T08:42:00Z",
   "planned_tasks": ["2875093487120931", "2875093487120944"],
   "planned_minutes": 150,
   "answers": {"went_well": "…", "tomorrow": "…"},
   "rating": 4,
   "highlights": [{"id": "2875093487120931", "title": "Send the proposal"}],
   "reflected_at": "2026-11-12T21:10:00Z",
   "refreshes": [{"recorded_at": "2026-11-12T13:05:00Z", "decided": 9, "remaining": 2}]},
  {"id": "week:2026-11-09",
   "intention": "Get the launch over the line",
   "objectives": [{"id": 1733113926321, "text": "Launch the beta", "done": true}]},
  {"id": "month:2026-11", "objectives": []}
]}
```

| Field | Meaning |
| --- | --- |
| `id` | `day:YYYY-MM-DD`, `week:YYYY-MM-DD` (the week's first day, per `calendar.first_day_of_week`) or `month:YYYY-MM` |
| `intention` | The plan's focus. For a day, its highlight: the one thing that would make it a good day |
| `intention_met` | Answered in the day's reflection |
| `objectives` | Week and month plans. `id` is random, `done` is set in the reflection |
| `planned_at`, `planned_tasks`, `planned_minutes` | When the plan was finished and, for a day, the task keys committed to and their estimates |
| `answers` | Reflection answers by prompt id (`went_well`, `got_in_the_way`, `learned`, `tomorrow` for a day; `wins`, `challenges`, `learned` or `goals`, `change` for a week or month) |
| `rating` | 1 (rough) to 5 (great) |
| `highlights` | Finished tasks picked out in a reflection, by task key, with the title kept |
| `reflected_at` | When the reflection was finished |
| `refreshes` | Each pass of the daily refresh: how many tasks got a decision and how many were left in its lists |

Empty fields are left out. Tasks themselves are never stored here: the
routines change them through the usual [task edits](#task-edits), and their
figures are worked out from the tasks, events, work sessions and habits.

---

## Work sessions, distractions and pomodoro

Recorded in time-block focus mode. Stored in `work_sessions` and
`work_distractions` (shared), one session or distraction per row, with the
task and block in their parts (see
[the schema](./database-schema.md#normalized-habits-brain-dumps-and-task-work)).
The shared core type `task_work::WorkLog` retains this in-memory shape:

```json
{
  "sessions": [
    {"id": "9c41e07b2a5d83f6", "task_key": "2875093487120931",
     "task_title": "Write report", "block_key": "abc@group…/5ok3…",
     "started_at": "2026-11-09T09:00:00Z", "stopped_at": "2026-11-09T09:25:00Z"}
  ],
  "distractions": [
    {"id": "e2b7105d9f3a6c48", "block_key": "abc@group…/5ok3…", "minutes": 5,
     "recorded_at": "2026-11-09T09:12:00Z"}
  ]
}
```

- `task_key` is `timeblocking::task_key`: the Zenosyne task ID, or
  `<id>/<event id>` for one occurrence of a recurring dated task. Using it
  means the work history survives the task moving between Tasks and Calendar.
  A Google Task that has no task ID yet is given one before work on it starts
  (`task_db::Database::import`), so a session is never keyed by the task's
  Google identity. Sessions older builds keyed that way move to the task ID on
  upgrade from before schema 19, where the task's identity has an alias (see
  [the schema](./database-schema.md#versioning)).
- The active session is the most recent one with `stopped_at = null`.
- Distractions are 1, 5, 10, 15 or 30 minutes long.
- A distraction caused by a distraction habit is also logged on that habit, in
  its record for the day. The work log does not say which habit it was.

The pomodoro timer (the `pomodoro.*` device settings) stores work
and break lengths (25/5 by default), the current phase, the time remaining,
and the task to resume after a break.

---

## Alarms

Stored as the `alarms` document (shared), type `alarms::Library`:

```json
{"alarms": [{
  "id": 1234567890123,
  "at": "2026-11-09T07:30:00+01:00",
  "label": "Leave for the train",
  "profile": {
    "notification": {"enabled": true, "summary": "Time's up", "body": "",
                     "urgency": "critical", "timeout_secs": 0},
    "sound": {"enabled": true, "choice": "chime", "volume": 70,
              "repeats": 2, "fade_in_ms": 150},
    "flash": {"enabled": true, "color": "#FF2020", "peak_opacity": 0.35,
              "pulses": 2, "pulse_ms": 700, "passthrough": false},
    "raise_window": false
  }
}]}
```

- `id` is random, so alarms created offline on different devices cannot
  collide.
- `sound.choice` is a built-in tone (`chime`, `bell`, `beep`, `marimba`,
  `soft_pulse`, `ding`, `ding_dong`, `rise`, `fall`, `kalimba`, `glass`,
  `knock`, `bubble`) or `{"file": "/path/to/sound.ogg"}`.
- `repeats: 0` loops until dismissed. Flash pulses are never shorter than
  334 ms (at most 3 per second), whatever the config says.
- The default profile for new alarms is the `alarm.*` settings (shared).

---

## Clock

The stopwatch, timers and world clocks are the `clock` document in
`device_state`, type `timekeeping::Library`. It is never replicated: two
computers sharing it would both ring the same timer.

```json
{
  "stopwatch": {"started_at": "2026-12-06T10:00:00Z", "accumulated_ms": 0,
                "laps": [31200, 64900]},
  "timers": [{"id": 1234, "label": "Tea", "duration_ms": 300000,
              "accumulated_ms": 0, "started_at": "2026-12-06T10:01:00Z",
              "laps": []}],
  "zones": [{"id": 5678, "city": "Beijing", "tz": "Asia/Shanghai"}],
  "pinned": true,
  "gutter_zone": 5678
}
```

- Time is kept as moments, not counters: a stopwatch or timer is running
  while `started_at` is set, and `accumulated_ms` is what it had counted
  before then. A timer is finished once that adds up to `duration_ms`.
- `laps` are running totals in milliseconds: the stopwatch's elapsed time, or
  how much of a timer was used, at each lap.
- `tz` is an IANA name, read from the system's tz database.
- Older versions kept time regions as a zone's `windows`. They are moved into
  [timetables](#timetables) once, then cleared.
- `pinned` keeps the dock's condensed view up; `gutter_zone` is the world
  clock shown beside the day view's hours.

---

## Timetables

Timetables are settings, one row each: `calendar.timetables/<id>`, type
`timetables::Timetable`.

```json
{"id": 1734567890123, "name": "Library Hours", "color": "#2B6CB0",
 "description": "", "tz": "UTC",
 "days": [[{"start": 480, "end": 1380}], [], [], [], [], [], []]}
```

- `days` runs Monday to Sunday. A block's `start` and `end` are minutes after
  that day's midnight; `end` can pass `1440` by up to a day, into the next.
- `tz` is an IANA name, for a timetable moved from the world clock; without
  it, blocks are in the local time of whichever device shows them.
- Whether one is shown is a calendar source switch under the id
  `timetable:<id>`, in `calendar.disabled` like any other.
- `calendar.invisible_imported` records that the Invisible calendar has been
  copied into timetables, so no device copies it again.

---

## Screen time

The rules are shared settings in the `screen_time` section, type
`screen_time::Settings`. Each group is a row of its own,
`screen_time.groups/<id>`, so devices merge them group by group; the rest
(`screen_time.focus`, `screen_time.mindful`, `screen_time.short_videos`,
`screen_time.grayscale`, `screen_time.dnd`, `screen_time.nudges`,
`screen_time.breaks`, `screen_time.urges`, `screen_time.notifications` and
`screen_time.pause_apps`) are a row each.

```json
{"id": 1766300000000, "name": "Social", "color": 0, "enabled": true,
 "apps": ["com.instagram.android"], "sites": ["reddit.com", "youtube.com/shorts"],
 "new_apps": {"any": false, "categories": ["social"]}, "excluded": [],
 "created_ms": 1766300000000, "limits": [60, 60, 60, 60, 60, 90, 90],
 "open_limit": null, "warnings": [5], "blocked": false, "paused_until": null,
 "schedule": {"mode": "during", "timetables": [1734567890123]}, "extensions": 1}
```

- `limits` are minutes, Monday to Sunday; `null` is no limit that day.
- `sites` are kept normalized by `screen_time::sites`: no scheme, `www.`,
  port, query or trailing slash. A domain covers its subdomains, a path the
  pages under it.
- `new_apps` catches apps first installed after `created_ms`; `excluded` are
  apps taken out since, which do not rejoin.
- `schedule.mode` is `off`, `during` (blocked while a timetable is open) or
  `outside` (only usable while one is). Timetables are [timetables](#timetables).
- `paused_until` and `notifications.deliveries` are milliseconds since the
  epoch and minutes after midnight in the phone's time.

What the phone measured goes into the database, a few rows a day, and is
shared like everything else there (`screen_time_usage`, see
[Screen time](./database-schema.md#screen-time)). The service hands over the
day before once it has ended, and the days since whenever the app asks.

How the phone stands right now stays on it, in the app's private
`files/screen-time/`:

- `plan.json`: the rules and the timetables they use, written by the app for
  the Android service (`screen_time::plan::Plan`).
- `report.json`: written by the service when the app asks
  (`screen_time::report::Report`): what the phone allows, its apps, the focus
  session, held notifications, and apps caught by groups, which the app then
  adds to them.
- `state.json`: the service's own counts and state, the last week of use for
  the widget, and older days until they are in the database.
- `icons/<package>.png`: app icons for the app's lists.

---

## Reminders

Notifications for upcoming items are configured in the shared `reminders.*`
settings (`reminders::ReminderSettings`): two switches, and one setting per
kind.
Reminders are computed, not stored:

| Field | Meaning |
| --- | --- |
| `enabled` | Master switch. Off by default |
| `use_calendar_reminders` | Use each event's Google reminders instead of the Events alarms |
| `events`, `tasks`, `time_blocks`, `habits`, `sleep`, `travel` | `{enabled, alarms: [{enabled, minutes_before, sound}]}` per category: the setting `reminders.<category>` |

A device sound (`{"kind":"device", …}`) names a file on the desktop or a
ringtone on Android. A device given the other kind plays its default sound.

Each alarm stores a signed minute offset: positive before the start, bedtime,
or departure, negative after. The editors accept 0–60 minutes in either
direction. Old single-alarm category settings load as one alarm.

Each due reminder carries its own sound and gets a key unique per event,
occurrence, offset and sound, so it is never delivered twice, and a moved event gets a new reminder.
See [Reminders](./reminders.md).

---

## Notes

Each note is `<title>.md` in the folder set by the device setting
`notes.directory`. Its front matter contains a stable ID:

```markdown
---
id: "local-6601e8a5ac899-2"
---
The note itself, in Markdown.
```

The database's `notes` table stores one metadata row per ID:

| Column | Meaning |
| --- | --- |
| `id` | Stable identity matching the Markdown front matter, preserved across renames |
| `color` | `butter` (default), `peach`, `rose`, `lilac`, `lavender`, `sky`, `aqua`, `mint` |
| `links` | JSON connections: `{kind, id, occurrence?, title, day?}`. `kind` is `event`, `time_block`, `task` or `habit`. The title and day keep the link readable when that day is not loaded. A habit link targets the habit itself, not its events. `occurrence` identifies an occurrence of a recurring event as `{series, day, reach?, until?, except?}`: the `calendar/series` names it belongs to (see `ttSplitFrom`) and its original day. `reach` is `following` or `all` when the connection was saved for "current and future" or "all" events; `until` and `except` are days disconnected from it later |
| `tags` | JSON array of the note's [tags](./notes.md#tags), each once whatever its capitals, in the order they were added |

Metadata is shared through database sync; text is shared by syncing the folder.
Existing files have their color, connections and tags imported automatically when
loaded, before those properties are removed from front matter. All unused
front matter is discarded; only `id` remains.

The file name supplies the note's title. Characters not allowed in file names
become `-`, duplicate titles become `Title 2.md`, and an untitled note is
`Untitled.md`. See [Notes](./notes.md).

---

## Contacts

The `contacts` document (device-local) caches what the Google People API
returned, unmodified, for each signed-in account:

```json
{"accounts": [{
  "login": {"label": "me@example.com", "which": "Primary"},
  "groups": [{"resource": "contactGroups/abc", "name": "Family"}],
  "contacts": [ /* raw People API person objects */ ],
  "directory": [ /* Workspace directory results seen so far */ ],
  "no_directory": false
}]}
```

`which` is `"Primary"` (the calendar's sign-in) or `{"Extra": "<email>"}` (an
account connected in Settings). The cache contains no credentials. When an
account is signed out, its entry is removed. Because the raw JSON is kept,
edits can round-trip fields Zenosyne does not display.

---

## Settings

Settings are rows in the database, kept by `settings` (`core/src/settings/`).
Both apps hold them in their `Config` type: the Android app's
(`core::config::Config`) is a subset of the desktop's. Each app reads, and
writes back, only the parts its type has, so neither disturbs the other's.

Most settings are **shared** between devices like any other synced data.
Those that describe one device stay on it, in `device_settings`: its files and
folders, the sync server it uses, its screen and windows, its speech-to-text
setup and the timer running on it. Another device would be broken by them.

| Settings | Where | Shared |
| --- | --- | :---: |
| `calendar.*`: OAuth client, app calendar and task-list IDs, task sorts, triage requirements, default task duration, day-end hour, first day of week, week view, colors per kind | `settings` | ✅ |
| Hidden calendars, source order, colors per calendar or task list | `settings`, a row per source | ✅ |
| Weekly bedtime and wake-up times, and dated changes to them | `settings`, a row per weekday and per change | ✅ |
| Card order on the week board | `settings`, a row per day | ✅ |
| Places, the place of each event, trip modes, calculated trips | `settings`, a row per item | ✅ |
| `travel.*`: Mapbox token ([sealed](#sealed-tokens)), home, default mode, map app, show travel | `settings` | ✅ |
| `openrouter.api_key`: the OpenRouter API key ([sealed](#sealed-tokens)) | `settings` | ✅ |
| `reminders.*`: the switches, and each kind of reminder | `settings` | ✅ |
| `alarm.*`: the default alarm profile | `settings` | ✅ |
| `appearance.*`: theme, time format, [units](./me.md#units), animations, interface sounds | `settings` | ✅ |
| `food.*`: the [Food Tracker](./food-tracker.md)'s profile, goal and what it shows. The birthday, gender and height are entered on [Me](./me.md). A USDA key is in `secrets.json` | `settings` | ✅ |
| `fitness.*`: the [Fitness Tracker](./fitness-tracker.md)'s recording, announcements, map, step goal and OpenStreetMap client ID | `settings` | ✅ |
| `fitness_device.*`: whether steps are counted, the lock screen, the volume keys, the heart rate sensor and the folder of offline maps | `device_settings` | — |
| Projects, notepad text, routines | their [documents](#what-is-shared-between-devices) | ✅ |
| Brain dumps, work sessions and distractions | normalized tables | ✅ |
| `database_sync.zenosyne_server_url`: the address of the sync server. Its password is in `secrets.json` | `device_settings` | — |
| `notes.directory` | `device_settings` | — |
| `backups.enabled`: daily [backups](./backups.md) of the desktop's database | `device_settings` | — |
| `window.*`, `views.*`, `panel.*`: sizes, dock and panel geometry, borders, animation, shortcuts | `device_settings` | — |
| `voice.*`: OpenRouter and Ollama model IDs for voice, images and text extraction | `settings` | Yes |
| Other `voice.*` fields, including server addresses and Whisper paths | `device_settings` | — |
| `pomodoro.*`: timer lengths and state | `device_settings` | — |
| `notepad.font_size` | `device_settings` | — |

The split is `settings::mapping::DEVICE_SECTIONS`.

A setting is named `section.field`, as in the apps' `Config`
(`calendar.weekly_day_width`), and its value is JSON (`200`, `"Ocean"`, or an
object for `alarm.sound`). A collection whose items have an identity, such as
places or the sleep schedule, is stored one row per item, named
`section.field/item` (`travel.places/1730000000000`), so that two devices
merge it item by item. **A setting at its default is not stored**: no row
means the default. So a device that never touched a setting cannot override
another device's choice, and an untouched install stores nothing.

**A save writes only what changed** since the settings were loaded: the rows
that differ, and of those only what changed within the value. A window holding
settings that another device has since changed does not put them back when
it saves something else. A stored setting the app cannot read (written by a
newer version, or damaged) is left at its default for the session, reported,
and kept in the database untouched.

Apps notice changes made by another process, or brought by sync, through the
`settings` change counter (see
[Change detection](./database-schema.md#change-detection)).

### Upgrading from `config.toml`

Older versions kept the settings in `config.toml`. The first time this version
opens a device's database, it imports that device's file (values at their
default left out), records `settings_imported_at` in `device_state`, and renames
the file `config.toml.imported`. It is not read after that. A file that does
not parse is left where it is and not imported; the error is logged.

When two devices each import a file, the files' rows count as older than any
edit, so a setting changed in the app, on any device, always wins over a file. Where only the two files disagree, one of
them wins and every device ends up with the same one. Places and other
table rows from both files are kept.

To try an import first, on copies:

```sh
cargo run -p zenosyne-core --example import_settings -- copy.sqlite3 copy-config.toml
```

## Secrets

`secrets.json` is a JSON object with one key per kind of credential. Every
write is atomic and done under a file lock. If the file cannot be parsed,
reading it is an error, so nothing can overwrite it.

| Key | Contents |
| --- | --- |
| `google_tokens` | Google OAuth access and refresh tokens (desktop; Android keeps them in its encrypted file) |
| `gmail_accounts` | Extra Google accounts connected for Gmail and People |
| `token_password` | The password the [sealed tokens](#sealed-tokens) and the shared Google sign-in are encrypted with |
| `google_signed_out` | Set when Google was disconnected on this device, so it does not take up the shared sign-in |
| `open_food_facts_session` | The username and session cookie for sharing nutrition facts with Open Food Facts. The password is never kept |

### Sealed tokens

The OpenRouter and Mapbox tokens (`openrouter.api_key`, `travel.api_key`) are
shared settings, so database sync brings them to every device, but they are
stored encrypted (`sealed::seal`): `sealed1:` and then, in base64, a 16-byte
random salt, a 12-byte random nonce, and the AES-256-GCM ciphertext and tag.
The key is derived from a password with PBKDF2-HMAC-SHA256 (600,000
iterations, the salt).

The password is chosen when a token is saved, and kept in `secrets.json` as
`token_password`. It is never synced. Saving a token with a new password also
re-encrypts the other token, when this device can open it, so one password
opens both. A device without the password sees the tokens as locked; entering
the password alone and pressing Save checks that it opens a saved token and
keeps it. A value without the `sealed1:` prefix (typed into the database by
hand) is used as it is.

The account every device should use is named in the clear, in
`calendar.google_account` (`calendar::shared_sign_in`), by its primary
calendar's ID, since the calendar list beside it names it anyway. Its sign-in
is shared like the tokens, in `calendar.google_sign_in`: the account and its
refresh token, as JSON, sealed with the same password, which opens all three;
changing the password re-encrypts it too. It is only ever stored sealed.

Signing in names the account and shares its sign-in, unless another account
is named. A sync names this device's account when none is yet, if it can see
the shared `calendar.app_calendar`, so the first account named is the one the
devices' data belongs to; it also shares this device's sign-in when it can
and none is shared. A device without a sign-in of its own takes the shared
one up and keeps it as its own, and one whose grant Google refused
(`invalid_grant`) takes up a newer shared one for the same account. A device
signed in to another account keeps it, and its sync notice says which account
the others use, with or without the password. Access tokens are never shared.

The Slack companion app (`slack/`) keeps `.slack-installations.json` and
`.slack-app-tokens.json` (mode `0600`) under the XDG data directory
`zenosyne/slack/` (normally `~/.local/share/zenosyne/slack/`). To
add a message to the inbox, it runs `zenosyne webextension`, the same
native-messaging host the browser extension uses. That host forwards the
request to the running app over its IPC socket.

---

## Invariants and gotchas

- **Google is the source of truth** for events and tasks. Rows in SQLite are a
  cache, except while an edit is being sent (the item is locked) and shortly
  after: the `google_entities` overlay wins until a fetch that started after
  Google confirmed the edit.
- **Task IDs never change.** Google IDs do. Use the Zenosyne ID, or a
  `task_key` / block key, for anything that must survive a move.
- **Never overwrite data you could not parse.** This applies to documents,
  task footers, `ttData` and secrets from newer builds: the
  code refuses rather than starting from empty.
- **Shared list items need an identity field** (`id`, `date`, `started_at`,
  `recorded_at` or `drive_id`). Otherwise concurrent edits to the same item
  are kept as two separate items instead of being merged.
- **Empty shared sections are not stored**, so a new device cannot sync
  away existing data.
- **Write documents through `task_db`/`shared_data`.** Direct SQL skips the
  stale-view merge. Sync still sends it, but it can overwrite a concurrent
  remote change.
- **The app calendar is identified by name** (`Zenosyne`) until its ID is
  recorded, so a fresh device can recognize it.
- **References between settings are not enforced.** Two devices can
  delete a place and link an event to it at the same moment, so code reading
  `travel.event_places`, `travel.modes`, `travel.routes` or `travel.home`
  skips a place that is gone.
- **Save settings with a baseline** (`settings::save`, or `settings::update`).
  Writing a whole `Config` without one would put back what other devices
  changed.
