// Tauri 2 JSON exports: explicit picker or one fixed app-data file.
// The actual permission boundary is the Tauri filesystem scope, not this helper.
// Serialize every write: a picker path may alias the automatic destination.
// Bound pending work to one manual job and the latest automatic snapshot.
let writeRunning = false;
// Bound native file dialogs separately from pending writes.
let pickerRunning = false;
const pendingWrites = [];

async function drainWrites() {
  writeRunning = true;
  while (pendingWrites.length) {
    const job = pendingWrites.shift();
    try {
      if (!job.isCurrent()) {
        job.resolve(false);
        continue;
      }
      if (job.automatic) {
        await job.writeTextFile("dtc_log.json", job.contents, { baseDir: job.appDataBaseDir });
      } else {
        await job.writeTextFile(job.path, job.contents);
      }
      job.resolve(true);
    } catch (error) {
      job.reject(error);
    }
  }
  writeRunning = false;
}

function queueWrite(job) {
  return new Promise((resolve, reject) => {
    const index = pendingWrites.findIndex((pending) => pending.automatic === job.automatic);
    if (index !== -1) {
      if (!job.automatic) {
        reject(new Error("Another manual export is pending; try again after it completes"));
        return;
      }
      pendingWrites.splice(index, 1)[0].resolve(false);
    }
    pendingWrites.push({ ...job, resolve, reject });
    if (!writeRunning) void drainWrites();
  });
}

export async function saveJsonExport({
  data, defaultPath, save, writeTextFile, automatic = false, appDataBaseDir,
  title = "Save as JSON", serialize = (value) => JSON.stringify(value, null, 2),
  isCurrent = () => true,
}) {
  if (!isCurrent()) return false;
  const contents = serialize(data);
  if (typeof contents !== "string") throw new TypeError("Invalid JSON export");
  if (automatic) {
    if (defaultPath !== "dtc_log.json" || appDataBaseDir == null) {
      throw new Error("Unsupported automatic export destination");
    }
    return queueWrite({ automatic, contents, writeTextFile, appDataBaseDir, isCurrent });
  }

  if (pickerRunning) {
    throw new Error("Another manual export picker is open; try again after it closes");
  }
  pickerRunning = true;
  let path;
  try {
    path = await save({
      title,
      defaultPath,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
  } finally {
    pickerRunning = false;
  }
  if (path === null || !isCurrent()) return false;
  if (typeof path !== "string" || !path.trim() || path.includes("\0")) {
    throw new TypeError("Invalid export destination");
  }
  return queueWrite({ automatic, path, contents, writeTextFile, isCurrent });
}
