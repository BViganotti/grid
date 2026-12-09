/* Grid Studio browser API. Same-origin only, token authenticated. */
(function () {
  "use strict";
  const TOKEN_KEY = "grid.token";
  let token = null;

  function captureToken() {
    try {
      const params = new URLSearchParams(window.location.search);
      const fromUrl = params.get("token");
      if (fromUrl) {
        token = fromUrl;
        sessionStorage.setItem(TOKEN_KEY, fromUrl);
        params.delete("token");
        const query = params.toString();
        const clean = window.location.pathname + (query ? "?" + query : "") + window.location.hash;
        window.history.replaceState(null, "", clean);
        return;
      }
      token = sessionStorage.getItem(TOKEN_KEY);
    } catch (_error) {
      token = null;
    }
  }
  captureToken();

  class ApiError extends Error {
    constructor(message, status) {
      super(message);
      this.name = "ApiError";
      this.status = status;
    }
  }

  async function request(path, options) {
    const settings = Object.assign({ method: "GET", headers: {} }, options || {});
    if (token) settings.headers["X-Grid-Token"] = token;
    settings.headers["Accept"] = "application/json";
    const controller = new AbortController();
    const timer = setTimeout(function () { controller.abort(); }, 30000);
    settings.signal = controller.signal;
    try {
      const response = await fetch(path, settings);
      const text = await response.text();
      let payload = null;
      if (text) {
        try { payload = JSON.parse(text); } catch (_error) { payload = null; }
      }
      if (!response.ok) {
        const message = payload && payload.error ? payload.error : "HTTP " + response.status;
        throw new ApiError(message, response.status);
      }
      return payload;
    } catch (error) {
      if (error.name === "AbortError") throw new ApiError("request timed out", 0);
      throw error;
    } finally {
      clearTimeout(timer);
    }
  }

  function post(path, body) {
    return request(path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body || {})
    });
  }

  function connect(onState, onStatus) {
    if (!token) {
      if (onStatus) onStatus("unauthorized");
      return null;
    }
    if (typeof EventSource === "undefined") {
      if (onStatus) onStatus("unsupported");
      return null;
    }
    const source = new EventSource("/events?token=" + encodeURIComponent(token));
    source.addEventListener("open", function () { if (onStatus) onStatus("live"); });
    source.addEventListener("error", function () { if (onStatus) onStatus("lost"); });
    source.addEventListener("state", function (event) {
      try {
        const parsed = JSON.parse(event.data);
        if (onStatus) onStatus("live");
        if (onState) onState(parsed);
      } catch (_error) {
        if (onStatus) onStatus("lost");
      }
    });
    source.addEventListener("ping", function () { if (onStatus) onStatus("live"); });
    return source;
  }

  window.GridAPI = {
    token: function () { return token; },
    request: request,
    state: function () { return request("/api/state"); },
    solve: function () { return post("/api/solve", {}); },
    reset: function () { return post("/api/reset", {}); },
    control: function (action, fields) {
      return post("/api/control", Object.assign({ action: action }, fields || {}));
    },
    dispatch: function (payload) { return post("/api/dispatch", payload); },
    contingency: function (payload) { return post("/api/contingency", payload); },
    frequency: function (payload) { return post("/api/frequency", payload); },
    replaceNetwork: function (network) { return post("/api/network", network); },
    loadDemo: function (name) { return post("/api/demo", { name: name }); },
    connect: connect,
    ApiError: ApiError
  };
})();
