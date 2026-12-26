//! Adds Blank to the Linux application menu when it runs from an AppImage.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use blank_core::APP_ID;
use blank_editor_wire::FileKind;

/// Blank's icon as the menu shows it.
const ICON: &[u8] = include_bytes!("../assets/brand/icon_512x512.png");

/// The MIME type of a copy of a business.
const COPY_MIME: &str = "application/x-blank-copy";

/// Puts Blank's menu entry and icon in the person's own folders for the AppImage at
/// `APPIMAGE`. Does nothing outside an AppImage; a failure is logged and never stops Blank
/// from starting.
pub fn install() {
    let Some(appimage) = env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    else {
        return;
    };
    let Some(data) = data_home() else {
        tracing::warn!("could not add Blank to the application menu: the home folder is not known");
        return;
    };
    if let Err(error) = write_icon(&data) {
        tracing::warn!(%error, "could not add Blank's icon to the application menu");
    }
    if let Err(error) = write_copy_mime(&data) {
        tracing::warn!(%error, "could not add Blank copy's MIME type");
    }
    if let Err(error) = write_entry(&data, &appimage) {
        tracing::warn!(%error, "could not add Blank to the application menu");
    }
}

/// The person's own data folder: `$XDG_DATA_HOME` when absolute, else `~/.local/share`.
fn data_home() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".local/share"))
        })
}

/// Writes Blank's icon into the hicolor theme at 512 by 512 when it differs from what is
/// there.
fn write_icon(data_home: &Path) -> Result<()> {
    let path = data_home
        .join("icons/hicolor/512x512/apps")
        .join(format!("{APP_ID}.png"));
    write_if_changed(&path, ICON).with_context(|| format!("writing {}", path.display()))
}

/// Writes Blank copy's MIME type when it differs from what is there.
fn write_copy_mime(data_home: &Path) -> Result<()> {
    let path = data_home
        .join("mime/packages")
        .join(format!("{APP_ID}.xml"));
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n\
         \x20 <mime-type type=\"{COPY_MIME}\">\n\
         \x20   <comment>Blank copy</comment>\n\
         \x20   <glob pattern=\"*.blank\"/>\n\
         \x20 </mime-type>\n\
         </mime-info>\n"
    );
    write_if_changed(&path, text.as_bytes()).with_context(|| format!("writing {}", path.display()))
}

/// Writes Blank's menu entry for the AppImage at `appimage` when it differs from what is
/// there.
fn write_entry(data_home: &Path, appimage: &Path) -> Result<()> {
    let path = data_home
        .join("applications")
        .join(format!("{APP_ID}.desktop"));
    let text = entry_text(appimage);
    write_if_changed(&path, text.as_bytes()).with_context(|| format!("writing {}", path.display()))
}

/// The menu entry: runs `appimage`, passes a file to open, and lists every kind of file
/// Blank opens. It never names Blank as the default for any kind.
fn entry_text(appimage: &Path) -> String {
    let mut types: Vec<&str> = Vec::new();
    for kind in FileKind::ALL {
        for extension in kind
            .saving_extensions()
            .iter()
            .chain(kind.reading_only_extensions())
        {
            match mime_type(extension) {
                Some(mime) if !types.contains(&mime) => types.push(mime),
                Some(_) => {}
                None => tracing::warn!(%extension, "no MIME type for an ending Blank opens"),
            }
        }
    }
    if !types.contains(&COPY_MIME) {
        types.push(COPY_MIME);
    }
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Blank\n\
         Comment=Open Excel, Word and PDF files\n\
         Exec={} %f\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Office;\n\
         StartupWMClass={APP_ID}\n\
         MimeType={};\n",
        quote_exec(appimage),
        types.join(";"),
    )
}

/// `path` as one quoted `Exec` argument, with characters the menu format reserves escaped.
fn quote_exec(path: &Path) -> String {
    let mut quoted = String::from("\"");
    for ch in path.to_string_lossy().chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    quoted
}

/// The usual MIME type for a file ending Blank opens, without the dot.
fn mime_type(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xlsm" => "application/vnd.ms-excel.sheet.macroEnabled.12",
        "xltx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
        "xltm" => "application/vnd.ms-excel.template.macroEnabled.12",
        "csv" => "text/csv",
        "tsv" | "tab" => "text/tab-separated-values",
        "xls" | "xlt" => "application/vnd.ms-excel",
        "xlsb" => "application/vnd.ms-excel.sheet.binary.macroEnabled.12",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "slk" => "application/x-sylk",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "docm" => "application/vnd.ms-word.document.macroEnabled.12",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ott" => "application/vnd.oasis.opendocument.text-template",
        "fodt" => "application/vnd.oasis.opendocument.text-flat-xml",
        "rtf" => "application/rtf",
        "txt" | "text" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "html" | "htm" => "text/html",
        "xhtml" => "application/xhtml+xml",
        "tex" | "latex" | "ltx" => "text/x-tex",
        "doc" => "application/msword",
        "dot" => "application/msword-template",
        "dotx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
        "dotm" => "application/vnd.ms-word.template.macroEnabled.12",
        "mht" | "mhtml" => "application/x-mimearchive",
        "pdf" => "application/pdf",
        _ => return None,
    })
}

/// Writes `bytes` to `path` when the file does not already hold them, making its folder
/// first.
fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).ok().as_deref() == Some(bytes) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, bytes)
}
