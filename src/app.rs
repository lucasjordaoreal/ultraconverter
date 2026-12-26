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
    media_probe::{self, MediaInfo, format_duration, format_size},
    profiles::OutputProfile,
    queue::{ConversionQueue, JobState, QueueItem},
    settings::Settings,
};

const APPLE_BLUE: Color32 = Color32::from_rgb(0, 174, 237);
const SPACE_1: f32 = 4.0;
const SPACE_2: f32 = 8.0;
const SPACE_3: f32 = 12.0;
const CONTROL_HEIGHT: f32 = 40.0;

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
        output: PathBuf,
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
    selection: Color32,
    hover: Color32,
    good: Color32,
    warning: Color32,
    action_yellow: Color32,
}

impl Palette {
    const fn new() -> Self {
        Self {
            background: Color32::from_rgb(245, 245, 245),
            surface: Color32::from_rgb(237, 237, 237),
            raised: Color32::from_rgb(226, 226, 226),
            text: Color32::from_rgb(18, 18, 18),
            muted: Color32::from_rgb(112, 112, 112),
            border: Color32::from_rgb(214, 214, 214),
            accent: APPLE_BLUE,
            selection: Color32::from_rgb(230, 241, 255),
            hover: Color32::from_rgb(241, 247, 255),
            good: Color32::from_rgb(52, 199, 89),
            warning: Color32::from_rgb(255, 59, 48),
            action_yellow: Color32::from_rgb(255, 204, 0),
        }
    }
}

pub struct UltraConverterApp {
    queue: ConversionQueue,
    settings: Settings,
    profile: OutputProfile,
    acceleration: Acceleration,
    advanced_open: bool,
    advanced: AdvancedOptions,
    queue_manager_open: bool,
    queue_page: usize,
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
        set_style(&cc.egui_ctx);
        let (event_tx, event_rx) = mpsc::channel();
        Self {
            queue: ConversionQueue::default(),
            settings,
            profile: OutputProfile::UniversalMp4,
            acceleration: Acceleration::Automatic,
            advanced_open: false,
            advanced: AdvancedOptions::default(),
            queue_manager_open: false,
            queue_page: 0,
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
                if sender
                    .send(AppEvent::AnalysisFinished { id, result })
                    .is_err()
                {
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
            output.set_extension(if self.profile == OutputProfile::AudioMp3 {
                self.profile.extension()
            } else {
                match self.advanced.container.as_str() {
                    "MP4" => "mp4",
                    "MOV" => "mov",
                    "MXF" => "mxf",
                    "WebM" => "webm",
                    _ => self.profile.extension(),
                }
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
            if let Some(queue_item) = self
                .queue
                .items
                .iter_mut()
                .find(|queued| queued.id == item.id)
            {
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
        self.notice = Some((
            format!("Conversão iniciada para {} arquivo(s).", requests.len()),
            false,
        ));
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
                        output: request.output.clone(),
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
                            output: request.output.clone(),
                            result: Ok(result),
                        });
                    }
                    Err(ConversionError::Cancelled) => {
                        let _ = sender.send(AppEvent::ConversionCancelled { id });
                    }
                    Err(error) => {
                        let _ = sender.send(AppEvent::ConversionFinished {
                            id,
                            output: request.output.clone(),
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
                            total_seconds: item
                                .info
                                .as_ref()
                                .and_then(|info| info.duration_seconds),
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
                AppEvent::ConversionFinished { id, output, result } => {
                    match &result {
                        Ok(_) => self.batch_completed += 1,
                        Err(_) => self.batch_failed += 1,
                    }
                    if let Some(item) = self.queue.items.iter_mut().find(|item| item.id == id) {
                        let file_name =
                            item.input.file_name().unwrap_or_default().to_string_lossy();
                        match result {
                            Ok(result) => {
                                let message = if result.used_cpu_fallback {
                                    format!(
                                        "{file_name}: concluído pela CPU ({}) após tentar a GPU.",
                                        result.video_encoder
                                    )
                                } else {
                                    format!(
                                        "{file_name}: conversão concluída com {}.",
                                        result.video_encoder
                                    )
                                };
                                item.state = JobState::Complete {
                                    output,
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
                                format!(
                                    "Lote interrompido: {completed} concluído(s), {failed} com erro, {cancelled} cancelado(s)."
                                )
                            } else {
                                format!(
                                    "Lote finalizado: {completed} concluído(s), {failed} com erro."
                                )
                            },
                            failed > 0,
                        ));
                    }
                }
            }
        }
    }
}

include!("app_ui.rs");
