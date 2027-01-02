# Calendar

The calendar shows Google Calendar events, Google Tasks, and Zenosyne's own
items (time blocks, habits, scheduled tasks and sleep) on one timeline. What
each item is, and where it is stored, is described in the
[data model](./data-model.md#calendar).

## Views

The desktop's top bar has two calendar destinations:

- **Agenda** is the day timeline in the side panel. The **1 day / 2 days /
  3 days** dropdown above it shows up to three days side by side, starting
  from the day in view.
- **Plan** opens a larger window. Its ▾ menu picks the planning view, and the
  button is labelled with the one chosen:

| View | Shows |
| --- | --- |
| Multi-day | The day timeline, beside the planning panels |
| Week | A timed grid for each day of the week. **Show task list** turns it into a board of each day's task cards, which can be dragged between and within days |
| Two weeks | Two weeks as rows of days |
| Month | The month as a grid. Clicking a date opens its timeline; clicking empty space adds an event |
| Agenda | A list of events by day, with a red line marking now |

The checklist icon beside the planning chevron opens **Unfinished** on its
own. The tabs beside the **Tasks** title switch between
**Unfinished**, **Inbox**, **Today**, and **Backlog**. In a planning overview,
there is also a **Schedule** tab (see [Tasks](./tasks.md)). The info icon after
the tabs explains what belongs in the list on show.

On Android, **Agenda** opens the day timeline. The planning button switches
between **Multi-day**, **Month**, and **Agenda**.

As the navbar narrows, the Agenda label disappears first, followed by the
planning label. On narrower bars, Clock and then Life move to the top of More,
where Life appears as **Tree**. Clock opens [Time](./clock.md). On Android it is in
the navbar only [while something is running](./clock.md#on-the-phone).

### Moving through time

The header above a grid has:

- The **date button** (the day, or the week's range, with ▾), which opens a
  month picker. In the picker, the arrow keys move the selection, Enter picks
  a day and Escape closes it.
- **Back**, **Today** and **Forward** buttons.
- **View**, a sheet with three tabs: **Calendars**, **Filter** and **Other**.
  **Other** holds **Sync now**, above the hidden events.

The range the week view covers and the first day of the week are set in
Settings.

### Zoom

Day and week grids can be zoomed:

| Desktop | Android |
| --- | --- |
| Ctrl + mouse wheel, centred on the pointer | Pinch |
| Ctrl + `+` / `-` to zoom in or out, Ctrl + `0` to reset | Zoom in, Reset zoom and Zoom out buttons |
| View → Other → Zoom | |

The mouse wheel on its own scrolls; Shift + wheel doesn't zoom. In the month
and 2-week views, Ctrl + wheel makes the rows taller or shorter.

### The day boundary

A planning day doesn't have to end at midnight. With a later day boundary
(set in Settings), the small hours after midnight belong to the evening before
and appear at the foot of that day.

## Choosing what is shown

**View → Calendars** lists:

- **Google Calendars** and **Google Task Lists**, each with a checkbox and a
  color swatch. A calendar's color can be changed for Zenosyne only;
  **Reset to default** goes back to Google's color. A swatch opens its colors
  in a small card floating under it, over the rows below; clicking outside
  the card, or pressing Escape, puts it away.
  Clicking a Google calendar's name opens it in a dialog: its name and
  description, which are saved to Google, and its color in Zenosyne. Google
  lets only a calendar's owner rename it or change its description, so for a
  calendar shared with you or subscribed to, those are shown but can't be
  changed. **Save** keeps the color at once and waits for Google to take a new
  name or description; if Google refuses, the dialog stays open and says why.
  **Open in Google Calendar Settings** opens the calendar's settings page in
  the browser.
- **Zenosyne**: the app's own kinds (Tasks, Time Blocks, Habits and
  Sleep), each of which can be shown or hidden and given its own color. The
  color is also the color of that kind's label in Google Calendar, so changing
  it here recolors the blocks there, and changing the label's color in Google
  changes it here at the next sync. A block given a color of its own keeps it.
  Blocks made before there were labels are given theirs once, in the
  background, after a sync.
- **Travel**: whether trips between events are drawn on the grid.
- **Zenosyne Timetables**: each [timetable](#timetables) with a switch.
  A timetable's swatch opens only its colors, and picking one saves it. Its
  name opens the whole timetable in a dialog. The **+** beside the heading
  adds one.

The Inbox, Triaged and Backlog task lists hold the task workflow, so they
aren't listed as calendar sources.

### Timetables

A timetable is a set of hours that repeat each week, such as a library's
opening hours or someone's office hours. It is not an event, so a block that
lasts most of the day never squeezes the events beside it into narrow
columns.

Each timetable switched on is a narrow colored rail between the hour labels
and the grid, one rail per timetable, running through its open hours. Click
(or tap) a rail to tint its open hours across the grid. A dashed line marks
each opening and closing, labelled with the name and the time, such as
`Library Hours, **9a**`. Click the rail again to put it away. On the
desktop, pointing at a rail shows its labels without the tint. The week view
leaves the rails out.

A timetable has a name, a color, an optional description and, for each day of
the week, any number of blocks. In its dialog, pick a day from **Mon** to
**Sun**; days with no blocks are dimmed. Each block has a **Start**, a length
track and an **End**, as an event has. An end at or before the start is on the
next day, so a block can run past midnight. **Add block** adds one after the
day's last. Nothing is saved until **Save**. **Delete** removes the timetable.

Blocks are in local time, except timetables moved from the world clock, which
keep their city's time zone.

When the app first starts with timetables, it copies the events of a Google
calendar named **Invisible** into timetables, one for each event title, with
the blocks of a typical week. The events stay in the calendar. A copy is
switched on only if the calendar was shown and the title still has events to
come.

### Hiding one event

Save **Hide from calendar** in an event's editor to keep it hidden until you
restore it. **View → Other → Hidden** lists the hidden events that overlap the
dates shown in the current calendar view. Select **Unhide** to restore an event.

## Filtering

**View → Filter** narrows every calendar view down to what matches. It only
changes what is drawn: the dock, reminders and travel routes still see every
event.

| Field | Matches |
| --- | --- |
| **Search** | Text in the title. **Search description** looks in descriptions too |
| **Time of day** | Events under way at that time, counting the minutes they start and end. All-day events cover the whole day. **Any time** clears it |
| **Projects** | Events and tasks in the chosen projects |
| **Labels** | Events and tasks with the chosen labels, from those on the events loaded so far |
| **Show events that are** | Busy or free, Busy, or Free |
| **Only show events with public visibility** | Events explicitly marked public |
| **Location** | One location, from those on the events loaded so far |

A time block stays on screen when one of its tasks matches, since its tasks
are drawn inside it.

**Show details by visibility** keeps every event in place but blanks out
those not explicitly marked public: their title, color and details are hidden,
and they can't be opened. Tasks have no visibility, and an event on default
visibility may be private, so both count as private. This is useful for
sharing your screen.

**Clear search** puts everything back. Closing the sheet leaves the filter on.
Android's View sheet has the same Filter tab, in the same order.

## Creating

On a timed grid, click empty space for a default-length range, or drag to
draw one; dragging upwards works too. The ends snap to the quarter hour, and a
range never runs past the end of the day. The range can still be moved and
resized; **Confirm time** (or Enter) keeps it and **Cancel** (or Escape)
drops it.

The form that follows creates one of these, and switching type keeps the
title and the fields they share:

| Type | Becomes |
| --- | --- |
| Event | An event on a Google calendar you choose. The Zenosyne calendar isn't offered |
| Time Block | A block on the Zenosyne calendar (see [Time blocks](./time-blocks.md)) |
| Task | A task planned for the range (see [Tasks](./tasks.md)) |
| Habit | A repeating habit event (see [Habits](./habits.md)) |
| Sleep | A planned night of sleep |

New items can also be added from the **+** button, by text, voice or picture;
see [Tasks](./tasks.md#capturing-tasks) and [Voice input](./voice-input.md).

On Android, hold empty grid space to draw a range, then adjust it and choose
**Confirm time**. The **+** button adds a task, event, time block or habit,
as on the desktop. A new event starts at the next hour today, or at 9:00 on
another day.

## Editing

Clicking an item opens its details. On the desktop, the card opens below the
click when it was in the top half of the window, and above it otherwise. An
event is edited in place: there's no separate Edit step.

### Fields

| Field | Notes |
| --- | --- |
| Title | Click to rename, Enter to save |
| Start, End | Day and time. The **All-day** control is described below |
| Repeat | See [Repeating](#repeating) |
| Calendar | Which Google calendar the event is on. Moving a single occurrence of a repeating event to another calendar is refused |
| Projects, Labels | Shared with tasks. Labels can be created from the picker |
| Location | A saved place or an address (see [Travel](./data-model.md#places-and-travel)) |
| Notifications | Reminders by popup or email, or the calendar's defaults |
| Availability | Busy or Free |
| Visibility | Default, public, private or confidential |
| Color | Google's event colors, or the calendar's |
| Meeting | Video calls, guests and invitations; see [Meetings](./meetings.md) |
| Notes | Connected Markdown notes; see [Notes](./notes.md) |

Changes to an event wait for **Save**. On the desktop the calendar shows them
as you make them, and the button counts the fields that differ from what is
saved: **Save (3)**. **Close** puts the calendar back. Changes to an event that
already repeats show only on the day you opened, since how far they reach is
chosen when you save.

On Android a task saves each field as it changes, and an event stages its
fields until Save, apart from its location and a habit's completion.

### All-day

The **All-day** control has three positions:

| Position | Result |
| --- | --- |
| **Intraday** | Clock times only |
| **Intraday & All-day** | The timed event, plus an all-day event over the same days with the same title, description, color, projects, labels, reminders and repeat |
| **All-day** | Whole days only |

The two halves of an Intraday & All-day pair are separate events on Google,
but they open and save as one, whichever half you click. When one half is
dragged to another day, the app asks whether the other half moves too.

### Repeating

Events, time blocks, habits and tasks share the same repeat controls:

- **Repeat** turns repeating on.
- **When** says how often: every N days, weeks, months or years. Weeks choose
  their weekdays, and months repeat on a date or on a weekday ("the second
  Tuesday").
- **Finishes**: **Forever**, **After** a number of times, or **Until** a date.
- **Preview** shows the days the repeat falls on, a month at a time.

A schedule that these controls can't show (an imported rule, say) is kept as
it is, with an offer to **Use a simple schedule** instead.

Saving a change to an occurrence of a repeating event offers **Save current
event**, **Save current and future events** or **Save all events**.

## Dragging and resizing

On the desktop, drag the middle of an item to move it, or its top or bottom
edge to resize it. Moving keeps the length and snaps to the quarter hour.
Resizing the top keeps the end, and resizing the bottom keeps the start. In
the week view an item can be dragged to another day. Escape puts a dragged
item back.

What happens on release depends on the item:

| Item | On release |
| --- | --- |
| An ordinary event | Moved straight away |
| An occurrence of a repeating event | **Apply this change to…** asks: this event, this and following events, or all events. The other occurrences in view move with it at once |
| A meeting you manage that has guests | Asks whether to email guests about the new time: **Send**, **Don't send** or **Cancel** |
| Half of an Intraday & All-day pair, moved to another day | **Move both** or **Only this one** |
| A night of sleep | The whole night, or either edge. Asks whether the change is for this night, matching weekdays, or all nights |
| A task or habit let go over a time block | Goes into the block instead of moving (see [Time blocks](./time-blocks.md)) |

**Cancel** in any of these prompts puts the item back.

On Android, hold an item to select it, then drag it, or drag the start and
end handles to resize it. Moves go in five-minute steps. The same questions
are asked afterwards.

### Moving several items at once

Select several items to move them together. Each keeps its length; only when
they start changes.

| | Desktop | Android |
| --- | --- | --- |
| Select | **Ctrl**-click each item. Ctrl-click a selected item to take it out again. With an item's details open, a Ctrl-click selects that item too | Hold an item, then hold each of the others |
| Select a range | **Shift**-click: every item from the one clicked before to this one, by start time, like a range of spreadsheet cells | — |
| Move | Drag any selected item up or down | Drag any selected item up or down, or to another visible day |
| Let go of the selection | Click elsewhere, or press Escape | Tap elsewhere |

A selection has no resize handles or time label. Letting go moves only these
occurrences, without the questions above: repeating events aren't asked
about, guests aren't emailed, and the other half of an Intraday & All-day
pair stays where it is. Tasks inside a time block move with the block and
aren't selected on their own. On the desktop the items stay selected after a
move, so they can be moved again.

While a change is being saved, the item is drawn lighter and can't be
clicked. Changes are sent to Google immediately; one Google refuses is undone
and logged in the activity log.

## Completing and deleting

Tasks have a round ring on their left, as on the Tasks page, and are filled
with their color on the calendar, which is blue unless another was chosen,
whether they have a time or are for the whole day. The ring completes a task
without opening anything, and habit events have one or an Execute button.
Deadline markers and ordinary events don't.

Deleting asks for confirmation. On a repeating event it offers the current
event, current and future events, or all events. A time block with planned
tasks also offers to delete those tasks with it; otherwise the tasks stay in
view, out of the block. Deleting a meeting with guests offers to **Email
guests about the cancellation**.

## Other things on the grid

- **Travel**: a gray box before an event shows the trip to it, as tall as the
  trip takes. Clicking it opens the trip, not the event.
- **Marks**: an item with connected notes or a location has a mark in its
  bottom-left corner, which opens the note or the map.
- **Alarms**: in the [Time](./clock.md) window, open **Alarm**, choose **Pick on
  timeline**, then click a time on the grid. Escape cancels. Alarms can't be
  set on past days. The clock can also set them by time.
- **Timers**: a running timer's end is a dashed purple needle with its label
  at the left. See [Time](./clock.md).
- **Invitations** you haven't answered are painted in the theme's primary
  color and ask for an answer at the top of their details. See
  [Meetings](./meetings.md#invitations).
