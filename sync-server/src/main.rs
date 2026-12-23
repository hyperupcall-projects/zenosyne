//! The program around the server: where it keeps its files, and its password.
use std::{
	fs::{self, OpenOptions, Permissions},
	io::{self, Write},
	os::unix::fs::{OpenOptionsExt, PermissionsExt},
	path::{Path, PathBuf},
	process::ExitCode,
};

use zenosyne_sync_server::Server;

const USAGE: &str = "\
Keeps Zenosyne's devices in sync.

Usage:
  zenosyne-sync-server [--listen ADDRESS:PORT] [--data DIRECTORY]
  zenosyne-sync-server password [--data DIRECTORY]

The first form runs the server. The second prints the password to enter on each
device, which is made up the first time either is run.

  --listen   Where to listen. Default: 127.0.0.1:8090, reachable from this
             computer only. Traffic is not encrypted, so put it behind
             `tailscale serve` rather than listening on the network.
  --data     Where to keep the data. Default:
             $XDG_DATA_HOME/zenosyne-sync-server
";

const LISTEN: &str = "127.0.0.1:8090";

struct Arguments {
	password: bool,
	listen: String,
	data: PathBuf,
}

/// `None` when help was asked for.
fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Option<Arguments>, String> {
	let mut parsed = Arguments {
		password: false,
		listen: LISTEN.into(),
		data: PathBuf::new(),
	};
	while let Some(argument) = arguments.next() {
		let mut value = || arguments.next().ok_or(format!("{argument} needs a value"));
		match argument.as_str() {
			"password" => parsed.password = true,
			"--listen" => parsed.listen = value()?,
			"--data" => parsed.data = value()?.into(),
			"-h" | "--help" => return Ok(None),
			_ => return Err(format!("unknown argument: {argument}")),
		}
	}
	if parsed.data.as_os_str().is_empty() {
		parsed.data = std::env::var_os("XDG_DATA_HOME")
			.map(PathBuf::from)
			.filter(|path| path.is_absolute())
			.or_else(|| std::env::home_dir().map(|home| home.join(".local/share")))
			.ok_or("no home directory; use --data")?
			.join("zenosyne-sync-server");
	}
	Ok(Some(parsed))
}

/// Four groups of six, 120 bits: too many to guess, and few enough to
/// type on a phone. Without the letters and digits that look alike.
fn make_password() -> io::Result<String> {
	const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
	let mut random = [0_u8; 24];
	getrandom::fill(&mut random).map_err(io::Error::other)?;
	let letters: Vec<char> = random
		.iter()
		.map(|byte| char::from(LETTERS[usize::from(byte % 32)]))
		.collect();
	Ok(letters
		.chunks(6)
		.map(String::from_iter)
		.collect::<Vec<_>>()
		.join("-"))
}

/// The password kept in `directory`, made up if there is none yet.
fn password(directory: &Path) -> io::Result<String> {
	let path = directory.join("password");
	// Fails if it is there, so two at once do not make up two.
	match OpenOptions::new()
		.write(true)
		.create_new(true)
		.mode(0o600)
		.open(&path)
	{
		Ok(mut file) => writeln!(file, "{}", make_password()?)?,
		Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
		Err(error) => return Err(error),
	}
	let password = fs::read_to_string(&path)?.trim().to_owned();
	if password.len() < 12 {
		return Err(io::Error::other(format!(
			"{} holds fewer than 12 characters; delete it to have one made up",
			path.display()
		)));
	}
	Ok(password)
}

fn run() -> Result<(), String> {
	let Some(arguments) = parse(std::env::args().skip(1))? else {
		print!("{USAGE}");
		return Ok(());
	};
	let data = &arguments.data;
	let describe = |error: io::Error| format!("{}: {error}", data.display());
	fs::create_dir_all(data).map_err(describe)?;
	fs::set_permissions(data, Permissions::from_mode(0o700)).map_err(describe)?;
	let password = password(data).map_err(describe)?;
	if arguments.password {
		println!("{password}");
		return Ok(());
	}
	let server = Server::open(&data.join("sync.sqlite3"), &arguments.listen, &password)
		.map_err(|error| format!("could not start on {}: {error}", arguments.listen))?;
	eprintln!("listening on {}", arguments.listen);
	server.run();
	Ok(())
}

fn main() -> ExitCode {
	match run() {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => {
			eprintln!("zenosyne-sync-server: {error}");
			ExitCode::FAILURE
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_password_is_made_up_once_and_kept_private() {
		let directory = tempfile::tempdir().unwrap();
		let first = password(directory.path()).unwrap();
		assert_eq!(first.len(), 27);
		assert_eq!(password(directory.path()).unwrap(), first);
		let mode = fs::metadata(directory.path().join("password"))
			.unwrap()
			.permissions()
			.mode();
		assert_eq!(mode & 0o777, 0o600);
		assert_ne!(make_password().unwrap(), make_password().unwrap());
	}

	#[test]
	fn a_password_that_could_be_guessed_is_refused() {
		let directory = tempfile::tempdir().unwrap();
		fs::write(directory.path().join("password"), "hunter2\n").unwrap();
		assert!(password(directory.path()).is_err());
	}

	#[test]
	fn arguments_are_read() {
		let parse = |line: &str| parse(line.split_whitespace().map(str::to_owned));
		let given = parse("--listen 127.0.0.1:1 --data /d").unwrap().unwrap();
		assert_eq!(
			(given.listen.as_str(), given.data.to_str(), given.password),
			("127.0.0.1:1", Some("/d"), false)
		);
		let given = parse("password --data /d").unwrap().unwrap();
		assert!(given.password);
		assert_eq!(given.listen, LISTEN);
		assert!(parse("--help").unwrap().is_none());
		assert!(parse("--listen").is_err());
		assert!(parse("--port 1").is_err());
	}
}
