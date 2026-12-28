const LIMIT = 3;
const VISIBLE_MS = 6000;
const FADE_MS = 200;

function displayText(value, limit) {
  if (typeof value !== "string" || !value.slice(0, limit).trim()) return null;
  if (value.length <= limit) return value;
  const end = /[\uD800-\uDBFF]/.test(value[limit - 2]) ? limit - 2 : limit - 1;
  return value.slice(0, end) + "…";
}

export function createNotificationCenter({
  document, window, now = () => performance.now(), schedule = setTimeout, cancel = clearTimeout,
}) {
  const active = new Map();

  function stop(entry) {
    if (entry.timer !== null) cancel(entry.timer);
    entry.timer = null;
  }

  function discard(entry, restoreFocus = true) {
    if (!active.delete(entry.node)) return;
    stop(entry);
    const focused = entry.node.contains(document.activeElement);
    entry.node.remove();
    if (focused && restoreFocus) {
      const next = [...active.values()].find(other => !other.closing);
      if (next) {
        next.previous = entry.previous;
        next.close.focus();
      } else if (entry.previous?.isConnected) {
        entry.previous.focus();
      }
    }
  }

  function remove(node) {
    const entry = active.get(node);
    if (!entry || entry.closing) return;
    stop(entry);
    if (node.contains(document.activeElement) ||
        window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      discard(entry);
      return;
    }
    entry.closing = true;
    entry.close.disabled = true;
    node.inert = true;
    node.style.transition = "opacity 0.2s";
    node.style.opacity = "0";
    entry.timer = schedule(() => discard(entry), FADE_MS);
  }

  function updateTimer(entry) {
    if (!active.has(entry.node) || entry.closing) return;
    const paused = entry.hovered || entry.focused;
    entry.node.toggleAttribute("data-paused", paused);
    if (paused && entry.timer !== null) {
      entry.remaining = Math.max(0, entry.deadline - now());
      stop(entry);
    } else if (!paused && entry.timer === null) {
      entry.deadline = now() + entry.remaining;
      entry.timer = schedule(() => remove(entry.node), entry.remaining);
    }
  }

  function makeRoom() {
    // Overflow must retire a node immediately. A fading first child otherwise
    // absorbs every eviction while the rest of the queue grows behind it.
    if (active.size < LIMIT) return;
    const entries = [...active.values()];
    const oldest = entries.find(entry => entry.closing) ??
      entries.find(entry => !entry.node.contains(document.activeElement));
    discard(oldest ?? entries[0]);
  }

  function add(title, description, key) {
    if (window.hideNotifications) return;
    // A confirmed connection snapshot can carry an empty message. It still
    // supersedes any previous connection or disconnection warning.
    if (key) {
      const previous = [...active.values()].find(entry => entry.key === key);
      if (previous) discard(previous);
    }
    const heading = displayText(title, 128);
    const message = displayText(description, 2048);
    const container = document.getElementById("notification-container");
    if (!container || !heading || !message) return;
    makeRoom();

    const node = document.createElement("div");
    node.className = "notification";
    node.innerHTML = `
      <div class="notification-hint">NOTIFICATION</div>
      <button type="button" class="notification-close" aria-label="Dismiss notification">
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor"
          stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M18 6 6 18" />
          <path d="M6 6 18 18" />
        </svg>
      </button>
      <div class="notification-body" tabindex="0">
        <div class="notification-title"></div>
        <div class="notification-desc"></div>
      </div>
      <div class="notification-progress" aria-hidden="true"></div>
    `;
    node.querySelector(".notification-title").textContent = heading;
    node.querySelector(".notification-desc").textContent = message;
    const close = node.querySelector(".notification-close");
    close.setAttribute("aria-label", "Dismiss notification " + heading);
    const entry = {
      node, close, key, timer: null, remaining: VISIBLE_MS,
      hovered: false, focused: false, closing: false,
    };
    close.addEventListener("click", () => remove(node));
    node.addEventListener("pointerenter", () => { entry.hovered = true; updateTimer(entry); });
    node.addEventListener("pointerleave", () => { entry.hovered = false; updateTimer(entry); });
    node.addEventListener("focusin", event => {
      const from = event.relatedTarget;
      if (from && !container.contains(from)) {
        entry.previous = from;
      } else if (from && !node.contains(from)) {
        entry.previous = [...active.values()].find(other => other.node.contains(from))?.previous;
      }
      entry.focused = true;
      updateTimer(entry);
    });
    node.addEventListener("focusout", event => {
      if (node.contains(event.relatedTarget)) return;
      entry.focused = false;
      updateTimer(entry);
    });
    active.set(node, entry);
    container.appendChild(node);
    updateTimer(entry);
  }

  function clear() {
    for (const entry of active.values()) discard(entry, false);
  }

  return { add, remove, clear };
}
