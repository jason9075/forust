# T12 active asset repair

The 68-entry `assets/forest.toml` selects 66 self-contained USDZ packages here (64 living plants and two deadwood assets), plus the unchanged litter and moss-rock sources. All geometry is Z-up metres, with PointInstancer prototypes. `baked/` and scene captures remain outside git.

T11 replaced the original Fern sources with shallow procedural fronds and replaced money plants and the herb slot with tall compound branchlets. The latter were the most obvious horizontal "tabletops" in the integrated view. T12 restores a rising/drooping rachis and bilateral pinnae, with six fern forms and three independently seeded whole-plant variants per form. Each trio shares the previous total selection weight. Money plants are low creeping herbs, and the herb slot is a low feather fern.

Broadleaf blades have longitudinal camber and a transverse fold. Four bent patches survive authored whole-LOD metadata; close geometry retains attached petioles and twig tubes. Broadleaf bark uses three brown variants of the saved T8 wet/moss source, with mean linear luminance 0.085. A channel or dark crack may fall below 0.08: the albedo target is the mean, not a grey floor on every channel.

Native originals remain under `../foliage/source/`. The processed broadleaf albedo is calibrated in linear light, vein normal relief is resolved, and roughness is mapped. Transmission and a paler underside are packaged in USD. The existing baked material scalar now respects authored transmission; spatial transmission and underside sampling still need renderer wiring (STATUS T12). No runtime buffer or fasset layout changed.

`tools/audit_close_texels.py` checks the smallest singular value of the actual quantized LOD0 UV Jacobian, including prototype scaling and a conservative 1.25 runtime scale. Close broadleaf and fern surfaces must reach 3100 texel/m. Constant-UV twig tubes are excluded. `tools/validate_close_foliage.py` checks attachment gaps, expanded counts and decoded BC7 mip coverage. Reports below describe the final bake, not the previous T11 files.

`reproducibility.json` verifies all 66 packages against an independent generation directory. Source/PBR derivation and exact native atlas measurements are documented in [../foliage/README.md](../foliage/README.md). The general baker defaults remain unchanged. These T12 packages use 36000/12000/4000/2000 whole-LOD targets to meet the existing 256 MiB runtime-library regression test; 4k minima for the necessary conifers/giant bamboo and the arrow-bamboo 8000/2500/768/512 override remain. Close source geometry and the original 10% per-view coverage threshold are retained. Asset previews assist diagnosis; acceptance uses the full forest scene in `out/t12/`, with pinned T11-C camera comparisons as well as the new route's presets.

## Expanded triangle counts

Near columns count every prototype transform. Repeated counts mean repeated geometry, not distinct detail. Full bounds, hashes, attachment and mip results are in `lod-budgets.json`.

| Asset | Unique source | Near LODs (expanded) | Whole LODs |
|---|---:|---|---|
| areca_palm_01 | 1188 | 5808 | 3088 / 3088 / 3088 / 2000 |
| areca_palm_02 | 1188 | 5808 | 3088 / 3088 / 3088 / 2000 |
| fern_01 | 196 | 1780 | 1780 / 1780 / 1780 / 1780 |
| fern_01_v2 | 196 | 1780 | 1780 / 1780 / 1780 / 1780 |
| fern_01_v3 | 196 | 1780 | 1780 / 1780 / 1780 / 1780 |
| fern_04 | 1084 | 10660 | 10660 / 10660 / 4000 / 2000 |
| fern_04_v2 | 1084 | 10660 | 10660 / 10660 / 4000 / 2000 |
| fern_04_v3 | 1084 | 10660 | 10660 / 10660 / 4000 / 2000 |
| fern_05 | 1004 | 10844 | 10844 / 10844 / 4000 / 2000 |
| fern_05_v2 | 1004 | 10844 | 10844 / 10844 / 4000 / 2000 |
| fern_05_v3 | 1004 | 10844 | 10844 / 10844 / 4000 / 2000 |
| fern_06 | 180 | 2420 | 2420 / 2420 / 2420 / 2000 |
| fern_06_v2 | 180 | 2420 | 2420 / 2420 / 2420 / 2000 |
| fern_06_v3 | 180 | 2420 | 2420 / 2420 / 2420 / 2000 |
| taro_05 | 520 | 648 | 576 / 576 / 576 / 458 |
| beech_fern_05 | 844 | 10732 | 10732 / 10732 / 4000 / 2000 |
| beech_fern_05_v2 | 844 | 10732 | 10732 / 10732 / 4000 / 2000 |
| beech_fern_05_v3 | 844 | 10732 | 10732 / 10732 / 4000 / 2000 |
| money_04 | 356 | 484 | 412 / 412 / 412 / 412 |
| money_05 | 356 | 484 | 412 / 412 / 412 / 412 |
| old_branch_01 | 18276 | 18276 / 9138 / 3654 / 1798 |  |
| generated_herb_card | 920 | 5440 | 5440 / 5440 / 4000 / 2000 |
| taiwan_bamboo_grove_a | 21584 | 206780 / 103390 / 41448 / 16586 | 36000 / 12000 / 4000 / 4000 |
| taiwan_bamboo_grove_c | 21584 | 206780 / 103389 / 41467 / 16570 | 36000 / 12000 / 3999 / 3999 |
| taiwan_competitive_01 | 92688 | 939368 / 469144 / 187020 / 76576 / 23132 / 15662 | 36000 / 12000 / 4000 / 2000 |
| taiwan_competitive_02 | 94836 | 950084 / 474430 / 189064 / 77364 / 23280 / 15776 | 36000 / 12000 / 3999 / 2000 |
| taiwan_competitive_03 | 94836 | 950084 / 474464 / 189190 / 77302 / 23290 / 15774 | 36000 / 12000 / 4000 / 1999 |
| taiwan_dominant_01 | 122416 | 1246280 / 622656 / 248510 / 101858 / 30668 / 15576 | 36000 / 12000 / 4000 / 2000 |
| taiwan_dominant_02 | 124564 | 1256996 / 628280 / 250816 / 102458 / 30840 / 15714 | 36000 / 12000 / 3999 / 1999 |
| taiwan_dominant_03 | 124744 | 1257176 / 628358 / 250772 / 102624 / 30852 / 15674 | 36000 / 12000 / 4000 / 2000 |
| taiwan_subcanopy_01 | 83952 | 848648 / 423902 / 170072 / 69258 / 20892 / 17462 | 36000 / 12000 / 4000 / 2000 |
| taiwan_subcanopy_02 | 86100 | 859364 / 429292 / 171750 / 70142 / 21070 / 17586 | 36000 / 12000 / 4000 / 2000 |
| taiwan_subcanopy_03 | 86100 | 859364 / 429350 / 172052 / 69996 / 21066 / 17580 | 36000 / 12000 / 3999 / 1999 |
| taiwan_suppressed_01 | 17520 | 93160 / 46398 / 18368 / 9544 | 36000 / 12000 / 4000 / 2000 |
| taiwan_suppressed_02 | 17520 | 93160 / 46578 / 18494 / 9530 | 36000 / 12000 / 4000 / 2000 |
| taiwan_suppressed_03 | 17520 | 93160 / 46568 / 18462 / 9352 | 36000 / 12000 / 3999 / 2000 |
| taiwan_shade_tree_01 | 38536 | 294248 / 146538 / 58432 / 24026 / 13310 | 36000 / 12000 / 4000 / 2000 |
| taiwan_shade_tree_02 | 38536 | 294248 / 146094 / 58566 / 24026 / 12712 | 36000 / 12000 / 4000 / 2000 |
| taiwan_shade_tree_03 | 38536 | 294248 / 146588 / 58330 / 23498 / 12906 | 36000 / 12000 / 4000 / 2000 |
| taiwan_sapling_01 | 12584 | 63336 / 31660 / 3258 / 2556 | 2556 / 2556 / 1594 / 1110 |
| taiwan_sapling_02 | 12584 | 63336 / 31668 / 3258 / 2394 | 2394 / 2394 / 1598 / 1099 |
| taiwan_sapling_03 | 12584 | 63336 / 31668 / 3258 / 2570 | 2570 / 2570 / 1606 / 1132 |
| taiwan_tree_fern_01 | 6288 | 43008 / 21409 / 11701 | 29216 / 12000 / 3999 / 2000 |
| taiwan_tree_fern_02 | 6972 | 43692 / 21731 / 10728 | 29235 / 11999 / 4000 / 1999 |
| fallen_log_01 | 6002 | 6002 / 2999 / 1797 |  |
| taro_02 | 520 | 648 | 576 / 576 / 576 / 455 |
| elderberry_03 | 844 | 4504 | 2392 / 2392 / 2392 / 2000 |
| floor_seedling | 628 | 2824 | 1504 / 1504 / 1504 / 1504 |
| floor_feather_fern | 1244 | 13484 | 13484 / 12000 / 4000 / 2000 |
| floor_feather_fern_v2 | 1244 | 13484 | 13484 / 12000 / 4000 / 2000 |
| floor_feather_fern_v3 | 1244 | 13484 | 13484 / 12000 / 4000 / 2000 |
| taiwan_hemlock_01 | 42608 | 1067588 / 533434 / 211810 / 84132 / 42168 | 36000 / 12000 / 3999 / 3999 |
| taiwan_spruce_01 | 73632 | 1000272 / 499391 / 197810 / 78772 / 24291 / 24247 | 35999 / 11999 / 4000 / 1999 |
| taiwan_fir_01 | 81336 | 1110936 / 554062 / 219457 / 87546 / 26977 / 22051 | 36000 / 12000 / 3999 / 3999 |
| taiwan_red_cypress_01 | 34104 | 906444 / 453222 / 181255 / 72973 / 46803 | 35999 / 11999 / 3999 / 2000 |
| taiwan_hinoki_01 | 33904 | 624844 / 312417 / 124920 / 50432 / 32715 | 35999 / 11999 / 3999 / 2000 |
| taiwan_taiwania_01 | 89752 | 683752 / 341387 / 136288 / 52985 / 18442 / 12598 | 36000 / 12000 / 4000 / 1999 |
| taiwan_pine_two_01 | 33346 | 832846 / 416064 / 166326 / 67010 / 44698 | 36000 / 12000 / 3999 / 3999 |
| taiwan_pine_five_01 | 48784 | 1237784 / 618320 / 247420 / 99602 / 45290 | 36000 / 12000 / 4000 / 1999 |
| taiwan_juniper_01 | 6904 | 326344 / 163171 / 84562 | 35999 / 11999 / 4000 / 2000 |
| taiwan_rhododendron_01 | 4020 | 76040 / 38020 / 33652 | 35042 / 12000 / 4000 / 2000 |
| taiwan_banyan_01 | 42016 | 761084 / 380542 / 152805 / 62302 / 31268 | 36000 / 12000 / 3999 / 1999 |
| taiwan_trema_01 | 25768 | 438860 / 219429 / 88111 / 35922 / 30580 | 36000 / 12000 / 3999 / 2000 |
| taiwan_arrow_bamboo_01 | 9332 | 63744 / 31530 / 12335 / 11439 | 7999 / 2500 / 768 / 512 |
| lowland_shell_ginger | 116 | 740 | 420 / 420 / 420 / 420 |
| lowland_climbing_vine | 486 | 870 | 670 / 670 / 670 / 596 |

## T54 sapling LODs

The three sapling rows include the baked prototype overrides. Each of the 210 shoots carries front and side projections of its own leaves. The final whole-tree budget reserves 840 triangles for these projections. The baker checks coverage against the fine mesh from three oblique and three horizontal directions, with a 5% tolerance. The finest camera level combines detailed leaves with coarse wood.

To reproduce the source packages, run `tools/gen_t11_assets.py --only taiwan_sapling_0X` for each variant, then `tools/spray_cards.py --samples 12 taiwan_sapling_01 taiwan_sapling_02 taiwan_sapling_03` under the repository build lock and memory cap. The manifest enables `voxel_from_leaves` for these three entries. The baker samples the fine leaves and texture colour and fits the volume's optical density to the last whole-tree mesh viewed along each axis.
