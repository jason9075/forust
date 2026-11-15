# forest-asset

`forest-asset` defines the read-only runtime contract written by `forest-bake`.
The current writer emits **v2**; the reader accepts **v1 and v2**. All original
header fields and record layouts retain their v1 meaning. See the v2 section
below before integrating distant trees or coverage-corrected discrete LODs.
An `.fasset` is a little-endian, versioned binary file. `MappedAsset::open`
maps it read-only and `AssetView` validates the header, every table range, and
all mesh, material, instance, cluster, and mip references before exposing slices.
The header and sections are 16-byte aligned; the runtime can upload BCn mip
payloads directly without decoding the source images.

The 312-byte header contains magic/version/size, the input SHA-256, bounds and
decode metadata, followed by counts and absolute byte offsets. Sections are in
this order (padding to 16 bytes between sections):

| Section | Record bytes |
| --- | ---: |
| Packed vertices / u32 indices | 20 / 4 |
| Materials / discrete LODs / meshes | 56 / 24 / 88 |
| Clusters / cluster vertex ids / local triangle bytes | 84 / 4 / 1 |
| Prototypes / instances | 24 / 72 |
| UTF-8 string bytes | 1 |
| Textures / mip descriptors | 32 / 24 |
| BCn mip payloads | variable |

Counts are element counts; index and vertex references are global to the file.
Only a cluster's byte triangle indices are local to its cluster vertex list.
The reader checks table ordering, alignment, multiplication/addition overflow,
file extents, referenced ranges, compressed mip sizes and complete mip chains.
Malformed counts/offsets return `AssetError` before any table is exposed. No
allocation is sized from a header count: `MappedAsset` retains a read-only mmap
and `AssetView` borrows slices. `open()` maps; `view()` performs validation.

## Coordinates and vertex packing

All input stages use OpenUSD Z-up, right-handed coordinates in metres. The
extractor rejects other stage units or up axes so the asset is never silently
rotated or rescaled. Ordinary meshes are stored in asset-root space. A
PointInstancer prototype is stored in prototype-local space and each instance
stores a row-major, row-vector transform into asset-root space.

Each `MeshRecord` has its own position and UV decode ranges. A position is
reconstructed as `position_min + u16_position * position_scale`; each UV
component is `uv_min + u16_uv * uv_scale`. Per-mesh ranges preserve precision
for small prototype parts inside a tall tree. The packed vertex is 20 bytes:

| Field | Bytes | Encoding |
| --- | ---: | --- |
| Position | 6 | Three unsigned 16-bit values |
| Normal | 4 | Two signed 16-bit octahedral values |
| Tangent | 4 | Two signed 16-bit octahedral values |
| UV | 4 | Two unsigned 16-bit values |
| Wind | 2 | Radial distance in 7 bits plus tangent handedness in its high bit; height weight in 8 bits |

Normal and tangent decode to `[-1, 1]` before octahedral reconstruction. The
tangent sign is `-1` when the radial byte's high bit is set, otherwise `+1`.
Wind weights are zero near the trunk/base and approach 127 / 255 toward the
crown/outer edge. Prototype weights are measured in prototype-local bounds;
the instance transform places them in the tree.

The asset header stores the full transformed AABB and a bounding sphere. For a
PointInstancer, those bounds include all instance transforms but geometry and
clusters are stored once per prototype. The trunk origin is estimated from
low bark vertices, with the bottom-centre of the asset bounds as a fallback.

## Materials and textures

`MaterialRecord` stores base-color factors, roughness, metallic, alpha cutoff,
base-color/normal/ORM texture indices, and flags for alpha test, double-sided,
leaf, bark, subsurface, and wind. Leaf materials get a subsurface weight and
double-sided rendering. ORM channels are AO, roughness, and metallic.

Texture payloads contain complete mip chains: BC7 RGBA for base color, BC5 RG
for OpenGL-Y normal maps, and BC7 RGBA for ORM. Alpha-test base-color mips
adjust alpha after downsampling to keep coverage at the material cutoff. Mip
records store dimensions and byte offsets, so compressed levels can be copied
straight to a GPU texture.

## Discrete LOD and CLOD clusters

Each material mesh has a discrete index-range LOD chain. LOD0 references the
extracted triangles; lower levels are simplified by `meshopt` and carry a
geometric error in metres. The coarsest level shares an approximately 1,800-face
budget across all stored material meshes, proportional to their source triangle
counts (at least one triangle per mesh). UV-aware permissive simplification can
cross source attribute seams, and pruning reduces disconnected leaf cards.
Discrete levels replace a complete mesh; boundary locking is reserved for the
CLOD hierarchy, whose groups can be refined independently.

Equal position/normal/UV values are welded by the extractor even when USD
face-varying arrays give each corner a distinct attribute index. Real seams are
retained. Discrete simplification includes UV error weights and requests absolute
error from meshopt. Mesh LOD chains may have different lengths: for a global
level `L`, draw `mesh.lods[min(L, mesh.lod_count - 1)]`. `inspect` uses this same
clamping when summing triangles; dropping a mesh after its last level would make
leaves disappear and under-report the cost.

The M4 meshlet hierarchy is generated by `meshopt` CLOD. Each cluster stores a
local vertex list and byte-sized local triangle indices, a bounding sphere, a
normal cone, its `group_id` and `refined_group`, and the error/sphere of its
coarser parent group. Sparse topological boundary vertices are locked before
CLOD; card meshes remain simplifiable. The
cluster list is a DAG: `refined_group` points toward the more detailed group
that refines a cluster; `-1` marks a terminal/original cluster. Cluster bounds
are for culling. A material mesh id maps every cluster back to its draw
material.

For a uniform world-space error threshold, the stored convention matches the
`meshopt` CLOD selector:

```text
for cluster in visible_mesh.clusters:
    if cluster.parent_error > threshold >= cluster.own_error:
        emit(cluster)
```

This chooses the more detailed side of each parent/child boundary at a cut.
For a camera-dependent pixel-error cut, the decision must be shared by every
cluster in the same group; independently projecting each cluster's culling
sphere can introduce cracks. Build group metrics from the stored parent
sphere/error, keyed by `(mesh_id, group_id)`:

```text
for cluster in mesh.clusters:
    group[cluster.group_id] = (cluster.parent_sphere, cluster.parent_error)
for cluster in mesh.clusters:
    parent_px = projected_error(group[cluster.group_id], camera)
    own_px = 0 if cluster.refined_group == -1 else
             projected_error(group[cluster.refined_group], camera)
    if parent_px > pixel_budget >= own_px:
        emit(cluster)
```

Use the same instance transform and conservative scale for both metrics.
For discrete LOD, the runtime picks the coarsest LOD whose projected error is
within its pixel budget. For CLOD, frustum and normal-cone culling use each
cluster's own sphere and cone after the group decision (disable cone culling
for double-sided leaves). A test enumerates
the meshopt fixture's group-error cut thresholds and verifies closed interior
edges and unchanged surface coverage.

## PointInstancer choice

Megaplant assets keep `prototype geometry + instance transforms`; they are not
expanded into a single world-space tree mesh. In this catalog a prototype twig
or branch is repeated hundreds or thousands of times. Keeping it once reduces
the baked vertex, texture, and meshlet storage substantially. Each prototype
still has its own discrete LODs and CLOD clusters, so the renderer can choose
tree detail while applying an instance transform. This favors memory use and
retains the source leaf silhouettes; a future renderer may add per-instance
cluster culling without changing the file format.

## Reader sketch

```text
map = MappedAsset::open(path)
asset = map.view()?                 // validates before exposing slices
for mesh in asset.meshes():
    if mesh.prototype_id != -1:
        continue                    // submitted through instances below
    if mode == DISCRETE_LOD:
        lod = coarsest_lod_within_pixel_error(mesh.lods, camera, budget)
        draw_index_range(lod, material[mesh.material_id])
    else:
        emit_visible_clusters_using_group_metrics(mesh, identity_transform)
for instance in asset.instances():
    submit_prototype_meshes(instance.prototype_id, instance.transform, mode)
for texture in asset.textures():
    upload_bc_mips(asset.mip_bytes(texture.mips))
```

The renderer is responsible for deciding whether to draw the static asset body,
prototype instances, or both. No USD or Python dependency is needed at runtime.

## Bake and validate

```sh
tools/capped 12 -- cargo build --release -p forest-bake
tools/capped 16 -- target/release/forest-bake bake --manifest assets/forest.toml --out baked/
tools/capped 12 -- target/release/forest-bake inspect baked/tree_black_poplar_a.fasset
tools/capped 12 -- python3 tools/preview_lods.py baked/tree_black_poplar_a.fasset --out out/t2/hero-lods.png
tools/capped 12 -- python3 tools/test_usd_extract.py
tools/capped 12 -- cargo test -p forest-asset -p forest-bake
```

The baker owns a two-thread Rayon pool, so at most two assets (and thus two hero
trees) are extracted/baked concurrently, regardless of environment thread count.
Intermediate geometry is mapped rather than read wholesale. Outputs are written
to `.fasset.tmp`, synced and atomically renamed; interrupted/incompatible assets
are rebuilt. SHA-256 covers the USDZ, manifest entry, extractor, baker and format
sources. Inputs matching a valid asset's header hash skip extraction/baking.

The preview needs NumPy, Pillow (BC7 decoder), and `cc`. It compiles the small
CPU rasterizer beside the PNG, then draws every instance with per-pixel UVs,
depth and the baked BC7 alpha cutoff. No expanded tree mesh is allocated and no
geometry is sampled out. The PNG compares LOD0, an intermediate LOD, and the
lowest level; JSON records expanded triangle and coverage counts. This is an
unlit validation image, not a render-path performance benchmark.

Prototype reuse is essential: catalog/source triangle counts describe stored
geometry, while expanded hero trees can exceed 100 million triangles. Do not
expand a complete hero into CPU arrays during runtime loading. The ~1,800-face
goal covers stored meshes/prototypes, not all transformed copies; instance
reuse is retained near the camera; v2's whole-tree geometry now removes that
instance-count floor for distant trees, before the planned voxel transition.

## v2: whole-tree and coverage-corrected geometry

The 312-byte `AssetHeader`, original tables, texture indices and mip layout do
not change. After the last BCn payload are three aligned sections and a fixed
64-byte `GeometryFooter` at EOF: `GeometryVertex[]`, `u32[]`, `GeometryLod[]`,
then the footer. Every range, multiplication, reference, material id and trailer
is validated without allocating from disk counts. `geometry_footer()` is `None`
for v1, whose original APIs continue to work.

`GeometryVertex` is the original 20-byte `PackedVertex` plus a `u32 material_id`
(24-byte stride). A triangle's three material ids must match; pass the material
id flat to shading and index the existing material/texture tables. Thus a whole
tree LOD needs one indexed draw even when bark and leaves use different materials.

`GeometryLod` is 88 bytes, in this order:

| Fields | Encoding |
| --- | --- |
| source_lod, level, first_vertex, vertex_count, first_index, index_count | 6 × u32 |
| geometric_error, coverage_scale | 2 × f32 |
| position_min, position_scale | 2 × f32[3] |
| uv_min, uv_scale | 2 × f32[2] |
| bounding_sphere | f32[4] |

Positions/UVs decode with this record's ranges, independently of the v1 mesh
quantizer. Indices are absolute within `geometry_vertices()`, not the old vertex
table: use `draw_indexed(first_index..first_index+index_count, base_vertex=0)`
against `geometry_indices()`. Bounds remain inside the original asset AABB.
`coverage_scale` records the largest axis expansion for diagnostics; positions
are already compensated. **Do not multiply them by this value again.**

The footer stores magic `FLOD2\0\0\0`, geometry LOD count, whole-tree LOD count,
vertex count, index count, followed by u64 LOD/vertex/index offsets, f32
`switch_error`, u32 reserved and u64 reserved. The first `whole_lod_count`
records have `source_lod = NO_SOURCE_LOD` and form the whole-tree chain in asset
space. Remaining records identify the global original LOD-table index they
replace; `corrected_lod(source_lod)` finds these ordinary mesh overrides.

```text
allowed_error = pixel_budget * max(distance_to_transformed_sphere - radius, near)
                / focal_length_pixels / conservative_tree_scale
match asset.select_tree_geometry(allowed_error)? {
    PrototypeHierarchy => submit_original_body_and_prototypes_with_their_LODs(),
    WholeTree(lod) => submit_v2_geometry(lod, tree_transform),
                     // no prototype or PointInstancer reads, no extra body draw
}
```

`whole_tree_lods()` returns only the four whole-tree records. Selection picks
the coarsest error within the budget once the first level's `switch_error` is
met. The helper is a CPU reference for the compute shader decision; upload these
small records once and perform per-tree selection on GPU. Error values include
source simplification, a conservative nearest-retained-surface distance bound,
coverage displacement and quantization. They are in metres; whole-tree errors
are monotonic. Near prototype LODs and CLOD DAGs are preserved independently.

For an ordinary mesh, select with the **effective** error: use the corrected
record's `geometric_error` if `corrected_lod(id)` exists, otherwise the original
`LodRecord` error. Submit the corrected v2 vertex/index range in place of that
mesh's original LOD. Its `source_lod` is a table index, not a per-mesh level.
Do not draw both versions. Original mesh/LOD APIs intentionally still return
the original geometry, so upgrading the reader alone cannot fix sparse foliage.

The baker streams low prototype LOD copies to material scratch files and mmaps
them, with a checked four-million-face seed bound. Leaf clusters retain original
textured triangle representatives; bark uses meshopt sloppy simplification.
Every whole-tree level retains the complete low-LOD static trunk; its triangles
are reserved before distributing the remaining budget. Thin twig groups that
sloppy simplification erases use distributed source facets instead.
`compensate_lods.py` expands retained leaves, reconstructs normals/tangents and
wind weights, and requantizes independent geometry. Generic `UnrealMaterial`
exports are classified by geometric connectivity when names supply no role:
many disconnected small components identify opaque geometric leaves too.

Every bake compares complete original LOD0 against each whole-tree level (<10%)
or ordinary discrete level (<15%) in three directions at 640², with actual baked
BC7 mip0 alpha. It rechecks the final quantized data and refuses publication on
failure. `<asset>.coverage.json` contains counts, signed differences, mask IoU
and expansion factors. No LOD0 instances are sampled out or expanded into one
RAM array. Fixed-view coverage is an acceptance measurement, not a proof for all
angles/resolutions; source detail distribution and fine leaf holes still change.

## M5/M6 optional representation sidecars

`representation::{MappedVoxelVolume, VoxelView}` reads a per-tree `.fvox`; the
version-1 header validates the source asset hash and generator revision, asset
bounds, up to 96 cells per axis and an x-fastest dense RGBA8 payload. RGB stores
sampled material base-color factors and A stores approximate optical density.
This first bake does not decode
BC7 base-color texels or their cutout alpha. Use the whole-tree LOD0 when present;
the bounded authored-LOD fallback expands prototype transforms only during bake.

`representation::{MappedForestProxy, ProxyView}` reads `forest.fproxy`, a sparse
table of 16³-voxel chunks. Each cell uses `R=forest_character`, `G=moisture`,
`B=tree density`, and `A=canopy occupancy`; no per-tree transforms are stored.
The initial baker uses 16 m cells and a 3–26 m canopy profile. Both sidecars are
optional, independently versioned, hash-checked, and safely ignored when missing
or stale. See [ADR 0004](../../docs/adr/0004-voxel-and-landscape-proxy-sidecars.md)
for the on-disk layouts and known approximations.

## T7 forest floor: `ground.fground` v1

Source assets are `assets/ground/{leaves,mud,moss,path}.usda`, with explicit
`UsdPreviewSurface` / `UsdUVTexture` connections. The pxr-only extractor follows
those connections; runtime never reads source PNG or USD. Bake with:

```sh
tools/capped -- cargo run --release -p forest-bake -- ground --source assets/ground --out baked/ground.fground
tools/capped -- target/release/forest-bake inspect baked/ground.fground
```

`forest_asset::ground::{MappedGround, GroundView}` is independent of the
vegetation format. `MappedGround::open(path)?.view()?` validates the complete
layout before exposing `view.mip(layer, channel, level)?`, whose `GroundMip`
contains `width`, `height`, and a borrowed `bytes` slice for direct GPU upload.
`GroundView::parse(&bytes)` supports owned IO fixtures. Invalid indices return
`AssetError`. No allocation depends on untrusted header counts.

Fixed layers: **0 leaves, 1 mud, 2 moss, 3 path** (`GROUND_LAYER_NAMES`). Each
layer covers 2×2 metres and has three equal-resolution texture chains:

| Channel | BC encoding / GPU view | Contents |
| --- | --- | --- |
| `GROUND_BASE_COLOR` = 0 | BC7 RGBA / sRGB | RGB albedo, opaque A |
| `GROUND_NORMAL` = 1 | BC5 RG / linear | OpenGL tangent XY; reconstruct positive Z |
| `GROUND_ARHM` = 2 | BC7 RGBA / linear | R AO=1, G roughness, B height, A metallic=0 |

Build three four-layer GPU texture arrays; upload all subresources. Rows run
top-to-bottom, UV v increases down the image, and normal +Y means increasing v.
Height is [0,1], white high, with `height_scale_m=0.04`; it is **approximate
luminance-derived relief**, not measured geometry. Normal comes from wrapped
central differences of this height at the 2 m tile scale. Roughness is a
material-specific high baseline with small height-driven variation. AO is neutral
so the renderer can supply contact/terrain occlusion. No baked directional light.
Albedo mips filter in linear light; normal mips renormalize averaged vectors;
ARHM mips filter as linear data. Base images are 2048²; imagegen originals may be
smaller and are resampled explicitly, without claiming native 2K generation.

All fields are little-endian. The **80-byte `GroundHeader`** is:

| Offset | Field |
| --- | --- |
| 0 | magic `[u8;8]` = `FGROUND1` |
| 8 | version u32 = 1 |
| 12 | resolution u32 (writer: 2048; reader: power of two ≤4096) |
| 16 | mip_count u32 = log2(resolution)+1 (writer: 12) |
| 20 | layer_count u32 = 4 |
| 24 | tile_size_m f32 = 2 |
| 28 | height_scale_m f32 = 0.04 |
| 32 | file_bytes u64 |
| 40 | input_hash `[u8;32]` (SHA-256 USDs, PNGs, extractor and writer contract) |
| 72 | reserved `[u32;2]` = zero |

Payload starts at 80, ordered **layer → channel → mip**, each coarse mip following
the preceding fine one. Each mip occupies `ceil(width/4)*ceil(height/4)*16`
bytes, including 2² and 1² as full blocks. All starts are 16-byte aligned. A full
2048² four-layer bake is 67,109,264 bytes. There are no offset tables to allocate
or deserialize. Reader checks magic, version, finite positive scales, fixed
layer count, resolution bound, full mip count, reserved fields and exact file
length; truncated files, appended bytes and hostile counts fail.

Generated ground-card sources and suggested density/grouping live separately in
`assets/ground-cards.toml`; merge entries into the main vegetation selection only
after the other A-track asset audit. Flat cards are intentional close ground
geometry, not distant tree impostors. Scale them at authored metres.
