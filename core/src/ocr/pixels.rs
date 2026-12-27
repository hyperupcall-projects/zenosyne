//! Scaling and straightening pictures, with the same samples OpenCV takes: the
//! models were trained on those.

use image::{Rgb, RgbImage};

/// Scales a picture whose sides are out of bounds, to a multiple of 32.
pub fn within(picture: &RgbImage, shortest: u32, longest: u32) -> Option<RgbImage> {
	let (width, height) = picture.dimensions();
	let (long, short) = (width.max(height) as f32, width.min(height) as f32);
	let ratio = if long > longest as f32 {
		longest as f32 / long
	} else if short < shortest as f32 {
		shortest as f32 / short
	} else {
		return None;
	};
	// Halved first, or most of a large photo's pixels would not count at all.
	let mut halved = None;
	while halved.as_ref().unwrap_or(picture).width() as f32 >= 2.0 * width as f32 * ratio {
		halved = Some(half(halved.as_ref().unwrap_or(picture)));
	}
	let (width, height) = by_32(width, height, ratio);
	Some(resized(halved.as_ref().unwrap_or(picture), width, height))
}

/// The nearest size with both sides a multiple of 32, as the models need.
pub fn by_32(width: u32, height: u32, ratio: f32) -> (u32, u32) {
	let round = |side: u32| {
		let side = (side as f32 * ratio).floor();
		((side / 32.0).round_ties_even() as u32 * 32).max(32)
	};
	(round(width), round(height))
}

fn half(picture: &RgbImage) -> RgbImage {
	RgbImage::from_fn(
		(picture.width() / 2).max(1),
		(picture.height() / 2).max(1),
		|x, y| {
			let mut sum = [0u16; 3];
			for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
				let x = (2 * x + dx).min(picture.width() - 1);
				let y = (2 * y + dy).min(picture.height() - 1);
				for (sum, one) in sum.iter_mut().zip(picture.get_pixel(x, y).0) {
					*sum += u16::from(one);
				}
			}
			Rgb(sum.map(|sum| (sum / 4) as u8))
		},
	)
}

/// Scales between the nearest pixels.
pub fn resized(picture: &RgbImage, width: u32, height: u32) -> RgbImage {
	if picture.dimensions() == (width, height) {
		return picture.clone();
	}
	let samples = |from: u32, to: u32| -> Vec<(u32, u32, f32)> {
		let scale = from as f32 / to as f32;
		(0..to)
			.map(|at| {
				let at = ((at as f32 + 0.5) * scale - 0.5).clamp(0.0, (from - 1) as f32);
				let first = at.floor();
				let next = (first as u32 + 1).min(from - 1);
				(first as u32, next, at - first)
			})
			.collect()
	};
	let across = samples(picture.width(), width);
	let down = samples(picture.height(), height);
	RgbImage::from_fn(width, height, |x, y| {
		let (left, right, to_right) = across[x as usize];
		let (top, bottom, to_bottom) = down[y as usize];
		let [a, b] = [top, bottom].map(|row| {
			let (left, right) = (picture.get_pixel(left, row), picture.get_pixel(right, row));
			[0, 1, 2].map(|channel| {
				let (left, right) = (f32::from(left[channel]), f32::from(right[channel]));
				left + (right - left) * to_right
			})
		});
		Rgb([0, 1, 2]
			.map(|channel| (a[channel] + (b[channel] - a[channel]) * to_bottom).round() as u8))
	})
}

/// The part of a picture between four corners, straightened. `None` when there
/// is no room between them.
pub fn cut(picture: &RgbImage, corners: [(f32, f32); 4]) -> Option<RgbImage> {
	let [a, b, c, d] = corners;
	let length = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
	let width = length(a, b).max(length(c, d)) as u32;
	let height = length(a, d).max(length(b, c)) as u32;
	if width == 0 || height == 0 {
		return None;
	}
	let map = perspective(width as f64, height as f64, corners)?;
	Some(RgbImage::from_fn(width, height, |x, y| {
		let (x, y) = (f64::from(x), f64::from(y));
		let depth = map[6] * x + map[7] * y + 1.0;
		cubic(
			picture,
			((map[0] * x + map[1] * y + map[2]) / depth) as f32,
			((map[3] * x + map[4] * y + map[5]) / depth) as f32,
		)
	}))
}

/// What takes the corners of a rectangle to `corners`.
fn perspective(width: f64, height: f64, corners: [(f32, f32); 4]) -> Option<[f64; 8]> {
	let from = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
	let mut rows = Vec::with_capacity(8);
	for ((x, y), (to_x, to_y)) in from.into_iter().zip(corners) {
		let (to_x, to_y) = (f64::from(to_x), f64::from(to_y));
		rows.push([x, y, 1.0, 0.0, 0.0, 0.0, -x * to_x, -y * to_x, to_x]);
		rows.push([0.0, 0.0, 0.0, x, y, 1.0, -x * to_y, -y * to_y, to_y]);
	}
	for column in 0..8 {
		let pivot =
			(column..8).max_by(|a, b| rows[*a][column].abs().total_cmp(&rows[*b][column].abs()))?;
		rows.swap(column, pivot);
		let lead = rows[column];
		if lead[column].abs() < 1e-9 {
			return None;
		}
		for (index, row) in rows.iter_mut().enumerate() {
			if index != column {
				let share = row[column] / lead[column];
				for (one, lead) in row.iter_mut().zip(lead) {
					*one -= share * lead;
				}
			}
		}
	}
	let mut map = [0.0; 8];
	for (index, one) in map.iter_mut().enumerate() {
		*one = rows[index][8] / rows[index][index];
	}
	Some(map)
}

/// The color between the sixteen nearest pixels.
fn cubic(picture: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
	const SHARPNESS: f32 = -0.75;
	let weights = |part: f32| -> [f32; 4] {
		let near = |t: f32| ((SHARPNESS + 2.0) * t - (SHARPNESS + 3.0)) * t * t + 1.0;
		let far = |t: f32| {
			((SHARPNESS * t - 5.0 * SHARPNESS) * t + 8.0 * SHARPNESS) * t - 4.0 * SHARPNESS
		};
		[
			far(part + 1.0),
			near(part),
			near(1.0 - part),
			far(2.0 - part),
		]
	};
	let (left, top) = (x.floor(), y.floor());
	let (across, down) = (weights(x - left), weights(y - top));
	let side = |at: f32, step: usize, size: u32| {
		(at as i64 + step as i64 - 1).clamp(0, i64::from(size) - 1) as u32
	};
	let mut sum = [0.0f32; 3];
	for (step_y, down) in down.into_iter().enumerate() {
		let row = side(top, step_y, picture.height());
		for (step_x, across) in across.into_iter().enumerate() {
			let pixel = picture.get_pixel(side(left, step_x, picture.width()), row);
			for (sum, one) in sum.iter_mut().zip(pixel.0) {
				*sum += f32::from(one) * across * down;
			}
		}
	}
	Rgb(sum.map(|one| one.round().clamp(0.0, 255.0) as u8))
}

/// Writes a picture the way the models want it, from -1 to 1, one color after
/// the other and blue first, into a sheet that is `sheet` wide and may be wider.
pub fn write(picture: &RgbImage, sheet: usize, into: &mut [f32]) {
	let size = sheet * picture.height() as usize;
	for (x, y, pixel) in picture.enumerate_pixels() {
		let at = y as usize * sheet + x as usize;
		for (color, one) in pixel.0.into_iter().rev().enumerate() {
			into[color * size + at] = f32::from(one) / 127.5 - 1.0;
		}
	}
}
