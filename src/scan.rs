use jwalk::WalkDir;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A node in the scanned file system tree.
///
/// `size` is the accumulated size in bytes. For directories it is the sum of
/// every file below it; for files it is the file length.
#[derive(Debug, Clone)]
pub struct FsNode {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub children: Vec<FsNode>,
}

impl FsNode {
    pub fn new(name: String, path: PathBuf, is_dir: bool) -> Self {
        Self {
            name,
            path,
            size: 0,
            is_dir,
            children: Vec::new(),
        }
    }
}

struct Pending {
    node: FsNode,
    children: Vec<usize>,
}

/// Scan `root_path` without following symlinks.
///
/// Unreadable files and directories are skipped and simply do not contribute
/// to the total. A missing or empty root yields a node with `size == 0`.
pub fn scan_directory(root_path: &Path) -> FsNode {
    let root_name = root_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root_path.display().to_string());
    let root = FsNode::new(root_name, root_path.to_path_buf(), root_path.is_dir());

    let mut arena: Vec<Option<Pending>> = vec![Some(Pending {
        node: root,
        children: Vec::new(),
    })];
    let mut index: HashMap<PathBuf, usize> = HashMap::new();
    index.insert(root_path.to_path_buf(), 0);

    // (depth, arena index), used later to link parents and sum sizes.
    let mut order: Vec<(usize, usize)> = Vec::new();

    for entry in WalkDir::new(root_path).follow_links(false) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let path = entry.path();
        let file_type = entry.file_type();

        if path == root_path {
            // The root is already in the arena; only a file root carries size.
            if file_type.is_file() {
                let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
                if let Some(root) = arena[0].as_mut() {
                    root.node.size = size;
                }
            }
            continue;
        }

        if file_type.is_symlink() {
            continue;
        }

        let is_dir = file_type.is_dir();
        let size = if is_dir {
            0
        } else {
            entry.metadata().map(|meta| meta.len()).unwrap_or(0)
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let idx = arena.len();
        let mut node = FsNode::new(name, path.clone(), is_dir);
        node.size = size;
        arena.push(Some(Pending {
            node,
            children: Vec::new(),
        }));
        index.insert(path, idx);
        order.push((entry.depth(), idx));
    }

    // Shallowest first: every parent exists before its children are linked.
    order.sort_by_key(|(depth, _)| *depth);

    for &(depth, idx) in &order {
        if depth == 0 {
            continue;
        }
        let Some(parent_path) = arena[idx]
            .as_ref()
            .and_then(|pending| pending.node.path.parent().map(Path::to_path_buf))
        else {
            continue;
        };
        if let Some(parent_idx) = index.get(&parent_path)
            && let Some(parent) = arena[*parent_idx].as_mut()
        {
            parent.children.push(idx);
        }
    }

    // Deepest first: children add their totals to the parent before it is read.
    for &(depth, idx) in order.iter().rev() {
        if depth == 0 {
            continue;
        }
        let Some(size) = arena[idx].as_ref().map(|pending| pending.node.size) else {
            continue;
        };
        let Some(parent_path) = arena[idx]
            .as_ref()
            .and_then(|pending| pending.node.path.parent().map(Path::to_path_buf))
        else {
            continue;
        };
        if let Some(parent_idx) = index.get(&parent_path)
            && let Some(parent) = arena[*parent_idx].as_mut()
        {
            parent.node.size = parent.node.size.saturating_add(size);
        }
    }

    let mut root = build_tree(&mut arena, 0).unwrap_or_else(|| {
        FsNode::new(
            root_path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| root_path.display().to_string()),
            root_path.to_path_buf(),
            root_path.is_dir(),
        )
    });
    sort_recursive(&mut root);
    root
}

fn build_tree(arena: &mut Vec<Option<Pending>>, idx: usize) -> Option<FsNode> {
    let pending = arena.get_mut(idx)?.take()?;
    let mut children = Vec::with_capacity(pending.children.len());
    for &child_idx in &pending.children {
        if let Some(child) = build_tree(arena, child_idx) {
            children.push(child);
        }
    }
    Some(FsNode {
        children,
        ..pending.node
    })
}

/// Sort every level of the tree by size, largest first.
pub fn sort_recursive(node: &mut FsNode) {
    node.children
        .sort_by_key(|child| std::cmp::Reverse(child.size));
    for child in &mut node.children {
        sort_recursive(child);
    }
}

/// Find any node in the tree by its path.
pub fn find_node<'a>(root: &'a FsNode, target: &Path) -> Option<&'a FsNode> {
    if root.path == target {
        return Some(root);
    }
    root.children
        .iter()
        .find_map(|child| find_node(child, target))
}

/// Format a byte count using binary units up to TB.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let mut path = std::env::temp_dir();
        path.push(format!(
            "rust-sniffer-test-{}-{}-{}",
            std::process::id(),
            nanos,
            tag
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        path
    }

    fn write_file(path: &Path, bytes: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, vec![0u8; bytes]).expect("write test file");
    }

    fn node(name: &str, size: u64, children: Vec<FsNode>) -> FsNode {
        let mut node = FsNode::new(name.to_string(), PathBuf::from(name), true);
        node.size = size;
        node.children = children;
        node
    }

    #[test]
    fn sort_recursive_orders_every_level() {
        let mut root = node(
            "root",
            600,
            vec![
                node(
                    "small",
                    100,
                    vec![node("a", 10, vec![]), node("b", 90, vec![])],
                ),
                node("large", 500, vec![]),
            ],
        );
        sort_recursive(&mut root);
        assert_eq!(root.children[0].name, "large");
        assert_eq!(root.children[1].name, "small");
        assert_eq!(root.children[1].children[0].name, "b");
        assert_eq!(root.children[1].children[1].name, "a");
    }

    #[test]
    fn scan_sums_nested_sizes_and_orders_children() {
        let root = unique_dir("scan");
        write_file(&root.join("top.txt"), 50);
        write_file(&root.join("alpha").join("a.bin"), 100);
        write_file(&root.join("beta").join("nested").join("b.bin"), 200);
        fs::create_dir_all(root.join("empty")).expect("create empty dir");

        let tree = scan_directory(&root);

        assert_eq!(tree.size, 350);
        assert_eq!(tree.children.len(), 4);
        assert_eq!(tree.children[0].name, "beta");
        assert_eq!(tree.children[0].size, 200);
        assert!(tree.children.iter().all(|child| child.size <= 200));

        let empty = tree
            .children
            .iter()
            .find(|child| child.name == "empty")
            .expect("empty dir node");
        assert_eq!(empty.size, 0);
        assert!(empty.children.is_empty());

        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn scan_missing_path_yields_empty_root() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "rust-sniffer-missing-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let tree = scan_directory(&path);
        assert_eq!(tree.size, 0);
        assert!(tree.children.is_empty());
    }

    #[test]
    fn scan_empty_directory_yields_empty_root() {
        let root = unique_dir("empty");
        let tree = scan_directory(&root);
        assert_eq!(tree.size, 0);
        assert!(tree.children.is_empty());
        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn find_node_finds_root_and_children() {
        let leaf = node("leaf", 10, vec![]);
        let child = node("child", 10, vec![leaf]);
        let root = node("root", 10, vec![child]);

        assert_eq!(
            find_node(&root, Path::new("root")).map(|found| found.name.as_str()),
            Some("root")
        );
        assert_eq!(
            find_node(&root, Path::new("child")).map(|found| found.name.as_str()),
            Some("child")
        );
        assert_eq!(
            find_node(&root, Path::new("leaf")).map(|found| found.name.as_str()),
            Some("leaf")
        );
        assert!(find_node(&root, Path::new("missing")).is_none());
    }

    #[test]
    fn format_bytes_covers_every_unit() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
        assert_eq!(format_bytes(2 * 1024u64.pow(4)), "2.0 TB");
    }
}
