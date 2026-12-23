// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`):
// `meal_relevance_ranker.dart`, `resolver_relevance.dart`,
// `soft_text_score.dart` and `backend_title.dart`.

//! Which foods answer a search best.
//!
//! The person's own foods always come first. Search results are ranked by
//! [`relevance`], which wants words to match. Matching a food named in a text
//! or photo uses [`likeness`], which also counts words that share a start, so
//! that "eggs" finds "Egg, whole".

use std::collections::{BTreeSet, HashMap, HashSet};

use super::item::{Food, Source};

/// A match in the brand counts for less than one in the name.
const BRAND_WEIGHT: f64 = 0.6;
/// A complete record is worth slightly more than a search result.
const COMPLETE_BONUS: f64 = 0.03;
/// A food whose serving is unknown cannot answer "2 eggs".
const UNCOUNTABLE_PENALTY: f64 = 0.15;
/// Below this, the match found for a mention is marked as uncertain.
pub const UNCERTAIN: f64 = 0.45;

type Words = BTreeSet<String>;

fn normalize(text: &str) -> String {
	text.split_whitespace()
		.collect::<Vec<_>>()
		.join(" ")
		.to_lowercase()
}

fn words(text: &str) -> Words {
	text.to_lowercase()
		.split(|c: char| !c.is_alphanumeric())
		.filter(|word| !word.is_empty())
		.map(str::to_owned)
		.collect()
}

/// USDA names put the food first and describe it after a comma: "Milk, whole,
/// 3.25% milkfat". The description only counts where the search mentions it.
fn name_and_details(food: &Food) -> (&str, &str) {
	match food.name.split_once(',') {
		Some((title, details)) if food.source == Source::Usda && !title.trim().is_empty() => {
			(title.trim(), details.trim())
		}
		_ => (&food.name, ""),
	}
}

fn combined(food: &Food, name: f64, brand: f64) -> f64 {
	let score = name.max(brand * BRAND_WEIGHT);
	let bonus = if food.partial { 0.0 } else { COMPLETE_BONUS };
	(score + bonus).clamp(0.0, 1.0)
}

/// How well `food` answers a search for `query`, from 0 to 1.
pub fn relevance(food: &Food, query: &str) -> f64 {
	let query = normalize(query);
	if query.is_empty() {
		return 0.0;
	}
	let (name, details) = name_and_details(food);
	combined(
		food,
		text_relevance(name, details, &query),
		text_relevance(&food.brand, "", &query),
	)
}

fn text_relevance(text: &str, details: &str, query: &str) -> f64 {
	let text = normalize(text);
	if text.is_empty() {
		return 0.0;
	}
	if text == query {
		return 1.0;
	}
	let wanted = words(query);
	let mut found = words(&text);
	found.extend(words(details).intersection(&wanted).cloned());
	let shared = found.intersection(&wanted).count();
	let overlap = 2.0 * shared as f64 / (found.len() + wanted.len()).max(1) as f64;
	let contains = if text.contains(query) { 0.2 } else { 0.0 };
	let starts = if text.starts_with(query) { 0.15 } else { 0.0 };
	(overlap + contains + starts).clamp(0.0, 0.9)
}

fn key(food: &Food) -> String {
	let code = if food.code.is_empty() {
		&food.name
	} else {
		&food.code
	};
	format!("{:?}:{code}", food.source)
}

/// Drops repeats of the same record, keeping the first.
pub fn unique(foods: Vec<Food>) -> Vec<Food> {
	let mut seen = HashSet::new();
	foods
		.into_iter()
		.filter(|food| seen.insert(key(food)))
		.collect()
}

fn sorted_by_score(foods: Vec<Food>, score: impl Fn(&Food) -> f64) -> Vec<Food> {
	let mut scored: Vec<(f64, Food)> = foods.into_iter().map(|food| (score(&food), food)).collect();
	scored.sort_by(|a, b| b.0.total_cmp(&a.0));
	scored.into_iter().map(|(_, food)| food).collect()
}

/// Everything found for `query`, best first, without repeats. Products with
/// the same name and brand, which Open Food Facts has many of, become one.
pub fn ranked(foods: Vec<Food>, query: &str) -> Vec<Food> {
	let (own, rest): (Vec<_>, Vec<_>) = unique(foods)
		.into_iter()
		.partition(|food| food.source.is_own());
	let mut kept: Vec<Food> = Vec::new();
	let mut by_name: HashMap<String, usize> = HashMap::new();
	for food in rest {
		if food.source != Source::OpenFoodFacts || food.name.trim().is_empty() {
			kept.push(food);
			continue;
		}
		let name = format!("{}|{}", normalize(&food.name), normalize(&food.brand));
		match by_name.get(&name) {
			Some(&index) => {
				if relevance(&food, query) > relevance(&kept[index], query) {
					kept[index] = food;
				}
			}
			None => {
				by_name.insert(name, kept.len());
				kept.push(food);
			}
		}
	}
	let mut result = sorted_by_score(own, |food| relevance(food, query));
	result.extend(sorted_by_score(kept, |food| relevance(food, query)));
	result
}

/// How alike two words are, by how much of their start they share.
fn word_likeness(a: &str, b: &str) -> f64 {
	if a == b {
		return 1.0;
	}
	let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
	if a.iter()
		.chain(&b)
		.any(|c| matches!(c, '\u{3040}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'))
	{
		let pairs = |word: &[char]| -> HashSet<Vec<char>> {
			if word.len() < 2 {
				HashSet::from([word.to_vec()])
			} else {
				word.windows(2).map(<[char]>::to_vec).collect()
			}
		};
		let (a, b) = (pairs(&a), pairs(&b));
		return 2.0 * a.intersection(&b).count() as f64 / (a.len() + b.len()) as f64;
	}
	let shared = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
	if shared < a.len().min(b.len()).min(3) {
		return 0.0;
	}
	shared as f64 / a.len().max(b.len()) as f64
}

fn best(word: &str, among: &Words) -> f64 {
	among
		.iter()
		.map(|other| word_likeness(word, other))
		.fold(0.0, f64::max)
}

fn text_likeness(text: &str, details: &str, wanted: &Words) -> f64 {
	let mut found = words(text);
	if found.is_empty() || wanted.is_empty() {
		return 0.0;
	}
	let named: Vec<String> = words(details)
		.into_iter()
		.filter(|detail| {
			wanted
				.iter()
				.any(|word| word_likeness(word, detail) > best(word, &found))
		})
		.collect();
	found.extend(named);
	let sum = |from: &Words, among: &Words| from.iter().map(|word| best(word, among)).sum::<f64>();
	(sum(wanted, &found) + sum(&found, wanted)) / (wanted.len() + found.len()) as f64
}

/// How well `food` matches what a text or photo mentioned, from 0 to 1.
pub fn likeness(food: &Food, query: &str) -> f64 {
	let wanted = words(query);
	let (name, details) = name_and_details(food);
	combined(
		food,
		text_likeness(name, details, &wanted),
		text_likeness(&food.brand, "", &wanted),
	)
}

/// Candidates for a mention, best first. `counted` is for one like "2 eggs",
/// which needs a food that says what one of it weighs.
pub fn candidates(foods: Vec<Food>, query: &str, counted: bool) -> Vec<Food> {
	let score = |food: &Food| {
		let countable = food.serving_amount().is_some() || !food.portions.is_empty();
		likeness(food, query)
			- if counted && !countable {
				UNCOUNTABLE_PENALTY
			} else {
				0.0
			}
	};
	let (own, rest): (Vec<_>, Vec<_>) = unique(foods)
		.into_iter()
		.partition(|food| food.source.is_own());
	let sorted = |foods: Vec<Food>| {
		let mut foods = sorted_by_score(foods, score);
		// Between equals, the plainer name.
		foods.sort_by(|a, b| {
			score(b)
				.total_cmp(&score(a))
				.then_with(|| a.name.chars().count().cmp(&b.name.chars().count()))
		});
		foods
	};
	let mut result = sorted(own);
	// An own food that only shares a letter or two is no answer.
	result.retain(|food| likeness(food, query) >= UNCERTAIN);
	result.extend(sorted(rest));
	result
}

#[cfg(test)]
mod tests {
	use super::*;

	fn food(name: &str, source: Source) -> Food {
		Food {
			code: name.to_owned(),
			name: name.to_owned(),
			source,
			..Default::default()
		}
	}
	fn names(foods: &[Food]) -> Vec<&str> {
		foods.iter().map(|food| food.name.as_str()).collect()
	}

	#[test]
	fn own_foods_come_first_and_better_matches_before_worse() {
		let foods = vec![
			food("Chocolate milk drink", Source::OpenFoodFacts),
			food("Milk", Source::OpenFoodFacts),
			food("My oat milk", Source::Custom),
			food("Milk, whole", Source::Usda),
		];
		assert_eq!(
			names(&ranked(foods, "milk")),
			["My oat milk", "Milk", "Milk, whole", "Chocolate milk drink"]
		);
	}

	#[test]
	fn the_same_product_is_listed_once() {
		let mut second = food("Oat Drink", Source::OpenFoodFacts);
		second.code = "2".into();
		let mut other_brand = second.clone();
		other_brand.code = "3".into();
		other_brand.brand = "Oatly".into();
		let foods = vec![
			food("oat  drink", Source::OpenFoodFacts),
			second.clone(),
			second,
			other_brand,
		];
		assert_eq!(ranked(foods, "oat drink").len(), 2);
	}

	#[test]
	fn usda_details_count_only_when_asked_for() {
		let whole = food("Milk, whole, 3.25% milkfat", Source::Usda);
		let skim = food("Milk, nonfat, fluid", Source::Usda);
		assert!(relevance(&whole, "milk") == relevance(&skim, "milk"));
		assert!(relevance(&whole, "whole milk") > relevance(&skim, "whole milk"));
		assert!(likeness(&skim, "nonfat milk") > likeness(&whole, "nonfat milk"));
	}

	#[test]
	fn a_mention_matches_words_that_start_alike() {
		let egg = food("Egg, whole, raw", Source::Usda);
		let eggplant = food("Eggplant, raw", Source::Usda);
		assert!(likeness(&egg, "eggs") >= UNCERTAIN);
		assert!(likeness(&egg, "eggs") > likeness(&eggplant, "eggs"));
		assert_eq!(likeness(&egg, "toast"), COMPLETE_BONUS);
	}

	#[test]
	fn a_count_prefers_a_food_that_can_be_counted() {
		let loose = food("Egg", Source::OpenFoodFacts);
		let mut boxed = food("Egg, boxed", Source::Usda);
		boxed.serving = Some(60.0);
		let foods = vec![boxed, loose];
		assert_eq!(candidates(foods.clone(), "egg", false)[0].name, "Egg");
		assert_eq!(candidates(foods, "egg", true)[0].name, "Egg, boxed");
	}

	#[test]
	fn an_unrelated_own_food_is_not_an_answer() {
		let foods = vec![
			food("Grandma's soup", Source::Recipe),
			food("Toast", Source::Usda),
		];
		assert_eq!(names(&candidates(foods, "toast", false)), ["Toast"]);
	}
}
