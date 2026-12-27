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
slide to one of the [four ways to add](#adding-food-and-water) and let go. Your
weight is logged under **Statistics** or on [Me](./me.md).

- **Calories left**, over a bar as wide as the day's adjusted budget: the daily
  goal and what was burned. The filled part is what was eaten, and the line
  across the bar is the goal before workouts. What was burned comes from the
  workouts in the [Fitness Tracker](./fitness-tracker.md).
- **Maintenance calories and total daily energy** under the bar, each with its
  calculation. Maintenance is what keeps your weight steady on a usual day. By the
  2023 equations it is also called the Estimated Energy Requirement (EER). Total
  daily energy expenditure (TDEE) is that and what the day's workouts add.
- **See this day's breakdown** opens everything that went into the day in view:
  how its goal comes about, each food and workout, and each step of the
  [calculation](#how-calories-are-calculated). A past day keeps the goal it had,
  and the breakdown says so when your profile or the calculation has changed since.

Below that are:

- **Carbs, fat and protein** against their goals.
- **Food**, in the order it was eaten. Tapping an item
  changes its amount or time, copies it to today or deletes it, and **⋮** sorts
  the day, copies it to today or deletes all of it. A deletion can be undone for
  a few seconds.
- **The day's nutrients** under the food open to every vitamin and mineral with
  its recommended intake, for the day or as the average of the week up to it.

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
- **Picture** opens the camera and finds out what the photo shows. A
  barcode is read on the device and opens its product. If there is none, or its
  product is unknown or lacks values, the image model chosen under
  [Voice input](./voice-input.md) looks for nutrition facts and copies them into
  a new food, for you to check and save. If there are none either, it names the
  food and drinks it can see, as a list to check. A barcode's digits can also be
  typed.
- **Add Recipe** lists your recipes and the meals of the last 90 days. **+** beside
  one adds it as it is. Tapping it first lets you change the amounts, and of a
  meal also leave something out. Foods logged within an hour and a half of each
  other are one meal.
- **Manual** opens a form with two tabs. **Food** has a name, a quantity with its
  unit, calories and nutrients, all for the whole amount. **Save this food** keeps
  it for next time. **Water** has a quantity in glasses, bottles, ml or fl oz, and
  shows how much of the day's goal there is so far. **Undo last** and **Reset** take
  it back. Both tabs can be set to another day or time.

Models only name foods and amounts or copy a label: no value is ever estimated by
one.

Plain water counts toward the water goal however it was added, except in a recipe.
A product that may be water, by its name and energy, has **Add as water** beside
**Add**. With water hidden in the settings, it is a food like any other.

Reaching the day's water goal sends a leaf to the Life tree.

### Searching

**Manual → Search instead** looks for a food by its name.

- **Search** asks [Open Food Facts](https://world.openfoodfacts.org) for
  products and [USDA FoodData Central](https://fdc.nal.usda.gov) for plain
  foods, when you press Search and not while you type: Open Food Facts allows
  10 searches a minute. Your own foods, recipes and what this device looked up
  before are found without a connection.
- **Recently** and **Saved** log again with one tap, with the last amount.
- **+** takes a new food's values from its label.

A food shows its values per 100 g and for the amount chosen, in grams, ounces,
servings or household portions. One typed in as "2 slices" has no weight, so its
values are for one slice. **—** means that the source does not say, which
is not the same as 0. The star saves it.

**Recipes** add up several foods into one, by weight and by serving. Changing or
deleting one leaves what was logged from it alone. An ingredient is searched for,
or added by a picture, words or by hand.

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
- **Calculation** chooses how the energy of a day is worked out; see
  [below](#how-calories-are-calculated).
- **Goal**, activity level, weekly rate and target weight. With **Ease off near
  the target**, the goal returns to keeping your weight over the last 5 kg.
- **Fasting timer**: counts from a start to a length you choose. It keeps no
  streaks, and shows a warning and where to find help before it is first used.
- **More settings**: the macro split and which parts to hide. The units are the ones in
  [Settings → Preferences](./me.md#units).

This is not a medical application. The goals are estimates for adults: under
19, check them with a doctor or dietitian.

## How calories are calculated

A day's budget is three parts added together: a usual day, your weight goal, and
what workouts add. **Settings → Calculation** shows each part, lets you choose how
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
| The AI provider you chose | The recording, the sentence, only when a plain list was not enough, or the photo, only when its barcode was not |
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
