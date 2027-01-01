# Screen time

**Screen** in the [quick menu](./tasks.md#the-quick-menu) of the Android app
measures how the phone is used and keeps the limits you set: per-app and per-group daily limits, app and website
blocking, schedules from [timetables](./calendar.md), focus sessions, and
gentle nudges. Everything is measured and enforced on the phone, also while
Zenosyne is closed. The rules are shared settings, so another phone (or the
Dioxus desktop build) shows and edits the same rules. What each day came to is
shared too, and kept for good: any app, website or group can be used in a
[goal, habit or dashboard](./metrics.md).

The page has four tabs along the bottom, as the [Food](./food-tracker.md) and
[Fitness](./fitness-tracker.md) Trackers do.

## Home

Home opens on today. The week under the title shows another day: tap one, swipe
sideways for the weeks before, or tap the calendar for any date up to today.
**Home** in the bar goes back to today.

- **Screen time** for the day, compared with your average of the week before,
  with unlocks, app opens, short videos watched and blocked opens.
- **By day**: the 7 or 30 days that the day is among, with a dashed line at the
  average. Tap a column to see that day everywhere on the page.
- **By hour**: when in the day the time went. Tap an hour for its value.
- **Groups** against their limits, and whether each is blocked right now and
  why (its limit, its schedule, a pause).
- **Apps**, most used first. Tap one for its own page: its time over the week
  and through the day, opens, short videos and blocks, a daily limit, Always
  block, Pause (15 minutes, an hour, until tomorrow), its groups, and switches
  for grayscale, mindful messages and a pause before opening.
- **Websites**, counted under their domain (`old.reddit.com` is `reddit.com`).
- **Short videos**: how many Reels, Shorts and TikToks were scrolled in each
  app, how long each held your attention on average, and the last 7 days.

Every chart has **Show as a table** under it.

## Limits

A **group** holds apps and websites together under one shared daily limit,
like *Social*: Instagram, reddit.com and a game. A single app is a group of
one; an app's page makes that group for you.

- **Apps**: chosen from the phone's app list (with icons and search).
- **Websites**: a domain covers its subdomains (`reddit.com` also covers
  `old.reddit.com`), and a path covers the pages under it (`youtube.com/shorts`
  blocks Shorts but not the rest of YouTube). `www.`, `https://`, ports and
  queries do not matter.
- **New apps**: *Any new app*, or new apps in Android's categories (games,
  social, video, …), join the group on their own when installed. Taking one out
  keeps it out.
- **Daily limit**, the same every day or different per weekday, with
  warnings 1, 5, 10 or 15 minutes before, and up to three "5 more minutes" a
  day (0 makes it strict).
- **Opens a day**: the next open after the last one allowed is blocked.
- **Always block**, and **Pause** for 15 minutes, an hour or until tomorrow.
- **Schedule**: *Blocked during* or *Only allowed during* any of your
  timetables, like Work or Evenings. **New timetable** makes one in place.
- **On**: off, a group limits nothing but its apps are still measured.

Time in an app and on a website in the same group is counted once. Limits
start again at midnight.

**Pause blocked apps** also suspends a blocked app's package, the way
Android's own "pause app" does: its icon turns gray on the home screen and it
will not open, even with Zenosyne closed. Android lets only the system and the
shell do that, so it needs [Shizuku](https://shizuku.rikka.app). Without it,
blocking still works, through the accessibility service. **Unpause all now**
lets every app this app paused open again.

What is blocked:

- An app opened while blocked is covered by a screen saying why and until
  when, with **Close**, **5 more minutes** (for a limit, if any are left) and
  **Ride the urge**.
- A blocked website shows **Go back** and **Close**.
- An app already open is covered as soon as it becomes blocked.
- Calls, the dialer, Settings, launchers, keyboards and Zenosyne are never
  blocked.

## Statistics

- Choose the last **7, 30, or 90 days**, including today so far.
- See total screen time, the average across recorded days, unlocks, and recorded
  short videos and blocked opens. The comparison with the previous period uses
  matching recorded days and leaves the partial current day out.
- Explore daily usage or weekly daily averages in the 90-day view. The busiest
  day and hour show when usage peaked, and the top apps and websites show where
  the time went.

## Settings

- **Mindful messages**: a note at the top or bottom of the screen while you
  use the apps you pick: how long it has been open, its time today, the short
  videos watched in it, and your own messages, one a minute.
- **Short video counter**: counts the videos you scroll in Instagram Reels,
  YouTube Shorts, TikTok, Facebook Reels and Snapchat Spotlight, and your
  attention span per video. **Live count on screen** shows it while you watch.
  **Block short videos** leaves Reels, Shorts and Spotlight as soon as they
  open while the rest of each app keeps working (TikTok, being all short
  videos, stays closed). Or set a **daily limit** per app.
- **Grayscale** for only the apps you pick, so the rest stay in color.
- **Auto Do Not Disturb** while a timetable is open (Priority only, Alarms
  only or Total silence), and during focus sessions.
- **Nudges**: a quick ping after a long stretch in one app, after opening an
  app again and again within a few minutes, or after many short videos in a
  row.
- **Sip and Stretch**: after long continuous use, your apps pause for a short
  break, with a countdown and, if allowed, **Skip** after ten seconds.
- **Urge surfing** is offered on block screens and can be practiced here with
  **Ride an urge now**. **Pause before opening** asks
  for a few breaths before chosen apps open, then lets you open them or not;
  opening again within a few minutes skips it.
- **Scheduled notifications** hold notifications and give them back together
  at the times you pick: from every app except some, or only from some, and
  always or only while a timetable is open. Calls, alarms, media, navigation
  and ongoing notifications always come through. Held notifications return
  whole, with their actions.

## Home screen widgets

- **Screen time**: today's total and the daily average, the three biggest
  apps, short videos and blocks.
- **Focus**: today's focused time and streak, with a button to start a
  session of your usual length, or to end the running one.

## What the phone needs

The page lists what is still missing for the rules you have on, each with an
**Allow** button:

| Access | For |
| --- | --- |
| Accessibility service (*Zenosyne*) | Counting time in apps and on websites, blocking, short videos, overlays, nudges |
| Usage access | The past week's history and exact totals |
| Notifications | Warnings, nudges, focus sessions |
| Notification access | Scheduled notifications (Android 8+) |
| Do Not Disturb access | Auto Do Not Disturb and silent focus (Android 10+) |
| Alarms & reminders | Schedules starting and ending on the minute |
| Shizuku | Pause blocked apps |
| `WRITE_SECURE_SETTINGS` | Grayscale |

Grayscale changes Android's color correction, which needs a permission only a
computer or Shizuku can grant. With Shizuku running, **Allow** grants it; or,
with USB debugging on, run once:

```sh
adb shell pm grant dev.kofler.zenosyne android.permission.WRITE_SECURE_SETTINGS
```

Your own color correction setting is put back when you leave a grayed app.

## Privacy

The accessibility service reads only which app is in front, the address a
browser shows, and the short-video viewer's scrolling. What is kept is times,
counts, app names, website hosts and the titles of held notifications.

Each day's times and counts, by app and website, are in Zenosyne's database.
With [device sync](./setup.md) on they reach your other devices through
your sync server, like the rest of it, which is what lets goals and dashboards
on the desktop use them. Without device sync they stay on the phone. The
titles of held notifications never leave it.

## Limits of what can be seen

- Websites are read from the browser's address bar. Chrome and other Chromium
  browsers, Firefox, Samsung Internet, Edge, Brave, Opera, Vivaldi and
  DuckDuckGo are supported; an unknown browser is searched for an address
  near the top of its window. Private tabs count like any other.
- The address is read when the page changes and every 15 seconds. While the
  address bar is scrolled away, the last address seen on that screen counts on.
  Browser time without a web address, as on a new tab, in the browser's settings
  or while the service was not running, is listed as **No website seen**.
- Short videos are counted from the viewer's paging, so a browser's
  instagram.com is not counted, and an app update that renames its viewer can
  stop the count until Zenosyne catches up.
- Usage before the accessibility service was turned on comes from Android's
  usage access, which keeps about a week of detail; websites, short videos and
  blocks start when the service does.

See [Data model](./data-model.md#screen-time) for how the rules and
measurements are kept.

## Testing

The Android service's decisions (timetables, limits, opens, focus, websites
and delivery times) are in `screentime/Rules.kt`, and how it counts time on
websites and in apps in `screentime/Counting.kt`. Both run without a device.
Run `scripts/test-screen-time.sh` with Kotlin's `kotlinc` on PATH, or set
`KOTLINC` to it. The rules' Rust side is tested by
`cargo test -p zenosyne-core screen_time`, and the page by
`cargo test -p zenosyne-dioxus --bin Zenosyne screen_time`.
