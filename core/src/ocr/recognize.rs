//! What the lines say. After RapidOCR's `ch_ppocr_cls` and `ch_ppocr_rec`.

use super::{Line, pixels, run};
use image::{RgbImage, imageops};
use ort::session::Session;

/// How high a line is for the models.
const HEIGHT: u32 = 48;
/// How wide it is to tell whether it is upside down.
const TURN_WIDTH: u32 = 192;
/// From how sure on it is turned around.
const TURNED: f32 = 0.9;
/// The least a line is wide to be read.
const LEAST_WIDTH: f32 = 320.0;
/// How many lines are read together.
const BATCH: usize = 6;

type Corners = [(f32, f32); 4];

/// How wide a cut is when it is [`HEIGHT`] high.
fn width_of(cut: &RgbImage) -> f32 {
	HEIGHT as f32 * cut.width() as f32 / cut.height() as f32
}

/// Several cuts as one input, with what is left of their width empty.
fn batch(cuts: &[&RgbImage], width: u32) -> Vec<f32> {
	let sheet = 3 * (HEIGHT * width) as usize;
	let mut input = vec![0.0; sheet * cuts.len()];
	for (cut, into) in cuts.iter().zip(input.chunks_mut(sheet)) {
		let own = (width_of(cut).ceil() as u32).clamp(1, width);
		pixels::write(&pixels::resized(cut, own, HEIGHT), width as usize, into);
	}
	input
}

/// Which of the cuts are upside down.
fn turned(cuts: &[&RgbImage], session: &mut Session) -> Result<Vec<bool>, String> {
	// The middle of a long line is enough, and squeezed it could not be read.
	let middles: Vec<RgbImage> = cuts
		.iter()
		.map(|cut| {
			let keep = (cut.height() * TURN_WIDTH)
				.div_ceil(HEIGHT)
				.min(cut.width());
			imageops::crop_imm(*cut, (cut.width() - keep) / 2, 0, keep, cut.height()).to_image()
		})
		.collect();
	let middles: Vec<&RgbImage> = middles.iter().collect();
	let size = [cuts.len(), HEIGHT as usize, TURN_WIDTH as usize];
	run(session, size, batch(&middles, TURN_WIDTH), |_, scores| {
		scores
			.chunks(2)
			.map(|scores| scores[1] > scores[0] && scores[1] > TURNED)
			.collect()
	})
}

/// Turns the likeliest letter at each step into text. The model repeats a
/// letter for as long as it lasts, and says 0 between two.
fn text(steps: &[f32], letters: &[&str]) -> (String, f32) {
	let mut text = String::new();
	let (mut sum, mut count, mut last) = (0.0, 0, 0);
	for step in steps.chunks(letters.len() + 2) {
		let (best, likely) =
			step.iter()
				.enumerate()
				.fold((0, f32::MIN), |best, (index, likely)| {
					if *likely > best.1 {
						(index, *likely)
					} else {
						best
					}
				});
		if best != 0 && best != last {
			// The space comes after all letters.
			text.push_str(letters.get(best - 1).unwrap_or(&" "));
			sum += likely;
			count += 1;
		}
		last = best;
	}
	(text, sum / count.max(1) as f32)
}

/// Reads the lines at `boxes`.
pub fn read(
	picture: &RgbImage,
	boxes: Vec<Corners>,
	turn: &mut Session,
	recognize: &mut Session,
) -> Result<Vec<Line>, String> {
	let mut cuts: Vec<(usize, Corners, RgbImage)> = boxes
		.into_iter()
		.enumerate()
		.filter_map(|(index, corners)| {
			let cut = pixels::cut(picture, corners)?;
			let [a, b, c, d] = corners;
			// Text that runs down the picture.
			Some(if cut.height() as f32 >= 1.5 * cut.width() as f32 {
				(index, [b, c, d, a], imageops::rotate270(&cut))
			} else {
				(index, corners, cut)
			})
		})
		.collect();
	// Lines of about the same length waste the least when read together.
	cuts.sort_by(|a, b| width_of(&a.2).total_cmp(&width_of(&b.2)));
	for cuts in cuts.chunks_mut(BATCH) {
		let pictures: Vec<&RgbImage> = cuts.iter().map(|(.., cut)| cut).collect();
		let turned = turned(&pictures, turn)?;
		for ((_, corners, cut), turned) in cuts.iter_mut().zip(turned) {
			if turned {
				imageops::rotate180_in_place(cut);
				corners.rotate_left(2);
			}
		}
	}
	let alphabet = recognize
		.metadata()
		.ok()
		.and_then(|metadata| metadata.custom("character"))
		.ok_or_else(|| super::failed("the recognition model has no letters"))?;
	let letters: Vec<&str> = alphabet.lines().collect();
	let mut lines = Vec::with_capacity(cuts.len());
	for cuts in cuts.chunks(BATCH) {
		let pictures: Vec<&RgbImage> = cuts.iter().map(|(.., cut)| cut).collect();
		let width = pictures
			.iter()
			.map(|cut| width_of(cut))
			.fold(LEAST_WIDTH, f32::max) as u32;
		let size = [cuts.len(), HEIGHT as usize, width as usize];
		let read = run(recognize, size, batch(&pictures, width), |shape, likely| {
			let classes = letters.len() as i64 + 2;
			(shape.last() == Some(&classes)).then(|| {
				likely
					.chunks(likely.len() / cuts.len())
					.map(|steps| text(steps, &letters))
					.collect::<Vec<_>>()
			})
		})?
		.ok_or_else(|| super::failed("the recognition model has other letters"))?;
		for ((index, corners, _), (text, score)) in cuts.iter().zip(read) {
			lines.push((
				*index,
				Line {
					text,
					score,
					corners: *corners,
				},
			));
		}
	}
	lines.sort_by_key(|(index, _)| *index);
	Ok(lines.into_iter().map(|(_, line)| line).collect())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_letter_that_lasts_is_there_once() {
		let letters = ["a", "b"];
		// Nothing, "a", "b" and the space.
		let step = |best: usize| {
			let mut step = [0.0; 4];
			step[best] = 0.8;
			step
		};
		let steps: Vec<f32> = [1, 1, 0, 1, 2, 2, 3, 0, 2]
			.into_iter()
			.flat_map(step)
			.collect();
		let (text, score) = text(&steps, &letters);
		assert_eq!(text, "aab b");
		assert!((score - 0.8).abs() < 1e-6);
	}
}
