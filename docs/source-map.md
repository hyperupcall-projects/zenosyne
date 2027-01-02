# Source map

This document says where each feature lives in the source, and how files are laid
out. Why the parts are put together as they are is in
[Design internals](./design-internals.md).

## Top level

| Path | What it is |
| --- | --- |
| `core/` | Everything that doesn't draw, shared by both apps (`zenosyne-core`) |
| `desktop/` | The Iced desktop app, the root package (`zenosyne`) |
| `dioxus/` | The phone app and its Dioxus desktop build (`zenosyne-dioxus`) |
| `dioxus/android/` | The phone app's Kotlin, resources and Kotlin tests |
| `dioxus/assets/` | The phone app's stylesheets |
| `sync-server/` | The sync server |
| `webextension/` | The browser extension |
| `slack/` | The Slack app |
| `tests/` | Tests of the desktop app from outside, and of the source as a whole |
| `core/tests/` | The same for `core` |
| `dioxus/tests/` | Pages that try the phone app's scripts in a browser |
| `scripts/` | Installing, building for Android, and the Kotlin tests |
| `resources/` | Templates of the systemd units and the desktop entry |
| `assets/` | Pictures, and the example that takes the screenshots |
| `examples/` | Small programs for looking into a problem |
| `vendor/` | Patched copies of other projects |

## Features

A name stands for a module: `calendar` in the first column of names is
`core/src/calendar.rs`, with its parts in `core/src/calendar/`. The desktop's names
are under `desktop/`, the phone's under `dioxus/src/`.

| Feature | `core/src/` | `desktop/` | `dioxus/src/` |
| --- | --- | --- | --- |
| [Calendar](./calendar.md): events and Google | `calendar` | `google_calendars`, `ui/calendar` | `calendar_data`, `app/calendar_state`, `app/google_calendars` |
| The day, week and month on screen | `calendar/layout`, `marks` | `ui/calendar/day_canvas`, `ui/calendar/month`, `ui/drop_preview` | `day`, `day_layout`, `timeline`, `event_placement`, `block_marks`, `schedule`, `agenda`, `plan`, `month_picker`, `calendar_gestures`, `app/calendar_view` |
| Adding something | `task_input`, `calendar/draft`, `calendar/preview` | `inbox`, `ui/calendar/draft`, `ui/task_input` | `create` |
| Looking at and editing one thing | `calendar/summary`, `calendar/edits`, `task_edit` | `editor`, `task_editor`, `ui/calendar/details`, `ui/calendar/editor`, `ui/description`, `ui/pane_actions` | `summary`, `editor` |
| Start, end and length | `calendar/span` | `ui/time_span`, `ui/clock_dial` | `time_span` |
| Repeating | `recurrence` | `ui/recurrence` | `recurrence` |
| [Meetings](./meetings.md) | `calendar/meeting` | `ui/meetings`, `ui/calendar/meeting`, `ui/links` | `editor/meeting_fields` |
| Search and filters | `calendar/search` | `ui/calendar/search` | `search` |
| [Tasks](./tasks.md) and their lists | `task_list`, `task_bulk`, `unresolved` | `task_bulk`, `task_operations`, `ui/task_list`, `ui/task_bulk`, `ui/weekly_task_list`, `ui/task_drag`, `ui/task_drop`, `ui/pick_area`, `ui/swipe`, `ui/source_icon` | `task_list`, `task_bulk`, `unresolved_bar` |
| The inbox | `calendar/operations` | `inbox`, `ui/inbox` | `task_list` |
| [Time blocks](./time-blocks.md) | `timeblocking` | `timeblocking`, `ui/timeblocking`, `ui/clock_rail` | `editor/block_tasks`, `clock_rail` |
| Focus and the Pomodoro | `focus`, `task_work`, `pomodoro` | `focus`, `ui/timeblocking/focus` | `focus` |
| Timetables | `timetables` | `timetables`, `ui/calendar/timetable_editor` | `app/timetables` |
| [Sleep and its alarms](./sleep-alarms.md) | `calendar/sleep`, `sleep_alarms` | `sleep_alarms`, `ui/sleep`, `ui/sleep_alarms` | `sleep`, `sleep_alarms`, `sleep_automations`, `app/sleep_controls` |
| Alarms on the calendar | `alarms` | `alarm`, `alarms`, `ui/alarms`, `ui/flash` | `alarms` |
| [Clock](./clock.md): timers, stopwatch, world clocks | `timekeeping` | `timekeeping`, `ui/timekeeping` | `app/timekeeping` |
| [Reminders](./reminders.md) | `reminders` | `reminders`, `notify`, `ui/reminders` | `reminders` |
| [Habits](./habits.md) | `habits`, `habit_edit` | `habits`, `ui/habits` | `habits` |
| [Life](./life-goals-projects.md): areas, goals, objectives, projects | `life` | `life`, `ui/life` | `life` |
| [Measurements and rules](./metrics.md) | `metrics` | `metrics`, `measurements`, `ui/measurements`, `ui/target_editor` | `metrics`, `measurements` |
| [Dashboards](./dashboards.md) | `dashboards` | `dashboards`, `ui/dashboards`, `ui/chart` | `dashboards` |
| [Routines](./routines.md) | `routines` | `routines`, `ui/routines` | |
| [Notes](./notes.md) | `notes` | `notes`, `ui/notes` | `notes` |
| Notepad and brain dump | `brain_dump`, `shared_data` | `brain_dump`, `ui/brain_dump`, `ui/notepad` | `scratch` |
| People | `people` | `people`, `ui/people` | `people` |
| Places and travel | `places` | `travel`, `ui/travel` | `travel` |
| [Me and units](./me.md) | `me`, `units` | `me`, `ui/me` | `me` |
| [Food](./food-tracker.md) | `food`, `ocr` | | `food` |
| [Cardio](./fitness-tracker.md) | `fitness` | | `fitness` |
| [Screen time](./screen-time.md) | `screen_time` | | `screen_time` |
| What the trackers share | | | `tracker_nav`, `day_picker` |
| [Voice, text and pictures](./voice-input.md) | `ai_input` | `voice`, `image_input` | `ai_input`, `media_input` |
| The navigation and the footer | `footer` | `ui/navigation`, `ui/panel_footer`, `ui/nav_icon`, `ui/step_icon`, `ui/page_tabs` | `app/navigation`, `app/bottom_bar`, `pages`, `nav_icon`, `page_tabs`, `page_title` |
| The quick menus and holding a footer button | `quick_menu`, `hold_menu`, `plus_menu` | `ui/quick_menu`, `ui/hold_menu`, `ui/bottom_navigation` | `fan`, `app/quick_menu`, `app/hold_menu`, `app/settings/bottom_navigation` |
| More and About | `more_menu`, `about` | `ui/more_menu`, `ui/about` | `more_menu`, `about` |
| The app drawers | `app_drawer` | `ui/app_drawer` | `app/app_drawer` |
| The power button's menu | `tilt_menu` | | `assist`, `app/tilt_menu`, `app/shortcut` |
| Settings | `config`, `settings` | `config`, `ui/settings` | `app/settings`, `setup` |
| Movement and sound | `motion`, `sounds` | `motion`, `audio`, `ui/motion` | `motion` |
| Colors, corners, shadows and type | `theme`, `hex`, `fonts` | `theme`, `fonts`, `ui/controls`, `ui/button`, `ui/color_picker`, `ui/section_icon`, `ui/rounded_clip` | `style` |
| Popups, menus and questions | | `ui/anchored_menu`, `ui/error_dialog`, `ui/delegate`, `ui/layout`, `ui/resize_handle` | `choice_sheet`, `app/sheets` |
| Android's Back | | | `back` |
| The home-screen widget | | | `widget` |
| The panel, the dock and [shortcuts](./shortcut-daemon.md) | | `panel`, `dock`, `monitors`, `window_effect`, `cli`, `ipc` | |
| Slack, Gmail and the browser extension | `slack` | `slack`, `integrations`, `webextension` | |
| The activity log and problems | `logging`, `outage` | `activity`, `app/errors` | `warnings`, `android_logging` |

## Underneath

| Part | `core/src/` | `desktop/` | `dioxus/src/` |
| --- | --- | --- | --- |
| Where the app starts | `lib` | `lib`, `main`, `app`, `app/startup`, `app/messages`, `ui` | `main`, `app`, `android_start`, `opening` |
| The database and its tables | `task_db`, `relational`, `database_migration`, `legacy_name`, `fsutil` | | |
| [Backups](./backups.md) | `backups` | | |
| Sync between devices | `database_sync`, `shared_data` | `sync_server` | `app/settings/sync_server` |
| Noticing changes | `local_changes` | `local_poll`, `app/refresh`, `blocking` | `app/polling` |
| Signing in, passwords and tokens | `secrets`, `sealed`, `calendar/oauth` | `sealed_token` | `sealed_token`, `app/authentication` |
| Writing to Google | `calendar/operations`, `calendar/writes`, `calendar/send`, `calendar/api` | | |
| Calling Kotlin | `android` | | |
| For tests | `test_storage`, `clock` | `test_isolation` | `tests`, `sheet_tests` |

## Layout

- **Same name everywhere.** A feature is called the same in `core`, in `desktop/`, in
  `desktop/ui/` and in `dioxus/src/`. On the desktop, `desktop/life.rs` holds what Life
  does and `desktop/ui/life.rs` draws it.
- **What belongs in `core`.** Whatever both apps have to agree on. A view arranges
  what `core` worked out.
- **Modules.** A module is `name.rs`, with its parts in `name/` beside it. There is no
  `mod.rs`. The parent lists its parts and re-exports what others use, so that
  callers needn't know which part it is in.
- **Splitting.** Once a file holds several things that are looked for separately,
  each gets a part named after it. Parts begin with `use super::*`.
- **Module docs.** Every module starts with a `//!` line that says what it is for.
- **Tests** are in `mod tests` at the end of the file they are about, or in
  `name/tests.rs` once there are more than a few hundred lines of them. Those in
  `tests/` only use what is public, or read the source.
- **Scripts of the phone app** are `.js` files beside the Rust file that runs them.
- **Stylesheets of the phone app** are in `dioxus/assets/`, one for each part of the
  app. `dioxus/src/style.rs` joins them, and a later one wins over an earlier one, so
  put a new one where its rules should count.

`tests/source_map.rs` fails when this map names something that isn't there, leaves
out a module, or when a module is laid out in another way.
