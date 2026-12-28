import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

// Structural regression for BUG-014: Tauri listeners for session requests are
// installed once per window and resolve the active session per request. A
// listener registered inside connect-elm captures that connection and
// accumulates on every reconnect.
const bridge = readFileSync(new URL("../../backend/src/bridge/events.rs", import.meta.url), "utf8");

// Session handlers block on the adapter, so they are registered through
// listen_blocking, listen_coalesced or listen_coalesced_context (BUG-010).
const registrations = (name) =>
  bridge.split(`.listen("${name}"`).length - 1 +
  (bridge.match(new RegExp(`listen_(?:blocking|coalesced(?:_context)?)\\([^,]+,\\s*"${name}"`, "g")) ?? []).length;

const SESSION_EVENTS = [
  "get-dtcs",
  "get-pids",
  "get-readiness-tests",
  "disconnect-elm",
  "settings-changed",
  "set-unit-preferences",
  "get-connection-status",
  "terminal-command",
];

function connectHandlerBody() {
  const start = bridge.search(/listen_blocking\([^,]+,\s*"connect-elm"|\.listen\("connect-elm"/);
  assert.ok(start >= 0, "connect-elm listener not found");
  const next = bridge.indexOf("\nfn ", start);
  const nextPub = bridge.indexOf("\npub fn ", start);
  const end = [next, nextPub].filter((i) => i > start).reduce((a, b) => Math.min(a, b));
  return bridge.slice(start + 1, end);
}

test("connect-elm registers no listeners", () => {
  const body = connectHandlerBody();
  assert.doesNotMatch(body, /\blisten_\w+\s*\(/);
  assert.doesNotMatch(body, /\.listen\s*\(/);
});

test("each session event has exactly one listener", () => {
  for (const name of SESSION_EVENTS) {
    assert.equal(registrations(name), 1, name);
  }
});

test("session handlers run off the async executor", () => {
  for (const name of [...SESSION_EVENTS.filter(name => name !== "terminal-command"), "connect-elm"]) {
    assert.match(bridge, new RegExp(`listen_(?:blocking|coalesced(?:_context)?)\\([^,]+,\\s*"${name}"`), name);
    assert.doesNotMatch(bridge, new RegExp(`\\.listen\\("${name}"`), name);
  }
});

test("a connection captures one cancellable ticket before entering the blocking pool", () => {
  for (const name of ["connect-elm", "cancel-connection"]) assert.equal(registrations(name), 1, name);
  const body = connectHandlerBody();
  const worker = body.indexOf("move |attempt|");
  assert.ok(worker > 0);
  const capture = body.slice(0, worker);
  assert.match(capture, /ConnectPayload::parse\(payload\)/);
  assert.match(capture, /connection::reserve\(&ACTIVE_OBD, &CUSTOM_PIDS_TRACKED,/);
  assert.doesNotMatch(capture, /SerialPortInventory::discover|\.connect\(|open_connection\(|payload\.to_owned/);
  assert.match(body.slice(worker), /open_connection\(/);
  const pool = readFileSync(new URL("../../backend/src/blocking.rs", import.meta.url), "utf8");
  const helper = pool.slice(pool.indexOf("fn listen_blocking"), pool.indexOf("fn listen_coalesced"));
  assert.match(helper, /if let Some\(context\) = prepare\(event.payload\(\)\)[\s\S]*dispatch_blocking\(move \|\| handler\(context\)\)/);
  assert.doesNotMatch(helper, /payload\(\)\.to_owned/);
});

test("terminal captures its owner and reserves one flight before blocking dispatch", () => {
  const start = bridge.indexOf("fn listen_run_user_command(");
  const end = bridge.indexOf("\nfn listen_set_unit_preferences(", start);
  assert.ok(start >= 0 && end > start);
  const body = bridge.slice(start, end);
  const dispatch = body.indexOf("dispatch_blocking(move ||");
  assert.ok(dispatch > 0, "terminal must use blocking executor");
  const reception = body.slice(0, dispatch);
  const worker = body.slice(dispatch);
  assert.match(reception, /window\.listen\("terminal-command"/);
  assert.match(reception, /let Some\(\(ticket, query\)\) = terminal_read_only_query\(event\.payload\(\)\) else/);
  assert.match(reception, /ticket\.current\(&CUSTOM_PIDS_TRACKED\)/);
  assert.doesNotMatch(reception, /payload\.to_owned\(\)/);
  assert.match(reception, /\.capture_owner\(&order, &ACTIVE_OBD, &ACTIVE_SESSION_ID\)/);
  const scope = readFileSync(new URL("../../backend/src/bridge/session_request.rs", import.meta.url), "utf8");
  assert.match(scope, /let active = slot\.lock\(\)\.ok\(\)\?;/);
  assert.match(scope, /session_id != current\.load/);
  assert.match(reception, /TerminalFlight::try_acquire\(&in_flight\)/);
  assert.doesNotMatch(reception, /send_command\(|get_pid_response|thread::sleep/);
  assert.match(worker, /ticket\.run\(\s*&ACTIVE_OBD,\s*&owner,\s*&CUSTOM_PIDS_TRACKED,/);
  const terminal = readFileSync(new URL("../../backend/src/bridge/terminal.rs", import.meta.url), "utf8");
  assert.match(terminal, /read_owned_session\(\s*slot,\s*owner,/);
  assert.match(worker, /obd\.source_generation\(\)/);
  assert.match(worker, /execute_terminal_query\(\s*obd,\s*query,\s*OBD::send_command,/);
  assert.match(worker, /OBD::get_at_response/);
  assert.doesNotMatch(worker, /Command::new_arb|event\.payload/);
  assert.match(worker, /OBD::get_pid_response/);
  assert.doesNotMatch(worker, /ACTIVE_OBD\.lock\(\)/);
});

test("catalog and disconnect capture the validated owner before either worker is queued", () => {
  const start = bridge.indexOf("fn capture_active_session(");
  const end = bridge.indexOf("fn listen_disconnect_elm(", start);
  assert.ok(start >= 0 && end > start);
  const capture = bridge.slice(start, end);
  assert.match(capture, /parse_session_id\(payload\)/);
  assert.match(capture, /ACTIVE_OBD\.lock\(\)/);
  assert.match(capture, /session_id != ACTIVE_SESSION_ID\.load/);
  assert.match(capture, /Arc::clone\(active\.as_ref\(\)\?\)/);
  assert.doesNotMatch(capture, /thread::sleep|OBD::disconnect/);
  assert.match(bridge, /"get-pids",\s*capture_active_session,\s*move \|\(owner, session_id\)\|/);
  assert.match(bridge, /send_cached_catalog\(\s*&ACTIVE_OBD,\s*&owner,\s*session_id,/);
});

test("disconnect validates generation and captures owner before queued work", () => {
  const start = bridge.indexOf("fn listen_disconnect_elm(");
  const end = bridge.indexOf("\nfn listen_change_obd_settings(", start);
  assert.ok(start >= 0 && end > start);
  const body = bridge.slice(start, end);
  const workerStart = body.indexOf("move |(owner, session_id)|");
  assert.ok(workerStart > 0);
  const reception = body.slice(0, workerStart);
  const worker = body.slice(workerStart);
  assert.match(reception, /"disconnect-elm",\s*capture_active_session,/);
  assert.doesNotMatch(reception, /thread::sleep|OBD::disconnect/);
  assert.match(worker, /PollingPause::new\(&PAUSE_OBD_COUNT\)/);
  assert.match(worker, /retire_owned_session\(\s*&ACTIVE_OBD,\s*&owner,/);
  assert.match(worker, /OBD::disconnect/);
  assert.doesNotMatch(worker, /thread::sleep/);
  assert.doesNotMatch(worker, /active\.take\(|ACTIVE_OBD\.lock\(\)/);
});

test("no listener takes a captured connection", () => {
  assert.doesNotMatch(bridge, /fn listen_\w+\([^)]*Arc<Mutex<OBD>>/);
});

test("live polling loops and the disconnect watcher do not run on async tasks", () => {
  const stats = readFileSync(new URL("../../backend/src/stats.rs", import.meta.url), "utf8");
  for (const [file, source] of [["stats.rs", stats], ["events.rs", bridge]]) {
    assert.doesNotMatch(source, /\bspawn\(async\b/, file);
    assert.doesNotMatch(source, /\.tick\(\)\.await/, file);
  }
});

test("each session starts one live polling scheduler, not one thread per group", () => {
  const stats = readFileSync(new URL("../../backend/src/stats.rs", import.meta.url), "utf8");
  const threads = stats.match(/\bspawn_polling_thread\(/g) ?? [];
  assert.equal(threads.length, 1, "live polling threads per session");
  assert.match(stats, /run_poll_schedule\(/);
});

test("idempotent read requests are coalesced, not queued per click", () => {
  for (const name of ["get-dtcs", "get-pids", "get-readiness-tests", "get-connection-status", "get-serial-ports"]) {
    assert.match(bridge, new RegExp(`listen_coalesced(?:_context)?\\([^,]+,\\s*"${name}"`), name);
  }
});

test("DTC capture, cancellation and result delivery use one ordered operation per window", () => {
  assert.equal(registrations("cancel-dtc-scan"), 1);
  const start = bridge.indexOf("fn listen_send_dtcs(");
  const end = bridge.indexOf("fn listen_send_connection_status(", start);
  assert.ok(start >= 0 && end > start);
  const section = bridge.slice(start, end);
  assert.match(section, /Reads::new\(&CUSTOM_PIDS_TRACKED\)/);
  assert.match(section, /cancellation\.cancel\(event\.payload\(\)\)/);
  assert.match(section, /admission\.capture\(payload, &ACTIVE_OBD, &ACTIVE_SESSION_ID, Instant::now\(\)\)/);
  assert.match(section, /read_current_dtc_scan\([\s\S]*obd\.source_generation\(\)[\s\S]*OBD::read_trouble_codes/);
  assert.doesNotMatch(section, /execute_terminal_query|clear_trouble_codes|Command::/);
});
