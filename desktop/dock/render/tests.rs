use super::*;
use crate::dock::model::Card;

fn segment(start_min: i32, end_min: i32) -> Segment {
	let card = Card {
		kind: crate::dock::model::Kind::Event,
		color: Color::from_rgb(0.2, 0.4, 0.9),
		body: crate::dock::model::Body::Track,
		rows: vec![crate::dock::model::Row {
			icon: crate::dock::model::Icon::Pin,
			text: "Room 4".into(),
			muted: false,
		}],
		..Card::note("Standup", CLICK_HINT)
	};
	Segment {
		id: format!("{start_min}-{end_min}"),
		start_min,
		end_min,
		color: Color::from_rgb(0.2, 0.4, 0.9),
		completed: false,
		priority: 0,
		full: Card {
			hint: None,
			..card.clone()
		},
		card,
		join: None,
	}
}

/// A segment of its own colour and title.
fn colored(id: &str, start_min: i32, end_min: i32, color: Color) -> Segment {
	let mut segment = segment(start_min, end_min);
	segment.id = id.into();
	segment.color = color;
	segment.card.title = id.into();
	segment.card.color = color;
	segment.full.title = id.into();
	segment.full.color = color;
	segment
}

/// A scene of `segments` and their `overlaps` on a left strip, with
/// nothing hovered or pinned.
fn plain<'a>(segments: &'a [Segment], overlaps: &'a [Overlap]) -> Scene<'a> {
	Scene {
		segments,
		overlaps,
		now_minute: None,
		hovered: None,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "",
		side: DockSide::Left,
		palette: palette(),
	}
}

/// A pixel's colour, undoing the red and blue swap of the pixmap.
fn rgb(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 3] {
	let pixel = pixmap.pixel(x, y).unwrap();
	[pixel.blue(), pixel.green(), pixel.red()]
}

fn near(actual: [u8; 3], color: Color) -> bool {
	let [r, g, b, _] = color.into_rgba8();
	actual
		.iter()
		.zip([r, g, b])
		.all(|(&a, e)| a.abs_diff(e) <= 3)
}

const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
const BLUE: Color = Color::from_rgb(0.0, 0.0, 1.0);
const GREEN: Color = Color::from_rgb(0.0, 1.0, 0.0);

#[test]
fn an_overlap_shows_a_stripe_of_every_colour_in_it() {
	let config = DockConfig {
		width: 30,
		..DockConfig::default()
	};
	let layout = Layout::new(&config, 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments = [
		colored("back", 600, 720, RED),
		colored("front", 660, 780, BLUE),
	];
	let overlaps = crate::dock::model::overlaps(&segments);
	let mut pixmap = Pixmap::new(width, height).unwrap();

	Renderer::default().paint(&layout, &plain(&segments, &overlaps), &mut pixmap);

	let columns =
		(layout.content_x as u32 + 2)..(layout.content_x + layout.content_width) as u32 - 2;
	let colours_at = |minute: f32| {
		let y = layout.along_of(minute) as u32;
		columns
			.clone()
			.map(|x| rgb(&pixmap, x, y))
			.collect::<Vec<_>>()
	};
	let inside = colours_at(690.0);
	assert!(inside.iter().any(|&c| near(c, RED)), "{inside:?}");
	assert!(inside.iter().any(|&c| near(c, BLUE)), "{inside:?}");
	// Where only one event is, it is just that event.
	assert!(colours_at(630.0).iter().all(|&c| near(c, RED)));
	assert!(colours_at(750.0).iter().all(|&c| near(c, BLUE)));
}

#[test]
fn overlaps_that_touch_lean_opposite_ways() {
	let config = DockConfig {
		width: 30,
		..DockConfig::default()
	};
	let layout = Layout::new(&config, 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments = [
		colored("a", 600, 690, RED),
		colored("b", 630, 720, BLUE),
		colored("c", 660, 750, GREEN),
	];
	let overlaps = crate::dock::model::overlaps(&segments);
	assert_eq!(
		overlaps.iter().map(|o| o.flipped).collect::<Vec<_>>(),
		[false, true, false]
	);
	let mut pixmap = Pixmap::new(width, height).unwrap();

	Renderer::default().paint(&layout, &plain(&segments, &overlaps), &mut pixmap);

	// Along a stripe the colour holds; across it, it changes. `step` is
	// which way down the stripe goes for one pixel right.
	let follows = |overlap: &Overlap, step: i32| {
		let (x, y, w, h) = layout.overlap_rect(overlap);
		let (mut along, mut across) = (true, false);
		for py in (y as i32 + 3)..(y + h) as i32 - 3 {
			for px in (x as i32 + 1)..(x + w) as i32 - 2 {
				let here = rgb(&pixmap, px as u32, py as u32);
				along &= here == rgb(&pixmap, px as u32 + 1, (py + step) as u32);
				across |= here != rgb(&pixmap, px as u32 + 1, (py - step) as u32);
			}
		}
		along && across
	};
	// `/`, then `\`, then `/` again.
	assert!(follows(&overlaps[0], -1));
	assert!(follows(&overlaps[1], 1));
	assert!(follows(&overlaps[2], -1));
	assert!(!follows(&overlaps[1], -1));
}

#[test]
fn hovering_an_overlap_outlines_the_event_on_top_and_the_overlap() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments = [
		colored("back", 600, 720, RED),
		colored("front", 660, 780, BLUE),
	];
	let overlaps = crate::dock::model::overlaps(&segments);
	let palette = palette();
	let mut pixmap = Pixmap::new(width, height).unwrap();

	let x = (layout.content_x + 0.5) as f64;
	let y = layout.along_of(690.0);
	let hovered = Scene {
		hovered: Some(1),
		hovered_overlap: layout.hit_overlap(&overlaps, x, y as f64),
		..plain(&segments, &overlaps)
	};
	assert_eq!(hovered.hovered_overlap, Some(0));
	Renderer::default().paint(&layout, &hovered, &mut pixmap);

	// The event's border runs along the edge, the overlap's inside it.
	let edge = layout.content_x as u32;
	assert!(near(rgb(&pixmap, edge, y as u32), palette.text));
	assert!(near(rgb(&pixmap, edge + 1, y as u32), palette.accent));
	// Past the overlap there is only the event's border.
	let below = layout.along_of(750.0) as u32;
	assert!(near(rgb(&pixmap, edge, below), palette.text));
	assert!(near(rgb(&pixmap, edge + 1, below), BLUE));
}

#[test]
fn an_overlap_card_names_its_events_in_tabs_that_a_pinned_card_lets_you_pick() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments = [
		colored("back", 600, 720, RED),
		colored("front", 660, 780, BLUE),
	];
	let overlaps = crate::dock::model::overlaps(&segments);
	let mut renderer = Renderer::default();
	let mut pixmap = Pixmap::new(width, height).unwrap();

	let hovering = Scene {
		hovered: Some(1),
		hovered_overlap: Some(0),
		..plain(&segments, &overlaps)
	};
	renderer.paint(&layout, &hovering, &mut pixmap);
	// A hover card cannot be reached, so it says how to switch instead.
	assert!(renderer.controls().is_empty());
	let shown = &renderer.images.last().unwrap().key.card;
	assert_eq!(shown.title, "front");
	assert_eq!(
		shown.hint.as_deref(),
		Some("Click, then pick another with the dots")
	);

	let pinned = Scene {
		pinned: Some(0),
		pinned_overlap: Some(0),
		..plain(&segments, &overlaps)
	};
	renderer.paint(&layout, &pinned, &mut pixmap);
	assert_eq!(renderer.images.last().unwrap().key.card, segments[0].full);
	let (tx, ty, tw, th) = renderer.control_rect(Control::Tab(1)).unwrap();
	let (front_x, _, _, _) = renderer.control_rect(Control::Tab(0)).unwrap();
	assert!(front_x < tx);
	// The card sits level with the overlap, beside the strip.
	let (card_x, card_y, _, _) = layout.card_rect(layout.along_of(660.0), 0.0);
	assert!(tx > card_x && ty >= card_y);
	let (cx, cy) = ((tx + tw / 2.0) as f64, (ty + th / 2.0) as f64);
	assert_eq!(renderer.hit_control(cx, cy), Some(Control::Tab(1)));
	// Arrows either side of the dots step through them.
	let (prev_x, _, _, _) = renderer.control_rect(Control::Prev).unwrap();
	let (next_x, _, _, _) = renderer.control_rect(Control::Next).unwrap();
	assert!(prev_x < front_x && tx < next_x);
}

#[test]
fn over_the_overlap_it_was_pinned_from_the_chosen_tab_has_the_border() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments = [
		colored("back", 600, 720, RED),
		colored("front", 660, 780, BLUE),
	];
	let overlaps = crate::dock::model::overlaps(&segments);
	let palette = palette();
	let mut pixmap = Pixmap::new(width, height).unwrap();

	// `front` is on top, but the `back` tab was chosen.
	let scene = Scene {
		hovered: Some(1),
		hovered_overlap: Some(0),
		pinned: Some(0),
		pinned_overlap: Some(0),
		..plain(&segments, &overlaps)
	};
	Renderer::default().paint(&layout, &scene, &mut pixmap);

	let edge = layout.content_x as u32;
	// Above the overlap only `back` is, and its border is the hovered one.
	assert!(near(
		rgb(&pixmap, edge, layout.along_of(630.0) as u32),
		palette.text
	));
	// Below it only `front` is, which has no border.
	assert!(near(
		rgb(&pixmap, edge, layout.along_of(750.0) as u32),
		BLUE
	));
}

#[test]
fn many_overlapping_events_get_a_dot_each_in_a_row() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments: Vec<_> = ["a", "b", "c", "d", "e"]
		.iter()
		.map(|id| colored(id, 600, 660, RED))
		.collect();
	let overlaps = crate::dock::model::overlaps(&segments);
	let mut renderer = Renderer::default();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let pinned = Scene {
		pinned: Some(4),
		pinned_overlap: Some(0),
		..plain(&segments, &overlaps)
	};

	renderer.paint(&layout, &pinned, &mut pixmap);
	let controls: Vec<_> = renderer.controls().iter().map(|(c, _)| *c).collect();
	assert_eq!(
		controls,
		[
			Control::Prev,
			Control::Next,
			Control::Tab(0),
			Control::Tab(1),
			Control::Tab(2),
			Control::Tab(3),
			Control::Tab(4),
		]
	);
	// The dots share a row, left to right.
	let (_, first_y, _, _) = renderer.control_rect(Control::Tab(0)).unwrap();
	let (last_x, last_y, _, _) = renderer.control_rect(Control::Tab(4)).unwrap();
	let (first_x, _, _, _) = renderer.control_rect(Control::Tab(0)).unwrap();
	assert_eq!(first_y, last_y);
	assert!(first_x < last_x);
}

#[test]
fn the_pinned_card_shows_while_the_pointer_is_over_what_it_was_pinned_from() {
	// Any event in the overlap it was opened from.
	assert!(over_pinned((Some(1), Some(0)), (Some(0), Some(0))));
	assert!(!over_pinned((Some(0), Some(1)), (Some(0), Some(0))));
	// Its own event outside any overlap.
	assert!(over_pinned((Some(0), None), (Some(0), None)));
	assert!(!over_pinned((Some(0), Some(0)), (Some(0), None)));
	assert!(!over_pinned((Some(1), None), (Some(0), None)));
	// Nothing at all.
	assert!(!over_pinned((None, None), (Some(0), None)));
	assert!(!over_pinned((Some(0), None), (None, None)));
}

#[test]
fn rounded_borders_survive_controls_and_repaints_on_every_edge() {
	for side in [
		DockSide::Left,
		DockSide::Right,
		DockSide::Top,
		DockSide::Bottom,
	] {
		for scale in [1, 2] {
			let config = DockConfig {
				side,
				width: 30,
				border_radius: 15.0,
				border_width: 4.0,
				..DockConfig::default()
			};
			let layout = Layout::new(&config, 300, 300, scale);
			let (width, height) = layout.pixel_size();
			let mut pixmap = Pixmap::new(width, height).unwrap();
			let scene = Scene {
				segments: &[],
				overlaps: &[],
				now_minute: Some(0.0),
				hovered: None,
				hovered_overlap: None,
				pinned: None,
				pinned_overlap: None,
				day_offset_min: 0,
				hour_lines: true,
				button_hovered: false,
				add_hovered: false,
				clock: ClockButton::default(),
				hovered_control: None,
				back_label: "",
				side,
				palette: palette(),
			};
			let mut renderer = Renderer::default();
			renderer.paint(&layout, &scene, &mut pixmap);
			let first = pixmap.clone();
			renderer.paint(&layout, &scene, &mut pixmap);
			assert_eq!(
				first.data(),
				pixmap.data(),
				"repaint must not accumulate edge alpha"
			);

			// Build the expected border without any content. Controls
			// must never change the pixels outside the content outline.
			let mut border = Pixmap::new(width, height).unwrap();
			let (x, y, w, h) = layout.strip_rect();
			fill_rounded(
				&mut border,
				&layout,
				(x, y, w, h),
				15.0,
				layout.border_color,
				1.0,
			);
			for (cx, cy) in [(x + 15.0, y + 15.0), (x + w - 15.0, y + h - 15.0)] {
				for py in ((cy - 15.0) as u32 * scale)..((cy + 15.0) as u32 * scale) {
					for px in ((cx - 15.0) as u32 * scale)..((cx + 15.0) as u32 * scale) {
						let dx = (px as f32 + 0.5) / scale as f32 - cx;
						let dy = (py as f32 + 0.5) / scale as f32 - cy;
						if dx * (cx - (x + w / 2.0)).signum() >= 0.0
							&& dy * (cy - (y + h / 2.0)).signum() >= 0.0
							&& dx.hypot(dy) > 13.0
						{
							assert_eq!(
								pixmap.pixel(px, py),
								border.pixel(px, py),
								"{side:?} at {px},{py}"
							);
						}
					}
				}
			}
		}
	}
}

#[test]
fn task_button_fits_every_edge_and_scale() {
	for side in [
		DockSide::Left,
		DockSide::Right,
		DockSide::Top,
		DockSide::Bottom,
	] {
		let config = DockConfig {
			side,
			..DockConfig::default()
		};
		let (w, h) = if side.is_vertical() {
			(316, 800)
		} else {
			(800, 316)
		};
		for scale in [1, 2] {
			let layout = Layout::new(&config, w, h, scale);
			let (x, y, bw, bh) = layout.add_rect();
			assert!(layout.hit_add((x + bw / 2.0) as f64, (y + bh / 2.0) as f64));
			assert_eq!(
				layout.hit(
					&[segment(0, 1440)],
					(x + bw / 2.0) as f64,
					(y + bh / 2.0) as f64
				),
				None
			);
		}
	}
}

#[test]
fn hour_lines_cross_the_strip_only_when_asked() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let scene = |hour_lines| Scene {
		segments: &[],
		overlaps: &[],
		now_minute: None,
		hovered: None,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "",
		side: DockSide::Left,
		palette: palette(),
	};
	// One o'clock sits 60 minutes into the day.
	let y = layout.along_of(60.0).floor() as u32;

	let mut off = Pixmap::new(width, height).unwrap();
	Renderer::default().paint(&layout, &scene(false), &mut off);
	let mut on = Pixmap::new(width, height).unwrap();
	Renderer::default().paint(&layout, &scene(true), &mut on);

	// The reserved footer changes the fractional position; a one-pixel
	// hour line may rasterize to either neighbouring pixel.
	assert!((y.saturating_sub(1)..=y + 1).any(|row| on.pixel(5, row) != off.pixel(5, row)));
	assert_eq!(on.pixel(5, y + 10), off.pixel(5, y + 10));
	assert_eq!(on.pixel(150, y).unwrap().alpha(), 0);
}

#[test]
fn a_pinned_card_stays_after_the_pointer_leaves_and_is_the_full_one() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let segments = [segment(600, 630)];
	let scene = |hovered, pinned| Scene {
		segments: &segments,
		overlaps: &[],
		now_minute: None,
		hovered,
		hovered_overlap: None,
		pinned,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "",
		side: DockSide::Left,
		palette: palette(),
	};
	let mut renderer = Renderer::default();
	let mut pixmap = Pixmap::new(width, height).unwrap();

	renderer.paint(&layout, &scene(None, Some(0)), &mut pixmap);
	assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 255);
	let shown = renderer.images.last().unwrap().key.card.clone();
	assert_eq!(shown, segments[0].full);

	renderer.paint(&layout, &scene(Some(0), None), &mut pixmap);
	assert_eq!(renderer.images.last().unwrap().key.card, segments[0].card);

	renderer.paint(&layout, &scene(None, None), &mut pixmap);
	assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 0);
}

#[test]
fn only_a_pinned_card_has_a_join_button_and_it_sits_under_the_time() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let mut segments = [segment(600, 630)];
	segments[0].join = Some(Join {
		label: "Open in Zoom".into(),
		url: "https://acme.zoom.us/j/1".into(),
	});
	let scene = |segments, hovered, pinned, join_hovered: bool| Scene {
		segments,
		overlaps: &[],
		now_minute: None,
		hovered,
		hovered_overlap: None,
		pinned,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: join_hovered.then_some(Control::Join),
		back_label: "",
		side: DockSide::Left,
		palette: palette(),
	};
	let mut renderer = Renderer::default();
	let mut pixmap = Pixmap::new(width, height).unwrap();

	renderer.paint(
		&layout,
		&scene(&segments, Some(0), None, false),
		&mut pixmap,
	);
	assert_eq!(renderer.control_rect(Control::Join), None);

	renderer.paint(
		&layout,
		&scene(&segments, None, Some(0), false),
		&mut pixmap,
	);
	let (x, y, w, h) = renderer.control_rect(Control::Join).unwrap();
	let (card_x, card_y, _, _) = layout.card_rect(layout.segment_rect(&segments[0]).1, 0.0);
	assert_eq!(x, card_x + card::INSET);
	assert!(y > card_y + card::PADDING + 15.0);
	assert_eq!(h, JOIN_HEIGHT);
	let (cx, cy) = ((x + w / 2.0) as f64, (y + 2.0) as f64);
	assert_eq!(renderer.hit_control(cx, cy), Some(Control::Join));
	assert_eq!(renderer.hit_control(cx, (y - 2.0) as f64), None);
	let resting = pixmap
		.pixel((x + 3.0) as u32, (y + h / 2.0) as u32)
		.unwrap();

	renderer.paint(&layout, &scene(&segments, None, Some(0), true), &mut pixmap);
	let hovered = pixmap
		.pixel((x + 3.0) as u32, (y + h / 2.0) as u32)
		.unwrap();
	assert_ne!(resting, hovered);

	// Hovering another span covers the pinned card, and its button goes.
	let mut two = [segments[0].clone(), segment(900, 930)];
	two[1].id = "other".into();
	renderer.paint(&layout, &scene(&two, Some(1), Some(0), false), &mut pixmap);
	assert_eq!(renderer.control_rect(Control::Join), None);

	let bare = [segment(600, 630)];
	renderer.paint(&layout, &scene(&bare, None, Some(0), false), &mut pixmap);
	assert_eq!(renderer.control_rect(Control::Join), None);
}

fn palette() -> Palette {
	Palette::from_theme(&iced::Theme::Light)
}

#[test]
fn the_strip_hugs_the_chosen_edge() {
	let mut config = DockConfig::default();
	let left = Layout::new(&config, 316, 1000, 1);
	assert_eq!((left.strip_x, left.card_rect(0.0, 100.0).0), (0.0, 16.0));

	config.side = DockSide::Right;
	let right = Layout::new(&config, 316, 1000, 1);
	assert_eq!((right.strip_x, right.card_rect(0.0, 100.0).0), (306.0, 0.0));

	config.side = DockSide::Top;
	let top = Layout::new(&config, 1000, 316, 1);
	assert_eq!((top.strip_y, top.card_rect(0.0, 100.0).1), (0.0, 16.0));

	config.side = DockSide::Bottom;
	let bottom = Layout::new(&config, 1000, 316, 1);
	assert_eq!(
		(bottom.strip_y, bottom.card_rect(0.0, 100.0).1),
		(306.0, 200.0)
	);
}

#[test]
fn the_border_sits_inside_the_strip() {
	let config = DockConfig::default();
	let layout = Layout::new(&config, 316, 1000, 1);

	assert_eq!(layout.border_width, 1.0);
	assert_eq!((layout.content_x, layout.content_y), (1.0, 1.0));
	assert_eq!(layout.content_width, 8.0);
}

#[test]
fn a_two_pixel_strip_still_has_a_pixel_for_events() {
	let config = DockConfig {
		width: 2,
		..DockConfig::default()
	};
	let layout = Layout::new(&config, 316, 1000, 1);

	assert_eq!(layout.content_width, 1.0);
}

#[test]
fn the_border_paints_around_the_background() {
	let config = DockConfig {
		border_color: crate::hex::HexColor(Color::from_rgb(0.0, 1.0, 0.0)),
		..DockConfig::default()
	};
	let layout = Layout::new(&config, 316, 1000, 1);
	let (width, height) = layout.pixel_size();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let scene = Scene {
		segments: &[],
		overlaps: &[],
		now_minute: None,
		hovered: None,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "",
		side: DockSide::Left,
		palette: palette(),
	};

	Renderer::default().paint(&layout, &scene, &mut pixmap);

	let border = pixmap.pixel(0, 300).unwrap();
	assert_eq!((border.blue(), border.green()), (0, 255));
	let background = pixmap.pixel(1, 300).unwrap();
	assert_eq!(background.alpha(), 255);
	assert_ne!((background.blue(), background.green()), (0, 255));
}

#[test]
fn a_horizontal_strip_runs_left_to_right_and_its_card_hangs_below() {
	let config = DockConfig {
		side: DockSide::Top,
		..DockConfig::default()
	};
	let layout = Layout::new(&config, 1000, 316, 1);
	let segment = segment(600, 630);

	let (x, y, w, h) = layout.segment_rect(&segment);
	assert_eq!((y, h), (layout.content_y, layout.content_height));
	assert!(x > layout.button_rect().0 + layout.button_rect().2);
	assert!(w > 0.0);
	assert_eq!(layout.hit(&[segment], f64::from(x) + 1.0, 5.0), Some(0));

	// A top strip puts its card underneath the strip.
	assert_eq!(layout.card_rect(x, 100.0).1, 16.0);
}

#[test]
fn hits_are_limited_to_the_strip_and_the_segment() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let segments = [segment(60, 120)];

	assert_eq!(layout.hit(&segments, 5.0, 90.0), Some(0));
	assert_eq!(layout.hit(&segments, 5.0, 140.0), None);
	assert_eq!(layout.hit(&segments, 50.0, 90.0), None);
}

#[test]
fn hit_returns_the_segment_that_is_painted_last() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let mut bottom = segment(600, 660);
	bottom.id = "bottom".into();
	let mut top = segment(600, 660);
	top.id = "top".into();
	// Back to front: `top` is the last element and so sits on top.
	let segments = [bottom, top];

	let (_, y, _, h) = layout.segment_rect(&segments[1]);

	assert_eq!(layout.hit(&segments, 5.0, (y + h / 2.0) as f64), Some(1));
}

#[test]
fn minute_at_inverts_along_of() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let y = layout.along_of(600.0);

	let minute = layout
		.minute_at((layout.content_x + 1.0) as f64, y as f64)
		.unwrap();

	assert!((minute - 600.0).abs() < 0.01);
}

#[test]
fn a_window_of_the_day_fills_the_strip_between_the_buttons() {
	let whole = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let window = DayWindow::new(120.0, 720.0).unwrap();
	let layout = whole.with_window(window);

	// Its ends sit where midnight and the next midnight sit on the whole day.
	assert_eq!(layout.along_of(120.0), whole.along_of(0.0));
	assert_eq!(layout.along_of(720.0), whole.along_of(DAY_MINUTES as f32));
	let x = (layout.content_x + 1.0) as f64;
	let minute = layout.minute_at(x, layout.along_of(300.0) as f64).unwrap();
	assert!((minute - 300.0).abs() < 0.01);

	// Outside the window nothing is drawn or hovered; across its edge a
	// segment is cut off at the edge.
	let segments = [segment(0, 60), segment(60, 180)];
	assert!(!layout.shows(&segments[0]));
	let (_, top, _, height) = layout.segment_rect(&segments[1]);
	assert_eq!(top, layout.along_of(120.0));
	assert!((top + height - layout.along_of(180.0)).abs() < 0.01);
	assert_eq!(
		layout.hit(&segments, x, layout.along_of(150.0) as f64),
		Some(1)
	);
}

#[test]
fn a_window_hides_the_hours_and_the_now_line_outside_it() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1)
		.with_window(DayWindow::new(120.0, 720.0).unwrap());
	let (width, height) = layout.pixel_size();
	let scene = |now_minute, hour_lines| Scene {
		segments: &[],
		overlaps: &[],
		now_minute,
		hovered: None,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "",
		side: DockSide::Left,
		palette: palette(),
	};
	let paint = |scene: &Scene| {
		let mut pixmap = Pixmap::new(width, height).unwrap();
		Renderer::default().paint(&layout, scene, &mut pixmap);
		pixmap
	};
	let empty = paint(&scene(None, false));

	// "Now" is past the window, so the strip is as if there were none.
	assert_eq!(paint(&scene(Some(900.0), false)).data(), empty.data());
	let now = paint(&scene(Some(600.0), false));
	let y = layout.along_of(600.0).floor() as u32;
	assert_ne!(now.pixel(5, y), empty.pixel(5, y));

	// Three o'clock is inside, one o'clock is not drawn at all.
	let lines = paint(&scene(None, true));
	let y = layout.along_of(180.0).floor() as u32;
	assert!((y.saturating_sub(1)..=y + 1).any(|row| lines.pixel(5, row) != empty.pixel(5, row)));
	let rows_changed = (0..height)
		.filter(|&row| lines.pixel(5, row) != empty.pixel(5, row))
		.count();
	// Nine hours strictly between 02:00 and 12:00, a pixel or two each.
	assert!((9..=18).contains(&rows_changed), "{rows_changed}");
}

#[test]
fn the_back_button_sits_at_the_start_and_inside_the_strip_width() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (x, y, w, h) = layout.button_rect();

	assert_eq!((x, y, w, h), (1.0, 1.0, 8.0, 8.0));
	assert!(layout.hit_button(5.0, 5.0));
	assert!(!layout.hit_button(5.0, 11.0));
	assert!(!layout.hit_button(50.0, 5.0));
}

#[test]
fn the_day_starts_below_the_button() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let midnight = segment(0, 30);

	let (_, top, _, _) = layout.segment_rect(&midnight);

	assert!(top >= layout.button_rect().3);
	assert_eq!(layout.hit(&[midnight], 5.0, 5.0), None);
}

#[test]
fn hovering_the_back_button_shows_what_it_opens() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let scene = Scene {
		segments: &[],
		overlaps: &[],
		now_minute: None,
		hovered: None,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: true,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "Open the side panel",
		side: DockSide::Left,
		palette: palette(),
	};

	Renderer::default().paint(&layout, &scene, &mut pixmap);

	let accent = scene.palette.accent.into_rgba8();
	let corner = pixmap.pixel(3, 5).unwrap();
	assert_eq!(corner.alpha(), 255);
	assert_eq!(corner.blue(), accent[0]);
	assert_eq!(pixmap.pixel(150, 20).unwrap().alpha(), 255);
	assert_eq!(pixmap.pixel(150, 700).unwrap().alpha(), 0);
}

#[test]
fn tiny_segments_stay_hoverable() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (_, _, _, height) = layout.segment_rect(&segment(60, 61));

	assert!(height >= MIN_SEGMENT_HEIGHT);
}

#[test]
fn gaps_are_background_and_the_rest_of_the_surface_is_clear() {
	let config = DockConfig::default();
	let layout = Layout::new(&config, 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let scene = Scene {
		segments: &[segment(60, 120)],
		overlaps: &[],
		now_minute: Some(600.0),
		hovered: None,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "Open the side panel",
		side: DockSide::Left,
		palette: palette(),
	};

	Renderer::default().paint(&layout, &scene, &mut pixmap);

	let at = |x: u32, y: u32| pixmap.pixel(x, y).unwrap();
	// A gap in the strip is the opaque background colour.
	let gap = at(5, 300);
	assert_eq!(gap.alpha(), 255);
	let background = scene.palette.background.into_rgba8();
	assert_eq!(
		(gap.blue(), gap.green(), gap.red()),
		(background[0], background[1], background[2])
	);
	// The segment is its own colour.
	assert_ne!(at(5, 90), gap);
	// The "now" line is the danger colour.
	let now = scene.palette.now.into_rgba8();
	let now_y = layout.along_of(600.0).floor() as u32;
	assert_eq!(at(5, now_y).blue(), now[0]);
	// Beyond the strip nothing is painted, so clicks and eyes pass through.
	assert_eq!(at(100, 300).alpha(), 0);
}

#[test]
fn hovering_draws_a_card_beside_the_segment() {
	let config = DockConfig::default();
	let layout = Layout::new(&config, 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let scene = Scene {
		segments: &[segment(600, 630)],
		overlaps: &[],
		now_minute: None,
		hovered: Some(0),
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "Open the side panel",
		side: DockSide::Left,
		palette: palette(),
	};

	Renderer::default().paint(&layout, &scene, &mut pixmap);

	assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 255);
	assert_eq!(pixmap.pixel(150, 100).unwrap().alpha(), 0);
}

#[test]
fn moving_off_a_card_clears_it_and_only_damages_what_changed() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let segments = [segment(600, 630)];
	let scene = |hovered| Scene {
		segments: &segments,
		overlaps: &[],
		now_minute: None,
		hovered,
		hovered_overlap: None,
		pinned: None,
		pinned_overlap: None,
		day_offset_min: 0,
		hour_lines: false,
		button_hovered: false,
		add_hovered: false,
		clock: ClockButton::default(),
		hovered_control: None,
		back_label: "Open the side panel",
		side: DockSide::Left,
		palette: palette(),
	};
	let mut renderer = Renderer::default();

	let covers = |damage: &[PixelRect], x: i32, y: i32| {
		damage
			.iter()
			.any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
	};

	let hovered = renderer.paint(&layout, &scene(Some(0)), &mut pixmap);
	assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 255);
	assert!(covers(&hovered, 150, 615));

	let left = renderer.paint(&layout, &scene(None), &mut pixmap);
	assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 0);
	assert!(covers(&left, 150, 615));
	assert!(!covers(&left, 150, 100));

	let idle = renderer.paint(&layout, &scene(None), &mut pixmap);
	assert_eq!(idle.len(), 1);
	assert!(!covers(&idle, 150, 615));
}

#[test]
fn the_same_card_is_only_shaped_once() {
	let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
	let (width, height) = layout.pixel_size();
	let mut pixmap = Pixmap::new(width, height).unwrap();
	let segments = [segment(600, 630), segment(700, 730)];
	let mut renderer = Renderer::default();

	for hovered in [0, 1, 0, 1, 0] {
		let scene = Scene {
			segments: &segments,
			overlaps: &[],
			now_minute: None,
			hovered: Some(hovered),
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			clock: ClockButton::default(),
			hovered_control: None,
			back_label: "Open the side panel",
			side: DockSide::Left,
			palette: palette(),
		};
		renderer.paint(&layout, &scene, &mut pixmap);
	}

	// Both segments carry identical cards, so one image serves both.
	assert_eq!(renderer.images.len(), 1);
}

#[test]
fn copying_a_patch_leaves_the_rest_of_the_buffer_alone() {
	let mut pixmap = Pixmap::new(4, 2).unwrap();
	pixmap.data_mut().copy_from_slice(&[
		1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, //
		17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32,
	]);
	let mut canvas = [0u8; 32];
	let patch = PixelRect {
		x: 1,
		y: 1,
		width: 2,
		height: 1,
	};

	copy_patch(&pixmap, &mut canvas, patch);

	assert_eq!(&canvas[..20], &[0; 20]);
	assert_eq!(&canvas[20..28], &[21, 22, 23, 24, 25, 26, 27, 28]);
	assert_eq!(&canvas[28..], &[0; 4]);
}
