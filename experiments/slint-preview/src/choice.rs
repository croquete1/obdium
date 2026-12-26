use slint::{Model, ModelRc, SharedString};

// ValuePattern carries text without an item index. Never guess which of
// two identical labels was intended or silently choose the first option.
pub(super) fn unique_position(model: ModelRc<SharedString>, label: SharedString) -> i32 {
    const MAX_TEXT_CHOICES: usize = 4096;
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
    use slint::VecModel;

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
