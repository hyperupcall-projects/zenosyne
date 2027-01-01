# Cardio

**Cardio** in the [quick menu](./tasks.md#the-quick-menu) of the Android app
records workouts outdoors with GPS, keeps the ones you enter, and counts steps. It is a port of
[FitoTrack](https://codeberg.org/jannis/FitoTrack) by Jannis Scheibe
(GPL-3.0-or-later) to Rust: its formulas and features are kept, and what it
records is stored and [synced](./database-schema.md#fitness) like everything
else in Zenosyne. The Dioxus desktop build has the same page without the
recording. The Iced desktop app has no page for it yet.

The page has three tabs, and a **+** between them that records or adds a workout.

## Today

Today opens on the current day. The week under the title shows another day: tap
one, swipe sideways for earlier weeks, or tap the calendar for any date up to
today. **Today** in the bar returns to the current day.

- **Steps**, logged distance and logged calories. The fill behind the step count
  shows progress toward the step goal, if there is one. Tap a total to see it by hour in the
  chart below. Steps are counted by hour; the distance and calories of a log are
  grouped by its start hour. Tap a bar for its value or an activity marker for
  its log.
- **See breakdown** shows the total in the chart, the goal if there is one, and
  how much each activity added to it. **Other steps** are those that no activity
  counted.
- **Log** shows each activity's start time, distance and calories.
- Every **workout before it**, by month.

## Adding a workout

**+** works as the [quick menu](./tasks.md#the-quick-menu) does: press it, slide to
a circle and let go. Which ones there are is [up to you](#the--button). At first the
nearest four are the activities you did lately. On the
phone one opens the recording screen; on a computer it opens the form to enter
it. Past them are the other ways to add one:

- **Detect** records and works out at the end what it was. It is only on the phone.
- **More activities** has about a hundred, from tennis and yoga to weight
  lifting and snow shoveling, with a search. What is not there either is
  **Other**: say what it was, and enter its energy. The same list is there wherever an
  activity is chosen. One you did is offered at
  once from then on.
- **Enter by hand** starts with a run. Both this and the longer list are about
  the day in view.
- **Import GPX files** brings in routes.

### The + button

**Settings → + button** draws the bubbles as they open. Tap one to choose what it
does or to **Remove** it, or a dashed **+** to add one: up to four on each of three
rungs. What you can choose is:

- **Recent**, the next activity you did lately that has no bubble of its own. There
  can be several.
- **Detect**, **More activities**, **Enter by hand** and **Import GPX files**.
- One activity that always stays in its place: one you did lately, one that is always
  offered, or [one of your own](#activities-and-intervals).

Choosing what another bubble does trades the two. **Reset to default** brings the
usual ones back. Database sync shares the choice between your devices. While a workout
is being recorded, the way back to it is there for the bubbles that would start another.

**Energy burned** is worked out from the activity, how long it took, the distance
and your weight. Type it to use what a machine or a watch said instead.

## Recording

**+** and an activity opens the recording screen: a map, how good GPS is, and
**Start**. Before starting you can change the activity, pick an
[interval set](#activities-and-intervals), and connect a
[heart rate sensor](#heart-rate).

While recording, elapsed time and the readouts sit above the map. The default
readouts are distance, elevation, speed and estimated energy. Tap speed to switch
between speed and pace. Tap another readout to change it, or choose your readouts
under **Settings → Recording**. A small icon on the map shows a good GPS fix;
weak or lost signals are shown in words. The recording is a service of its own,
so it goes on with the screen off, in
another app, and when Zenosyne is swiped away. Its notification has the time
and the distance, and pauses it. If the phone kills the app or runs out of
battery, the workout is picked up where it was left, or saved as it was.

- **Start** at once, once GPS is ready, or once you move, with a countdown if
  you like.
- **Pause** by hand or by itself while you stand still. Standing still for 20
  minutes finishes the workout. Both can be turned off.
- **Finish** asks first. Holding it does not.
- **Detect on its own** as the activity works out at the end what it was, from
  the speed, the climb and the steps.
- **On the lock screen** and **zoom with the volume keys** are under
  **Settings → Recording**.

Finishing a workout sends a leaf to the Life tree, and the day's workouts count
towards how far it has grown, on the desktop too. Deleting one lets a brown leaf
go. **Go on with it** in a finished workout's **⋮** adds to it, for when it was
finished too early.

### Announcements

A voice says the numbers you choose every so many minutes or kilometers, when
GPS is lost and found, when each interval begins, and when you are slower or
faster than you want to be. It speaks through headphones only, always, or
never, makes other sound quieter meanwhile, and keeps quiet during calls and
while an alarm rings.

### Heart rate

Any Bluetooth LE sensor with the standard Heart Rate Service works, such as a
chest strap. The last one is connected again by itself.

## A workout

It opens as soon as it is finished. Its date, time and duration sit above the map;
arrows along the route show its direction. Tap distance, elevation gain or
average speed to change the chart. Energy shows the logged total and average
rate, since no energy readings are saved along the route. **More measurements**
contains the speed breakdown, heart rate, cadence and laps where available.
Slide a finger over a chart to see that moment on the map. The map also opens
in full with its charts, and can color the route by what a chart shows.

**⋮** edits it, cuts off its start or end, saves it as a GPX file, uploads it to
OpenStreetMap or deletes it. A deletion can be undone for a few seconds. The
share button makes a picture of the map with three numbers of your choice.

Energy is estimated from the activity, the speed and your weight. The weight is
the one recorded for that day under [**Me**](./me.md) or in the
[Food Tracker](./food-tracker.md). Units are chosen in
[Settings → Preferences](./me.md#units).

Heights are above the sea: GPS measures them from an ideal ellipsoid, and a
table of the difference comes with the app. A phone with a barometer uses it for
how the height changes.

## Steps

With **Count steps automatically** on, the phone's own step sensor counts all
day, with a notification that says how many. [Setup](./setup.md#fitness-tracker-optional)
asks about it, and it can be changed later here under **Settings → Steps**.

**Today** shows a day's steps, and **Statistics → Steps** those of a week, month
or year: how many a day, in all, and how often the goal was reached. A minute is
active when it has at least 100 steps.

The goal is 10,000 steps a day until you change it. Turn off **Step goal** under
**Settings → Steps** to have none: steps are then only counted. Reaching the goal
grows the Life tree like a workout does.

When you walk or run for a while without recording, a workout can
be recorded by itself.

## Statistics

**Workouts** and **Steps** at the top choose what to see. Steps are described
[above](#steps).

For workouts there are the distance, time, energy, ascent, speed and other
numbers by day, week, month, year or over all time, for one activity or all of
them, with a chart to compare and what each activity had a share in.

## Activities and intervals

Running, walking, hiking, cycling, inline skating and more are offered at once,
and [many others](#adding-a-workout) behind a button. Under
**Settings → Activities** you can add your own, with a picture, a color, the
effort it takes ([MET](https://en.wikipedia.org/wiki/Metabolic_equivalent_of_task))
and what is counted: steps, pedal strokes or repetitions.

An **interval set** is a list of parts with a name and a length, such as "Run"
for 2 minutes and "Walk" for 1. It starts over when it is through.

## Maps

| Map | |
| --- | --- |
| OpenStreetMap | From its servers, as most know it |
| Humanitarian | From the Humanitarian OpenStreetMap Team's servers |
| Mapbox | Mapbox Outdoors, with paths, hills and contours. Needs a token |
| Offline maps | From map files on the phone, with no connection |
| No map | Only the route |

**Mapbox** uses the same [access token](./setup.md#mapbox-optional) as place search and
travel times. It can be entered under **Settings → Map and route** too. Mapbox counts
each square of the map it sends, and charges your account for what goes over its free
monthly amount.

For **Offline maps**, download the files of your region for
[mapsforge](https://github.com/mapsforge/mapsforge/blob/master/docs/Mapsforge-Maps.md)
(they end in `.map`), put them in a folder, and choose it under **Settings → Map
and route**. A theme (`.xml`, or a `.zip` of one) in the
same folder is used to draw them.

What was seen of an online map is kept for two weeks in up to 150 MB, and older
copies are still shown without a connection. Those from Mapbox are kept for 12 hours,
as its server asks, and not shown after that.

## Files and backups

- **Import routes** reads GPX 1.0 and 1.1 files, with heart rates and cadences
  as Garmin's and other apps write them. A file is only brought in once. Zenosyne
  also opens GPX files from other apps.
- **Save all routes** writes a ZIP file of GPX files.
- **A backup** has the workouts, routes, activities, interval sets and steps.
  Restoring one adds what is missing. Backups made by FitoTrack (`.ftb`) can be
  restored too.
- **Copies by themselves**: each new workout as a GPX file, or a backup every few
  days, to a folder on the phone or by HTTP POST to a server of yours. What could
  not be sent is tried again.

## OpenStreetMap

Mappers trace paths from routes that people share. OpenStreetMap wants every
app registered by somebody with an account there, and Zenosyne has no account of
its own, so you register one for yourself:

1. Open [the form for a new application](https://www.openstreetmap.org/oauth2/applications/new)
   and give it any name.
2. Enter `http://127.0.0.1/` as its redirect address, turn **Confidential
   application** off, and allow it to read and to upload GPS traces.
3. Paste the client ID under **Settings → OpenStreetMap**, and sign in.

Then **⋮ → Upload to OpenStreetMap** in a workout sends its route. The first and
last 300 m can be left out, which is the default, so that nobody can tell where
you live.

## With the rest of the app

- **Food Tracker**: the energy of a workout counts as burned on its day, which
  raises that day's goal. Activities logged there before were moved here.
- **Goals, habits and dashboards** can use distance, time, number, energy and
  ascent of all workouts or of one activity, and steps and active minutes. See
  [Measurements, goals and rules](./metrics.md).
- **Shortcut**: holding the launcher's icon offers **Record workout**.
- Workouts, routes, steps, activities, interval sets and most settings sync to
  your other devices. The sensor, the offline map folder, the automatic copies
  and whether steps are counted stay on the phone.

## What leaves the device

| To | What |
| --- | --- |
| The servers of the map you chose | Which part of the map is on the screen, with the name `Zenosyne` and its version. Mapbox also gets your token. **Offline maps** and **No map** ask nobody |
| OpenStreetMap | A route you give to it |
| A server you entered under Files and backups | The workouts or backups you chose |
| Your sync server | What is recorded, like all other shared data |

Android asks for the location, for notifications and, for steps, for physical
activity. Bluetooth is only asked for when you look for a sensor. The location
is only used while the recording screen is open or something is recorded.

## Unlike FitoTrack

- Everything is in Zenosyne's own database, and syncs.
- A gap in a GPX file only counts as a pause when it is long for that file. Some
  devices write a point a minute, which FitoTrack takes for standing still.
- FitoTrack's list of features has starting and stopping with NFC, but its
  source has nothing for it, so there is none here.
- Workouts in a gym are entered by hand, not recorded set by set.
- The long list of activities and their efforts is
  [OpenNutriTracker](https://github.com/simonoppowa/OpenNutriTracker)'s selection from
  the [Compendium of Physical Activities](https://pubmed.ncbi.nlm.nih.gov/38242596/).

## Code

| Part | Where |
| --- | --- |
| Recording, formulas, files, maps, storage | `core/src/fitness/` |
| The page | `dioxus/src/fitness/`, styled by `dioxus/assets/fitness.css` |
| Sensors, notification, voice, offline maps on Android | `dioxus/android/kotlin/dev/kofler/zenosyne/fitness/` |

The Android service only hands over what the sensors say. `fitness::service`
answers it in JSON, through JNI, also while the app is not running. What it goes
by is in `files/fitness/plan.json`, and a workout in progress is in
`files/fitness/recording.jsonl` until it is in the database.

The tests use a database in a directory of their own and ask no server.
`ZENOSYNE_FITNESS_PREVIEW=<dir> cargo test -p zenosyne-dioxus fitness` also saves
every screen as an HTML page, light and dark. `scripts/test-heart-rate.sh` checks
how a sensor is read, and needs only `kotlinc`.

Offline maps are drawn by [mapsforge](https://github.com/mapsforge/mapsforge)
(LGPL-3.0). The activities' pictures are
[Material Design Icons](https://pictogrammers.com/library/mdi/) (Apache-2.0).
