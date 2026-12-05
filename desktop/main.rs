//! Zenosyne: master the day with Zenosyne.

use zenosyne::cli::{self, Mode};
use zenosyne::{dock, panel, webextension};

fn main() -> iced::Result {
	if iced_webview::cef_subprocess_check() {
		return Ok(());
	}
	let mode = match cli::parse(std::env::args()) {
		Ok(mode) => mode,
		Err(error) => error.exit(),
	};

	let result = match mode {
		Mode::Help => cli::print_help().map_err(anyhow::Error::from),
		Mode::Dock => dock::run(),
		Mode::Daemon => panel::run(),
		Mode::WebExtension => webextension::run(),
		Mode::Sidebar => {
			env_logger::Builder::from_env(
				env_logger::Env::default().default_filter_or("zenosyne=info"),
			)
			.init();
			let result = panel::layer::run();
			zenosyne::window_effect::shutdown();
			result.map_err(anyhow::Error::from)
		}
		Mode::Add => {
			env_logger::Builder::from_env(
				env_logger::Env::default().default_filter_or("zenosyne=info"),
			)
			.init();
			let result = panel::layer::run_task_popover();
			zenosyne::window_effect::shutdown();
			result.map_err(anyhow::Error::from)
		}
		Mode::CheckTimeBlocks => {
			let settings = zenosyne_core::config::Config::load().calendar;
			zenosyne_core::calendar::api::block_sync::report(&settings)
				.map(|report| print!("{report}"))
				.map_err(anyhow::Error::msg)
		}
	};
	if let Err(error) = result {
		eprintln!("zenosyne: {error:#}");
		std::process::exit(1);
	}
	Ok(())
}
