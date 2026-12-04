//! The caller's folder, canonical (§1.9): a page belongs to a real,
//! absolute directory, resolved here on this machine, never to the text the
//! host wrote. That text is kept too: the desk matches by it.

use std::path::Path;

use cards_spec::page::record::CWD_MAX;

/// `params.cwd` resolved: a real, absolute, UTF-8 directory of at most
/// [`CWD_MAX`] bytes; or why not, for `cards_page: this chat's folder can't
/// be resolved (<why>); a page needs one`.
pub fn canonical(given: Option<&str>) -> Result<String, String> {
    let Some(given) = given else {
        return Err("the host gave none".into());
    };
    if !given.starts_with('/') {
        return Err(format!("{given:?} isn't absolute"));
    }
    let real = match std::fs::canonicalize(given) {
        Ok(p) => p,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(format!("{given} doesn't exist")),
        Err(e) => return Err(format!("{given}: {e}")),
    };
    match std::fs::metadata(&real) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err(format!("{given} isn't a folder")),
        Err(e) => return Err(format!("{given}: {e}")),
    }
    let Some(s) = real.to_str() else {
        return Err(format!("{given} resolves to a path that isn't UTF-8"));
    };
    if s.len() > CWD_MAX {
        return Err(format!("{given} resolves to a path over {CWD_MAX} bytes"));
    }
    Ok(s.to_string())
}

/// A path as a refusal shows it: under the user's home, `~/…`.
pub fn shown(path: &str, home: &Path) -> String {
    let Some(home) = home.to_str().map(|h| h.trim_end_matches('/')) else { return path.to_string() };
    if home.is_empty() {
        return path.to_string();
    }
    match path.strip_prefix(home) {
        Some("") => "~".to_string(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_string(),
    }
}
