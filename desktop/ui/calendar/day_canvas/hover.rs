//! What is under the pointer, and how it is highlighted.

use super::*;

/// The control under the pointer, tracked separately from its event so moving
/// between controls redraws the overlay without rebuilding the cached grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui::calendar) enum HoverPart {
	Body,
	Action(Rectangle),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui::calendar) enum HoverTarget {
	Event(usize, HoverPart),
	Travel(usize),
}

impl DayCanvas {
	pub(super) fn draw_hover(&self, frame: &mut Frame, theme: &Theme, target: HoverTarget) {
		let (bounds, radius, color) = match target {
			HoverTarget::Event(index, _) => {
				let Some(block) = self.blocks.get(index) else {
					return;
				};
				(
					self.block_rect(block, frame.width()),
					self.radius_of(block, frame.width()),
					block.paint(theme, self.tuning).1,
				)
			}
			HoverTarget::Travel(index) => {
				let Some(trip) = self.travel.get(index) else {
					return;
				};
				(
					self.travel_rect(trip, frame.width()),
					joined_radius(self.trip_joined(index, frame.width())),
					on_color(self.travel_color),
				)
			}
		};
		frame.stroke(
			&inner_outline(bounds, radius, 2.0),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
		let HoverTarget::Event(index, part) = target else {
			return;
		};
		let block = &self.blocks[index];
		match part {
			HoverPart::Body => {}
			HoverPart::Action(part) => {
				let (_, primary, more) = timeline_controls(block.action_kind(), bounds);
				if block.action_kind().is_task() && part == primary {
					frame.fill(
						&Path::circle(part.center(), part.width.min(part.height) / 2.0 - 1.0),
						crate::ui::controls::card_color(theme)
							.text
							.scale_alpha(0.12),
					);
					return;
				}
				let part = snap(part);
				let radius = control_radius(snap(primary), snap(more), part);
				frame.fill(
					&Path::rounded_rectangle(part.position(), part.size(), radius),
					crate::ui::controls::card_color(theme)
						.text
						.scale_alpha(0.09),
				);
				frame.stroke(
					&inner_outline(part, radius, 1.0),
					Stroke {
						style: Style::Solid(color),
						width: 1.0,
						..Stroke::default()
					},
				);
			}
		}
	}

	#[cfg(test)]
	pub(in crate::ui::calendar) fn completion_at(
		&self,
		point: Point,
		width: f32,
	) -> Option<(&str, Completion)> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		let completion = block.completion()?;
		let bounds = self.block_rect(block, width);
		timeline_controls(block.action_kind(), bounds)
			.1
			.contains(point)
			.then_some((block.id.as_str(), completion))
	}

	/// What the note or location icon under a grid point opens, if there is
	/// one. A little slack around each icon keeps it from being missed.
	pub(in crate::ui::calendar) fn mark_at(&self, point: Point, width: f32) -> Option<Message> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		if block.note.is_none() && block.location.is_none() {
			return None;
		}
		let bounds = self.block_rect(block, width);
		let icons = if block.rail {
			rail_marks(block, bounds)
		} else {
			let label = label_bounds(block, bounds);
			let text_bottom = if label.height >= MIN_LABEL_HEIGHT {
				label_layout_with(label, &block.title, &block.when, self.title_size(), false).bottom
			} else {
				label.y
			};
			mark_slots(
				label,
				text_bottom,
				self.compact,
				marks(block.note.is_some(), block.location.is_some()),
			)
		};
		let (mark, _) = icons
			.into_iter()
			.find(|(_, rect)| mark_target(*rect).contains(point))?;
		match mark {
			Mark::Note => block
				.note
				.clone()
				.map(|id| Message::Notes(crate::notes::Action::Open(id))),
			Mark::Location => block
				.location
				.clone()
				.map(|url| Message::Travel(crate::travel::Action::OpenLocation(url))),
		}
	}

	/// The habit and day of the Record button under a grid point, if any.
	#[cfg(test)]
	pub(in crate::ui::calendar) fn record_at(
		&self,
		point: Point,
		width: f32,
	) -> Option<(&str, NaiveDate)> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		let (id, day) = block.habit.as_ref()?;
		timeline_controls(block.action_kind(), self.block_rect(block, width))
			.1
			.contains(point)
			.then_some((id.as_str(), *day))
	}

	pub(in crate::ui::calendar) fn track_hover(
		&self,
		state: &mut DrawState,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let hit = self.hover_at(cursor.position_in(bounds), bounds.width);
		let rail = cursor
			.position_in(bounds)
			.and_then(|point| self.rail_at(point));
		if state.hovered.get() == hit && state.rail.get() == rail {
			return None;
		}
		state.hovered.set(hit);
		state.rail.set(rail);
		Some(canvas::Action::request_redraw())
	}

	pub(super) fn hover_at(&self, local: Option<Point>, width: f32) -> Option<HoverTarget> {
		let point = local?;
		if self.alarm_at(point, width).is_some() {
			return None;
		}
		if let Some(index) = self.travel_hit(point, width) {
			return Some(HoverTarget::Travel(index));
		}
		let index = self.hit(Some(point), width)?;
		let block = &self.blocks[index];
		if block.pending {
			return None;
		}
		let bounds = self.block_rect(block, width);
		let (_, primary, more) = timeline_controls(block.action_kind(), bounds);
		for action in [primary, more] {
			if action.contains(point) {
				return Some(HoverTarget::Event(index, HoverPart::Action(action)));
			}
		}
		Some(HoverTarget::Event(index, HoverPart::Body))
	}

	pub(in crate::ui::calendar) fn hit(&self, local: Option<Point>, width: f32) -> Option<usize> {
		let point = local?;
		let arranged = self.arranged(width);
		arranged
			.pieces
			.iter()
			.rev()
			.filter_map(|piece| match *piece {
				GridPiece::Block(index) => Some(index),
				GridPiece::Travel(_) => None,
			})
			.find(|&index| self.block_rect(&self.blocks[index], width).contains(point))
	}
}

/// The area that answers a press on a block's icon: the icon and a little
/// around it.
fn mark_target(icon: Rectangle) -> Rectangle {
	const SLACK: f32 = 2.0;
	Rectangle::new(
		Point::new(icon.x - SLACK, icon.y - SLACK),
		Size::new(icon.width + 2.0 * SLACK, icon.height + 2.0 * SLACK),
	)
}
