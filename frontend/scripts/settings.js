import { addNotification, connectElm } from "./features.js";
const { emit } = window.__TAURI__.event;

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

function readSettings() {
  let saved;
  try {
    saved = JSON.parse(localStorage.getItem("userSettings"));
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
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

function importSettings() {
  const settings = readSettings();

  if (settings.autoConnect && !window.connected && canAutoConnect(settings.connectionConfig)) {
    const { baudRate, serialPort } = settings.connectionConfig;
    connectElm(baudRate, serialPort, 0);
  }

  applyVinPrivacy(settings.showPartialVin);
  window.deleteLogsOnExit = settings.deleteLogsOnExit;
  window.autoCheckCodes = settings.autoCheckCodes;
  window.autoSaveCodes = settings.saveDtcs;
  window.unitPreferences = settings.unitPreferences;
  window.hideNotifications = settings.hideNotifications;

  // show buttons depending on which are toggled
  document.getElementById("save-dtcs").checked = settings.saveDtcs;
  document.getElementById("auto-check-codes").checked = settings.autoCheckCodes;
  document.getElementById("hide-notifications").checked = settings.hideNotifications;
  document.getElementById("auto-connect").checked = settings.autoConnect;
  document.getElementById("hide-vin").checked = settings.showPartialVin;
  document.getElementById("del-logs").checked = settings.deleteLogsOnExit;

  updateUnitConversionDropdowns();
}

export function saveConnectionConfig() {
  const settings = readSettings();

  if (window.connectionConfig) {
    settings.connectionConfig = window.connectionConfig;
    localStorage.setItem("userSettings", JSON.stringify(settings));
  }
}

export async function saveUnitPreference(unitType, unit) {
  if (!Object.hasOwn(unitChoices, unitType) || !unitChoices[unitType].includes(unit)) return;
  window.unitPreferences[unitType] = unit;
  emit("set-unit-preferences", window.unitPreferences);

  // save setting
  const settings = readSettings();

  settings.unitPreferences = window.unitPreferences;
  localStorage.setItem("userSettings", JSON.stringify(settings));

  updateUnitConversionDropdowns();
}

export async function updateUnitConversionDropdowns() {
  // update unit conversion dropdowns
  for (const [unitTypeKey, unitValue] of Object.entries(
    window.unitPreferences,
  )) {
    document.querySelectorAll("#unit-preference").forEach((dropdown) => {
      if (dropdown.getAttribute("data-target") == unitTypeKey) {
        const ul =
          dropdown.nextElementSibling &&
          dropdown.nextElementSibling.classList.contains("dropdown-menu")
            ? dropdown.nextElementSibling
            : null;
        if (ul) {
          ul.querySelectorAll("li").forEach((li) => {
            if (li.getAttribute("data-value") === unitValue) {
              dropdown.textContent = li.textContent;
            }
          });
        }
      }
    });
  }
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
    // These transient modes must never write an old settings snapshot after a delay.
    case "record-responses":
      // uncheck replay requests
      document.getElementById("replay-responses").checked = false;
      await new Promise((r) => setTimeout(r, 2000));
      emit("settings-changed", { tId: "replay-responses", checked: false });
      emit("settings-changed", { tId, checked, data: window.logFilePath });
      return;
    case "replay-responses":
      // uncheck record requests
      document.getElementById("record-responses").checked = false;
      await new Promise((r) => setTimeout(r, 2000));
      emit("settings-changed", { tId: "record-responses", checked: false });
      emit("settings-changed", { tId, checked });
      return;
    case "hide-notifications":
      settings.hideNotifications = checked;
      window.hideNotifications = settings.hideNotifications;
      break;
  }

  localStorage.setItem("userSettings", JSON.stringify(settings));
}

window.addEventListener("DOMContentLoaded", async () => {
  // sleep
  await new Promise((r) => setTimeout(r, 500));

  importSettings();

  document
    .getElementById("record-responses")
    .addEventListener("change", settingChange);
  document
    .getElementById("replay-responses")
    .addEventListener("change", settingChange);
  document
    .getElementById("hide-notifications")
    .addEventListener("change", settingChange);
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
