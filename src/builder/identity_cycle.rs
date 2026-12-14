//! Compose reviewed phase compilers into one live identity-cycle profile.
use crate::profile::identity_cycle::{CycleRules, IdentityCycle};
use crate::profile::{CharacterProfiles, GlobalTrigger, SkillProfile, SkillTag};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    schema: u32,
    rules: CycleRules,
    phase_names: Vec<String>,
    phase_requests: Vec<Value>,
    extra_skill_requests: Vec<Value>,
    apl_config: String,
    #[serde(default)]
    warnings: Vec<String>,
}
fn game_id(skill: &SkillProfile) -> u32 {
    skill
        .tags
        .iter()
        .find_map(|t| {
            if let SkillTag::SkillId(id) = t {
                Some(*id)
            } else {
                None
            }
        })
        .unwrap_or(0)
}
fn remap(value: &mut Value, ids: &BTreeMap<u32, u32>) {
    match value {
        Value::Array(v) => {
            for v in v {
                remap(v, ids)
            }
        }
        Value::Object(o) => {
            for (key, v) in o {
                if matches!(key.as_str(), "tags" | "SkillTag" | "SkillCastTag") {
                    continue;
                }
                if matches!(
                    key.as_str(),
                    "skill_id" | "SkillId" | "SkillCastId" | "BeforeSkillCastId"
                ) {
                    if let Some(id) = v.as_u64() {
                        if let Some(new) = ids.get(&(id as u32)) {
                            *v = Value::from(*new);
                        }
                    }
                } else if key == "skill_ids" {
                    if let Some(values) = v.as_array_mut() {
                        for v in values {
                            if let Some(id) = v.as_u64() {
                                if let Some(new) = ids.get(&(id as u32)) {
                                    *v = Value::from(*new);
                                }
                            }
                        }
                    }
                } else {
                    remap(v, ids)
                }
            }
        }
        _ => {}
    }
}
pub fn build(json: &str) -> Result<CharacterProfiles, String> {
    let outer: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut input: Input = serde_json::from_value(outer["identityCycle"].clone())
        .map_err(|e| format!("자동 아이덴티티 입력: {e}"))?;
    if input.schema != 1
        || input.phase_requests.is_empty()
        || input.phase_requests.len() != input.phase_names.len()
        || input.phase_names.len() > 5
    {
        return Err("자동 아이덴티티 단계 계약 오류".into());
    }
    let count = input.phase_names.len();
    if [
        input.rules.normal_phase,
        input.rules.active_phase,
        input.rules.exhaustion_phase,
        input.rules.initial_phase,
    ]
    .iter()
    .any(|p| *p >= count)
        || input.rules.activation_skills.values().any(|p| *p >= count)
        || input
            .rules
            .allowed_skill_phases
            .values()
            .flatten()
            .any(|p| *p >= count)
    {
        return Err("아이덴티티 단계 인덱스 오류".into());
    }
    let mut phases = Vec::new();
    for request in &input.phase_requests {
        if request["character"]["className"].as_str() != Some(&input.rules.class_name) {
            return Err("아이덴티티 직업 불일치".into());
        }
        let text = request.to_string();
        phases.push(match input.rules.class_name.as_str() {
            "소서리스" => super::sorceress_snapshot::build(&text)?,
            "버서커" => super::berserker_snapshot::build(&text)?,
            "슬레이어" => super::slayer_snapshot::build(&text)?,
            _ => return Err("자동 아이덴티티 직업 미지원".into()),
        });
    }
    let mut extras = Vec::new();
    for request in &input.extra_skill_requests {
        if request["character"]["className"].as_str() != Some(&input.rules.class_name) {
            return Err("아이덴티티 동작 직업 불일치".into());
        }
        let extra = super::build_inner(&request.to_string(), true)?;
        if extra.skills.len() != 1 {
            return Err("아이덴티티 동작은 단일 스킬이어야 합니다".into());
        }
        let mut skill = extra.skills.into_iter().next().unwrap();
        skill.max_uses = 0;
        extras.push(skill);
    }
    // Canonical skill indices are shared by phase profiles and all queued hits.
    let mut canonical = Vec::<SkillProfile>::new();
    for s in phases.iter().flat_map(|p| &p.skills).chain(extras.iter()) {
        if game_id(s) == 0 {
            return Err("아이덴티티 스킬 원본 ID 없음".into());
        }
        if !canonical.iter().any(|c| game_id(c) == game_id(s)) {
            canonical.push(s.clone());
        }
    }
    for skill in &mut canonical {
        if let Some(stage) = input
            .rules
            .rush_chain
            .iter()
            .position(|id| *id == game_id(skill))
        {
            skill.name = format!("블러디 러쉬 {}", stage + 1);
        }
    }
    let mut trigger_slots = BTreeMap::<String, usize>::new();
    let declared_allowed = input.rules.allowed_skill_phases.clone();
    for (phase_index, phase) in phases.iter_mut().enumerate() {
        if input.rules.amplify_berserker_burst
            && input.rules.class_name == "버서커"
            && input.phase_names[phase_index] == "burst"
        {
            let bonus = phase.stat.specialization / 699. * 0.26;
            phase
                .stat
                .crit_rate
                .insert("identity_cycle:burst_specialization".into(), 30. * bonus);
            phase
                .stat
                .attack_speed
                .insert("identity_cycle:burst_specialization".into(), 0.2 * bonus);
            phase
                .stat
                .movement_speed
                .insert("identity_cycle:burst_specialization".into(), 0.2 * bonus);
            phase.stat.compiled_sums = None;
        }
        let old = phase.skills.clone();
        let ids = old
            .iter()
            .map(|s| {
                (
                    s.skill_id,
                    canonical
                        .iter()
                        .position(|c| game_id(c) == game_id(s))
                        .unwrap() as u32,
                )
            })
            .collect::<BTreeMap<_, _>>();
        if phase_index == input.rules.active_phase {
            for effects in [
                &mut input.rules.entry_effects,
                &mut input.rules.exit_effects,
            ] {
                let mut v = serde_json::to_value(&*effects).unwrap();
                remap(&mut v, &ids);
                *effects = serde_json::from_value(v).map_err(|e| e.to_string())?;
            }
        }
        let mut globals =
            serde_json::to_value(&phase.global_triggers).map_err(|e| e.to_string())?;
        remap(&mut globals, &ids);
        phase.global_triggers =
            serde_json::from_value::<Vec<GlobalTrigger>>(globals).map_err(|e| e.to_string())?;
        phase.identity_trigger_slots = phase
            .global_triggers
            .iter()
            .map(|g| {
                let key = serde_json::to_value(g).unwrap().to_string();
                let next = trigger_slots.len();
                *trigger_slots.entry(key).or_insert(next)
            })
            .collect();
        let mut normalized = Vec::new();
        for (index, template) in canonical.iter().enumerate() {
            let found = old.iter().find(|s| game_id(s) == game_id(template));
            let mut skill = found.unwrap_or(template).clone();
            if found.is_some() {
                let mut v = serde_json::to_value(&skill).unwrap();
                remap(&mut v, &ids);
                skill = serde_json::from_value(v).map_err(|e| e.to_string())?;
            }
            skill.skill_id = index as u32;
            skill.name = template.name.clone();
            if input.rules.activation_skills.contains_key(&game_id(&skill))
                || input.rules.once_per_activation.contains(&game_id(&skill))
            {
                skill.max_uses = 0;
            }
            let allowed = input
                .rules
                .allowed_skill_phases
                .entry(game_id(&skill))
                .or_default();
            if found.is_some()
                && declared_allowed
                    .get(&game_id(&skill))
                    .is_none_or(|p| p.contains(&phase_index))
                && !allowed.contains(&phase_index)
            {
                allowed.push(phase_index);
            }
            normalized.push(skill);
        }
        phase.skills = normalized;
        for key in [
            "sorceress_snapshot:model",
            "berserker_snapshot:model",
            "slayer_snapshot:model",
        ] {
            phase.buff_metadata.remove(key);
        }
    }
    // Dedicated identity actions are available according to the runtime rules.
    for extra in &extras {
        input.rules.allowed_skill_phases.remove(&game_id(extra));
    }
    input.rules.rush_runtime_ids = input
        .rules
        .rush_chain
        .iter()
        .map(|id| {
            canonical
                .iter()
                .position(|s| game_id(s) == *id)
                .map(|i| i as u32)
                .ok_or("러쉬 단계 스킬 누락")
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Queued identity hits retain their cast-selected source event. Charge and
    // combo structures still need a stable action contract across phases.
    for index in 0..canonical.len() {
        let first = &phases[0].skills[index];
        for phase in &phases[1..] {
            let other = &phase.skills[index];
            if first.max_stacks != other.max_stacks
                || first.cast_times_ms.len() != other.cast_times_ms.len()
            {
                return Err(format!(
                    "상태별 충전 구조가 다른 선택은 자동 회전 대응이 필요합니다: {}",
                    first.name
                ));
            }
        }
    }
    // Phase-local skill availability is the union discovered above, intersected
    // with the source-specific activation and special-skill rules in ClassState.
    let mut default_order = canonical.iter().map(game_id).collect::<Vec<_>>();
    default_order.sort_by_key(|id| {
        if input.rules.activation_skills.contains_key(id) {
            0
        } else {
            1
        }
    });
    let apl = if input.apl_config.trim().is_empty() {
        serde_json::json!({"name":"자동 아이덴티티 기본 APL","class":input.rules.class_name,"skills":default_order.iter().map(|id|&canonical.iter().find(|s|game_id(s)==*id).unwrap().name).collect::<Vec<_>>()}).to_string()
    } else {
        input.apl_config
    };
    let apl = if !input.rules.rush_chain.is_empty() {
        apl.replace("\"블러디 러쉬\"", "\"블러디 러쉬 1\"")
    } else {
        apl
    };
    for phase in &mut phases {
        let p = super::apl::build(&apl, &phase.skills, &[], &[])?;
        phase.apl_order = p.order;
        phase.apl_actions = p.actions;
        for id in input.rules.activation_skills.keys() {
            let runtime = canonical
                .iter()
                .position(|s| game_id(s) == *id)
                .ok_or("진입 스킬이 없습니다")? as u32;
            if !phase.apl_order.contains(&runtime) {
                phase.apl_order.insert(0, runtime);
                if !phase.apl_actions.is_empty() {
                    phase.apl_actions.insert(
                        0,
                        crate::profile::AplAction {
                            skill_id: runtime,
                            conditions: vec![],
                        },
                    );
                }
            }
        }
        if input.rules.class_name == "소서리스" && input.rules.activation_skills.is_empty() {
            if let Some(index) = canonical.iter().position(|s| game_id(s) == 37110) {
                let runtime = index as u32;
                if !phase.apl_order.contains(&runtime) {
                    if phase.apl_actions.is_empty() {
                        phase.apl_actions = phase
                            .apl_order
                            .iter()
                            .map(|id| crate::profile::AplAction {
                                skill_id: *id,
                                conditions: vec![],
                            })
                            .collect();
                    }
                    phase.apl_order.insert(0, runtime);
                    phase.apl_actions.insert(
                        0,
                        crate::profile::AplAction {
                            skill_id: runtime,
                            conditions: vec![crate::profile::AplCondition::Resource {
                                resource: input.rules.gauge_name.clone(),
                                operator: crate::profile::CompareOperator::Gte,
                                value: input.rules.gauge_max,
                            }],
                        },
                    );
                }
            }
        }
        for id in input.rules.rush_runtime_ids.iter().skip(1).rev() {
            phase.apl_order.insert(0, *id);
            if !phase.apl_actions.is_empty() {
                phase.apl_actions.insert(
                    0,
                    crate::profile::AplAction {
                        skill_id: *id,
                        conditions: vec![],
                    },
                );
            }
        }
    }
    let mut main = phases[input.rules.initial_phase].clone();
    crate::engine::state::class::identity_cycle::IdentityCycleState::new(
        input.rules.clone(),
        if main.max_mp > 0. { main.max_mp } else { 100. },
    )?;
    main.buff_metadata.insert("identity_cycle:model".into(),crate::profile::actor::BuffMetadata{name:format!("{} 자동 아이덴티티",input.rules.class_name),icon:String::new(),source:serde_json::json!({"schema":1,"sourceClass":input.rules.class_name,"model":"automatic_identity","ordinaryClassSupported":true,"source":input.rules.source,"warnings":input.warnings}).to_string()});
    main.identity_cycle = Some(Box::new(IdentityCycle {
        rules: input.rules,
        phase_names: input.phase_names,
        phases,
    }));
    Ok(main)
}
