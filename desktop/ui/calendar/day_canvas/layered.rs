//! A canvas that draws each of its geometries in a layer of its own.

use super::*;

/// Like `iced::widget::canvas`, except each geometry after the first is drawn
/// in its own renderer layer.
///
/// Under `iced_wgpu`, every `Geometry` in one layer batches all triangle meshes
/// before all text, which makes text from underlying grid blocks paint over an
/// opaque overlay block (such as the temporary draft block or a dragged event).
/// Putting overlay geometries into separate layers guarantees that underlying
/// blocks and their text finish rendering before the overlay paints on top.
pub(in crate::ui::calendar) struct LayeredCanvas<P> {
	pub(super) width: Length,
	pub(super) height: Length,
	program: P,
	last_mouse_interaction: Option<mouse::Interaction>,
}

impl<P> LayeredCanvas<P> {
	pub(in crate::ui::calendar) fn width(mut self, width: impl Into<Length>) -> Self {
		self.width = width.into();
		self
	}

	pub(in crate::ui::calendar) fn height(mut self, height: impl Into<Length>) -> Self {
		self.height = height.into();
		self
	}
}

impl<P: canvas::Program<Message, State = DrawState>>
	iced::advanced::Widget<Message, Theme, iced::Renderer> for LayeredCanvas<P>
{
	fn tag(&self) -> iced::advanced::widget::tree::Tag {
		struct Tag<T>(T);
		iced::advanced::widget::tree::Tag::of::<Tag<P::State>>()
	}

	fn state(&self) -> iced::advanced::widget::tree::State {
		iced::advanced::widget::tree::State::new(P::State::default())
	}

	fn size(&self) -> Size<Length> {
		Size {
			width: self.width,
			height: self.height,
		}
	}

	fn layout(
		&mut self,
		_tree: &mut iced::advanced::widget::Tree,
		_renderer: &iced::Renderer,
		limits: &iced::advanced::layout::Limits,
	) -> iced::advanced::layout::Node {
		iced::advanced::layout::atomic(limits, self.width, self.height)
	}

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &iced::Renderer,
		_clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let bounds = layout.bounds();
		let state = tree.state.downcast_mut::<P::State>();
		let is_redraw_request = matches!(
			event,
			iced::Event::Window(iced::window::Event::RedrawRequested(_))
		);

		if let Some(action) = self.program.update(state, event, bounds, cursor) {
			let (message, redraw_request, event_status) = action.into_inner();
			shell.request_redraw_at(redraw_request);
			if let Some(message) = message {
				shell.publish(message);
			}
			if event_status == iced::event::Status::Captured {
				shell.capture_event();
			}
		}

		if shell.redraw_request() != iced::window::RedrawRequest::NextFrame {
			let mouse_interaction =
				self.mouse_interaction(tree, layout, cursor, viewport, renderer);
			if is_redraw_request {
				self.last_mouse_interaction = Some(mouse_interaction);
			} else if self
				.last_mouse_interaction
				.is_some_and(|last| last != mouse_interaction)
			{
				shell.request_redraw();
			}
		}
	}

	fn mouse_interaction(
		&self,
		tree: &iced::advanced::widget::Tree,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		_viewport: &Rectangle,
		_renderer: &iced::Renderer,
	) -> mouse::Interaction {
		let bounds = layout.bounds();
		let state = tree.state.downcast_ref::<P::State>();
		self.program.mouse_interaction(state, bounds, cursor)
	}

	fn draw(
		&self,
		tree: &iced::advanced::widget::Tree,
		renderer: &mut iced::Renderer,
		theme: &Theme,
		_style: &iced::advanced::renderer::Style,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		use iced::advanced::graphics::geometry::Renderer as _;

		let bounds = layout.bounds();
		if bounds.width < 1.0 || bounds.height < 1.0 {
			return;
		}
		let Some(clip) = bounds.intersection(viewport) else {
			return;
		};

		let state = tree.state.downcast_ref::<DrawState>();
		state.viewport.set(Some(Rectangle {
			x: clip.x - bounds.x,
			y: clip.y - bounds.y,
			width: clip.width,
			height: clip.height,
		}));
		state.scrolled.set(scroll_offset(viewport));
		let layers = self.program.draw(state, renderer, theme, bounds, cursor);
		let translation = iced::Vector::new(bounds.x, bounds.y);
		let mut layers = layers.into_iter();

		if let Some(base) = layers.next() {
			renderer.with_translation(translation, |renderer| {
				renderer.draw_geometry(base);
			});
		}
		for layer in layers {
			renderer.with_layer(clip, |renderer| {
				renderer.with_translation(translation, |renderer| {
					renderer.draw_geometry(layer);
				});
			});
		}
	}
}

pub(in crate::ui::calendar) fn layered_canvas<P: canvas::Program<Message, State = DrawState>>(
	program: P,
) -> LayeredCanvas<P> {
	LayeredCanvas {
		width: Length::Fixed(100.0),
		height: Length::Fixed(100.0),
		program,
		last_mouse_interaction: None,
	}
}

impl<'a, P: canvas::Program<Message, State = DrawState> + 'a> From<LayeredCanvas<P>>
	for Element<'a, Message>
{
	fn from(canvas: LayeredCanvas<P>) -> Element<'a, Message> {
		Element::new(canvas)
	}
}
