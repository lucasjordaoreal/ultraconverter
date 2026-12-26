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

        let p = Palette::new();
        let mut choose_files = false;
        let mut choose_output = false;
        let mut start_conversion = false;
        let mut cancel_conversion = false;
        let dragging_files = !ctx.input(|input| input.raw.hovered_files.is_empty());
        let cancellation_requested = self
            .cancellation
            .as_ref()
            .is_some_and(|token| token.load(Ordering::Relaxed));

        egui::TopBottomPanel::bottom("conversion_footer")
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(egui::Margin::symmetric(24, 10)),
            )
            .show(ctx, |ui| {
                let footer_actions = footer(
                    ui,
                    &p,
                    &self.queue,
                    self.settings.output_dir.as_ref(),
                    self.conversion_running,
                    cancellation_requested,
                    self.hardware.ffmpeg_available,
                    &mut self.notice,
                );
                choose_output |= footer_actions.choose_output;
                start_conversion |= footer_actions.start;
                cancel_conversion |= footer_actions.cancel;
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ctx, |ui| {
                choose_files |= queue_section(
                    ui,
                    &p,
                    &mut self.queue,
                    self.conversion_running,
                    dragging_files,
                    &mut self.queue_manager_open,
                    &mut self.notice,
                );
                ui.add_space(18.0);
                profiles_section(ui, &p, &mut self.profile);
                ui.add_space(18.0);
                configuration_section(
                    ui,
                    &p,
                    &mut self.acceleration,
                    &self.hardware,
                    &mut self.advanced_open,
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

        advanced_window(
            ctx,
            &p,
            &mut self.advanced_open,
            &mut self.advanced,
            &mut self.settings,
            &self.hardware,
        );
        queue_manager_window(
            ctx,
            &p,
            &mut self.queue_manager_open,
            &mut self.queue_page,
            &mut self.queue,
            self.conversion_running,
            &mut self.notice,
        );
    }
}

fn queue_section(
    ui: &mut egui::Ui,
    p: &Palette,
    queue: &mut ConversionQueue,
    conversion_running: bool,
    dragging_files: bool,
    queue_manager_open: &mut bool,
    notice: &mut Option<(String, bool)>,
) -> bool {
    let count = queue.items.len();
    let mut clear_queue = false;
    let header_width = ui.available_width();
    let (header_rect, _) = ui.allocate_exact_size(Vec2::new(header_width, 28.0), Sense::hover());
    ui.painter().text(
        header_rect.center(),
        egui::Align2::CENTER_CENTER,
        "Arquivos de origem",
        ui_font("SF Pro Semibold", 16.0),
        p.text,
    );
    if count > 0 {
        if !conversion_running {
            let button_rect = egui::Rect::from_min_size(
                egui::pos2(header_rect.right() - 84.0, header_rect.center().y - 14.0),
                Vec2::new(84.0, 28.0),
            );
            let response = ui.put(
                button_rect,
                egui::Button::new(
                    RichText::new("Limpar fila")
                        .font(ui_font("SF Compact", 12.0))
                        .color(p.muted),
                )
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .frame(false)
                .corner_radius(6)
                .min_size(Vec2::new(72.0, 28.0)),
            );
            animate_button_feedback(ui, p, &response, true, 6);
            clear_queue = response.clicked();
        }
    }
    if clear_queue {
        queue.items.clear();
        return false;
    }
    ui.add_space(SPACE_2);
    let drag_feedback =
        ui.ctx()
            .animate_bool_with_time(egui::Id::new("queue_drag_feedback"), dragging_files, 0.14);

    if queue.items.is_empty() {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 260.0), Sense::click());
        let hover_feedback = ui.ctx().animate_bool_with_time(
            response.id.with("dropzone_hover"),
            response.hovered(),
            0.12,
        );
        let hover_fill = mix_color(p.surface, p.hover, hover_feedback);
        let fill = mix_color(hover_fill, p.selection, drag_feedback);
        ui.painter().rect_filled(rect, 8.0, fill);
        ui.painter().rect_stroke(
            rect,
            8.0,
            Stroke::new(
                1.0_f32,
                mix_color(p.border, p.accent, hover_feedback.max(drag_feedback)),
            ),
            egui::StrokeKind::Inside,
        );
        animate_button_feedback(ui, p, &response, true, 8);
        let icon_center = rect.center_top() + Vec2::new(0.0, 82.0);
        let icon_active = response.hovered() || dragging_files;
        let icon_phase = if icon_active {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
            (ui.ctx().input(|input| input.time) as f32 * 4.0).sin()
        } else {
            0.0
        };
        let arrow_offset = if dragging_files {
            -3.0 + icon_phase * 1.5
        } else if response.hovered() {
            icon_phase * 2.0
        } else {
            0.0
        };
        let icon_stroke = 1.4 + hover_feedback * 0.2 + drag_feedback * 0.25;
        let tray =
            egui::Rect::from_center_size(icon_center + Vec2::new(0.0, 9.0), Vec2::new(34.0, 24.0));
        ui.painter().rect_filled(
            tray,
            4.0,
            mix_color(
                p.surface,
                p.selection,
                (hover_feedback * 0.3 + drag_feedback * 0.55).clamp(0.0, 1.0),
            ),
        );
        ui.painter().rect_stroke(
            tray,
            4.0,
            Stroke::new(icon_stroke, p.accent),
            egui::StrokeKind::Inside,
        );
        ui.painter().line_segment(
            [
                icon_center + Vec2::new(0.0, 4.0 + arrow_offset),
                icon_center + Vec2::new(0.0, -13.0 + arrow_offset),
            ],
            Stroke::new(icon_stroke, p.accent),
        );
        ui.painter().line_segment(
            [
                icon_center + Vec2::new(-5.0, -8.0 + arrow_offset),
                icon_center + Vec2::new(0.0, -13.0 + arrow_offset),
            ],
            Stroke::new(icon_stroke, p.accent),
        );
        ui.painter().line_segment(
            [
                icon_center + Vec2::new(5.0, -8.0 + arrow_offset),
                icon_center + Vec2::new(0.0, -13.0 + arrow_offset),
            ],
            Stroke::new(icon_stroke, p.accent),
        );
        ui.painter().text(
            rect.center_top() + Vec2::new(0.0, 135.0),
            egui::Align2::CENTER_CENTER,
            if dragging_files {
                "Solte os vídeos para adicioná-los"
            } else {
                "Arraste e solte seus vídeos"
            },
            ui_font("SF Pro Semibold", 16.0),
            p.text,
        );
        ui.painter().text(
            rect.center_top() + Vec2::new(0.0, 160.0),
            egui::Align2::CENTER_CENTER,
            "ou clique em qualquer lugar para escolher arquivos",
            ui_font("SF Compact", 12.0),
            p.muted,
        );
        ui.painter().text(
            rect.center_top() + Vec2::new(0.0, 185.0),
            egui::Align2::CENTER_CENTER,
            "MP4  ·  MOV  ·  MKV  ·  AVI  ·  WebM  ·  MXF",
            ui_font("SF Mono", 11.0),
            p.muted,
        );
        return response.clicked();
    }

    let mut remove_id = None;
    let panel_height = 132.0 + (count.min(4) as f32 - 1.0) * 56.0;
    let panel_rect = egui::Rect::from_min_size(
        ui.cursor().min,
        Vec2::new(ui.available_width(), panel_height),
    );
    let panel_response = ui.interact(
        panel_rect,
        egui::Id::new("queue_panel_hover"),
        Sense::hover(),
    );
    let hover_feedback = ui.ctx().animate_bool_with_time(
        panel_response.id.with("hover"),
        panel_response.hovered(),
        0.12,
    );
    let panel_base = mix_color(p.surface, p.hover, hover_feedback);
    let panel_fill = mix_color(panel_base, p.selection, drag_feedback);
    egui::Frame::new()
        .fill(panel_fill)
        .stroke(Stroke::new(
            1.0_f32,
            mix_color(p.border, p.accent, hover_feedback.max(drag_feedback)),
        ))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_min_height(112.0);
            for item in queue.items.iter().take(4) {
                let removable = !conversion_running
                    && !matches!(&item.state, JobState::Queued | JobState::Converting { .. });
                if queue_item_row(ui, p, item, removable, notice) {
                    remove_id = Some(item.id);
                }
                ui.add_space(SPACE_1);
                ui.separator();
            }
            if count > 4 {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("+ {} na fila", count - 4))
                            .font(ui_font("SF Compact", 11.0))
                            .color(p.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if animated_button(
                            ui,
                            p,
                            true,
                            egui::Button::new(
                                RichText::new("Ver fila completa")
                                    .font(ui_font("SF Compact", 11.0))
                                    .color(p.accent),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(118.0, 28.0)),
                            6,
                        )
                        .clicked()
                        {
                            *queue_manager_open = true;
                        }
                    });
                });
            } else {
                ui.label(
                    RichText::new(if dragging_files {
                        "Solte para adicionar à fila"
                    } else {
                        "Arraste mais arquivos para adicioná-los à fila"
                    })
                    .font(ui_font("SF Compact", 11.0))
                    .color(if dragging_files { p.accent } else { p.muted }),
                );
            }
        });
    if let Some(id) = remove_id {
        queue.remove(id);
    }
    false
}

fn queue_item_row(
    ui: &mut egui::Ui,
    p: &Palette,
    item: &QueueItem,
    removable: bool,
    notice: &mut Option<(String, bool)>,
) -> bool {
    let mut remove = false;
    let reveal_id = egui::Id::new(("queue_item_reveal", item.id));
    let now = ui.ctx().input(|input| input.time);
    let started = ui.ctx().data(|data| data.get_temp::<f64>(reveal_id));
    let started = started.unwrap_or_else(|| {
        ui.ctx().data_mut(|data| data.insert_temp(reveal_id, now));
        now
    });
    let linear_progress = ((now - started) / 0.24).clamp(0.0, 1.0) as f32;
    let reveal = 1.0 - (1.0 - linear_progress).powi(3);
    if reveal < 1.0 {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    ui.scope(|ui| {
        ui.set_opacity(reveal);
        ui.horizontal(|ui| {
            let extension = item
                .input
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("FILE")
                .to_uppercase();
            ui.add_sized(
                Vec2::new(40.0, 32.0),
                egui::Label::new(
                    RichText::new(extension.chars().take(4).collect::<String>())
                        .font(ui_font("SF Mono", 11.0))
                        .strong()
                        .color(p.accent),
                ),
            );

            ui.vertical(|ui| {
                let action_width = if matches!(&item.state, JobState::Complete { .. }) {
                    220.0
                } else {
                    112.0
                };
                ui.set_max_width((ui.available_width() - action_width).max(120.0));
                ui.label(
                    RichText::new(item.input.file_name().unwrap_or_default().to_string_lossy())
                        .font(ui_font("SF Pro Semibold", 12.0))
                        .strong()
                        .color(p.text),
                );
                let details = item.info.as_ref().map_or_else(
                    || "Analisando as informações do arquivo…".to_owned(),
                    |info| {
                        let resolution = info
                            .resolution
                            .map(|(width, height)| format!("{width} × {height} · "))
                            .unwrap_or_default();
                        format!(
                            "{}{} · {}",
                            resolution,
                            format_duration(info.duration_seconds),
                            format_size(info.size_bytes)
                        )
                    },
                );
                ui.label(
                    RichText::new(details)
                        .font(ui_font("SF Mono", 10.0))
                        .color(p.muted),
                );
                if let JobState::Converting {
                    percent, message, ..
                } = &item.state
                {
                    if let Some(percent) = percent {
                        conversion_progress_bar(ui, p, *percent);
                    } else {
                        ui.label(
                            RichText::new(message)
                                .font(ui_font("SF Compact", 11.0))
                                .color(p.accent),
                        );
                    }
                } else if let JobState::Failed(error) = &item.state {
                    ui.label(
                        RichText::new(error)
                            .font(ui_font("SF Compact", 11.0))
                            .color(p.warning),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let JobState::Complete { output, .. } = &item.state {
                    if animated_button(
                        ui,
                        p,
                        true,
                        egui::Button::new(
                            RichText::new("Abrir local")
                                .font(ui_font("SF Compact", 11.0))
                                .strong()
                                .color(p.text),
                        )
                        .fill(p.action_yellow)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(92.0, 30.0)),
                        6,
                    )
                    .on_hover_text("Abrir a pasta e selecionar o arquivo convertido")
                    .clicked()
                    {
                        if let Err(error) = crate::util::open_file_location(output) {
                            *notice = Some((
                                format!("Não foi possível abrir o local do arquivo: {error}"),
                                true,
                            ));
                        }
                    }
                    ui.label(
                        RichText::new(state_label(&item.state))
                            .font(ui_font("SF Compact", 11.0))
                            .color(state_color(&item.state, p)),
                    );
                } else {
                    ui.label(
                        RichText::new(state_label(&item.state))
                            .font(ui_font("SF Compact", 11.0))
                            .color(state_color(&item.state, p)),
                    );
                }
                if removable
                    && animated_button(
                        ui,
                        p,
                        true,
                        egui::Button::new(
                            RichText::new("×")
                                .font(ui_font("SF Compact", 18.0))
                                .color(p.muted),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::splat(32.0)),
                        6,
                    )
                    .clicked()
                {
                    remove = true;
                }
            });
        });
    });
    remove
}

fn configuration_section(
    ui: &mut egui::Ui,
    p: &Palette,
    acceleration: &mut Acceleration,
    hardware: &hardware::HardwareInfo,
    advanced_open: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(340.0);
            processing_section(ui, p, acceleration, hardware);
        });
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Ajustes opcionais")
                    .font(ui_font("SF Pro Semibold", 13.0))
                    .color(p.text),
            );
            ui.label(
                RichText::new("Codec, resolução, qualidade e mais")
                    .font(ui_font("SF Compact", 12.0))
                    .color(p.muted),
            );
            ui.add_space(SPACE_1);
            if animated_text_link(
                ui,
                p,
                "Configurações avançadas  ›",
                ui_font("SF Compact", 13.0),
            )
            .clicked()
            {
                *advanced_open = true;
            }
        });
    });
}

fn profiles_section(ui: &mut egui::Ui, p: &Palette, selected: &mut OutputProfile) {
    ui.horizontal(|ui| {
        section_heading(ui, p, "Formato de saída");
        ui.label(
            RichText::new("Escolha um perfil")
                .font(ui_font("SF Compact", 11.0))
                .color(p.muted),
        );
    });
    ui.add_space(SPACE_2);
    let gap = 8.0;
    let width = ((ui.available_width() - gap * 4.0) / 5.0).max(130.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for profile in OutputProfile::ALL {
            let is_selected = *selected == profile;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 72.0), Sense::click());
            let selection = ui.ctx().animate_bool_with_time(
                response.id.with("profile_selection"),
                is_selected,
                0.14,
            );
            let fill = if response.hovered() && !is_selected {
                p.hover
            } else {
                mix_color(p.surface, p.selection, selection)
            };
            ui.painter().rect_filled(rect, 7.0, fill);
            ui.painter().rect_stroke(
                rect,
                7.0,
                Stroke::new(1.0_f32, mix_color(p.border, p.accent, selection)),
                egui::StrokeKind::Inside,
            );
            animate_button_feedback(ui, p, &response, true, 7);
            let (title, format) = profile_labels(profile);
            ui.painter().text(
                rect.left_top() + Vec2::new(12.0, 24.0),
                egui::Align2::LEFT_CENTER,
                title,
                ui_font("SF Pro Semibold", 14.0),
                p.text,
            );
            ui.painter().text(
                rect.left_top() + Vec2::new(12.0, 48.0),
                egui::Align2::LEFT_CENTER,
                format,
                ui_font("SF Mono", 11.0),
                p.muted,
            );
            let marker = egui::pos2(rect.right() - 14.0, rect.top() + 14.0);
            if selection > 0.0 {
                ui.painter()
                    .circle_filled(marker, 3.5 * selection, p.accent);
            } else {
                ui.painter()
                    .circle_stroke(marker, 3.5, Stroke::new(0.8_f32, p.border));
            }
            if response.clicked() {
                *selected = profile;
            }
        }
    });
    ui.label(
        RichText::new((*selected).description())
            .font(ui_font("SF Compact", 11.0))
            .color(p.muted),
    );
}

fn profile_labels(profile: OutputProfile) -> (&'static str, &'static str) {
    match profile {
        OutputProfile::UniversalMp4 => ("Universal", "MP4 · H.264 + AAC"),
        OutputProfile::EditingProres => ("Edição profissional", "MOV · ProRes"),
        OutputProfile::ArchiveHevc => ("Arquivo compacto", "MP4 · HEVC"),
        OutputProfile::WebmAv1 => ("Web", "WebM · AV1"),
        OutputProfile::AudioMp3 => ("Áudio", "MP3 · 320 kbps"),
    }
}

fn processing_section(
    ui: &mut egui::Ui,
    p: &Palette,
    selected: &mut Acceleration,
    hardware: &hardware::HardwareInfo,
) {
    ui.label(
        RichText::new("Aceleração")
            .font(ui_font("SF Pro Semibold", 13.0))
            .strong()
            .color(p.text),
    );
    ui.add_space(SPACE_1);
    segmented(ui, p, selected);

    let summary = if !hardware.ffmpeg_available {
        "FFmpeg não encontrado".to_owned()
    } else {
        match selected {
            Acceleration::Automatic => "Automático · escolhe a opção compatível".to_owned(),
            Acceleration::Cpu => "CPU · compatibilidade ampla".to_owned(),
            Acceleration::Gpu if hardware.gpu_encoders.is_empty() => {
                "GPU · codificador compatível não detectado".to_owned()
            }
            Acceleration::Gpu => format!(
                "GPU · {}",
                hardware
                    .gpu_name
                    .as_deref()
                    .unwrap_or("codificador disponível")
            ),
        }
    };
    ui.add_space(SPACE_1);
    ui.label(
        RichText::new(summary)
            .font(ui_font("SF Compact", 11.0))
            .color(p.muted),
    );
}

fn segmented(ui: &mut egui::Ui, p: &Palette, selected: &mut Acceleration) {
    let modes = [
        (Acceleration::Cpu, "CPU"),
        (Acceleration::Gpu, "GPU"),
        (Acceleration::Automatic, "Automático"),
    ];
    let width = ui.available_width().min(340.0);
    egui::Frame::new()
        .fill(p.raised)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(7)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (mode, label) in modes {
                    let active = *selected == mode;
                    let segment_width = ((width - 10.0) / 3.0).max(64.0);
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(segment_width, 34.0), Sense::click());
                    let selection = ui.ctx().animate_bool_with_time(
                        response.id.with("selection"),
                        active,
                        0.12,
                    );
                    let fill = if active {
                        mix_color(p.raised, p.selection, selection)
                    } else if response.hovered() {
                        p.hover
                    } else {
                        p.raised
                    };
                    ui.painter().rect_filled(rect, 5.0, fill);
                    if active {
                        ui.painter().rect_stroke(
                            rect,
                            5.0,
                            Stroke::new(0.8_f32, p.border),
                            egui::StrokeKind::Inside,
                        );
                    }
                    animate_button_feedback(ui, p, &response, true, 5);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        ui_font("SF Compact", 12.0),
                        if active { p.accent } else { p.muted },
                    );
                    if response.clicked() {
                        *selected = mode;
                    }
                }
            });
        });
}

fn mix_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
    )
}

#[derive(Default)]
struct FooterActions {
    choose_output: bool,
    start: bool,
    cancel: bool,
}

fn footer(
    ui: &mut egui::Ui,
    p: &Palette,
    queue: &ConversionQueue,
    output_dir: Option<&PathBuf>,
    conversion_running: bool,
    cancellation_requested: bool,
    ffmpeg_available: bool,
    notice: &mut Option<(String, bool)>,
) -> FooterActions {
    let mut actions = FooterActions::default();
    let ready = queue.items.iter().filter(|item| can_convert(item)).count();
    let analyzing = queue
        .items
        .iter()
        .filter(|item| item.state == JobState::Analyzing)
        .count();

    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(250.0);
                ui.label(
                    RichText::new("DESTINO")
                        .font(ui_font("SF Compact", 10.0))
                        .strong()
                        .color(p.muted),
                );
                let path = output_dir.map_or_else(
                    || "Mesma pasta do arquivo original".to_owned(),
                    |path| path.display().to_string(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(path)
                            .font(ui_font("SF Compact", 12.0))
                            .color(p.text),
                    )
                    .truncate()
                    .halign(egui::Align::Min),
                );
            });
            if quiet_button(ui, p, "Escolher pasta…").clicked() {
                actions.choose_output = true;
            }
            ui.separator();
            ui.vertical(|ui| {
                let status = if cancellation_requested {
                    "Cancelando…".to_owned()
                } else if conversion_running {
                    "Convertendo arquivos".to_owned()
                } else if analyzing > 0 {
                    "Analisando arquivos".to_owned()
                } else if ready > 0 {
                    format!("{ready} pronto(s) para conversão")
                } else {
                    "Aguardando arquivos".to_owned()
                };
                ui.label(
                    RichText::new(status)
                        .font(ui_font("SF Compact", 12.0))
                        .color(p.text),
                );
                let engine_status = if !ffmpeg_available {
                    ("FFmpeg indisponível", p.warning)
                } else if conversion_running {
                    ("FFmpeg em uso", p.muted)
                } else {
                    ("FFmpeg pronto", p.muted)
                };
                ui.label(
                    RichText::new(format!("Originais preservados · {}", engine_status.0))
                        .font(ui_font("SF Compact", 11.0))
                        .color(engine_status.1),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if conversion_running {
                    let label = if cancellation_requested {
                        "Cancelando…"
                    } else {
                        "Cancelar conversão"
                    };
                    actions.cancel =
                        conversion_action_cta(ui, p, label, !cancellation_requested, true)
                            .clicked();
                } else {
                    let enabled = ready > 0 && analyzing == 0;
                    let label = if analyzing > 0 {
                        "Aguarde a análise".to_owned()
                    } else if ready > 0 {
                        format!("Converter {ready} arquivo(s)")
                    } else {
                        "Converter arquivos".to_owned()
                    };
                    actions.start = conversion_action_cta(ui, p, &label, enabled, false).clicked();
                }
            });
        });
        if let Some((message, is_error)) = notice {
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(message.as_str())
                    .font(ui_font("SF Compact", 11.0))
                    .color(if *is_error { p.warning } else { p.good }),
            );
        }
    });
    actions
}

fn queue_manager_window(
    ctx: &egui::Context,
    p: &Palette,
    open: &mut bool,
    page: &mut usize,
    queue: &mut ConversionQueue,
    conversion_running: bool,
    notice: &mut Option<(String, bool)>,
) {
    if !*open {
        return;
    }
    const PAGE_SIZE: usize = 5;
    let page_count = queue.items.len().div_ceil(PAGE_SIZE).max(1);
    *page = (*page).min(page_count - 1);
    let mut remove_id = None;
    let mut clear_queue = false;

    egui::Window::new("Fila de conversão")
        .id(egui::Id::new("queue_manager"))
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_size(Vec2::new(620.0, 500.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "{} arquivo(s) · página {} de {}",
                    queue.items.len(),
                    *page + 1,
                    page_count
                ))
                .font(ui_font("SF Compact", 13.0))
                .color(p.muted),
            );
            ui.add_space(SPACE_2);
            let start = *page * PAGE_SIZE;
            let end = (start + PAGE_SIZE).min(queue.items.len());
            for item in &queue.items[start..end] {
                let removable = !conversion_running
                    && !matches!(&item.state, JobState::Queued | JobState::Converting { .. });
                if queue_item_row(ui, p, item, removable, notice) {
                    remove_id = Some(item.id);
                }
                ui.add_space(SPACE_1);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if animated_button(ui, p, *page > 0, egui::Button::new("← Anterior"), 6).clicked()
                {
                    *page -= 1;
                }
                if animated_button(
                    ui,
                    p,
                    *page + 1 < page_count,
                    egui::Button::new("Próxima →"),
                    6,
                )
                .clicked()
                {
                    *page += 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !conversion_running && quiet_button(ui, p, "Limpar fila").clicked() {
                        clear_queue = true;
                    }
                });
            });
        });

    if clear_queue {
        queue.items.clear();
        *page = 0;
    } else if let Some(id) = remove_id {
        queue.remove(id);
        *page = (*page).min(queue.items.len().saturating_sub(1) / PAGE_SIZE);
    }
}

fn advanced_window(
    ctx: &egui::Context,
    p: &Palette,
    open: &mut bool,
    options: &mut AdvancedOptions,
    settings: &mut Settings,
    hardware: &hardware::HardwareInfo,
) {
    let transition =
        ctx.animate_bool_with_time(egui::Id::new("advanced_options_transition"), *open, 0.28);
    if !*open && transition <= 0.001 {
        return;
    }
    let original_style = ctx.style();
    let mut animated_style = (*original_style).clone();
    animated_style.animation_time = 0.28;
    ctx.set_style(animated_style);
    let mut close = false;
    let mut overwrite_changed = false;
    egui::Window::new("Configurações avançadas")
        .id(egui::Id::new("advanced_options"))
        .open(open)
        .fade_in(true)
        .fade_out(true)
        .collapsible(false)
        .resizable(false)
        .default_size(Vec2::new(650.0, 510.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Os valores automáticos preservam as características da origem sempre que possível.")
                    .font(ui_font("SF Compact", 12.0))
                    .color(p.muted),
            );
            ui.add_space(SPACE_2);
            let column_width = ((ui.available_width() - SPACE_3) / 2.0).max(200.0);
            egui::Grid::new("advanced_options_grid")
                .num_columns(2)
                .min_col_width(column_width)
                .spacing(Vec2::new(SPACE_3, SPACE_2))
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
                    ui.end_row();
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
                    ui.end_row();
                    advanced_choice(
                        ui,
                        p,
                        "Profundidade de cor",
                        &mut options.bit_depth,
                        &["Automática", "8 bits", "10 bits", "12 bits"],
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Bitrate")
                                .font(ui_font("SF Compact", 12.0))
                                .color(p.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut options.bitrate)
                                .hint_text("Automático")
                                .desired_width(column_width - 16.0),
                        );
                    });
                    ui.end_row();
                });
            ui.add_space(24.0);
            ui.separator();
            overwrite_changed |= ui
                .checkbox(&mut settings.overwrite, "Substituir arquivos existentes")
                .changed();
            ui.add_space(SPACE_1);
            let gpu = hardware.gpu_name.as_deref().unwrap_or("não identificada");
            let cpu = if hardware.cpu { "disponível" } else { "indisponível" };
            let encoder_summary = if hardware.gpu_encoders.is_empty() {
                "nenhum codificador de hardware detectado".to_owned()
            } else {
                hardware.gpu_encoders.join(", ")
            };
            ui.label(
                RichText::new(format!(
                    "Diagnóstico: FFmpeg {} · CPU {cpu} · GPU {gpu} · {encoder_summary}",
                    if hardware.ffmpeg_available {
                        "disponível"
                    } else {
                        "não encontrado"
                    }
                ))
                .font(ui_font("SF Compact", 11.0))
                .color(p.muted),
            );
            ui.add_space(SPACE_2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = primary_cta(ui, p, "Concluído", true).clicked();
            });
        });
    ctx.set_style(original_style);
    if overwrite_changed {
        settings.save();
    }
    if close {
        *open = false;
    }
}

fn advanced_choice(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    value: &mut String,
    choices: &[&str],
) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(label)
                .font(ui_font("SF Compact", 12.0))
                .color(p.muted),
        );
        let selected = if value.is_empty() {
            choices[0].to_owned()
        } else {
            value.clone()
        };
        let response = ui
            .scope(|ui| {
                let visuals = &mut ui.visuals_mut().widgets;
                visuals.hovered.bg_stroke = Stroke::NONE;
                visuals.active.bg_stroke = Stroke::NONE;
                visuals.open.bg_stroke = Stroke::NONE;
                egui::ComboBox::from_id_salt(label)
                    .selected_text(selected)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.spacing_mut().interact_size.y = 44.0;
                        for choice in choices {
                            ui.selectable_value(value, (*choice).to_owned(), *choice);
                        }
                    })
            })
            .inner;
        if response.response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    });
}

fn section_heading(ui: &mut egui::Ui, p: &Palette, title: &str) {
    ui.label(
        RichText::new(title)
            .font(ui_font("SF Pro Semibold", 16.0))
            .color(p.text),
    );
}

fn primary_cta(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> egui::Response {
    let target_width = (text.chars().count() as f32 * 7.0 + 34.0).clamp(160.0, 240.0);
    let width = ui.ctx().animate_value_with_time(
        ui.make_persistent_id("primary_cta_width"),
        target_width,
        0.18,
    );
    animated_button_click_only(
        ui,
        p,
        enabled,
        egui::Button::new(
            RichText::new(text)
                .font(ui_font("SF Rounded", 13.0))
                .strong()
                .color(if enabled { p.text } else { p.muted }),
        )
        .fill(if enabled { p.accent } else { p.raised })
        .stroke(Stroke::NONE)
        .corner_radius(22)
        .min_size(Vec2::new(width, 44.0)),
        22,
    )
}

fn conversion_action_cta(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    enabled: bool,
    cancel: bool,
) -> egui::Response {
    let id = ui.make_persistent_id("conversion_action_cta");
    let width_target = (text.chars().count() as f32 * 7.0 + 34.0).clamp(160.0, 240.0);
    let width = ui
        .ctx()
        .animate_value_with_time(id.with("width"), width_target, 0.2);
    let fill_target = if !enabled {
        p.raised
    } else if cancel {
        p.surface
    } else {
        p.accent
    };
    let text_target = if !enabled {
        p.muted
    } else if cancel {
        p.warning
    } else {
        p.text
    };
    let fill = animate_color(ui, id.with("fill"), fill_target, 0.18);
    let text_color = animate_color(ui, id.with("text"), text_target, 0.16);
    let button = egui::Button::new(
        RichText::new(text)
            .font(ui_font("SF Rounded", 13.0))
            .strong()
            .color(text_color),
    )
    .fill(fill)
    .stroke(if !enabled {
        Stroke::new(1.0_f32, p.border)
    } else if cancel {
        Stroke::new(1.0_f32, p.warning)
    } else {
        Stroke::NONE
    })
    .corner_radius(22)
    .min_size(Vec2::new(width, 44.0));
    animated_button(ui, p, enabled, button, 22)
}

fn animate_color(ui: &egui::Ui, id: egui::Id, target: Color32, duration: f32) -> Color32 {
    let channel = |name, value: u8| {
        ui.ctx()
            .animate_value_with_time(id.with(name), f32::from(value), duration)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        channel("red", target.r()),
        channel("green", target.g()),
        channel("blue", target.b()),
    )
}

fn quiet_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    let is_cancel = text.contains("Cancelar") || text.contains("Cancelando");
    let target_width = (text.chars().count() as f32 * 6.5 + 24.0).max(72.0);
    let width = ui.ctx().animate_value_with_time(
        ui.make_persistent_id("quiet_button_width"),
        target_width,
        0.18,
    );
    animated_button(
        ui,
        p,
        true,
        egui::Button::new(
            RichText::new(text)
                .font(ui_font("SF Compact", 12.0))
                .color(if is_cancel { p.warning } else { p.text }),
        )
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(7)
        .min_size(Vec2::new(width, CONTROL_HEIGHT)),
        7,
    )
}

fn animated_button(
    ui: &mut egui::Ui,
    p: &Palette,
    enabled: bool,
    button: egui::Button<'_>,
    corner_radius: u8,
) -> egui::Response {
    let response = ui.add_enabled(enabled, button.corner_radius(corner_radius));
    animate_button_feedback(ui, p, &response, enabled, corner_radius);
    response
}

fn animated_button_click_only(
    ui: &mut egui::Ui,
    p: &Palette,
    enabled: bool,
    button: egui::Button<'_>,
    corner_radius: u8,
) -> egui::Response {
    let response = ui.add_enabled(enabled, button.corner_radius(corner_radius));
    animate_button_feedback_mode(ui, p, &response, enabled, corner_radius, false);
    response
}

fn animated_text_link(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    font: egui::FontId,
) -> egui::Response {
    let text_width = ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font.clone(), p.accent)
            .size()
            .x
    });
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(text_width + 8.0, 32.0), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("text_link_hover"),
        response.hovered(),
        0.12,
    );
    let press = ui.ctx().animate_bool_with_time(
        response.id.with("text_link_press"),
        response.is_pointer_button_down_on(),
        0.08,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = mix_color(
        p.accent,
        p.text,
        (hover * 0.16 + press * 0.22).clamp(0.0, 1.0),
    );
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    response
}

fn animate_button_feedback(
    ui: &egui::Ui,
    p: &Palette,
    response: &egui::Response,
    enabled: bool,
    corner_radius: u8,
) {
    animate_button_feedback_mode(ui, p, response, enabled, corner_radius, true);
}

fn animate_button_feedback_mode(
    ui: &egui::Ui,
    p: &Palette,
    response: &egui::Response,
    enabled: bool,
    corner_radius: u8,
    hover_effects: bool,
) {
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let id = response.id.with("button_feedback");
    let now = ui.ctx().input(|input| input.time);
    let click_id = id.with("last_click_time");
    if enabled && response.clicked() {
        ui.ctx().data_mut(|data| data.insert_temp(click_id, now));
    }
    let click_progress = ui
        .ctx()
        .data(|data| data.get_temp::<f64>(click_id))
        .map_or(1.0, |started| {
            ((now - started) / 0.28).clamp(0.0, 1.0) as f32
        });
    let ripple = 1.0 - click_progress;
    let hover = if hover_effects {
        ui.ctx()
            .animate_bool_with_time(id.with("hover"), enabled && response.hovered(), 0.14)
    } else {
        0.0
    };
    let press = if hover_effects {
        ui.ctx().animate_bool_with_time(
            id.with("press"),
            enabled && response.is_pointer_button_down_on(),
            0.09,
        )
    } else {
        0.0
    };
    if ripple > 0.0 && click_progress < 1.0 {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    if hover_effects && (hover > 0.001 || press > 0.001) {
        let rect = response
            .rect
            .shrink(press * 1.4)
            .translate(Vec2::new(0.0, press * 0.6 - hover * 0.8));
        let intensity = (hover * 0.3 + press * 0.55).clamp(0.0, 1.0);
        ui.painter().rect_stroke(
            rect,
            corner_radius,
            Stroke::new(0.8 + press * 0.5, mix_color(p.border, p.accent, intensity)),
            egui::StrokeKind::Inside,
        );
    }
    for layer in 0..3 {
        let layer = layer as f32;
        let spread = hover * 0.8 + ripple * (3.0 + layer * 2.0);
        let hover_alpha = if hover_effects { hover * 14.0 } else { 0.0 };
        let alpha = (hover_alpha + ripple * 42.0) / (layer + 1.0);
        if alpha > 1.0 {
            let ring_rect = response
                .rect
                .expand(spread)
                .translate(Vec2::new(0.0, -hover * 0.8));
            let ring_radius = corner_radius.saturating_add(spread.round() as u8);
            ui.painter().rect_stroke(
                ring_rect,
                ring_radius,
                Stroke::new(
                    0.8_f32,
                    Color32::from_rgba_unmultiplied(
                        p.accent.r(),
                        p.accent.g(),
                        p.accent.b(),
                        alpha.round().clamp(0.0, 255.0) as u8,
                    ),
                ),
                egui::StrokeKind::Inside,
            );
        }
    }
}

fn conversion_progress_bar(ui: &mut egui::Ui, p: &Palette, percent: f32) {
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 5.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, p.raised);
    if percent > 0.0 {
        let fill = egui::Rect::from_min_max(
            rect.min,
            egui::pos2(
                rect.left() + rect.width() * percent.clamp(0.0, 1.0),
                rect.bottom(),
            ),
        );
        ui.painter().rect_filled(fill, 3.0, p.accent);
    }
}

fn state_label(state: &JobState) -> &'static str {
    match state {
        JobState::Ready => "Pronto",
        JobState::Analyzing => "Analisando",
        JobState::Queued => "Na fila",
        JobState::Converting { .. } => "Convertendo",
        JobState::Complete { .. } => "Concluído",
        JobState::Cancelled => "Cancelado",
        JobState::Failed(_) => "Atenção",
    }
}

fn can_convert(item: &QueueItem) -> bool {
    item.state == JobState::Ready
        || (item.info.is_some() && matches!(&item.state, JobState::Failed(_) | JobState::Cancelled))
}

fn state_color(state: &JobState, p: &Palette) -> Color32 {
    match state {
        JobState::Ready | JobState::Complete { .. } => p.good,
        JobState::Failed(_) => p.warning,
        JobState::Converting { .. } => p.accent,
        _ => p.muted,
    }
}

fn set_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let proportional_fallback = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace_fallback = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let sf_pro_loaded = load_system_font(
        &mut fonts,
        "sf_pro_regular",
        "SF Pro",
        &["SFProDisplay-Regular.ttf", "SFProText-Regular.ttf"],
    );
    let sf_pro_medium_loaded = load_system_font(
        &mut fonts,
        "sf_pro_medium",
        "SF Pro Medium",
        &["SFProDisplay-Medium.ttf", "SFProText-Medium.ttf"],
    );
    let sf_pro_semibold_loaded = load_system_font(
        &mut fonts,
        "sf_pro_semibold",
        "SF Pro Semibold",
        &["SFProDisplay-Semibold.ttf", "SFProText-Semibold.ttf"],
    );
    let sf_compact_loaded = load_system_font(
        &mut fonts,
        "sf_compact",
        "SF Compact",
        &[
            "SFCompactText-Regular.ttf",
            "SFCompactDisplay-Regular.ttf",
            "SFCompact-Regular.ttf",
        ],
    );
    let sf_mono_loaded = load_system_font(
        &mut fonts,
        "sf_mono",
        "SF Mono",
        &["SFMono-Regular.otf", "SFMono-Regular.ttf"],
    );
    let sf_rounded_loaded = load_system_font(
        &mut fonts,
        "sf_rounded",
        "SF Rounded",
        &[
            "SFProRounded-Medium.ttf",
            "SFProRounded-Regular.ttf",
            "SF-Pro-Rounded-Regular.otf",
            "SFProRounded-Regular.otf",
        ],
    );

    let sf_pro_family = if sf_pro_loaded {
        vec!["sf_pro_regular".to_owned()]
    } else {
        proportional_fallback.clone()
    };
    if sf_pro_loaded {
        fonts
            .families
            .insert(egui::FontFamily::Proportional, sf_pro_family.clone());
    }
    let sf_semibold_family = if sf_pro_semibold_loaded {
        vec!["sf_pro_semibold".to_owned()]
    } else {
        sf_pro_family.clone()
    };
    let sf_medium_family = if sf_pro_medium_loaded {
        vec!["sf_pro_medium".to_owned()]
    } else {
        sf_semibold_family.clone()
    };
    let sf_compact_family = if sf_compact_loaded {
        vec!["sf_compact".to_owned()]
    } else {
        sf_medium_family.clone()
    };
    let sf_mono_family = if sf_mono_loaded {
        vec!["sf_mono".to_owned()]
    } else {
        monospace_fallback
    };
    if sf_mono_loaded {
        fonts
            .families
            .insert(egui::FontFamily::Monospace, sf_mono_family.clone());
    }
    let sf_rounded_family = if sf_rounded_loaded {
        vec!["sf_rounded".to_owned()]
    } else {
        sf_medium_family.clone()
    };
    register_font_family(&mut fonts, "SF Pro", sf_pro_family);
    register_font_family(&mut fonts, "SF Pro Medium", sf_medium_family);
    register_font_family(&mut fonts, "SF Pro Semibold", sf_semibold_family);
    register_font_family(&mut fonts, "SF Compact", sf_compact_family);
    register_font_family(&mut fonts, "SF Mono", sf_mono_family);
    register_font_family(&mut fonts, "SF Rounded", sf_rounded_family);

    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::light());
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(SPACE_2, SPACE_2);
        style.spacing.button_padding = Vec2::new(12.0, 8.0);
        style.spacing.interact_size.y = CONTROL_HEIGHT;
        style.visuals.window_fill = Palette::new().surface;
        style.visuals.panel_fill = Palette::new().background;
        style.visuals.extreme_bg_color = Palette::new().surface;
        style.visuals.faint_bg_color = Palette::new().raised;
        style.visuals.selection.bg_fill = Palette::new().selection;
        style.visuals.selection.stroke = Stroke::new(1.0_f32, APPLE_BLUE);
        style.visuals.widgets.noninteractive.bg_fill = Palette::new().surface;
        style.visuals.widgets.noninteractive.fg_stroke.color = Palette::new().text;
        style.visuals.widgets.inactive.bg_fill = Palette::new().raised;
        style.visuals.widgets.inactive.fg_stroke.color = Palette::new().text;
        style.visuals.widgets.inactive.bg_stroke.color = Palette::new().border;
        style.visuals.widgets.hovered.bg_fill = Palette::new().hover;
        style.visuals.widgets.hovered.fg_stroke.color = APPLE_BLUE;
        style.visuals.widgets.hovered.bg_stroke.color = APPLE_BLUE;
        style.visuals.widgets.active.bg_fill = Palette::new().selection;
        style.visuals.widgets.active.fg_stroke.color = APPLE_BLUE;
        style.visuals.widgets.active.bg_stroke.color = APPLE_BLUE;
        style.visuals.widgets.noninteractive.corner_radius = 6.into();
        style.visuals.widgets.inactive.corner_radius = 6.into();
        style.visuals.widgets.hovered.corner_radius = 6.into();
        style.visuals.widgets.active.corner_radius = 6.into();
    });
}

fn load_system_font(
    definitions: &mut egui::FontDefinitions,
    key: &str,
    family: &str,
    file_names: &[&str],
) -> bool {
    let Some(path) = find_font_file(file_names) else {
        eprintln!("{family} font not found; using the closest available fallback.");
        return false;
    };
    match std::fs::read(&path) {
        Ok(bytes) => {
            definitions
                .font_data
                .insert(key.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            true
        }
        Err(error) => {
            eprintln!(
                "Unable to load {family} font at {}: {error}",
                path.display()
            );
            false
        }
    }
}

fn find_font_file(file_names: &[&str]) -> Option<PathBuf> {
    let mut directories = Vec::new();
    let project_directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    directories.push(project_directory.join("fonts"));
    directories.push(project_directory);
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            directories.push(directory.join("fonts"));
            directories.push(directory.to_path_buf());
        }
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        directories.push(PathBuf::from(local_app_data).join("Microsoft\\Windows\\Fonts"));
    }
    if let Some(windows_dir) = std::env::var_os("WINDIR") {
        directories.push(PathBuf::from(windows_dir).join("Fonts"));
    }

    for directory in directories {
        for file_name in file_names {
            let path = directory.join(file_name);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn register_font_family(
    definitions: &mut egui::FontDefinitions,
    name: &str,
    font_names: Vec<String>,
) {
    definitions
        .families
        .insert(egui::FontFamily::Name(Arc::from(name)), font_names);
}

fn ui_font(family: &str, size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(Arc::from(family)))
}
