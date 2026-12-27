const handlers = new Map();

window.__TAURI__ = {
  event: {
    __benchmarkHandlers: handlers,
    listen: async (name, listener) => {
      let listeners = handlers.get(name);
      if (!listeners) {
        listeners = new Set();
        handlers.set(name, listeners);
      }
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    emit: async () => {},
  },
  dialog: { save: async () => null },
  fs: { writeTextFile: async () => {} },
  invoke: async () => null,
  path: { BaseDirectory: { AppData: "AppData" } },
};
