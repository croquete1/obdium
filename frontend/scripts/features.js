const { emit, listen } = window.__TAURI__.event;
const { save } = window.__TAURI__.dialog;
const { writeTextFile } = window.__TAURI__.fs;
import { saveJsonExport } from "./json-export.mjs";
const invoke = window.__TAURI__.invoke;
import { saveConnectionConfig } from "./settings.js";
import { createGraphSampler } from "./graph-samples.mjs";
import { createTrackerRegistry } from "./connection-lifecycle.mjs";
import { dtcSession } from "./dtc-session.mjs";
import { createCustomPids } from "./custom-pid.mjs";

const connectButton = document.getElementById("btn-connect");
const disconnectButton = document.getElementById("btn-disconnect");
const dtcList = document.getElementById("dtc-list");
const obdGrid = document.getElementById("dashboard-cards");
const terminalOutput = document.getElementById("terminal-output");

export const customPids = createCustomPids({
  session: dtcSession, emit,
  clearCard(rowId) {
    for (const card of obdGrid.querySelectorAll("[data-custom-pid]")) {
      if (card.dataset.customPid === rowId) card.remove();
    }
  },
});

export async function exportDtcs(autoSave) {
  if (!window.connected) {
    if (!autoSave) addNotification("EXPORT UNAVAILABLE", "Connect and scan for diagnostic trouble codes first.");
    return;
  }

  const rows = Array.from(dtcList.childNodes).filter((row) => row.nodeType === 1);
  const isCurrent = () => {
    const current = Array.from(dtcList.childNodes).filter((row) => row.nodeType === 1);
    return window.connected && current.length === rows.length &&
      current.every((row, index) => row === rows[index]);
  };
  if (rows.length === 0) {
    if (!autoSave) addNotification("EXPORT UNAVAILABLE", "No verified non-empty DTC list is available.");
    return;
  }

  try {
    const totalJSON = rows.map((row) => ({
      category: row.querySelector(".dtc-category").textContent.trim(),
      name: row.querySelector(".dtc-name").textContent.trim(),
      location: row.querySelector(".dtc-location").textContent.trim(),
      description: row.querySelector(".dtc-description").textContent.trim(),
    }));
    if (totalJSON.some((code) => !code.name)) throw new Error("Missing trouble code");
    await saveJsonExport({
      data: totalJSON,
      defaultPath: "dtc_log.json",
      save,
      writeTextFile,
      automatic: autoSave,
      appDataBaseDir: window.__TAURI__.path.BaseDirectory.AppData,
      isCurrent,
    });
  } catch {
    addNotification("EXPORT FAILED", "Could not save diagnostic trouble codes.");
  }
}

let connectionAttempt = 0;
// UI acknowledgement deadline only: it never implies that the transport closed.
const DISCONNECT_CONFIRMATION_TIMEOUT_MS = 30_000;
let pendingDisconnect = null;

export async function connectElm(baudRate, serialPort, protocol) {
  if (window.connected) {
    return;
  }

  const attempt = ++connectionAttempt;
  connectButton.disabled = true;
  try {
    await emit("connect-elm", {
      serialPort: serialPort,
      baudRate: parseInt(baudRate),
      protocol: parseInt(protocol),
    });
  } catch (error) {
    // Dispatch failure is not a backend connection result. Never let an old
    // rejection overwrite a newer attempt or an established connection.
    if (attempt === connectionAttempt && !window.connected) {
      connectButton.disabled = false;
      addNotification("CONNECTION REQUEST FAILED", "Could not send the connection request.");
    }
    console.error("Connection request dispatch failed", error);
  }
}

export async function disconnectElm() {
  if (!window.connected || disconnectButton.disabled) return;

  const sessionId = dtcSession.activeSessionId();
  if (sessionId === null) return;
  cancelDisconnectConfirmation();
  const attempt = connectionAttempt;
  const request = { timer: null };
  pendingDisconnect = request;
  const isCurrent = () => pendingDisconnect === request &&
    attempt === connectionAttempt && window.connected &&
    dtcSession.activeSessionId() === sessionId;
  disconnectButton.disabled = true;
  request.timer = setTimeout(() => {
    const current = isCurrent();
    if (pendingDisconnect === request) cancelDisconnectConfirmation();
    if (current) {
      disconnectButton.disabled = false;
      addNotification("DISCONNECTION NOT CONFIRMED",
        "No confirmation was received. The connection status is uncertain; you may request disconnection again.");
    }
  }, DISCONNECT_CONFIRMATION_TIMEOUT_MS);
  try {
    await emit("disconnect-elm", sessionId);
    // Only the backend connection-status event can confirm disconnection.
  } catch (error) {
    const current = isCurrent();
    if (pendingDisconnect === request) cancelDisconnectConfirmation();
    if (current) {
      disconnectButton.disabled = false;
      addNotification("DISCONNECTION REQUEST FAILED", "Could not send the disconnection request.");
    }
    console.error("Disconnection request dispatch failed", error);
  }
}

// Called only for an accepted backend connection transition, never stale events.
export function cancelDisconnectConfirmation() {
  if (pendingDisconnect === null) return;
  clearTimeout(pendingDisconnect.timer);
  pendingDisconnect = null;
}

export function clearObdView() {
  obdGrid.innerHTML = "";
}

export async function addGraphDropdownOption(pid, name, unit, equation, demo = false) {
  if (!unit.trim() && !equation.trim()) {
    // likely a statement or cannot be represented as a draph (enum)
    // e,g: dtc's, fuel system status
    return;
  }

  const label = (demo ? "DEMO · " : "") + name.toUpperCase();
  const graphs = document.querySelectorAll("canvas");
  for (const graph of graphs) {
    const graphId = graph.id;
    const dropDownMenu = document.getElementById(graphId + "-menu");
    if (!dropDownMenu) continue;

    // A single PID can supply multiple chart series, such as lambda and
    // voltage. Deduplicate deliveries of the same signal, not the whole PID.
    const exists = Array.prototype.some.call(
      dropDownMenu.children,
      (option) => option.dataset.value === pid && option.textContent === label,
    );
    if (exists) continue;

    const pidOption = document.createElement("li");
    pidOption.textContent = label;
    pidOption.dataset.value = pid;
    pidOption.dataset.obdCatalog = "";

    dropDownMenu.appendChild(pidOption);

    // track click of dropdown menu
    pidOption.addEventListener("click", () => {
      // A detached option can still receive a queued click from the old catalog.
      if (pidOption.parentElement !== dropDownMenu) return;
      trackGraph(graphId, name, unit, pid);
    });
  }
}

const activeTrackers = createTrackerRegistry();
const MAX_GRAPH_POINTS = 60;
const graphSelections = new Map();

window.onGraphDisabled = (graphId) => {
  activeTrackers.stop(graphId);
  graphSelections.delete(graphId);
};

export function stopGraphTracking() {
  activeTrackers.stopAll();
  for (const graphId of graphSelections.keys()) {
    try {
      const toggle = document.getElementById(graphId + "-selected");
      if (toggle) {
        toggle.dataset.value = "0";
        toggle.textContent = "NONE SELECTED";
      }
      const graph = typeof Chart === "undefined" ? null : Chart.getChart(graphId);
      if (!graph) continue;
      graph.options.scales.y.title.text = "";
      graph.data.labels = [];
      graph.data.datasets.forEach((dataset) => {
        dataset.data = [];
      });
      graph.update();
    } catch (error) {
      // A broken chart must not prevent the remaining disconnect cleanup.
      console.error("Graph cleanup failed", error);
      globalThis.window?.disableGraph?.(graphId);
    }
  }
}

export function resumeGraphTracking(catalog) {
  if (dtcSession.isDemoSession()) return;
  for (const [graphId, { name, pid, demo }] of graphSelections) {
    if (demo) continue;
    const matches = catalog.filter(row => row.pid === pid && row.pidName === name);
    if (matches.length !== 1) continue;
    const toggle = document.getElementById(graphId + "-selected");
    if (!toggle || toggle.disabled) continue;
    toggle.dataset.value = pid;
    toggle.textContent = name.toUpperCase();
    void trackGraph(graphId, name, matches[0].unit, pid);
  }
}

export async function trackGraph(graphId, name, unit, pid) {
  if (typeof Chart === "undefined" || window.graphsAvailable === false) return;
  if (window.charts && !Object.hasOwn(window.charts, graphId)) return;
  graphSelections.set(graphId, { name, pid, demo: dtcSession.isDemoSession() });
  const ticket = activeTrackers.begin(graphId);
  const sessionId = dtcSession.activeSessionId();
  const isCurrent = () => ticket.isCurrent() && window.connected && sessionId !== null &&
    sessionId === dtcSession.activeSessionId();
  let graph;
  try {
    graph = Chart.getChart(graphId);
    if (!graph || !isCurrent()) {
      ticket.stop();
      return;
    }

    graph.data.labels = [];
    graph.data.datasets.forEach((dataset) => {
      dataset.data = [];
      dataset.spanGaps = false;
    });
    graph.options.scales.x.title.text = "TIME";
    graph.options.scales.y.title.text = unit.trim().toUpperCase();
    graph.startTime = performance.now();
    graph.update();
  } catch (error) {
    console.error("Graph selection failed", error);
    window.disableGraph(graphId);
    return;
  }

  const sampler = createGraphSampler();
  let lastElapsed = null;
  let viewGeneration = window.obdViewGeneration ?? 0;
  let pauseBoundary = false;
  const myName = name.trim().toUpperCase();

  function syncViewGeneration() {
    const current = window.obdViewGeneration ?? 0;
    if (viewGeneration !== current) {
      // A pause and resume may both occur between chart ticks. Retire the
      // pending value before accepting any sample for the new display state.
      sampler.take();
      viewGeneration = current;
      pauseBoundary = true;
    }
  }

  const listener = (event) => {
    const payload = event?.payload;
    syncViewGeneration();
    if (!isCurrent() || window.obdViewPaused || !dtcSession.acceptsMeasurement(payload) ||
        payload.viewGeneration !== viewGeneration || typeof payload.name !== "string") return;
    if (payload.name.trim().toUpperCase() === myName) {
      sampler.push(payload);
    }
  };

  let unlisten;
  try {
    unlisten = await listen("update-graphs", listener);
  } catch (error) {
    console.error("Graph listener registration failed", error);
    if (isCurrent()) window.disableGraph(graphId);
    return;
  }
  if (!isCurrent()) ticket.stop();
  if (!ticket.attach(unlisten)) return;

  function appendPoint(label, value) {
    if (graph.data.labels.length >= MAX_GRAPH_POINTS) {
      graph.data.labels.shift();
      graph.data.datasets[0].data.shift();
    }
    graph.data.labels.push(label);
    graph.data.datasets[0].data.push(value);
  }

  function drawSample() {
    const elapsedMs = performance.now() - graph.startTime;
    const minutes = Math.floor(elapsedMs / 60000);
    const seconds = Math.floor((elapsedMs % 60000) / 1000);
    const elapsed = `${minutes}:${seconds.toString().padStart(2, "0")}`;

    if (lastElapsed === elapsed) return;
    lastElapsed = elapsed;

    const sample = sampler.take();
    // Ratio cards have no suffix. Keep the explicit quantity on a ratio
    // axis without inventing units for other dimensionless measurements.
    const axisUnit = sample?.unit === "" && unit.trim().toUpperCase() === "RATIO"
      ? "RATIO"
      : sample?.unit;
    if (sample && graph.options.scales.y.title.text.toUpperCase() !== axisUnit) {
      // Never mix measurements expressed in different units on one axis.
      graph.data.labels = [];
      graph.data.datasets.forEach((dataset) => {
        dataset.data = [];
      });
      graph.options.scales.y.title.text = axisUnit;
    }

    // If a fresh sample arrives before the first resumed tick, still mark
    // the unobserved interval rather than interpolating across the pause.
    const values = graph.data.datasets[0].data;
    if (pauseBoundary && sample && values.length && values.at(-1) !== null) {
      appendPoint("PAUSE", null);
    }
    pauseBoundary = false;
    appendPoint(elapsed, sample ? sample.value : null);

    graph.update();
  }

  const intervalId = setInterval(() => {
    if (!isCurrent()) {
      ticket.stop();
      return;
    }
    syncViewGeneration();
    // Do not advance the bounded history or redraw while the display is frozen.
    if (window.obdViewPaused) return;
    try {
      if (!graph.config?.options) {
        window.disableGraph(graphId);
        return;
      }
      drawSample();
    } catch (error) {
      console.error("Graph update failed", error);
      window.disableGraph(graphId);
    }
  }, 1000);

  ticket.attach(() => clearInterval(intervalId));
}

export function appendTerminalOutput(msg) {
  const now = new Date();
  const timeStr =
    now.toLocaleTimeString("en-US", { hour12: false }) +
    ":" +
    now.getMilliseconds().toString().padStart(3, "0");
  terminalOutput.innerText += `${timeStr} ${msg}\n`;
  terminalOutput.scrollTop = terminalOutput.scrollHeight;
}

export function removeNotification(el) {
  el.style.transition = "opacity 0.2s";
  el.style.opacity = "0";
  setTimeout(() => el.remove(), 200);
}

export function addNotification(title, desc) {
  console.log("created notification", title, desc);
  if (window.hideNotifications) return; 

  const container = document.getElementById("notification-container");

  const notification = document.createElement("div");
  notification.className = "notification";
  notification.innerHTML = `
    <div class="notification-hint">NOTIFICATION</div>
    <button class="notification-close">
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"
        stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
        <path d="M18 6 6 18" />
        <path d="m6 6 12 12" />
      </svg>
    </button>
    <div class="notification-title"></div>
    <div class="notification-desc"></div>
    <div class="notification-progress"></div>
  `;

  // Adapter and backend messages are data, never executable markup.
  notification.querySelector(".notification-title").textContent = title ?? "";
  notification.querySelector(".notification-desc").textContent = desc ?? "";

  notification
    .querySelector(".notification-close")
    .addEventListener("click", function () {
      removeNotification(notification);
    });

  container.appendChild(notification);

  // if there are more than 3 notifications present
  // remove the bottom one
  if (container.children.length > 3) {
    removeNotification(container.children[0]);
  }

  setTimeout(() => removeNotification(notification), 6000);
}

export function listenExpandPID(pidGroup) {
  const row = pidGroup.querySelector(".info-row");
  const details = pidGroup.querySelector(".pid-details");
  const toggle = row.querySelector("button[aria-expanded]");
  row.addEventListener("click", event => {
    if (event.target.closest("input")) return;
    // A list can be filtered or replaced before any CSS transition completes.
    // Always settle visibility and accessibility state in the same event.
    const expanded = row.classList.toggle("expanded");
    toggle.setAttribute("aria-expanded", String(expanded));
    details.hidden = !expanded;
  });
}

export function btnHoldToActivate(
  button,
  fillElement,
  onActivate,
  options = {},
) {
  const { holdTime = 1000, fillTransition = "width 0.3s" } = options;

  let interval;
  let progress = 0;
  let isActive = false;

  function resetButtonFill() {
    clearInterval(interval);
    fillElement.style.transition = fillTransition;
    fillElement.style.width = "0%";
    progress = 0;
    isActive = false;
  }

  const busy = () => button.disabled || button.getAttribute("aria-disabled") === "true";
  // Native keyboard and assistive activation have no mouse hold to complete.
  button.addEventListener("click", event => {
    if (event.detail === 0 && !isActive && !busy()) onActivate();
  });
  button.addEventListener("mousedown", event => {
    if (event.button !== 0 || isActive || busy()) return;
    const sessionId = dtcSession.activeSessionId();
    const generation = dtcSession.sourceGeneration();
    progress = 0;
    isActive = true;
    fillElement.style.transition = "none";
    fillElement.style.width = "0%";
    const step = 100 / (holdTime / 10);

    interval = setInterval(() => {
      if (!isActive || !button.isConnected || busy() ||
          sessionId !== dtcSession.activeSessionId() || generation !== dtcSession.sourceGeneration()) {
        resetButtonFill();
        return;
      }
      progress += step;
      fillElement.style.width = Math.min(progress, 100) + "%";
      if (progress >= 100) {
        clearInterval(interval);
        resetButtonFill();
        onActivate();
      }
    }, 10);
  });

  button.addEventListener("blur", resetButtonFill);
  button.addEventListener("pointercancel", resetButtonFill);
  button.addEventListener("mouseup", resetButtonFill);
  button.addEventListener("mouseleave", resetButtonFill);
}

export function addCustomPIDRow() {
  const pidGroup = document.createElement("div");
  const pidList = document.getElementById("pid-list");

  pidGroup.className = "pid-group";
  pidGroup.innerHTML = `
      <div class="pid-container">
        <div class="info-row">
          <button type="button" class="arrow-icon" aria-label="Custom PID details" aria-expanded="false"><img src="/assets/icons/arrow-icon.png" alt=""></button>
          <input class="name" type="text" aria-label="Custom PID name" placeholder="ENTER PID NAME" maxlength="55">
        </div>
        <div class="pid-details" hidden>
          <div class="pid-data-columns">
            <div class="pid-column">
              <div class="pid-label">MODE</div>
              <input class="pid-value" type="text" aria-label="Mode" placeholder="??" maxlength="2">
            </div>
            <div class="pid-column">
              <div class="pid-label">PID</div>
              <input class="pid-value" type="text" aria-label="PID" placeholder="??" maxlength="4">
            </div>
            <div class="pid-column">
              <div class="pid-label">COMMAND</div>
              <div class="pid-value"></div>
            </div>
            <div class="pid-column">
              <div class="pid-label">EQUATION</div>
              <input class="pid-value" type="text" aria-label="Equation" placeholder="??" maxlength="128">
            </div>
            <div class="pid-column">
              <div class="pid-label">UNIT</div>
              <input class="pid-value" type="text" aria-label="Unit" placeholder="??" maxlength="32">
            </div>
          </div>
          <div class="custom-pid-status" role="status" aria-live="polite"></div>
          <div class="button-row">
            <button type="button" class="pid-button remove-pid">
              <span style="z-index: 5">REMOVE</span>
              <span class="btn-hold-fill" aria-hidden="true" style="transition: width 0.3s; width: 0%;"></span>
            </button>
            <button type="button" class="pid-button track-pid">
              <span style="z-index: 5">TRACK</span>
              <span class="btn-hold-fill" aria-hidden="true" style="transition: width 0.3s; width: 0%;"></span>
            </button>
          </div>
        </div>
      </div>
      `;

  const nameInput = pidGroup.querySelector(".info-row .name");
  const modeInput = pidGroup.querySelector(
    ".pid-column:nth-child(1) .pid-value",
  );
  const pidInput = pidGroup.querySelector(
    ".pid-column:nth-child(2) .pid-value",
  );
  const commandDiv = pidGroup.querySelector(
    ".pid-column:nth-child(3) .pid-value",
  );
  const equationInput = pidGroup.querySelector(
    ".pid-column:nth-child(4) .pid-value",
  );
  const unitInput = pidGroup.querySelector(
    ".pid-column:nth-child(5) .pid-value",
  );

  function updateCommand() {
    const mode = modeInput.value.trim().replace(/^\$/, "");
    const pid = pidInput.value.trim().toUpperCase();
    const allowed = (mode === "01" && /^[0-9A-F]{2}$/.test(pid)) ||
      (mode === "22" && /^[0-9A-F]{4}$/.test(pid));
    const command = allowed ? mode + pid : "";
    commandDiv.textContent = command;
    return command;
  }

  const trackBtn = pidGroup.querySelector(".track-pid");
  const removeBtn = pidGroup.querySelector(".remove-pid");
  const status = pidGroup.querySelector(".custom-pid-status");
  const editor = customPids.editor(({ message, name, waiting, locked, removed }) => {
    if (removed) {
      const restoreFocus = pidGroup.contains(document.activeElement);
      pidGroup.remove();
      if (restoreFocus) document.getElementById("pid-add").focus();
      return;
    }
    status.textContent = message;
    if (name) nameInput.value = name;
    nameInput.readOnly = !!locked || !!waiting;
    for (const field of [modeInput, pidInput, equationInput, unitInput]) field.readOnly = !!waiting;
    for (const button of [trackBtn, removeBtn]) button.setAttribute("aria-disabled", String(!!waiting));
  });

  function trackCustomPID() {
    const command = updateCommand();
    const equation = equationInput.value.trim().toUpperCase();
    const unit = unitInput.value.trim();
    const name = nameInput.value.trim();
    if (!command || !/[A-E]/.test(equation) || !unit || !name) {
      addNotification("CUSTOM PID", "Enter a name, unit, formula and a Mode 01 PID or Mode 22 identifier.");
      return;
    }
    return editor.track({
      mode: "$" + command.slice(0, 2), pid: command.slice(2),
      command, equation, unit, name,
    });
  }

  function commitMode() {
    const mode = modeInput.value.trim();
    if (!mode.startsWith("$") && mode.length > 0) {
      modeInput.value = "$" + mode;
    }
    updateCommand();
  }

  modeInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") commitMode();
  });
  modeInput.addEventListener("blur", commitMode);

  modeInput.addEventListener("click", (e) => {
    const mode = modeInput.value.trim();
    if (mode.startsWith("$")) {
      modeInput.value = mode.slice(1);
    }
  });

  pidInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      updateCommand();
    }
  });

  pidInput.addEventListener("blur", () => {
    updateCommand();
  });

  btnHoldToActivate(removeBtn, removeBtn.querySelector(".btn-hold-fill"), editor.remove, { holdTime: 500 });
  btnHoldToActivate(trackBtn, trackBtn.querySelector(".btn-hold-fill"), trackCustomPID, { holdTime: 200 });

  pidList.appendChild(pidGroup);
  pidList.scrollTop = pidList.scrollHeight;
  listenExpandPID(pidGroup);
  nameInput.focus();
}
