//! Port of `apps/zcode-cli/packages/core/src/compact/rounds.ts`: the grouping of a conversation
//! into rounds that each start at an assistant message.
//!
//! Difference: the role and assistant-id callbacks return borrowed strings; `items` are cloned
//! into the groups (the TypeScript copies the references).

/// The assistant-id callback of [`group_by_assistant_started_rounds`].
pub type AssistantIdOf<'a, T> = &'a dyn Fn(&T) -> Option<String>;

/// `groupByAssistantStartedRounds`: a new group starts at every assistant item after the first
/// item, unless it carries the same assistant id as the assistant item before it (one answer
/// split over several items).
pub fn group_by_assistant_started_rounds<T, R>(
    items: &[T],
    role_of: R,
    assistant_id_of: Option<AssistantIdOf<'_, T>>,
) -> Vec<Vec<T>>
where
    T: Clone,
    R: Fn(&T) -> Option<&str>,
{
    let mut groups: Vec<Vec<T>> = Vec::new();
    let mut current: Vec<T> = Vec::new();
    let mut last_assistant_id: Option<String> = None;

    for item in items {
        let is_assistant = role_of(item) == Some("assistant");
        let assistant_id = if is_assistant {
            assistant_id_of.and_then(|id_of| id_of(item))
        } else {
            None
        };
        let starts_new_assistant_round = is_assistant
            && !current.is_empty()
            && (assistant_id.is_none() || assistant_id != last_assistant_id);

        if starts_new_assistant_round {
            groups.push(std::mem::take(&mut current));
        }
        current.push(item.clone());

        if is_assistant {
            last_assistant_id = assistant_id;
        }
    }

    if !current.is_empty() {
        groups.push(current);
    }

    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roles(groups: &[Vec<(&'static str, Option<&'static str>)>]) -> Vec<String> {
        groups
            .iter()
            .map(|group| group.iter().map(|(role, _)| &role[..1]).collect::<String>())
            .collect()
    }

    #[test]
    fn rounds_start_at_assistant_items() {
        let items = [
            ("user", None),
            ("assistant", None),
            ("tool", None),
            ("assistant", None),
            ("user", None),
        ];
        let groups = group_by_assistant_started_rounds(&items, |(role, _)| Some(role), None);
        assert_eq!(roles(&groups), ["u", "at", "au"]);
    }

    #[test]
    fn one_answer_split_by_id_stays_one_round() {
        let items = [
            ("user", None),
            ("assistant", Some("a1")),
            ("assistant", Some("a1")),
            ("tool", None),
            ("assistant", Some("a2")),
        ];
        let id_of = |item: &(&'static str, Option<&'static str>)| item.1.map(String::from);
        let groups =
            group_by_assistant_started_rounds(&items, |(role, _)| Some(role), Some(&id_of));
        assert_eq!(roles(&groups), ["u", "aat", "a"]);
    }

    #[test]
    fn a_leading_assistant_does_not_open_an_empty_round() {
        let items = [("assistant", None), ("user", None), ("assistant", None)];
        let groups = group_by_assistant_started_rounds(&items, |(role, _)| Some(role), None);
        assert_eq!(roles(&groups), ["au", "a"]);
        let empty: [(&str, Option<&str>); 0] = [];
        assert!(group_by_assistant_started_rounds(&empty, |(role, _)| Some(role), None).is_empty());
    }
}
