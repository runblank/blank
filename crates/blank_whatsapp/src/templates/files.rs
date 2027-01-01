//! The sample files in a template: the one at the top, and the one on each card.

use crate::{CarouselCard, FileRef, Header, Template, TemplateKind, rules::files::Attached};

/// The field of the file at the top.
pub(super) const AT_TOP: &str = "header.file";

/// A sample file with the field it stands in, and what it goes out as.
pub struct SampleFile<F> {
    pub at: String,
    pub goes: Attached,
    pub file: F,
}

impl<F> SampleFile<F> {
    /// Whether it stands at the top, and not on a card.
    pub fn is_at_top(&self) -> bool {
        self.at == AT_TOP
    }
}

impl CarouselCard {
    /// The field of the file on the card in this place.
    pub(super) fn file_at(place: usize) -> String {
        format!("kind.cards.{place}.file")
    }
}

fn goes(header: &Header) -> Attached {
    match header {
        Header::Image { .. } => Attached::Photo,
        Header::Video { .. } | Header::Gif { .. } => Attached::Video,
        _ => Attached::Document,
    }
}

fn of_card(video: bool) -> Attached {
    if video {
        Attached::Video
    } else {
        Attached::Photo
    }
}

impl Template {
    /// Every sample file that was chosen, the one at the top first.
    pub fn files(&self) -> Vec<SampleFile<&FileRef>> {
        let top = self.header.file().map(|file| SampleFile {
            at: AT_TOP.to_string(),
            goes: goes(&self.header),
            file,
        });
        let mut files: Vec<_> = top.into_iter().collect();
        if let TemplateKind::Carousel(carousel) = &self.kind {
            let cards = carousel.cards.iter().enumerate();
            files.extend(cards.filter_map(|(place, card)| {
                Some(SampleFile {
                    at: CarouselCard::file_at(place),
                    goes: of_card(carousel.video),
                    file: card.file.as_ref()?,
                })
            }));
        }
        files
    }

    /// The same files, to put others in their place.
    pub fn files_mut(&mut self) -> Vec<SampleFile<&mut FileRef>> {
        let goes = goes(&self.header);
        let top = self.header.file_mut().map(|file| SampleFile {
            at: AT_TOP.to_string(),
            goes,
            file,
        });
        let mut files: Vec<_> = top.into_iter().collect();
        if let TemplateKind::Carousel(carousel) = &mut self.kind {
            let goes = of_card(carousel.video);
            let cards = carousel.cards.iter_mut().enumerate();
            files.extend(cards.filter_map(|(place, card)| {
                Some(SampleFile {
                    at: CarouselCard::file_at(place),
                    goes,
                    file: card.file.as_mut()?,
                })
            }));
        }
        files
    }
}
