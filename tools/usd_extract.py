#!/usr/bin/env python3
"""Extract a self-contained USDA/USDZ vegetation asset to forest-bake IR.

The geometry blob is a sequence of little-endian records, eight f32 values per
vertex (position.xyz, normal.xyz, uv.xy), followed by u32 indices per mesh.
JSON stores byte offsets so very large assets never need to be embedded in JSON.
"""

from __future__ import annotations

import argparse
import array
import hashlib
import json
import math
import os
from pathlib import Path, PurePosixPath
import re
import sys
import zipfile

from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade


SCHEMA = 1
DEFAULT_TIME = Usd.TimeCode.Default()


def normalize_asset_path(value: str) -> str:
    value = value.replace("\\", "/")
    while value.startswith("./"):
        value = value[2:]
    return str(PurePosixPath(value))


def unpack_texture(archive: zipfile.ZipFile, members: dict[str, str], value: str, output: Path) -> str | None:
    value = normalize_asset_path(value)
    candidates = [value]
    bracket = re.search(r"\[([^\]]+)\]$", value)
    if bracket:
        candidates.insert(0, normalize_asset_path(bracket.group(1)))
    member = next((members[c] for c in candidates if c in members), None)
    if member is None:
        basename = PurePosixPath(value).name
        matches = [entry for entry in members.values() if PurePosixPath(entry).name == basename]
        member = matches[0] if len(matches) == 1 else None
    if member is None:
        return None

    data = archive.read(member)
    digest = hashlib.sha256(data).hexdigest()[:16]
    suffix = Path(member).suffix.lower() or ".bin"
    relative = Path("textures") / f"{digest}{suffix}"
    destination = output / relative
    destination.parent.mkdir(parents=True, exist_ok=True)
    if not destination.exists():
        destination.write_bytes(data)
    return relative.as_posix()


def connected_texture(shader_input: UsdShade.Input, archive: zipfile.ZipFile, members: dict[str, str], output: Path):
    if not shader_input:
        return None
    sources, _ = shader_input.GetConnectedSources()
    for source in sources:
        prim = source.source.GetPrim()
        if not prim or not prim.IsValid():
            continue
        shader = UsdShade.Shader(prim)
        file_input = shader.GetInput("file")
        if not file_input:
            continue
        file_value = file_input.Get()
        if isinstance(file_value, Sdf.AssetPath):
            path = file_value.resolvedPath or file_value.path
        else:
            path = str(file_value or "")
        extracted = unpack_texture(archive, members, path, output)
        if extracted:
            return {"file": extracted, "channel": str(source.sourceName)}
    return None


def scalar_input(shader: UsdShade.Shader, name: str, fallback: float) -> float:
    value = shader.GetInput(name).Get() if shader.GetInput(name) else None
    if value is None:
        return fallback
    try:
        return float(value)
    except (TypeError, ValueError):
        return fallback


def vector_input(shader: UsdShade.Shader, name: str, fallback: tuple[float, float, float]):
    value = shader.GetInput(name).Get() if shader.GetInput(name) else None
    if value is None:
        return list(fallback)
    try:
        return [float(value[i]) for i in range(3)]
    except (TypeError, IndexError, ValueError):
        return list(fallback)


def bound_material(imageable: UsdGeom.Imageable):
    material, _ = UsdShade.MaterialBindingAPI(imageable).ComputeBoundMaterial()
    return material if material and material.GetPrim().IsValid() else None


def material_description(material, double_sided: bool, archive, members, output, material_cache):
    path = str(material.GetPath()) if material else "__default__"
    key = (path, bool(double_sided))
    if key in material_cache:
        return material_cache[key]

    shader = None
    if material:
        for prim in Usd.PrimRange(material.GetPrim()):
            candidate = UsdShade.Shader(prim)
            if candidate and candidate.GetIdAttr().Get() == "UsdPreviewSurface":
                shader = candidate
                break

    name = material.GetPrim().GetName() if material else "default"
    textures = {}
    if shader:
        for input_name, output_name in (
            ("diffuseColor", "base_color"),
            ("normal", "normal"),
            ("roughness", "roughness"),
            ("metallic", "metallic"),
            ("opacity", "opacity"),
        ):
            texture = connected_texture(shader.GetInput(input_name), archive, members, output)
            if texture:
                textures[output_name] = texture

    search = f"{path} {name} " + " ".join(item["file"] for item in textures.values())
    lowered = search.lower()
    is_leaf = any(token in lowered for token in ("foliage", "leaf", "leaves", "needle", "fern", "grass", "frond", "plant"))
    is_bark = any(token in lowered for token in ("bark", "trunk", "wood", "branch"))
    if is_leaf and is_bark:
        # A material named for a twig is bark even when the source asset also has foliage.
        is_leaf = "foliage" in lowered or "leaf" in lowered or "leaves" in lowered
        is_bark = not is_leaf

    diffuse = vector_input(shader, "diffuseColor", (0.8, 0.8, 0.8)) if shader else [0.8, 0.8, 0.8]
    description = {
        "name": name,
        "usd_material": path,
        "base_color_factor": diffuse,
        "subsurface_weight": scalar_input(shader, "forest:subsurfaceWeight", .65) if shader else .65,
        "roughness_factor": scalar_input(shader, "roughness", 0.8) if shader else 0.8,
        "metallic_factor": scalar_input(shader, "metallic", 0.0) if shader else 0.0,
        "opacity_factor": scalar_input(shader, "opacity", 1.0) if shader else 1.0,
        "alpha_cutoff": scalar_input(shader, "opacityThreshold", 0.0) if shader else 0.0,
        "double_sided": bool(double_sided),
        "leaf": is_leaf,
        "bark": is_bark,
        "textures": textures,
    }
    material_id = len(material_cache) // 2
    material_cache[key] = material_id
    material_cache[("description", material_id)] = description
    return material_id


def primvar_data(mesh_prim, name: str):
    primvar = UsdGeom.PrimvarsAPI(mesh_prim).FindPrimvarWithInheritance(name)
    if not primvar or not primvar.GetAttr().HasAuthoredValueOpinion():
        return None, "", None
    values = primvar.Get(DEFAULT_TIME)
    if values is None:
        return None, "", None
    indices = primvar.GetIndicesAttr().Get(DEFAULT_TIME) if primvar.IsIndexed() else None
    return values, str(primvar.GetInterpolation()), indices


def attribute_index(interpolation: str, point_index: int, face_index: int, corner_index: int):
    if interpolation in ("vertex", "varying"):
        return point_index
    if interpolation == "uniform":
        return face_index
    if interpolation in ("faceVarying", "faceVaryingLinear"):
        return corner_index
    return 0


def newell(points):
    x = y = z = 0.0
    for first, second in zip(points, points[1:] + points[:1]):
        x += (first[1] - second[1]) * (first[2] + second[2])
        y += (first[2] - second[2]) * (first[0] + second[0])
        z += (first[0] - second[0]) * (first[1] + second[1])
    length = math.sqrt(x * x + y * y + z * z)
    if length <= 1e-20:
        return (0.0, 0.0, 1.0)
    return (x / length, y / length, z / length)


def triangulate_polygon(indices, positions):
    if len(indices) == 3:
        return [(0, 1, 2)]
    polygon = [positions[index] for index in indices]
    normal = newell(polygon)
    drop = max(range(3), key=lambda axis: abs(normal[axis]))
    projected = [tuple(point[i] for i in range(3) if i != drop) for point in polygon]
    area = sum(
        first[0] * second[1] - second[0] * first[1]
        for first, second in zip(projected, projected[1:] + projected[:1])
    )
    orientation = 1.0 if area >= 0.0 else -1.0
    remaining = list(range(len(indices)))
    triangles = []

    def cross(a, b, c):
        return (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])

    def inside(point, a, b, c):
        c0 = cross(a, b, point) * orientation
        c1 = cross(b, c, point) * orientation
        c2 = cross(c, a, point) * orientation
        return c0 >= -1e-10 and c1 >= -1e-10 and c2 >= -1e-10

    attempts = 0
    while len(remaining) > 3 and attempts < len(indices) * len(indices):
        clipped = False
        for offset, current in enumerate(remaining):
            previous = remaining[offset - 1]
            following = remaining[(offset + 1) % len(remaining)]
            a, b, c = projected[previous], projected[current], projected[following]
            if cross(a, b, c) * orientation <= 1e-12:
                continue
            if any(
                inside(projected[candidate], a, b, c)
                for candidate in remaining
                if candidate not in (previous, current, following)
            ):
                continue
            triangles.append((previous, current, following))
            del remaining[offset]
            clipped = True
            break
        if not clipped:
            break
        attempts += 1
    if len(remaining) == 3:
        triangles.append(tuple(remaining))
    elif not triangles:
        # Degenerate/self-intersecting source polygons are uncommon; keep their
        # winding and all vertices available to the baker rather than dropping them.
        triangles.extend((0, i, i + 1) for i in range(1, len(indices) - 1))
    return triangles


def normalize3(value):
    length = math.sqrt(sum(component * component for component in value))
    if length <= 1e-20:
        return (0.0, 0.0, 1.0)
    return tuple(component / length for component in value)


def transform_dir(matrix, value):
    transformed = matrix.TransformDir(Gf.Vec3d(*value))
    return normalize3((float(transformed[0]), float(transformed[1]), float(transformed[2])))


def matrix_values(matrix):
    return [float(matrix[row][column]) for row in range(4) for column in range(4)]


def mesh_material_ids(mesh_prim, face_count, material_cache, archive, members, output):
    imageable = UsdGeom.Imageable(mesh_prim)
    double_sided = bool(UsdGeom.Mesh(mesh_prim).GetDoubleSidedAttr().Get(DEFAULT_TIME) or False)
    fallback = material_description(bound_material(imageable), double_sided, archive, members, output, material_cache)
    face_materials = [fallback] * face_count
    subsets = UsdGeom.Subset.GetGeomSubsets(imageable)
    for subset in subsets:
        material_id = material_description(bound_material(UsdGeom.Imageable(subset.GetPrim())), double_sided, archive, members, output, material_cache)
        for face in subset.GetIndicesAttr().Get(DEFAULT_TIME) or []:
            face = int(face)
            if 0 <= face < face_count:
                face_materials[face] = material_id
    return face_materials


def transform_for_mesh(cache, mesh_prim, root_prim, prototype_root):
    mesh_world = cache.GetLocalToWorldTransform(mesh_prim)
    reference_world = cache.GetLocalToWorldTransform(prototype_root if prototype_root else root_prim)
    return mesh_world * reference_world.GetInverse()


def leaf_card_metadata(prim, relative):
    points = prim.GetAttribute('forest:leafCardPoints').Get()
    uvs = prim.GetAttribute('forest:leafCardUVs').Get()
    if not points and not uvs:
        return []
    if not points or not uvs or len(points) != len(uvs) or len(points) % 4:
        raise ValueError('invalid authored leaf-card metadata')
    transformed = [list(relative.Transform(Gf.Vec3d(*point))) for point in points]
    return [{'points': transformed[i:i+4], 'uvs': [list(v) for v in uvs[i:i+4]]}
            for i in range(0, len(points), 4)]


def extract_mesh(mesh_prim, prototype_id, reference_root, root_prim, cache, archive, members, output, material_cache, geometry_file, meshes):
    usd_mesh = UsdGeom.Mesh(mesh_prim)
    points = usd_mesh.GetPointsAttr().Get(DEFAULT_TIME) or []
    face_counts = usd_mesh.GetFaceVertexCountsAttr().Get(DEFAULT_TIME) or []
    face_indices = usd_mesh.GetFaceVertexIndicesAttr().Get(DEFAULT_TIME) or []
    if not points or not face_counts:
        return 0

    relative = transform_for_mesh(cache, mesh_prim, root_prim, reference_root)
    transformed_points = []
    for point in points:
        value = relative.Transform(Gf.Vec3d(float(point[0]), float(point[1]), float(point[2])))
        transformed_points.append((float(value[0]), float(value[1]), float(value[2])))
    normal_matrix = relative.GetInverse().GetTranspose()

    normals, normal_interpolation, normal_indices = primvar_data(mesh_prim, "normals")
    if normals is None:
        authored = usd_mesh.GetNormalsAttr().Get(DEFAULT_TIME)
        if authored:
            normals = authored
            normal_interpolation = str(usd_mesh.GetNormalsAttr().GetMetadata("interpolation") or "")
    uvs, uv_interpolation, uv_indices = primvar_data(mesh_prim, "st")
    if uvs is None:
        uvs, uv_interpolation, uv_indices = primvar_data(mesh_prim, "uv")

    corners_total = len(face_indices)
    if normals and not normal_interpolation:
        normal_interpolation = "vertex" if len(normals) == len(points) else "faceVarying"
    if uvs and not uv_interpolation:
        uv_interpolation = "vertex" if len(uvs) == len(points) else "faceVarying"

    face_materials = mesh_material_ids(mesh_prim, len(face_counts), material_cache, archive, members, output)
    position = 0
    triangulated = 0
    groups = {}
    corner_base = 0
    for face_index, count in enumerate(face_counts):
        count = int(count)
        polygon_source_indices = [int(index) for index in face_indices[position : position + count]]
        if len(polygon_source_indices) >= 3:
            triangles = triangulate_polygon(polygon_source_indices, transformed_points)
            group = groups.setdefault(face_materials[face_index], {"vertices": array.array("f"), "indices": array.array("I"), "vertex_map": {}})
            for triangle in triangles:
                tri_points = [transformed_points[polygon_source_indices[i]] for i in triangle]
                face_normal = newell(tri_points)
                if (sum((tri_points[1][i] - tri_points[0][i]) ** 2 for i in range(3)) < 1e-24 or
                        sum((tri_points[2][i] - tri_points[0][i]) ** 2 for i in range(3)) < 1e-24):
                    continue
                for local_corner in triangle:
                    point_index = polygon_source_indices[local_corner]
                    absolute_corner = corner_base + local_corner
                    if normals:
                        source_index = attribute_index(normal_interpolation, point_index, face_index, absolute_corner)
                        if normal_indices is not None and source_index < len(normal_indices):
                            source_index = int(normal_indices[source_index])
                        if source_index < len(normals):
                            raw_normal = normals[source_index]
                            normal = transform_dir(normal_matrix, (float(raw_normal[0]), float(raw_normal[1]), float(raw_normal[2])))
                            normal_key = ("n", source_index)
                        else:
                            normal = face_normal
                            normal_key = ("f", face_index)
                    else:
                        normal = face_normal
                        normal_key = ("f", face_index)

                    if uvs:
                        source_uv_index = attribute_index(uv_interpolation, point_index, face_index, absolute_corner)
                        if uv_indices is not None and source_uv_index < len(uv_indices):
                            source_uv_index = int(uv_indices[source_uv_index])
                        if source_uv_index < len(uvs):
                            raw_uv = uvs[source_uv_index]
                            uv = (float(raw_uv[0]), float(raw_uv[1]))
                            uv_key = source_uv_index
                        else:
                            uv = (0.0, 0.0)
                            uv_key = -1
                    else:
                        uv = (0.0, 0.0)
                        uv_key = -1

                    # Face-varying streams often repeat identical attributes
                    # with distinct indices for every corner. Weld equal values
                    # so meshopt sees adjacency; preserve real normal/UV seams.
                    key = (*transformed_points[point_index], *normal, *uv)
                    vertex_index = group["vertex_map"].get(key)
                    if vertex_index is None:
                        vertex_index = len(group["vertices"]) // 8
                        group["vertex_map"][key] = vertex_index
                        group["vertices"].extend((*transformed_points[point_index], *normal, *uv))
                    group["indices"].append(vertex_index)
                triangulated += 1
        position += count
        corner_base += count

    for material_id, group in groups.items():
        if sys.byteorder != "little":
            group["vertices"].byteswap()
            group["indices"].byteswap()
        vertex_offset = geometry_file.tell()
        geometry_file.write(group["vertices"].tobytes())
        index_offset = geometry_file.tell()
        geometry_file.write(group["indices"].tobytes())
        meshes.append({
            "name": str(mesh_prim.GetPath()),
            "material": material_id,
            "prototype_id": prototype_id,
            "vertex_offset": vertex_offset,
            "vertex_count": len(group["vertices"]) // 8,
            "index_offset": index_offset,
            "index_count": len(group["indices"]),
            "triangles": len(group["indices"]) // 3,
            # Optional intact leaf rectangles authored by the procedural tree
            # generator. Keep them together in whole-tree LODs; a triangle
            # fragment from a detailed card cannot stand in for a whole twig.
            "leaf_cards": leaf_card_metadata(mesh_prim, relative) if len(groups) == 1 else [],
        })
    return triangulated


def resolve_root(stage):
    root = stage.GetDefaultPrim()
    if root and root.IsValid():
        return root
    children = stage.GetPseudoRoot().GetChildren()
    if not children:
        raise RuntimeError("USD stage has no root prim")
    return children[0]


def thicken_needle_sprays(scene, directory):
    """Recover subpixel needles inside the two T37 spray tiles only."""
    import numpy as np
    from PIL import Image
    from scipy.ndimage import maximum_filter

    mesh, = [m for m in scene['meshes'] if m['leaf_cards']]
    textures = scene['materials'][mesh['material']]['textures']
    source = textures['base_color']['file']
    if source != textures['opacity']['file']:
        raise ValueError('needle sprays require packed opacity')
    with Image.open(directory/source) as image:
        atlas = np.array(image.convert('RGBA'))
    height, width = atlas.shape[:2]
    for card in mesh['leaf_cards']:
        uv = np.array(card['uvs'])
        x, y = np.rint(uv * [width, height]).astype(int).T
        if x.min() < width//2 or x.max() > width or y.min() < 0 or y.max() > height:
            raise ValueError('needle projection overlaps the original needle atlas')
        # Two single-texel steps into the prefilled RGB gutter. Do not
        # expand the original leaf region used by the fine prototype.
        alpha = atlas[height-y.max():height-y.min(), x.min():x.max(), 3]
        cross = [[0,1,0], [1,1,1], [0,1,0]]
        for _ in range(2):
            alpha[:] = maximum_filter(alpha, footprint=cross)
    target = 'textures/needle-sprays.png'
    Image.fromarray(atlas).save(directory/target)
    for role in ('base_color', 'opacity'):
        textures[role]['file'] = target


def extract(usdz: Path, out_dir: Path):
    out_dir.mkdir(parents=True, exist_ok=True)
    archive = zipfile.ZipFile(usdz)
    members = {normalize_asset_path(item.filename): item.filename for item in archive.infolist() if not item.is_dir()}
    stage = Usd.Stage.Open(str(usdz))
    if not stage:
        raise RuntimeError(f"pxr could not open {usdz}")
    up_axis = str(UsdGeom.GetStageUpAxis(stage))
    meters_per_unit = float(UsdGeom.GetStageMetersPerUnit(stage))
    if up_axis != "Z":
        raise RuntimeError(f"expected Z-up input, got {up_axis}-up")
    if abs(meters_per_unit - 1.0) > 1e-6:
        raise RuntimeError(f"expected metre units, got metersPerUnit={meters_per_unit}")

    root = resolve_root(stage)
    cache = UsdGeom.XformCache(DEFAULT_TIME)
    root_path = root.GetPath()
    prototype_roots = {}
    instancers = []
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.PointInstancer):
            continue
        instancer = UsdGeom.PointInstancer(prim)
        targets = list(instancer.GetPrototypesRel().GetTargets())
        ids = []
        for target in targets:
            prototype_id = len(prototype_roots)
            prototype_roots[target] = prototype_id
            ids.append(prototype_id)
        instancers.append((instancer, targets, ids))

    material_cache = {}
    meshes = []
    prototypes = []
    instances = []
    geometry_path = out_dir / "geometry.bin"
    with geometry_path.open("wb") as geometry_file:
        for prim in stage.Traverse():
            if not prim.IsA(UsdGeom.Mesh):
                continue
            prototype_root = None
            for path, proto_id in prototype_roots.items():
                if prim.GetPath().HasPrefix(path):
                    prototype_root = stage.GetPrimAtPath(path)
                    break
            prototype_id = prototype_roots[prototype_root.GetPath()] if prototype_root else -1
            extract_mesh(prim, prototype_id, prototype_root, root, cache, archive, members, out_dir, material_cache, geometry_file, meshes)

        for instancer, targets, proto_ids in instancers:
            for target, proto_id in zip(targets, proto_ids):
                first_mesh = next((index for index, mesh in enumerate(meshes) if mesh["prototype_id"] == proto_id), len(meshes))
                mesh_count = sum(1 for mesh in meshes if mesh["prototype_id"] == proto_id)
                prototypes.append({"id": proto_id, "name": str(target), "first_mesh": first_mesh, "mesh_count": mesh_count})

            transforms = instancer.ComputeInstanceTransformsAtTime(
                DEFAULT_TIME,
                DEFAULT_TIME,
                UsdGeom.PointInstancer.IncludeProtoXform,
                UsdGeom.PointInstancer.IgnoreMask,
            )
            proto_indices = instancer.GetProtoIndicesAttr().Get(DEFAULT_TIME) or []
            instancer_to_root = cache.GetLocalToWorldTransform(instancer.GetPrim()) * cache.GetLocalToWorldTransform(root).GetInverse()
            for index, transform in enumerate(transforms):
                proto_slot = int(proto_indices[index])
                if proto_slot < 0 or proto_slot >= len(proto_ids):
                    continue
                instance_to_root = transform * instancer_to_root
                instances.append({"prototype_id": proto_ids[proto_slot], "transform": matrix_values(instance_to_root)})

    descriptions = [material_cache[("description", i)] for i in range(len(material_cache) // 2)]
    # Catalog face counts count unique source geometry once. PointInstancer
    # multiplicity is stored separately so the baker never expands repeated trees.
    source_triangles = sum(mesh["triangles"] for mesh in meshes)

    scene = {
        "schema": SCHEMA,
        "source": usdz.name,
        "root_prim": str(root_path),
        "up_axis": up_axis,
        "meters_per_unit": meters_per_unit,
        "source_triangles": source_triangles,
        "whole_lod_minimum": int(root.GetAttribute('forest:wholeLodMinimumTriangles').Get() or 0),
        "whole_lod_targets": list(root.GetAttribute('forest:wholeLodTriangleTargets').Get() or [60000,20000,6000,2000]),
        "materials": descriptions,
        "meshes": meshes,
        "prototypes": prototypes,
        "instances": instances,
    }
    if usdz.name == "SK_European_Beech_Saplings_01_A.usdz":
        from beech_lod import prepare
        prepare(scene, out_dir)
    elif (form := root.GetAttribute("forest:frondForm").Get()) in ("narrow", "triangular", "feather"):
        from fern_lod import prepare
        prepare(scene, out_dir, form)
    elif (root.GetCustomDataByKey("form") in ("pine_five", "pine_two", "spruce")
          and root.GetAttribute("forest:sprayCards").Get() == "T37 Blender spray cards"):
        if root.GetCustomDataByKey("form") == "spruce":
            # T37 stores the full fan first and a narrow profile second.
            # The new drooping boughs already expose fans in all directions.
            # Sampling the profile alone in W3 leaves isolated bare sticks.
            for mesh in meshes:
                mesh["leaf_cards"] = mesh["leaf_cards"][:1]
        thicken_needle_sprays(scene, out_dir)
    elif ((form := root.GetCustomDataByKey("form")) in ("juniper", "rhododendron")
          and any(m["leaf_cards"] for m in meshes)):
        from shrub_lod import prepare
        prepare(scene, out_dir, form)
    (out_dir / "scene.json").write_text(json.dumps(scene, separators=(",", ":")), encoding="utf-8")
    archive.close()
    return source_triangles


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("usdz", type=Path)
    parser.add_argument("--out", required=True, type=Path, help="directory for scene.json, geometry.bin and textures/")
    args = parser.parse_args()
    triangles = extract(args.usdz, args.out)
    print(f"extracted {args.usdz.name}: {triangles:,} source triangles -> {args.out}")


if __name__ == "__main__":
    main()
