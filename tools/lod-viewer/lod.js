// 執行期 LOD 選擇的 JS 移植。來源：
//   crates/forest-render/src/shaders/veg_common.wgsl（view_lod、vegetation_coverage…）
//   crates/forest-render/src/shaders/veg_cull.wgsl（classify／compact 的 voxel 交接）
// 改 shader 那一邊時這裡要跟著改；函式名稱與變數刻意保持一致以便比對。

export const LAYER_TREE = 0;

export function smoothstep(a, b, x) {
  const t = Math.min(Math.max((x - a) / (b - a), 0), 1);
  return t * t * (3 - 2 * t);
}
const mix = (a, b, t) => a + (b - a) * t;
const distance = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** 由匯出檔的 meta 建立與 `VegAsset`（GPU）對應的紀錄。 */
export function assetRecord(meta) {
  return {
    sphere: meta.sphere,
    errors: meta.levels.map((l) => l.error),
    lodCount: meta.levels.length,
    layer: meta.layer,
    flags: meta.near_lods,
    height: meta.height,
    crownRadius: meta.crown_radius,
    terrainKind: meta.terrain_kind,
    voxel: !!meta.voxel,
  };
}

// 板根（terrain_kind 3）是不透明樹皮，用 1/12 的預算（與 veg_common.wgsl 同步）。
const ROOT_PLATE_BUDGET_SCALE = 1 / 12;
// 林下／地被與喬木同一預算（veg_common.wgsl 的 UNDERSTORY_LOD_BUDGET_SCALE）。
export const UNDERSTORY_LOD_BUDGET_SCALE = 1;
export const LOD_HOLD_RATIO = 2.0;
export const layerLodBudget = (a, lodPx) =>
  lodPx * (a.layer === LAYER_TREE ? 1 : UNDERSTORY_LOD_BUDGET_SCALE);
function nearLodBudget(a, budget, dist) {
  if (a.layer === LAYER_TREE) return budget;
  const rigid = a.terrainKind > 2.5 ? ROOT_PLATE_BUDGET_SCALE : 1;
  return budget * rigid * smoothstep(1.5, 4.0, dist);
}

function selectedGeometryLod(a, scale, projection, dist, budgetFar) {
  const budget = nearLodBudget(a, budgetFar, dist);
  let selected = 0;
  for (let l = 1; l < a.lodCount; l++) {
    if ((a.errors[l] * scale * projection) / dist <= budget) selected = l;
  }
  return selected;
}

function coarseLodCoverage(a, lod, scale, projection, dist, budgetFar) {
  if (lod === 0) return 1;
  const budget = nearLodBudget(a, budgetFar, dist);
  return 1 - smoothstep(budget * 0.9, Math.max(budget, 1e-6), (a.errors[lod] * scale * projection) / dist);
}

/** 回傳 [級別, 該級覆蓋率, 交叉淡化的來源級別]。`camera` 是相對於實例根部的世界座標。 */
export function viewLod(a, scale, camera, projection, dist, budget) {
  const tree = a.layer === LAYER_TREE && a.flags > 0;
  if (tree || a.flags >= 3) {
    let state = [1, smoothstep(1.5, 2.5, dist), 0];
    let end = 2.5;
    let width = 1.5;
    if (tree) {
      const s = Math.max(scale, 0.01);
      const local = [camera[0] / s, camera[1] / s, camera[2] / s];
      const shell = Math.max(
        distance(local, [0, 0, a.height * 0.65]) - Math.max(a.crownRadius, a.height * 0.25), 0);
      const fine = (1 - smoothstep(6, 10, shell))
        * smoothstep(a.height * 0.25, a.height * 0.5, local[2])
        * (1 - smoothstep(a.height + 4, a.height + 8, local[2]));
      state[1] = 1 - fine * (1 - smoothstep(0.1, 6.0, dist));
      end = 6;
      width = 6;
    }
    const metres = (scale * projection) / Math.max(budget, 1e-6);
    let previous = 1;
    let lastStart = 0;
    for (let level = 2; level < a.lodCount; level++) {
      if (level <= a.flags && !tree) continue;
      let due = Math.max(end, a.errors[level] * metres);
      // 每一級至少撐到距離放大 LOD_HOLD_RATIO 倍（veg_common.wgsl 同步）。
      if (level > a.flags + 1) due = Math.max(due, lastStart * LOD_HOLD_RATIO);
      let start = due;
      if (!tree && level === a.flags + 1) start = Math.max(end, a.errors[a.flags] * metres);
      end = start + Math.max(Math.max(width, start / 9), due - start);
      if (level <= a.flags) continue;
      if (dist >= start) state = [level, smoothstep(start, end, dist), previous];
      previous = level;
      lastStart = start;
    }
    return state;
  }
  const l = selectedGeometryLod(a, scale, projection, dist, budget);
  if (a.flags === 0 || l > 1) {
    return [l, coarseLodCoverage(a, l, scale, projection, dist, budget), Math.max(l, 1) - 1];
  }
  return [1, smoothstep(1.5, 4.0, dist), 0];
}

/** 林下／地被隨螢幕大小淡出的覆蓋率；喬木恆為 1。 */
export function vegetationCoverage(a, scale, rank, rootDistance, projection, p) {
  if (a.layer === LAYER_TREE) return 1;
  const wide = Math.max(a.height, a.crownRadius * 2);
  const narrow = Math.min(a.height, a.crownRadius * 2);
  const extent = Math.max(a.terrainKind > 2.5 ? wide : narrow, 0.05) * scale;
  const pixels = (extent * projection) / Math.max(rootDistance, 0.1);
  const t = smoothstep(1, 3, a.height);
  const lo = mix(p.groundPixels[0], p.understoryPixels[0], t);
  const hi = mix(p.groundPixels[1], p.understoryPixels[1], t);
  const population = smoothstep(lo, hi, pixels);
  return smoothstep(rank * 0.65 + 0.125, rank * 0.65 + 0.225, population);
}

/**
 * 主相機對單一實例（位於原點、yaw 0、平地）的完整決定。
 * p: { scale, rank, projection, lodPx, voxels, geometryFade:[start,end], treeMaxDistance,
 *      understoryPixels, groundPixels }
 * 回傳 { culled, dist, rootDistance, level, coarse, previous, errorPx, visibility,
 *        geometry, draws:[{ kind:'geo'|'voxel', level, mode, coarse, leafFade, visibility }] }
 * mode：0 全畫、1 保留 noise<coarse（淡入的那一級）、2 保留 noise>=coarse（淡出的那一級）。
 */
export function evaluate(a, camera, p) {
  const s = p.scale;
  const center = [a.sphere[0] * s, a.sphere[1] * s, a.sphere[2] * s];
  const radius = a.sphere[3] * s;
  const centerDistance = distance(camera, center);
  const dist = Math.max(centerDistance - radius, 0.1);
  const rootDistance = Math.hypot(camera[0], camera[1], camera[2]);
  const out = { culled: null, dist, rootDistance, level: 0, coarse: 1, previous: 0,
                errorPx: 0, visibility: 1, geometry: 0, draws: [] };

  out.visibility = vegetationCoverage(a, s, p.rank, rootDistance, p.projection, p);
  if (out.visibility < 0.5 / 63) { out.culled = '螢幕佔比過小（淡出）'; return out; }
  if (a.layer === LAYER_TREE && dist > p.treeMaxDistance) {
    out.culled = '超過喬木最遠距離（交給地形樹冠殼）';
    return out;
  }

  const budget = layerLodBudget(a, p.lodPx);
  let state = viewLod(a, s, camera, p.projection, dist, budget);
  // veg_cull.wgsl 的 tree_volume_fading／settle_lod_fade：voxel 開始淡入後佔用唯一的
  // 第二 bucket，進行中的整株交叉淡化在中點定案，不再只畫淡入中的那一級（T60）。
  const treeVolume = p.voxels && a.voxel && a.layer === LAYER_TREE && rootDistance > p.geometryFade[0];
  if (treeVolume && state[1] < 1) {
    state = state[1] >= 0.5 ? [state[0], 1, state[2]] : [state[2], 1, state[2]];
  }
  const lod = Math.min(Math.trunc(state[0]), a.lodCount - 1);
  out.level = lod;
  out.coarse = state[1];
  out.previous = Math.trunc(state[2]);
  out.errorPx = (a.errors[lod] * s * p.projection) / dist;

  let primaryVoxel = false;
  let secondVoxel = false;
  if (p.voxels && a.voxel) {
    if (dist >= p.geometryFade[1]) primaryVoxel = true;
    else if (treeVolume) secondVoxel = true;
    out.geometry = smoothstep(p.geometryFade[0], p.geometryFade[1], rootDistance);
  }
  const visibility = out.visibility;
  if (primaryVoxel) {
    out.voxelOnly = true;
    out.draws.push({ kind: 'voxel', mode: 0, coarse: 1, leafFade: out.geometry, visibility });
    return out;
  }
  const fading = lod > 0 && state[1] < 1;
  // 與 temporal_coverage 相同：主級別在 coarse<1 時一律走 dither（coarse<=0 等於不畫）。
  out.draws.push({ kind: 'geo', level: lod, mode: state[1] < 0.99999 ? 1 : 0, coarse: state[1],
                   leafFade: secondVoxel ? out.geometry : 0, visibility });
  if (secondVoxel) {
    out.draws.push({ kind: 'voxel', mode: 0, coarse: 1, leafFade: out.geometry, visibility });
  } else if (fading) {
    out.draws.push({ kind: 'geo', level: out.previous, mode: 2, coarse: state[1], leafFade: 0, visibility });
  }
  return out;
}
