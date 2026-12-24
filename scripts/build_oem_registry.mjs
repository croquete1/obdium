// Builds the OEM profile registry: references to OBDb definition files, never
// their content. Usage, with an authenticated GitHub CLI, Python 3 and Node 22 or later:
//   node scripts/build_oem_registry.mjs vpic.sqlite registry.json OBDB_REPO...
// VIN patterns come from NHTSA vPIC; response lengths from recorded replies.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";

const FIRST_YEAR = 2008; // CAN is mandatory for OBD in the United States.
const MAX_ITEMS = 256;
const MODEL_ELEMENT = 28;
// Makes whose VIN position 10 holds the model year in European VINs too, with
// the model code at positions 7 and 8. Sources: the manufacturer VIN guides
// filed with NHTSA (vpic.nhtsa.dot.gov/mid) and independent decoders.
const EUROPEAN_YEAR_MAKES = new Set(["VOLKSWAGEN", "AUDI", "PORSCHE"]);
const [database, output, ...listed] = process.argv.slice(2);
// Profile IDs must be unique, so each repository is used once.
const repositories = [...new Set(listed)];
if (!database || !output || !repositories.length ||
    repositories.some((name) => !/^[a-zA-Z0-9][a-zA-Z0-9._-]{0,99}$/.test(name))) {
  throw new Error("Expected database, output and OBDb repository names");
}
const vpic = new DatabaseSync(database, { readOnly: true });
const github = (path, ...options) =>
  execFileSync("gh", ["api", path, ...options], { maxBuffer: 32 * 1024 * 1024, timeout: 60000 });
const plain = (text) => text.toLowerCase().replace(/[^a-z0-9]/g, "");

const models = vpic
  .prepare(
    `select k.Name make, m.Name model, m.Id id, k.Id makeId from Make k
     join Make_Model mm on mm.MakeId = k.Id join Model m on m.Id = mm.ModelId`,
  )
  .all();
const schemas = vpic.prepare(
  `select distinct w.Wmi wmi, s.VinSchemaId schema, s.YearFrom first, s.YearTo last
   from Pattern p join Wmi_VinSchema s on s.VinSchemaId = p.VinSchemaId
   join Wmi w on w.Id = s.WmiId join Wmi_Make wm on wm.WmiId = w.Id
   where p.ElementId = ${MODEL_ELEMENT} and p.AttributeId = ? and wm.MakeId = ?`,
);
const patterns = vpic.prepare(
  `select Keys keys, AttributeId model from Pattern
   where VinSchemaId = ? and ElementId = ${MODEL_ELEMENT}`,
);

// VIN positions 4 to 8 as sets of characters; null accepts any character.
function positions(keys) {
  const tokens = keys.match(/\[[^\]]+\]|./g) ?? [];
  if (keys.includes("|") || tokens.length > 5) return null;
  const sets = tokens.map((token) => {
    if (token === "*") return null;
    const set = new Set();
    const text = token.replace(/[[\]]/g, "");
    for (let i = 0; i < text.length; i += 1) {
      const last = text[i + 1] === "-" ? text[(i += 2)] : text[i];
      const first = last === text[i] && text[i - 1] === "-" ? text[i - 2] : text[i];
      for (let code = first.charCodeAt(0); code <= last.charCodeAt(0); code += 1) {
        const character = String.fromCharCode(code);
        if (/[0-9A-HJ-NPR-Z]/.test(character)) set.add(character);
      }
    }
    return set;
  });
  while (sets.length < 5) sets.push(null);
  return sets;
}
const overlaps = (a, b) =>
  a.every((set, i) => !set || !b[i] || [...set].some((character) => b[i].has(character)));
const expand = (sets) =>
  sets.reduce(
    (all, set) => all.flatMap((text) => [...(set ?? "?")].map((character) => text + character)),
    [""],
  );

// Patterns that identify only this model, grouped by their model years.
function vinGroups(model) {
  const years = new Map();
  const european = new Map();
  for (const row of schemas.all(String(model.id), model.makeId)) {
    if (row.wmi.length !== 3 || (row.last ?? Infinity) < FIRST_YEAR) continue;
    const all = patterns.all(row.schema);
    const others = all.filter((other) => other.model !== String(model.id));
    const other = others.map(({ keys }) => positions(keys));
    if (other.includes(null)) continue;
    for (const { keys } of all.filter((own) => own.model === String(model.id))) {
      const sets = positions(keys);
      if (!sets || other.some((candidate) => overlaps(sets, candidate))) continue;
      const key = `${Math.max(row.first, FIRST_YEAR)}-${row.last ?? ""}`;
      const euKey = `${Math.max(row.first, FIRST_YEAR)}-${row.last ?? row.first}`;
      const code = sets.slice(3, 5);
      const filler = new Set(["Z"]);
      const europe = [filler, filler, filler, ...code];
      const unique = code.every(Boolean) && !other.some((candidate) => overlaps(europe, candidate));
      if (EUROPEAN_YEAR_MAKES.has(model.make.toUpperCase()) && row.wmi[0] === "W" && unique) {
        const group = european.get(euKey) ?? new Set();
        for (const text of expand([null, null, null, ...code]).map((t) => t.slice(3))) {
          if (!text.includes("?")) group.add(`${row.wmi}ZZZ${text}?????????`);
        }
        european.set(euKey, group);
      }
      const group = years.get(key) ?? new Set();
      for (const text of expand(sets)) {
        if (/[^?Z]/.test(text)) group.add(`${row.wmi}${text}?????????`);
      }
      years.set(key, group);
    }
  }
  return { years, european };
}

// Complete response length of one recorded ISO-TP reply with an 11-bit header.
function replyBytes(test) {
  const line = /response: (?:\|-?\s+)?'?([0-9A-F]+)/.exec(test)?.[1];
  // 29-bit replies start with an 8-digit identifier such as 18DAF10E.
  const frame = line?.slice(line.startsWith("18DA") ? 8 : 3);
  if (!frame) return null;
  return frame[0] === "0" ? parseInt(frame[1], 16) : parseInt(frame.slice(1, 4), 16);
}

function definition(repository) {
  const revision = JSON.parse(github(`repos/OBDb/${repository}/commits/main`)).sha;
  if (!/^[0-9a-f]{40}$/.test(revision)) throw new Error("Invalid OBDb revision");
  const archive = github(`repos/OBDb/${repository}/tarball/${revision}`);
  const reader = fileURLToPath(new URL("./read_obdb_archive.py", import.meta.url));
  const python = process.platform === "win32" ? "python" : "python3";
  const { definition: encoded, tests } = JSON.parse(
    execFileSync(python, ["-I", reader], { input: archive, maxBuffer: 96 * 1024 * 1024, timeout: 30000 }),
  );
  const file = Buffer.from(encoded, "base64");
  const lengths = new Map();
  for (const [path, contents] of Object.entries(tests)) {
    const did = /\.22([0-9A-F]{4})/.exec(path)?.[1];
    const found = lengths.get(did) ?? new Set();
    for (const test of contents.split(/^- /m).slice(1)) {
      const length = replyBytes(test);
      if (length) found.add(length);
    }
    lengths.set(did, found);
  }
  return { revision, file, lengths };
}

const profiles = [];
for (const repository of repositories) {
  const name = plain(repository);
  const model = models.find((entry) => plain(entry.make + entry.model) === name);
  const { years: groups, european } = model ? vinGroups(model) : { years: new Map(), european: new Map() };
  const { revision, file, lengths } = definition(repository);
  const ecus = new Map();
  for (const { hdr, rax, cmd, eax, pri, tst } of JSON.parse(file).commands) {
    if (!cmd["22"] || eax || pri || tst) continue;
    // Same rule as the importer: 29-bit DAxx with the default priority 18 and
    // tester F1 answers on 18DAF1 followed by the 2-digit reply address.
    let request = null;
    let response = null;
    if (hdr.length === 3 && rax?.length === 3) [request, response] = [hdr, rax];
    if (/^DA[0-9A-F]{2}$/.test(hdr) && rax?.length === 2) {
      [request, response] = [`18${hdr}F1`, `18DAF1${rax}`];
    }
    if (request) ecus.set(request, (ecus.get(request) ?? new Set()).add(response));
  }
  const addresses = [...ecus].filter(([, responses]) => responses.size === 1);
  const exact = [...lengths].filter(([, found]) => found.size === 1 && [...found][0] >= 4);
  const vins = [...groups]
    .filter(([, found]) => found.size > 0 && found.size <= MAX_ITEMS)
    .map(([years, found]) => {
      const [from, to] = years.split("-").map(Number);
      return { patterns: [...found].sort(), model_years: to ? { from, to } : { from } };
    })
    .concat(
      [...european]
        .filter(([years, found]) => found.size > 0 && found.size <= MAX_ITEMS)
        .map(([years, found]) => {
          const [from, to] = years.split("-").map(Number);
          return { patterns: [...found].sort(), model_years: { from, to }, year_from_vin: true };
        })
        .filter(({ model_years: { from, to } }) => to - from < 30),
    );
  if (addresses.length > 0 && vins.length > 0) {
    profiles.push({
      id: repository,
      source: `https://github.com/OBDb/${repository}/blob/${revision}/signalsets/v3/default.json`,
      revision,
      license: "CC-BY-SA-4.0",
      sha256: createHash("sha256").update(file).digest("hex"),
      vins,
      response_bytes: Object.fromEntries(exact.map(([did, found]) => [did, [...found][0]]).sort()),
      ecus: addresses.map(([request, [response]]) => ({
        request,
        response: [...ecus.get(request)][0],
        software: ["*"],
      })),
    });
  }
  console.log(`${repository}: ${vins.length} VIN rules, ${addresses.length} ECUs, ${exact.length} lengths`);
}
// Patterns of different profiles can overlap across vPIC schemas. A VIN they
// share would be ambiguous, so remove such patterns from both profiles.
const sameYears = (a = {}, b = {}) =>
  (a.from ?? 0) <= (b.to ?? 9999) && (b.from ?? 0) <= (a.to ?? 9999);
const overlap = (a, b) => [...a].every((c, i) => c === "?" || b[i] === "?" || c === b[i]);
const shared = (a, b) => a.ecus.some((x) => b.ecus.some((y) => x.response === y.response));
const removed = new Map(profiles.map((profile) => [profile, profile.vins.map(() => new Set())]));
for (const [i, a] of profiles.entries()) {
  for (const b of profiles.slice(i + 1).filter((other) => shared(a, other))) {
    for (const [ra, ruleA] of a.vins.entries()) {
      for (const [rb, ruleB] of b.vins.entries()) {
        if (!sameYears(ruleA.model_years, ruleB.model_years)) continue;
        for (const p of ruleA.patterns) {
          for (const q of ruleB.patterns.filter((other) => overlap(p, other))) {
            removed.get(a)[ra].add(p);
            removed.get(b)[rb].add(q);
          }
        }
      }
    }
  }
}
for (const profile of profiles) {
  profile.vins = profile.vins
    .map((rule, index) => {
      const drop = removed.get(profile)[index];
      return { ...rule, patterns: rule.patterns.filter((pattern) => !drop.has(pattern)) };
    })
    .filter((rule) => rule.patterns.length > 0);
}
profiles.splice(0, profiles.length, ...profiles.filter((profile) => profile.vins.length > 0));
const lines = profiles.map((profile) => JSON.stringify(profile)).join(",\n");
writeFileSync(output, `{"version":1,"profiles":[\n${lines}\n]}\n`);
