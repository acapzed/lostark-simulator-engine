//! Explicitly sourced automatic-cycle configuration and phase-specific profiles.
use super::{CharacterProfiles, TriggerEffect};
use hashbrown::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CycleRules {
    pub class_name: String,
    pub gauge_name: String,
    pub gauge_max: f64,
    pub initial_gauge: f64,
    pub initial_phase: usize,
    pub initial_ultimate_point: f64,
    pub normal_phase: usize,
    pub active_phase: usize,
    pub exhaustion_phase: usize,
    pub active_duration_ms: u64,
    pub drain_per_second: f64,
    pub infinite_active: bool,
    pub exhaustion_duration_ms: u64,
    pub activation_skills: HashMap<u32, usize>,
    pub exit_skills: Vec<u32>,
    pub allowed_skill_phases: HashMap<u32, Vec<usize>>,
    pub once_per_activation: Vec<u32>,
    pub hit_gains: HashMap<String, f64>,
    pub absorption_fraction: f64,
    pub absorption_mana_fraction: f64,
    pub absorption_cooldown_ms: u64,
    pub fatigue_interval_ms: u64,
    pub fatigue_max: u32,
    pub fatigue_drain_increase: f64,
    pub fatigue_exhaustion_reduction_ms: u64,
    pub minimum_exhaustion_ms: u64,
    pub fixed_exhaustion_ms: Option<u64>,
    pub fixed_exhaustion_max_fatigue: Option<u32>,
    pub stack_max: u32,
    pub stack_interval_ms: u64,
    pub stack_damage_per_stack: f64,
    pub stack_requires_absorption: bool,
    pub always_damage_multiplier: f64,
    pub active_cast_gauge_costs: HashMap<u32, f64>,
    pub amplify_berserker_burst: bool,
    pub rush_chain: Vec<u32>,
    pub rush_cooldown_reduction_ms: u64,
    #[serde(default)]
    pub rush_runtime_ids: Vec<u32>,
    pub refill_after_exhaustion: bool,
    pub released_cooldown_reduction: f64,
    pub cooldown_reset_skill_ids: Vec<u32>,
    pub entry_effects: Vec<TriggerEffect>,
    pub exit_effects: Vec<TriggerEffect>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentityCycle {
    pub rules: CycleRules,
    pub phase_names: Vec<String>,
    pub phases: Vec<CharacterProfiles>,
}
