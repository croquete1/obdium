//! Write a legacy JSON-array copy of a JSON Lines OBDium recording without
//! modifying the source. Refuses to overwrite an existing destination.
//!
//! Usage:
//! `cargo run --manifest-path backend/core/Cargo.toml --locked --example export_legacy_recording -- input.json output-legacy.json`

use std::{
    env,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use obdium::replay::{export_legacy_array, MAX_RECORDING_BYTES};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("recording export failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let input = args
        .next()
        .map(PathBuf::from)
        .ok_or_else(|| "usage: export_legacy_recording <input> <new-output>".to_string())?;
    let output = args
        .next()
        .map(PathBuf::from)
        .ok_or_else(|| "usage: export_legacy_recording <input> <new-output>".to_string())?;
    if args.next().is_some() {
        return Err("usage: export_legacy_recording <input> <new-output>".into());
    }

    let input_bytes = read_bounded(&input)?;
    let legacy_bytes = export_legacy_array(&input_bytes)?;
    let mut destination = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)
        .map_err(|error| {
            format!(
                "cannot create {} without overwriting it: {error}",
                output.display()
            )
        })?;
    destination
        .write_all(&legacy_bytes)
        .map_err(|error| format!("source is unchanged; output may be incomplete: {error}"))?;
    destination
        .sync_all()
        .map_err(|error| format!("source is unchanged; output durability is uncertain: {error}"))?;

    println!("wrote legacy JSON-array copy to {}", output.display());
    Ok(())
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let file =
        File::open(path).map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    let mut contents = Vec::new();
    file.take(MAX_RECORDING_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if contents.len() as u64 > MAX_RECORDING_BYTES {
        return Err(format!(
            "{} exceeds the {MAX_RECORDING_BYTES}-byte recording limit",
            path.display()
        ));
    }
    Ok(contents)
}
