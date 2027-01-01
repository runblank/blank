//! Who is in a group or wants to be. Meta tells it late, twice and in any order, so what it
//! told last of somebody stands.

use crate::whatsapp::WhatsAppMember;

/// How somebody stands in a group.
pub(super) const IN: &str = "in";
pub(super) const ASKED: &str = "asked to join";
pub(super) const LEFT: &str = "left";
pub(super) const REMOVED: &str = "removed";
pub(super) const TURNED_AWAY: &str = "turned away";
pub(super) const TOOK_IT_BACK: &str = "took it back";

/// Takes in that somebody stands like this since `at`. `request` is Meta's id of their wish to
/// join, when it is about one. Gives whether they stand another way now.
pub(super) fn stands(
    member: &mut WhatsAppMember,
    state: &str,
    at: i64,
    request: Option<&str>,
) -> bool {
    let about_a_wish = matches!(state, ASKED | TURNED_AWAY | TOOK_IT_BACK);
    let known = member.request.is_some() && member.request.as_deref() == request;
    if about_a_wish && known {
        // Their wish can only end. What ended it may have been told first.
        if state == ASKED || member.state != ASKED {
            return false;
        }
    } else if !member.state.is_empty() && (at, rank(state)) <= (member.at, rank(&member.state)) {
        return false;
    } else {
        member.at = at;
    }
    member.state = state.to_string();
    member.request = request.map(str::to_string).or(member.request.take());
    (member.why, member.waits) = (None, None);
    true
}

/// What comes after what when both happened in the same second.
fn rank(state: &str) -> u8 {
    match state {
        ASKED => 0,
        TURNED_AWAY | TOOK_IT_BACK => 1,
        IN => 2,
        LEFT => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Told = (&'static str, i64, Option<&'static str>);

    /// How somebody stands after Meta told all this in this order.
    fn after(told: &[Told]) -> (String, i64) {
        let mut member = WhatsAppMember::default();
        for (state, at, request) in told {
            stands(&mut member, state, *at, *request);
        }
        (member.state, member.at)
    }

    #[test]
    fn what_was_told_last_of_somebody_stands_in_any_order() {
        let told: [Told; 4] = [
            (ASKED, 10, Some("a")),
            (IN, 20, None),
            (LEFT, 30, None),
            (IN, 40, None),
        ];
        for turn in 0..told.len() {
            let mut mixed = told;
            mixed.rotate_left(turn);
            let twice: Vec<Told> = mixed.iter().chain(&told).copied().collect();
            assert_eq!(after(&mixed), (IN.to_string(), 40));
            assert_eq!(after(&twice), (IN.to_string(), 40));
        }
        // Meta tells once more that they joined, and they left in the same second.
        let same = [(IN, 20, None), (LEFT, 20, None), (IN, 20, None)];
        assert_eq!(after(&same).0, LEFT);
    }

    #[test]
    fn a_wish_that_is_over_does_not_come_back() {
        let asked = (ASKED, 10, Some("a"));
        for over in [TURNED_AWAY, TOOK_IT_BACK] {
            let over = (over, 12, Some("a"));
            assert_eq!(after(&[asked, over, asked]).0, over.0);
            assert_eq!(after(&[over, asked]).0, over.0);
            // They can ask again, also right after they were turned away.
            assert_eq!(after(&[asked, over, (ASKED, 11, Some("b"))]).0, ASKED);
        }
        assert_eq!(after(&[asked, (IN, 15, None), asked]).0, IN);
    }
}
