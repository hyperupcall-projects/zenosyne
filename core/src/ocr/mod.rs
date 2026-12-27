//! Text in photos, read on this device.
//!
//! This is [RapidOCR](https://github.com/RapidAI/RapidOCR) 3.10.1 (Apache-2.0)
//! in Rust: its models, run by ONNX Runtime, with its steps before and after
//! them and their settings. One model finds the lines of text ([`detect`]), one
//! tells which of them are upside down, and one reads them ([`recognize`]).
//! Nothing leaves the device.
//!
//! The models are PP-OCRv6, which RapidOCR uses by default. They read the
//! languages written in Latin letters, and Chinese and Japanese.
//! `scripts/fetch-ocr-models.sh` downloads them.
//!
//! ONNX Runtime is loaded when it is first needed. The Android app brings it
//! along. Elsewhere it is the one that is installed, or the file that
//! `ORT_DYLIB_PATH` names.

mod detect;
mod pixels;
mod recognize;

use image::RgbImage;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::sync::OnceLock;

/// The models, as they are in their files.
#[derive(Clone, Copy)]
pub struct Models<'a> {
	/// `PP-OCRv6_det_small.onnx`
	pub detect: &'a [u8],
	/// `ch_ppocr_mobile_v2.0_cls_mobile.onnx`
	pub turn: &'a [u8],
	/// `PP-OCRv6_rec_small.onnx`
	pub recognize: &'a [u8],
}

/// Some text that stands on one line.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
	pub text: String,
	/// How certain it is, up to 1.
	pub score: f32,
	/// Its corners in the picture, from the start of the text and clockwise as
	/// it is read. So they also tell which way it runs.
	pub corners: [(f32, f32); 4],
}

/// Text less certain than this is left out.
const LEAST_SCORE: f32 = 0.5;
/// The longest side that is looked at. More only takes longer.
const LONGEST: u32 = 2000;
const SHORTEST: u32 = 30;
/// More threads than a phone has fast cores make it slower.
const MOST_THREADS: usize = 4;

/// Loads ONNX Runtime, once.
fn runtime() -> Result<&'static Environment, String> {
	static STARTED: OnceLock<Result<Environment, String>> = OnceLock::new();
	STARTED
		.get_or_init(|| {
			let path = std::env::var_os("ORT_DYLIB_PATH")
				.filter(|path| !path.is_empty())
				.unwrap_or_else(|| {
					format!(
						"{}onnxruntime{}",
						std::env::consts::DLL_PREFIX,
						std::env::consts::DLL_SUFFIX
					)
					.into()
				});
			let environment = ort::init_from(&path).map_err(|error| {
				log::warn!("could not load ONNX Runtime: {error}");
				"Reading text in pictures needs ONNX Runtime, which is not installed.".to_owned()
			})?;
			environment
				.with_name("zenosyne")
				.with_telemetry(false)
				.build()
				.map_err(failed)
		})
		.as_ref()
		.map_err(Clone::clone)
}

fn failed(error: impl std::fmt::Display) -> String {
	log::warn!("could not read the text in a picture: {error}");
	"The text in the picture could not be read.".to_owned()
}

fn session(model: &[u8]) -> Result<Session, String> {
	let threads = std::thread::available_parallelism().map_or(1, usize::from);
	Session::builder(runtime()?)
		.map_err(failed)?
		.with_intra_threads(threads.min(MOST_THREADS))
		.map_err(failed)?
		.commit_from_memory(model)
		.map_err(failed)
}

/// Runs a model on pictures of the same size, and gives the shape of what it
/// says to `take`, with the numbers.
fn run<T>(
	session: &mut Session,
	[count, height, width]: [usize; 3],
	input: Vec<f32>,
	take: impl FnOnce(&[i64], &[f32]) -> T,
) -> Result<T, String> {
	let input = Tensor::from_array(([count, 3, height, width], input)).map_err(failed)?;
	let output = session.run(ort::inputs![input]).map_err(failed)?;
	let (shape, numbers) = output[0].try_extract_tensor::<f32>().map_err(failed)?;
	Ok(take(shape, numbers))
}

/// The text in a picture, from the top down.
pub fn read(picture: &RgbImage, models: Models) -> Result<Vec<Line>, String> {
	let (width, height) = picture.dimensions();
	let scaled = pixels::within(picture, SHORTEST, LONGEST);
	let picture = scaled.as_ref().unwrap_or(picture);
	let boxes = detect::lines(picture, &mut session(models.detect)?)?;
	if boxes.is_empty() {
		return Ok(Vec::new());
	}
	let lines = recognize::read(
		picture,
		boxes,
		&mut session(models.turn)?,
		&mut session(models.recognize)?,
	)?;
	let (across, down) = (
		width as f32 / picture.width() as f32,
		height as f32 / picture.height() as f32,
	);
	Ok(lines
		.into_iter()
		.filter(|line| line.score >= LEAST_SCORE && !line.text.trim().is_empty())
		.map(|line| Line {
			corners: line.corners.map(|(x, y)| (x * across, y * down)),
			..line
		})
		.collect())
}

#[cfg(test)]
mod tests;
