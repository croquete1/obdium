"""Instrument isolated copies only. Never change the installed desktop application."""
from pathlib import Path
import shutil

HERE = Path(__file__).resolve().parent


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"Unexpected benchmark revision at {old[:36]}")
    return source.replace(old, new)


def instrument_tauri(work):
    examples = work / "backend/examples"
    shutil.copyfile(HERE / "frame_gate.rs", examples / "frame_gate.rs")
    host = examples / "native_chart.rs"
    source = host.read_text(encoding="utf-8")
    source = replace_once(source, "fn sample(", "async fn sample(")
    source = replace_once(source, "    let payload =", '''    if sequence <= 54 {
        frame_gate::wait(format!("READY {sequence}")).await.map_err(|_| ())?;
    }
    let payload =''')
    source = replace_once(source, "#[tauri::command]\nfn finish", '''mod frame_gate;

#[tauri::command]
async fn painted(sequence: u16, rect: [u32; 4]) -> Result<(), ()> {
    let [x, y, w, h] = rect;
    if !(1..=54).contains(&sequence) || w == 0 || h == 0 {
        return Err(());
    }
    frame_gate::wait(format!("HOLD {sequence} {x} {y} {w} {h}")).await.map_err(|_| ())
}

#[tauri::command]
fn finish''')
    host.write_text(replace_once(source, "sample, finish", "sample, painted, finish"), encoding="utf-8")

    assets = work / "frontend/__benchmark"
    bridge = assets / "native-chart.mjs"
    source = bridge.read_text(encoding="utf-8")
    bridge.write_text(replace_once(source, "delivery: () => send", '''delivery: () => send,
        hold: (rect) => core.invoke("painted", { sequence, rect })'''), encoding="utf-8")
    runner = assets / "live-chart-browser.mjs"
    source = runner.read_text(encoding="utf-8")
    runner.write_text(replace_once(source, "        const frame = verifyFrame(chart, expected, window);",
        '''        const frame = verifyFrame(chart, expected, window);
        const box = chart.canvas.getBoundingClientRect();
        await native.hold([box.left, box.top, box.width, box.height]
          .map(value => Math.round(value * window.devicePixelRatio)));'''), encoding="utf-8")

def instrument_slint(preview):
    evidence = preview / "src/visual_evidence.rs"
    shutil.copyfile(HERE / "frame_gate.rs", preview / "src/visual_evidence/frame_gate.rs")
    s = evidence.read_text(encoding="utf-8")
    s = replace_once(s, "mod rendered_chart;", "mod rendered_chart;\nmod frame_gate;")
    for name in ("measure_live_chart", "benchmark_live_chart"):
        s = replace_once(s, f"fn {name}(", f"async fn {name}(")
    s = replace_once(s, "measure_live_chart(ui)?", "measure_live_chart(ui).await?")
    s = replace_once(s, "            let update_started = Instant::now();", '''            let sequence = cycle * trace.len() + index + 1;
            frame_gate::wait(format!("READY {sequence}")).await?;
            let update_started = Instant::now();''')
    s = replace_once(s, "            let render_started = Instant::now();", '''            let scale = ui.window().scale_factor();
            let [x, y, w, h] = [
                ui.get_live_chart_left(), ui.get_live_chart_top(),
                ui.get_live_chart_width(), ui.get_live_chart_height(),
            ].map(|v| (v * scale).round() as i32);
            frame_gate::wait(format!("HOLD {sequence} {x} {y} {w} {h}")).await?;
            let render_started = Instant::now();''')
    s = replace_once(s, '''        let benchmark_result = weak
            .upgrade()
            .ok_or_else(|| io::Error::other("chart benchmark window was dropped"))
            .and_then(|ui| benchmark_live_chart(&ui));
        *completed.borrow_mut() = Some(benchmark_result);
        if let Err(error) = slint::quit_event_loop() {
            *completed.borrow_mut() = Some(Err(io::Error::other(error.to_string())));
        }''', '''        let result = completed.clone();
        let task = slint::spawn_local(async move {
            let measured = match weak.upgrade() {
                Some(ui) => benchmark_live_chart(&ui).await,
                None => Err(io::Error::other("chart benchmark window was dropped")),
            };
            *result.borrow_mut() = Some(measured);
            if let Err(error) = slint::quit_event_loop() {
                *result.borrow_mut() = Some(Err(io::Error::other(error.to_string())));
            }
        });
        if let Err(error) = task {
            *completed.borrow_mut() = Some(Err(io::Error::other(error.to_string())));
            let _ = slint::quit_event_loop();
        }''')
    evidence.write_text(s, encoding="utf-8")

def stage(work):
    import subprocess
    import native_chart

    root = native_chart.ROOT
    preview = Path("experiments/slint-preview")
    source = (root / preview / "src/visual_evidence.rs").read_text(encoding="utf-8")
    if "fn measure_live_chart(" not in source:
        raise ValueError("Combine the visible chart checks from #531 with the native host from #530")
    native_chart.stage(work)
    tracked = subprocess.check_output(
        ["git", "ls-files", "-z", "--", str(preview), "scripts/benchmarks/fixtures"], cwd=root
    )
    for relative in tracked.decode("utf-8").split("\0"):
        if not relative:
            continue
        path = root / relative
        if not path.is_file() or path.is_symlink() or not path.resolve().is_relative_to(root):
            raise ValueError("Unexpected Slint source")
        output = work / relative
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, output)
    instrument_slint(work / preview)
    instrument_tauri(work)


def build(work):
    import subprocess

    stage(work)
    subprocess.run(
        ["cl", "/nologo", "/std:c++20", "/EHsc", "/O2", "/W4", "/WX", "/LD",
         HERE / "window_capture.cpp", "/link", "d3d11.lib", "windowsapp.lib",
         "dwmapi.lib", "user32.lib"], cwd=work, check=True,
    )
    cargo = ["cargo", "build", "--release", "--locked", "--offline"]
    slint = work / "slint-target"
    tauri = work / "tauri-target"
    subprocess.run([*cargo, "--target-dir", slint], cwd=work / "experiments/slint-preview", check=True)
    subprocess.run([*cargo, "--target-dir", tauri, "--example", "native_chart",
                    "--features", "custom-protocol"], cwd=work / "backend", check=True)
    return (slint / "release/obdium-slint-preview.exe",
            tauri / "release/examples/native_chart.exe", work / "window_capture.dll")
