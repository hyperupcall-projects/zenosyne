//! The line icons of the task lists: what can be done to a task, and what a
//! row says about it. Drawn like the tabs' icons, and shared by the desktop
//! and phone.

use super::tab_icons::TabIcon;
use crate::more_menu::Shape;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskIcon {
	/// Finish it.
	Done,
	/// Plan it for today.
	Today,
	/// A day, or planning for another one.
	Day,
	Backlog,
	/// Three dots, for a menu.
	More,
	Edit,
	Ignore,
	Delete,
	/// The field that finds or adds a task.
	Find,
	/// Show the list a card at a time.
	Cards,
	/// Show the cards as a list.
	List,
	/// Put away a message.
	Close,
	/// Folded, pointing at its heading; turned down once open.
	Folded,
	Unfolded,
}

impl TaskIcon {
	pub const ALL: [Self; 14] = [
		Self::Done,
		Self::Today,
		Self::Day,
		Self::Backlog,
		Self::More,
		Self::Edit,
		Self::Ignore,
		Self::Delete,
		Self::Find,
		Self::Cards,
		Self::List,
		Self::Close,
		Self::Folded,
		Self::Unfolded,
	];

	pub fn picture(self) -> &'static [Shape] {
		match self {
			Self::Done => &[Shape::Lines(&[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)])],
			Self::Today => TabIcon::Today.picture(),
			Self::Day => TabIcon::Schedule.picture(),
			Self::Backlog => TabIcon::Backlog.picture(),
			Self::More => &[
				Shape::Circle {
					x: 5.0,
					y: 12.0,
					radius: 0.6,
				},
				Shape::Circle {
					x: 12.0,
					y: 12.0,
					radius: 0.6,
				},
				Shape::Circle {
					x: 19.0,
					y: 12.0,
					radius: 0.6,
				},
			],
			Self::Edit => &[Shape::Polygon(&[
				(4.0, 20.0),
				(5.0, 16.0),
				(16.5, 4.5),
				(19.5, 7.5),
				(8.0, 19.0),
			])],
			Self::Ignore => &[
				Shape::Circle {
					x: 12.0,
					y: 12.0,
					radius: 8.5,
				},
				Shape::Lines(&[(6.0, 6.0), (18.0, 18.0)]),
			],
			Self::Delete => &[
				Shape::Lines(&[(4.5, 7.0), (19.5, 7.0)]),
				Shape::Lines(&[(9.0, 7.0), (9.0, 4.5), (15.0, 4.5), (15.0, 7.0)]),
				Shape::Lines(&[(6.5, 7.0), (7.5, 20.0), (16.5, 20.0), (17.5, 7.0)]),
			],
			Self::Find => &[
				Shape::Circle {
					x: 11.0,
					y: 11.0,
					radius: 6.5,
				},
				Shape::Lines(&[(16.0, 16.0), (20.5, 20.5)]),
			],
			Self::Cards => &[
				Shape::RoundedRect {
					x: 4.0,
					y: 8.0,
					width: 16.0,
					height: 12.0,
					radius: 2.5,
				},
				Shape::Lines(&[(6.5, 4.5), (17.5, 4.5)]),
			],
			Self::List => &[
				Shape::Lines(&[(4.5, 6.5), (19.5, 6.5)]),
				Shape::Lines(&[(4.5, 12.0), (19.5, 12.0)]),
				Shape::Lines(&[(4.5, 17.5), (19.5, 17.5)]),
			],
			Self::Close => &[
				Shape::Lines(&[(6.0, 6.0), (18.0, 18.0)]),
				Shape::Lines(&[(18.0, 6.0), (6.0, 18.0)]),
			],
			Self::Folded => &[Shape::Lines(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)])],
			Self::Unfolded => &[Shape::Lines(&[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)])],
		}
	}
}
