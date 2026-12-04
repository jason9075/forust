//! 調參面板（egui）：[`RenderTuning`] 的編輯器。只在視窗模式建立；關閉時不建 UI、不開 pass。
//!
//! 面板改的是 `renderer.settings.tuning`，下一幀就生效。「存檔」寫出的 TOML 可用
//! `--tuning file.toml` 在視窗或 headless 模式重現同一組參數。

use std::collections::VecDeque;
use std::sync::Arc;

use egui::{Color32, RichText};
use forest_render::tuning::{DebugView, RenderTuning};
use forest_render::{Camera, FrameCtx, FrameTimings, Weather};
use winit::window::Window;

const HISTORY: usize = 240;

pub struct Panel {
    ctx: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    pub visible: bool,
    /// F2 快速旅行清單。
    pub travel_visible: bool,
    travel: Vec<crate::travel::Viewpoint>,
    /// 清單裡被點選、尚未套用的視角。
    travel_pick: Option<usize>,
    /// 存檔 / 載入的路徑。
    path: String,
    status: String,
    /// 啟動時的植物帶海拔（改動要重新啟動才生效）。
    started_elevation: f32,
    total_history: VecDeque<f32>,
    /// 各 pass 毫秒的指數平均（依首次出現順序）。
    pass_ms: Vec<(String, f32)>,
    pending: Option<(
        Vec<egui::ClippedPrimitive>,
        egui::TexturesDelta,
        egui_wgpu::ScreenDescriptor,
    )>,
}

/// 系統的繁體中文字型（egui 內建字型沒有中日韓字）。回傳（檔案內容, face index）。
fn cjk_font() -> Option<(Vec<u8>, u32)> {
    let matched = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}", ":lang=zh-tw"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            let (file, index) = s.split_once('\n')?;
            Some((file.to_owned(), index.trim().parse().unwrap_or(0)))
        });
    let fallbacks = [
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 3),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 3),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
    ];
    matched
        .into_iter()
        .chain(fallbacks.map(|(f, i)| (f.to_owned(), i)))
        .find_map(|(file, index)| Some((std::fs::read(file).ok()?, index)))
}

impl Panel {
    pub fn new(
        window: &Window,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        path: String,
        tuning: &RenderTuning,
        visible: bool,
    ) -> Self {
        let ctx = egui::Context::default();
        match cjk_font() {
            Some((bytes, index)) => {
                let mut fonts = egui::FontDefinitions::default();
                fonts.font_data.insert(
                    "cjk".to_owned(),
                    Arc::new(egui::FontData::from_blob(Arc::new(bytes), index)),
                );
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    fonts
                        .families
                        .entry(family)
                        .or_default()
                        .push("cjk".to_owned());
                }
                ctx.set_fonts(fonts);
            }
            None => eprintln!("警告：找不到中文字型（fc-match :lang=zh-tw），面板文字會是方框"),
        }
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let renderer = egui_wgpu::Renderer::new(device, format, Default::default());
        Self {
            ctx,
            state,
            renderer,
            visible,
            travel_visible: false,
            travel: Vec::new(),
            travel_pick: None,
            path,
            status: String::new(),
            started_elevation: tuning.base_elevation_m,
            total_history: VecDeque::with_capacity(HISTORY),
            pass_ms: Vec::new(),
            pending: None,
        }
    }

    /// 把視窗事件交給 egui。回傳 true 表示面板吃掉了（不要再拿去控制相機）。
    pub fn on_event(&mut self, window: &Window, event: &winit::event::WindowEvent) -> bool {
        self.active() && self.state.on_window_event(window, event).consumed
    }

    /// 調參面板或快速旅行清單有任一開著（要建 UI）。
    pub fn active(&self) -> bool {
        self.visible || self.travel_visible
    }

    pub fn set_travel(&mut self, list: Vec<crate::travel::Viewpoint>) {
        self.travel = list;
    }

    /// 取出清單上剛點選的視角。
    pub fn take_travel(&mut self) -> Option<crate::travel::Target> {
        let i = self.travel_pick.take()?;
        self.travel.get(i).map(|v| v.target.clone())
    }

    /// 滑鼠在面板上或正在拖面板的控制項。
    pub fn wants_pointer(&self) -> bool {
        self.active() && (self.ctx.egui_wants_pointer_input() || self.ctx.is_pointer_over_egui())
    }

    /// 正在面板的文字欄位打字。
    pub fn wants_keyboard(&self) -> bool {
        self.active() && self.ctx.egui_wants_keyboard_input()
    }

    fn record(&mut self, timings: &FrameTimings) {
        if self.total_history.len() == HISTORY {
            self.total_history.pop_front();
        }
        self.total_history.push_back(timings.total_ms as f32);
        for (label, ms) in &timings.passes {
            match self.pass_ms.iter_mut().find(|(l, _)| l == label) {
                Some((_, v)) => *v += (*ms as f32 - *v) * 0.08,
                None => self.pass_ms.push((label.clone(), *ms as f32)),
            }
        }
        self.pass_ms
            .retain(|(l, _)| timings.passes.iter().any(|(p, _)| p == l));
    }

    /// 建這一幀的 UI（面板開著才呼叫），結果留給 [`Self::paint`]。
    pub fn build(
        &mut self,
        window: &Window,
        tuning: &mut RenderTuning,
        timings: &FrameTimings,
        camera: &Camera,
        frame_ms: f32,
    ) {
        self.record(timings);
        let input = self.state.take_egui_input(window);
        let ctx = self.ctx.clone();
        let output = ctx.run_ui(input, |ui| {
            if self.travel_visible {
                self.travel_window(ui.ctx(), window, camera);
            }
            if !self.visible {
                return;
            }
            egui::Window::new("調參面板（F1 開關）")
                .default_pos([12.0, 12.0])
                .default_width(400.0)
                .default_height(window.inner_size().height as f32 / ctx.pixels_per_point() - 40.0)
                .resizable(true)
                .show(ui.ctx(), |ui| {
                    self.header(ui, tuning, camera, frame_ms, timings.total_ms as f32);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.groups(ui, tuning));
                });
        });
        self.state
            .handle_platform_output(window, output.platform_output);
        let size = window.inner_size();
        let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
        self.pending = Some((
            jobs,
            output.textures_delta,
            egui_wgpu::ScreenDescriptor {
                size_in_pixels: [size.width, size.height],
                pixels_per_point: output.pixels_per_point,
            },
        ));
    }

    fn travel_window(&mut self, ctx: &egui::Context, window: &Window, camera: &Camera) {
        let size = window.inner_size();
        let (width, height) = (
            size.width as f32 / ctx.pixels_per_point(),
            size.height as f32 / ctx.pixels_per_point(),
        );
        egui::Window::new("快速旅行（F2 開關）")
            .default_pos([width - 300.0, 12.0])
            .default_width(280.0)
            .default_height(height - 40.0)
            .resizable(true)
            .show(ctx, |ui| {
                let p = camera.position;
                ui.label(
                    RichText::new(format!("目前位置 {:.0}, {:.0}, {:.0}", p.x, p.y, p.z)).weak(),
                );
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut group = "";
                        for (i, v) in self.travel.iter().enumerate() {
                            if v.group != group {
                                group = v.group;
                                ui.add_space(4.0);
                                ui.label(RichText::new(group).strong());
                            }
                            if ui.button(&v.name).clicked() {
                                self.travel_pick = Some(i);
                            }
                        }
                    });
            });
    }

    /// 在 tonemap 之後把面板畫到輸出上（`Renderer::render_with` 的 overlay）。
    pub fn paint(&mut self, ctx: &mut FrameCtx, view: &wgpu::TextureView) {
        let Some((jobs, textures, screen)) = self.pending.take() else {
            return;
        };
        let (device, queue) = (&ctx.gpu.device, &ctx.gpu.queue);
        for (id, delta) in &textures.set {
            for delta in delta {
                self.renderer.update_texture(device, queue, *id, delta);
            }
        }
        self.renderer
            .update_buffers(device, queue, ctx.encoder, &jobs, &screen);
        {
            let mut pass = ctx.begin_overlay("ui", view).forget_lifetime();
            self.renderer.render(&mut pass, &jobs, &screen);
        }
        for id in &textures.free {
            self.renderer.free_texture(id);
        }
    }

    fn header(
        &mut self,
        ui: &mut egui::Ui,
        t: &mut RenderTuning,
        camera: &Camera,
        frame_ms: f32,
        gpu_ms: f32,
    ) {
        ui.label(format!(
            "{:.1} fps（{frame_ms:.2} ms）｜GPU {gpu_ms:.2} ms｜相機 {:.0}, {:.0}, {:.0} m",
            1000.0 / frame_ms.max(1e-3),
            camera.position.x,
            camera.position.y,
            camera.position.z
        ));
        ui.horizontal(|ui| {
            ui.label("天氣");
            for w in Weather::ALL {
                if ui
                    .button(w.label())
                    .on_hover_text("切換太陽、雲、霾、谷霧、山嵐與濕度；其餘群組不動")
                    .clicked()
                {
                    w.apply(t);
                    self.status = format!("已套用天氣「{}」", w.label());
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("檔案");
            ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(150.0));
            if ui.button("存檔").clicked() {
                self.status = match t.save(std::path::Path::new(&self.path)) {
                    Ok(()) => format!("已存到 {}（--tuning {} 重現）", self.path, self.path),
                    Err(e) => format!("存檔失敗：{e:#}"),
                };
            }
            if ui.button("載入").clicked() {
                self.status = match RenderTuning::load(std::path::Path::new(&self.path)) {
                    Ok(loaded) => {
                        *t = loaded;
                        format!("已載入 {}", self.path)
                    }
                    Err(e) => format!("載入失敗：{e:#}"),
                };
            }
            if ui
                .add_enabled(*t != RenderTuning::default(), egui::Button::new("全部重設"))
                .clicked()
            {
                *t = RenderTuning::default();
                self.status = "已全部重設為預設值".to_owned();
            }
        });
        if !self.status.is_empty() {
            ui.label(RichText::new(&self.status).color(Color32::from_rgb(150, 210, 150)));
        }
    }

    fn groups(&mut self, ui: &mut egui::Ui, t: &mut RenderTuning) {
        let d = RenderTuning::default();

        group(
            ui,
            "地表微地形",
            false,
            &mut t.micro_relief,
            d.micro_relief,
            |ui, r| {
                slider(ui, "總振幅倍率", &mut r.gain, 0.0..=2.0, "×", false);
                slider(ui, "落葉／林下", &mut r.litter_m, 0.0..=0.50, " m", false);
                slider(ui, "苔蘚", &mut r.moss_m, 0.0..=0.50, " m", false);
                slider(ui, "步道踏面", &mut r.trail_m, 0.0..=0.08, " m", false);
                slider(
                    ui,
                    "步道邊土埂與淺溝",
                    &mut r.shoulder_m,
                    0.0..=0.35,
                    " m",
                    false,
                );
                slider(ui, "主波長", &mut r.wavelength_m, 1.5..=4.5, " m", false);
                slider(ui, "高頻保留", &mut r.persistence, 0.0..=0.65, "", false);
                slider(ui, "近水衰減範圍", &mut r.bank_buffer, 0.0..=1.0, "", false)
                    .on_hover_text("增加近水走廊外緣的緩衝。濕床與既有近水走廊始終受保護。");
            },
        );

        group(ui, "太陽與天空", true, &mut t.sun, d.sun, |ui, s| {
            ui.checkbox(&mut s.use_time, "由時間決定太陽位置（北緯 23.5°）");
            if s.use_time {
                slider(ui, "時間", &mut s.time_h, 4.5..=19.5, " 時", false)
                    .on_hover_text("當地太陽時；12 = 正午");
                slider(ui, "日期", &mut s.day_of_year, 1.0..=365.0, " 日", false)
                    .on_hover_text("一年中的第幾天：172 夏至、355 冬至");
                let (az, el) = s.angles();
                ui.label(format!("→ 方位 {az:.0}°，仰角 {el:.0}°"));
            } else {
                slider(ui, "方位角", &mut s.azimuth_deg, 0.0..=360.0, "°", false)
                    .on_hover_text("0 = 東（+X），90 = 北（+Y）。方向鍵左右也可調");
                slider(ui, "仰角", &mut s.elevation_deg, -5.0..=89.0, "°", false)
                    .on_hover_text("方向鍵上下也可調");
            }
            slider(
                ui,
                "強度",
                &mut s.illuminance,
                20_000.0..=160_000.0,
                " lux",
                false,
            )
            .on_hover_text("大氣頂端的太陽照度；晴天約 120,000");
            slider(
                ui,
                "色溫",
                &mut s.temperature_k,
                2500.0..=9000.0,
                " K",
                false,
            )
            .on_hover_text("5778 = 不染色；越低越暖");
        });

        group(
            ui,
            "曝光與色調",
            false,
            &mut t.exposure,
            d.exposure,
            |ui, e| {
                ui.checkbox(&mut e.auto, "自動曝光");
                if e.auto {
                    slider(
                        ui,
                        "曝光補償",
                        &mut e.compensation,
                        -3.0..=3.0,
                        " EV",
                        false,
                    );
                } else {
                    slider(ui, "EV100", &mut e.ev100, 6.0..=17.0, " EV", false)
                        .on_hover_text("越大越暗。-/= 鍵也可調");
                }
                slider(ui, "對比", &mut e.contrast, 0.6..=1.6, "", false);
                slider(ui, "飽和度", &mut e.saturation, 0.0..=1.8, "", false);
            },
        );

        group(ui, "雲", true, &mut t.clouds, d.clouds, |ui, c| {
            ui.checkbox(&mut c.enabled, "啟用");
            slider(ui, "覆蓋率", &mut c.coverage, 0.0..=1.0, "", false)
                .on_hover_text("有雲的面積比例");
            slider(ui, "雲底高度", &mut c.base_m, 300.0..=6000.0, " m", false)
                .on_hover_text("相對地形最低處；低於稜線（約 900 m）時山頭進雲");
            slider(
                ui,
                "雲底起伏",
                &mut c.base_variation_m,
                0.0..=600.0,
                " m",
                false,
            );
            slider(
                ui,
                "雲底柔化",
                &mut c.base_softness_m,
                20.0..=400.0,
                " m",
                false,
            );
            slider(ui, "雲層厚度", &mut c.depth_m, 200.0..=2500.0, " m", false);
            slider(ui, "密度", &mut c.density_per_km, 0.5..=15.0, " /km", true);
            slider(ui, "侵蝕", &mut c.erosion, 0.0..=2.0, "", false)
                .on_hover_text("邊緣的花椰菜細節：0 平滑、1 預設、2 破碎");
            slider(ui, "風向", &mut c.wind_dir_deg, 0.0..=360.0, "°", false);
            slider(ui, "風速", &mut c.wind_speed, 0.0..=40.0, " m/s", false);
            slider(ui, "雲影強度", &mut c.shadow_strength, 0.0..=1.0, "", false);
        });

        egui::CollapsingHeader::new(RichText::new("霧與雲海").strong())
            .default_open(true)
            .show(ui, |ui| {
                sub(
                    ui,
                    "谷霧／雲海",
                    &mut t.valley_fog,
                    d.valley_fog,
                    |ui, v| {
                        ui.checkbox(&mut v.enabled, "啟用");
                        slider(ui, "濃度", &mut v.density_per_km, 0.0..=40.0, " /km", false)
                            .on_hover_text("霧層內的消光係數；0 = 沒有谷霧，25 以上是雲海");
                        slider(ui, "霧頂高度", &mut v.top_m, 0.0..=900.0, " m", false)
                            .on_hover_text("相對地形最低處；山頭高於它就露出來");
                        slider(ui, "霧頂過渡", &mut v.soft_m, 5.0..=400.0, " m", false)
                            .on_hover_text("小 = 雲海般平整的上表面，大 = 往上漸淡的霧");
                        slider(ui, "起伏振幅", &mut v.billow_m, 0.0..=250.0, " m", false);
                        slider(
                            ui,
                            "起伏尺度",
                            &mut v.billow_scale_m,
                            400.0..=8000.0,
                            " m",
                            true,
                        );
                        slider(ui, "流向", &mut v.flow_dir_deg, 0.0..=360.0, "°", false);
                        slider(ui, "流速", &mut v.flow_speed, 0.0..=15.0, " m/s", false);
                        slider(ui, "自陰影", &mut v.self_shadow, 0.0..=1.0, "", false);
                    },
                );
                sub(ui, "山嵐", &mut t.mist, d.mist, |ui, m| {
                    ui.checkbox(&mut m.enabled, "啟用");
                    slider(ui, "濃度", &mut m.density_per_km, 0.0..=40.0, " /km", false)
                        .on_hover_text("霧林帶內貼地處的消光係數");
                    slider(ui, "離地厚度", &mut m.height_m, 10.0..=300.0, " m", false);
                    slider(ui, "迎風偏好", &mut m.windward, 0.0..=1.0, "", false)
                        .on_hover_text("1 = 只在迎風坡與稜線，0 = 各坡向相同");
                    slider(ui, "破碎程度", &mut m.patchiness, 0.0..=1.0, "", false);
                    slider(ui, "霧團尺度", &mut m.scale_m, 150.0..=4000.0, " m", true);
                    slider(ui, "風向", &mut m.wind_dir_deg, 0.0..=360.0, "°", false);
                    slider(
                        ui,
                        "飄移速度",
                        &mut m.drift_speed,
                        0.0..=20.0,
                        " m/s",
                        false,
                    );
                    slider(
                        ui,
                        "霧林帶外比例",
                        &mut m.outside_belt,
                        0.0..=1.0,
                        "",
                        false,
                    )
                    .on_hover_text("等效海拔 1500–2500 m 以外的濃度比例");
                });
                sub(
                    ui,
                    "藍霾（大範圍高度霧）",
                    &mut t.haze,
                    d.haze,
                    |ui, h| {
                        slider(ui, "濃度", &mut h.density_per_km, 0.0..=1.5, " /km", true)
                            .on_hover_text("基準高度的消光係數；能見度 ≈ 3.9 / 濃度（km）");
                        slider(
                            ui,
                            "高度尺度",
                            &mut h.scale_height_m,
                            100.0..=3000.0,
                            " m",
                            true,
                        );
                        slider(ui, "最大不透明度", &mut h.max_opacity, 0.0..=1.0, "", false);
                    },
                );
                sub(ui, "林下薄霧與光束", &mut t.air, d.air, |ui, a| {
                    ui.checkbox(&mut a.enabled, "啟用");
                    let mut per_km = a.extinction * 1e3;
                    slider(ui, "濃度", &mut per_km, 0.0..=20.0, " /km", false);
                    a.extinction = per_km * 1e-3;
                    slider(ui, "離地尺度", &mut a.scale_height, 2.0..=60.0, " m", false);
                    slider(ui, "步進距離", &mut a.reach, 40.0..=400.0, " m", false);
                    slider(
                        ui,
                        "霧林帶外比例",
                        &mut a.outside_belt,
                        0.0..=1.0,
                        "",
                        false,
                    );
                });
                sub(
                    ui,
                    "體積霧取樣品質",
                    &mut t.volume,
                    d.volume,
                    |ui, v| {
                        slider(ui, "最遠距離", &mut v.reach_m, 500.0..=32000.0, " m", true);
                        ui.add(egui::Slider::new(&mut v.steps, 16..=128).text("步進樣本數"));
                    },
                );
                sub(ui, "濕度", &mut t.weather, d.weather, |ui, w| {
                    slider(ui, "濕度", &mut w.wetness, 0.0..=1.0, "", false)
                        .on_hover_text("雨後感：地表與葉面變暗、變亮澤");
                });
            });

        group(
            ui,
            "大氣",
            false,
            &mut t.atmosphere,
            d.atmosphere,
            |ui, a| {
                slider(ui, "Rayleigh", &mut a.rayleigh, 0.0..=4.0, " ×", false)
                    .on_hover_text("空氣分子散射：越大天越藍、遠山越藍");
                slider(ui, "Mie（霾）", &mut a.mie, 0.0..=6.0, " ×", false)
                    .on_hover_text("氣膠：越大地平線越白、能見度越低（1 ≈ 50 km）");
            },
        );

        // MSAA 在「反鋸齒」區設定，這裡的重設不動它。
        let mut veg = t.vegetation;
        let msaa = std::mem::replace(&mut veg.msaa, d.vegetation.msaa);
        group(ui, "植被", false, &mut veg, d.vegetation, |ui, v| {
            for (i, label) in ["喬木保留比例", "林下保留比例", "地被保留比例"]
                .into_iter()
                .enumerate()
            {
                slider(ui, label, &mut v.density[i], 0.0..=1.0, " ×", false);
            }
            slider(ui, "LOD 像素門檻", &mut v.lod_px, 16.0..=400.0, " px", true)
                .on_hover_text("螢幕誤差預算：越大越粗、越快");
            slider(
                ui,
                "陰影 LOD 倍數",
                &mut v.shadow_lod_scale,
                1.0..=32.0,
                " ×",
                true,
            );
            pair(ui, "林下層出現", &mut v.understory_px, 4.0..=300.0, " px")
                .on_hover_text("螢幕高度低於左值不畫，高於右值完整出現");
            pair(ui, "地被層出現", &mut v.ground_px, 4.0..=300.0, " px");
            slider(
                ui,
                "林下層陰影距離",
                &mut v.understory_shadow_m,
                2.0..=80.0,
                " m",
                false,
            );
            slider(
                ui,
                "樹最遠距離",
                &mut v.tree_max_m,
                400.0..=6000.0,
                " m",
                false,
            );
            slider(ui, "風向", &mut v.wind_dir_deg, 0.0..=360.0, "°", false);
            slider(ui, "風強度", &mut v.wind_strength, 0.0..=3.0, "", false);
            ui.label(
                RichText::new("保留比例由 GPU 即時稀疏既有散佈；極遠景地形樹冠殼不變。").weak(),
            );
        });
        veg.msaa = msaa;
        t.vegetation = veg;

        let started = self.started_elevation;
        group(
            ui,
            "植物帶",
            false,
            &mut t.base_elevation_m,
            d.base_elevation_m,
            |ui, e| {
                slider(ui, "地形最低點海拔", e, 0.0..=3200.0, " m", false);
                if (*e - started).abs() > 0.5 {
                    ui.label(
                        RichText::new(format!(
                            "目前畫面是 {started:.0} m。植物帶在啟動時建立：存檔後以 --tuning 重新啟動生效。"
                        ))
                        .color(Color32::from_rgb(230, 190, 110)),
                    );
                }
            },
        );

        egui::CollapsingHeader::new(RichText::new("GI／AO／陰影").strong())
            .default_open(false)
            .show(ui, |ui| {
                sub(ui, "螢幕空間 GI／AO", &mut t.gi, d.gi, |ui, g| {
                    ui.checkbox(&mut g.enabled, "啟用");
                    slider(ui, "追蹤半徑", &mut g.radius_m, 0.5..=10.0, " m", false);
                    slider(ui, "接觸陰影長度", &mut g.contact_m, 0.0..=3.0, " m", false);
                });
                sub(ui, "陰影", &mut t.shadow, d.shadow, |ui, s| {
                    slider(
                        ui,
                        "最遠距離",
                        &mut s.max_distance,
                        500.0..=8000.0,
                        " m",
                        true,
                    );
                    slider(ui, "分割對數比", &mut s.split_lambda, 0.0..=1.0, "", false)
                        .on_hover_text("1 = 純對數（近處細），0 = 線性");
                    slider(
                        ui,
                        "遮擋延伸",
                        &mut s.caster_extent,
                        500.0..=6000.0,
                        " m",
                        false,
                    );
                    slider(
                        ui,
                        "法線偏移",
                        &mut s.normal_bias,
                        0.0..=4.0,
                        " texel",
                        false,
                    );
                });
            });

        group(ui, "水", false, &mut t.water, d.water, |ui, w| {
            ui.checkbox(&mut w.enabled, "水面與木橋");
            ui.checkbox(&mut w.ssr, "螢幕空間反射（天空 fallback）");
            slider(ui, "吸收濃度", &mut w.absorption, 0.1..=4.0, " ×", false);
            slider(ui, "反射強度", &mut w.reflection, 0.0..=2.0, " ×", false);
            slider(ui, "白沫強度", &mut w.foam, 0.0..=3.0, " ×", false);
            slider(ui, "岸邊柔化", &mut w.shore_m, 0.01..=1.0, " m", false);
            slider(ui, "波紋強度", &mut w.wave_strength, 0.0..=3.0, " ×", false);
            slider(ui, "流動速度", &mut w.flow_speed, 0.0..=3.0, " ×", false);
        });
        egui::CollapsingHeader::new(RichText::new("反鋸齒（AA）").strong())
            .default_open(false)
            .show(ui, |ui| {
                sub(ui, "TAA（全畫面）", &mut t.taa, d.taa, |ui, taa| {
                    ui.checkbox(taa, "啟用時間性反鋸齒").on_hover_text(
                        "累積歷史幀：消除鋸齒與靜止時的葉片閃爍；關閉會看到抖動與接觸陰影雜訊",
                    );
                });
                sub(
                    ui,
                    "植被 MSAA",
                    &mut t.vegetation.msaa,
                    d.vegetation.msaa,
                    |ui, msaa| {
                        ui.checkbox(msaa, "MSAA 4× + alpha-to-coverage")
                            .on_hover_text(
                                "只作用在植被主 pass：葉緣與次像素葉片移動時較不閃，\
                             可與 TAA 疊加",
                            );
                        ui.label(
                            RichText::new("成本：茂密地面約 +10 ms、中景 +1.6 ms、鳥瞰 +0.8 ms")
                                .small()
                                .color(Color32::from_rgb(230, 190, 110)),
                        );
                    },
                );
            });

        group(
            ui,
            "除錯檢視",
            false,
            &mut t.debug_view,
            d.debug_view,
            |ui, view| {
                egui::ComboBox::from_label("檢視")
                    .selected_text(view.label())
                    .show_ui(ui, |ui| {
                        for v in DebugView::ALL {
                            ui.selectable_value(view, v, v.label());
                        }
                    });
                if *view == DebugView::Overdraw {
                    ui.label("藍1–2、綠3–5、黃6–10、紅>10；僅已提交植被，不含地形／水／voxel。");
                }
                if *view == DebugView::Lod {
                    ui.label("幾何LOD：綠→黃→紅；voxel紫。地形樹冠殼依地形四元樹級數顯示。");
                }
            },
        );

        egui::CollapsingHeader::new(RichText::new("GPU 各 pass 計時").strong())
            .default_open(true)
            .show(ui, |ui| self.timings(ui));
    }

    fn timings(&self, ui: &mut egui::Ui) {
        let peak = self
            .total_history
            .iter()
            .copied()
            .fold(1.0f32, f32::max)
            .max(16.7);
        let (response, painter) =
            ui.allocate_painter(egui::vec2(ui.available_width(), 64.0), egui::Sense::hover());
        let rect = response.rect;
        painter.rect_filled(rect, 2.0, Color32::from_gray(24));
        let y_of = |ms: f32| rect.bottom() - ms / peak * rect.height();
        for (ms, label) in [(6.94, "144"), (16.67, "60")] {
            let y = y_of(ms);
            painter.line_segment(
                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                egui::Stroke::new(1.0, Color32::from_gray(70)),
            );
            painter.text(
                egui::pos2(rect.right() - 2.0, y),
                egui::Align2::RIGHT_BOTTOM,
                label,
                egui::FontId::monospace(9.0),
                Color32::from_gray(120),
            );
        }
        let points: Vec<egui::Pos2> = self
            .total_history
            .iter()
            .enumerate()
            .map(|(i, ms)| {
                egui::pos2(
                    rect.left() + i as f32 / (HISTORY - 1) as f32 * rect.width(),
                    y_of(*ms),
                )
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            egui::Stroke::new(1.5, Color32::from_rgb(120, 200, 255)),
        ));
        let total: f32 = self.pass_ms.iter().map(|(_, ms)| ms).sum();
        ui.label(format!(
            "各 pass 合計 {total:.2} ms（平滑後）；圖：GPU 整幀 ms"
        ));
        let longest = self
            .pass_ms
            .iter()
            .map(|(_, ms)| *ms)
            .fold(0.05f32, f32::max);
        for (label, ms) in &self.pass_ms {
            ui.add(
                egui::ProgressBar::new(ms / longest)
                    .desired_height(14.0)
                    .text(
                        RichText::new(format!("{label}  {ms:.2} ms"))
                            .monospace()
                            .size(11.0),
                    ),
            );
        }
    }
}

/// 一列：標籤 + 滑桿 + 可直接輸入的數值（限制在有效範圍內）。
fn slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
    logarithmic: bool,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_sized([104.0, 18.0], egui::Label::new(label).truncate());
        ui.add(
            egui::Slider::new(value, range)
                .suffix(unit)
                .logarithmic(logarithmic)
                .clamping(egui::SliderClamping::Always),
        )
    })
    .inner
}

/// 一列兩個數值（淡出 / 完整出現）。
fn pair(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut [f32; 2],
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_sized([104.0, 18.0], egui::Label::new(label).truncate());
        let a = ui.add(
            egui::DragValue::new(&mut value[0])
                .range(range.clone())
                .suffix(unit),
        );
        ui.label("→");
        let b = ui.add(
            egui::DragValue::new(&mut value[1])
                .range(range)
                .suffix(unit),
        );
        a.union(b)
    })
    .inner
}

fn reset_row<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, default: T) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        if ui
            .add_enabled(*value != default, egui::Button::new("重設本組").small())
            .clicked()
        {
            *value = default;
        }
    });
}

/// 可收合的群組，第一列是「重設本組」。
fn group<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    title: &str,
    open: bool,
    value: &mut T,
    default: T,
    body: impl FnOnce(&mut egui::Ui, &mut T),
) {
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .default_open(open)
        .show(ui, |ui| {
            reset_row(ui, value, default);
            body(ui, value);
        });
}

/// 群組內的小節（有自己的重設鍵）。
fn sub<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut T,
    default: T,
    body: impl FnOnce(&mut egui::Ui, &mut T),
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .strong()
                .color(Color32::from_rgb(170, 200, 230)),
        );
        reset_row(ui, value, default);
    });
    body(ui, value);
    ui.add_space(6.0);
}
