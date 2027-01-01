export const LEGACY_PREFERENCES_FORMAT = "obdium-legacy-preferences";
export const LEGACY_PREFERENCES_VERSION = 1;
export const MAX_LEGACY_PREFERENCES_BYTES = 65_536;

const BOOLEAN_FIELDS = [
  "saveDtcs",
  "autoCheckCodes",
  "autoConnect",
  "hideNotifications",
  "showPartialVin",
  "deleteLogsOnExit",
];

const UNIT_VALUES = {
  speed: ["KilometersPerHour", "MilesPerHour"],
  distance: ["Meters", "Kilometers", "Miles", "Feet"],
  temperature: ["Celsius", "Fahrenheit"],
  torque: ["NewtonMeters", "FootPounds"],
  pressure: ["Pascal", "KiloPascal", "Kilopascal", "PSI"],
  flowRate: ["LitresPerHour", "GallonsPerHour"],
};

const DEFAULTS = Object.freeze({
  saveDtcs: false,
  autoCheckCodes: false,
  autoConnect: false,
  hideNotifications: false,
  connectionConfig: Object.freeze({ protocol: 0, baudRate: "0", serialPort: "0" }),
  showPartialVin: false,
  deleteLogsOnExit: false,
  unitPreferences: Object.freeze({
    speed: "KilometersPerHour",
    distance: "Kilometers",
    temperature: "Celsius",
    torque: "NewtonMeters",
    pressure: "KiloPascal",
    flowRate: "LitresPerHour",
  }),
});

const encoder = new TextEncoder();
const hasOwn = (value, key) => Object.prototype.hasOwnProperty.call(value, key);

export function createDefaultLegacySettings() {
  return {
    ...DEFAULTS,
    connectionConfig: { ...DEFAULTS.connectionConfig },
    unitPreferences: { ...DEFAULTS.unitPreferences },
  };
}

function isRecord(value) {
  return value !== null && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype;
}

function readRecord(value, key, fallback) {
  if (!hasOwn(value, key)) return fallback;
  const candidate = value[key];
  if (!isRecord(candidate)) throw new TypeError(`Invalid ${key} settings`);
  return candidate;
}

function readBoolean(value, key, fallback) {
  if (!hasOwn(value, key)) return fallback;
  if (typeof value[key] !== "boolean") throw new TypeError(`Invalid ${key} setting`);
  return value[key];
}

function readUnit(value, key, fallback) {
  if (!hasOwn(value, key)) return fallback;
  if (typeof value[key] !== "string" || !UNIT_VALUES[key].includes(value[key])) {
    throw new TypeError(`Invalid ${key} unit`);
  }
  return value[key];
}

function containsControlOrUnpairedSurrogate(value) {
  return Array.from(value).some((character) => {
    const codePoint = character.codePointAt(0);
    return (
      codePoint <= 0x1f ||
      (codePoint >= 0x7f && codePoint <= 0x9f) ||
      (codePoint >= 0xd800 && codePoint <= 0xdfff)
    );
  });
}

function normalizeConnectionConfig(value) {
  const input = readRecord(value, "connectionConfig", DEFAULTS.connectionConfig);
  const protocol = hasOwn(input, "protocol") ? input.protocol : DEFAULTS.connectionConfig.protocol;
  const baudRate = hasOwn(input, "baudRate") ? input.baudRate : DEFAULTS.connectionConfig.baudRate;
  const serialPort = hasOwn(input, "serialPort") ? input.serialPort : DEFAULTS.connectionConfig.serialPort;
  if (!Number.isInteger(protocol) || protocol < 0 || protocol > 9) {
    throw new TypeError("Invalid connection protocol");
  }
  if (typeof baudRate !== "string" || baudRate.length === 0 || baudRate.length > 6 || !/^\d+$/.test(baudRate)) {
    throw new TypeError("Invalid connection baud rate");
  }
  if (
    typeof serialPort !== "string" ||
    encoder.encode(serialPort).byteLength > 256 ||
    containsControlOrUnpairedSurrogate(serialPort)
  ) {
    throw new TypeError("Invalid serial port setting");
  }
  return { protocol, baudRate, serialPort };
}

function normalizeUnitPreferences(value) {
  const input = readRecord(value, "unitPreferences", DEFAULTS.unitPreferences);
  return Object.fromEntries(
    Object.entries(DEFAULTS.unitPreferences).map(([key, fallback]) => [
      key,
      readUnit(input, key, fallback),
    ]),
  );
}

function normalizeLegacySettings(rawSettings) {
  if (rawSettings === null) return createDefaultLegacySettings();
  if (typeof rawSettings !== "string") throw new TypeError("Legacy settings must be text");
  // UTF-8 needs at least one byte per UTF-16 code unit, even for
  // replacement characters. Reject known oversize input without allocating
  // its encoded bytes; the exact UTF-8 byte limit still applies otherwise.
  if (rawSettings.length > MAX_LEGACY_PREFERENCES_BYTES ||
      encoder.encode(rawSettings).byteLength > MAX_LEGACY_PREFERENCES_BYTES) {
    throw new RangeError("Legacy settings exceed the file size limit");
  }
  let parsed;
  try {
    parsed = JSON.parse(rawSettings);
  } catch {
    throw new TypeError("Legacy settings are not valid JSON");
  }
  if (!isRecord(parsed)) throw new TypeError("Legacy settings must be an object");

  const defaults = createDefaultLegacySettings();
  const settings = Object.fromEntries(
    BOOLEAN_FIELDS.map((key) => [key, readBoolean(parsed, key, defaults[key])]),
  );
  return {
    ...settings,
    connectionConfig: normalizeConnectionConfig(parsed),
    unitPreferences: normalizeUnitPreferences(parsed),
  };
}

export function serializeLegacyPreferences(rawSettings) {
  const document = {
    format: LEGACY_PREFERENCES_FORMAT,
    version: LEGACY_PREFERENCES_VERSION,
    settings: normalizeLegacySettings(rawSettings),
  };
  const serialized = `${JSON.stringify(document, null, 2)}\n`;
  if (encoder.encode(serialized).byteLength > MAX_LEGACY_PREFERENCES_BYTES) {
    throw new RangeError("Legacy settings exceed the file size limit");
  }
  return serialized;
}
