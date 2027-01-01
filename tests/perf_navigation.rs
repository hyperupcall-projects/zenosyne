//! Timing harness for what a press in the navigation costs, frame by frame, on
//! a made-up day. A 60 Hz screen leaves 16.7 ms for a frame, a 240 Hz one 4.2.
//!
//! ICED_TEST_BACKEND=wgpu cargo test --test perf_navigation -- --ignored --nocapture
//!
//! `PERF_RADIUS` sets how round the panel's corners are.

zenosyne_core::init_test_storage!();

use std::time::{Duration, Instant};

use iced::advanced::renderer::{Headless, Renderer as _, Style};
use iced::advanced::{clipboard, mouse};
use iced::{Color, Event, Font, Pixels, Point, Renderer, Size, Theme};
use iced_runtime::user_interface::{Cache, UserInterface};
use zenosyne::app::{self, Message, NavigationMessage, State};
use zenosyne::calendar;
use zenosyne_core::quick_menu::{Page, Side};

const PANEL: Size = Size::new(340.0, 1200.0);
const SCALE: f32 = 1.25;

fn physical() -> Size<u32> {
	Size::new((PANEL.width * SCALE) as u32, (PANEL.height * SCALE) as u32)
}

fn state() -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	let samples = snapshot.events.clone();
	for copy in 1..3 {
		for event in &samples {
			let mut event = event.clone();
			event.id = format!("{}-{copy}", event.id);
			event.start += chrono::Duration::hours(3 * copy);
			event.end += chrono::Duration::hours(3 * copy);
			snapshot.events.push(event);
		}
	}
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.main_size = PANEL;
	if let Some(radius) = std::env::var("PERF_RADIUS")
		.ok()
		.and_then(|radius| radius.parse().ok())
	{
		state.config.views.border_radius = radius;
	}
	state
}

#[derive(Default)]
struct Frames {
	update: Vec<Duration>,
	draw: Vec<Duration>,
	present: Vec<Duration>,
}

fn middle(times: &[Duration]) -> Duration {
	let mut times = times.to_vec();
	times.sort();
	times.get(times.len() / 2).copied().unwrap_or_default()
}

/// Draws frames one after another for `length`, as the panel's event loop does
/// while something moves. `built` is how long the view took before the first.
fn frames(
	state: &State,
	cache: Cache,
	renderer: &mut Renderer,
	cursor: mouse::Cursor,
	length: Duration,
	built: &mut Duration,
) -> (Frames, Cache) {
	let start = Instant::now();
	let mut ui = UserInterface::build(
		app::view(state, iced::window::Id::unique()),
		PANEL,
		cache,
		renderer,
	);
	*built = start.elapsed();
	let mut frames = Frames::default();
	let physical = physical();
	while start.elapsed() < length {
		let at = Instant::now();
		let redraw = Event::Window(iced::window::Event::RedrawRequested(at));
		let _ = ui.update(
			&[redraw],
			cursor,
			renderer,
			&mut clipboard::Null,
			&mut Vec::<Message>::new(),
		);
		let updated = Instant::now();
		ui.draw(
			renderer,
			&Theme::Dark,
			&Style {
				text_color: Color::WHITE,
			},
			cursor,
		);
		let drawn = Instant::now();
		std::hint::black_box(renderer.screenshot(physical, SCALE, Color::BLACK));
		frames.update.push(updated - at);
		frames.draw.push(drawn - updated);
		frames.present.push(drawn.elapsed());
	}
	(frames, ui.into_cache())
}

fn report(name: &str, state: &mut State, renderer: &mut Renderer, message: Option<Message>) {
	let cursor = mouse::Cursor::Available(Point::new(170.0, 600.0));
	let mut built = Duration::ZERO;
	let (_, cache) = frames(
		state,
		Cache::default(),
		renderer,
		cursor,
		Duration::from_millis(900),
		&mut built,
	);
	let start = Instant::now();
	if let Some(message) = message {
		drop(app::update(state, message));
	}
	let updated = start.elapsed();
	let (frames, _) = frames(
		state,
		cache,
		renderer,
		cursor,
		Duration::from_millis(400),
		&mut built,
	);
	println!(
		"{name:<26} app::update {updated:>9.2?}  view+layout {built:>9.2?}  | first frame {:>9.2?} | frame: update {:>9.2?} draw {:>9.2?} gpu+readback {:>9.2?} ({} frames in 400ms)",
		frames.update[0] + frames.draw[0] + frames.present[0],
		middle(&frames.update),
		middle(&frames.draw),
		middle(&frames.present),
		frames.draw.len(),
	);
}

#[test]
#[ignore]
fn navigation_timings() {
	let mut renderer = iced::futures::executor::block_on(<Renderer as Headless>::new(
		Font::DEFAULT,
		Pixels(16.0),
		std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
	))
	.expect("headless renderer");
	println!("renderer: {}", renderer.name());
	let physical = physical();
	let empty: Vec<_> = (0..30)
		.map(|_| {
			let start = Instant::now();
			renderer.reset(iced::Rectangle::with_size(PANEL));
			std::hint::black_box(renderer.screenshot(physical, SCALE, Color::BLACK));
			start.elapsed()
		})
		.collect();
	println!("an empty frame's readback: {:.2?}", middle(&empty));
	let go = |message| Some(Message::Navigation(message));
	let mut state = state();
	report("still", &mut state, &mut renderer, None);
	for (name, open) in [("open quick menu", true), ("close quick menu", false)] {
		let message = NavigationMessage::QuickMenu(Side::Right, open);
		report(name, &mut state, &mut renderer, go(message));
	}
	for page in [Page::Life, Page::Me] {
		report(
			&format!("open {page:?}"),
			&mut state,
			&mut renderer,
			go(NavigationMessage::QuickPage(page)),
		);
	}
	report(
		"back to agenda",
		&mut state,
		&mut renderer,
		go(NavigationMessage::AgendaTasksPressed),
	);
}
