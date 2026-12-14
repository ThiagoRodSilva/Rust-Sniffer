use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Stroke, StrokeKind, Vec2,
};

use crate::scan::{FsNode, ScanMsg, find_node, format_bytes, scan_directory_with_progress};
use crate::theme::{self, ACCENT, RADIUS_SM, SELECT, TEXT, TEXT_MUTED, danger_button};
use crate::treemap::{MIN_RECT_SIZE, TreemapRect, compute_treemap};

const LABEL_MIN_WIDTH: f32 = 56.0;
const LABEL_MIN_HEIGHT: f32 = 18.0;
const LABEL_FULL_HEIGHT: f32 = 40.0;
const DIR_HEADER_H: f32 = 18.0;
const DEPTH_SLIDER_WIDTH: f32 = 240.0;

/// Coluna pela qual a tabela do painel lateral é ordenada.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Name,
    Size,
}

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
    rects_key: Option<(PathBuf, usize, Rect)>,
    selected: Option<PathBuf>,
    pending_delete: Option<PathBuf>,
    status: Option<String>,
    /// Sincroniza hover entre treemap e tabela.
    hovered_path: Option<PathBuf>,
    sort_key: SortKey,
    sort_desc: bool,
}

impl SnifferApp {
    pub fn new(scan_root: PathBuf, cc: &eframe::CreationContext) -> Self {
        theme::apply_theme(&cc.egui_ctx);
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
            hovered_path: None,
            sort_key: SortKey::Size,
            sort_desc: true,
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
        self.hovered_path = None;
        if root.is_dir() {
            self.start_scan();
        } else {
            self.error = Some(format!("{} não é um diretório", root.display()));
        }
    }

    fn request_delete(&mut self) {
        let Some(path) = &self.selected else { return };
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

    fn toggle_sort(&mut self, key: SortKey) {
        if self.sort_key == key {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_key = key;
            self.sort_desc = key == SortKey::Size;
        }
    }

    fn sorted_children<'a>(&self, children: &[&'a FsNode]) -> Vec<&'a FsNode> {
        let mut children = children.to_vec();
        match self.sort_key {
            SortKey::Name => children
                .sort_by_key(|child| child.name.to_lowercase()),
            SortKey::Size => children.sort_by_key(|child| std::cmp::Reverse(child.size)),
        }
        if self.sort_desc {
            children.reverse();
        }
        children
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top-bar")
            .frame(theme::panel_frame())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Disco").color(TEXT_MUTED));
                    let mut selected = self.scan_root.clone();
                    egui::ComboBox::from_id_salt("disk-select")
                        .width(170.0)
                        .selected_text(self.scan_root.display().to_string())
                        .show_ui(ui, |ui| {
                            for root in &self.roots {
                                ui.selectable_value(
                                    &mut selected,
                                    root.clone(),
                                    root.display().to_string(),
                                );
                            }
                        });
                    if selected != self.scan_root {
                        self.select_root(selected);
                    }
                    ui.add_space(4.0);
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
                    ui.add(egui::Separator::default().vertical());
                    ui.add_space(4.0);
                    ui.add_sized(
                        Vec2::new(DEPTH_SLIDER_WIDTH, 20.0),
                        egui::Slider::new(&mut self.max_depth, 1..=12).text("Profundidade"),
                    );
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.skipped > 0 {
                            ui.label(
                                RichText::new(format!("{} entradas ignoradas", self.skipped))
                                    .color(TEXT_MUTED),
                            );
                        }
                        let can_delete = self
                            .selected
                            .as_ref()
                            .map(|p| p != &self.scan_root)
                            .unwrap_or(false)
                            && !self.scanning
                            && self.pending_delete.is_none();
                        if danger_button(ui, "Excluir selecionado", can_delete).clicked() {
                            self.request_delete();
                        }
                    });
                });
                ui.add_space(2.0);
                self.draw_breadcrumbs(ui);
            });
    }

    /// Trilha clicável da raiz da varredura até o diretório em foco.
    fn draw_breadcrumbs(&mut self, ui: &mut egui::Ui) {
        let mut chain: Vec<PathBuf> = Vec::new();
        let mut cursor = self.focus.clone();
        loop {
            chain.push(cursor.clone());
            if cursor == self.scan_root || chain.len() > 64 {
                break;
            }
            let Some(parent) = cursor.parent() else { break };
            cursor = parent.to_path_buf();
        }
        chain.reverse();

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Foco").color(TEXT_MUTED));
            let mut next_focus: Option<PathBuf> = None;
            for (index, segment) in chain.iter().enumerate() {
                if index > 0 {
                    ui.label(RichText::new("›").color(TEXT_MUTED));
                }
                let name = segment
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| segment.display().to_string());
                let is_current = segment == &self.focus;
                let response = ui
                    .selectable_label(is_current, RichText::new(name).strong().color(if is_current {
                        ACCENT
                    } else {
                        TEXT
                    }))
                    .on_hover_text(segment.display().to_string());
                if response.clicked() && !is_current {
                    next_focus = Some(segment.clone());
                }
            }
            if let Some(path) = next_focus {
                self.focus = path;
            }
        });
    }

    /// Faixa de status: progresso da varredura, mensagens e itens ignorados.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        if !self.scanning && self.status.is_none() && self.error.is_none() {
            return;
        }
        egui::Panel::bottom("status-bar")
            .resizable(false)
            .frame(theme::panel_frame())
            .show(ui, |ui| {
                ui.set_min_height(30.0);
                ui.horizontal(|ui| {
                    if self.scanning {
                        if ui.button("Cancelar").clicked() {
                            self.cancel_scan();
                        }
                        ui.add(
                            egui::ProgressBar::new(0.0)
                                .desired_width(180.0)
                                .animate(true)
                                .fill(ACCENT),
                        );
                        ui.label(RichText::new("Varredura em andamento").color(TEXT_MUTED));
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(Color32::from_rgb(255, 130, 120), error);
                    }
                    if let Some(status) = &self.status {
                        ui.colored_label(Color32::from_rgb(255, 214, 102), status);
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.scanning {
                            ui.label(
                                RichText::new(format!(
                                    "{} itens · {} vistos",
                                    self.progress_entries,
                                    format_bytes(self.progress_bytes)
                                ))
                                .color(TEXT_MUTED),
                            );
                        }
                    });
                });
            });
    }

    fn draw_treemap(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        if area.width() <= 0.0 || area.height() <= 0.0 {
            return;
        }

        // Layout só é recalculado quando foco, profundidade ou área mudam.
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
        let hovered_item = response
            .hover_pos()
            .and_then(|pos| self.rects.iter().rev().find(|item| item.rect.contains(pos)).cloned());

        if let Some(item) = &hovered_item {
            let focus_total = focus_node_total(&self.root, &self.focus);
            response.clone().on_hover_ui(|ui| tooltip(ui, item, focus_total));
        }
        if response.hover_pos().is_some() {
            self.hovered_path = hovered_item.as_ref().map(|item| item.path.clone());
        }

        let painter = ui.painter();
        for item in &self.rects {
            let is_selected = self.selected.as_ref() == Some(&item.path);
            let is_hovered = self.hovered_path.as_ref() == Some(&item.path);
            let base = if item.is_dir {
                theme::dir_color(item.depth)
            } else {
                theme::file_color(&item.name)
            };
            let fill = if is_hovered {
                brighten(base, 1.18)
            } else if is_selected {
                brighten(base, 1.12)
            } else {
                base
            };
            let draw_rect = item.rect.shrink(1.0);
            if draw_rect.width() <= 0.0 || draw_rect.height() <= 0.0 {
                continue;
            }
            let radius = CornerRadius::same(RADIUS_SM);
            painter.rect_filled(draw_rect, radius, fill);

            let stroke = if is_selected {
                Stroke::new(2.0, SELECT)
            } else if is_hovered {
                Stroke::new(1.5, Color32::WHITE)
            } else {
                Stroke::new(1.0, theme::BORDER_SOFT)
            };
            painter.rect_stroke(draw_rect, radius, stroke, StrokeKind::Inside);

            if item.is_dir && draw_rect.width() >= LABEL_MIN_WIDTH && draw_rect.height() >= 20.0 {
                let header_h = DIR_HEADER_H.min(draw_rect.height());
                let header_rect = Rect::from_min_max(
                    draw_rect.min,
                    egui::pos2(draw_rect.max.x, draw_rect.min.y + header_h),
                );
                let header_radius = CornerRadius {
                    nw: RADIUS_SM,
                    ne: RADIUS_SM,
                    sw: 0,
                    se: 0,
                };
                painter.rect_filled(header_rect, header_radius, brighten(fill, 0.85));
                painter.line_segment(
                    [header_rect.left_bottom(), header_rect.right_bottom()],
                    Stroke::new(1.0, Color32::from_black_alpha(70)),
                );
                let cell = painter.with_clip_rect(header_rect);
                let name_font = FontId::proportional(11.5);
                let size_text = format_bytes(item.size);
                let size_width = cell
                    .layout_no_wrap(size_text.clone(), FontId::proportional(10.0), TEXT_MUTED)
                    .rect
                    .width();
                let name_max = header_rect.width() - 8.0 - size_width - 6.0;
                let label = fit_text(
                    &cell,
                    &format!("{}/", item.name),
                    name_font.clone(),
                    TEXT,
                    name_max.max(0.0),
                );
                cell.text(
                    egui::pos2(header_rect.left() + 4.0, header_rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    name_font,
                    TEXT,
                );
                cell.text(
                    egui::pos2(header_rect.right() - 4.0, header_rect.center().y),
                    Align2::RIGHT_CENTER,
                    size_text,
                    FontId::proportional(10.0),
                    TEXT_MUTED,
                );
            } else if !item.is_dir
                && draw_rect.width() >= LABEL_MIN_WIDTH
                && draw_rect.height() >= LABEL_MIN_HEIGHT
            {
                let cell = painter.with_clip_rect(draw_rect);
                let pad = 5.0;
                let max_width = draw_rect.width() - 2.0 * pad;
                if draw_rect.height() >= LABEL_FULL_HEIGHT {
                    let name = fit_text(&cell, &item.name, FontId::proportional(12.0), TEXT, max_width);
                    cell.text(
                        egui::pos2(draw_rect.left() + pad, draw_rect.top() + pad),
                        Align2::LEFT_TOP,
                        name,
                        FontId::proportional(12.0),
                        TEXT,
                    );
                    let size =
                        fit_text(&cell, &format_bytes(item.size), FontId::proportional(10.5), TEXT_MUTED, max_width);
                    cell.text(
                        egui::pos2(draw_rect.left() + pad, draw_rect.top() + pad + 15.0),
                        Align2::LEFT_TOP,
                        size,
                        FontId::proportional(10.5),
                        TEXT_MUTED,
                    );
                } else {
                    let name = fit_text(&cell, &item.name, FontId::proportional(10.5), TEXT, max_width);
                    cell.text(
                        egui::pos2(draw_rect.left() + pad, draw_rect.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(10.5),
                        TEXT,
                    );
                }
            }
        }

        let mut next_focus: Option<PathBuf> = None;
        let mut go_up = false;
        if response.clicked() {
            if let Some(item) = &hovered_item {
                self.selected = Some(item.path.clone());
                if item.is_dir {
                    next_focus = Some(item.path.clone());
                }
            } else {
                self.selected = None;
            }
        }
        if response.secondary_clicked() && hovered_item.is_some() {
            go_up = true;
        }

        if go_up {
            self.go_up();
        } else if let Some(path) = next_focus {
            self.focus = path;
        }
    }
}

fn focus_node_total(root: &FsNode, focus: &std::path::Path) -> u64 {
    find_node(root, focus).map(|node| node.size).unwrap_or(root.size)
}

fn brighten(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        ((color.r() as f32) * factor).min(255.0) as u8,
        ((color.g() as f32) * factor).min(255.0) as u8,
        ((color.b() as f32) * factor).min(255.0) as u8,
    )
}

/// Encurta `text` com reticências para caber em `max_width`.
fn fit_text(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if galley.rect.width() <= max_width {
        return text.to_owned();
    }
    let ellipsis_width = painter
        .layout_no_wrap("…".to_owned(), font.clone(), color)
        .rect
        .width();
    if ellipsis_width > max_width {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect();
        let width = painter.layout_no_wrap(candidate, font.clone(), color).rect.width();
        if width + ellipsis_width <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let prefix: String = chars[..lo].iter().collect();
    format!("{prefix}…")
}

fn tooltip(ui: &mut egui::Ui, item: &TreemapRect, focus_total: u64) {
    ui.label(egui::RichText::new(&item.name).strong());
    ui.label(format_bytes(item.size));
    ui.label(if item.is_dir { "Pasta" } else { "Arquivo" });
    ui.label(item.path.display().to_string());
    let pct = (item.size as f64 / focus_total.max(1) as f64) * 100.0;
    ui.label(format!("{pct:.1}% do diretório em foco"));
}

impl SnifferApp {
    fn draw_summary(&mut self, ui: &mut egui::Ui) {
        let focus_node = find_node(&self.root, &self.focus).unwrap_or(&self.root);
        theme::card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(focus_node.path.display().to_string()).strong())
                        .truncate(),
                );
                ui.label(
                    RichText::new(format!(
                        "{} · {} itens",
                        format_bytes(focus_node.size),
                        focus_node.children.len()
                    ))
                    .color(TEXT_MUTED),
                );
            });
        });
    }

    fn draw_file_list(&mut self, ui: &mut egui::Ui) {
        let focus_node = find_node(&self.root, &self.focus).unwrap_or(&self.root);
        let total = focus_node.size.max(1);
        let mut next_focus: Option<PathBuf> = None;
        let mut next_select: Option<PathBuf> = None;
        let mut next_hover: Option<PathBuf> = None;

        ui.add_space(6.0);
        ui.label(RichText::new("Pastas e arquivos").strong().color(TEXT));
        ui.add_space(4.0);

        // Pedido de ordenação sai do closure por Cell, sem borrow mutável de
        // `self` dentro do grid.
        let toggle: std::cell::Cell<Option<SortKey>> = std::cell::Cell::new(None);
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                egui::Grid::new("file-list")
                    .striped(true)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                    {
                        let (current_key, descending) = (self.sort_key, self.sort_desc);
                            let header = |ui: &mut egui::Ui,
                                           label: &str,
                                           key: Option<SortKey>|
                             -> Option<SortKey> {
                                let Some(key) = key else {
                                    ui.label(RichText::new(label).strong().color(TEXT_MUTED));
                                    return None;
                                };
                                let text = if current_key == key {
                                    format!(
                                        "{label} {}",
                                        if descending { "▼" } else { "▲" }
                                    )
                                } else {
                                    label.to_string()
                                };
                                if ui.small_button(RichText::new(text).strong()).clicked() {
                                    return Some(key);
                                }
                                None
                            };
                            if let Some(key) = header(ui, "Tipo", None) {
                                toggle.set(Some(key));
                            }
                            if let Some(key) = header(ui, "Nome", Some(SortKey::Name)) {
                                toggle.set(Some(key));
                            }
                            if let Some(key) = header(ui, "Tamanho", Some(SortKey::Size)) {
                                toggle.set(Some(key));
                            }
                            header(ui, "%", None);
                        }
                        ui.end_row();

                        let draw_row =
                            |ui: &mut egui::Ui,
                             child: &FsNode,
                             next_focus: &mut Option<PathBuf>,
                             next_select: &mut Option<PathBuf>,
                             next_hover: &mut Option<PathBuf>| {
                                let selected = self.selected.as_ref() == Some(&child.path);
                                let pct = ((child.size as f64 / total as f64) * 100.0) as f32;
                                let display_name = if child.is_dir {
                                    format!("{}/", child.name)
                                } else {
                                    child.name.clone()
                                };
                                let name_color = if selected { ACCENT } else { TEXT };
                                let name = egui::Label::new(
                                    RichText::new(display_name)
                                        .strong()
                                        .color(name_color),
                                )
                                .truncate();

                                // Badge D/F no lugar do texto puro.
                                let (badge_rect, badge_resp) =
                                    ui.allocate_exact_size(Vec2::new(24.0, 18.0), egui::Sense::click());
                                let badge_color = if child.is_dir {
                                    ACCENT
                                } else {
                                    theme::file_color(&child.name)
                                };
                                let painter = ui.painter();
                                painter.rect_filled(
                                    badge_rect,
                                    CornerRadius::same(RADIUS_SM),
                                    badge_color,
                                );
                                painter.text(
                                    badge_rect.center(),
                                    Align2::CENTER_CENTER,
                                    if child.is_dir { "D" } else { "F" },
                                    FontId::proportional(10.0),
                                    Color32::WHITE,
                                );

                                let name_resp = ui.add(name);
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(format_bytes(child.size));
                                });
                                ui.add(
                                    egui::ProgressBar::new(pct / 100.0)
                                        .desired_width(84.0)
                                        .fill(if child.is_dir {
                                            ACCENT
                                        } else {
                                            theme::file_color(&child.name)
                                        })
                                        .text(format!("{pct:.1}%")),
                                );
                                ui.end_row();

                                if badge_resp.clicked() {
                                    *next_select = Some(child.path.clone());
                                }
                                if badge_resp.hovered() || name_resp.hovered() {
                                    *next_hover = Some(child.path.clone());
                                }
                                if name_resp.double_clicked() && child.is_dir {
                                    *next_focus = Some(child.path.clone());
                                } else if name_resp.clicked() || name_resp.double_clicked() {
                                    *next_select = Some(child.path.clone());
                                }
                            };

                        let (dirs, files): (Vec<&FsNode>, Vec<&FsNode>) =
                            focus_node.children.iter().partition(|c| c.is_dir);

                        for (title, group) in [("Pastas", dirs), ("Arquivos", files)] {
                            if group.is_empty() {
                                continue;
                            }
                            ui.label(RichText::new(title).strong().color(TEXT_MUTED));
                            ui.label("");
                            ui.label("");
                            ui.label("");
                            ui.end_row();
                            for child in self.sorted_children(&group) {
                                draw_row(
                                    ui,
                                    child,
                                    &mut next_focus,
                                    &mut next_select,
                                    &mut next_hover,
                                );
                            }
                        }
                    });
            });

        if let Some(key) = toggle.get() {
            self.toggle_sort(key);
        }

        if let Some(path) = next_hover {
            self.hovered_path = Some(path);
        }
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
            .frame(theme::card_frame())
            .show(ctx, |ui| {
                ui.set_width(360.0);
                if exists {
                    ui.label(
                        RichText::new(format!(
                            "Isso vai apagar permanentemente a {kind} \"{}\".",
                            path.display()
                        ))
                        .color(TEXT),
                    );
                    ui.colored_label(
                        Color32::from_rgb(255, 150, 140),
                        "Não há lixeira. Essa ação não pode ser desfeita.",
                    );
                } else {
                    ui.label(format!(
                        "O item \"{}\" não existe mais no disco.",
                        path.display()
                    ));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if exists && danger_button(ui, "Excluir permanentemente", true).clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        close = true;
                    }
                });
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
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
                if path.is_dir() && !root.contains(&path) {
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
        self.status_bar(ui);
        let ctx = ui.ctx().clone();
        egui::Panel::right("details")
            .resizable(true)
            .default_size(380.0)
            .min_size(280.0)
            .frame(theme::panel_frame())
            .show(ui, |ui| {
                if self.error.is_none() {
                    self.draw_summary(ui);
                    self.draw_file_list(ui);
                }
            });
        egui::CentralPanel::default()
            .frame(theme::window_frame())
            .show(ui, |ui| {
            if let Some(error) = &self.error {
                ui.label(error);
            } else {
                self.draw_treemap(ui);
            }
        });
        self.draw_delete_confirm(&ctx);
    }
}