// forust LOD 檢視器（WebGL2，無外部相依）。
// 幾何、誤差與內部實例來自 lod_export（＝執行期的 VegLibraryData）；選級邏輯在 lod.js。
// 著色是簡化版（單一太陽 + 半球環境光），不是引擎的畫面；這裡要看的是幾何與切換距離。
import { LAYER_TREE, assetRecord, evaluate, layerLodBudget } from './lod.js';

const $ = (id) => document.getElementById(id);
const canvas = $('view');
const gl = canvas.getContext('webgl2', { antialias: true, powerPreference: 'high-performance' });
const statusEl = $('status');
function setStatus(text, error = false) {
  statusEl.textContent = text;
  statusEl.classList.toggle('error', error);
}
if (!gl) {
  setStatus('這個瀏覽器不支援 WebGL2', true);
  throw new Error('WebGL2 unavailable');
}
const bptc = gl.getExtension('EXT_texture_compression_bptc');
const aniso = gl.getExtension('EXT_texture_filter_anisotropic');

// 與 frame_bindings.wgsl 的 debug_lod_color 相同的調色盤；voxel 另給一色。
const LEVEL_COLORS = [
  [0.1, 1.0, 0.15], [0.35, 0.9, 0.1], [0.9, 0.9, 0.1], [1.0, 0.45, 0.05],
  [1.0, 0.1, 0.05], [0.85, 0.05, 0.4], [0.5, 0.1, 1.0], [0.15, 0.7, 1.0],
];
const VOXEL_COLOR = [0.75, 0.95, 1.0];
const CULLED_COLOR = [0.25, 0.27, 0.28];
const css = (c) => `rgb(${c.map((v) => Math.round(255 * Math.pow(v, 1 / 2.2))).join(',')})`;

// ---------------------------------------------------------------- 數學
function normalize(v) {
  const l = Math.hypot(v[0], v[1], v[2]) || 1;
  return [v[0] / l, v[1] / l, v[2] / l];
}
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
function perspective(fovY, aspect, near, far) {
  const f = 1 / Math.tan(fovY / 2);
  return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1,
          0, 0, (2 * far * near) / (near - far), 0];
}
function viewMatrix(p, f) {
  const r = normalize(cross(f, [0, 0, 1]));
  const u = cross(r, f);
  return [r[0], u[0], -f[0], 0, r[1], u[1], -f[1], 0, r[2], u[2], -f[2], 0,
          -dot(r, p), -dot(u, p), dot(f, p), 1];
}
function multiply(a, b) {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      let s = 0;
      for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
      o[c * 4 + r] = s;
    }
  }
  return o;
}

// ---------------------------------------------------------------- shader
const DITHER = `
float noise(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))); }`;
const SHADE = `
uniform vec3 uSun;
uniform vec2 uLight; // x: 直射光強度, y: 1=打光 / 0=無光(原色)
vec3 shade(vec3 albedo, vec3 n, float leaf) {
  if (uLight.y < 0.5) return pow(albedo / (1.0 + albedo), vec3(1.0 / 2.2));
  float d = dot(n, uSun);
  float direct = mix(max(d, 0.0), max(d * 0.8 + 0.2, 0.0) + 0.35 * max(-d, 0.0) + 0.12, leaf);
  vec3 ambient = mix(vec3(0.16, 0.16, 0.18), vec3(0.42, 0.48, 0.58), n.z * 0.5 + 0.5);
  vec3 c = albedo * (vec3(2.6, 2.5, 2.3) * direct * uLight.x + ambient);
  c = c / (1.0 + c);
  return pow(c, vec3(1.0 / 2.2));
}`;

const MESH_VS = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec2 aOct;
layout(location=2) in vec2 aUv;
layout(location=3) in mat4 aInner;
uniform mat4 uViewProj;
uniform float uScale;
out vec3 vNormal;
out vec2 vUv;
vec3 decodeOct(vec2 e) {
  vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
  float t = max(-n.z, 0.0);
  n.x += n.x >= 0.0 ? -t : t;
  n.y += n.y >= 0.0 ? -t : t;
  return normalize(n);
}
void main() {
  vec4 p = aInner * vec4(aPos, 1.0);
  vNormal = mat3(aInner) * decodeOct(aOct);
  vUv = aUv;
  gl_Position = uViewProj * vec4(p.xyz * uScale, 1.0);
}`;

const MESH_FS = `#version 300 es
precision highp float;
in vec3 vNormal;
in vec2 vUv;
uniform sampler2D uTex;
uniform vec4 uBase;
uniform vec4 uMaterial;   // x alpha cutoff（0 = 不做 alpha test）、y 葉片、z 有貼圖、w 線框
uniform vec4 uFade;       // x coarse、y 模式（0 全畫／1 淡入／2 淡出）、z 幾何→voxel、w 可見度
uniform vec4 uTint;       // rgb LOD 色、a 強度
out vec4 oColor;
${DITHER}
${SHADE}
void main() {
  if (uMaterial.w > 0.5) { oColor = vec4(mix(uTint.rgb, vec3(1.0), 0.35), 1.0); return; }
  // 與 veg_draw.wgsl 的 temporal_coverage 相同的保留條件（這裡沒有 TAA 抖動）。
  float n = noise(gl_FragCoord.xy);
  float n2 = noise(gl_FragCoord.xy + vec2(313.0, 211.0));
  if (uFade.w < 1.0 && n >= uFade.w) discard;
  if (uFade.y > 1.5) { if (uFade.x >= 0.99999 || (uFade.x > 0.0 && n2 < uFade.x)) discard; }
  else if (uFade.y > 0.5) { if (uFade.x <= 0.0 || n2 >= uFade.x) discard; }
  if (uMaterial.y > 0.5 && uFade.z > 0.0) { if (uFade.z >= 1.0 || n < uFade.z) discard; }
  vec4 base = uBase;
  if (uMaterial.z > 0.5) {
    base *= texture(uTex, vUv);
    if (uMaterial.x > 0.0 && base.a < uMaterial.x) discard;
  }
  vec3 normal = normalize(vNormal);
  if (!gl_FrontFacing) normal = -normal;
  vec3 albedo = mix(base.rgb, uTint.rgb * (0.35 + 0.65 * dot(base.rgb, vec3(0.3, 0.6, 0.1)) * 3.0), uTint.a);
  oColor = vec4(shade(albedo, normal, uMaterial.y), 1.0);
}`;

const VOXEL_VS = `#version 300 es
uniform mat4 uViewProj;
uniform vec3 uMin;
uniform vec3 uMax;
uniform float uScale;
out vec3 vLocal;
void main() {
  int i = gl_VertexID;
  vec3 corner = vec3(float(i & 1), float((i >> 1) & 1), float((i >> 2) & 1));
  vLocal = mix(uMin, uMax, corner);
  gl_Position = uViewProj * vec4(vLocal * uScale, 1.0);
}`;

// veg_voxel.wgsl 的 fs_voxel：同樣的步長、密度換算與 0.25／0.7 門檻。
const VOXEL_FS = `#version 300 es
precision highp float;
precision highp sampler3D;
in vec3 vLocal;
uniform sampler3D uVolume;
uniform mat4 uViewProj;
uniform vec3 uMin;
uniform vec3 uMax;
uniform vec3 uCam;
uniform float uScale;
uniform vec4 uFade;
uniform vec4 uTint;
out vec4 oColor;
${DITHER}
${SHADE}
vec3 safeNormal(vec3 v) { return dot(v, v) < 1e-10 ? vec3(0.0, 0.0, 1.0) : normalize(v); }
void main() {
  float n = noise(gl_FragCoord.xy);
  if (uFade.w < 1.0 && n >= uFade.w) discard;
  if (uFade.z < 1.0 && n >= uFade.z) discard;
  vec3 extent = uMax - uMin;
  vec3 ray = normalize(vLocal - uCam);
  vec3 inv = 1.0 / (sign(ray) * max(abs(ray), vec3(1e-6)) + vec3(1e-20));
  vec3 t0 = (uMin - uCam) * inv;
  vec3 t1 = (uMax - uCam) * inv;
  vec3 tn = min(t0, t1);
  vec3 tf = max(t0, t1);
  float entry = max(max(tn.x, tn.y), tn.z);
  float leave = min(min(tf.x, tf.y), tf.z);
  if (leave <= max(entry, 0.0)) discard;
  // 只在射線進入的那一面著色（相機在盒內時不畫，與執行期丟棄背面相同）。
  if (entry <= 0.0 || length(vLocal - uCam) > 0.5 * (entry + leave)) discard;
  vec3 dims = vec3(textureSize(uVolume, 0));
  vec3 cell = extent / dims;
  float stride = 0.85 / max(max(abs(ray.x) / cell.x, abs(ray.y) / cell.y), abs(ray.z) / cell.z);
  float t = entry + 0.5 * stride;
  float opacity = 0.0;
  float hit = t;
  vec3 color = vec3(0.0);
  for (int i = 0; i < 128; i++) {
    if (t >= leave || opacity >= 0.7) break;
    vec3 uv = (uCam + ray * t - uMin) / extent;
    vec4 s = texelFetch(uVolume, clamp(ivec3(uv * dims), ivec3(0), ivec3(dims) - 1), 0);
    float weight = (1.0 - opacity) * (1.0 - exp(-s.a * 2.5));
    if (opacity < 0.25) hit = t;
    color += s.rgb * weight;
    opacity += weight;
    t += stride;
  }
  if (opacity < 0.25) discard;
  vec3 local = uCam + ray * hit;
  vec3 uv = clamp((local - uMin) / extent, 0.0, 1.0);
  vec3 e = 1.0 / dims;
  vec3 gradient = vec3(
    texture(uVolume, uv + vec3(e.x, 0, 0)).a - texture(uVolume, uv - vec3(e.x, 0, 0)).a,
    texture(uVolume, uv + vec3(0, e.y, 0)).a - texture(uVolume, uv - vec3(0, e.y, 0)).a,
    texture(uVolume, uv + vec3(0, 0, e.z)).a - texture(uVolume, uv - vec3(0, 0, e.z)).a);
  vec3 radial = (local - (uMin + uMax) * 0.5) / max(extent * 0.5, vec3(0.01));
  vec3 normal = safeNormal(-gradient + safeNormal(radial + vec3(0.0, 0.0, 0.1)) * 0.3);
  vec3 albedo = color / max(opacity, 1e-4);
  float hi = max(max(albedo.r, albedo.g), albedo.b);
  float lo = min(min(albedo.r, albedo.g), albedo.b);
  if (lo > 0.35 && hi - lo < 0.15) albedo = vec3(0.055, 0.130, 0.018);
  albedo *= vec3(2.12, 1.81, 0.86) * mix(0.62, 1.22, smoothstep(0.05, 0.95, uv.z));
  albedo = mix(albedo, uTint.rgb * 0.6, uTint.a);
  oColor = vec4(shade(albedo, normal, 1.0), 1.0);
  vec4 clip = uViewProj * vec4(local * uScale, 1.0);
  gl_FragDepth = clip.z / clip.w * 0.5 + 0.5;
}`;

const GRID_VS = `#version 300 es
uniform mat4 uViewProj;
out vec2 vWorld;
void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1)) * 2.0 - 1.0;
  vWorld = corner * 6000.0;
  gl_Position = uViewProj * vec4(vWorld, 0.0, 1.0);
}`;
const GRID_FS = `#version 300 es
precision highp float;
in vec2 vWorld;
uniform vec3 uCam;
out vec4 oColor;
float grid(float size) {
  vec2 p = vWorld / size;
  vec2 g = abs(fract(p - 0.5) - 0.5) / fwidth(p);
  return 1.0 - min(min(g.x, g.y), 1.0);
}
void main() {
  float d = length(vec3(vWorld, 0.0) - uCam);
  vec3 c = vec3(0.300, 0.305, 0.300);
  c = mix(c, vec3(0.360, 0.366, 0.362), grid(1.0) * (1.0 - smoothstep(25.0, 70.0, d)));
  c = mix(c, vec3(0.430, 0.438, 0.434), grid(10.0) * (1.0 - smoothstep(250.0, 700.0, d)));
  c = mix(c, vec3(0.520, 0.530, 0.526), grid(100.0) * (1.0 - smoothstep(2500.0, 5500.0, d)));
  c = mix(c, vec3(0.43, 0.45, 0.48), smoothstep(1500.0, 6000.0, d));
  oColor = vec4(c, 1.0);
}`;

function program(vs, fs) {
  const p = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, source);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
  const uniforms = {};
  const count = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS);
  for (let i = 0; i < count; i++) {
    const name = gl.getActiveUniform(p, i).name;
    uniforms[name] = gl.getUniformLocation(p, name);
  }
  return { p, u: uniforms };
}
const meshProgram = program(MESH_VS, MESH_FS);
const voxelProgram = program(VOXEL_VS, VOXEL_FS);
const gridProgram = program(GRID_VS, GRID_FS);
const emptyVao = gl.createVertexArray();
const cubeVao = gl.createVertexArray();
gl.bindVertexArray(cubeVao);
gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array([
  0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4,
  2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5]), gl.STATIC_DRAW);
gl.bindVertexArray(null);

// ---------------------------------------------------------------- 狀態
const state = {
  entries: [],
  asset: null,          // { entry, meta, record, levels, materials, … GL 資源 }
  forced: null,         // null = 自動；數字 = 鎖定級別；'voxel'
  camera: { position: [20, -16, 6], yaw: 2.4, pitch: -0.1 },
  speed: 8,
  keys: new Set(),
  starts: {},
  lastEvaluation: null,
  rulerDirty: true,
};
let loadToken = 0;

const controls = {
  budget: $('c-budget'), height: $('c-height'), scale: $('c-scale'), rank: $('c-rank'),
  azimuth: $('c-azimuth'), elevation: $('c-elevation'), lightInt: $('c-light-int'), light: $('c-light'),
  voxels: $('c-voxels'), dither: $('c-dither'), tint: $('c-tint'), wire: $('c-wire'),
  textures: $('c-textures'),
};
function sunDirection() {
  const az = (Number(controls.azimuth.value) * Math.PI) / 180;
  const el = (Number(controls.elevation.value) * Math.PI) / 180;
  const c = Math.cos(el);
  return [c * Math.cos(az), c * Math.sin(az), Math.sin(el)];
}
function fovY() { return state.asset ? state.asset.meta.runtime.fov_y : Math.PI / 3; }
function parameters() {
  const runtime = state.asset.meta.runtime;
  const height = Number(controls.height.value) || canvas.height;
  return {
    scale: Number(controls.scale.value),
    rank: Number(controls.rank.value),
    projection: height / (2 * Math.tan(fovY() / 2)),
    lodPx: Number(controls.budget.value),
    voxels: controls.voxels.checked,
    geometryFade: runtime.geometry_fade,
    treeMaxDistance: runtime.tree_max_distance,
    understoryPixels: runtime.understory_pixels,
    groundPixels: runtime.ground_pixels,
  };
}
function sphere() {
  const s = Number(controls.scale.value);
  const b = state.asset.meta.sphere;
  return { center: [b[0] * s, b[1] * s, b[2] * s], radius: b[3] * s };
}
function forward() {
  const { yaw, pitch } = state.camera;
  return [Math.cos(pitch) * Math.cos(yaw), Math.cos(pitch) * Math.sin(yaw), Math.sin(pitch)];
}
function lookAt(target) {
  const p = state.camera.position;
  const d = normalize([target[0] - p[0], target[1] - p[1], target[2] - p[2]]);
  state.camera.yaw = Math.atan2(d[1], d[0]);
  state.camera.pitch = Math.asin(Math.max(-1, Math.min(1, d[2])));
}
/** 從包圍球中心看向相機的方向；相機在中心時退回固定方向。 */
function approachDirection() {
  const { center } = sphere();
  const p = state.camera.position;
  const v = [p[0] - center[0], p[1] - center[1], p[2] - center[2]];
  return Math.hypot(...v) < 1e-3 ? normalize([-1, 0.8, 0.1]) : normalize(v);
}
function cameraAt(direction, dist) {
  const { center, radius } = sphere();
  return center.map((c, i) => c + direction[i] * (dist + radius));
}
function teleport(dist) {
  state.camera.position = cameraAt(approachDirection(), dist);
  lookAt(sphere().center);
  lastReadout = 0;
}
function resetView() {
  const { radius } = sphere();
  state.camera.position = cameraAt(normalize([-1, 0.8, 0.12]), radius * 1.3);
  lookAt(sphere().center);
  state.speed = Math.max(1.5, radius * 0.8);
}

// ---------------------------------------------------------------- 資產
function disposeAsset() {
  const a = state.asset;
  if (!a) return;
  for (const b of [a.vbo, a.ibo, a.tbo, a.lineIbo]) if (b) gl.deleteBuffer(b);
  for (const v of a.vaos) gl.deleteVertexArray(v);
  for (const m of a.materials) if (m.texture) gl.deleteTexture(m.texture);
  if (a.volume) gl.deleteTexture(a.volume);
  state.asset = null;
}

function makeVao(a, elements, innerFirst) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, a.vbo);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 32, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 2, gl.SHORT, true, 32, 12);
  gl.enableVertexAttribArray(2);
  gl.vertexAttribPointer(2, 2, gl.FLOAT, false, 32, 20);
  gl.bindBuffer(gl.ARRAY_BUFFER, a.tbo);
  for (let c = 0; c < 4; c++) {
    gl.enableVertexAttribArray(3 + c);
    gl.vertexAttribPointer(3 + c, 4, gl.FLOAT, false, 64, innerFirst * 64 + c * 16);
    gl.vertexAttribDivisor(3 + c, 1);
  }
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, elements);
  gl.bindVertexArray(null);
  a.vaos.push(vao);
  return vao;
}

/** 線框：把每一級的三角形 index 展開成邊（第一次開啟時才建）。 */
function ensureWire(a) {
  if (a.lineIbo) return;
  let total = 0;
  for (const level of a.levels) for (const d of level.draws) total += d.index_count * 2;
  const lines = new Uint32Array(total);
  let cursor = 0;
  for (const level of a.levels) {
    for (const d of level.draws) {
      d.lineFirst = cursor;
      for (let i = d.first_index; i < d.first_index + d.index_count; i += 3) {
        const [x, y, z] = [a.indices[i], a.indices[i + 1], a.indices[i + 2]];
        lines.set([x, y, y, z, z, x], cursor);
        cursor += 6;
      }
    }
  }
  a.lineIbo = gl.createBuffer();
  gl.bindVertexArray(null);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, a.lineIbo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, lines, gl.STATIC_DRAW);
  for (const level of a.levels) for (const d of level.draws) d.lineVao = makeVao(a, a.lineIbo, d.inner_first);
}

/** 把 BC7 block 格（bw×bh）以邊緣複製裁切／補齊成 dw×dh。 */
function resizeBlocks(src, bw, bh, dw, dh) {
  if (bw === dw && bh === dh) return src;
  const out = new Uint8Array(dw * dh * 16);
  for (let y = 0; y < dh; y++) {
    for (let x = 0; x < dw; x++) {
      const from = (Math.min(y, bh - 1) * bw + Math.min(x, bw - 1)) * 16;
      out.set(src.subarray(from, from + 16), (y * dw + x) * 16);
    }
  }
  return out;
}

// WebGL（ANGLE）要求 BPTC 的 level 0 寬高是 4 的倍數，但烘焙貼圖常是 1254² 之類。
// 改用補齊到 4 倍數的 texStorage，各級 mip 以邊緣 block 補齊；內容因此橫向多 ≤3 px（<0.3%）。
function uploadBc7(t, data, first) {
  const width = Math.ceil(t.mips[0].width / 4) * 4;
  const height = Math.ceil(t.mips[0].height / 4) * 4;
  const levels = Math.min(t.mips.length, Math.floor(Math.log2(Math.max(width, height))) + 1);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texStorage2D(gl.TEXTURE_2D, levels, bptc.COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT, width, height);
  for (let level = 0; level < levels; level++) {
    const mip = t.mips[level];
    const [w, h] = [Math.max(1, width >> level), Math.max(1, height >> level)];
    const blocks = data.subarray(mip.offset - first, mip.offset - first + mip.bytes);
    const pixels = resizeBlocks(blocks, Math.ceil(mip.width / 4), Math.ceil(mip.height / 4),
                                Math.ceil(w / 4), Math.ceil(h / 4));
    gl.compressedTexSubImage2D(gl.TEXTURE_2D, level, 0, 0, w, h,
                               bptc.COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT, pixels);
  }
  const error = gl.getError();
  if (error) throw new Error(`貼圖 ${t.name} 上傳失敗（GL ${error}）`);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, levels - 1);
  return texture;
}

async function loadTextures(a, token) {
  const wanted = a.materials.filter((m) => m.base_tex !== null);
  if (!wanted.length) return;
  if (!bptc) {
    setStatus('瀏覽器沒有 EXT_texture_compression_bptc，改用無貼圖顯示', true);
    return;
  }
  const cache = new Map();
  let done = 0;
  for (const m of wanted) {
    const t = a.meta.textures[m.base_tex];
    if (!t || t.format !== 1 || !t.mips.length) continue;
    if (!cache.has(m.base_tex)) {
      const first = Math.min(...t.mips.map((x) => x.offset));
      const last = Math.max(...t.mips.map((x) => x.offset + x.bytes));
      const url = `/api/texture/${a.entry.manifest}/${a.entry.id}?offset=${first}&bytes=${last - first}`;
      const response = await fetch(url);
      if (!response.ok) throw new Error(`貼圖 ${t.name}: HTTP ${response.status}`);
      const data = await response.arrayBuffer();
      if (token !== loadToken) return;
      const texture = uploadBc7(t, new Uint8Array(data), first);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8);
      cache.set(m.base_tex, texture);
    }
    m.texture = cache.get(m.base_tex);
    setStatus(`貼圖 ${++done}／${wanted.length}`);
  }
  setStatus('');
}

async function loadAsset(entry) {
  const token = ++loadToken;
  setStatus(`載入 ${entry.id}…（第一次會先匯出）`);
  highlight(entry);
  const response = await fetch(`/api/bundle/${entry.manifest}/${entry.id}`);
  if (!response.ok) throw new Error(await response.text() || `HTTP ${response.status}`);
  const buffer = await response.arrayBuffer();
  if (token !== loadToken) return;
  const header = new DataView(buffer);
  if (new TextDecoder().decode(new Uint8Array(buffer, 0, 5)) !== 'LODV1') throw new Error('不是 LODV1 檔');
  const jsonBytes = Number(header.getBigUint64(8, true));
  const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 16, jsonBytes)));
  const blob = 16 + jsonBytes + ((8 - (jsonBytes % 8)) % 8);
  const bytes = (range) => new Uint8Array(buffer, blob + range.offset, range.bytes);

  disposeAsset();
  const a = { entry, meta, record: assetRecord(meta), levels: meta.levels, materials: meta.materials,
              vaos: [], lineIbo: null, volume: null };
  a.indices = new Uint32Array(buffer, blob + meta.indices.offset, meta.indices.bytes / 4);
  a.vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, a.vbo);
  gl.bufferData(gl.ARRAY_BUFFER, bytes(meta.vertices), gl.STATIC_DRAW);
  a.tbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, a.tbo);
  gl.bufferData(gl.ARRAY_BUFFER, bytes(meta.transforms), gl.STATIC_DRAW);
  a.ibo = gl.createBuffer();
  gl.bindVertexArray(null);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, a.ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, a.indices, gl.STATIC_DRAW);
  for (const level of a.levels) for (const d of level.draws) d.vao = makeVao(a, a.ibo, d.inner_first);
  for (const m of a.materials) m.texture = null;
  if (meta.voxel) {
    const [x, y, z] = meta.voxel.dimensions;
    a.volume = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, a.volume);
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGBA8, x, y, z, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes(meta.voxel.cells));
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
                          [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
                          [gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_3D, k, v);
  }
  state.asset = a;
  state.forced = null;
  controls.budget.value = meta.runtime.lod_px;
  controls.scale.value = 1;
  controls.voxels.disabled = !meta.voxel;
  $('row-rank').style.display = meta.layer === LAYER_TREE ? 'none' : '';
  syncOutputs();
  resetView();
  buildLevelTable();
  state.rulerDirty = true;
  location.hash = `${entry.manifest}/${entry.id}`;
  setStatus('');
  await loadTextures(a, token);
}

// ---------------------------------------------------------------- 介面
const LAYER_ORDER = ['tree', 'understory', 'groundcover'];
function highlight(entry) {
  for (const b of document.querySelectorAll('#asset-list button')) {
    b.classList.toggle('active', b.dataset.key === `${entry.manifest}/${entry.id}`);
  }
}
function renderList() {
  const filter = $('manifest-filter').value;
  const query = $('search').value.trim().toLowerCase();
  const list = $('asset-list');
  list.textContent = '';
  const visible = state.entries.filter((e) => (!filter || e.manifest === filter)
    && (!query || `${e.id} ${e.kind} ${e.name}`.toLowerCase().includes(query)));
  const layers = [...new Set([...LAYER_ORDER, ...visible.map((e) => e.layer)])];
  for (const layer of layers) {
    const group = visible.filter((e) => e.layer === layer);
    if (!group.length) continue;
    const title = document.createElement('h3');
    title.textContent = `${group[0].layer_label}（${group.length}）`;
    list.append(title);
    for (const e of group) {
      const b = document.createElement('button');
      b.dataset.key = `${e.manifest}/${e.id}`;
      b.title = `${e.name}｜${e.manifest}.toml｜${(e.bytes / 1048576).toFixed(1)} MiB`;
      const id = Object.assign(document.createElement('span'), { className: 'id', textContent: e.id });
      const tag = Object.assign(document.createElement('span'), { className: 'tag', textContent: e.kind });
      b.append(id, tag);
      if (e.voxel && e.layer === 'tree') {
        b.append(Object.assign(document.createElement('span'), { className: 'tag vox', textContent: 'vox' }));
      }
      b.onclick = () => loadAsset(e).catch(fail);
      list.append(b);
    }
  }
  if (state.asset) highlight(state.asset.entry);
}
function fail(error) {
  console.error(error);
  setStatus(String(error.message || error), true);
}
const compact = (n) => (n >= 1e6 ? `${(n / 1e6).toFixed(2)}M` : n >= 1e4 ? `${(n / 1e3).toFixed(1)}k` : `${n}`);
const metres = (d) => (d === undefined ? '—' : d < 10 ? d.toFixed(1) : d.toFixed(0));

function buildLevelTable() {
  const a = state.asset;
  $('asset-title').textContent = a.entry.id;
  const m = a.meta;
  $('asset-sub').textContent = `${a.entry.layer_label}／${m.kind}　高 ${m.height.toFixed(1)} m`
    + `　包圍球 r ${m.sphere[3].toFixed(1)} m　${compact(m.vertex_count)} 頂點`;
  const body = document.querySelector('#levels tbody');
  body.textContent = '';
  const row = (key, color, label, error, triangles) => {
    const tr = document.createElement('tr');
    tr.dataset.key = key;
    const cells = [`<span class="swatch" style="background:${css(color)}"></span>`, label, error, triangles, '—'];
    tr.innerHTML = cells.map((c) => `<td>${c}</td>`).join('');
    tr.onclick = () => {
      const value = key === 'voxel' ? 'voxel' : Number(key);
      state.forced = state.forced === value ? null : value;
    };
    body.append(tr);
  };
  a.levels.forEach((l, i) => row(String(i), LEVEL_COLORS[i % 8], `L${i}　${l.label}`,
    l.error.toFixed(3), compact(l.triangles)));
  if (m.voxel) row('voxel', VOXEL_COLOR, `V　voxel ${m.voxel.dimensions.join('×')}`, '—', '12');
}
function syncOutputs() {
  $('o-budget').textContent = controls.budget.value;
  $('o-scale').textContent = Number(controls.scale.value).toFixed(2);
  $('o-rank').textContent = Number(controls.rank.value).toFixed(2);
  $('o-azimuth').textContent = `${controls.azimuth.value}°`;
  $('o-elevation').textContent = `${controls.elevation.value}°`;
  $('o-light-int').textContent = Number(controls.lightInt.value).toFixed(2);
  const lit = controls.light.checked;
  controls.azimuth.disabled = !lit;
  controls.elevation.disabled = !lit;
  controls.lightInt.disabled = !lit;
  state.rulerDirty = true;
}
for (const c of Object.values(controls)) c.addEventListener('input', syncOutputs);
$('search').addEventListener('input', renderList);
$('manifest-filter').addEventListener('change', renderList);

// ---------------------------------------------------------------- 輸入
const MOVE_KEYS = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'KeyQ', 'KeyE', 'ShiftLeft', 'ShiftRight']);
const typing = (e) => /^(INPUT|SELECT|TEXTAREA)$/.test(e.target.tagName) && e.target.type !== 'range'
  && e.target.type !== 'checkbox';
addEventListener('keydown', (e) => {
  if (typing(e) || e.ctrlKey || e.metaKey || e.altKey) return;
  if (MOVE_KEYS.has(e.code)) { state.keys.add(e.code); e.preventDefault(); return; }
  if (e.code === 'ArrowUp' || e.code === 'ArrowDown') {
    e.preventDefault();
    const buttons = [...document.querySelectorAll('#asset-list button')];
    if (!buttons.length) return;
    const cur = buttons.findIndex((b) => b.classList.contains('active'));
    const step = e.code === 'ArrowDown' ? 1 : -1;
    const next = cur < 0 ? (step > 0 ? 0 : buttons.length - 1)
      : (cur + step + buttons.length) % buttons.length;
    buttons[next].click();
    buttons[next].scrollIntoView({ block: 'nearest' });
    return;
  }
  if (!state.asset || e.repeat) return;
  const toggle = { KeyL: controls.tint, KeyX: controls.wire, KeyT: controls.textures, KeyG: controls.light }[e.code];
  if (toggle) { toggle.checked = !toggle.checked; syncOutputs(); }
  else if (e.code === 'KeyF') resetView();
  else if (e.code === 'KeyR') lookAt(sphere().center);
  else if (e.code === 'Escape') state.forced = null;
});
addEventListener('keyup', (e) => state.keys.delete(e.code));
addEventListener('blur', () => state.keys.clear());
let drag = null;
canvas.addEventListener('pointerdown', (e) => {
  drag = [e.clientX, e.clientY];
  canvas.setPointerCapture(e.pointerId);
  canvas.classList.add('dragging');
  canvas.focus();
});
canvas.addEventListener('pointermove', (e) => {
  if (!drag) return;
  state.camera.yaw -= (e.clientX - drag[0]) * 0.0035;
  state.camera.pitch = Math.max(-1.55, Math.min(1.55, state.camera.pitch - (e.clientY - drag[1]) * 0.0035));
  drag = [e.clientX, e.clientY];
});
const endDrag = () => { drag = null; canvas.classList.remove('dragging'); };
canvas.addEventListener('pointerup', endDrag);
canvas.addEventListener('pointercancel', endDrag);
canvas.addEventListener('wheel', (e) => {
  e.preventDefault();
  state.speed = Math.max(0.2, Math.min(600, state.speed * Math.pow(1.2, -Math.sign(e.deltaY))));
}, { passive: false });

function moveCamera(dt) {
  const k = state.keys;
  const f = forward();
  const r = normalize(cross(f, [0, 0, 1]));
  const axis = (plus, minus) => (k.has(plus) ? 1 : 0) - (k.has(minus) ? 1 : 0);
  const [ahead, side, up] = [axis('KeyW', 'KeyS'), axis('KeyD', 'KeyA'), axis('KeyE', 'KeyQ')];
  if (!ahead && !side && !up) return;
  const step = state.speed * (k.has('ShiftLeft') || k.has('ShiftRight') ? 5 : 1) * dt;
  const p = state.camera.position;
  for (let i = 0; i < 3; i++) p[i] += (f[i] * ahead + r[i] * side) * step;
  p[2] += up * step;
}

// ---------------------------------------------------------------- 距離尺
const ruler = $('ruler');
const RULER_MIN = 0.1;
const RULER_MAX = 4000;
const rulerX = (d, w) => (Math.log(d / RULER_MIN) / Math.log(RULER_MAX / RULER_MIN)) * w;
const rulerDistance = (x, w) => RULER_MIN * Math.pow(RULER_MAX / RULER_MIN, x / w);
const blend = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
function evaluationColor(ev) {
  if (ev.culled) return CULLED_COLOR;
  if (ev.voxelOnly) return VOXEL_COLOR;
  let color = LEVEL_COLORS[ev.level % 8];
  const second = ev.draws[1];
  if (second && second.kind === 'geo') color = blend(LEVEL_COLORS[ev.previous % 8], color, ev.coarse);
  if (second && second.kind === 'voxel') color = blend(color, VOXEL_COLOR, ev.geometry);
  return color;
}
/** 沿「包圍球中心 → 相機」方向掃過所有距離：畫距離尺，並記下各級的起始距離。 */
function drawRuler() {
  const dpr = devicePixelRatio || 1;
  const [w, h] = [Math.round(ruler.clientWidth * dpr), Math.round(ruler.clientHeight * dpr)];
  if (ruler.width !== w || ruler.height !== h) { ruler.width = w; ruler.height = h; }
  const c = ruler.getContext('2d');
  c.fillStyle = '#181b1f';
  c.fillRect(0, 0, w, h);
  if (!state.asset) return;
  const a = state.asset;
  const p = parameters();
  const direction = approachDirection();
  const band = Math.round(h * 0.42);
  const starts = {};
  for (let x = 0; x < w; x++) {
    const d = rulerDistance(x + 0.5, w);
    const ev = evaluate(a.record, cameraAt(direction, d), p);
    c.fillStyle = css(evaluationColor(ev));
    c.fillRect(x, 0, 1, band);
    if (ev.culled) continue;
    if (ev.voxelOnly || ev.geometry >= 0.5) starts.voxel ??= d;
    if (!ev.voxelOnly) {
      const shown = ev.draws[1]?.kind === 'geo' && ev.coarse < 0.5 ? ev.previous : ev.level;
      starts[shown] ??= d;
    }
  }
  state.starts = starts;
  c.font = `${11 * dpr}px system-ui, sans-serif`;
  c.textBaseline = 'top';
  for (let decade = 0.1; decade <= RULER_MAX; decade *= 10) {
    for (const m of [1, 2, 5]) {
      const d = decade * m;
      if (d > RULER_MAX) break;
      const x = rulerX(d, w);
      c.fillStyle = m === 1 ? '#8e97a0' : '#4b535c';
      c.fillRect(Math.round(x), band, 1, m === 1 ? 9 * dpr : 5 * dpr);
      if (m === 1 || w > 1400 * dpr) {
        c.fillStyle = '#8e97a0';
        c.fillText(d >= 1000 ? `${d / 1000} km` : `${Number(d.toPrecision(1))} m`, x + 3 * dpr, band + 9 * dpr);
      }
    }
  }
  const ev = state.lastEvaluation;
  if (ev) {
    const x = rulerX(Math.min(Math.max(ev.dist, RULER_MIN), RULER_MAX), w);
    c.fillStyle = '#fff';
    c.fillRect(Math.round(x) - dpr, 0, 2 * dpr, h);
    c.fillStyle = '#000';
    c.fillRect(Math.round(x) + dpr, 0, dpr, band);
  }
}
ruler.addEventListener('pointerdown', (e) => {
  if (!state.asset) return;
  const box = ruler.getBoundingClientRect();
  teleport(rulerDistance(e.clientX - box.left, box.width));
});

// ---------------------------------------------------------------- 繪製
function plan(ev) {
  const a = state.asset;
  if (state.forced !== null) {
    const base = { mode: 0, coarse: 1, leafFade: 0, visibility: 1 };
    return state.forced === 'voxel' ? [{ kind: 'voxel', ...base, leafFade: 1 }]
      : [{ kind: 'geo', level: Math.min(state.forced, a.levels.length - 1), ...base }];
  }
  if (controls.dither.checked) return ev.draws;
  // 不做 dither：每個淡化都在 50% 處硬切。
  const out = [];
  for (const d of ev.draws) {
    if (d.visibility < 0.5) continue;
    const solid = { ...d, mode: 0, coarse: 1, leafFade: d.kind === 'voxel' ? 1 : 0, visibility: 1 };
    if (d.kind === 'voxel') { if (d.leafFade >= 0.5) out.push(solid); continue; }
    if (d.mode === 1 && d.coarse < 0.5) continue;
    if (d.mode === 2 && d.coarse >= 0.5) continue;
    if (d.leafFade >= 0.5) { solid.leafFade = 1; }
    out.push(solid);
  }
  return out;
}

function drawGeometry(a, d, viewProj, scale, wire) {
  const { p, u } = meshProgram;
  gl.useProgram(p);
  gl.uniformMatrix4fv(u.uViewProj, false, viewProj);
  gl.uniform1f(u.uScale, scale);
  gl.uniform3fv(u.uSun, sunDirection());
  gl.uniform2f(u.uLight, Number(controls.lightInt.value), controls.light.checked ? 1 : 0);
  gl.uniform4f(u.uFade, d.coarse, d.mode, d.leafFade, d.visibility);
  const color = LEVEL_COLORS[d.level % 8];
  gl.uniform4f(u.uTint, ...color, controls.tint.checked ? 0.85 : 0);
  gl.uniform1i(u.uTex, 0);
  gl.activeTexture(gl.TEXTURE0);
  let triangles = 0;
  for (const draw of a.levels[d.level].draws) {
    const m = a.materials[draw.material];
    const textured = !!m.texture && controls.textures.checked;
    if (textured) gl.bindTexture(gl.TEXTURE_2D, m.texture);
    // 沒有貼圖時不做 alpha test（卡片會是實心的）；等貼圖到了才有輪廓。
    gl.uniform4f(u.uMaterial, m.flags & 1 ? m.alpha_cutoff : 0, m.leaf ? 1 : 0, textured ? 1 : 0, wire ? 1 : 0);
    gl.uniform4fv(u.uBase, textured ? m.base_color : (m.leaf ? [0.10, 0.22, 0.05, 1] : [0.22, 0.17, 0.12, 1]));
    if (wire) {
      gl.bindVertexArray(draw.lineVao);
      gl.drawElementsInstanced(gl.LINES, draw.index_count * 2, gl.UNSIGNED_INT, draw.lineFirst * 4, draw.inner_count);
    } else {
      gl.bindVertexArray(draw.vao);
      gl.drawElementsInstanced(gl.TRIANGLES, draw.index_count, gl.UNSIGNED_INT, draw.first_index * 4, draw.inner_count);
    }
    triangles += (draw.index_count / 3) * draw.inner_count;
  }
  return triangles;
}

function drawVoxel(a, d, viewProj, scale) {
  const { p, u } = voxelProgram;
  const v = a.meta.voxel;
  gl.useProgram(p);
  gl.uniformMatrix4fv(u.uViewProj, false, viewProj);
  gl.uniform1f(u.uScale, scale);
  gl.uniform3fv(u.uSun, sunDirection());
  gl.uniform2f(u.uLight, Number(controls.lightInt.value), controls.light.checked ? 1 : 0);
  gl.uniform3fv(u.uMin, v.bounds_min);
  gl.uniform3fv(u.uMax, v.bounds_max);
  gl.uniform3fv(u.uCam, state.camera.position.map((x) => x / scale));
  gl.uniform4f(u.uFade, 1, 0, d.leafFade, d.visibility);
  gl.uniform4f(u.uTint, ...VOXEL_COLOR, controls.tint.checked ? 0.85 : 0);
  gl.uniform1i(u.uVolume, 0);
  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_3D, a.volume);
  gl.bindVertexArray(cubeVao);
  gl.drawElements(gl.TRIANGLES, 36, gl.UNSIGNED_BYTE, 0);
  return 12;
}

function describe(a, ev, draws) {
  if (state.forced !== null) return [state.forced === 'voxel' ? 'voxel（鎖定）' : `L${state.forced}（鎖定）`, '—'];
  if (ev.culled) return [`不繪製：${ev.culled}`, '—'];
  if (ev.voxelOnly) return ['voxel', '—'];
  const second = ev.draws[1];
  let fade = '—';
  if (second?.kind === 'geo') fade = `L${ev.previous} → L${ev.level}　${Math.round(ev.coarse * 100)}%`;
  else if (second?.kind === 'voxel') fade = `幾何 → voxel　${Math.round(ev.geometry * 100)}%`;
  if (ev.visibility < 1) fade += `　可見度 ${Math.round(ev.visibility * 100)}%`;
  const shown = second?.kind === 'geo' && ev.coarse < 0.5 ? ev.previous : ev.level;
  return [`L${shown}　${a.levels[shown].label}`, fade, draws];
}

let lastTime = performance.now();
let lastReadout = 0;
let frames = 0;
let fps = 0;
function frame(now) {
  requestAnimationFrame(frame);
  const dt = Math.min((now - lastTime) / 1000, 0.1);
  lastTime = now;
  frames++;
  const dpr = devicePixelRatio || 1;
  const [w, h] = [Math.round(canvas.clientWidth * dpr), Math.round(canvas.clientHeight * dpr)];
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; state.rulerDirty = true; }
  gl.viewport(0, 0, w, h);
  gl.clearColor(0.43, 0.45, 0.48, 1);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.enable(gl.DEPTH_TEST);
  const a = state.asset;
  if (!a) return;
  moveCamera(dt);

  const p = parameters();
  const ev = evaluate(a.record, state.camera.position, p);
  state.lastEvaluation = ev;
  // 近平面隨距離放寬，遠距離時深度才夠分辨樹與地面。
  const near = Math.max(0.03, Math.min(ev.dist * 0.05, 5));
  const viewProj = multiply(perspective(fovY(), w / h, near, 12000), viewMatrix(state.camera.position, forward()));

  gl.useProgram(gridProgram.p);
  gl.uniformMatrix4fv(gridProgram.u.uViewProj, false, viewProj);
  gl.uniform3fv(gridProgram.u.uCam, state.camera.position);
  gl.bindVertexArray(emptyVao);
  gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);

  const draws = plan(ev);
  let triangles = 0;
  const wire = controls.wire.checked;
  if (wire) { ensureWire(a); gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(1, 1); }
  for (const d of draws) {
    if (d.kind === 'voxel') { if (a.volume) triangles += drawVoxel(a, d, viewProj, p.scale); }
    else triangles += drawGeometry(a, d, viewProj, p.scale, false);
  }
  if (wire) {
    gl.disable(gl.POLYGON_OFFSET_FILL);
    gl.depthFunc(gl.LEQUAL);
    for (const d of draws) if (d.kind === 'geo') drawGeometry(a, d, viewProj, p.scale, true);
    gl.depthFunc(gl.LESS);
  }
  gl.bindVertexArray(null);

  if (now - lastReadout > 120) {
    fps = Math.round((frames * 1000) / (now - lastReadout));
    frames = 0;
    lastReadout = now;
    const [level, fade] = describe(a, ev, draws);
    $('r-dist').textContent = ev.dist < 100 ? ev.dist.toFixed(1) : ev.dist.toFixed(0);
    $('r-level').textContent = level;
    $('r-fade').textContent = fade;
    $('r-error').textContent = ev.culled || ev.voxelOnly ? '—'
      : `${ev.errorPx.toFixed(1)} px／預算 ${layerLodBudget(a.record, p.lodPx)}`;
    $('r-tris').textContent = compact(triangles);
    $('r-root').textContent = `${ev.rootDistance.toFixed(1)} m`;
    $('r-speed').textContent = `${state.speed.toFixed(1)} m/s`;
    $('r-fps').textContent = fps;
    drawRuler();
    const shown = ev.culled ? null : ev.voxelOnly ? 'voxel'
      : String(ev.draws[1]?.kind === 'geo' && ev.coarse < 0.5 ? ev.previous : ev.level);
    for (const tr of document.querySelectorAll('#levels tbody tr')) {
      const key = tr.dataset.key;
      tr.classList.toggle('forced', String(state.forced) === key);
      tr.classList.toggle('active', state.forced === null && shown === key);
      tr.classList.toggle('unused', state.starts[key] === undefined);
      tr.lastElementChild.textContent = metres(state.starts[key]);
    }
  }
}

// ---------------------------------------------------------------- 啟動
async function start() {
  state.entries = await (await fetch('/api/assets')).json();
  const filter = $('manifest-filter');
  const names = [...new Set(state.entries.map((e) => e.manifest))];
  filter.innerHTML = (names.length > 1 ? '<option value="">全部</option>' : '')
    + names.map((n) => `<option value="${n}">${n}</option>`).join('');
  renderList();
  const wanted = decodeURIComponent(location.hash.slice(1));
  const entry = state.entries.find((e) => `${e.manifest}/${e.id}` === wanted)
    || state.entries.find((e) => e.layer === 'tree') || state.entries[0];
  if (!entry) { setStatus('manifest 裡沒有已烘焙的資產', true); return; }
  // ?d=距離（m）&tint=1&wire=1：直接開在某個距離，方便分享或截圖。
  const query = new URLSearchParams(location.search);
  if (query.get('tint') === '1') controls.tint.checked = true;
  if (query.get('wire') === '1') controls.wire.checked = true;
  await loadAsset(entry);
  if (query.has('d')) teleport(Math.max(0.1, Number(query.get('d')) || 0));
}
requestAnimationFrame(frame);
start().catch(fail);
