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
slide to **Food** or **Water** and let go. Water also says how much there was to
drink so far. Your weight is logged under **Statistics** or on [Me](./me.md).

- **Calories left**, over a bar as wide as the day's adjusted budget: the daily
  goal and what was burned. The filled part is what was eaten, and the line
  across the bar is the goal before workouts. What was burned comes from the
  workouts in the [Fitness Tracker](./fitness-tracker.md).
- **Maintenance calories and total daily energy** under the bar, each with its
  calculation. Maintenance is your Estimated Energy Requirement (EER): what keeps
  your weight steady without workouts. Total daily energy expenditure (TDEE) is
  that and the day's workouts.
- **See this day's breakdown** opens everything that went into the day in view:
  how its goal comes about, each food and workout, and each part of the EER
  equation. A past day keeps the goal it had, and the breakdown says so when your
  profile has changed since.

The EER comes from the equations of the National Academies' 2023
[Dietary Reference Intakes for Energy](https://doi.org/10.17226/26818), by sex,
age, height, weight and activity level. The ages 13 to 18 have equations of their
own, with energy for growing. A non-binary person's is the mean of the male and
female equations, unless another reference is chosen.

Below that are:

- **Carbs, fat and protein** against their goals.
- **Food**, in the order it was eaten. **+** under it adds more, tapping an item
  changes its amount or time, copies it to today or deletes it, and **⋮** sorts
  the day, copies it to today or deletes all of it. A deletion can be undone for
  a few seconds.
- **The day's nutrients** under the food open to every vitamin and mineral with
  its recommended intake, for the day or as the average of the week up to it.

**Set your daily goal** asks how active you are and what you aim for. The goal
also needs your weight, height, birthday and gender, which are under
[**More → Me**](./me.md). The page works without them, only without goals.

What is recorded here can also mark a habit, measure an objective or go on a
dashboard; see [Measurements, goals and rules](./metrics.md).

## Adding food

- **Search** asks [Open Food Facts](https://world.openfoodfacts.org) for
  products and [USDA FoodData Central](https://fdc.nal.usda.gov) for plain
  foods, when you press Search and not while you type: Open Food Facts allows
  10 searches a minute. Your own foods, recipes and what this device looked up
  before are found without a connection.
- **Picture** takes a photo of whatever there is and finds out what it shows. A
  barcode is read on the device and opens its product. If there is none, or its
  product is unknown or lacks values, the image model chosen under
  [Voice input](./voice-input.md) looks for nutrition facts and copies them into
  a new food, for you to check and save. If there are none either, it names the
  foods it can see, as a list to check. A barcode's digits can also be typed.
- **Describe** turns a sentence such as "2 eggs, 100g toast" into a list to
  check before it is saved. A plain list is read on the device. Anything else
  goes to the text model. Models only name foods and amounts or copy a label:
  no value is ever estimated by one.
- **Recently** and **Saved** log again with one tap, with the last amount.
- **Quick add** takes only energy, and macros if you know them. **New food**
  takes the values from a label.

A food shows its values per 100 g and for the amount chosen, in grams, ounces,
servings or household portions. **—** means that the source does not say, which
is not the same as 0. The star saves it.

**Recipes** add up several foods into one, by weight and by serving. Changing or
deleting one leaves what was logged from it alone.

## Statistics

Days on track in a row, then energy, macros, water and weight over 7, 30 or 90
days or all of them, each against its goal. Weight also shows its 7-day average
and how long the target weight will take at the present pace. Every chart has
its numbers **As a table**.

## Settings

- **Body mass index**, with what the WHO's bands say about it.
- **Daily goal** shows how the number comes about: the energy a day takes,
  changed for losing or gaining weight, an adjustment of your own, and today's
  workouts.
- **Goal**, activity level, weekly rate and target weight. With **Ease off near
  the target**, the goal returns to keeping your weight over the last 5 kg.
- **Fasting timer**: counts from a start to a length you choose. It keeps no
  streaks, and shows a warning and where to find help before it is first used.
- **More settings**: the macro split and which parts to hide. The units are the ones in
  [Settings → Preferences](./me.md#units).

This is not a medical application. The goals are estimates for adults: under
19, check them with a doctor or dietitian.

## With the rest of the app

- **Do** shows a line above each day that has food logged, with what was eaten of the goal. Tapping it
  opens that day here. **Show on the calendar** under **Settings → More settings** turns it off.
- The day turns over at the [calendar's day end](./calendar.md), so a snack after
  midnight still counts for the evening before.
- The profile, diary, recipes and saved foods sync to your other devices. What
  was only looked up stays on the device.

## What leaves the device

| To | What |
| --- | --- |
| Open Food Facts, USDA | The words searched for or the barcode's number, with the name `Zenosyne` and its version. Pictures of products load from Open Food Facts |
| The AI provider you chose | The sentence, only when a plain list was not enough, or the photo, only when its barcode was not |
| Your sync server | What is recorded, like all other shared data |

USDA answers without a key of your own through its `DEMO_KEY`, a few searches an
hour. A [free key](https://fdc.nal.usda.gov/api-key-signup) lifts that. Paste it
under **Settings → More settings → USDA FoodData Central key**. It stays on the device, in
`secrets.json`.

## Not carried over

From OpenNutriTracker, these are left out so far: several profiles, import and
export as CSV or JSON, splitting a day into meals, Health Connect, the home screen widget, and preferring products sold in your country.

## Code

| Part | Where |
| --- | --- |
| Formulas, databases, search, reading lists and barcodes, storage | `core/src/food/` |
| The page | `dioxus/src/food/`, styled by `dioxus/assets/food.css` |

Its tests use a database in a directory of their own and recorded answers.
`ZENOSYNE_FOOD_PREVIEW=<dir> cargo test -p zenosyne-dioxus food` also saves every
screen as an HTML page, light and dark.
