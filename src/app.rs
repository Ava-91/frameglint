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
    pub fn new(_creation_context: &eframe::CreationContext<'_>) -> Self {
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
            let result =
                video::convert_to_gif(request, cancel_receiver, event_sender.clone());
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

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("Frameglint");
                ui.label("Make moments move.");
                ui.add_space(16.0);
            });

            ui.group(|ui| {
                ui.heading("1. Choose a video");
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
                ui.heading("2. Customize your GIF");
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
                ui.heading("3. Export");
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
                ui.add_enabled_ui(!busy && tools_ready && self.video_info.is_some(), |ui| {
                    if ui.button("Create GIF").clicked() {
                        self.start_conversion();
                    }
                });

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
            ui.weak("Your video stays on this computer. Frameglint does not upload files.");
        });
    }
}
