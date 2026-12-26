//! The rules for a value a file field stores: a folder of the file's own under the
//! workspace's files folder and the file's name.

use std::path::{Component, Path, PathBuf};

/// The folder inside the workspace that holds the copies a file field names.
pub const FILES_FOLDER: &str = "files";

/// The parts of a stored file value that stay inside the files folder: not absolute, no
/// `..`, no backslash, no empty part, no platform path prefix and at most a folder and a
/// file name.
pub fn file_parts(value: &str) -> Option<Vec<&str>> {
    if value.is_empty()
        || value.contains('\0')
        || value.contains('\\')
        || value.starts_with('/')
        || value.as_bytes().get(1) == Some(&b':')
    {
        return None;
    }
    let mut parts = Vec::new();
    for part in value.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
        let mut components = Path::new(part).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) if name.to_str() == Some(part) => {}
            _ => return None,
        }
        parts.push(part);
        if parts.len() > 2 {
            return None;
        }
    }
    Some(parts)
}

/// The file's own name from a stored value, or empty when the value would leave the files
/// folder.
pub fn file_name(value: &str) -> String {
    file_parts(value)
        .and_then(|parts| parts.last().map(|part| (*part).to_string()))
        .unwrap_or_default()
}

/// The full path inside `workspace` that a stored value names, or `None` when the value
/// would leave the files folder.
pub fn path_in(workspace: &Path, value: &str) -> Option<PathBuf> {
    let parts = file_parts(value)?;
    let mut path = workspace.join(FILES_FOLDER);
    for part in parts {
        path.push(part);
    }
    Some(path)
}

/// Whether a value names a folder of its own: exactly twelve letters or digits before its
/// file name, so that the value cannot be guessed.
pub fn has_private_folder(value: &str) -> bool {
    let Some(parts) = file_parts(value) else {
        return false;
    };
    parts.len() == 2
        && parts[0].len() == 12
        && parts[0].bytes().all(|byte| byte.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_stays_inside_the_files_folder_with_at_most_two_parts() {
        assert_eq!(
            file_parts("k3f9x2abq7wz/Quote.pdf").map(|parts| parts.len()),
            Some(2)
        );
        assert!(file_parts("Quote.pdf").is_some());
        assert!(file_parts("k3f9x2abq7wz/sub/Quote.pdf").is_none());
        assert!(file_parts("../Quote.pdf").is_none());
        assert!(file_parts("a\\b").is_none());
        assert!(file_parts("/a").is_none());
        assert!(file_parts("").is_none());
        assert!(has_private_folder("k3f9x2abq7wz/Quote.pdf"));
        assert!(!has_private_folder("Quote.pdf"));
        assert!(!has_private_folder("short/Quote.pdf"));
    }
}
