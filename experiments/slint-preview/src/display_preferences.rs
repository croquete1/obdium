//! Display choices are local and never change a diagnostic request or an imported snapshot.
use super::{
    apply_recorded_units, render_preferences, PreferencesStore, PreviewWindow, UiLanguage,
    UnitPreferences, UnitStatus,
};
use crate::preferences::display_units::{DisplayUnits, SaveError};
use slint::ComponentHandle;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Default)]
pub(super) struct State {
    saved: Cell<Option<DisplayUnits>>,
    active: Cell<UnitPreferences>,
    changed: Cell<bool>,
}

impl State {
    pub(super) fn get(&self) -> UnitPreferences {
        self.active.get()
    }

    pub(super) fn take_changed(&self) -> bool {
        self.changed.take()
    }

    pub(super) fn load(
        &self,
        ui: &PreviewWindow,
        store: Option<&PreferencesStore>,
        inherited: UnitPreferences,
    ) {
        let (choices, status) = match store.map(PreferencesStore::load_display_units) {
            Some(Ok(saved)) => (Some(saved), UnitStatus::Loaded),
            Some(Err(_)) => (None, UnitStatus::Unreadable),
            None => (None, UnitStatus::Unavailable),
        };
        self.present(ui, inherited, choices, status);
    }

    fn present(
        &self,
        ui: &PreviewWindow,
        inherited: UnitPreferences,
        choices: Option<DisplayUnits>,
        status: UnitStatus,
    ) {
        let selection = choices.unwrap_or_default();
        let (speed, temperature) = selection.indices();
        let active = selection.apply(inherited);
        let previous = self.active.replace(active);
        if active.speed() != previous.speed() || active.temp() != previous.temp() {
            self.changed.set(true);
        }
        // Importing or restoring an unrelated legacy snapshot must not discard an edit.
        let keep_edit = choices.is_some() && self.saved.get() == choices && ui.get_units_dirty();
        self.saved.set(choices);
        ui.set_unit_editable(choices.is_some());
        ui.set_saved_speed_index(speed);
        ui.set_saved_temperature_index(temperature);
        if !keep_edit {
            ui.set_speed_choice(speed);
            ui.set_temperature_choice(temperature);
        }
        apply_recorded_units(ui, active);
        ui.set_unit_status(status);
    }

    fn save(&self, ui: &PreviewWindow, store: &PreferencesStore) {
        if !ui.get_units_save_available() {
            return;
        }
        let Some(expected) = self.saved.get() else {
            return;
        };
        let Some(selected) =
            DisplayUnits::from_indices(ui.get_speed_choice(), ui.get_temperature_choice())
        else {
            ui.set_unit_status(UnitStatus::Invalid);
            return;
        };
        let saved = match store.save_display_units(expected, selected) {
            Ok(()) => true,
            Err(SaveError::Changed) => false,
            Err(SaveError::Unavailable) => {
                ui.set_unit_status(UnitStatus::Failed);
                return;
            }
        };
        render_preferences(ui, Some(store), true, self);
        if let Some(actual) = self.saved.get() {
            ui.set_unit_status(if saved && actual == selected {
                UnitStatus::Saved
            } else {
                UnitStatus::Changed
            });
        }
    }
}

pub(super) fn configure(
    ui: &PreviewWindow,
    store: &Rc<Option<PreferencesStore>>,
    units: &Rc<State>,
) {
    let store = Rc::clone(store);
    let units = Rc::clone(units);
    let weak = ui.as_weak();
    ui.on_save_units(move || {
        if let (Some(ui), Some(store)) = (weak.upgrade(), store.as_ref()) {
            units.save(&ui, store);
        }
    });
}

pub(super) fn verify_window(ui: &PreviewWindow, language: UiLanguage) -> std::io::Result<()> {
    use std::io::Error;
    let (draft, active, saved, failed) = match language {
        UiLanguage::English => (
            "Save to apply these units.",
            "Current units · mph and °F",
            "Units saved on this computer.",
            "Could not confirm the save. The active units are unchanged.",
        ),
        UiLanguage::PortuguesePortugal => (
            "Guarde as alterações para aplicar estas unidades.",
            "Unidades em uso · mph e °F",
            "Unidades guardadas neste computador.",
            "Não foi possível confirmar a gravação. As unidades em uso mantêm-se.",
        ),
    };
    let state = State::default();
    let base = UnitPreferences::default();
    ui.invoke_prepare_visual_evidence(6, 0, true, true, false);
    state.present(ui, base, Some(DisplayUnits::default()), UnitStatus::Loaded);
    ui.set_speed_choice(2);
    ui.set_temperature_choice(2);
    state.present(ui, base, Some(DisplayUnits::default()), UnitStatus::Loaded);
    if !ui.get_units_save_available()
        || ui.get_unit_message() != draft
        || state.take_changed()
        || !ui.get_active_units().contains("km/h")
        || !ui.get_active_units().contains("°C")
    {
        return Err(Error::other(
            "Unsaved unit changes affected active readings or were lost",
        ));
    }
    ui.set_unit_status(UnitStatus::Failed);
    if ui.get_unit_message() != failed || state.take_changed() {
        return Err(Error::other("Unit storage failure not visible"));
    }
    let choice = DisplayUnits::from_indices(ui.get_speed_choice(), ui.get_temperature_choice());
    state.present(ui, base, choice, UnitStatus::Saved);
    if ui.get_units_save_available()
        || ui.get_active_units() != active
        || ui.get_unit_message() != saved
        || !state.take_changed()
        || state.take_changed()
    {
        return Err(Error::other("Unit selection or refresh mismatch"));
    }
    state.load(ui, None, base);
    ui.invoke_prepare_visual_evidence(1, 0, true, true, false);
    if ui.get_unit_editable() || ui.get_units_save_available() || !state.take_changed() {
        return Err(Error::other(
            "Unit controls remained active without a store",
        ));
    }
    Ok(())
}
