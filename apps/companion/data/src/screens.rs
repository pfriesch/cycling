//! The bike computer's ride-screen editor: its stored node tree and the
//! catalogue of fields it accepts. The device validates every proposed tree.

use crate::shapes::{Screen, ScreenLeaf, Tile};
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub revision: f64,
    pub changed: bool,
    pub nodes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Catalogue {
    pub row_kind: f64,
    pub col_kind: f64,
    pub stack_kind: f64,
    pub leaf_kind: f64,
    pub hero: f64,
    pub tiles: Vec<Tile>,
}

#[derive(Deserialize)]
struct ScreensDoc {
    #[serde(default)]
    revision: f64,
    #[serde(default)]
    screens: Vec<ScreenDoc>,
}

#[derive(Deserialize)]
struct ScreenDoc {
    #[serde(default)]
    name: String,
    #[serde(default)]
    nodes: String,
    #[serde(rename = "override", default)]
    overridden: bool,
}

#[derive(Deserialize)]
struct CatalogueDoc {
    #[serde(default)]
    kinds: Kinds,
    #[serde(default)]
    tiles: Vec<TileDoc>,
}

#[derive(Deserialize, Default)]
struct Kinds {
    #[serde(default)]
    row: f64,
    #[serde(default)]
    col: f64,
    #[serde(default)]
    stack: f64,
    #[serde(default)]
    leaf: f64,
    #[serde(default)]
    hero: f64,
}

#[derive(Deserialize)]
struct TileDoc {
    #[serde(default)]
    tile: String,
    #[serde(default)]
    id: f64,
    #[serde(default)]
    arg: f64,
    #[serde(default)]
    label: String,
    #[serde(default)]
    forms: Vec<Vec<f64>>,
}

pub fn parse_screens(body: &str) -> Result<Head, String> {
    let doc: ScreensDoc = serde_json::from_str(body).map_err(|e| format!("screens did not read: {e}"))?;
    let screen = doc
        .screens
        .iter()
        .find(|s| s.name == "ride/main")
        .ok_or_else(|| "the bike computer did not list ride/main".to_string())?;
    Ok(Head { revision: doc.revision, changed: screen.overridden, nodes: screen.nodes.clone() })
}

pub fn parse_catalogue(body: &str) -> Result<Catalogue, String> {
    let doc: CatalogueDoc = serde_json::from_str(body).map_err(|e| format!("the field catalogue did not read: {e}"))?;
    let tiles = doc
        .tiles
        .into_iter()
        .filter(|t| !t.forms.is_empty() && !t.label.is_empty())
        .map(|t| Tile { tile: t.tile, id: t.id, arg: t.arg, label: t.label })
        .collect();
    Ok(Catalogue {
        row_kind: doc.kinds.row,
        col_kind: doc.kinds.col,
        stack_kind: doc.kinds.stack,
        leaf_kind: doc.kinds.leaf,
        hero: doc.kinds.hero,
        tiles,
    })
}

pub fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the screen's node list is not hex".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

/// The tree's shape: each node's parent and its ordinal among its siblings.
struct Tree {
    parents: Vec<Option<usize>>,
    ordinals: Vec<usize>,
    leaves: Vec<bool>,
}

fn inspect(
    bytes: &[u8],
    leaf_kind: u8,
    hero: u8,
    row_kind: u8,
    col_kind: u8,
    stack_kind: u8,
) -> Result<Tree, String> {
    if bytes.len() % 4 != 0 {
        return Err("the screen's node list is not whole nodes".into());
    }
    let count = bytes.len() / 4;
    let mut parents = vec![None; count];
    let mut ordinals = vec![0; count];
    let mut leaves = vec![false; count];
    let mut child_counts = vec![0usize; count];
    // (container node, children still to come in preorder)
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for index in 0..count {
        let kind_byte = bytes[index * 4] & !hero;
        let arg = bytes[index * 4 + 1];
        let parent = stack.last().map(|&(parent, _)| parent);
        parents[index] = parent;
        if let Some(parent) = parent {
            ordinals[index] = child_counts[parent];
            child_counts[parent] += 1;
        }
        if let Some((_, remaining)) = stack.last_mut() {
            if *remaining == 0 {
                return Err("the screen's tree is malformed".into());
            }
            *remaining -= 1;
            if *remaining == 0 {
                stack.pop();
            }
        }
        if kind_byte >= leaf_kind {
            leaves[index] = true;
        } else if kind_byte == row_kind || kind_byte == col_kind || kind_byte == stack_kind {
            let children = usize::from(arg);
            if children > 0 {
                stack.push((index, children));
            }
        } else {
            return Err("the screen holds an unknown node".into());
        }
    }
    if !stack.is_empty() {
        return Err("the screen's tree ends early".into());
    }
    Ok(Tree { parents, ordinals, leaves })
}

fn has_leaf_parent(tree: &Tree, index: usize, parent: usize) -> bool {
    tree.parents.get(index).is_some_and(|p| *p == Some(parent))
}

fn sibling_leaf(tree: &Tree, index: usize, delta: i64) -> Option<usize> {
    let parent = tree.parents.get(index).copied().flatten()?;
    let ordinal = *tree.ordinals.get(index)?;
    let wanted = i64::try_from(ordinal).ok()?.checked_add(delta)?;
    if wanted < 0 {
        return None;
    }
    let wanted = usize::try_from(wanted).ok()?;
    (0..tree.leaves.len()).find(|&candidate| {
        candidate != index
            && tree.leaves[candidate]
            && has_leaf_parent(tree, candidate, parent)
            && tree.ordinals.get(candidate) == Some(&wanted)
    })
}

fn field_label(component: u8, arg: u8, tiles: &[Tile]) -> (String, String) {
    let tile = tiles.iter().find(|t| t.id == f64::from(component) && t.arg == f64::from(arg));
    (
        tile.map_or_else(|| format!("Field {component}"), |t| t.label.clone()),
        tile.map_or_else(|| "field".into(), |t| t.tile.clone()),
    )
}

fn leaves(
    bytes: &[u8],
    leaf_kind: u8,
    hero: u8,
    row_kind: u8,
    col_kind: u8,
    stack_kind: u8,
    tiles: &[Tile],
) -> Result<Vec<ScreenLeaf>, String> {
    let tree = inspect(bytes, leaf_kind, hero, row_kind, col_kind, stack_kind)?;
    let mut out = Vec::new();
    for (index, node) in bytes.chunks_exact(4).enumerate() {
        if !tree.leaves.get(index).copied().unwrap_or(false) {
            continue;
        }
        let component = (node[0] & !hero) - leaf_kind;
        let arg = node[1];
        let (label, tile) = field_label(component, arg, tiles);
        out.push(ScreenLeaf {
            index: index as f64,
            label,
            tile,
            id: f64::from(component),
            arg: f64::from(arg),
            can_up: sibling_leaf(&tree, index, -1).is_some(),
            can_down: sibling_leaf(&tree, index, 1).is_some(),
        });
    }
    Ok(out)
}

pub fn shape(head: Head, cat: Catalogue) -> Result<Screen, String> {
    let bytes = decode_hex(&head.nodes)?;
    let list = leaves(
        &bytes,
        cat.leaf_kind as u8,
        cat.hero as u8,
        cat.row_kind as u8,
        cat.col_kind as u8,
        cat.stack_kind as u8,
        &cat.tiles,
    )?;
    let root_kind = bytes.first().map_or(0.0, |byte| f64::from(byte & !(cat.hero as u8)));
    Ok(Screen {
        revision: head.revision,
        changed: head.changed,
        nodes: head.nodes,
        root_kind,
        row_kind: cat.row_kind,
        col_kind: cat.col_kind,
        stack_kind: cat.stack_kind,
        leaf_kind: cat.leaf_kind,
        hero: cat.hero,
        leaves: list,
        tiles: cat.tiles,
    })
}

/// Replace one leaf's field, keeping its hero, size and condition bytes.
pub fn replace_leaf(
    nodes: &str,
    index: usize,
    leaf_kind: u8,
    hero: u8,
    tile_id: u8,
    tile_arg: u8,
) -> Result<Vec<u8>, String> {
    let mut bytes = decode_hex(nodes)?;
    let at = index.checked_mul(4).ok_or_else(|| "bad screen node".to_string())?;
    if at + 4 > bytes.len() {
        return Err("that field is not on the screen".into());
    }
    let old_hero = bytes[at] & hero;
    bytes[at] = old_hero | (leaf_kind + tile_id);
    bytes[at + 1] = tile_arg;
    Ok(bytes)
}

/// Swap a leaf with an adjacent leaf under the same container.
pub fn move_leaf(
    nodes: &str,
    index: usize,
    direction: i64,
    leaf_kind: u8,
    hero: u8,
    row_kind: u8,
    col_kind: u8,
    stack_kind: u8,
) -> Result<Vec<u8>, String> {
    let mut bytes = decode_hex(nodes)?;
    let tree = inspect(&bytes, leaf_kind, hero, row_kind, col_kind, stack_kind)?;
    if !tree.leaves.get(index).copied().unwrap_or(false) {
        return Err("that field is not on the screen".into());
    }
    let other = sibling_leaf(&tree, index, direction)
        .ok_or_else(|| "That field cannot move further in that direction.".to_string())?;
    let (a, b) = (index * 4, other * 4);
    for offset in 0..4 {
        bytes.swap(a + offset, b + offset);
    }
    Ok(bytes)
}

/// Append a new content-sized leaf as the last child of the root container.
pub fn add_leaf(
    nodes: &str,
    tile_id: u8,
    tile_arg: u8,
    leaf_kind: u8,
    hero: u8,
    row_kind: u8,
    col_kind: u8,
    stack_kind: u8,
) -> Result<Vec<u8>, String> {
    let mut bytes = decode_hex(nodes)?;
    let tree = inspect(&bytes, leaf_kind, hero, row_kind, col_kind, stack_kind)?;
    if bytes.len() / 4 >= 32 {
        return Err("The screen already holds the most fields it can.".into());
    }
    if bytes.is_empty() {
        return Err("the screen holds no root".into());
    }
    let root = bytes[0] & !hero;
    if root != row_kind && root != col_kind && root != stack_kind {
        return Err("the screen root is not a container".into());
    }
    if bytes[1] == u8::MAX {
        return Err("the screen container is full".into());
    }
    bytes[1] += 1;
    bytes.extend_from_slice(&[leaf_kind.wrapping_add(tile_id), tile_arg, 0x80, 0]);
    let _ = tree;
    Ok(bytes)
}

/// Remove a leaf from its container, keeping every other node in order.
pub fn remove_leaf(
    nodes: &str,
    index: usize,
    leaf_kind: u8,
    hero: u8,
    row_kind: u8,
    col_kind: u8,
    stack_kind: u8,
) -> Result<Vec<u8>, String> {
    let mut bytes = decode_hex(nodes)?;
    let tree = inspect(&bytes, leaf_kind, hero, row_kind, col_kind, stack_kind)?;
    if !tree.leaves.get(index).copied().unwrap_or(false) {
        return Err("that field is not on the screen".into());
    }
    let parent = tree
        .parents
        .get(index)
        .copied()
        .flatten()
        .ok_or_else(|| "the root cannot be removed".to_string())?;
    if bytes[parent * 4 + 1] == 0 {
        return Err("the screen's tree is malformed".into());
    }
    bytes[parent * 4 + 1] -= 1;
    let at = index * 4;
    bytes.drain(at..at + 4);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat() -> Catalogue {
        Catalogue {
            row_kind: 0.0,
            col_kind: 1.0,
            stack_kind: 2.0,
            leaf_kind: 4.0,
            hero: 128.0,
            tiles: vec![
                Tile { tile: "field".into(), id: 0.0, arg: 1.0, label: "CAD RPM".into() },
                Tile { tile: "field".into(), id: 0.0, arg: 2.0, label: "PWR 3S W".into() },
            ],
        }
    }

    const TWO_LEAVES: &str = "010200000401000004020000";

    #[test]
    fn finds_leaves_and_replaces_a_field() {
        let shape = shape(Head { revision: 0.0, changed: false, nodes: TWO_LEAVES.into() }, cat()).unwrap();
        assert_eq!(shape.leaves.len(), 2);
        assert_eq!(shape.leaves[0].label, "CAD RPM");
        assert_eq!(shape.leaves[1].label, "PWR 3S W");
        assert!(!shape.leaves[0].can_up);
        assert!(shape.leaves[0].can_down);
        assert!(shape.leaves[1].can_up);
        let changed = replace_leaf(TWO_LEAVES, 1, 4, 128, 0, 2).unwrap();
        assert_eq!(changed[5], 2);
        assert!(replace_leaf(TWO_LEAVES, 9, 4, 128, 0, 2).is_err());
    }

    #[test]
    fn fields_move_between_adjacent_siblings_and_remove_cleanly() {
        let moved = move_leaf(TWO_LEAVES, 1, 1, 4, 128, 0, 1, 2).unwrap();
        assert_eq!(moved[4], 4);
        assert_eq!(moved[5], 2);
        assert_eq!(moved[8], 4);
        assert_eq!(moved[9], 1);
        let added = add_leaf(TWO_LEAVES, 0, 1, 4, 128, 0, 1, 2).unwrap();
        assert_eq!(added[1], 3);
        assert_eq!(&added[12..16], &[4, 1, 0x80, 0]);
        let removed = remove_leaf(TWO_LEAVES, 1, 4, 128, 0, 1, 2).unwrap();
        assert_eq!(removed[1], 1);
        assert_eq!(removed.len(), 8);
        assert_eq!(removed[4], 4);
        assert_eq!(removed[5], 2);
    }
}

/// Change the root container's layout kind, keeping the rest of the tree.
pub fn set_layout(nodes: &str, kind: u8, hero: u8) -> Result<Vec<u8>, String> {
    let mut bytes = decode_hex(nodes)?;
    let Some(root) = bytes.first_mut() else {
        return Err("the screen has no nodes".into());
    };
    *root = (*root & hero) | kind;
    Ok(bytes)
}
