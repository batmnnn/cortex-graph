//! Personal Information Gain scoring and routing (PRD §5.4–§5.5).
//!
//! ```text
//! PIG(c) = clip_[0, 0.99](
//!     w_R · R_zipf + w_D · D_vault + w_A · A_dwell + w_W · W_cross + F_friction
//! )
//! ```
//!
//! Default weights sum to 1. Online calibration is an L2-regularized logistic
//! step that stays positive and renormalizes onto the simplex.

use crate::types::{PigFeatures, RoutingDecision, StrictnessProfile};
use serde::{Deserialize, Serialize};

pub const DEFAULT_W_RARITY: f64 = 0.26;
pub const DEFAULT_W_VAULT_DIST: f64 = 0.34;
pub const DEFAULT_W_ATTENTION: f64 = 0.22;
pub const DEFAULT_W_CROSS_WINDOW: f64 = 0.18;

const CALIBRATION_LR: f64 = 0.08;
const CALIBRATION_L2: f64 = 0.05;
const LOGIT_SCALE: f64 = 4.0;
const LOGIT_CENTER: f64 = 0.5;
const MIN_WEIGHT: f64 = 0.04;
const MAX_WEIGHT: f64 = 0.75;

/// Base PIG weights. Friction is an additive bonus and is not a weight.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PigWeights {
    pub w_rarity: f64,
    pub w_vault_dist: f64,
    pub w_attention: f64,
    pub w_cross_window: f64,
}

impl Default for PigWeights {
    fn default() -> Self {
        Self {
            w_rarity: DEFAULT_W_RARITY,
            w_vault_dist: DEFAULT_W_VAULT_DIST,
            w_attention: DEFAULT_W_ATTENTION,
            w_cross_window: DEFAULT_W_CROSS_WINDOW,
        }
    }
}

impl PigWeights {
    pub fn sum(&self) -> f64 {
        self.w_rarity + self.w_vault_dist + self.w_attention + self.w_cross_window
    }

    fn as_array(&self) -> [f64; 4] {
        [
            self.w_rarity,
            self.w_vault_dist,
            self.w_attention,
            self.w_cross_window,
        ]
    }

    fn from_array(values: [f64; 4]) -> Self {
        Self {
            w_rarity: values[0],
            w_vault_dist: values[1],
            w_attention: values[2],
            w_cross_window: values[3],
        }
    }
}

/// Scores concepts and routes them under a strictness profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PigEngine {
    pub weights: PigWeights,
}

impl Default for PigEngine {
    fn default() -> Self {
        Self {
            weights: PigWeights::default(),
        }
    }
}

impl PigEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_weights(weights: PigWeights) -> Self {
        Self { weights }
    }

    /// Logistic dwell curve (PRD §4.2).
    ///
    /// Under 3s stays ≤ 0.10, 15s is about 0.55, and 60s saturates at ≥ 0.85.
    pub fn compute_attention_score(dwell_sec: u32) -> f64 {
        const MAX_ATTENTION: f64 = 0.95;
        const SLOPE: f64 = 0.208;
        const MIDPOINT_SEC: f64 = 13.47;
        let t = f64::from(dwell_sec);
        let score = MAX_ATTENTION / (1.0 + (-SLOPE * (t - MIDPOINT_SEC)).exp());
        if score.is_finite() {
            score.clamp(0.0, 0.99)
        } else {
            0.0
        }
    }

    /// `min(1, 0.45 · (distinct_windows − 1) + 0.25 · repeat_sessions)`.
    pub fn compute_cross_window_score(distinct_windows: u32, repeat_sessions: u32) -> f64 {
        let windows = f64::from(distinct_windows);
        let repeats = f64::from(repeat_sessions);
        let raw = 0.45 * (windows - 1.0) + 0.25 * repeats;
        if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Highlight adds 0.10. Three or more focus switches add 0.06. Cap 0.15.
    pub fn compute_friction_bonus(was_highlighted: bool, switch_count: u32) -> f64 {
        let mut bonus: f64 = 0.0;
        if was_highlighted {
            bonus += 0.10;
        }
        if switch_count >= 3 {
            bonus += 0.06;
        }
        bonus.min(0.15)
    }

    /// Clipped PIG in `[0.0, 0.99]`.
    pub fn score_concept(&self, features: &PigFeatures) -> f64 {
        if !self.weights_finite() {
            return 0.0;
        }
        let rarity = unit_interval(features.rarity);
        let vault = unit_interval(features.vault_distance);
        let attention = unit_interval(features.attention);
        let cross = unit_interval(features.cross_window);
        let friction = friction_interval(features.friction_bonus);
        let raw = self.weights.w_rarity * rarity
            + self.weights.w_vault_dist * vault
            + self.weights.w_attention * attention
            + self.weights.w_cross_window * cross
            + friction;
        if raw.is_finite() {
            raw.clamp(0.0, 0.99)
        } else {
            0.0
        }
    }

    /// Strictness thresholds from PRD §5.5, plus mastered suppression and
    /// the daily auto-promote cap (overflow stays on the Daily Frontier).
    pub fn route_concept(
        &self,
        pig: f64,
        profile: StrictnessProfile,
        is_mastered_in_vault: bool,
        promoted_today: usize,
        daily_cap: usize,
    ) -> RoutingDecision {
        if !self.weights_finite() {
            return RoutingDecision::Drop;
        }
        if is_mastered_in_vault {
            return RoutingDecision::SilentVaultBacklink;
        }
        let pig = if pig.is_finite() { pig } else { 0.0 };
        let (promote_at, frontier_at, radar_at) = thresholds(profile);
        if pig >= promote_at {
            if promoted_today >= daily_cap {
                RoutingDecision::DailyFrontier
            } else {
                RoutingDecision::AutoPromoteVault
            }
        } else if pig >= frontier_at {
            RoutingDecision::DailyFrontier
        } else if pig >= radar_at {
            RoutingDecision::ShadowRadar
        } else {
            RoutingDecision::Drop
        }
    }

    /// One bounded L2-regularized logistic step toward the user's feedback.
    ///
    /// Weights stay positive and are projected back onto the probability simplex.
    pub fn calibrate_weights(&mut self, features: &PigFeatures, positive_feedback: bool) {
        let x = [
            unit_interval(features.rarity),
            unit_interval(features.vault_distance),
            unit_interval(features.attention),
            unit_interval(features.cross_window),
        ];
        let defaults = [
            DEFAULT_W_RARITY,
            DEFAULT_W_VAULT_DIST,
            DEFAULT_W_ATTENTION,
            DEFAULT_W_CROSS_WINDOW,
        ];
        let w = self.weights.as_array();
        let score = w[0] * x[0]
            + w[1] * x[1]
            + w[2] * x[2]
            + w[3] * x[3]
            + friction_interval(features.friction_bonus);
        let prediction = sigmoid(LOGIT_SCALE * (score - LOGIT_CENTER));
        let target = if positive_feedback { 1.0 } else { 0.0 };
        let error = prediction - target;
        let mut next = [0.0; 4];
        for i in 0..4 {
            let gradient = error * x[i] + CALIBRATION_L2 * (w[i] - defaults[i]);
            next[i] = w[i] - CALIBRATION_LR * gradient;
        }
        project_weights(&mut next);
        self.weights = PigWeights::from_array(next);
    }

    fn weights_finite(&self) -> bool {
        let w = &self.weights;
        w.w_rarity.is_finite()
            && w.w_vault_dist.is_finite()
            && w.w_attention.is_finite()
            && w.w_cross_window.is_finite()
    }
}

fn thresholds(profile: StrictnessProfile) -> (f64, f64, f64) {
    match profile {
        StrictnessProfile::Exploratory => (0.58, 0.44, 0.30),
        StrictnessProfile::Balanced => (0.70, 0.56, 0.40),
        StrictnessProfile::Strict => (0.84, 0.70, 0.50),
    }
}

fn unit_interval(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn friction_interval(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 0.15)
    } else {
        0.0
    }
}

fn sigmoid(z: f64) -> f64 {
    if !z.is_finite() {
        return if z.is_sign_positive() { 1.0 } else { 0.0 };
    }
    if z >= 0.0 {
        let e = (-z).exp();
        1.0 / (1.0 + e)
    } else {
        let e = z.exp();
        e / (1.0 + e)
    }
}

fn project_weights(weights: &mut [f64; 4]) {
    for value in weights.iter_mut() {
        if !value.is_finite() {
            *value = 0.25;
        }
        *value = value.clamp(MIN_WEIGHT, MAX_WEIGHT);
    }
    for _ in 0..8 {
        let sum: f64 = weights.iter().sum();
        let sum = if sum > f64::EPSILON { sum } else { 1.0 };
        for value in weights.iter_mut() {
            *value /= sum;
        }
        for value in weights.iter_mut() {
            if *value < MIN_WEIGHT {
                *value = MIN_WEIGHT;
            } else if *value > MAX_WEIGHT {
                *value = MAX_WEIGHT;
            }
        }
        let sum: f64 = weights.iter().sum();
        let diff = 1.0 - sum;
        let free: Vec<usize> = weights
            .iter()
            .enumerate()
            .filter(|(_, value)| **value > MIN_WEIGHT + 1e-9 && **value < MAX_WEIGHT - 1e-9)
            .map(|(idx, _)| idx)
            .collect();
        if free.is_empty() || diff.abs() < 1e-12 {
            break;
        }
        let share = diff / free.len() as f64;
        for idx in free {
            weights[idx] += share;
        }
    }
    let sum: f64 = weights.iter().sum();
    let drift = 1.0 - sum;
    let mut max_idx = 0usize;
    for idx in 1..4 {
        if weights[idx] > weights[max_idx] {
            max_idx = idx;
        }
    }
    weights[max_idx] += drift;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_simplex(weights: &PigWeights) {
        let sum = weights.sum();
        assert!((sum - 1.0).abs() < 1e-8, "sum {sum}");
        for value in weights.as_array() {
            assert!(value.is_finite(), "{value}");
            assert!(value > 0.0 && value < 1.0, "{value}");
        }
    }

    fn features(rarity: f64, vault: f64, attention: f64, cross: f64, friction: f64) -> PigFeatures {
        PigFeatures {
            rarity,
            vault_distance: vault,
            attention,
            cross_window: cross,
            friction_bonus: friction,
        }
    }

    #[test]
    fn default_weights_match_prd() {
        let weights = PigWeights::default();
        assert!((weights.w_rarity - 0.26).abs() < 1e-12);
        assert!((weights.w_vault_dist - 0.34).abs() < 1e-12);
        assert!((weights.w_attention - 0.22).abs() < 1e-12);
        assert!((weights.w_cross_window - 0.18).abs() < 1e-12);
        assert!((weights.sum() - 1.0).abs() < 1e-9);
        assert_simplex(&PigEngine::new().weights);
    }

    #[test]
    fn attention_follows_logistic_saturation() {
        for dwell in 0..3 {
            let score = PigEngine::compute_attention_score(dwell);
            assert!(score <= 0.10, "dwell {dwell} -> {score}");
        }
        let mid = PigEngine::compute_attention_score(15);
        assert!((mid - 0.55).abs() < 1e-3, "{mid}");
        for dwell in [60, 90, 120, 600] {
            let score = PigEngine::compute_attention_score(dwell);
            assert!(score >= 0.85, "dwell {dwell} -> {score}");
            assert!(score <= 0.99);
        }
        let mut previous = 0.0;
        for dwell in 0..=180 {
            let score = PigEngine::compute_attention_score(dwell);
            assert!(score + 1e-12 >= previous, "dip at {dwell}");
            assert!((0.0..=0.99).contains(&score));
            previous = score;
        }
    }

    #[test]
    fn cross_window_and_friction_match_prd() {
        let near = |actual: f64, expected: f64| (actual - expected).abs() < 1e-9;
        assert!(near(PigEngine::compute_cross_window_score(1, 0), 0.0));
        assert!(near(PigEngine::compute_cross_window_score(0, 0), 0.0));
        assert!(near(PigEngine::compute_cross_window_score(2, 0), 0.45));
        assert!(near(PigEngine::compute_cross_window_score(2, 1), 0.70));
        assert!(near(PigEngine::compute_cross_window_score(1, 2), 0.50));
        assert!(near(PigEngine::compute_cross_window_score(4, 0), 1.0));
        assert!(near(PigEngine::compute_cross_window_score(20, 20), 1.0));

        assert!(near(PigEngine::compute_friction_bonus(false, 0), 0.0));
        assert!(near(PigEngine::compute_friction_bonus(false, 2), 0.0));
        assert!(near(PigEngine::compute_friction_bonus(true, 0), 0.10));
        assert!(near(PigEngine::compute_friction_bonus(true, 2), 0.10));
        assert!(near(PigEngine::compute_friction_bonus(false, 3), 0.06));
        assert!(near(PigEngine::compute_friction_bonus(true, 3), 0.15));
        assert!(near(PigEngine::compute_friction_bonus(true, 99), 0.15));
    }

    #[test]
    fn score_clips_to_open_unit_interval() {
        let engine = PigEngine::new();
        let zero = engine.score_concept(&features(0.0, 0.0, 0.0, 0.0, 0.0));
        assert!(zero.abs() < 1e-12);
        let rarity_only = engine.score_concept(&features(1.0, 0.0, 0.0, 0.0, 0.0));
        assert!((rarity_only - 0.26).abs() < 1e-9);
        let vault_only = engine.score_concept(&features(0.0, 1.0, 0.0, 0.0, 0.0));
        assert!((vault_only - 0.34).abs() < 1e-9);
        let attention_only = engine.score_concept(&features(0.0, 0.0, 1.0, 0.0, 0.0));
        assert!((attention_only - 0.22).abs() < 1e-9);
        let cross_only = engine.score_concept(&features(0.0, 0.0, 0.0, 1.0, 0.0));
        assert!((cross_only - 0.18).abs() < 1e-9);
        let friction_only = engine.score_concept(&features(0.0, 0.0, 0.0, 0.0, 0.10));
        assert!((friction_only - 0.10).abs() < 1e-9);
        let saturated = engine.score_concept(&features(1.0, 1.0, 1.0, 1.0, 0.15));
        assert!((saturated - 0.99).abs() < 1e-9);
        let full_without_friction = engine.score_concept(&features(1.0, 1.0, 1.0, 1.0, 0.0));
        assert!((full_without_friction - 0.99).abs() < 1e-9);

        let realistic = features(
            0.90,
            0.80,
            PigEngine::compute_attention_score(60),
            PigEngine::compute_cross_window_score(3, 1),
            PigEngine::compute_friction_bonus(true, 4),
        );
        let pig = engine.score_concept(&realistic);
        assert!(pig > 0.84 && pig <= 0.99, "{pig}");
        assert_eq!(
            engine.route_concept(pig, StrictnessProfile::Strict, false, 0, 12),
            RoutingDecision::AutoPromoteVault
        );
    }

    #[test]
    fn routes_every_strictness_regime() {
        let engine = PigEngine::new();
        let cases = [
            (0.00, StrictnessProfile::Balanced, RoutingDecision::Drop),
            (0.399, StrictnessProfile::Balanced, RoutingDecision::Drop),
            (
                0.40,
                StrictnessProfile::Balanced,
                RoutingDecision::ShadowRadar,
            ),
            (
                0.559,
                StrictnessProfile::Balanced,
                RoutingDecision::ShadowRadar,
            ),
            (
                0.56,
                StrictnessProfile::Balanced,
                RoutingDecision::DailyFrontier,
            ),
            (
                0.699,
                StrictnessProfile::Balanced,
                RoutingDecision::DailyFrontier,
            ),
            (
                0.70,
                StrictnessProfile::Balanced,
                RoutingDecision::AutoPromoteVault,
            ),
            (
                0.99,
                StrictnessProfile::Balanced,
                RoutingDecision::AutoPromoteVault,
            ),
            (0.29, StrictnessProfile::Exploratory, RoutingDecision::Drop),
            (
                0.30,
                StrictnessProfile::Exploratory,
                RoutingDecision::ShadowRadar,
            ),
            (
                0.439,
                StrictnessProfile::Exploratory,
                RoutingDecision::ShadowRadar,
            ),
            (
                0.44,
                StrictnessProfile::Exploratory,
                RoutingDecision::DailyFrontier,
            ),
            (
                0.579,
                StrictnessProfile::Exploratory,
                RoutingDecision::DailyFrontier,
            ),
            (
                0.58,
                StrictnessProfile::Exploratory,
                RoutingDecision::AutoPromoteVault,
            ),
            (0.49, StrictnessProfile::Strict, RoutingDecision::Drop),
            (
                0.50,
                StrictnessProfile::Strict,
                RoutingDecision::ShadowRadar,
            ),
            (
                0.699,
                StrictnessProfile::Strict,
                RoutingDecision::ShadowRadar,
            ),
            (
                0.70,
                StrictnessProfile::Strict,
                RoutingDecision::DailyFrontier,
            ),
            (
                0.839,
                StrictnessProfile::Strict,
                RoutingDecision::DailyFrontier,
            ),
            (
                0.84,
                StrictnessProfile::Strict,
                RoutingDecision::AutoPromoteVault,
            ),
        ];
        for (pig, profile, expected) in cases {
            assert_eq!(
                engine.route_concept(pig, profile, false, 0, 12),
                expected,
                "pig {pig} profile {profile:?}"
            );
        }
    }

    #[test]
    fn daily_cap_overflow_goes_to_frontier() {
        let engine = PigEngine::new();
        assert_eq!(
            engine.route_concept(0.95, StrictnessProfile::Balanced, false, 12, 12),
            RoutingDecision::DailyFrontier
        );
        assert_eq!(
            engine.route_concept(0.95, StrictnessProfile::Balanced, false, 11, 12),
            RoutingDecision::AutoPromoteVault
        );
        assert_eq!(
            engine.route_concept(0.58, StrictnessProfile::Exploratory, false, 1, 1),
            RoutingDecision::DailyFrontier
        );
        assert_eq!(
            engine.route_concept(0.90, StrictnessProfile::Strict, false, 0, 0),
            RoutingDecision::DailyFrontier
        );
        assert_eq!(
            engine.route_concept(0.60, StrictnessProfile::Balanced, false, 100, 12),
            RoutingDecision::DailyFrontier
        );
        assert_eq!(
            engine.route_concept(0.20, StrictnessProfile::Balanced, false, 100, 0),
            RoutingDecision::Drop
        );
    }

    #[test]
    fn mastered_concepts_are_silent_backlinks() {
        let engine = PigEngine::new();
        for profile in [
            StrictnessProfile::Exploratory,
            StrictnessProfile::Balanced,
            StrictnessProfile::Strict,
        ] {
            for pig in [0.0, 0.10, 0.55, 0.99] {
                assert_eq!(
                    engine.route_concept(pig, profile, true, 0, 12),
                    RoutingDecision::SilentVaultBacklink,
                    "{profile:?} {pig}"
                );
            }
        }
        assert_eq!(
            engine.route_concept(0.99, StrictnessProfile::Exploratory, true, 50, 12),
            RoutingDecision::SilentVaultBacklink
        );
    }

    #[test]
    fn calibration_converges_and_stays_normalized() {
        let rare = features(0.95, 0.05, 0.05, 0.05, 0.0);
        let mut positive = PigEngine::new();
        let start = positive.weights.w_rarity;
        for _ in 0..40 {
            positive.calibrate_weights(&rare, true);
        }
        assert!(positive.weights.w_rarity > start + 0.15);
        assert_simplex(&positive.weights);

        let mut negative = PigEngine::new();
        for _ in 0..40 {
            negative.calibrate_weights(&rare, false);
        }
        assert!(negative.weights.w_rarity < 0.10);
        assert_simplex(&negative.weights);

        let mut mixed = PigEngine::new();
        let vectors = [
            features(0.95, 0.05, 0.05, 0.05, 0.0),
            features(1.0, 1.0, 1.0, 1.0, 0.10),
            features(0.0, 0.0, 0.0, 0.0, 0.0),
            features(0.1, 0.95, 0.1, 0.1, 0.0),
            features(0.2, 0.2, 0.9, 0.2, 0.06),
            features(0.0, 1.0, 0.0, 0.0, 0.0),
        ];
        for _ in 0..20 {
            for (idx, vector) in vectors.iter().enumerate() {
                mixed.calibrate_weights(vector, idx % 2 == 0);
            }
        }
        assert_simplex(&mixed.weights);

        let mut vault = PigEngine::new();
        let vault_heavy = features(0.05, 0.95, 0.05, 0.05, 0.0);
        let vault_start = vault.weights.w_vault_dist;
        for _ in 0..40 {
            vault.calibrate_weights(&vault_heavy, true);
        }
        assert!(vault.weights.w_vault_dist > vault_start);
        assert_simplex(&vault.weights);
    }
}
