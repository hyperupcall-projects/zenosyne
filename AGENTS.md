# Test database isolation

Every automated test and manual smoke test must use disposable storage. Keep the
user's database, SQLite sidecars, legacy app directories, settings, and credentials
outside the test process's data paths. Keep Google and database sync off and use a
private runtime directory or socket for IPC so a test cannot send writes to the
running app. If isolation cannot be established, stop before opening or migrating
any app storage. Reproduce storage bugs with a fake profile populated with
synthetic data. Leave any existing fixture-looking tasks in the user's Inbox
alone unless the user explicitly authorizes cleanup.

## Fix the Inbox test leak

- Start with `a_webextension_task_is_visible_in_the_inbox_on_ipc_delivery` in
  `desktop/ui/inbox/tests.rs` (`Read the release notes`) and
  `a_manually_created_task_joins_the_inbox_pending_and_closes_the_popup` in
  `desktop/inbox/tests.rs` (`File the receipt`). Both call the real Inbox creation
  code, which reaches `task_db::open()` in `core/src/calendar/operations.rs`.
- Trace the failing launch through `task_db::path()` and `config::project_dirs()`.
  `core/src/config.rs` asks `core/src/test_storage.rs` for scratch storage, which
  `init_test_storage!` turns on before a harness starts its tests and `inherit`
  passes to child processes. Don't select it by `cfg(test)`, which is scoped to the
  crate under test, so desktop, Dioxus, and integration tests can link core without
  it, nor by the executable's Cargo build directory, whose layout has changed before
  (`ca6f8f2`). Reproduce an escape against a fake profile before attributing it to
  that same cause.
- Make isolation explicit before the first config or database lookup. Pass a
  test-owned path where the code already supports one. For tests that exercise
  default paths, initialize a shared test storage mode from the harness and pass
  it to any child app process. Ensure it works under ordinary `cargo test`, on
  direct execution of a test binary, and when tests launch an app or native host.
  Test safety must not depend solely on the executable's location or a shell
  wrapper. Keep scratch directories alive until workers and children exit. Avoid
  changing process-wide environment variables from parallel test threads.
- Extend `core/tests/test_isolation.rs` and cover both desktop Inbox write paths.
  Use a fake user profile containing an existing SQLite database, settings, and
  any relevant legacy files. Assert that the expected records appear in the
  disposable database, the fake profile's files and directory entries remain
  unchanged, and tests use local responses or mocks for external writes. Run the
  focused regressions and the workspace tests with a disposable profile. Verify
  that a normal app launch still resolves its normal paths using a fake profile.

# Movement and sound

Every new feature should feel springy, and anything that is about living well
should grow the Life tree. Build both in from the start, in the desktop app and
the phone app. The shared numbers, curves and tones are in
`core/src/motion/` and `core/src/sounds/interface.rs`; take them from there
rather than writing new ones in a view.

- **Springy.** Controls give when pressed and spring back a little past their
  size. On the desktop, import `crate::ui::button`, never
  `iced::widget::button`. On the phone, `dioxus/src/motion.js` does it for any
  `button` or `role="button"`. Something ticked, dropped or started squashes:
  give it a `Cue`, and on the desktop wrap its row in `ui::motion::squash`.
- **The tree.** Doing something good for the user's life sends a leaf from where
  it happened to the Life tree in the top right, which bumps and grows as the
  leaf lands. New things move toward that tree too, rather than off in some
  other direction. Undoing something only lets one brown leaf float away.
  Nothing on the tree withers and nobody is scolded.
- **Where the tree belongs.** Tasks, the calendar timeline, routines, habits,
  life goals, and whatever else directly improves someone's life or habits. The
  Clock (timers, stopwatch, alarms) and ordinary controls are springy only: no
  leaves and no tree.
- **Navigation.** Each picture in the navigation moves when pressed, doing what
  the thing it shows would do: sliders slide, a stopwatch's hand goes round.
  A new one gets its own movement in `core/src/motion/icon.rs`, which both apps
  draw from. Main pages slide in by a few pixels, quickly.
- **New views and screens.** When you add one to either app, consider letting
  people put it in the bottom navigation: add it to `Page` in
  `core/src/quick_menu.rs` with a name, a picture in `core/src/footer.rs` and a
  movement, and open it from `desktop/app/on_navigation.rs` and
  `dioxus/src/app/quick_menu.rs`. Settings → Navigation preferences then offers it
  in both apps. If only one app has it, say so in `on_desktop` or `on_phone`.
- **Sounds** are soft: a breeze and low round notes, with nothing scratchy or
  shrill. They never cut off a ringing alarm.
- **Quiet when asked.** Everything follows the Animations and Interface sounds
  settings, and on the phone also the system's reduced motion and silent mode.
  Ask for new frames only while something is moving. No information may be
  carried by movement or sound alone.

# Corners and shadows

Corners and shadows are the same in both apps and in the browser extension. They
are in `core/src/theme.rs`, named for what a thing is. Never write a number
for one in a view or a stylesheet; `tests/corners_and_shadows.rs` fails for it.

- **Corners.** `RADIUS_CONTROL` for a button, field or dropdown, `RADIUS_ROW` for
  an item in a list, `RADIUS_CARD` for a card, dialog or menu, `RADIUS_SMALL` for
  a badge or something in a tight spot, `RADIUS_MARK` for a dab of color, and
  `RADIUS_ROUND` for a pill, dot or swatch. In CSS they are
  `var(--radius-control)` and so on, with `999px` or `50%` for round.
- **Popups on the phone.** Every popup springs up in the middle of the screen,
  never from its foot. Put a `modal` in a `modal-backdrop`, or use `Dialog` from
  `dioxus/src/food/widgets.rs`, and it does. A menu stays beside its button.
- **Trackers.** Habits, Food, Cardio and Screen Time are tight throughout: their
  cards take `RADIUS_CARD` with `TRACKER_CARD` as the shadow, and their chips,
  tabs and search fields take `RADIUS_CONTROL` rather than being pills.
- **Nested shapes.** Take the space between the two off the outer corner.
- **Shadows mean height.** Use `controls::elevated` with a shared `Elevation`, or
  `var(--shadow-…)`. What lies flat in a card or joins its neighbor has none.
- **Buttons.** Start from `primary`, `secondary`, `danger`, `ghost`, `bare` or
  `card_button` in `desktop/ui/controls.rs`, or `.btn` on the phone. The main
  button of a screen may be wider than the others, to be easy to press, but never
  taller and never with bigger text.

# Back on the phone

Android's Back (a swipe from the edge of the screen, or the button) leaves the
app only from today's agenda with nothing open. Everywhere else it undoes the
last thing that was opened. With every new feature for the phone app, decide what
Back should do in it before it is finished, and build that in from the start. It
should be what somebody would expect without being told.

- **What needs it.** Whatever opens over something else or leads away from it: a
  sheet, dialog, menu, popup or picker, a question such as "Delete this?", a
  screen or tab inside a page, and a mode such as picking tasks, editing a layout
  or placing an alarm. Parts of a page that only fold open do not.
- **How.** Put `Back { undo }` from `dioxus/src/back.rs` among the elements that
  are only there while it is open. `undo` does the same as its own ×, Cancel or
  back button, and may do nothing while something is being saved. The newest goes
  first by itself: a menu, then its sheet, then the page.
- **Nothing is lost silently.** Where closing would throw away what was typed or
  chosen, pass `unsaved`, and Back asks first. Leave it out where changes are
  saved as they are made.
- **Pages.** A new page in the navigation needs nothing: `PageHistory` in
  `dioxus/src/app/navigation.rs` returns to the page before it, and in the end to
  today's agenda. A page with tabs of its own first goes back to its first tab.
- **Menus opened by a script** and not by Dioxus send `scriptedmenu` and are
  listed in `dioxus/src/scripted_menus.js`.
- **Leaving the app.** Never keep somebody in the app: once there is nothing to
  undo, Back must be Android's again.
- **Tests.** `dioxus/src/back/tests.rs` fails for a `modal-backdrop` or
  `…-dismiss` element without a `Back` beside it. Test anything less plain, such
  as what `unsaved` depends on, next to the feature.
