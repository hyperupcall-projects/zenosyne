# Numbers, goals and rules

Many parts of Zenosyne record numbers: the Food and Fitness Trackers, screen time,
sleep, work sessions, habits. Each of them is a **metric**, and every metric can be
used in the same three places:

- An [objective](#objectives), such as "be under 200 lb" or "no more than 30
  minutes of Instagram a week".
- A [habit](#habits), whose days are then marked by it.
- A [dashboard](./dashboards.md), as a chart or a number.

A number is kept in one place only. Protein comes from the food diary each time
it is asked for, so correcting a meal corrects every goal and chart that uses
it.

## What there is

| Group | Metrics |
| --- | --- |
| Body | Weight, body fat, waist, resting heart rate, blood pressure, mood, exercise, energy burned |
| Food | Energy, protein, carbs, fat and every other nutrient the diary knows; water; fasting |
| Fitness | Distance, time active, workouts, workout energy and ascent, of all workouts or of one activity; steps; active minutes |
| Sleep | Time asleep |
| Work | Tracked work, distractions |
| Screen time | Total, unlocks, app opens, short videos, focus sessions, blocked opens, and the time in and opens of each app, website and group |
| Habits | Each habit's completions, and the number it records if it records one |
| Your own | Whatever you make up |

Search finds one by its name when you choose what to measure.

### Writing a number down

The Body numbers other than exercise and energy burned, and the ones you make
up, are written down by hand: with **+** on a dashboard widget, or, on the
desktop, with **Check in** on an objective or in the weekly review. A widget
lets you choose the unit each time, and an objective uses its rule's. A weight in
pounds is kept in kilograms and shown in pounds, so both can be mixed. Weight is
the same weight the Food Tracker shows.

**Make up your own…**, under the list, adds a metric with a name and a unit. It
is either read at a moment (blood sugar) or adds up over the day (pages read).

## Days and weeks

- A day runs from midnight to midnight. **Settings → Preferences → End of day**
  is for the timeline and its blocks, and changes no number.
- A week is always seven days. An objective's weeks are counted from the day it
  starts. Without a start date, and on dashboards, a week runs from Monday to
  Sunday. The calendar's **First day of the week** changes neither.
- A day with nothing recorded is unknown. It counts neither for nor against a
  rule, and is a gap in a chart, not a zero. Days before a source recorded
  anything are unknown as well.
- Today is left out of a daily average until it is over.

## Rules

A rule holds a metric against a number:

| Rule | Example |
| --- | --- |
| **Under**, **At most** | Weight under 200 lb |
| **At least**, **Over** | At least 8 h of sleep |
| **Between** | Heart rate between 50 and 60 |
| **Close to** | 150 g of protein, give or take 15 |

It is held against one **day**, **week**, **month**, or the **last 7 days** at
each day. An amount is added up over that time or averaged by day; a reading
is its latest value, average, lowest or highest.

What the rule has to do before it counts as reached:

| | |
| --- | --- |
| **As soon as it holds** | For a reading to arrive at, like a weight |
| **Most of the time** | So many of the last days, weeks or months, such as 5 of 7 |
| **Several in a row** | A streak of them |

A period still going on is not judged early. Under a limit so far is neither
kept nor broken until the period ends, and over it is broken at once.

## Objectives

Choose **Tracked number** as an [objective](./life-goals-projects.md#measures)'s
measure, then the metric and the rule. Progress is worked out from what is
recorded:

- A reading moves from where it started to the target. The start is the first
  value since the objective began, unless you enter one.
- An amount counts how many of the needed days, weeks or months kept the rule.

The page shows the rule, the last periods as marks, and the current value. An
objective that reached its rule offers **Mark as done**; it does not close by
itself.

Food's daily targets and screen time's limits stay where they are set. An
objective or a habit beside them has a rule of its own.

## Habits

Turn on **Mark it by a number** in the [habit's form](./habits.md#the-habit-form).
A day is then marked done (or, for a habit to avoid, avoided) when the rule
holds, and not done when it does not.

- A day you mark yourself stays as you marked it.
- A day without the number stays open.
- Days before you turned it on are left alone, unless you choose **Also mark
  the days before today**.
- The marks are worked out when shown and never saved, so turning it off takes
  them all away again.

## Syncing

Readings, the metrics you made up and the rules of habits are in the
[database](./database-schema.md#measurements) and sync like everything else. So
does [screen time](./database-schema.md#screen-time), one set of days per
phone; a metric adds the phones up.
