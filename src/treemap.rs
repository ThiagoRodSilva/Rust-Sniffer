use eframe::egui::{Rect, pos2, vec2};
use std::path::PathBuf;

use crate::scan::FsNode;

/// Minimum width or height, in points, a rectangle needs to be emitted.
pub const MIN_RECT_SIZE: f32 = 2.0;

/// Reserved top strip for a directory label when space allows.
pub const DIR_HEADER_H: f32 = 18.0;

/// Hard cap on emitted rectangles to bound per-frame paint and interaction cost.
pub const MAX_RECTS: usize = 4096;

/// One painted cell of the treemap.
#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub depth: usize,
    pub rect: Rect,
}

/// Lay out `node`'s descendants inside `area`.
///
/// `max_depth` counts child levels: 0 renders nothing, 1 renders direct
/// children only. Zero-sized nodes are skipped and rectangles thinner than
/// [`MIN_RECT_SIZE`] are discarded. Every emitted rectangle is clamped to its
/// parent, so containment always holds. At most [`MAX_RECTS`] are emitted.
///
/// Each level uses the Squarified Treemap algorithm (Bruls et al.): children
/// are grouped into rows whose worst aspect ratio is minimized, so cells stay
/// close to squares instead of degenerating in tiras finas. Children are
/// sorted by size, largest first, inside each level.
pub fn compute_treemap(
    node: &FsNode,
    area: Rect,
    max_depth: usize,
    min_size: f32,
) -> Vec<TreemapRect> {
    let mut rects = Vec::new();
    layout(node, area, 0, max_depth, min_size, &mut rects);
    rects
}

fn layout(
    node: &FsNode,
    area: Rect,
    depth: usize,
    max_depth: usize,
    min_size: f32,
    out: &mut Vec<TreemapRect>,
) {
    if depth >= max_depth || area.width() <= 0.0 || area.height() <= 0.0 || out.len() >= MAX_RECTS {
        return;
    }
    let mut children: Vec<&FsNode> = node.children.iter().filter(|child| child.size > 0).collect();
    if children.is_empty() {
        return;
    }
    children.sort_by_key(|child| std::cmp::Reverse(child.size));

    let total: u64 = children.iter().map(|child| child.size).sum();
    if total == 0 {
        return;
    }
    // Area of one unit of value, so sizes become absolute areas.
    let scale = (area.width() as f64 * area.height() as f64) / total as f64;
    let areas: Vec<f64> = children.iter().map(|child| child.size as f64 * scale).collect();
    let laid_out = squarify(&areas, area);

    for (index, child) in children.iter().enumerate() {
        if out.len() >= MAX_RECTS {
            break;
        }
        // Cells below the minimum are dropped; their area simply stays unused.
        let rect = laid_out[index].intersect(area);
        if rect.width() < min_size || rect.height() < min_size {
            continue;
        }
        out.push(TreemapRect {
            path: child.path.clone(),
            name: child.name.clone(),
            size: child.size,
            is_dir: child.is_dir,
            depth,
            rect,
        });
        let content_rect = if child.is_dir
            && rect.height() > DIR_HEADER_H + min_size
            && rect.width() > min_size * 2.0
        {
            Rect::from_min_max(pos2(rect.left(), rect.top() + DIR_HEADER_H), rect.max)
                .intersect(rect)
        } else {
            rect
        };
        layout(child, content_rect, depth + 1, max_depth, min_size, out);
    }
}

/// Divide `area` entre `areas` (áreas já absolutas) em retângulos os mais
/// quadrados possível. Itens cuja área não caber ficam com [`Rect::NOTHING`].
fn squarify(areas: &[f64], area: Rect) -> Vec<Rect> {
    let mut rects = vec![Rect::NOTHING; areas.len()];
    let mut remaining = area;
    let mut start = 0;

    while start < areas.len() {
        let side = remaining.width().max(remaining.height()) as f64;
        if side <= 0.0 {
            break;
        }
        // Monta a linha enquanto acrescentar o próximo item melhorar (ou
        // empatar) a pior proporção da linha.
        let mut row: Vec<usize> = vec![start];
        start += 1;
        while start < areas.len() {
            let mut probe = row.clone();
            probe.push(start);
            if worst_ratio(&probe, areas, side) <= worst_ratio(&row, areas, side) {
                row = probe;
                start += 1;
            } else {
                break;
            }
        }
        if !layout_row(&row, areas, &mut remaining, &mut rects) {
            break;
        }
    }
    rects
}

/// Pior proporção (lado maior / lado menor) entre os itens de `row`.
fn worst_ratio(row: &[usize], areas: &[f64], side: f64) -> f64 {
    if side <= 0.0 {
        return f64::INFINITY;
    }
    let sum: f64 = row.iter().map(|&index| areas[index]).sum();
    if sum <= 0.0 {
        return f64::INFINITY;
    }
    let thickness = sum / side;
    if thickness <= 0.0 {
        return f64::INFINITY;
    }
    let mut worst = 0.0f64;
    for &index in row {
        let length = areas[index] / thickness;
        let ratio = (length / thickness).max(thickness / length);
        worst = worst.max(ratio);
    }
    worst
}

/// Pinta `row` como uma faixa na borda de `remaining` e encolhe `remaining`.
/// Retorna false quando não há mais espaço útil.
fn layout_row(
    row: &[usize],
    areas: &[f64],
    remaining: &mut Rect,
    out: &mut [Rect],
) -> bool {
    let (width, height) = (remaining.width(), remaining.height());
    if width <= 0.0 || height <= 0.0 {
        return false;
    }
    let horizontal = width >= height;
    let side = width.max(height) as f64;
    let sum: f64 = row.iter().map(|&index| areas[index]).sum();
    let thickness = ((sum / side) as f32).max(0.0);
    let thickness = if horizontal {
        thickness.min(height)
    } else {
        thickness.min(width)
    };
    if thickness <= 0.0 {
        return false;
    }

    let strip = if horizontal {
        Rect::from_min_size(remaining.min, vec2(width, thickness))
    } else {
        Rect::from_min_size(remaining.min, vec2(thickness, height))
    };
    let mut offset = 0.0f32;
    for &index in row {
        let length = (areas[index] as f32 / thickness).max(0.0);
        out[index] = if horizontal {
            Rect::from_min_size(pos2(strip.left() + offset, strip.top()), vec2(length, thickness))
        } else {
            Rect::from_min_size(pos2(strip.left(), strip.top() + offset), vec2(thickness, length))
        };
        offset += length;
    }
    *remaining = if horizontal {
        Rect::from_min_max(pos2(remaining.left(), strip.bottom()), remaining.max)
    } else {
        Rect::from_min_max(pos2(strip.right(), remaining.top()), remaining.max)
    };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64) -> FsNode {
        let mut node = FsNode::new(PathBuf::from(name), false);
        node.size = size;
        node
    }

    fn dir(name: &str, children: Vec<FsNode>) -> FsNode {
        let size = children.iter().map(|child| child.size).sum();
        let mut node = FsNode::new(PathBuf::from(name), true);
        node.size = size;
        node.children = children;
        node
    }

    fn area() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 300.0))
    }

    fn contains(outer: Rect, inner: Rect) -> bool {
        inner.left() >= outer.left()
            && inner.top() >= outer.top()
            && inner.right() <= outer.right()
            && inner.bottom() <= outer.bottom()
    }

    #[test]
    fn rects_stay_inside_the_parent_area() {
        let root = dir(
            "root",
            vec![
                dir("a", vec![file("a1", 60), file("a2", 40)]),
                file("b", 30),
                file("c", 10),
            ],
        );
        let rects = compute_treemap(&root, area(), 4, 1.0);
        assert!(!rects.is_empty());
        for rect in &rects {
            assert!(contains(area(), rect.rect), "escaped: {:?}", rect.name);
        }
        for rect in rects.iter().filter(|rect| rect.name == "a1") {
            let parent = rects
                .iter()
                .find(|candidate| candidate.name == "a")
                .expect("parent rect");
            assert!(contains(parent.rect, rect.rect));
        }
    }

    #[test]
    fn depth_limit_is_respected() {
        let root = dir(
            "root",
            vec![dir("a", vec![dir("b", vec![dir("c", vec![file("d", 1)])])])],
        );
        let rects = compute_treemap(&root, area(), 2, 1.0);
        let names: Vec<&str> = rects.iter().map(|rect| rect.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b"]);
        assert!(rects.iter().all(|rect| rect.depth < 2));
    }

    #[test]
    fn zero_sized_nodes_are_skipped() {
        let root = dir("root", vec![file("real", 100), file("empty", 0)]);
        let rects = compute_treemap(&root, area(), 3, 1.0);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].name, "real");
    }

    #[test]
    fn tiny_areas_are_discarded() {
        let root = dir(
            "root",
            vec![file("big", 10_000), file("tiny", 1), file("tiny2", 1)],
        );
        let rects = compute_treemap(&root, area(), 3, 5.0);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].name, "big");
    }

    #[test]
    fn zero_depth_renders_nothing() {
        let root = dir("root", vec![file("a", 10)]);
        assert!(compute_treemap(&root, area(), 0, 1.0).is_empty());
    }

    #[test]
    fn dropped_cells_still_consume_their_share() {
        let root = dir("root", vec![file("big", 100), file("tiny", 1)]);
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
        let rects = compute_treemap(&root, area, 1, 2.0);
        assert_eq!(rects.len(), 1);
        // O quadrado grande ocupa a fração 100/101 da área total.
        let expected = area.width() * area.height() * 100.0 / 101.0;
        assert!((rects[0].rect.area() - expected).abs() < 0.01);
    }

    #[test]
    fn equal_children_form_squares() {
        let root = dir(
            "root",
            vec![
                file("a", 25),
                file("b", 25),
                file("c", 25),
                file("d", 25),
            ],
        );
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
        let rects = compute_treemap(&root, area, 1, 1.0);
        assert_eq!(rects.len(), 4);
        for rect in &rects {
            assert!((rect.rect.width() - 50.0).abs() < 0.01, "largura: {:?}", rect.name);
            assert!(
                (rect.rect.height() - 50.0).abs() < 0.01,
                "altura: {:?}",
                rect.name
            );
        }
    }

    #[test]
    fn aspect_ratios_stay_sane() {
        let root = dir(
            "root",
            vec![file("big", 50), file("mid", 30), file("small", 20)],
        );
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
        let rects = compute_treemap(&root, area, 1, 1.0);
        assert_eq!(rects.len(), 3);
        for rect in &rects {
            let ratio = rect.rect.width() / rect.rect.height();
            assert!(
                ratio < 2.5 && ratio > 1.0 / 2.5,
                "proporção ruim em {}: {ratio}",
                rect.name
            );
            assert!(contains(area, rect.rect));
        }
    }

    #[test]
    fn output_is_capped() {
        let children: Vec<FsNode> = (0..MAX_RECTS + 100)
            .map(|index| file(&format!("f{index}"), 1))
            .collect();
        let root = dir("root", children);
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2((MAX_RECTS + 100) as f32 * 3.0, 10.0));
        assert_eq!(compute_treemap(&root, area, 1, 1.0).len(), MAX_RECTS);
    }
}
