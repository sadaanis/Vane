//! Critically damped and underdamped spring solvers stable across 60 / 120 / 240 Hz.

use bevy::prelude::{Component, Vec2};
use serde::{Deserialize, Serialize};

/// Physical spring configuration parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpringParams {
    /// Spring stiffness constant (`k`).
    pub stiffness: f32,
    /// Damping coefficient (`c`).
    pub damping: f32,
    /// Mass (`m`).
    pub mass: f32,
    /// Convergence epsilon below which the spring snaps cleanly to `target`.
    pub settle_epsilon: f32,
}

impl SpringParams {
    /// Snappy critically damped UI hover/press response.
    pub const SNAPPY: Self = Self {
        stiffness: 420.0,
        damping: 41.0,
        mass: 1.0,
        settle_epsilon: 1e-3,
    };
    /// Gentle critically damped sliding drawer transition.
    pub const GENTLE: Self = Self {
        stiffness: 210.0,
        damping: 29.0,
        mass: 1.0,
        settle_epsilon: 1e-3,
    };
    /// Subtle underdamped tactile bounce for focus rings and badges.
    pub const BOUNCY: Self = Self {
        stiffness: 320.0,
        damping: 22.0,
        mass: 1.0,
        settle_epsilon: 1e-3,
    };
}

impl Default for SpringParams {
    fn default() -> Self {
        Self::SNAPPY
    }
}

/// Scalar spring state component animated smoothly at 120/240 Hz.
#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpringValue {
    /// Current interpolated value.
    pub current: f32,
    /// Target equilibrium value.
    pub target: f32,
    /// Current velocity.
    pub velocity: f32,
    /// Physical spring constants.
    pub params: SpringParams,
}

impl SpringValue {
    /// Constructs a settled spring initialized at `initial`.
    pub fn settled(initial: f32, params: SpringParams) -> Self {
        Self {
            current: initial,
            target: initial,
            velocity: 0.0,
            params,
        }
    }

    /// Assigns a new target (or snaps instantaneously when `reduced_motion == true`).
    pub fn set_target(&mut self, target: f32, reduced_motion: bool) {
        self.target = target;
        if reduced_motion {
            self.current = target;
            self.velocity = 0.0;
        }
    }

    /// Returns `true` when the spring has converged within `settle_epsilon` with zero velocity.
    pub fn is_settled(&self) -> bool {
        (self.current - self.target).abs() <= self.params.settle_epsilon
            && self.velocity.abs() <= self.params.settle_epsilon
    }

    /// Advances the spring by `dt_secs` using fixed sub-stepping for unconditional stability.
    ///
    /// Returns `true` if still animating, or `false` once settled.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if self.is_settled() {
            self.current = self.target;
            self.velocity = 0.0;
            return false;
        }
        let max_step = 1.0 / 240.0;
        let clamped_dt = dt_secs.clamp(0.0, 0.1);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let substeps = ((clamped_dt / max_step).ceil() as usize).clamp(1, 32);
        #[allow(clippy::cast_precision_loss)]
        let h = clamped_dt / (substeps as f32);
        let inv_m = 1.0 / self.params.mass.max(1e-3);

        for _ in 0..substeps {
            let disp = self.current - self.target;
            let accel =
                (-self.params.stiffness * disp - self.params.damping * self.velocity) * inv_m;
            self.velocity += accel * h;
            self.current += self.velocity * h;
        }

        if self.is_settled() {
            self.current = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// 2D vector spring state component for sliding drawers, focus rings, and card offsets.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct SpringVec2 {
    /// X-axis spring.
    pub x: SpringValue,
    /// Y-axis spring.
    pub y: SpringValue,
}

impl SpringVec2 {
    /// Constructs a settled 2D spring at `initial`.
    pub fn settled(initial: Vec2, params: SpringParams) -> Self {
        Self {
            x: SpringValue::settled(initial.x, params),
            y: SpringValue::settled(initial.y, params),
        }
    }

    /// Returns the current 2D value.
    pub const fn current(&self) -> Vec2 {
        Vec2::new(self.x.current, self.y.current)
    }

    /// Sets the target 2D value (snapping instantaneously when `reduced_motion == true`).
    pub fn set_target(&mut self, target: Vec2, reduced_motion: bool) {
        self.x.set_target(target.x, reduced_motion);
        self.y.set_target(target.y, reduced_motion);
    }

    /// Advances both axes by `dt_secs`. Returns `true` if still animating.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        let ax = self.x.step(dt_secs);
        let ay = self.y.step(dt_secs);
        ax || ay
    }
}
