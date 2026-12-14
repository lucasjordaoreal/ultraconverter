use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Vec2};

use crate::{
    conversion::{AdvancedOptions, ConversionRequest, FfmpegEngine, MediaEngine},
    hardware::{self, Acceleration},
    media_probe::{format_duration, format_size},
    profiles::OutputProfile,
    queue::{ConversionQueue, JobState},
    settings::{Settings, ThemeChoice},
};

const ACCENT: Color32 = Color32::from_rgb(108, 91, 214);
const ACCENT_DARK: Color32 = Color32::from_rgb(171, 157, 255);

#[derive(Clone, Copy)]
struct Palette {
    background: Color32,
    surface: Color32,
    raised: Color32,
    text: Color32,
    muted: Color32,
    border: Color32,
    accent: Color32,
    good: Color32,
    warning: Color32,
}

impl Palette {
    fn from_ctx(ctx: &egui::Context) -> Self {
        if ctx.style().visuals.dark_mode {
            Self {
                background: Color32::from_rgb(25, 27, 33),
                surface: Color32::from_rgb(33, 36, 44),
                raised: Color32::from_rgb(42, 45, 54),
                text: Color32::from_rgb(239, 240, 244),
                muted: Color32::from_rgb(161, 166, 178),
                border: Color32::from_rgb(57, 60, 70),
                accent: ACCENT_DARK,
                good: Color32::from_rgb(113, 190, 143),
                warning: Color32::from_rgb(235, 172, 97),
            }
        } else {
            Self {
                background: Color32::from_rgb(246, 247, 250),
                surface: Color32::WHITE,
                raised: Color32::from_rgb(238, 239, 244),
                text: Color32::from_rgb(35, 37, 44),
                muted: Color32::from_rgb(105, 109, 121),
                border: Color32::from_rgb(225, 226, 233),
                accent: ACCENT,
                good: Color32::from_rgb(49, 137, 82),
                warning: Color32::from_rgb(164, 100, 32),
            }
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
    notice: Option<(String, bool)>,
    hardware: hardware::HardwareInfo,
}

impl UltraConverterApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        apply_theme(&cc.egui_ctx, settings.theme);
        set_style(&cc.egui_ctx);
        Self {
            queue: ConversionQueue::default(),
            settings,
            profile: OutputProfile::UniversalMp4,
            acceleration: Acceleration::Automatic,
            advanced_open: false,
            advanced: AdvancedOptions::default(),
            notice: None,
            hardware: hardware::detect(),
        }
    }

    fn add_files(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.queue.add(paths);
        self.queue.analyze_pending();
    }

    fn choose_files(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title("Adicionar arquivos de mídia")
            .add_filter(
                "Vídeos",
                &["mp4", "mov", "mkv", "avi", "webm", "m4v", "mxf"],
            )
            .add_filter("Todos os arquivos", &["*"])
            .pick_files()
        {
            self.add_files(paths);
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

    fn start(&mut self) {
        let Some(item) = self
            .queue
            .items
            .iter()
            .find(|item| item.state == JobState::Ready)
            .cloned()
        else {
            self.notice = Some(("O motor de conversão ainda não está disponível para estes arquivos. Consulte Diagnóstico nas configurações avançadas.".into(), true));
            return;
        };
        let output_dir = self.settings.output_dir.clone().unwrap_or_else(|| {
            item.input
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .to_owned()
        });
        let mut output = output_dir.join(item.input.file_stem().unwrap_or_default());
        output.set_extension(self.profile.extension());
        if output.exists() && !self.settings.overwrite {
            self.notice = Some((
                format!(
                    "O destino {} já existe. Escolha outra pasta para evitar sobrescrever.",
                    output.display()
                ),
                true,
            ));
            return;
        }
        let request = ConversionRequest {
            input: item.input,
            output,
            profile: self.profile,
            acceleration: self.acceleration,
            advanced: self.advanced.clone(),
        };
        match FfmpegEngine.convert(&request) {
            Ok(()) => self.notice = Some(("Conversão concluída.".into(), false)),
            Err(error) => self.notice = Some((error.to_string(), true)),
        }
    }
}

impl eframe::App for UltraConverterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() {
            self.add_files(dropped);
            self.notice = None;
        }
        let p = Palette::from_ctx(ctx);
        let mut choose_files = false;
        let mut choose_output = false;
        let mut start_conversion = false;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(egui::Margin::symmetric(34, 25)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        choose_files |= header(ui, ctx, &p, &mut self.settings);
                        ui.add_space(24.0);
                        choose_files |= queue_section(ui, &p, &mut self.queue);
                        ui.add_space(22.0);
                        profiles_section(ui, &p, &mut self.profile);
                        ui.add_space(18.0);
                        processing_section(ui, &p, &mut self.acceleration, &self.hardware);
                        ui.add_space(12.0);
                        choose_output |= output_section(ui, &p, self.settings.output_dir.as_ref());
                        ui.add_space(12.0);
                        advanced_section(
                            ui,
                            &p,
                            &mut self.advanced_open,
                            &mut self.advanced,
                            &self.hardware,
                        );
                        ui.add_space(20.0);
                        start_conversion |= footer(ui, ctx, &p, &self.queue, &mut self.notice);
                    });
            });

        if choose_files {
            self.choose_files();
        }
        if choose_output {
            self.choose_output_dir();
        }
        if start_conversion {
            self.start();
        }

        if !ctx.input(|input| input.raw.hovered_files.is_empty()) {
            let rect =
                ctx.input(|input| input.viewport().inner_rect.unwrap_or(egui::Rect::NOTHING));
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            painter.rect_filled(rect, 0, p.accent.gamma_multiply(0.12));
            painter.rect_stroke(
                rect.shrink(10.0),
                18,
                Stroke::new(2.0_f32, p.accent),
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

fn header(ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette, settings: &mut Settings) -> bool {
    let mut add_files = false;
    ui.horizontal_wrapped(|ui| {
        let (logo, _) = ui.allocate_exact_size(Vec2::new(38.0, 38.0), Sense::hover());
        ui.painter()
            .rect_filled(logo, 11.0, p.accent.gamma_multiply(0.16));
        ui.painter().text(
            logo.center(),
            egui::Align2::CENTER_CENTER,
            "U",
            egui::FontId::proportional(21.0),
            p.accent,
        );
        ui.vertical(|ui| {
            ui.label(
                RichText::new("ULTRACONVERTER")
                    .size(11.0)
                    .strong()
                    .color(p.accent),
            );
            ui.label(
                RichText::new("Mídia pronta para qualquer fluxo.")
                    .size(24.0)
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
            ui.add_space(10.0);
            add_files = add_files_button(ui, p).clicked();
        });
    });
    ui.add_space(7.0);
    ui.label(
        RichText::new("Converta vídeos com recomendações simples e controle quando precisar.")
            .size(14.0)
            .color(p.muted),
    );
    add_files
}

fn queue_section(ui: &mut egui::Ui, p: &Palette, queue: &mut ConversionQueue) -> bool {
    let count = queue.items.len();
    let mut add_files = false;
    ui.horizontal(|ui| {
        section_title(ui, p, "ARQUIVOS");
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
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 175.0), Sense::click());
        let fill = if response.hovered() {
            p.raised
        } else {
            p.surface
        };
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
            .max_height(245.0)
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
                                let size = std::fs::metadata(&item.input)
                                    .map(|m| format_size(m.len()))
                                    .unwrap_or_else(|_| "—".into());
                                format!("{ext} · {size}")
                            };
                            ui.label(RichText::new(details).size(12.0).color(p.muted));
                            if let JobState::Failed(error) = &item.state {
                                ui.label(RichText::new(error).size(11.0).color(p.warning));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if quiet_button(ui, p, "Remover").clicked() {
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
                if quiet_button(ui, p, "Limpar fila").clicked() {
                    queue.items.clear();
                }
            });
        });
    });
    add_files
}

fn profiles_section(ui: &mut egui::Ui, p: &Palette, selected: &mut OutputProfile) {
    section_title(ui, p, "O QUE VOCÊ PRECISA?");
    ui.add_space(9.0);
    let width = ((ui.available_width() - 60.0) / 4.0).max(150.0);
    ui.horizontal_wrapped(|ui| {
        for profile in OutputProfile::ALL {
            let is_selected = *selected == profile;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 64.0), Sense::click());
            let fill = if response.hovered() {
                p.raised
            } else {
                p.surface
            };
            ui.painter().rect_filled(rect, 10.0, fill);
            ui.painter().rect_stroke(
                rect,
                10.0,
                Stroke::new(1.0_f32, p.border),
                egui::StrokeKind::Inside,
            );
            let indicator = egui::pos2(rect.right() - 17.0, rect.top() + 16.0);
            ui.painter().circle_stroke(
                indicator,
                6.0,
                Stroke::new(1.2_f32, if is_selected { p.accent } else { p.muted }),
            );
            if is_selected {
                ui.painter().circle_filled(indicator, 3.0, p.accent);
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
            ui.label(RichText::new("Processamento").strong().color(p.text));
            let summary = match selected {
                Acceleration::Automatic if !hardware.gpu_encoders.is_empty() => format!(
                    "Automático · {} codificadores GPU",
                    hardware.gpu_encoders.len()
                ),
                Acceleration::Automatic => "Automático · CPU disponível".into(),
                Acceleration::Gpu if hardware.gpu_encoders.is_empty() => {
                    "GPU · Nenhum codificador compatível detectado".into()
                }
                Acceleration::Gpu => "GPU · Codificadores detectados".into(),
                Acceleration::Cpu => "CPU · Processador".into(),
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
        ui.horizontal(|ui| {
            for (mode, label) in [
                (Acceleration::Cpu, "CPU"),
                (Acceleration::Gpu, "GPU"),
                (Acceleration::Automatic, "Automático"),
            ] {
                let active = *selected == mode;
                let button = egui::Button::new(RichText::new(label).size(12.0).color(if active {
                    p.text
                } else {
                    p.muted
                }))
                .fill(if active { p.raised } else { p.surface })
                .stroke(Stroke::NONE)
                .corner_radius(7)
                .min_size(Vec2::new(83.0, 31.0));
                if ui.add(button).clicked() {
                    *selected = mode;
                }
            }
        });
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
                if quiet_button(
                    ui,
                    p,
                    if *open {
                        "Recolher  ▴"
                    } else {
                        "Personalizar  ▾"
                    },
                )
                .clicked()
                {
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
                    ui.end_row();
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
                    ui.end_row();
                    advanced_choice(
                        ui,
                        p,
                        "Codec de áudio",
                        &mut options.audio_codec,
                        &["Automático", "AAC", "Opus", "PCM"],
                    );
                    ui.end_row();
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
                    ui.end_row();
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
                    ui.end_row();
                    advanced_choice(
                        ui,
                        p,
                        "Profundidade de cor",
                        &mut options.bit_depth,
                        &["Automática", "8 bits", "10 bits", "12 bits"],
                    );
                    ui.end_row();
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
            ui.label(RichText::new(format!("Diagnóstico · CPU {} · {} codificadores GPU encontrados. A compatibilidade final depende dos codecs de cada arquivo.", if hardware.cpu { "disponível" } else { "indisponível" }, hardware.gpu_encoders.len())).size(11.0).color(p.muted));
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
    notice: &mut Option<(String, bool)>,
) -> bool {
    let mut start = false;
    ui.horizontal(|ui| {
        let ready = queue
            .items
            .iter()
            .filter(|i| i.state == JobState::Ready)
            .count();
        ui.label(
            RichText::new("Seu arquivo original permanece intacto.")
                .size(12.0)
                .color(p.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let count = queue.items.len();
            let label = if count == 0 {
                "Converter arquivos".into()
            } else {
                format!(
                    "Converter {count} {}",
                    if count == 1 { "arquivo" } else { "arquivos" }
                )
            };
            let enabled = count > 0;
            let button = primary_button_widget(p, &label);
            start = ui.add_enabled(enabled, button).clicked();
            if count > 0 && ready == 0 {
                ui.label(
                    RichText::new("Aguardando mecanismo de mídia")
                        .size(11.0)
                        .color(p.warning),
                );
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
    ui.label(RichText::new(title).size(11.0).strong().color(p.muted));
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
fn primary_button_widget(p: &Palette, text: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_owned())
            .strong()
            .color(Color32::WHITE),
    )
    .fill(p.accent)
    .corner_radius(9)
    .min_size(Vec2::new(182.0, 40.0))
}
fn quiet_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    let width = (text.chars().count() as f32 * 7.0 + 24.0).max(58.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 7.0, p.raised);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(12.0),
        if response.hovered() {
            p.accent
        } else {
            p.muted
        },
    );
    response
}

fn add_files_button(ui: &mut egui::Ui, p: &Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(166.0, 38.0), Sense::click());
    ui.painter().rect_filled(
        rect,
        8.0,
        if response.hovered() {
            p.raised
        } else {
            p.surface
        },
    );
    ui.painter().rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0_f32, p.border),
        egui::StrokeKind::Inside,
    );
    let center = rect.left_center() + Vec2::new(18.0, 0.0);
    ui.painter().circle_stroke(
        center,
        7.0,
        Stroke::new(
            1.3_f32,
            if response.hovered() {
                p.accent
            } else {
                p.muted
            },
        ),
    );
    ui.painter().line_segment(
        [center - Vec2::new(3.0, 0.0), center + Vec2::new(3.0, 0.0)],
        Stroke::new(1.2_f32, p.accent),
    );
    ui.painter().line_segment(
        [center - Vec2::new(0.0, 3.0), center + Vec2::new(0.0, 3.0)],
        Stroke::new(1.2_f32, p.accent),
    );
    ui.painter().text(
        rect.left_center() + Vec2::new(33.0, 0.0),
        egui::Align2::LEFT_CENTER,
        "Adicionar arquivos",
        egui::FontId::proportional(13.0),
        p.text,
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
            ui.horizontal(|ui| {
                for (mode, label) in modes {
                    let active = *selected == mode;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, 27.0), Sense::click());
                    if active || response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            6.0,
                            if active { p.surface } else { p.background },
                        );
                    }
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(11.0),
                        if active { p.text } else { p.muted },
                    );
                    if response.clicked() {
                        *selected = mode;
                    }
                }
            });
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
fn state_label(state: &JobState) -> &str {
    match state {
        JobState::Ready => "Pronto",
        JobState::Analyzing => "Analisando",
        JobState::Failed(_) => "Requer atenção",
    }
}
fn state_color(state: &JobState, p: &Palette) -> Color32 {
    match state {
        JobState::Ready => p.good,
        JobState::Failed(_) => p.warning,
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
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(9.0, 7.0);
    style.visuals.widgets.noninteractive.corner_radius = 8.into();
    style.visuals.widgets.inactive.corner_radius = 8.into();
    style.visuals.widgets.hovered.corner_radius = 8.into();
    style.visuals.widgets.active.corner_radius = 8.into();
    ctx.set_style(style);
}
