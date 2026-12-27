// Adapted from provrb/obdium, frontend/scripts/search.js at
// 6465a872da2715eda560c948118714ee5b9c491c (GPL-3.0).
// The legacy lists retain ownership of their DOM, snapshots and exports.
function fieldText(field) {
  return field?.value ?? field?.textContent ?? "";
}

function pidText(group) {
  const [mode, pid, command] = group.querySelectorAll(".pid-value");
  return [group.querySelector(".name"), mode, pid, command].map(fieldText).join(" ");
}

const screens = new Map([
  ["dashboard", {
    root: "dashboard-cards", selector: ".card", label: "Search readings",
    text: card => fieldText(card.querySelector("h3")),
  }],
  ["edit", {
    root: "pid-list", selector: ".pid-group", label: "Search PIDs by name or code",
    text: pidText,
  }],
  ["view-dtcs", {
    root: "dtc-list", selector: ".info-row", label: "Search trouble codes", exports: true,
    text: row => row.textContent,
  }],
  ["readiness-tests", {
    root: "readiness-tests-list", selector: ".info-row", label: "Search monitors", exports: true,
    text: row => fieldText(row.querySelector(".test-name")),
  }],
  ["vin", {
    root: "vin-container", selector: ".card", label: "Search vehicle details", exports: true,
    text: card => card.textContent,
  }],
]);

const normalize = text => text.trim().replace(/\s+/g, " ").toUpperCase();

export function installHeaderSearch(document, Observer = globalThis.MutationObserver) {
  const container = document.getElementById("search-container");
  const input = document.getElementById("search");
  const count = document.getElementById("search-count");
  const clearButton = document.getElementById("search-clear");
  let screen;
  let root;
  let observer;
  let query = "";

  function render() {
    if (!root || !screen) return;
    let matched = 0;
    const items = root.querySelectorAll(":scope > " + screen.selector);
    for (const item of items) {
      const editing = screen.root === "pid-list" && !item.hasAttribute("data-obd-catalog") &&
        item.contains(document.activeElement);
      const match = !query || editing || normalize(screen.text(item)).includes(query);
      item.toggleAttribute("data-search-hidden", !match);
      if (match) matched++;
    }
    const result = matched ? matched + " of " + items.length : "No matches";
    count.textContent = !query ? "" : screen.exports ? result + " · Export includes all" : result;
  }

  function run() {
    const next = normalize(input.value.slice(0, input.maxLength));
    clearButton.hidden = !input.value;
    if (next === query) return;
    query = next;
    if (!query) {
      observer?.disconnect();
      observer = undefined;
    } else if (root && !observer) {
      // Only direct children. A text update on every poll must not scan the list.
      observer = new Observer(render);
      observer.observe(root, { childList: true });
    }
    render();
  }

  function clear() {
    input.value = "";
    run();
  }

  function showScreen(id) {
    const next = screens.get(id);
    if (next === screen) return;
    clear();
    screen = next;
    root = screen && document.getElementById(screen.root);
    container.hidden = !root;
    input.disabled = !root;
    input.placeholder = screen?.label ?? "";
    input.setAttribute("aria-label", input.placeholder);
    input.setAttribute("aria-controls", screen?.root ?? "");
  }

  for (const button of document.querySelectorAll(".sidebar-button[data-screen]")) {
    button.addEventListener("click", () => showScreen(button.dataset.screen));
  }
  input.addEventListener("input", run);
  clearButton.addEventListener("click", () => {
    clear();
    input.focus();
  });
  document.getElementById("pid-list").addEventListener("focusout", event => {
    // Defer filtering until an editor loses focus so typing cannot hide it.
    if (!query || root !== event.currentTarget) return;
    const group = event.target.closest(".pid-group");
    if (group && !group.hasAttribute("data-obd-catalog") && !group.contains(event.relatedTarget)) render();
  });
  document.addEventListener("keydown", event => {
    if (input.disabled || event.defaultPrevented || event.isComposing || event.altKey) return;
    const active = document.activeElement;
    if (event.key === "Escape" && active === input) {
      event.preventDefault();
      clear();
      return;
    }
    const typing = active?.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(active?.tagName);
    const find = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f";
    const slash = event.key === "/" && !event.ctrlKey && !event.metaKey;
    if ((find && (!typing || active === input)) || (slash && !typing)) {
      event.preventDefault();
      input.focus();
      input.select();
    }
  });
  showScreen("dashboard");
  return { clear };
}
