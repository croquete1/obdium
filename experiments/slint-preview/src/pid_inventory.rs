//! Projection of a completed, detached inventory. Changing the block is local.
use crate::{
    diagnostic_view::source_text, DiagnosticSession, InventoryRow, PreviewWindow, UiLanguage,
};
use obdium::pid_support::{Pid00Inventory, PidInventory, PidSupport};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::io;
use std::rc::Rc;

const BLOCK: u8 = 0x20;

fn entries(inventory: &PidInventory, page: i32) -> Option<Vec<InventoryRow>> {
    let base = u8::try_from(page).ok()?.checked_mul(BLOCK)?;
    if inventory.next_base().is_some() {
        return None;
    }
    let mut sources: Vec<_> = inventory.sources().collect();
    sources.sort_unstable();
    Some(
        sources
            .into_iter()
            .map(|source| {
                let mut row = InventoryRow {
                    source: source_text(source).into(),
                    ..Default::default()
                };
                let mut flags = Vec::with_capacity(usize::from(BLOCK - 1));
                let mut supported = Vec::new();
                let mut unsupported = Vec::new();
                // Multiples of 0x20 are discovery bitmaps, not data positions.
                for offset in 1..BLOCK {
                    let pid = base + offset;
                    let support = inventory.support(source, pid);
                    flags.push(support == PidSupport::ReportedSupported);
                    let group = match support {
                        PidSupport::ReportedSupported => &mut supported,
                        PidSupport::ReportedUnsupported => &mut unsupported,
                        PidSupport::Unknown => return row,
                    };
                    group.push(format!("{pid:02X}"));
                }
                row.flags = ModelRc::new(VecModel::from(flags));
                row.supported = supported.join(" ").into();
                row.unsupported = unsupported.join(" ").into();
                row.observed = true;
                row
            })
            .collect(),
    )
}

// Only compare explicit reports. A missing block cannot contradict a peer.
fn present_columns(ui: &PreviewWindow, rows: &[InventoryRow]) {
    let mut columns = Vec::with_capacity(usize::from(BLOCK - 1));
    let mut mixed = Vec::new();
    let mut positive = Vec::new();
    if !rows.is_empty() {
        for offset in 1..BLOCK {
            let mut column = crate::InventoryColumn::default();
            for row in rows {
                match row
                    .flags
                    .row_data(usize::from(offset - 1))
                    .filter(|_| row.observed)
                {
                    Some(true) => column.yes += 1,
                    Some(false) => column.no += 1,
                    None => column.unknown += 1,
                }
            }
            if column.yes > 0 {
                positive.push(i32::from(offset));
                if column.no > 0 {
                    mixed.push(i32::from(offset));
                }
            }
            columns.push(column);
        }
    }
    ui.set_inventory_columns(ModelRc::new(VecModel::from(columns)));
    ui.set_inventory_mixed(ModelRc::new(VecModel::from(mixed)));
    ui.set_inventory_positive(ModelRc::new(VecModel::from(positive)));
}

pub(super) fn show_page(ui: &PreviewWindow, inventory: &PidInventory, page: i32) {
    if let Some(rows) = entries(inventory, page) {
        if ui.get_pid_inventory_page() != page || ui.get_inventory_codes().row_count() == 0 {
            ui.set_inventory_index(0);
        }
        let base = page * i32::from(BLOCK);
        let codes = std::iter::once("—".into())
            .chain((1..i32::from(BLOCK)).map(|offset| format!("{:02X}", base + offset).into()))
            .collect::<Vec<_>>();
        ui.set_inventory_codes(ModelRc::new(VecModel::from(codes)));
        ui.set_pid_inventory_page(page);
        ui.set_pid_inventory_protocol(inventory.protocol() as i32);
        present_columns(ui, &rows);
        ui.set_pid_inventory_rows(ModelRc::new(VecModel::from(rows)));
    }
}

pub(super) fn configure(ui: &PreviewWindow, session: &Rc<RefCell<DiagnosticSession>>) {
    let weak = ui.as_weak();
    let session = Rc::clone(session);
    ui.on_select_inventory_range(move |page| {
        let Some(ui) = weak.upgrade() else { return };
        if let Some((inventory, _)) = session.borrow().pid_inventory() {
            show_page(&ui, inventory, page);
        }
    });
}

pub(super) fn render(ui: &PreviewWindow, session: &DiagnosticSession) {
    if let Some((inventory, _)) = session.pid_inventory() {
        let page = ui.get_pid_inventory_page();
        show_page(ui, inventory, if (0..8).contains(&page) { page } else { 0 });
    } else if ui.get_pid_inventory_rows().row_count() != 0 {
        present_columns(ui, &[]);
        ui.set_pid_inventory_rows(ModelRc::default());
        ui.set_inventory_index(0);
        ui.set_inventory_codes(ModelRc::default());
        ui.set_pid_inventory_protocol(0);
        ui.set_pid_inventory_page(0);
    }
}

pub(super) fn verify_window(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    let initial = Pid00Inventory::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 80 00 00 01\r7E9 06 41 00 80 00 00 00",
    )
    .map_err(|_| io::Error::other("Inventory smoke initial probe"))?;
    let mut inventory = PidInventory::new(initial);
    inventory
        .append_reply("7E8 06 41 20 80 00 00 00")
        .map_err(|_| io::Error::other("Inventory smoke range"))?;
    show_page(ui, &inventory, 1);
    let rows = ui.get_pid_inventory_rows();
    let (Some(first), Some(second)) = (rows.row_data(0), rows.row_data(1)) else {
        return Err(io::Error::other("Missing inventory source"));
    };
    let (protocol, observed, unknown) = match language {
        UiLanguage::English => (
            "Mode 01 inventory · Protocol 6 · ",
            "CAN 7E8 · Reported as supported: 21 · Reported as unsupported: 22 23",
            "CAN 7E9 · Block not observed. PID support unknown.",
        ),
        UiLanguage::PortuguesePortugal => (
            "Inventário do modo 01 · Protocolo 6 · ",
            "CAN 7E8 · Indicados como suportados: 21 · Indicados como não suportados: 22 23",
            "CAN 7E9 · Bloco não observado. Desconhece-se o suporte dos PID.",
        ),
    };
    if rows.row_count() != 2
        || !ui.get_pid_inventory_title().starts_with(protocol)
        || !ui
            .invoke_pid_inventory_row_text(first)
            .starts_with(observed)
        || ui.invoke_pid_inventory_row_text(second) != unknown
    {
        return Err(io::Error::other(
            "Inventory source, support or locale mismatch",
        ));
    }
    let failures = [
        (
            crate::DiagnosticSessionFailure::InvalidInventoryRange(0x40),
            "PID block 0x40 was incomplete or invalid. The inventory was discarded.",
            "O bloco de PID 0x40 estava incompleto ou era inválido. O inventário foi descartado.",
        ),
        (
            crate::DiagnosticSessionFailure::InventoryProtocolChanged,
            "The protocol changed during discovery. The inventory was discarded.",
            "O protocolo mudou durante a deteção. O inventário foi descartado.",
        ),
    ];
    let previous_status = ui.get_native_status_key();
    let previous_code = ui.get_native_status_code();
    for (failure, english, portuguese) in failures {
        let (key, _, code, _) = crate::native_failure_status(failure);
        ui.set_native_status_code(code.into());
        ui.set_native_status_key(key);
        let expected = match language {
            UiLanguage::English => english,
            UiLanguage::PortuguesePortugal => portuguese,
        };
        if !ui.get_native_status().starts_with(expected) {
            return Err(io::Error::other("Inventory failure translation mismatch"));
        }
    }
    ui.set_native_status_key(crate::UiStatus::NativeInventoryComplete);
    let inventory_complete = match language {
        UiLanguage::English => "PID inventory collected. It can authorize supported custom Mode 01 reads. Run another probe for other reads.",
        UiLanguage::PortuguesePortugal => "Inventário de PID concluído. Pode autorizar leituras personalizadas do modo 01 para PIDs indicados como suportados. Execute nova verificação para outras leituras.",
    };
    if ui.get_native_status().as_str() != inventory_complete {
        return Err(io::Error::other(
            "Inventory completion translation mismatch",
        ));
    }
    ui.set_native_status_code(previous_code);
    ui.set_native_status_key(previous_status);
    render(ui, &DiagnosticSession::default());
    if ui.get_pid_inventory_rows().row_count() != 0 || ui.get_pid_inventory_page() != 0 {
        return Err(io::Error::other("Disconnected inventory still visible"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_selection_is_bounded_and_excludes_continuation_bits() {
        let initial = Pid00Inventory::from_offline_automatic_probe(
            "A7",
            "18DAF111 06 41 00 00 00 00 00\r18DAF110 06 41 00 80 00 00 01",
        )
        .unwrap();
        let mut inventory = PidInventory::new(initial);
        assert!(entries(&inventory, 0).is_none());
        for base in [0x20, 0x40, 0x60, 0x80, 0xA0, 0xC0] {
            inventory
                .append_reply(&format!("18DAF110 06 41 {base:02X} 00 00 00 01"))
                .unwrap();
        }
        inventory
            .append_reply("18DAF110 06 41 E0 80 00 00 02")
            .unwrap();
        for page in [i32::MIN, -1, 8, 256, i32::MAX] {
            assert!(entries(&inventory, page).is_none());
        }
        let first = entries(&inventory, 0).unwrap();
        assert_eq!(first[0].source, "CAN 18DAF110");
        assert_eq!(first[0].supported, "01");
        assert_eq!(first[0].unsupported.split_whitespace().count(), 30);
        assert!(first[0].unsupported.ends_with("1F"));
        assert!(first[1].observed);
        assert!(first[1].supported.is_empty());
        assert_eq!(first[1].unsupported.split_whitespace().count(), 31);
        let last = entries(&inventory, 7).unwrap();
        assert_eq!(last[0].supported, "E1 FF");
        assert_eq!(last[0].unsupported.split_whitespace().count(), 29);
        assert!(!last[1].observed);
        assert!(last[1].supported.is_empty() && last[1].unsupported.is_empty());
    }
}
