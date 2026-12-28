import { addNotification, clearNotifications, connectElm } from "./features.js";
import { dtcSession } from "./dtc-session.mjs";
import { createSessionModes } from "./session-modes.mjs";
const { emit } = window.__TAURI__.event;
export const sessionModes = createSessionModes({
  session: dtcSession, document, emit,
  onSuspend: () => window.dispatchEvent(new Event("measurement-source-changing")),
  onResume: () => window.dispatchEvent(new Event("measurement-source-ready")),
});

// First choice is the Rust UnitPreferences default for each quantity.
const unitChoices = {
  speed: ["KilometersPerHour", "MilesPerHour"],
  distance: ["Kilometers", "Meters", "Miles", "Feet"],
  temperature: ["Celsius", "Fahrenheit"],
  torque: ["NewtonMeters", "FootPounds"],
  pressure: ["KiloPascal", "Pascal", "PSI"],
  flowRate: ["LitresPerHour", "GallonsPerHour"],
};

function readUnits(saved) {
  const units = {};
  for (const [key, choices] of Object.entries(unitChoices)) {
    const value = saved?.[key];
    // Older menus stored "Kilopascal", which also falls back to KiloPascal.
    units[key] = choices.includes(value) ? value : choices[0];
  }
  return units;
}

const supportedBaudRates = new Set([38400, 9600, 115200, 57600, 230400, 4800]);

function canAutoConnect(config) {
  const { serialPort, baudRate } = config ?? {};
  if (typeof serialPort !== "string" || !serialPort.trim() || serialPort.trim() === "0") {
    return false;
  }
  if (/[\x00-\x1f\x7f]/.test(serialPort)) return false;
  // Accept both legacy decimal strings and the numeric connection event.
  const decimal = typeof baudRate === "string" && /^[0-9]{1,10}$/.test(baudRate);
  if (typeof baudRate !== "number" && !decimal) return false;
  const rate = Number(baudRate);
  if (serialPort === "DEMO MODE") return rate === 0;
  return supportedBaudRates.has(rate);
}

function readSettings({ startup = false } = {}) {
  let saved;
  try {
    saved = JSON.parse(localStorage.getItem("userSettings"));
  } catch (error) {
    if (!(error instanceof SyntaxError)) {
      if (!startup) throw error;
      saved = { showPartialVin: true };
      document.getElementById("notification-settings-status").textContent =
        "Could not read saved preferences. Automatic connection is disabled.";
    }
    // Do not write during startup; defaults keep auto-connect disabled.
  }
  const settings = saved && typeof saved === "object" && !Array.isArray(saved)
    ? saved : {};
  return {
    ...settings,
    autoConnect: settings.autoConnect === true,
    saveDtcs: settings.saveDtcs === true,
    autoCheckCodes: settings.autoCheckCodes === true,
    showPartialVin: settings.showPartialVin === true,
    deleteLogsOnExit: settings.deleteLogsOnExit === true,
    hideNotifications: settings.hideNotifications === true,
    unitPreferences: readUnits(settings.unitPreferences),
  };
}

function applyVinPrivacy(hidden) {
  window.hideVin = hidden;
  window.dispatchEvent(new Event("vin-privacy-changed"));
}

function importSettings(settings) {
  if (settings.autoConnect && !window.connected && canAutoConnect(settings.connectionConfig)) {
    const { baudRate, serialPort } = settings.connectionConfig;
    connectElm(baudRate, serialPort, 0);
  }

  applyVinPrivacy(settings.showPartialVin);
  window.deleteLogsOnExit = settings.deleteLogsOnExit;
  window.autoCheckCodes = settings.autoCheckCodes;
  window.autoSaveCodes = settings.saveDtcs;
  window.unitPreferences = settings.unitPreferences;

  // show buttons depending on which are toggled
  document.getElementById("save-dtcs").checked = settings.saveDtcs;
  document.getElementById("auto-check-codes").checked = settings.autoCheckCodes;
  document.getElementById("auto-connect").checked = settings.autoConnect;
  document.getElementById("hide-vin").checked = settings.showPartialVin;
  document.getElementById("del-logs").checked = settings.deleteLogsOnExit;

  for (const select of document.querySelectorAll("select[data-unit]")) {
    select.value = settings.unitPreferences[select.dataset.unit];
    select.disabled = false;
    select.addEventListener("change", () => saveUnitPreference(select.dataset.unit, select.value));
  }
  if (window.connected) void syncUnitPreferences();
}

function applyNotificationPreference(hidden) {
  window.hideNotifications = hidden;
  if (hidden) clearNotifications();
}

function saveNotificationPreference(toggle) {
  const status = document.getElementById("notification-settings-status");
  try {
    const settings = readSettings();
    settings.hideNotifications = toggle.checked;
    localStorage.setItem("userSettings", JSON.stringify(settings));
  } catch {
    toggle.checked = window.hideNotifications;
    status.textContent = "Could not save this preference. The previous choice is unchanged.";
    return;
  }
  status.textContent = "";
  applyNotificationPreference(toggle.checked);
}

export function saveConnectionConfig() {
  const settings = readSettings();

  if (window.connectionConfig) {
    settings.connectionConfig = window.connectionConfig;
    localStorage.setItem("userSettings", JSON.stringify(settings));
  }
}

const UNIT_CONFIRMATION_MS = 10000;
let unitTimer = null;

function clearUnitWait(message = "") {
  if (unitTimer !== null) clearTimeout(unitTimer);
  unitTimer = null;
  document.getElementById("unit-status").textContent = message;
}

export function confirmUnitPreferences(payload) {
  if (dtcSession.units.accept(payload)) clearUnitWait();
}

export async function syncUnitPreferences() {
  clearUnitWait();
  const channel = dtcSession.units;
  channel.reset();
  if (!window.unitPreferences || dtcSession.activeSessionId() === null) return;
  let request;
  const fail = () => {
    if (!request || channel.cancel(request)) {
      clearUnitWait("Saved units could not be confirmed for this connection. Check the units on each reading.");
    }
  };
  try {
    request = channel.begin();
    if (!request) return fail();
    unitTimer = setTimeout(fail, UNIT_CONFIRMATION_MS);
    await emit("set-unit-preferences", { request, preferences: { ...window.unitPreferences } });
  } catch {
    fail();
  }
}

export async function saveUnitPreference(unitType, unit) {
  if (!Object.hasOwn(unitChoices, unitType) || !unitChoices[unitType].includes(unit)) return;
  if (window.unitPreferences[unitType] === unit) return;
  try {
    const settings = readSettings();
    settings.unitPreferences[unitType] = unit;
    localStorage.setItem("userSettings", JSON.stringify(settings));
    window.unitPreferences = settings.unitPreferences;
  } catch {
    for (const select of document.querySelectorAll("select[data-unit]")) {
      select.value = window.unitPreferences[select.dataset.unit];
    }
    addNotification("UNIT PREFERENCES", "Could not save this unit. The previous choice is unchanged.");
    return;
  }
  await syncUnitPreferences();
}

function saveVinPrivacy(toggle) {
  const hidden = toggle.checked !== false;
  try {
    const settings = readSettings();
    settings.showPartialVin = hidden;
    localStorage.setItem("userSettings", JSON.stringify(settings));
  } catch {
    // A failed save must not expose the identifier or leave a misleading switch.
    toggle.checked = true;
    applyVinPrivacy(true);
    addNotification("VIN PRIVACY", "Could not save the preference. The VIN is partially hidden for this session.");
    return;
  }
  applyVinPrivacy(hidden);
}

async function settingChange(event) {
  const tId = event.target.id;
  const checked = event.target.checked;
  if (tId === "hide-vin") return saveVinPrivacy(event.target);
  if (tId === "hide-notifications") return saveNotificationPreference(event.target);
  if (tId === "record-responses" || tId === "replay-responses") {
    const requested = tId === "record-responses" ? "record" : "replay";
    return sessionModes.change(checked ? requested : "live");
  }

  const settings = readSettings();
  switch (tId) {
    case "save-dtcs":
      settings.saveDtcs = checked;
      break;
    case "auto-check-codes":
      settings.autoCheckCodes = checked;
      break;
    case "auto-connect":
      // save connection config
      settings.autoConnect = checked;
      if (window.connectionConfig) {
        settings.connectionConfig = window.connectionConfig;
      }
      break;
    case "del-logs":
      settings.deleteLogsOnExit = checked;
      break;
  }

  localStorage.setItem("userSettings", JSON.stringify(settings));
}

window.addEventListener("DOMContentLoaded", async () => {
  document.getElementById("refresh-mode").addEventListener("click", sessionModes.refresh);
  document
    .getElementById("record-responses")
    .addEventListener("change", settingChange);
  document
    .getElementById("replay-responses")
    .addEventListener("change", settingChange);
  // Apply this before the first status response, without starting an
  // automatic connection before the backend reports an existing session.
  const settings = readSettings({ startup: true });
  const toggle = document.getElementById("hide-notifications");
  toggle.checked = settings.hideNotifications;
  applyNotificationPreference(toggle.checked);
  toggle.addEventListener("change", settingChange);

  await new Promise((r) => setTimeout(r, 500));
  importSettings(settings.autoConnect ? readSettings({ startup: true }) : settings);
  document
    .getElementById("save-dtcs")
    .addEventListener("change", settingChange);
  document
    .getElementById("auto-check-codes")
    .addEventListener("change", settingChange);
  document
    .getElementById("auto-connect")
    .addEventListener("change", settingChange);
  document.getElementById("hide-vin").addEventListener("change", settingChange);
  document.getElementById("del-logs").addEventListener("change", settingChange);
});
