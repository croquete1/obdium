const { listen: subscribe, emit } = window.__TAURI__.event;
import { createDiagnosticRead } from "./diagnostic-read.mjs";
import { createStartup } from "./startup.mjs";
import { createPortControls } from "./serial-ports.mjs";
import {
  exportDtcs,
  connectElm, connectionAttempts,
  addGraphDropdownOption,
  addNotification,
  dismissNotification,
  listenExpandPID,
  stopGraphTracking,
  resumeGraphTracking,
  cancelDisconnectConfirmation,
  customPids,
} from "./features.js";
import { runConnectionQueries } from "./connection-lifecycle.mjs";
import { replaceReadinessSnapshot, readinessLabels } from "./readiness-state.mjs";
import { readPidCatalog } from "./pid-catalog.mjs";
import { validateDtcScan, describeDtcScan, dtcReports } from "./dtc-scan.mjs";
import { dtcSession, requestDtcScan } from "./dtc-session.mjs";
import { manualPageId, nextVinRequestId } from "./request-sequence.mjs";
import { createTerminal } from "./terminal.mjs";
import {
  saveConnectionConfig,
  restoreConnection,
  sessionModes,
  confirmUnitPreferences,
  syncUnitPreferences,
} from "./settings.js";

const connectionLabel = document.getElementById("connection-label");
const connectionIcon = document.getElementById("connection-icon");
const connectButton = document.getElementById("btn-connect");
const disconnectButton = document.getElementById("btn-disconnect");

const startupStatus = document.getElementById("connection-details");
const startupPageId = customPids.pageId ?? manualPageId();
const serialControls = createPortControls({ document, emit, pageId: startupPageId, connect: connectElm });
const startup = createStartup({
  requestPorts: serialControls.refresh,
  pageId: startupPageId, subscribe, emit,
  onReady({ occupied, pageGeneration, ports }) {
    if (!connectionAttempts.activate(pageGeneration)) return;
    if (window.connected !== undefined) return;
    connectButton.disabled = false;
    startupStatus.textContent = occupied
      ? "Startup found an active or pending connection. Automatic connection was skipped." : "NO CONNECTION ESTABLISHED";
    restoreConnection({ pageId: customPids.pageId, occupied, ports });
  },
  onFailure() {
    serialControls.unavailable();
    if (!window.connected) {
      startupStatus.textContent = "Could not confirm connection controls. Reload the application to retry.";
    }
  },
});
const { listen } = startup;
window.addEventListener("DOMContentLoaded", startup.start, { once: true });
window.addEventListener("pagehide", event => {
  if (!event.persisted) {
    dtcReader.reset();
    dtcReports.reset();
    connectionAttempts.dispose();
    startup.dispose();
    serialControls.dispose();
  }
});
listen("connection-unavailable", event => connectionAttempts.decline(event?.payload));

const terminal = createTerminal({
  document, emit, session: dtcSession, mode: sessionModes.currentMode,
  pageId: customPids.pageId, hiddenVin: () => window.hideVin !== false,
});

listen("unit-preferences-applied", event => confirmUnitPreferences(event?.payload));
listen("settings-status", event => {
  const unknown = sessionModes.currentMode() === null;
  if (sessionModes.accept(event?.payload) && unknown) terminal.reset();
});
listen("recording-interrupted", event => sessionModes.interrupted(event?.payload));

window.addEventListener("measurement-source-changing", () => {
  dtcReader.reset();
  terminal.reset();
  stopGraphTracking();
  document.getElementById("dashboard-cards").replaceChildren();
  replaceReadinessSnapshot([]);
  document.getElementById("readiness-tests-list").replaceChildren();
  clearDtcDisplay();
});

window.addEventListener("measurement-source-ready", () => {
  terminal.reset();
  customPids.sync();
  resumeGraphTracking(lastGraphable);
});

listen("custom-pid-status", event => customPids.accept(event?.payload));

listen("custom-pid-reading", event => {
  if (!window.connected) return;
  const reading = customPids.reading(event?.payload);
  // Advance the sequence even while paused. A delayed prior reading must not
  // become fresh merely because the display resumed.
  if (!reading || window.obdViewPaused) return;
  renderDashboardCard(reading.name, reading.text, reading.unit, reading.rowId);
});

listen("update-card", (event) => {
  const payload = event?.payload;
  const sessionId = dtcSession.activeSessionId();
  if (!window.connected || !dtcSession.acceptsMeasurement(payload) || window.obdViewPaused) return;

  const { name, unit, value } = payload;
  if (typeof name !== "string" || name.length > 128 || !name.trim() ||
      typeof unit !== "string" || unit.length > 128 ||
      /[\u0000-\u001f\u007f]/.test(name + unit)) return;
  const unavailable = unit.trim().toUpperCase() === "NO DATA";
  if (!Number.isFinite(value) && !(unavailable && value === null)) return;

  // Graph listeners can run after a reconnect or a pause/resume, even for an accepted card.
  emit("update-graphs", { sessionId, sourceGeneration: payload.sourceGeneration,
    viewGeneration: window.obdViewGeneration ?? 0, name, value, unit });
  renderDashboardCard(name, unavailable ? "N/A" : value.toString(), unavailable ? "" : unit);
});

// Only catalog measurements enter the graph stream. A user-entered name
// must never select or overwrite a built-in card or one of its graph series.
function renderDashboardCard(name, text, unit, rowId) {
  const dashboard = document.getElementById("dashboard-cards");
  if (!dashboard) return;
  let card = Array.from(dashboard.querySelectorAll(".card")).find(
    item => item.dataset?.customPid === rowId && item.querySelector("h3")?.textContent === name,
  );
  if (!card) {
    card = document.createElement("div");
    card.className = "card";
    if (rowId) card.dataset.customPid = rowId;
    card.role = "button";
    card.tabIndex = 0;
    card.ariaPressed = "false";
    card.title = "Dim this reading and move it to the end. Activate again to restore it.";
    const title = document.createElement("h3");
    title.textContent = name;
    const reading = document.createElement("div");
    reading.className = "value";
    const label = document.createElement("span");
    label.className = "unit";
    reading.appendChild(document.createTextNode(""));
    reading.appendChild(label);
    card.appendChild(title);
    card.appendChild(reading);
    dashboard.appendChild(card);
  }

  const reading = card.querySelector(".value");
  reading.childNodes[0].textContent = text + " ";
  reading.querySelector(".unit").textContent = unit;
}

listen("vehicle-details", (event) => {
  const details = event?.payload;
  const sessionId = dtcSession.activeSessionId();
  if (!window.connected || sessionId === null || details?.sessionId !== sessionId) return;
  if (currentVehicleVin !== null) return;
  if (typeof details.vin !== "string" || !/^[A-HJ-NPR-Z0-9]{17}$/.test(details.vin)) return;
  const validLabel = (label) => typeof label === "string" && label.length <= 256 &&
    label.trim().length > 0 && !/[\u0000-\u001f\u007f]/.test(label);
  if (!validLabel(details.make) || !validLabel(details.model)) return;

  currentVehicleVin = details.vin;
  renderVehicleVin();
  document.querySelector(".car-model").textContent =
    (details.make + " " + details.model).toUpperCase();
});

window.addEventListener("vin-privacy-changed", () => {
  renderVehicleVin();
  if (window.hideVin) terminal.reset();
});

const dtcScanButton = document.getElementById("dtc-scan-button");
const dtcCancelButton = document.getElementById("dtc-cancel-scan");
const dtcExportButton = document.getElementById("dtc-log-file");
const dtcReader = createDiagnosticRead({
  session: dtcSession, channel: dtcSession, pageId: customPids.pageId,
  dispatch: requestDtcScan, emit: (name, payload) => emit(name, payload),
  // Three five-second service reads, admission and presentation. Allow
  // delivery time after the backend's 20 s limit without repeating a read.
  cancelEvent: "cancel-dtc-scan", timeoutMs: 22_000,
  onState: showDtcRequestState,
});
dtcScanButton.addEventListener("click", scanCurrentTroubleCodes);
dtcCancelButton.addEventListener("click", dtcReader.cancel);

let connectionGeneration = 0;
let cancelConnectionDelay = null;

// Retiring a session must also settle the awaiting listener, even if the
// WebView is backgrounded and never delivers the pending timer.
function waitForConnectionQuery(ms) {
  return new Promise(resolve => {
    const finish = () => {
      if (cancelConnectionDelay !== finish) return;
      cancelConnectionDelay = null;
      clearTimeout(timer);
      resolve();
    };
    const timer = setTimeout(finish, ms);
    cancelConnectionDelay = finish;
  });
}

let lastPidCatalogSignature = null;
let lastGraphable = [];
let currentVehicleVin = null;

function renderVehicleVin() {
  const vin = document.querySelector(".vin");
  if (currentVehicleVin === null) {
    vin.textContent = "VIN: ?????????????????";
    return;
  }
  // Keep the identifier masked until local preferences have loaded.
  const visible = window.hideVin === false
    ? currentVehicleVin
    : currentVehicleVin.slice(0, 6) + "*".repeat(11);
  vin.textContent = "VIN: " + visible;
}

function clearVehicleDetails() {
  currentVehicleVin = null;
  renderVehicleVin();
  document.querySelector(".car-model").textContent = "UNAVAILABLE";
}

function clearPidCatalog() {
  lastPidCatalogSignature = null;
  lastGraphable = [];
  for (const option of document.querySelectorAll(".graph-dropdown-menu [data-obd-catalog]")) {
    option.remove();
  }
  const list = document.getElementById("pid-list");
  // Preserve custom PID editor rows; only remove catalog-owned entries.
  for (const row of list.querySelectorAll("[data-obd-catalog]")) {
    row.remove();
  }
  document.getElementById("pid-list-header").textContent = "VIEW PIDS (UNAVAILABLE)";
}

// Rows belong to one connection; never show them after a connection boundary.
function clearDtcDisplay() {
  dtcReports.reset();
  dismissNotification("dtc-scan");
  document.getElementById("dtc-service-summary").textContent = "VIEW DETAILED DTC CODES OR EXPORT TO FILE";
  document.getElementById("dtc-list").replaceChildren();
  document.getElementById("dtc-header").textContent = "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE)";
}

function showDtcRequestState(state) {
  const waiting = state === "waiting";
  const focused = document.activeElement;
  dtcScanButton.disabled = dtcExportButton.hidden = waiting;
  dtcCancelButton.hidden = !waiting;
  if (waiting && (focused === dtcScanButton || focused === dtcExportButton)) {
    dtcCancelButton.focus({ preventScroll: true });
  } else if (!waiting && focused === dtcCancelButton) {
    dtcScanButton.focus({ preventScroll: true });
  }
  if (state === "accepted" || state === "reset") return;
  clearDtcDisplay();
  const header = document.getElementById("dtc-header");
  if (waiting) {
    header.textContent = "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE — SCAN IN PROGRESS)";
  } else if (state === "cancelled") {
    header.textContent = "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE — SCAN CANCELLED)";
    addNotification("TROUBLE CODES", "Stopped waiting. A read already in progress may still finish.", "dtc-scan");
  } else if (state === "expired") {
    header.textContent = "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE — SCAN TIMED OUT)";
    addNotification("TROUBLE CODES", "No current result was confirmed. Check the connection before scanning again.", "dtc-scan");
  } else {
    addNotification("DIAGNOSTIC REQUEST FAILED", "Could not request trouble codes.", "dtc-scan");
  }
}

function scanCurrentTroubleCodes() {
  if (!window.connected || dtcSession.activeSessionId() === null) {
    addNotification("TROUBLE CODES", "Connect before requesting trouble codes.", "dtc-scan");
    return;
  }
  return dtcReader.start();
}

listen("connection-status", async (event) => {
  if (!connectionAttempts.accepts(event?.payload)) return;
  const transition = dtcSession.observe(event.payload);
  if (transition === "ignore" && event.payload.connected) connectionAttempts.retired(event.payload.ticket);
  if (transition === "ignore" || transition === "duplicate") return;
  cancelDisconnectConfirmation();
  if (transition === "disconnected" && connectionAttempts.isPending()) return;
  connectionAttempts.finish();
  dtcReader.reset();
  customPids.sync();
  sessionModes.observe(event.payload);
  terminal.reset();
  void syncUnitPreferences();
  cancelConnectionDelay?.();
  clearVehicleDetails();
  document.getElementById("dashboard-cards").replaceChildren();
  serialControls.observe(event.payload);
  const status = document.getElementById("connection-details");

  if (event.payload.connected) {
    if (window.connected) stopGraphTracking();

    const serialPort = event.payload.serialPort;
    const baudRate = event.payload.baudRate;
    const protocol = event.payload.protocol;

    const demo = serialPort === "DEMO MODE";
    connectionLabel.textContent = demo ? "DEMO MODE" : "ELM327 CONNECTED VIA " + serialPort;
    status.textContent = demo ? "Using simulated readings." : "CONNECTED THROUGH SERIAL PORT " + serialPort;
    connectionIcon.src = "/assets/icons/connected.png";
    window.connected = true;
    replaceReadinessSnapshot([]);
    document.getElementById("readiness-tests-list").replaceChildren();
    clearDtcDisplay();
    clearPidCatalog();
    const generation = ++connectionGeneration;

    connectButton.disabled = true;
    disconnectButton.disabled = false;

    window.connectionConfig = {
      serialPort: serialPort,
      baudRate: baudRate,
      protocol,
    };

    if (demo) addNotification("DEMO MODE", "Using simulated readings.", "connection");
    else addNotification("CONNECTED VIA ELM", event.payload.message, "connection");

    saveConnectionConfig();

    if (window.autoCheckCodes) void scanCurrentTroubleCodes();

    const sessionId = event.payload.sessionId;
    const isCurrent = () => window.connected && connectionGeneration === generation &&
      dtcSession.activeSessionId() === sessionId;
    try {
      await runConnectionQueries({
        sessionId,
        isCurrent,
        delay: waitForConnectionQuery,
        emit,
        firstDelay: demo ? 15000 : 7000,
      });
    } catch (error) {
      if (isCurrent()) {
        addNotification("DIAGNOSTIC REQUEST FAILED", "Could not initialize diagnostic readings.");
        console.error("Connection initialization query failed", error);
      }
    }
  } else {
    const wasConnected = window.connected;

    connectionLabel.textContent = "ELM327 NOT CONNECTED";
    status.textContent = "NO CONNECTION ESTABLISHED";
    connectionIcon.src = "/assets/icons/not-connected.png";
    window.connected = false;
    replaceReadinessSnapshot([]);
    document.getElementById("readiness-tests-list").replaceChildren();
    clearDtcDisplay();
    clearPidCatalog();
    connectionGeneration++;
    stopGraphTracking();
    connectButton.disabled = false;
    disconnectButton.disabled = true;

    addNotification(
      wasConnected ? "DISCONNECTED FROM ELM" : "CONNECTION NOT ESTABLISHED",
      event.payload.message,
      "connection",
    );
  }
});

listen("update-pids", (event) => {
  const sessionId = dtcSession.activeSessionId();
  if (!window.connected || sessionId === null || event?.payload?.sessionId !== sessionId) return;
  const pids = readPidCatalog(event.payload);
  if (!pids) {
    stopGraphTracking();
    clearPidCatalog();
    return;
  }

  // Completion and refresh can deliver the same validated snapshot.
  const signature = JSON.stringify(pids);
  if (signature === lastPidCatalogSignature) return;
  if (lastPidCatalogSignature !== null) stopGraphTracking();
  clearPidCatalog();
  const pidList = document.getElementById("pid-list");
  for (const pidInfo of pids) {
    const pidGroup = document.createElement("div");
    pidGroup.className = "pid-group";
    pidGroup.dataset.obdCatalog = "";
    pidGroup.innerHTML = `
        <div class="pid-container">
            <div class="info-row">
            <button type="button" class="arrow-icon" aria-expanded="false"><img src="/assets/icons/arrow-icon.png" alt=""></button>
            <span class="name"></span>
            </div>
            <div class="pid-details" hidden>
            <div class="pid-data-columns">
                <div class="pid-column">
                <div class="pid-label">MODE</div>
                <div class="pid-value"></div>
                </div>
                <div class="pid-column">
                <div class="pid-label">PID</div>
                <div class="pid-value"></div>
                </div>
                <div class="pid-column">
                <div class="pid-label">COMMAND</div>
                <div class="pid-value"></div>
                </div>
                <div class="pid-column">
                <div class="pid-label">EQUATION</div>
                <div class="pid-value"></div>
                </div>
                <div class="pid-column">
                <div class="pid-label">UNIT</div>
                <div class="pid-value"></div>
                </div>
            </div>
            <div class="pid-sources"></div>
            </div>
        </div>
        `;

    pidGroup.querySelector(".name").textContent =
      "[" + pidInfo.status + "]  " + pidInfo.pidName.toUpperCase();
    pidGroup.querySelector(".arrow-icon").ariaLabel =
      "PID " + pidInfo.pid + " " + pidInfo.pidName + " " + pidInfo.status;
    pidGroup.querySelector(".pid-sources").textContent = pidInfo.evidence;
    const values = pidGroup.querySelectorAll(".pid-value");
    ["$" + pidInfo.mode, pidInfo.pid, pidInfo.mode + pidInfo.pid,
      pidInfo.formula || "??", pidInfo.unit.toUpperCase() || "??"]
      .forEach((value, index) => { values[index].textContent = value; });
    pidList.appendChild(pidGroup);

    listenExpandPID(pidGroup);
  }

  // Graph samples identify signals by name only. An ambiguous name cannot be routed.
  const signals = new Map();
  for (const row of pids) {
    const key = row.pidName.trim().toUpperCase();
    signals.set(key, signals.has(key) ? null : row);
  }
  // Demo replay has a dictionary but no ECU capability probe. Offer manual
  // simulated series without turning unknown support into a live selection.
  const demo = dtcSession.isDemoSession() && event.payload.failure === "unavailable";
  const graphable = [...signals.values()].filter(row =>
    row && (row.hasSupport || demo) && (row.unit.trim() || row.formula.trim()));
  for (const pidInfo of graphable) {
    addGraphDropdownOption(
      pidInfo.pid,
      pidInfo.pidName,
      pidInfo.unit,
      pidInfo.formula,
      demo,
    );
  }

  lastGraphable = demo ? [] : graphable;
  resumeGraphTracking(lastGraphable);
  const available = event.payload.failure === undefined;
  const summary = demo ? "DEMO MODE" : available ? pids.length : "SUPPORT UNAVAILABLE";
  document.getElementById("pid-list-header").textContent = "VIEW PIDS (" + summary + ")";
  lastPidCatalogSignature = signature;
  addNotification("PID INDEX", available ? "Updated PID support by ECU." : pids[0].evidence);
});

const dtcList = document.getElementById("dtc-list");
const dtcHeader = document.getElementById("dtc-header");

const DTC_ROW_TEMPLATE = `
  <div class="dtc-category"></div>
  <div class="dtc-origin">
    <strong class="dtc-name"></strong>
    <div class="dtc-location"></div>
  </div>
  <div class="dtc-detail">
    <div class="dtc-description"></div>
    <small class="dtc-caption"></small>
  </div>
`;

// Static markup only; vehicle and database text is assigned as literal text.
function createDtcRow(row) {
  const dtcRow = document.createElement("div");
  dtcRow.className = "info-row";
  dtcRow.innerHTML = DTC_ROW_TEMPLATE;
  dtcRow.querySelector(".dtc-category").textContent = row.category;
  dtcRow.querySelector(".dtc-name").textContent = row.name;
  dtcRow.querySelector(".dtc-location").textContent = row.location;
  dtcRow.querySelector(".dtc-description").textContent = row.description;
  dtcRow.querySelector(".dtc-caption").textContent = row.caption;
  return dtcRow;
}

listen("update-dtcs", (event) => {
  if (!window.connected || !dtcReader.accept(event?.payload)) return;
  const scan = event.payload.status === "scan" ? validateDtcScan(event.payload) : null;
  if (!scan) {
    clearDtcDisplay();
    addNotification("TROUBLE CODES", "Received an invalid trouble code result.", "dtc-scan");
    return;
  }
  const { rows, header, summary, complete, failed, unavailable } = describeDtcScan(scan);
  // Build the whole batch before exposing any row or count to export.
  try {
    const elements = rows.map(createDtcRow);
    dtcList.replaceChildren(...elements);
    document.getElementById("dtc-service-summary").textContent = summary;
    dtcHeader.textContent = header;
    dtcReports.publish(dtcSession, scan, rows, elements);
  } catch {
    // A previous snapshot must not survive a failed replacement.
    clearDtcDisplay();
    console.error("DTC display failed");
    addNotification("TROUBLE CODES", "Could not display the trouble code result.", "dtc-scan");
    return;
  }
  addNotification(
    "TROUBLE CODES",
    failed ? "Trouble code read failed for at least one service. Check the service results."
      : unavailable ? "At least one trouble code service is unavailable for this data source."
        : complete ? "Trouble code scan completed."
          : "At least one service returned no data. Its trouble codes are unknown.",
    "dtc-scan",
  );

  if (window.autoSaveCodes && complete && rows.length > 0) {
    exportDtcs(true);
  }
});

listen("update-serial-ports", event => serialControls.accept(event?.payload));

const readinessTests = document.getElementById("readiness-tests-list");
listen("update-readiness-tests", (event) => {
  if (!window.connected) return;
  if (!dtcSession.readiness.accept(event?.payload)) return;
  const tests = replaceReadinessSnapshot(event.payload.tests);
  readinessTests.replaceChildren();

  for (const test of tests) {
    const testRow = document.createElement("div");
    testRow.className = "info-row";
    // Keep diagnostic labels as plain text in each row.
    testRow.innerHTML = `
      <div class="test-name"></div>
      <div class="test-availability"></div>
      <div class="test-completeness"></div>
    `;
    const labels = readinessLabels(test);
    testRow.querySelector(".test-name").textContent = "TEST: " + test.name;
    testRow.querySelector(".test-availability").textContent = labels.availability;
    testRow.querySelector(".test-completeness").textContent = labels.completeness;
    readinessTests.appendChild(testRow);
  }

  addNotification("READINESS TESTS", tests.length
    ? "Updated I/M readiness test information."
    : "Readiness information is unavailable.");
});

listen("update-command-output", event => terminal.accept(event?.payload));

const exportButton = document.getElementById("vin-export");
const vinInput = document.querySelector(".vin-input");
const vinContainer = document.getElementById("vin-container");
const vinStatus = document.getElementById("vin-request-status");
const VIN_RESPONSE_TIMEOUT_MS = 10000;
const VIN_TIMEOUT_MESSAGE = "VIN request timed out. Try again.";
let pendingVin = null;

function invalidateVinExport() {
  if (pendingVin) clearTimeout(pendingVin.timer);
  pendingVin = null;
  exportButton.disabled = true;
  vinContainer.replaceChildren();
  vinStatus.textContent = "Enter a VIN to begin.";
}

invalidateVinExport();
vinInput.addEventListener("input", invalidateVinExport);
document.getElementById("vin-decode-start").addEventListener("click", async () => {
  invalidateVinExport();
  const typed = vinInput.value.trim();
  if (!/^[A-HJ-NPR-Z0-9]{17}$/i.test(typed)) {
    vinStatus.textContent = "Enter a 17-character VIN without I, O or Q.";
    return;
  }
  let request = null;
  try {
    const started = performance.now();
    if (!Number.isFinite(started)) throw new Error("Missing monotonic clock");
    const lookup = { requestId: nextVinRequestId(), vin: typed.toUpperCase() };
    request = { ...lookup, started };
    pendingVin = request;
    vinStatus.textContent = "Decoding VIN…";
    request.timer = setTimeout(() => {
      if (pendingVin !== request) return;
      invalidateVinExport();
      vinStatus.textContent = VIN_TIMEOUT_MESSAGE;
    }, VIN_RESPONSE_TIMEOUT_MS);
    await emit("decode-vin", lookup);
  } catch {
    if (pendingVin !== request) return;
    invalidateVinExport();
    vinStatus.textContent = "Could not start the offline lookup.";
  }
});

listen("decode-vin-result", (event) => {
  const request = pendingVin;
  if (!request || event?.payload?.requestId !== request.requestId) return;
  clearTimeout(request.timer);
  pendingVin = null;
  // A blocked event loop may deliver the result before its overdue timer.
  const elapsed = performance.now() - request.started;
  if (!Number.isFinite(elapsed) || elapsed < 0 || elapsed >= VIN_RESPONSE_TIMEOUT_MS) {
    vinStatus.textContent = VIN_TIMEOUT_MESSAGE;
    return;
  }
  const data = event.payload.data;
  vinStatus.textContent = "VIN information unavailable.";
  if (vinInput.value.trim().toUpperCase() !== request.vin) return;
  if (data?.vin !== request.vin) return;
  vinStatus.textContent = typeof data.error_msg === "string" && data.error_msg
    ? data.error_msg : "VIN details available.";

  // show all fields
  for (const [key, value] of Object.entries(data)) {
    if (key === "error_msg" || typeof value !== "string" || !value.trim() || value === "N/A" || value === "-1") continue;

    const name = key.replaceAll("_", " ").toUpperCase();

    const card = document.createElement("div");
    const h3 = document.createElement("h3");
    const valueDiv = document.createElement("div");

    card.className = "card";
    valueDiv.className = "value";

    h3.textContent = name;
    valueDiv.textContent = value.toUpperCase();
    valueDiv.style.fontSize = "1.3rem";
    valueDiv.style.wordBreak = "break-word";
    valueDiv.style.whiteSpace = "normal";
    valueDiv.style.maxWidth = "320px";

    // append elements to card
    card.appendChild(h3);
    card.appendChild(valueDiv);

    vinContainer.appendChild(card);
  }

  exportButton.disabled = false;
});

listen("display-notification", event => {
  addNotification(event?.payload?.title, event?.payload?.description);
});
