# Clock

The clock holds a stopwatch, countdown timers, alarms and world clocks. In
the side panel it opens from its icon between **More** and **Life**. In the
dock it has a button of its own, under the one that opens the side panel.

## The popup

Down the left is a rail of the four tools: **Stopwatch**, **Timer**,
**Alarm** and **World clock**. Beside it is a dial exactly as tall as the
rail, showing the chosen tool at a glance. A dot on a tool's button means
something is going on in it.

The tool itself is below both, across the popup's whole width.

### Stopwatch

The dial shows the reading, with only as many places as it needs: `07.3`
under a minute, `4:07.3` under ten, `14:07.3` under an hour, then
`1:14:07.3`. Its ring fills through each minute.

**Start**, **Stop** and **Resume** run it. **Lap** ends a lap while it
runs, and **Reset** clears it while it is stopped. The laps are listed
newest first, each with its own length and the total; the fastest is green
and the slowest red.

### Timer

The dial shows what is left of the timer it follows: the one most recently
started, or one you click. Any number of timers can run at once.

Each timer shows what is left, its label and when it ends, and has **Lap**
(marks how much has gone so far, shown as chips under it), **+1m**,
pause/resume and remove. A timer that runs out rings the way a new alarm
does (the `alarm.*` settings) and stays at `0:00` until it is stopped, or
given **+1m** to go again.

To start one, pick a preset (1, 3, 5, 10 or 25 minutes, or an hour), or set
the hours, minutes and seconds on the dial (press a number to choose which
the dial sets, or use the arrows), add a label if you like, and press
**Start**.

### Alarm

These are the calendar's own alarms, the purple needles in the day view.
The dial shows the day as a ring, with each alarm on it and how long until
the next.

Alarms are listed like timers. In the side panel, clicking one opens its
editor (sound, notification and flash); **×** deletes it.

To set one, pick Day or Night and the time on the dial, add a label, and
press **Set**: it goes off today if that time is still to come, otherwise
tomorrow. **+10m**, **+30m** and **+1h** set one that far from now.
**Pick on timeline** (side panel only) puts the popup away and lets you click
a time on the day view, as **Actions → Set alarm** used to.

Sleep alarms are separate: see [Sleep alarms](./sleep-alarms.md).

### World clock

Each city shows its time, its day and how far ahead or behind it is, and a
band lined up with your day: bright through its working hours (9 to 5),
dim while it is awake, dark at night, with a red tick at now. Click a city to
show it on the dial, a 24-hour ring of its own day with its time windows
around it and a red mark at now. Click **Local** to see every city's windows
moved into your own day on one dial.

The button beside a city's time (side panel only) shows its hours beside the
day view's own, in teal, with its time windows as a strip down the edge of
the hour labels.

#### Time windows

A time window is a stretch of a city's day worth remembering, such as a
service's peak hours. It has a label, a start and end in the city's own time
(it may run over midnight), an optional description, a colour, and whether it
runs every day or only Monday to Friday there. While you edit one, the form
says what those hours are in your own time.

A window in progress tints its city's line and shows in the dock's condensed
view with how long it has left.

## In the dock

- **Hover** the clock button to show the condensed view beside the strip: a
  line for each thing going on (the stopwatch, each timer, the next two
  alarms, and time windows in progress), with a button to lap, pause or
  resume. Clicking a line opens the popup on that tool.
- **Pin** it (the pin in its top-right corner) to keep it up when the pointer
  leaves.
- **Click** the button for the full popup. Its **shrink** button goes back to
  the condensed view, **pin** pins that, and **×** closes it.
- The button is lit while the popup or condensed view is up, and has a purple
  dot while anything is going on.
- Opening the side panel from the dock takes the condensed view away with the
  dock. When you go back to the dock, a pinned condensed view comes back.
- Something ringing brings the condensed view up by itself, with a way to
  stop it.

## Where it is kept

The stopwatch, timers, world clocks and whether the condensed view is pinned
are kept on this device only, in the `clock` document (see
[Data model](./data-model.md#clock)). Alarms are shared between devices as
before. The side panel and the dock both run the clock, and see each other's
changes within a couple of seconds; whichever notices a finished timer or a
due alarm first rings it, once.
