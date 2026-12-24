# Time blocks and focus

A **time block** is a stretch of time set aside for a kind of work: deep work,
email, chores. It looks like an event on the calendar, but it holds tasks and
habits, and it has a focus mode for doing them. Time blocks are timed events
on the Zenosyne calendar; see [Time blocks](./data-model.md#time-blocks) in
the data model.

## Creating a block

Draw a range on the calendar and choose **Time Block**, or add one from the
**+** button (see [Creating](./calendar.md#creating)). A block has the same
fields as an event, including a repeat, projects, labels, a location and
notes.

## Planning a block

On the desktop calendar a block has two buttons on its right: **Plan** and
**Focus**. Clicking elsewhere on the block opens its details as for any
event.

**Plan** opens the block's clock rail beside the desktop calendar. On Android,
tap the block to open the same planner. All work streams share the block's
start and end. Click a stream's name to rename it, and use its **⋯** menu to
add or remove a stream. A block can have up to four.

Select a free gap to search for tasks or habits or create a task there. Select
a planned item to change its start, length, or end using the usual date and
time controls. On desktop, both panels open below the timeline. **Save** beside
**Close** applies the timing changes and keeps the item editor open.
**Move earlier** and **Move later** reorder the item within its stream.
Increasing its length moves the following items directly after it. You can
also drag items along the rail or between streams, and use the edge handles
to resize them. On Android, hold an item to lift it and show its handles.
Items can run past the block end. Use **Attach note** at the top of the planner
to search existing notes.

Tasks can also be dragged onto a block from any task list, or from elsewhere
on the calendar grid. A task let go over a block goes into it rather than
moving; resizing over a block only changes the time. Only open tasks and
habits can go in: ordinary events, other blocks, nights of sleep and finished
items are moved in time instead.

The planner controls a task's schedule while it's in a block. To schedule
it separately, first take it out of the block.

### Repeating blocks

An item in a repeating block is one of two kinds:

| Kind | Meaning |
| --- | --- |
| One-off | In this occurrence of the block only |
| Repeating with the block | Comes back every time the block does, on the block's days and at its place in the block |

When the block repeats, **Link task frequency with time block** chooses which
kind new items are: "Tasks added here come back every time the block does" or
"Tasks added here are for this day only". The choice is remembered.

On a task already in a block:

- **Repeat from this day** makes a one-off repeat with the block from this
  occurrence on.
- **Stop from this day** (under "↻ Repeats with this block") deletes this
  occurrence and the later ones. Earlier ones stay as they were.

A habit that also repeats on its own is asked about first, so that it isn't
on the calendar twice: repeating with the block ends its own repeat from that
day.

Adding something that already repeats asks which of its occurrences go in:

| Adding | Asks |
| --- | --- |
| A repeating task or habit, dragged onto a block on the grid | **This**, **This and following**, or **All**. The occurrences taken in are replaced by the item in the block |
| A recurring task or habit, from the block's panel | **Just this day**, or move it and delete its later occurrences |

**Cancel** leaves the item where it was. A task that doesn't repeat goes in
without asking.

Moving a repeating block, or a whole series of one, moves the tasks
repeating with it. Zenosyne keeps them in step with the block on Google,
including when the block series is split, ended or deleted. Occurrences in
the past and completed ones are never rewritten.

### Deleting a block

Deleting a block that has planned tasks offers to delete the tasks too.
Otherwise the tasks stay, taken out of the block.

## Focus mode

**Focus** turns the block into a page for doing the work. It replaces the day
timeline (or covers the planning view), and Escape leaves it.

The page has a status bar along the top and the block's timeline under it.

The status bar has:

- **Pomodoro**: an app-wide work/break clock that runs with your work.
  Starting any task starts a work interval and stopping it pauses the clock.
  Breaks come round by themselves; **Skip break** ends one early. Click the
  clock for the work length and **Restart work interval**. Work and break
  lengths are 25 and 5 minutes by default. After a break the clock picks the
  task you were working on back up, unless it was finished meanwhile. Work
  resumed long after it stopped begins a fresh interval.
- **Distracted** (the target): see below. It shows the time lost so far.
- **Brain dump**: the day's page, for getting things out of your head without
  leaving the block.

The timeline is fitted to the window and has two lanes against the clock:

- **Plan**: the block's tasks in order, each with a checkbox, its planned
  time against the time actually worked, and **Start** / **Stop**. A card
  fills as its estimate is used up and turns amber when over. The current
  task stands out. Time the plan leaves free is outlined, with **Add task**.
- **Actual**: the work sessions recorded, the Pomodoro's coming work and
  break, and the distractions. Clicking a session edits its exact start and
  end, or removes it. A blank end keeps it running.

The block's end is a heavy line with the time past it hatched. Events that
follow the block are shown past the end, so they aren't forgotten; with none
soon the page says what comes next, or that nothing does. Click the **Ends**
marker on the end line to extend the block by 15 or 30 minutes, an hour, or
until the next event. An extension can't run into the event that follows.

Work is recorded as [work sessions](./data-model.md#work-sessions-distractions-and-pomodoro)
under the task's ID, so a task's history follows it between lists and days.
The [daily reflection](./routines.md#daily-reflection) totals focus time by
project and by task.

### Distractions

**Distracted** asks what distracted you, if any habits are marked as
distraction habits (Settings → Distraction habits), and then how long it
lasted: 1, 5, 10, 15 or 30 minutes. One press records it against the block.
A distraction habit also gets a slip recorded in its own record for the day.
**Something else** records the time only.

Each distraction is marked in the Actual lane at the time it was recorded.
Click a mark to see it or **Remove** it.

## Brain dump

**More → Brain dump** keeps one page for every day. **Add today** starts
today's page, which saves as you type. **Search every page…** finds text on
any page, ignoring case. Brain dumps are kept in the database and never sent
to Google.

## Android

A new block can repeat, and be given projects and labels, from the **+** sheet.
Tapping a time block on the phone opens the clock rail. Tasks can be added
to a block and repeat with it the same way. **Focus** in
the block's sheet opens the same focus mode, with the Pomodoro, distraction
recording and extending the block. The brain dump is under More.
