use std::collections::HashMap;

/// From `unsigned.redacted_because`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Redaction {
    pub(crate) by: String,
    pub(crate) at_ms: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Deleted {
    pub(crate) id: String,
    pub(crate) sender: String,
    pub(crate) redaction: Redaction,
    pub(crate) day: String,
    /// Usually `None`. A redaction removes `m.relates_to` in every stable room version.
    pub(crate) edit_of: Option<String>,
    /// A deleted `m.room.encrypted` event. A deleted reaction looks the same, so such a row joins
    /// only through [`Self::edit_of`].
    pub(crate) encrypted: bool,
}

pub(crate) const GAP_MS: u64 = 60_000;

impl Deleted {
    fn takes(&self, next: &Self) -> bool {
        self.sender == next.sender
            && self.day == next.day
            && self.redaction.by == next.redaction.by
            && self.redaction.at_ms.abs_diff(next.redaction.at_ms) <= GAP_MS
    }
}

/// Returns the first row of each run with the number of rows it stands for. A deleted edit joins
/// the group of its message with other rows in between, as edits come later in the timeline.
pub(crate) fn group_deleted<T>(
    rows: Vec<T>,
    deleted: impl Fn(&T) -> Option<Deleted>,
) -> Vec<(T, usize)> {
    let mut grouped: Vec<(T, usize)> = Vec::with_capacity(rows.len());
    let mut members: HashMap<String, (usize, Deleted)> = HashMap::new();
    let mut last: Option<Deleted> = None;
    for row in rows {
        let stamp = deleted(&row);
        let joins = matches!(
            (&last, &stamp),
            (Some(open), Some(next)) if !next.encrypted && open.takes(next)
        );
        let over = stamp.as_ref().filter(|_| !joins);
        if let Some(group) = over.and_then(|edit| edit_group(&members, edit)) {
            grouped[group].1 += 1;
            if let Some(edit) = stamp {
                members.insert(edit.id.clone(), (group, edit));
            }
            continue;
        }
        if !joins {
            grouped.push((row, 1));
        } else if let Some((_, count)) = grouped.last_mut() {
            *count += 1;
        }
        if let Some(stamp) = &stamp {
            members.insert(stamp.id.clone(), (grouped.len() - 1, stamp.clone()));
        }
        last = stamp.filter(|stamp| !stamp.encrypted);
    }
    grouped
}

fn edit_group(members: &HashMap<String, (usize, Deleted)>, edit: &Deleted) -> Option<usize> {
    let (group, message) = members.get(edit.edit_of.as_deref()?)?;
    message.takes(edit).then_some(*group)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A row with a redaction names a deleted event, and its label is its event ID.
    struct Row {
        label: &'static str,
        sender: &'static str,
        redaction: Option<Redaction>,
        day: &'static str,
        edit_of: Option<&'static str>,
        encrypted: bool,
    }

    fn gone(label: &'static str, sender: &'static str, by: &'static str, at_ms: u64) -> Row {
        Row {
            label,
            sender,
            redaction: Some(Redaction {
                by: by.to_owned(),
                at_ms,
            }),
            day: "2026-03-04",
            edit_of: None,
            encrypted: false,
        }
    }

    fn purged(label: &'static str, at_ms: u64) -> Row {
        gone(label, "@alice", "@mod", at_ms)
    }

    fn edit(target: &'static str, row: Row) -> Row {
        Row {
            edit_of: Some(target),
            ..row
        }
    }

    // A row of [`gone`] that is a deleted `m.room.encrypted`.
    fn sealed(row: Row) -> Row {
        Row {
            encrypted: true,
            ..row
        }
    }

    fn on(day: &'static str, row: Row) -> Row {
        Row { day, ..row }
    }

    // A row nobody deleted, or one that names no redaction.
    fn live(label: &'static str) -> Row {
        Row {
            label,
            sender: "@alice",
            redaction: None,
            day: "2026-03-04",
            edit_of: None,
            encrypted: false,
        }
    }

    fn grouped(rows: Vec<Row>) -> Vec<(&'static str, usize)> {
        group_deleted(rows, |row| {
            Some(Deleted {
                id: row.label.to_owned(),
                sender: row.sender.to_owned(),
                redaction: row.redaction.clone()?,
                day: row.day.to_owned(),
                edit_of: row.edit_of.map(ToOwned::to_owned),
                encrypted: row.encrypted,
            })
        })
        .into_iter()
        .map(|(row, count)| (row.label, count))
        .collect()
    }

    type Case = (&'static str, Vec<Row>, &'static [(&'static str, usize)]);

    fn check(cases: Vec<Case>) {
        for (name, rows, groups) in cases {
            assert_eq!(grouped(rows), groups, "{name}");
        }
    }

    #[test]
    fn run_needs_same_sender_deleter_day() {
        let next_day = |label, at_ms| on("2026-03-05", purged(label, at_ms));
        check(vec![
            ("empty", vec![], &[]),
            ("lone row", vec![purged("a", 0)], &[("a", 1)]),
            (
                "same sender and deleter",
                vec![purged("a", 1_000), purged("b", 1_001), purged("c", 1_002)],
                &[("a", 3)],
            ),
            (
                "other deleter",
                vec![
                    purged("a", 1_000),
                    gone("b", "@alice", "@other", 1_001),
                    gone("c", "@alice", "@other", 1_002),
                ],
                &[("a", 1), ("b", 2)],
            ),
            (
                "deleted by sender",
                vec![
                    gone("a", "@alice", "@alice", 1_000),
                    gone("b", "@alice", "@alice", 1_500),
                ],
                &[("a", 2)],
            ),
            (
                "other sender",
                vec![
                    purged("a", 1_000),
                    gone("b", "@bob", "@mod", 1_001),
                    gone("c", "@bob", "@mod", 1_002),
                ],
                &[("a", 1), ("b", 2)],
            ),
            (
                "slow purge",
                (0..5).map(|step| purged("a", step * 50_000)).collect(),
                &[("a", 5)],
            ),
            // A purge can run newest to oldest, which makes redaction time go down.
            (
                "newest first",
                vec![purged("a", 100_000), purged("b", 60_000), purged("c", 0)],
                &[("a", 3)],
            ),
            (
                "next day",
                vec![
                    purged("a", 1_000),
                    purged("b", 1_001),
                    next_day("c", 1_002),
                    next_day("d", 1_003),
                ],
                &[("a", 2), ("c", 2)],
            ),
            (
                "other day between",
                vec![purged("a", 1_000), next_day("b", 1_001), purged("c", 1_002)],
                &[("a", 1), ("b", 1), ("c", 1)],
            ),
        ]);
    }

    #[test]
    fn redaction_gap_is_one_minute() {
        let at = |gap: u64| {
            grouped(vec![
                gone("a", "@alice", "@mod", 10_000),
                gone("b", "@alice", "@mod", 10_000 + gap),
            ])
        };
        assert_eq!(at(60_000), [("a", 2)]);
        assert_eq!(at(61_000), [("a", 1), ("b", 1)]);
    }

    #[test]
    fn live_row_splits_run_keeps_order() {
        check(vec![
            (
                "live between runs",
                vec![
                    purged("a", 1_000),
                    purged("b", 1_001),
                    live("other"),
                    purged("c", 1_002),
                    purged("d", 1_003),
                ],
                &[("a", 2), ("other", 1), ("c", 2)],
            ),
            (
                "two live rows",
                vec![
                    purged("a", 1_000),
                    live("other"),
                    live("more"),
                    purged("b", 1_001),
                ],
                &[("a", 1), ("other", 1), ("more", 1), ("b", 1)],
            ),
            (
                "live first",
                vec![
                    live("one"),
                    purged("two", 1_000),
                    purged("three", 1_001),
                    live("four"),
                    gone("five", "@bob", "@mod", 1_002),
                ],
                &[("one", 1), ("two", 2), ("four", 1), ("five", 1)],
            ),
            (
                "live between two",
                vec![purged("a", 1_000), live("other"), purged("b", 1_001)],
                &[("a", 1), ("other", 1), ("b", 1)],
            ),
        ]);
    }

    // Edits come after other messages in the timeline. A purge deletes them with their
    // message. They join their message's row even with other rows in between.
    #[test]
    fn edit_joins_message_of_its_deletion() {
        check(vec![
            (
                "edits over rows",
                vec![
                    purged("a", 1_000),
                    live("other"),
                    edit("a", purged("edit 1", 1_001)),
                    live("more"),
                    edit("a", purged("edit 2", 1_002)),
                ],
                &[("a", 3), ("other", 1), ("more", 1)],
            ),
            (
                "message inside run",
                vec![
                    purged("a", 1_000),
                    purged("b", 1_001),
                    live("other"),
                    edit("b", purged("edit", 1_002)),
                ],
                &[("a", 3), ("other", 1)],
            ),
            (
                "message elsewhere",
                vec![
                    purged("a", 1_000),
                    live("other"),
                    edit("elsewhere", purged("edit", 1_001)),
                ],
                &[("a", 1), ("other", 1), ("edit", 1)],
            ),
            // An edit from another deletion stays apart: another user deleted it, or it was
            // deleted more than [`GAP_MS`] after the message.
            (
                "other deletion",
                vec![
                    purged("a", 1_000),
                    live("other"),
                    edit("a", gone("by other", "@alice", "@other", 1_001)),
                    edit("a", purged("late", 100_000)),
                ],
                &[("a", 1), ("other", 1), ("by other", 1), ("late", 1)],
            ),
            (
                "row after edit",
                vec![
                    purged("a", 1_000),
                    live("other"),
                    edit("a", purged("edit", 1_001)),
                    purged("b", 1_002),
                ],
                &[("a", 2), ("other", 1), ("b", 1)],
            ),
        ]);
    }

    // A deleted encrypted row naming no message can be a deleted reaction (`m.annotation`),
    // so it stays alone and ends the run.
    #[test]
    fn encrypted_row_joins_only_as_edit() {
        check(vec![
            (
                "encrypted edits",
                vec![
                    sealed(purged("a", 1_000)),
                    sealed(edit("a", purged("edit 1", 1_001))),
                    live("other"),
                    sealed(edit("a", purged("edit 2", 1_002))),
                ],
                &[("a", 3), ("other", 1)],
            ),
            (
                "names no message",
                vec![
                    purged("a", 1_000),
                    sealed(purged("sealed", 1_001)),
                    purged("b", 1_002),
                    sealed(purged("sealed too", 1_003)),
                ],
                &[("a", 1), ("sealed", 1), ("b", 1), ("sealed too", 1)],
            ),
            (
                "reaction",
                vec![purged("a", 1_000), sealed(purged("reaction", 1_001))],
                &[("a", 1), ("reaction", 1)],
            ),
            (
                "edit deleted later",
                vec![
                    purged("a", 1_000),
                    sealed(edit("a", purged("late", 100_000))),
                ],
                &[("a", 1), ("late", 1)],
            ),
        ]);
    }
}
