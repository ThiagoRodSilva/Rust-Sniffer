use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, StrokeKind};

use crate::scan::{FsNode, find_node, format_bytes, scan_directory};
use crate::treemap::{MIN_RECT_SIZE, TreemapRect, compute_treemap};

const DIR_COLORS: [Color32; 5] = [
    Color32::from_rgb(69, 123, 157),
    Color32::from_rgb(29, 53, 87),
    Color32::from_rgb(16, 71, 92),
    Color32::from_rgb(87, 117, 144),
    Color32::from_rgb(111, 143, 175),
];
const FILE_COLOR: Color32 = Color32::from_rgb(168, 218, 220);
const BORDER_COLOR: Color32 = Color32::from_rgb(20, 20, 24);
const LABEL_MIN_WIDTH: f32 = 60.0;
const LABEL_MIN_HEIGHT: f32 = 18.0;

pub struct SnifferApp {
    root: FsNode,
    /// Focused node; always inside `scan_root`.
    focus: PathBuf,
    /// Directory that "Reescanear" scans and that zooming cannot escape.
    scan_root: PathBuf,
    max_depth: usize,
    scan_rx: Option<Receiver<FsNode>>,
    scanning: bool,
}

impl SnifferApp {
    pub fn new(scan_root: PathBuf) -> Self {
        let name = scan_root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| scan_root.display().to_string());
        let mut app = Self {
            root: FsNode::new(name, scan_root.clone(), true),
            focus: scan_root.clone(),
            scan_root,
            max_depth: 4,
            scan_rx: None,
            scanning: false,
        };
        app.start_scan();
        app
    }

    fn start_scan(&mut self) {
        let (tx, rx) = mpsc::channel();
        let path = self.scan_root.clone();
        std::thread::spawn(move || {
            let node = scan_directory(&path);
            let _ = tx.send(node);
        });
        self.scan_rx = Some(rx);
        self.scanning = true;
    }

    fn poll_scan(&mut self) {
        let received = self.scan_rx.as_ref().map(|rx| rx.try_recv());
        match received {
            Some(Ok(node)) => {
                self.root = node;
                self.focus = self.root.path.clone();
                self.scan_rx = None;
                self.scanning = false;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.scan_rx = None;
                self.scanning = false;
            }
            _ => {}
        }
    }

    fn go_up(&mut self) {
        if self.focus == self.scan_root {
            return;
        }
        match self.focus.parent() {
            Some(parent) if parent.starts_with(&self.scan_root) => {
                self.focus = parent.to_path_buf();
            }
            _ => self.focus = self.scan_root.clone(),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("controls").show(ui, |ui| {
            ui.horizontal(|ui| {
                let can_go_up = self.focus != self.scan_root;
                if ui
                    .add_enabled(can_go_up, egui::Button::new("Subir nível"))
                    .clicked()
                {
                    self.go_up();
                }
                if ui
                    .add_enabled(!self.scanning, egui::Button::new("Reescanear"))
                    .clicked()
                {
                    self.start_scan();
                }
                ui.add(egui::Slider::new(&mut self.max_depth, 1..=12).text("Profundidade"));
                ui.separator();
                ui.label(format!("Foco: {}", self.focus.display()));
                if self.scanning {
                    ui.spinner();
                    ui.label("Varrendo...");
                }
            });
        });
    }

    fn draw_treemap(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        if area.width() <= 0.0 || area.height() <= 0.0 {
            return;
        }

        let rects = {
            let focus_node = find_node(&self.root, &self.focus).unwrap_or(&self.root);
            if focus_node.path != self.focus {
                self.focus = focus_node.path.clone();
            }
            compute_treemap(focus_node, area, self.max_depth, MIN_RECT_SIZE)
        };

        let painter = ui.painter();
        let mut next_focus: Option<PathBuf> = None;
        let mut go_up = false;

        for (index, item) in rects.iter().enumerate() {
            let fill = cell_color(item);
            painter.rect_filled(item.rect, CornerRadius::same(2), fill);
            painter.rect_stroke(
                item.rect,
                CornerRadius::same(2),
                Stroke::new(1.0, BORDER_COLOR),
                StrokeKind::Inside,
            );

            let response = ui
                .interact(
                    item.rect,
                    egui::Id::unique(("treemap-cell", index)),
                    egui::Sense::click(),
                )
                .on_hover_ui(|ui| tooltip(ui, item));

            if response.clicked() && item.is_dir {
                next_focus = Some(item.path.clone());
            }
            if response.secondary_clicked() {
                go_up = true;
            }

            if item.rect.width() >= LABEL_MIN_WIDTH && item.rect.height() >= LABEL_MIN_HEIGHT {
                let cell_painter = painter.with_clip_rect(item.rect);
                let center = item.rect.center();
                cell_painter.text(
                    egui::pos2(center.x, center.y - 8.0),
                    egui::Align2::CENTER_CENTER,
                    &item.name,
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
                cell_painter.text(
                    egui::pos2(center.x, center.y + 8.0),
                    egui::Align2::CENTER_CENTER,
                    format_bytes(item.size),
                    FontId::proportional(11.0),
                    Color32::from_gray(220),
                );
            }
        }

        if go_up {
            self.go_up();
        } else if let Some(path) = next_focus {
            self.focus = path;
        }
    }
}

fn cell_color(item: &TreemapRect) -> Color32 {
    if item.is_dir {
        DIR_COLORS[item.depth % DIR_COLORS.len()]
    } else {
        FILE_COLOR
    }
}

fn tooltip(ui: &mut egui::Ui, item: &TreemapRect) {
    ui.label(egui::RichText::new(&item.name).strong());
    ui.label(format_bytes(item.size));
    ui.label(item.path.display().to_string());
}

impl eframe::App for SnifferApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_scan();
        if self.scanning {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.top_bar(ui);
        egui::CentralPanel::default().show(ui, |ui| {
            self.draw_treemap(ui);
        });
    }
}
