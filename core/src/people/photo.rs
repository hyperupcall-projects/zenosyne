//! Contacts' pictures, fetched from Google and kept under the cache directory,
//! so the People screen shows them at once next time, and offline.
//!
//! A picture is filed under its address. Google gives a changed picture a new
//! address, so a file never needs refreshing.

use std::io::Write;
use std::path::{Path, PathBuf};

/// More than any contact photo Google serves.
const LIMIT: u64 = 2 * 1024 * 1024;

/// Where pictures are kept. They are personal details, so the directory is
/// readable by this user only.
pub fn directory() -> Option<PathBuf> {
	Some(
		crate::config::project_dirs()?
			.cache_dir()
			.join("contact-photos"),
	)
}

/// The picture at `url`: from `dir` if it was fetched before, else from
/// Google, then kept in `dir`. `None` if it can't be had. Blocking.
pub fn fetch(dir: Option<&Path>, url: &str) -> Option<Vec<u8>> {
	let file = dir.map(|dir| dir.join(file_name(url)));
	if let Some(bytes) = file
		.as_deref()
		.and_then(|file| std::fs::read(file).ok())
		.filter(|bytes| !bytes.is_empty())
	{
		return Some(bytes);
	}
	// Photo addresses work without a sign-in.
	let response = match crate::calendar::api::agent().get(url).call() {
		Ok(response) => response,
		Err(error) => {
			log::debug!("could not fetch a contact photo: {error}");
			return None;
		}
	};
	if !response.status().is_success() {
		log::debug!("contact photo: HTTP {}", response.status());
		return None;
	}
	let bytes = response
		.into_body()
		.with_config()
		.limit(LIMIT)
		.read_to_vec()
		.ok()
		.filter(|bytes| !bytes.is_empty())?;
	if let (Some(dir), Some(file)) = (dir, &file)
		&& let Err(error) = keep(dir, file, &bytes)
	{
		log::warn!("could not keep a contact photo: {error}");
	}
	Some(bytes)
}

fn keep(dir: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
	let mut builder = std::fs::DirBuilder::new();
	builder.recursive(true);
	#[cfg(unix)]
	{
		use std::os::unix::fs::DirBuilderExt;
		builder.mode(0o700);
	}
	builder.create(dir)?;
	// Written aside and moved into place, so a reader never sees half a file.
	let mut part = tempfile::NamedTempFile::new_in(dir)?;
	part.write_all(bytes)?;
	part.persist(file).map_err(|error| error.error)?;
	Ok(())
}

/// The file a picture is kept in, the same from run to run.
fn file_name(url: &str) -> String {
	// FNV-1a: stable across Rust versions, unlike the standard hasher.
	let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
		(hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
	});
	format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_kept_picture_is_read_from_the_disk_without_asking_google() {
		let dir = tempfile::tempdir().unwrap();
		// An address that would fail if it were asked.
		let url = "https://photo.invalid/a=s100";
		assert_eq!(file_name(url), file_name(url));
		assert_ne!(file_name(url), file_name("https://photo.invalid/b=s100"));
		keep(dir.path(), &dir.path().join(file_name(url)), b"picture").unwrap();
		assert_eq!(
			fetch(Some(dir.path()), url).as_deref(),
			Some(&b"picture"[..])
		);
	}
}
