use slint::{Model, ModelRc, SharedString, VecModel};

const MAX_TEXT_CHOICES: usize = 4096;
const MAX_QUERY_BYTES: usize = 256;

// A match is a position in the original model, never a new value. The
// search may fold the label but must not alter PID, port or ECU identities.
pub(super) fn matching_positions(
    model: ModelRc<SharedString>,
    query: SharedString,
) -> ModelRc<i32> {
    let count = model.row_count();
    if query.len() > MAX_QUERY_BYTES || count > MAX_TEXT_CHOICES {
        return ModelRc::default();
    }
    let folded = crate::search_label(&query);
    let terms = folded.split_whitespace().collect::<Vec<_>>();
    let mut positions = Vec::new();
    for index in 0..count {
        let Some(label) = model.row_data(index) else {
            return ModelRc::default();
        };
        let text = crate::search_label(&label);
        if terms.iter().all(|term| text.contains(term)) {
            positions.push(index as i32);
        }
    }
    ModelRc::new(VecModel::from(positions))
}

// ValuePattern carries text without an item index. Never guess which of
// two identical labels was intended or silently choose the first option.
pub(super) fn unique_position(model: ModelRc<SharedString>, label: SharedString) -> i32 {
    let count = model.row_count();
    if label.is_empty() || count > MAX_TEXT_CHOICES {
        return 0;
    }
    let mut matched = None;
    for index in 0..count {
        let Some(value) = model.row_data(index) else {
            return 0;
        };
        if value == label {
            if matched.is_some() {
                return 0;
            }
            matched = Some(index);
        }
    }
    matched
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_keeps_duplicates_distinct_and_never_uses_a_truncated_id() {
        let options = ["PID 0x05", "Pressão 0x0B", "Pressão 0x0A", "Pressão 0x0B"];
        let labels = ModelRc::new(VecModel::from(options.map(SharedString::from).to_vec()));
        let matches = |query: &str| {
            matching_positions(labels.clone(), query.into())
                .iter()
                .collect::<Vec<_>>()
        };
        assert_eq!(matches("0x0b pressao"), [1, 3]);
        assert_eq!(matches("  PRESSÃO   0a "), [2]);
        assert_eq!(matches("  "), [0, 1, 2, 3]);
        assert!(matches("0x0C").is_empty());
        assert!(matches(&(" ".repeat(256) + "0x0b")).is_empty());
        let oversized = ModelRc::new(VecModel::from(vec![
            SharedString::from("a");
            MAX_TEXT_CHOICES + 1
        ]));
        assert_eq!(matching_positions(oversized, "a".into()).row_count(), 0);
        assert_eq!(unique_position(labels, "Pressão 0x0B".into()), 0);
    }

    #[test]
    fn only_a_unique_exact_value_can_select_a_choice() {
        let model = |items: &[&str]| {
            ModelRc::new(VecModel::from(
                items
                    .iter()
                    .copied()
                    .map(SharedString::from)
                    .collect::<Vec<_>>(),
            ))
        };
        let choices = model(&["English", "Português (Portugal)", "EN", "EN", ""]);
        assert_eq!(unique_position(choices.clone(), "English".into()), 1);
        assert_eq!(
            unique_position(choices.clone(), "Português (Portugal)".into()),
            2
        );
        for unknown in [
            "",
            "English ",
            "Português",
            "EN",
            "english",
            "999",
            "English\n",
        ] {
            assert_eq!(unique_position(choices.clone(), unknown.into()), 0);
        }
        let mut oversized = vec![""; 4097];
        oversized[0] = "English";
        assert_eq!(unique_position(model(&oversized), "English".into()), 0);
        assert_eq!(unique_position(model(&[]), "English".into()), 0);
    }
}
