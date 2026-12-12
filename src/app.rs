use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, StrokeKind};

use crate::scan::{FsNode, ScanMsg, find_node, format_bytes, scan_directory_with_progress};
use crate::treemap::{MIN_RECT_SIZE, TreemapRect, compute_treemap};

const DIR_COLORS: [Color32; 5] = [
    Color32::from_rgb(56, 108, 176),
    Color32::from_rgb(34, 87, 122),
    Color32::from_rgb(26, 117, 96),
    Color32::from_rgb(90, 82, 150),
    Color32::from_rgb(44, 120, 150),
];
const FILE_COLOR: Color32 = Color32::from_rgb(86, 170, 150);
const BORDER_COLOR: Color32 = Color32::from_rgb(34, 36, 44);
const SELECT_STROKE: Color32 = Color32::from_rgb(255, 220, 90);
const HOVER_STROKE: Color32 = Color32::from_rgb(240, 240, 245);
const LABEL_MIN_WIDTH: f32 = 56.0;
const LABEL_MIN_HEIGHT: f32 = 18.0;
const LABEL_FULL_HEIGHT: f32 = 38.0;

pub struct SnifferApp {
    root: FsNode,
    /// Focused node; always inside `scan_root`.
    focus: PathBuf,
    /// Directory that "Reescanear" scans and that zooming cannot escape.
    scan_root: PathBuf,
    roots: Vec<PathBuf>,
    max_depth: usize,
    scan_rx: Option<Receiver<ScanMsg>>,
    scan_cancel: Arc<AtomicBool>,
    scanning: bool,
    skipped: u64,
    progress_entries: u64,
    progress_bytes: u64,
    error: Option<String>,
    rects: Vec<TreemapRect>,
    rects_key: Option<(PathBuf, usize, egui::Rect)>,
    selected: Option<PathBuf>,
    pending_delete: Option<PathBuf>,
    status: Option<String>,
}

impl SnifferApp {
    pub fn new(scan_root: PathBuf) -> Self {
        let scan_root = if std::fs::symlink_metadata(&scan_root)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false)
        {
            std::fs::canonicalize(&scan_root).unwrap_or(scan_root)
        } else {
            scan_root
        };
        let mut roots = list_roots();
        if !roots.iter().any(|p| p == &scan_root) {
            roots.insert(0, scan_root.clone());
        }
        let is_dir = scan_root.is_dir();
        let mut app = Self {
            root: FsNode::new(scan_root.clone(), is_dir),
            focus: scan_root.clone(),
            scan_root,
            roots,
            max_depth: 4,
            scan_rx: None,
            scan_cancel: Arc::new(AtomicBool::new(false)),
            scanning: false,
            skipped: 0,
            progress_entries: 0,
            progress_bytes: 0,
            error: None,
            rects: Vec::new(),
            rects_key: None,
            selected: None,
            pending_delete: None,
            status: None,
        };
        if is_dir {
            app.start_scan();
        } else {
            app.error = Some(format!("{} não é um diretório", app.scan_root.display()));
        }
        app
    }

    fn start_scan(&mut self) {
        if !self.scan_root.is_dir() {
            self.error = Some(format!("{} não é um diretório", self.scan_root.display()));
            return;
        }
        let (tx, rx) = mpsc::channel();
        let path = self.scan_root.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.scan_cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let (root, skipped) = scan_directory_with_progress(&path, &cancel, Some(tx.clone()));
            let _ = tx.send(ScanMsg::Done { root, skipped });
        });
        self.scan_rx = Some(rx);
        self.scanning = true;
        self.skipped = 0;
        self.progress_entries = 0;
        self.progress_bytes = 0;
        self.error = None;
        self.pending_delete = None;
    }

    fn cancel_scan(&mut self) {
        self.scan_cancel.store(true, Ordering::Relaxed);
        self.scan_rx = None;
        self.scanning = false;
    }

    fn poll_scan(&mut self) {
        let Some(rx) = self.scan_rx.as_ref() else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(ScanMsg::Progress { entries, bytes }) => {
                    self.progress_entries = entries;
                    self.progress_bytes = bytes;
                }
                Ok(ScanMsg::Done { root, skipped }) => {
                    self.root = root;
                    self.focus = self.root.path.clone();
                    self.skipped = skipped;
                    self.scan_rx = None;
                    self.scanning = false;
                    self.rects_key = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.scan_rx = None;
                    self.scanning = false;
                    self.error = Some("A varredura falhou".to_string());
                    break;
                }
            }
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

    fn select_root(&mut self, root: PathBuf) {
        if root == self.scan_root {
            return;
        }
        self.cancel_scan();
        self.scan_root = root.clone();
        self.focus = root.clone();
        self.root = FsNode::new(root.clone(), root.is_dir());
        self.rects.clear();
        self.rects_key = None;
        self.selected = None;
        self.pending_delete = None;
        self.status = None;
        self.error = None;
        if root.is_dir() {
            self.start_scan();
        } else {
            self.error = Some(format!("{} não é um diretório", root.display()));
        }
    }



    fn request_delete(&mut self) {
        let Some(path) = &self.selected else { return; };
        if path == &self.scan_root {
            self.status = Some("Não é possível excluir a raiz da varredura.".to_string());
            return;
        }
        if find_node(&self.root, path).is_some() {
            self.pending_delete = Some(path.clone());
        }
    }

    fn confirm_delete(&mut self) {
        let Some(path) = self.pending_delete.take() else {
            return;
        };
        if path == self.scan_root {
            self.status = Some("Não é possível excluir a raiz da varredura.".to_string());
            return;
        }
        let result = match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                let ft = meta.file_type();
                if ft.is_symlink() || ft.is_file() {
                    std::fs::remove_file(&path)
                } else if ft.is_dir() {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                }
            }
            Err(err) => Err(err),
        };
        match result {
            Ok(()) => {
                let msg = format!("Excluído: {}", path.display());
                if self.selected.as_ref() == Some(&path) {
                    self.selected = None;
                }
                if self.focus == path || self.focus.starts_with(&path) {
                    self.focus = self
                        .focus
                        .parent()
                        .filter(|p| p.starts_with(&self.scan_root))
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(|| self.scan_root.clone());
                }
                self.start_scan();
                self.status = Some(msg);
            }
            Err(err) => {
                self.status = Some(format!("Falha ao excluir {}: {}", path.display(), err));
            }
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
                let can_delete = self
                    .selected
                    .as_ref()
                    .map(|p| p != &self.scan_root)
                    .unwrap_or(false);
                if ui
                    .add_enabled(can_delete && !self.scanning, egui::Button::new("Excluir selecionado"))
                    .clicked()
                {
                    self.request_delete();
                }
                ui.add(egui::Slider::new(&mut self.max_depth, 1..=12).text("Profundidade"));
                ui.separator();
                ui.label("Disco:");
                let mut selected = self.scan_root.clone();
                egui::ComboBox::from_id_salt("disk-select")
                    .selected_text(self.scan_root.display().to_string())
                    .show_ui(ui, |ui| {
                        for root in &self.roots {
                            ui.selectable_value(&mut selected, root.clone(), root.display().to_string());
                        }
                    });
                if selected != self.scan_root {
                    self.select_root(selected);
                }
                ui.separator();
                ui.label(format!("Foco: {}", self.focus.display()));
                if self.skipped > 0 {
                    ui.label(format!("{} entradas ignoradas", self.skipped));
                }
            });
            if self.scanning {
                ui.horizontal(|ui| {
                    if ui.button("Cancelar").clicked() {
                        self.cancel_scan();
                    }
                    ui.add(
                        egui::ProgressBar::new(0.0)
                            .desired_width(220.0)
                            .animate(true)
                            .text("Varrendo..."),
                    );
                    ui.label(format!(
                        "{} itens · {} vistos",
                        self.progress_entries,
                        format_bytes(self.progress_bytes)
                    ));
                });
            }
            if let Some(status) = &self.status {
                ui.colored_label(Color32::from_rgb(255, 210, 120), status);
            }
        });
    }

    fn draw_treemap(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        if area.width() <= 0.0 || area.height() <= 0.0 {
            return;
        }

        let key = (self.focus.clone(), self.max_depth, area);
        if self.rects_key.as_ref() != Some(&key) {
            let focus_node = find_node(&self.root, &self.focus).unwrap_or(&self.root);
            if focus_node.path != self.focus {
                self.focus = focus_node.path.clone();
            }
            self.rects = compute_treemap(focus_node, area, self.max_depth, MIN_RECT_SIZE);
            self.rects_key = Some((self.focus.clone(), self.max_depth, area));
        }

        let response = ui.allocate_rect(area, egui::Sense::click());
        let hovered = response
            .hover_pos()
            .and_then(|pos| self.rects.iter().rev().find(|item| item.rect.contains(pos)));

        if let Some(item) = hovered {
            response.clone().on_hover_ui(|ui| tooltip(ui, item));
        }

        let painter = ui.painter();
        let hovered_path = hovered.map(|item| item.path.clone());
        for item in &self.rects {
            let is_selected = self.selected.as_ref() == Some(&item.path);
            let is_hovered = hovered_path.as_ref() == Some(&item.path);
            let mut fill = cell_color(item);
            if is_hovered {
                fill = brighten(fill, 1.12);
            } else if is_selected {
                fill = brighten(fill, 1.08);
            }
            let draw_rect = item.rect.shrink(1.0);
            if draw_rect.width() <= 0.0 || draw_rect.height() <= 0.0 {
                continue;
            }
            painter.rect_filled(draw_rect, CornerRadius::same(2), fill);

            let stroke = if is_selected {
                Stroke::new(2.0, SELECT_STROKE)
            } else if is_hovered {
                Stroke::new(1.5, HOVER_STROKE)
            } else if item.is_dir {
                Stroke::new(1.0, Color32::from_rgb(20, 22, 28))
            } else {
                Stroke::new(1.0, BORDER_COLOR)
            };
            painter.rect_stroke(draw_rect, CornerRadius::same(2), stroke, StrokeKind::Inside);

            if item.is_dir && draw_rect.width() >= LABEL_MIN_WIDTH && draw_rect.height() >= 20.0 {
                let header_h = 18.0_f32.min(draw_rect.height());
                let header_rect =
                    egui::Rect::from_min_max(draw_rect.min, egui::pos2(draw_rect.max.x, draw_rect.min.y + header_h));
                painter.rect_filled(header_rect, CornerRadius::same(2), brighten(fill, 0.88));
                painter.line_segment(
                    [header_rect.left_bottom(), header_rect.right_bottom()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 60)),
                );
                let cell_painter = painter.with_clip_rect(header_rect.shrink(2.0));
                let label = format!("{}/", item.name);
                cell_painter.text(
                    egui::pos2(header_rect.left() + 4.0, header_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(11.5),
                    Color32::from_rgb(248, 250, 252),
                );
                let size_text = format_bytes(item.size);
                cell_painter.text(
                    egui::pos2(header_rect.right() - 4.0, header_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    size_text,
                    FontId::proportional(10.0),
                    Color32::from_rgb(225, 232, 238),
                );
            } else if !item.is_dir && draw_rect.width() >= LABEL_MIN_WIDTH && draw_rect.height() >= LABEL_MIN_HEIGHT {
                let cell_painter = painter.with_clip_rect(draw_rect);
                let pad = 5.0;
                let left = draw_rect.left() + pad;
                let top = draw_rect.top() + pad;
                let text_color = Color32::from_rgb(245, 248, 250);
                let sub_color = Color32::from_rgb(220, 228, 235);
                if draw_rect.height() >= LABEL_FULL_HEIGHT {
                    cell_painter.text(
                        egui::pos2(left, top),
                        egui::Align2::LEFT_TOP,
                        &item.name,
                        FontId::proportional(12.0),
                        text_color,
                    );
                    cell_painter.text(
                        egui::pos2(left, top + 15.0),
                        egui::Align2::LEFT_TOP,
                        format_bytes(item.size),
                        FontId::proportional(10.5),
                        sub_color,
                    );
                } else {
                    cell_painter.text(
                        egui::pos2(left, draw_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &item.name,
                        FontId::proportional(10.5),
                        text_color,
                    );
                }
            }
        }

        let mut next_focus: Option<PathBuf> = None;
        let mut go_up = false;
        if response.clicked() {
            if let Some(item) = hovered {
                self.selected = Some(item.path.clone());
                if item.is_dir {
                    next_focus = Some(item.path.clone());
                }
            } else {
                self.selected = None;
            }
        }
        if response.secondary_clicked() && hovered.is_some() {
            go_up = true;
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

fn brighten(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        ((color.r() as f32) * factor).min(255.0) as u8,
        ((color.g() as f32) * factor).min(255.0) as u8,
        ((color.b() as f32) * factor).min(255.0) as u8,
    )
}

fn tooltip(ui: &mut egui::Ui, item: &TreemapRect) {
    ui.label(egui::RichText::new(&item.name).strong());
    ui.label(format_bytes(item.size));
    ui.label(if item.is_dir { "Pasta" } else { "Arquivo" });
    ui.label(item.path.display().to_string());
}

impl SnifferApp {
    fn draw_file_list(&mut self, ui: &mut egui::Ui) {
        let focus_node = find_node(&self.root, &self.focus).unwrap_or(&self.root);
        let total = focus_node.size.max(1);
        let mut next_focus: Option<PathBuf> = None;
        let mut next_select: Option<PathBuf> = None;

        ui.heading("Arquivos / Pastas");
        ui.label(format!(
            "Em foco: {} ({})",
            focus_node.path.display(),
            format_bytes(focus_node.size)
        ));
        ui.separator();

        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Grid::new("file-list")
                .striped(true)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    ui.strong("Tipo");
                    ui.strong("Nome");
                    ui.strong("Tamanho");
                    ui.strong("%");
                    ui.end_row();

                    let draw_row =
                        |ui: &mut egui::Ui,
                         child: &FsNode,
                         next_focus: &mut Option<PathBuf>,
                         next_select: &mut Option<PathBuf>| {
                            let selected = self.selected.as_ref() == Some(&child.path);
                            let kind = if child.is_dir { "D" } else { "F" };
                            let pct = (child.size as f64 / total as f64) * 100.0;
                            let display_name = if child.is_dir {
                                format!("{}/", child.name)
                            } else {
                                child.name.clone()
                            };
                            let name = if selected {
                                egui::RichText::new(display_name)
                                    .strong()
                                    .color(Color32::from_rgb(255, 230, 120))
                            } else {
                                egui::RichText::new(display_name)
                            };

                            if ui.selectable_label(selected, kind).clicked() {
                                *next_select = Some(child.path.clone());
                            }
                            let name_resp = ui.selectable_label(selected, name);
                            if name_resp.double_clicked() && child.is_dir {
                                *next_focus = Some(child.path.clone());
                            } else if name_resp.clicked() {
                                *next_select = Some(child.path.clone());
                            }
                            if ui
                                .selectable_label(selected, format_bytes(child.size))
                                .clicked()
                            {
                                *next_select = Some(child.path.clone());
                            }
                            if ui.selectable_label(selected, format!("{pct:.1}%")).clicked() {
                                *next_select = Some(child.path.clone());
                            }
                            ui.end_row();
                        };

                    let (dirs, files): (Vec<&FsNode>, Vec<&FsNode>) =
                        focus_node.children.iter().partition(|c| c.is_dir);

                    if !dirs.is_empty() {
                        ui.label(egui::RichText::new("Pastas").strong());
                        ui.label("");
                        ui.label("");
                        ui.label("");
                        ui.end_row();
                        for child in dirs {
                            draw_row(ui, child, &mut next_focus, &mut next_select);
                        }
                    }
                    if !files.is_empty() {
                        ui.label(egui::RichText::new("Arquivos").strong());
                        ui.label("");
                        ui.label("");
                        ui.label("");
                        ui.end_row();
                        for child in files {
                            draw_row(ui, child, &mut next_focus, &mut next_select);
                        }
                    }
                });
        });

        if let Some(path) = next_select {
            self.selected = Some(path);
        }
        if let Some(path) = next_focus {
            self.focus = path;
        }
    }

    fn draw_delete_confirm(&mut self, ctx: &egui::Context) {
        let Some(path) = self.pending_delete.clone() else {
            return;
        };
        let (is_dir, exists) = match std::fs::symlink_metadata(&path) {
            Ok(meta) => (meta.file_type().is_dir(), true),
            Err(_) => (false, false),
        };
        let kind = if is_dir { "pasta" } else { "arquivo" };
        let mut close = false;
        let mut confirm = false;
        egui::Window::new("Confirmar exclusão")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if exists {
                    ui.label(format!(
                        "Isso vai apagar permanentemente a {} \"{}\".",
                        kind,
                        path.display()
                    ));
                    ui.label("Não há lixeira. Essa ação não pode ser desfeita.");
                } else {
                    ui.label(format!(
                        "O item \"{}\" não existe mais no disco.",
                        path.display()
                    ));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if exists && ui.button("Excluir permanentemente").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        close = true;
                    }
                });
            });
        if confirm {
            self.confirm_delete();
        } else if close {
            self.pending_delete = None;
        }
    }
}

pub fn list_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "linux")]
    {
        if let Ok(mounts) = std::fs::read_to_string("/proc/mounts") {
            let ok_fs = [
                "ext4", "ext3", "ext2", "xfs", "btrfs", "ntfs", "vfat", "exfat", "fuseblk", "ntfs3",
                "apfs", "hfs", "zfs",
            ];
            for line in mounts.lines() {
                let mut parts = line.split_whitespace();
                let _dev = parts.next();
                let Some(mount) = parts.next() else { continue };
                let Some(fs) = parts.next() else { continue };
                if !ok_fs.contains(&fs) {
                    continue;
                }
                let path = PathBuf::from(mount.replace("\\040", " "));
                if path.starts_with("/snap") || path.starts_with("/boot") {
                    continue;
                }
                if path.is_dir() && !roots.contains(&path) {
                    roots.push(path);
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        for letter in b'A'..=b'Z' {
            let path = PathBuf::from(format!("{}:\\", letter as char));
            if path.exists() {
                roots.push(path);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let root = PathBuf::from("/");
        if root.is_dir() {
            roots.push(root);
        }
        if let Ok(entries) = std::fs::read_dir("/Volumes") {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && !roots.contains(&path) {
                    roots.push(path);
                }
            }
        }
    }

    let root = PathBuf::from("/");
    if root.is_dir() && !roots.contains(&root) {
        roots.insert(0, root);
    }
    roots.sort();
    roots.dedup();
    roots
}

impl eframe::App for SnifferApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_scan();
        if self.scanning {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.top_bar(ui);
        let ctx = ui.ctx().clone();
        egui::Panel::right("details")
            .resizable(true)
            .default_size(360.0)
            .min_size(260.0)
            .show(ui, |ui| {
                if self.error.is_none() {
                    self.draw_file_list(ui);
                }
            });
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(error) = &self.error {
                ui.label(error);
            } else {
                self.draw_treemap(ui);
            }
        });
        self.draw_delete_confirm(&ctx);
    }
}
