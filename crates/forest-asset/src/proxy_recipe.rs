//! Shared provenance for the v1 landscape sidecar. The binary layout is unchanged.
use sha2::{Digest, Sha256};

/// Hash the formal terrain/proxy recipe and its generation parameters.
///
/// Includes every terrain module (not just lib.rs), the producer and wire layout.
/// This intentionally invalidates a proxy when its generating code changes. The
/// macro proxy uses terrain masks, not individual species or asset transforms.
/// Both producer and consumer must use this function; never mirror its recipe.
pub fn proxy_recipe_hash(seed: u32, size: u32, meters_per_texel: f32, relief_m: f32) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"forest-landscape-proxy-water-recipe-v2");
    for source in [
        include_bytes!("../../forest-terrain/src/lib.rs").as_slice(),
        include_bytes!("../../forest-terrain/src/mountain.rs").as_slice(),
        include_bytes!("../../forest-terrain/src/trail.rs").as_slice(),
        include_bytes!("../../forest-terrain/src/water.rs").as_slice(),
        include_bytes!("../../forest-terrain/src/zones.rs").as_slice(),
        include_bytes!("../../forest-bake/src/proxy.rs").as_slice(),
        include_bytes!("representation.rs").as_slice(),
    ] {
        hash.update((source.len() as u64).to_le_bytes());
        hash.update(source);
    }
    hash.update(seed.to_le_bytes());
    hash.update(size.to_le_bytes());
    hash.update(meters_per_texel.to_le_bytes());
    hash.update(relief_m.to_le_bytes());
    hash.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recipe_is_deterministic_and_binds_every_parameter() {
        let base = proxy_recipe_hash(1, 4096, 2.0, 900.0);
        assert_eq!(base, proxy_recipe_hash(1, 4096, 2.0, 900.0));
        for changed in [
            proxy_recipe_hash(2, 4096, 2.0, 900.0),
            proxy_recipe_hash(1, 2048, 2.0, 900.0),
            proxy_recipe_hash(1, 4096, 4.0, 900.0),
            proxy_recipe_hash(1, 4096, 2.0, 450.0),
        ] {
            assert_ne!(base, changed);
        }
    }
}
