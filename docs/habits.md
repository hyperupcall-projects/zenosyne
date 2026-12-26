# Habits

A habit is something you want to do regularly, or to avoid, with a
day-by-day record. Habits are modelled on
[Loop Habit Tracker](https://github.com/isoron/uhabits), and scores and streaks
are worked out the same way Loop works them out. A habit doesn't need to be on
the calendar, but any number of calendar events can count towards it. See
[Habits](./data-model.md#habits) in the data model for how they are stored.

Habits are in the [quick menu](./tasks.md#the-quick-menu) on both the desktop and
Android.

## Home, Statistics and Settings

The menu at the bottom switches pages. **+** adds a habit.

- **Home** shows the selected day. Use the week strip or open the calendar
  picker to change it. Calendar-linked habits are arranged from morning through
  night, with a little more room between hours that are farther apart. Habits
  without a time appear under **Anytime**. Tap a day's mark to record it or
  tap the habit's name to open its charts and event settings.
- **Statistics** groups habits by their [Life Areas](./life-goals-projects.md).
  It shows each habit's score and seven days of marks. Filter to one area or
  use **All life areas**. **Export as CSV** exports the visible habits.
- **Settings** controls whether archived habits appear and whether completed
  habits are hidden on Home. **Export all as CSV** includes archived habits.
  Exports are ZIP archives of CSV records. Android opens the system file picker
  so you can choose where to save the archive.

## Kinds of habit

| Kind | Meaning |
| --- | --- |
| A habit to do | "Tick it off when you do it." |
| A habit to avoid | "Something to avoid. Every day you don't do it counts as a success." It counts from the day it was created |

## Recording a day

Clicking a day's mark opens a popup for that day. Nothing changes until you
save it.

For a habit to do, the answers are **Did it**, **Didn't**, **Not sure**, and
**Skipped** when skip days are on. A habit done more than once a day records
how many times.

For a habit to avoid, the day is answered by its log: each **slip** and each
**resisted urge**, with the time it happened and, optionally, an amount and a
note. Resisted urges are kept but don't change the score.

A value recorded on a habit to do means it was done, unless you change it
back.

## The habit's page

The page opens in the floating window on the desktop. It shows:

| Card | Shows |
| --- | --- |
| Overview | The score now, its change over the last month and year, and the total |
| Score | The score over time, by day, week, month, quarter or year |
| History | How often it was done, per period |
| Calendar | A square per day, a column per week |
| Best streaks | The longest runs |
| Frequency | A dot per weekday per month, sized by how often it was done on that weekday |
| Value | For a habit tracking a value, the numbers recorded, added up over the target's period, with the target as a line across them |
| Calendar events | The events counting towards the habit |

## The habit form

| Field | Notes |
| --- | --- |
| Name | |
| Type | To do, or to avoid |
| Question | Asked when recording, such as "Did you meditate today?" |
| Frequency | **Every day**, N **times per day**, **Every** N **days**, N **times per week**, N **times per month**, N **times in** M **days**, or **On these days** of the week |
| Color, Icons | Symbols or faces |
| **Enable skip days** | Offers **Skipped** for a day |
| **Show question mark for missing data** | Days with nothing recorded show `?` rather than ✗ |
| **Track a value** | Record a number each day with a **Unit** and an optional **Target** **Per day**, **Per week** or **Per month**. For a habit to do, the target is what you aim to reach; for a habit to avoid, it is the most you aim to stay under. The number never changes the score |
| **Mark it by a number** | Marks each day by a [number Zenosyne records](./metrics.md#habits), such as at least 150 g of protein. A day you mark yourself stays as you marked it |
| Notes | |

A habit can be **archived** to hide it while keeping its record, or
**deleted**, which removes its whole record. Deleting can also delete its
events from Google Calendar.

## On the calendar

A habit's calendar events are repeating events on the Zenosyne calendar.
On the habit's page:

- **Add event** creates a new one.
- **Connect an existing event…** links one of the Zenosyne calendar's
  repeating events. **Disconnect** unlinks it.
- **Show on calendar** opens it on the calendar.

You can also create a habit event from the calendar by drawing a range and
choosing **Habit** (see [Creating](./calendar.md#creating)).

Ticking a habit event's checkbox on the calendar records one repetition for
the day; unticking takes it away. A habit event's details also have a
**Record habit** button. Saving a habit event for the current occurrence only
can make it count towards a different habit.

Renaming a habit renames its events.

Habits can be planned in [time blocks](./time-blocks.md), where they can
repeat with the block. A habit planned in a block counts once, and ignoring it
removes the repetition.

## Distraction habits

Habits to avoid can be marked as **distraction habits** in Settings → Habits. Focus
mode's **Distracted** offers them, and records a slip on the one you
choose (see [Distractions](./time-blocks.md#distractions)).

## Objectives

A habit can carry out an [objective](./life-goals-projects.md#objectives). An
objective measured by its habits is as far along as their average strength.
An unassigned habit appears in **Other**. Set its area on the Life page or
link it to an objective to move it into that objective's area.

## Android

The **+** sheet's **Habit** tab adds a habit event. Under **Organization**, pick
its projects and the habit it counts towards. **Match the title** uses the habit
with that name, or creates it.

Home uses the same swipeable week strip and calendar picker as Food and Fitness.
Each habit's charts scroll sideways, starting at the newest.
