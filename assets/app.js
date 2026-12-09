/* Grid Studio application controller. */
(function () {
  "use strict";
  const $ = function (id) { return document.getElementById(id); };
  const view = {
    data: null,
    selected: null,
    tab: "events",
    frequency: null,
    toastTimer: null,
    scenarioFilled: false,
    refreshTimer: null,
    needsCatchup: false
  };

  function fmt(value, digits) {
    if (!Number.isFinite(Number(value))) return "—";
    return Number(value).toFixed(digits === undefined ? 2 : digits);
  }

  function escapeText(value) { return value === null || value === undefined ? "—" : String(value); }

  function toast(message, isError) {
    const node = $("toast");
    if (!node) return;
    node.textContent = message;
    node.classList.toggle("error", Boolean(isError));
    node.classList.add("visible");
    clearTimeout(view.toastTimer);
    view.toastTimer = setTimeout(function () { node.classList.remove("visible"); }, 4200);
  }

  function setConnection(status) {
    const node = $("conn-state");
    if (!node) return;
    node.dataset.state = status;
    node.textContent = status === "live" ? "live" : status === "lost" ? "reconnecting" : status === "unauthorized" ? "unauthorized" : "connecting";
  }

  function findElement(kind, id) {
    const network = view.data && view.data.network;
    if (!network) return null;
    const lists = {
      bus: network.buses,
      line: network.lines,
      transformer: network.transformers,
      generator: network.generators,
      load: network.loads
    };
    const list = lists[kind];
    if (!Array.isArray(list)) return null;
    const wanted = Number(id);
    return list.find(function (item) { return Number(item.id) === wanted; }) || null;
  }

  function solvedBus(id) {
    const solve = view.data && view.data.solve;
    if (!solve || !Array.isArray(solve.buses)) return null;
    const wanted = Number(id);
    return solve.buses.find(function (bus) { return Number(bus.bus) === wanted; }) || null;
  }

  function solvedBranch(kind, id) {
    const flows = view.data && view.data.flows;
    if (!flows || !Array.isArray(flows.branches)) return null;
    const wanted = Number(id);
    return flows.branches.find(function (branch) {
      return branch.branch && branch.branch.kind === kind && Number(branch.branch.id) === wanted;
    }) || null;
  }

  function branchLabel(kind) {
    return kind === "transformer" ? "Transformer" : "Line";
  }

  function voltageClass(value, bus) {
    if (!Number.isFinite(Number(value))) return "";
    if (Number(value) < Number(bus.vmin) || Number(value) > Number(bus.vmax)) return "bad";
    return Math.min(Number(value) - Number(bus.vmin), Number(bus.vmax) - Number(value)) < 0.02 ? "warn" : "";
  }

  function loadingClass(value) {
    const loading = Number(value);
    if (!Number.isFinite(loading)) return "";
    return loading > 100 ? "bad" : loading > 80 ? "warn" : "";
  }

  function setState(next) {
    if (!next || typeof next !== "object") return;
    if (view.data && Number(next.revision) < Number(view.data.revision)) return;
    view.data = next;
    if (view.selected && !findElement(view.selected.kind, view.selected.id)) {
      view.selected = null;
    }
    renderAll();
  }

  function renderAll() {
    if (!view.data) return;
    $("revision").textContent = "rev " + escapeText(view.data.revision);
    renderHeader();
    renderKpis();
    renderSidebar();
    drawDiagram();
    renderInspector();
    renderEvents();
    renderFrequencyPanel();
    renderDispatchPanel();
    renderContingencyPanel();
    renderDiagnostics();
    fillGeneratorOptions();
  }

  function renderHeader() {
    const network = view.data.network || {};
    $("network-name").textContent = network.name || "Network";
    $("network-meta").textContent = fmt(network.base_mva, 0) + " MVA base · " +
      fmt(network.frequency_hz, 1) + " Hz · " +
      ((network.buses || []).length) + " buses · " +
      ((network.lines || []).length + (network.transformers || []).length) + " branches";
    $("diagram-empty").classList.toggle("visible", !network.buses || network.buses.length === 0);
  }

  function renderKpis() {
    const summary = view.data.summary || {};
    const flows = view.data.flows;
    const solve = view.data.solve;
    $("kpi-load").textContent = fmt(summary.load_mw, 1);
    $("kpi-generation").textContent = fmt(flows ? flows.generation_mw : summary.generation_mw, 1);
    $("kpi-losses").textContent = fmt(flows ? flows.total_loss_mw : 0, 2);
    if (flows) {
      $("kpi-voltage").textContent = fmt(flows.min_voltage_pu, 3) + "–" + fmt(flows.max_voltage_pu, 3);
      $("kpi-voltage").className = "kpi-value " + (flows.min_voltage_pu < 0.9 || flows.max_voltage_pu > 1.1 ? "bad" : "");
      $("kpi-loading").textContent = fmt(flows.max_loading_percent, 1);
      $("kpi-loading").className = "kpi-value " + loadingClass(flows.max_loading_percent);
    } else {
      $("kpi-voltage").textContent = "—";
      $("kpi-loading").textContent = "—";
    }
    const freq = view.data.frequency;
    let frequency = (view.data.network && view.data.network.frequency_hz) || 0;
    if (freq) frequency = freq.final_hz;
    $("kpi-frequency").textContent = frequency ? fmt(frequency, 3) : "—";
    $("kpi-frequency").className = "kpi-value " + (freq && (freq.min_hz < frequency - 0.5 || freq.max_hz > frequency + 0.5) ? "warn" : "");
    if (solve && !solve.converged) {
      $("kpi-generation").className = "kpi-value bad";
    } else {
      $("kpi-generation").className = "kpi-value";
    }
  }

  function assetButton(kind, id, text, tag, dotClass, selected, open) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "asset-item" + (selected ? " selected" : "");
    button.dataset.kind = kind;
    button.dataset.id = String(id);
    button.setAttribute("aria-pressed", selected ? "true" : "false");
    if (open === false) button.dataset.open = "false";
    const left = document.createElement("span");
    const dot = document.createElement("span");
    dot.className = "dot " + (dotClass || "");
    const title = document.createElement("span");
    title.textContent = text;
    left.appendChild(dot);
    left.appendChild(title);
    const right = document.createElement("span");
    right.className = "tag";
    right.textContent = tag;
    button.appendChild(left);
    button.appendChild(right);
    button.addEventListener("click", function () {
      select({ kind: kind, id: Number(id) });
    });
    return button;
  }

  function renderSidebar() {
    const network = view.data.network || {};
    const buses = network.buses || [];
    const lines = network.lines || [];
    const generators = network.generators || [];
    const loads = network.loads || [];
    $("bus-count").textContent = String(buses.length);
    $("line-count").textContent = String(lines.length + (network.transformers || []).length);
    $("gen-count").textContent = String(generators.length);
    $("load-count").textContent = String(loads.length);
    $("asset-count").textContent = String(buses.length + lines.length + generators.length + loads.length);

    function fill(id, items, render) {
      const list = $(id);
      list.textContent = "";
      const fragment = document.createDocumentFragment();
      items.forEach(function (item) { fragment.appendChild(render(item)); });
      list.appendChild(fragment);
    }

    function isSelected(kind, id) {
      return view.selected && view.selected.kind === kind && Number(view.selected.id) === Number(id);
    }

    fill("bus-list", buses, function (bus) {
      const result = solvedBus(bus.id);
      const voltage = result ? result.vm_pu : null;
      return assetButton("bus", bus.id, bus.name, bus.kv + " kV", voltageClass(voltage, bus), isSelected("bus", bus.id), true);
    });
    fill("line-list", lines.concat(network.transformers || []).map(function (item, index) {
      return { item: item, kind: index < lines.length ? "line" : "transformer" };
    }), function (entry) {
      const flow = solvedBranch(entry.kind, entry.item.id);
      const tag = flow ? fmt(flow.loading_percent, 0) + "%" : entry.kind === "transformer" ? "xfmr" : "line";
      return assetButton(entry.kind, entry.item.id, entry.item.name, tag, loadingClass(flow ? flow.loading_percent : 0), isSelected(entry.kind, entry.item.id), entry.item.status !== "open");
    });
    fill("gen-list", generators, function (generator) {
      return assetButton("generator", generator.id, generator.name, fmt(generator.p_mw, 0) + " MW", generator.in_service ? "" : "warn", isSelected("generator", generator.id), generator.in_service);
    });
    fill("load-list", loads, function (load) {
      return assetButton("load", load.id, load.name, fmt(load.p_mw, 0) + " MW", load.in_service ? "" : "warn", isSelected("load", load.id), load.in_service);
    });
  }

  function drawDiagram() {
    if (!view.data) return;
    const drawn = window.GridDiagram.render(view.data, view.selected || { kind: "", id: -1 });
    $("diagram-empty").classList.toggle("visible", !drawn);
  }

  function select(target) {
    view.selected = target;
    drawDiagram();
    renderSidebar();
    renderInspector();
  }

  function stat(dl, labelText, valueText, className) {
    const dt = document.createElement("dt");
    dt.textContent = labelText;
    const dd = document.createElement("dd");
    dd.textContent = escapeText(valueText);
    if (className) dd.className = className;
    dl.appendChild(dt);
    dl.appendChild(dd);
  }

  function actionButton(label, style, handler) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "btn " + (style || "");
    button.textContent = label;
    button.addEventListener("click", handler);
    return button;
  }

  function renderInspector() {
    const target = view.selected;
    const empty = $("inspector-empty");
    const content = $("inspector-content");
    const badge = $("sel-kind");
    const title = $("sel-title");
    const values = $("sel-values");
    const actions = $("sel-actions");
    values.textContent = "";
    actions.textContent = "";
    if (!target) {
      empty.hidden = false;
      content.hidden = true;
      badge.textContent = "nothing selected";
      badge.className = "badge";
      return;
    }
    const item = findElement(target.kind, target.id);
    if (!item) {
      empty.hidden = false;
      content.hidden = true;
      badge.textContent = "nothing selected";
      badge.className = "badge";
      return;
    }
    empty.hidden = true;
    content.hidden = false;
    const kind = target.kind;
    badge.textContent = kind;
    badge.className = "badge";
    title.textContent = item.name || kind + " " + target.id;
    if (kind === "bus") {
      const result = solvedBus(item.id);
      stat(values, "Bus", "#" + item.id);
      stat(values, "Nominal", fmt(item.kv, 1) + " kV");
      stat(values, "Role", item.kind);
      stat(values, "Limits", fmt(item.vmin, 3) + "–" + fmt(item.vmax, 3) + " pu");
      if (result) {
        stat(values, "Voltage", fmt(result.vm_pu, 4) + " pu", voltageClass(result.vm_pu, item));
        stat(values, "Angle", fmt(result.va_deg, 2) + "°");
        stat(values, "Injection", fmt(result.p_injection_mw, 1) + " MW / " + fmt(result.q_injection_mvar, 1) + " MVAr");
        stat(values, "Generation", fmt(result.p_generation_mw, 1) + " MW / " + fmt(result.q_generation_mvar, 1) + " MVAr");
        stat(values, "Load", fmt(result.load_mw, 1) + " MW / " + fmt(result.load_mvar, 1) + " MVAr");
        if (result.q_limited) {
          badge.textContent = "bus · q-limited";
          badge.className = "badge warn";
        }
      }
      stat(values, "Shunt", fmt(item.shunt_mw, 2) + " MW / " + fmt(item.shunt_mvar, 2) + " MVAr");
      if (item.kind !== "slack") {
        if (item.kind === "pv") {
          actions.appendChild(actionButton("Fix active power (PQ)", "btn-quiet", function () {
            perform(GridAPI.control("set_bus_kind", { id: Number(item.id), kind: "pq" }), "Bus switched to PQ");
          }));
        } else {
          const hasGenerator = (view.data.network.generators || []).some(function (gen) {
            return gen.in_service && Number(gen.bus) === Number(item.id);
          });
          if (hasGenerator) {
            actions.appendChild(actionButton("Hold voltage (PV)", "btn-quiet", function () {
              perform(GridAPI.control("set_bus_kind", { id: Number(item.id), kind: "pv" }), "Bus switched to PV");
            }));
          }
        }
      }
    } else if (kind === "line" || kind === "transformer") {
      const flow = solvedBranch(kind === "line" ? "line" : "transformer", item.id);
      const open = item.status === "open";
      stat(values, branchLabel(kind), "#" + item.id);
      stat(values, "From", "#" + item.from);
      stat(values, "To", "#" + item.to);
      stat(values, "Status", open ? "open" : "in service");
      if (kind === "line") {
        stat(values, "Impedance", fmt(item.r_ohm, 3) + " + j" + fmt(item.x_ohm, 2) + " Ω");
        stat(values, "Charging", fmt(item.b_siemens * 1e6, 2) + " µS");
        stat(values, "Rating", fmt(item.rating_mva, 1) + " MVA");
      } else {
        stat(values, "Rating", fmt(item.rated_mva, 1) + " MVA");
        stat(values, "Impedance", fmt(item.z_pu, 4) + " pu");
        stat(values, "Tap", fmt(item.tap, 3));
      }
      if (flow) {
        stat(values, "Flow", fmt(flow.p_from_mw, 2) + " MW / " + fmt(flow.q_from_mvar, 2) + " MVAr");
        stat(values, "Loss", fmt(flow.p_loss_mw, 3) + " MW / " + fmt(flow.q_loss_mvar, 3) + " MVAr");
        stat(values, "Loading", fmt(flow.loading_percent, 1) + " %", loadingClass(flow.loading_percent));
        stat(values, "Current", fmt(flow.current_from_ka, 3) + " kA");
      }
      actions.appendChild(open
        ? actionButton("Close breaker", "", function () {
            perform(GridAPI.control(kind === "line" ? "close_line" : "close_transformer", { id: Number(item.id) }), branchLabel(kind) + " closed");
          })
        : actionButton("Trip breaker", "btn-danger", function () {
            perform(GridAPI.control(kind === "line" ? "trip_line" : "trip_transformer", { id: Number(item.id) }), branchLabel(kind) + " tripped");
          }));
    } else if (kind === "generator") {
      stat(values, "Generator", "#" + item.id);
      stat(values, "Bus", "#" + item.bus);
      stat(values, "Status", item.in_service ? "online" : "offline");
      stat(values, "Schedule", fmt(item.p_mw, 1) + " MW");
      stat(values, "Limits", fmt(item.pmin_mw, 1) + "–" + fmt(item.pmax_mw, 1) + " MW");
      stat(values, "Reactive", fmt(item.qmin_mvar, 1) + "–" + fmt(item.qmax_mvar, 1) + " MVAr");
      stat(values, "Rating", fmt(item.rated_mva, 1) + " MVA");
      stat(values, "Inertia", fmt(item.inertia_h, 2) + " s");
      stat(values, "Droop", fmt(item.droop_percent, 2) + " %");
      stat(values, "Governor τ", fmt(item.governor_tau_s, 2) + " s");
      stat(values, "Cost", "$" + fmt(item.cost.a, 0) + " + " + fmt(item.cost.b, 1) + "P + " + fmt(item.cost.c, 4) + "P²");
      const bus = solvedBus(item.bus);
      if (bus) {
        stat(values, "Bus output", fmt(bus.p_generation_mw, 1) + " MW / " + fmt(bus.q_generation_mvar, 1) + " MVAr");
      }
      actions.appendChild(item.in_service
        ? actionButton("Trip generator", "btn-danger", function () {
            perform(GridAPI.control("trip_generator", { id: Number(item.id) }), "Generator tripped");
          })
        : actionButton("Synchronise", "", function () {
            perform(GridAPI.control("close_generator", { id: Number(item.id) }), "Generator synchronised");
          }));
    } else if (kind === "load") {
      stat(values, "Load", "#" + item.id);
      stat(values, "Bus", "#" + item.bus);
      stat(values, "Demand", fmt(item.p_mw, 1) + " MW / " + fmt(item.q_mvar, 1) + " MVAr");
      stat(values, "Service", item.in_service ? "in service" : "offline");
      actions.appendChild(actionButton("−10 % demand", "btn-quiet", function () {
        perform(GridAPI.control("set_load", {
          id: Number(item.id),
          p_mw: Math.max(0, Number(item.p_mw) * 0.9),
          q_mvar: Number(item.q_mvar) * 0.9
        }), "Load reduced");
      }));
      actions.appendChild(actionButton("+10 % demand", "btn-quiet", function () {
        perform(GridAPI.control("set_load", {
          id: Number(item.id),
          p_mw: Number(item.p_mw) * 1.1,
          q_mvar: Number(item.q_mvar) * 1.1
        }), "Load increased");
      }));
    }
    renderSystemStats();
  }

  function renderSystemStats() {
    const list = $("system-stats");
    if (!list || !view.data) return;
    list.textContent = "";
    const network = view.data.network || {};
    const summary = view.data.summary || {};
    stat(list, "Base", fmt(network.base_mva, 0) + " MVA");
    stat(list, "Nominal", fmt(network.frequency_hz, 1) + " Hz");
    stat(list, "Buses", summary.buses);
    stat(list, "Branches", (summary.lines || 0) + (summary.transformers || 0));
    stat(list, "Generators", summary.generators_online + " / " + summary.generators_total);
    stat(list, "Inertia", fmt(summary.inertia_mva_s, 1) + " MVA·s");
    stat(list, "Relays", view.data.protection ? view.data.protection.count : 0);
    stat(list, "Clock", fmt(view.data.clock_s, 1) + " s");
  }

  function renderEvents() {
    const body = $("event-body");
    body.textContent = "";
    const events = (view.data && Array.isArray(view.data.events)) ? view.data.events.slice().reverse() : [];
    const fragment = document.createDocumentFragment();
    events.forEach(function (event) {
      const row = document.createElement("tr");
      const time = document.createElement("td");
      time.className = "num";
      time.textContent = fmt(event.time_s, 1);
      const kind = document.createElement("td");
      const badge = document.createElement("span");
      badge.className = "badge" + (event.kind === "protection" ? " warn" : event.kind === "load_flow" ? " ok" : "");
      badge.textContent = event.kind;
      kind.appendChild(badge);
      const message = document.createElement("td");
      message.textContent = event.message;
      row.appendChild(time);
      row.appendChild(kind);
      row.appendChild(message);
      fragment.appendChild(row);
    });
    if (!events.length) {
      const row = document.createElement("tr");
      const cell = document.createElement("td");
      cell.colSpan = 3;
      cell.className = "muted";
      cell.textContent = "No events yet.";
      row.appendChild(cell);
      fragment.appendChild(row);
    }
    body.appendChild(fragment);
  }

  function fillGeneratorOptions() {
    const select = $("freq-trip-gen");
    if (!select || !view.data) return;
    const current = select.value;
    select.textContent = "";
    const none = document.createElement("option");
    none.value = "";
    none.textContent = "none";
    select.appendChild(none);
    (view.data.network.generators || []).forEach(function (generator) {
      const option = document.createElement("option");
      option.value = String(generator.id);
      option.textContent = generator.name + (generator.in_service ? "" : " (offline)");
      option.disabled = !generator.in_service;
      select.appendChild(option);
    });
    if (current && Array.from(select.options).some(function (option) { return option.value === current; })) {
      select.value = current;
    }
  }

  function renderFrequencyPanel() {
    const freq = view.data.frequency;
    if (!freq) {
      $("freq-summary").textContent = "No frequency study yet.";
      if (view.tab === "frequency") window.GridCharts.drawFrequency($("freq-chart"), [], 50);
      return;
    }
    $("freq-summary").textContent = "Nadir " + fmt(freq.min_hz, 3) + " Hz · final " +
      fmt(freq.final_hz, 3) + " Hz · peak RoCoF " + fmt(freq.max_rocof_hz_per_s, 3) +
      " Hz/s · " + fmt(freq.duration_s, 1) + " s";
    if (view.tab === "frequency") {
      window.GridCharts.drawFrequency($("freq-chart"), freq.samples, (view.data.network || {}).frequency_hz || 50);
    }
  }

  function renderDispatchPanel() {
    const body = $("dispatch-body");
    body.textContent = "";
    const dispatch = view.data.dispatch;
    if (!dispatch) {
      $("dispatch-summary").textContent = "No dispatch run yet.";
      return;
    }
    const fragment = document.createDocumentFragment();
    (dispatch.generators || []).forEach(function (unit) {
      const row = document.createElement("tr");
      [unit.name, fmt(unit.p_mw, 1), fmt(unit.marginal_cost, 2), fmt(unit.cost, 2), fmt(unit.headroom_mw, 1)].forEach(function (value, index) {
        const cell = document.createElement("td");
        cell.textContent = value;
        if (index > 0) cell.className = "num";
        row.appendChild(cell);
      });
      fragment.appendChild(row);
    });
    body.appendChild(fragment);
    const reserve = dispatch.reserve || {};
    $("dispatch-summary").textContent = dispatch.status + " · served " + fmt(dispatch.served_mw, 1) +
      " / " + fmt(dispatch.demand_mw, 1) + " MW · cost $" + fmt(dispatch.total_cost, 2) +
      "/h · λ " + fmt(dispatch.lambda, 2) + " · reserve up " + fmt(reserve.up_available_mw, 0) +
      " MW (short " + fmt(reserve.up_shortfall_mw, 0) + ")";
  }

  function renderContingencyPanel() {
    const body = $("contingency-body");
    body.textContent = "";
    const report = view.data.contingency;
    if (!report) {
      $("contingency-summary").textContent = "No contingency study yet.";
      return;
    }
    const fragment = document.createDocumentFragment();
    (report.results || []).forEach(function (result) {
      const row = document.createElement("tr");
      const name = document.createElement("td");
      name.textContent = result.kind + " " + result.id;
      const status = document.createElement("td");
      const badge = document.createElement("span");
      const cls = result.status === "secure" ? "ok" : result.status === "violation" || result.status === "islanded" ? "bad" : "warn";
      badge.className = "badge " + cls;
      badge.textContent = result.status;
      status.appendChild(badge);
      const voltage = document.createElement("td");
      voltage.className = "num";
      voltage.textContent = result.min_voltage_pu ? fmt(result.min_voltage_pu, 3) : "—";
      const loading = document.createElement("td");
      loading.className = "num";
      loading.textContent = result.max_loading_percent ? fmt(result.max_loading_percent, 0) + "%" : "—";
      const detail = document.createElement("td");
      detail.textContent = result.violations && result.violations.length
        ? result.violations[0].message
        : result.status === "islanded" ? (result.unpowered_buses || 0) + " unpowered buses" : "—";
      row.appendChild(name);
      row.appendChild(status);
      row.appendChild(voltage);
      row.appendChild(loading);
      row.appendChild(detail);
      fragment.appendChild(row);
    });
    body.appendChild(fragment);
    const baseSecure = Boolean(report.base && report.base.secure);
    $("contingency-summary").textContent = (report.n1_secure ? "N-1 secure · " : "N-1 NOT secure · ") +
      report.secure + " secure, " + report.violating + " violation, " + report.islanded +
      " islanded, " + report.not_converged + " not converged" +
      (baseSecure ? "" : " · base case has violations");
  }

  function renderDiagnostics() {
    const list = $("solve-stats");
    list.textContent = "";
    const solve = view.data.solve || {};
    stat(list, "Status", solve.status || "not solved", solve.converged ? "" : "bad");
    stat(list, "Iterations", solve.iterations === undefined ? "—" : solve.iterations);
    stat(list, "Restarts", solve.restarts === undefined ? "—" : solve.restarts);
    stat(list, "Mismatch", solve.mismatch === null || solve.mismatch === undefined ? "—" : Number(solve.mismatch).toExponential(2));
    stat(list, "Worst", solve.worst_mismatch === null || solve.worst_mismatch === undefined ? "—" : Number(solve.worst_mismatch).toExponential(2));
    const error = view.data.solve_error;
    const errorNode = $("solve-error");
    errorNode.hidden = !error;
    errorNode.textContent = error || "";

    const qList = $("q-limited-list");
    qList.textContent = "";
    const qLimited = (solve.q_limited || []);
    if (qLimited.length) {
      qLimited.forEach(function (id) {
        const item = document.createElement("li");
        item.textContent = "bus " + id;
        qList.appendChild(item);
      });
    } else {
      const item = document.createElement("li");
      item.className = "none";
      item.textContent = "none";
      qList.appendChild(item);
    }
    const vList = $("voltage-list");
    vList.textContent = "";
    const violations = (solve.buses || []).filter(function (bus) { return !bus.voltage_ok; });
    if (violations.length) {
      violations.forEach(function (bus) {
        const item = document.createElement("li");
        item.textContent = "bus " + bus.bus + " at " + fmt(bus.vm_pu, 4) + " pu";
        vList.appendChild(item);
      });
    } else {
      const item = document.createElement("li");
      item.className = "none";
      item.textContent = "none";
      vList.appendChild(item);
    }
    const protection = $("protection-stats");
    protection.textContent = "";
    stat(protection, "Relays", view.data.protection ? view.data.protection.count : 0);
    stat(protection, "Timer", fmt(view.data.protection ? view.data.protection.time_s : 0, 2) + " s");
    stat(protection, "Step", "0.5 s");
    stat(protection, "Auto trip", view.data.auto_protection ? "enabled" : "disabled");
    if (view.tab === "diagnostics") {
      window.GridCharts.drawResidual($("residual-chart"), (solve.residual_history || []).slice());
    }
  }

  function perform(promise, successMessage) {
    return promise.then(function (next) {
      if (next && next.network) setState(next);
      if (successMessage) toast(successMessage, false);
      return next;
    }).catch(function (error) {
      toast(error.message || String(error), true);
      if (error.status === 401) setConnection("unauthorized");
      return null;
    });
  }

  function readNumber(id) {
    const value = Number($(id).value);
    return Number.isFinite(value) ? value : 0;
  }

  function activateTab(name) {
    view.tab = name;
    document.querySelectorAll(".tab").forEach(function (tab) {
      const active = tab.dataset.tab === name;
      tab.classList.toggle("active", active);
      tab.setAttribute("aria-selected", active ? "true" : "false");
    });
    document.querySelectorAll(".tab-panel").forEach(function (panel) {
      panel.hidden = panel.id !== "tab-" + name;
      panel.classList.toggle("active", panel.id === "tab-" + name);
    });
    if (name === "frequency") renderFrequencyPanel();
    if (name === "diagnostics") renderDiagnostics();
    if (name === "scenario" && !view.scenarioFilled && view.data) fillScenario();
    window.GridDiagram.resetView();
  }

  function fillScenario() {
    if (!view.data) return;
    $("network-json").value = JSON.stringify(view.data.network, null, 2);
    view.scenarioFilled = true;
    $("scene-status").textContent = "Current network exported.";
  }

  function bind() {
    $("btn-solve").addEventListener("click", function () {
      perform(GridAPI.solve(), "Network solved");
    });
    $("btn-reset").addEventListener("click", function () {
      perform(GridAPI.reset(), "Scenario restored");
    });
    $("btn-fit").addEventListener("click", function () {
      window.GridDiagram.resetView();
    });
    document.querySelectorAll(".tab").forEach(function (tab) {
      tab.addEventListener("click", function () { activateTab(tab.dataset.tab); });
    });
    $("frequency-form").addEventListener("submit", function (event) {
      event.preventDefault();
      const trip = $("freq-trip-gen").value === "" ? null : Number($("freq-trip-gen").value);
      perform(GridAPI.frequency({
        load_step_mw: readNumber("freq-load-step"),
        trip_generator: trip,
        duration_s: readNumber("freq-duration"),
        dt_s: readNumber("freq-dt"),
        damping_pu: 1.0
      }), "Frequency study complete").catch(function () {});
    });
    $("dispatch-form").addEventListener("submit", function (event) {
      event.preventDefault();
      perform(GridAPI.dispatch({
        demand_mw: readNumber("dispatch-demand"),
        reserve_up_mw: readNumber("dispatch-up"),
        reserve_down_mw: readNumber("dispatch-down")
      }), "Dispatch complete").catch(function () {});
    });
    $("contingency-form").addEventListener("submit", function (event) {
      event.preventDefault();
      perform(GridAPI.contingency({
        loading_limit_percent: readNumber("n1-limit"),
        include_generators: $("n1-gens").checked,
        max_contingencies: 200
      }), "N-1 study complete").catch(function () {});
    });
    $("scene-export").addEventListener("click", function () {
      view.scenarioFilled = false;
      fillScenario();
    });
    function loadDemo(name, message) {
      perform(GridAPI.loadDemo(name), message).then(function (next) {
        if (next) {
          view.scenarioFilled = false;
          fillScenario();
        }
      });
    }
    $("scene-load-demo").addEventListener("click", function () {
      loadDemo("three_bus", "Three-bus demo loaded");
    });
    $("scene-load-five").addEventListener("click", function () {
      loadDemo("five_bus", "Five-bus demo loaded");
    });
    $("scene-apply").addEventListener("click", function () {
      const text = $("network-json").value;
      let parsed;
      try {
        parsed = JSON.parse(text);
      } catch (error) {
        $("scene-status").textContent = "Invalid JSON: " + error.message;
        return;
      }
      $("scene-status").textContent = "Validating…";
      GridAPI.replaceNetwork(parsed).then(function (next) {
        if (next && next.network) setState(next);
        $("scene-status").textContent = "Scenario loaded.";
        view.scenarioFilled = false;
        toast("Scenario loaded", false);
      }).catch(function (error) {
        $("scene-status").textContent = "Rejected: " + (error.message || error);
        toast(error.message || String(error), true);
      });
    });
    window.addEventListener("keydown", function (event) {
      if (event.key === "Escape" && view.selected) {
        view.selected = null;
        drawDiagram();
        renderSidebar();
        renderInspector();
      }
    });
    let resizeTimer = null;
    window.addEventListener("resize", function () {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(function () {
        if (view.tab === "frequency") renderFrequencyPanel();
        if (view.tab === "diagnostics") renderDiagnostics();
      }, 120);
    });
  }

  function refreshFromServer(revision) {
    const wanted = Number(revision);
    if (view.data && Number.isFinite(wanted) && wanted <= Number(view.data.revision)) return;
    if (view.refreshTimer) return;
    view.refreshTimer = setTimeout(function () {
      view.refreshTimer = null;
      GridAPI.state().then(function (state) {
        setState(state);
      }).catch(function (error) {
        toast(error.message || "Could not refresh state", true);
      });
    }, 35);
  }

  function connectionStatus(status) {
    setConnection(status);
    if (status === "lost") view.needsCatchup = true;
    if (status === "live" && view.needsCatchup) {
      view.needsCatchup = false;
      refreshFromServer(Number.MAX_SAFE_INTEGER);
    }
  }

  function start() {
    window.GridDiagram.init($("diagram"), $("diagram-root"), select);
    bind();
    if (!GridAPI.token()) {
      setConnection("unauthorized");
      toast("Open the authenticated URL printed by Grid Studio.", true);
      return;
    }
    GridAPI.state().then(function (state) {
      setState(state);
      setConnection("live");
    }).catch(function (error) {
      toast(error.message || "Could not load state", true);
    });
    GridAPI.connect(function (event) {
      if (event && event.revision !== undefined) refreshFromServer(event.revision);
    }, connectionStatus);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start);
  } else {
    start();
  }
})();
