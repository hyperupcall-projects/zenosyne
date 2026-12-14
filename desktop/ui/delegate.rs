//! Most custom widgets wrap one other widget and change only a little of what
//! it does. [`delegate!`] writes the rest of their `Widget` methods, which
//! just pass the call on.

/// Writes `Widget` methods that pass straight on to `self.$content`:
///
/// ```ignore
/// delegate!(Message, content, child; children, diff, size, layout, draw);
/// ```
///
/// `child` keeps the content's tree as the wrapper's only child. `same` hands
/// the wrapper's own tree to the content, so the content keeps its state
/// whether or not it is wrapped; only `same` passes on `tag` and `state`.
/// `traverse` is `operate` reaching the content through
/// `Operation::traverse`, as a container does.
macro_rules! delegate {
	($message:ty, $content:tt, $mode:ident; $($method:ident),+ $(,)?) => {
		$($crate::ui::delegate::delegate!(@$method $message, $content, $mode);)+
	};

	(@tree child $tree:ident) => { &$tree.children[0] };
	(@tree same $tree:ident) => { $tree };
	(@tree_mut child $tree:ident) => { &mut $tree.children[0] };
	(@tree_mut same $tree:ident) => { $tree };

	(@tag $message:ty, $content:tt, same) => {
		fn tag(&self) -> ::iced::advanced::widget::tree::Tag {
			self.$content.as_widget().tag()
		}
	};
	(@state $message:ty, $content:tt, same) => {
		fn state(&self) -> ::iced::advanced::widget::tree::State {
			self.$content.as_widget().state()
		}
	};
	(@children $message:ty, $content:tt, child) => {
		fn children(&self) -> Vec<::iced::advanced::widget::Tree> {
			vec![::iced::advanced::widget::Tree::new(&self.$content)]
		}
	};
	(@children $message:ty, $content:tt, same) => {
		fn children(&self) -> Vec<::iced::advanced::widget::Tree> {
			self.$content.as_widget().children()
		}
	};
	(@diff $message:ty, $content:tt, child) => {
		fn diff(&self, tree: &mut ::iced::advanced::widget::Tree) {
			tree.diff_children(std::slice::from_ref(&self.$content));
		}
	};
	(@diff $message:ty, $content:tt, same) => {
		fn diff(&self, tree: &mut ::iced::advanced::widget::Tree) {
			self.$content.as_widget().diff(tree);
		}
	};
	(@size $message:ty, $content:tt, $mode:ident) => {
		fn size(&self) -> ::iced::Size<::iced::Length> {
			self.$content.as_widget().size()
		}
	};
	(@layout $message:ty, $content:tt, $mode:ident) => {
		fn layout(
			&mut self,
			tree: &mut ::iced::advanced::widget::Tree,
			renderer: &::iced::Renderer,
			limits: &::iced::advanced::layout::Limits,
		) -> ::iced::advanced::layout::Node {
			self.$content.as_widget_mut().layout(
				$crate::ui::delegate::delegate!(@tree_mut $mode tree),
				renderer,
				limits,
			)
		}
	};
	(@operate $message:ty, $content:tt, $mode:ident) => {
		fn operate(
			&mut self,
			tree: &mut ::iced::advanced::widget::Tree,
			layout: ::iced::advanced::Layout<'_>,
			renderer: &::iced::Renderer,
			operation: &mut dyn ::iced::advanced::widget::Operation,
		) {
			self.$content.as_widget_mut().operate(
				$crate::ui::delegate::delegate!(@tree_mut $mode tree),
				layout,
				renderer,
				operation,
			);
		}
	};
	(@traverse $message:ty, $content:tt, $mode:ident) => {
		fn operate(
			&mut self,
			tree: &mut ::iced::advanced::widget::Tree,
			layout: ::iced::advanced::Layout<'_>,
			renderer: &::iced::Renderer,
			operation: &mut dyn ::iced::advanced::widget::Operation,
		) {
			operation.traverse(&mut |operation| {
				self.$content.as_widget_mut().operate(
					$crate::ui::delegate::delegate!(@tree_mut $mode tree),
					layout,
					renderer,
					operation,
				);
			});
		}
	};
	(@update $message:ty, $content:tt, $mode:ident) => {
		fn update(
			&mut self,
			tree: &mut ::iced::advanced::widget::Tree,
			event: &::iced::Event,
			layout: ::iced::advanced::Layout<'_>,
			cursor: ::iced::mouse::Cursor,
			renderer: &::iced::Renderer,
			clipboard: &mut dyn ::iced::advanced::Clipboard,
			shell: &mut ::iced::advanced::Shell<'_, $message>,
			viewport: &::iced::Rectangle,
		) {
			self.$content.as_widget_mut().update(
				$crate::ui::delegate::delegate!(@tree_mut $mode tree),
				event,
				layout,
				cursor,
				renderer,
				clipboard,
				shell,
				viewport,
			);
		}
	};
	(@draw $message:ty, $content:tt, $mode:ident) => {
		fn draw(
			&self,
			tree: &::iced::advanced::widget::Tree,
			renderer: &mut ::iced::Renderer,
			theme: &::iced::Theme,
			style: &::iced::advanced::renderer::Style,
			layout: ::iced::advanced::Layout<'_>,
			cursor: ::iced::mouse::Cursor,
			viewport: &::iced::Rectangle,
		) {
			self.$content.as_widget().draw(
				$crate::ui::delegate::delegate!(@tree $mode tree),
				renderer,
				theme,
				style,
				layout,
				cursor,
				viewport,
			);
		}
	};
	(@mouse_interaction $message:ty, $content:tt, $mode:ident) => {
		fn mouse_interaction(
			&self,
			tree: &::iced::advanced::widget::Tree,
			layout: ::iced::advanced::Layout<'_>,
			cursor: ::iced::mouse::Cursor,
			viewport: &::iced::Rectangle,
			renderer: &::iced::Renderer,
		) -> ::iced::mouse::Interaction {
			self.$content.as_widget().mouse_interaction(
				$crate::ui::delegate::delegate!(@tree $mode tree),
				layout,
				cursor,
				viewport,
				renderer,
			)
		}
	};
	(@overlay $message:ty, $content:tt, $mode:ident) => {
		fn overlay<'b>(
			&'b mut self,
			tree: &'b mut ::iced::advanced::widget::Tree,
			layout: ::iced::advanced::Layout<'b>,
			renderer: &::iced::Renderer,
			viewport: &::iced::Rectangle,
			translation: ::iced::Vector,
		) -> Option<::iced::advanced::overlay::Element<'b, $message, ::iced::Theme, ::iced::Renderer>> {
			self.$content.as_widget_mut().overlay(
				$crate::ui::delegate::delegate!(@tree_mut $mode tree),
				layout,
				renderer,
				viewport,
				translation,
			)
		}
	};
}

pub(crate) use delegate;
