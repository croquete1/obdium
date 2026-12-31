//! Facets over the last accepted profile. Searching never opens the database.
use crate::{
    search_label, CatalogueProblem, CatalogueReview, CatalogueRow, CatalogueScope, PreviewWindow,
};
use slint::{Model, ModelRc, SharedString, VecModel};

const MAX_QUERY_BYTES: usize = 256;
const ALL_SECTIONS: i32 = 6;

fn matches(window: &PreviewWindow, row: &CatalogueRow, terms: &[&str]) -> bool {
    let name = search_label(&window.invoke_catalogue_field(row.attribute));
    // Use the visible representation, including localised numbers and problems.
    // The raw value of an unresolved field is deliberately never searched.
    let value = search_label(&window.invoke_catalogue_value(row.clone()));
    terms
        .iter()
        .all(|term| name.contains(term) || value.contains(term))
}

fn include(scope: CatalogueScope, problem: CatalogueProblem) -> bool {
    match scope {
        CatalogueScope::All => true,
        CatalogueScope::Single => problem == CatalogueProblem::None,
        CatalogueScope::Review => problem != CatalogueProblem::None,
        CatalogueScope::Missing => problem == CatalogueProblem::Missing,
        CatalogueScope::Ambiguous => problem == CatalogueProblem::Ambiguous,
        CatalogueScope::Invalid => problem == CatalogueProblem::Invalid,
        CatalogueScope::Unsupported => problem == CatalogueProblem::Unsupported,
        CatalogueScope::Unavailable => problem == CatalogueProblem::Unavailable,
    }
}

fn count(view: &mut CatalogueReview, problem: CatalogueProblem) {
    view.total += 1;
    match problem {
        CatalogueProblem::None => view.single += 1,
        CatalogueProblem::Missing => view.missing += 1,
        CatalogueProblem::Ambiguous => view.ambiguous += 1,
        CatalogueProblem::Invalid => view.invalid += 1,
        CatalogueProblem::Unsupported => view.unsupported += 1,
        CatalogueProblem::Unavailable => view.unavailable += 1,
    }
}

pub(crate) fn review(
    window: &PreviewWindow,
    rows: ModelRc<CatalogueRow>,
    query: SharedString,
    section: i32,
    scope: CatalogueScope,
) -> CatalogueReview {
    if query.len() > MAX_QUERY_BYTES {
        return CatalogueReview {
            query_rejected: true,
            ..Default::default()
        };
    }
    let folded = search_label(query.trim());
    let terms = folded.split_whitespace().collect::<Vec<_>>();
    let mut view = CatalogueReview {
        searching: !terms.is_empty(),
        ..Default::default()
    };
    // VehicleProfile contains exactly 41 readings. Count the section or
    // search results before the status filter so users can see what is hidden.
    let mut selected = Vec::new();
    for row in rows.iter() {
        if !(0..ALL_SECTIONS).contains(&row.section) {
            continue;
        }
        let relevant = if view.searching {
            matches(window, &row, &terms)
        } else {
            section == ALL_SECTIONS || row.section == section
        };
        if relevant {
            count(&mut view, row.problem);
            if include(scope, row.problem) {
                selected.push(row);
            }
        }
    }
    selected.sort_by_key(|row| row.section);
    view.rows = ModelRc::new(VecModel::from(selected));
    view
}
