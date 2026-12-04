// 物種分佈地圖：讀 forest-app --species-census 的全地形普查（與 GPU 散佈同一套規則），
// 以 16 m 格子畫成 2D 地圖，可依層、種類、物種與環境範圍篩選。

const $ = (id) => document.getElementById(id);
const LAYERS = [["tree", "喬木"], ["understory", "林下"], ["groundcover", "地被"]];
// 各層密度上限（株/m²，species.rs layer_config）：優勢物種跨層比較時以「佔該層上限的比例」計分。
const LAYER_CAP = { tree: 0.027, understory: 3.0, groundcover: 7.5 };
const ENV = { height: 0, elevation: 1, moisture: 2, grassland: 3, tree_zone: 4, trail: 5 };

const state = {
  meta: null, counts: null, env: null, n: 0, plane: 0, shade: null,
  checked: new Set(), layers: new Set(LAYERS.map(([k]) => k)), kinds: new Set(),
  solo: null, view: { scale: 1, ox: 0, oy: 0 }, stats: null, smoothCache: new Map(),
};
const canvas = $("map");
const ctx = canvas.getContext("2d");
const off = document.createElement("canvas");
const offCtx = off.getContext("2d");

function status(text) { $("status").textContent = text || ""; }

// ---------- 色彩 ----------
function hsl(h, s, l) {
  const a = s * Math.min(l, 1 - l);
  const f = (n) => { const k = (n + h / 30) % 12; return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1)); };
  return [f(0) * 255, f(8) * 255, f(4) * 255];
}
function speciesColor(i, layer) {
  const l = layer === "tree" ? 0.40 : layer === "understory" ? 0.56 : 0.70;
  return hsl((i * 137.508) % 360, 0.72, l);
}
function ramp(stops, t) {
  t = Math.max(0, Math.min(1, t));
  const x = t * (stops.length - 1), i = Math.min(Math.floor(x), stops.length - 2), f = x - i;
  return [0, 1, 2].map((k) => stops[i][k] + (stops[i + 1][k] - stops[i][k]) * f);
}
const VIRIDIS = [[68, 1, 84], [59, 82, 139], [33, 145, 140], [94, 201, 98], [253, 231, 37]];
const ENV_RAMPS = {
  1: [[40, 90, 60], [120, 140, 70], [150, 120, 80], [200, 195, 190], [250, 250, 250]],
  2: [[140, 100, 60], [190, 180, 120], [90, 160, 170], [30, 80, 170]],
  3: [[45, 45, 45], [150, 140, 60], [240, 220, 120]],
  4: [[60, 50, 40], [70, 120, 60], [30, 160, 60]],
};
const rgb = (c) => `rgb(${c.map((v) => Math.round(v)).join(",")})`;

// ---------- 資料 ----------
async function loadManifests() {
  const list = await (await fetch("/api/manifests")).json();
  $("m-manifest").innerHTML = list.map((m) => `<option>${m}</option>`).join("");
}

async function load(force = false) {
  const m = $("m-manifest").value, base = Math.round(Number($("m-base").value) || 0);
  status(force ? "重新普查中…" : "載入普查（第一次需要約 15 秒）…");
  try {
    const res = await fetch(`/api/map/${m}/${base}${force ? "?force=1" : ""}`);
    if (!res.ok) throw new Error(await res.text());
    const meta = await res.json();
    const [counts, env] = await Promise.all(["counts", "env"].map((k) =>
      fetch(`/api/map/${m}/${base}/${k}`).then((r) => r.arrayBuffer())));
    state.meta = meta;
    state.n = meta.bins;
    state.plane = meta.bins * meta.bins;
    state.counts = new Uint16Array(counts);
    state.env = new Float32Array(env);
    state.meta.species.forEach((s, i) => {
      s.index = i;
      s.color = speciesColor(i, s.layer);
      s.label = s.bank_variant ? `${s.id}（溪岸）` : s.id;
    });
    state.checked = new Set(meta.species.map((s) => s.index));
    state.kinds = new Set(meta.species.map((s) => s.kind));
    state.solo = null;
    state.smoothCache = new Map();
    computeShade();
    buildFilters();
    resetRanges();
    off.width = off.height = state.n;
    fit();
    render();
    status("");
  } catch (e) {
    status(`載入失敗：${String(e.message || e).slice(0, 300)}`);
    console.error(e);
  }
}

function envAt(ch, p) { return state.env[ch * state.plane + p]; }

// 一個物種的每格株數，r > 0 時為 (2r+1)² 格的平均（分離式盒狀濾波，邊緣夾住）。
function speciesPlane(index, r) {
  const raw = state.counts.subarray(index * state.plane, (index + 1) * state.plane);
  if (r === 0) return raw;
  const key = `${index}:${r}`;
  let out = state.smoothCache.get(key);
  if (out) return out;
  const n = state.n, tmp = new Float32Array(state.plane);
  out = new Float32Array(state.plane);
  const w = 1 / (2 * r + 1);
  for (let y = 0; y < n; y++) {
    const row = y * n;
    let s = 0;
    for (let k = -r; k <= r; k++) s += raw[row + Math.min(n - 1, Math.max(0, k))];
    for (let x = 0; x < n; x++) {
      tmp[row + x] = s * w;
      s += raw[row + Math.min(n - 1, x + r + 1)] - raw[row + Math.max(0, x - r)];
    }
  }
  for (let x = 0; x < n; x++) {
    let s = 0;
    for (let k = -r; k <= r; k++) s += tmp[Math.min(n - 1, Math.max(0, k)) * n + x];
    for (let y = 0; y < n; y++) {
      out[y * n + x] = s * w;
      s += tmp[Math.min(n - 1, y + r + 1) * n + x] - tmp[Math.max(0, y - r) * n + x];
    }
  }
  state.smoothCache.set(key, out);
  return out;
}

function computeShade() {
  const { n } = state, bin = state.meta.bin_size, shade = new Float32Array(state.plane);
  const L = [-0.5, 0.5, 0.7], ll = Math.hypot(...L);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const h = (xx, yy) => envAt(ENV.height, Math.min(n - 1, Math.max(0, yy)) * n + Math.min(n - 1, Math.max(0, xx)));
    const dx = (h(x + 1, y) - h(x - 1, y)) / (2 * bin), dy = (h(x, y + 1) - h(x, y - 1)) / (2 * bin);
    const len = Math.hypot(dx, dy, 1);
    shade[y * n + x] = Math.max(0, (-dx * L[0] - dy * L[1] + L[2]) / (len * ll));
  }
  state.shade = shade;
}

// ---------- 篩選 UI ----------
function chip(container, value, label, checked, onChange) {
  const el = document.createElement("label");
  el.innerHTML = `<input type="checkbox" ${checked ? "checked" : ""}>${label}`;
  el.querySelector("input").addEventListener("change", (e) => onChange(e.target.checked));
  container.append(el);
}

function buildFilters() {
  const layers = $("m-layers"), kinds = $("m-kinds");
  layers.innerHTML = kinds.innerHTML = "";
  for (const [k, label] of LAYERS) chip(layers, k, label, state.layers.has(k), (on) => {
    on ? state.layers.add(k) : state.layers.delete(k); buildSpeciesList(); render();
  });
  const allKinds = [...new Set(state.meta.species.map((s) => s.kind))].sort();
  for (const k of allKinds) chip(kinds, k, k, state.kinds.has(k), (on) => {
    on ? state.kinds.add(k) : state.kinds.delete(k); buildSpeciesList(); render();
  });
  buildSpeciesList();
}

function visibleByGroup(s) { return state.layers.has(s.layer) && state.kinds.has(s.kind); }

function enabledSpecies() {
  if (state.solo !== null) return [state.meta.species[state.solo]];
  return state.meta.species.filter((s) => visibleByGroup(s) && state.checked.has(s.index) && s.total > 0);
}

function listedSpecies() {
  const q = $("m-search").value.trim().toLowerCase();
  const hide = $("s-hide-empty").checked;
  return state.meta.species.filter((s) => visibleByGroup(s) && (!hide || s.total > 0)
    && (!q || s.id.toLowerCase().includes(q) || s.kind.toLowerCase().includes(q)));
}

function fmt(n) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}k`;
  return String(n);
}

function buildSpeciesList() {
  const box = $("m-species");
  const list = listedSpecies();
  $("m-species-count").textContent = `（${list.length}／${state.meta.species.length}）`;
  box.innerHTML = "";
  const layerLabel = Object.fromEntries(LAYERS);
  for (const s of list) {
    const row = document.createElement("div");
    row.className = "sp" + (state.checked.has(s.index) ? "" : " off");
    row.innerHTML = `<input type="checkbox" ${state.checked.has(s.index) ? "checked" : ""}>
      <span class="sw" style="background:${rgb(s.color)}"></span>
      <span class="name${state.solo === s.index ? " solo" : ""}" title="${s.kind}；點一下只看這個物種">${s.label}</span>
      <span class="tag">${layerLabel[s.layer]} ${fmt(s.total)}</span>`;
    row.querySelector("input").addEventListener("change", (e) => {
      e.target.checked ? state.checked.add(s.index) : state.checked.delete(s.index);
      row.classList.toggle("off", !e.target.checked);
      render();
    });
    row.querySelector(".name").addEventListener("click", () => toggleSolo(s.index));
    box.append(row);
  }
}

function toggleSolo(i) {
  state.solo = state.solo === i ? null : i;
  buildSpeciesList();
  render();
}

const RANGE_INPUTS = [["f-elev-lo", "f-elev-hi", ENV.elevation], ["f-moist-lo", "f-moist-hi", ENV.moisture],
  ["f-grass-lo", "f-grass-hi", ENV.grassland]];
function resetRanges() {
  for (const [lo, hi, ch] of RANGE_INPUTS) {
    const e = state.meta.env[ch];
    const digits = ch === ENV.elevation ? 0 : 2;
    $(lo).value = (Math.floor(e.min * 10 ** digits) / 10 ** digits).toFixed(digits);
    $(hi).value = (Math.ceil(e.max * 10 ** digits) / 10 ** digits).toFixed(digits);
  }
}
function ranges() {
  return RANGE_INPUTS.map(([lo, hi, ch]) => [ch, Number($(lo).value), Number($(hi).value)]);
}

// ---------- 繪製 ----------
function render() {
  if (!state.meta) return;
  const { n, plane, shade } = state;
  const mode = document.querySelector("input[name=mode]:checked").value;
  const envCh = Number($("m-env").value);
  const alpha = Number($("m-alpha").value);
  const logScale = $("m-log").checked;
  const showTrail = $("m-trail").checked, showWater = $("m-water").checked;
  const binArea = state.meta.bin_size ** 2;
  const enabled = enabledSpecies();
  const radius = Number($("m-smooth").value);
  const planes = enabled.map((s) => speciesPlane(s.index, radius));
  const weights = enabled.map((s) => 1 / (LAYER_CAP[s.layer] * binArea));
  const rs = ranges();
  const inRange = new Uint8Array(plane);
  const value = new Float32Array(plane);
  const dominant = new Int16Array(plane).fill(-1);
  let vmax = 0, total = 0, area = 0;
  for (let p = 0; p < plane; p++) {
    let ok = 1;
    for (const [ch, lo, hi] of rs) { const v = envAt(ch, p); if (v < lo || v > hi) { ok = 0; break; } }
    inRange[p] = ok;
    if (!ok) continue;
    area++;
    let sum = 0, best = 0, bestI = -1, rich = 0;
    for (let k = 0; k < enabled.length; k++) {
      const c = planes[k][p];
      if (!c) continue;
      sum += c; rich++;
      const score = c * weights[k];
      if (score > best) { best = score; bestI = k; }
    }
    if (radius === 0) total += sum;
    else for (const sp of enabled) total += state.counts[sp.index * plane + p];
    dominant[p] = bestI;
    value[p] = mode === "richness" ? rich : sum / binArea;
    if (value[p] > vmax) vmax = value[p];
  }
  const img = offCtx.createImageData(n, n);
  const px = img.data;
  const domCount = new Float64Array(enabled.length);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const p = y * n + x, o = ((n - 1 - y) * n + x) * 4;
    const s = shade[p];
    let bg;
    if (envCh >= 0) {
      const e = state.meta.env[envCh];
      bg = ramp(ENV_RAMPS[envCh], (envAt(envCh, p) - e.min) / Math.max(e.max - e.min, 1e-6)).map((c) => c * (0.55 + 0.45 * s));
    } else {
      const g = 35 + 175 * s;
      bg = [g, g, g * 0.97];
    }
    let col = bg;
    if (!inRange[p]) {
      col = bg.map((c) => c * 0.35);
    } else if (value[p] > 0) {
      let fg;
      if (mode === "dominant") {
        fg = enabled[dominant[p]].color.map((c) => c * (0.6 + 0.4 * s));
        domCount[dominant[p]]++;
      } else {
        const t = logScale ? Math.log1p(value[p] * 20) / Math.log1p(vmax * 20) : value[p] / vmax;
        fg = ramp(VIRIDIS, t);
      }
      col = bg.map((c, k) => c * (1 - alpha) + fg[k] * alpha);
    }
    const tr = envAt(ENV.trail, p);
    if (showWater && tr < 0) col = [40, 110, 200];
    else if (showTrail && tr >= 0 && tr < 4) col = [255, 140, 40];
    px[o] = col[0]; px[o + 1] = col[1]; px[o + 2] = col[2]; px[o + 3] = 255;
  }
  offCtx.putImageData(img, 0, 0);
  state.stats = { enabled, domCount, vmax, total, area, mode, logScale };
  draw();
  legend();
  const km2 = area * binArea / 1e6;
  $("m-stats").innerHTML = `${enabled.length} 個物種${state.solo !== null ? "（單選）" : ""}｜範圍內 ${km2.toFixed(1)} km²<br>
    ${fmt(total)} 株，平均 ${(total / Math.max(area * binArea, 1)).toFixed(3)} 株/m²`;
}

function draw() {
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
  }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.fillStyle = "#101215";
  ctx.fillRect(0, 0, w, h);
  if (!state.meta) return;
  ctx.imageSmoothingEnabled = state.view.scale < 1;
  const { scale, ox, oy } = state.view;
  ctx.drawImage(off, ox, oy, state.n * scale, state.n * scale);
  // 1 km 比例尺
  const kmPx = 1000 / state.meta.bin_size * scale;
  ctx.fillStyle = "#e2e5e9"; ctx.fillRect(w - 24 - kmPx, h - 28, kmPx, 3);
  ctx.font = "12px system-ui"; ctx.fillText("1 km", w - 24 - kmPx, h - 34);
}

function legend() {
  const st = state.stats, box = $("m-legend");
  if (st.mode === "dominant") {
    const items = st.enabled.map((s, k) => [s, st.domCount[k]]).filter(([, c]) => c > 0)
      .sort((a, b) => b[1] - a[1]);
    const sum = items.reduce((a, [, c]) => a + c, 0) || 1;
    box.innerHTML = `<b>優勢物種</b>（佔該層密度上限比例最高者）<br>` + items.slice(0, 30).map(([s, c]) =>
      `<div class="item" data-i="${s.index}"><span class="sw" style="display:inline-block;width:11px;height:11px;border-radius:2px;background:${rgb(s.color)}"></span>${s.label}<span style="margin-left:auto;color:var(--dim)">${(100 * c / sum).toFixed(1)}%</span></div>`).join("")
      + (items.length > 30 ? `<div style="color:var(--dim)">…另 ${items.length - 30} 種</div>` : "");
    box.querySelectorAll(".item").forEach((el) => el.addEventListener("click", () => toggleSolo(Number(el.dataset.i))));
  } else {
    const unit = st.mode === "density" ? "株/m²（所選合計）" : "物種數";
    const stops = VIRIDIS.map((c, i) => `${rgb(c)} ${(100 * i / (VIRIDIS.length - 1)).toFixed(0)}%`).join(",");
    const tick = (t) => {
      const v = st.mode === "density" && st.logScale ? Math.expm1(t * Math.log1p(st.vmax * 20)) / 20 : t * st.vmax;
      return st.mode === "richness" ? Math.round(v) : v < 0.1 ? v.toFixed(3) : v.toFixed(2);
    };
    box.innerHTML = `<b>${unit}</b>${st.mode === "density" && st.logScale ? "（對數）" : ""}
      <div class="bar" style="background:linear-gradient(90deg,${stops})"></div>
      <div class="ticks"><span>${tick(0)}</span><span>${tick(0.5)}</span><span>${tick(1)}</span></div>`;
  }
}

// ---------- 互動 ----------
function fit() {
  const w = canvas.clientWidth, h = canvas.clientHeight;
  const scale = Math.min(w, h) / state.n * 0.96;
  state.view = { scale, ox: (w - state.n * scale) / 2, oy: (h - state.n * scale) / 2 };
}

let drag = null;
canvas.addEventListener("mousedown", (e) => { drag = { x: e.clientX, y: e.clientY, ox: state.view.ox, oy: state.view.oy }; canvas.classList.add("dragging"); });
window.addEventListener("mouseup", () => { drag = null; canvas.classList.remove("dragging"); });
window.addEventListener("mousemove", (e) => {
  if (drag) {
    state.view.ox = drag.ox + e.clientX - drag.x;
    state.view.oy = drag.oy + e.clientY - drag.y;
    draw();
  }
});
canvas.addEventListener("wheel", (e) => {
  e.preventDefault();
  const r = canvas.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top;
  const k = Math.exp(-e.deltaY * 0.0015), v = state.view;
  const scale = Math.max(0.2, Math.min(v.scale * k, 80));
  v.ox = mx - (mx - v.ox) * scale / v.scale;
  v.oy = my - (my - v.oy) * scale / v.scale;
  v.scale = scale;
  draw();
}, { passive: false });
canvas.addEventListener("dblclick", () => { fit(); draw(); });
canvas.addEventListener("mouseleave", () => { $("m-tip").style.display = "none"; });
canvas.addEventListener("mousemove", (e) => {
  const tip = $("m-tip");
  if (!state.meta || drag) { tip.style.display = "none"; return; }
  const r = canvas.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top;
  const bx = Math.floor((mx - state.view.ox) / state.view.scale);
  const row = Math.floor((my - state.view.oy) / state.view.scale);
  const n = state.n, by = n - 1 - row;
  if (bx < 0 || by < 0 || bx >= n || by >= n) { tip.style.display = "none"; return; }
  const p = by * n + bx, bin = state.meta.bin_size, binArea = bin * bin;
  const enabled = new Set(enabledSpecies().map((s) => s.index));
  const here = state.meta.species.map((s) => [s, state.counts[s.index * state.plane + p]])
    .filter(([, c]) => c > 0).sort((a, b) => b[1] - a[1]);
  const tr = envAt(ENV.trail, p);
  tip.innerHTML = `<b>x ${((bx + 0.5) * bin).toFixed(0)}, y ${((by + 0.5) * bin).toFixed(0)} m</b>（${bin} m 格）<br>
    等效海拔 ${envAt(ENV.elevation, p).toFixed(0)} m｜濕度 ${envAt(ENV.moisture, p).toFixed(2)}<br>
    草坡 ${envAt(ENV.grassland, p).toFixed(2)}｜喬木帶 ${envAt(ENV.tree_zone, p).toFixed(2)}｜${tr < 0 ? `水深 ${(-tr).toFixed(2)} m` : `距步道 ${tr.toFixed(0)} m`}
    <table>${here.slice(0, 14).map(([s, c]) => `<tr class="${enabled.has(s.index) ? "" : "off"}"><td><span style="display:inline-block;width:9px;height:9px;border-radius:2px;background:${rgb(s.color)}"></span> ${s.label}</td><td class="n">${c}</td><td class="n">${(c / binArea).toFixed(3)}/m²</td></tr>`).join("")}
    ${here.length > 14 ? `<tr><td colspan="3">…另 ${here.length - 14} 種</td></tr>` : ""}${here.length ? "" : "<tr><td>（沒有植物）</td></tr>"}</table>`;
  tip.style.display = "block";
  const main = $("map-main").getBoundingClientRect();
  const left = Math.min(mx + 16, main.width - tip.offsetWidth - 8);
  const top = Math.min(my + 16, main.height - tip.offsetHeight - 8);
  tip.style.left = `${Math.max(8, left)}px`;
  tip.style.top = `${Math.max(8, top)}px`;
});
window.addEventListener("resize", () => draw());

$("m-load").addEventListener("click", () => load(false));
$("m-regen").addEventListener("click", () => load(true));
for (const id of ["m-env", "m-alpha", "m-log", "m-trail", "m-water", "m-smooth"]) $(id).addEventListener("input", render);
document.querySelectorAll("input[name=mode]").forEach((el) => el.addEventListener("change", render));
for (const [lo, hi] of RANGE_INPUTS) for (const id of [lo, hi]) $(id).addEventListener("change", render);
$("f-reset").addEventListener("click", () => { resetRanges(); render(); });
$("m-search").addEventListener("input", buildSpeciesList);
$("s-hide-empty").addEventListener("change", buildSpeciesList);
$("s-all").addEventListener("click", () => { listedSpecies().forEach((s) => state.checked.add(s.index)); state.solo = null; buildSpeciesList(); render(); });
$("s-none").addEventListener("click", () => { listedSpecies().forEach((s) => state.checked.delete(s.index)); state.solo = null; buildSpeciesList(); render(); });
$("s-invert").addEventListener("click", () => {
  listedSpecies().forEach((s) => state.checked.has(s.index) ? state.checked.delete(s.index) : state.checked.add(s.index));
  state.solo = null; buildSpeciesList(); render();
});

await loadManifests();
draw();
load(false);
