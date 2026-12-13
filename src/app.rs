use crate::video::{
    self, ConversionEvent, ConversionOptions, ConversionRequest, DitherMode, VideoInfo,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

pub struct FrameglintApp {
    input_path: Option<PathBuf>,
    output_path: Option<PathBuf>,
    video_info: Option<VideoInfo>,
    start_seconds: String,
    duration_seconds: String,
    fps: u32,
    width: u32,
    dither_mode: DitherMode,
    loop_forever: bool,
    progress: f32,
    status: String,
    ffmpeg_available: bool,
    ffprobe_available: bool,
    conversion: Option<Receiver<ConversionEvent>>,
    cancel_sender: Option<Sender<()>>,
}

impl FrameglintApp {
    pub fn new(creation_context: &eframe::CreationContext<'_>) -> Self {
        creation_context.egui_ctx.set_theme(egui::Theme::Dark);
        let mut style = (*creation_context.egui_ctx.style_of(egui::Theme::Dark)).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = egui::Color32::from_rgb(16, 22, 19);
        style.visuals.window_fill = egui::Color32::from_rgb(16, 22, 19);
        style.visuals.extreme_bg_color = egui::Color32::from_rgb(10, 14, 12);
        style.visuals.faint_bg_color = egui::Color32::from_rgb(25, 34, 29);
        style.visuals.code_bg_color = egui::Color32::from_rgb(22, 31, 26);
        style.visuals.text_color = egui::Color32::from_rgb(226, 234, 228);
        style.visuals.weak_text_color = egui::Color32::from_rgb(145, 158, 149);
        style.visuals.selection.bg_fill = egui::Color32::from_rgb(43, 72, 53);
        style.visuals.selection.stroke =
            egui::Stroke::new(1.0, egui::Color32::from_rgb(126, 171, 137));

        let widgets = &mut style.visuals.widgets;
        widgets.noninteractive.bg_fill = egui::Color32::from_rgb(22, 30, 25);
        widgets.noninteractive.bg_stroke =
            egui::Stroke::new(1.0, egui::Color32::from_rgb(43, 54, 47));
        widgets.inactive.bg_fill = egui::Color32::from_rgb(29, 40, 33);
        widgets.inactive.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(54, 68, 58));
        widgets.hovered.bg_fill = egui::Color32::from_rgb(42, 62, 47);
        widgets.hovered.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(91, 133, 100));
        widgets.active.bg_fill = egui::Color32::from_rgb(49, 79, 57);
        widgets.active.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(126, 171, 137));

        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.interact_size.y = 32.0;
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(23.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.0));
        creation_context
            .egui_ctx
            .set_style_of(egui::Theme::Dark, style);

        Self {
            input_path: None,
            output_path: None,
            video_info: None,
            start_seconds: "0".to_owned(),
            duration_seconds: "5".to_owned(),
            fps: 15,
            width: 720,
            dither_mode: DitherMode::Sierra,
            loop_forever: true,
            progress: 0.0,
            status: "Choose a video to get started.".to_owned(),
            ffmpeg_available: video::find_tool("ffmpeg").is_ok(),
            ffprobe_available: video::find_tool("ffprobe").is_ok(),
            conversion: None,
            cancel_sender: None,
        }
    }

    fn choose_video(&mut self) {
        let selected = rfd::FileDialog::new()
            .add_filter("Video files", &["mp4", "mov", "mkv", "webm", "avi"])
            .pick_file();

        if let Some(path) = selected {
            self.input_path = Some(path.clone());
            self.output_path = Some(path.with_extension("gif"));
            self.video_info = None;

            match video::probe_video(&path) {
                Ok(info) => {
                    self.duration_seconds = info.duration_seconds.min(5.0).to_string();
                    self.video_info = Some(info);
                    self.status = "Video loaded. Adjust the export settings.".to_owned();
                }
                Err(error) => self.status = error,
            }
        }
    }

    fn choose_output(&mut self) {
        let dialog = rfd::FileDialog::new()
            .add_filter("GIF image", &["gif"])
            .set_file_name("frameglint.gif");

        if let Some(path) = dialog.save_file() {
            self.output_path = Some(path);
        }
    }

    fn start_conversion(&mut self) {
        let (Some(input), Some(output)) = (&self.input_path, &self.output_path) else {
            self.status = "Choose both an input video and an output location.".to_owned();
            return;
        };

        let start = match self.start_seconds.trim().parse::<f64>() {
            Ok(value) => value,
            Err(_) => {
                self.status = "Start time must be a number.".to_owned();
                return;
            }
        };
        let duration = match self.duration_seconds.trim().parse::<f64>() {
            Ok(value) => value,
            Err(_) => {
                self.status = "Duration must be a number.".to_owned();
                return;
            }
        };

        let Some(info) = &self.video_info else {
            self.status = "Load a valid video before exporting.".to_owned();
            return;
        };
        if let Err(error) = video::validate_trim(start, duration, info.duration_seconds) {
            self.status = error;
            return;
        }
        if let Err(error) = video::validate_output_path(input, output) {
            self.status = error;
            return;
        }

        let input = input.clone();
        let output = output.clone();
        let fps = self.fps;
        let width = self.width;
        let dither_mode = self.dither_mode;
        let loop_forever = self.loop_forever;
        let (event_sender, event_receiver) = mpsc::channel();
        let (cancel_sender, cancel_receiver) = mpsc::channel();

        self.conversion = Some(event_receiver);
        self.cancel_sender = Some(cancel_sender);
        self.progress = 0.0;
        self.status = "Creating your GIF…".to_owned();

        thread::spawn(move || {
            let request = ConversionRequest {
                input,
                output,
                options: ConversionOptions {
                    start_seconds: start,
                    duration_seconds: duration,
                    fps,
                    width,
                    dither_mode,
                    loop_forever,
                },
            };
            let result = video::convert_to_gif(request, cancel_receiver, event_sender.clone());
            let _ = event_sender.send(ConversionEvent::Finished(result));
        });
    }

    fn cancel_conversion(&mut self) {
        if let Some(sender) = self.cancel_sender.take() {
            let _ = sender.send(());
            self.status = "Stopping conversion…".to_owned();
        }
    }

    fn check_conversion(&mut self) {
        let events: Vec<ConversionEvent> = self
            .conversion
            .as_ref()
            .map(|receiver| receiver.try_iter().collect())
            .unwrap_or_default();

        for event in events {
            match event {
                ConversionEvent::Progress(progress) => self.progress = progress,
                ConversionEvent::Finished(result) => {
                    self.conversion = None;
                    self.cancel_sender = None;
                    self.status = match result {
                        Ok(()) => "GIF exported successfully.".to_owned(),
                        Err(error) => format!("Export failed: {error}"),
                    };
                }
            }
        }
    }
}

impl eframe::App for FrameglintApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.check_conversion();

        ui.spacing_mut().item_spacing = egui::vec2(10.0, 9.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("●")
                        .color(egui::Color32::from_rgb(126, 171, 137))
                        .size(18.0),
                );
                ui.vertical(|ui| {
                    ui.heading("Frameglint");
                    ui.label(
                        egui::RichText::new("MAKE MOMENTS MOVE")
                            .size(10.5)
                            .strong()
                            .color(egui::Color32::from_rgb(145, 158, 149)),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tools_ready = self.ffmpeg_available && self.ffprobe_available;
                    let (label, color) = if tools_ready {
                        ("FFMPEG READY", egui::Color32::from_rgb(126, 171, 137))
                    } else {
                        ("FFMPEG REQUIRED", egui::Color32::from_rgb(218, 181, 106))
                    };
                    ui.label(egui::RichText::new(label).size(10.5).strong().color(color));
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(8.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("01  /  SOURCE VIDEO").size(11.0).strong().color(egui::Color32::from_rgb(145, 158, 149)));
                if ui.button("Browse video…").clicked() && self.conversion.is_none() {
                    self.choose_video();
                }

                if let Some(path) = &self.input_path {
                    ui.label(path.display().to_string());
                } else {
                    ui.weak("MP4, MOV, MKV, WebM or AVI");
                }

                if let Some(info) = &self.video_info {
                    ui.label(format!(
                        "{} × {} · {:.1} seconds",
                        info.width, info.height, info.duration_seconds
                    ));
                }
            });

            ui.add_space(12.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("02  /  GIF SETTINGS").size(11.0).strong().color(egui::Color32::from_rgb(145, 158, 149)));
                egui::Grid::new("export_settings")
                    .num_columns(2)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("Start time (seconds)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.start_seconds)
                                .desired_width(100.0),
                        );
                        ui.end_row();

                        ui.label("Duration (seconds)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.duration_seconds)
                                .desired_width(100.0),
                        );
                        ui.end_row();

                        ui.label("Frame rate");
                        ui.add(egui::Slider::new(&mut self.fps, 1..=60).suffix(" FPS"));
                        ui.end_row();

                        ui.label("Output width");
                        ui.add(egui::Slider::new(&mut self.width, 64..=1920).suffix(" px"));
                        ui.end_row();

                        ui.label("Dithering");
                        egui::ComboBox::from_id_salt("dither_mode")
                            .selected_text(self.dither_mode.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.dither_mode,
                                    DitherMode::Sierra,
                                    DitherMode::Sierra.label(),
                                );
                                ui.selectable_value(
                                    &mut self.dither_mode,
                                    DitherMode::Bayer,
                                    DitherMode::Bayer.label(),
                                );
                                ui.selectable_value(
                                    &mut self.dither_mode,
                                    DitherMode::FloydSteinberg,
                                    DitherMode::FloydSteinberg.label(),
                                );
                                ui.selectable_value(
                                    &mut self.dither_mode,
                                    DitherMode::None,
                                    DitherMode::None.label(),
                                );
                            });
                        ui.end_row();

                        ui.label("Animation");
                        ui.checkbox(&mut self.loop_forever, "Loop continuously");
                        ui.end_row();
                    });

                ui.label("Height is calculated automatically to preserve the video's aspect ratio.");
                ui.label("Dithering controls how colors are approximated in the GIF palette.");
                if let Some(info) = &self.video_info {
                    ui.weak(format!(
                        "Valid range: 0–{:.2} seconds. The selected clip must end within this range.",
                        info.duration_seconds
                    ));
                }
            });

            ui.add_space(12.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("03  /  EXPORT").size(11.0).strong().color(egui::Color32::from_rgb(145, 158, 149)));
                if ui.button("Choose output file…").clicked() && self.conversion.is_none() {
                    self.choose_output();
                }
                if let Some(path) = &self.output_path {
                    ui.label(path.display().to_string());
                }

                let tools_ready = self.ffmpeg_available && self.ffprobe_available;
                if !tools_ready {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        "FFmpeg and FFprobe must be installed and available on PATH.",
                    );
                }

                let busy = self.conversion.is_some();
                let can_export = !busy && tools_ready && self.video_info.is_some();
                if ui
                    .add_enabled(
                        can_export,
                        egui::Button::new(
                            egui::RichText::new("Create GIF  →")
                                .strong()
                                .color(egui::Color32::from_rgb(235, 242, 236)),
                        )
                        .fill(egui::Color32::from_rgb(49, 79, 57))
                        .stroke(egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgb(91, 133, 100),
                        ))
                        .min_size(egui::vec2(156.0, 38.0)),
                    )
                    .clicked()
                {
                    self.start_conversion();
                }

                if busy {
                    ui.add(egui::ProgressBar::new(self.progress).show_percentage());
                    if ui.button("Cancel conversion").clicked() {
                        self.cancel_conversion();
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }

                ui.separator();
                ui.label(&self.status);
            });

            ui.add_space(12.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("LOCAL PROCESSING")
                        .size(10.5)
                        .strong()
                        .color(egui::Color32::from_rgb(126, 171, 137)),
                );
                ui.label(
                    egui::RichText::new("Your video never leaves this computer.")
                        .size(11.5)
                        .color(egui::Color32::from_rgb(145, 158, 149)),
                );
            });
        });
    }
}
