//! The widgets that move: springy controls, rows that squash, pages that
//! slide in, and the leaves that fly to the Life tree.
//!
//! Each wraps another widget, changes only how it is drawn, and asks for the
//! next frame itself for as long as it is moving. Nothing goes through the
//! update loop, and nothing is redrawn once it is still. The curves and the
//! leaves' paths come from [`zenosyne_core::motion`].

use std::time::{Duration, Instant};

use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, renderer};
use iced::widget::canvas::{Frame, Path};
use iced::window::Event as WindowEvent;
use iced::{
	Color, Element, Event, Point, Rectangle, Renderer, Theme, Transformation, Vector, mouse, touch,
};
use zenosyne_core::motion::{self as look, icon::Part};
use zenosyne_core::theme::life_tree;

use crate::motion::{Flight, Mark, enabled};
use crate::panel::Side;

// ------------------------------------------------------------------ springs

/// A number on its way to another.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spring {
	from: f32,
	to: f32,
	started: Option<Instant>,
}

impl Spring {
	pub(super) const fn at(value: f32) -> Self {
		Self {
			from: value,
			to: value,
			started: None,
		}
	}

	pub(super) fn go(&mut self, to: f32, now: Instant) {
		if self.to != to {
			self.from = self.value(now);
			self.to = to;
			self.started = Some(now);
		}
	}

	/// How long the way there is. A press goes down at once, so that a quick
	/// tap is seen, and comes back slower.
	fn length(self) -> Duration {
		if self.to < self.from {
			look::PRESS / 3
		} else {
			look::PRESS
		}
	}

	pub(super) fn moving(self, now: Instant) -> bool {
		self.started
			.is_some_and(|started| now.saturating_duration_since(started) < self.length())
	}

	pub(super) fn value(self, now: Instant) -> f32 {
		let Some(t) = self
			.started
			.and_then(|at| look::progress(now.saturating_duration_since(at), self.length()))
		else {
			return self.to;
		};
		let share = if self.to < self.from {
			look::ease_out(t)
		} else {
			look::spring(t)
		};
		self.from + (self.to - self.from) * share
	}
}

/// Draws `content` scaled about the middle of `bounds` and moved by `offset`.
pub(super) fn transformed(
	renderer: &mut Renderer,
	bounds: Rectangle,
	scale: f32,
	offset: Vector,
	content: impl FnOnce(&mut Renderer),
) {
	use iced::advanced::Renderer as _;
	if scale == 1.0 && offset == Vector::ZERO {
		return content(renderer);
	}
	let center = bounds.center();
	renderer.with_transformation(
		Transformation::translate(center.x + offset.x, center.y + offset.y)
			* Transformation::scale(scale)
			* Transformation::translate(-center.x, -center.y),
		content,
	);
}

/// Makes a control give when it is pressed, and rise under the pointer if it is
/// `raised` off what is around it.
pub fn springy<'a, Message: 'a>(
	content: impl Into<Element<'a, Message>>,
	enabled: bool,
	raised: Box<dyn Fn(&Theme) -> bool + 'a>,
) -> Element<'a, Message> {
	Element::new(Springy {
		content: content.into(),
		enabled,
		raised,
	})
}

struct Springy<'a, Message> {
	content: Element<'a, Message>,
	enabled: bool,
	raised: Box<dyn Fn(&Theme) -> bool + 'a>,
}

/// How a control this wide is drawn: its size, and how far up it is.
///
/// A flat one stays where it is, and a flat row does not swell past its size
/// either, as both would cover the edges it lies between. The way up is taken
/// in whole pixels, or the edges and the words of a control would be rounded
/// apart and seem to change its size.
fn sprung(scale: f32, lift: f32, width: f32, raised: bool) -> (f32, f32) {
	if raised {
		return (scale, lift.round());
	}
	let row = look::press_scale(width) > look::PRESS_SCALE;
	(if row { scale.min(1.0) } else { scale }, 0.0)
}

struct SpringyState {
	held: bool,
	scale: Spring,
	lift: Spring,
}

impl<Message> Widget<Message, Theme, Renderer> for Springy<'_, Message> {
	crate::ui::delegate::delegate!(Message, content, child;
		children, diff, size, layout, operate, mouse_interaction, overlay);

	fn tag(&self) -> tree::Tag {
		tree::Tag::of::<SpringyState>()
	}

	fn state(&self) -> tree::State {
		tree::State::new(SpringyState {
			held: false,
			scale: Spring::at(1.0),
			lift: Spring::at(0.0),
		})
	}

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let was_captured = shell.is_event_captured();
		self.content.as_widget_mut().update(
			&mut tree.children[0],
			event,
			layout,
			cursor,
			renderer,
			clipboard,
			shell,
			viewport,
		);
		let state = tree.state.downcast_mut::<SpringyState>();
		let bounds = layout.bounds();
		let over = self.enabled && cursor.is_over(bounds);
		match event {
			Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
			| Event::Touch(touch::Event::FingerPressed { .. })
				if over && !was_captured =>
			{
				state.held = true;
			}
			Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
			| Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
				state.held = false;
			}
			_ => {}
		}
		if !enabled() {
			state.scale = Spring::at(1.0);
			state.lift = Spring::at(0.0);
			return;
		}
		let now = Instant::now();
		let held = state.held && over;
		state.scale.go(
			if held {
				look::press_scale(bounds.width)
			} else {
				1.0
			},
			now,
		);
		state
			.lift
			.go(if over && !held { look::HOVER_LIFT } else { 0.0 }, now);
		if state.scale.moving(now) || state.lift.moving(now) {
			shell.request_redraw();
		}
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		let state = tree.state.downcast_ref::<SpringyState>();
		let now = Instant::now();
		let bounds = layout.bounds();
		let (scale, lift) = sprung(
			state.scale.value(now),
			state.lift.value(now),
			bounds.width,
			(self.raised)(theme),
		);
		transformed(
			renderer,
			bounds,
			scale,
			Vector::new(0.0, -lift),
			|renderer| {
				self.content.as_widget().draw(
					&tree.children[0],
					renderer,
					theme,
					style,
					layout,
					cursor,
					viewport,
				);
			},
		);
	}
}

// ------------------------------------------------------------------ squashes

/// Squashes what was just ticked, dropped or otherwise touched. Its content
/// keeps its state whether or not there is a mark.
pub fn squash<'a, Message: 'a>(
	content: impl Into<Element<'a, Message>>,
	mark: Option<Mark>,
) -> Element<'a, Message> {
	Element::new(Squash {
		content: content.into(),
		mark,
	})
}

struct Squash<'a, Message> {
	content: Element<'a, Message>,
	mark: Option<Mark>,
}

/// How far through its squash a mark is.
pub fn squashing(mark: Option<Mark>, now: Instant) -> Option<(f32, f32)> {
	let mark = mark?;
	let (k, length) = mark.cue.squash();
	Some((
		k,
		look::progress(now.saturating_duration_since(mark.at), length)?,
	))
}

/// The size something `width` wide has part way through its squash.
pub fn squashed(mark: Mark, width: f32, now: Instant) -> Option<f32> {
	let (k, t) = squashing(Some(mark), now)?;
	Some(gentle_bounce(k, width, t))
}

/// As a press does, a wide row gives by no more than a few pixels, and does not
/// swell out over what is beside it.
fn gentle_bounce(k: f32, width: f32, t: f32) -> f32 {
	let most = 2.0 * look::PRESS_INSET / (0.6 * width.max(1.0));
	if k <= most {
		look::bounce(k, t)
	} else {
		look::bounce(most, t).min(1.0)
	}
}

impl<Message> Widget<Message, Theme, Renderer> for Squash<'_, Message> {
	crate::ui::delegate::delegate!(Message, content, same;
		tag, state, children, diff, size, layout, operate, mouse_interaction, overlay);

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		self.content.as_widget_mut().update(
			tree, event, layout, cursor, renderer, clipboard, shell, viewport,
		);
		if squashing(self.mark, Instant::now()).is_some() {
			shell.request_redraw();
		}
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		let bounds = layout.bounds();
		let scale = self
			.mark
			.and_then(|mark| squashed(mark, bounds.width, Instant::now()))
			.unwrap_or(1.0);
		transformed(renderer, bounds, scale, Vector::ZERO, |renderer| {
			self.content
				.as_widget()
				.draw(tree, renderer, theme, style, layout, cursor, viewport);
		});
	}
}

// ------------------------------------------------------------------ pages

/// Slides a page in from the side it is on when `key` changes. `order` says
/// where the page stands among the others, from left to right.
pub fn page<'a, Message: 'a>(
	content: impl Into<Element<'a, Message>>,
	key: u64,
	order: u8,
) -> Element<'a, Message> {
	Element::new(Page {
		content: content.into(),
		key,
		order,
	})
}

struct Page<'a, Message> {
	content: Element<'a, Message>,
	key: u64,
	order: u8,
}

struct PageState {
	key: u64,
	order: u8,
	/// When the page on show began to slide in, and from which side.
	slide: Option<(Instant, f32)>,
}

impl PageState {
	fn progress(&self, now: Instant) -> Option<(f32, f32)> {
		let (started, side) = self.slide?;
		let t = look::progress(now.saturating_duration_since(started), look::PAGE)?;
		Some((1.0 - look::ease_out(t), side))
	}
}

impl<Message> Widget<Message, Theme, Renderer> for Page<'_, Message> {
	crate::ui::delegate::delegate!(Message, content, child;
		children, size, layout, operate, mouse_interaction, overlay);

	fn tag(&self) -> tree::Tag {
		tree::Tag::of::<PageState>()
	}

	fn state(&self) -> tree::State {
		tree::State::new(PageState {
			key: self.key,
			order: self.order,
			slide: None,
		})
	}

	fn diff(&self, tree: &mut Tree) {
		let state = tree.state.downcast_mut::<PageState>();
		if state.key != self.key {
			let side = if self.order < state.order { -1.0 } else { 1.0 };
			state.slide = enabled().then(|| (Instant::now(), side));
			state.key = self.key;
			state.order = self.order;
		}
		tree.diff_children(std::slice::from_ref(&self.content));
	}

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		self.content.as_widget_mut().update(
			&mut tree.children[0],
			event,
			layout,
			cursor,
			renderer,
			clipboard,
			shell,
			viewport,
		);
		let state = tree.state.downcast_mut::<PageState>();
		if state.progress(Instant::now()).is_some() {
			shell.request_redraw();
		}
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		let content = |renderer: &mut Renderer| {
			self.content.as_widget().draw(
				&tree.children[0],
				renderer,
				theme,
				style,
				layout,
				cursor,
				viewport,
			);
		};
		let state = tree.state.downcast_ref::<PageState>();
		let Some((rest, side)) = state.progress(Instant::now()) else {
			return content(renderer);
		};
		let Some(clip) = layout.bounds().intersection(viewport) else {
			return;
		};
		renderer.with_layer(clip, |renderer| {
			let offset = Vector::new(side * look::PAGE_SLIDE * rest, 0.0);
			renderer.with_translation(offset, |renderer| content(renderer));
		});
		// iced cannot fade a widget, but a page lies on a plain background,
		// so a veil of it that clears looks the same.
		renderer.with_layer(clip, |renderer| {
			renderer.fill_quad(
				renderer::Quad {
					bounds: clip,
					..Default::default()
				},
				theme
					.palette()
					.background
					.scale_alpha(look::PAGE_FADE * rest),
			);
		});
	}
}

// ------------------------------------------------------------------ leaves

/// The buttons a leaf may be heading for, the best first: the Life tree, or
/// More while the tree is folded into it.
const TREES: [&str; 2] = ["nav-life", "nav-more"];

/// How recently something must have been pressed in a window for its leaves to
/// be let go of there.
const RECENT: Duration = Duration::from_millis(2500);

/// Draws the leaves in the air over a window's content. `main` is whether it
/// is the window with the navigation; in another one leaves fly off `toward`
/// the side the panel is on.
pub fn leaves<'a, Message: 'a>(
	content: impl Into<Element<'a, Message>>,
	flights: &'a [Flight],
	main: bool,
	toward: Side,
) -> Element<'a, Message> {
	Element::new(LeafLayer {
		content: content.into(),
		flights,
		main,
		toward,
	})
}

struct LeafLayer<'a, Message> {
	content: Element<'a, Message>,
	flights: &'a [Flight],
	main: bool,
	toward: Side,
}

/// A flight this window is showing.
#[derive(Debug, Clone, Copy)]
struct InAir {
	flight: Flight,
	from: Point,
	to: Point,
}

#[derive(Default)]
struct LeafState {
	/// The last flight looked at, whether or not it was shown here.
	seen: u64,
	pointer: Option<Point>,
	/// When something was last pressed or typed in this window, and where the
	/// pointer was.
	touched: Option<(Instant, Point)>,
	air: Vec<InAir>,
}

/// Finds where the first of [`TREES`] is.
#[derive(Default)]
struct FindTree {
	found: [Option<Rectangle>; TREES.len()],
}

impl Operation for FindTree {
	fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
		operate(self);
	}

	fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
		let Some(id) = id else {
			return;
		};
		for (name, found) in TREES.into_iter().zip(&mut self.found) {
			if *id == Id::new(name) {
				*found = Some(bounds);
			}
		}
	}
}

impl<Message> LeafLayer<'_, Message> {
	/// Lets go of the leaves of flights not seen before.
	fn launch(
		&mut self,
		state: &mut LeafState,
		content: &mut Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		now: Instant,
	) {
		let bounds = layout.bounds();
		for flight in self.flights {
			if flight.id <= state.seen {
				continue;
			}
			state.seen = flight.id;
			let touched = state
				.touched
				.filter(|(at, _)| now.saturating_duration_since(*at) < RECENT);
			let from = match touched {
				Some((_, from)) if !flight.ambient => from,
				None if !flight.ambient => continue,
				_ if self.main => bounds.center(),
				_ => continue,
			};
			let mut find = FindTree::default();
			self.content
				.as_widget_mut()
				.operate(content, layout, renderer, &mut find);
			let to = find.found.into_iter().flatten().next().map_or_else(
				|| {
					let x = match self.toward {
						Side::Left => bounds.x - 20.0,
						Side::Right => bounds.x + bounds.width + 20.0,
					};
					Point::new(x, bounds.y + 24.0)
				},
				|tree| tree.center(),
			);
			state.air.push(InAir {
				flight: *flight,
				from,
				to,
			});
		}
		state
			.air
			.retain(|air| now < air.flight.at + air.flight.leaves.length());
	}
}

impl<Message> Widget<Message, Theme, Renderer> for LeafLayer<'_, Message> {
	crate::ui::delegate::delegate!(Message, content, child;
		children, diff, size, layout, operate, mouse_interaction, overlay);

	fn tag(&self) -> tree::Tag {
		tree::Tag::of::<LeafState>()
	}

	fn state(&self) -> tree::State {
		tree::State::new(LeafState {
			// Whatever was in the air before this window opened is not its.
			seen: self.flights.last().map_or(0, |flight| flight.id),
			..LeafState::default()
		})
	}

	fn update(
		&mut self,
		tree: &mut Tree,
		event: &Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let state = tree.state.downcast_mut::<LeafState>();
		let now = Instant::now();
		if let Some(position) = cursor.position() {
			state.pointer = Some(position);
		}
		match event {
			Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_))
			| Event::Keyboard(iced::keyboard::Event::KeyPressed { .. }) => {
				let at = state.pointer.unwrap_or_else(|| layout.bounds().center());
				state.touched = Some((now, at));
			}
			Event::Touch(
				touch::Event::FingerPressed { position, .. }
				| touch::Event::FingerLifted { position, .. },
			) => state.touched = Some((now, *position)),
			Event::Window(WindowEvent::RedrawRequested(_)) => {
				self.launch(state, &mut tree.children[0], layout, renderer, now);
				if !state.air.is_empty() {
					shell.request_redraw();
				}
			}
			_ => {}
		}
		self.content.as_widget_mut().update(
			&mut tree.children[0],
			event,
			layout,
			cursor,
			renderer,
			clipboard,
			shell,
			viewport,
		);
	}

	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		use iced::advanced::graphics::geometry::Renderer as _;
		self.content.as_widget().draw(
			&tree.children[0],
			renderer,
			theme,
			style,
			layout,
			cursor,
			viewport,
		);
		let state = tree.state.downcast_ref::<LeafState>();
		if state.air.is_empty() {
			return;
		}
		let bounds = layout.bounds();
		let mut frame = Frame::new(renderer, bounds.size());
		let origin = Vector::new(bounds.x, bounds.y);
		let colors = life_tree::colors(theme.extended_palette().is_dark);
		let now = Instant::now();
		for air in &state.air {
			let (from, to) = (air.from - origin, air.to - origin);
			let elapsed = now.saturating_duration_since(air.flight.at);
			for leaf in air.flight.leaves.each() {
				let Some(pose) = leaf.at(
					elapsed,
					(from.x, from.y),
					(to.x, to.y),
					(bounds.width, bounds.height),
				) else {
					continue;
				};
				let color = match leaf.path {
					look::Path::Brown => look::BROWN_LEAF,
					_ => colors[leaf.index % colors.len()],
				};
				draw_leaf(&mut frame, pose, leaf.size, color);
			}
		}
		let geometry = frame.into_geometry();
		renderer.with_layer(bounds, |renderer| {
			renderer.with_translation(origin, |renderer| renderer.draw_geometry(geometry));
		});
	}
}

fn draw_leaf(frame: &mut Frame, pose: look::Pose, size: f32, color: Color) {
	let size = size * pose.scale;
	let point = |(x, y): (f32, f32)| Point::new(x * size, y * size);
	let leaf = Path::new(|path| {
		path.move_to(point(look::LEAF_FROM));
		for [first, second, end] in look::LEAF_CURVES {
			path.bezier_curve_to(point(first), point(second), point(end));
		}
		path.close();
	});
	frame.with_save(|frame| {
		frame.translate(Vector::new(pose.x, pose.y));
		frame.rotate(pose.angle);
		frame.fill(&leaf, color.scale_alpha(pose.alpha));
	});
}

// ------------------------------------------------------------------ pictures

/// How far through its movement a navigation picture pressed at `pressed` is.
pub fn playing(pressed: Option<Instant>, now: Instant) -> Option<f32> {
	look::progress(
		now.saturating_duration_since(pressed.filter(|_| enabled())?),
		look::ICON,
	)
}

/// Draws one part of a picture where `part` puts it. `scale` is how many
/// pixels one unit of the picture's 24-unit square is.
pub fn posed(frame: &mut Frame, scale: f32, part: Part, draw: impl FnOnce(&mut Frame)) {
	if part.is_at_rest() {
		return draw(frame);
	}
	let (x, y) = (part.origin.0 * scale, part.origin.1 * scale);
	frame.with_save(|frame| {
		frame.translate(Vector::new(x + part.dx * scale, y + part.dy * scale));
		frame.rotate(part.angle);
		frame.scale_nonuniform(Vector::new(part.scale.0, part.scale.1));
		frame.translate(Vector::new(-x, -y));
		draw(frame);
	});
}

/// The first `share` of the length of a line through `points`.
pub fn partly_drawn(points: &[(f32, f32)], share: f32) -> Vec<(f32, f32)> {
	let length = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
	let total: f32 = points.windows(2).map(|pair| length(pair[0], pair[1])).sum();
	let mut left = total * share.clamp(0.0, 1.0);
	let mut drawn = Vec::with_capacity(points.len());
	if left <= 0.0 {
		return drawn;
	}
	drawn.extend(points.first());
	for pair in points.windows(2) {
		let (from, to) = (pair[0], pair[1]);
		let whole = length(from, to);
		if whole <= left {
			drawn.push(to);
			left -= whole;
		} else {
			let part = left / whole;
			drawn.push((
				from.0 + (to.0 - from.0) * part,
				from.1 + (to.1 - from.1) * part,
			));
			break;
		}
	}
	drawn
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_what_stands_off_the_page_rises() {
		let up = look::HOVER_LIFT;
		assert_eq!(sprung(1.0, up, 300.0, true), (1.0, up));
		assert_eq!(sprung(1.0, up, 300.0, false), (1.0, 0.0));
		assert_eq!(sprung(1.0, up, 30.0, false), (1.0, 0.0));
	}

	#[test]
	fn a_control_rises_in_whole_pixels() {
		for step in 0..=20 {
			let (_, lift) = sprung(1.0, look::HOVER_LIFT * step as f32 / 15.0, 80.0, true);
			assert_eq!(lift.fract(), 0.0);
		}
		assert_eq!(look::HOVER_LIFT.fract(), 0.0, "it comes to rest on one");
	}

	#[test]
	fn a_flat_row_stays_within_its_edges_and_a_small_button_springs_past_them() {
		assert_eq!(sprung(1.02, 0.0, 300.0, false).0, 1.0);
		assert_eq!(sprung(0.98, 0.0, 300.0, false).0, 0.98);
		assert_eq!(sprung(1.02, 0.0, 30.0, false).0, 1.02);
		assert_eq!(sprung(1.02, 0.0, 300.0, true).0, 1.02);
	}

	#[test]
	fn a_wide_row_squashes_without_swelling_over_its_neighbours() {
		let sizes = |width: f32| (0..=50).map(move |t| gentle_bounce(0.14, width, t as f32 / 50.0));
		assert!(sizes(400.0).all(|size| size <= 1.0));
		assert!(sizes(400.0).any(|size| size < 0.98), "it still gives");
		assert!(sizes(24.0).any(|size| size > 1.0));
	}
}
