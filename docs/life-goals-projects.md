# Life areas, goals, objectives and projects

The **Life** screen connects day-to-day work with what you want from life. It
is reached from the Life icon in the top bar. Android shows the same three
pages to read: each area with its summary and goals, plus the unassigned
projects and habits in Other; the timeline; and the weekly review. Editing
takes place on the desktop.
How these are stored is described in
[the data model](./data-model.md#life-areas-goals-objectives-and-projects).

```mermaid
flowchart TB
    Area[Life area<br/>with a vision] --> Goal
    Goal --> Objective
    Objective --> Habit
    Objective --> Project
    Area --> Project
    Project --> Task[Tasks and events]
```

| Item | What it is |
| --- | --- |
| **Life area** | A part of your life, such as Health or Work, with a written vision |
| **Goal** | Something you aspire to, which can be reached in more than one way. It has no measure or deadline of its own: those are its objectives' |
| **Objective** | How a goal will be reached: specific, measurable and time-bound, like a SMART goal or a key result |
| **Project** | A body of work that tasks and events are filed under |

## Pages

The Life screen has three pages: **Areas**, **Timeline** and **Review**. A
red dot marks Timeline while an objective is overdue, and Review on the last day
of the week until that week's review is finished.

On the desktop, opening an area shows its page in place of the list of areas,
under the same tabs. Choose **‹ Back**, or **Areas** again, to return to the
list. A goal, objective, project or habit opens in the side panel; with no room
for one, it takes the page's place until it is closed.

### Areas

Each area is a card. Type a name and choose **Add area** to add one; blank
and repeated names are refused. Drag cards to reorder them.

**Other** is generated automatically from projects and habits without an
assigned area, and is only shown while there are any. Its summary explains
how it works and is read-only. It has no vision. New projects and habits
appear there until assigned, and removing an area sends its projects and
habits to Other and removes its goals and objectives.

**Personal** is a built-in area. You can rename and recolor it. Existing
projects and habits assigned to Personal keep their assignments.

A regular area's page has:

- **Vision**: a picture of this part of your life a few years from now, in
  Markdown. It is folded to one line until you choose **Read**. Choose
  **Write** or **Edit** to write it.
- **Goals**, each a card listing its **objectives** with their progress, pace
  and due date. Choose **+** on a card to add an objective to it. An objective
  that is not measured has a circle that marks it done.
- **Projects** and **Habits** in the area, while it has no goals. With goals,
  they are listed on the goals' cards, each under the objectives it carries out.
  Those that carry out no objective in the area come last on their goal's card,
  in line with its objectives. Choose **+ Project** there to add a project to
  the goal.

**Remove life area** is in the **⋯** menu.

The name is edited in place, and the kind chip in the top-right corner opens
the area's color.

### Timeline

Active objectives laid out by due date: **Overdue**, **This week**, **This
month**, **Next three months**, **Later**, and **No due date**.

### Review

A weekly review: "Take ten minutes: check in on what you are working towards,
pick next week's focus, and write down what you learned." It lists the
objectives to check in on, a reflection to write, and **Finish review**.
**Earlier reviews** lists past weeks.

The [weekly and monthly routines](./routines.md) also plan and review
objectives for the period.

## Goals

Add a goal from an area's page. A goal has a name, a description, **Why it
matters**, and a status:

| Status | Meaning |
| --- | --- |
| Active | Being worked towards (the default) |
| Paused | Set aside for now |
| Done | Achieved |
| Dropped | No longer wanted |

The status is chosen at the bottom of the goal's page, beside **Remove goal**.
A goal's objectives must be moved to another goal or removed before the goal
can be removed.

## Objectives

Objectives are added from a goal's page or its card, and belong to a goal in the same area. An
objective can move to another goal in its area.

A new objective is one of two kinds:

- **Unstructured**: in your own words. You say when it is reached.
- **Structured**: a [measurement](./metrics.md#measurements) and a
  [rule](./metrics.md#rules) for it, such as weight under 200 lb. Both have to be
  chosen before it can be added. Without a name of its own it is called by them.

It can be changed to the other kind on its page.

| Field | Notes |
| --- | --- |
| Details | What, how much, by when |
| Goal | The goal it serves |
| Status | As for goals. Only active objectives can be in focus |
| **Focus this week** | Pins it to the week's focus |
| Dates | When it starts and is due. The due date can be the end of this week, month, quarter or year, or any date |
| Kind | Unstructured or structured |
| Progress | For an unstructured one: see below |
| Measurement, Is, Milestones, Over, Reached, Started at | For a structured one: see [Measurements](./metrics.md#objectives) |
| **Carried out by** | Its habits, each with its last seven days and strength, and its projects, each with its open tasks. Choose a day to record the habit |

**Remove objective** is in the **⋯** menu at the top of its page.

### Progress

| Unstructured | Progress |
| --- | --- |
| Done / not done | None: choose **Mark as done** |
| Checklist | The share of its steps ticked off |
| Habits | The average strength of the linked habits |
| Number | Only on objectives from before there were measurements: the latest check-in, between a start value and a target. **Make it a measurement** keeps what was checked in as a measurement of its own |

A structured objective's progress is worked out from its measurement. **Check
in** is only there for one you write down yourself, such as weight.

### Pace

An objective with dates compares its progress with the share of its time
frame gone by. More than 10 points behind is **Behind**; past its due date is
**Overdue**. The mark on an objective's progress bar is the share of time gone
by, so a bar that stops short of it is behind.

## Projects

A project has a name, a **Summary**, a color, a life area and a **Directory**
where its files are kept. A `/` in the name nests it: `School/Calculus` sits under
`School`.

A project's page starts with its summary, then its **Related objectives**.
Choose **Link an objective…** to link one from any area that is not done or
dropped, or **×** to unlink it. Its **Open tasks** are listed under
**Details**.
Removing a project takes it off the tasks filed under it.

Tasks and events are given projects in their details, or with `#Project` when
a task is typed (see [Quick-add keywords](./tasks.md#quick-add-keywords)). The
calendar can be [filtered](./calendar.md#filtering) by project.

## Habits

A [habit](./habits.md) belongs to a life area and can carry out an objective.
Linking it to an objective moves it into that objective's area. An area's
page shows each habit's last seven days and lets you move it to another
area. Choose **Other (unassigned)** to clear the area assignment. Moving a
habit to a different area also unlinks it from objectives in its previous area.
