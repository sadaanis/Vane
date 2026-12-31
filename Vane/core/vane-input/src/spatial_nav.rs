//! 100% D-pad / analog-stick geometric spatial focus navigation, bumper tab cycling, and
//! controller-friendly on-screen keyboard (`vane-input`).

use bevy::prelude::{Resource, Vec2};
use serde::{Deserialize, Serialize};

/// Cardinal direction for D-pad / stick UI focus traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NavDirection {
    /// Upward focus move.
    Up,
    /// Downward focus move.
    Down,
    /// Leftward focus move.
    Left,
    /// Rightward focus move.
    Right,
}

/// Focusable UI widget rectangle registered with [`SpatialFocusNavigator`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpatialNavNode {
    /// Unique widget identifier.
    pub id: u64,
    /// Top-left corner in logical screen pixels.
    pub rect_min: Vec2,
    /// Bottom-right corner in logical screen pixels.
    pub rect_max: Vec2,
    /// Logical tab group index (cycled by `LB` / `RB` bumpers).
    pub tab_group: usize,
    /// Whether this node accepts focus.
    pub enabled: bool,
}

impl SpatialNavNode {
    /// Returns the geometric center point of this widget.
    pub fn center(self) -> Vec2 {
        (self.rect_min + self.rect_max) * 0.5
    }
}

/// On-screen radial/split typing state for 10-Foot Couch / Steam Deck input.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnScreenKeyboardState {
    /// Whether the on-screen keyboard overlay is open.
    pub open: bool,
    /// Current text buffer.
    pub buffer: String,
    /// Active key row/column cursor.
    pub cursor_col: usize,
    /// Active key row cursor.
    pub cursor_row: usize,
}

impl OnScreenKeyboardState {
    /// Appends a character to the text buffer.
    pub fn push_char(&mut self, ch: char) {
        self.buffer.push(ch);
    }

    /// Removes the last Unicode scalar value from the buffer.
    pub fn backspace(&mut self) {
        let _ = self.buffer.pop();
    }

    /// Commits and clears the buffer, closing the keyboard overlay.
    pub fn submit(&mut self) -> String {
        self.open = false;
        std::mem::take(&mut self.buffer)
    }
}

/// Bevy resource driving cone-weighted geometric D-pad/stick navigation across all UI screens.
#[derive(Resource, Debug, Default)]
pub struct SpatialFocusNavigator {
    /// Currently focused widget ID.
    pub focused_id: Option<u64>,
    /// Currently active bumper tab index.
    pub active_tab: usize,
    /// Total tab groups available on the active screen.
    pub tab_count: usize,
    /// Optional on-screen keyboard state.
    pub osk: OnScreenKeyboardState,
    nodes: Vec<SpatialNavNode>,
}

impl SpatialFocusNavigator {
    /// Replaces the focusable node list for the current UI screen.
    pub fn set_nodes(&mut self, nodes: Vec<SpatialNavNode>) {
        self.nodes = nodes;
        if let Some(fid) = self.focused_id {
            let still_valid = self.nodes.iter().any(|n| n.id == fid && n.enabled);
            if !still_valid {
                self.focused_id = self.nodes.iter().find(|n| n.enabled).map(|n| n.id);
            }
        } else {
            self.focused_id = self.nodes.iter().find(|n| n.enabled).map(|n| n.id);
        }
    }

    /// Cycles the active tab group by `delta` (`-1` for `LB`/`L1`, `+1` for `RB`/`R1`).
    pub fn cycle_tab(&mut self, delta: isize) -> usize {
        if self.tab_count == 0 {
            return 0;
        }
        let count = isize::try_from(self.tab_count).unwrap_or(1);
        let cur = isize::try_from(self.active_tab).unwrap_or(0);
        let next = (cur + delta).rem_euclid(count);
        self.active_tab = usize::try_from(next).unwrap_or(0);
        self.focused_id = self
            .nodes
            .iter()
            .find(|n| n.enabled && n.tab_group == self.active_tab)
            .map(|n| n.id);
        self.active_tab
    }

    /// Moves focus in `direction` using cone-weighted Euclidean scoring (preferring aligned items).
    pub fn move_focus(&mut self, direction: NavDirection) -> Option<u64> {
        let current_id = self.focused_id?;
        let current = self.nodes.iter().find(|n| n.id == current_id)?;
        let origin = current.center();
        let dir_vec = match direction {
            NavDirection::Up => Vec2::new(0.0, -1.0),
            NavDirection::Down => Vec2::new(0.0, 1.0),
            NavDirection::Left => Vec2::new(-1.0, 0.0),
            NavDirection::Right => Vec2::new(1.0, 0.0),
        };

        let mut best: Option<(u64, f32)> = None;
        for cand in &self.nodes {
            if !cand.enabled || cand.id == current_id {
                continue;
            }
            let delta = cand.center() - origin;
            let primary = delta.dot(dir_vec);
            if primary <= 1.0 {
                continue;
            }
            let perp = (delta - dir_vec * primary).length();
            // Penalize perpendicular drift strongly so rows/columns feel crisp.
            let score = primary + perp * 2.5;
            if best.is_none_or(|(_, s)| score < s) {
                best = Some((cand.id, score));
            }
        }

        if let Some((next_id, _)) = best {
            self.focused_id = Some(next_id);
        }
        self.focused_id
    }
}
