// ---- 剔除 + LOD + indirect 命令。每個 pass：clear → classify → build（prefix + 命令）→ compact。----

struct DrawArgs {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

@group(0) @binding(0) var<uniform> view: CullView;
@group(0) @binding(1) var<storage, read> instances: array<VegInstance>;
@group(0) @binding(2) var<storage, read> assets: array<VegAsset>;
@group(0) @binding(3) var<storage, read> buckets: array<Bucket>;
// 每 pass：bucket_count 個計數 + bucket_count 個 offset。
@group(0) @binding(4) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> offsets: array<u32>;
// 每個實例本 pass 的 (bucket, slot)。
@group(0) @binding(6) var<storage, read_write> picks: array<vec4<u32>>;
// 每 pass 的可見清單（長度 instance_count）。
@group(0) @binding(7) var<storage, read_write> visible: array<u32>;
// 每 pass 2 * bucket_count 個命令：[不透明..., alpha-test...]。
@group(0) @binding(8) var<storage, read_write> commands: array<DrawArgs>;
// 每 pass 2 個命令數（4 bytes 對齊，給 multi_draw_indirect_count）。
@group(0) @binding(9) var<storage, read_write> command_counts: array<atomic<u32>>;
// 上一幀可見位元（每實例一個 u32）。
@group(0) @binding(10) var<storage, read_write> vis_bits: array<u32>;
@group(0) @binding(11) var hiz: texture_2d<f32>;
@group(0) @binding(12) var<storage,read> parts:array<PartDraw>;
@group(0) @binding(13) var<storage,read_write> draw_info:array<DrawInfo>;
@group(0) @binding(14) var<storage,read> active_blocks:array<u32>;

fn sphere_in_frustum(c: vec3<f32>, r: f32) -> bool {
    for (var i = 0u; i < 6u; i++) {
        let p = view.planes[i];
        if dot(p.xyz, c) + p.w < -r {
            return false;
        }
    }
    return true;
}

// 以 Hi-Z（reverse-Z：存的是區域內最遠＝最小深度）測試包圍球是否可能可見。
fn hiz_visible(c: vec3<f32>, r: f32) -> bool {
    var uv_min = vec2<f32>(1e9);
    var uv_max = vec2<f32>(-1e9);
    var z_max = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let o = vec3<f32>(select(-r, r, (k & 1u) != 0u), select(-r, r, (k & 2u) != 0u), select(-r, r, (k & 4u) != 0u));
        let clip = view.view_proj * vec4<f32>(c + o, 1.0);
        if clip.w <= 1e-3 {
            return true; // 跨過近平面
        }
        let ndc = clip.xyz / clip.w;
        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        uv_min = min(uv_min, uv);
        uv_max = max(uv_max, uv);
        z_max = max(z_max, ndc.z);
    }
    uv_min = clamp(uv_min, vec2<f32>(0.0), vec2<f32>(1.0));
    uv_max = clamp(uv_max, vec2<f32>(0.0), vec2<f32>(1.0));
    if any(uv_max <= uv_min) {
        return false;
    }
    let size = (uv_max - uv_min) * view.hiz_size;
    let level = min(u32(max(ceil(log2(max(size.x, size.y))), 0.0)), view.hiz_mips - 1u);
    let dims = vec2<i32>(textureDimensions(hiz, level));
    let lo = clamp(vec2<i32>(uv_min * vec2<f32>(dims)), vec2<i32>(0), dims - 1);
    let hi = clamp(vec2<i32>(uv_max * vec2<f32>(dims)), vec2<i32>(0), dims - 1);
    // level 讓矩形最多跨 2×2 texel；保守起見取 lo..hi（最多 3×3）。
    var occluder = 1.0;
    for (var y = lo.y; y <= hi.y; y++) {
        for (var x = lo.x; x <= hi.x; x++) {
            occluder = min(occluder, textureLoad(hiz, vec2<i32>(x, y), i32(level)).r);
        }
    }
    return z_max >= occluder;
}

@compute @workgroup_size(64)
fn clear(@builtin(global_invocation_id) id: vec3<u32>) {
    let base = view.pass_index * view.bucket_count;
    if id.x < view.bucket_count {
        atomicStore(&counts[base + id.x], 0u);
    }
    if id.x < DRAW_KINDS {
        atomicStore(&command_counts[view.pass_index * DRAW_KINDS + id.x], 0u);
    }
}

fn work_slot(local:u32)->u32 {
    if view.work.w==0u { return local; }
    if view.region.w==0u {
        return active_blocks[view.work.z+(local>>6u)]+(local&63u);
    }
    if local>=view.work.y { return view.work.z+local-view.work.y; }
    let tile=local/view.work.w;
    let x=view.region.x+tile%view.region.z;
    let y=view.region.y+tile/view.region.z;
    return (y*view.region.w+x)*view.work.w+local%view.work.w;
}

// During classify/compact, the second bucket needs only 24 bits. Its high
// byte carries the root offset through every pass, including instances only
// drawn by an earlier shadow pass.
const SECOND_BUCKET_MASK: u32 = 0x00ffffffu;

@compute @workgroup_size(256)
fn classify(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(num_workgroups) nwg: vec3<u32>,
    @builtin(local_invocation_index) lid: u32,
) {
    let flat=(wg.y*nwg.x+wg.x)*256u+lid;
    if flat>=view.work.x { return; }
    let i=work_slot(flat);
    picks[i] = vec4<u32>(INVALID, 0u, 0u, 0u);
    var inst = instances[i];
    if inst.asset == INVALID {
        return;
    }
    let slot_state = vis_bits[i];
    let previous = (slot_state & INSTANCE_VISIBLE) != 0u;
    var relief = 0.0;
    if view.relief.x > 0.0 {
        relief = micro_root_offset(instance_pos(inst),slot_state & GROUND_BAND_MASK,view.camera.xyz,
            vec2<f32>(1.0,view.relief.y));
    }
    let packed_relief = pack4x8snorm(vec4<f32>(relief,0.0,0.0,0.0));
    let relief_bits = packed_relief << 24u;
    if relief_bits != 0u { picks[i].z = relief_bits; }
    inst.pz += unpack4x8snorm(packed_relief).x*view.relief.x;
    let a = assets[inst.asset];
    if inst.rank >= view.density[a.layer] {
        vis_bits[i] &= GROUND_BAND_MASK;
        return;
    }
    if (view.layer_mask & (1u << a.layer)) == 0u {
        return;
    }
    let pos = instance_pos(inst);
    let center = pos + terrain_orient(rotate_z(a.sphere.xyz, inst.yaw), inst, a) * inst.scale;
    let radius = a.sphere.w * inst.scale;
    let dist = max(distance(view.camera.xyz, center) - radius, 0.1);
    // Full terrain CSMs cover kilometres; individual leaf casters are near-field.
    if view.mode==0u && dist>view.fade.w { return; }
    // 第二層 cascade 的解析度看不出單棵樹：遠處的投影樹依 rank 稀疏到一半（樹冠互相重疊，影子仍連成片）。
    if view.mode==0u && a.layer==LAYER_TREE && inst.rank>=mix(1.0,0.4,smoothstep(0.3,0.7,dist/view.fade.w)) { return; }
    if view.mode==0u && a.layer==LAYER_UNDERSTORY && dist>view.shadow_understory_distance { return; }

    // Same projected-footprint coverage as the vertex/fragment path.
    if vegetation_coverage(a,inst,view.camera.xyz,view.camera.w,vec4<f32>(view.lod.zw,view.fade.xy),view.density.w,view.understory_voxel.xy)<0.5/63.0 { return; }
    if a.layer==LAYER_TREE && dist>view.fade.z { return; }
    let in_frustum = sphere_in_frustum(center, radius);
    if view.mode == 1u {
        // phase 1：上一幀可見者。
        if !(in_frustum && previous) {
            return;
        }
    } else if view.mode == 2u || view.mode == 3u {
        let was = in_frustum && previous;
        var now = in_frustum;
        if view.mode == 2u && now {
            now = hiz_visible(center, radius);
        }
        vis_bits[i] = (slot_state & GROUND_BAND_MASK) | select(0u, INSTANCE_VISIBLE, now);
        if !now || (view.mode == 2u && was) {
            return;
        }
    } else if !in_frustum {
        return;
    }

    // LOD：投影誤差不超過預算的最粗一級。
    let budget=layer_lod_budget(a,view.lod.x);
    var lod_state=view_lod(a,inst,view.camera.xyz,view.camera.w,dist,budget);
    let tree_volume=view.mode!=0u && tree_volume_fading(a,distance(view.camera.xyz,pos),view.geometry_fade.x,relief_bits==0u);
    if tree_volume { lod_state=settle_lod_fade(lod_state); }
    var lod=u32(lod_state.x);
    // Shadow casters have no cross-fade partner, so the main view's sequenced
    // fade distances buy them nothing: use the plain error threshold.
    if view.mode==0u && a.flags>0u {
        lod=selected_geometry_lod(a,inst.scale,view.camera.w,dist,budget);
    }
    lod = min(lod + u32(view.lod.y), a.lod_count - 1u);
    // Shadow maps use the whole-tree silhouette, never internal twig copies.
    if view.mode==0u && a.flags>0u { lod=max(lod,a.flags); }
    var b = a.bucket_base + lod;
    var second=INVALID;
    // T58: an understorey volume follows the same micro-relief root as its
    // mesh (`grounded_pos` in veg_voxel). Excluding rooted plants left the
    // mesh dithering out within MICRO_REACH with no volume taking over: the
    // plant vanished between its mesh fade and 27 m, then reappeared.
    // Tree volumes are far beyond the relief reach and keep their original root.
    if view.mode != 0u && a.voxel_bucket != INVALID && a.layer != LAYER_TREE {
        // T53: an understorey plant's volume takes over as its mesh fades.
        let mesh=understory_mesh_share(a,inst,view.camera.xyz,view.camera.w,vec4<f32>(view.lod.zw,view.fade.xy),view.density.w);
        let volume=a.voxel_bucket+min(u32(max(dist-view.voxel_origin,0.0)/view.voxel_step),3u);
        if mesh<0.5/255.0 { b=volume; }
        else if mesh<1.0 { second=volume; }
    } else if view.mode != 0u && a.voxel_bucket != INVALID && relief_bits == 0u {
        let volume=a.voxel_bucket+min(u32(max(dist-view.voxel_origin,0.0)/view.voxel_step),3u);
        if dist>=view.geometry_fade.y {
            b=volume;
            if distance(view.camera.xyz,instance_pos(inst))<900.0
                && decode_oct(inst.terrain_normal).z<0.65 {
                second=a.voxel_bucket+4u;
            }
        }
        // The volume's share is per instance, smoothstep(geometry_fade) of the
        // root distance: before that it is invisible and the second bucket
        // belongs to the whole-level cross-fade.
        else if tree_volume { second=volume; }
    }
    if view.mode!=0u && second==INVALID && b<a.bucket_base+a.lod_count && lod>0u && lod_state.y<1.0 {
        second=a.bucket_base+u32(lod_state.z);
    }
    let slot=atomicAdd(&counts[view.pass_index*view.bucket_count+b],1u);
    var pick=vec4<u32>(b,slot,relief_bits,0u);
    if second!=INVALID {
        pick.z=(second+1u) | relief_bits;pick.w=atomicAdd(&counts[view.pass_index*view.bucket_count+second],1u);
    }
    picks[i]=pick;

}

// 單一 workgroup：bucket 前綴和 + 產生命令。
var<workgroup> wg_counts: array<u32, 1024>;

@compute @workgroup_size(256)
fn build(@builtin(local_invocation_index) lid: u32) {
    let base = view.pass_index * view.bucket_count;
    for (var b = lid; b < view.bucket_count; b += 256u) {
        wg_counts[b] = atomicLoad(&counts[base + b]);
    }
    workgroupBarrier();
    if lid == 0u {
        var acc = view.pass_index * view.instance_count * 2u;
        for (var b = 0u; b < view.bucket_count; b++) {
            offsets[base + b] = acc;
            acc += wg_counts[b];
        }
    }
    workgroupBarrier();
    storageBarrier();
    for (var b = lid; b < view.bucket_count; b += 256u) {
        let n = wg_counts[b];
        if n == 0u {
            continue;
        }
        let bk = buckets[b];
        let first = offsets[base + b];
        let cmd_base = view.pass_index * DRAW_KINDS * view.command_capacity;
        if bk.part_count>0u {
            for (var part=0u;part<bk.part_count;part++) {
                let p=parts[bk.first_part+part];
                let k=atomicAdd(&command_counts[view.pass_index*DRAW_KINDS+p.masked],1u);
                let dst=cmd_base+p.masked*view.command_capacity+k;
                commands[dst]=DrawArgs(p.index_count,n*p.inner_count,p.first_index,0,0u);
                draw_info[dst]=DrawInfo(first,p.inner_first,p.inner_count,b);
            }
            continue;
        }
        if bk.draw_kind >= 2u {
            let k=atomicAdd(&command_counts[view.pass_index*DRAW_KINDS+bk.draw_kind],1u);
            let dst=cmd_base+bk.draw_kind*view.command_capacity+k;
            commands[dst]=DrawArgs(bk.opaque_count,n,bk.opaque_first,0,0u);
            draw_info[dst]=DrawInfo(first,0u,1u,b);
            continue;
        }
        if bk.opaque_count > 0u {
            let k = atomicAdd(&command_counts[view.pass_index * DRAW_KINDS], 1u);
            commands[cmd_base + k] = DrawArgs(bk.opaque_count, n, bk.opaque_first, 0, 0u);
            draw_info[cmd_base+k]=DrawInfo(first,0u,1u,b);
        }
        if bk.masked_count > 0u {
            let k = atomicAdd(&command_counts[view.pass_index * DRAW_KINDS + 1u], 1u);
            commands[cmd_base + view.command_capacity + k] = DrawArgs(bk.masked_count, n, bk.masked_first, 0, 0u);
            draw_info[cmd_base+view.command_capacity+k]=DrawInfo(first,0u,1u,b);
        }
    }
}

@compute @workgroup_size(256)
fn compact(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(num_workgroups) nwg: vec3<u32>,
    @builtin(local_invocation_index) lid: u32,
) {
    let flat=(wg.y*nwg.x+wg.x)*256u+lid;
    if flat>=view.work.x { return; }
    let i=work_slot(flat);
    let p=picks[i];
    if p.x!=INVALID { visible[offsets[view.pass_index*view.bucket_count+p.x]+p.y]=i; }
    let second=p.z & SECOND_BUCKET_MASK;
    if second!=0u { visible[offsets[view.pass_index*view.bucket_count+second-1u]+p.w]=i; }
    let offset=unpack4x8snorm(p.z >> 24u).x*view.relief.x;
    if p.x!=INVALID {
        var inst=instances[i];let a=assets[inst.asset];
        inst.pz+=offset;
        let root_distance=distance(view.camera.xyz,instance_pos(inst));
        let center=instance_pos(inst)+terrain_orient(rotate_z(a.sphere.xyz,inst.yaw),inst,a)*inst.scale;
        let dist=max(distance(view.camera.xyz,center)-a.sphere.w*inst.scale,0.1);
        let budget=layer_lod_budget(a,view.lod.x);
        var state=view_lod(a,inst,view.camera.xyz,view.camera.w,dist,budget);
        if view.mode!=0u && tree_volume_fading(a,root_distance,view.geometry_fade.x,(p.z>>24u)==0u) { state=settle_lod_fade(state); }
        let lod=u32(state.x);let coarse=state.y;
        // Picks have been compacted. Reuse this scratch buffer as per-instance
        // draw metadata, saving repeated vertex calculations and another buffer.
        let coverage=vegetation_coverage(a,inst,view.camera.xyz,view.camera.w,vec4<f32>(view.lod.zw,view.fade.xy),view.density.w,view.understory_voxel.xy);
        var geometry=smoothstep(view.geometry_fade.x,view.geometry_fade.y,root_distance);
        if a.layer!=LAYER_TREE && a.voxel_bucket!=INVALID {
            geometry=1.0-understory_mesh_share(a,inst,view.camera.xyz,view.camera.w,vec4<f32>(view.lod.zw,view.fade.xy),view.density.w);
        }
        let packed=u32(round(coverage*63.0)) | (u32(round(geometry*255.0))<<6u) | (u32(round(coarse*255.0))<<22u) | (select(0u,1u,a.voxel_bucket!=INVALID)<<30u);
        picks[i]=vec4<u32>(packed,lod,bitcast<u32>(offset),0u);
    } else if offset != 0.0 {
        // A previous shadow pass may still read this slot after main culling.
        picks[i].z=bitcast<u32>(offset);
    }
}
