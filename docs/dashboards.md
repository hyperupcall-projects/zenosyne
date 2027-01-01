# Dashboards

**Boards** in the [quick menu](./tasks.md#the-quick-menu) of both apps shows the
[numbers Zenosyne records](./metrics.md) as charts, side by side, on as many
dashboards as you like.

## Starting

With no dashboard yet, the page offers some to start from, made of ordinary
widgets that can all be changed afterwards: **Overview**, **Body**,
**Nutrition**, **Screen time**, **Habits**, **Work and sleep**, or **Blank**.
Later, the name at the top opens the list of dashboards, with **New
dashboard…** and arrows to reorder it.

## Looking at one

- The row under the name sets the time shown: the last 7, 30 or 90 days, 6 or
  12 months, this month, this year, or all of it. The arrows go back a whole
  range at a time and forth again, and **Latest** returns to now. A widget can
  keep a time of its own, which it then says beside its title.
- Point at a chart (tap it on the phone) for the values of a day.
- **⋯** on a widget has **Show as a table**, which lists every value in the
  chart.
- **+** on a widget whose number is written down by hand records a new one.

## Widgets

| Kind | Shows |
| --- | --- |
| **Number** | One value, how it changed from the period before, and a small line. The change is green when it is in the direction you want and stays quiet otherwise |
| **Line** | Readings over time. A 7-day average can be drawn over them |
| **Bars** | An amount each day, week or month |
| **Heatmap** | A square per day, darker for more |
| **Goal** | A [rule](./metrics.md#rules): how often it was kept, the streak, and a mark for each period |
| **Note** | A few words, in Markdown |

A line, bars or a heatmap can also have a target, drawn as a line or, with two
ends, a band. Up to four metrics in the same kind of unit fit in one chart. One
in another kind of unit needs a chart of its own, as a chart has one scale.

**Add a widget** first asks what to show it as, then which number. The preview
beside the settings is the widget itself, with your data.

## Arranging

**Edit layout** turns on editing, and **Done** ends it. While editing:

- Drag a widget to move it. On the phone, hold it first; near the top or bottom
  edge the page scrolls along.
- The buttons on each widget move it, make it narrower, wider, shorter or
  taller, change it and remove it, so nothing needs dragging.
- Widgets follow one another in rows, and one that no longer fits starts the
  next row. A wide window has four columns and a phone fewer; a widget wider
  than that takes the whole row.

Every change is saved at once. **Undo** takes back changes one after another,
including a removed widget, until Zenosyne is closed or a change arrives from
another device.

**⋯** at the top also renames, duplicates and deletes the dashboard. A widget's
menu duplicates it or moves it to another dashboard. Deleting a dashboard
deletes no number.

## Syncing

Dashboards are in [tables of their own](./database-schema.md#dashboards), a row
per dashboard and per widget, so two devices can arrange different widgets of
the same dashboard and both changes stay.
