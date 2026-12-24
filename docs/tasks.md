# Tasks

Tasks are stored in Google: undated ones in Google Tasks, and dated ones as
events on the Zenosyne calendar. A task keeps its Zenosyne ID when it
moves between the two, so its history follows it. See
[Tasks](./data-model.md#tasks) in the data model for how they are stored.

## The task flow

A task moves through these stages:

```mermaid
flowchart LR
    Capture --> Inbox
    Inbox -- Triage --> Triaged
    Inbox --> Backlog
    Triaged --> Backlog
    Backlog --> Triaged
    Inbox --> Scheduled
    Triaged --> Scheduled
    Backlog --> Scheduled
    Scheduled --> Inbox
    Scheduled --> Backlog
```

Open the lists from the checklist icon on desktop or **Tasks** on Android.
Desktop **Plan** can also show them beside the calendar. Both apps put a task
in the same list:

| List | What is in it |
| --- | --- |
| **Unfinished** | Tasks that aren't done or ignored and are past their deadline or planned for an earlier day, from Google Tasks or the calendar |
| **Inbox** | Undated tasks on the Inbox list, waiting to be triaged. Unanswered meeting invitations wait at the top |
| **Today** | Open tasks planned for today without a time slot, from any list |
| **Backlog** | Tasks parked for later, grouped by planning horizon |

The desktop also has a **Triaged** screen: tasks that have been triaged but
not yet scheduled.

Each list has its own search box, which matches the title and the
description (not the metadata stored beneath it). The Inbox can be sorted by
when tasks were created or last modified, in either direction; tasks with no
known time go last.

Escape closes an open task first, and a second press leaves the list.

## Capturing tasks

The **+** button (on the dock, the panel or the phone) adds a task, an event,
a time block or a habit. The desktop's **+** also lists the other ways to add
something before the form opens:

- Typing, with [quick-add keywords](#quick-add-keywords).
- Pasting a Gmail link. The email's subject and text are fetched with the
  Google accounts connected in Settings, and the task is marked as coming
  from Gmail. What is found only fills fields you left empty, and a title you
  typed is never replaced. Other links stay in the title as typed.
- Speaking, or a picture, or pasted text such as an email. These find every
  task and event in what you give them; see [Voice input](./voice-input.md).
- The [browser extension](../webextension) and the Slack app, which send the
  current page or message to the inbox.

On Android, the round button in the middle of the footer adds things in one
movement. Press it and four circles fan out above it. Slide toward one until it
is highlighted, then let go. The direction is what counts, so a short flick is
enough. Slide back to the button to cancel. You can also tap the button and then
tap a circle. **Record voice**, **Take picture** and **Upload file or
screenshot** start straight away, without another tap. Choose what each circle
adds in **Settings → Mobile preferences**. The four choices are shared between
your phones by database sync. **New**, beside it, still opens the form.

**View in calendar** previews the new items on the day or week before they
are saved. A new task goes on the Inbox list unless it is given a date.

### Quick-add keywords

Words in the title are recognised as you type and highlighted. They are
removed from the title when the task is saved.

| Type | Sets |
| --- | --- |
| `p1`, `!1`, `p2`, `!2`, `p3`, `!3` | Priority 1, 2 or 3 (P1 is the most urgent) |
| `@label` | A label |
| `#Project` | A project, by its name (case doesn't matter) |
| `~30m` | An estimate in minutes |
| `today`, `tomorrow`, `next week`, `monday`, `next fri`, `in 3 days`, `in 2 weeks` | The due date |
| `2027-10-08`, `8 oct`, `oct 8`, `10/8/2027` | The due date. A date without a year is the next one to come |
| `{friday}` | Braces set the **deadline** instead of the due date |

- **Tab** inside a highlight applies just that one.
- **Clicking** a highlight keeps its words as ordinary title text.
- **Enter** saves the task and applies every remaining highlight.
- Words that aren't recognised stay in the title.

## Triage

**Triage** moves an inbox task to the Triaged list. By default a task needs
an estimate, a project and a priority first; triaging one without them lists
what is missing and leaves it in the inbox. Each requirement can be turned
off in Settings.

A task that is given a time block or a schedule counts as triaged.

## Task details

Clicking a task's title opens its details beside the list:

| Field | Notes |
| --- | --- |
| Title | Click to rename |
| Description | |
| Due Date | When it is planned: a day, or a day and a time. Moving the start keeps the task's length |
| Deadline | When it must be finished: a date, optionally with a time. Without a time the whole day counts |
| Estimate | Minutes. `0` means no estimate, and such a task is placed with the **Default duration** from Settings > Tasks (30 minutes unless changed) |
| Priority | P3, P2 or P1, shown in that order. P1 is the most urgent and red, P2 yellow, P3 gray |
| Projects, Labels | Shared with events. Labels can be created from the picker |
| Location | A saved place |
| Repeat | The [repeat controls](./calendar.md#repeating). A task repeats from its due date, or from today |

A task in a time block shows its schedule grayed out: the block decides it.

Actions on a task:

| Action | Effect |
| --- | --- |
| **Complete** / **Uncomplete** | Marks it done |
| **Ignore Task** / **Unignore Task** | Done without doing it. Google sees it as completed; Zenosyne tells the two apart |
| **Delete Task** | Removes it from Google, after asking |
| **Move to inbox** | Back to the Inbox list, undated |
| **Move to backlog** | Parks it in a horizon |
| **Schedule Day** | **Today**, **Tomorrow**, **next Monday**, or a day from the month picker |

### Backlog horizons

The backlog is a planning horizon, not a due date. Parking a task doesn't
change its due date or deadline.

- Next week or two
- Next month
- Next quarter
- Next year
- Someday
- Never

## Scheduling

A task can be:

- **Planned for a day**, as an all-day item. It shows in Today on that day.
- **Given a time**, by dragging it onto the calendar grid or setting its due
  time. It becomes a timed event as long as its estimate.
- **Put in a time block**, by dragging it onto the block or adding it from the
  block's panel. See [Time blocks](./time-blocks.md).

Tasks can be dragged from any list onto the calendar, between blocks and
days, and in the week view's task board. While a task is dragged, a preview
shows where it would land.

The [daily plan and refresh routines](./routines.md) walk through choosing,
sizing and scheduling the day's tasks.

## Settings

Under Settings → Tasks:

- Which Google Tasks lists hold new tasks (the Inbox), triaged tasks and
  backlog tasks. They default to lists named Inbox, Triaged and Backlog.
- Which fields a task needs before it can leave the Inbox.

## Android

The phone's **Tasks** tab has the same Unfinished, Inbox, Today and Backlog
lists as tabs beside its title, following the same rules. The info icon after
the tabs explains what belongs in the list on show. A task's sheet saves each
field as it changes.
