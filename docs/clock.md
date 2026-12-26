# Time

Time holds a stopwatch, countdown timers, alarms and world clocks. In the
side panel it opens from its icon between **More** and **Life**. On a narrow
navbar it appears at the top of **More**. In the dock it has a button of its own,
under the one that opens the side panel. On Android it opens from the
[quick menu](./tasks.md#the-quick-menu): see [On the phone](#on-the-phone).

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

Each timer shows what is left, its label and when it ends, and has **+1m**,
pause/resume and remove. The timer shown on the dial is highlighted. A timer
that runs out rings the way a new alarm does (the `alarm.*` settings) and
stays at `0:00` until it is stopped, or
given **+1m** to go again.

To start one, pick a **Quick add** preset in Timer or Stopwatch (1, 3, 5, 10 or
25 minutes, or an hour). To set a custom duration, use the Timer dial, add a
label if you like, and press **Start**. Press a number on the dial to choose
the unit or use the arrows to adjust it.

### Alarm

These are the calendar's own alarms, the purple needles in the day view.
The dial shows the day as a ring, with each alarm on it and how long until
the next. The sun marks 7 AM to 7 PM and the moon marks the other half.

Alarms are listed like timers, with the alarm shown on the dial highlighted.
In the side panel, clicking one opens its settings over the clock popup.
**×** deletes the alarm.

To set one, pick Day or Night and the time on the dial, add a label, and
press **Set**: it goes off today if that time is still to come, otherwise
tomorrow. The **Quick add** row above Day and Night has **+10m**, **+30m**
and **+1h** to set an alarm that far from now. **Pick on timeline** (side
panel only) puts the popup away and lets you click a time on the day view.

Sleep alarms are separate: see [Sleep alarms](./sleep-alarms.md).

### World clock

Each city shows its time, its day and how far ahead or behind it is, and a
band lined up with your day: bright through its working hours (9 to 5),
dim while it is awake, dark at night, with a red tick at now. Click a city to
show its time on the 24-hour dial. The sun marks 7 AM to 7 PM and the moon
marks the other half. The city dropdown puts each city's offset from your
local time before its name and sorts from the furthest behind to the furthest
ahead.

The button beside a city's time (side panel only) shows its hours beside the
day view's own, in teal.

Stretches of a day worth remembering, such as a service's peak hours or a
library's opening hours, are [timetables](./calendar.md#timetables). The
clock's old time regions were moved into timetables once, in their city's
time zone.

## In the dock

- **Hover** the clock button to preview the condensed view beside the strip.
  It shows timers and the next two alarms. Alarms
  show the time remaining and when they go off, such as `55m until 2:13a`.
  The stopwatch sits at the bottom with its completed laps, newest first.
  Use the inline controls to lap, pause or resume. Clicking a tool's line
  opens it in the full view.
- **Click** the clock button to pin the clock, and click it again to unpin it.
  The button stays lit while pinned and shows a purple dot while anything is
  going on.
- Use the **expand** arrows to open the full view and the **shrink** arrows
  to return to the condensed view. **×** closes the full view. While pinned,
  the condensed view is shown when the full view closes.
- Opening the side panel from the dock takes the condensed view away with the
  dock. When you go back to the dock, a pinned condensed view comes back.
- Something ringing brings the condensed view up by itself, with a way to
  stop it.

## On the phone

**Timer** in the quick menu at the bottom right opens the clock as a panel joined
to the bottom of the screen, with the same four tools. **×**, a tap above it, or
Back closes it. If you take **Timer** out of the quick menus, **More** has a
**Clock** tile instead.

The navbar has a clock icon only while something is running:

- a timer that is counting down, or has run out and not been stopped yet
- the stopwatch, while it counts
- an alarm in the hour before it goes off

The icon opens a short list of just those. A timer or the stopwatch can be paused
and resumed from there, and a timer that has run out can be stopped. Tap a line
to open the whole clock on it. Something paused no longer counts as running, so
once the list is closed the icon goes, and the quick menu leads back to it.

## Where it is kept

The stopwatch, timers, world clocks and whether the dock clock is pinned
are kept on this device only, in the `clock` document (see
[Data model](./data-model.md#clock)). Alarms are shared between devices as
before. The side panel and the dock both run the clock, and see each other's
changes within a couple of seconds; whichever notices a finished timer or a
due alarm first rings it, once.
