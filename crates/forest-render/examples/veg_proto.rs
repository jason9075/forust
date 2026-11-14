//! 印出單一 .fasset 的 mesh / 材質 / prototype 結構（除錯用）。
use forest_asset::MappedAsset;
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let m = MappedAsset::open(&path).unwrap();
    let a = m.view().unwrap();
    let lods = a.lods().unwrap();
    for (i, me) in a.meshes().unwrap().iter().enumerate() {
        let l: Vec<u32> = (0..me.lod_count)
            .map(|k| lods[(me.first_lod + k) as usize].triangle_count)
            .collect();
        println!(
            "mesh{i} proto {} mat {} verts {} tris {} lods {:?}",
            me.prototype_id,
            me.material_id,
            me.vertex_count,
            me.index_count / 3,
            l
        );
    }
    for (i, mat) in a.materials().unwrap().iter().enumerate() {
        println!(
            "mat{i} {:?} flags {:#x} cutoff {} base {} nrm {} orm {}",
            a.string(mat.name).unwrap(),
            mat.flags,
            mat.alpha_cutoff,
            mat.base_color_texture,
            mat.normal_texture,
            mat.orm_texture
        );
    }
    for (i, p) in a.prototypes().unwrap().iter().enumerate() {
        println!(
            "proto{i} {:?} meshes {}..+{} instances {}",
            a.string(p.name).unwrap(),
            p.first_mesh,
            p.mesh_count,
            p.instance_count
        );
    }
}
