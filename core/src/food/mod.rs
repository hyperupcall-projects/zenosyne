// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors

//! The Food Tracker: what was eaten, what it held, and the goals it counts
//! towards.
//!
//! This is a translation of OpenNutriTracker
//! (<https://github.com/simonoppowa/OpenNutriTracker>, commit
//! `5048a9b57f4ab08b17699af556c280f7f058e07c`), which is licensed under the
//! GNU General Public License, version 3. Files translated from it name their
//! sources and carry that license. Storage ([`store`]) is Zenosyne's own.
//!
//! * [`nutrients`] and [`item`]: a food and what 100 g of it holds
//! * [`profile`]: who the goals are for
//! * [`diary`], [`recipe`] and [`trends`]: what was recorded
//! * [`open_food_facts`], [`usda`] and [`search`]: finding foods
//! * [`parser`] and [`reader`]: foods from text, speech and photos
//! * [`barcode`]: the product's number in a barcode or QR code
//! * [`label`]: nutrition facts, from the text in a photo
//! * [`picture`]: what a photo of a package says, by its barcode or label
//! * [`contribute`]: giving nutrition facts to Open Food Facts, with an account there
//! * [`water`]: telling plain water from food
//!
//! A diary entry keeps its own copy of the food, so the past never changes
//! when a product or a recipe does. A value a database leaves out stays
//! unknown and is never counted as zero without saying so. A model only names
//! foods and amounts; what they hold always comes from a database, the package
//! or the person.

pub mod barcode;
pub mod contribute;
pub mod diary;
pub mod emoji;
mod http;
pub mod item;
pub mod label;
pub mod meals;
pub mod methods;
pub mod nutrients;
pub mod open_food_facts;
pub mod parser;
pub mod picture;
pub mod profile;
pub mod ranking;
pub mod reader;
pub mod recipe;
pub mod search;
pub mod store;
pub mod trends;
pub mod usda;
pub mod water;

pub use diary::{Day, Drink, Entry, Fast, Weight, Workout};
pub use emoji::emoji;
pub use item::{Food, Portion, Source, Unit};
pub use meals::{Meal, PastMeal};
pub use nutrients::{Nutrient, Nutrients};
pub use profile::{Goals, Settings};
pub use recipe::{Ingredient, Recipe};
pub use store::{Saved, Store};

/// An ID for something new.
pub fn new_id() -> String {
	crate::task_work::new_id()
}
