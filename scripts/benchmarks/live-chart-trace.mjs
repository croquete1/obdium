const TRACE_HEADER = "sequence,elapsed_ms,source,status,value,unit";
export const MAX_LIVE_CHART_POINTS = 60;

function parseLines(text, label) {
  if (typeof text !== "string") throw new TypeError(`${label} must be text`);
  const lines = text.trim().split(/\r?\n/);
  if (lines.shift() !== TRACE_HEADER) throw new Error(`Unexpected ${label} header`);
  return lines;
}

export function parseLiveChartTrace(text) {
  const lines = parseLines(text, "shared live chart trace");
  let previousElapsedMs = -1;
  const trace = lines.map((line, index) => {
    const fields = line.split(",");
    if (fields.length !== 6 || fields[0] !== String(index + 1) || fields[2] !== "7E8") {
      throw new Error(`Invalid shared live chart trace row ${index + 1}`);
    }
    const [sequence, elapsed, source, status, value, unit] = fields;
    const elapsedMs = Number(elapsed);
    if (
      !/^(0|[1-9]\d*)$/.test(elapsed)
      || !Number.isSafeInteger(elapsedMs)
      || elapsedMs !== (index + 1) * 1000
      || elapsedMs <= previousElapsedMs
    ) {
      throw new Error(`Invalid shared live chart timestamp at row ${index + 1}`);
    }
    previousElapsedMs = elapsedMs;
    if (
      status === "observed"
      && unit === "RPM"
      && /^(0|[1-9]\d*)(\.\d+)?$/.test(value)
      && Number.isFinite(Number(value))
      && Number(value) >= 0
    ) {
      return { sequence: Number(sequence), elapsedMs, source, value: Number(value), unit };
    }
    if (status === "no-data" && value === "" && unit === "NO DATA") {
      return { sequence: Number(sequence), elapsedMs, source, value: null, unit };
    }
    throw new Error(`Invalid shared live chart outcome at row ${index + 1}`);
  });

  if (
    trace.length !== 9
    || trace.filter((sample) => sample.value !== null).length !== 7
    || trace.filter((sample) => sample.value === null).length !== 2
  ) {
    throw new Error("Unexpected shared live chart workload");
  }
  return trace;
}

export function parseLiveChartCapacityTrace(text) {
  const lines = parseLines(text, "shared chart capacity trace");
  const trace = lines.map((line, index) => {
    const fields = line.split(",");
    if (
      fields.length !== 6
      || fields[0] !== String(index + 1)
      || fields[2] !== "7E8"
      || fields[3] !== "observed"
      || fields[5] !== "RPM"
    ) {
      throw new Error(`Invalid shared chart capacity trace row ${index + 1}`);
    }
    const elapsedMs = Number(fields[1]);
    const value = Number(fields[4]);
    if (
      !/^(0|[1-9]\d*)$/.test(fields[1])
      || !Number.isSafeInteger(elapsedMs)
      || elapsedMs !== index * 1000
      || !/^(0|[1-9]\d*)$/.test(fields[4])
      || !Number.isFinite(value)
    ) {
      throw new Error(`Invalid shared chart capacity value at row ${index + 1}`);
    }
    return { sequence: index + 1, elapsedMs, source: fields[2], value, unit: fields[5] };
  });
  if (trace.length !== MAX_LIVE_CHART_POINTS + 1 || trace[0].value !== 0) {
    throw new Error("Unexpected shared chart capacity workload");
  }
  return trace;
}
