//! WGSL 原始碼組裝。新 pass 的 shader 前面接上 [`FRAME_PRELUDE`] 即可使用共用 group(0)。

/// 共用型別與數學（無 binding）。
pub const COMMON_TYPES: &str = include_str!("shaders/common_types.wgsl");
/// 大氣常數與參數化（無 binding）。
pub const ATMOSPHERE_COMMON: &str = include_str!("shaders/atmosphere_common.wgsl");
/// 共用型別 + `@group(0)` frame bindings + 陰影 / 環境光函式。
pub const FRAME_PRELUDE: &str = concat!(
    include_str!("shaders/common_types.wgsl"),
    include_str!("shaders/atmosphere_common.wgsl"),
    include_str!("shaders/frame_bindings.wgsl"),
    include_str!("shaders/clouds.wgsl"),
    include_str!("shaders/canopy_common.wgsl"),
);

pub fn atmosphere_luts() -> String {
    [
        COMMON_TYPES,
        ATMOSPHERE_COMMON,
        include_str!("shaders/atmosphere_luts.wgsl"),
    ]
    .concat()
}

pub fn sky() -> String {
    [FRAME_PRELUDE, include_str!("shaders/sky.wgsl")].concat()
}

pub fn terrain() -> String {
    [
        FRAME_PRELUDE,
        &format!(
            "const PROXY_GRID_N:u32={}u;\nconst SHADOW_GRID_N:u32={}u;\nconst FAR_CROWN_START:f32={:?};\n",
            crate::terrain::PROXY_GRID_N,
            crate::terrain::SHADOW_GRID_N,
            crate::terrain::FAR_CROWN_START
        ),
        include_str!("shaders/terrain.wgsl"),
        include_str!("shaders/proxy.wgsl"),
    ]
    .concat()
}

/// 植被共用型別（無 binding）。
pub const VEG_COMMON: &str = include_str!("shaders/veg_common.wgsl");

pub fn veg_scatter() -> String {
    [
        COMMON_TYPES,
        VEG_COMMON,
        include_str!("shaders/veg_scatter.wgsl"),
    ]
    .concat()
}

pub fn veg_cull() -> String {
    [
        COMMON_TYPES,
        VEG_COMMON,
        include_str!("shaders/veg_cull.wgsl"),
    ]
    .concat()
}

pub fn veg_hiz() -> String {
    include_str!("shaders/veg_hiz.wgsl").to_owned()
}

/// `texture_count` 為 binding array 長度（至少 1）。
pub fn veg_draw(texture_count: u32) -> String {
    veg_draw_with_voxels(texture_count, 1)
}

pub fn veg_draw_with_voxels(texture_count: u32, voxel_count: u32) -> String {
    [
        "enable wgpu_binding_array;\nenable draw_index;\n",
        &format!(
            "const FLOOR_DETAIL_DEBUG:bool={};\n",
            std::env::var_os("FOREST_DETAIL_DEBUG").is_some()
        ),
        FRAME_PRELUDE,
        VEG_COMMON,
        include_str!("shaders/veg_draw.wgsl"),
        include_str!("shaders/veg_voxel.wgsl"),
    ]
    .concat()
    .replace("TEXTURE_COUNT", &texture_count.max(1).to_string())
    .replace("VOXEL_COUNT", &voxel_count.max(1).to_string())
}

pub fn water() -> String {
    [FRAME_PRELUDE, include_str!("shaders/water.wgsl")].concat()
}

pub fn air() -> String {
    [FRAME_PRELUDE, include_str!("shaders/air.wgsl")].concat()
}

pub fn gi() -> String {
    [FRAME_PRELUDE, include_str!("shaders/gi.wgsl")].concat()
}

pub fn exposure() -> String {
    include_str!("shaders/exposure.wgsl").to_owned()
}

pub fn voxel_resolve() -> String {
    [
        COMMON_TYPES,
        include_str!("shaders/canopy_common.wgsl"),
        include_str!("shaders/voxel_resolve.wgsl"),
    ]
    .concat()
}

pub fn taa() -> String {
    include_str!("shaders/taa.wgsl").to_owned()
}

pub fn tonemap() -> String {
    include_str!("shaders/tonemap.wgsl").to_owned()
}

/// 以 `prelude + body` 建立 shader module。
pub fn module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// 測試用：以 naga 計算 WGSL struct 的大小與各欄位 (名稱, offset)。
#[cfg(test)]
pub(crate) fn wgsl_struct_layout(src: &str, name: &str) -> (u32, Vec<(String, u32)>) {
    use wgpu::naga;
    let module = naga::front::wgsl::parse_str(src).expect("WGSL 解析失敗");
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).unwrap();
    for (h, ty) in module.types.iter() {
        if ty.name.as_deref() == Some(name)
            && let naga::TypeInner::Struct { members, span } = &ty.inner
        {
            let m = members
                .iter()
                .map(|m| (m.name.clone().unwrap_or_default(), m.offset))
                .collect();
            assert_eq!(layouter[h].size, *span);
            return (*span, m);
        }
    }
    panic!("找不到 WGSL struct {name}");
}

#[cfg(test)]
mod tests {
    use wgpu::naga;

    fn validate(name: &str, src: &str) {
        let module = naga::front::wgsl::parse_str(src)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
    }

    #[test]
    fn shaders_validate() {
        validate("atmosphere_luts", &super::atmosphere_luts());
        validate("sky", &super::sky());
        validate("water", &super::water());
        validate("terrain", &super::terrain());
        validate("tonemap", &super::tonemap());
        validate("exposure", &super::exposure());
        validate("taa", &super::taa());
        validate("voxel_resolve", &super::voxel_resolve());
        validate("gi", &super::gi());
        validate("veg_scatter", &super::veg_scatter());
        validate("veg_cull", &super::veg_cull());
        validate("veg_hiz", &super::veg_hiz());
        validate("veg_draw", &super::veg_draw(58));
    }

    /// The terrain main pass tests `Equal` against the depth prepass; every
    /// pipeline built from `vs_main` must therefore emit an invariant position.
    #[test]
    fn terrain_prepass_position_is_invariant() {
        let src = super::terrain();
        let module = naga::front::wgsl::parse_str(&src).unwrap();
        let entry = module
            .entry_points
            .iter()
            .find(|e| e.name == "vs_main")
            .expect("terrain vs_main");
        let result = entry.function.result.as_ref().expect("vs_main result");
        let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            panic!("vs_main must return a struct");
        };
        assert!(
            members.iter().any(|m| matches!(
                m.binding,
                Some(naga::Binding::BuiltIn(naga::BuiltIn::Position {
                    invariant: true
                }))
            )),
            "terrain vs_main position lost @invariant: Equal depth can drop pixels"
        );
    }
    #[test]
    fn proxy_exports_hit_depth_instead_of_the_envelope_depth() {
        let module = naga::front::wgsl::parse_str(&super::terrain()).unwrap();
        let entry = module
            .entry_points
            .iter()
            .find(|e| e.name == "fs_proxy")
            .unwrap();
        let result = entry.function.result.as_ref().unwrap();
        let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            panic!("proxy outputs");
        };
        assert!(
            members.iter().any(|m| matches!(
                m.binding,
                Some(naga::Binding::BuiltIn(naga::BuiltIn::FragDepth))
            )),
            "proxy writes envelope depth while shading a displaced hit"
        );
    }
}
