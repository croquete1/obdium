import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";

test("DTC scans read length once per check and detect replacement after save dialog", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const row = () => ({nodeType:1, querySelector:() => ({textContent:"P0001"})});
  const nodes = [{nodeType:3}, row(), row()];
  let reads = 0;
  let current;
  const dtcList = {childNodes:new Proxy(nodes, {get(target,key) {
    if (key === "length") reads++;
    return target[key];
  }})};
  const exportRows = runInNewContext(source.slice(source.indexOf("async function exportDtcs"),
    source.indexOf("let connectionAttempt")) + "\nexportDtcs", {
    dtcList, window:{connected:true, __TAURI__:{path:{BaseDirectory:{}}}},
    save:null, writeTextFile:null, saveJsonExport: options => { current = options.isCurrent; }
  });
  await exportRows(true);
  assert.equal(current(), true);
  nodes[2] = row();
  assert.equal(current(), false);
  nodes.push(row());
  assert.equal(current(), false);
  assert.equal(reads, 4);
});
