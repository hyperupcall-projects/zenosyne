//! Websites, as a group names them and as a browser's address bar shows them.
//!
//! A site is a domain, optionally with a path: `reddit.com` or
//! `youtube.com/shorts`. A domain covers its subdomains too, so `reddit.com`
//! also matches `old.reddit.com`, and `www.` never matters. A path covers
//! itself and what lies beneath it: `youtube.com/shorts` matches
//! `m.youtube.com/shorts/abc` but not `youtube.com/shortsabc`.
//!
//! The Android service (`screentime/Sites.kt`) applies the same rules to the
//! address it reads from the browser.

/// The site as it is kept: lowercase, without a scheme, `www.`, port,
/// query or trailing slash. `None` when it is not a website at all.
pub fn normalize(input: &str) -> Option<String> {
	let (host, path) = split(input)?;
	Some(if path.is_empty() {
		host
	} else {
		format!("{host}/{path}")
	})
}

/// The host and path of an address as typed or as a browser shows it,
/// normalized as [`normalize`] does. The path has no leading slash.
pub fn split(input: &str) -> Option<(String, String)> {
	let text = input.trim().to_lowercase();
	let text = match text.find("://") {
		Some(at) => &text[at + 3..],
		None => &text,
	};
	let end = text.find(['?', '#']).unwrap_or(text.len());
	let text = &text[..end];
	let (authority, path) = match text.find('/') {
		Some(at) => (&text[..at], &text[at + 1..]),
		None => (text, ""),
	};
	let authority = authority.rsplit('@').next().unwrap_or(authority);
	let host = authority.split(':').next().unwrap_or(authority);
	let host = host.trim_end_matches('.');
	let host = host.strip_prefix("www.").unwrap_or(host);
	let valid = !host.is_empty()
		&& (host.contains('.') || host == "localhost")
		&& !host.starts_with('.')
		&& !host.contains("..")
		&& host
			.chars()
			.all(|c| c.is_alphanumeric() || c == '-' || c == '.');
	if !valid {
		return None;
	}
	let path = path.trim_matches('/');
	Some((host.to_owned(), path.to_owned()))
}

/// Whether `site` (as [`normalize`] keeps it) covers `host` and `path` (as
/// [`split`] gives them).
pub fn matches(site: &str, host: &str, path: &str) -> bool {
	let (site_host, site_path) = match site.split_once('/') {
		Some((host, path)) => (host, path),
		None => (site, ""),
	};
	let host_matches = host == site_host
		|| host
			.strip_suffix(site_host)
			.is_some_and(|rest| rest.ends_with('.'));
	if !host_matches {
		return false;
	}
	if site_path.is_empty() {
		return true;
	}
	path.strip_prefix(site_path)
		.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The registrable-looking part of a host for usage lists: `old.reddit.com`
/// is counted as `reddit.com`. Hosts under a two-letter country code with a
/// short second level (`bbc.co.uk`) keep three labels.
pub fn domain(host: &str) -> &str {
	let labels: Vec<&str> = host.split('.').collect();
	if labels.len() <= 2 {
		return host;
	}
	let last = labels[labels.len() - 1];
	let second = labels[labels.len() - 2];
	let keep = if last.len() == 2 && second.len() <= 3 {
		3
	} else {
		2
	};
	if labels.len() <= keep {
		return host;
	}
	let skip: usize = labels[..labels.len() - keep]
		.iter()
		.map(|label| label.len() + 1)
		.sum();
	&host[skip..]
}
