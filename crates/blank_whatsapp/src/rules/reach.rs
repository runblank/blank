//! How many days writing to many people takes.

/// How many get it on each day, when `left` more people can be written to first today and `most`
/// on every day after. `always` don't count for that. Empty when nobody has to wait.
pub fn days(always: u64, first: u64, left: u64, most: u64) -> Vec<u64> {
    if first <= left || most == 0 {
        return Vec::new();
    }
    let rest = first - left;
    let mut days = vec![always + left];
    days.extend((0..rest.div_ceil(most)).map(|day| most.min(rest - day * most)));
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_goes_out_on_the_next_days() {
        assert!(days(5, 61, 61, 250).is_empty());
        assert_eq!(days(0, 83, 61, 250), [61, 22]);
        assert_eq!(days(3, 600, 0, 250), [3, 250, 250, 100]);
    }
}
