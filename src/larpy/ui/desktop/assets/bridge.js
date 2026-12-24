// Safe bridge access to the Python DesktopBridge. Only allowlisted methods
// can be called from the local UI.

export function pywebviewApi() {
  return window.pywebview && window.pywebview.api ? window.pywebview.api : null;
}

export function waitForApi(timeoutMs = 12000) {
  return new Promise((resolve, reject) => {
    const apiReady = () => {
      const api = pywebviewApi();
      return Boolean(api && typeof api.bootstrap === "function");
    };
    if (apiReady()) {
      resolve();
      return;
    }
    let settled = false;
    let interval = null;
    let timeout = null;
    const cleanup = () => {
      if (interval) clearInterval(interval);
      if (timeout) clearTimeout(timeout);
      window.removeEventListener("pywebviewready", check);
    };
    const finish = (ok) => {
      if (settled) return;
      settled = true;
      cleanup();
      if (ok) resolve();
      else reject(new Error("Timed out waiting for the desktop bridge."));
    };
    const check = () => {
      if (apiReady()) finish(true);
    };
    interval = setInterval(check, 50);
    timeout = setTimeout(() => finish(false), timeoutMs);
    window.addEventListener("pywebviewready", check);
  });
}

export function createBridgeCaller(allowedMethods) {
  const allowed = new Set(allowedMethods);
  return async function apiCall(method, ...args) {
    if (!allowed.has(method)) {
      throw new Error(`Blocked desktop bridge method: ${String(method)}.`);
    }
    const api = pywebviewApi();
    if (!api || typeof api[method] !== "function") {
      throw new Error("The desktop backend bridge is not available.");
    }
    try {
      return await api[method](...args);
    } catch (error) {
      const message =
        error && typeof error === "object" && error.message
          ? String(error.message)
          : String(error || "Unknown error");
      throw new Error(message);
    }
  };
}
