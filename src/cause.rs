//! What changed a tui's layout on the pass that asked for another.

use std::fmt;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::TaffyState;

/// How many causes one walk of a tui holds: the first ones, which the later ones follow from.
const HELD_CAUSES: usize = 8;

/// A node whose change moved the layout, so the pass that met it asked egui for another.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutCause {
    /// The node, by the id [`crate::Tui::resolve_id`] answers for it.
    pub node: egui::Id,
    /// What changed about it.
    pub change: LayoutChange,
}

/// What changed about a node.
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutChange {
    /// The node was added.
    Added,
    /// The node was removed.
    Removed,
    /// The node took another place among its siblings.
    Reordered,
    /// These properties of its style changed, by the names CSS gives them.
    Style(Vec<&'static str>),
    /// Its content measured another size.
    Content {
        /// The size it measured before.
        from: egui::Vec2,
        /// The size it measures now.
        to: egui::Vec2,
    },
}

impl LayoutCause {
    pub(crate) fn note(causes: &mut Vec<LayoutCause>, node: egui::Id, change: LayoutChange) {
        if causes.len() < HELD_CAUSES {
            causes.push(LayoutCause { node, change });
        }
    }
}

impl LayoutChange {
    /// The properties `to` states otherwise than `from`.
    pub(crate) fn style(from: &taffy::Style, to: &taffy::Style) -> Self {
        let mut names = Vec::new();
        let mut note = |name, changed: bool| {
            if changed {
                names.push(name);
            }
        };
        note("width", from.size.width != to.size.width);
        note("height", from.size.height != to.size.height);
        note("min-width", from.min_size.width != to.min_size.width);
        note("min-height", from.min_size.height != to.min_size.height);
        note("max-width", from.max_size.width != to.max_size.width);
        note("max-height", from.max_size.height != to.max_size.height);
        note("margin", from.margin != to.margin);
        note("padding", from.padding != to.padding);
        note("border", from.border != to.border);
        note("inset", from.inset != to.inset);
        note("position", from.position != to.position);
        note("display", from.display != to.display);
        note("overflow", from.overflow != to.overflow);
        note("aspect-ratio", from.aspect_ratio != to.aspect_ratio);
        #[cfg(feature = "taffy_default")]
        {
            note("gap", from.gap != to.gap);
            note(
                "align",
                from.align_items != to.align_items
                    || from.align_self != to.align_self
                    || from.align_content != to.align_content
                    || from.justify_content != to.justify_content,
            );
            note(
                "flex",
                from.flex_grow != to.flex_grow
                    || from.flex_shrink != to.flex_shrink
                    || from.flex_basis != to.flex_basis,
            );
            note(
                "flex-flow",
                from.flex_direction != to.flex_direction || from.flex_wrap != to.flex_wrap,
            );
        }
        if names.is_empty() {
            names.push("style");
        }
        LayoutChange::Style(names)
    }
}

impl fmt::Display for LayoutChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutChange::Added => write!(f, "added"),
            LayoutChange::Removed => write!(f, "removed"),
            LayoutChange::Reordered => write!(f, "reordered"),
            LayoutChange::Style(names) => write!(f, "{}", names.join(", ")),
            LayoutChange::Content { from, to } => {
                let sides = [("width", from.x, to.x), ("height", from.y, to.y)];
                let mut any = false;
                for (side, from, to) in sides {
                    if from != to {
                        let comma = if any { ", " } else { "" };
                        write!(f, "{comma}content {side} {from} to {to}")?;
                        any = true;
                    }
                }
                if any {
                    Ok(())
                } else {
                    write!(f, "content size")
                }
            }
        }
    }
}

/// What changed the layout of the tui `id` in its last walk, empty when that walk asked for no
/// other pass. The first changes the walk met, in the order it met them.
pub fn layout_causes(ctx: &egui::Context, id: egui::Id) -> Vec<LayoutCause> {
    let state: Option<Arc<Mutex<TaffyState>>> = ctx.data(|data| data.get_temp(id));
    state
        .and_then(|state| state.try_lock().map(|state| state.causes().to_vec()))
        .unwrap_or_default()
}
