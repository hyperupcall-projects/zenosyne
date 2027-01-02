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

Under a task's title is what it carries: its day, time, deadline, estimate,
projects and labels. The ring on its left finishes it, and is colored by its
priority. Unfinished tasks are grouped by how late they are (Yesterday, This
week, Last week, Older), and **Move all to today** takes a whole group. The
tasks finished today are folded away at the end of each list.

### Finding and adding

The field at the top of a list does both. Typing narrows the list to the tasks
whose title or description holds the text (not the metadata stored beneath
it), and the line below says how many were found, or where a new task would
go. [Quick-add keywords](#quick-add-keywords) work here too.

- **Enter** adds the task when nothing was found. Otherwise it goes to the
  first task found, or on the phone puts the keyboard away.
- **Shift+Enter**, or **Add new**, adds it either way.

### Cards and sorting

The **⋯** on the right of the field holds the list's order: manual, by due
date, by priority, or by when tasks were created or last modified. Tasks
without the value sorted by go last. Each list keeps its own order.

In Unfinished and the Inbox it also has **Show as cards**, which deals the
tasks one at a time. The estimate, project and priority can be set on the card
itself, and an Inbox card can be triaged once the
[required details](#triage) are there. **Skip for now** puts a card at the
back. Typing in the field shows what it finds as a list, and clearing it
brings the cards back.

### Acting on tasks

Pointing at a task on the desktop shows its icons: today, another day, the
backlog, and **⋯** for **Edit details**, **Ignore** and **Delete**. A list
leaves out the place its tasks are already in.

To act on several tasks, pick them. The icons on the task picked last then
act on all of them, with their number in front, and **Edit details** sets one
field on every one.

| | Desktop | Phone |
| --- | --- | --- |
| Pick a task | **Ctrl**-click | Hold it |
| Pick more | **Ctrl**-click, or **Shift**-click for every task between | Tap each |
| Put them all back | **Escape** | **×** beside the icons |
| Finish or skip a card | Its buttons or keys | Swipe it right or left, or its buttons |

What was just done is said at the foot of the list, with **Undo**. Deleting
can't be undone, so it asks first, as does any change to several tasks that
Undo couldn't put back.

Keys in the desktop lists, for the card on top, the task the arrow keys are on,
or every picked task:

| Key | Effect |
| --- | --- |
| **↑**, **↓** | Move along the list. With **Shift**, pick the tasks passed |
| **Enter** | Open the task |
| **Ctrl+A** | Pick every task shown |
| **D** | Done |
| **T**, **M** | Move to today or tomorrow |
| **B** | Move to the backlog |
| **R**, **S** | Triage or skip the card |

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

### The quick menu

The bottom bar is in thirds, on the desktop and on Android, with a wide button in
each: **Logs**, the same switch between Tasks and the timeline as at the top left,
and **More**, which opens a menu of other pages.
[You can change all of them](#bottom-navigation). Where two thirds meet there is a round button. Press one and rungs of
circles fan out above it. Slide toward a circle until it is highlighted, then let
go. For the first rung the direction is what counts, so a short flick is enough;
slide further for the next ones. You can also tap or click the button and then a
circle.

To cancel, slide back to the button, or on past the circles until they dim and
**Cancel** shows. On the phone, touching the screen beside the fan with another
finger cancels too.

- The **left button** adds things from its first rung. **Record voice**, **Take
  picture** and **Upload file or screenshot** start straight away, without another
  tap. Its second rung opens [Habits](./habits.md), the
  [Food Tracker](./food-tracker.md), [Screen time](./screen-time.md) and the
  [Fitness Tracker](./fitness-tracker.md). The last three have pages only on the
  phone, so on the desktop their circles are dimmed and say so.
- The **right button** has the calendar's views above it: **Multi-day**, then
  **Month**, then **Agenda**. Beside them are **Timer** and [**Me**](./me.md) on
  the first rung, **Life** and **People** on the second, and [**Notes**](./notes.md),
  **Quick Note** and [**Boards**](./dashboards.md) on the third.

Each **wide button** can have a menu of its own. Hold the button, slide up from it,
or on the desktop right-click it. A shadow rises inside the button, and then the
page darkens and boxes open over the button. Slide to one and let go, or let go and
then tap one. Slide back to the button or past the boxes to pick nothing. A tap
still does what the button always does. The one in the middle starts with **Multi-day**, **Month**
and **Agenda**, from the bottom up. **Logs** starts with **Alarms**, **Brain dump**
and **Travel**, and **More** with **All apps**, **Other apps** and **Settings**. You
can [change them all](#bottom-navigation).

**View in calendar** previews the new items on the day or week before they
are saved, on the desktop and on the phone. They have a dashed outline and a
number, and what is on the calendar already is faded. On the phone, when several
events were found in a picture or text, it shows them all. **Back to edit**, or
the phone's Back, returns to the form as it was.

A new task goes on the Inbox list unless it is given a date, and it is P3 until
you choose another priority. That goes for the form and for a task typed into a
list's field. Tasks captured from elsewhere, such as the browser extension, still
have no priority until you triage them.

### Bottom Navigation

Change what the bottom bar does in **Settings → Navigation preferences**, on the
phone or the desktop. Both draw the bar with one of its menus open. Choose any of
the five buttons in the drawing to see everything you can change about it. Database
sync shares the choices between your devices.

- **The two round buttons.** Choose a circle to pick what it does, or a **+** to add
  a circle to a rung or another rung over the last. Each button can have up to three
  rungs of up to four circles. **Remove** in the popup takes a circle away.
- **The three wide buttons.** **When tapped** (**When clicked** on the desktop) under
  the drawing is what the button does: Logs, the timeline and tasks switch, Add, or
  anything a circle can do. Where a name does not fit, only the picture is shown. The
  boxes in the drawing are what holding the button opens. Choose a box to pick what it
  does, or the **+** on top to add one, up to six. **Remove** takes a box away. Without
  any, holding the button does nothing.

**How fast round buttons open** and **How fast wide buttons open** are each **Slow**,
**Normal** or **Fast**, for how long you hold a button before it opens. The round
ones start as Fast, which opens them as you press, and the wide ones as Normal.
Tapping a round button, or sliding from any of them, never waits.

Two of the choices, under **App**, open an app drawer over the page:

- **All apps** has every page and view of the app, by name.
- **Other apps** has only those that no wide button, circle or box opens. An app
  leaves it as soon as you give it a button, and comes back when you take that away.

Scroll through the drawer, or type in **Search apps** to narrow it down. Enter opens
the first one found. What only the other device has is left out.

They can open every page and view, **More**, **Settings** and **Logs**, switch
between the timeline and tasks, or add something: a **Task**, an **Event**, a time
**Block** or a **Habit**, or one of these by voice, picture, text or file. Several can do the same thing.
What only the phone or only the desktop has can be chosen on either, and does
nothing on the other. **Reset to default** puts back the menu in the drawing and the
wide buttons, and leaves how fast they open alone.

A page that no wide button, circle or box opens, and that is nowhere else, is
in **More** instead, such as Habits, Notes, People and Me. On the phone the clock
goes there too; the desktop always has it elsewhere. **Logs** moves there as well
when nothing in the bar opens it. Only a wide Logs button shows when something
is being saved or has failed, so without it you will not see that in the bar.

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
the tabs explains what belongs in the list on show. Tapping a task opens its
sheet, which saves each field as it changes.
