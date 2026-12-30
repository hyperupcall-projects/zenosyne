//! Where the lines of text are. After RapidOCR's `ch_ppocr_det`: a model says
//! of each pixel how likely it is inside a line, and what hangs together is one.

use super::pixels;
use image::RgbImage;
use ort::session::Session;

/// A smaller picture is made larger, until its short side is this long.
pub const SIDE: u32 = 736;
/// From how likely on a pixel belongs to a line.
const LIKELY: f32 = 0.3;
/// The least a line has to have on average.
const LEAST: f32 = 0.5;
/// The model marks the middle of a line. This is how much is added around it,
/// for its area and outline.
const GROWTH: f32 = 1.6;
const MOST_LINES: usize = 1000;

type Point = (f32, f32);

/// A box around a line, which may be tilted.
#[derive(Debug, Clone, Copy)]
struct Tilted {
	center: Point,
	/// Which way its first side runs, one long.
	along: Point,
	/// Half of its sides.
	half: (f32, f32),
}

impl Tilted {
	fn corners(self) -> [Point; 4] {
		let ((x, y), (dx, dy), (w, h)) = (self.center, self.along, self.half);
		[(-w, -h), (w, -h), (w, h), (-w, h)]
			.map(|(a, b)| (x + a * dx - b * dy, y + a * dy + b * dx))
	}

	/// The smallest box around these points.
	fn around(points: &[Point]) -> Self {
		let hull = hull(points);
		let mut best = None::<(f32, Self)>;
		for (index, from) in hull.iter().enumerate() {
			let to = hull[(index + 1) % hull.len()];
			let (dx, dy) = (to.0 - from.0, to.1 - from.1);
			let length = dx.hypot(dy);
			let along = if length > 0.0 {
				(dx / length, dy / length)
			} else {
				(1.0, 0.0)
			};
			let mut range = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
			for (x, y) in &hull {
				let (a, b) = (x * along.0 + y * along.1, y * along.0 - x * along.1);
				range = [
					range[0].min(a),
					range[1].max(a),
					range[2].min(b),
					range[3].max(b),
				];
			}
			let (w, h) = (range[1] - range[0], range[3] - range[2]);
			if best.is_none_or(|(area, _)| w * h < area) {
				let (a, b) = ((range[0] + range[1]) / 2.0, (range[2] + range[3]) / 2.0);
				let center = (a * along.0 - b * along.1, a * along.1 + b * along.0);
				let half = (w / 2.0, h / 2.0);
				best = Some((
					w * h,
					Self {
						center,
						along,
						half,
					},
				));
			}
		}
		best.map_or(
			Self {
				center: (0.0, 0.0),
				along: (1.0, 0.0),
				half: (0.0, 0.0),
			},
			|(_, tilted)| tilted,
		)
	}

	fn shortest(self) -> f32 {
		2.0 * self.half.0.min(self.half.1)
	}

	fn grown(self) -> Self {
		let (w, h) = (2.0 * self.half.0, 2.0 * self.half.1);
		let more = GROWTH * w * h / (2.0 * (w + h));
		Self {
			half: (self.half.0 + more, self.half.1 + more),
			..self
		}
	}

	/// How likely the pixels inside are on average.
	fn score(self, map: &Map) -> f32 {
		let corners = self.corners();
		let range = |of: fn(&Point) -> f32, size: usize| {
			let all = corners.iter().map(of);
			let low = all.clone().fold(f32::MAX, f32::min).floor().max(0.0);
			let high = all.fold(f32::MIN, f32::max).ceil().min(size as f32 - 1.0);
			low as usize..=high.max(0.0) as usize
		};
		let (mut sum, mut count) = (0.0, 0);
		for y in range(|point| point.1, map.height) {
			for x in range(|point| point.0, map.width) {
				let (dx, dy) = (x as f32 - self.center.0, y as f32 - self.center.1);
				let a = dx * self.along.0 + dy * self.along.1;
				let b = dy * self.along.0 - dx * self.along.1;
				if a.abs() <= self.half.0 + 0.5 && b.abs() <= self.half.1 + 0.5 {
					sum += map.likely[y * map.width + x];
					count += 1;
				}
			}
		}
		sum / count.max(1) as f32
	}
}

/// The outermost points, in order around the rest.
fn hull(points: &[Point]) -> Vec<Point> {
	let mut points = points.to_vec();
	points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
	points.dedup();
	if points.len() < 3 {
		return points;
	}
	let side = |mut points: Box<dyn Iterator<Item = &Point> + '_>| {
		let mut side: Vec<Point> = Vec::new();
		for point in points.by_ref() {
			while let [.., a, b] = side[..]
				&& (b.0 - a.0) * (point.1 - a.1) - (b.1 - a.1) * (point.0 - a.0) <= 0.0
			{
				side.pop();
			}
			side.push(*point);
		}
		side.pop();
		side
	};
	let mut hull = side(Box::new(points.iter()));
	hull.extend(side(Box::new(points.iter().rev())));
	hull
}

/// How likely each pixel is part of a line.
struct Map {
	width: usize,
	height: usize,
	likely: Vec<f32>,
}

impl Map {
	/// The edges of each patch of likely pixels that touch.
	fn patches(&self) -> Vec<Vec<Point>> {
		let (width, height) = (self.width, self.height);
		// Each pixel also counts for the next ones, which joins what nearly
		// touches.
		let marked = |x: usize, y: usize| {
			[(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(dx, dy)| {
				x >= *dx && y >= *dy && self.likely[(y - dy) * width + x - dx] > LIKELY
			})
		};
		let mut open: Vec<bool> = (0..width * height)
			.map(|at| marked(at % width, at / width))
			.collect();
		let mut patches = Vec::new();
		let mut next = Vec::new();
		for start in 0..open.len() {
			if !std::mem::take(&mut open[start]) {
				continue;
			}
			next.push(start);
			// The ends of each row are enough for the outline.
			let mut ends = std::collections::BTreeMap::<usize, (usize, usize)>::new();
			while let Some(at) = next.pop() {
				let (x, y) = (at % width, at / width);
				let row = ends.entry(y).or_insert((x, x));
				*row = (row.0.min(x), row.1.max(x));
				for y in y.saturating_sub(1)..=(y + 1).min(height - 1) {
					for x in x.saturating_sub(1)..=(x + 1).min(width - 1) {
						if std::mem::take(&mut open[y * width + x]) {
							next.push(y * width + x);
						}
					}
				}
			}
			patches.push(
				ends.into_iter()
					.flat_map(|(y, (left, right))| {
						[(left as f32, y as f32), (right as f32, y as f32)]
					})
					.collect(),
			);
		}
		patches
	}
}

/// The corners from the top left and clockwise.
fn ordered(mut corners: [Point; 4]) -> [Point; 4] {
	corners.sort_by(|a, b| a.0.total_cmp(&b.0));
	let [mut a, mut d, mut b, mut c] = corners;
	if a.1 > d.1 {
		(a, d) = (d, a);
	}
	if b.1 > c.1 {
		(b, c) = (c, b);
	}
	[a, b, c, d]
}

/// The corners of each line of text in a picture, from the top down. Its short
/// side is made at least `side` long.
pub fn lines(
	picture: &RgbImage,
	session: &mut Session,
	side: u32,
) -> Result<Vec<[Point; 4]>, String> {
	let (width, height) = picture.dimensions();
	let ratio = (side as f32 / width.min(height) as f32).max(1.0);
	let (scaled_width, scaled_height) = pixels::by_32(width, height, ratio);
	let scaled = pixels::resized(picture, scaled_width, scaled_height);
	let (columns, rows) = (scaled_width as usize, scaled_height as usize);
	let mut input = vec![0.0; 3 * columns * rows];
	pixels::write(&scaled, columns, &mut input);
	let map = super::run(session, [1, rows, columns], input, |shape, likely| {
		(shape == [1, 1, rows as i64, columns as i64]).then(|| Map {
			width: columns,
			height: rows,
			likely: likely.to_vec(),
		})
	})?
	.ok_or_else(|| super::failed("the detection model has another form"))?;
	let place = |value: f32, from: usize, to: u32| {
		(value / from as f32 * to as f32)
			.round()
			.clamp(0.0, to as f32 - 1.0)
	};
	let mut lines: Vec<[Point; 4]> = map
		.patches()
		.into_iter()
		.take(MOST_LINES)
		.map(|patch| Tilted::around(&patch))
		.filter(|line| line.shortest() >= 3.0 && line.score(&map) >= LEAST)
		.map(Tilted::grown)
		.filter(|line| line.shortest() >= 5.0)
		.map(|line| {
			ordered(
				line.corners()
					.map(|(x, y)| (place(x, columns, width), place(y, rows, height))),
			)
		})
		.filter(|[a, b, _, d]| {
			(a.0 - b.0).hypot(a.1 - b.1) >= 4.0 && (a.0 - d.0).hypot(a.1 - d.1) >= 4.0
		})
		.collect();
	lines.sort_by(|a, b| a[0].1.total_cmp(&b[0].1));
	Ok(lines)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_tilted_patch_gets_a_box_of_its_own_tilt() {
		let line: Vec<Point> = (0..=100)
			.flat_map(|x| {
				[
					(x as f32, x as f32 * 0.5),
					(x as f32, x as f32 * 0.5 + 10.0),
				]
			})
			.collect();
		let found = Tilted::around(&line);
		let slope = found.along.1 / found.along.0;
		assert!((slope - 0.5).abs() < 0.01, "{found:?}");
		assert!((found.shortest() - 10.0 * 0.894).abs() < 0.1, "{found:?}");
		let [a, b, c, d] = ordered(found.corners());
		assert!(a.0 < b.0 && d.0 < c.0 && a.1 < d.1 && b.1 < c.1);
	}

	#[test]
	fn pixels_that_touch_are_one_patch() {
		let mut map = Map {
			width: 20,
			height: 12,
			likely: vec![0.0; 240],
		};
		for x in 2..9 {
			map.likely[3 * 20 + x] = 0.9;
			map.likely[4 * 20 + x] = 0.9;
			map.likely[9 * 20 + x + 8] = 0.9;
		}
		let patches = map.patches();
		assert_eq!(patches.len(), 2);
		// Rows 3 and 4, and the one that is added below.
		assert_eq!(patches[0].len(), 6);
		assert!(Tilted::around(&patches[0]).score(&map) > 0.4);
	}
}
