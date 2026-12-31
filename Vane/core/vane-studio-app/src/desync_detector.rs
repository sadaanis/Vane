//! 1-Click Desync Detector: randomizes simulation system execution order to catch subtle
//! order-dependent ECS bugs before they ever reach multiplayer rollback.

use bevy::prelude::Resource;

/// Named simulation step operating on a mutable deterministic byte/scalar state.
pub type SimSystemFn = (&'static str, fn(&mut [f64]));

/// Report returned by [`DesyncDetector::fuzz_schedule`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesyncReport {
    /// `true` when all schedule permutations produced identical BLAKE3 state digests.
    pub deterministic: bool,
    /// Number of order permutations executed.
    pub permutations_tested: usize,
    /// Reference digest from declared order.
    pub baseline_hash: [u8; 32],
    /// First differing permutation digest when non-deterministic.
    pub diverging_hash: Option<[u8; 32]>,
    /// Execution order that revealed the divergence.
    pub diverging_order: Option<Vec<String>>,
}

/// Studio resource exposing 1-click ECS schedule-order fuzzing.
#[derive(Resource, Debug, Default)]
pub struct DesyncDetector {
    /// Last fuzzing report shown in Multiplayer Lab / Profiler.
    pub last_report: Option<DesyncReport>,
}

impl DesyncDetector {
    /// Executes `systems` starting from `initial_state` under multiple deterministic order
    /// permutations (baseline, reversed, and shifted) and flags any state-hash divergence.
    pub fn fuzz_schedule(
        &mut self,
        initial_state: &[f64],
        systems: &[SimSystemFn],
    ) -> DesyncReport {
        let baseline_hash = run_order(
            initial_state,
            systems,
            &(0..systems.len()).collect::<Vec<_>>(),
        );
        let mut permutations = 1usize;

        let mut candidate_orders: Vec<Vec<usize>> = Vec::new();
        if systems.len() >= 2 {
            let mut rev: Vec<usize> = (0..systems.len()).collect();
            rev.reverse();
            candidate_orders.push(rev);

            for shift in 1..systems.len() {
                let rot: Vec<usize> = (0..systems.len())
                    .map(|i| (i + shift) % systems.len())
                    .collect();
                candidate_orders.push(rot);
            }
        }

        for order in candidate_orders {
            permutations += 1;
            let digest = run_order(initial_state, systems, &order);
            if digest != baseline_hash {
                let names = order.iter().map(|&i| systems[i].0.to_owned()).collect();
                let report = DesyncReport {
                    deterministic: false,
                    permutations_tested: permutations,
                    baseline_hash,
                    diverging_hash: Some(digest),
                    diverging_order: Some(names),
                };
                self.last_report = Some(report.clone());
                return report;
            }
        }

        let report = DesyncReport {
            deterministic: true,
            permutations_tested: permutations,
            baseline_hash,
            diverging_hash: None,
            diverging_order: None,
        };
        self.last_report = Some(report.clone());
        report
    }
}

fn run_order(initial_state: &[f64], systems: &[SimSystemFn], order: &[usize]) -> [u8; 32] {
    let mut state = initial_state.to_vec();
    for &idx in order {
        (systems[idx].1)(&mut state);
    }
    let mut h = blake3::Hasher::new();
    for v in state {
        let canon = if v.is_nan() || v == 0.0 { 0.0 } else { v };
        h.update(&canon.to_le_bytes());
    }
    *h.finalize().as_bytes()
}
