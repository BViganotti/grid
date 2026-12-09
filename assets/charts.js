/* Grid Studio charts: canvas only, no dependencies. */
(function () {
  "use strict";

  function surface(canvas, cssHeight) {
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const width = Math.max(320, Math.floor(rect.width || canvas.parentElement.clientWidth || 640));
    const height = cssHeight || 220;
    const dpr = Math.min(3, Math.max(1, window.devicePixelRatio || 1));
    canvas.width = Math.floor(width * dpr);
    canvas.height = Math.floor(height * dpr);
    canvas.style.height = height + "px";
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    return { ctx: ctx, width: width, height: height };
  }

  function frame(ctx, width, height, pad) {
    ctx.fillStyle = "#0a1014";
    ctx.fillRect(0, 0, width, height);
    ctx.strokeStyle = "#17262e";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i += 1) {
      const y = pad.top + ((height - pad.top - pad.bottom) * i) / 4;
      ctx.beginPath();
      ctx.moveTo(pad.left, y);
      ctx.lineTo(width - pad.right, y);
      ctx.stroke();
    }
    for (let i = 0; i <= 6; i += 1) {
      const x = pad.left + ((width - pad.left - pad.right) * i) / 6;
      ctx.beginPath();
      ctx.moveTo(x, pad.top);
      ctx.lineTo(x, height - pad.bottom);
      ctx.stroke();
    }
  }

  function empty(ctx, width, height, message) {
    ctx.fillStyle = "#53656d";
    ctx.font = "12px ui-monospace, Menlo, monospace";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(message, width / 2, height / 2);
  }

  function text(ctx, value, x, y, color, align) {
    ctx.fillStyle = color || "#7f939c";
    ctx.font = "10px ui-monospace, Menlo, monospace";
    ctx.textAlign = align || "left";
    ctx.textBaseline = "middle";
    ctx.fillText(value, x, y);
  }

  function drawFrequency(canvas, samples, nominal) {
    const surfaceInfo = surface(canvas, 220);
    if (!surfaceInfo) return;
    const ctx = surfaceInfo.ctx;
    const width = surfaceInfo.width;
    const height = surfaceInfo.height;
    const pad = { left: 52, right: 14, top: 14, bottom: 26 };
    if (!Array.isArray(samples) || samples.length < 2) {
      frame(ctx, width, height, pad);
      empty(ctx, width, height, "run a frequency study");
      return;
    }
    let min = Infinity;
    let max = -Infinity;
    let end = 0;
    samples.forEach(function (sample) {
      const value = Number(sample.frequency_hz);
      if (Number.isFinite(value)) {
        min = Math.min(min, value);
        max = Math.max(max, value);
      }
      end = Math.max(end, Number(sample.time_s) || 0);
    });
    if (!Number.isFinite(min) || !Number.isFinite(max)) {
      frame(ctx, width, height, pad);
      empty(ctx, width, height, "no finite frequency samples");
      return;
    }
    nominal = Number(nominal) || 50;
    const span = Math.max(0.08, (max - min) * 1.35);
    const centre = (max + min) / 2;
    const low = centre - span / 2;
    const high = centre + span / 2;
    frame(ctx, width, height, pad);
    const plotW = width - pad.left - pad.right;
    const plotH = height - pad.top - pad.bottom;
    function xOf(time) { return pad.left + (end <= 0 ? 0 : (Number(time) / end) * plotW); }
    function yOf(value) { return pad.top + plotH - ((value - low) / (high - low)) * plotH; }

    for (let i = 0; i <= 4; i += 1) {
      const value = high - ((high - low) * i) / 4;
      text(ctx, value.toFixed(3), pad.left - 8, pad.top + (plotH * i) / 4, "#53656d", "right");
    }
    text(ctx, "0 s", pad.left, height - 11, "#53656d", "left");
    text(ctx, end.toFixed(1) + " s", width - pad.right, height - 11, "#53656d", "right");

    const nominalY = yOf(nominal);
    if (nominalY >= pad.top && nominalY <= height - pad.bottom) {
      ctx.strokeStyle = "rgba(231,179,90,0.45)";
      ctx.setLineDash([5, 5]);
      ctx.beginPath();
      ctx.moveTo(pad.left, nominalY);
      ctx.lineTo(width - pad.right, nominalY);
      ctx.stroke();
      ctx.setLineDash([]);
      text(ctx, nominal.toFixed(1) + " Hz", width - pad.right - 4, nominalY - 9, "#e7b35a", "right");
    }

    const gradient = ctx.createLinearGradient(0, pad.top, 0, height - pad.bottom);
    gradient.addColorStop(0, "rgba(84,215,199,0.24)");
    gradient.addColorStop(1, "rgba(84,215,199,0.01)");
    ctx.beginPath();
    samples.forEach(function (sample, index) {
      const x = xOf(sample.time_s);
      const y = yOf(Number(sample.frequency_hz));
      if (index === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
    });
    const last = samples[samples.length - 1];
    ctx.lineTo(xOf(last.time_s), height - pad.bottom);
    ctx.lineTo(xOf(samples[0].time_s), height - pad.bottom);
    ctx.closePath();
    ctx.fillStyle = gradient;
    ctx.fill();

    ctx.beginPath();
    samples.forEach(function (sample, index) {
      const x = xOf(sample.time_s);
      const y = yOf(Number(sample.frequency_hz));
      if (index === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
    });
    ctx.strokeStyle = "#54d7c7";
    ctx.lineWidth = 1.8;
    ctx.lineJoin = "round";
    ctx.stroke();

    let nadir = samples[0];
    samples.forEach(function (sample) {
      if (Number(sample.frequency_hz) < Number(nadir.frequency_hz)) nadir = sample;
    });
    ctx.beginPath();
    ctx.arc(xOf(nadir.time_s), yOf(Number(nadir.frequency_hz)), 3, 0, Math.PI * 2);
    ctx.fillStyle = "#f06d64";
    ctx.fill();
  }

  function drawResidual(canvas, history) {
    const surfaceInfo = surface(canvas, 150);
    if (!surfaceInfo) return;
    const ctx = surfaceInfo.ctx;
    const width = surfaceInfo.width;
    const height = surfaceInfo.height;
    const pad = { left: 52, right: 14, top: 14, bottom: 24 };
    frame(ctx, width, height, pad);
    if (!Array.isArray(history) || history.length === 0) {
      empty(ctx, width, height, "no residual history");
      return;
    }
    const values = history.map(function (value) {
      const number = Number(value);
      return Number.isFinite(number) && number > 0 ? Math.log10(number) : -14;
    });
    let low = Math.min.apply(null, values);
    let high = Math.max.apply(null, values);
    if (high - low < 1) { low -= 0.5; high += 0.5; }
    const plotW = width - pad.left - pad.right;
    const plotH = height - pad.top - pad.bottom;
    function xOf(index) {
      return pad.left + (values.length <= 1 ? plotW / 2 : (index / (values.length - 1)) * plotW);
    }
    function yOf(value) {
      return pad.top + plotH - ((value - low) / (high - low)) * plotH;
    }
    const powers = [];
    for (let p = Math.ceil(low); p <= Math.floor(high); p += 1) {
      if (p >= -14 && p <= 4) powers.push(p);
    }
    powers.forEach(function (power) {
      const y = yOf(power);
      text(ctx, "1e" + power, pad.left - 8, y, "#53656d", "right");
      ctx.strokeStyle = power === -8 ? "rgba(231,179,90,0.35)" : "#17262e";
      ctx.beginPath();
      ctx.moveTo(pad.left, y);
      ctx.lineTo(width - pad.right, y);
      ctx.stroke();
    });
    ctx.beginPath();
    values.forEach(function (value, index) {
      const x = xOf(index);
      const y = yOf(value);
      if (index === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
    });
    ctx.strokeStyle = "#6fa8e8";
    ctx.lineWidth = 1.8;
    ctx.stroke();
    values.forEach(function (value, index) {
      ctx.beginPath();
      ctx.arc(xOf(index), yOf(value), 2.2, 0, Math.PI * 2);
      ctx.fillStyle = value <= Math.log10(1e-8) ? "#6fd18b" : "#6fa8e8";
      ctx.fill();
    });
    text(ctx, "iteration →", width - pad.right, height - 11, "#53656d", "right");
  }

  window.GridCharts = {
    drawFrequency: drawFrequency,
    drawResidual: drawResidual
  };
})();
