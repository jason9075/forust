// Runtime instance category, outside RGB and the existing detail/host bits.
const RIPARIAN_STONE: u32 = 1u << 29u;

fn near_stone_coverage(distance_m:f32)->f32 {
    return 1.0-smoothstep(18.0,30.0,distance_m);
}
fn near_stone_sorting(speed_mps:f32,cascade:f32)->f32 {
    return max(smoothstep(0.2,1.5,speed_mps),clamp(cascade,0.0,1.0));
}
fn near_stone_scale(random:f32,sorting:f32,boulder:bool,height:f32)->f32 {
    if boulder {
        // Both authored boulders have the same exposed-height/diameter ratio.
        return mix(0.35,0.65,random)*0.925/max(height,0.925);
    }
    return mix(mix(0.18,0.42,random),mix(0.40,0.80,random),sorting);
}
