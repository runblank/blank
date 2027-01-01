//! Which pages stand on the line under a long list.

/// The pages that stand on the line: the first, the last and those around `page`, with a gap
/// (`None`) where some are left out.
pub fn page_marks(page: u64, last: u64) -> Vec<Option<u64>> {
    if last <= 7 {
        return (1..=last).map(Some).collect();
    }
    let mut shown = vec![1, page.saturating_sub(1), page, page + 1, last];
    shown.retain(|number| (1..=last).contains(number));
    shown.sort_unstable();
    shown.dedup();
    let mut marks = Vec::new();
    let mut before = 0;
    for number in shown {
        if number > before + 1 {
            marks.push(None);
        }
        marks.push(Some(number));
        before = number;
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::page_marks;

    #[test]
    fn pages_far_from_the_shown_one_are_left_out() {
        let all = |last| (1..=last).map(Some).collect::<Vec<_>>();
        assert_eq!(page_marks(3, 7), all(7));
        assert_eq!(page_marks(1, 11), [Some(1), Some(2), None, Some(11)]);
        assert_eq!(
            page_marks(6, 11),
            [Some(1), None, Some(5), Some(6), Some(7), None, Some(11)]
        );
        assert_eq!(page_marks(11, 11), [Some(1), None, Some(10), Some(11)]);
    }
}
