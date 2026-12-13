# 0013 執行期連續網格 Cluster LOD（M4 CLOD）

狀態：採納（2026-12-11，branch `dev-agy`；使用者授權實作全套架構支柱）。

## 問題

`.fasset` 自 T2 起即由 `meshopt::clod_build` 烘焙好完整的 meshlet 階層（`ClusterRecord`、`cluster_vertices`、`cluster_triangles`，每叢集上限 64 頂點、124 三角形，鎖定拓撲邊界），但執行期（`forest-render`）一直只讀取離散 LOD 與 v2 整棵 LOD（ADR 0003）：

1. **近景樹幹與樹枝損失高精度細節**：`v2::near_levels` 為避免整棵 12 萬面樹幹一次提交爆量，直接丟棄樹皮／枝幹的 `L0..L(N-3)`，只留最粗兩級原型 LOD（例如 `taiwan_dominant_01` 從 122,968 面跳到 3,036 面），站在步道旁 1 m 看樹基也是粗網格。
2. **整株提交缺乏叢集級剔除**：近景 18–22 m 高的樹幹、倒木（`fallen_log_*`）、板根（`buttress_root_*`）、苔石與溪石（`floor_moss_rock`、`riparian_*`）以整株 draw 送出，畫面外的高處樹枝、背向面與被遮擋叢集仍全部進入頂點處理，且離散級別切換需雙份實例交叉淡化。
3. **分離葉片卡不可直接跑未補償 CLOD**：葉片與 spray card（ADR 0008）是不相連的 alpha-test 薄卡，未經覆蓋率面積補償的 meshlet 簡化會使遠中景樹冠變稀。

## 決定

採**材質／拓撲分流**的 GPU-driven 執行期 CLOD：

1. **適用範圍**：所有非實例化靜態連續不透明網格（`prototype_id == NO_PROTOTYPE`、無 `MATERIAL_LEAF | MATERIAL_ALPHA_TEST`、`cluster_count > 0`）在近景幾何段（v2 資產的 `lod < near_lods`；純 v1 剛體資產如倒木、苔石、枯枝則涵蓋全距離）改走執行期 CLOD。葉片 prototype（spray card）與遠中景 `whole_tree_lods` 維持覆蓋率校正幾何（ADR 0003 / 0008）。陰影 cascade（`mode == 0`）仍使用低面數離散輪廓。
2. **無裂縫群組誤差切面（DAG cut）**：載入 `.fasset` 時依 `(mesh_id, group_id)` 預先解析 `refined_group` 的包圍球與誤差，寫入 80-byte `ClodClusterGpu`（`parent_sphere`、`refined_sphere`、`cull_sphere`、`normal_cone`、`parent_error`、`own_error`、`first_index`、`tri_and_flags`），並將每資產叢集依 `parent_error` **遞減排序**，共享既有的 `VegVertex` 頂點緩衝區。
3. **兩階 GPU Compute 叢集選擇與剔除（無 CPU 回讀）**：
   - `veg_cull.wgsl` 的 `compact` 對進入近景 CLOD 的實例，利用實例最小距離給出的 `parent_error` 單調下界做二分搜尋，只派發可能跨過像素誤差門檻的前綴叢集區塊（64 叢集為一塊，遠於 15 m 的樹自動跳過 >90% 毫米級末梢叢集）。
   - `clod_prepare` 寫入 indirect dispatch 參數，由 `dispatch_workgroups_indirect` 執行 `clod_cull`：
     1. 依 `crates/forest-asset/README.md` 契約以共享群組球計算 `parent_px > budget_px && budget_px >= own_px`，確保同一棵樹基部（L0 細網格）到冠頂（粗叢集）連續過渡且無內部裂縫。
     2. 逐叢集世界空間視錐剔除（`cull_sphere`）。
     3. 逐叢集法線錐背面剔除（`meshopt` 球面公式 `dot(center - cam, axis) >= cutoff * dist + radius`；雙面材質與 `z < 1.6 m` 板根變形區停用）。
     4. Phase 2（`mode == 2`）逐叢集 Hi-Z 遮擋剔除。
4. **單一 Indirect Draw 頂點拉取（`vs_clod`）**：存活的 `(instance_id, cluster_id)` 寫入 `visible_clusters`，每 pass 以單次 `draw_indirect`（`vertex_count = 372` = `124 × 3`）拉取 `clod_indices -> vertices`，共用 `veg_draw.wgsl` 的風場、板根與樹皮苔蘚／攀藤著色（並直接銜接 M7 Visibility Buffer）。

## 替代方案與取捨

- **連葉片卡一起跑 meshopt CLOD**：會破壞 ADR 0003 / ADR 0008 的投影覆蓋率守恆，中景樹冠變空洞；因此葉片維持 spray card + whole-tree LOD。
- **Mesh Shader（`VK_EXT_mesh_shader`）**：ADR 0001 已定案 `wgpu` + WGSL 跨驅動穩定路徑，不依賴實驗性 mesh shader extension；compute 剔除 + 單一 `draw_indirect` vertex pulling 在 Vulkan 上同樣是零 CPU 介入。
- **記憶體代價**：91 個正式資產的完整 CLOD 頂點、叢集表與索引合計約 ~85 MiB，遠低於 2 GiB 資產庫上限與 12 GiB 執行上限。
