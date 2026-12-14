//! Where the pointer last was over the day view.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct PointerSample {
	pub(super) y: f32,
	pub(super) height: f32,
}

thread_local! {
	pub(super) static ROOT_BOUNDS: std::cell::Cell<Rectangle> = const { std::cell::Cell::new(Rectangle::new(Point::ORIGIN, Size::ZERO)) };
	pub(super) static CREATE_ANCHOR: std::cell::Cell<Rectangle> = const { std::cell::Cell::new(Rectangle::new(Point::ORIGIN, Size::ZERO)) };
	/// The last cursor position seen by [`pointer_watch`], in window coordinates.
	pub(super) static CURSOR: std::cell::Cell<Point> = const { std::cell::Cell::new(Point::ORIGIN) };
	/// The last cursor position seen inside the day view. Kept per-thread so
	/// it needs no locking and never leaks across a test's simulations.
	pub(super) static SAMPLE: std::cell::Cell<PointerSample> = const {
		std::cell::Cell::new(PointerSample {
			y: 0.0,
			height: 0.0,
		})
	};
}

pub(crate) fn record_pointer(y: f32, height: f32) {
	SAMPLE.with(|sample| sample.set(PointerSample { y, height }));
}

/// True when the latest click landed in the top half of the day view.
pub fn click_was_in_the_top_half() -> bool {
	SAMPLE.with(|sample| {
		let sample = sample.get();
		sample.height <= 0.0 || sample.y <= sample.height / 2.0
	})
}

/// Hangs the new-event popup from the cursor, for views without a time grid to
/// anchor it to.
pub(crate) fn anchor_draft_at_pointer() {
	let cursor = CURSOR.with(|cursor| cursor.get());
	CREATE_ANCHOR.with(|anchor| anchor.set(Rectangle::new(cursor, Size::ZERO)));
}

/// Remembers the cursor inside the day view without sending a message.
///
/// A message on every move would rebuild the grid while the pointer travels.
/// The click handler reads the sample after this widget has stored it.
pub(super) fn pointer_watch<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	Element::new(PointerWatch {
		content: content.into(),
	})
}

pub(super) struct PointerWatch<'a> {
	pub(super) content: Element<'a, Message>,
}

impl iced::advanced::widget::Widget<Message, Theme, Renderer> for PointerWatch<'_> {
	crate::ui::delegate::delegate!(Message, content, same;
		tag, state, children, diff, size, layout, traverse, draw, mouse_interaction, overlay);

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		ROOT_BOUNDS.with(|root| root.set(layout.bounds()));
		if let Some(point) = cursor.position_in(layout.bounds()) {
			record_pointer(point.y, layout.bounds().height);
		}
		if let Some(position) = cursor.position() {
			CURSOR.with(|cursor| cursor.set(position));
		}

		self.content.as_widget_mut().update(
			tree, event, layout, cursor, renderer, clipboard, shell, viewport,
		);
	}
}
