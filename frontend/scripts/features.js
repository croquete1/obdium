const { emit, listen } = window.__TAURI__.event;
const { save } = window.__TAURI__.dialog;
const { writeTextFile } = window.__TAURI__.fs;
import { saveJsonExport } from "./json-export.mjs";
const invoke = window.__TAURI__.invoke;
import { saveConnectionConfig } from "./settings.js";
import { createGraphSampler } from "./graph-samples.mjs";
import { createTrackerRegistry } from "./connection-lifecycle.mjs";
import { dtcSession } from "./dtc-session.mjs";

const connectButton = document.getElementById("btn-connect");
const disconnectButton = document.getElementById("btn-disconnect");
const dtcList = document.getElementById("dtc-list");
const obdGrid = document.getElementById("dashboard-cards");
const terminalOutput = document.getElementById("terminal-output");

export async function exportDtcs(autoSave) {
  if (!window.connected) {
    if (!autoSave) addNotification("EXPORT UNAVAILABLE", "Connect and scan for diagnostic trouble codes first.");
    return;
  }

  const rows = [];
  const children = dtcList.childNodes;
  for (let i = 0, count = children.length; i < count; i++) {
    const child = children[i];
    if (child.nodeType === 1) rows.push(child);
  }
  const isCurrent = () => {
    if (!window.connected) return false;
    const nodes = dtcList.childNodes;
    let index = 0;
    for (let i = 0, count = nodes.length; i < count; i++) {
      const node = nodes[i];
      if (node.nodeType !== 1) continue;
      if (node !== rows[index]) return false;
      index++;
    }
    return index === rows.length;
  };
  if (rows.length === 0) {
    if (!autoSave) addNotification("EXPORT UNAVAILABLE", "No verified non-empty DTC list is available.");
    return;
  }

  try {
    const totalJSON = rows.map((row) => {
      const name = row.querySelector("#dtc-name").textContent.trim();
      if (!name) throw new Error("Missing trouble code");
      return {
        category: row.querySelector("#dtc-category").textContent.trim(),
        name,
        location: row.querySelector("#dtc-location").textContent.trim(),
        description: row.querySelector("#dtc-description").textContent.trim(),
      };
    });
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

export async function addGraphDropdownOption(pid, name, unit, equation) {
  if (!unit.trim() && !equation.trim()) {
    // likely a statement or cannot be represented as a draph (enum)
    // e,g: dtc's, fuel system status
    return;
  }

  const label = name.toUpperCase();
  const graphs = document.querySelectorAll("canvas");
  for (const graph of graphs) {
    const graphId = graph.id;
    const dropDownMenu = document.getElementById(graphId + "-menu");

    // A single PID can supply multiple chart series, such as lambda and
    // voltage. Deduplicate deliveries of the same signal, not the whole PID.
    const options = dropDownMenu.children;
    let exists = false;
    for (let i = 0, count = options.length; i < count; i++) {
      const option = options[i];
      if (option.dataset.value === pid && option.textContent === label) {
        exists = true;
        break;
      }
    }
    if (exists) continue;

    const pidOption = document.createElement("li");
    pidOption.textContent = label;
    pidOption.dataset.value = pid;

    dropDownMenu.appendChild(pidOption);

    // track click of dropdown menu
    pidOption.addEventListener("click", () => {
      // switch graph metrics
      trackGraph(graphId, name, unit);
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
  if (typeof Chart === "undefined") return;
  for (const graphId of graphSelections.keys()) {
    try {
      const graph = Chart.getChart(graphId);
      if (!graph) continue;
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

export function resumeGraphTracking() {
  for (const [graphId, { name, unit }] of graphSelections) {
    void trackGraph(graphId, name, unit);
  }
}

export async function trackGraph(graphId, name, unit) {
  if (typeof Chart === "undefined" || window.graphsAvailable === false) return;
  if (window.charts && !Object.hasOwn(window.charts, graphId)) return;
  graphSelections.set(graphId, { name, unit });
  const ticket = activeTrackers.begin(graphId);
  const sessionId = dtcSession.activeSessionId();
  const isCurrent = () => ticket.isCurrent() && window.connected && sessionId !== null &&
    sessionId === dtcSession.activeSessionId();
  let graph;
  let selectedUnit;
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
    selectedUnit = unit.trim().toUpperCase();
    graph.options.scales.y.title.text = selectedUnit;
    graph.startTime = performance.now();
    graph.update();
  } catch (error) {
    console.error("Graph selection failed", error);
    window.disableGraph(graphId);
    return;
  }

  const sampler = createGraphSampler();
  let lastElapsed = null;
  const myName = name.trim().toUpperCase();

  const listener = (event) => {
    const payload = event?.payload;
    if (!isCurrent() || payload?.sessionId !== sessionId || typeof payload.name !== "string") return;
    if (payload.name === myName || payload.name.trim().toUpperCase() === myName) {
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

  function drawSample() {
    const elapsedMs = performance.now() - graph.startTime;
    const elapsedSecond = Math.floor(elapsedMs / 1000);
    if (lastElapsed === elapsedSecond) return;
    lastElapsed = elapsedSecond;
    const minutes = Math.floor(elapsedMs / 60000);
    const seconds = Math.floor((elapsedMs % 60000) / 1000);
    const elapsed = `${minutes}:${seconds.toString().padStart(2, "0")}`;

    if (graph.data.labels.length >= MAX_GRAPH_POINTS) {
      graph.data.labels.shift();
      graph.data.datasets[0].data.shift();
    }

    const sample = sampler.take();
    // Ratio cards have no suffix. Keep the explicit quantity on a ratio
    // axis without inventing units for other dimensionless measurements.
    const axisUnit = sample?.unit === "" && selectedUnit === "RATIO"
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

    graph.data.datasets[0].data.push(sample ? sample.value : null);
    graph.data.labels.push(elapsed);

    graph.update();
  }

  const intervalId = setInterval(() => {
    if (!isCurrent()) {
      ticket.stop();
      return;
    }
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

// Reuse only the displayed second. Preserve local time changes and milliseconds.
let terminalSecond;
let terminalOffset;
let terminalClock;
let terminalFormatter;
function terminalTimestamp(now) {
  const second = Math.floor(now.getTime() / 1000);
  const offset = now.getTimezoneOffset();
  if (second !== terminalSecond || offset !== terminalOffset) {
    if (!terminalFormatter) {
      terminalFormatter = new Intl.DateTimeFormat("en-US", {
        timeZone: "UTC", hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit",
      });
    }
    // Apply the current local offset even after switching zones with identical offsets.
    terminalClock = terminalFormatter.format(now.getTime() - offset * 60000);
    terminalSecond = second;
    terminalOffset = offset;
  }
  return terminalClock + ":" + now.getMilliseconds().toString().padStart(3, "0");
}

export function appendTerminalOutput(msg) {
  const timeStr = terminalTimestamp(new Date());
  // Append plain text only, preserving line breaks even when the screen is hidden.
  const text = `${timeStr} ${msg}`;
  if (/[\r\n]/.test(text)) {
    const fragment = document.createDocumentFragment();
    for (const line of text.split(/\r\n?|\n/)) {
      fragment.append(line, document.createElement("br"));
    }
    terminalOutput.append(fragment);
  } else {
    terminalOutput.append(text, document.createElement("br"));
  }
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
  // Keep one completion listener per panel, including interrupted transitions.
  const row = pidGroup.querySelector(".info-row");
  const details = pidGroup.querySelector(".pid-details");

  details.addEventListener("transitionend", (event) => {
    if (event.target !== details || event.propertyName !== "height") return;
    if (row.classList.contains("expanded")) details.style.height = "auto";
    else details.style.display = "none";
  });

  row.addEventListener("click", () => {
    const expanded = row.classList.contains("expanded");
    const toggle = row.querySelector("button[aria-expanded]");
    if (toggle) toggle.setAttribute("aria-expanded", String(!expanded));

    if (expanded) {
      details.style.height = details.scrollHeight + "px";
      requestAnimationFrame(() => {
        details.style.height = "0px";
      });
      row.classList.remove("expanded");
    } else {
      details.style.display = "block";
      const height = details.scrollHeight + "px";
      details.style.height = "0px";
      requestAnimationFrame(() => {
        details.style.height = height;
      });
      row.classList.add("expanded");
    }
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

  button.addEventListener("mousedown", () => {
    if (isActive) return;
    progress = 0;
    isActive = true;
    fillElement.style.transition = "none";
    fillElement.style.width = "0%";
    const step = 100 / (holdTime / 10);

    interval = setInterval(() => {
      if (!isActive) return;
      progress += step;
      fillElement.style.width = Math.min(progress, 100) + "%";
      if (progress >= 100) {
        resetButtonFill();
        onActivate();
      }
    }, 10);
  });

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
          <button class="arrow-icon"><img src="/assets/icons/arrow-icon.png"></button>
          <input class="name" type="text" placeholder="ENTER PID NAME" maxlength="55"></input>
        </div>
        <div class="pid-details" style="display: none; height: 0;">
          <div class="pid-data-columns">
            <div class="pid-column">
              <div class="pid-label">MODE</div>
              <input class="pid-value" type="text" placeholder="??" maxlength="2"></input>
            </div>
            <div class="pid-column">
              <div class="pid-label">PID</div>
              <input class="pid-value" type="text" placeholder="??" maxlength="4"></input>
            </div>
            <div class="pid-column">
              <div class="pid-label">COMMAND</div>
              <div class="pid-value"></div>
            </div>
            <div class="pid-column">
              <div class="pid-label">EQUATION</div>
              <input class="pid-value" type="text" placeholder="??" maxlength="128"></input>
            </div>
            <div class="pid-column">
              <div class="pid-label">UNIT</div>
              <input class="pid-value" type="text" placeholder="??" maxlength="32"></input>
            </div>
          </div>
          <div class="button-row">
            <div class="pid-button" id="remove-pid">
              <span style="z-index: 5">REMOVE</span>
              <div class="btn-hold-fill" id="remove-pid-fill" style="transition: width 0.3s; width: 0%;"></div>
            </div>
            <div class="pid-button" id="track-pid">
              <span style="z-index: 5">TRACK</span>
              <div class="btn-hold-fill" id="track-pid-fill" style="transition: width 0.3s; width: 0%;"></div>
            </div>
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

  let trackedName;
  let dispatching = false;
  async function trackCustomPID() {
    if (dispatching) return;
    const command = updateCommand();
    const equation = equationInput.value.trim().toUpperCase();
    const unit = unitInput.value.trim();
    const name = trackedName ?? nameInput.value.trim();
    if (!command || !/[A-E]/.test(equation) || !unit || !name) {
      addNotification("CUSTOM PID", "Enter a name, unit, formula and a Mode 01 PID or Mode 22 identifier.");
      return;
    }
    dispatching = true;
    try {
      await emit("track-custom-pid", {
        mode: "$" + command.slice(0, 2), pid: command.slice(2),
        command, equation, unit, name,
      });
      trackedName = name;
      nameInput.value = name;
      nameInput.readOnly = true;
    } catch {
      addNotification("CUSTOM PID", "Could not request parameter tracking.");
    } finally {
      dispatching = false;
    }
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

  const removeBtn = pidGroup.querySelector("#remove-pid");
  const fill = pidGroup.querySelector("#remove-pid-fill");
  btnHoldToActivate(
    removeBtn,
    fill,
    async () => {
      if (dispatching) return;
      dispatching = true;
      try {
        if (trackedName) await emit("remove-custom-pid", trackedName);
        pidGroup.remove();
      } catch {
        addNotification("CUSTOM PID", "Could not request removal. Try again.");
      } finally {
        dispatching = false;
      }
    },
    { holdTime: 500 },
  );

  const trackBtn = pidGroup.querySelector("#track-pid");
  const trackFill = pidGroup.querySelector("#track-pid-fill");

  btnHoldToActivate(
    trackBtn,
    trackFill,
    trackCustomPID,
    { holdTime: 200 },
  );

  pidList.appendChild(pidGroup);
  pidList.scrollTop = pidList.scrollHeight;
  listenExpandPID(pidGroup);
}
