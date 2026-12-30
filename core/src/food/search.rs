// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`):
// `search_products_usecase.dart` and `resolve_parsed_meals_usecase.dart`.

//! Finding foods: first among the person's own and those seen before, then in
//! the databases.

use super::contribute::Account;
use super::item::{Food, Source, Unit};
use super::open_food_facts::{self, Servers};
use super::parser::Mention;
use super::ranking::{self, UNCERTAIN};
use super::store::{Store, has_words};
use super::usda::{self, Server};
use super::water;

/// How many mentions are looked up at once.
const PARALLEL: usize = 4;
/// How many foods a mention can be changed to.
const CANDIDATES: usize = 8;

/// The food databases.
#[derive(Clone, Default)]
pub struct Sources {
	pub products: Servers,
	pub foods: Server,
	/// Who gives something to the products.
	pub account: Account,
}

/// Which databases a search asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
	#[default]
	All,
	Products,
	Foods,
}

impl Filter {
	pub const ALL: [Self; 3] = [Self::All, Self::Products, Self::Foods];

	pub fn label(self) -> &'static str {
		match self {
			Self::All => "All",
			Self::Products => "Products",
			Self::Foods => "Food",
		}
	}

	pub fn accepts(self, food: &Food) -> bool {
		match self {
			Self::All => true,
			Self::Products => food.source == Source::OpenFoodFacts,
			Self::Foods => food.source != Source::OpenFoodFacts,
		}
	}
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
	pub foods: Vec<Food>,
	/// What kept a database from answering, in words.
	pub problems: Vec<String>,
}

/// Foods on this device that match, best first. Costs no request, so it can
/// follow typing.
pub fn local(store: &Store, query: &str, filter: Filter) -> Result<Vec<Food>, String> {
	Ok(ranking::ranked(known(store, query, filter)?, query))
}

fn known(store: &Store, query: &str, filter: Filter) -> Result<Vec<Food>, String> {
	let own = store.library()?.into_iter().map(|saved| saved.food());
	let eaten = store
		.recent()?
		.into_iter()
		.map(|entry| entry.food)
		// A recipe or own food deleted since is not offered again.
		.filter(|food| !food.source.is_own());
	Ok(own
		.chain(eaten)
		.filter(|food| has_words(food, query))
		.chain(store.search_remembered(query)?)
		.filter(|food| filter.accepts(food))
		.collect())
}

/// Foods in the databases, and on this device, that match `query`.
pub fn everywhere(
	store: &Store,
	sources: &Sources,
	query: &str,
	filter: Filter,
) -> Result<Found, String> {
	let (found, problems) = remote(store, sources, query, filter);
	let mut foods = known(store, query, filter)?;
	foods.extend(found);
	Ok(Found {
		foods: ranking::ranked(foods, query),
		problems,
	})
}

fn remote(
	store: &Store,
	sources: &Sources,
	query: &str,
	filter: Filter,
) -> (Vec<Food>, Vec<String>) {
	let (products, foods) = std::thread::scope(|scope| {
		let products = (filter != Filter::Foods)
			.then(|| scope.spawn(|| open_food_facts::search(&sources.products, query)));
		let foods = (filter != Filter::Products)
			.then(|| scope.spawn(|| usda::search(&sources.foods, query)));
		(
			products.and_then(|thread| thread.join().ok()),
			foods.and_then(|thread| thread.join().ok()),
		)
	});
	let mut found = Vec::new();
	let mut problems = Vec::new();
	for (result, name) in [(foods, usda::NAME), (products, open_food_facts::NAME)] {
		match result {
			Some(Ok(foods)) => found.extend(foods),
			Some(Err(failure)) => problems.push(failure.message(name)),
			None => {}
		}
	}
	if let Err(error) = store.remember(&found, crate::clock::utc_now()) {
		log::warn!("could not keep the foods found: {error}");
	}
	(found, problems)
}

/// The full record of a food that came from a search. Without a connection
/// the search's own record is used as it is.
pub fn complete(store: &Store, sources: &Sources, food: Food) -> Food {
	if !food.partial {
		return food;
	}
	if let Ok(Some(known)) = store.remembered(food.source, &food.code)
		&& !known.partial
	{
		return known;
	}
	let full = match food.source {
		Source::OpenFoodFacts => open_food_facts::product(&sources.products, &food.code),
		Source::Usda => usda::food_details(&sources.foods, &food.code),
		Source::Custom | Source::Recipe => return food,
	};
	match full {
		Ok(Some(mut full)) => {
			// The name the search matched, which may be in another language.
			if food.source == Source::OpenFoodFacts {
				full.name.clone_from(&food.name);
			}
			if let Err(error) = store.remember(std::slice::from_ref(&full), crate::clock::utc_now())
			{
				log::warn!("could not keep a food: {error}");
			}
			full
		}
		Ok(None) => food,
		Err(failure) => {
			log::warn!("could not fetch a food's full record: {failure:?}");
			food
		}
	}
}

/// The food with this barcode: one of the person's own, one seen before, or
/// one from Open Food Facts. `None` when nobody has added it.
pub fn by_barcode(store: &Store, sources: &Sources, code: &str) -> Result<Option<Food>, String> {
	let own = store
		.library()?
		.into_iter()
		.find(|saved| saved.id() == code)
		.map(|saved| saved.food());
	if own.is_some() {
		return Ok(own);
	}
	let known = store.remembered(Source::OpenFoodFacts, code)?;
	if let Some(known) = known.as_ref().filter(|food| !food.partial) {
		return Ok(Some(known.clone()));
	}
	match open_food_facts::product(&sources.products, code) {
		Ok(Some(food)) => {
			store.remember(std::slice::from_ref(&food), crate::clock::utc_now())?;
			Ok(Some(food))
		}
		Ok(None) => Ok(None),
		Err(failure) => known
			.map(Some)
			.ok_or_else(|| failure.message(open_food_facts::NAME)),
	}
}

/// What to look at before a matched item is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
	/// The food may be another.
	Match,
	/// A count, for a food that does not say what one of it weighs.
	Unit,
	/// No amount was given, so a usual one is filled in.
	Amount,
}

impl Doubt {
	pub fn message(self) -> &'static str {
		match self {
			Self::Match => "Check this match",
			Self::Unit => "Check the unit for this amount",
			Self::Amount => "Amount not stated",
		}
	}
}

/// A mention and the food it most likely means.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
	pub mention: Mention,
	/// Best first. Empty when nothing was found.
	pub candidates: Vec<Food>,
	pub chosen: usize,
	pub amount: f64,
	pub unit: Unit,
	pub doubt: Option<Doubt>,
}

impl Match {
	/// Takes the first of `candidates`.
	pub fn new(mention: Mention, candidates: Vec<Food>) -> Self {
		let mut result = Self {
			mention,
			candidates,
			chosen: 0,
			amount: 100.0,
			unit: Unit::Gram,
			doubt: None,
		};
		result.choose(0);
		result
	}

	pub fn food(&self) -> Option<&Food> {
		self.candidates.get(self.chosen)
	}

	/// Takes another candidate, and works out the amount for it.
	pub fn choose(&mut self, index: usize) {
		let Some(food) = self.candidates.get(index) else {
			return;
		};
		let (amount, unit, doubt) = amount(food, &self.mention);
		let uncertain = index == 0
			&& !food.source.is_own()
			&& ranking::likeness(food, &self.mention.query) < UNCERTAIN;
		self.chosen = index;
		self.amount = amount;
		self.unit = unit;
		self.doubt = if uncertain { Some(Doubt::Match) } else { doubt };
	}

	/// Replaces the chosen food with its full record.
	fn set_food(&mut self, food: Food) {
		if let Some(slot) = self.candidates.get_mut(self.chosen) {
			*slot = food;
		}
		self.choose(self.chosen);
	}
}

/// How much of `food` a mention means.
fn amount(food: &Food, mention: &Mention) -> (f64, Unit, Option<Doubt>) {
	let named = mention
		.portion
		.as_deref()
		.and_then(|words| food.portion_named(words))
		.or_else(|| food.portion_named(&mention.query));
	match (mention.quantity, mention.unit) {
		(Some(quantity), Some(Unit::Serving)) if food.serving_amount().is_none() => {
			match named.or((!food.portions.is_empty()).then_some(0)) {
				Some(portion) => (quantity, Unit::Portion(portion), None),
				None => (100.0 * quantity, base_unit(food), Some(Doubt::Unit)),
			}
		}
		(Some(quantity), Some(unit)) => (quantity, unit, None),
		(Some(quantity), None) => {
			if let Some(portion) = named {
				(quantity, Unit::Portion(portion), None)
			} else if food.serving_amount().is_some() {
				(quantity, Unit::Serving, None)
			} else if !food.portions.is_empty() {
				(quantity, Unit::Portion(0), Some(Doubt::Unit))
			} else {
				(100.0, base_unit(food), Some(Doubt::Unit))
			}
		}
		(None, _) => {
			let (amount, unit) = match named {
				Some(portion) => (1.0, Unit::Portion(portion)),
				None => food.default_amount(),
			};
			(amount, unit, Some(Doubt::Amount))
		}
	}
}

fn base_unit(food: &Food) -> Unit {
	if food.liquid {
		Unit::Milliliter
	} else {
		Unit::Gram
	}
}

/// Looks up everything mentioned in a text or seen in a photo. Also returns
/// what went wrong, each problem once.
pub fn resolve(
	store: &Store,
	sources: &Sources,
	mentions: Vec<Mention>,
) -> Result<(Vec<Match>, Vec<String>), String> {
	let mut matches = Vec::with_capacity(mentions.len());
	let mut problems: Vec<String> = Vec::new();
	for group in mentions.chunks(PARALLEL) {
		let results: Vec<_> = std::thread::scope(|scope| {
			let threads: Vec<_> = group
				.iter()
				.map(|mention| scope.spawn(move || resolve_one(store, sources, mention)))
				.collect();
			threads
				.into_iter()
				.map(|thread| {
					thread
						.join()
						.unwrap_or_else(|_| Err("Looking a food up failed.".into()))
				})
				.collect()
		});
		for result in results {
			let (found, failed) = result?;
			matches.push(found);
			for problem in failed {
				if !problems.contains(&problem) {
					problems.push(problem);
				}
			}
		}
	}
	Ok((matches, problems))
}

fn resolve_one(
	store: &Store,
	sources: &Sources,
	mention: &Mention,
) -> Result<(Match, Vec<String>), String> {
	if let Some(water) = water::matching(mention) {
		return Ok((water, Vec::new()));
	}
	let query = &mention.query;
	let counted = mention.quantity.is_some() && matches!(mention.unit, None | Some(Unit::Serving));
	let mut foods = known(store, query, Filter::All)?;
	let (found, problems) = remote(store, sources, query, Filter::All);
	foods.extend(found);
	let mut candidates = ranking::candidates(foods, query, counted);
	candidates.truncate(CANDIDATES);
	let mut found = Match::new(mention.clone(), candidates);
	if let Some(food) = found.food().filter(|food| food.partial).cloned() {
		found.set_food(complete(store, sources, food));
	}
	Ok((found, problems))
}

#[cfg(test)]
mod tests {
	use super::super::http::serve;
	use super::super::item::Portion;
	use super::super::nutrients::Nutrients;
	use super::super::store::Saved;
	use super::*;
	use serde_json::json;

	fn store() -> (tempfile::TempDir, Store) {
		let directory = tempfile::tempdir().unwrap();
		let store = Store::at(directory.path().join("tasks.db"));
		(directory, store)
	}
	fn unreachable() -> Sources {
		// Nothing listens on the discard port of this machine.
		let nowhere = "http://127.0.0.1:9".to_owned();
		Sources {
			products: Servers {
				search: nowhere.clone(),
				products: nowhere.clone(),
			},
			foods: Server {
				url: nowhere,
				key: "test".into(),
			},
			account: Account::at("/nowhere/secrets.json"),
		}
	}
	fn food(name: &str, source: Source) -> Food {
		Food {
			code: name.to_lowercase(),
			name: name.into(),
			source,
			per_100: Nutrients {
				kcal: Some(100.0),
				..Default::default()
			},
			..Default::default()
		}
	}
	fn mention(query: &str, quantity: Option<f64>, unit: Option<Unit>) -> Mention {
		Mention {
			query: query.into(),
			quantity,
			unit,
			portion: None,
		}
	}

	#[test]
	fn own_foods_are_found_without_a_connection() {
		let _turn = open_food_facts::TURN
			.lock()
			.unwrap_or_else(|error| error.into_inner());
		let (_directory, store) = store();
		store
			.save(&Saved::Food(food("Granny's bread", Source::Custom)))
			.unwrap();
		let found = everywhere(&store, &unreachable(), "bread", Filter::All).unwrap();
		assert_eq!(found.foods.len(), 1);
		assert_eq!(found.problems.len(), 2);
		assert!(local(&store, "bread", Filter::Products).unwrap().is_empty());
		open_food_facts::forget_failure();
	}

	#[test]
	fn a_search_is_remembered_and_completed_when_opened() {
		let _turn = open_food_facts::TURN
			.lock()
			.unwrap_or_else(|error| error.into_inner());
		open_food_facts::forget_failure();
		let (_directory, store) = store();
		let (search, search_server) = serve(vec![(
			200,
			json!({"hits": [{"code": "12345670", "product_name": "Rye crisp", "nutriments": {"energy-kcal_100g": 350}}]}),
		)]);
		let (products, product_server) = serve(vec![(
			200,
			json!({"status": 1, "product": {"code": "12345670", "product_name": "Knäcke", "serving_quantity": 12, "nutriments": {"energy-kcal_100g": 350}}}),
		)]);
		let sources = Sources {
			products: Servers { search, products },
			..unreachable()
		};
		let found = everywhere(&store, &sources, "rye", Filter::Products).unwrap();
		assert_eq!((found.foods.len(), found.problems.len()), (1, 0));
		let full = complete(&store, &sources, found.foods[0].clone());
		assert_eq!(
			(full.name.as_str(), full.serving),
			("Rye crisp", Some(12.0))
		);
		// Neither server answers again: both of these are remembered.
		assert_eq!(complete(&store, &sources, found.foods[0].clone()), full);
		assert_eq!(
			by_barcode(&store, &sources, "12345670").unwrap(),
			Some(full)
		);
		assert_eq!(local(&store, "crisp rye", Filter::All).unwrap().len(), 1);
		search_server.join().unwrap();
		product_server.join().unwrap();
	}

	#[test]
	fn an_own_food_answers_to_its_barcode() {
		let (_directory, store) = store();
		let own = Food {
			code: "87654321".into(),
			..food("Village jam", Source::Custom)
		};
		store.save(&Saved::Food(own.clone())).unwrap();
		assert_eq!(
			by_barcode(&store, &unreachable(), "87654321").unwrap(),
			Some(own)
		);
	}

	#[test]
	fn an_amount_becomes_a_portion_a_serving_or_a_question() {
		let mut egg = food("Egg", Source::Usda);
		assert_eq!(
			amount(&egg, &mention("egg", Some(2.0), None)),
			(100.0, Unit::Gram, Some(Doubt::Unit))
		);
		egg.portions = ["small", "medium"]
			.map(|label| Portion {
				label: format!("1 {label}"),
				grams: 40.0,
			})
			.into();
		assert_eq!(
			amount(&egg, &mention("medium eggs", Some(2.0), None)),
			(2.0, Unit::Portion(1), None)
		);
		assert_eq!(
			amount(&egg, &mention("egg", Some(60.0), Some(Unit::Gram))),
			(60.0, Unit::Gram, None)
		);
		let mut said = mention("egg", Some(1.0), None);
		said.portion = Some("small".into());
		assert_eq!(amount(&egg, &said), (1.0, Unit::Portion(0), None));
		egg.portions.clear();
		egg.serving = Some(55.0);
		assert_eq!(
			amount(&egg, &mention("egg", Some(2.0), None)),
			(2.0, Unit::Serving, None)
		);
		assert_eq!(
			amount(&egg, &mention("egg", None, None)),
			(1.0, Unit::Serving, Some(Doubt::Amount))
		);
	}

	#[test]
	fn mentions_are_matched_and_the_unknown_ones_left_open() {
		let _turn = open_food_facts::TURN
			.lock()
			.unwrap_or_else(|error| error.into_inner());
		let (_directory, store) = store();
		let toast = Food {
			serving: Some(30.0),
			..food("Toast", Source::Custom)
		};
		store.save(&Saved::Food(toast)).unwrap();
		let mentions = vec![
			mention("toast", Some(2.0), None),
			mention("durian", None, None),
		];
		let (matches, problems) = resolve(&store, &unreachable(), mentions).unwrap();
		assert_eq!((matches[0].amount, matches[0].unit), (2.0, Unit::Serving));
		assert_eq!(matches[0].doubt, None);
		assert!(matches[1].food().is_none());
		assert_eq!(problems.len(), 2, "each problem once: {problems:?}");
		open_food_facts::forget_failure();
	}
}
