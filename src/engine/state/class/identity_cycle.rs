//! Continuous resource accounting driven by the event queue, independent per worker.
use super::ClassState;
use crate::profile::identity_cycle::CycleRules;

#[derive(Debug, Clone)]
pub struct IdentityCycleState {
    pub rules: CycleRules,
    pub gauge: f64,
    pub phase: usize,
    pub mp: f64,
    pub max_mp: f64,
    pub ultimate: f64,
    pub now: u64,
    pub active_since: u64,
    pub exhaustion_until: u64,
    pub fatigue: u32,
    pub last_absorption: Option<u64>,
    pub generation: u64,
    pub scheduled_deadline: Option<u64>,
    pub used_in_activation: std::collections::BTreeSet<u32>,
    pub stacks: u32,
    pub last_stack: Option<u64>,
    pub rush_stage: usize,
    pub rush_ready_at: u64,
}
impl IdentityCycleState {
    pub fn new(rules: CycleRules, max_mp: f64) -> Result<Self, String> {
        if !rules.gauge_max.is_finite()
            || rules.gauge_max <= 0.
            || !rules.initial_gauge.is_finite()
            || !(0. ..=rules.gauge_max).contains(&rules.initial_gauge)
            || rules.active_duration_ms == 0
            || rules.active_duration_ms > 3600000
            || !max_mp.is_finite()
            || max_mp <= 0.
            || rules.normal_phase == rules.exhaustion_phase
            || rules.initial_phase == rules.exhaustion_phase
            || !rules.initial_ultimate_point.is_finite()
            || !(0. ..=10000.).contains(&rules.initial_ultimate_point)
            || !rules.drain_per_second.is_finite()
            || rules.drain_per_second < 0.
            || !rules.always_damage_multiplier.is_finite()
            || rules.always_damage_multiplier <= 0.
            || !rules.stack_damage_per_stack.is_finite()
            || rules.stack_damage_per_stack < 0.
            || rules.stack_max > 0 && rules.stack_interval_ms == 0
            || !rules.absorption_mana_fraction.is_finite()
            || !(0. ..=1.).contains(&rules.absorption_mana_fraction)
            || rules
                .active_cast_gauge_costs
                .values()
                .any(|v| !v.is_finite() || *v < 0.)
            || [
                rules.absorption_fraction,
                rules.fatigue_drain_increase,
                rules.released_cooldown_reduction,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v < 0.)
            || rules.absorption_fraction > 1.
            || rules.released_cooldown_reduction > 1.
            || rules.absorption_fraction > 0. && rules.absorption_cooldown_ms == 0
            || rules.hit_gains.values().any(|v| !v.is_finite() || *v < 0.)
        {
            return Err("invalid sourced identity-cycle rules".into());
        }
        Ok(Self {
            phase: rules.initial_phase,
            gauge: rules.initial_gauge,
            ultimate: rules.initial_ultimate_point,
            rules,
            mp: max_mp,
            max_mp,
            now: 0,
            active_since: 0,
            exhaustion_until: 0,
            fatigue: 0,
            last_absorption: None,
            generation: 0,
            scheduled_deadline: None,
            used_in_activation: Default::default(),
            stacks: 0,
            last_stack: None,
            rush_stage: 0,
            rush_ready_at: 0,
        })
    }
    pub fn active(&self) -> bool {
        self.phase != self.rules.normal_phase && self.phase != self.rules.exhaustion_phase
    }
    fn drain_per_ms(&self) -> f64 {
        if self.rules.infinite_active {
            0.
        } else {
            let base = if self.rules.drain_per_second > 0. {
                self.rules.drain_per_second / 1000.
            } else {
                self.rules.gauge_max / self.rules.active_duration_ms as f64
            };
            base * (1. + self.fatigue as f64 * self.rules.fatigue_drain_increase)
        }
    }
    pub fn can_cast(&self, id: u32) -> bool {
        if self.used_in_activation.contains(&id) {
            return false;
        }
        if self.rules.rush_chain.contains(&id)
            && (!self.active()
                || self.rules.rush_chain.get(self.rush_stage) != Some(&id)
                || self.now < self.rush_ready_at)
        {
            return false;
        }
        if self.rules.activation_skills.contains_key(&id) {
            return self.phase == self.rules.normal_phase && self.gauge >= self.rules.gauge_max;
        }
        if self.rules.exit_skills.contains(&id) {
            return self.active();
        }
        self.rules
            .allowed_skill_phases
            .get(&id)
            .is_none_or(|phases| phases.contains(&self.phase))
    }
    pub fn cast(&mut self, id: u32) -> bool {
        if !self.can_cast(id) {
            return false;
        }
        if let Some(phase) = self.rules.activation_skills.get(&id) {
            self.phase = *phase;
            self.active_since = self.now;
            self.fatigue = 0;
            self.stacks = 0;
            self.rush_stage = 0;
            self.rush_ready_at = self.now;
            self.used_in_activation.clear();
            self.generation += 1;
            return true;
        }
        if self.rules.exit_skills.contains(&id) {
            self.end();
            return true;
        }
        if self.rules.once_per_activation.contains(&id) {
            self.used_in_activation.insert(id);
        }
        if self.rules.rush_chain.get(self.rush_stage) == Some(&id) {
            self.rush_stage += 1;
        }
        if self.active() {
            if let Some(cost) = self.rules.active_cast_gauge_costs.get(&id) {
                self.gauge = (self.gauge - cost).max(0.);
                if self.gauge == 0. {
                    self.end();
                }
            }
        }
        false
    }
    pub fn landed_hit(&mut self, hit_id: &str) -> f64 {
        let before = self.gauge;
        if self.phase == self.rules.normal_phase {
            self.gauge = (self.gauge + self.rules.hit_gains.get(hit_id).copied().unwrap_or(0.))
                .min(self.rules.gauge_max);
        }
        let absorbed = self.phase != self.rules.exhaustion_phase
            && self.rules.absorption_fraction > 0.
            && self
                .last_absorption
                .is_none_or(|last| self.now >= last + self.rules.absorption_cooldown_ms);
        if absorbed {
            self.gauge = (self.gauge + self.rules.gauge_max * self.rules.absorption_fraction)
                .min(self.rules.gauge_max);
            self.mp =
                (self.mp + self.max_mp * self.rules.absorption_mana_fraction).min(self.max_mp);
            self.last_absorption = Some(self.now);
            self.generation += 1;
        }
        if self.active()
            && self.rules.stack_max > 0
            && if self.rules.stack_requires_absorption {
                absorbed
            } else {
                self.last_stack
                    .is_none_or(|at| self.now >= at + self.rules.stack_interval_ms)
            }
        {
            self.stacks = (self.stacks + 1).min(self.rules.stack_max);
            self.last_stack = Some(self.now);
        }
        self.gauge - before
    }
    fn end(&mut self) {
        self.gauge = 0.;
        self.stacks = 0;
        self.generation += 1;
        let duration = if self
            .rules
            .fixed_exhaustion_max_fatigue
            .is_some_and(|cap| self.fatigue <= cap)
        {
            self.rules.fixed_exhaustion_ms.unwrap_or(0)
        } else {
            self.rules
                .exhaustion_duration_ms
                .saturating_sub(self.fatigue as u64 * self.rules.fatigue_exhaustion_reduction_ms)
                .max(self.rules.minimum_exhaustion_ms)
        };
        if duration == 0 {
            self.phase = self.rules.normal_phase;
        } else {
            self.phase = self.rules.exhaustion_phase;
            self.exhaustion_until = self.now + duration;
        }
    }
    pub fn end_after_skill(&mut self, id: u32) {
        if self.active() && self.rules.rush_chain.last() == Some(&id) {
            self.end();
        }
    }
    pub fn damage_multiplier(&self) -> f64 {
        self.rules.always_damage_multiplier
            * (1.
                + if self.active() {
                    self.stacks as f64 * self.rules.stack_damage_per_stack
                } else {
                    0.
                })
    }
    pub fn advance(&mut self, time: u64) -> Result<bool, String> {
        if time < self.now {
            return Err("identity clock moved backwards".into());
        }
        let before = self.phase;
        while self.now < time {
            if self.phase == self.rules.exhaustion_phase {
                self.now = time.min(self.exhaustion_until);
                if self.now == self.exhaustion_until {
                    self.phase = self.rules.normal_phase;
                    if self.rules.refill_after_exhaustion {
                        self.gauge = self.rules.gauge_max;
                    }
                    self.generation += 1;
                }
            } else if self.active() {
                let next_fatigue = if self.rules.fatigue_interval_ms > 0
                    && self.fatigue < self.rules.fatigue_max
                {
                    self.active_since + (self.fatigue as u64 + 1) * self.rules.fatigue_interval_ms
                } else {
                    u64::MAX
                };
                let depletion = if self.drain_per_ms() > 0. {
                    self.now + (self.gauge / self.drain_per_ms()).ceil().max(1.) as u64
                } else {
                    u64::MAX
                };
                let at = time.min(next_fatigue).min(depletion);
                self.gauge = (self.gauge - (at - self.now) as f64 * self.drain_per_ms()).max(0.);
                self.now = at;
                if self.gauge < 1e-8 {
                    self.end();
                } else if self.now == next_fatigue {
                    self.fatigue += 1;
                }
            } else {
                self.now = time;
            }
        }
        Ok(before != self.phase)
    }
    pub fn next_deadline(&self) -> Option<u64> {
        if self.phase == self.rules.exhaustion_phase {
            return Some(self.exhaustion_until);
        }
        if !self.active() {
            return None;
        }
        let depletion = if self.drain_per_ms() > 0. {
            self.now + (self.gauge / self.drain_per_ms()).ceil().max(1.) as u64
        } else {
            u64::MAX
        };
        let fatigue = if self.rules.fatigue_interval_ms > 0 && self.fatigue < self.rules.fatigue_max
        {
            self.active_since + (self.fatigue as u64 + 1) * self.rules.fatigue_interval_ms
        } else {
            u64::MAX
        };
        let next = depletion.min(fatigue);
        (next != u64::MAX).then_some(next)
    }
}
impl ClassState for IdentityCycleState {
    fn clone_box(&self) -> Box<dyn ClassState> {
        Box::new(self.clone())
    }
    fn as_identity_cycle(&self) -> Option<&Self> {
        Some(self)
    }
    fn as_identity_cycle_mut(&mut self) -> Option<&mut Self> {
        Some(self)
    }
    fn get_resource(&self, name: &str) -> f64 {
        if name == self.rules.gauge_name {
            return self.gauge;
        }
        match name {
            "Mp" => self.mp,
            "UltimatePoint" => self.ultimate,
            "IdentityPhase" => self.phase as f64,
            "IdentityNormal" => (self.phase == self.rules.normal_phase) as u8 as f64,
            "IdentityActive" => self.active() as u8 as f64,
            _ => 0.,
        }
    }
    fn get_resource_max(&self, name: &str) -> f64 {
        if name == self.rules.gauge_name {
            return self.rules.gauge_max;
        }
        match name {
            "Mp" => self.max_mp,
            "UltimatePoint" => 10000.,
            _ => 1.,
        }
    }
    fn set_resource(&mut self, name: &str, value: f64) {
        if !value.is_finite() {
            return;
        }
        if name == self.rules.gauge_name {
            if value <= self.gauge || self.phase == self.rules.normal_phase {
                self.gauge = value.clamp(0., self.rules.gauge_max);
                if self.gauge == 0. && self.active() {
                    self.end();
                }
            }
        } else {
            match name {
                "Mp" => self.mp = value.clamp(0., self.max_mp),
                "UltimatePoint" => self.ultimate = value.clamp(0., 10000.),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rules() -> CycleRules {
        CycleRules {
            class_name: "test".into(),
            gauge_name: "Fury".into(),
            gauge_max: 10000.,
            normal_phase: 0,
            active_phase: 1,
            exhaustion_phase: 2,
            active_duration_ms: 30000,
            always_damage_multiplier: 1.,
            activation_skills: hashbrown::HashMap::from([(10, 1)]),
            hit_gains: hashbrown::HashMap::from([("hit".into(), 4000.)]),
            ..Default::default()
        }
    }
    #[test]
    fn hits_fill_but_do_not_activate_and_exhaustion_has_an_exact_deadline() {
        let mut r = rules();
        r.exhaustion_duration_ms = 30000;
        let mut c = IdentityCycleState::new(r, 100.).unwrap();
        assert!(!c.can_cast(10));
        for _ in 0..3 {
            c.landed_hit("hit");
        }
        assert_eq!((c.phase, c.gauge), (0, 10000.));
        assert!(c.cast(10));
        assert!(!c.can_cast(10));
        c.advance(29999).unwrap();
        assert_eq!(c.phase, 1);
        c.landed_hit("hit");
        assert!(c.gauge < 1.);
        c.advance(30000).unwrap();
        assert_eq!((c.phase, c.gauge), (2, 0.));
        assert_eq!(c.landed_hit("hit"), 0.);
        c.advance(59999).unwrap();
        assert_eq!(c.phase, 2);
        c.advance(60000).unwrap();
        assert_eq!(c.phase, 0);
        assert_eq!(c.landed_hit("hit"), 4000.);
    }
    #[test]
    fn fatigue_integrates_piecewise_and_absorption_cooldown_survives_entries() {
        let mut r = rules();
        r.initial_gauge = 10000.;
        r.absorption_fraction = 0.1;
        r.absorption_mana_fraction = 0.03;
        r.absorption_cooldown_ms = 1000;
        r.fatigue_interval_ms = 3000;
        r.fatigue_max = 100;
        r.fatigue_drain_increase = 0.1;
        let mut c = IdentityCycleState::new(r, 100.).unwrap();
        c.cast(10);
        c.advance(3000).unwrap();
        assert!((c.gauge - 9000.).abs() < 1e-8);
        assert_eq!(c.fatigue, 1);
        c.advance(6000).unwrap();
        assert!((c.gauge - 7900.).abs() < 1e-8);
        assert_eq!(c.fatigue, 2);
        assert!((c.landed_hit("hit") - 1000.).abs() < 1e-8);
        assert_eq!(c.landed_hit("hit"), 0.);
        c.advance(6999).unwrap();
        assert_eq!(c.landed_hit("hit"), 0.);
        c.advance(7000).unwrap();
        assert!((c.landed_hit("hit") - 1000.).abs() < 1e-8);
        assert!(c.advance(6999).is_err());
    }
    #[test]
    fn mayhem_does_not_drain_and_live_stacks_reset_on_exit() {
        let mut r = rules();
        r.initial_gauge = 10000.;
        r.infinite_active = true;
        r.stack_max = 10;
        r.stack_interval_ms = 1000;
        r.stack_damage_per_stack = 0.021;
        r.exit_skills = vec![11];
        r.exhaustion_duration_ms = 30000;
        r.refill_after_exhaustion = true;
        let mut c = IdentityCycleState::new(r, 100.).unwrap();
        c.cast(10);
        for time in 0..11 {
            c.advance(time * 1000).unwrap();
            c.landed_hit("hit");
        }
        assert_eq!((c.gauge, c.stacks), (10000., 10));
        assert!((c.damage_multiplier() - 1.21).abs() < 1e-12);
        assert_eq!(c.next_deadline(), None);
        c.cast(11);
        assert_eq!(c.stacks, 0);
        c.advance(40000).unwrap();
        assert_eq!((c.phase, c.gauge), (0, 10000.));
    }
}
