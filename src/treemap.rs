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
/// The caller must pass children sorted by size, largest first; the layout
/// keeps that order.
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
    let total: u64 = node.children.iter().map(|child| child.size).sum();
    if total == 0 {
        return;
    }

    let horizontal = depth.is_multiple_of(2);
    let mut offset = 0.0f32;

    for child in node.children.iter().filter(|child| child.size > 0) {
        // Remaining space only shrinks, so no later child can fit once it is
        // below the minimum. Break instead of looping over the dropped tail.
        let remaining = if horizontal {
            area.width() - offset
        } else {
            area.height() - offset
        };
        if remaining < min_size || out.len() >= MAX_RECTS {
            break;
        }
        let fraction = child.size as f32 / total as f32;
        let rect = if horizontal {
            let width = area.width() * fraction;
            let rect = Rect::from_min_size(
                pos2(area.left() + offset, area.top()),
                vec2(width, area.height()),
            );
            offset += width;
            rect
        } else {
            let height = area.height() * fraction;
            let rect = Rect::from_min_size(
                pos2(area.left(), area.top() + offset),
                vec2(area.width(), height),
            );
            offset += height;
            rect
        };
        let rect = rect.intersect(area);

        // Small cells are dropped, but their share stays consumed so the
        // remaining cells keep their proportions.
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
        assert!((rects[0].rect.width() - 100.0 * 100.0 / 101.0).abs() < 0.01);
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
