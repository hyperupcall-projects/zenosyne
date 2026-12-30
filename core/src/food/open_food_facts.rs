// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `off_data_source.dart`,
// `off_product_dto.dart`, `off_const.dart` and `products_repository.dart`.

//! Packaged products, from Open Food Facts (<https://openfoodfacts.org>).
//!
//! The data is available under the Open Database License, and the app says so
//! wherever it shows it. The database allows 10 searches and 15 products a
//! minute, so a search is only sent when asked for, never while typing.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::http::{Failure, Limit, get};
use super::item::{Food, Source};
use super::nutrients::{Nutrients, number};

pub const NAME: &str = "Open Food Facts";
pub const URL: &str = "https://world.openfoodfacts.org";
/// The attribution its license asks for.
pub const ATTRIBUTION: &str =
	"Contains data from Open Food Facts, available under the Open Database License.";

const SEARCH_URL: &str = "https://search.openfoodfacts.org";
/// How many results are asked for, and how many of the best are kept.
const ASKED: usize = 100;
const KEPT: usize = 25;
/// Weighs a result's place against its popularity. Higher values let
/// popularity decide more.
const FUSION: f64 = 10.0;
/// How long the older search is used after the newer one failed.
const COOLDOWN: Duration = Duration::from_secs(5 * 60);

const NAMES: [&str; 11] = [
	"product_name_en",
	"product_name",
	"product_name_de",
	"product_name_fr",
	"product_name_es",
	"product_name_it",
	"product_name_cs",
	"product_name_sk",
	"product_name_tr",
	"product_name_uk",
	"product_name_hu",
];
const SEARCH_FIELDS: &str =
	"code,brands,url,image_front_thumb_url,image_front_url,quantity,nutriments,popularity_key";
const PRODUCT_FIELDS: &str = "code,brands,url,image_front_thumb_url,image_front_url,quantity,serving_quantity,serving_quantity_unit,serving_size,nutriments";

static SEARCHES: Limit = Limit::new(10, Duration::from_secs(60));
static PRODUCTS: Limit = Limit::new(15, Duration::from_secs(60));
static FAILED: Mutex<Option<Instant>> = Mutex::new(None);

/// Where to ask, so tests can answer themselves.
#[derive(Debug, Clone)]
pub struct Servers {
	pub search: String,
	pub products: String,
}

impl Default for Servers {
	fn default() -> Self {
		Self {
			search: SEARCH_URL.into(),
			products: URL.into(),
		}
	}
}

fn fields(others: &str) -> String {
	format!("{},{others}", NAMES.join(","))
}

fn text(value: &Value) -> String {
	match value {
		Value::String(text) => text.trim().to_owned(),
		// The newer search lists brands; the older one joins them.
		Value::Array(parts) => parts
			.iter()
			.filter_map(Value::as_str)
			.map(str::trim)
			.filter(|part| !part.is_empty())
			.collect::<Vec<_>>()
			.join(", "),
		Value::Number(number) => number.to_string(),
		_ => String::new(),
	}
}

fn web_address(value: &Value) -> String {
	let address = text(value);
	if address.starts_with("https://") {
		address
	} else if let Some(rest) = address.strip_prefix("http://") {
		format!("https://{rest}")
	} else {
		String::new()
	}
}

/// Whether an amount such as "330 ml" is a volume, if it says.
fn is_volume(amount: &str) -> Option<bool> {
	amount
		.to_lowercase()
		.split(|c: char| !c.is_alphabetic())
		.rev()
		.find_map(|word| match word {
			"ml" | "cl" | "dl" | "l" => Some(true),
			"g" | "kg" | "mg" => Some(false),
			_ => None,
		})
}

/// A product as the database describes it, or `None` without a name.
fn food(product: &Value, partial: bool) -> Option<Food> {
	let name = NAMES
		.iter()
		.map(|name| text(&product[*name]))
		.find(|name| !name.is_empty())?;
	let serving_label = text(&product["serving_size"]);
	let liquid = is_volume(&text(&product["serving_quantity_unit"]))
		.or_else(|| is_volume(&serving_label))
		.or_else(|| is_volume(&text(&product["quantity"])))
		.unwrap_or(false);
	let code = text(&product["code"]);
	let url = web_address(&product["url"]);
	Some(Food {
		url: if url.is_empty() && !code.is_empty() {
			format!("{URL}/product/{code}")
		} else {
			url
		},
		code,
		name,
		brand: text(&product["brands"]),
		image: [
			&product["image_front_thumb_url"],
			&product["image_front_url"],
		]
		.into_iter()
		.map(web_address)
		.find(|image| !image.is_empty())
		.unwrap_or_default(),
		source: Source::OpenFoodFacts,
		liquid,
		serving: number(&product["serving_quantity"]).filter(|amount| *amount > 0.0),
		serving_label,
		portions: Vec::new(),
		partial,
		unweighed: false,
		per_100: Nutrients::from_open_food_facts(&product["nutriments"]),
	})
}

/// Orders results by how well they match and how often the product is
/// scanned, with records whose energy fits their macros first.
fn fused(products: &[Value]) -> Vec<Food> {
	struct Candidate {
		food: Food,
		place: usize,
		popularity: f64,
	}
	let mut candidates: Vec<Candidate> = products
		.iter()
		.enumerate()
		.filter(|(_, product)| product["nutriments"].is_object())
		.filter_map(|(place, product)| {
			let food = food(product, true)?;
			food.per_100.is_consistent().then(|| Candidate {
				food,
				place,
				popularity: number(&product["popularity_key"]).unwrap_or(0.0),
			})
		})
		.collect();
	candidates.sort_by(|a, b| b.popularity.total_cmp(&a.popularity));
	let mut scored: Vec<(bool, f64, Food)> = candidates
		.into_iter()
		.enumerate()
		.map(|(popular, candidate)| {
			let score = 1.0 / (FUSION + candidate.place as f64) + 1.0 / (FUSION + popular as f64);
			let doubtful = !candidate.food.per_100.energy_matches_macros();
			(doubtful, score, candidate.food)
		})
		.collect();
	scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
	scored
		.into_iter()
		.take(KEPT)
		.map(|(_, _, food)| food)
		.collect()
}

/// Products matching `query`, best first.
pub fn search(servers: &Servers, query: &str) -> Result<Vec<Food>, Failure> {
	SEARCHES.take()?;
	let query = urlencoding::encode(query.trim());
	let fields = fields(SEARCH_FIELDS);
	let cooling = FAILED
		.lock()
		.is_ok_and(|failed| failed.is_some_and(|at| at.elapsed() < COOLDOWN));
	if !cooling {
		let url = format!(
			"{}/search?q={query}&fields={fields}&langs=en&page_size={ASKED}&page=1",
			servers.search
		);
		match get(&url, &[]) {
			Ok(answer) => {
				return Ok(fused(
					answer["hits"].as_array().map_or(&[][..], Vec::as_slice),
				));
			}
			Err(failure) => {
				log::warn!(
					"the newer Open Food Facts search failed ({failure:?}); using the older one"
				);
				if let Ok(mut failed) = FAILED.lock() {
					*failed = Some(Instant::now());
				}
			}
		}
	}
	let url = format!(
		"{}/cgi/search.pl?search_terms={query}&search_simple=1&action=process&json=true&fields={fields}&page_size={ASKED}&page=1",
		servers.products
	);
	let answer = get(&url, &[])?;
	Ok(fused(
		answer["products"].as_array().map_or(&[][..], Vec::as_slice),
	))
}

/// The product with this barcode, or `None` when nobody has added it.
pub fn product(servers: &Servers, barcode: &str) -> Result<Option<Food>, Failure> {
	let record = record(servers, barcode, &fields(PRODUCT_FIELDS))?;
	Ok(record
		.and_then(|record| food(&record, false))
		.map(|mut food| {
			if food.code.is_empty() {
				food.code = barcode.to_owned();
			}
			food
		}))
}

/// These fields of a product as the database has them, or `None` when nobody
/// has added it.
pub(super) fn record(
	servers: &Servers,
	barcode: &str,
	fields: &str,
) -> Result<Option<Value>, Failure> {
	PRODUCTS.take()?;
	let url = format!(
		"{}/api/v2/product/{}?fields={fields}",
		servers.products,
		urlencoding::encode(barcode),
	);
	match get(&url, &[]) {
		Ok(answer) if answer["status"].as_i64() == Some(0) => Ok(None),
		Ok(mut answer) => Ok(Some(answer["product"].take())),
		Err(Failure::Status(404)) => Ok(None),
		Err(failure) => Err(failure),
	}
}

/// Forgets that the newer search failed.
#[cfg(test)]
pub(super) fn forget_failure() {
	*FAILED.lock().unwrap() = None;
}

/// Tests that ask share the counters above, so they take turns.
#[cfg(test)]
pub(super) static TURN: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
	use super::super::http::serve;
	use super::*;
	use serde_json::json;

	fn product_json(code: &str, name: &str, popularity: u32, kcal: f64) -> Value {
		json!({
			"code": code, "product_name": name, "brands": ["Acme", " "],
			"popularity_key": popularity,
			"nutriments": {"energy-kcal_100g": kcal, "carbohydrates_100g": 25.0, "fat_100g": 0.0, "proteins_100g": 0.0},
		})
	}
	fn servers(search: &str, products: &str) -> Servers {
		Servers {
			search: search.into(),
			products: products.into(),
		}
	}

	#[test]
	fn a_product_keeps_its_serving_and_kind() {
		let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
		let (url, server) = serve(vec![
			(
				200,
				json!({"status": 1, "product": {
					"code": "7394376616228", "product_name": "Havredryck", "product_name_en": "Oat drink",
					"brands": "Oatly", "serving_quantity": "250", "serving_quantity_unit": "ml",
					"serving_size": "1 glass (250 ml)", "image_front_thumb_url": "http://images.example/a.jpg",
					"nutriments": {"energy-kcal_100g": 46, "calcium_100g": 0.12},
				}}),
			),
			(404, json!({"status": 0})),
			(200, json!({"status": 0})),
			(500, json!({})),
		]);
		let servers = servers("", &url);
		let food = product(&servers, "7394376616228").unwrap().unwrap();
		assert_eq!(
			(food.name.as_str(), food.brand.as_str()),
			("Oat drink", "Oatly")
		);
		assert!(food.liquid && !food.partial);
		assert_eq!(food.serving_amount(), Some(250.0));
		assert_eq!(food.per_100.calcium, Some(120.0));
		assert_eq!(food.image, "https://images.example/a.jpg");
		assert_eq!(product(&servers, "1").unwrap(), None);
		assert_eq!(product(&servers, "2").unwrap(), None);
		assert_eq!(product(&servers, "3"), Err(Failure::Status(500)));
		let requests = server.join().unwrap();
		assert!(requests[0].starts_with("GET /api/v2/product/7394376616228?fields="));
	}

	#[test]
	fn a_failed_search_falls_back_to_the_older_one() {
		let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
		forget_failure();
		let (newer, newer_server) = serve(vec![(502, json!({}))]);
		let listing = json!({"products": [product_json("1", "Cola", 5, 100.0)]});
		let (older, older_server) = serve(vec![(200, listing.clone()), (200, listing)]);
		let servers = servers(&newer, &older);
		assert_eq!(search(&servers, "cola & lime").unwrap().len(), 1);
		assert_eq!(
			search(&servers, "cola").unwrap().len(),
			1,
			"without the newer"
		);
		assert_eq!(newer_server.join().unwrap().len(), 1);
		assert!(older_server.join().unwrap()[0].contains("search_terms=cola%20%26%20lime&"));
		forget_failure();
	}

	#[test]
	fn results_weigh_popularity_and_leave_out_impossible_records() {
		let mut impossible = product_json("4", "Broken", 1000, 100.0);
		impossible["nutriments"]["fat_100g"] = json!(90.0);
		let nameless = json!({"code": "5", "nutriments": {}});
		let found = fused(&[
			product_json("1", "First", 1, 100.0),
			product_json("2", "Second", 900, 100.0),
			product_json("3", "Wrong energy", 950, 9.0),
			product_json("6", "Popular but far down", 500, 100.0),
			impossible,
			nameless,
		]);
		let codes: Vec<&str> = found.iter().map(|food| food.code.as_str()).collect();
		assert_eq!(codes, ["2", "1", "6", "3"]);
		assert_eq!(found[0].brand, "Acme");
		assert!(found[0].partial);
	}

	#[test]
	fn volumes_are_told_from_weights() {
		assert_eq!(is_volume("1 can (330 ml)"), Some(true));
		assert_eq!(is_volume("6 x 33 cl"), Some(true));
		assert_eq!(is_volume("500 g"), Some(false));
		assert_eq!(is_volume("one bag"), None);
	}
}
