use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use ben3_cutout::{
    Backend, Config, Cutout, Engine, Job, SUPPORTED_EXTENSIONS, explorer, load_image,
};
use eframe::egui::{self, Align, Color32, RichText, Sense, TextureHandle, Vec2};

const BACKGROUND: Color32 = Color32::from_rgb(22, 22, 27);
const SURFACE: Color32 = Color32::from_rgb(33, 33, 41);
const BORDER: Color32 = Color32::from_rgb(58, 57, 70);
const TEXT: Color32 = Color32::from_rgb(247, 245, 255);
const MUTED: Color32 = Color32::from_rgb(169, 166, 190);
const ACCENT: Color32 = Color32::from_rgb(210, 192, 255);
const ERROR: Color32 = Color32::from_rgb(255, 159, 163);

struct Batch {
    config: Config,
    files: Vec<PathBuf>,
}

enum Event {
    Started(usize),
    Finished(usize, Box<Completed>),
    Failed(usize, String),
    Done,
}

struct Completed {
    cutout: Cutout,
    original: Option<egui::ColorImage>,
    transparent: Option<egui::ColorImage>,
}

enum Status {
    Queued,
    Running,
    Saved {
        cutout: Cutout,
        original: Option<TextureHandle>,
        transparent: Option<TextureHandle>,
    },
    Failed(String),
}

struct ImageRow {
    file: PathBuf,
    status: Status,
}

struct Studio {
    config: Config,
    rows: Vec<ImageRow>,
    selected: usize,
    busy: bool,
    settings: bool,
    notice: Option<(String, Color32)>,
    worker: Sender<Batch>,
    events: Receiver<Event>,
}

pub fn run() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let files = if args.first().is_some_and(|arg| arg == "--cut") {
        args.into_iter().skip(1).map(PathBuf::from).collect()
    } else {
        Vec::new()
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1024.0, 720.0])
            .with_min_inner_size([660.0, 510.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "BEN3 Cutout",
        options,
        Box::new(move |creation| {
            let ctx = &creation.egui_ctx;
            apply_style(ctx);
            let (worker, requests) = mpsc::channel();
            let (updates, events) = mpsc::channel();
            let worker_context = ctx.clone();
            thread::spawn(move || process_batches(requests, updates, worker_context));
            let mut app = Studio {
                config: Config::default(),
                rows: Vec::new(),
                selected: 0,
                busy: false,
                settings: false,
                notice: None,
                worker,
                events,
            };
            app.submit(files);
            Ok(Box::new(app))
        }),
    )
}

impl Studio {
    fn submit(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() || self.busy {
            return;
        }
        if files.len() > 64 {
            self.notice = Some(("Select up to 64 images per batch.".to_owned(), ERROR));
            return;
        }
        self.rows = files
            .iter()
            .map(|file| ImageRow {
                file: file.clone(),
                status: Status::Queued,
            })
            .collect();
        self.selected = 0;
        self.notice = None;
        let batch = Batch {
            config: self.config.clone(),
            files,
        };
        self.busy = self.worker.send(batch).is_ok();
        if !self.busy {
            self.notice = Some((
                "The inference worker stopped. Restart BEN3 Cutout.".to_owned(),
                ERROR,
            ));
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Started(index) => self.rows[index].status = Status::Running,
                Event::Finished(index, completed) => {
                    let original = completed.original.map(|image| {
                        ctx.load_texture("original", image, egui::TextureOptions::LINEAR)
                    });
                    let transparent = completed.transparent.map(|image| {
                        ctx.load_texture("cutout", image, egui::TextureOptions::LINEAR)
                    });
                    self.rows[index].status = Status::Saved {
                        cutout: completed.cutout,
                        original,
                        transparent,
                    };
                }
                Event::Failed(index, error) => self.rows[index].status = Status::Failed(error),
                Event::Done => self.busy = false,
            }
        }
    }

    fn choose_files(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("Images", SUPPORTED_EXTENSIONS)
            .pick_files()
        {
            self.submit(files);
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Device");
                for (backend, name) in [
                    (Backend::Auto, "Auto"),
                    (Backend::Cpu, "CPU"),
                    (Backend::Gpu, "GPU"),
                ] {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        ui.selectable_value(&mut self.config.backend, backend, name);
                    });
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Choose BEN3 model"))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("BEN3 ONNX", &["onnx"])
                        .pick_file()
                {
                    self.config.model = Some(path);
                }
                let name = self
                    .config
                    .model_path()
                    .ok()
                    .and_then(|path| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| "No model selected".to_owned());
                ui.label(RichText::new(name).color(MUTED));
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Add Explorer menu").clicked() {
                    let result = std::env::current_exe()
                        .map_err(anyhow::Error::from)
                        .and_then(|exe| explorer::install(&exe));
                    self.notice = Some(match result {
                        Ok(()) => (
                            "Explorer menu added. In Windows 11, open Show more options."
                                .to_owned(),
                            ACCENT,
                        ),
                        Err(error) => (format!("{error:#}"), ERROR),
                    });
                }
                if ui.button("Remove Explorer menu").clicked() {
                    self.notice = Some(match explorer::uninstall() {
                        Ok(()) => ("Explorer menu removed.".to_owned(), ACCENT),
                        Err(error) => (format!("{error:#}"), ERROR),
                    });
                }
            });
        });
    }

    fn empty(&mut self, ui: &mut egui::Ui, dragging: bool, height: f32) {
        let border = if dragging { ACCENT } else { BORDER };
        card()
            .stroke(egui::Stroke::new(1.0_f32, border))
            .show(ui, |ui| {
                ui.set_min_height(height);
                ui.vertical_centered(|ui| {
                    ui.add_space((height * 0.2).clamp(26.0, 90.0));
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(icon, 12, Color32::from_rgb(57, 48, 78));
                    let square = egui::Rect::from_center_size(icon.center(), Vec2::splat(24.0));
                    painter.rect_stroke(
                        square,
                        4,
                        egui::Stroke::new(1.5_f32, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    for y in 0..3 {
                        for x in 0..3 {
                            if (x + y) % 2 == 0 {
                                let cell = egui::Rect::from_min_size(
                                    square.min
                                        + Vec2::new(3.0 + x as f32 * 6.0, 3.0 + y as f32 * 6.0),
                                    Vec2::splat(6.0),
                                );
                                painter.rect_filled(cell, 1, ACCENT);
                            }
                        }
                    }
                    ui.add_space(16.0);
                    ui.heading(RichText::new("Drop images here").size(26.0).strong());
                    ui.label(
                        RichText::new("Transparent PNGs are saved beside your originals.")
                            .color(MUTED),
                    );
                    ui.add_space(18.0);
                    if primary(ui, "Choose images").clicked() {
                        self.choose_files();
                    }
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("PNG, JPEG, WebP, BMP, TIFF")
                            .color(MUTED)
                            .size(12.0),
                    );
                });
            });
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        let (complete, failed) = self
            .rows
            .iter()
            .fold((0, 0), |(complete, failed), row| match row.status {
                Status::Saved { .. } => (complete + 1, failed),
                Status::Failed(_) => (complete, failed + 1),
                _ => (complete, failed),
            });
        ui.horizontal(|ui| {
            ui.strong(format!("{complete} / {} saved", self.rows.len()));
            if failed > 0 {
                ui.label(RichText::new(format!("{failed} failed")).color(ERROR));
            }
            if self.busy {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(!self.busy, primary_button("Choose images"))
                    .clicked()
                {
                    self.choose_files();
                }
            });
        });
        ui.add_space(8.0);
        if self.rows.len() > 1 {
            egui::ScrollArea::horizontal()
                .id_salt("batch")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (index, row) in self.rows.iter().enumerate() {
                            let label = filename(&row.file);
                            let short = if label.chars().count() > 26 {
                                format!("{}…", label.chars().take(25).collect::<String>())
                            } else {
                                label.to_owned()
                            };
                            ui.selectable_value(&mut self.selected, index, short)
                                .on_hover_text(label);
                        }
                    });
                });
            ui.add_space(8.0);
        }
        let row = &self.rows[self.selected];
        ui.label(RichText::new(filename(&row.file)).color(MUTED));
        ui.add_space(6.0);
        match &row.status {
            Status::Saved {
                cutout,
                original,
                transparent,
            } => {
                let preview_height = (ui.available_height() - 132.0).clamp(180.0, 480.0);
                ui.columns(2, |columns| {
                    preview(
                        &mut columns[0],
                        "Original",
                        original.as_ref(),
                        preview_height,
                    );
                    preview(
                        &mut columns[1],
                        "Transparent PNG",
                        transparent.as_ref(),
                        preview_height,
                    );
                });
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{} × {}", cutout.width, cutout.height));
                    ui.label(RichText::new(cutout.device.label()).color(ACCENT));
                    if ui.button("Open output folder").clicked() {
                        let folder = cutout.output.parent().unwrap_or(Path::new("."));
                        if let Err(error) = std::process::Command::new("explorer.exe")
                            .arg(folder)
                            .spawn()
                        {
                            self.notice = Some((error.to_string(), ERROR));
                        }
                    }
                    if ui.button("Copy output path").clicked() {
                        ui.ctx().copy_text(cutout.output.display().to_string());
                    }
                });
                ui.label(
                    RichText::new(cutout.output.display().to_string())
                        .color(MUTED)
                        .size(12.0),
                );
                if let Some(message) = &cutout.fallback {
                    ui.label(RichText::new("GPU unavailable. Processed on CPU.").color(MUTED))
                        .on_hover_text(message);
                }
            }
            Status::Queued => {
                ui.label(RichText::new("Waiting to process").color(MUTED));
            }
            Status::Running => {
                ui.label(RichText::new("Removing background…").color(MUTED));
            }
            Status::Failed(error) => {
                ui.colored_label(ERROR, error);
                if !self.busy && ui.button("Retry").clicked() {
                    self.submit(vec![row.file.clone()]);
                }
            }
        }
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);
        let (dropped, dragging) = ctx.input(|input| {
            let dropped = input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect();
            (dropped, !input.raw.hovered_files.is_empty())
        });
        self.submit(dropped);
        if !self.busy
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::O))
        {
            self.choose_files();
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(24.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("BEN3 Cutout").size(30.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.toggle_value(&mut self.settings, "Settings");
                    });
                });
                ui.label(RichText::new("Local background removal").color(MUTED));
                ui.add_space(14.0);
                let workspace_height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt("workspace")
                    .show(ui, |ui| {
                        if self.settings {
                            self.settings(ui);
                            ui.add_space(12.0);
                        }
                        if let Some((notice, color)) = &self.notice {
                            ui.colored_label(*color, notice);
                            ui.add_space(8.0);
                        }
                        if self.rows.is_empty() {
                            let height =
                                workspace_height - if self.settings { 190.0 } else { 48.0 };
                            self.empty(ui, dragging, height.max(250.0));
                        } else {
                            self.results(ui);
                        }
                    });
            });
    }
}

fn process_batches(requests: Receiver<Batch>, updates: Sender<Event>, ctx: egui::Context) {
    let send = |event| {
        let connected = updates.send(event).is_ok();
        ctx.request_repaint();
        connected
    };
    let mut warm: Option<(Config, Engine)> = None;
    for batch in requests {
        let mut load_error = None;
        for (index, input) in batch.files.into_iter().enumerate() {
            if !send(Event::Started(index)) {
                return;
            }
            if warm
                .as_ref()
                .is_none_or(|(config, _)| config != &batch.config)
                && load_error.is_none()
            {
                warm = None;
                match Engine::open(batch.config.clone()) {
                    Ok(engine) => warm = Some((batch.config.clone(), engine)),
                    Err(error) => load_error = Some(format!("{error:#}")),
                }
            }
            let event = if let Some((_, engine)) = warm.as_mut() {
                let job = Job {
                    input,
                    output: None,
                };
                match engine.cut(&job) {
                    Ok(cutout) => {
                        let original = thumbnail(&cutout.input);
                        let transparent = thumbnail(&cutout.output);
                        Event::Finished(
                            index,
                            Box::new(Completed {
                                cutout,
                                original,
                                transparent,
                            }),
                        )
                    }
                    Err(error) => Event::Failed(index, format!("{error:#}")),
                }
            } else {
                Event::Failed(index, load_error.clone().unwrap_or_default())
            };
            if !send(event) {
                return;
            }
        }
        if !send(Event::Done) {
            return;
        }
    }
}

fn thumbnail(path: &Path) -> Option<egui::ColorImage> {
    let image = load_image(path).ok()?.thumbnail(480, 480).into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

fn filename(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Image")
}

fn apply_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(83, 60, 130);
    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(54, 49, 71);
    visuals.widgets.active.bg_fill = Color32::from_rgb(83, 60, 130);
    visuals.widgets.noninteractive.bg_stroke.color = BORDER;
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    });
    if let Some(windows) = std::env::var_os("WINDIR") {
        let path = PathBuf::from(windows).join("Fonts").join("meiryo.ttc");
        if let Ok(data) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("meiryo".to_owned(), egui::FontData::from_owned(data).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("meiryo".to_owned());
            ctx.set_fonts(fonts);
        }
    }
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(egui::Stroke::new(1.0_f32, BORDER))
        .corner_radius(12)
        .inner_margin(16.0)
}

fn primary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        RichText::new(text)
            .strong()
            .color(Color32::from_rgb(39, 24, 64)),
    )
    .fill(ACCENT)
    .min_size(egui::vec2(132.0, 33.0))
}

fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(primary_button(text))
}

fn preview(ui: &mut egui::Ui, label: &str, texture: Option<&TextureHandle>, height: f32) {
    card().inner_margin(12.0).show(ui, |ui| {
        ui.strong(label);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.0), height),
            Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        let tile = 16.0;
        painter.rect_filled(rect, 0, Color32::from_rgb(72, 71, 82));
        for y in 0..(rect.height() / tile).ceil() as i32 {
            for x in 0..(rect.width() / tile).ceil() as i32 {
                if (x + y) % 2 == 0 {
                    let min = rect.min + egui::vec2(x as f32 * tile, y as f32 * tile);
                    painter.rect_filled(
                        egui::Rect::from_min_size(min, Vec2::splat(tile)),
                        0,
                        Color32::from_rgb(93, 92, 106),
                    );
                }
            }
        }
        if let Some(texture) = texture {
            let size = texture.size_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            let image = egui::Rect::from_center_size(rect.center(), size * scale);
            painter.image(
                texture.id(),
                image,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    });
}
