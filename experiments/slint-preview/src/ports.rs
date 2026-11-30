//! Explicit, passive OS port enumeration outside the Slint event loop.

use obdium::adapter_discovery::SerialPortInventory;
use std::io;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

type ScanResult = Result<SerialPortInventory, String>;

pub(crate) struct PortScan {
    result: Receiver<ScanResult>,
}

pub(crate) enum ScanPoll {
    Pending,
    Finished(String),
}

impl PortScan {
    pub(crate) fn start() -> io::Result<Self> {
        let (sender, result) = mpsc::sync_channel(1);
        // Do not join on the UI thread: OS enumeration may block. The worker
        // owns no UI state or open serial ports; dropping the receiver discards
        // its result if the window closes.
        thread::Builder::new()
            .name("obdium-passive-port-scan".into())
            .spawn(move || {
                let inventory = SerialPortInventory::discover()
                    .map_err(|_| "Could not enumerate serial ports".to_owned());
                let _ = sender.send(inventory);
            })?;
        Ok(Self { result })
    }

    pub(crate) fn poll(&self) -> ScanPoll {
        match self.result.try_recv() {
            Ok(Ok(inventory)) => ScanPoll::Finished(format_names(inventory.names())),
            Ok(Err(message)) => ScanPoll::Finished(message),
            Err(TryRecvError::Empty) => ScanPoll::Pending,
            Err(TryRecvError::Disconnected) => {
                ScanPoll::Finished("Port discovery worker unavailable".into())
            }
        }
    }
}

// A bounded summary only. Selection will use the exact inventory entry,
// never this truncated presentation text.
fn format_names(names: &[String]) -> String {
    if names.is_empty() {
        return "No serial ports reported".into();
    }
    let preview: Vec<String> = names
        .iter()
        .take(3)
        .map(|name| {
            let mut chars = name.chars();
            let mut text: String = chars.by_ref().take(48).collect();
            if chars.next().is_some() {
                text.push('…');
            }
            text
        })
        .collect();
    let suffix = if names.len() > preview.len() {
        format!(" (+{} more)", names.len() - preview.len())
    } else {
        String::new()
    };
    format!(
        "{} serial port(s), unverified: {}{}",
        names.len(),
        preview.join(", "),
        suffix
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_results_never_claim_adapter_or_vehicle_connection() {
        assert_eq!(format_names(&[]), "No serial ports reported");
        assert_eq!(
            format_names(&["COM3".into()]),
            "1 serial port(s), unverified: COM3"
        );
    }

    #[test]
    fn displayed_summary_is_bounded() {
        let names = vec!["x".repeat(500), "COM2".into(), "COM3".into(), "COM4".into()];
        let text = format_names(&names);
        assert!(text.contains('…'));
        assert!(text.ends_with("(+1 more)"));
        assert!(!text.contains("COM4"));
        assert!(text.chars().count() < 150);
    }

    #[test]
    fn pending_failure_and_worker_loss_are_distinct() {
        let (sender, result) = mpsc::sync_channel(1);
        let scan = PortScan { result };
        assert!(matches!(scan.poll(), ScanPoll::Pending));
        sender.send(Err("Could not enumerate serial ports".into())).unwrap();
        assert!(matches!(
            scan.poll(),
            ScanPoll::Finished(message) if message == "Could not enumerate serial ports"
        ));
        drop(sender);
        assert!(matches!(
            scan.poll(),
            ScanPoll::Finished(message) if message == "Port discovery worker unavailable"
        ));
    }
}
