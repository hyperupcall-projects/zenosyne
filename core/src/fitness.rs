// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>

//! The Fitness Tracker: workouts recorded with GPS or entered by hand, and
//! steps.
//!
//! This is a translation of FitoTrack
//! (<https://codeberg.org/jannis/FitoTrack>, commit
//! `4b389f80368896e84d665fc9f1a083df30d03629`), which is licensed under the
//! GNU General Public License, version 3 or later. Files translated from it
//! name their sources and carry that license. Storage ([`store`]), the
//! journal of a running recording ([`live`]) and how routes are packed are
//! Zenosyne's own.
//!
//! * [`activity`], [`units`], [`profile`]: what is recorded, how it is
//!   shown, and the settings
//! * [`compendium`]: what else can be entered, from OpenNutriTracker
//! * [`geo`], [`elevation`], [`calories`]: the calculations
//! * [`recorder`], [`live`] and [`service`]: recording, the one that is
//!   running, and the phone's side of it
//! * [`workout`], [`sections`], [`series`], [`stats`], [`steps`]: what was
//!   recorded and what can be read from it
//! * [`gpx`], [`archive`], [`export`], [`osm`]: files and other places
//! * [`tiles`]: pictures of the map
//!
//! Nothing here reads a sensor. The phone's service hands over what it
//! measured with the time it did, and is told what to say.

pub mod activity;
pub mod archive;
pub mod calories;
pub mod compendium;
pub mod elevation;
pub mod export;
pub mod geo;
pub mod gpx;
mod http;
pub mod info;
pub mod intervals;
pub mod live;
pub mod osm;
pub mod profile;
pub mod recorder;
pub mod sections;
pub mod series;
pub mod service;
pub mod stats;
pub mod steps;
pub mod store;
pub mod tiles;
pub mod units;
pub mod workout;
mod zip;

pub use activity::{Activities, Activity};
pub use info::{Fact, Info, Numbers};
pub use intervals::{Interval, IntervalSet};
pub use profile::{DeviceSettings, Settings};
pub use store::Store;
pub use units::Units;
pub use workout::{Origin, Track, Workout};

/// An ID for something new.
pub fn new_id() -> String {
	crate::task_work::new_id()
}
