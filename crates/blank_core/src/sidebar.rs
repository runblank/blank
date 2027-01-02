//! What stands where in the sidebar: the workspace's lists and pages, under their groups.

use crate::{ListSummary, PageSummary, Place};

/// Lists and pages that stand together in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarGroup {
    /// The words above them. `None` for those without a group, which have no heading.
    pub name: Option<String>,
    /// Its lists and pages, in order.
    pub places: Vec<Place>,
}

/// One list or page, with what decides where it stands.
#[derive(Clone)]
struct Entry {
    place: Place,
    name: String,
    group: Option<String>,
    order: Option<i64>,
}

impl Entry {
    /// What the sidebar sorts by: the number, those without one last, then a page before a
    /// list, then the name.
    fn key(&self) -> (bool, i64, bool, String, &str) {
        let (list, id) = match &self.place {
            Place::List(id) => (true, id.as_str()),
            Place::Page(id) => (false, id.as_str()),
            _ => (false, ""),
        };
        let (none, number) = (self.order.is_none(), self.order.unwrap_or_default());
        (none, number, list, self.name.to_lowercase(), id)
    }
}

/// A list or page whose comment has to change for a move, and what it has to say then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarChange {
    pub place: Place,
    pub group: Option<String>,
    pub order: Option<i64>,
}

/// What moving a list or a page comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarMove {
    /// The sidebar after it.
    pub groups: Vec<SidebarGroup>,
    /// What has to be written for it, as little as possible. Empty when all stays as it is.
    pub changes: Vec<SidebarChange>,
}

/// The pages and then the lists, as they were read.
fn entries(lists: &[ListSummary], pages: &[PageSummary]) -> Vec<Entry> {
    let pages = pages.iter().map(|page| Entry {
        place: Place::Page(page.id.clone()),
        name: page.name.clone(),
        group: page.group.clone(),
        order: page.order,
    });
    let lists = lists.iter().map(|list| Entry {
        place: Place::List(list.id.clone()),
        name: list.name.clone(),
        group: list.group.clone(),
        order: list.order,
    });
    pages.chain(lists).collect()
}

/// Puts entries under their groups.
fn grouped(mut entries: Vec<Entry>) -> Vec<SidebarGroup> {
    if entries.iter().any(|entry| entry.group.is_some()) {
        entries.sort_by(|one, other| one.key().cmp(&other.key()));
    }
    let mut groups: Vec<SidebarGroup> = Vec::new();
    for entry in entries {
        match groups.iter_mut().find(|group| group.name == entry.group) {
            Some(group) => group.places.push(entry.place),
            None => {
                let at = if entry.group.is_none() {
                    0
                } else {
                    groups.len()
                };
                groups.insert(
                    at,
                    SidebarGroup {
                        name: entry.group,
                        places: vec![entry.place],
                    },
                );
            }
        }
    }
    groups
}

/// The workspace's lists and pages as the sidebar shows them.
///
/// What has no group comes first. A group stands where its first row stands. In a group,
/// lists and pages stand together by their number, on the same number the page first, then
/// by name. As long as nothing has a group, the pages come first and then the lists, each
/// as they were read.
pub fn sidebar_groups(lists: &[ListSummary], pages: &[PageSummary]) -> Vec<SidebarGroup> {
    grouped(entries(lists, pages))
}

/// Works out a move in the sidebar: `what` goes to `group`, in front of `before`, or to the
/// end of the group when that is `None` or stands somewhere else. The other rows and the
/// groups keep their order. A group that isn't there yet comes last, one that is left empty
/// goes. `None` when there is no such list or page.
pub fn move_in_sidebar(
    lists: &[ListSummary],
    pages: &[PageSummary],
    what: &Place,
    group: Option<&str>,
    before: Option<&Place>,
) -> Option<SidebarMove> {
    let mut entries = entries(lists, pages);
    let at = entries.iter().position(|entry| entry.place == *what)?;
    let was = grouped(entries.clone());
    let stays = entries[at].group.as_deref() == group;
    if stays && before == Some(what) {
        return Some(SidebarMove {
            groups: was,
            changes: Vec::new(),
        });
    }
    let old = entries.clone();
    entries[at].group = group.map(str::to_string);
    let groups = moved(was, what, group, before, &entries);
    number(&mut entries, at, &groups);
    let changed = old.iter().zip(&entries);
    let changed = changed.filter(|(old, new)| old.group != new.group || old.order != new.order);
    let changes = changed.map(|(_, new)| SidebarChange {
        place: new.place.clone(),
        group: new.group.clone(),
        order: new.order,
    });
    Some(SidebarMove {
        changes: changes.collect(),
        groups,
    })
}

/// The groups after the move. `entries` are in their new groups already.
fn moved(
    mut groups: Vec<SidebarGroup>,
    what: &Place,
    group: Option<&str>,
    before: Option<&Place>,
    entries: &[Entry],
) -> Vec<SidebarGroup> {
    for one in &mut groups {
        one.places.retain(|place| place != what);
    }
    match groups.iter_mut().find(|one| one.name.as_deref() == group) {
        Some(one) => {
            let at = one.places.iter().position(|place| Some(place) == before);
            one.places
                .insert(at.unwrap_or(one.places.len()), what.clone());
        }
        None => {
            let at = if group.is_none() { 0 } else { groups.len() };
            let one = SidebarGroup {
                name: group.map(str::to_string),
                places: vec![what.clone()],
            };
            groups.insert(at, one);
        }
    }
    groups.retain(|one| !one.places.is_empty());
    if entries.iter().all(|entry| entry.group.is_none()) {
        // Without groups the pages always come before the lists.
        for one in &mut groups {
            one.places
                .sort_by_key(|place| matches!(place, Place::List(_)));
        }
    }
    groups
}

/// Gives the entry at `at`, and as few others as it takes, numbers that make the sidebar
/// `wanted`.
fn number(entries: &mut [Entry], at: usize, wanted: &[SidebarGroup]) {
    let stands = |entries: &[Entry]| {
        // What is read again comes by its number and then by its id.
        let mut read = entries.to_vec();
        read.sort_by(|one, other| {
            let (one, other) = (one.key(), other.key());
            (one.2, one.0, one.1, one.4).cmp(&(other.2, other.0, other.1, other.4))
        });
        grouped(read) == wanted
    };
    if stands(entries) {
        return;
    }
    let own = entries[at].order;
    let group = entries[at].group.clone();
    // A number beside one that is there already, and that nobody in the group has.
    let all = entries.iter().filter_map(|entry| entry.order);
    let mut free: Vec<i64> = all.flat_map(|n| [n - 1, n, n + 1]).collect();
    free.retain(|number| {
        let taken = |entry: &Entry| entry.group == group && entry.order == Some(*number);
        *number > 0 && !entries.iter().any(taken)
    });
    free.sort_unstable();
    free.dedup();
    for number in free {
        entries[at].order = Some(number);
        if stands(entries) {
            return;
        }
    }
    entries[at].order = own;
    // No room: the ones behind it in the group move up.
    let index = |place: &Place| entries.iter().position(|entry| entry.place == *place);
    let line = |group: &SidebarGroup| group.places.iter().filter_map(index).collect::<Vec<_>>();
    let all: Vec<usize> = wanted.iter().flat_map(line).collect();
    let own_group = wanted.iter().find(|one| one.name == group);
    let own_group = own_group.map(line).unwrap_or_default();
    let (ahead, behind) = match own_group.iter().position(|one| *one == at) {
        Some(stop) => own_group.split_at(stop),
        None => return,
    };
    let mut pushed = entries.to_vec();
    let next = behind.get(1).and_then(|next| entries[*next].order);
    let mut number = match ahead.last() {
        Some(last) => entries[*last].order.map(|last| last + 1),
        None => next,
    };
    for one in behind {
        number = number.max(pushed[*one].order.filter(|_| *one != at));
        pushed[*one].order = number;
        number = number.map(|number| number + 1);
    }
    if stands(&pushed) {
        entries.clone_from_slice(&pushed);
        return;
    }
    for (number, one) in (1..).zip(all) {
        entries[one].order = Some(number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: &str, group: Option<&str>, order: Option<i64>) -> ListSummary {
        ListSummary {
            id: id.to_string(),
            name: id.to_string(),
            group: group.map(str::to_string),
            order,
            ..ListSummary::default()
        }
    }

    fn page(id: &str, group: Option<&str>, order: Option<i64>) -> PageSummary {
        PageSummary {
            id: id.to_string(),
            name: id.to_string(),
            group: group.map(str::to_string),
            order,
        }
    }

    /// The sidebar as one line: `-: a b | Work: c /d`, a page with a stroke before it.
    fn said(groups: &[SidebarGroup]) -> String {
        let places = |group: &SidebarGroup| {
            let places = group.places.iter().map(|place| match place {
                Place::Page(id) => format!("/{id}"),
                Place::List(id) => id.clone(),
                _ => String::new(),
            });
            places.collect::<Vec<_>>().join(" ")
        };
        let groups = groups.iter().map(|group| {
            format!(
                "{}: {}",
                group.name.as_deref().unwrap_or("-"),
                places(group)
            )
        });
        groups.collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn places_stand_under_their_groups() {
        let lists = [
            list("jobs", Some("Work"), Some(3)),
            list("zebra", None, None),
            list("leads", Some("Sales"), Some(4)),
            list("apples", None, Some(9)),
            list("hours", Some("Work"), Some(5)),
        ];
        let pages = [
            page("week", Some("Work"), Some(5)),
            page("month", Some("Money"), Some(1)),
        ];
        assert_eq!(
            said(&sidebar_groups(&lists, &pages)),
            "-: apples zebra | Money: /month | Work: jobs /week hours | Sales: leads"
        );
    }

    #[test]
    fn without_groups_the_pages_come_first_as_they_were_read() {
        let lists = [list("b", None, Some(1)), list("a", None, Some(1))];
        let pages = [page("z", None, Some(7)), page("y", None, None)];
        assert_eq!(said(&sidebar_groups(&lists, &pages)), "-: /z /y b a");
        assert!(sidebar_groups(&[], &[]).is_empty());
    }

    /// Moves a list, writes what has to be written, and reads the sidebar again.
    fn after(
        lists: &mut [ListSummary],
        pages: &[PageSummary],
        what: &str,
        group: Option<&str>,
        before: Option<Place>,
    ) -> (String, usize) {
        let what = Place::List(what.to_string());
        let moved = move_in_sidebar(lists, pages, &what, group, before.as_ref()).unwrap();
        for change in &moved.changes {
            let mut lists = lists.iter_mut();
            if let Some(list) = lists.find(|list| Place::List(list.id.clone()) == change.place) {
                (list.group, list.order) = (change.group.clone(), change.order);
            }
        }
        lists.sort_by_key(|list| (list.order.is_none(), list.order, list.id.clone()));
        let read = sidebar_groups(lists, pages);
        assert_eq!(read, moved.groups);
        (said(&read), moved.changes.len())
    }

    #[test]
    fn a_move_writes_as_little_as_it_can() {
        let list = |id: &str, group: &str, order| list(id, Some(group), Some(order));
        let mut lists = [
            list("leads", "Sales", 1),
            list("quotes", "Sales", 2),
            list("jobs", "Work", 3),
            list("hours", "Work", 4),
        ];
        let at = |id: &str| Some(Place::List(id.to_string()));
        let mut go = |what, group, before| after(&mut lists, &[], what, group, before);
        let (said, changes) = go("quotes", Some("Work"), None);
        assert_eq!(said, "Sales: leads | Work: jobs hours quotes");
        assert_eq!(changes, 1);
        let (said, changes) = go("quotes", Some("Work"), at("hours"));
        assert_eq!(said, "Sales: leads | Work: jobs quotes hours");
        assert_eq!(changes, 2);
        let (said, _) = go("leads", Some("Work"), at("jobs"));
        assert_eq!(said, "Work: leads jobs quotes hours");
        let (said, _) = go("jobs", None, None);
        assert_eq!(said, "-: jobs | Work: leads quotes hours");
        let (said, _) = go("hours", Some("Money"), at("leads"));
        assert_eq!(said, "-: jobs | Work: leads quotes | Money: hours");
        assert_eq!(go("hours", Some("Money"), at("hours")).1, 0);
    }

    #[test]
    fn without_numbers_or_groups_a_list_still_moves() {
        let pages = [page("week", None, None)];
        let mut lists = [
            list("a", None, None),
            list("b", None, None),
            list("c", None, None),
        ];
        let week = Some(Place::Page("week".to_string()));
        let (said, _) = after(&mut lists, &pages, "c", None, week);
        assert_eq!(said, "-: /week c a b");
    }
}
