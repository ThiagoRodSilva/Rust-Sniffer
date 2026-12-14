//! Paleta, tema e helpers visuais compartilhados pela interface.

use eframe::egui::{self, Align2, Color32, CornerRadius, Frame, Margin, Stroke, Vec2};

// Camadas de fundo em grafite escuro, da mais profunda para a mais elevada.
pub const BG_WINDOW: Color32 = Color32::from_rgb(18, 20, 24);
pub const BG_PANEL: Color32 = Color32::from_rgb(24, 26, 32);
pub const BG_CARD: Color32 = Color32::from_rgb(31, 34, 41);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(40, 44, 53);

// Bordas sutis de 1px.
pub const BORDER: Color32 = Color32::from_rgb(56, 60, 72);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(44, 48, 58);

pub const TEXT: Color32 = Color32::from_rgb(235, 238, 245);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(150, 158, 172);

pub const ACCENT: Color32 = Color32::from_rgb(96, 165, 250);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(30, 58, 95);

pub const DANGER: Color32 = Color32::from_rgb(216, 78, 70);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(233, 101, 93);

pub const SELECT: Color32 = Color32::from_rgb(255, 214, 102);

pub const RADIUS: u8 = 6;
pub const RADIUS_SM: u8 = 4;

/// Configura `Visuals` e espaçamentos para a paleta escura do app.
pub fn apply_theme(ctx: &egui::Context) {
    use egui::style::WidgetVisuals;

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_CARD;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.extreme_bg_color = Color32::from_rgb(16, 18, 22);
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive = WidgetVisuals {
        bg_fill: Color32::TRANSPARENT,
        weak_bg_fill: BG_CARD,
        bg_stroke: Stroke::new(1.0, BORDER_SOFT),
        corner_radius: CornerRadius::same(RADIUS_SM),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    };
    visuals.widgets.inactive = WidgetVisuals {
        bg_fill: BG_ELEVATED,
        weak_bg_fill: BG_ELEVATED,
        bg_stroke: Stroke::new(1.0, BORDER),
        corner_radius: CornerRadius::same(RADIUS_SM),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    };
    visuals.widgets.hovered = WidgetVisuals {
        bg_fill: ACCENT_DEEP,
        weak_bg_fill: ACCENT_DEEP,
        bg_stroke: Stroke::new(1.0, ACCENT),
        corner_radius: CornerRadius::same(RADIUS_SM),
        fg_stroke: Stroke::new(1.0, Color32::WHITE),
        expansion: 0.0,
    };
    visuals.widgets.active = WidgetVisuals {
        bg_fill: ACCENT_DEEP,
        weak_bg_fill: ACCENT_DEEP,
        bg_stroke: Stroke::new(1.0, ACCENT),
        corner_radius: CornerRadius::same(RADIUS_SM),
        fg_stroke: Stroke::new(1.0, Color32::WHITE),
        expansion: 0.0,
    };
    visuals.widgets.open = visuals.widgets.hovered;
    ctx.set_visuals(visuals);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = Vec2::new(10.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.window_margin = Margin::same(10);
        style.spacing.menu_margin = Margin::same(8);
    });
}

/// Frame usado nos painéis e barras.
pub fn panel_frame() -> Frame {
    Frame::new()
        .fill(BG_PANEL)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .inner_margin(Margin::symmetric(12, 8))
}

/// Frame usado nos cards e no modal de exclusão.
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::same(12))
}

/// Frame da área central, um degrau mais escura que os painéis.
pub fn window_frame() -> Frame {
    Frame::new()
        .fill(BG_WINDOW)
        .inner_margin(Margin::same(6))
}

/// Botão com cor semântica de perigo e hover visível.
///
/// `Button::fill` sobrescreve o efeito de hover do egui, então o hover é
/// repintado por cima, com o texto redesenhado para não ficar encoberto.
pub fn danger_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let button = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE))
        .fill(DANGER)
        .corner_radius(CornerRadius::same(RADIUS_SM));
    let response = ui.add_enabled(enabled, button);
    if response.hovered() {
        let painter = ui.painter();
        painter.rect_filled(
            response.rect,
            CornerRadius::same(RADIUS_SM),
            DANGER_HOVER,
        );
        painter.text(
            response.rect.center(),
            Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(14.0),
            Color32::WHITE,
        );
    }
    response
}

/// Categoria semântica de um arquivo, pela extensão.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileCategory {
    Code,
    Image,
    Media,
    Archive,
    Document,
    Executable,
    Other,
}

/// Categoria de um arquivo pelo nome (extensão sem diferenciar maiúsculas).
pub fn file_category(name: &str) -> FileCategory {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return FileCategory::Other;
    };
    match ext.to_ascii_lowercase().as_str() {
        "rs" | "py" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "go" | "c" | "h" | "cpp" | "hpp"
        | "cc" | "java" | "rb" | "php" | "swift" | "kt" | "cs" | "html" | "htm" | "css"
        | "scss" | "sass" | "json" | "toml" | "yaml" | "yml" | "sh" | "sql" | "lua" | "vim" => {
            FileCategory::Code
        }
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "ico" | "tiff" => {
            FileCategory::Image
        }
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "mp3" | "wav" | "flac" | "ogg" | "aac"
        | "m4a" => FileCategory::Media,
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" | "deb" | "rpm" => {
            FileCategory::Archive
        }
        "pdf" | "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "csv" | "ppt"
        | "pptx" | "epub" => FileCategory::Document,
        "exe" | "dll" | "so" | "dylib" | "bin" | "app" | "msi" | "iso" | "apk" => {
            FileCategory::Executable
        }
        _ => FileCategory::Other,
    }
}

/// Cor de preenchimento de um arquivo pela categoria.
pub fn file_color(name: &str) -> Color32 {
    match file_category(name) {
        FileCategory::Code => Color32::from_rgb(96, 165, 250),
        FileCategory::Image => Color32::from_rgb(167, 139, 250),
        FileCategory::Media => Color32::from_rgb(244, 114, 182),
        FileCategory::Archive => Color32::from_rgb(251, 191, 36),
        FileCategory::Document => Color32::from_rgb(45, 212, 191),
        FileCategory::Executable => Color32::from_rgb(251, 146, 60),
        FileCategory::Other => Color32::from_rgb(148, 163, 184),
    }
}

const DIR_SHALLOW: Color32 = Color32::from_rgb(52, 76, 118);
const DIR_DEEP: Color32 = Color32::from_rgb(88, 104, 138);

/// Cor de um diretório, com variação tonal sutil por profundidade.
pub fn dir_color(depth: usize) -> Color32 {
    let t = (depth.min(5) as f32) / 5.0;
    lerp(DIR_SHALLOW, DIR_DEEP, t)
}

fn lerp(from: Color32, to: Color32, t: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_maps_known_extensions() {
        assert_eq!(file_category("main.rs"), FileCategory::Code);
        assert_eq!(file_category("PIC.PNG"), FileCategory::Image);
        assert_eq!(file_category("movie.mkv"), FileCategory::Media);
        assert_eq!(file_category("backup.tar.gz"), FileCategory::Archive);
        assert_eq!(file_category("Relato.PDF"), FileCategory::Document);
        assert_eq!(file_category("tool.exe"), FileCategory::Executable);
        assert_eq!(file_category("Makefile"), FileCategory::Other);
        assert_eq!(file_category("README"), FileCategory::Other);
    }

    #[test]
    fn dir_color_varies_with_depth_and_is_stable() {
        assert_eq!(dir_color(0), dir_color(0));
        assert_ne!(dir_color(0), dir_color(3));
        // Acima de 5 níveis a cor satura, sem degradê infinito.
        assert_eq!(dir_color(5), dir_color(9));
    }
}