use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Vec2};
use eframe::glow::HasContext as _;

use crate::{
    conversion::{
        AdvancedOptions, ConversionError, ConversionProgress, ConversionRequest, ConversionResult,
        FfmpegEngine,
    },
    hardware::{self, Acceleration},
    media_probe::{self, format_duration, format_size, MediaInfo},
    profiles::OutputProfile,
    queue::{ConversionQueue, JobState, QueueItem},
    settings::{Settings, ThemeChoice},
};

const ACCENT: Color32 = Color32::from_rgb(108, 91, 214);
const ACCENT_DARK: Color32 = Color32::from_rgb(171, 157, 255);

enum AppEvent {
    AnalysisFinished {
        id: u64,
        result: Result<MediaInfo, String>,
    },
    ConversionStarted {
        id: u64,
    },
    ConversionProgress {
        id: u64,
        progress: ConversionProgress,
    },
    ConversionFinished {
        id: u64,
        result: Result<ConversionResult, String>,
    },
    ConversionCancelled {
        id: u64,
    },
    ConversionBatchFinished,
}

#[derive(Clone, Copy)]
struct Palette {
    background: Color32,
    surface: Color32,
    raised: Color32,
    text: Color32,
    muted: Color32,
    border: Color32,
    accent: Color32,
    action: Color32,
    good: Color32,
    warning: Color32,
}

impl Palette {
    fn from_ctx(ctx: &egui::Context) -> Self {
        let dark = Self {
            background: Color32::from_rgb(25, 27, 33),
            surface: Color32::from_rgb(33, 36, 44),
            raised: Color32::from_rgb(42, 45, 54),
            text: Color32::from_rgb(239, 240, 244),
            muted: Color32::from_rgb(161, 166, 178),
            border: Color32::from_rgb(57, 60, 70),
            accent: ACCENT_DARK,
            action: ACCENT,
            good: Color32::from_rgb(113, 190, 143),
            warning: Color32::from_rgb(235, 172, 97),
        };
        let light = Self {
            background: Color32::from_rgb(246, 247, 250),
            surface: Color32::WHITE,
            raised: Color32::from_rgb(238, 239, 244),
            text: Color32::from_rgb(35, 37, 44),
            muted: Color32::from_rgb(105, 109, 121),
            border: Color32::from_rgb(225, 226, 233),
            accent: ACCENT,
            action: ACCENT,
            good: Color32::from_rgb(49, 137, 82),
            warning: Color32::from_rgb(164, 100, 32),
        };
        let dark_mode = ctx.style().visuals.dark_mode;
        let progress = ctx.animate_bool_with_time_and_easing(
            egui::Id::new("theme_palette_transition"),
            dark_mode,
            0.2,
            smoothstep,
        );
        Self::blend(light, dark, progress)
    }

    fn blend(from: Self, to: Self, t: f32) -> Self {
        Self {
            background: mix_color(from.background, to.background, t),
            surface: mix_color(from.surface, to.surface, t),
            raised: mix_color(from.raised, to.raised, t),
            text: mix_color(from.text, to.text, t),
            muted: mix_color(from.muted, to.muted, t),
            border: mix_color(from.border, to.border, t),
            accent: mix_color(from.accent, to.accent, t),
            action: mix_color(from.action, to.action, t),
            good: mix_color(from.good, to.good, t),
            warning: mix_color(from.warning, to.warning, t),
        }
    }
}

fn mix_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
        channel(from.a(), to.a()),
    )
}

fn elastic_out(t: f32) -> f32 {
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    1.0 + 2.0_f32.powf(-10.0 * t) * ((10.0 * t - 0.75) * std::f32::consts::TAU / 3.0).sin()
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn spring_bool(ctx: &egui::Context, id: egui::Id, target: bool, duration: f32) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, target, duration.max(0.36), elastic_out)
}

fn spring_index(ctx: &egui::Context, id: egui::Id, target: usize, duration: f32) -> f32 {
    let target = target as f32;
    let linear = ctx.animate_value_with_time(id.with("position"), target, duration);
    let (from, _) = ctx.data_mut(|data| {
        let (previous_from, previous_target) =
            data.get_temp::<(f32, f32)>(id).unwrap_or((target, target));
        let from = if previous_target != target {
            linear
        } else {
            previous_from
        };
        data.insert_temp(id, (from, target));
        (from, target)
    });
    if from == target {
        target
    } else {
        let progress = ((linear - from) / (target - from)).clamp(0.0, 1.0);
        from + (target - from) * elastic_out(progress)
    }
}

fn slider_rect(rects: &[egui::Rect], position: f32) -> egui::Rect {
    let last = (rects.len().saturating_sub(1)) as f32;
    let position = position.clamp(0.0, last);
    let low = position.floor() as usize;
    let high = (low + 1).min(rects.len().saturating_sub(1));
    let center = egui::pos2(
        egui::lerp(
            rects[low].center().x..=rects[high].center().x,
            position - low as f32,
        ),
        rects[0].center().y,
    );
    egui::Rect::from_center_size(center, rects[0].size())
}

pub struct UltraConverterApp {
    queue: ConversionQueue,
    settings: Settings,
    profile: OutputProfile,
    acceleration: Acceleration,
    advanced_open: bool,
    advanced: AdvancedOptions,
    notice: Option<(String, bool)>,
    hardware: hardware::HardwareInfo,
    event_tx: Sender<AppEvent>,
    event_rx: Receiver<AppEvent>,
    conversion_running: bool,
    cancellation: Option<Arc<AtomicBool>>,
    batch_completed: usize,
    batch_failed: usize,
    batch_cancelled: usize,
}

impl UltraConverterApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        apply_theme(&cc.egui_ctx, settings.theme);
        set_style(&cc.egui_ctx);
        let (event_tx, event_rx) = mpsc::channel();
        Self {
            queue: ConversionQueue::default(),
            settings,
            profile: OutputProfile::UniversalMp4,
            acceleration: Acceleration::Automatic,
            advanced_open: false,
            advanced: AdvancedOptions::default(),
            notice: None,
            hardware: hardware::detect(cc.gl.as_ref().map(|gl| {
                // GL_RENDERER identifies the adapter active for the app's GPU context.
                unsafe { gl.get_parameter_string(0x1F01) }
            })),
            event_tx,
            event_rx,
            conversion_running: false,
            cancellation: None,
            batch_completed: 0,
            batch_failed: 0,
            batch_cancelled: 0,
        }
    }

    fn add_files(&mut self, ctx: &egui::Context, paths: impl IntoIterator<Item = PathBuf>) {
        let pending = self.queue.add(paths);
        if pending.is_empty() {
            return;
        }
        let sender = self.event_tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            for (id, path) in pending {
                let result = media_probe::inspect(&path).map_err(|error| error.to_string());
                if sender.send(AppEvent::AnalysisFinished { id, result }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }

    fn choose_files(&mut self, ctx: &egui::Context) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title("Adicionar arquivos de mídia")
            .add_filter(
                "Vídeos",
                &["mp4", "mov", "mkv", "avi", "webm", "m4v", "mxf"],
            )
            .add_filter("Todos os arquivos", &["*"])
            .pick_files()
        {
            self.add_files(ctx, paths);
            self.notice = None;
        }
    }

    fn choose_output_dir(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Escolher pasta de saída")
            .pick_folder()
        {
            self.settings.output_dir = Some(path);
            self.settings.save();
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        if self.conversion_running {
            return;
        }
        let candidates = self
            .queue
            .items
            .iter()
            .filter(|item| can_convert(item))
            .cloned()
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            self.notice = Some((
                "Nenhum arquivo está pronto para converter. Aguarde a análise ou corrija os arquivos com erro.".into(),
                true,
            ));
            return;
        }

        let mut requests = Vec::new();
        self.batch_completed = 0;
        self.batch_failed = 0;
        self.batch_cancelled = 0;
        for item in candidates {
            let output_dir = self.settings.output_dir.clone().unwrap_or_else(|| {
                item.input
                    .parent()
                    .unwrap_or(std::path::Path::new("."))
                    .to_owned()
            });
            let mut output = output_dir.join(item.input.file_stem().unwrap_or_default());
            output.set_extension(match self.advanced.container.as_str() {
                "MP4" => "mp4",
                "MOV" => "mov",
                "MXF" => "mxf",
                "WebM" => "webm",
                _ => self.profile.extension(),
            });
            let request = ConversionRequest {
                input: item.input,
                output,
                profile: self.profile,
                acceleration: self.acceleration,
                advanced: self.advanced.clone(),
                overwrite: self.settings.overwrite,
                input_duration_seconds: item.info.and_then(|info| info.duration_seconds),
            };
            if let Some(queue_item) = self.queue.items.iter_mut().find(|queued| queued.id == item.id) {
                queue_item.state = JobState::Queued;
            }
            requests.push((item.id, request));
        }
        if requests.is_empty() {
            self.notice = Some((
                "Nenhuma conversão foi iniciada: confira os avisos exibidos nos arquivos.".into(),
                true,
            ));
            return;
        }

        self.conversion_running = true;
        let cancellation = Arc::new(AtomicBool::new(false));
        self.cancellation = Some(Arc::clone(&cancellation));
        self.notice = Some((format!("Conversão iniciada para {} arquivo(s).", requests.len()), false));
        let sender = self.event_tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            for (id, request) in requests {
                if cancellation.load(Ordering::Relaxed) {
                    let _ = sender.send(AppEvent::ConversionCancelled { id });
                    ctx.request_repaint();
                    continue;
                }
                if !request.overwrite && request.output.exists() {
                    let message = format!(
                        "O destino {} já existe. Escolha outra pasta para evitar sobrescrever.",
                        request.output.display()
                    );
                    let _ = sender.send(AppEvent::ConversionFinished {
                        id,
                        result: Err(message),
                    });
                    ctx.request_repaint();
                    continue;
                }
                if sender.send(AppEvent::ConversionStarted { id }).is_err() {
                    break;
                }
                ctx.request_repaint();
                let result =
                    FfmpegEngine.convert_with_progress(&request, &cancellation, |progress| {
                        let _ = sender.send(AppEvent::ConversionProgress { id, progress });
                        ctx.request_repaint();
                    });
                match result {
                    Ok(result) => {
                        let _ = sender.send(AppEvent::ConversionFinished {
                            id,
                            result: Ok(result),
                        });
                    }
                    Err(ConversionError::Cancelled) => {
                        let _ = sender.send(AppEvent::ConversionCancelled { id });
                    }
                    Err(error) => {
                        let _ = sender.send(AppEvent::ConversionFinished {
                            id,
                            result: Err(error.to_string()),
                        });
                    }
                }
                ctx.request_repaint();
            }
            let _ = sender.send(AppEvent::ConversionBatchFinished);
            ctx.request_repaint();
        });
    }

    fn receive_events(&mut self) {
        let events = self.event_rx.try_iter().collect::<Vec<_>>();
        for event in events {
            match event {
                AppEvent::AnalysisFinished { id, result } => {
                    if let Some(item) = self.queue.items.iter_mut().find(|item| item.id == id) {
                        match result {
                            Ok(info) => {
                                item.info = Some(info);
                                item.state = JobState::Ready;
                            }
                            Err(error) => item.state = JobState::Failed(error),
                        }
                    }
                }
                AppEvent::ConversionStarted { id } => {
                    if let Some(item) = self.queue.items.iter_mut().find(|item| item.id == id) {
                        item.state = JobState::Converting {
                            percent: None,
                            elapsed_seconds: 0.0,
                            media_seconds: 0.0,
                            total_seconds: item.info.as_ref().and_then(|info| info.duration_seconds),
                            speed_factor: 0.0,
                            message: "Preparando a conversão".into(),
                        };
                    }
                }
                AppEvent::ConversionProgress { id, progress } => {
                    if let Some(item) = self.queue.items.iter_mut().find(|item| item.id == id) {
                        item.state = JobState::Converting {
                            percent: progress.percent,
                            elapsed_seconds: progress.elapsed_seconds,
                            media_seconds: progress.media_seconds,
                            total_seconds: progress.total_seconds,
                            speed_factor: progress.speed_factor,
                            message: progress.message,
                        };
                    }
                }
                AppEvent::ConversionFinished { id, result } => {
                    match &result {
                        Ok(_) => self.batch_completed += 1,
                        Err(_) => self.batch_failed += 1,
                    }
                    if let Some(item) = self.queue.items.iter_mut().find(|item| item.id == id) {
                        let file_name = item.input.file_name().unwrap_or_default().to_string_lossy();
                        match result {
                            Ok(result) => {
                                let message = if result.used_cpu_fallback {
                                    format!("{file_name}: concluído pela CPU ({}) após tentar a GPU.", result.video_encoder)
                                } else {
                                    format!("{file_name}: conversão concluída com {}.", result.video_encoder)
                                };
                                item.state = JobState::Complete {
                                    encoder: result.video_encoder,
                                    used_cpu_fallback: result.used_cpu_fallback,
                                };
                                self.notice = Some((message, false));
                            }
                            Err(error) => {
                                self.notice = Some((format!("{file_name}: {error}"), true));
                                item.state = JobState::Failed(error);
                            }
                        }
                    }
                }
                AppEvent::ConversionCancelled { id } => {
                    self.batch_cancelled += 1;
                    if let Some(item) = self.queue.items.iter_mut().find(|item| item.id == id) {
                        item.state = JobState::Cancelled;
                    }
                    self.notice = Some(("Conversão cancelada.".into(), false));
                }
                AppEvent::ConversionBatchFinished => {
                    self.conversion_running = false;
                    self.cancellation = None;
                    let completed = self.batch_completed;
                    let failed = self.batch_failed;
                    let cancelled = self.batch_cancelled;
                    if completed > 0 || failed > 0 || cancelled > 0 {
                        self.notice = Some((
                            if cancelled > 0 {
                                format!("Lote interrompido: {completed} concluído(s), {failed} com erro, {cancelled} cancelado(s).")
                            } else {
                                format!("Lote finalizado: {completed} concluído(s), {failed} com erro.")
                            },
                            failed > 0,
                        ));
                    }
                }
            }
        }
    }
}

impl eframe::App for UltraConverterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive_events();
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() {
            self.add_files(ctx, dropped);
            self.notice = None;
        }
        if self.conversion_running
            || self
                .queue
                .items
                .iter()
                .any(|item| item.state == JobState::Analyzing)
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        let p = Palette::from_ctx(ctx);
        let mut choose_files = false;
        let mut choose_output = false;
        let mut start_conversion = false;
        let mut cancel_conversion = false;
        let cancellation_requested = self
            .cancellation
            .as_ref()
            .is_some_and(|token| token.load(Ordering::Relaxed));

        egui::TopBottomPanel::bottom("conversion_footer")
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(egui::Margin::symmetric(26, 12)),
            )
            .show(ctx, |ui| {
                start_conversion |= footer(
                    ui,
                    ctx,
                    &p,
                    &self.queue,
                    self.conversion_running,
                    cancellation_requested,
                    &mut cancel_conversion,
                    &mut self.notice,
                );
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(egui::Margin::symmetric(26, 16)),
            )
            .show(ctx, |ui| {
                header(ui, ctx, &p, &mut self.settings);
                ui.add_space(12.0);
                let advanced_height = if self.advanced_open {
                    if ui.available_width() < 760.0 {
                        260.0
                    } else {
                        175.0
                    }
                } else {
                    0.0
                };
                let queue_max_height =
                    (ui.available_height() - 470.0 - advanced_height).clamp(72.0, 210.0);
                choose_files |= queue_section(
                    ui,
                    ctx,
                    &p,
                    &mut self.queue,
                    self.conversion_running,
                    queue_max_height,
                );
                ui.add_space(12.0);
                profiles_section(ui, &p, &mut self.profile);
                ui.add_space(8.0);
                processing_section(ui, &p, &mut self.acceleration, &self.hardware);
                ui.add_space(8.0);
                choose_output |= output_section(ui, &p, self.settings.output_dir.as_ref());
                ui.add_space(8.0);
                advanced_section(
                    ui,
                    &p,
                    &mut self.advanced_open,
                    &mut self.advanced,
                    &self.hardware,
                );
            });

        if choose_files {
            self.choose_files(ctx);
        }
        if choose_output {
            self.choose_output_dir();
        }
        if start_conversion {
            self.start(ctx);
        }
        if cancel_conversion {
            if let Some(cancellation) = &self.cancellation {
                cancellation.store(true, Ordering::Relaxed);
            }
        }

        let dragging_files = !ctx.input(|input| input.raw.hovered_files.is_empty());
        let drop_progress = spring_bool(
            ctx,
            egui::Id::new("file_drop_overlay"),
            dragging_files,
            0.18,
        );
        if drop_progress > 0.005 {
            let rect =
                ctx.input(|input| input.viewport().inner_rect.unwrap_or(egui::Rect::NOTHING));
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            painter.rect_filled(rect, 0, p.accent.gamma_multiply(0.12 * drop_progress));
            painter.rect_stroke(
                rect.shrink(10.0),
                18,
                Stroke::new(2.0_f32 * drop_progress, p.accent),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Solte os arquivos para adicioná-los",
                egui::FontId::proportional(22.0),
                p.text,
            );
        }
    }
}

fn header(ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette, settings: &mut Settings) {
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("ULTRACONVERTER")
                    .size(11.0)
                    .strong()
                    .color(p.accent),
            );
            ui.label(
                RichText::new("Mídia pronta para qualquer fluxo.")
                    .size(26.0)
                    .strong()
                    .color(p.text),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let old_theme = settings.theme;
            theme_selector(ui, p, &mut settings.theme);
            if settings.theme != old_theme {
                apply_theme(ctx, settings.theme);
                settings.save();
            }
        });
    });
    ui.add_space(7.0);
    ui.label(
        RichText::new("Converta vídeos com recomendações simples e controle quando precisar.")
            .size(14.0)
            .color(p.muted),
    );
}

fn queue_section(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    p: &Palette,
    queue: &mut ConversionQueue,
    conversion_running: bool,
    max_height: f32,
) -> bool {
    let count = queue.items.len();
    let mut add_files = false;
    ui.horizontal(|ui| {
        section_title(ui, p, "Arquivos");
        ui.label(
            RichText::new(format!("{count} na fila"))
                .size(12.0)
                .color(p.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if count > 0 {
                add_files = quiet_button(ui, p, "Adicionar mais arquivos").clicked();
            }
        });
    });
    ui.add_space(9.0);

    if queue.items.is_empty() {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 135.0), Sense::click());
        let hover = spring_bool(
            ctx,
            egui::Id::new("empty_dropzone_hover"),
            response.hovered(),
            0.14,
        );
        let fill = mix_color(p.surface, p.raised, hover);
        ui.painter().rect_filled(rect, 16, fill);
        ui.painter().rect_stroke(
            rect,
            16,
            Stroke::new(1.0_f32, p.border),
            egui::StrokeKind::Inside,
        );
        let icon = egui::Rect::from_center_size(
            rect.center_top() + Vec2::new(0.0, 42.0),
            Vec2::new(42.0, 29.0),
        );
        ui.painter().rect_stroke(
            icon,
            6.0,
            Stroke::new(1.8_f32, p.accent),
            egui::StrokeKind::Inside,
        );
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                icon.center() + Vec2::new(-4.0, -7.0),
                icon.center() + Vec2::new(-4.0, 7.0),
                icon.center() + Vec2::new(7.0, 0.0),
            ],
            p.accent,
            Stroke::NONE,
        ));
        ui.painter().text(
            rect.center_top() + Vec2::new(0.0, 88.0),
            egui::Align2::CENTER_CENTER,
            "Adicione arquivos para começar",
            egui::FontId::proportional(17.0),
            p.text,
        );
        ui.painter().text(
            rect.center_top() + Vec2::new(0.0, 116.0),
            egui::Align2::CENTER_CENTER,
            "Solte vídeos aqui ou clique para procurar no computador",
            egui::FontId::proportional(13.0),
            p.muted,
        );
        return response.clicked();
    }

    card(ui, p, |ui| {
        let mut remove = None;
        egui::ScrollArea::vertical()
            .max_height(max_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for item in &queue.items {
                    ui.horizontal(|ui| {
                        let extension = item
                            .input
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or("FILE")
                            .to_uppercase();
                        let (tile, _) =
                            ui.allocate_exact_size(Vec2::new(42.0, 38.0), Sense::hover());
                        ui.painter()
                            .rect_filled(tile, 8.0, p.accent.gamma_multiply(0.13));
                        ui.painter().text(
                            tile.center(),
                            egui::Align2::CENTER_CENTER,
                            extension.chars().take(4).collect::<String>(),
                            egui::FontId::proportional(9.0),
                            p.accent,
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(
                                    item.input.file_name().unwrap_or_default().to_string_lossy(),
                                )
                                .strong()
                                .color(p.text),
                            );
                            let ext = extension;
                            let details = if let Some(info) = &item.info {
                                let resolution = info
                                    .resolution
                                    .map(|(w, h)| format!("{w} × {h} · "))
                                    .unwrap_or_default();
                                format!(
                                    "{ext} · {}{} · {} · vídeo {} · áudio {}",
                                    resolution,
                                    format_duration(info.duration_seconds),
                                    format_size(info.size_bytes),
                                    info.video_codec.as_deref().unwrap_or("—"),
                                    info.audio_codec.as_deref().unwrap_or("—")
                                )
                            } else {
                                format!("{ext} · aguardando análise dos detalhes")
                            };
                            ui.label(RichText::new(details).size(12.0).color(p.muted));
                            match &item.state {
                                JobState::Queued => {
                                    ui.label(RichText::new("Aguardando sua vez na fila").size(11.0).color(p.muted));
                                }
                                JobState::Converting {
                                    percent,
                                    elapsed_seconds,
                                    media_seconds,
                                    total_seconds,
                                    speed_factor,
                                    message,
                                } => {
                                    conversion_progress_bar(ui, p, *percent);
                                    let timing = if let Some(total) = total_seconds {
                                        format!(
                                            "{} de {}",
                                            format_duration(Some(*media_seconds)),
                                            format_duration(Some(*total))
                                        )
                                    } else {
                                        format!("{} processados", format_duration(Some(*media_seconds)))
                                    };
                                    let speed = if *speed_factor > 0.0 {
                                        format!(" · {:.1}× em tempo real", speed_factor)
                                    } else {
                                        String::new()
                                    };
                                    let eta = total_seconds
                                        .as_ref()
                                        .filter(|_| *speed_factor > 0.0)
                                        .map(|total| {
                                            format!(
                                                " · restante aprox. {}",
                                                format_duration(Some(((*total - *media_seconds).max(0.0)) / *speed_factor))
                                            )
                                        })
                                        .unwrap_or_default();
                                    ui.label(
                                        RichText::new(format!(
                                            "{message} · {timing} · decorrido {}{speed}{eta}",
                                            format_duration(Some(*elapsed_seconds))
                                        ))
                                            .size(11.0)
                                            .color(p.muted),
                                    );
                                }
                                JobState::Complete { encoder, used_cpu_fallback } => {
                                    let method = if *used_cpu_fallback { " · finalizado pela CPU" } else { "" };
                                    ui.label(
                                        RichText::new(format!("Codificador: {encoder}{method}"))
                                            .size(11.0)
                                            .color(p.good),
                                    );
                                }
                                JobState::Failed(error) => {
                                    ui.label(RichText::new(error).size(11.0).color(p.warning));
                                }
                                JobState::Cancelled => {
                                    ui.label(RichText::new("Conversão cancelada; você pode tentar novamente.").size(11.0).color(p.muted));
                                }
                                JobState::Ready | JobState::Analyzing => {}
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if matches!(&item.state, JobState::Queued | JobState::Converting { .. }) {
                                ui.add_space(58.0);
                            } else if quiet_button(ui, p, "Remover").clicked() {
                                remove = Some(item.id);
                            }
                            ui.label(
                                RichText::new(state_label(&item.state))
                                    .size(12.0)
                                    .color(state_color(&item.state, p)),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.painter().hline(
                        ui.min_rect().x_range(),
                        ui.cursor().top(),
                        Stroke::new(1.0_f32, p.border),
                    );
                    ui.add_space(8.0);
                }
            });
        if let Some(id) = remove {
            queue.remove(id);
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Arquivos duplicados são ignorados.")
                    .size(11.0)
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !conversion_running && quiet_button(ui, p, "Limpar fila").clicked() {
                    queue.items.clear();
                } else if conversion_running {
                    ui.label(RichText::new("Conversão em andamento").size(11.0).color(p.muted));
                }
            });
        });
    });
    add_files
}

fn conversion_progress_bar(ui: &mut egui::Ui, p: &Palette, percent: Option<f32>) {
    ui.horizontal(|ui| {
        let width = ui.available_width().min(360.0).max(80.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 5.0, p.raised);

        if let Some(percent) = percent {
            let fill_width = rect.width() * percent.clamp(0.0, 1.0);
            if fill_width > 0.0 {
                let fill = egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.left() + fill_width, rect.bottom()),
                );
                painter.rect_filled(fill, 5.0, p.accent);
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(fill.left() + 3.0, fill.top() + 2.0),
                        egui::pos2(
                            (fill.right() - 3.0).max(fill.left() + 3.0),
                            fill.top() + 4.0,
                        ),
                    ),
                    1.0,
                    Color32::WHITE.gamma_multiply(0.28),
                );
            }
            ui.label(
                RichText::new(format!("{:.0}%", percent.clamp(0.0, 1.0) * 100.0))
                    .size(11.0)
                    .strong()
                    .color(p.accent),
            );
        } else {
            let segment_width = rect.width() * 0.28;
            let phase = ui.input(|input| input.time) as f32;
            let offset = ((phase * 0.65).sin() * 0.5 + 0.5) * (rect.width() - segment_width);
            let segment = egui::Rect::from_min_size(
                egui::pos2(rect.left() + offset, rect.top()),
                Vec2::new(segment_width, rect.height()),
            );
            painter
                .with_clip_rect(rect)
                .rect_filled(segment, 5.0, p.accent);
            ui.label(RichText::new("Processando").size(11.0).color(p.muted));
        }
    });
}

fn profiles_section(ui: &mut egui::Ui, p: &Palette, selected: &mut OutputProfile) {
    section_title(ui, p, "Formato de saída");
    ui.add_space(9.0);
    let width = ((ui.available_width() - 60.0) / 4.0).max(150.0);
    ui.horizontal_wrapped(|ui| {
        for profile in OutputProfile::ALL {
            let is_selected = *selected == profile;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 64.0), Sense::click());
            let selected_progress =
                spring_bool(ui.ctx(), response.id.with("selected"), is_selected, 0.5);
            let hover_progress = spring_bool(
                ui.ctx(),
                response.id.with("hover"),
                response.hovered(),
                0.16,
            );
            let fill = mix_color(
                mix_color(p.surface, p.raised, hover_progress),
                p.accent.gamma_multiply(0.09),
                selected_progress,
            );
            let bounce = if is_selected {
                (selected_progress - 1.0).max(0.0)
            } else {
                selected_progress.min(0.0)
            };
            let scale_y = 1.0 + 0.8 * bounce + 0.018 * hover_progress.clamp(0.0, 1.0);
            let card_rect = egui::Rect::from_center_size(
                rect.center() + Vec2::new(0.0, -2.0 * bounce),
                Vec2::new(rect.width(), rect.height() * scale_y),
            );
            ui.painter().rect_filled(card_rect, 10.0, fill);
            ui.painter().rect_stroke(
                card_rect,
                10.0,
                Stroke::new(1.0_f32, p.border),
                egui::StrokeKind::Inside,
            );
            let indicator = egui::pos2(rect.right() - 17.0, rect.top() + 16.0);
            ui.painter().circle_stroke(
                indicator,
                6.0,
                Stroke::new(1.2_f32, mix_color(p.muted, p.accent, selected_progress)),
            );
            if selected_progress > 0.01 {
                ui.painter()
                    .circle_filled(indicator, 3.0 * selected_progress, p.accent);
            }
            ui.painter().text(
                rect.left_top() + Vec2::new(13.0, 22.0),
                egui::Align2::LEFT_CENTER,
                profile.title(),
                egui::FontId::proportional(13.0),
                p.text,
            );
            ui.painter().text(
                rect.left_bottom() + Vec2::new(13.0, -15.0),
                egui::Align2::LEFT_CENTER,
                profile_format(profile),
                egui::FontId::proportional(11.0),
                p.muted,
            );
            if response.clicked() {
                *selected = profile;
            }
            ui.add_space(3.0);
        }
    });
    ui.add_space(5.0);
    ui.label(
        RichText::new((*selected).description())
            .size(12.0)
            .color(p.muted),
    );
}

fn processing_section(
    ui: &mut egui::Ui,
    p: &Palette,
    selected: &mut Acceleration,
    hardware: &hardware::HardwareInfo,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Processamento")
                    .size(15.0)
                    .strong()
                    .color(p.text),
            );
            let gpu = hardware
                .gpu_name
                .as_deref()
                .unwrap_or("GPU não identificada");
            let summary = if !hardware.ffmpeg_available {
                "FFmpeg não encontrado · confira a instalação e o PATH".to_owned()
            } else {
                match selected {
                    Acceleration::Automatic if !hardware.gpu_encoders.is_empty() => format!(
                        "Automático · {} · {} codificadores GPU",
                        gpu,
                        hardware.gpu_encoders.len()
                    ),
                    Acceleration::Automatic if hardware.gpu_name.is_some() => {
                        format!("Automático · {gpu} detectada · codificação GPU indisponível")
                    }
                    Acceleration::Automatic => {
                        "Automático · CPU disponível · GPU não identificada".into()
                    }
                    Acceleration::Gpu
                        if hardware.gpu_encoders.is_empty() && hardware.gpu_name.is_some() =>
                    {
                        format!("GPU detectada: {gpu} · codificador FFmpeg indisponível")
                    }
                    Acceleration::Gpu if hardware.gpu_encoders.is_empty() => {
                        "GPU · Nenhum adaptador ou codificador compatível detectado".into()
                    }
                    Acceleration::Gpu => format!("GPU · {gpu} · Codificadores detectados"),
                    Acceleration::Cpu => "CPU · Processador".into(),
                }
            };
            ui.label(RichText::new(summary).size(12.0).color(p.muted));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            segmented(ui, p, selected);
        });
    });
}

fn segmented(ui: &mut egui::Ui, p: &Palette, selected: &mut Acceleration) {
    card(ui, p, |ui| {
        let mut entries = Vec::new();
        ui.horizontal(|ui| {
            for (mode, label) in [
                (Acceleration::Cpu, "CPU"),
                (Acceleration::Gpu, "GPU"),
                (Acceleration::Automatic, "Automático"),
            ] {
                let active = *selected == mode;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(83.0, 31.0), Sense::click());
                let selected_t = spring_bool(ui.ctx(), response.id.with("selected"), active, 0.22);
                let hover_t = spring_bool(
                    ui.ctx(),
                    response.id.with("hover"),
                    response.hovered(),
                    0.14,
                );
                entries.push((mode, label, rect, response, selected_t, hover_t));
            }
        });
        let selected_index = match selected {
            Acceleration::Cpu => 0,
            Acceleration::Gpu => 1,
            Acceleration::Automatic => 2,
        };
        let slider_position = spring_index(
            ui.ctx(),
            ui.id().with("acceleration_slider"),
            selected_index,
            0.48,
        );
        for (_, _, rect, response, _, hover_t) in &entries {
            if response.hovered() {
                ui.painter().rect_filled(
                    *rect,
                    7.0,
                    p.raised.gamma_multiply(0.45 * hover_t.clamp(0.0, 1.0)),
                );
            }
        }
        ui.painter().rect_filled(
            slider_rect(
                &entries.iter().map(|entry| entry.2).collect::<Vec<_>>(),
                slider_position,
            ),
            7.0,
            p.raised,
        );
        for (mode, label, rect, response, selected_t, _) in entries {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(12.0),
                mix_color(p.muted, p.text, selected_t),
            );
            if response.clicked() {
                *selected = mode;
            }
        }
    });
}

fn output_section(ui: &mut egui::Ui, p: &Palette, path: Option<&PathBuf>) -> bool {
    let mut change = false;
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            folder_icon(ui, p);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Salvar arquivos em")
                        .size(12.0)
                        .color(p.muted),
                );
                ui.label(
                    RichText::new(
                        path.map(|p| p.display().to_string())
                            .unwrap_or_else(|| "Mesma pasta do arquivo original".into()),
                    )
                    .strong()
                    .color(p.text),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                change = quiet_button(ui, p, "Alterar local…").clicked();
            });
        });
    });
    change
}

fn advanced_section(
    ui: &mut egui::Ui,
    p: &Palette,
    open: &mut bool,
    options: &mut AdvancedOptions,
    hardware: &hardware::HardwareInfo,
) {
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Configurações avançadas")
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new("Ajustes técnicos opcionais")
                        .size(12.0)
                        .color(p.muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if disclosure_button(ui, p, *open).clicked() {
                    *open = !*open;
                }
            });
        });
        if *open {
            ui.add_space(13.0);
            let column_count = if ui.available_width() < 760.0 { 2 } else { 4 };
            egui::Grid::new("advanced_options_grid")
                .num_columns(column_count)
                .spacing(Vec2::new(18.0, 12.0))
                .show(ui, |ui| {
                    advanced_choice(
                        ui,
                        p,
                        "Contêiner",
                        &mut options.container,
                        &["Automático", "MP4", "MOV", "MXF", "WebM"],
                    );
                    advanced_choice(
                        ui,
                        p,
                        "Codec de vídeo",
                        &mut options.video_codec,
                        &[
                            "Automático",
                            "H.264",
                            "H.265 / HEVC",
                            "AV1",
                            "ProRes",
                            "DNxHR",
                        ],
                    );
                    if column_count == 2 {
                        ui.end_row();
                    }
                    advanced_choice(
                        ui,
                        p,
                        "Codec de áudio",
                        &mut options.audio_codec,
                        &["Automático", "AAC", "Opus", "PCM"],
                    );
                    advanced_choice(
                        ui,
                        p,
                        "Qualidade",
                        &mut options.quality,
                        &["Automática", "Alta", "Equilibrada", "Compacta"],
                    );
                    ui.end_row();
                    advanced_choice(
                        ui,
                        p,
                        "Taxa de quadros",
                        &mut options.frame_rate,
                        &["Original", "24 FPS", "25 FPS", "30 FPS", "50 FPS", "60 FPS"],
                    );
                    advanced_choice(
                        ui,
                        p,
                        "Resolução",
                        &mut options.resolution,
                        &[
                            "Original",
                            "3840 × 2160",
                            "2560 × 1440",
                            "1920 × 1080",
                            "1280 × 720",
                        ],
                    );
                    if column_count == 2 {
                        ui.end_row();
                    }
                    advanced_choice(
                        ui,
                        p,
                        "Profundidade de cor",
                        &mut options.bit_depth,
                        &["Automática", "8 bits", "10 bits", "12 bits"],
                    );
                    ui.label(RichText::new("Bitrate").size(12.0).color(p.muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut options.bitrate)
                            .hint_text("Automático")
                            .desired_width(190.0),
                    );
                    ui.end_row();
                });
            ui.add_space(12.0);
            ui.separator();
            ui.label(RichText::new(format!("Diagnóstico · FFmpeg {} · CPU {} · GPU {} · codificadores disponíveis: {}.", if hardware.ffmpeg_available { "encontrado" } else { "não encontrado" }, if hardware.cpu { "disponível" } else { "indisponível" }, hardware.gpu_name.as_deref().unwrap_or("não identificada"), if hardware.gpu_encoders.is_empty() { "nenhum encoder de hardware".to_owned() } else { hardware.gpu_encoders.join(", ") })).size(11.0).color(p.muted));
        }
    });
}

fn advanced_choice(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    value: &mut String,
    choices: &[&str],
) {
    ui.label(RichText::new(label).size(12.0).color(p.muted));
    let selected = if value.is_empty() {
        choices[0]
    } else {
        value.as_str()
    };
    egui::ComboBox::from_id_salt(label)
        .selected_text(selected)
        .width(190.0)
        .show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(value, (*choice).to_owned(), *choice);
            }
        });
}

fn footer(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    p: &Palette,
    queue: &ConversionQueue,
    conversion_running: bool,
    cancellation_requested: bool,
    cancel_conversion: &mut bool,
    notice: &mut Option<(String, bool)>,
) -> bool {
    let mut start = false;
    let ready = queue.items.iter().filter(|item| can_convert(item)).count();
    let analyzing = queue.items.iter().filter(|item| item.state == JobState::Analyzing).count();
    let completed = queue.items.iter().filter(|item| matches!(&item.state, JobState::Complete { .. })).count();
    let failed = queue.items.iter().filter(|item| matches!(&item.state, JobState::Failed(_))).count();
    ui.horizontal_wrapped(|ui| {
        let status = if cancellation_requested {
            "Cancelando a conversão atual e os próximos arquivos da fila.".to_owned()
        } else if conversion_running {
            "Conversão em andamento. O progresso de cada vídeo aparece na fila.".to_owned()
        } else if analyzing > 0 {
            format!("Analisando {analyzing} arquivo(s); a tela continua disponível durante essa etapa.")
        } else if !queue.items.is_empty() {
            format!("{ready} pronto(s) ou para nova tentativa · {completed} concluído(s) · {failed} com erro")
        } else {
            "Seu arquivo original permanece intacto.".to_owned()
        };
        ui.label(RichText::new(status).size(12.0).color(p.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if conversion_running {
                if !cancellation_requested {
                    *cancel_conversion = quiet_button(ui, p, "Cancelar conversão").clicked();
                } else {
                    ui.add_enabled(false, egui::Button::new("Cancelando..."));
                }
            } else {
                let label = if analyzing > 0 {
                    "Aguarde a análise".to_owned()
                } else if ready > 0 {
                    format!("Converter {ready} {}", if ready == 1 { "arquivo" } else { "arquivos" })
                } else {
                    "Converter arquivos".to_owned()
                };
                let enabled = ready > 0 && analyzing == 0;
                start = primary_cta(ui, p, &label, enabled).clicked();
            }
        });
    });
    if let Some((message, is_error)) = notice {
        ui.add_space(10.0);
        ui.label(
            RichText::new(message.as_str())
                .size(12.0)
                .color(if *is_error { p.warning } else { p.good }),
        );
    }
    if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        *notice = None;
    }
    start
}

fn section_title(ui: &mut egui::Ui, p: &Palette, title: &str) {
    ui.label(RichText::new(title).size(15.0).strong().color(p.text));
}
fn folder_icon(ui: &mut egui::Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::hover());
    let folder = egui::Rect::from_min_size(rect.min + Vec2::new(1.0, 5.0), Vec2::new(23.0, 16.0));
    ui.painter()
        .rect_filled(folder, 4.0, p.accent.gamma_multiply(0.15));
    ui.painter().rect_stroke(
        folder,
        4.0,
        Stroke::new(1.4_f32, p.accent),
        egui::StrokeKind::Inside,
    );
    let tab = egui::Rect::from_min_size(rect.min + Vec2::new(3.0, 2.0), Vec2::new(9.0, 5.0));
    ui.painter()
        .rect_filled(tab, 2.0, p.accent.gamma_multiply(0.15));
    ui.painter().rect_stroke(
        tab,
        2.0,
        Stroke::new(1.2_f32, p.accent),
        egui::StrokeKind::Inside,
    );
}
fn card(ui: &mut egui::Ui, p: &Palette, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(13)
        .inner_margin(egui::Margin::symmetric(15, 12))
        .show(ui, add_contents);
}
fn primary_cta(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(182.0, 40.0), sense);
    let hover = spring_bool(
        ui.ctx(),
        response.id.with("hover"),
        enabled && response.hovered(),
        0.16,
    );
    let pressed = spring_bool(
        ui.ctx(),
        response.id.with("pressed"),
        enabled && response.is_pointer_button_down_on(),
        0.12,
    );
    let hover_bounce = (hover - 1.0).max(0.0);
    let press_bounce = (pressed - 1.0).max(0.0);
    let release_pop = if !response.is_pointer_button_down_on() {
        (-pressed).max(0.0)
    } else {
        0.0
    };
    let scale_y =
        1.0 + 0.22 * hover_bounce - 0.035 * pressed - 0.1 * press_bounce + 0.3 * release_pop;
    let face = egui::Rect::from_center_size(
        rect.center() + Vec2::new(0.0, -1.5 * hover_bounce),
        Vec2::new(rect.width(), rect.height() * scale_y),
    );
    let fill = if enabled { p.action } else { p.raised };
    ui.painter().rect_filled(face, 8.0, fill);
    ui.painter().text(
        face.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        if enabled { Color32::WHITE } else { p.muted },
    );
    response
}
fn quiet_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    let width = (text.chars().count() as f32 * 7.0 + 24.0).max(58.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let hover = spring_bool(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        0.14,
    );
    ui.painter()
        .rect_filled(rect, 7.0, p.raised.gamma_multiply(hover.clamp(0.0, 1.0)));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(12.0),
        mix_color(p.muted, p.accent, hover),
    );
    response
}

fn disclosure_button(ui: &mut egui::Ui, p: &Palette, open: bool) -> egui::Response {
    let label = if open { "Recolher" } else { "Personalizar" };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(112.0, 30.0), Sense::click());
    let hover = spring_bool(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        0.14,
    );
    let reveal = spring_bool(ui.ctx(), response.id.with("open"), open, 0.24);
    ui.painter()
        .rect_filled(rect, 7.0, p.raised.gamma_multiply(hover.clamp(0.0, 1.0)));
    ui.painter().text(
        rect.left_center() + Vec2::new(9.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.0),
        mix_color(p.muted, p.accent, hover),
    );
    let center = rect.right_center() + Vec2::new(-11.0, 0.0);
    let y = egui::lerp(-2.0_f32..=2.0_f32, reveal);
    ui.painter().line_segment(
        [
            center + Vec2::new(-3.0, y - 1.5),
            center + Vec2::new(0.0, y + 1.5),
        ],
        Stroke::new(1.2_f32, p.muted),
    );
    ui.painter().line_segment(
        [
            center + Vec2::new(0.0, y + 1.5),
            center + Vec2::new(3.0, y - 1.5),
        ],
        Stroke::new(1.2_f32, p.muted),
    );
    response
}

fn theme_selector(ui: &mut egui::Ui, p: &Palette, selected: &mut ThemeChoice) {
    let modes = [
        (ThemeChoice::Dark, "Escuro"),
        (ThemeChoice::Light, "Claro"),
        (ThemeChoice::System, "Auto"),
    ];
    let width = 58.0;
    egui::Frame::new()
        .fill(p.raised)
        .corner_radius(8)
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            let mut entries = Vec::new();
            ui.horizontal(|ui| {
                for (mode, label) in modes {
                    let active = *selected == mode;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, 27.0), Sense::click());
                    let progress = ui.ctx().animate_bool_with_time_and_easing(
                        response.id.with("active_color"),
                        active,
                        0.2,
                        smoothstep,
                    );
                    let hover = spring_bool(
                        ui.ctx(),
                        response.id.with("hover"),
                        response.hovered(),
                        0.14,
                    );
                    entries.push((mode, label, rect, response, progress, hover));
                }
            });
            let selected_index = match selected {
                ThemeChoice::Dark => 0,
                ThemeChoice::Light => 1,
                ThemeChoice::System => 2,
            };
            let slider_position = spring_index(
                ui.ctx(),
                ui.id().with("theme_selector_slider"),
                selected_index,
                0.48,
            );
            for (_, _, rect, response, _, hover) in &entries {
                if response.hovered() {
                    ui.painter().rect_filled(
                        *rect,
                        6.0,
                        mix_color(p.raised, p.background, 0.5 * hover.clamp(0.0, 1.0)),
                    );
                }
            }
            let rects = entries.iter().map(|entry| entry.2).collect::<Vec<_>>();
            ui.painter()
                .rect_filled(slider_rect(&rects, slider_position), 6.0, p.surface);
            for (mode, label, rect, response, progress, _) in entries {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(11.0),
                    mix_color(p.muted, p.text, progress),
                );
                if response.clicked() {
                    *selected = mode;
                }
            }
        });
}

fn profile_format(profile: OutputProfile) -> &'static str {
    match profile {
        OutputProfile::UniversalMp4 => "MP4 · H.264 + AAC",
        OutputProfile::EditingProres => "MOV · ProRes",
        OutputProfile::ArchiveHevc => "MP4 · HEVC",
        OutputProfile::WebmAv1 => "WebM · AV1",
    }
}
fn state_label(state: &JobState) -> String {
    match state {
        JobState::Ready => "Pronto".into(),
        JobState::Analyzing => "Analisando".into(),
        JobState::Queued => "Na fila".into(),
        JobState::Converting { percent, .. } => match percent {
            Some(percent) => format!("Convertendo · {:.0}%", *percent * 100.0),
            None => "Convertendo".into(),
        },
        JobState::Complete { .. } => "Concluído".into(),
        JobState::Cancelled => "Cancelado".into(),
        JobState::Failed(_) => "Requer atenção".into(),
    }
}

fn can_convert(item: &QueueItem) -> bool {
    item.state == JobState::Ready
        || (item.info.is_some()
            && matches!(&item.state, JobState::Failed(_) | JobState::Cancelled))
}

fn state_color(state: &JobState, p: &Palette) -> Color32 {
    match state {
        JobState::Ready | JobState::Complete { .. } => p.good,
        JobState::Failed(_) => p.warning,
        JobState::Converting { .. } => p.accent,
        _ => p.muted,
    }
}
fn apply_theme(ctx: &egui::Context, theme: ThemeChoice) {
    ctx.set_theme(match theme {
        ThemeChoice::System => egui::ThemePreference::System,
        ThemeChoice::Light => egui::ThemePreference::Light,
        ThemeChoice::Dark => egui::ThemePreference::Dark,
    });
}
fn set_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(9.0, 7.0);
        style.visuals.widgets.noninteractive.corner_radius = 8.into();
        style.visuals.widgets.inactive.corner_radius = 8.into();
        style.visuals.widgets.hovered.corner_radius = 8.into();
        style.visuals.widgets.active.corner_radius = 8.into();
    });
}
