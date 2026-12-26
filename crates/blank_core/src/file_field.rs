//! The rules for a value a file field stores: the place of a file inside the workspace's
//! files folder, most often a folder of its own and the file's name.

use std::path::{Component, Path, PathBuf};

/// The folder inside the workspace that holds the copies a file field names.
pub const FILES_FOLDER: &str = "files";

/// The parts of a stored file value that stay inside the files folder: not absolute, no
/// `..`, no empty part and no platform path prefix.
pub fn file_parts(value: &str) -> Option<Vec<&str>> {
    if value.is_empty()
        || value.contains('\0')
        || value.starts_with('/')
        || value.starts_with('\\')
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
    fn a_value_stays_inside_the_files_folder() {
        for (value, count) in [
            ("Quote.pdf", 1),
            ("k3f9x2abq7wz/Quote.pdf", 2),
            ("Quotes/2026/Quote.pdf", 3),
        ] {
            assert_eq!(file_parts(value).map(|parts| parts.len()), Some(count));
        }
        for value in [
            "",
            "/a",
            "\\a",
            "../Quote.pdf",
            "a/../Quote.pdf",
            "a//b",
            "a/./b",
        ] {
            assert!(file_parts(value).is_none(), "{value}");
        }
        assert!(has_private_folder("k3f9x2abq7wz/Quote.pdf"));
        assert!(!has_private_folder("Quote.pdf"));
        assert!(!has_private_folder("short/Quote.pdf"));
        assert!(!has_private_folder("k3f9x2abq7wz/sub/Quote.pdf"));
    }
}
