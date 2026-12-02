use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use ben3_cutout::{
    Backend, Config, CutOptions, Cutout, Engine, Job, MAX_STRENGTH, MIN_STRENGTH,
    SUPPORTED_EXTENSIONS, adjust_mask, load_image, menu, quantize_mask_u16, recompose_and_save_png,
    sample_mask_for_dimensions,
    settings::{self, AppSettings, CompareMode, PreviewBackground},
};
use eframe::egui::{self, Align, Color32, RichText, Sense, TextureHandle, Vec2};

const BACKGROUND: Color32 = Color32::from_rgb(22, 22, 27);
const SURFACE: Color32 = Color32::from_rgb(33, 33, 41);
const BORDER: Color32 = Color32::from_rgb(58, 57, 70);
const TEXT: Color32 = Color32::from_rgb(247, 245, 255);
const MUTED: Color32 = Color32::from_rgb(169, 166, 190);
const ACCENT: Color32 = Color32::from_rgb(210, 192, 255);
const ERROR: Color32 = Color32::from_rgb(255, 159, 163);

/// One more than the 64-image batch limit, so a folder holding more images still
/// triggers the "up to 64 images" notice instead of silently truncating the list.
const DROP_LIMIT: usize = 65;

/// How many directory levels below a dropped folder are searched for images.
const DROP_DEPTH: usize = 3;

/// Geometry and palette of the generated 64x64 window icon, matching the empty-state
/// mark: a dark-purple rounded tile with a lavender border and a 3x3 checkerboard.
const ICON_SIZE: usize = 64;
const ICON_CENTER: f32 = 32.0;
const ICON_TILE_HALF: f32 = 28.0;
const ICON_TILE_RADIUS: f32 = 13.0;
const ICON_BORDER_WIDTH: f32 = 2.0;
const ICON_EMBLEM_MIN: f32 = 20.0;
const ICON_EMBLEM_CELL: f32 = 8.0;
const ICON_EMBLEM_CELLS: usize = 3;
const ICON_PURPLE: [u8; 3] = [57, 48, 78];
const ICON_LAVENDER: [u8; 3] = [210, 192, 255];

struct Batch {
    config: Config,
    /// `(row index, file)` pairs so a retry batch can target a single row.
    items: Vec<(usize, PathBuf)>,
    flip_ensemble: bool,
    strength: i8,
}

/// One unit of work for the inference thread: a full cutout batch, or a cheap
/// re-save of an already-computed mask at a new strength, which never re-runs
/// inference.
enum WorkerRequest {
    Batch(Batch),
    Resave {
        index: usize,
        input: PathBuf,
        model_mask: Arc<[u16]>,
        mask_size: u32,
        strength: i8,
    },
}

enum Event {
    Started(usize),
    Finished(usize, Box<Completed>),
    Failed(usize, String),
    /// A re-save finished: the written output path and the strength used for it.
    Resaved(usize, PathBuf, i8),
    ResaveFailed(String),
    Done,
}

struct Completed {
    cutout: Cutout,
    /// Thumbnails kept as CPU images; GPU textures are uploaded lazily for the
    /// selected row only, see [`Studio::active_textures`].
    original: Option<egui::ColorImage>,
    transparent: Option<egui::ColorImage>,
    /// Raw unpremultiplied <=960px thumbnail of the input, kept so the live
    /// strength preview recomposites exactly like the full-size save.
    original_rgba: Option<image::RgbaImage>,
    /// Model mask resampled to the thumbnail's dimensions.
    thumb_mask: Option<Vec<f32>>,
    /// Full-resolution quantized model mask; re-saving reuses it instead of
    /// running the model again.
    model_mask: Arc<[u16]>,
    mask_size: u32,
    preview_strength: i8,
    saved_strength: i8,
}

enum Status {
    Queued,
    Running,
    Saved(Box<Completed>),
    Failed(String),
}

struct ImageRow {
    file: PathBuf,
    status: Status,
}

struct Studio {
    config: Config,
    prefs: AppSettings,
    menu_installed: bool,
    split: f32,
    rows: Vec<ImageRow>,
    selected: usize,
    /// GPU textures for the row shown in the preview pane, uploaded lazily so idle
    /// batch rows keep their thumbnails in system memory instead of VRAM.
    active_textures: Option<(usize, Option<TextureHandle>, Option<TextureHandle>)>,
    busy: bool,
    settings: bool,
    notice: Option<(String, Color32)>,
    worker: Sender<WorkerRequest>,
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
            .with_drag_and_drop(true)
            .with_icon(Arc::new(app_icon())),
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
            let prefs = settings::load();
            let mut app = Studio {
                config: Config {
                    backend: prefs.backend,
                    model: prefs.model.clone(),
                    ..Config::default()
                },
                prefs,
                menu_installed: menu::is_installed(),
                split: 0.5,
                rows: Vec::new(),
                selected: 0,
                active_textures: None,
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
        self.active_textures = None;
        self.notice = None;
        let items = (0..files.len()).zip(files).collect();
        let batch = Batch {
            config: self.config.clone(),
            items,
            flip_ensemble: self.prefs.flip_ensemble,
            strength: self.prefs.strength,
        };
        self.busy = self.worker.send(WorkerRequest::Batch(batch)).is_ok();
        if !self.busy {
            self.notice = Some((
                "The inference worker stopped. Restart BEN3 Cutout.".to_owned(),
                ERROR,
            ));
        }
    }

    /// Re-runs one failed row without touching any other row: the row goes back to
    /// [`Status::Queued`], its preview textures are dropped, and a single-item batch
    /// is sent so the worker only redoes that image.
    fn retry_row(&mut self, index: usize) {
        if self.busy || index >= self.rows.len() {
            return;
        }
        let file = self.rows[index].file.clone();
        self.rows[index].status = Status::Queued;
        if self
            .active_textures
            .as_ref()
            .is_some_and(|(held, _, _)| *held == index)
        {
            self.active_textures = None;
        }
        let batch = Batch {
            config: self.config.clone(),
            items: vec![(index, file)],
            flip_ensemble: self.prefs.flip_ensemble,
            strength: self.prefs.strength,
        };
        self.busy = self.worker.send(WorkerRequest::Batch(batch)).is_ok();
        if !self.busy {
            self.notice = Some((
                "The inference worker stopped. Restart BEN3 Cutout.".to_owned(),
                ERROR,
            ));
        }
    }

    /// Applies worker events. If the worker channel is gone — the thread panicked or
    /// stopped — every still-pending row is failed instead of hanging forever.
    fn drain_events(&mut self) {
        loop {
            match self.events.try_recv() {
                Ok(event) => match event {
                    Event::Started(index) => {
                        if let Some(row) = self.rows.get_mut(index) {
                            row.status = Status::Running;
                        }
                    }
                    Event::Finished(index, completed) => {
                        if let Some(row) = self.rows.get_mut(index) {
                            row.status = Status::Saved(completed);
                        }
                    }
                    Event::Failed(index, error) => {
                        if let Some(row) = self.rows.get_mut(index) {
                            row.status = Status::Failed(error);
                        }
                    }
                    Event::Resaved(index, output, strength) => {
                        if let Some(row) = self.rows.get_mut(index)
                            && let Status::Saved(saved) = &mut row.status
                        {
                            saved.cutout.output = output;
                            saved.saved_strength = strength;
                        }
                        self.notice = Some(("Saved adjusted PNG.".to_owned(), ACCENT));
                    }
                    Event::ResaveFailed(error) => {
                        // The previously saved PNG and the row state stay untouched.
                        self.notice = Some((error, ERROR));
                    }
                    Event::Done => self.busy = false,
                },
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    for row in &mut self.rows {
                        if matches!(row.status, Status::Queued | Status::Running) {
                            row.status =
                                Status::Failed("Inference worker stopped unexpectedly.".to_owned());
                        }
                    }
                    self.busy = false;
                    break;
                }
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

    /// Persists the current preferences, keeps the engine config in sync, and shows a
    /// visible error instead of silently dropping the change when the save fails.
    fn save_prefs(&mut self) {
        self.config.backend = self.prefs.backend;
        self.config.model = self.prefs.model.clone();
        if let Err(error) = settings::save(&self.prefs) {
            self.notice = Some((format!("Failed to save settings: {error:#}"), ERROR));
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
                        if ui
                            .selectable_value(&mut self.prefs.backend, backend, name)
                            .clicked()
                        {
                            self.save_prefs();
                        }
                    });
                }
            });
            ui.add_space(8.0);
            if ui
                .checkbox(
                    &mut self.prefs.flip_ensemble,
                    "High-precision edges (2x flip ensemble)",
                )
                .changed()
            {
                self.save_prefs();
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong("Strength");
                if strength_slider(ui, &mut self.prefs.strength) {
                    self.save_prefs();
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
                    self.prefs.model = Some(path);
                    self.save_prefs();
                }
                if self.prefs.model.is_some()
                    && ui
                        .add_enabled(!self.busy, egui::Button::new("Reset default"))
                        .clicked()
                {
                    self.prefs.model = None;
                    self.save_prefs();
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
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(menu::platform_menu_name());
                ui.label(
                    RichText::new(if self.menu_installed {
                        "Installed"
                    } else {
                        "Not installed"
                    })
                    .color(if self.menu_installed { ACCENT } else { MUTED }),
                );
            });

            #[cfg(any(windows, target_os = "macos"))]
            {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(format!("Add {}…", menu::platform_menu_name()))
                        .clicked()
                    {
                        let result = std::env::current_exe()
                            .map_err(anyhow::Error::from)
                            .and_then(|exe| {
                                let exe = ben3_cutout::strip_windows_verbatim(
                                    std::fs::canonicalize(&exe).unwrap_or(exe),
                                );
                                #[cfg(target_os = "macos")]
                                anyhow::ensure!(
                                    !exe.to_string_lossy().contains("/AppTranslocation/"),
                                    "Move BEN3 Cutout.app to Applications before adding the Quick Action."
                                );
                                menu::install(&exe)
                            });
                        self.menu_installed = menu::is_installed();
                        self.notice = Some(match result {
                            Ok(()) => (format!("{} added.", menu::platform_menu_name()), ACCENT),
                            Err(error) => (format!("{error:#}"), ERROR),
                        });
                    }
                    if ui
                        .button(format!("Remove {}…", menu::platform_menu_name()))
                        .clicked()
                    {
                        let result = menu::uninstall();
                        self.menu_installed = menu::is_installed();
                        self.notice = Some(match result {
                            Ok(()) => (format!("{} removed.", menu::platform_menu_name()), ACCENT),
                            Err(error) => (format!("{error:#}"), ERROR),
                        });
                    }
                });
                ui.label(RichText::new(menu::install_hint()).color(MUTED).size(12.0));
            }

            #[cfg(not(any(windows, target_os = "macos")))]
            {
                ui.label(RichText::new(menu::install_hint()).color(MUTED).size(12.0));
            }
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

    fn results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
        let selected = self.selected;
        // Live strength preview: when the slider moved since this row's preview was
        // drawn, recomposite the stored <=960px pixels with the stored model mask (no
        // model re-inference) and drop the GPU textures so they re-upload below
        // on this same frame.
        if let Status::Saved(saved) = &mut self.rows[selected].status
            && saved.preview_strength != self.prefs.strength
        {
            saved.transparent = compose_preview_thumbnail(
                saved.original_rgba.as_ref(),
                saved.thumb_mask.as_deref(),
                self.prefs.strength,
            );
            saved.preview_strength = self.prefs.strength;
            self.active_textures = None;
        }
        // Upload GPU textures for the selected row only, and only once per selection,
        // so the other rows keep their thumbnails in system memory instead of VRAM.
        let (original, transparent) = match &self.rows[selected].status {
            Status::Saved(saved) => {
                if self
                    .active_textures
                    .as_ref()
                    .is_none_or(|(index, _, _)| *index != selected)
                {
                    self.active_textures = Some((
                        selected,
                        saved.original.as_ref().map(|image| {
                            ctx.load_texture(
                                "original",
                                image.clone(),
                                egui::TextureOptions::LINEAR,
                            )
                        }),
                        saved.transparent.as_ref().map(|image| {
                            ctx.load_texture("cutout", image.clone(), egui::TextureOptions::LINEAR)
                        }),
                    ));
                }
                match self.active_textures.as_ref() {
                    Some((_, original, transparent)) => (original.as_ref(), transparent.as_ref()),
                    None => (None, None),
                }
            }
            _ => {
                self.active_textures = None;
                (None, None)
            }
        };
        let row = &self.rows[self.selected];
        ui.label(RichText::new(filename(&row.file)).color(MUTED));
        ui.add_space(6.0);
        let mut save_settings = false;
        let mut resave_request: Option<WorkerRequest> = None;
        match &row.status {
            Status::Saved(saved) => {
                let cutout = &saved.cutout;
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{} × {}", cutout.width, cutout.height));
                    ui.label(
                        RichText::new(format!(
                            "{} · {} ms",
                            cutout.device.label(),
                            cutout.elapsed_ms
                        ))
                        .color(ACCENT),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Compare").color(MUTED));
                    for (mode, name) in [
                        (CompareMode::SideBySide, "Side-by-side"),
                        (CompareMode::SplitSlider, "Split slider"),
                    ] {
                        if ui
                            .selectable_value(&mut self.prefs.compare_mode, mode, name)
                            .clicked()
                        {
                            save_settings = true;
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("Backdrop").color(MUTED));
                    for (backdrop, name) in [
                        (PreviewBackground::Checkerboard, "Checker"),
                        (PreviewBackground::Dark, "Dark"),
                        (PreviewBackground::Light, "Light"),
                        (PreviewBackground::Green, "Green"),
                    ] {
                        if ui
                            .selectable_value(&mut self.prefs.preview_bg, backdrop, name)
                            .clicked()
                        {
                            save_settings = true;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Strength").color(MUTED));
                    if strength_slider(ui, &mut self.prefs.strength) {
                        save_settings = true;
                    }
                    if self.prefs.strength != saved.saved_strength
                        && ui
                            .add_enabled(!self.busy, egui::Button::new("Save adjusted PNG"))
                            .clicked()
                    {
                        resave_request = Some(WorkerRequest::Resave {
                            index: selected,
                            input: cutout.input.clone(),
                            model_mask: Arc::clone(&saved.model_mask),
                            mask_size: saved.mask_size,
                            strength: self.prefs.strength,
                        });
                    }
                });
                ui.add_space(6.0);
                let original_bg = if self.prefs.preview_bg == PreviewBackground::Dark {
                    PreviewBackground::Dark
                } else {
                    PreviewBackground::Checkerboard
                };
                let preview_height = (ui.available_height() - 190.0).clamp(140.0, 420.0);
                match self.prefs.compare_mode {
                    CompareMode::SideBySide => {
                        ui.columns(2, |columns| {
                            preview(
                                &mut columns[0],
                                "Original",
                                original,
                                original_bg,
                                preview_height,
                            );
                            preview(
                                &mut columns[1],
                                "Transparent PNG",
                                transparent,
                                self.prefs.preview_bg,
                                preview_height,
                            );
                        });
                    }
                    CompareMode::SplitSlider => {
                        split_preview(
                            ui,
                            &mut self.split,
                            self.prefs.preview_bg,
                            original,
                            transparent,
                            preview_height,
                        );
                    }
                }
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Open output folder").clicked()
                        && let Err(error) = reveal_output(&cutout.output)
                    {
                        self.notice = Some((format!("{error:#}"), ERROR));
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
                    self.retry_row(self.selected);
                }
            }
        }
        if save_settings {
            self.save_prefs();
            ctx.request_repaint();
        }
        if let Some(request) = resave_request {
            self.busy = self.worker.send(request).is_ok();
            if self.busy {
                self.notice = None;
                ctx.request_repaint();
            } else {
                self.notice = Some((
                    "The inference worker stopped. Restart BEN3 Cutout.".to_owned(),
                    ERROR,
                ));
            }
        }
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        let (dropped, dragging) = ctx.input(|input| {
            let dropped: Vec<PathBuf> = input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect();
            (dropped, !input.raw.hovered_files.is_empty())
        });
        if !dropped.is_empty() {
            if self.busy {
                self.notice = Some(("Wait for the current batch to finish.".to_owned(), MUTED));
            } else {
                let expanded = collect_dropped_images(&dropped);
                if expanded.is_empty() {
                    self.notice = Some(("No supported images found.".to_owned(), MUTED));
                } else {
                    self.submit(expanded);
                }
            }
        }
        if !self.busy
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::O))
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
                                workspace_height - if self.settings { 300.0 } else { 48.0 };
                            self.empty(ui, dragging, height.max(250.0));
                        } else {
                            self.results(ui, ctx);
                        }
                    });
            });
    }
}

/// Inference thread. [`WorkerRequest::Batch`] items run through the model and keep
/// the full-resolution quantized mask, so a later [`WorkerRequest::Resave`] can
/// rewrite the PNG at a new strength without re-running inference.
fn process_batches(requests: Receiver<WorkerRequest>, updates: Sender<Event>, ctx: egui::Context) {
    let send = |event| {
        let connected = updates.send(event).is_ok();
        ctx.request_repaint();
        connected
    };
    let mut warm: Option<(Config, Engine)> = None;
    for request in requests {
        match request {
            WorkerRequest::Batch(batch) => {
                let mut load_error = None;
                for (index, input) in batch.items {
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
                        match engine.cut_with_mask(
                            &job,
                            CutOptions {
                                flip_ensemble: batch.flip_ensemble,
                                strength: batch.strength,
                            },
                        ) {
                            Ok((cutout, alpha, mask_size)) => {
                                let original_rgba = thumbnail_rgba(&cutout.input);
                                let original = original_rgba.as_ref().map(color_image_from_rgba);
                                let thumb_mask = original_rgba.as_ref().map(|rgba| {
                                    sample_mask_for_dimensions(
                                        &alpha,
                                        mask_size,
                                        rgba.width(),
                                        rgba.height(),
                                    )
                                });
                                let transparent = compose_preview_thumbnail(
                                    original_rgba.as_ref(),
                                    thumb_mask.as_deref(),
                                    batch.strength,
                                );
                                let model_mask = Arc::from(quantize_mask_u16(&alpha));
                                Event::Finished(
                                    index,
                                    Box::new(Completed {
                                        cutout,
                                        original,
                                        transparent,
                                        original_rgba,
                                        thumb_mask,
                                        model_mask,
                                        mask_size,
                                        preview_strength: batch.strength,
                                        saved_strength: batch.strength,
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
            WorkerRequest::Resave {
                index,
                input,
                model_mask,
                mask_size,
                strength,
            } => {
                let event =
                    match recompose_and_save_png(&input, None, &model_mask, mask_size, strength) {
                        Ok(output) => Event::Resaved(index, output, strength),
                        Err(error) => Event::ResaveFailed(format!("{error:#}")),
                    };
                if !send(event) {
                    return;
                }
                if !send(Event::Done) {
                    return;
                }
            }
        }
    }
}

/// Decodes `path` and downscales it to at most 960px on the long side, keeping the
/// raw unpremultiplied pixels so the live strength preview recomposites exactly
/// like the full-size save.
fn thumbnail_rgba(path: &Path) -> Option<image::RgbaImage> {
    load_image(path)
        .ok()
        .map(|img| img.thumbnail(960, 960).into_rgba8())
}

fn color_image_from_rgba(image: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

/// Recomposites the thumbnail at `strength` from the raw input pixels and the model
/// mask resampled to the thumbnail's size, matching the full-size compositor. The
/// result stays a CPU image; the caller uploads it as a GPU texture only when shown.
fn compose_preview_thumbnail(
    original_rgba: Option<&image::RgbaImage>,
    thumb_mask: Option<&[f32]>,
    strength: i8,
) -> Option<egui::ColorImage> {
    let original = original_rgba?;
    let mask = thumb_mask?;
    let mut bytes = Vec::with_capacity(original.as_raw().len());
    for (pixel, mask) in original.as_raw().as_chunks::<4>().0.iter().zip(mask) {
        let alpha = (f32::from(pixel[3]) * adjust_mask(*mask, strength)).round() as u8;
        if alpha == 0 {
            bytes.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            bytes.extend_from_slice(&[pixel[0], pixel[1], pixel[2], alpha]);
        }
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [original.width() as usize, original.height() as usize],
        &bytes,
    ))
}

fn filename(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Image")
}

/// Expands dropped paths into image files. Dropped folders are walked recursively up
/// to [`DROP_DEPTH`] levels, keeping supported images whose name is not a previous
/// `_cutout` output, while files dropped directly are all kept. Collection stops at
/// [`DROP_LIMIT`] entries so the caller can still report the batch limit for larger
/// folders.
fn collect_dropped_images(dropped: &[PathBuf]) -> Vec<PathBuf> {
    let mut collected = Vec::new();
    for path in dropped {
        if path.is_dir() {
            walk_images(path, 0, &mut collected);
        } else {
            collected.push(path.clone());
        }
        if collected.len() >= DROP_LIMIT {
            break;
        }
    }
    collected
}

/// Recursively collects supported images below `directory`, sorted by path. Directory
/// symlinks are not followed, so a cyclic link tree cannot recurse or duplicate
/// entries forever.
fn walk_images(directory: &Path, depth: usize, collected: &mut Vec<PathBuf>) {
    if depth > DROP_DEPTH || collected.len() >= DROP_LIMIT {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<std::fs::DirEntry> = entries.filter_map(|entry| entry.ok()).collect();
    entries.sort_by_key(|entry| entry.path());
    for entry in entries {
        let path = entry.path();
        if path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            walk_images(&path, depth + 1, collected);
        } else if is_supported_image(&path) {
            collected.push(path);
        }
        if collected.len() >= DROP_LIMIT {
            return;
        }
    }
}

/// Whether `path` is an image the engine accepts that is not a cutout this app
/// previously generated.
fn is_supported_image(path: &Path) -> bool {
    let Some(extension) = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
    else {
        return false;
    };
    if !SUPPORTED_EXTENSIONS.contains(&extension.as_str()) {
        return false;
    }
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    !is_generated_cutout_stem(&stem)
}

/// Whether a file stem names a cutout this app previously generated: `name_cutout`,
/// or a duplicate download of one such as `name_cutout (2)` with ASCII digits between
/// the parentheses. Anything else — including stems that merely contain "cutout",
/// like `hero_cutout_ref` — is kept as an input image.
fn is_generated_cutout_stem(stem: &str) -> bool {
    if stem.ends_with("_cutout") {
        return true;
    }
    if !stem.ends_with(')') {
        return false;
    }
    let Some(open) = stem.rfind(" (") else {
        return false;
    };
    if !stem[..open].ends_with("_cutout") {
        return false;
    }
    let digits = &stem[open + 2..stem.len() - 1];
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// Generates the 64x64 RGBA window icon: a dark-purple rounded tile with a crisp
/// lavender border and the 3x3 cutout checkerboard emblem from the empty state.
fn app_icon() -> egui::IconData {
    let mut rgba = vec![0_u8; ICON_SIZE * ICON_SIZE * 4];
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let px = (index % ICON_SIZE) as f32 + 0.5;
        let py = (index / ICON_SIZE) as f32 + 0.5;
        let tile = rounded_square_distance(
            px,
            py,
            ICON_CENTER,
            ICON_CENTER,
            ICON_TILE_HALF,
            ICON_TILE_RADIUS,
        );
        let coverage = (0.5 - tile).clamp(0.0, 1.0);
        if coverage <= 0.0 {
            // Outside the tile: keep the tile color in the transparent pixels so the
            // icon does not fringe when the system scales it down.
            pixel[..3].copy_from_slice(&ICON_PURPLE);
            pixel[3] = 0;
            continue;
        }
        let fill = (0.5 - tile - ICON_BORDER_WIDTH).clamp(0.0, 1.0);
        let color = lerp_color(ICON_LAVENDER, emblem_color(px, py), fill);
        pixel[..3].copy_from_slice(&color);
        pixel[3] = (coverage * 255.0).round() as u8;
    }
    egui::IconData {
        width: ICON_SIZE as u32,
        height: ICON_SIZE as u32,
        rgba,
    }
}

/// Emblem checkerboard color for a pixel: lavender on the filled cells of the 3x3
/// grid, tile purple everywhere else.
fn emblem_color(px: f32, py: f32) -> [u8; 3] {
    let emblem_max = ICON_EMBLEM_MIN + ICON_EMBLEM_CELLS as f32 * ICON_EMBLEM_CELL;
    let in_emblem =
        (ICON_EMBLEM_MIN..emblem_max).contains(&px) && (ICON_EMBLEM_MIN..emblem_max).contains(&py);
    if !in_emblem {
        return ICON_PURPLE;
    }
    let cell_x = ((px - ICON_EMBLEM_MIN) / ICON_EMBLEM_CELL) as usize;
    let cell_y = ((py - ICON_EMBLEM_MIN) / ICON_EMBLEM_CELL) as usize;
    if (cell_x + cell_y).is_multiple_of(2) {
        ICON_LAVENDER
    } else {
        ICON_PURPLE
    }
}

/// Linearly interpolates between two RGB colors; `t = 1.0` returns `to`.
fn lerp_color(from: [u8; 3], to: [u8; 3], t: f32) -> [u8; 3] {
    let channel = |index: usize| {
        (from[index] as f32 + (to[index] as f32 - from[index] as f32) * t).round() as u8
    };
    [channel(0), channel(1), channel(2)]
}

/// Signed distance from a point to a rounded square centered on `(cx, cy)` with the
/// given half extent and corner radius; negative inside the shape.
fn rounded_square_distance(px: f32, py: f32, cx: f32, cy: f32, half: f32, radius: f32) -> f32 {
    let qx = (px - cx).abs() - (half - radius);
    let qy = (py - cy).abs() - (half - radius);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

/// Opens the folder containing `path` in the platform file manager, highlighting the
/// file where the platform supports it, and reaps the spawned child where the
/// platform would otherwise leave a zombie.
#[cfg(windows)]
fn reveal_output(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Verbatim `\\?\...` paths make explorer's /select highlight fail, and its
    // argument parser is quirky, so pass the select clause as one raw argument.
    let clean = ben3_cutout::strip_windows_verbatim(path.to_path_buf());
    if clean.is_file() {
        let text = clean.display().to_string();
        if !text.contains('"') {
            return std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{text}\""))
                .spawn()
                .map(|_| ());
        }
    }
    let folder = clean.parent().unwrap_or(Path::new("."));
    std::process::Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "macos")]
fn reveal_output(path: &Path) -> std::io::Result<()> {
    let child = if path.is_file() {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()?
    } else {
        let folder = path.parent().unwrap_or(Path::new("."));
        std::process::Command::new("open").arg(folder).spawn()?
    };
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn reveal_output(path: &Path) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let child = std::process::Command::new("xdg-open").arg(folder).spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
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
    if let Some(data) = cjk_font_candidates()
        .into_iter()
        .find_map(|path| std::fs::read(path).ok())
    {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("cjk".to_owned(), egui::FontData::from_owned(data).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("cjk".to_owned());
        ctx.set_fonts(fonts);
    }
}

/// Candidate system CJK font files for the current platform, in preference order.
fn cjk_font_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        if let Some(windows) = std::env::var_os("WINDIR") {
            let fonts = PathBuf::from(windows).join("Fonts");
            candidates.push(fonts.join("meiryo.ttc"));
            candidates.push(fonts.join("YuGothM.ttc"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        ));
        candidates.push(PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"));
        candidates.push(PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc"));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        candidates.push(PathBuf::from(
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        ));
    }
    candidates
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

/// Compact cutout-strength slider shared by the settings card and the results
/// toolbar: `+n`/`-n` value formatting plus a small `Reset` back to `0`. Returns
/// whether the value changed, so callers can persist it or recomposite the preview.
fn strength_slider(ui: &mut egui::Ui, strength: &mut i8) -> bool {
    let changed = ui
        .add(
            egui::Slider::new(strength, MIN_STRENGTH..=MAX_STRENGTH).custom_formatter(
                |value, _| {
                    let n = value.round() as i32;
                    if n > 0 {
                        format!("+{n}")
                    } else {
                        format!("{n}")
                    }
                },
            ),
        )
        .changed();
    if *strength != 0 && ui.button("Reset").clicked() {
        *strength = 0;
        return true;
    }
    changed
}

fn preview(
    ui: &mut egui::Ui,
    label: &str,
    texture: Option<&TextureHandle>,
    bg: PreviewBackground,
    height: f32,
) {
    card().inner_margin(12.0).show(ui, |ui| {
        ui.strong(label);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.0), height),
            Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        draw_backdrop(&painter, rect, bg);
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

/// Single wide compare card: the original on the left of a draggable divider and the
/// transparent cutout on the right, over the selected preview backdrop.
fn split_preview(
    ui: &mut egui::Ui,
    split: &mut f32,
    bg: PreviewBackground,
    original: Option<&TextureHandle>,
    transparent: Option<&TextureHandle>,
    height: f32,
) {
    card().inner_margin(12.0).show(ui, |ui| {
        ui.strong("Compare (drag divider)");
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.0), height),
            Sense::click_and_drag(),
        );
        let size = original
            .or(transparent)
            .map(|texture| texture.size_vec2())
            .unwrap_or(Vec2::splat(1.0));
        let scale = (rect.width() / size.x.max(1.0)).min(rect.height() / size.y.max(1.0));
        // The divider maps onto the fitted image area, not the whole card, so the
        // pointer lands exactly where the split line is drawn.
        let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
        if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            *split =
                ((pointer.x - image_rect.left()) / image_rect.width().max(1.0)).clamp(0.02, 0.98);
        }
        if response.hovered()
            && response
                .hover_pos()
                .is_some_and(|pointer| image_rect.contains(pointer))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let painter = ui.painter_at(rect);
        draw_backdrop(&painter, rect, bg);
        let split_x = image_rect.left() + image_rect.width() * *split;
        if let Some(texture) = original {
            ui.painter_at(egui::Rect::from_min_max(
                image_rect.min,
                egui::pos2(split_x, image_rect.bottom()),
            ))
            .image(
                texture.id(),
                image_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if let Some(texture) = transparent {
            ui.painter_at(egui::Rect::from_min_max(
                egui::pos2(split_x, image_rect.top()),
                image_rect.max,
            ))
            .image(
                texture.id(),
                image_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let knob = egui::pos2(split_x, image_rect.center().y);
        painter.line_segment(
            [
                egui::pos2(split_x, image_rect.top()),
                egui::pos2(split_x, image_rect.bottom()),
            ],
            egui::Stroke::new(2.0_f32, ACCENT),
        );
        painter.circle_filled(knob, 10.0_f32, SURFACE);
        painter.circle_stroke(knob, 10.0_f32, egui::Stroke::new(2.0_f32, ACCENT));
    });
}

/// Fills `rect` with the selected preview backdrop style.
fn draw_backdrop(painter: &egui::Painter, rect: egui::Rect, bg: PreviewBackground) {
    match bg {
        PreviewBackground::Checkerboard => {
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
        }
        PreviewBackground::Dark => {
            painter.rect_filled(rect, 0, Color32::from_rgb(24, 24, 28));
        }
        PreviewBackground::Light => {
            painter.rect_filled(rect, 0, Color32::from_rgb(240, 242, 246));
        }
        PreviewBackground::Green => {
            painter.rect_filled(rect, 0, Color32::from_rgb(38, 178, 96));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_generated_cutout_stem;

    #[test]
    fn generated_cutout_stems_are_detected() {
        assert!(is_generated_cutout_stem("photo_cutout"));
        assert!(is_generated_cutout_stem("photo_cutout (2)"));
        assert!(is_generated_cutout_stem("photo_cutout (12)"));
        assert!(is_generated_cutout_stem("はるか_cutout (3)"));
    }

    #[test]
    fn other_stems_stay_input_images() {
        assert!(!is_generated_cutout_stem("hero_cutout_ref"));
        assert!(!is_generated_cutout_stem("photo"));
        assert!(!is_generated_cutout_stem("photo (2)"));
        assert!(!is_generated_cutout_stem("cutout (2)"));
        assert!(!is_generated_cutout_stem("photo_cutout (x)"));
        assert!(!is_generated_cutout_stem("photo_cutout ()"));
        assert!(!is_generated_cutout_stem("photo_cutout (2"));
        assert!(!is_generated_cutout_stem(""));
    }
}
