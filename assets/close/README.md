# T11 active asset revision

The 56-entry `assets/forest.toml` selects 54 rebuilt packages here (52 living plants and two deadwood assets), plus the unchanged litter and moss-rock assets. All sources are Z-up metres; living foliage uses PointInstancer prototypes. Baked files and previews remain outside git.

Material sources, exact imagegen prompts, native texel measurements and PBR calibration are in [../foliage/README.md](../foliage/README.md). All 54 USDZ packages reproduce byte-for-byte in an independent output directory; hashes are in `reproducibility.json`.

Broad leaves use their actual opaque-unit UV bounds and botanical aspect ratios, not a second multiplication by atlas gutters. Petioles and twig tubes connect to scaffolds; curved primary branches provide the actual attachment path. A robust transported tube frame handles Y-aligned twigs. The validation samples up to 96 foliage roots per plant, accepting roots embedded inside wood and rejecting floating roots.

Mature cypress/hinoki have thick straight boles, irregular spreading terminal lobes and dry leaders. Hemlock has a broad layered crown, fir a spire, and two-needle pine an irregular open crown with spiralling fascicles. Arrow bamboo is a 32-culm 1–3 m clump with drooping leaves. Fern forms include once-pinnate sword fronds, narrow feather fronds, broad triangular fronds and low creeping forms. Lowland shell ginger and a supported climbing vine are added.

The baker accepts optional `forest:wholeLodTriangleTargets` (four descending positive budgets, <=60000). Defaults remain 60000/20000/6000/2000. Dense arrow bamboo uses 8000/2500/768/512; hemlock, fir, two-needle pine and giant bamboo use a 4k minimum target where the old 2k level loses multi-view coverage. Runtime format and four-level contract are unchanged. Coupled-axis calibration keeps the original 10% per-view acceptance threshold.

`tools/preview_foliage.py` reads actual baked quantized geometry and BC7 alpha. Its orthographic 0.462 m field equals the central field of a 60-degree camera at 0.4 m; these are material/geometry inspection crops, not claims about the renderer camera. Full PBR scene captures use the existing app binary under `out/t11-a/`.

## Expanded triangle counts

Near columns count all prototype transforms; unique source triangles are separate. Whole columns are the four runtime whole-plant levels. Repeated counts denote repeated geometry, not four distinct levels. Full bounds, SHA256, dependencies, attachment checks and decoded BC7 mip coverage are in `lod-budgets.json`.

| Asset | Unique source | Near LODs (expanded) | Whole LODs |
|---|---:|---|---|
| areca_palm_01 | 1028 | 4528 | 1168 / 1168 / 1168 / 1030 |
| areca_palm_02 | 1028 | 4528 | 1168 / 1168 / 1168 / 1028 |
| fern_01 | 196 | 1780 | 1780 / 1780 / 1780 / 1780 |
| fern_04 | 892 | 8740 | 8740 / 8740 / 6000 / 2000 |
| fern_05 | 828 | 8908 | 8908 / 8908 / 6000 / 2000 |
| fern_06 | 180 | 2420 | 2420 / 2420 / 2420 / 2000 |
| taro_05 | 516 | 612 | 522 / 522 / 522 / 404 |
| beech_fern_05 | 700 | 8860 | 8860 / 8860 / 6000 / 2000 |
| money_04 | 620 | 2744 | 744 / 744 / 744 / 744 |
| money_05 | 620 | 2744 | 744 / 744 / 744 / 744 |
| old_branch_01 | 18276 | 18276 / 9138 / 3654 / 1798 |  |
| generated_herb_card | 620 | 2744 | 744 / 744 / 744 / 744 |
| taiwan_bamboo_grove_a | 21576 | 200700 / 100350 / 39928 / 15830 | 28750 / 20000 / 6000 / 3999 |
| taiwan_bamboo_grove_c | 21576 | 200700 / 100349 / 39947 / 15812 | 28732 / 20000 / 5999 / 4000 |
| taiwan_competitive_01 | 92672 | 911592 / 455256 / 180076 / 73104 / 23132 / 15662 | 60000 / 20000 / 6000 / 2000 |
| taiwan_competitive_02 | 94596 | 920516 / 459606 / 181776 / 73804 / 23280 / 15778 | 60000 / 20000 / 5999 / 2000 |
| taiwan_competitive_03 | 94596 | 920516 / 459640 / 181902 / 73742 / 23290 / 15778 | 60000 / 20000 / 6000 / 2000 |
| taiwan_dominant_01 | 122400 | 1209416 / 604224 / 239294 / 97250 / 30668 / 15576 | 60000 / 20000 / 6000 / 2000 |
| taiwan_dominant_02 | 124324 | 1218340 / 608912 / 241256 / 97762 / 30840 / 15670 | 60000 / 20000 / 5999 / 1999 |
| taiwan_dominant_03 | 124504 | 1218520 / 608990 / 241212 / 97928 / 30852 / 15630 | 60000 / 20000 / 6000 / 2000 |
| taiwan_subcanopy_01 | 83936 | 823560 / 411358 / 163800 / 66122 / 20892 / 17462 | 60000 / 20000 / 6000 / 2000 |
| taiwan_subcanopy_02 | 85860 | 832484 / 415812 / 165134 / 66918 / 21070 / 14250 | 60000 / 20000 / 6000 / 2000 |
| taiwan_subcanopy_03 | 85860 | 832484 / 415870 / 165436 / 66772 / 21066 / 14450 | 60000 / 20000 / 5999 / 1999 |
| taiwan_suppressed_01 | 17504 | 90664 / 45150 / 17744 / 9234 | 12978 / 12978 / 6000 / 2000 |
| taiwan_suppressed_02 | 17504 | 90664 / 45330 / 17870 / 9220 | 12964 / 12964 / 6000 / 2000 |
| taiwan_suppressed_03 | 17504 | 90664 / 45320 / 17838 / 9076 | 12820 / 12820 / 6000 / 2000 |
| taiwan_shade_tree_01 | 38520 | 285848 / 142338 / 56332 / 22976 / 13310 | 39560 / 20000 / 6000 / 2000 |
| taiwan_shade_tree_02 | 38520 | 285848 / 141894 / 56466 / 22976 / 12712 | 38962 / 20000 / 6000 / 2000 |
| taiwan_shade_tree_03 | 38520 | 285848 / 142388 / 56230 / 22448 / 12906 | 39156 / 20000 / 6000 / 2000 |
| taiwan_sapling_01 | 12568 | 61656 / 30818 / 12278 / 8638 | 9268 / 9268 / 5999 / 2000 |
| taiwan_sapling_02 | 12568 | 61656 / 30778 / 12104 / 8466 | 9096 / 9096 / 6000 / 1999 |
| taiwan_sapling_03 | 12568 | 61656 / 30828 / 12286 / 8660 | 9290 / 9290 / 6000 / 1999 |
| taiwan_tree_fern_01 | 6064 | 36064 / 17782 / 10584 | 22333 / 19999 / 5999 / 1999 |
| taiwan_tree_fern_02 | 6748 | 36748 / 18104 / 9698 | 22346 / 20000 / 6000 / 1999 |
| fallen_log_01 | 6002 | 6002 / 2999 / 1797 |  |
| taro_02 | 516 | 612 | 522 / 522 / 522 / 401 |
| elderberry_03 | 836 | 4376 | 1176 / 1176 / 1176 / 970 |
| floor_seedling | 620 | 2744 | 744 / 744 / 744 / 744 |
| floor_feather_fern | 1020 | 11020 | 11020 / 11020 / 6000 / 2000 |
| taiwan_hemlock_01 | 42608 | 1067588 / 533434 / 211810 / 84132 / 42168 | 60000 / 20000 / 5999 / 3999 |
| taiwan_spruce_01 | 73632 | 1000272 / 499391 / 197810 / 78772 / 24291 / 24247 | 59999 / 19999 / 5999 / 1999 |
| taiwan_fir_01 | 81336 | 1110936 / 554062 / 219457 / 87546 / 26977 / 22051 | 60000 / 20000 / 5999 / 3999 |
| taiwan_red_cypress_01 | 34104 | 906444 / 453222 / 181255 / 72973 / 46803 | 59999 / 19999 / 6000 / 2000 |
| taiwan_hinoki_01 | 33904 | 624844 / 312417 / 124920 / 50432 / 32715 | 59999 / 19999 / 5999 / 2000 |
| taiwan_taiwania_01 | 89752 | 683752 / 341387 / 136288 / 52985 / 18442 / 12598 | 60000 / 20000 / 5999 / 1999 |
| taiwan_pine_two_01 | 33346 | 832846 / 416064 / 166326 / 67010 / 44698 | 60000 / 20000 / 6000 / 3999 |
| taiwan_pine_five_01 | 48784 | 1237784 / 618320 / 247420 / 99602 / 45290 | 60000 / 20000 / 5999 / 1999 |
| taiwan_juniper_01 | 6904 | 326344 / 163171 / 84562 | 59999 / 19999 / 6000 / 2000 |
| taiwan_rhododendron_01 | 3960 | 59360 / 29680 / 26728 | 10048 / 10048 / 6000 / 2000 |
| taiwan_banyan_01 | 42008 | 737500 / 368750 / 146909 / 59354 / 31268 | 60000 / 20000 / 6000 / 1999 |
| taiwan_trema_01 | 25760 | 425308 / 212653 / 81335 / 34228 / 28886 | 60000 / 20000 / 5999 / 2000 |
| taiwan_arrow_bamboo_01 | 9324 | 61952 / 30634 / 11887 / 11439 | 7999 / 2500 / 768 / 512 |
| lowland_shell_ginger | 112 | 580 | 180 / 180 / 180 / 180 |
| lowland_climbing_vine | 482 | 770 | 520 / 520 / 520 / 446 |

## Rebuild and inspect

```sh
tools/capped -- python3 tools/prepare_close_foliage.py
tools/capped -- python3 tools/gen_t11_assets.py
python3 tools/tune_t11_habitats.py
tools/capped -- cargo run --release -p forest-bake -- bake --manifest assets/forest.toml --out baked
tools/capped -- python3 tools/validate_close_foliage.py
tools/capped -- python3 tools/preview_manifest.py --manifest assets/forest.toml --out out/t11-a/manifest
tools/capped -- python3 tools/preview_foliage.py baked/taiwan_hemlock_01.fasset --out out/t11-a/hemlock
```

For an independent reproduction, copy the manifest to a scratch directory and pass both `--out` and `--manifest` to the generator. Sources must finish generating before baking starts. The original local library supplies only the two retained deadwood meshes; dependencies are repackaged with the revised bark and moss materials.
