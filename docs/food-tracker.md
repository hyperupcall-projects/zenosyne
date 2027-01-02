# Food Tracker

**Food** in the [quick menu](./tasks.md#the-quick-menu) of the Android app and the
Dioxus desktop build is a diary of what you eat, with water, weight and fasts beside it. It is
a port of [OpenNutriTracker](https://github.com/simonoppowa/OpenNutriTracker)
(GPL-3.0) to Rust: its formulas, tables and wording are kept, and what it
records is stored and [synced](./database-schema.md#food) like everything else
in Zenosyne. The Iced desktop app has no page for it yet.

The page has three tabs, and a **+** between them that adds to the day in view.

## Home

Home opens on today. The week under the title shows another day: tap one, swipe
sideways for the weeks before and after, or tap the calendar for any date. The
calendar has a dot under each recorded day: full for a day on track, a ring for
one off it. **+** and everything on the page are then about the day you picked.
**Home** in the bar goes back to today.

**+** in the bar works as the [quick menu](./tasks.md#the-quick-menu) does: press it,
slide to one of the [ways to add](#adding-food-and-water) and let go. You can
[choose what it offers](#the--button). Your weight is logged under **Statistics** or on [Me](./me.md).

At the top is the day in one card:

- **Calories left**, over a bar as wide as what the day allows: the daily goal and
  what was burned. The filled part is what was eaten, and the line across the bar is
  the goal before workouts. What was burned comes from the workouts in the
  [Fitness Tracker](./fitness-tracker.md).
- **Carbs, fat and protein** against their goals.
- **Water** against its goal. **+ Glass** adds 250 ml to the day in view, which can be
  undone for a few seconds. Tap the rest of the row to add another amount or take one
  back.
- **See this day's breakdown** opens everything that went into the day in view:
  how its goal comes about, each food and workout, and each step of the
  [calculation](#how-calories-are-calculated). It also explains maintenance calories,
  which keep your weight steady on a usual day, and total daily energy expenditure
  (TDEE), which is that and what the day's workouts add. By the 2023 equations,
  maintenance is also called the Estimated Energy Requirement (EER). A past day keeps
  the goal it had, and the breakdown says so when your profile or the calculation has
  changed since.

Below that are:

- **Food**, in the order it was eaten. Tapping an item
  changes its amount or time, copies it to today or deletes it, and **⋮** sorts
  the day, copies it to today or deletes all of it. A deletion can be undone for
  a few seconds.
- **The day's nutrients** under the food open to every vitamin and mineral with
  its recommended intake, for the day or as the average of the week up to it.
- **Fasting timer**, on today: counts from a start to a length you choose. While it
  runs, it is at the top of the page. It keeps no streaks, and shows a warning and
  where to find help before it is first used.

**Set your daily goal** asks how active you are and what you aim for. The goal
also needs your weight, height, birthday and gender, which are under
[**Me**](./me.md). The page works without them, only without goals.

What is recorded here can also mark a habit, measure an objective or go on a
dashboard; see [Measurements, goals and rules](./metrics.md).

## Adding food and water

- **Voice** starts recording at once. Say what you ate and drank, such as "two
  eggs, 100 grams of toast and a glass of water", and tap the waves to finish. You
  then get a list to check before it is saved. It uses the provider chosen under
  [Voice input](./voice-input.md). What was said can also be typed. A plain list is
  read on the device, and anything else goes to the text model.
- **Picture** shows the camera in the app and looks for barcodes, QR codes and nutrition
  facts all the while. It draws a box around each one it sees, and the button under it
  changes to what it adds. That one has a solid box, and anything else a dashed one.
  - **Add barcode** or **Add QR code** opens the product, for you to say how much and add
    it. **Back** returns to the camera, to scan another. A code without a product's number
    gets a box too, but there is nothing to add from it.
  - **Add nutrition facts** reads them on the device into a new food, for you to check,
    name and save.
  - **Add picture** is for anything else. A picture that turns out to have no code or
    nutrition facts is sent to the image model you chose under
    [Voice input](./voice-input.md), which names the food and drinks it can see, as a
    list to check. There is no model until you choose one, and nothing is sent before
    that.
  - A barcode that nobody knows is kept for the nutrition facts you take a picture of
    next, which is then only sent if you [share it](#sharing-nutrition-facts).
    **Scan again** forgets it.
  - A product that Open Food Facts knows, but without all its nutrition facts, has
    **Take a picture** for them on its page.
  - **ⓘ** beside the title lists what can be read, and says where a picture of food
    is sent.
- **Upload** opens your pictures at once, and reads the one you choose in the same way:
  first on the device for a code or nutrition facts, and else as food.
- **Add Recipe** lists your recipes and the meals of the last 90 days. **+** beside
  one adds it as it is. Tapping it first lets you change the amounts, and of a
  meal also leave something out. Foods logged within an hour and a half of each
  other are one meal.
- **Add manually** opens a form with two tabs. **Food** has a name, a quantity
  with its unit, calories and optional nutrients, all for the whole amount.
  **Save this food** keeps it for next time. **Water** has a quantity in glasses,
  bottles, ml or fl oz, and shows progress toward the goal for the date you pick.
  **Undo last** and **Reset** take it back. Both tabs can be set to another day or
  time. If you fill in both tabs, saving one brings you back to the other draft.

Models only name foods and amounts: no value is ever estimated by one.

Plain water counts toward the water goal however it was added, except in a recipe.
A product that may be water, by its name and energy, has **Add as water** beside
**Add**. With water hidden in the settings, it is a food like any other.

Reaching the day's water goal sends a leaf to the Life tree.

### The + button

**Settings → + button** draws the bubbles as they open. Tap one to choose what it
does or to **Remove** it, or a dashed **+** to add one: up to four on each of three
rungs. Besides the five ways above, a bubble can be:

- **Search**, which [looks for a food](#searching).
- **Glass**, which adds a glass of water at once. It is not there while water is
  hidden.
- **New food**, **Recipes** or **Fasting**, which open those.

Choosing what another bubble does trades the two. **Reset to default** brings the
usual ones back. Database sync shares the choice between your devices.

### Searching

**Add manually → Search instead** looks for a food by its name.

- **Search** asks [Open Food Facts](https://world.openfoodfacts.org) for
  products and [USDA FoodData Central](https://fdc.nal.usda.gov) for plain
  foods, when you press Search and not while you type: Open Food Facts allows
  10 searches a minute. Your own foods, recipes and what this device looked up
  before are found without a connection.
- **Recently** and **Saved** log again with one tap, with the last amount.
- **+** takes a new food's values from its label.

### Reading a package

What the camera sees while it looks for these never leaves the device, and is not kept.

- **Barcodes and QR codes** are found by [ML Kit](https://developers.google.com/ml-kit/vision/barcode-scanning/android),
  with the model that comes in the app, so without Google Play services. A QR code
  counts when it has the product's number in it, by itself or in a
  [GS1 link](https://www.gs1.org/standards/gs1-digital-link). ML Kit is not made for
  desktops, where [rxing](https://github.com/rxing-core/rxing) does this.
- **Nutrition facts** are read by [RapidOCR](https://github.com/RapidAI/RapidOCR)'s
  models and steps, on [ONNX Runtime](https://onnxruntime.ai). Labels in about fifteen
  European languages are understood, as a table, a list or a paragraph, upright or
  not. Values for a serving become values for 100 g. A label with kilojoules but
  without a heading in view is taken to be for 100 g or 100 ml, which is what the
  European Union requires to be there.
- **The boxes** come from the same two. Codes are looked for several times a second, for as
  long as the camera is open. A code that was seen twice changes the button, and keeps its
  box for 0.7 seconds after it was last seen, as a moving hand blurs the picture. Text is more
  work, so it is looked for less often and in a smaller picture. Three nutrients with their
  amounts make nutrition facts.
- Both would report their use to Google and Microsoft. The parts that do so are left
  out of the app.

What is misread most is a small "g" after a number, as a 9. If the energy is not
about what the macros add up to, the app says so. Always compare the values with the
package.

On a computer, reading nutrition facts needs ONNX Runtime to be installed, or
`ORT_DYLIB_PATH` to name its library, and `scripts/fetch-ocr-models.sh` to have run
before the app is built. The Android build does both by itself.

### Sharing nutrition facts

[Open Food Facts](https://world.openfoodfacts.org) is made by volunteers. When it lacks
a product's nutrition facts, the picture you took of them can be given to it, so that
the next person who scans the product finds them:

1. Take the picture. The values are read on the device into a new food, which you check
   and save. If they cannot be read, type them in, or share only the picture.
2. **Share…** on the food's page shows what will be sent. Choose the language on the
   package, and whether the values you checked go along.
3. **Share publicly** sends it.

Nothing is sent before that. **Not now** drops the picture, and so does closing the Food
Tracker.

- **An account** at Open Food Facts is needed, which is free. You sign in the first time
  you share, or under **Settings → Open Food Facts account**, where you
  can also sign out. Your password is sent to Open Food Facts once, over an encrypted
  connection, and is not kept. The device keeps the session it gets for it, in
  `secrets.json`. It is not synced, and signing out also ends it at Open Food Facts.
- **The picture** is saved anew before it is sent, without the place, time and device
  that cameras write into their files.
- **The values** only fill gaps. Whatever somebody else entered stays. Values that cannot
  all be true, or are for an amount without a weight, are not offered.
- **It is public for good**, under your username there: pictures under the
  [CC BY-SA](https://creativecommons.org/licenses/by-sa/3.0/) license and values under
  the [Open Database License](https://opendatacommons.org/licenses/odbl/1-0/). Only share
  pictures you took yourself. See its [terms](https://world.openfoodfacts.org/terms-of-use).

A food shows its values per 100 g and for the amount chosen, in grams, ounces,
servings or household portions. One typed in as "2 slices" has no weight, so its
values are for one slice. **—** means that the source does not say, which
is not the same as 0. The star saves it.

**Recipes** add up several foods into one, by weight and by serving. Changing or
deleting one leaves what was logged from it alone. An ingredient is searched for,
or added with the camera, a picture, words or by hand. **+ → Add Recipe → Edit** changes
or deletes your recipes.

## Statistics

Days on track in a row, then energy, macros, water and weight over 7, 30 or 90
days or all of them, each against its goal. Weight also shows its 7-day average
and how long the target weight will take at the present pace. Under it are your body
mass index, with what the WHO's bands say about it, and every weight you logged. Every
chart has its numbers **As a table**.

## Settings

- **Daily goal** has everything the goal goes by on one screen: what is under
  [**Me**](./me.md), your activity level, whether you want to lose or gain weight and
  how fast, your target weight, an adjustment of your own, what workouts add, and the
  split into carbs, fat and protein. With **Ease off near the target**, the goal
  returns to keeping your weight over the last 5 kg. **Calculation** chooses how the
  energy of a day is worked out; see [below](#how-calories-are-calculated).
- **Water goal**.
- **What to show** hides the energy burned, water or weight.
- **+ button** chooses what the [**+** in the bar](#the--button) offers.
- **Food databases** has your Open Food Facts account and a key for USDA FoodData
  Central.

The units are the ones in [Settings → Preferences](./me.md#units).

This is not a medical application. The goals are estimates for adults: under
19, check them with a doctor or dietitian.

## How calories are calculated

A day's budget is three parts added together: a usual day, your weight goal, and
what workouts add. **Settings → Daily goal** shows each part, lets you choose how
the first and the last are worked out, and compares every choice for any day you
pick. A choice counts from today. Earlier days keep the goal they had.

**A usual day** is the energy that keeps your weight steady:

| Method | How it works |
| --- | --- |
| 2023 DRI (EER) | One equation for the whole day, chosen by your activity level. From the National Academies' [Dietary Reference Intakes for Energy](https://doi.org/10.17226/26818). The app starts with this one. |
| [Mifflin–St Jeor](https://doi.org/10.1093/ajcn/51.2.241) | Energy at rest from weight, height, age and sex, times 1.2, 1.375, 1.55 or 1.725 for activity. |
| [EFSA](https://doi.org/10.2903/j.efsa.2013.3005) | Energy at rest by Henry's equations, times 1.4, 1.6, 1.8 or 2. |
| FAO/WHO/UNU (2004) | Energy at rest by Schofield's equations, without height, times 1.4, 1.55, 1.85 or 2.2. The report gives ranges for three levels of activity; these are values from them for the app's four. |
| Your own records | What you ate on average, less what your body stored of it by the trend of your weight, over the 28 days before. |

Your own records need 14 days with food and 8 weights over three weeks. Until
then, and when they lead to less than 0.7 or more than 1.5 times the 2023
equation's result, the 2023 equation counts. Days with only part of the food
logged make the result too low.

Under 19 only the 2023 equations can be used. They have equations of their own
for 13 to 18, with energy for growing. A non-binary person's result is the mean of
the male and female equations, unless another reference is chosen.

**Workouts** from the Fitness Tracker can add:

- **Everything burned.** Choose your activity level without workouts. The app
  starts with this one.
- **Only what is extra.** A usual day already has some activity in it: the
  difference between your activity level and an inactive day, or with your own
  records, what your workouts burned a day on average. Only what goes beyond that
  is added.
- **Nothing.** Choose your activity level with your workouts in it.

## With the rest of the app

- The day turns over at the [calendar's day end](./calendar.md), so a snack after
  midnight still counts for the evening before.
- The profile, diary, recipes and saved foods sync to your other devices. What
  was only looked up stays on the device.

## What leaves the device

| To | What |
| --- | --- |
| Open Food Facts, USDA | The words searched for or the barcode's number, with the name `Zenosyne` and its version. Pictures of products load from Open Food Facts |
| Open Food Facts, only when you [share](#sharing-nutrition-facts) | The picture of the nutrition facts, its language, the barcode, the values if you leave them on, and your sign-in there |
| The AI provider you chose | The recording, the sentence, only when a plain list was not enough, or a picture you took or chose in which the device found no code or nutrition facts. Never what the camera sees before you tap the button |
| Your sync server | What is recorded, like all other shared data |

USDA answers without a key of your own through its `DEMO_KEY`, a few searches an
hour. A [free key](https://fdc.nal.usda.gov/api-key-signup) lifts that. Paste it
under **Settings → USDA FoodData Central key**. It stays on the device, in
`secrets.json`.

## Not carried over

From OpenNutriTracker, these are left out so far: several profiles, import and
export as CSV or JSON, splitting a day into meals, Health Connect, the home screen widget, and preferring products sold in your country.

## Code

| Part | Where |
| --- | --- |
| Formulas, databases, search, reading lists and barcodes, storage | `core/src/food/` |
| Reading text in pictures, and what a label's text means | `core/src/ocr/`, `core/src/food/label.rs` |
| Giving nutrition facts to Open Food Facts, and the account for it | `core/src/food/contribute.rs`, `dioxus/src/food/sharing.rs` |
| ML Kit | `dioxus/android/kotlin/dev/kofler/zenosyne/food/` |
| The camera | `dioxus/src/food/camera.js`, asked for pictures by `dioxus/src/food/picture.rs` |
| The page | `dioxus/src/food/`, styled by `dioxus/assets/food.css` |

Its tests use a database in a directory of their own and recorded answers.
`ZENOSYNE_FOOD_PREVIEW=<dir> cargo test -p zenosyne-dioxus food` also saves every
screen as an HTML page, light and dark.

`cargo test -p zenosyne-core ocr -- --ignored` reads a label with the real models. It
needs them and ONNX Runtime; see `core/src/ocr/tests.rs`.

The text recognition models are PP-OCRv6 and PP-OCRv2 by
[PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) (© PaddlePaddle Authors),
converted by [RapidOCR](https://github.com/RapidAI/RapidOCR) (© RapidAI). `core/src/ocr/`
is translated from RapidOCR. Both are under the
[Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0). ONNX Runtime
(© Microsoft) is under the MIT License. ML Kit is not free software; it is under
[Google's terms](https://developers.google.com/ml-kit/terms).
