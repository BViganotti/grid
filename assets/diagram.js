/* Grid Studio one-line diagram. Builds SVG with DOM APIs only. */
(function () {
  "use strict";
  const NS = "http://www.w3.org/2000/svg";
  const WIDTH = 1000;
  const HEIGHT = 560;
  let svg = null;
  let root = null;
  let selectHandler = null;
  let currentState = null;
  let selected = null;

  function make(tag, attrs, parent) {
    const node = document.createElementNS(NS, tag);
    if (attrs) {
      Object.keys(attrs).forEach(function (key) {
        if (attrs[key] !== null && attrs[key] !== undefined) {
          node.setAttribute(key, String(attrs[key]));
        }
      });
    }
    if (parent) parent.appendChild(node);
    return node;
  }

  function label(parent, x, y, value, cls, anchor) {
    const node = make("text", { x: x, y: y, class: cls || "", "text-anchor": anchor || "middle" }, parent);
    node.textContent = value;
    return node;
  }

  function idOf(value) { return Number(value); }

  function shortName(name, length) {
    if (!name) return "?";
    const max = length || 18;
    return name.length > max ? name.slice(0, max - 1) + "…" : name;
  }

  function fmt(value, digits) {
    if (!Number.isFinite(Number(value))) return "—";
    return Number(value).toFixed(digits === undefined ? 2 : digits);
  }

  function init(svgElement, rootElement, onSelect) {
    svg = svgElement;
    root = rootElement;
    selectHandler = onSelect;
    if (svg) {
      svg.setAttribute("viewBox", "0 0 " + WIDTH + " " + HEIGHT);
      svg.setAttribute("preserveAspectRatio", "xMidYMid meet");
    }
  }

  function resetView() {
    if (svg) svg.setAttribute("viewBox", "0 0 " + WIDTH + " " + HEIGHT);
  }

  function layout(buses) {
    const positions = new Map();
    const count = buses.length || 1;
    buses.forEach(function (bus, index) {
      let fx;
      let fy;
      if (Number.isFinite(Number(bus.x)) && Number.isFinite(Number(bus.y))) {
        fx = Number(bus.x);
        fy = Number(bus.y);
      } else {
        const angle = (Math.PI * 2 * index) / count - Math.PI / 2;
        fx = 0.5 + 0.37 * Math.cos(angle);
        fy = 0.5 + 0.34 * Math.sin(angle);
      }
      fx = Math.max(0.06, Math.min(0.94, fx));
      fy = Math.max(0.08, Math.min(0.92, fy));
      positions.set(idOf(bus.id), {
        x: 62 + fx * (WIDTH - 124),
        y: 52 + fy * (HEIGHT - 104)
      });
    });
    return positions;
  }

  function busVoltageMap(solve) {
    const map = new Map();
    if (solve && Array.isArray(solve.buses)) {
      solve.buses.forEach(function (entry) { map.set(idOf(entry.bus), entry); });
    }
    return map;
  }

  function flowMap(flows) {
    const map = new Map();
    if (flows && Array.isArray(flows.branches)) {
      flows.branches.forEach(function (entry) {
        if (entry.branch) map.set(entry.branch.kind + ":" + idOf(entry.branch.id), entry);
      });
    }
    return map;
  }

  function voltageClass(value, bus) {
    if (!Number.isFinite(value)) return "ok";
    const min = Number(bus.vmin);
    const max = Number(bus.vmax);
    if (value < min || value > max) return "bad";
    const margin = Math.min(value - min, max - value);
    return margin < 0.02 ? "warn" : "ok";
  }

  function select(target) {
    selected = target;
    if (selectHandler) selectHandler(target);
    if (currentState) render(currentState, target);
  }

  function clickable(node, target) {
    node.style.cursor = "pointer";
    node.addEventListener("click", function (event) {
      event.stopPropagation();
      select(target);
    });
  }

  function branchLabel(parent, x, y, value, bad) {
    const node = label(parent, x, y, value, "branch-label" + (bad ? " bad" : ""));
    node.setAttribute("paint-order", "stroke");
    node.setAttribute("stroke", "#0a1014");
    node.setAttribute("stroke-width", "3");
    return node;
  }

  function drawBrush(rootNode) {
    make("rect", {
      x: 0, y: 0, width: WIDTH, height: HEIGHT,
      fill: "#0a1014"
    }, rootNode);
    const defs = make("defs", {}, rootNode);
    const pattern = make("pattern", {
      id: "grid-pattern", width: 40, height: 40, patternUnits: "userSpaceOnUse"
    }, defs);
    make("path", {
      d: "M 40 0 L 0 0 0 40",
      fill: "none",
      stroke: "#122028",
      "stroke-width": 1
    }, pattern);
    make("rect", {
      x: 0, y: 0, width: WIDTH, height: HEIGHT,
      fill: "url(#grid-pattern)"
    }, rootNode);
  }

  function drawBranches(network, positions, voltage, flows, rootNode) {
    const pairCounts = new Map();
    const lines = Array.isArray(network.lines) ? network.lines : [];
    const transformers = Array.isArray(network.transformers) ? network.transformers : [];

    function pairKey(from, to) {
      return Math.min(from, to) + "-" + Math.max(from, to);
    }

    function geometry(branch, kind) {
      const from = positions.get(idOf(branch.from));
      const to = positions.get(idOf(branch.to));
      if (!from || !to) return null;
      const key = pairKey(idOf(branch.from), idOf(branch.to));
      const slot = pairCounts.get(key) || 0;
      pairCounts.set(key, slot + 1);
      const dx = to.x - from.x;
      const dy = to.y - from.y;
      const length = Math.hypot(dx, dy) || 1;
      const ux = dx / length;
      const uy = dy / length;
      const px = -uy;
      const py = ux;
      const offset = (slot - 0.5) * 10;
      const start = { x: from.x + ux * 30 + px * offset, y: from.y + uy * 30 + py * offset };
      const end = { x: to.x - ux * 30 + px * offset, y: to.y - uy * 30 + py * offset };
      const mid = { x: (start.x + end.x) / 2, y: (start.y + end.y) / 2 };
      return { from: start, to: end, mid: mid, ux: ux, uy: uy, px: px, py: py, kind: kind };
    }

    function drawLine(branch, kind, flow, parent) {
      const geo = geometry(branch, kind);
      if (!geo) return;
      const open = branch.status === "open";
      const loading = flow ? Number(flow.loading_percent) : 0;
      let cls = "branch " + (open ? "open" : loading > 100 ? "over" : loading > 80 ? "hot" : "closed");
      const group = make("g", {}, parent);
      const base = make("line", {
        x1: geo.from.x, y1: geo.from.y, x2: geo.to.x, y2: geo.to.y,
        class: cls
      }, group);
      if (kind === "transformer") {
        const mx = geo.mid.x;
        const my = geo.mid.y;
        const r = 7;
        make("circle", { cx: mx - geo.ux * r, cy: my - geo.uy * r, r: r, class: "xfmr" + (open ? " open" : "") }, group);
        make("circle", { cx: mx + geo.ux * r, cy: my + geo.uy * r, r: r, class: "xfmr" + (open ? " open" : "") }, group);
      }
      const hit = make("line", {
        x1: geo.from.x, y1: geo.from.y, x2: geo.to.x, y2: geo.to.y,
        class: "branch hit"
      }, group);
      hit.style.pointerEvents = "stroke";
      clickable(hit, { kind: kind, id: idOf(branch.id) });
      const target = { kind: kind, id: idOf(branch.id) };
      if (selected && selected.kind === target.kind && Number(selected.id) === target.id) {
        make("line", {
          x1: geo.from.x, y1: geo.from.y, x2: geo.to.x, y2: geo.to.y,
          stroke: "#54d7c7", "stroke-width": 7, "stroke-opacity": 0.28, "stroke-linecap": "round"
        }, group);
      }
      const title = make("title", {}, base);
      title.textContent = branch.name + (open ? " (open)" : flow ? " — " + fmt(flow.loading_percent, 1) + "% loaded" : "");
      const offset = 14;
      const lx = geo.mid.x + geo.px * offset;
      const ly = geo.mid.y + geo.py * offset;
      const text = open
        ? shortName(branch.name, 14) + " OPEN"
        : shortName(branch.name, 14) + (flow ? " " + fmt(flow.loading_percent, 0) + "%" : "");
      const labelNode = branchLabel(group, lx, ly, text, loading > 100);
      labelNode.setAttribute("text-anchor", "middle");
      if (flow && !open) {
        const power = label(group, lx, ly + 11, fmt(flow.p_from_mw, 1) + " MW", "branch-label");
        power.setAttribute("stroke", "#0a1014");
        power.setAttribute("stroke-width", "3");
        power.setAttribute("paint-order", "stroke");
      }
      return group;
    }

    lines.forEach(function (line) {
      drawLine(line, "line", flows.get("line:" + idOf(line.id)), rootNode);
    });
    transformers.forEach(function (transformer) {
      drawLine(transformer, "transformer", flows.get("transformer:" + idOf(transformer.id)), rootNode);
    });
  }

  function drawBuses(network, positions, voltage, rootNode) {
    const buses = Array.isArray(network.buses) ? network.buses : [];
    buses.forEach(function (bus) {
      const point = positions.get(idOf(bus.id));
      if (!point) return;
      const solved = voltage.get(idOf(bus.id));
      const vm = solved ? Number(solved.vm_pu) : 1.0;
      const cls = voltageClass(vm, bus);
      const group = make("g", {}, rootNode);
      make("line", {
        x1: point.x - 30, y1: point.y, x2: point.x + 30, y2: point.y,
        class: "busbar " + cls
      }, group);
      if (bus.kind === "slack") {
        make("rect", {
          x: point.x - 40, y: point.y - 7, width: 8, height: 14, class: "slack-mark"
        }, group);
      }
      label(group, point.x, point.y - 13, shortName(bus.name, 16), "bus-label");
      const valueText = solved
        ? fmt(vm, 3) + " pu  " + fmt(solved.va_deg, 1) + "°"
        : fmt(bus.vm_setpoint, 3) + " pu";
      label(group, point.x, point.y + 22, valueText, "bus-voltage");
      make("rect", {
        x: point.x - 40, y: point.y - 26, width: 80, height: 52, fill: "transparent"
      }, group);
      const title = make("title", {}, group);
      title.textContent = bus.name + " · " + bus.kv + " kV · " + bus.kind;
      clickable(group, { kind: "bus", id: idOf(bus.id) });
      if (selected && selected.kind === "bus" && Number(selected.id) === idOf(bus.id)) {
        make("rect", {
          x: point.x - 38, y: point.y - 22, width: 76, height: 44, rx: 8,
          class: "selection-ring"
        }, group);
      }
    });
  }

  function drawGenerators(network, positions, rootNode) {
    const generators = Array.isArray(network.generators) ? network.generators : [];
    const slots = new Map();
    generators.forEach(function (generator) {
      const bus = positions.get(idOf(generator.bus));
      if (!bus) return;
      const slot = slots.get(idOf(generator.bus)) || 0;
      slots.set(idOf(generator.bus), slot + 1);
      const x = bus.x + (slot - 0.5) * 44;
      const y = bus.y - 58;
      const group = make("g", { class: "gen-symbol" }, rootNode);
      make("line", { x1: bus.x, y1: bus.y - 7, x2: x, y2: y + 13, class: "stub" }, group);
      make("circle", {
        cx: x, cy: y, r: 13,
        class: "gen-body" + (generator.in_service ? "" : " off")
      }, group);
      label(group, x, y + 4, "G", "gen-text");
      label(group, x, y - 18, shortName(generator.name, 12), "bus-voltage");
      if (generator.in_service) {
        label(group, x, y + 27, fmt(generator.p_mw, 0) + " MW", "bus-voltage");
      } else {
        label(group, x, y + 27, "OFF", "bus-voltage");
      }
      const title = make("title", {}, group);
      title.textContent = generator.name + " · " + fmt(generator.pmax_mw, 0) + " MW max";
      clickable(group, { kind: "generator", id: idOf(generator.id) });
      if (selected && selected.kind === "generator" && Number(selected.id) === idOf(generator.id)) {
        make("circle", { cx: x, cy: y, r: 18, class: "selection-ring" }, group);
      }
    });
  }

  function drawLoads(network, positions, rootNode) {
    const loads = Array.isArray(network.loads) ? network.loads : [];
    const slots = new Map();
    loads.forEach(function (load) {
      const bus = positions.get(idOf(load.bus));
      if (!bus) return;
      const slot = slots.get(idOf(load.bus)) || 0;
      slots.set(idOf(load.bus), slot + 1);
      const x = bus.x + (slot - 0.5) * 42;
      const y = bus.y + 58;
      const group = make("g", { class: "load-symbol" }, rootNode);
      make("line", { x1: bus.x, y1: bus.y + 7, x2: x, y2: y - 11, class: "stub" }, group);
      make("polygon", {
        points: (x - 11) + "," + (y - 10) + " " + (x + 11) + "," + (y - 10) + " " + x + "," + (y + 8),
        class: "load-body",
        opacity: load.in_service ? "1" : "0.4"
      }, group);
      label(group, x, y + 22, load.in_service ? fmt(load.p_mw, 0) + " MW" : "OFF", "load-text");
      const title = make("title", {}, group);
      title.textContent = load.name + " · " + fmt(load.p_mw, 1) + " MW / " + fmt(load.q_mvar, 1) + " MVAr";
      clickable(group, { kind: "load", id: idOf(load.id) });
      if (selected && selected.kind === "load" && Number(selected.id) === idOf(load.id)) {
        make("polygon", {
          points: (x - 16) + "," + (y - 15) + " " + (x + 16) + "," + (y - 15) + " " + x + "," + (y + 14),
          class: "selection-ring"
        }, group);
      }
    });
  }

  function drawCaption(network, solve, rootNode) {
    const text = label(rootNode, 16, HEIGHT - 12, "", "diagram-caption", "start");
    const status = solve ? solve.status : "no solve";
    const count = (network.buses || []).length + " buses · " +
      ((network.lines || []).length) + " lines · " +
      ((network.transformers || []).length) + " transformers · " + status;
    text.textContent = count;
  }

  function render(state, selection) {
    currentState = state;
    if (selection !== undefined) selected = selection;
    if (!root || !svg || !state || !state.network) return false;
    root.textContent = "";
    const network = state.network;
    if (!Array.isArray(network.buses) || network.buses.length === 0) return false;
    const positions = layout(network.buses);
    const voltage = busVoltageMap(state.solve);
    const flows = flowMap(state.flows);
    drawBrush(root);
    drawBranches(network, positions, voltage, flows, root);
    drawBuses(network, positions, voltage, root);
    drawGenerators(network, positions, root);
    drawLoads(network, positions, root);
    drawCaption(network, state.solve, root);
    return true;
  }

  window.GridDiagram = {
    init: init,
    render: render,
    resetView: resetView,
    layout: layout
  };
})();
