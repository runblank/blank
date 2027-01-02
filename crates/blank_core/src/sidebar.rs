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
}
