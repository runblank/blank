//! Which files Meta takes, and how large they may be.

use crate::{FileRef, Header, Refusal};

/// One kind of file at the top of a template or on a card.
pub struct FileRule {
    endings: &'static [&'static str],
    /// The most megabytes, in tenths.
    tenths: u64,
    /// What to choose, as the refusal says it.
    what: &'static str,
}

const IMAGE: FileRule = FileRule {
    endings: &["jpg", "jpeg", "png"],
    tenths: 50,
    what: "a JPG or PNG",
};
const VIDEO: FileRule = FileRule {
    endings: &["mp4"],
    tenths: 160,
    what: "an MP4",
};
const GIF: FileRule = FileRule {
    endings: &["mp4"],
    tenths: 35,
    what: "an MP4",
};
const DOCUMENT: FileRule = FileRule {
    endings: &["pdf"],
    tenths: 1000,
    what: "a PDF",
};

impl FileRule {
    /// The rule for a card, which has a picture or a video.
    pub fn card(video: bool) -> &'static FileRule {
        if video { &VIDEO } else { &IMAGE }
    }

    /// The rule for what stands at the top, when that is a file.
    pub fn header(header: &Header) -> Option<&'static FileRule> {
        match header {
            Header::Image { .. } => Some(&IMAGE),
            Header::Video { .. } => Some(&VIDEO),
            Header::Gif { .. } => Some(&GIF),
            Header::Document { .. } => Some(&DOCUMENT),
            Header::None | Header::Text { .. } | Header::Location { .. } => None,
        }
    }

    /// The endings of a name that fit.
    pub fn endings(&self) -> &'static [&'static str] {
        self.endings
    }

    fn limit(&self) -> String {
        format!("{}, up to {} MB.", self.what, tenths(self.tenths))
    }

    /// What is said while nobody has chosen a file.
    pub fn choose(&self) -> String {
        format!("Choose {}", self.limit())
    }

    /// What is wrong with the chosen file.
    pub fn wrong(&self, file: &FileRef) -> Option<String> {
        let fits = file.name.rsplit_once('.').is_some_and(|(_, ending)| {
            let ending = ending.to_ascii_lowercase();
            self.endings.contains(&ending.as_str())
        });
        let small = file.size.saturating_mul(10) <= self.tenths * 1024 * 1024;
        (!fits || !small).then(|| format!("{} won't work here. Choose {}", file.name, self.limit()))
    }
}

/// A number given in tenths, without the tenth when there is none.
pub fn tenths(number: u64) -> String {
    match number % 10 {
        0 => (number / 10).to_string(),
        tenth => format!("{}.{tenth}", number / 10),
    }
}

/// What can be added to an everyday message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Attached {
    /// Blank makes a photo smaller by itself, so it is never too large.
    Photo,
    Video,
    Document,
    Sticker,
}

impl Attached {
    /// The endings of a name that fit.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Attached::Photo => &["jpg", "jpeg", "png", "webp"],
            Attached::Video => &["mp4", "3gp"],
            Attached::Document => &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt"],
            Attached::Sticker => &["webp"],
        }
    }

    /// What a file goes out as. A sticker looks like a photo, so somebody has to say it is one.
    pub fn of(name: &str) -> Option<Attached> {
        [Attached::Photo, Attached::Video, Attached::Document]
            .into_iter()
            .find(|attached| attached.fits(name))
    }

    fn fits(self, name: &str) -> bool {
        name.rsplit_once('.').is_some_and(|(_, ending)| {
            self.endings()
                .contains(&ending.to_ascii_lowercase().as_str())
        })
    }

    /// What is wrong with the chosen file.
    pub fn wrong(self, at: &str, file: &FileRef) -> Option<Refusal> {
        if !self.fits(&file.name) {
            return Some(Refusal::at(at, format!("{} won't work here.", file.name)));
        }
        // Megabytes as a person reads them, with one digit after the point.
        let size = file.size.saturating_add(50_000) / 100_000;
        let mb = tenths(size);
        let why = match self {
            Attached::Video if size > 160 => {
                format!("This video is {mb} MB. Meta's limit for videos is 16 MB.")
            }
            Attached::Document if size > 1000 => {
                format!("This file is {mb} MB. Meta's limit for documents is 100 MB.")
            }
            Attached::Sticker if size > 5 => format!(
                "This sticker is {mb} MB. Meta's limit is 100 KB, or 500 KB for a moving sticker."
            ),
            _ => return None,
        };
        Some(Refusal::at(at, why).next("a smaller file"))
    }
}
