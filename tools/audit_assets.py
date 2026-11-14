#!/usr/bin/env python3
"""Audit vegetation USDZ files without keeping asset geometry between files."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
import gc
import json
import math
from pathlib import Path, PurePosixPath
import re
import sys
import zipfile

from PIL import Image, ImageDraw
from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade


ROOT = Path(__file__).resolve().parents[1]
ASSET_ROOT = Path.home() / "projects" / "game_assets" / "unreal-usd"
SUBCATEGORIES = (
    "trees",
    "shrubs",
    "ferns",
    "grass",
    "flowers_groundcover",
    "dead_wood",
    "vines",
)
FOLIAGE_CATEGORIES = set(SUBCATEGORIES) - {"dead_wood"}
LEAF_TOKENS = ("foliage", "leaf", "leaves", "needle", "fern", "grass", "frond", "canopy")
WOOD_TOKENS = ("bark", "trunk", "wood", "branch", "root", "stump", "log")
WINTER_TOKENS = ("winter", "leafless", "bare_branch", "dormant")
DEADWOOD_TOKENS = ("dead_tree", "deadtree", "stump", "fallen", "rotten", "dry_branch", "dead_branch")
CSV_FIELDS = (
    "name",
    "subcategory",
    "kind",
    "prototype_count",
    "tree_internal_instance_count",
    "catalog_instances",
    "catalog_face_sum",
    "prototype_face_sum",
    "usd_mesh_face_sum",
    "expanded_triangle_count",
    "expanded_triangle_method",
    "size_m",
    "size_width_height_ratio",
    "width_height_ratio",
    "canopy_shape",
    "shape_basis",
    "material_count",
    "materials_json",
    "leaf_texture_alpha_count",
    "leaf_texture_usable_alpha_count",
    "leaf_cutout_material_count",
    "average_leaf_color_rgb",
    "average_leaf_color_hex",
    "suspected_winter",
    "winter_evidence",
    "suspected_deadwood",
    "deadwood_evidence",
    "thumbnail",
    "file",
    "error",
)


def clean_asset_path(value: str) -> str:
    value = str(value or "").replace("\\", "/")
    package = re.search(r"\[([^\]]+)\]$", value)
    if package:
        value = package.group(1)
    while value.startswith("./"):
        value = value[2:]
    return str(PurePosixPath(value))


def find_member(names: list[str], raw_path: str) -> str | None:
    clean = clean_asset_path(raw_path)
    by_path = {clean_asset_path(name): name for name in names}
    if clean in by_path:
        return by_path[clean]
    basename = PurePosixPath(clean).name.lower()
    matches = [name for name in names if PurePosixPath(name).name.lower() == basename]
    return matches[0] if len(matches) == 1 else None


def connected_textures(shader_input: UsdShade.Input) -> list[tuple[str, str]]:
    """Follow a PreviewSurface input through small shader nodes to UsdUVTexture."""
    found: list[tuple[str, str]] = []
    visited: set[tuple[str, str]] = set()
    pending = [shader_input]
    while pending:
        current = pending.pop()
        if not current:
            continue
        key = (str(current.GetPrim().GetPath()), str(current.GetBaseName()))
        if key in visited:
            continue
        visited.add(key)
        try:
            sources, _ = current.GetConnectedSources()
        except (AttributeError, RuntimeError):
            continue
        for source in sources:
            prim = source.source.GetPrim()
            shader = UsdShade.Shader(prim)
            if not shader:
                continue
            shader_id = str(shader.GetIdAttr().Get() or "")
            if shader_id == "UsdUVTexture":
                file_input = shader.GetInput("file")
                raw = file_input.Get() if file_input else None
                if isinstance(raw, Sdf.AssetPath):
                    path = raw.path or raw.resolvedPath
                else:
                    path = str(raw or "")
                if path:
                    found.append((str(path), str(source.sourceName)))
            else:
                pending.extend(shader.GetInputs())
    unique = []
    seen = set()
    for item in found:
        if item not in seen:
            seen.add(item)
            unique.append(item)
    return unique


def color_hex(rgb: list[float] | tuple[float, float, float] | None) -> str:
    if rgb is None:
        return ""
    channels = [max(0, min(255, round(float(c) * 255))) for c in rgb]
    return "#" + "".join(f"{c:02X}" for c in channels)


def texture_stats(archive: zipfile.ZipFile, member: str) -> dict:
    """Sample one embedded image, then close it before opening the next member."""
    try:
        with archive.open(member) as packed:
            with Image.open(packed) as image:
                image.seek(0)
                has_alpha = "A" in image.getbands() or "transparency" in image.info
                original_size = list(image.size)
                image.thumbnail((128, 128), Image.Resampling.BILINEAR)
                rgba = image.convert("RGBA")
                pixels = rgba.getdata()
                count = max(1, rgba.width * rgba.height)
                visible = 0
                transparent = 0
                sums = [0, 0, 0]
                covered = [0, 0, 0, 0]
                for red, green, blue, alpha in pixels:
                    for channel_index, channel_value in enumerate((red, green, blue, alpha)):
                        covered[channel_index] += channel_value >= 128
                    if alpha >= 128:
                        visible += 1
                        sums[0] += red
                        sums[1] += green
                        sums[2] += blue
                    else:
                        transparent += 1
                average = None
                if visible:
                    average = [round(value / visible / 255.0, 4) for value in sums]
                return {
                    "filename": PurePosixPath(member).name,
                    "member": member,
                    "size_px": original_size,
                    "has_alpha": bool(has_alpha),
                    "alpha_coverage_pct": round(visible * 100.0 / count, 2) if has_alpha else None,
                    "transparent_pct": round(transparent * 100.0 / count, 2) if has_alpha else None,
                    "average_rgb": average,
                    "average_hex": color_hex(average),
                    "channel_coverage_pct": {
                        "r": round(covered[0] * 100.0 / count, 2),
                        "g": round(covered[1] * 100.0 / count, 2),
                        "b": round(covered[2] * 100.0 / count, 2),
                        "a": round(covered[3] * 100.0 / count, 2),
                    },
                    "sample": "128px thumbnail; visible alpha >= 128/255",
                }
    except Exception as error:  # Unsupported image formats are still recorded by filename.
        return {
            "filename": PurePosixPath(member).name,
            "member": member,
            "has_alpha": False,
            "alpha_coverage_pct": None,
            "transparent_pct": None,
            "average_rgb": None,
            "average_hex": "",
            "image_error": f"{type(error).__name__}: {error}",
        }


def material_record(material: UsdShade.Material, archive: zipfile.ZipFile,
                    archive_names: list[str], subcategory: str,
                    texture_cache: dict[str, dict]) -> dict:
    prim = material.GetPrim()
    name = prim.GetName()
    shader = None
    for child in Usd.PrimRange(prim):
        candidate = UsdShade.Shader(child)
        if candidate and candidate.GetIdAttr().Get() == "UsdPreviewSurface":
            shader = candidate
            break

    base_factor = None
    base_textures = []
    opacity_textures = []
    if shader:
        diffuse = shader.GetInput("diffuseColor")
        if diffuse:
            value = diffuse.Get()
            if value is not None:
                try:
                    base_factor = [round(float(value[i]), 4) for i in range(3)]
                except (TypeError, IndexError, ValueError):
                    base_factor = None
            for raw, channel in connected_textures(diffuse):
                member = find_member(archive_names, raw)
                if member:
                    if member not in texture_cache:
                        texture_cache[member] = texture_stats(archive, member)
                    info = dict(texture_cache[member])
                    info["channel"] = channel
                    base_textures.append(info)
        opacity = shader.GetInput("opacity")
        if opacity:
            for raw, channel in connected_textures(opacity):
                member = find_member(archive_names, raw)
                if member:
                    if member not in texture_cache:
                        texture_cache[member] = texture_stats(archive, member)
                    coverage = texture_cache[member].get("channel_coverage_pct", {}).get(channel[:1].lower())
                    opacity_textures.append({
                        "filename": PurePosixPath(member).name,
                        "channel": channel,
                        "mask_coverage_pct": coverage,
                    })

    tokens = f"{name} {prim.GetPath()} " + " ".join(x["filename"] for x in base_textures)
    lowered = tokens.lower()
    wood_like = any(token in lowered for token in WOOD_TOKENS)
    explicit_leaf = any(token in lowered for token in LEAF_TOKENS)
    leaf_like = explicit_leaf or (
        subcategory in FOLIAGE_CATEGORIES and not wood_like and bool(base_textures)
    )
    first = base_textures[0] if base_textures else None
    color = first.get("average_rgb") if first else base_factor
    base_alpha_cutout = bool(
        first and first.get("has_alpha") and (first.get("transparent_pct") or 0.0) > 0.0
    )
    opacity_cutout = any(
        texture.get("mask_coverage_pct") is not None
        and 0.0 < texture["mask_coverage_pct"] < 100.0
        for texture in opacity_textures
    )
    return {
        "name": name,
        "path": str(prim.GetPath()),
        "leaf_like": bool(leaf_like),
        "base_color_factor": base_factor,
        "base_color_textures": base_textures,
        "opacity_textures": opacity_textures,
        "base_color_has_alpha": bool(first and first.get("has_alpha")),
        "base_color_alpha_coverage_pct": first.get("alpha_coverage_pct") if first else None,
        "leaf_cutout_available": bool(leaf_like and (base_alpha_cutout or opacity_cutout)),
        "average_rgb": color,
        "average_hex": color_hex(color),
    }


def path_under(path: str, root_path: str) -> bool:
    return path == root_path or path.startswith(root_path.rstrip("/") + "/")


def mesh_and_instancer_stats(stage: Usd.Stage, want_cloud: bool) -> dict:
    time = Usd.TimeCode.Default()
    meshes = []
    instancers = []
    materials = []
    for prim in stage.Traverse():
        if prim.IsA(UsdGeom.Mesh):
            mesh = UsdGeom.Mesh(prim)
            counts = mesh.GetFaceVertexCountsAttr().Get(time)
            face_count = len(counts) if counts is not None else 0
            triangle_count = sum(max(0, int(n) - 2) for n in counts) if counts is not None else 0
            meshes.append({
                "path": str(prim.GetPath()),
                "prim": prim,
                "faces": face_count,
                "triangles": triangle_count,
            })
            del counts
        elif prim.IsA(UsdGeom.PointInstancer):
            instancer = UsdGeom.PointInstancer(prim)
            targets = [str(path) for path in instancer.GetPrototypesRel().GetTargets()]
            indices = instancer.GetProtoIndicesAttr().Get(time)
            histogram = Counter(int(index) for index in indices or [] if int(index) >= 0)
            instancers.append({
                "path": str(prim.GetPath()),
                "prim": prim,
                "targets": targets,
                "histogram": histogram,
                "instance_count": sum(histogram.values()),
            })
            del indices
        elif prim.IsA(UsdShade.Material):
            materials.append(UsdShade.Material(prim))

    prototype_paths = sorted({path for item in instancers for path in item["targets"]})
    expanded_triangles = 0
    fixed_triangles = 0
    prototype_face_sum = 0
    prototype_mesh_triangles = {}
    for mesh in meshes:
        owners = [p for p in prototype_paths if path_under(mesh["path"], p)]
        if owners:
            owner = max(owners, key=len)
            prototype_face_sum += mesh["faces"]
            prototype_mesh_triangles[owner] = prototype_mesh_triangles.get(owner, 0) + mesh["triangles"]
        else:
            fixed_triangles += mesh["triangles"]

    if instancers:
        expanded_triangles = fixed_triangles
        for instancer in instancers:
            for index, target in enumerate(instancer["targets"]):
                expanded_triangles += (
                    instancer["histogram"].get(index, 0)
                    * prototype_mesh_triangles.get(target, 0)
                )
        method = "USD faceVertexCounts + PointInstancer protoIndices"
    else:
        expanded_triangles = sum(mesh["triangles"] for mesh in meshes)
        method = "USD faceVertexCounts (uninstanced meshes)"

    cloud = collect_tree_cloud(stage, meshes, instancers, prototype_paths) if want_cloud else None
    return {
        "meshes": meshes,
        "instancers": instancers,
        "materials": materials,
        "prototype_paths": prototype_paths,
        "prototype_count": len(prototype_paths),
        "instance_count": sum(item["instance_count"] for item in instancers),
        "prototype_face_sum": prototype_face_sum,
        "usd_mesh_face_sum": sum(mesh["faces"] for mesh in meshes),
        "expanded_triangle_count": expanded_triangles,
        "expanded_triangle_method": method,
        "point_cloud": cloud,
    }


def collect_tree_cloud(stage: Usd.Stage, meshes: list[dict], instancers: list[dict],
                       prototype_paths: list[str]) -> dict:
    """Keep only a bounded point sample and bounds for this one tree asset."""
    time = Usd.TimeCode.Default()
    cache = UsdGeom.XformCache(time)
    samples = []
    bounds_min = [math.inf, math.inf, math.inf]
    bounds_max = [-math.inf, -math.inf, -math.inf]

    def visit(values, matrix, cap):
        if values is None:
            return
        stride = max(1, len(values) // cap)
        for index, value in enumerate(values):
            point = matrix.Transform(Gf.Vec3d(float(value[0]), float(value[1]), float(value[2])))
            xyz = (float(point[0]), float(point[1]), float(point[2]))
            for axis in range(3):
                bounds_min[axis] = min(bounds_min[axis], xyz[axis])
                bounds_max[axis] = max(bounds_max[axis], xyz[axis])
            if index % stride == 0 and len(samples) < 30000:
                samples.append(xyz)

    has_instances = bool(instancers)
    for item in meshes:
        if has_instances and any(path_under(item["path"], root) for root in prototype_paths):
            continue
        prim = item["prim"]
        values = UsdGeom.Mesh(prim).GetPointsAttr().Get(time)
        visit(values, cache.GetLocalToWorldTransform(prim), 3500)
        del values
    for item in instancers:
        prim = item["prim"].GetPrim()
        values = UsdGeom.PointInstancer(item["prim"]).GetPositionsAttr().Get(time)
        visit(values, cache.GetLocalToWorldTransform(prim), 12000)
        del values

    if not samples or not all(math.isfinite(value) for value in bounds_min + bounds_max):
        return {"samples": [], "bounds_min": None, "bounds_max": None, "width_height_ratio": None}
    dx = max(0.0, bounds_max[0] - bounds_min[0])
    dy = max(0.0, bounds_max[1] - bounds_min[1])
    dz = max(0.0, bounds_max[2] - bounds_min[2])
    width_height = max(dx, dy) / dz if dz > 1e-6 else None
    return {
        "samples": samples,
        "bounds_min": bounds_min,
        "bounds_max": bounds_max,
        "width_height_ratio": width_height,
        "horizontal_axis": 0 if dx >= dy else 1,
    }


def classify_crown(ratio: float | None) -> str:
    if ratio is None:
        return "unknown"
    if ratio < 0.48:
        return "columnar"
    if ratio < 0.96:
        return "round"
    return "umbrella"


def save_tree_thumbnail(name: str, cloud: dict | None, target: Path) -> str:
    width, height = 148, 192
    image = Image.new("RGB", (width, height), (241, 244, 239))
    draw = ImageDraw.Draw(image)
    ratio = None
    if cloud and cloud.get("samples"):
        low, high = cloud["bounds_min"], cloud["bounds_max"]
        axis = cloud["horizontal_axis"]
        horiz_span = max(high[axis] - low[axis], 1e-6)
        vert_span = max(high[2] - low[2], 1e-6)
        ratio = horiz_span / vert_span
        left, right = 12, width - 12
        top, bottom = 8, height - 33
        scale = min((right - left) / horiz_span, (bottom - top) / vert_span)
        actual_w, actual_h = horiz_span * scale, vert_span * scale
        xoff = left + ((right - left) - actual_w) * 0.5
        yoff = bottom - actual_h
        for point in cloud["samples"]:
            x = xoff + (point[axis] - low[axis]) * scale
            y = bottom - (point[2] - low[2]) * scale
            draw.ellipse((x - 1, y - 1, x + 1, y + 1), fill=(43, 91, 47))
    label = name[:22]
    draw.text((4, height - 26), label, fill=(20, 30, 20))
    if ratio is not None:
        draw.text((4, height - 13), f"W/H {ratio:.2f} · {classify_crown(ratio)}", fill=(50, 60, 50))
    target.parent.mkdir(parents=True, exist_ok=True)
    image.save(target, format="PNG", optimize=True)
    return f"{target.relative_to(ROOT).as_posix()}"


def write_contact_sheets(thumb_dir: Path, rows: list[dict], output_dir: Path) -> None:
    tree_rows = [row for row in rows if row["subcategory"] == "trees" and row.get("thumbnail")]
    tile_w, tile_h, columns, page_size = 148, 192, 8, 48
    for page, offset in enumerate(range(0, len(tree_rows), page_size), start=1):
        batch = tree_rows[offset:offset + page_size]
        rows_n = math.ceil(len(batch) / columns)
        sheet = Image.new("RGB", (columns * tile_w, rows_n * tile_h), (224, 229, 223))
        for idx, row in enumerate(batch):
            source = ROOT / row["thumbnail"]
            with Image.open(source) as thumb:
                sheet.paste(thumb.convert("RGB"), ((idx % columns) * tile_w, (idx // columns) * tile_h))
        sheet.save(output_dir / f"tree-contact-{page:02}.jpg", quality=88, optimize=True)


def color_average(materials: list[dict]) -> list[float] | None:
    colors = [material["average_rgb"] for material in materials
              if material.get("leaf_like") and material.get("average_rgb") is not None]
    if not colors:
        return None
    return [round(sum(color[channel] for color in colors) / len(colors), 4) for channel in range(3)]


def winter_signal(row: dict, materials: list[dict], average: list[float] | None) -> tuple[bool, str]:
    text = " ".join([row["name"], row["file"]] + [
        texture["filename"]
        for material in materials
        for texture in material.get("base_color_textures", [])
    ]).lower()
    token = next((term for term in WINTER_TOKENS if term in text), None)
    if token:
        return True, f"texture/name token: {token}"
    if row["subcategory"] == "trees":
        red, green, blue = average or (0.0, 0.0, 0.0)
        greenish = average is not None and green > red * 1.06 and green > blue * 0.92 and green > 0.16
        leaf_alpha = any(material.get("leaf_cutout_available") for material in materials)
        if not greenish and not leaf_alpha:
            evidence = "no leaf-classified base-color texture" if average is None else (
                "non-green leaf average and no cutout alpha in base-color or opacity input"
            )
            return True, evidence
    return False, "no winter signal found"


def deadwood_signal(row: dict, materials: list[dict]) -> tuple[bool, str]:
    if row["subcategory"] == "dead_wood":
        return True, "catalog subcategory dead_wood"
    text = " ".join([row["name"], row["file"]] + [
        texture["filename"]
        for material in materials
        for texture in material.get("base_color_textures", [])
    ]).lower().replace(" ", "_")
    if "deadleaves" in text or "dead_leaves" in text:
        return False, "dead-leaf litter token; not woody material"
    token = next((term for term in DEADWOOD_TOKENS if term in text), None)
    if token:
        return True, f"name/texture token: {token}"
    return False, "no deadwood signal found"


def audit_one(root: Path, row: dict, thumb_dir: Path) -> dict:
    asset_path = root / row["file"]
    result = {field: "" for field in CSV_FIELDS}
    result.update({
        "name": row["name"],
        "subcategory": row["subcategory"],
        "kind": row["kind"],
        "catalog_instances": row.get("instances", 0),
        "catalog_face_sum": row.get("faces", 0),
        "size_m": "x".join(f"{float(v):.3f}" for v in row.get("size_m", [])),
        "file": row["file"],
    })
    stage = None
    with zipfile.ZipFile(asset_path) as archive:
        archive_names = archive.namelist()
        stage = Usd.Stage.Open(str(asset_path))
        if not stage:
            raise RuntimeError("pxr Usd.Stage.Open returned no stage")
        try:
            stats = mesh_and_instancer_stats(stage, row["subcategory"] == "trees")
            texture_cache = {}
            materials = [
                material_record(material, archive, archive_names, row["subcategory"], texture_cache)
                for material in stats["materials"]
            ]
            leaf_materials = [m for m in materials if m.get("leaf_like")]
            average = color_average(materials)
            winter, winter_evidence = winter_signal(row, materials, average)
            deadwood, deadwood_evidence = deadwood_signal(row, materials)
            cloud = stats["point_cloud"]
            ratio = cloud.get("width_height_ratio") if cloud else None
            size = row.get("size_m") or []
            size_ratio = max(float(size[0]), float(size[1])) / float(size[2]) if len(size) == 3 and size[2] else None
            shape_ratio = ratio if ratio is not None else size_ratio
            thumbnail = ""
            if row["subcategory"] == "trees":
                thumbnail = save_tree_thumbnail(
                    row["name"], cloud, thumb_dir / f"{row['name']}.png"
                )
            result.update({
                "prototype_count": stats["prototype_count"] or (1 if stats["meshes"] else 0),
                "tree_internal_instance_count": stats["instance_count"] or row.get("instances", 0),
                "prototype_face_sum": stats["usd_mesh_face_sum"],
                "usd_mesh_face_sum": stats["usd_mesh_face_sum"],
                "expanded_triangle_count": stats["expanded_triangle_count"],
                "expanded_triangle_method": stats["expanded_triangle_method"],
                "size_width_height_ratio": f"{size_ratio:.3f}" if size_ratio is not None else "",
                "width_height_ratio": f"{shape_ratio:.3f}" if shape_ratio is not None else "",
                "canopy_shape": classify_crown(shape_ratio) if row["subcategory"] == "trees" else "",
                "shape_basis": (
                    "pxr point-cloud bbox + catalog size_m; inspect thumbnail"
                    if row["subcategory"] == "trees" and ratio is not None
                    else "catalog size_m"
                ),
                "material_count": len(materials),
                "materials_json": json.dumps(materials, ensure_ascii=False, separators=(",", ":")),
                "leaf_texture_alpha_count": sum(
                    bool(m.get("leaf_like") and m.get("base_color_has_alpha")) for m in materials
                ),
                "leaf_texture_usable_alpha_count": sum(
                    bool(
                        m.get("leaf_like")
                        and m.get("base_color_has_alpha")
                        and (m.get("base_color_alpha_coverage_pct") or 0.0) < 100.0
                    )
                    for m in materials
                ),
                "leaf_cutout_material_count": sum(
                    bool(m.get("leaf_cutout_available")) for m in materials
                ),
                "average_leaf_color_rgb": ",".join(f"{c:.4f}" for c in average) if average else "",
                "average_leaf_color_hex": color_hex(average),
                "suspected_winter": str(winter).lower(),
                "winter_evidence": winter_evidence,
                "suspected_deadwood": str(deadwood).lower(),
                "deadwood_evidence": deadwood_evidence,
                "thumbnail": thumbnail,
            })
        finally:
            stage = None
            gc.collect()
    return result


def write_csv(path: Path, rows: list[dict]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    with temporary.open("w", encoding="utf-8-sig", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=CSV_FIELDS, extrasaction="ignore")
        writer.writeheader()
        writer.writerows(rows)
        handle.flush()
    temporary.replace(path)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, default=ASSET_ROOT / "catalog.json")
    parser.add_argument("--asset-root", type=Path, default=ASSET_ROOT)
    parser.add_argument("--output", type=Path, default=ROOT / "out" / "audit" / "assets.csv")
    parser.add_argument("--thumbnail-dir", type=Path,
                        default=ROOT / "out" / "audit" / "tree-thumbnails")
    parser.add_argument("--subcategory", choices=SUBCATEGORIES, action="append")
    parser.add_argument("--name-contains")
    parser.add_argument("--limit", type=int, help="Process only the first N matching assets")
    args = parser.parse_args()

    catalog = json.loads(args.catalog.read_text(encoding="utf-8"))
    selected = [row for row in catalog["assets"] if row.get("subcategory") in SUBCATEGORIES]
    if args.subcategory:
        allowed = set(args.subcategory)
        selected = [row for row in selected if row["subcategory"] in allowed]
    if args.name_contains:
        needle = args.name_contains.lower()
        selected = [row for row in selected if needle in row["name"].lower()]
    selected.sort(key=lambda row: (row["subcategory"], row["name"]))
    if args.limit is not None:
        selected = selected[:max(0, args.limit)]

    rows = []
    failures = 0
    for index, row in enumerate(selected, start=1):
        print(f"[{index}/{len(selected)}] {row['subcategory']}/{row['name']}", flush=True)
        try:
            result = audit_one(args.asset_root, row, args.thumbnail_dir)
        except Exception as error:
            failures += 1
            result = {field: "" for field in CSV_FIELDS}
            result.update({
                "name": row["name"],
                "subcategory": row["subcategory"],
                "kind": row["kind"],
                "catalog_instances": row.get("instances", 0),
                "catalog_face_sum": row.get("faces", 0),
                "size_m": "x".join(f"{float(v):.3f}" for v in row.get("size_m", [])),
                "file": row["file"],
                "error": f"{type(error).__name__}: {error}",
            })
            print(f"  ERROR: {result['error']}", file=sys.stderr, flush=True)
        rows.append(result)

    write_csv(args.output, rows)
    write_contact_sheets(args.thumbnail_dir, rows, args.output.parent)
    print(f"Wrote {len(rows)} rows to {args.output}; {failures} asset error(s)")
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
