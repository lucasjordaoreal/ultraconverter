use eframe::egui::{self, Color32, RichText, Vec2};

use crate::{
    conversion::{ConversionRequest, FfmpegEngine, MediaEngine},
    hardware::{self, Acceleration},
    media_probe::{format_duration, format_size},
    profiles::OutputProfile,
    queue::{ConversionQueue, JobState},
    settings::Settings,
};

const BG: Color32 = Color32::from_rgb(17, 19, 24);
const PANEL: Color32 = Color32::from_rgb(26, 29, 36);
const MUTED: Color32 = Color32::from_rgb(148, 155, 168);
const ACCENT: Color32 = Color32::from_rgb(139, 122, 255);

pub struct UltraConverterApp {
    queue: ConversionQueue,
    settings: Settings,
    profile: OutputProfile,
    acceleration: Acceleration,
    notice: Option<String>,
    hardware: hardware::HardwareInfo,
}

impl UltraConverterApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        set_style(&cc.egui_ctx);
        Self {
            queue: ConversionQueue::default(),
            settings: Settings::load(),
            profile: OutputProfile::UniversalMp4,
            acceleration: Acceleration::Automatic,
            notice: None,
            hardware: hardware::detect(),
        }
    }

    fn add_files(&mut self) {
        if let Some(paths) = rfd::FileDialog::new().set_title("Adicionar arquivos de mídia")
            .add_filter("Vídeos", &["mp4", "mov", "mkv", "avi", "webm", "m4v", "mxf"])
            .add_filter("Todos os arquivos", &["*"]).pick_files() {
            self.queue.add(paths);
            self.queue.analyze_pending();
        }
    }

    fn output_dir(&mut self) {
        if let Some(path) = rfd::FileDialog::new().set_title("Escolher pasta de saída").pick_folder() {
            self.settings.output_dir = Some(path);
            self.settings.save();
        }
    }

    fn start(&mut self) {
        let Some(item) = self.queue.items.iter_mut().find(|i| i.state == JobState::Ready) else {
            self.notice = Some("Adicione um arquivo válido para continuar.".into());
            return;
        };
        let output_dir = self.settings.output_dir.clone().unwrap_or_else(|| item.input.parent().unwrap_or(std::path::Path::new(".")).to_owned());
        let mut output = output_dir.join(item.input.file_stem().unwrap_or_default());
        output.set_extension(self.profile.extension());
        if output.exists() && !self.settings.overwrite {
            self.notice = Some(format!("O arquivo {} já existe. Escolha outra pasta para evitar sobrescrever.", output.display()));
            return;
        }
        let request = ConversionRequest { input: item.input.clone(), output, profile: self.profile, acceleration: self.acceleration };
        match FfmpegEngine.convert(&request) {
            Ok(()) => { item.state = JobState::Completed; self.notice = Some("Conversão concluída.".into()); }
            Err(error) => { item.state = JobState::Failed(error.to_string()); self.notice = Some(error.to_string()); }
        }
    }
}

impl eframe::App for UltraConverterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(28))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("ULTRA CONVERTER").size(12.0).strong().color(ACCENT));
                    ui.add_space(5.0);
                    ui.label(RichText::new("Seus arquivos, prontos para qualquer lugar.").size(25.0).strong().color(Color32::WHITE));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(ui, "+  Adicionar arquivos").clicked() { self.add_files(); }
                });
            });
            ui.add_space(24.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("FILA DE CONVERSÃO").size(11.0).strong().color(MUTED));
                ui.label(RichText::new(format!("{} arquivos", self.queue.items.len())).size(12.0).color(MUTED));
            });
            ui.add_space(10.0);
            egui::Frame::new().fill(PANEL).corner_radius(14).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                if self.queue.items.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(34.0);
                        ui.label(RichText::new("＋").size(28.0).color(ACCENT));
                        ui.add_space(8.0);
                        ui.label(RichText::new("Arraste seus vídeos para começar").size(16.0).strong().color(Color32::WHITE));
                        ui.label(RichText::new("ou selecione arquivos do seu computador").size(13.0).color(MUTED));
                        ui.add_space(24.0);
                    });
                } else {
                    let mut remove_id = None;
                    for item in &self.queue.items {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("▣").size(21.0).color(ACCENT));
                            ui.vertical(|ui| {
                                ui.label(RichText::new(item.input.file_name().unwrap_or_default().to_string_lossy()).strong().color(Color32::WHITE));
                                let details = item.info.as_ref().map(|m| format!("{} · {} · {}", m.container.to_uppercase(), format_duration(m.duration_seconds), format_size(m.size_bytes)))
                                    .unwrap_or_else(|| "Analisando mídia…".into());
                                ui.label(RichText::new(details).size(12.0).color(MUTED));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Remover").clicked() { remove_id = Some(item.id); }
                                ui.label(RichText::new(state_label(&item.state)).size(12.0).color(state_color(&item.state)));
                            });
                        });
                        ui.add_space(10.0);
                        ui.separator();
                    }
                    if let Some(id) = remove_id { self.queue.remove(id); }
                    ui.horizontal(|ui| {
                        if ui.button("+ Adicionar mais").clicked() { self.add_files(); }
                        if ui.button("Limpar fila").clicked() { self.queue.items.clear(); }
                    });
                }
            });

            ui.add_space(20.0);
            ui.label(RichText::new("FORMATO DE SAÍDA").size(11.0).strong().color(MUTED));
            ui.add_space(9.0);
            ui.horizontal_wrapped(|ui| {
                for profile in OutputProfile::ALL {
                    let selected = self.profile == profile;
                    let button = egui::Button::new(RichText::new(profile.title()).size(13.0).color(if selected { Color32::WHITE } else { MUTED }))
                        .fill(if selected { ACCENT.gamma_multiply(0.32) } else { PANEL })
                        .stroke(egui::Stroke::new(1.0_f32, if selected { ACCENT } else { PANEL }))
                        .corner_radius(9).min_size(Vec2::new(135.0, 38.0));
                    if ui.add(button).clicked() { self.profile = profile; }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(self.profile.description()).size(12.0).color(MUTED));

            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Processamento").color(Color32::WHITE));
                egui::ComboBox::from_id_salt("acceleration").selected_text(match self.acceleration {
                    Acceleration::Automatic => "Automático", Acceleration::Gpu => "GPU", Acceleration::Cpu => "CPU",
                }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.acceleration, Acceleration::Automatic, "Automático");
                    ui.selectable_value(&mut self.acceleration, Acceleration::Gpu, "GPU");
                    ui.selectable_value(&mut self.acceleration, Acceleration::Cpu, "CPU");
                });
                let cpu_status = if self.hardware.cpu { "CPU disponível" } else { "CPU indisponível" };
                let hardware_status = if self.hardware.gpu_encoders.is_empty() {
                    format!("{cpu_status} · codificadores de GPU não encontrados")
                } else {
                    format!("{cpu_status} e {} codificadores de GPU encontrados", self.hardware.gpu_encoders.len())
                };
                ui.label(RichText::new(hardware_status).size(12.0).color(MUTED));
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Salvar em").color(Color32::WHITE));
                let dir = self.settings.output_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Mesma pasta do arquivo original".into());
                ui.label(RichText::new(dir).size(12.0).color(MUTED));
                if ui.button("Escolher pasta…").clicked() { self.output_dir(); }
            });

            ui.add_space(20.0);
            ui.separator();
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Motor de mídia via bibliotecas FFmpeg nativas").size(12.0).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(ui, "Converter arquivos").clicked() { self.start(); }
                });
            });
            if let Some(message) = &self.notice {
                ui.add_space(9.0);
                ui.label(RichText::new(message).size(12.0).color(Color32::from_rgb(255, 190, 120)));
            }
        });
    }
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(ACCENT).corner_radius(9).min_size(Vec2::new(150.0, 40.0)))
}
fn state_label(state: &JobState) -> &str { match state {
    JobState::Ready => "Pronto", JobState::Analyzing => "Analisando",
    JobState::Completed => "Concluído", JobState::Failed(_) => "Falha",
}}
fn state_color(state: &JobState) -> Color32 { match state {
    JobState::Ready => Color32::from_rgb(124, 201, 154), JobState::Completed => Color32::from_rgb(124, 201, 154),
    JobState::Failed(_) => Color32::from_rgb(255, 150, 140), _ => MUTED,
}}
fn set_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals.dark_mode = true;
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    ctx.set_style(style);
}
