use wasm_bindgen::prelude::*;

mod builder;
mod constants;
mod engine;
mod profile;
mod profile_transfer;
#[cfg(test)]
mod reaper_tests;
#[cfg(test)]
mod identity_cycle_tests;

use profile::CharacterProfiles;

#[wasm_bindgen]
pub fn supports_absolute_identity_gain() -> bool { true }
#[wasm_bindgen]
pub fn supports_automatic_identity() -> bool { true }

#[wasm_bindgen(start)]
pub fn start() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}

/// CharacterProfiles를 빌드하고 힙에 올린 뒤 raw 포인터를 반환한다.
///
/// 포인터는 이를 만든 WASM 인스턴스의 메모리 안에서만 사용한다.
/// 시뮬레이션 완료 후 반드시 free_profiles()로 해제해야 한다.
#[wasm_bindgen]
pub fn prepare(json: &str) -> Result<u32, JsValue> {
    builder::build_raid(json)
        .map(|profiles| Box::into_raw(Box::new(profiles)) as u32)
        .map_err(|e| JsValue::from_str(&e))
}

/// Explicit prepared Slayer research snapshot through the common gear/APL builder.
/// Does not enable ordinary Slayer prepare or automatic Fury rotations.
#[wasm_bindgen]
pub fn prepare_slayer_snapshot(json: &str) -> Result<u32, JsValue> {
    builder::slayer_snapshot::build(json)
        .map(|profiles| Box::into_raw(Box::new(profiles)) as u32)
        .map_err(|e| JsValue::from_str(&e))
}

/// Explicit Berserker fixed-state research; ordinary prepare stays rejected.
#[wasm_bindgen]
pub fn prepare_berserker_snapshot(json: &str) -> Result<u32, JsValue> {
    builder::berserker_snapshot::build(json)
        .map(|profiles| Box::into_raw(Box::new(profiles)) as u32)
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn prepare_sorceress_snapshot(json: &str) -> Result<u32, JsValue> {
    builder::sorceress_snapshot::build(json)
        .map(|profiles| Box::into_raw(Box::new(profiles)) as u32)
        .map_err(|e| JsValue::from_str(&e))
}

/// Export one compiled profile without running a combat simulation.
#[wasm_bindgen]
pub fn export_profiles(ptr: u32) -> Result<String, JsValue> {
    let profiles = unsafe { &*(ptr as *const CharacterProfiles) };
    profile_transfer::encode(profiles).map_err(|e| JsValue::from_str(&e))
}

/// Restore compiled data into this instance; never invoke a build/registration path.
#[wasm_bindgen]
pub fn restore_profiles(json: &str) -> Result<u32, JsValue> {
    profile_transfer::decode(json)
        .map(|profiles| Box::into_raw(Box::new(profiles)) as u32)
        .map_err(|e| JsValue::from_str(&e))
}

/// n번 시뮬레이션을 실행하고 SimResult를 JSON 문자열로 반환한다.
///
/// # Safety
/// ptr은 prepare()가 반환한 유효한 CharacterProfiles 포인터여야 한다.
/// free_profiles() 호출 후에는 사용 불가.
#[wasm_bindgen]
pub fn simulate(
    ptr: u32,
    n: u32,
    duration_ms: u32,
    seed_offset: u32,
    progress_cb: Option<js_sys::Function>,
) -> String {
    let profiles = unsafe { &*(ptr as *const CharacterProfiles) };
    let result = engine::simulate(profiles, n, duration_ms, seed_offset, progress_cb.as_ref());
    serde_json::to_string(&result).unwrap_or_else(|e| format!(r#"{{"error":"{}"}}"#, e))
}

/// 지정한 시드로 단 1회 시뮬레이션을 trace 모드로 실행해
/// 실행에 사용한 빌드 프로필, 1 iter의 SimResult 및 이벤트를 JSON으로 반환한다.
/// 프로필은 대표 trace에서 한 번만 직렬화하며 반복 시뮬레이션에는 포함하지 않는다.
///
/// # Safety
/// ptr은 prepare()가 반환한 유효한 CharacterProfiles 포인터여야 한다.
#[wasm_bindgen]
pub fn trace(ptr: u32, seed: u32, duration_ms: u32) -> String {
    let profiles = unsafe { &*(ptr as *const CharacterProfiles) };
    serde_json::to_string(&trace_payload(profiles, seed, duration_ms))
        .unwrap_or_else(|e| format!(r#"{{"error":"{}"}}"#, e))
}

fn trace_payload(profiles: &CharacterProfiles, seed: u32, duration_ms: u32) -> serde_json::Value {
    let (result, trace) = engine::trace_one(profiles, seed as u64, duration_ms);
    let mut payload=serde_json::json!({
        "builtProfile": profiles,
        "result": result,
        "castSequence": trace.casts,
        "cardUses": trace.card_uses,
        "damageEvents": trace.damage_events,
        "classEvents": trace.class_events,
    });
    if !trace.incoming_damage_events.is_empty() {payload["incomingDamageEvents"]=serde_json::json!(trace.incoming_damage_events);}
    if profiles.valkyrie_identity.is_some() {payload["valkyrieEvents"]=serde_json::json!(trace.valkyrie_events);}
    if profiles.identity_cycle.is_some(){payload["identityEvents"]=serde_json::json!(trace.identity_events);}
    if let Some(model)=profiles.buff_metadata.get("slayer_snapshot:model") {
        if let Ok(metadata)=serde_json::from_str::<serde_json::Value>(&model.source) {payload["executionModel"]=metadata;}
    }
    if let Some(model)=profiles.buff_metadata.get("berserker_snapshot:model") {
        if let Ok(metadata)=serde_json::from_str::<serde_json::Value>(&model.source) {payload["executionModel"]=metadata;}
    }
    if let Some(model)=profiles.buff_metadata.get("sorceress_snapshot:model") {
        if let Ok(metadata)=serde_json::from_str::<serde_json::Value>(&model.source) {payload["executionModel"]=metadata;}
    }
    if let Some(model)=profiles.buff_metadata.get("identity_cycle:model"){if let Ok(metadata)=serde_json::from_str::<serde_json::Value>(&model.source){payload["executionModel"]=metadata;}}
    payload
}

/// prepare()로 할당된 CharacterProfiles를 해제한다.
/// 이 포인터를 소유한 인스턴스에서 사용을 마친 후 한 번만 호출한다.
///
/// # Safety
/// ptr은 prepare()가 반환한 유효한 포인터여야 하며,
/// 이 함수 호출 후 해당 포인터는 더 이상 사용할 수 없다.
#[wasm_bindgen]
pub fn free_profiles(ptr: u32) {
    unsafe { drop(Box::from_raw(ptr as *mut CharacterProfiles)) };
}

#[cfg(test)]
mod tests {
    use super::{builder, engine};
    use crate::profile::{
        BuffSpec, CharacterProfiles, HitCondition, HitTrigger, HitTriggerOn, RuntimeDamageSpec,
        SkillCategory, SkillHit, SkillProfile, SkillSlot, SkillTag, SkillType, StackType,
        StatField, StatProfile, TriggerEffect, TriggerFilter,
    };
    use hashbrown::HashMap;

    fn base_arcana_request(
        tripods_json: &str,
        ark_passive_json: &str,
        ark_grids_json: &str,
    ) -> String {
        format!(
            r#"{{
                "character": {{
                    "name": "test_arcana",
                    "className": "아르카나",
                    "stats": {{"maxhp": 100000}},
                    "skills": [
                        {{"name": "셀레스티얼 레인", "level": 1, "rune": null, "tripods": {tripods_json}}}
                    ],
                    "equipments": [],
                    "accessories": [],
                    "bracelet": null,
                    "stone": null,
                    "gems": [],
                    "engravings": [],
                    "arkPassive": {ark_passive_json},
                    "arkGrids": {ark_grids_json},
                    "arkPassiveKarma": null
                }},
                "aplConfig": "",
                "skillData": [
                    {{
                        "name": "셀레스티얼 레인",
                        "gameSkillId": 19140,
                        "identityCategory": 30,
                        "skillControlType": "Normal",
                        "skillSlot": "Normal",
                        "cooldown": 1.0,
                        "castTimesMs": [1000],
                        "hits": [
                            {{"damageRatio": [1.0], "fixedDamage": [100.0], "phase": 0, "identityGain": null}}
                        ],
                        "resourceCost": null,
                        "identityGain": null,
                        "properties": {{"attackType": "", "element": "", "skillGroupIds": [2190402, 2190904]}}
                    }}
                ]
            }}"#
        )
    }

    #[test]
    fn source_chain_free_mana_phase_requires_the_full_first_cost_and_preserves_extra_mp_tax() {
        let mut request: serde_json::Value = serde_json::from_str(&arcana_single_hit_skill_request("chain probe")).unwrap();
        let data=&mut request["skillData"][0];
        data["skillControlType"]=serde_json::json!("Chain");
        data["maxPhase"]=serde_json::json!(2);
        data["castTimesMs"]=serde_json::json!([100,200]);
        data["freeManaPhases"]=serde_json::json!([1]);
        data["resourceCost"]=serde_json::json!({"name":"Mp","cost":[100.0]});
        data["hits"]=serde_json::json!([
            {"damageRatio":[0.0],"fixedDamage":[10.0],"phase":0},
            {"damageRatio":[0.0],"fixedDamage":[20.0],"phase":1}
        ]);
        let mut profiles=builder::build(&request.to_string()).unwrap();
        profiles.class_name="버서커".into();
        for (mp,expected) in [(99.0,0),(100.0,2),(200.0,4)] {
            profiles.max_mp=mp;
            let (result,trace)=engine::trace_one(&profiles,42,2000);
            assert_eq!(trace.casts.len(),expected);
            if expected>0 {assert_eq!(trace.casts[1].time,0.1);}
            assert_eq!(engine::simulate(&profiles,1,2000,42,None).total_damage,result.total_damage);
        }
        profiles.max_mp=250.0;
        profiles.skills[0].extra_mp_cost_ratio=0.1;
        assert_eq!(engine::trace_one(&profiles,42,2000).1.casts.len(),2);
        profiles.skills[0].extra_mp_cost_ratio=0.0;
        profiles.skills[0].free_mana_phases.clear();
        profiles.max_mp=100.0;
        assert_eq!(engine::trace_one(&profiles,42,2000).1.casts.len(),1);
        assert!(serde_json::to_value(&profiles.skills[0]).unwrap().get("free_mana_phases").is_none());
        request["skillData"][0]["freeManaPhases"]=serde_json::json!([2]);
        assert!(builder::build(&request.to_string()).unwrap_err().contains("무료 마나 단계"));
    }

    #[test]
    fn independent_rune_receives_general_damage_without_owner_skill_overlays() {
        use crate::profile;
        let mut request: serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
        request["skillData"][0]["identityCategory"]=serde_json::json!(28);
        request["skillData"][0]["cooldown"]=serde_json::json!(10.0);
        request["character"]["skills"][0]["rune"]=serde_json::json!({"name":"출혈","grade":"전설","effects":[{"kind":"on_hit_dot","dotId":"independent_probe","hitId":"independent_probe","fixedDamage":10.0,"damageRatio":0.2,"firstTickMs":500,"tickIntervalMs":1000,"tickCount":3}]});
        let base=builder::build(&request.to_string()).unwrap();let reference=engine::trace_one(&base,42,4000).1;
        request["character"]["arkPassive"]=serde_json::json!({"commonNodes":[{"name":"general probe","level":1,"effectsByLevel":[[{"kind":"stat","field":"damage_increase","tag":"All","value":20.0}]]}],"classNodes":[]});
        let mut boosted=builder::build(&request.to_string()).unwrap();
        let normal=engine::trace_one(&boosted,42,4000).1;
        for(a,b)in normal.damage_events.iter().zip(&reference.damage_events){assert!((a.result_damage/b.result_damage-1.2).abs()<1e-12,"general {}",a.damage_source);}
        let skill=&mut boosted.skills[0];skill.source_damage_multiplier=1.7;
        skill.cast_buff_stack_damage_bonuses.push(("scoped".into(),0.3));
        skill.buff_damage_bonuses.push(("scoped".into(),0.4));
        skill.buff_crit_damage_bonuses.push(("scoped".into(),1.0));
        skill.timed_effects.push(profile::skill::TimedSkillEffect{phase:0,action_delay_ms:0,until_cast_end:false,action_end_ms:None,effect:profile::TriggerEffect::ApplyBuff(profile::BuffSpec{id:"scoped".into(),effects:HashMap::new(),max_stacks:1,stack_type:profile::StackType::Refresh,duration_ms:1000})});
        let trace=engine::trace_one(&boosted,42,4000).1;
        let dots:Vec<_>=trace.damage_events.iter().filter(|h|h.damage_source=="dot:independent_probe").collect();
        assert_eq!(dots.iter().map(|h|h.time).collect::<Vec<_>>(),vec![0.5,1.5,2.5]);
        for h in dots {let prior=normal.damage_events.iter().find(|b|b.time==h.time&&b.damage_source==h.damage_source).unwrap();assert_eq!(h.result_damage,prior.result_damage,"owner overlays must not enter independent rune");}
    }

    #[test]
    fn whole_skill_modifiers_reach_skill_dots_without_back_attack_bonus() {
        let mut request: serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
        request["skillData"][0]["identityCategory"]=serde_json::json!(28);
        request["skillData"][0]["cooldown"]=serde_json::json!(10.0);
        request["skillData"][0]["hits"][0]["dot"]=serde_json::json!({"dotId":"modifier_probe","chance":1.0,"damageRatio":[0.2],"fixedDamage":[10.0],"firstTickMs":500,"tickIntervalMs":1000,"tickCount":3});
        let baseline=engine::trace_one(&builder::build(&request.to_string()).unwrap(),42,4000).1;
        for tag in ["All","CategoryNormal"] {
            request["character"]["arkPassive"]=serde_json::json!({"commonNodes":[{"name":"whole skill probe","level":1,"effectsByLevel":[[{"kind":"stat","field":"damage_increase","tag":tag,"value":20.0}]]}],"classNodes":[]});
            for back in [false,true] {
                request["skillData"][0]["properties"]["attackType"]=serde_json::json!(if back {"백 어택"} else {""});
                let p=builder::build(&request.to_string()).unwrap();let trace=engine::trace_one(&p,42,4000).1;
                for (a,b) in trace.damage_events.iter().zip(&baseline.damage_events) {
                    let expected=1.2*if back&&a.damage_source=="skill_hit" {1.05} else {1.0};
                    assert!((a.result_damage/b.result_damage-expected).abs()<1e-12,"{tag}/{back}/{}",a.damage_source);
                }
            }
            request["skillData"][0]["properties"]["attackType"]=serde_json::json!("");
        }
    }

    #[test]
    fn skill_gems_scale_hit_and_timed_skill_dots_but_not_rune_dots() {
        let mut request: serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
        let dot=serde_json::json!({"dotId":"skill_probe","hitId":"skill_dot","chance":1.0,"damageRatio":[0.2],"fixedDamage":[10.0],"firstTickMs":500,"tickIntervalMs":1000,"tickCount":3});
        request["skillData"][0]["cooldown"]=serde_json::json!(10.0);
        request["skillData"][0]["hits"][0]["dot"]=dot.clone();
        let mut timed=dot;timed["dotId"]=serde_json::json!("timed_probe");timed["hitId"]=serde_json::json!("timed_dot");
        request["skillData"][0]["timedDots"]=serde_json::json!([{"phase":0,"actionDelayMs":250,"dot":timed}]);
        request["character"]["skills"][0]["rune"]=serde_json::json!({"name":"출혈","grade":"전설","effects":[{"kind":"on_hit_dot","dotId":"rune_probe","hitId":"rune_dot","fixedDamage":10.0,"damageRatio":0.2,"firstTickMs":500,"tickIntervalMs":1000,"tickCount":3}]});
        let off=builder::build(&request.to_string()).unwrap();let reference=engine::trace_one(&off,42,4000).1;
        assert_eq!(reference.damage_events.len(),10);
        for (kind,level,factor) in [("멸화",10,1.4),("겁화",8,1.36),("겁화",10,1.44)] {
            request["character"]["gems"]=serde_json::json!([{"skillName":"셀레스티얼 레인","type":kind,"level":level,"skillEffect":"피해 증가"}]);
            let profile=builder::build(&request.to_string()).unwrap();let (result,trace)=engine::trace_one(&profile,42,4000);
            assert_eq!(trace.damage_events.len(),reference.damage_events.len());
            for (on,off) in trace.damage_events.iter().zip(&reference.damage_events) {
                assert_eq!((on.time,&on.damage_source,on.is_crit),(off.time,&off.damage_source,off.is_crit));
                let expected=if on.damage_source=="dot:rune_probe" {1.0} else {factor};
                assert!((on.result_damage/off.result_damage*off.formula.base_term/on.formula.base_term-expected).abs()<1e-12,"{kind}/{level}/{}",on.damage_source);
            }
            assert_eq!(result.total_damage,engine::simulate(&profile,1,4000,42,None).total_damage);
        }
    }

    #[test]
    fn hit_dot_refresh_is_opt_in_and_keeps_real_cast_ownership() {
        let mut request: serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
        let dot=serde_json::json!({"dotId":"refresh_probe","chance":1.0,"damageRatio":[0.0],"fixedDamage":[10.0],"firstTickMs":500,"tickIntervalMs":1000,"tickCount":3});
        request["skillData"][0]["cooldown"]=serde_json::json!(10.0);
        request["skillData"][0]["hits"]=serde_json::json!([
            {"damageRatio":[0.0],"fixedDamage":[1.0],"phase":0,"actionDelayMs":0,"dot":dot.clone()},
            {"damageRatio":[0.0],"fixedDamage":[1.0],"phase":0,"actionDelayMs":250,"dot":dot}
        ]);
        let legacy=builder::build(&request.to_string()).unwrap();
        let before=engine::trace_one(&legacy,42,3000).1;
        assert_eq!(before.damage_events.iter().filter(|e|e.damage_source=="dot:refresh_probe").count(),6);
        for hit in request["skillData"][0]["hits"].as_array_mut().unwrap(){hit["dot"]["refresh"]=serde_json::json!(true);}
        let refreshed=builder::build(&request.to_string()).unwrap();
        let (result,trace)=engine::trace_one(&refreshed,42,3000);
        let dots:Vec<_>=trace.damage_events.iter().filter(|e|e.damage_source=="dot:refresh_probe").collect();
        assert_eq!(dots.iter().map(|e|e.time).collect::<Vec<_>>(),vec![0.75,1.75,2.75]);
        assert!(dots.iter().all(|e|e.cast_id==Some(trace.casts[0].cast_id)));
        assert_eq!(engine::simulate(&refreshed,1,3000,42,None).total_damage,result.total_damage);
        for hit in request["skillData"][0]["hits"].as_array_mut().unwrap(){hit["dot"]["refresh"]=serde_json::json!(false);}
        let unchanged=builder::build(&request.to_string()).unwrap();
        assert_eq!(serde_json::to_value(&unchanged).unwrap(),serde_json::to_value(&legacy).unwrap());
    }

    #[test]
    fn target_damage_taken_on_hit_benefits_later_hits_and_dots_until_refresh_expires() {
        let mut request:serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
        request["skillData"][0]["cooldown"]=serde_json::json!(10.0);
        let dot=serde_json::json!({"dotId":"target_debuff_dot","chance":1.0,"damageRatio":[0.0],"fixedDamage":[10.0],"firstTickMs":500,"tickIntervalMs":1000,"tickCount":3,"refresh":true});
        request["skillData"][0]["hits"]=serde_json::json!([
            {"damageRatio":[0.0],"fixedDamage":[100.0],"phase":0,"actionDelayMs":0,"dot":dot.clone()},
            {"damageRatio":[0.0],"fixedDamage":[100.0],"phase":0,"actionDelayMs":250,"dot":dot}
        ]);
        let legacy=builder::build(&request.to_string()).unwrap();
        let before=engine::trace_one(&legacy,42,3000).1;
        for hit in request["skillData"][0]["hits"].as_array_mut().unwrap(){
            hit["targetDamageTakenDebuff"]=serde_json::json!({"buffId":"own_target_debuff","percent":6.0,"durationMs":1000});
        }
        let profile=builder::build(&request.to_string()).unwrap();
        let (result,trace)=engine::trace_one(&profile,42,3000);
        assert_eq!(trace.damage_events.len(),5);
        for (new,old) in trace.damage_events.iter().zip(&before.damage_events){
            let factor=if new.time>0.0 && new.time<1.25 {1.06}else{1.0};
            assert_eq!(new.is_crit,old.is_crit);
            assert!((new.result_damage-old.result_damage*factor).abs()<1e-9);
        }
        assert_eq!(engine::simulate(&profile,1,3000,42,None).total_damage,result.total_damage);
        for hit in request["skillData"][0]["hits"].as_array_mut().unwrap(){hit.as_object_mut().unwrap().remove("targetDamageTakenDebuff");}
        assert_eq!(serde_json::to_value(builder::build(&request.to_string()).unwrap()).unwrap(),serde_json::to_value(legacy).unwrap());
    }

    #[test]
    fn timed_source_buff_starts_after_its_notify_and_expires_for_direct_and_dot_damage() {
        let mut request:serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
        request["skillData"][0]["cooldown"]=serde_json::json!(10.0);
        request["skillData"][0]["hits"]=serde_json::json!([
            {"damageRatio":[1.0],"fixedDamage":[0.0],"actionDelayMs":50,"dot":{"dotId":"timed_buff_dot","chance":1.0,"damageRatio":[1.0],"fixedDamage":[0.0],"firstTickMs":300,"tickIntervalMs":500,"tickCount":3}},
            {"damageRatio":[1.0],"fixedDamage":[0.0],"actionDelayMs":200},
            {"damageRatio":[1.0],"fixedDamage":[0.0],"actionDelayMs":700}
        ]);
        let mut legacy=builder::build(&request.to_string()).unwrap();
        legacy.stat.base_attack_power=10000.0;legacy.stat.attack_power_mul.clear();
        let before=engine::trace_one(&legacy,42,1500).1;
        request["skillData"][0]["timedBuffs"]=serde_json::json!([
            {"phase":0,"actionDelayMs":100,"buffId":"source_timed_power","durationMs":500,"effects":{"AttackPowerMul":0.06}}
        ]);
        let mut profile=builder::build(&request.to_string()).unwrap();
        profile.stat.base_attack_power=10000.0;profile.stat.attack_power_mul.clear();
        let (result,trace)=engine::trace_one(&profile,42,1500);
        assert_eq!(trace.damage_events.len(),6);
        for (new,old) in trace.damage_events.iter().zip(&before.damage_events){
            let factor=if new.time>=0.1 && new.time<0.6 {1.06}else{1.0};
            assert_eq!(new.is_crit,old.is_crit);
            assert!((new.formula.attack_power-10000.0*factor).abs()<1e-9);
            assert!((new.result_damage-old.result_damage*factor).abs()<1e-9);
        }
        assert_eq!(engine::simulate(&profile,1,1500,42,None).total_damage,result.total_damage);
        request["skillData"][0]["timedBuffs"][0]["phase"]=serde_json::json!(1);
        assert!(builder::build(&request.to_string()).unwrap_err().contains("동작 시각 버프"));
        request["skillData"][0]["timedBuffs"]=serde_json::json!([]);
        let mut restored=builder::build(&request.to_string()).unwrap();
        restored.stat.base_attack_power=10000.0;restored.stat.attack_power_mul.clear();
        assert_eq!(serde_json::to_value(restored).unwrap(),serde_json::to_value(legacy).unwrap());
    }

    #[test]
    fn build_rejects_unsupported_class_and_unknown_skill_kinds() {
        let base: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        for (path, value, expected) in [
            ("className", "버서커", "지원하지 않는 직업: 버서커"),
            ("skillControlType", "Unknown", "셀레스티얼 레인: 알 수 없는 스킬 조작 방식: Unknown"),
            ("skillSlot", "Unknown", "셀레스티얼 레인: 알 수 없는 스킬 슬롯: Unknown"),
        ] {
            let mut request = base.clone();
            if path == "className" {
                request["character"][path] = serde_json::json!(value);
            } else {
                request["skillData"][0][path] = serde_json::json!(value);
            }
            assert_eq!(builder::build(&request.to_string()).unwrap_err(), expected);
        }
    }

    #[test]
    #[should_panic(expected = "지원하지 않는 직업 상태: 바드")]
    fn engine_does_not_reuse_arcana_state_for_unsupported_profiles() {
        let mut profiles = builder::build(&base_arcana_request("[]", "null", "null")).unwrap();
        profiles.class_name = "바드".to_string();
        engine::trace_one(&profiles, 1, 1000);
    }

    #[test]
    fn build_rejects_missing_level_coefficients_instead_of_zero_damage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["skills"][0]["level"] = serde_json::json!(2);
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "셀레스티얼 레인: 레벨 2의 1타 피해 계수 없음 (1개)"
        );
        request["character"]["skills"][0]["level"] = serde_json::json!(0);
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "셀레스티얼 레인: 스킬 레벨은 1 이상이어야 함"
        );
    }

    #[test]
    fn build_rejects_unknown_skill_resource_instead_of_ignoring_it() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["hits"][0]["identityGain"] =
            serde_json::json!({"name": "UnknownGauge", "value": 10.0});
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "셀레스티얼 레인: 1타 자원 획득의 알 수 없는 자원: UnknownGauge"
        );
    }

    #[test]
    fn build_rejects_unknown_stacking_damage_trigger() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["runtimeSkillDamageStacks"] = serde_json::json!([{
            "buffId": "test_stack",
            "damageIncreasePerStack": 0.1,
            "maxStacks": 4,
            "durationMs": 1000,
            "triggerOn": "cast"
        }]);
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "셀레스티얼 레인: 스택 피해의 알 수 없는 발동 조건: cast"
        );
    }

    #[test]
    fn build_rejects_invalid_runtime_stack_damage_rows() {
        let base: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        for (buff_id, stack) in [("", 1), ("arcana_ruin_stack", 0)] {
            let mut request = base.clone();
            request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!([{
                "targetBuffId": buff_id,
                "stack": stack,
                "damageRatio": [1.0],
                "fixedDamage": [100.0]
            }]);
            assert_eq!(
                builder::build(&request.to_string()).unwrap_err(),
                "셀레스티얼 레인: 스택별 피해의 대상 버프 ID와 1 이상의 스택이 필요함"
            );
        }
        let mut request = base;
        request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!([{
            "targetBuffId": "arcana_ruin_stack",
            "stack": 4
        }]);
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "셀레스티얼 레인: 4스택 피해 계수 없음"
        );
    }

    #[test]
    fn build_rejects_explicit_damage_effects_without_coefficients() {
        let base: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        let mut additional = base.clone();
        additional["skillData"][0]["hits"][0]["additionalDamage"] = serde_json::json!({
            "effectId": 191704,
            "chance": 1.0,
            "targetBuffId": "arcana_ruin_stack",
            "targetBuffStacks": 4,
            "targetBuffMaxStacks": 4,
            "targetBuffDurationMs": 30000
        });
        assert_eq!(
            builder::build(&additional.to_string()).unwrap_err(),
            "셀레스티얼 레인: 1타 추가 피해 계수 없음"
        );

        let mut dot = base;
        dot["skillData"][0]["hits"][0]["dot"] = serde_json::json!({
            "dotId": "test_dot",
            "chance": 1.0,
            "firstTickMs": 500,
            "tickIntervalMs": 1000,
            "tickCount": 3
        });
        assert_eq!(
            builder::build(&dot.to_string()).unwrap_err(),
            "셀레스티얼 레인: 1타 지속 피해 계수 없음"
        );
    }

    #[test]
    fn build_rejects_target_damage_bonus_without_trigger_hit() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["runtimeTargetDamageBonuses"] = serde_json::json!([{
            "triggerEffectId": 192602,
            "targetEffectIds": [192603],
            "buffId": "192610",
            "durationMs": 2000,
            "damageIncrease": 1.0
        }]);
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "셀레스티얼 레인: 대상 피해 증가의 발동 Effect 192602 없음"
        );
    }

    #[test]
    fn build_rejects_unknown_card_runtime_effect() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["cardData"] = serde_json::json!([{
            "skillId": 99999, "name": "시험 카드", "autoLearn": true,
            "runtimeEffects": [{"kind": "unknown_effect"}]
        }]);
        assert_eq!(
            builder::build(&request.to_string()).unwrap_err(),
            "카드 시험 카드: 알 수 없는 실행 효과: unknown_effect"
        );
    }

    #[test]
    fn build_rejects_unknown_selected_sim_effect() {
        let base: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]", "null", r#"{
                "gems": [], "classCores": [],
                "commonCores": [{"name": "시험 코어", "points": 10,
                    "options": [{"pointRequirement": 10,
                        "simEffects": [{"kind": "stat", "field": "unknown_damage", "value": 10}]
                    }]
                }]
            }"#,
        )).unwrap();
        assert_eq!(
            builder::build(&base.to_string()).unwrap_err(),
            "ark_grid:common:시험 코어:p10: 알 수 없는 효과 field=unknown_damage"
        );

        let mut unknown_kind = base;
        unknown_kind["character"]["arkGrids"]["commonCores"][0]["options"][0]["simEffects"][0]["kind"] =
            serde_json::json!("unknown_effect");
        assert_eq!(
            builder::build(&unknown_kind.to_string()).unwrap_err(),
            "ark_grid:common:시험 코어: 알 수 없는 효과 unknown_effect"
        );
    }

    #[test]
    fn trace_payload_preserves_the_exact_built_profile() {
        let profiles = builder::build(&base_arcana_request("[]", "null", "null")).unwrap();
        let before = serde_json::to_value(&profiles).unwrap();
        let payload = super::trace_payload(&profiles, 7, 1000);
        assert_eq!(payload["builtProfile"], before);
        assert_eq!(serde_json::to_value(&profiles).unwrap(), before);
        let restored: crate::profile::CharacterProfiles =
            serde_json::from_value(payload["builtProfile"].clone()).unwrap();
        let (expected, _) = engine::trace_one(&profiles, 7, 1000);
        let (actual, _) = engine::trace_one(&restored, 7, 1000);
        assert_eq!(serde_json::to_value(expected).unwrap(), payload["result"]);
        assert_eq!(serde_json::to_value(actual).unwrap(), payload["result"]);
    }

    fn arcana_quadra_request() -> String {
        r#"{
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "쿼드라 엑셀레이트", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "",
            "skillData": [
                {
                    "name": "쿼드라 엑셀레이트",
                    "identityCategory": 29,
                    "skillControlType": "Normal",
                    "skillSlot": "Normal",
                    "cooldown": 1.0,
                    "castTimesMs": [1000],
                    "hits": [
                        {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null},
                        {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null}
                    ],
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        }"#.to_string()
    }

    fn arcana_single_hit_skill_request(skill_name: &str) -> String {
        let identity_category = match skill_name {
            "백 플러쉬" => 29,
            "셀레스티얼 레인" => 30,
            _ => 28,
        };
        let target_buff_stack_gain = if skill_name == "백 플러쉬" {
            r#", "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 2, "maxStacks": 4, "durationMs": 10000}"#
        } else {
            ""
        };
        format!(
            r#"{{
                "character": {{
                    "name": "test_arcana",
                    "className": "아르카나",
                    "stats": {{"maxhp": 100000}},
                    "skills": [
                        {{"name": "{skill_name}", "level": 1, "rune": null, "tripods": []}}
                    ],
                    "equipments": [],
                    "accessories": [],
                    "bracelet": null,
                    "stone": null,
                    "gems": [],
                    "engravings": [],
                    "arkPassive": null,
                    "arkGrids": null,
                    "arkPassiveKarma": null
                }},
                "aplConfig": "",
                "skillData": [
                    {{
                        "name": "{skill_name}",
                        "identityCategory": {identity_category},
                        "skillControlType": "Normal",
                        "skillSlot": "Normal",
                        "cooldown": 1.0,
                        "castTimesMs": [1000],
                        "hits": [
                            {{"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0{target_buff_stack_gain}, "identityGain": null}}
                        ],
                        "resourceCost": null,
                        "identityGain": null,
                        "properties": {{"attackType": "", "element": ""}}
                    }}
                ]
            }}"#
        )
    }

    fn arcana_spiral_edge_request() -> String {
        r#"{
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "스파이럴 엣지", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "",
            "skillData": [
                {
                    "name": "스파이럴 엣지",
                    "identityCategory": 29,
                    "skillControlType": "Combo",
                    "skillSlot": "Normal",
                    "maxPhase": 2,
                    "cooldown": 14.0,
                    "castTimesMs": [500, 500],
                    "hits": [
                        {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null},
                        {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 1, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null}
                    ],
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        }"#.to_string()
    }

    #[test]
    fn arcana_build_uses_only_auto_learn_cards() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("셀레스티얼 레인")).unwrap();
        request["cardData"] = serde_json::json!([
            {"skillId": 19097, "name": "삼두사", "autoLearn": true},
            {"skillId": 19094, "name": "별", "autoLearn": true},
            {"skillId": 19282, "name": "황제", "autoLearn": false}
        ]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert_eq!(
            profiles.arcana_card_pool.iter().map(|card| card.skill_id).collect::<Vec<_>>(),
            vec![19097, 19094]
        );
    }

    #[test]
    fn emperor_engraving_adds_and_replaces_cards() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "황제의 칙령",
            "grade": "유물",
            "level": 3
        }]);
        request["cardData"] = serde_json::json!([
            {"skillId": 19099, "name": "균형", "autoLearn": true},
            {"skillId": 19098, "name": "심판", "autoLearn": true},
            {"skillId": 19282, "name": "황제", "autoLearn": false},
            {"skillId": 19286, "name": "재상", "autoLearn": false},
            {"skillId": 19287, "name": "제후", "autoLearn": false}
        ]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert_eq!(
            profiles.arcana_card_pool.iter().map(|card| card.skill_id).collect::<Vec<_>>(),
            vec![19282, 19286, 19287]
        );
    }

    #[test]
    fn current_raw_engravings_apply_percent_units_and_independent_damage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([
            {
                "name": "저주받은 인형", "grade": "유물", "level": 4,
                "featureData": {"grades": [{"grade": 1, "stages": [
                    {"stage": 9, "featureType": 114, "values": [2500, 1925]}
                ]}]}
            },
            {
                "name": "질량 증가", "grade": "유물", "level": 4,
                "featureData": {"grades": [{"grade": 1, "stages": [
                    {"stage": 9, "featureType": 339, "values": [1000, 2125]}
                ]}]}
            },
            {
                "name": "정밀 단도", "grade": "유물", "level": 4,
                "featureData": {"grades": [{"grade": 1, "stages": [
                    {"stage": 9, "featureType": 334, "values": [2325, 600]}
                ]}]}
            }
        ]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!((profiles.stat.sum(StatField::AttackSpeed) + 0.10).abs() < 1e-9);
        assert!((profiles.stat.sum(StatField::CritRate) - 23.25).abs() < 1e-9);
        assert!((profiles.stat.sum(StatField::CritDmg) + 6.0).abs() < 1e-9);
        assert!((profiles.skills[0].hits[0].damage_increase
            - (1.1925 * 1.2125 - 1.0)).abs() < 1e-9);
    }

    #[test]
    fn ability_stone_level_selects_a_separate_raw_engraving_block() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "원한", "grade": "유물", "level": 4, "abilityLevel": 3,
            "featureData": {"grades": [{"grade": 4, "stages": [
                {"stage": 6, "featureType": 10, "values": [2325, 2000]},
                {"stage": 9, "featureType": 10, "values": [2625, 2000]}
            ]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!((profiles.stat.sum(StatField::TargetDamageIncrease) - 0.2625).abs() < 1e-9);
    }

    #[test]
    fn ability_stone_stage_sum_five_grants_raw_base_attack_power_bonus() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["stone"] = serde_json::json!({
            "baseStats": {"vitality": 23481},
            "bonusStats": {"vitality": 3525},
            "engravings": [
                {"name": "원한", "level": 9},
                {"name": "아드레날린", "level": 7}
            ]
        });
        request["character"]["engravings"] = serde_json::json!([
            {"name": "원한", "grade": "유물", "level": 4, "abilityLevel": 3},
            {"name": "아드레날린", "grade": "유물", "level": 4, "abilityLevel": 2}
        ]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!((profiles.stat.base_ap_mul - 1.015).abs() < 1e-9);
        assert_eq!(profiles.stat.base_vitality, 27006.0);
    }

    #[test]
    fn lightning_fury_explodes_after_five_cooldown_spaced_procs() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["skillData"][0]["castTimesMs"] = serde_json::json!([5000]);
        request["skillData"][0]["hits"] = serde_json::json!([
            {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "fixedDelayMs": 0},
            {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "fixedDelayMs": 1000},
            {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "fixedDelayMs": 2000},
            {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "fixedDelayMs": 3000},
            {"damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "fixedDelayMs": 4000}
        ]);
        request["character"]["engravings"] = serde_json::json!([{
            "name": "번개의 분노", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 113, "values": [10000, 502100], "cooldown": 1000,
                "skillBuff": {"id": 502100, "duration": 40000, "overlap": 5},
                "skillEffects": [
                    {"id": 100500008, "key": 12},
                    {"id": 100500009, "key": 2, "valueA": 1364, "valueB": 1667, "valueF": 252600}
                ]
            }]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let (_, trace) = engine::trace_one(&profiles, 1, 6000);
        let explosions: Vec<_> = trace
            .damage_events
            .iter()
            .filter(|event| event.hit_id == "lightning_fury_explosion")
            .collect();

        assert_eq!(explosions.len(), 1);
        assert_eq!(explosions[0].time, 4.0);
        assert_eq!(explosions[0].hit_name, "번개의 분노 폭발");
    }

    #[test]
    fn sight_focus_buffs_only_the_configured_skill_once_per_cooldown() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["sightFocusSkillName"] = serde_json::json!("운명의 부름");
        request["character"]["engravings"] = serde_json::json!([{
            "name": "시선 집중", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 335,
                "values": [521588, 28, 3175, 30, 521600], "cooldown": 30000,
                "skillBuffs": [
                    {"id": 521588, "duration": 6000},
                    {"id": 521600, "duration": 30000}
                ]
            }]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let (_, trace) = engine::trace_one(&profiles, 1, 31_000);
        let hits = &trace.damage_events;

        assert!(hits.len() >= 31);
        assert!((hits[0].result_damage / hits[1].result_damage - 1.3175).abs() < 1e-9);
        assert!((hits[2].result_damage / hits[1].result_damage - 1.0).abs() < 1e-9);
        assert!((hits[30].result_damage / hits[1].result_damage - 1.3175).abs() < 1e-9);
    }

    #[test]
    fn crushing_fist_uses_the_raw_counter_hit_and_three_second_buffs() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("리턴")).unwrap();
        request["skillData"][0]["hits"][0]["counterAttack"] = serde_json::json!(true);
        request["character"]["engravings"] = serde_json::json!([{
            "name": "분쇄의 주먹", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 103, "values": [521288, 521388],
                "skillBuffs": [
                    {"id": 521288, "duration": 3000,
                     "passiveOption": {"type": 2, "keyStat": 49, "value": 1650}},
                    {"id": 521388, "duration": 3000, "key": 88,
                     "values": [0, 0, 0, 0, 0, 0, 2, 1400, 1400, 0, 0]}
                ]
            }]}]}
        }]);

        let disabled = builder::build(&request.to_string()).unwrap();
        assert!(disabled.skills[0].hits[0].triggers.iter().all(|trigger| {
            !matches!(trigger.effect, TriggerEffect::Sequence(_))
        }));

        request["assumedCounterSuccess"] = serde_json::json!(true);
        let profiles = builder::build(&request.to_string()).unwrap();
        let trigger = profiles.skills[0].hits[0].triggers.iter().find_map(|trigger| {
            let TriggerEffect::Sequence(effects) = &trigger.effect else { return None };
            Some(effects)
        }).expect("counter hit should apply crushing fist buffs");
        let TriggerEffect::ApplyBuff(attack) = &trigger[0] else { panic!("missing attack buff") };
        let TriggerEffect::ApplyTargetBuff(target) = &trigger[1] else { panic!("missing target buff") };
        assert_eq!(attack.duration_ms, 3000);
        assert_eq!(target.duration_ms, 3000);
        assert_eq!(attack.effects[&StatField::AttackPowerMul], 0.165);
        assert_eq!(target.effects[&StatField::TargetDamageIncrease], 0.14);

        let (_, trace) = engine::trace_one(&profiles, 1, 2000);
        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage - 1.14).abs() < 1e-9);
    }

    #[test]
    fn ether_boy_uses_five_equal_raw_candidates_after_pickup_delay() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "구슬동자", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 22, "baseRatio": 20, "cooldown": 11500,
                "dropEthers": [
                    {"id": 70188, "audience": "self", "delayTime": 1000,
                     "effect": {"key": 18, "valueB": 1240}},
                    {"id": 70288, "audience": "self", "delayTime": 1000,
                     "skillBuff": {"duration": 10000,
                       "passiveOption": {"type": 2, "keyStat": 80, "value": 1240}}},
                    {"id": 70388, "audience": "self", "delayTime": 1000},
                    {"id": 70488, "audience": "self", "delayTime": 1000},
                    {"id": 70588, "audience": "self", "delayTime": 1000},
                    {"id": 73488, "audience": "party", "delayTime": 1000}
                ]
            }]}]}
        }]);
        assert!(builder::build(&request.to_string()).unwrap().global_triggers.is_empty());

        request["etherPickupDelayMs"] = serde_json::json!(500);
        let profiles = builder::build(&request.to_string()).unwrap();
        let trigger = profiles.global_triggers.iter().find(|trigger| {
            matches!(trigger.filter, TriggerFilter::AnyHit)
                && trigger.cooldown_ms == Some(11_500)
        }).expect("ether boy should trigger on hit");
        let TriggerEffect::RandomChoice(choices) = &trigger.effect else {
            panic!("ether boy should choose one raw candidate")
        };
        assert_eq!(choices.len(), 5);
        assert!(choices.iter().all(|choice| matches!(
            choice,
            TriggerEffect::Schedule { delay_ms: 1500, .. }
        )));
        let TriggerEffect::Schedule { effect: mana, .. } = &choices[0] else { unreachable!() };
        assert!(matches!(mana.as_ref(), TriggerEffect::GainResourcePercent { resource, percent }
            if resource == "Mp" && (*percent - 0.124).abs() < 1e-9));
        let TriggerEffect::Schedule { effect: wind, .. } = &choices[1] else { unreachable!() };
        let TriggerEffect::ApplyBuff(wind) = wind.as_ref() else { unreachable!() };
        assert_eq!(wind.duration_ms, 10_000);
        assert_eq!(wind.effects[&StatField::MovementSpeed], 0.124);
    }

    #[test]
    fn ether_predator_uses_twenty_five_percent_three_stack_after_pickup_delay() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "에테르 포식자", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 4, "values": [2000, 72188, 72088, 250],
                "cooldown": 5500,
                "dropEthers": [
                    {"id": 72188, "delayTime": 1000,
                     "effect": {"key": 7, "valueB": 3},
                     "skillBuff": {"id": 522088, "duration": 90000, "overlap": 30,
                       "passiveOption": {"type": 2, "keyStat": 49, "value": 62}}},
                    {"id": 72088, "delayTime": 1000,
                     "effect": {"key": 7, "valueB": 0},
                     "skillBuff": {"id": 522088, "duration": 90000, "overlap": 30,
                       "passiveOption": {"type": 2, "keyStat": 49, "value": 62}}}
                ]
            }]}]}
        }]);
        assert!(builder::build(&request.to_string()).unwrap().global_triggers.is_empty());

        request["etherPickupDelayMs"] = serde_json::json!(500);
        let profiles = builder::build(&request.to_string()).unwrap();
        let trigger = profiles.global_triggers.iter().find(|trigger| {
            matches!(trigger.filter, TriggerFilter::AnyHit)
                && trigger.cooldown_ms == Some(5_500)
        }).expect("ether predator should trigger on hit");
        let TriggerEffect::RandomChoice(choices) = &trigger.effect else {
            panic!("ether predator should use four equal outcomes")
        };
        assert_eq!(choices.len(), 4);
        let stacks: Vec<_> = choices.iter().map(|choice| {
            let TriggerEffect::Schedule { delay_ms, effect } = choice else { unreachable!() };
            assert_eq!(*delay_ms, 1_500);
            let TriggerEffect::ApplyBuffStacks { spec, stacks } = effect.as_ref() else {
                unreachable!()
            };
            assert_eq!(spec.max_stacks, 30);
            assert_eq!(spec.duration_ms, 90_000);
            assert_eq!(spec.effects[&StatField::AttackPowerMul], 0.0062);
            *stacks
        }).collect();
        assert_eq!(stacks, vec![3, 1, 1, 1]);
    }

    #[test]
    fn necromancy_uses_raw_damage_after_the_configured_travel_time() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "강령술", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 110, "cooldown": 10000,
                "summonNpc": {"id": 900511, "coefficient": 100, "skills": [{
                    "id": 401701, "probability": 100, "actionEffects": [
                        {"timeMs": 463, "id": 40170100, "key": 1,
                         "valueA": 511, "valueB": 625, "valueF": 94650}
                    ]
                }]}
            }]}]}
        }]);
        assert!(builder::build(&request.to_string()).unwrap().global_triggers.is_empty());

        request["necromancyTravelDelayMs"] = serde_json::json!(700);
        let profiles = builder::build(&request.to_string()).unwrap();
        let (_, trace) = engine::trace_one(&profiles, 1, 12_000);
        let explosions: Vec<_> = trace.damage_events.iter()
            .filter(|event| event.hit_id == "necromancy_explosion")
            .collect();

        assert_eq!(explosions.len(), 2);
        assert_eq!(explosions[0].time, 1.163);
        assert_eq!(explosions[1].time, 11.163);
        assert_eq!(explosions[0].hit_name, "강령술 자폭병 폭발");
    }

    #[test]
    fn all_out_attack_applies_only_to_holding_skills() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("체크메이트")).unwrap();
        request["skillData"][0]["skillControlType"] = serde_json::json!("Holding");
        request["skillData"][0]["castTimesMs"] = serde_json::json!([1000]);
        request["character"]["engravings"] = serde_json::json!([{
            "name": "속전속결", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [
                {"stage": 9, "featureType": 340, "values": [1900, 2350]}
            ]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert_eq!(profiles.skills[0].cast_times_ms, vec![810]);
        assert!((profiles.skills[0].hits[0].damage_increase - 0.235).abs() < 1e-9);
    }

    #[test]
    fn super_charge_applies_to_raw_charge_skills() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("차지 테스트")).unwrap();
        request["skillData"][0]["skillControlType"] = serde_json::json!("Charge");
        request["skillData"][0]["castTimesMs"] = serde_json::json!([1000]);
        request["character"]["engravings"] = serde_json::json!([{
            "name": "슈퍼 차지", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [
                {"stage": 9, "featureType": 12, "values": [3800, 2350]}
            ]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert_eq!(profiles.skills[0].cast_times_ms, vec![620]);
        assert!((profiles.skills[0].hits[0].damage_increase - 0.235).abs() < 1e-9);
    }

    #[test]
    fn keen_blunt_weapon_keeps_crit_damage_and_hit_penalty() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "예리한 둔기", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [
                {"stage": 9, "featureType": 27, "values": [1000, 2000, 5700]}
            ]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!((profiles.stat.sum(StatField::CritDmg) - 57.0).abs() < 1e-9);
        assert!((profiles.stat.random_damage_reduction_chance - 0.10).abs() < 1e-9);
        assert!((profiles.stat.random_damage_reduction - 0.20).abs() < 1e-9);
    }

    #[test]
    fn hit_master_excludes_awakening_skills() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "타격의 대가", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [
                {"stage": 9, "featureType": 333, "values": [1925]}
            ]}]}
        }]);
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "각성 테스트", "level": 1, "tripods": []
        }));
        let mut awakening = request["skillData"][0].clone();
        awakening["name"] = serde_json::json!("각성 테스트");
        awakening["skillSlot"] = serde_json::json!("Awakening");
        request["skillData"].as_array_mut().unwrap().push(awakening);

        let profiles = builder::build(&request.to_string()).unwrap();
        let normal = profiles.skills.iter().find(|skill| skill.name == "운명의 부름").unwrap();
        let awakening = profiles.skills.iter().find(|skill| skill.name == "각성 테스트").unwrap();

        assert!((normal.hits[0].damage_increase - 0.1925).abs() < 1e-9);
        assert_eq!(awakening.hits[0].damage_increase, 0.0);
    }

    #[test]
    fn directional_master_uses_shared_and_directional_raw_damage() {
        for (name, feature_type, attack_type, combat_effect_id) in [
            ("기습의 대가", 116, "백 어택", 20522688),
            ("결투의 대가", 325, "헤드 어택", 20522588),
        ] {
            let mut request: serde_json::Value =
                serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
            request["character"]["engravings"] = serde_json::json!([{
                "name": name, "grade": "유물", "level": 4,
                "featureData": {"grades": [{"grade": 1, "stages": [{
                    "stage": 9, "featureType": feature_type, "values": [1425],
                    "combatEffect": {
                        "id": combat_effect_id, "actionType": 1, "actionActor": 2,
                        "args": [1000, 0, 0, 0, 0, 0]
                    }
                }]}]}
            }]);
            request["skillData"][0]["properties"]["attackType"] =
                serde_json::json!(attack_type);

            let profiles = builder::build(&request.to_string()).unwrap();

            assert!((profiles.skills[0].hits[0].damage_increase - 0.3195875).abs() < 1e-9);
        }
    }

    #[test]
    fn stabilized_status_uses_full_health_raw_buff_condition() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "안정된 상태", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 5, "values": [521988],
                "combatEffect": {
                    "id": 20521988, "actionType": 1, "actionActor": 2,
                    "args": [1925, 0, 0, 0, 0, 0]
                },
                "skillBuff": {"visibleFilterType": 1, "visibleFilterValue": 65}
            }]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!((profiles.skills[0].hits[0].damage_increase - 0.1925).abs() < 1e-9);
    }

    #[test]
    fn stabilized_status_is_inactive_under_explicit_low_hp_assumption() {
        let mut r:serde_json::Value=serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        r["assumedLowHp"]=serde_json::json!(true);
        r["character"]["engravings"]=serde_json::json!([{"name":"안정된 상태","grade":"유물","level":0,"featureData":{"grades":[{"grade":1,"stages":[{"stage":5,"featureType":5,"values":[521909],"skillBuff":{"visibleFilterType":1,"visibleFilterValue":65},"combatEffect":{"id":20521909,"actionType":1,"actionActor":2,"args":[1400]}}]}]}}]);
        let p=builder::build(&r.to_string()).unwrap();assert_eq!(p.skills[0].hits[0].damage_increase,0.,"HP<=50 cannot also meet HP>=65");
    }

    #[test]
    fn raid_captain_uses_move_speed_at_each_cast() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\ncard_actions:\n  - card: 유령"
        );
        request["character"]["engravings"] = serde_json::json!([{
            "name": "돌격대장", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [
                {"stage": 9, "featureType": 121, "values": [5300]}
            ]}]}
        }]);
        request["cardData"] = serde_json::json!([{
            "skillId": 19090, "name": "유령", "autoLearn": true,
            "runtimeEffects": [{
                "kind": "self_move_speed_buff", "buffId": 190900,
                "durationMs": 16000, "moveSpeedPercent": 20
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 3_000).1;

        assert!(trace.damage_events.len() >= 2);
        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage
            - 1.106)
            .abs()
            < 1e-9);
    }

    #[test]
    fn adrenaline_stacks_on_cast_and_grants_crit_after_six_stacks() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "아드레날린", "grade": "유물", "level": 4,
            "icon": "https://example.com/adrenaline.png",
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 336, "values": [27, 521788],
                "skillBuffs": [{
                    "id": 521788, "duration": 6000, "overlap": 6,
                    "passiveOption": {"type": 2, "keyStat": 49, "value": 185}
                }, {
                    "id": 521888, "duration": -1,
                    "passiveOption": {"type": 2, "keyStat": 74, "value": 1250}
                }]
            }]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 7_000).1;
        let seventh = &trace.damage_events[6];
        let attack_power_multiplier = seventh.formula.factors.iter()
            .find(|factor| factor.name == "attackPowerMultiplier")
            .unwrap().value;

        assert!((attack_power_multiplier - 1.111).abs() < 1e-9);
        assert!((trace.damage_events[4].formula.crit_rate - 0.0).abs() < 1e-9);
        assert!((trace.damage_events[5].formula.crit_rate - 0.125).abs() < 1e-9);
        assert!((seventh.formula.crit_rate - 0.125).abs() < 1e-9);
        let crit_factor = seventh.formula.factors.iter()
            .find(|factor| factor.name == "critRate")
            .expect("crit rate factor should be traced");
        assert!(crit_factor.sources.iter().any(|source|
            source.source.ends_with(":crit") && (source.value - 0.125).abs() < 1e-9
        ));
        let crit_buff = trace.casts.iter()
            .flat_map(|cast| &cast.active_buff_details)
            .find(|buff| buff.id.ends_with(":crit"))
            .expect("adrenaline crit buff should be traced");
        assert_eq!(crit_buff.name, "치명타 적중률 증가");
        assert_eq!(crit_buff.icon, "https://example.com/adrenaline.png");
        assert_eq!(crit_buff.source, "각인 · 아드레날린");
    }

    #[test]
    fn arcana_card_use_adds_an_adrenaline_stack() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\ncard_actions:\n  - card: 심판"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19098, "name": "심판", "autoLearn": true
        }]);
        request["enableAwakeningPotion"] = serde_json::json!(true);
        request["character"]["engravings"] = serde_json::json!([{
            "name": "아드레날린", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 336, "values": [27, 521788],
                "skillBuffs": [{
                    "id": 521788, "duration": 6000, "overlap": 6,
                    "passiveOption": {"type": 2, "keyStat": 49, "value": 185}
                }, {
                    "id": 521888, "duration": -1,
                    "passiveOption": {"type": 2, "keyStat": 74, "value": 1250}
                }]
            }]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1).1;
        let attack_power_multiplier = trace.damage_events[0].formula.factors.iter()
            .find(|factor| factor.name == "attackPowerMultiplier")
            .unwrap().value;

        assert_eq!(trace.card_uses.len(), 1);
        assert!((attack_power_multiplier - 1.037).abs() < 1e-9);
    }

    #[test]
    fn mana_efficiency_increase_applies_only_to_mana_skills() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "마나 효율 증가", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 279, "values": [10000002, 1850]
            }]}]}
        }]);
        request["skillData"][0]["resourceCost"] =
            serde_json::json!({"name": "Mp", "cost": [10.0]});
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "무자원 스킬", "level": 1, "rune": null, "tripods": []
        }));
        let mut no_resource = request["skillData"][0].clone();
        no_resource["name"] = serde_json::json!("무자원 스킬");
        no_resource["resourceCost"] = serde_json::Value::Null;
        request["skillData"].as_array_mut().unwrap().push(no_resource);

        let profiles = builder::build(&request.to_string()).unwrap();
        let mana = profiles.skills.iter().find(|skill| skill.name == "운명의 부름").unwrap();
        let no_resource = profiles.skills.iter().find(|skill| skill.name == "무자원 스킬").unwrap();

        assert!((mana.hits[0].damage_increase - 0.185).abs() < 1e-9);
        assert_eq!(no_resource.hits[0].damage_increase, 0.0);
    }

    #[test]
    fn direct_max_mana_engraving_option_deserializes_without_a_feature_type() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "최대 마나 증가", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "optionType": 2, "optionKeyStat": 32,
                "optionKeyIndex": 0, "optionValue": 3500
            }]}]}
        }]);

        builder::build(&request.to_string()).expect("direct engraving option should deserialize");
    }

    #[test]
    fn awakening_engraving_changes_only_regular_awakening_limits() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("프리즈매틱 미러")).unwrap();
        request["character"]["engravings"] = serde_json::json!([{
            "name": "각성", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 122, "values": [5600, 4]
            }]}]}
        }]);
        request["skillData"][0]["skillSlot"] = serde_json::json!("Awakening");
        request["skillData"][0]["cooldown"] = serde_json::json!(1.0);
        request["skillData"][0]["maxUses"] = serde_json::json!(5);
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "초각성기", "level": 1, "rune": null, "tripods": []
        }));
        let mut super_awakening = request["skillData"][0].clone();
        super_awakening["name"] = serde_json::json!("초각성기");
        super_awakening["skillSlot"] = serde_json::json!("SuperAwakening");
        request["skillData"].as_array_mut().unwrap().push(super_awakening);

        let profiles = builder::build(&request.to_string()).unwrap();
        let awakening = profiles.skills.iter().find(|skill| skill.name == "프리즈매틱 미러").unwrap();
        let super_awakening = profiles.skills.iter().find(|skill| skill.name == "초각성기").unwrap();

        assert_eq!((awakening.cooldown_ms, awakening.max_uses), (440, 9));
        assert_eq!((super_awakening.cooldown_ms, super_awakening.max_uses), (1000, 5));
    }

    #[test]
    fn mana_flow_reduces_cooldown_after_ten_skill_casts() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([100]);
        request["character"]["engravings"] = serde_json::json!([{
            "name": "마나의 흐름", "grade": "유물", "level": 4,
            "featureData": {"grades": [{"grade": 1, "stages": [{
                "stage": 9, "featureType": 118, "values": [27, 522788],
                "skillBuffs": [{
                    "id": 522788, "duration": 10000, "overlap": 10,
                    "passiveOption": {"type": 2, "keyStat": 39, "value": 320}
                }, {
                    "id": 522888, "duration": -1,
                    "passiveOption": {"type": 35, "keyIndex": 36, "value": 625}
                }]
            }]}]}
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1_200).1;

        assert_eq!(trace.casts[10].time, 1.0);
        assert_eq!(trace.casts[11].time, 1.093);
    }

    #[test]
    fn ark_passive_builds_emperor_and_queen_card_pool() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "classNodes": [
                {"name": "황제의 칙령", "level": 1},
                {"name": "황제의 하사품", "level": 2},
                {"name": "황후의 기사", "level": 1}
            ]
        });
        request["cardData"] = serde_json::json!([
            {"skillId": 19099, "name": "균형", "autoLearn": true},
            {"skillId": 19098, "name": "심판", "autoLearn": true},
            {"skillId": 19282, "name": "황제", "autoLearn": false},
            {"skillId": 19286, "name": "재상", "autoLearn": false},
            {"skillId": 19287, "name": "제후", "autoLearn": false},
            {"skillId": 19288, "name": "황후의 기사", "autoLearn": false}
        ]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert_eq!(
            profiles.arcana_card_pool.iter().map(|card| card.skill_id).collect::<Vec<_>>(),
            vec![19282, 19286, 19287, 19288]
        );
    }

    #[test]
    fn royal_card_fills_both_card_slots() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("셀레스티얼 레인")).unwrap();
        request["cardData"] = serde_json::json!([{
            "skillId": 19096,
            "name": "로열",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "fill_card_slots",
                "effectId": 190960,
                "maxCardSlots": 2
            }]
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!(matches!(
            profiles.arcana_card_effects.get(&19096),
            Some(TriggerEffect::Sequence(effects))
                if effects.len() == 2 && effects.iter().all(|effect| matches!(effect, TriggerEffect::DrawCard))
        ));
    }

    #[test]
    fn raw_basic_attack_combo_splits_third_stage_and_keeps_stance_phase() {
        use crate::profile;
        let mut request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-basic-attack-request.json"
        )).unwrap();
        let snake = request["cardData"].as_array().unwrap().iter()
            .find(|card| card["skillId"] == 19097).unwrap().clone();
        request["cardData"] = serde_json::json!([snake]);
        let mut profiles = builder::build(&request.to_string()).unwrap();
        profiles.stat = profile::StatProfile::default();
        profiles.initial_card_draws = 0;
        assert!(profiles.skills.iter().all(|skill|
            !skill.tags.contains(&SkillTag::CategoryNormal)
            && !skill.tags.contains(&SkillTag::NonDirectionalNonAwakening)));
        let normal = engine::trace_one(&profiles, 1, 2300).1;
        assert_eq!(normal.casts.len(), 3);
        assert_eq!(normal.damage_events.len(), 5);
        assert_eq!(normal.damage_events.iter().map(|hit| (hit.time * 1000.0).round() as u64)
            .collect::<Vec<_>>(), vec![153, 767, 1649, 1949, 2249]);
        assert!((normal.damage_events[2..].iter().map(|hit| hit.formula.skill_modifier)
            .sum::<f64>() - 1.281).abs() < 1e-9);
        assert!((normal.damage_events[2..].iter().map(|hit| hit.formula.base_damage)
            .sum::<f64>() - 193.5).abs() < 1e-9);
        assert!(normal.casts.iter().all(|cast| cast.target_debuff_details_after_hit.is_empty()));

        profiles.initial_card_draws = 1;
        let variant = engine::trace_one(&profiles, 1, 2300).1;
        assert_eq!(variant.card_uses.len(), 1);
        assert_eq!(variant.damage_events.len(), 5);
        assert!(variant.casts.iter().all(|cast| cast.skill_name == "삼두사 기본 공격"));
        assert!((variant.damage_events[2..].iter().map(|hit| hit.formula.skill_modifier)
            .sum::<f64>() - 2.588).abs() < 1e-9);
        assert!((variant.damage_events[2..].iter().map(|hit| hit.formula.base_damage)
            .sum::<f64>() - 388.0).abs() < 1e-9);
        for (duration, stacks) in [(1700, 3), (2000, 4), (2300, 4)] {
            let trace = engine::trace_one(&profiles, 1, duration).1;
            assert_eq!(trace.casts[2].target_debuff_details_after_hit[0].stacks, stacks);
        }

        // 카드를 1단 적중으로 획득하면 2단부터 삼두사형으로 이어진다.
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        profiles = builder::build(&request.to_string()).unwrap();
        profiles.stat = profile::StatProfile::default();
        profiles.initial_card_draws = 0;
        let activation = engine::trace_one(&profiles, 1, 2300).1;
        assert_eq!(activation.damage_events[0].hit_index, 0);
        assert_eq!(activation.damage_events[1].skill_name, "삼두사 기본 공격");
        assert_eq!(activation.damage_events[1].hit_index, 1);

        // 짧은 테스트 Buff가 2단 뒤 종료돼도 일반형 3단을 실행한다.
        request["cardData"][0]["runtimeEffects"][0]["durationMs"] = serde_json::json!(950);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(0);
        profiles = builder::build(&request.to_string()).unwrap();
        profiles.stat = profile::StatProfile::default();
        profiles.initial_card_draws = 1;
        let expiry = engine::trace_one(&profiles, 1, 2300).1;
        assert_eq!(expiry.casts[2].skill_name, "기본 공격");
        assert_eq!(expiry.damage_events[2].hit_index, 2);

        // 공속은 생성까지에만 적용하며 내부 300ms 간격은 유지한다.
        profiles.stat.attack_speed.insert("test".into(), 0.4);
        let faster = engine::trace_one(&profiles, 1, 1900).1;
        let third = faster.damage_events.iter().filter(|hit| hit.cast_id == Some(3)).collect::<Vec<_>>();
        assert_eq!(third.len(), 3);
        assert!((third[1].time - third[0].time - 0.3).abs() < 1e-9);
        assert!((third[2].time - third[1].time - 0.3).abs() < 1e-9);
        assert!(third[0].time < 1.649);
    }

    #[test]
    fn basic_attacks_do_not_trigger_skill_cast_buffs() {
        use crate::profile;
        let mut request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-basic-attack-request.json"
        )).unwrap();
        request["aplConfig"] = serde_json::json!("skills:\n  - 기본 공격");
        let mut profiles = builder::build(&request.to_string()).unwrap();
        profiles.initial_card_draws = 0;
        profiles.global_triggers.push(profile::GlobalTrigger {
            filter: profile::TriggerFilter::SkillCast,
            condition: profile::TriggerCondition::Always,
            effect: profile::TriggerEffect::ApplyBuff(profile::BuffSpec {
                id: "skill_cast_only".into(), effects: hashbrown::HashMap::new(),
                max_stacks: 6, stack_type: profile::StackType::Refresh, duration_ms: 6000,
            }), cooldown_ms: None,
        });
        let trace = engine::trace_one(&profiles, 1, 7000).1;
        assert!(trace.casts.len() > 6);
        assert!(trace.casts.iter().all(|cast| !cast.active_buffs.contains(&"skill_cast_only".into())));
    }

    #[test]
    fn three_headed_snake_switches_explicit_basic_attack_while_buff_is_active() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("기본 공격")).unwrap();
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "삼두사 기본 공격", "level": 1, "rune": null, "tripods": []
        }));
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19000);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        let mut variant = request["skillData"][0].clone();
        variant["name"] = serde_json::json!("삼두사 기본 공격");
        variant["gameSkillId"] = serde_json::json!(19270);
        variant["hits"][0]["damageRatio"] = serde_json::json!([2.0]);
        variant["hits"][0]["drawCardCount"] = serde_json::json!(0);
        request["skillData"].as_array_mut().unwrap().push(variant);
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 기본 공격\ncard_actions:\n  - card: 삼두사"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19097, "name": "삼두사", "autoLearn": true, "drawWeight": 1,
            "runtimeEffects": [{"kind": "basic_attack_card_buff", "buffId": 190970, "durationMs": 16000}]
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1500).1;

        assert_eq!(trace.card_uses.len(), 1);
        assert_eq!(trace.casts.iter().map(|cast| cast.skill_name.as_str()).collect::<Vec<_>>(),
            vec!["기본 공격", "삼두사 기본 공격"]);
        assert!(trace.casts[1].active_buffs.contains(&"190970".to_string()));
        assert_eq!(trace.damage_events[1].skill_name, "삼두사 기본 공격");

        request["character"]["skills"].as_array_mut().unwrap().pop();
        request["skillData"].as_array_mut().unwrap().pop();
        assert!(builder::build(&request.to_string()).unwrap_err().contains("19270 데이터 없음"));
    }

    #[test]
    fn balance_card_adds_one_stack_to_stacked_skill_hits() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("셀레스티얼 레인")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 균형"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19099,
            "name": "균형",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "stacked_skill_extra_target_stack_buff",
                "buffId": 190990,
                "durationMs": 30000,
                "targetBuffKey": "arcana_ruin_stack",
                "extraStacks": 1
            }]
        }]);
        request["skillData"][0]["identityCategory"] = serde_json::json!(29);
        request["skillData"][0]["hits"][0]["targetBuffStackGain"] = serde_json::json!({
            "buffId": "arcana_ruin_stack",
            "stacks": 1,
            "maxStacks": 4,
            "durationMs": 10000
        });
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 2000).1;

        assert_eq!(trace.casts[1].target_debuff_details_after_hit[0].stacks, 3);
    }

    #[test]
    fn judgment_card_forces_four_stack_ruin_damage_without_target_stacks() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_celestial_with_runtime_damage_input_request(),
        ).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 심판"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19098,
            "name": "심판",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "force_ruin_stack_damage_buff",
                "buffId": 190980,
                "durationMs": 4000,
                "targetBuffKey": "arcana_ruin_stack",
                "maxStacks": 4
            }]
        }]);
        request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!([
            {"targetBuffId": "arcana_ruin_stack", "stack": 1, "damageRatio": [0.0], "fixedDamage": [100.0]},
            {"targetBuffId": "arcana_ruin_stack", "stack": 2, "damageRatio": [0.0], "fixedDamage": [200.0]},
            {"targetBuffId": "arcana_ruin_stack", "stack": 3, "damageRatio": [0.0], "fixedDamage": [300.0]},
            {"targetBuffId": "arcana_ruin_stack", "stack": 4, "name": "루인 피해 (4스택)", "damageRatio": [0.0], "fixedDamage": [400.0]}
        ]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1000).1;
        let ruin = trace.damage_events.iter().find(|event| {
            event.time == 1.0 && event.damage_source == "target_buff_stacks:arcana_ruin_stack:4"
        }).unwrap();

        assert_eq!(ruin.hit_name, "루인 피해 (4스택)");
        assert_eq!(ruin.result_damage, 400.0);
    }

    #[test]
    fn prince_card_increases_normal_skill_damage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\ncard_actions:\n  - card: 제후"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19287,
            "name": "제후",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "normal_skill_damage_buff",
                "buffId": 192834,
                "durationMs": 4000,
                "valuePercent": 50
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert_eq!(trace.card_uses[0].card_name, "제후");
        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage
            - 1.5)
            .abs()
            < 1e-9);
    }

    #[test]
    fn chancellor_card_increases_normal_skill_crit_rate() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\ncard_actions:\n  - card: 재상"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19286,
            "name": "재상",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "normal_skill_crit_rate_buff",
                "buffId": 192833,
                "durationMs": 12000,
                "critRatePercent": 100
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert!(!trace.damage_events[0].is_crit);
        assert!(trace.damage_events[1].is_crit);
        assert_eq!(trace.damage_events[1].result_damage, trace.damage_events[0].result_damage * 2.0);
    }

    #[test]
    fn wheel_card_resets_the_next_skill_cooldown_once() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        let mut target = request["skillData"][0].clone();
        request["enableAwakeningPotion"] = serde_json::json!(true);
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([100]);
        target["name"] = serde_json::json!("리턴");
        target["cooldown"] = serde_json::json!(10.0);
        target["castTimesMs"] = serde_json::json!([100]);
        request["skillData"]
            .as_array_mut()
            .unwrap()
            .push(target);
        request["character"]["skills"] = serde_json::json!([
            {"name": "운명의 부름", "level": 1, "rune": null, "tripods": []},
            {"name": "리턴", "level": 1, "rune": null, "tripods": []}
        ]);
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\n  - 리턴\ncard_actions:\n  - card: 운명의 수레바퀴\n    conditions:\n      - type: next_skill\n        skill: 리턴"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19095,
            "name": "운명의 수레바퀴",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "next_skill_cooldown_reset_buff",
                "buffId": 190950,
                "durationType": "until_skill_use"
            }]
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 250).1;
        let casts: Vec<_> = trace
            .casts
            .iter()
            .map(|cast| (cast.skill_name.as_str(), cast.time))
            .collect();

        assert_eq!(casts, vec![("운명의 부름", 0.0), ("리턴", 0.1), ("리턴", 0.2)]);
        assert_eq!(trace.card_uses.len(), 1);
        assert_eq!(trace.card_uses[0].time, 0.0);
    }

    #[test]
    fn direct_cards_receive_general_and_own_direction_modifiers() {
        for (id,name) in [(19282,"황제"),(19288,"황후의 기사")] {
            let mut r:serde_json::Value=serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
            r["aplConfig"]=serde_json::json!(format!("skills:\n - 운명의 부름\ncard_actions:\n - card: {name}"));
            r["cardData"]=serde_json::json!([{"skillId":id,"name":name,"autoLearn":true,"runtimeEffects":[{"kind":"direct_damage","hitId":"scope_card","fixedDamage":1000}]}]);
            r["skillData"][0]["hits"][0]["drawCardCount"]=serde_json::json!(1);r["skillData"][0]["hits"][0]["drawCardChance"]=serde_json::json!(1.);
            for (tag,expected) in [("All",1.2),("NonDirectionalNonAwakening",1.14),("CategoryNormal",1.)] {
                r["character"]["arkPassive"]=serde_json::json!({"commonNodes":[{"name":"card scope probe","level":1,"effectsByLevel":[[{"kind":"stat","field":"damage_increase","tag":tag,"value":20}]]}],"classNodes":[]});
                r["character"]["engravings"]=serde_json::json!([]);
                if tag=="NonDirectionalNonAwakening" {r["character"]["arkPassive"]["commonNodes"]=serde_json::json!([]);r["character"]["engravings"]=serde_json::json!([{"name":"타격의 대가","grade":"유물","level":0,"featureData":{"grades":[{"grade":1,"stages":[{"stage":5,"featureType":333,"values":[1400]}]}]}}]);}
                let p=builder::build(&r.to_string()).unwrap();let t=engine::trace_one(&p,1,1000).1;
                let h=t.damage_events.iter().find(|h|h.damage_source==format!("card:{id}")).unwrap();assert!((h.result_damage-1000.*expected).abs()<1e-9,"{name}/{tag}:{}",h.result_damage);
            }
        }
    }
    #[test]
    fn direct_card_does_not_inherit_first_skill_source_and_mana_evolution() {
        let mut r:serde_json::Value=serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        r["aplConfig"]=serde_json::json!("skills:\n - 운명의 부름\ncard_actions:\n - card: 황제");
        r["cardData"]=serde_json::json!([{"skillId":19282,"name":"황제","autoLearn":true,"runtimeEffects":[{"kind":"direct_damage","hitId":"scope_card","fixedDamage":1000}]}]);
        r["skillData"][0]["hits"][0]["drawCardCount"]=serde_json::json!(1);r["skillData"][0]["hits"][0]["drawCardChance"]=serde_json::json!(1.);
        let mut p=builder::build(&r.to_string()).unwrap();p.skills[0].source_damage_multiplier=1.7;p.skills[0].evolution_damage_bonuses=vec![("owner mana evolution".into(),0.4)];
        let t=engine::trace_one(&p,1,1000).1;let h=t.damage_events.iter().find(|h|h.damage_source=="card:19282").unwrap();assert!((h.result_damage-1000.).abs()<1e-9,"owner scope leaked:{}",h.result_damage);
    }

    #[test]
    fn emperor_card_deals_raw_direct_damage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\ncard_actions:\n  - card: 황제"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19282,
            "name": "황제",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "direct_damage",
                "effectId": 192824,
                "hitId": "emperor_card_damage",
                "name": "황제 카드 피해",
                "damageRatio": 72.395,
                "fixedDamage": 7791
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 1000).1;
        let damage = trace
            .damage_events
            .iter()
            .find(|event| event.damage_source == "card:19282")
            .unwrap();

        assert_eq!(damage.hit_id, "emperor_card_damage");
        assert_eq!(damage.hit_name, "황제 카드 피해");
        assert_eq!(damage.result_damage, 7791.0);

        for gem in [
            serde_json::json!({"type":"겁화","level":10,"skillId":19282,"skillName":"황제","skillEffect":"피해 증가"}),
            serde_json::json!({"type":"겁화","level":10,"skillName":"황제","skillEffect":"피해 증가"}),
        ] {
            request["character"]["gems"] = serde_json::json!([gem]);
            let gem_profiles = builder::build(&request.to_string()).unwrap();
            let gem_trace = engine::trace_one(&gem_profiles, 1, 1000).1;
            let gem_damage = gem_trace.damage_events.iter()
                .find(|event| event.damage_source == "card:19282").unwrap();
            assert!((gem_damage.result_damage - 7791.0 * 1.44).abs() < 1e-6);
        }
    }

    #[test]
    fn another_emperor_proc_deals_damage_under_emperor_without_using_held_card() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\ncard_actions:\n  - card: 로열"
        );
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [], "classNodes": [
                {"name":"황제의 칙령", "level":3, "values":[80]},
                {"name":"또 다른 황제", "level":3, "values":[0,100,40]}
            ]
        });
        request["cardData"] = serde_json::json!([
            {"skillId":19282,"name":"황제","autoLearn":false,"runtimeEffects":[{
                "kind":"direct_damage","hitId":"emperor_card_damage",
                "name":"황제 카드 피해","fixedDamage":1000
            }]},
            {"skillId":19280,"name":"로열","autoLearn":true,"runtimeEffects":[]}
        ]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        let mut profiles = builder::build(&request.to_string()).unwrap();
        profiles.arcana_card_pool.retain(|card| card.skill_id == 19280);
        let (result, trace) = engine::trace_one(&profiles, 57906, 500);
        assert_eq!(trace.card_uses.len(), 1);
        assert_eq!(trace.card_uses[0].card_id, 19280);
        let hit = trace.damage_events.iter().find(|hit| hit.hit_id == "emperor_card_damage")
            .expect("다른 카드의 확률 효과도 실제 황제 피해를 발생시켜야 한다");
        assert_eq!(hit.skill_id, 19282);
        assert_eq!(hit.skill_name, "황제");
        assert_eq!(hit.damage_source, "card:19282");
        assert!((hit.result_damage - 2200.0).abs() < 1e-9);
        assert_eq!(result.skill_stats[&19282].hit_count, 1);
        assert_eq!(engine::simulate(&profiles, 1, 500, 57906, None).total_damage, result.total_damage);

        request["character"]["arkPassive"]["classNodes"][1]["values"][1] = serde_json::json!(0);
        let mut baseline = builder::build(&request.to_string()).unwrap();
        baseline.arcana_card_pool.retain(|card| card.skill_id == 19280);
        let baseline = engine::trace_one(&baseline, 57906, 500).0;
        assert!((result.total_damage - baseline.total_damage - 2200.0).abs() < 1e-9);
    }

    #[test]
    fn queens_knight_card_deals_damage_then_draws_one_card() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["cardData"] = serde_json::json!([{
            "skillId": 19288,
            "name": "황후의 기사",
            "autoLearn": false,
            "runtimeEffects": [{
                "kind": "direct_damage",
                "effectId": 192840,
                "hitId": "queens_knight_card_damage",
                "name": "황후의 기사 카드 피해",
                "damageRatio": 120.65,
                "fixedDamage": 12984.5,
                "drawCardCount": 1
            }]
        }]);

        let profiles = builder::build(&request.to_string()).unwrap();

        assert!(matches!(
            profiles.arcana_card_effects.get(&19288),
            Some(TriggerEffect::Sequence(effects))
                if matches!(effects.as_slice(), [
                    TriggerEffect::DealRuntimeDamage(hit),
                    TriggerEffect::DrawCard,
                ] if hit.hit_id == "queens_knight_card_damage"
                    && hit.name == "황후의 기사 카드 피해"
                    && hit.skill_modifier == 120.65
                    && hit.base_damage == 12984.5)
        ));
    }

    fn arcana_checkmate_request(card_increase: bool) -> String {
        let tripods = if card_increase {
            serde_json::json!([{"name": "카드 증가", "values": []}])
        } else {
            serde_json::json!([])
        };
        let mut hits = Vec::new();
        for effect_id in [190401, 190411, 190413, 190415] {
            for _ in 0..3 {
                let max_stacks = if card_increase && effect_id == 190415 { 4 } else { 3 };
                hits.push(serde_json::json!({
                    "effectId": effect_id,
                    "damageRatio": [1.0],
                    "fixedDamage": [10.0],
                    "phase": 0,
                    "critChanceBonus": 0.4,
                    "damageIncrease": 0.8,
                    "targetBuffStackGain": {
                        "buffId": "arcana_ruin_stack",
                        "stacks": 1,
                        "maxStacks": max_stacks,
                        "durationMs": 10000
                    },
                    "identityGain": null
                }));
            }
        }
        hits.push(serde_json::json!({
            "effectId": 190409,
            "damageRatio": [1.0],
            "fixedDamage": [10.0],
            "phase": 0,
            "identityGain": null
        }));

        serde_json::json!({
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [{
                    "name": "체크메이트",
                    "level": 1,
                    "rune": null,
                    "tripods": tripods
                }],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "",
            "skillData": [{
                "name": "체크메이트",
                "identityCategory": 29,
                "skillControlType": "Holding",
                "skillSlot": "Normal",
                "cooldown": 24.0,
                "castTimesMs": [6000],
                "hits": hits,
                "resourceCost": null,
                "identityGain": null,
                "properties": {"attackType": "", "element": ""}
            }]
        }).to_string()
    }

    fn arcana_celestial_with_runtime_damage_input_request() -> String {
        r#"{
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "셀레스티얼 레인", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "",
            "skillData": [
                {
                    "name": "셀레스티얼 레인",
                    "identityCategory": 30,
                    "skillControlType": "Normal",
                    "skillSlot": "Normal",
                    "cooldown": 1.0,
                    "castTimesMs": [1000],
                    "hits": [
                        {"effectId": 191401, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null}
                    ],
                    "ruinTriggerEffectIds": [191401],
                    "runtimeDamageByTargetBuffStacks": [
                        {
                            "targetBuffId": "arcana_ruin_stack",
                            "stack": 1,
                            "damageRatio": [0.01],
                            "fixedDamage": [111.0]
                        },
                        {
                            "targetBuffId": "arcana_ruin_stack",
                            "stack": 2,
                            "damageRatio": [0.02],
                            "fixedDamage": [222.0]
                        }
                    ],
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        }"#.to_string()
    }

    #[test]
    fn arcana_empress_greed_reaches_ruin_skill_damage() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            r#"{
                        "commonNodes": [],
                        "classNodes": [
                            {"name": "황후의 탐욕", "level": 5, "values": [4.5, 20.0, 50.0]}
                        ]
                    }"#,
            "null",
        )).unwrap();
        request["skillData"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 10.0});
        request["skillData"][0]["hits"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 5.0});
        let mut normal = request["skillData"][0].clone();
        normal["name"] = serde_json::json!("운명의 부름");
        normal["gameSkillId"] = serde_json::json!(19180);
        normal["identityCategory"] = serde_json::json!(28);
        normal["properties"]["skillGroupIds"] = serde_json::json!([2190401]);
        request["skillData"].as_array_mut().unwrap().push(normal);
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "운명의 부름", "level": 1, "rune": null, "tripods": []
        }));

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let celestial = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "셀레스티얼 레인")
            .expect("Celestial Rain profile should exist");

        assert!((celestial.hits[0].damage_increase - 0.045).abs() < 1e-9);
        assert!((celestial.resource_gains["CardGauge"] - 12.0).abs() < 1e-9);
        assert!(celestial.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::GainResource { resource, amount }
                if resource == "CardGauge" && (*amount - 6.0).abs() < 1e-9
        )));
        let call = profiles.skills.iter().find(|skill| skill.name == "운명의 부름").unwrap();
        assert!((call.resource_gains["CardGauge"] - 5.0).abs() < 1e-9);
        assert!(call.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::GainResource { resource, amount }
                if resource == "CardGauge" && (*amount - 2.5).abs() < 1e-9
        )));
    }

    #[test]
    fn arcana_ark_grid_ruin_core_reaches_ruin_skill_damage() {
        let json = base_arcana_request(
            "[]",
            "null",
            r#"{
                        "gems": [],
                        "commonCores": [],
                        "classCores": [
                            {
                                "name": "루인 서브셋",
                                "points": 18,
                                "options": [
                                    {
                                        "pointRequirement": 10,
                                        "description": "루인 스킬의 피해량이 증가한다.",
                                        "rawOptionId": 3191000,
                                        "runtimeEffects": [
                                            {
                                                "kind": "static_skill_group_damage",
                                                "skillGroupId": 2190904,
                                                "valuePercent": 2.8
                                            }
                                        ]
                                    }
                                ]
                            }
                        ]
                    }"#,
        );

        let profiles = builder::build(&json).expect("build should succeed");
        let celestial = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "셀레스티얼 레인")
            .expect("Celestial Rain profile should exist");

        assert!((celestial.hits[0].damage_increase - 0.028).abs() < 1e-9);
    }

    #[test]
    fn selected_raw_ark_grid_static_options_change_damage_trace() {
        let dataset: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        )).unwrap();

        for (name, group_id, expected_multiplier) in [
            ("인피니티 덱", 2190402, 1.016),
            ("황제의 심장", 2190905, 1.02),
        ] {
            let core = dataset["cores"].as_array().unwrap().iter()
                .find(|core| core["name"] == name && core["grade"] == "relic")
                .unwrap();
            let mut request: serde_json::Value = serde_json::from_str(
                &base_arcana_request("[]", "null", "null")
            ).unwrap();
            request["skillData"][0]["properties"]["skillGroupIds"] = serde_json::json!([group_id]);
            let baseline = builder::build(&request.to_string()).unwrap();
            request["character"]["arkGrids"] = serde_json::json!({
                "gems": [], "commonCores": [], "classCores": [{
                    "name": name, "points": 10, "options": core["options"]
                }]
            });
            let selected = builder::build(&request.to_string()).unwrap();
            let base_damage = engine::trace_one(&baseline, 1, 1000).1.damage_events[0].result_damage;
            let selected_damage = engine::trace_one(&selected, 1, 1000).1.damage_events[0].result_damage;
            assert!((selected_damage / base_damage - expected_multiplier).abs() < 1e-9, "{name}");
        }
    }

    #[test]
    fn arcana_ark_grid_card_options_modify_the_exact_cards() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        let grid: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        )).unwrap();
        let cores = grid["cores"].as_array().unwrap();
        let selected_core = |name| cores.iter()
            .find(|core| core["name"] == name && core["grade"] == "relic").unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [
                {"name": "페이탈 핸드", "points": 17, "options": selected_core("페이탈 핸드")["options"]},
                {"name": "황제의 심장", "points": 17, "options": selected_core("황제의 심장")["options"]}
            ]
        });
        let cards: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/cards.json"
        )).unwrap();
        request["cardData"] = serde_json::json!(cards["cards"].as_array().unwrap().iter()
            .filter(|card| [19091, 19281, 19093, 19282].contains(&card["skillId"].as_u64().unwrap()))
            .collect::<Vec<_>>());

        let mut baseline_request = request.clone();
        baseline_request["character"]["arkGrids"] = serde_json::Value::Null;
        let baseline = builder::build(&baseline_request.to_string()).expect("baseline should build");
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(matches!(&baseline.arcana_card_effects[&19282],
            TriggerEffect::Sequence(effects)
                if matches!(&effects[0], TriggerEffect::DealRuntimeDamage(hit)
                    if (hit.base_damage - 7791.0).abs() < 1e-9
                        && (hit.skill_modifier - 72.395).abs() < 1e-9)));
        assert!(matches!(&profiles.arcana_card_effects[&19091],
            TriggerEffect::WeightedRandomChoice(effects)
                if effects.iter().map(|(weight, _)| *weight).collect::<Vec<_>>() == vec![1.02, 32.98, 33.0, 33.0]
                    && effects.iter().all(|(_, effect)| matches!(effect, TriggerEffect::ApplyBuff(buff) if buff.duration_ms == 6000))));
        assert!(matches!(&profiles.arcana_card_effects[&19281],
            TriggerEffect::Sequence(effects)
                if matches!(&effects[0], TriggerEffect::ApplyBuff(buff) if buff.effects[&StatField::CritDmg] == 70.0)));
        assert!(matches!(&profiles.arcana_card_effects[&19282],
            TriggerEffect::Sequence(effects)
                if matches!(&effects[0], TriggerEffect::DealRuntimeDamage(hit)
                    if (hit.base_damage - 7791.0 * 1.15).abs() < 1e-9
                        && (hit.skill_modifier - 72.395 * 1.15).abs() < 1e-9)));
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(&trigger.effect,
            TriggerEffect::Chance { effect, .. }
                if matches!(effect.as_ref(), TriggerEffect::ApplyTargetBuff(buff)
                    if buff.id == "190931" && buff.effects[&StatField::TargetDamageIncrease] == 0.12))));
    }

    #[test]
    fn arcana_ark_grid_card_and_stream_triggers_use_raw_groups_and_timing() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19150);
        request["skillData"][0]["properties"]["skillGroupIds"] = serde_json::json!([2190902]);
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [{
                "name": "트리거", "points": 17, "options": [{
                    "pointRequirement": 17, "rawOptionId": 1, "runtimeEffects": [
                        {"kind": "on_card_use_delayed_skill_group_cooldown_reduction", "cardId": 19098,
                         "skillGroupId": 2190902, "delayMs": 6000, "cooldownReductionPercent": 15},
                        {"kind": "on_card_use_skill_group_buff", "cardId": 19099,
                         "skillGroupId": 2190902, "buffId": 3190700, "durationMs": 30000, "valuePercent": 2},
                        {"kind": "on_skill_cast_skill_group_buff", "skillId": 19150,
                         "skillGroupId": 2190902, "buffId": 3193200, "durationMs": 8000, "valuePercent": 5}
                    ]
                }]
            }]
        });
        request["cardData"] = serde_json::json!([
            {"skillId": 19098, "name": "심판", "autoLearn": true, "runtimeEffects": []},
            {"skillId": 19099, "name": "균형", "autoLearn": true, "runtimeEffects": []}
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.skills[0].cast_buff_damage_bonuses.contains(&("3190700".to_string(), 0.02)));
        assert!(profiles.skills[0].cast_buff_damage_bonuses.contains(&("3193200".to_string(), 0.05)));
        assert!(matches!(&profiles.arcana_card_effects[&19098],
            TriggerEffect::Sequence(effects)
                if matches!(&effects[0], TriggerEffect::Schedule { delay_ms: 6000, effect }
                    if matches!(effect.as_ref(), TriggerEffect::ReduceCooldowns { percent, .. } if (*percent - 0.15).abs() < 1e-9))));
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            (&trigger.filter, &trigger.effect),
            (TriggerFilter::SkillCastId(0), TriggerEffect::ApplyBuff(buff))
                if buff.id == "3193200" && buff.duration_ms == 8000)));
    }

    #[test]
    fn selected_raw_edge_combo_buffs_the_next_ruin_hit() {
        let dataset: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        )).unwrap();
        let core = dataset["cores"].as_array().unwrap().iter()
            .find(|core| core["name"] == "엣지 콤보" && core["grade"] == "relic")
            .unwrap();
        let skills: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/skills.json"
        )).unwrap();
        let skill_groups = |name| skills["skills"].as_array().unwrap().iter()
            .find(|skill| skill["skill_name"] == name).unwrap()["properties"]["skill_group_ids"].clone();
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null")
        ).unwrap();
        request["skillData"][0]["properties"]["skillGroupIds"] =
            skill_groups("셀레스티얼 레인");
        let mut stream = request["skillData"][0].clone();
        stream["name"] = serde_json::json!("스트림 오브 엣지");
        stream["gameSkillId"] = serde_json::json!(19150);
        stream["identityCategory"] = serde_json::json!(29);
        stream["cooldown"] = serde_json::json!(10.0);
        stream["properties"]["skillGroupIds"] = skill_groups("스트림 오브 엣지");
        request["character"]["skills"].as_array_mut().unwrap().insert(0, serde_json::json!({
            "name": "스트림 오브 엣지", "level": 1, "tripods": []
        }));
        request["skillData"].as_array_mut().unwrap().insert(0, stream);
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 스트림 오브 엣지\n  - 셀레스티얼 레인"
        );
        let baseline = builder::build(&request.to_string()).unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [{
                "name": "엣지 콤보", "points": 17, "options": core["options"]
            }]
        });
        let selected = builder::build(&request.to_string()).unwrap();
        assert!(selected.skills.iter().find(|skill| skill.name == "셀레스티얼 레인").unwrap()
            .cast_buff_damage_bonuses.contains(&("3193200".to_string(), 0.05)));
        let baseline_trace = engine::trace_one(&baseline, 1, 2500).1;
        let selected_trace = engine::trace_one(&selected, 1, 2500).1;
        assert!(selected_trace.casts.iter().any(|cast| cast.skill_name == "셀레스티얼 레인"
            && cast.active_buffs.iter().any(|id| id == "3193200")),
            "casts {:?}", selected_trace.casts);
        let base_damage = baseline_trace.damage_events.iter()
            .find(|hit| hit.skill_name == "셀레스티얼 레인").unwrap().result_damage;
        let selected_damage = selected_trace.damage_events.iter()
            .find(|hit| hit.skill_name == "셀레스티얼 레인").unwrap().result_damage;
        assert!((selected_damage / base_damage - 1.05).abs() < 1e-9,
            "base {base_damage}, selected {selected_damage}");
    }

    #[test]
    fn arcana_ark_passive_and_grid_damage_combine_multiplicatively() {
        let json = base_arcana_request(
            "[]",
            r#"{
                "commonNodes": [],
                "classNodes": [{"name": "황후의 탐욕", "level": 1, "values": [10.0]}]
            }"#,
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "루인 배율", "points": 10,
                    "options": [{
                        "pointRequirement": 10, "rawOptionId": 1,
                        "runtimeEffects": [{
                            "kind": "static_identity_category_damage",
                            "identityCategory": 30,
                            "valuePercent": 20.0
                        }]
                    }]
                }]
            }"#,
        );

        let profiles = builder::build(&json).expect("build should succeed");
        assert!((profiles.skills[0].hits[0].damage_increase - 0.32).abs() < 1e-9);
    }

    #[test]
    fn equipment_uses_the_exact_raw_item_level_row() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["equipments"] = serde_json::json!([
            {"type": "무기", "setName": "test weapon", "quality": 0,
             "itemLevel": 1680, "refinementLevel": 1, "advancedRefinementLevel": 0},
            {"type": "투구", "setName": "test armor", "quality": 0,
             "itemLevel": 1680, "refinementLevel": 1, "advancedRefinementLevel": 0}
        ]);
        request["equipmentTables"] = serde_json::json!({
            "test weapon": {"무기": [
                {"itemLevel": 1675, "weaponAttack": 124793},
                {"itemLevel": 1680, "weaponAttack": 128059}
            ]},
            "test armor": {"투구": [
                {"itemLevel": 1680, "mainStat": 30000, "vitality": 40000}
            ]}
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::WeaponAttackPower), 128059.0);
        assert_eq!(profiles.stat.base_main_stat, 30000.0);
        assert_eq!(profiles.stat.base_vitality, 40000.0);
    }

    #[test]
    fn weapon_quality_zero_unknown_and_empty_slot_have_distinct_bonus_sources() {
        for (name,quality,bonus) in [("test",0,0.1),("test",-1,0.),("test",1,0.10002),("test",100,0.3),("",100,0.),(" ",0,0.)] {
            let mut request:serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
            request["character"]["equipments"]=serde_json::json!([{"type":"무기","setName":name,"quality":quality,"itemLevel":1660,"refinementLevel":0,"advancedRefinementLevel":0}]);
            request["equipmentTables"]=serde_json::json!({"test":{"무기":[{"itemLevel":1660,"weaponAttack":100000}]}});
            let p=builder::build(&request.to_string()).unwrap();
            assert!((p.stat.sum(StatField::AdditionalDamage)-bonus).abs()<1e-12,"{name}/{quality}");
        }
    }

    #[test]
    fn known_equipment_honing_eligibility_prevents_a_shared_slot_bonus_leak() {
        for (name,expected) in [("세피로트 도체",1000.),("운명의 전율 마법 덱",1000.),("세피로트 넬라",1050.)] {
            let mut request:serde_json::Value=serde_json::from_str(&base_arcana_request("[]","null","null")).unwrap();
            request["character"]["equipments"]=serde_json::json!([{"type":"무기","setName":name,"quality":100,"itemLevel":1800,"refinementLevel":8,"advancedRefinementLevel":40}]);
            request["equipmentTables"]=serde_json::json!({name:{"무기":[{"itemLevel":1800,"weaponAttack":1000}]}});
            request["advancedHoningTables"]=serde_json::json!({"무기":[{"stage":30,"stageBonusStatRate":200},{"stage":40,"stageBonusStatRate":300}]});
            let p=builder::build(&request.to_string()).unwrap();
            assert_eq!(p.stat.sum(StatField::WeaponAttackPower),expected,"{name}");
        }
    }

    #[test]
    fn esther_weapon_uses_only_its_raw_stage_stats() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["equipments"] = serde_json::json!([{
            "type": "무기", "setName": "세피로트 넬라", "quality": 0,
            "itemLevel": 1715, "refinementLevel": 8, "advancedRefinementLevel": 0
        }]);
        request["equipmentTables"] = serde_json::from_str::<serde_json::Value>(include_str!(
            "../skill-data/arcana/backend/equipment.json"
        ))
        .unwrap()["equipmentTables"]
            .clone();

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::WeaponAttackPower), 147585.0);
    }

    #[test]
    fn equipment_ignores_api_stats_and_rebuilds_advanced_honing_from_raw() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["equipments"] = serde_json::json!([
            {"type": "무기", "setName": "test weapon", "quality": 100,
             "itemLevel": 1680, "refinementLevel": 1, "advancedRefinementLevel": 40,
             "weaponAttack": 150000, "additionalDamage": 28.5},
            {"type": "투구", "setName": "test armor", "quality": 0,
             "itemLevel": 1680, "refinementLevel": 1, "advancedRefinementLevel": 40,
             "mainStat": 35000, "vitality": 45000},
            {"type": "완갑", "setName": "test bracer", "quality": -1,
             "itemLevel": 0, "refinementLevel": 25, "advancedRefinementLevel": 0,
             "weaponAttack": 25000, "mainStat": 75000, "vitality": 6500,
             "baseAttackPowerPercent": 3.5}
        ]);
        request["equipmentTables"] = serde_json::json!({
            "test weapon": {"무기": [
                {"itemLevel": 1680, "weaponAttack": 128059}
            ]},
            "test armor": {"투구": [
                {"itemLevel": 1680, "mainStat": 73754, "vitality": 12858}
            ]},
            "test bracer": {"완갑": [
                {"refinementLevel": 25, "weaponAttack": 22940,
                 "mainStat": 73710, "vitality": 6414, "baseAttackPowerPercent": 3}
            ]}
        });
        request["advancedHoningTables"] = serde_json::json!({
            "무기": [
                {"stage": 30, "stageBonusStatRate": 200},
                {"stage": 40, "stageBonusStatRate": 300}
            ],
            "투구": [
                {"stage": 30, "stageBonusStatRate": 200},
                {"stage": 40, "stageBonusStatRate": 300}
            ]
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::WeaponAttackPower), 157401.0);
        assert_eq!(profiles.stat.base_main_stat, 151151.0);
        assert_eq!(profiles.stat.base_vitality, 19914.0);
        assert_eq!(profiles.stat.sum(StatField::AdditionalDamage), 0.3);
        assert!((profiles.stat.base_ap_mul - 1.03).abs() < 1e-9);
    }

    #[test]
    fn bracer_uses_refinement_stats_and_base_attack_power_bonus() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["equipments"] = serde_json::json!([{
            "type": "완갑", "setName": "운명의 전율 완갑", "quality": 100,
            "itemLevel": 0, "refinementLevel": 25, "advancedRefinementLevel": 0
        }]);
        request["equipmentTables"] = serde_json::json!({
            "운명의 전율 완갑": {"완갑": [{
                "refinementLevel": 25,
                "weaponAttack": 22940,
                "mainStat": 73710,
                "vitality": 6414,
                "baseAttackPowerPercent": 3
            }]}
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::WeaponAttackPower), 22940.0);
        assert_eq!(profiles.stat.base_main_stat, 73710.0);
        assert_eq!(profiles.stat.base_vitality, 6414.0);
        assert!((profiles.stat.base_ap_mul - 1.03).abs() < 1e-9);
    }

    #[test]
    fn accessory_attack_stats_follow_the_final_attack_power_formula() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["equipments"] = serde_json::json!([
            {"type": "무기", "setName": "test weapon", "quality": 0,
             "itemLevel": 1680, "refinementLevel": 1, "advancedRefinementLevel": 0},
            {"type": "투구", "setName": "test armor", "quality": 0,
             "itemLevel": 1680, "refinementLevel": 1, "advancedRefinementLevel": 0}
        ]);
        request["character"]["accessories"] = serde_json::json!([{
            "baseStats": {"mainStat": 12000, "vitality": 0},
            "polishingEffects": [
                {"type": "공격력", "value": 390, "isPercentage": false},
                {"type": "무기 공격력", "value": 960, "isPercentage": false},
                {"type": "공격력", "value": 1.55, "isPercentage": true},
                {"type": "무기 공격력", "value": 3.0, "isPercentage": true}
            ]
        }]);
        request["equipmentTables"] = serde_json::json!({
            "test weapon": {"무기": [
                {"itemLevel": 1680, "weaponAttack": 128059}
            ]},
            "test armor": {"투구": [
                {"itemLevel": 1680, "mainStat": 30000, "vitality": 40000}
            ]}
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 1001);
        let expected_weapon_ap = (128059.0 + 960.0) * 1.03;
        let expected_attack_power =
            (((30000.0_f64 + 12000.0) * expected_weapon_ap / 6.0).sqrt() + 390.0)
                * 1.0155;

        assert!((trace.damage_events[0].formula.attack_power - expected_attack_power).abs() < 1e-9);
    }

    #[test]
    fn avatar_uses_the_exact_total_main_stat_percentage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["avatarMainStatPercent"] = serde_json::json!(5.5);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");

        assert_eq!(profiles.stat.main_stat_mul, 1.055);
    }

    #[test]
    fn legacy_imported_bracelet_labels_keep_critical_effects_separate_from_stats() {
        for (name, desc, values, crit, rate, damage) in [
            ("치명", "치명 +{value}", vec![100.0], 100.0, 0.0, 0.0),
            ("치명", "치명타 피해가 {value}% 증가한다.", vec![6.8], 0.0, 0.0, 6.8),
            ("치명", "치명타 적중률이 {value}% 증가한다.", vec![3.4], 0.0, 3.4, 0.0),
            ("치명타 피해", "", vec![6.8], 0.0, 0.0, 6.8),
            ("치명", "치명타 피해가 {value}% 증가한다. 적중 시 피해가 증가한다.", vec![6.8, 1.5], 0.0, 0.0, 6.8),
        ] {
            let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
            request["character"]["bracelet"] = serde_json::json!({ "lockedEffects": [], "changeableEffects": [
                { "name": name, "descriptions": [desc], "values": values }
            ] });
            let profile = builder::build(&request.to_string()).unwrap();
            assert_eq!(profile.stat.crit, crit);
            assert_eq!(profile.stat.sum(StatField::CritRate), rate);
            assert_eq!(profile.stat.sum(StatField::CritDmg), damage);
            assert_eq!(profile.stat.on_crit_damage_bonus, if values.len() > 1 { 0.015 } else { 0.0 });
        }
    }

    #[test]
    fn legacy_imported_bracelet_stagger_description_recovers_second_effect() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({"lockedEffects": [], "changeableEffects": [
            {"name": "피해 증가", "descriptions": ["적에게 주는 피해가 {value}% 증가하며, 무력화 상태의 적에게 주는 피해가 {value}% 증가한다."], "values": [2.5, 4.5]}
        ]});
        assert_eq!(builder::build(&request.to_string()).unwrap().stat.sum(StatField::DamageIncrease), 0.025);
        request["assumedTargetStaggered"] = serde_json::json!(true);
        assert!((builder::build(&request.to_string()).unwrap().stat.sum(StatField::DamageIncrease) - 0.07).abs() < 1e-12);
    }

    #[test]
    fn bracelet_stagger_damage_uses_both_raw_modifiers() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "피해 증가 및 무력화 시 피해 증가",
                "values": [3.0, 5.0],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let normal = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(normal.stat.sum(StatField::DamageIncrease), 0.03);

        request["assumedTargetStaggered"] = serde_json::json!(true);
        let staggered = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(staggered.stat.sum(StatField::DamageIncrease), 0.08);
    }

    #[test]
    fn bracelet_non_directional_damage_excludes_awakening_skills() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "비방향성 공격 스킬 피해 증가",
                "values": [3.5],
                "descriptions": []
            }],
            "changeableEffects": []
        });
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "각성 테스트", "level": 1, "tripods": []
        }));
        let mut awakening = request["skillData"][0].clone();
        awakening["name"] = serde_json::json!("각성 테스트");
        awakening["skillSlot"] = serde_json::json!("Awakening");
        request["skillData"].as_array_mut().unwrap().push(awakening);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let normal = profiles.skills.iter().find(|skill| skill.name == "운명의 부름").unwrap();
        let awakening = profiles.skills.iter().find(|skill| skill.name == "각성 테스트").unwrap();

        assert!((normal.hits[0].damage_increase - 0.035).abs() < 1e-9);
        assert_eq!(awakening.hits[0].damage_increase, 0.0);
    }

    #[test]
    fn bracelet_demon_damage_requires_the_matching_target_type() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "추가 피해 및 악마/대악마 피해 증가",
                "values": [3.5, 2.5],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let generic = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(generic.stat.sum(StatField::AdditionalDamage), 0.035);
        assert_eq!(generic.stat.sum(StatField::TypeDamage), 0.0);

        request["targetMonsterType"] = serde_json::json!("악마");
        let demon = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(demon.stat.sum(StatField::AdditionalDamage), 0.035);
        assert_eq!(demon.stat.sum(StatField::TypeDamage), 0.025);
    }

    #[test]
    fn bracelet_hit_stack_includes_both_raw_speed_stats() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "공격 적중 시 무기 공격력 및 공이속 증가 (중첩)",
                "values": [1480],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trigger = profiles.global_triggers.iter().find(|trigger| {
            matches!(trigger.filter, TriggerFilter::AnyHit)
                && trigger.cooldown_ms == Some(1_000)
        }).expect("bracelet should trigger on hit");
        let TriggerEffect::ApplyBuff(buff) = &trigger.effect else {
            panic!("bracelet should apply its stacking buff")
        };
        assert_eq!(buff.duration_ms, 10_000);
        assert_eq!(buff.max_stacks, 6);
        assert_eq!(buff.effects[&StatField::WeaponAttackPower], 1480.0);
        assert_eq!(buff.effects[&StatField::AttackSpeed], 0.01);
        assert_eq!(buff.effects[&StatField::MovementSpeed], 0.01);
    }

    #[test]
    fn bracelet_hp_condition_uses_the_existing_low_hp_assumption() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "무기 공격력 증가 (체력 조건)",
                "values": [9000, 2400],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let full_hp = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(full_hp.stat.sum(StatField::WeaponAttackPower), 9000.0);
        assert!(full_hp.global_triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ApplyBuff(buff)
                if buff.duration_ms == 5_000
                    && buff.effects[&StatField::WeaponAttackPower] == 2400.0
        )));

        request["assumedLowHp"] = serde_json::json!(true);
        let low_hp = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(low_hp.stat.sum(StatField::WeaponAttackPower), 9000.0);
        assert!(low_hp.global_triggers.is_empty());
    }

    #[test]
    fn bracelet_static_speed_applies_to_both_attack_and_movement() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "공격 및 이동 속도 증가",
                "values": [6],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::AttackSpeed), 0.06);
        assert_eq!(profiles.stat.sum(StatField::MovementSpeed), 0.06);
    }

    #[test]
    fn feast_uses_raw_skill_buff_100410424_stats() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();

        let disabled = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(disabled.stat.sum(StatField::WeaponAttackPower), 0.0);
        assert_eq!(disabled.stat.sum(StatField::AttackSpeed), 0.0);
        assert_eq!(disabled.stat.sum(StatField::MovementSpeed), 0.0);

        request["enableFeast"] = serde_json::json!(true);
        let enabled = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(enabled.stat.sum(StatField::WeaponAttackPower), 1800.0);
        assert_eq!(enabled.stat.sum(StatField::AttackSpeed), 0.05);
        assert_eq!(enabled.stat.sum(StatField::MovementSpeed), 0.05);
    }

    #[test]
    fn karma_uses_raw_stigma_stats_and_targets_only_super_awakening() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["arkPassiveKarma"] = serde_json::json!({
            "evolution": {"rank": 6, "level": 30},
            "enlightenment": {"rank": 6, "level": 30},
            "leap": {"rank": 6, "level": 30}
        });
        request["skillData"][0]["skillSlot"] =
            serde_json::json!("HyperAwakeningTechniques");

        let technique = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(technique.stat.base_vitality, 0.0);
        assert_eq!(technique.stat.sum(StatField::EvolutionDamage), 0.06);
        assert!((technique.stat.weapon_ap_mul - 1.03).abs() < 1e-9);
        assert_eq!(technique.skills[0].hits[0].damage_increase, 0.0);

        request["skillData"][0]["skillSlot"] = serde_json::json!("SuperAwakening");
        let super_awakening =
            builder::build(&request.to_string()).expect("build should succeed");
        assert!(super_awakening.skills[0]
            .tags
            .contains(&SkillTag::CategorySuperAwakening));
        assert!((super_awakening.skills[0].hits[0].damage_increase - 0.15).abs() < 1e-9);
    }

    #[test]
    fn bracelet_critical_options_keep_the_raw_on_crit_multiplier() {
        for (name, value, stat_field) in [
            ("치명타 적중률 및 적중 시 피해 증가", 5.0, StatField::CritRate),
            ("치명타 피해 및 적중 시 피해 증가", 10.0, StatField::CritDmg),
        ] {
            let mut request: serde_json::Value =
                serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
            request["character"]["bracelet"] = serde_json::json!({
                "lockedEffects": [{
                    "name": name,
                    "values": [value, 1.5],
                    "descriptions": []
                }],
                "changeableEffects": []
            });

            let profiles = builder::build(&request.to_string()).expect("build should succeed");
            assert_eq!(profiles.stat.sum(stat_field), value);
            assert_eq!(profiles.stat.on_crit_damage_bonus, 0.015);
        }
    }

    #[test]
    fn bracelet_long_weapon_power_stack_keeps_raw_timing_and_values() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "무기 공격력 증가 (중첩)",
                "values": [8700, 150],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::WeaponAttackPower), 8700.0);
        let trigger = profiles.global_triggers.iter().find(|trigger| {
            matches!(trigger.filter, TriggerFilter::AnyHit)
                && trigger.cooldown_ms == Some(30_000)
        }).expect("bracelet should trigger every thirty seconds");
        let TriggerEffect::ApplyBuff(buff) = &trigger.effect else {
            panic!("bracelet should apply its stacking buff")
        };
        assert_eq!(buff.duration_ms, 120_000);
        assert_eq!(buff.max_stacks, 30);
        assert_eq!(buff.effects[&StatField::WeaponAttackPower], 150.0);
    }

    #[test]
    fn bracelet_damage_tradeoff_keeps_both_damage_and_cooldown() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["bracelet"] = serde_json::json!({
            "lockedEffects": [{
                "name": "피해 증가 (쿨타임 패널티)",
                "values": [5.5],
                "descriptions": []
            }],
            "changeableEffects": []
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::DamageIncrease), 0.055);
        assert_eq!(profiles.stat.cooldown_penalty, 0.02);
    }

    #[test]
    fn chaos_core_applies_only_reached_static_options() {
        let json = base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [],
                "classCores": [],
                "commonCores": [{
                    "name": "흐르는 마나",
                    "points": 17,
                    "options": [
                        {"pointRequirement": 10, "simEffects": [{"kind": "flat", "field": "max_mana", "value": 80}]},
                        {"pointRequirement": 17, "simEffects": [{"kind": "flat", "field": "max_mana", "value": 240}]},
                        {"pointRequirement": 18, "simEffects": [{"kind": "flat", "field": "max_mana", "value": 999}]}
                    ]
                }]
            }"#,
        );

        let profiles = builder::build(&json).expect("build should succeed");
        assert_eq!(profiles.max_mp, 320.0);
    }

    #[test]
    fn rune_direct_effects_use_exact_skill_scope() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]", "null", "null",
        ))
        .expect("request should be valid JSON");
        request["character"]["skills"][0]["rune"] = serde_json::json!({
            "name": "raw rune",
            "grade": "legendary",
            "effects": [
                {"kind": "cast_speed", "value": 14},
                {"kind": "mana_cost_reduction", "value": 40},
                {"kind": "identity_hit_gain", "value": 40}
            ]
        });
        request["skillData"][0]["resourceCost"] =
            serde_json::json!({"name": "Mp", "cost": [100.0]});
        request["skillData"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 10.0});
        request["skillData"][0]["hits"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 5.0});

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let skill = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "셀레스티얼 레인")
            .unwrap();

        assert_eq!(skill.cast_times_ms, vec![860]);
        assert_eq!(skill.resource_costs["Mp"], 60.0);
        assert_eq!(skill.resource_gains["CardGauge"], 10.0);
        assert!(skill.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::GainResource { resource, amount }
                if resource == "CardGauge" && (*amount - 7.0).abs() < 1e-9
        )));
    }

    #[test]
    fn rune_proc_effects_build_exact_cast_and_hit_triggers() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]", "null", "null",
        ))
        .expect("request should be valid JSON");
        request["character"]["skills"][0]["rune"] = serde_json::json!({
            "name": "raw rune",
            "grade": "legendary",
            "effects": [
                {"kind": "on_cast_cooldown_reduction", "chance": 1.0, "value": 16},
                {"kind": "on_cast_attack_speed_buff", "chance": 1.0, "buffId": "70000100", "durationMs": 6000, "value": 16},
                {"kind": "on_hit_buff", "chance": 1.0, "buffId": "70000060", "durationMs": 3000},
                {"kind": "on_hit_judgment", "chance": 1.0, "buffId": "70000062", "consumesBuffId": "70000060", "durationMs": 6000, "value": 15},
                {"kind": "on_hit_dot", "dotId": "70000140", "hitId": "rune_bleed_tick", "name": "출혈 룬 피해", "damageRatio": 2.906, "fixedDamage": 593.5, "firstTickMs": 500, "tickIntervalMs": 1000, "tickCount": 6}
            ]
        });
        request["buffData"] = serde_json::json!([{
            "id": "70000100", "name": "광분", "icon": "https://example.com/rage.png",
            "source": "룬 · 광분"
        }]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            (&trigger.filter, &trigger.effect),
            (
                crate::profile::TriggerFilter::SkillCastId(0),
                TriggerEffect::Chance { chance, effect }
            ) if (*chance - 1.0).abs() < 1e-9
                && matches!(effect.as_ref(), TriggerEffect::ReduceCooldowns { skill_ids, percent }
                    if skill_ids == &[0] && (*percent - 0.16).abs() < 1e-9)
        )));
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::Chance { effect, .. }
                if matches!(effect.as_ref(), TriggerEffect::ApplyBuff(spec)
                    if spec.id == "70000100"
                        && spec.duration_ms == 6000
                        && (spec.effects[&StatField::AttackSpeed] - 0.16).abs() < 1e-9
                        && (spec.effects[&StatField::MovementSpeed] - 0.16).abs() < 1e-9)
        )));

        let triggers = &profiles.skills[0].hits[0].triggers;
        assert!(triggers.iter().any(|trigger| {
            (trigger.chance - 1.0).abs() < 1e-9
                && matches!(&trigger.effect, TriggerEffect::ApplyBuff(spec)
                    if spec.id == "70000060" && spec.duration_ms == 3000)
        }));
        assert!(triggers.iter().any(|trigger| matches!(
            (&trigger.on, &trigger.effect),
            (
                crate::profile::HitTriggerOn::OnHitIf(crate::profile::HitCondition::BuffActive(id)),
                TriggerEffect::Sequence(effects)
            ) if id == "70000060"
                && effects.iter().any(|effect| matches!(effect,
                    TriggerEffect::ApplyBuff(spec)
                        if spec.id == "70000062"
                            && spec.duration_ms == 6000
                            && (spec.effects[&StatField::CooldownReduction] - 0.15).abs() < 1e-9))
        )));
        assert!(triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ScheduleDot { dot_id, hit, first_tick_ms: 500, tick_interval_ms: 1000, tick_count: 6, refresh: true, independent: true }
                if dot_id == "70000140"
                    && hit.hit_id == "rune_bleed_tick"
                    && (hit.skill_modifier - 2.906).abs() < 1e-9
                    && (hit.base_damage - 593.5).abs() < 1e-9
        )));

        let trace = engine::trace_one(&profiles, 1, 700).1;
        assert!(trace.damage_events.iter().any(|event| {
            event.time == 0.5 && event.hit_name == "출혈 룬 피해"
        }));
        assert!(trace.casts[0].active_buff_details_after_hit.iter().any(|buff| buff.id == "70000062"));
        assert!(!trace.casts[0].active_buffs.iter().any(|id| id == "70000060"));
        let rage = trace.casts[0]
            .active_buff_details
            .iter()
            .find(|buff| buff.id == "70000100")
            .expect("rage rune buff should be traced");
        assert_eq!(rage.name, "광분");
        assert_eq!(rage.icon, "https://example.com/rage.png");
        assert_eq!(rage.source, "룬 · 광분");
    }

    #[test]
    fn chaos_core_rotation_effects_use_exact_skill_and_resource_scope() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [],
                "classCores": [{
                    "name": "충전 테스트", "points": 10,
                    "options": [{
                        "pointRequirement": 10, "rawOptionId": 1,
                        "runtimeEffects": [{
                            "kind": "skill_charge_and_speed_buff", "skillId": 19140,
                            "maxCharges": 2, "rechargeMs": 10000,
                            "durationMs": 0, "valuePercent": 0
                        }]
                    }]
                }],
                "commonCores": [
                    {
                        "name": "신념의 강화", "points": 17,
                        "options": [
                            {"pointRequirement": 10, "simEffects": [{"kind": "identity_gain_multiplier", "value": 0.6}]},
                            {"pointRequirement": 17, "simEffects": [{"kind": "identity_gain_multiplier", "value": 1.4}]}
                        ]
                    },
                    {
                        "name": "흐르는 마나", "points": 20,
                        "options": [
                            {"pointRequirement": 14, "simEffects": [{"kind": "normal_skill_cooldown_reduction", "value": 0.4}]},
                            {"pointRequirement": 17, "simEffects": [{"kind": "normal_skill_cooldown_reduction", "value": 0.8}]},
                            {"pointRequirement": 18, "simEffects": [{"kind": "normal_skill_cooldown_reduction", "value": 0.13}]},
                            {"pointRequirement": 19, "simEffects": [{"kind": "normal_skill_cooldown_reduction", "value": 0.13}]},
                            {"pointRequirement": 20, "simEffects": [{"kind": "normal_skill_cooldown_reduction", "value": 0.13}]}
                        ]
                    }
                ]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 10.0});
        request["skillData"][0]["hits"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 5.0});
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "각성 테스트", "level": 1, "rune": null, "tripods": []
        }));
        let mut awakening = request["skillData"][0].clone();
        awakening["name"] = serde_json::json!("각성 테스트");
        awakening["gameSkillId"] = serde_json::json!(99999);
        awakening["skillSlot"] = serde_json::json!("Awakening");
        request["skillData"].as_array_mut().unwrap().push(awakening);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let normal = profiles.skills.iter().find(|skill| skill.name == "셀레스티얼 레인").unwrap();
        let awakening = profiles.skills.iter().find(|skill| skill.name == "각성 테스트").unwrap();

        assert_eq!(normal.cooldown_ms, 9_841);
        assert_eq!(normal.charge_recovery_ms, 9_841);
        assert_eq!(awakening.cooldown_ms, 10_000);
        assert!((normal.resource_gains["CardGauge"] - 10.2).abs() < 1e-9);
        assert!(normal.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::GainResource { resource, amount }
                if resource == "CardGauge" && (*amount - 5.1).abs() < 1e-9
        )));
    }

    #[test]
    fn chaos_core_target_debuff_affects_hits_after_the_first() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [],
                "classCores": [],
                "commonCores": [{
                    "name": "강철의 흔적",
                    "points": 10,
                    "options": [{
                        "pointRequirement": 10,
                        "simEffects": [{
                            "kind": "on_hit_target_debuff",
                            "field": "target_defense_reduction",
                            "value": 10,
                            "durationMs": 6000
                        }]
                    }]
                }]
            }"#,
        )).expect("request should be valid JSON");
        request["targetDefense"] = serde_json::json!(6500.0);
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([100]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 200).1;

        assert_eq!(trace.damage_events.len(), 3);
        let first = trace.damage_events[0].result_damage;
        let second = trace.damage_events[1].result_damage;
        assert!((second / first - (6500.0 / 12350.0) / 0.5).abs() < 1e-9);
    }

    #[test]
    fn chaos_core_burn_uses_raw_damage_and_refreshes_six_ticks() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [],
                "classCores": [],
                "commonCores": [{
                    "name": "불타는 일격",
                    "points": 17,
                    "options": [
                        {"pointRequirement": 10, "simEffects": [{"kind": "on_hit_dot", "dotId": "608211000", "hitId": "burning_strike_tick", "name": "불타는 일격 화상 피해", "damageRatio": 0.8625, "fixedDamage": 175.5, "firstTickMs": 500, "tickIntervalMs": 1000, "tickCount": 6}]},
                        {"pointRequirement": 17, "simEffects": [{"kind": "on_hit_dot", "dotId": "608211000", "hitId": "burning_strike_tick", "name": "불타는 일격 화상 피해", "damageRatio": 1.725, "fixedDamage": 351, "firstTickMs": 500, "tickIntervalMs": 1000, "tickCount": 6}]}
                    ]
                }]
            }"#,
        )).expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(100.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([300]);
        request["skillData"][0]["hits"] = serde_json::json!([
            {"damageRatio": [0.0], "fixedDamage": [1.0], "phase": 0},
            {"damageRatio": [0.0], "fixedDamage": [1.0], "phase": 0, "fixedDelayMs": 300}
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ScheduleDot { dot_id, hit, refresh: true, .. }
                if dot_id == "608211000"
                    && (hit.skill_modifier - 1.725).abs() < 1e-9
                    && (hit.base_damage - 351.0).abs() < 1e-9
        )));

        let trace = engine::trace_one(&profiles, 1, 5_900).1;
        let burn: Vec<_> = trace.damage_events.iter()
            .filter(|event| event.damage_source == "dot:608211000")
            .collect();
        assert_eq!(burn.len(), 6);
        assert_eq!(burn.iter().map(|event| event.time).collect::<Vec<_>>(), vec![0.8, 1.8, 2.8, 3.8, 4.8, 5.8]);
        assert!(burn.iter().all(|event| event.hit_name == "불타는 일격 화상 피해"));
    }

    #[test]
    fn arcana_ark_grid_exact_skill_core_uses_raw_game_skill_id() {
        let json = base_arcana_request(
            "[]",
            "null",
            r#"{
                        "gems": [],
                        "commonCores": [],
                        "classCores": [{
                            "name": "지정 스킬 테스트",
                            "points": 10,
                            "options": [{
                                "pointRequirement": 10,
                                "rawOptionId": 3192500,
                                "runtimeEffects": [{
                                    "kind": "static_skill_damage",
                                    "skillId": 19140,
                                    "valuePercent": 12.0
                                }]
                            }]
                        }]
                    }"#,
        );

        let profiles = builder::build(&json).expect("build should succeed");
        assert!((profiles.skills[0].hits[0].damage_increase - 0.12).abs() < 1e-9);
    }

    #[test]
    fn arcana_ark_grid_exact_skill_timing_uses_raw_game_skill_id() {
        let json = base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "타이밍 테스트", "points": 10,
                    "options": [{
                        "pointRequirement": 10, "rawOptionId": 1,
                        "runtimeEffects": [
                            {"kind": "static_skill_cooldown_change", "skillId": 19140, "valueMs": -500},
                            {"kind": "static_skill_cast_speed", "skillId": 19140, "valuePercent": 15}
                        ]
                    }]
                }]
            }"#,
        );

        let profiles = builder::build(&json).expect("build should succeed");
        assert_eq!(profiles.skills[0].cooldown_ms, 500);
        assert_eq!(profiles.skills[0].cast_times_ms, vec![850]);
    }

    #[test]
    fn arcana_ark_grid_target_stack_damage_reaches_normal_skill_hits() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "스택 홀드", "points": 17,
                    "options": [{
                        "pointRequirement": 17, "rawOptionId": 3195200,
                        "runtimeEffects": [{
                            "kind": "conditional_target_stack_damage",
                            "identityCategory": 28,
                            "targetBuffId": "arcana_ruin_stack",
                            "minimumStacks": 1,
                            "valuePercent": 3
                        }]
                    }]
                }]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["identityCategory"] = serde_json::json!(28);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            (&trigger.on, &trigger.effect),
            (
                HitTriggerOn::OnHitIf(HitCondition::TargetBuffActive(buff_id)),
                TriggerEffect::DamageBonus(bonus)
            ) if buff_id == "arcana_ruin_stack" && (*bonus - 0.03).abs() < 1e-9
        )));
    }

    #[test]
    fn arcana_specialization_applies_card_gauge_and_ruin_damage_multipliers() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "체인 드로우", "points": 17,
                    "options": [{
                        "pointRequirement": 17, "rawOptionId": 3193700,
                        "runtimeEffects": [{
                            "kind": "card_gauge_gain_multiplier", "valuePercent": 15
                        }]
                    }]
                }]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(191401);
        request["skillData"][0]["ruinTriggerEffectIds"] = serde_json::json!([191401]);
        request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!([
            {"targetBuffId": "arcana_ruin_stack", "stack": 1, "damageRatio": [0.01], "fixedDamage": [111.0]},
            {"targetBuffId": "arcana_ruin_stack", "stack": 2, "damageRatio": [0.02], "fixedDamage": [222.0]}
        ]);
        request["skillData"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 10.0});
        request["skillData"][0]["hits"][0]["identityGain"] =
            serde_json::json!({"name": "CardGauge", "value": 5.0});
        request["enablePetBuff"] = serde_json::json!(true);
        request["petBuffType"] = serde_json::json!("특화");
        request["petTalents"] = serde_json::json!({
            "additionalDamage": 0,
            "mainStatPercent": 0,
            "typeDamage": 0
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let specialization_multiplier = 1.0 + 160.0 / 699.0 * 0.25;
        let ruin_damage_multiplier = 1.0 + 160.0 / 699.0 * 0.35;
        assert!((profiles.skills[0].resource_gains["CardGauge"]
            - 11.5 * specialization_multiplier).abs() < 1e-9);
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::GainResource { resource, amount }
                if resource == "CardGauge"
                    && (*amount - 5.75 * specialization_multiplier).abs() < 1e-9
        )));
        let (_, trace) = engine::trace_one(&profiles, 1, 100);
        assert!((trace.casts[0].resource_gains[0].amount
            - 11.5 * specialization_multiplier).abs() < 1e-9);
        assert!((trace.damage_events[0].resource_gains[0].amount
            - 5.75 * specialization_multiplier).abs() < 1e-9);
        assert!((profiles.skills[0].hits[0].damage_increase - (ruin_damage_multiplier - 1.0)).abs() < 1e-9);
        let ruin_damage_increases = profiles.skills[0].hits[0]
            .triggers
            .iter()
            .find_map(|trigger| match &trigger.effect {
                TriggerEffect::DealDamageByTargetBuffStacks { hits_by_stack, .. } => {
                    Some(hits_by_stack.iter().map(|hit| hit.damage_increase).collect::<Vec<_>>())
                }
                _ => None,
            })
            .expect("ruin stack damage trigger should exist");
        assert!(
            ruin_damage_increases
                .iter()
                .all(|value| (*value - (ruin_damage_multiplier - 1.0)).abs() < 1e-9),
            "unexpected ruin damage multipliers: {ruin_damage_increases:?}"
        );
    }

    #[test]
    fn ark_passive_combat_stats_reach_crit_speed_cooldown_and_specialization() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [
                {"name": "치명", "level": 1, "effectsByLevel": [[
                    {"kind": "flat", "field": "crit", "value": 2794}
                ]]},
                {"name": "특화", "level": 1, "effectsByLevel": [[
                    {"kind": "flat", "field": "specialization", "value": 699}
                ]]},
                {"name": "신속", "level": 1, "effectsByLevel": [[
                    {"kind": "flat", "field": "swiftness", "value": 5821}
                ]]}
            ],
            "classNodes": []
        });
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([100]);
        request["skillData"][0]["hits"][0]["identityGain"] = serde_json::json!({
            "name": "CardGauge", "value": 100.0
        });

        let profiles = builder::build(&request.to_string()).unwrap();

        assert_eq!(profiles.stat.crit, 2794.0);
        assert_eq!(profiles.stat.specialization, 699.0);
        assert_eq!(profiles.stat.swiftness, 5821.0);
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            trigger.effect,
            TriggerEffect::GainResource { ref resource, amount }
                if resource == "CardGauge" && (amount - 125.0).abs() < 1e-9
        )));

        let mut speed_profiles = profiles.clone();
        speed_profiles.skills[0].cooldown_ms = 0;
        let (_, speed_trace) = engine::trace_one(&speed_profiles, 1, 150);
        assert_eq!(
            speed_trace.casts.iter().map(|cast| cast.time).collect::<Vec<_>>(),
            vec![0.0, 0.071, 0.142]
        );

        let (_, trace) = engine::trace_one(&profiles, 1, 2_100);
        assert_eq!(trace.casts.iter().map(|cast| cast.time).collect::<Vec<_>>(), vec![0.0, 1.999]);
        assert!(trace.damage_events.iter().all(|event| event.is_crit));
        assert!(trace.damage_events.iter().all(|event| (event.formula.crit_rate - 1.0).abs() < 1e-9));
        let crit_factor = trace.damage_events[0].formula.factors.iter()
            .find(|factor| factor.name == "critRate")
            .expect("crit rate factor should be traced");
        assert_eq!(crit_factor.value, 1.0);
        assert!(crit_factor.sources.iter().any(|source|
            source.source == "stat:crit" && (source.value - 1.0).abs() < 1e-9
        ));
    }

    #[test]
    fn common_ark_passive_mana_and_blunt_thorn_use_the_hit_formula() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [
                {"name": "치명 보정", "level": 1, "effectsByLevel": [[
                    {"kind": "stat", "field": "crit_rate", "value": 100.0}
                ]]},
                {"name": "끝없는 마나", "level": 2, "effectsByLevel": [[], [
                    {"kind": "mana_skill_cooldown_reduction", "value": 14.0},
                    {"kind": "mana_cost_reduction", "value": 20.0}
                ]]},
                {"name": "마나 용광로", "level": 2, "effectsByLevel": [[], [
                    {"kind": "extra_max_mana_cost", "value": 2.0},
                    {"kind": "mana_furnace", "value": 0.5},
                    {"kind": "mana_furnace_cap", "value": 24.0}
                ]]},
                {"name": "뭉툭한 가시", "level": 2, "effectsByLevel": [[], [
                    {"kind": "stat", "field": "evolution_damage", "value": 15.0},
                    {"kind": "crit_rate_cap", "value": 80.0},
                    {"kind": "excess_crit_evolution", "value": 150.0},
                    {"kind": "excess_crit_evolution_cap", "value": 60.0}
                ]]}
            ],
            "classNodes": []
        });
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["resourceCost"] =
            serde_json::json!({"name": "Mp", "cost": [100.0]});
        request["skillData"][0]["baseManaCost"] = serde_json::json!(200.0);

        let profiles = builder::build(&request.to_string()).unwrap();
        let skill = &profiles.skills[0];
        assert_eq!(skill.cooldown_ms, 8_600);
        assert!((skill.resource_costs["Mp"] - 80.0).abs() < 1e-9);
        assert!((skill.extra_mp_cost_ratio - 0.02).abs() < 1e-9);
        assert_eq!(skill.evolution_damage_bonuses[0].1, 0.10);

        let (_, trace) = engine::trace_one(&profiles, 7, 100);
        let formula = &trace.damage_events[0].formula;
        assert!((formula.crit_rate - 0.8).abs() < 1e-9);
        assert!((formula.evolution_damage_multiplier - 1.55).abs() < 1e-9);
        let evolution = formula.factors.iter()
            .find(|factor| factor.name == "evolutionDamage").unwrap();
        assert!(evolution.sources.iter().any(|source|
            source.source == "ark_passive:뭉툭한 가시:초과치적"
                && (source.value - 0.30).abs() < 1e-9
        ));
    }

    #[test]
    fn sonic_breakthrough_uses_live_attack_and_move_speed() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [
                {"name": "신속", "level": 1, "effectsByLevel": [[
                    {"kind": "flat", "field": "swiftness", "value": 2328.4}
                ]]},
                {"name": "축복의 여신", "level": 3, "effectsByLevel": [[], [], [
                    {"kind": "stat", "field": "attack_speed", "value": 9.0},
                    {"kind": "stat", "field": "movement_speed", "value": 9.0}
                ]]},
                {"name": "음속 돌파", "level": 2}
            ],
            "classNodes": []
        });

        let dataset: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/common/backend/ark-passives.json"
        )).unwrap();
        let node = dataset.as_array().unwrap().iter()
            .find(|node| node["name"] == "음속 돌파").unwrap();
        request["character"]["arkPassive"]["commonNodes"][2]["effectsByLevel"] =
            node["simEffects"].clone();

        let mut baseline_request = request.clone();
        baseline_request["character"]["arkPassive"]["commonNodes"]
            .as_array_mut().unwrap().pop();
        let baseline = builder::build(&baseline_request.to_string()).unwrap();
        let profiles = builder::build(&request.to_string()).unwrap();
        let (_, trace) = engine::trace_one(&profiles, 11, 100);
        let formula = &trace.damage_events[0].formula;
        let baseline_formula = &engine::trace_one(&baseline, 11, 100).1.damage_events[0].formula;
        assert_eq!(baseline_formula.evolution_damage_multiplier, 1.0);
        assert!((formula.evolution_damage_multiplier - 1.232).abs() < 0.001,
            "got {}", formula.evolution_damage_multiplier);
        assert!(formula.factors.iter()
            .find(|factor| factor.name == "evolutionDamage").unwrap().sources.iter()
            .any(|source| source.source == "ark_passive:음속 돌파"));
    }

    #[test]
    fn arcana_specialization_applies_common_awakening_damage_only_to_regular_awakening() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["enablePetBuff"] = serde_json::json!(true);
        request["petBuffType"] = serde_json::json!("특화");
        request["petTalents"] = serde_json::json!({});
        request["skillData"][0]["skillSlot"] = serde_json::json!("Awakening");

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let expected = 160.0 / 699.0 * 0.1528;
        assert!((profiles.skills[0].hits[0].damage_increase - expected).abs() < 1e-9);

        request["skillData"][0]["skillSlot"] = serde_json::json!("SuperAwakening");
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.skills[0].hits[0].damage_increase, 0.0);
    }

    #[test]
    fn card_set_damage_bonus_reaches_elemental_damage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["cardDamageBonus"] = serde_json::json!(12.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.stat.sum(StatField::ElementalDamage), 0.12);
    }

    #[test]
    fn ark_grid_gem_uses_the_selected_effect_level() {
        let mut request: serde_json::Value =
            serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [{
                "slot": 1,
                "level": 2,
                "effectsByLevel": [
                    [{"kind": "stat", "field": "attack_power_mul", "value": 0.03}],
                    [{"kind": "stat", "field": "attack_power_mul", "value": 0.07}]
                ]
            }],
            "commonCores": [],
            "classCores": []
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!((profiles.stat.sum(StatField::AttackPowerMul) - 0.0007).abs() < 1e-9);
    }

    #[test]
    fn arcana_ark_grid_stream_charge_and_speed_buff_reach_runtime_profiles() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "스트림 오브 엣지", "points": 10,
                    "options": [{
                        "pointRequirement": 10, "rawOptionId": 3196000,
                        "runtimeEffects": [{
                            "kind": "skill_charge_and_speed_buff", "skillId": 19150,
                            "maxCharges": 2, "rechargeMs": 24000,
                            "durationMs": 8000, "valuePercent": 8
                        }]
                    }]
                }]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19150);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.skills[0].max_stacks, 2);
        assert_eq!(profiles.skills[0].charge_recovery_ms, 24_000);
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            (&trigger.filter, &trigger.effect),
            (
                crate::profile::TriggerFilter::SkillCastId(0),
                TriggerEffect::ApplyBuff(spec)
            ) if spec.id == "arcana_ark_grid_3196000_speed"
                && spec.duration_ms == 8_000
                && (spec.effects[&StatField::AttackSpeed] - 0.08).abs() < 1e-9
        )));
    }

    #[test]
    fn arcana_charge_stream_preserves_first_timer_and_scales_recovery_and_use_interval() {
        let grid: serde_json::Value = serde_json::from_str(include_str!("../skill-data/arcana/backend/ark-grid.json")).unwrap();
        for core in grid["cores"].as_array().unwrap().iter().filter(|c| c["name"] == "스트림 오브 엣지") {
            for points in [9, 10] {
                for (gem, swift) in [(false, 0.), (true, 0.), (false, 1000.), (true, 1000.)] {
                    let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
                    request["skillData"][0]["gameSkillId"] = serde_json::json!(19150);
                    request["skillData"][0]["cooldown"] = serde_json::json!(24);
                    request["skillData"][0]["maxStacks"] = serde_json::json!(1);
                    request["skillData"][0]["castTimesMs"] = serde_json::json!([0]);
                    let mut selected = core.clone(); selected["points"] = serde_json::json!(points);
                    request["character"]["arkGrids"] = serde_json::json!({"gems":[],"commonCores":[],"classCores":[selected]});
                    if gem { request["character"]["gems"] = serde_json::json!([{"type":"작열","level":10,"skillName":"셀레스티얼 레인","skillEffect":""}]); }
                    let mut profiles = builder::build(&request.to_string()).unwrap();
                    profiles.stat.swiftness = swift;
                    let skill = &profiles.skills[0];
                    let gem_rate = if gem {0.76} else {1.};
                    let swift_rate = 1. - swift * crate::constants::SWIFTNESS_COOLDOWN_REDUCTION;
                    assert_eq!(skill.max_stacks, if points == 10 {2} else {1});
                    assert_eq!(skill.cooldown_ms, ((if points == 10 {1000.} else {24000.}) * gem_rate) as u32);
                    assert_eq!(skill.charge_recovery_ms, if points == 10 {(24000. * gem_rate) as u32} else {0});
                    let (_, trace) = engine::trace_one(&profiles, 42, 75000);
                    let times: Vec<_> = trace.casts.iter().map(|c|(c.time * 1000.).round() as u64).collect();
                    let recovery = (24000. * gem_rate * swift_rate) as u64;
                    if points == 10 {
                        assert_eq!(times[..5], [0, (1000. * gem_rate * swift_rate) as u64, recovery, 2*recovery, 3*recovery]);
                        assert!(trace.casts[1].active_buffs.iter().any(|b| b == "arcana_ark_grid_3196000_speed"));
                    } else { assert_eq!(times[..3], [0, recovery, 2*recovery]); }
                    let (_, again) = engine::trace_one(&profiles, 42, 75000);
                    assert_eq!(again.casts.iter().map(|c|(c.time*1000.).round() as u64).collect::<Vec<_>>(), times);
                }
            }
        }
    }

    #[test]
    fn arcana_charge_skill_input_recovers_both_tripods_after_initial_two_uses() {
        for (name, id, recovery) in [("신비한 쇄도",19210,14000), ("백 플러쉬",19230,10000)] {
            let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
            request["character"]["skills"][0]["name"] = serde_json::json!(name);
            request["skillData"][0]["name"] = serde_json::json!(name);
            request["skillData"][0]["gameSkillId"] = serde_json::json!(id);
            request["skillData"][0]["cooldown"] = serde_json::json!(1);
            request["skillData"][0]["maxStacks"] = serde_json::json!(2);
            request["skillData"][0]["chargeRecoveryMs"] = serde_json::json!(recovery);
            request["skillData"][0]["castTimesMs"] = serde_json::json!([0]);
            let profiles = builder::build(&request.to_string()).unwrap();
            let trace = engine::trace_one(&profiles,42,recovery*3+1).1;
            assert_eq!(trace.casts.iter().take(5).map(|c|(c.time*1000.).round() as u64).collect::<Vec<_>>(), [0,1000,recovery as u64,2*recovery as u64,3*recovery as u64]);
        }
    }

    #[test]
    fn arcana_charge_later_cooldown_buff_keeps_running_timer_and_scales_next_recovery() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(1);
        request["skillData"][0]["maxStacks"] = serde_json::json!(2);
        request["skillData"][0]["chargeRecoveryMs"] = serde_json::json!(24000);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([0]);
        let mut profiles = builder::build(&request.to_string()).unwrap();
        profiles.global_triggers.push(crate::profile::GlobalTrigger {
            filter:crate::profile::TriggerFilter::SkillCastId(0),condition:crate::profile::TriggerCondition::Always,
            effect:TriggerEffect::ApplyBuff(crate::profile::BuffSpec{id:"charge_cooldown".into(),effects:HashMap::from([(StatField::CooldownReduction,0.5)]),duration_ms:100000,max_stacks:1,stack_type:crate::profile::StackType::Refresh}),cooldown_ms:None,
        });
        let trace = engine::trace_one(&profiles,42,60001).1;
        assert_eq!(trace.casts.iter().map(|c|(c.time*1000.).round() as u64).collect::<Vec<_>>(), [0,1000,24000,36000,48000,60000]);
    }

    #[test]
    fn arcana_ark_grid_darkness_edge_adds_crit_damage_stack() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            r#"[{"name": "다크니스 엣지", "values": []}]"#,
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "스트림 오브 엣지", "points": 17,
                    "options": [{
                        "pointRequirement": 17, "rawOptionId": 3196200,
                        "runtimeEffects": [{
                            "kind": "tripod_buff_crit_damage_per_stack", "skillId": 19150,
                            "requiredTripodName": "다크니스 엣지", "sourceBuffId": 191542,
                            "buffId": 3196200, "maxStacks": 5,
                            "durationMs": 3000, "valuePercent": 1.6
                        }]
                    }]
                }]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19150);
        request["skillData"][0]["hits"][0]["selfCritRateStack"] = serde_json::json!({
            "buffId": "191542", "percentPerStack": 5.52,
            "maxStacks": 5, "durationMs": 3000
        });

        let mut inactive_request = request.clone();
        inactive_request["character"]["skills"][0]["tripods"] = serde_json::json!([]);
        let inactive_profiles =
            builder::build(&inactive_request.to_string()).expect("build should succeed");
        assert!(!inactive_profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ApplyBuff(spec) if spec.id == "3196200"
        )));

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ApplyBuff(spec)
                if spec.id == "3196200"
                    && spec.max_stacks == 5
                    && spec.duration_ms == 3000
                    && (spec.effects[&StatField::CritDmg] - 1.6).abs() < 1e-9
        )));
    }

    #[test]
    fn arcana_ark_grid_tripod_effect_damage_handles_hits_and_dots() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "효과 피해 테스트", "points": 14,
                    "options": [{
                        "pointRequirement": 14, "rawOptionId": 3198000,
                        "runtimeEffects": [
                            {
                                "kind": "tripod_cooldown_and_effect_damage",
                                "skillId": 19200, "targetEffectId": 192011,
                                "valueMs": 20000, "valuePercent": 115
                            },
                            {
                                "kind": "tripod_effect_damage",
                                "skillId": 19200, "targetEffectId": 190509,
                                "valuePercent": 70
                            }
                        ]
                    }]
                }]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19200);
        request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(192011);
        request["skillData"][0]["hits"][0]["dot"] = serde_json::json!({
            "dotId": "190509", "hitId": "fear_tick", "name": "죽음의 공포 피해",
            "chance": 1.0, "damageRatio": [2.0], "fixedDamage": [10.0],
            "firstTickMs": 500, "tickIntervalMs": 1000, "tickCount": 3
        });

        let mut inactive_request = request.clone();
        inactive_request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(0);
        inactive_request["skillData"][0]["hits"][0]["dot"]["dotId"] =
            serde_json::json!("other_dot");
        let inactive_profiles =
            builder::build(&inactive_request.to_string()).expect("build should succeed");
        assert_eq!(inactive_profiles.skills[0].cooldown_ms, 1_000);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let skill = &profiles.skills[0];
        assert_eq!(skill.cooldown_ms, 21_000);
        assert!((skill.hits[0].skill_modifier - 2.15).abs() < 1e-9);
        assert!((skill.hits[0].base_damage - 215.0).abs() < 1e-9);
        assert!(skill.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ScheduleDot { dot_id, hit, .. }
                if dot_id == "190509"
                    && (hit.skill_modifier - 3.4).abs() < 1e-9
                    && (hit.base_damage - 17.0).abs() < 1e-9
        )));
    }

    #[test]
    fn arcana_ark_grid_fake_flip_draws_card_on_target_effect() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "셔플 댄스", "points": 14,
                    "options": [{
                        "pointRequirement": 14, "rawOptionId": 3198100,
                        "runtimeEffects": [{
                            "kind": "tripod_stack_and_card_draw", "skillId": 19200,
                            "targetEffectId": 192011, "stacks": 2,
                            "chancePercent": 33, "cards": 1
                        }]
                    }]
                }]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19200);
        request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(192011);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| {
            matches!(trigger.effect, TriggerEffect::DrawCard)
                && (trigger.chance - 0.33).abs() < 1e-9
        }));
    }

    #[test]
    fn arcana_destiny_grants_and_consumes_edge_of_fate_stacks() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [
                    {"name": "엣지 오브 페이트", "points": 17, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3190100,
                         "runtimeEffects": [{"kind": "on_destiny_ruin_consumable_damage", "skillGroupId": 2190902, "buffId": 3190100, "stacks": 3, "maxStacks": 3, "valuePercent": 8}]},
                        {"pointRequirement": 17, "rawOptionId": 3190200,
                         "runtimeEffects": [{"kind": "on_destiny_ruin_consumable_damage", "skillGroupId": 2190902, "buffId": 3190200, "stacks": 5, "maxStacks": 5, "valuePercent": 13}]}
                    ]},
                    {"name": "다크 메이트", "points": 14, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3195600,
                         "runtimeEffects": [{"kind": "destiny_on_skill_cast", "skillId": 19040, "chancePercent": 100}]}
                    ]},
                    {"name": "인피니티 덱", "points": 14, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3190600,
                         "runtimeEffects": [{"kind": "on_destiny_draw_cards", "cards": 1}]}
                    ]}
                ]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19040);
        request["skillData"][0]["properties"]["skillGroupIds"] =
            serde_json::json!([2190902]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(
            profiles.skills[0].cast_buff_damage_bonuses,
            vec![("3190200".to_string(), 0.13)]
        );
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::Sequence(effects) if matches!(
                effects.as_slice(),
                [TriggerEffect::ApplyBuffStacks { spec, stacks }, TriggerEffect::DrawCard]
                    if spec.id == "3190200" && spec.max_stacks == 5 && *stacks == 5
            )
        )));

        let (result, _) = engine::trace_one(&profiles, 1, 2_500);
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            (&trigger.condition, &trigger.effect),
            (
                crate::profile::TriggerCondition::BuffActive(id),
                TriggerEffect::ConsumeBuffStacks { buff_id, stacks }
            ) if id == "3190200" && buff_id == "3190200" && *stacks == 1
        )));
        assert!(
            (result.total_damage - 326.0).abs() < 1e-9,
            "unexpected total damage: {}",
            result.total_damage
        );
    }

    #[test]
    fn arcana_destiny_supports_random_casts_and_four_ruin_hits() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [
                    {"name": "엣지 오브 페이트", "points": 14, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3190100,
                         "runtimeEffects": [{"kind": "on_destiny_ruin_consumable_damage", "skillGroupId": 2190902, "buffId": 3190100, "stacks": 3, "maxStacks": 3, "valuePercent": 8}]}
                    ]},
                    {"name": "루인 풀셋", "points": 14, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3194100,
                         "runtimeEffects": [{"kind": "destiny_after_skill_group_hits", "skillGroupId": 2190402, "hitCount": 4}]}
                    ]}
                ]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["properties"]["skillGroupIds"] =
            serde_json::json!([2190902, 2190402, 2192001]);
        let hit = request["skillData"][0]["hits"][0].clone();
        request["skillData"][0]["hits"] = serde_json::json!([
            hit.clone(), hit.clone(), hit.clone(), hit
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (result, _) = engine::trace_one(&profiles, 1, 1_500);
        assert!((result.total_damage - 832.0).abs() < 1e-9);

        request["character"]["arkGrids"]["classCores"].as_array_mut().unwrap().push(
            serde_json::json!({"name": "다크 메이트", "points": 14, "options": [
                {"pointRequirement": 14, "rawOptionId": 3194600,
                 "runtimeEffects": [{"kind": "destiny_on_skill_group_cast", "skillGroupId": 2192001, "chancePercent": 18}]}
            ]}),
        );
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.global_triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::Chance { chance, .. } if (*chance - 0.18).abs() < 1e-9
        )));
    }

    #[test]
    fn arcana_destiny_applies_timed_damage_and_cooldown_effects() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [
                    {"name": "루인 서브셋", "points": 17, "options": [
                        {"pointRequirement": 17, "rawOptionId": 3191200,
                         "runtimeEffects": [{"kind": "on_destiny_skill_group_buff", "skillGroupId": 2190904, "buffId": 3191200, "durationMs": 20000, "cooldownReductionPercent": 8, "valuePercent": 7}]}
                    ]},
                    {"name": "노말 인핸스", "points": 17, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3192100,
                         "runtimeEffects": [{"kind": "on_destiny_skill_group_cooldown_reduction", "skillGroupId": 2192001, "cooldownReductionPercent": 10}]},
                        {"pointRequirement": 17, "rawOptionId": 3192200,
                         "runtimeEffects": [{"kind": "on_destiny_identity_category_damage_buff", "identityCategory": 28, "buffId": 3192200, "durationMs": 16000, "valuePercent": 3.8}]}
                    ]},
                    {"name": "임팩트 메이트", "points": 17, "options": [
                        {"pointRequirement": 17, "rawOptionId": 3192700,
                         "runtimeEffects": [{"kind": "on_destiny_damage_buff", "buffId": 3192700, "durationMs": 5000, "valuePercent": 15}]}
                    ]},
                    {"name": "다크 메이트", "points": 14, "options": [
                        {"pointRequirement": 14, "rawOptionId": 3195600,
                         "runtimeEffects": [{"kind": "destiny_on_skill_cast", "skillId": 19040, "chancePercent": 100}]}
                    ]}
                ]
            }"#,
        ))
        .expect("request should be valid JSON");
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19040);
        request["skillData"][0]["identityCategory"] = serde_json::json!(28);
        request["skillData"][0]["properties"]["skillGroupIds"] =
            serde_json::json!([2190904, 2192001]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (result, trace) = engine::trace_one(&profiles, 1, 1_000);
        assert_eq!(trace.casts.len(), 2);
        assert!((trace.casts[1].time - 0.9).abs() < 1e-9);
        assert!(
            (result.total_damage - 254.84).abs() < 1e-9,
            "unexpected total damage: {}",
            result.total_damage
        );
    }

    #[test]
    fn arcana_empress_festival_scales_only_the_four_stack_ruin_row() {
        let mut request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        )).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({"commonNodes": [], "classNodes": []});
        let before = builder::build(&request.to_string()).unwrap();
        request["character"]["arkPassive"]["classNodes"] = serde_json::json!([
            {"name": "황후의 연회", "level": 3, "values": [26.0]}
        ]);
        let after = builder::build(&request.to_string()).unwrap();
        let a_skill = after.skills.iter().find(|skill| skill.name == "셀레스티얼 레인").unwrap();
        let b_skill = before.skills.iter().find(|skill| skill.name == "셀레스티얼 레인").unwrap();
        for (a, b) in a_skill.hits.iter().zip(&b_skill.hits) {
            assert_eq!(a.damage_increase, b.damage_increase, "normal hit is unchanged");
            let rows = |hit: &crate::profile::SkillHit| hit.triggers.iter().find_map(|trigger| {
                if let TriggerEffect::DealDamageByTargetBuffStacks { hits_by_stack, .. } = &trigger.effect {
                    Some(hits_by_stack.iter().map(|row| row.damage_increase).collect::<Vec<_>>())
                } else { None }
            }).unwrap();
            let ar = rows(a); let br = rows(b);
            for stack in 0..4 {
                let expected = (1.0 + br[stack]) * if stack == 3 { 1.26 } else { 1.0 };
                assert!((1.0 + ar[stack] - expected).abs() < 1e-9);
            }
            assert!(!a.triggers.iter().any(|trigger| matches!(trigger.effect, TriggerEffect::DamageBonus(_))));
        }
    }

    #[test]
    fn arcana_devil_leap_nodes_apply_raw_damage_crit_and_stack_preserve() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("더 데빌")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [],
            "classNodes": [
                {"name": "악마의 눈속임", "level": 3, "values": [6.0, 30.0, 40.0]},
                {"name": "쿼즈", "level": 3, "values": [20.0, 20.0]}
            ]
        });
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19350);
        request["skillData"][0]["identityCategory"] = serde_json::json!(30);
        request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(193501);
        request["skillData"][0]["ruinTriggerEffectIds"] = serde_json::json!([193501]);
        request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!([{
            "targetBuffId": "arcana_ruin_stack",
            "stack": 4,
            "damageRatio": [1.0],
            "fixedDamage": [100.0]
        }]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let hit = &profiles.skills[0].hits[0];

        assert!((hit.damage_increase - 0.272).abs() < 1e-9);
        let four_stack = hit.triggers.iter().find_map(|trigger| {
            if let TriggerEffect::DealDamageByTargetBuffStacks { hits_by_stack, .. } = &trigger.effect {
                hits_by_stack.get(3)
            } else { None }
        }).unwrap();
        assert!((four_stack.damage_increase - 0.5264).abs() < 1e-9);
        assert!((hit.crit_chance_bonus - 0.30).abs() < 1e-9);
        assert!(!hit.triggers.iter().any(|trigger| matches!(trigger.effect, TriggerEffect::DamageBonus(_))));
        assert!(hit.triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ConsumeTargetBuff {
                buff_id,
                preserve_chance,
                preserve_required_stacks: 4,
                ..
            } if buff_id == "arcana_ruin_stack" && (*preserve_chance - 0.40).abs() < 1e-9
        )));
    }

    #[test]
    fn sun_cooldown_applies_raw_optimization_mana_leap_and_swiftness() {
        let raw: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/common/backend/ark-passives.json"
        )).unwrap();
        let node = |name: &str, level: u32| {
            let data = raw.as_array().unwrap().iter().find(|node| node["name"] == name).unwrap();
            serde_json::json!({"name":name,"level":level,"effectsByLevel":data["simEffects"]})
        };
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("더 썬")).unwrap();
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19340);
        request["skillData"][0]["skillSlot"] = serde_json::json!("HyperAwakeningTechniques");
        request["skillData"][0]["cooldown"] = serde_json::json!(80);
        request["skillData"][0]["resourceCost"] = serde_json::json!({"name":"Mp","cost":[915]});
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes":[node("끝없는 마나",2)],
            "classNodes":[{"name":"잠재력 해방","level":4,"values":[8]}]
        });
        let baseline = builder::build(&request.to_string()).unwrap();
        assert_eq!(baseline.skills[0].cooldown_ms, 63_296);
        assert!((baseline.skills[0].resource_costs["Mp"] - 732.0).abs() < 1e-9);
        for (level, multiplier) in [(1,0.96),(2,0.92)] {
            request["character"]["arkPassive"]["commonNodes"] =
                serde_json::json!([node("끝없는 마나",2), node("최적화 훈련",level)]);
            let mut profiles = builder::build(&request.to_string()).unwrap();
            // 최적화만 추가한 동일 조건에서 실제 다음 시전까지 확인한다.
            let expected_ms = ((80_000.0 * 0.86 * multiplier) as u32 as f64 * 0.92) as u32;
            assert_eq!(profiles.skills[0].cooldown_ms, expected_ms);
            profiles.stat.swiftness = 1800.0;
            profiles.skills[0].resource_costs.clear(); // 실제 UI처럼 MP 제약을 제외한다.
            let trace = engine::trace_one(&profiles, 57906, 90_000).1;
            let expected_actual = (expected_ms as f64
                * (1.0 - 1800.0 * crate::constants::SWIFTNESS_COOLDOWN_REDUCTION)) as u32;
            assert!((trace.casts[1].time * 1000.0 - expected_actual as f64).abs() < 1e-6);
            println!("최적화 L{level}: 더 썬 다음 시전 {}ms", expected_actual);
        }
        for slot in ["Awakening","SuperAwakening","BasicAttack"] {
            request["skillData"][0]["skillSlot"] = serde_json::json!(slot);
            request["character"]["arkPassive"] = serde_json::json!({
                "commonNodes":[node("최적화 훈련",2)], "classNodes":[]
            });
            assert_eq!(builder::build(&request.to_string()).unwrap().skills[0].cooldown_ms,80_000);
        }
    }

    #[test]
    fn arcana_sun_leap_nodes_apply_raw_timing_mana_damage_and_draw() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("더 썬")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [],
            "classNodes": [
                {"name": "잠재력 해방", "level": 5, "values": [10.0]},
                {"name": "즉각적인 주문", "level": 3, "values": [12.0, 90.0]},
                {"name": "숨겨진 패", "level": 3, "values": [39.0, 100.0]},
                {"name": "폴스 딜", "level": 3, "values": [40.0, 30.0]}
            ]
        });
        request["skillData"][0]["gameSkillId"] = serde_json::json!(19340);
        request["skillData"][0]["skillSlot"] = serde_json::json!("HyperAwakeningTechniques");
        request["skillData"][0]["cooldown"] = serde_json::json!(80.0);
        request["skillData"][0]["resourceCost"] =
            serde_json::json!({"name": "Mp", "cost": [915.0]});
        request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(193402);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let skill = &profiles.skills[0];
        let hit = &skill.hits[0];

        assert_eq!(skill.cooldown_ms, 72_000);
        assert_eq!(skill.cast_times_ms, vec![892]);
        assert!(skill.tags.contains(&SkillTag::CategoryHyper));
        assert!(skill.tags.contains(&SkillTag::CategoryNormal));
        assert!((skill.resource_costs["Mp"] - 91.5).abs() < 1e-9);
        assert!((hit.damage_increase - 0.946).abs() < 1e-9);
        assert!((hit.crit_damage_bonus - 0.30).abs() < 1e-9);
        assert!(hit.triggers.iter().any(|trigger| {
            matches!(trigger.effect, TriggerEffect::DrawCard)
                && (trigger.chance - 1.0).abs() < 1e-9
        }));
    }

    #[test]
    fn arcana_enlightenment_nodes_modify_raw_card_effects() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [],
            "classNodes": [
                {"name": "황제의 칙령", "level": 3, "values": [80.0]},
                {"name": "황후의 계략", "level": 2, "values": [2.0, 2.0]},
                {"name": "황후의 기사", "level": 5, "values": [400.0]},
                {"name": "또 다른 황제", "level": 3, "values": [16.0, 20.0, 40.0]}
            ]
        });
        request["cardData"] = serde_json::json!([
            {"skillId": 19282, "name": "황제", "autoLearn": false, "runtimeEffects": [{
                "kind": "direct_damage", "hitId": "emperor", "name": "황제", "damageRatio": 10.0, "fixedDamage": 100.0
            }]},
            {"skillId": 19288, "name": "황후의 기사", "autoLearn": false, "runtimeEffects": [{
                "kind": "direct_damage", "hitId": "queen", "name": "황후의 기사", "damageRatio": 20.0, "fixedDamage": 200.0
            }]},
            {"skillId": 19281, "name": "도태", "autoLearn": true, "runtimeEffects": [{
                "kind": "self_stat_buff", "buffId": 192810, "durationMs": 4000, "critRatePercent": 100.0, "critDamagePercent": 50.0
            }]},
            {"skillId": 19098, "name": "심판", "autoLearn": true, "runtimeEffects": [{
                "kind": "force_ruin_stack_damage_buff", "buffId": 190980, "durationMs": 4000, "targetBuffKey": "arcana_ruin_stack", "maxStacks": 4
            }]},
            {"skillId": 19280, "name": "로열", "autoLearn": true, "runtimeEffects": []}
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let emperor = &profiles.arcana_card_effects[&19282];
        let queen = &profiles.arcana_card_effects[&19288];
        let cull = &profiles.arcana_card_effects[&19281];
        let judgment = &profiles.arcana_card_effects[&19098];
        let royal = &profiles.arcana_card_effects[&19280];

        assert!(matches!(emperor, TriggerEffect::Sequence(effects) if matches!(
            &effects[0], TriggerEffect::DealRuntimeDamage(hit)
                if (hit.base_damage - 220.0).abs() < 1e-9 && (hit.skill_modifier - 22.0).abs() < 1e-9
        )));
        assert!(matches!(queen, TriggerEffect::Sequence(effects) if matches!(
            &effects[0], TriggerEffect::DealRuntimeDamage(hit)
                if (hit.base_damage - 1000.0).abs() < 1e-9 && (hit.skill_modifier - 100.0).abs() < 1e-9
        )));
        assert!(matches!(cull, TriggerEffect::Sequence(effects) if matches!(
            &effects[0], TriggerEffect::ApplyBuff(buff) if buff.duration_ms == 6000
        )));
        assert!(matches!(judgment, TriggerEffect::Sequence(effects) if matches!(
            &effects[0], TriggerEffect::ApplyBuff(buff) if buff.duration_ms == 6000
        )));
        assert!(matches!(royal, TriggerEffect::Sequence(effects) if matches!(
            &effects[0], TriggerEffect::Chance { chance, effect }
                if (*chance - 0.20).abs() < 1e-9 && matches!(
                    effect.as_ref(), TriggerEffect::ActivateCardEffect(19282)
                )
        )));
    }

    #[test]
    fn celestial_rain_prepared_tripod_effects_reach_skill_hit() {
        let json = base_arcana_request(
            r#"[
                {"name": "급소 타격", "values": [20.0]},
                {"name": "강화된 일격", "values": [30.0]},
                {"name": "파멸의 카드", "values": [25.0]}
            ]"#,
            "null",
            "null",
        );

        let mut request: serde_json::Value =
            serde_json::from_str(&json).expect("request should be valid");
        request["skillData"][0]["hits"][0]["effectId"] = serde_json::json!(191401);
        request["skillData"][0]["hits"][0]["critChanceBonus"] = serde_json::json!(0.20);
        request["skillData"][0]["hits"][0]["damageIncrease"] = serde_json::json!(0.30);
        request["skillData"][0]["ruinTriggerEffectIds"] = serde_json::json!([191401]);
        request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!([{
            "targetBuffId": "arcana_ruin_stack",
            "stack": 1,
            "damageRatio": [0.01],
            "fixedDamage": [100.0]
        }]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let celestial = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "셀레스티얼 레인")
            .expect("Celestial Rain profile should exist");

        assert!((celestial.hits[0].crit_chance_bonus - 0.20).abs() < 1e-9);
        assert!((celestial.hits[0].damage_increase - 0.30).abs() < 1e-9);
        assert_eq!(celestial.hits[0].crit_damage_bonus, 0.0);
        assert!(celestial.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ConsumeTargetBuff { buff_id, .. } if buff_id == "arcana_ruin_stack"
        )));
    }

    #[test]
    fn arcana_quadra_applies_target_ruin_stack_on_first_and_fourth_hit() {
        let profiles = builder::build(&arcana_quadra_request()).expect("build should succeed");
        let quadra = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "쿼드라 엑셀레이트")
            .expect("Quadra Accelerate profile should exist");

        assert_eq!(quadra.category, SkillCategory::Stacked);
        assert!(matches!(
            quadra.hits[0].triggers.first().map(|trigger| &trigger.effect),
            Some(TriggerEffect::ApplyTargetBuffStacks { spec, stacks })
                if spec.id == "arcana_ruin_stack" && *stacks == 1
        ));
        assert!(quadra.hits[1].triggers.is_empty());
        assert!(quadra.hits[2].triggers.is_empty());
        assert!(matches!(
            quadra.hits[3].triggers.first().map(|trigger| &trigger.effect),
            Some(TriggerEffect::ApplyTargetBuffStacks { spec, stacks })
                if spec.id == "arcana_ruin_stack" && *stacks == 1
        ));
    }

    #[test]
    fn arcana_dancing_applies_one_ruin_stack_per_effect_group() {
        let mut request: serde_json::Value = serde_json::from_str(&arcana_quadra_request())
            .expect("request should be valid");
        request["character"]["skills"][0]["name"] =
            serde_json::json!("댄싱 오브 스파인플라워");
        request["skillData"][0]["name"] = serde_json::json!("댄싱 오브 스파인플라워");
        request["skillData"][0]["hits"] = serde_json::json!([
            {"effectId": 192000, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}},
            {"effectId": 192000, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0},
            {"effectId": 192007, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}},
            {"effectId": 192007, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0},
            {"effectId": 192008, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}},
            {"effectId": 192008, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0},
            {"effectId": 192009, "damageRatio": [1.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}}
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let dancing = &profiles.skills[0];
        let trigger_indices: Vec<_> = dancing.hits.iter().enumerate()
            .filter_map(|(index, hit)| (!hit.triggers.is_empty()).then_some(index))
            .collect();

        assert_eq!(dancing.category, SkillCategory::Stacked);
        assert_eq!(trigger_indices, vec![0, 2, 4, 6]);
    }

    #[test]
    fn arcana_back_flush_applies_two_target_ruin_stacks() {
        let profiles = builder::build(&arcana_single_hit_skill_request("백 플러쉬"))
            .expect("build should succeed");
        let back_flush = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "백 플러쉬")
            .expect("Back Flush profile should exist");

        assert_eq!(back_flush.category, SkillCategory::Stacked);
        assert!(matches!(
            back_flush.hits[0].triggers.first().map(|trigger| &trigger.effect),
            Some(TriggerEffect::ApplyTargetBuffStacks { spec, stacks })
                if spec.id == "arcana_ruin_stack" && *stacks == 2
        ));

        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("백 플러쉬"),
        )
        .expect("request should be valid");
        request["character"]["skills"][0]["tripods"] =
            serde_json::json!([{"name": "카드 증가", "values": []}]);
        request["skillData"][0]["hits"][0]["targetBuffStackGain"]["stacks"] =
            serde_json::json!(3);
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(matches!(
            profiles.skills[0].hits[0]
                .triggers
                .first()
                .map(|trigger| &trigger.effect),
            Some(TriggerEffect::ApplyTargetBuffStacks { stacks, .. }) if *stacks == 3
        ));

        request["character"]["skills"][0]["tripods"] =
            serde_json::json!([{"name": "페이크 플립", "values": []}]);
        request["skillData"][0]["identityCategory"] = serde_json::json!(28);
        request["skillData"][0]["hits"][0]["targetBuffStackGain"] = serde_json::Value::Null;
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.skills[0].category, SkillCategory::Normal);
        assert!(profiles.skills[0].hits[0].triggers.is_empty());
    }

    #[test]
    fn arcana_fake_flip_becomes_stacked_and_applies_two_stacks() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("운명의 부름"),
        )
        .expect("request should be valid");
        request["character"]["skills"][0]["tripods"] =
            serde_json::json!([{"name": "페이크 플립", "values": []}]);
        request["skillData"][0]["identityCategory"] = serde_json::json!(29);
        request["skillData"][0]["hits"][0]["targetBuffStackGain"] = serde_json::json!({
            "buffId": "arcana_ruin_stack",
            "stacks": 2,
            "maxStacks": 4,
            "durationMs": 10000
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let fake_flip = &profiles.skills[0];

        assert_eq!(fake_flip.category, SkillCategory::Stacked);
        assert!(fake_flip.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ApplyTargetBuffStacks { spec, stacks }
                if spec.id == "arcana_ruin_stack" && *stacks == 2
        )));
    }

    #[test]
    fn arcana_spiral_edge_applies_ruin_stack_on_both_combo_phases() {
        let profiles = builder::build(&arcana_spiral_edge_request()).expect("build should succeed");
        let spiral = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "스파이럴 엣지")
            .expect("Spiral Edge profile should exist");

        assert_eq!(spiral.category, SkillCategory::Stacked);
        assert_eq!(spiral.hits.len(), 2);
        assert_eq!(spiral.hits[0].phase, 0);
        assert_eq!(spiral.hits[1].phase, 1);
        for hit in &spiral.hits {
            assert!(matches!(
                hit.triggers.first().map(|trigger| &trigger.effect),
                Some(TriggerEffect::ApplyTargetBuffStacks { spec, stacks })
                    if spec.id == "arcana_ruin_stack" && *stacks == 1
            ));
        }
    }

    #[test]
    fn arcana_spiral_edge_ruthless_shot_uses_two_reduced_hits_and_preserves_stacks() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_spiral_edge_request()).expect("request should be valid");
        request["character"]["skills"][0]["tripods"] =
            serde_json::json!([{"name": "무자비한 사격", "values": []}]);
        let original_hits = request["skillData"][0]["hits"]
            .as_array()
            .expect("Spiral Edge hits should be an array")
            .clone();
        let mut hits = vec![];
        for mut hit in original_hits {
            hit["damageRatio"] = serde_json::json!([0.73]);
            hit["fixedDamage"] = serde_json::json!([7.3]);
            let mut second = hit.clone();
            hit["targetBuffStackGain"] = serde_json::Value::Null;
            second["actionDelayMs"] = serde_json::json!(1);
            second["targetBuffStackGain"]["stacks"] = serde_json::json!(2);
            hits.extend([hit, second]);
        }
        request["skillData"][0]["hits"] = serde_json::json!(hits);
        request["aplConfig"] = serde_json::json!(
            "actions:\n  - skill: 스파이럴 엣지\n    conditions:\n      - type: combo_phase\n        skill: 스파이럴 엣지\n        operator: \">=\"\n        value: 1\n  - skill: 스파이럴 엣지\n"
        );

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let spiral = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "스파이럴 엣지")
            .expect("Spiral Edge profile should exist");

        assert_eq!(spiral.hits.len(), 4);
        for hit in &spiral.hits {
            assert!((hit.skill_modifier - 0.73).abs() < 1e-9);
            assert!((hit.base_damage - 7.3).abs() < 1e-9);
        }
        for phase in [0, 1] {
            assert!((spiral.hits.iter().filter(|hit| hit.phase == phase).map(|hit| hit.skill_modifier).sum::<f64>() - 1.46).abs() < 1e-9);
            assert_eq!(spiral.hits.iter().filter(|hit| hit.phase == phase && matches!(
                hit.triggers.first().map(|trigger| &trigger.effect),
                Some(TriggerEffect::ApplyTargetBuffStacks { spec, stacks })
                    if spec.id == "arcana_ruin_stack" && *stacks == 2
            )).count(), 1);
        }

        let (_result, trace) = engine::trace_one(&profiles, 1, 1_250);
        let cast_stacks: Vec<u32> = trace
            .casts
            .iter()
            .filter(|cast| cast.skill_name == "스파이럴 엣지")
            .map(|cast| {
                cast.target_debuff_details_after_hit
                    .iter()
                    .find(|debuff| debuff.id == "arcana_ruin_stack")
                    .map(|debuff| debuff.stacks)
                    .unwrap_or(0)
            })
            .collect();

        assert_eq!(cast_stacks, vec![2, 4]);
    }

    #[test]
    fn arcana_manual_phase_dataset_builds_and_traces_expected_phases() {
        let dataset: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-phase-test-dataset.json"
        ))
        .expect("manual phase dataset should be valid json");

        let cases = dataset["cases"]
            .as_array()
            .expect("manual phase dataset should contain cases");

        for case in cases {
            let case_id = case["id"].as_str().unwrap_or("<unknown>");
            let request = serde_json::to_string(&case["request"])
                .unwrap_or_else(|_| panic!("{case_id}: request should serialize"));
            let expect = &case["expect"];
            let skill_name = expect["skill"]
                .as_str()
                .unwrap_or_else(|| panic!("{case_id}: expected skill name is required"));
            let expected_type = expect["skillType"]
                .as_str()
                .unwrap_or_else(|| panic!("{case_id}: expected skill type is required"));
            let expected_last_phase = expect["lastPhase"]
                .as_u64()
                .unwrap_or_else(|| panic!("{case_id}: expected lastPhase is required"))
                as u32;
            let expected_hit_phases: Vec<u32> = expect["hitPhases"]
                .as_array()
                .unwrap_or_else(|| panic!("{case_id}: expected hitPhases is required"))
                .iter()
                .map(|value| value.as_u64().unwrap() as u32)
                .collect();

            let profiles = builder::build(&request)
                .unwrap_or_else(|err| panic!("{case_id}: build should succeed: {err}"));
            let skill = profiles
                .skills
                .iter()
                .find(|skill| skill.name == skill_name)
                .unwrap_or_else(|| panic!("{case_id}: expected skill profile should exist"));

            match (&skill.skill_type, expected_type) {
                (SkillType::Combo { last_phase, .. }, "Combo")
                | (SkillType::Chain { last_phase, .. }, "Chain") => {
                    assert_eq!(
                        *last_phase, expected_last_phase,
                        "{case_id}: last phase mismatch"
                    );
                }
                (SkillType::Normal, "Normal") => {}
                _ => panic!("{case_id}: unexpected skill type {:?}", skill.skill_type),
            }

            let hit_phases: Vec<u32> = skill.hits.iter().map(|hit| hit.phase).collect();
            assert_eq!(
                hit_phases, expected_hit_phases,
                "{case_id}: hit phases mismatch"
            );

            let duration_ms = expect["durationMs"]
                .as_u64()
                .unwrap_or_else(|| panic!("{case_id}: expected durationMs is required"))
                as u32;
            let min_casts = expect["minCasts"]
                .as_u64()
                .unwrap_or_else(|| panic!("{case_id}: expected minCasts is required"))
                as usize;
            let expected_damage_events = expect["damageEvents"]
                .as_u64()
                .unwrap_or_else(|| panic!("{case_id}: expected damageEvents is required"))
                as usize;

            let (_result, trace) = engine::trace_one(&profiles, 1, duration_ms);
            let skill_casts = trace
                .casts
                .iter()
                .filter(|cast| cast.skill_name == skill_name)
                .count();
            let skill_damage_events = trace
                .damage_events
                .iter()
                .filter(|event| event.skill_name == skill_name)
                .count();

            assert!(
                skill_casts >= min_casts,
                "{case_id}: expected at least {min_casts} casts, got {skill_casts}"
            );
            assert_eq!(
                skill_damage_events, expected_damage_events,
                "{case_id}: damage event count mismatch"
            );
        }
    }

    #[test]
    fn apl_can_explicitly_continue_combo_before_cooldown_starts() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "리턴", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 리턴\n    conditions:\n      - type: combo_phase\n        skill: 리턴\n        operator: \">=\"\n        value: 1\n  - skill: 리턴\n",
            "skillData": [
                {
                    "name": "리턴",
                    "skillControlType": "Combo",
                    "skillSlot": "Normal",
                    "maxPhase": 2,
                    "cooldown": 12.0,
                    "castTimesMs": [100, 100],
                    "hits": [
                        {"damageRatio": [0.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [20.0], "phase": 1, "identityGain": null}
                    ],
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 12_250);
        let cast_times: Vec<f64> = trace
            .casts
            .iter()
            .filter(|cast| cast.skill_name == "리턴")
            .map(|cast| cast.time)
            .collect();

        assert_eq!(cast_times, vec![0.0, 0.1, 12.1, 12.2]);
    }

    #[test]
    fn expired_combo_restarts_from_first_phase() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "리턴", "level": 1, "rune": null, "tripods": []},
                    {"name": "대기", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [], "arkPassive": null, "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 리턴\n    conditions:\n      - type: combo_phase\n        skill: 리턴\n        operator: \"==\"\n        value: 0\n  - skill: 대기\n",
            "skillData": [
                {
                    "name": "리턴", "skillControlType": "Combo", "skillSlot": "Normal",
                    "maxPhase": 2, "cooldown": 12.0, "castTimesMs": [100, 100],
                    "hits": [
                        {"damageRatio": [0.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [20.0], "phase": 1, "identityGain": null}
                    ],
                    "resourceCost": null, "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                },
                {
                    "name": "대기", "skillControlType": "Normal", "skillSlot": "Normal",
                    "cooldown": 10.0, "castTimesMs": [2500],
                    "hits": [], "resourceCost": null, "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 2_700);
        let damages: Vec<f64> = trace
            .damage_events
            .iter()
            .filter(|event| event.skill_name == "리턴")
            .map(|event| event.result_damage)
            .collect();

        assert_eq!(damages, vec![10.0, 10.0]);
    }

    #[test]
    fn arcana_empress_presets_keep_rotating_for_three_minutes() {
        let names = [
            "스트림 오브 엣지",
            "스크래치 딜러",
            "스파이럴 엣지",
            "운명의 부름",
            "더 데빌",
            "셀레스티얼 레인",
            "시크릿 가든",
            "포 카드",
            "세렌디피티",
        ];
        let character_skills = names
            .iter()
            .map(|name| serde_json::json!({"name": name, "level": 1, "tripods": []}))
            .collect::<Vec<_>>();
        let skill_data = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let effect_id = 900_000 + index as u32;
                let mut hit = serde_json::json!({
                    "effectId": effect_id, "damageRatio": [0.0], "fixedDamage": [1.0],
                    "phase": 0, "identityGain": {"name": "CardGauge", "value": 500.0}
                });
                if ["스트림 오브 엣지", "스파이럴 엣지"].contains(name) {
                    hit["targetBuffStackGain"] = serde_json::json!({
                        "buffId": "arcana_ruin_stack", "stacks": 2,
                        "maxStacks": 4, "durationMs": 10000
                    });
                }
                let mut skill = serde_json::json!({
                    "name": name, "skillControlType": "Normal", "skillSlot": "Normal",
                    "cooldown": 1.0, "castTimesMs": [100], "hits": [hit],
                    "resourceCost": null, "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                });
                if *name == "더 데빌" {
                    skill["skillSlot"] = serde_json::json!("HyperAwakeningTechniques");
                }
                if *name == "스크래치 딜러" {
                    skill["skillControlType"] = serde_json::json!("Combo");
                    skill["maxPhase"] = serde_json::json!(3);
                    skill["castTimesMs"] = serde_json::json!([100, 100, 100]);
                    skill["hits"] = serde_json::json!([
                        {
                            "effectId": effect_id, "damageRatio": [0.0], "fixedDamage": [1.0],
                            "phase": 0, "targetBuffStackGain": {
                                "buffId": "arcana_ruin_stack", "stacks": 1,
                                "maxStacks": 4, "durationMs": 10000
                            }
                        },
                        {
                            "effectId": effect_id, "damageRatio": [0.0], "fixedDamage": [1.0],
                            "phase": 1, "targetBuffStackGain": {
                                "buffId": "arcana_ruin_stack", "stacks": 1,
                                "maxStacks": 4, "durationMs": 10000
                            }
                        }
                    ]);
                }
                if ["더 데빌", "셀레스티얼 레인", "시크릿 가든", "포 카드", "세렌디피티"]
                    .contains(name)
                {
                    skill["ruinTriggerEffectIds"] = serde_json::json!([effect_id]);
                    skill["runtimeDamageByTargetBuffStacks"] = serde_json::json!([{
                        "targetBuffId": "arcana_ruin_stack", "stack": 4,
                        "damageRatio": [0.0], "fixedDamage": [100.0]
                    }]);
                }
                skill
            })
            .collect::<Vec<_>>();
        let request = serde_json::json!({
            "character": {
                "name": "empress_rotation", "className": "아르카나",
                "stats": {"maxhp": 100000}, "skills": character_skills,
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [], "arkPassive": null, "arkGrids": null,
                "arkPassiveKarma": null
            },
            "skillData": skill_data
        });
        for (preset, apl) in [
            (
                "인콤스",
                include_str!("../skill-data/arcana/backend/apl/BluntThornStream.yaml"),
            ),
            (
                "인풀마",
                include_str!("../skill-data/arcana/backend/apl/BluntThornStreamInpulma.yaml"),
            ),
        ] {
            let mut request = request.clone();
            request["aplConfig"] = serde_json::json!(apl);
            request["cardData"] = serde_json::from_str::<serde_json::Value>(include_str!(
                "../skill-data/arcana/backend/cards.json"
            ))
            .unwrap()["cards"]
                .clone();
            request["buffData"] = serde_json::from_str::<serde_json::Value>(include_str!(
                "../skill-data/arcana/backend/buffs.json"
            ))
            .unwrap()["buffs"]
                .clone();

            let profiles = builder::build(&request.to_string()).expect("preset should build");
            let (result, trace) = engine::trace_one(&profiles, 1, 180_000);
            let stacked_casts = trace
                .casts
                .iter()
                .filter(|cast| {
                    ["스트림 오브 엣지", "스크래치 딜러", "스파이럴 엣지"]
                        .contains(&cast.skill_name.as_str())
                })
                .count();
            let ruin_hits = trace
                .damage_events
                .iter()
                .filter(|event| event.damage_source == "target_buff_stacks:arcana_ruin_stack:4")
                .count();

            assert!(stacked_casts > 2);
            assert!(ruin_hits > 2);
            assert_eq!(
                trace
                    .casts
                    .iter()
                    .take(5)
                    .map(|cast| cast.skill_name.as_str())
                    .collect::<Vec<_>>(),
                ["스트림 오브 엣지", "스크래치 딜러", "스크래치 딜러", "운명의 부름", "더 데빌"],
                "{preset}: 기본 사이클 순서"
            );
            let mut fake_flip_request = request.clone();
            fake_flip_request["character"]["skills"][3]["tripods"] =
                serde_json::json!([{"name": "페이크 플립"}]);
            fake_flip_request["skillData"][3]["hits"][0]["targetBuffStackGain"] =
                serde_json::json!({
                    "buffId": "arcana_ruin_stack", "stacks": 2,
                    "maxStacks": 4, "durationMs": 10000
                });
            let fake_flip_profiles = builder::build(&fake_flip_request.to_string()).unwrap();
            let (_, fake_flip_trace) = engine::trace_one(&fake_flip_profiles, 1, 8_000);
            assert_eq!(
                fake_flip_trace
                    .casts
                    .iter()
                    .take(3)
                    .map(|cast| cast.skill_name.as_str())
                    .collect::<Vec<_>>(),
                ["스트림 오브 엣지", "운명의 부름", "더 데빌"],
                "{preset}: 페이크 플립 2스택을 스택 생성에 사용"
            );
            assert!(
                !trace.casts.windows(3).any(|casts| casts.iter().all(|cast| cast.skill_name == "스크래치 딜러")),
                "{preset}: 스크래치 딜러 3번째 입력"
            );
            assert!(
                trace.casts.last().is_some_and(|cast| cast.time >= 170.0),
                "{preset}: 스킬 시전 정체: {:?}",
                trace.casts.last()
            );
            assert!(
                trace.card_uses.last().is_some_and(|card| card.time >= 150.0),
                "{preset}: 카드 소비 정체: {:?}",
                trace.card_uses.last()
            );
            assert!(result.total_damage.is_finite() && result.total_damage > 0.0);
        }
    }

    #[test]
    fn delayed_evoke_hit_keeps_its_recast_id_after_another_skill() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("이보크")).unwrap();
        request["skillData"][0]["skillControlType"] = serde_json::json!("Chain");
        request["skillData"][0]["maxPhase"] = serde_json::json!(2);
        request["skillData"][0]["phaseTimeoutMs"] = serde_json::json!(10000);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([100, 0]);
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"][0]["phase"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["fixedDelayMs"] = serde_json::json!(2000);
        let mut other = request["skillData"][0].clone();
        other["name"] = serde_json::json!("리턴");
        other["skillControlType"] = serde_json::json!("Normal");
        other["maxPhase"] = serde_json::json!(1);
        other["castTimesMs"] = serde_json::json!([100]);
        other["hits"][0]["phase"] = serde_json::json!(0);
        other["hits"][0]["fixedDelayMs"] = serde_json::json!(0);
        request["skillData"].as_array_mut().unwrap().push(other);
        request["character"]["skills"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "리턴", "level": 1, "rune": null, "tripods": []
        }));

        let profiles = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&profiles, 1, 3000).1;
        let evoke_casts: Vec<_> = trace.casts.iter().filter(|cast| cast.skill_name == "이보크").collect();
        let return_cast = trace.casts.iter().find(|cast| cast.skill_name == "리턴").unwrap();
        let hit = trace.damage_events.iter().find(|event| event.skill_name == "이보크").unwrap();

        assert_eq!(evoke_casts.len(), 2);
        assert!(hit.time > return_cast.time);
        assert_eq!(hit.cast_id, Some(evoke_casts[1].cast_id));
        assert_ne!(hit.cast_id, Some(evoke_casts[0].cast_id));
    }

    #[test]
    fn arcana_emperor_preset_recasts_evoke_after_setup() {
        let names = [
            "스트림 오브 엣지", "이보크", "리턴", "다크 리저렉션", "더 썬",
            "언리미티드 셔플", "댄싱 오브 스파인플라워", "신비한 쇄도", "운명의 부름",
        ];
        let request = serde_json::json!({
            "character": {
                "name": "emperor_rotation", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": names.iter().map(|name| serde_json::json!({
                    "name": name, "level": 1, "tripods": []
                })).collect::<Vec<_>>(),
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [], "arkPassive": null, "arkGrids": null,
                "arkPassiveKarma": null
            },
            "skillData": names.iter().enumerate().map(|(index, name)| {
                let hit = |phase| serde_json::json!({
                    "effectId": 910_000 + index, "phase": phase,
                    "damageRatio": [0.0], "fixedDamage": [1.0],
                    "identityGain": {"name": "CardGauge", "value": 500.0}
                });
                serde_json::json!({
                    "name": name,
                    "skillControlType": if *name == "이보크" { "Chain" } else if *name == "리턴" { "Combo" } else { "Normal" },
                    "skillSlot": if *name == "더 썬" { "HyperAwakeningTechniques" } else { "Normal" },
                    "maxPhase": if *name == "이보크" || *name == "리턴" { 2 } else { 1 },
                    "phaseTimeoutMs": 10000,
                    "cooldown": 10.0, "castTimesMs": [100, 100],
                    "hits": if *name == "이보크" || *name == "리턴" { vec![hit(0), hit(1)] } else { vec![hit(0)] },
                    "resourceCost": null, "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                })
            }).collect::<Vec<_>>(),
            "cardData": serde_json::from_str::<serde_json::Value>(include_str!(
                "../skill-data/arcana/backend/cards.json"
            )).unwrap()["cards"].clone(),
            "aplConfig": include_str!(
                "../skill-data/arcana/backend/apl/EmperorShuffleDance.yaml"
            )
        });
        let profiles = builder::build(&request.to_string()).unwrap();
        let (result, trace) = engine::trace_one(&profiles, 1, 180_000);
        // Fixed seed baseline for cast order, card RNG and damage across refactors.
        assert!((result.total_damage - 210.0).abs() < 1e-9);
        assert_eq!(trace.casts.len(), 205);
        assert_eq!(trace.damage_events.len(), 205);
        assert_eq!(
            trace.card_uses.iter().take(3).map(|card| card.card_name.as_str()).collect::<Vec<_>>(),
            ["부식", "환희", "뒤틀린 운명"]
        );
        assert_eq!(
            trace.casts.iter().take(7).map(|cast| cast.skill_name.as_str()).collect::<Vec<_>>(),
            ["스트림 오브 엣지", "이보크", "리턴", "리턴", "다크 리저렉션", "이보크", "더 썬"]
        );
        assert!(result.total_damage > 0.0);
        assert!(trace.casts.last().is_some_and(|cast| cast.time >= 170.0));
        assert!(trace.card_uses.last().is_some_and(|card| card.time >= 150.0));
    }

    #[test]
    fn return_exposed_target_only_doubles_followup_combo_hits() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [{"name": "리턴", "level": 1, "rune": null, "tripods": []}],
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [], "arkPassive": null, "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 리턴\n    conditions:\n      - type: combo_phase\n        skill: 리턴\n        operator: \">=\"\n        value: 1\n  - skill: 리턴\n",
            "skillData": [{
                "name": "리턴",
                "skillControlType": "Combo",
                "skillSlot": "Normal",
                "maxPhase": 3,
                "cooldown": 12.0,
                "castTimesMs": [100, 100, 100],
                "hits": [
                    {"effectId": 192602, "damageRatio": [0.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null},
                    {"effectId": 192603, "damageRatio": [0.0], "fixedDamage": [20.0], "phase": 1, "identityGain": null},
                    {"effectId": 192608, "damageRatio": [0.0], "fixedDamage": [30.0], "phase": 2, "identityGain": null}
                ],
                "runtimeTargetDamageBonuses": [
                    {"triggerEffectId": 192602, "targetEffectIds": [192603], "buffId": "192610", "durationMs": 2000, "damageIncrease": 1.0},
                    {"triggerEffectId": 192602, "targetEffectIds": [192608], "buffId": "192613", "durationMs": 2000, "damageIncrease": 1.0}
                ],
                "resourceCost": null,
                "identityGain": null,
                "properties": {"attackType": "", "element": ""}
            }]
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (result, trace) = engine::trace_one(&profiles, 1, 350);
        let damages: Vec<f64> = trace.damage_events.iter().map(|event| event.result_damage).collect();

        assert_eq!(damages, vec![10.0, 40.0, 60.0]);
        assert_eq!(result.total_damage, 110.0);
    }

    #[test]
    fn arcana_stacked_skill_applies_ruin_stack_and_ruin_can_preserve_it() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "쿼드라 엑셀레이트", "level": 1, "rune": null, "tripods": []},
                    {"name": "셀레스티얼 레인", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "[\"쿼드라 엑셀레이트\", \"셀레스티얼 레인\"]",
            "skillData": [
                {
                    "name": "쿼드라 엑셀레이트",
                    "skillControlType": "Normal",
                    "skillSlot": "Normal",
                    "cooldown": 10.0,
                    "castTimesMs": [100],
                    "hits": [
                        {"damageRatio": [0.0], "fixedDamage": [1.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [1.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [1.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [1.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null}
                    ],
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                },
                {
                    "name": "셀레스티얼 레인",
                    "skillControlType": "Normal",
                    "skillSlot": "Normal",
                    "cooldown": 10.0,
                    "castTimesMs": [100],
                    "hits": [
                        {"effectId": 191401, "damageRatio": [0.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null}
                    ],
                    "ruinTriggerEffectIds": [191401],
                    "runtimeDamageByTargetBuffStacks": [
                        {"targetBuffId": "arcana_ruin_stack", "stack": 1, "damageRatio": [0.0], "fixedDamage": [100.0]},
                        {"targetBuffId": "arcana_ruin_stack", "stack": 2, "damageRatio": [0.0], "fixedDamage": [200.0]},
                        {"targetBuffId": "arcana_ruin_stack", "stack": 3, "damageRatio": [0.0], "fixedDamage": [300.0]},
                        {"targetBuffId": "arcana_ruin_stack", "stack": 4, "damageRatio": [0.0], "fixedDamage": [400.0]}
                    ],
                    "targetBuffConsumePreserve": {
                        "buffId": "arcana_ruin_stack",
                        "chance": 1.0,
                        "requiredStacks": 2
                    },
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 250);

        assert!(trace.damage_events.iter().any(|event| {
            event.skill_name == "셀레스티얼 레인"
                && event.damage_source == "target_buff_stacks:arcana_ruin_stack:2"
                && (event.result_damage - 200.0).abs() < 1e-9
        }));
        let quadra_cast = trace
            .casts
            .iter()
            .find(|cast| cast.skill_name == "쿼드라 엑셀레이트")
            .expect("Quadra Accelerate cast should be traced");
        assert!(quadra_cast.target_debuff_details.is_empty());
        assert!(quadra_cast.target_debuff_details_after_hit.iter().any(|debuff| {
            debuff.id == "arcana_ruin_stack" && debuff.name == "스택트" && debuff.stacks == 2
        }));
        let celestial_cast = trace
            .casts
            .iter()
            .find(|cast| cast.skill_name == "셀레스티얼 레인")
            .expect("Celestial Rain cast should be traced");
        assert!(celestial_cast.target_debuff_details.iter().any(|debuff| {
            debuff.id == "arcana_ruin_stack" && debuff.stacks == 2
        }));
        assert!(celestial_cast.target_debuff_details_after_hit.iter().any(|debuff| {
            debuff.id == "arcana_ruin_stack" && debuff.stacks == 2
        }));
    }

    #[test]
    fn scratch_dealer_safety_device_applies_both_speed_stats() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "스크래치 딜러", "level": 1, "rune": null, "tripods": [{"name": "안전 장치", "values": []}]},
                    {"name": "후속 스킬", "level": 1, "rune": null, "tripods": []},
                    {"name": "확인 스킬", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [{
                    "name": "돌격대장", "grade": "유물", "level": 4,
                    "featureData": {"grades": [{"grade": 1, "stages": [
                        {"stage": 9, "featureType": 121, "values": [5300]}
                    ]}]}
                }], "arkPassive": null, "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 스크래치 딜러\n  - skill: 후속 스킬\n  - skill: 확인 스킬\n",
            "buffData": [{
                "id": "193206", "name": "안전 장치", "icon": "https://example.com/buff.png",
                "source": "스크래치 딜러 · 안전 장치"
            }],
            "skillData": [
                {
                    "name": "스크래치 딜러", "cooldown": 100.0,
                    "castTimesMs": [1000], "maxStacks": 1,
                    "selfSpeedBuffOnCast": {
                        "buffId": "193206", "durationMs": 5000,
                        "attackSpeedPercent": 19.2, "moveSpeedPercent": 30.0
                    },
                    "hits": [{"damageRatio": [0.0], "fixedDamage": [100.0]}]
                },
                {
                    "name": "후속 스킬", "cooldown": 100.0,
                    "castTimesMs": [1000], "maxStacks": 1,
                    "hits": [{"damageRatio": [0.0], "fixedDamage": [100.0]}]
                },
                {
                    "name": "확인 스킬", "cooldown": 100.0,
                    "castTimesMs": [1000], "maxStacks": 1
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 1900);
        let cast_times: Vec<f64> = trace.casts.iter().map(|cast| cast.time).collect();

        assert_eq!(cast_times, vec![0.0, 1.0, 1.838]);
        let safety_device = trace.casts[1]
            .active_buff_details
            .iter()
            .find(|buff| buff.id == "193206")
            .expect("safety device should be traced");
        assert_eq!(safety_device.name, "안전 장치");
        assert_eq!(safety_device.icon, "https://example.com/buff.png");
        assert_eq!(safety_device.source, "스크래치 딜러 · 안전 장치");
        assert!((trace.damage_events[0]
            .formula
            .movement_speed_damage_multiplier
            - 1.159)
            .abs()
            < 1e-9);
    }

    #[test]
    fn mana_shower_restores_twelve_percent_of_maximum_mp_on_hit() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "백 플러쉬", "level": 1, "rune": null, "tripods": []},
                    {"name": "후속 스킬", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [{
                    "baseStats": {},
                    "polishingEffects": [{"type": "최대 마나", "value": 200, "isPercentage": false}]
                }],
                "bracelet": null, "stone": null, "gems": [], "engravings": [],
                "arkPassive": null, "arkGrids": null, "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 백 플러쉬\n  - skill: 후속 스킬\n",
            "skillData": [
                {
                    "name": "백 플러쉬", "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [200]},
                    "hits": [{
                        "damageRatio": [0.0], "fixedDamage": [1.0],
                        "mpRestorePercent": 0.12
                    }]
                },
                {
                    "name": "후속 스킬", "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [24]},
                    "hits": [{"damageRatio": [0.0], "fixedDamage": [1.0]}]
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 250);

        let cast_names: Vec<&str> = trace.casts.iter().map(|cast| cast.skill_name.as_str()).collect();
        assert_eq!(cast_names, vec!["백 플러쉬", "후속 스킬"]);
    }

    #[test]
    fn resource_cost_waiver_skips_the_cast_cost_once() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "셀레스티얼 레인", "level": 1, "rune": null, "tripods": []},
                    {"name": "후속 스킬", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [{
                    "baseStats": {},
                    "polishingEffects": [{"type": "최대 마나", "value": 200, "isPercentage": false}]
                }],
                "bracelet": null, "stone": null, "gems": [], "engravings": [],
                "arkPassive": null, "arkGrids": null, "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 셀레스티얼 레인\n  - skill: 후속 스킬\n",
            "skillData": [
                {
                    "name": "셀레스티얼 레인", "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [200]},
                    "mpCostWaiverChance": 1.0
                },
                {
                    "name": "후속 스킬", "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [200]}
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 250);

        let cast_names: Vec<&str> = trace.casts.iter().map(|cast| cast.skill_name.as_str()).collect();
        assert_eq!(cast_names, vec!["셀레스티얼 레인", "후속 스킬"]);
    }

    #[test]
    fn empress_grace_refunds_only_mp_paid_by_that_ruin_cast() {
        let request = |waiver: f64| serde_json::json!({
            "character": {
                "name": "test_arcana", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "셀레스티얼 레인", "level": 1, "rune": null, "tripods": []},
                    {"name": "마나 소진", "level": 1, "rune": null, "tripods": []},
                    {"name": "환급 확인", "level": 1, "rune": null, "tripods": []}
                ],
                "equipments": [],
                "accessories": [{
                    "baseStats": {},
                    "polishingEffects": [{"type": "최대 마나", "value": 200, "isPercentage": false}]
                }],
                "bracelet": null, "stone": null, "gems": [], "engravings": [],
                "arkPassive": {"commonNodes": [], "classNodes": [
                    {"name": "황후의 은총", "level": 3, "values": [50.0]}
                ]},
                "arkGrids": null, "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 셀레스티얼 레인\n  - skill: 마나 소진\n  - skill: 환급 확인\n",
            "skillData": [
                {
                    "name": "셀레스티얼 레인", "identityCategory": 30,
                    "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [200]},
                    "mpCostWaiverChance": waiver,
                    "ruinTriggerEffectIds": [1],
                    "runtimeDamageByTargetBuffStacks": [{
                        "targetBuffId": "arcana_ruin_stack", "stack": 1,
                        "damageRatio": [0.0], "fixedDamage": [1.0]
                    }],
                    "hits": [{
                        "effectId": 1, "actionDelayMs": 150,
                        "damageRatio": [0.0], "fixedDamage": [1.0]
                    }]
                },
                {
                    "name": "마나 소진", "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [200]}
                },
                {
                    "name": "환급 확인", "cooldown": 100.0, "castTimesMs": [100],
                    "resourceCost": {"name": "Mp", "cost": [100]}
                }
            ]
        });

        let paid = builder::build(&request(0.0).to_string()).unwrap();
        assert!(paid.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            trigger.effect,
            TriggerEffect::RefundCastMp { percent } if (percent - 0.5).abs() < 1e-9
        )));
        let (_, paid_trace) = engine::trace_one(&paid, 1, 250);
        assert_eq!(
            paid_trace.casts.iter().map(|cast| cast.skill_name.as_str()).collect::<Vec<_>>(),
            vec!["셀레스티얼 레인", "환급 확인"]
        );

        let waived = builder::build(&request(1.0).to_string()).unwrap();
        let (_, waived_trace) = engine::trace_one(&waived, 1, 250);
        assert_eq!(
            waived_trace.casts.iter().map(|cast| cast.skill_name.as_str()).collect::<Vec<_>>(),
            vec!["셀레스티얼 레인", "마나 소진"]
        );
    }

    #[test]
    fn arcana_scratch_dealer_applies_or_sets_stacks_once_per_combo_phase() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana",
                "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "스크래치 딜러", "level": 1, "rune": null, "tripods": [{"name": "연속 공격", "values": []}]}
                ],
                "equipments": [],
                "accessories": [],
                "bracelet": null,
                "stone": null,
                "gems": [],
                "engravings": [],
                "arkPassive": null,
                "arkGrids": null,
                "arkPassiveKarma": null
            },
            "aplConfig": "actions:\n  - skill: 스크래치 딜러\n    conditions:\n      - type: combo_phase\n        skill: 스크래치 딜러\n        operator: \">=\"\n        value: 1\n  - skill: 스크래치 딜러\n",
            "skillData": [
                {
                    "name": "스크래치 딜러",
                    "skillControlType": "Combo",
                    "skillSlot": "Normal",
                    "maxPhase": 3,
                    "cooldown": 10.0,
                    "castTimesMs": [100, 100, 100],
                    "hits": [
                        {"damageRatio": [0.0], "fixedDamage": [10.0], "phase": 0, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [10.0], "phase": 0, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null},
                        {"damageRatio": [0.0], "fixedDamage": [20.0], "phase": 1, "targetBuffStackGain": {"buffId": "arcana_ruin_stack", "stacks": 1, "maxStacks": 4, "durationMs": 10000}, "identityGain": null},
                        {
                            "damageRatio": [0.0],
                            "fixedDamage": [30.0],
                            "phase": 2,
                            "targetBuffStackSet": {
                                "buffId": "arcana_ruin_stack",
                                "stacks": 2,
                                "maxStacks": 4,
                                "durationMs": 10000
                            },
                            "identityGain": null
                        }
                    ],
                    "resourceCost": null,
                    "identityGain": null,
                    "properties": {"attackType": "", "element": ""}
                }
            ]
        });
        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 250);
        let scratch_cast_stacks: Vec<u32> = trace
            .casts
            .iter()
            .filter(|cast| cast.skill_name == "스크래치 딜러")
            .map(|cast| {
                cast.target_debuff_details_after_hit
                    .iter()
                    .find(|debuff| debuff.id == "arcana_ruin_stack")
                    .map(|debuff| debuff.stacks)
                    .unwrap_or(0)
            })
            .collect();

        assert_eq!(scratch_cast_stacks, vec![1, 2, 2]);
    }

    #[test]
    fn runtime_damage_by_target_buff_stacks_is_recorded_as_skill_damage() {
        let stack_buff = BuffSpec {
            id: "arcana_ruin_stack".to_string(),
            effects: HashMap::new(),
            max_stacks: 4,
            stack_type: StackType::Refresh,
            duration_ms: 10_000,
        };
        let stack_skill = SkillProfile {
            skill_id: 0,
            name: "stack".to_string(),
            skill_type: SkillType::Normal,
            category: SkillCategory::Stacked,
            slot: SkillSlot::Normal,
            tags: vec![SkillTag::CategoryStacked],
            cooldown_ms: 100_000,
            cast_times_ms: vec![1000],
            max_uses: 0,
            max_stacks: 1,
            charge_recovery_ms: 0,
            resource_costs: HashMap::new(),
            free_mana_phases: Vec::new(),
            source_damage_multiplier: 1.0,
            extra_mp_cost_ratio: 0.0,
            mp_cost_waiver_chance: 0.0,
            resource_gains: HashMap::new(),
            cast_buff_damage_bonuses: Vec::new(),
            cast_buff_clock_multipliers: Vec::new(),
        cast_buff_stack_damage_bonuses: Vec::new(),
            cast_resource_damage_bonuses: Vec::new(),
            buff_damage_bonuses: Vec::new(),
            buff_crit_damage_bonuses: Vec::new(),
            cast_resource_scaled_damage_bonuses: Vec::new(),
            cast_buff_crit_rate_bonuses: Vec::new(),
            cast_resource_crit_rate_bonuses: Vec::new(),
            cast_buff_back_attack_id: None,
            back_attack_variant: None,
            evolution_damage_bonuses: Vec::new(),
            timed_effects: Vec::new(),
            on_end_if_hit: Vec::new(),
            hits: vec![SkillHit {
                effect_id: 0,
                hit_id: "stack_hit".to_string(),
                name: "스택 타격".to_string(),
                base_damage: 0.0,
                skill_modifier: 0.0,
                action_delay_ms: 0,
                fixed_delay_ms: 0,
                counter_attack: false,
                phase: 0,
                crit_chance_bonus: 0.0,
                crit_damage_bonus: 0.0,
                defense_ignore: 0.0,
                defense_ignore_chance: 0.0,
                damage_increase: 0.0,
                stagger: 0.0,
                destruction: 0,
                use_snapshot: false,
                triggers: vec![HitTrigger {
                    on: HitTriggerOn::OnHit,
                    effect: TriggerEffect::ApplyTargetBuffStacks {
                        spec: stack_buff,
                        stacks: 2,
                    },
                    chance: 1.0,
                }],
            }],
        };
        let ruin_skill = SkillProfile {
            skill_id: 1,
            name: "ruin".to_string(),
            skill_type: SkillType::Normal,
            category: SkillCategory::Ruin,
            slot: SkillSlot::Normal,
            tags: vec![SkillTag::CategoryRuin],
            cooldown_ms: 100_000,
            cast_times_ms: vec![1000],
            max_uses: 0,
            max_stacks: 1,
            charge_recovery_ms: 0,
            resource_costs: HashMap::new(),
            free_mana_phases: Vec::new(),
            source_damage_multiplier: 1.0,
            extra_mp_cost_ratio: 0.0,
            mp_cost_waiver_chance: 0.0,
            resource_gains: HashMap::new(),
            cast_buff_damage_bonuses: Vec::new(),
            cast_buff_clock_multipliers: Vec::new(),
        cast_buff_stack_damage_bonuses: Vec::new(),
            cast_resource_damage_bonuses: Vec::new(),
            buff_damage_bonuses: Vec::new(),
            buff_crit_damage_bonuses: Vec::new(),
            cast_resource_scaled_damage_bonuses: Vec::new(),
            cast_buff_crit_rate_bonuses: Vec::new(),
            cast_resource_crit_rate_bonuses: Vec::new(),
            cast_buff_back_attack_id: None,
            back_attack_variant: None,
            evolution_damage_bonuses: Vec::new(),
            timed_effects: Vec::new(),
            on_end_if_hit: Vec::new(),
            hits: vec![SkillHit {
                effect_id: 0,
                hit_id: "ruin_trigger".to_string(),
                name: "루인 발동 타격".to_string(),
                base_damage: 0.0,
                skill_modifier: 0.0,
                action_delay_ms: 0,
                fixed_delay_ms: 0,
                counter_attack: false,
                phase: 0,
                crit_chance_bonus: 0.0,
                crit_damage_bonus: 0.0,
                defense_ignore: 0.0,
                defense_ignore_chance: 0.0,
                damage_increase: 0.0,
                stagger: 0.0,
                destruction: 0,
                use_snapshot: false,
                triggers: vec![HitTrigger {
                    on: HitTriggerOn::OnHit,
                    effect: TriggerEffect::DealDamageByTargetBuffStacks {
                        buff_id: "arcana_ruin_stack".to_string(),
                        hits_by_stack: vec![
                            RuntimeDamageSpec {
                                destruction: 0,
                                hit_id: "ruin_damage_stack_1".to_string(),
                                name: "루인 피해 (1스택)".to_string(),
                                base_damage: 100.0,
                                skill_modifier: 0.0,
                                damage_increase: 0.0,
                                crit_chance_bonus: 0.0,
                                crit_damage_bonus: 0.0,
                                random_crit_damage_chance: 0.0,
                                random_crit_damage_bonus: 0.0,
                                defense_ignore: 0.0,
                                defense_ignore_chance: 0.0,
                            },
                            RuntimeDamageSpec {
                                destruction: 0,
                                hit_id: "ruin_damage_stack_2".to_string(),
                                name: "루인 피해 (2스택)".to_string(),
                                base_damage: 250.0,
                                skill_modifier: 0.0,
                                damage_increase: 0.0,
                                crit_chance_bonus: 1.0,
                                crit_damage_bonus: 0.0,
                                random_crit_damage_chance: 1.0,
                                random_crit_damage_bonus: 5.04,
                                defense_ignore: 0.0,
                                defense_ignore_chance: 0.0,
                            },
                        ],
                        forced_stacks_while_buff: None,
                        card_gauge_by_stack: Vec::new(),
                    },
                    chance: 1.0,
                }],
            }],
        };
        let profiles = CharacterProfiles {
            identity_cycle:None,
            identity_trigger_slots:Vec::new(),
            reaper_incoming_damage: vec![],
            name: "runtime_damage_test".to_string(),
            class_name: "아르카나".to_string(),
            reaper_reference: None,
            valkyrie_identity: None,
            stat: StatProfile::default(),
            skills: vec![stack_skill, ruin_skill],
            max_hp: 1000.0,
            max_mp: 0.0,
            target_defense: 0.0,
            global_triggers: Vec::new(),
            apl_order: vec![0, 1],
            apl_actions: Vec::new(),
            card_apl_actions: Vec::new(),
            arcana_card_pool: Vec::new(),
            arcana_card_names: HashMap::new(),
            initial_card_draws: 0,
            arcana_card_effects: HashMap::new(),
            arcana_card_blocking_buffs: HashMap::new(),
            buff_metadata: HashMap::new(),
        };

        let (result, trace) = engine::trace_one(&profiles, 1, 2500);
        let ruin_stat = result.skill_stats.get(&1).expect("ruin skill should hit");
        let ruin_damage = trace
            .damage_events
            .iter()
            .find(|event| event.hit_id == "ruin_damage_stack_2")
            .expect("ruin damage name tag should reach trace");

        assert_eq!(ruin_stat.total_damage, 1760.0);
        assert_eq!(ruin_damage.hit_name, "루인 피해 (2스택)");
    }

    #[test]
    fn trace_one_records_damage_formula_for_each_hit() {
        let mut profiles = builder::build(&arcana_single_hit_skill_request("셀레스티얼 레인"))
            .expect("build should succeed");
        profiles
            .stat
            .insert(StatField::DamageIncrease, "test_damage_source", 0.2);
        let trace = engine::trace_one(&profiles, 1, 1500).1;
        let damage = trace
            .damage_events
            .first()
            .expect("trace should record a damage event");

        assert_eq!(damage.skill_name, "셀레스티얼 레인");
        assert_eq!(damage.hit_index, 0);
        assert_eq!(damage.formula.base_damage, 10.0);
        assert_eq!(damage.formula.base_term, 10.0);
        assert_eq!(damage.result_damage, 12.0);
        assert!(damage.formula.factors.iter().any(|factor| {
            factor.name == "damageIncrease"
                && (factor.value - 1.2).abs() < 1e-9
                && factor.sources.iter().any(|source| {
                    source.source == "test_damage_source" && (source.value - 0.2).abs() < 1e-9
                })
        }));
    }

    #[test]
    fn destiny_raw_level_14_coefficients_reach_damage_trace() {
        // skill-data/arcana/backend/skills.json: 191801, 191803 at skill level 14.
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"] = serde_json::json!([
            {"hitId": "191801", "hitName": "첫 타격", "damageRatio": [2.202], "fixedDamage": [331.0], "phase": 0},
            {"hitId": "191803", "hitName": "마지막 타격", "damageRatio": [3.302], "fixedDamage": [494.5], "phase": 0}
        ]);
        // The compact fixture maps level-14 raw values to its sole skill level.

        let mut profiles = builder::build(&request.to_string()).unwrap();
        profiles.stat.base_attack_power = 1000.0;
        let (result, trace) = engine::trace_one(&profiles, 1, 1000);
        assert_eq!(trace.damage_events.len(), 2);
        assert_eq!(trace.damage_events[0].hit_id, "191801");
        assert_eq!(trace.damage_events[1].hit_id, "191803");
        assert!((trace.damage_events[0].formula.base_term - 2533.0).abs() < 1e-9);
        assert!((trace.damage_events[1].formula.base_term - 3796.5).abs() < 1e-9);
        let damage_sum: f64 = trace.damage_events.iter().map(|hit| hit.result_damage).sum();
        assert!((result.total_damage - damage_sum).abs() < 1e-9);
        assert!((result.total_damage - 6329.5).abs() < 1e-9);
    }

    #[test]
    fn sample_arcana_equipment_uses_raw_rows_in_damage_trace() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        // skill-data/arcana/backend/equipment.json: sample's seven 1800/25 rows.
        request["equipmentTables"] = serde_json::json!({
            "운명의 전율 마법 덱": {"무기": [{"itemLevel": 1800, "weaponAttack": 241367}]},
            "운명의 전율 머리장식": {"투구": [{"itemLevel": 1800, "mainStat": 139346, "vitality": 12405}]},
            "운명의 전율 상의": {"상의": [{"itemLevel": 1800, "mainStat": 111477, "vitality": 16540}]},
            "운명의 전율 하의": {"하의": [{"itemLevel": 1800, "mainStat": 120435, "vitality": 14059}]},
            "운명의 전율 장갑": {"장갑": [{"itemLevel": 1800, "mainStat": 167216, "vitality": 8270}]},
            "운명의 전율 어깨장식": {"어깨": [{"itemLevel": 1800, "mainStat": 148304, "vitality": 10751}]},
            "운명의 전율 완갑": {"완갑": [{"refinementLevel": 25, "weaponAttack": 22940, "mainStat": 73710, "vitality": 6414, "baseAttackPowerPercent": 3.0}]}
        });
        request["character"]["equipments"] = serde_json::json!([
            {"type": "무기", "setName": "운명의 전율 마법 덱", "itemLevel": 1800, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100},
            {"type": "투구", "setName": "운명의 전율 머리장식", "itemLevel": 1800, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100},
            {"type": "상의", "setName": "운명의 전율 상의", "itemLevel": 1800, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100},
            {"type": "하의", "setName": "운명의 전율 하의", "itemLevel": 1800, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100},
            {"type": "장갑", "setName": "운명의 전율 장갑", "itemLevel": 1800, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100},
            {"type": "어깨", "setName": "운명의 전율 어깨장식", "itemLevel": 1800, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100},
            {"type": "완갑", "setName": "운명의 전율 완갑", "itemLevel": 0, "refinementLevel": 25, "advancedRefinementLevel": 0, "quality": 100}
        ]);
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"][0]["damageRatio"] = serde_json::json!([2.202]);
        request["skillData"][0]["hits"][0]["fixedDamage"] = serde_json::json!([331.0]);

        let profiles = builder::build(&request.to_string()).unwrap();
        let (result, trace) = engine::trace_one(&profiles, 1, 1000);
        assert_eq!(trace.damage_events.len(), 1);
        assert!((trace.damage_events[0].formula.attack_power - 188522.03319355645).abs() < 1e-6);
        assert_eq!(result.total_damage, trace.damage_events[0].result_damage);
        assert!((result.total_damage - 540093.4722198747).abs() < 1e-6);
    }

    #[test]
    fn damage_gem_is_independent_of_tripod_representation_and_ruin_rows() {
        let mut results = Vec::new();
        for folded_into_coefficient in [false, true] {
            let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
            request["skillData"][0]["hits"][0]["fixedDamage"] = serde_json::json!([if folded_into_coefficient { 200.0 } else { 100.0 }]);
            request["skillData"][0]["hits"][0]["damageRatio"] = serde_json::json!([0.0]);
            request["skillData"][0]["hits"][0]["damageIncrease"] = serde_json::json!(if folded_into_coefficient { 0.0 } else { 1.0 });
            request["skillData"][0]["ruinTriggerEffectIds"] = serde_json::json!([0]);
            request["skillData"][0]["runtimeDamageByTargetBuffStacks"] = serde_json::json!((1..=4).map(|stack| serde_json::json!({
                "stack":stack, "targetBuffId":"arcana_ruin_stack", "damageRatio":[0.0], "fixedDamage":[100.0], "damageIncrease":1.0
            })).collect::<Vec<_>>());
            let without = builder::build(&request.to_string()).unwrap();
            request["character"]["gems"] = serde_json::json!([{"type":"멸화","level":10,"skillName":"셀레스티얼 레인","skillEffect":"피해 40% 증가"}]);
            let with = builder::build(&request.to_string()).unwrap();
            let before = engine::trace_one(&without, 1, 1000).1.damage_events[0].result_damage;
            let after = engine::trace_one(&with, 1, 1000).1.damage_events[0].result_damage;
            assert!((after / before - 1.4).abs() < 1e-12);
            let rows = with.skills[0].hits[0].triggers.iter().find_map(|t| match &t.effect {
                TriggerEffect::DealDamageByTargetBuffStacks { hits_by_stack, .. } => Some(hits_by_stack), _ => None,
            }).unwrap();
            assert!(rows.iter().all(|r| (1.0 + r.damage_increase - 2.8).abs() < 1e-12));
            results.push(after);
        }
        assert!((results[0] - results[1]).abs() < 1e-12);
    }

    #[test]
    fn frontend_arcana_sample_request_has_a_fixed_seed_baseline() {
        let request = include_str!("../fixtures/arcana-sample-request.json");
        let profiles = builder::build(request).expect("UI sample request should build");
        assert_eq!(profiles.skills.len(), 9);
        assert_eq!(profiles.arcana_card_pool.len(), 14);
        let (result, trace) = engine::trace_one(&profiles, 1, 180_000);
        assert!((result.total_damage - 575563125.9060318).abs() < 1e-4);
        assert_eq!(trace.casts.len(), 116);
        assert_eq!(trace.damage_events.len(), 470);
        assert_eq!(trace.card_uses.len(), 5);
    }

    #[test]
    fn frontend_arcana_representative_build_has_a_fixed_seed_baseline() {
        let request = include_str!("../fixtures/arcana-representative-request.json");
        let profiles = builder::build(request).expect("selected raw build should prepare");
        let (result, trace) = engine::trace_one(&profiles, 1, 180_000);
        assert_eq!(profiles.skills.len(), 9);
        assert!((profiles.stat.sum(StatField::TargetDamageIncrease) - 0.2225).abs() < 1e-9);
        assert!((result.total_damage - 857820854.4680473).abs() < 1e-4);
        assert_eq!(trace.casts.len(), 128);
        assert_eq!(trace.damage_events.len(), 457);
        assert_eq!(trace.card_uses.len(), 8);
    }

    #[test]
    fn representative_raw_engraving_and_grid_gem_reach_damage_trace() {
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let selected = builder::build(&request.to_string()).unwrap();
        let selected_trace = engine::trace_one(&selected, 1, 10_000).1;
        let selected_hit = &selected_trace.damage_events[0];

        let mut no_gem = request.clone();
        no_gem["character"]["arkGrids"]["gems"] = serde_json::json!([]);
        let no_gem = builder::build(&no_gem.to_string()).unwrap();
        let no_gem_trace = engine::trace_one(&no_gem, 1, 10_000).1;
        assert!(
            (selected.stat.sum(StatField::AttackPowerMul)
                - no_gem.stat.sum(StatField::AttackPowerMul)
                - 0.0007)
                .abs()
                < 1e-9
        );
        assert_eq!(selected_hit.hit_id, no_gem_trace.damage_events[0].hit_id);
        assert!(
            selected_hit.formula.attack_power > no_gem_trace.damage_events[0].formula.attack_power
        );
        assert!(selected_hit.result_damage > no_gem_trace.damage_events[0].result_damage);

        let mut no_engraving = request;
        no_engraving["character"]["engravings"] = serde_json::json!([]);
        let no_engraving = builder::build(&no_engraving.to_string()).unwrap();
        let no_engraving_trace = engine::trace_one(&no_engraving, 1, 10_000).1;
        assert!(
            (selected.stat.sum(StatField::TargetDamageIncrease)
                - no_engraving.stat.sum(StatField::TargetDamageIncrease)
                - 0.2025)
                .abs()
                < 1e-9
        );
        assert_eq!(
            selected_hit.hit_id,
            no_engraving_trace.damage_events[0].hit_id
        );
        assert!(selected_hit.result_damage > no_engraving_trace.damage_events[0].result_damage);
        let sources: Vec<&str> = selected_hit
            .formula
            .factors
            .iter()
            .flat_map(|factor| factor.sources.iter().map(|source| source.source.as_str()))
            .collect();
        assert!(sources.contains(&"ark_grid:gem:1:L2"));
        assert!(sources.contains(&"engraving:원한:L3"));
    }

    #[test]
    fn representative_damage_gem_and_infinity_deck_reach_ruin_trace() {
        fn rain_hit<'a>(
            trace: &'a crate::constants::TraceData,
            hit_id: &str,
        ) -> &'a crate::constants::DamageTraceEvent {
            trace
                .damage_events
                .iter()
                .find(|hit| hit.skill_name == "셀레스티얼 레인" && hit.hit_id == hit_id)
                .unwrap()
        }
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let trace = |request: &serde_json::Value| {
            engine::trace_one(&builder::build(&request.to_string()).unwrap(), 1, 20_000).1
        };
        let selected = trace(&request);

        let mut no_gem = request.clone();
        no_gem["character"]["gems"]
            .as_array_mut()
            .unwrap()
            .retain(|gem| gem["skillName"] != "셀레스티얼 레인" || gem["type"] != "겁화");
        let without_gem = trace(&no_gem);
        assert!(
            rain_hit(&selected, "card_drop_hit").result_damage
                > rain_hit(&without_gem, "card_drop_hit").result_damage
        );
        assert!(
            (rain_hit(&selected, "ruin_damage_stack_4")
                .formula
                .skill_damage_multiplier
                / rain_hit(&without_gem, "ruin_damage_stack_4")
                    .formula
                    .skill_damage_multiplier
                - 1.44)
                .abs()
                < 1e-9
        );

        let mut no_core = request;
        no_core["character"]["arkGrids"]["classCores"] = serde_json::json!([]);
        let without_core = trace(&no_core);
        assert!(
            (rain_hit(&selected, "ruin_damage_stack_4").result_damage
                / rain_hit(&without_core, "ruin_damage_stack_4").result_damage
                - 1.016)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn representative_rune_and_blunt_thorn_reach_trace() {
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let trace = |request: &serde_json::Value| {
            engine::trace_one(&builder::build(&request.to_string()).unwrap(), 1, 10_000).1
        };
        let selected = trace(&request);
        let mut no_rune = request.clone();
        no_rune["character"]["skills"][0]["rune"] = serde_json::Value::Null;
        let without_rune = trace(&no_rune);
        let gauge_gain = |trace: &crate::constants::TraceData| {
            trace.damage_events[0].resource_gains.iter()
                .find(|gain| gain.resource == "CardGauge").unwrap().amount
        };
        assert_eq!(selected.damage_events[0].hit_id, without_rune.damage_events[0].hit_id);
        assert!((gauge_gain(&selected) / gauge_gain(&without_rune) - 1.4).abs() < 1e-9);

        let mut no_passive = request;
        no_passive["character"]["arkPassive"]["commonNodes"] = serde_json::json!([]);
        let without_passive = trace(&no_passive);
        let selected_hit = &selected.damage_events[0];
        let baseline_hit = &without_passive.damage_events[0];
        assert_eq!(selected_hit.hit_id, baseline_hit.hit_id);
        assert!(selected_hit.formula.evolution_damage_multiplier
            > baseline_hit.formula.evolution_damage_multiplier,
            "selected {}, baseline {}",
            selected_hit.formula.evolution_damage_multiplier,
            baseline_hit.formula.evolution_damage_multiplier);
        assert!(selected_hit.formula.factors.iter().any(|factor|
            factor.name == "evolutionDamage" && factor.sources.iter().any(|source|
                source.source == "ark_passive:뭉툭한 가시:L2")));
    }

    #[test]
    fn representative_empress_greed_reaches_ruin_damage_and_gauge_trace() {
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let selected = engine::trace_one(&builder::build(&request.to_string()).unwrap(), 1, 20_000).1;
        let mut no_passive = request;
        no_passive["character"]["arkPassive"]["classNodes"] = serde_json::json!([]);
        let baseline = engine::trace_one(&builder::build(&no_passive.to_string()).unwrap(), 1, 20_000).1;
        let ruin = |trace: &crate::constants::TraceData| {
            trace.damage_events.iter().find(|hit| {
                hit.skill_name == "셀레스티얼 레인" && hit.hit_id == "ruin_damage_stack_4"
            }).unwrap().result_damage
        };
        assert!((ruin(&selected) / ruin(&baseline) - 1.045).abs() < 1e-9);
        let gauge = |trace: &crate::constants::TraceData| {
            trace.damage_events.iter().find(|hit| hit.skill_name == "셀레스티얼 레인"
                && hit.hit_id == "card_drop_hit").unwrap().resource_gains.iter()
                .find(|gain| gain.resource == "CardGauge").unwrap().amount
        };
        assert!((gauge(&selected) / gauge(&baseline) - 1.2).abs() < 1e-9);
    }

    #[test]
    fn representative_accessory_polishing_reaches_damage_trace() {
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let selected = builder::build(&request.to_string()).unwrap();
        let selected_trace = engine::trace_one(&selected, 1, 10_000).1;
        let mut no_polish = request;
        no_polish["character"]["accessories"][0]["polishingEffects"]
            .as_array_mut()
            .unwrap()
            .retain(|effect| effect["type"] != "적에게 주는 피해");
        let baseline = builder::build(&no_polish.to_string()).unwrap();
        let baseline_trace = engine::trace_one(&baseline, 1, 10_000).1;
        let selected_hit = &selected_trace.damage_events[0];
        let baseline_hit = &baseline_trace.damage_events[0];
        assert_eq!(selected_hit.hit_id, baseline_hit.hit_id);
        assert!(
            (selected_hit.formula.target_damage_multiplier
                - baseline_hit.formula.target_damage_multiplier
                - 0.02)
                .abs()
                < 1e-9
        );
        assert!(selected_hit.result_damage > baseline_hit.result_damage);

        let mut no_crit = no_polish;
        no_crit["character"]["accessories"][3]["polishingEffects"]
            .as_array_mut()
            .unwrap()
            .retain(|effect| effect["type"] != "치명타 적중률");
        let no_crit = builder::build(&no_crit.to_string()).unwrap();
        let no_crit_hit = &engine::trace_one(&no_crit, 1, 10_000).1.damage_events[0];
        assert!(
            (baseline_hit.formula.crit_rate - no_crit_hit.formula.crit_rate - 0.0155).abs()
                < 1e-9
        );
    }

    #[test]
    fn representative_weapon_and_bracer_reach_attack_power_trace() {
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let selected = builder::build(&request.to_string()).unwrap();
        let selected_hit = &engine::trace_one(&selected, 1, 10_000).1.damage_events[0];
        for (slot, raw_weapon_attack) in [("무기", 241367.0), ("완갑", 22940.0)] {
            let mut without = request.clone();
            without["character"]["equipments"]
                .as_array_mut()
                .unwrap()
                .retain(|equip| equip["type"] != slot);
            let baseline = builder::build(&without.to_string()).unwrap();
            let baseline_hit = &engine::trace_one(&baseline, 1, 10_000).1.damage_events[0];
            assert_eq!(selected_hit.hit_id, baseline_hit.hit_id);
            assert!(
                (selected.stat.sum(StatField::WeaponAttackPower)
                    - baseline.stat.sum(StatField::WeaponAttackPower)
                    - raw_weapon_attack)
                    .abs()
                    < 1e-9,
                "{slot}"
            );
            assert!(
                selected_hit.formula.attack_power > baseline_hit.formula.attack_power,
                "{slot}"
            );
            assert!(selected_hit.result_damage > baseline_hit.result_damage, "{slot}");
        }
    }

    #[test]
    fn representative_stream_cooldown_gem_changes_recast_trace() {
        let request: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let selected = builder::build(&request.to_string()).unwrap();
        let mut without = request;
        without["character"]["gems"]
            .as_array_mut()
            .unwrap()
            .retain(|gem| gem["skillName"] != "스트림 오브 엣지" || gem["type"] != "작열");
        let baseline = builder::build(&without.to_string()).unwrap();
        let cooldown = |profile: &crate::profile::CharacterProfiles| {
            profile
                .skills
                .iter()
                .find(|skill| skill.name == "스트림 오브 엣지")
                .unwrap()
                .cooldown_ms
        };
        assert_eq!(cooldown(&baseline), 24_000);
        assert_eq!(cooldown(&selected), 18_240);
        let selected_trace = engine::trace_one(&selected, 1, 60_000).1;
        let baseline_trace = engine::trace_one(&baseline, 1, 60_000).1;
        let second_stream = |trace: &crate::constants::TraceData| {
            trace
                .casts
                .iter()
                .filter(|cast| cast.skill_name == "스트림 오브 엣지")
                .nth(1)
                .unwrap()
                .time
        };
        assert!(second_stream(&selected_trace) < second_stream(&baseline_trace));
    }

    #[test]
    fn selected_raw_fatal_hand_crit_card_reaches_followup_hit_trace() {
        let cards: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/cards.json"
        ))
        .unwrap();
        let grid: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        ))
        .unwrap();
        let core = grid["cores"].as_array().unwrap().iter()
            .find(|core| core["name"] == "페이탈 핸드" && core["grade"] == "relic").unwrap();
        let card = cards["cards"].as_array().unwrap().iter()
            .find(|card| card["name"] == "도태").unwrap();
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인")
        ).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 도태"
        );
        request["cardData"] = serde_json::json!([card]);
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        let mut baseline = builder::build(&request.to_string()).unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [{
                "name": "페이탈 핸드", "points": 17, "options": core["options"]
            }]
        });
        let mut selected = builder::build(&request.to_string()).unwrap();
        baseline.stat.insert(StatField::CritRate, "forced_crit", 100.0);
        selected.stat.insert(StatField::CritRate, "forced_crit", 100.0);
        let baseline_trace = engine::trace_one(&baseline, 1, 1_000).1;
        let selected_trace = engine::trace_one(&selected, 1, 1_000).1;
        assert_eq!(selected_trace.card_uses[0].card_name, "도태");
        assert_eq!(selected_trace.damage_events[1].hit_id, baseline_trace.damage_events[1].hit_id);
        assert!((selected_trace.damage_events[1].formula.crit_multiplier.unwrap()
            - baseline_trace.damage_events[1].formula.crit_multiplier.unwrap()
            - 0.2).abs() < 1e-9);
        assert!(selected_trace.damage_events[1].result_damage
            > baseline_trace.damage_events[1].result_damage);
    }

    #[test]
    fn selected_raw_emperor_heart_reaches_card_damage_trace() {
        let cards: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/cards.json"
        ))
        .unwrap();
        let grid: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        ))
        .unwrap();
        let core = grid["cores"].as_array().unwrap().iter()
            .find(|core| core["name"] == "황제의 심장" && core["grade"] == "relic").unwrap();
        let card = cards["cards"].as_array().unwrap().iter()
            .find(|card| card["name"] == "황제").unwrap();
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인")
        ).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 황제"
        );
        request["cardData"] = serde_json::json!([card]);
        request["character"]["arkPassive"] = serde_json::json!({
            "commonNodes": [], "classNodes": [{"name": "황제의 칙령", "level": 1}]
        });
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        let baseline = builder::build(&request.to_string()).unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [{
                "name": "황제의 심장", "points": 17, "options": core["options"]
            }]
        });
        let selected = builder::build(&request.to_string()).unwrap();
        let baseline_trace = engine::trace_one(&baseline, 1, 1_000).1;
        let selected_trace = engine::trace_one(&selected, 1, 1_000).1;
        assert_eq!(selected_trace.card_uses[0].card_name, "황제");
        let card_damage = |trace: &crate::constants::TraceData| {
            trace.damage_events.iter().find(|hit| hit.hit_id == "emperor_card_damage")
                .unwrap().result_damage
        };
        assert!((card_damage(&selected_trace) / card_damage(&baseline_trace) - 1.15).abs() < 1e-9);
    }

    #[test]
    fn selected_raw_fatal_hand_corrosion_reaches_target_damage_trace() {
        let cards: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/cards.json"
        ))
        .unwrap();
        let grid: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        ))
        .unwrap();
        let core = grid["cores"].as_array().unwrap().iter()
            .find(|core| core["name"] == "페이탈 핸드" && core["grade"] == "relic").unwrap();
        let card = cards["cards"].as_array().unwrap().iter()
            .find(|card| card["name"] == "부식").unwrap();
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인")
        ).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 부식"
        );
        request["cardData"] = serde_json::json!([card]);
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        let baseline = builder::build(&request.to_string()).unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [{
                "name": "페이탈 핸드", "points": 17, "options": core["options"]
            }]
        });
        let selected = builder::build(&request.to_string()).unwrap();
        let baseline_trace = engine::trace_one(&baseline, 1, 10_000).1;
        let selected_trace = engine::trace_one(&selected, 1, 10_000).1;
        assert_eq!(selected_trace.card_uses[0].card_name, "부식");
        assert!(selected_trace.damage_events.iter().zip(&baseline_trace.damage_events)
            .any(|(selected, baseline)|
                selected.hit_id == baseline.hit_id
                    && selected.time == baseline.time
                    && (selected.formula.target_damage_multiplier
                        - baseline.formula.target_damage_multiplier - 0.02).abs() < 1e-9
                    && selected.result_damage > baseline.result_damage));
    }

    #[test]
    fn selected_raw_fatal_hand_twisted_fate_persists_after_base_buff_expires() {
        let cards: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/cards.json"
        ))
        .unwrap();
        let grid: serde_json::Value = serde_json::from_str(include_str!(
            "../skill-data/arcana/backend/ark-grid.json"
        ))
        .unwrap();
        let core = grid["cores"].as_array().unwrap().iter()
            .find(|core| core["name"] == "페이탈 핸드" && core["grade"] == "relic").unwrap();
        let card = cards["cards"].as_array().unwrap().iter()
            .find(|card| card["name"] == "뒤틀린 운명").unwrap();
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인")
        ).unwrap();
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 뒤틀린 운명"
        );
        request["cardData"] = serde_json::json!([card]);
        request["enableAwakeningPotion"] = serde_json::json!(true);
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        let baseline = builder::build(&request.to_string()).unwrap();
        request["character"]["arkGrids"] = serde_json::json!({
            "gems": [], "commonCores": [], "classCores": [{
                "name": "페이탈 핸드", "points": 17, "options": core["options"]
            }]
        });
        let selected = builder::build(&request.to_string()).unwrap();
        let baseline_trace = engine::trace_one(&baseline, 1, 5_500).1;
        let selected_trace = engine::trace_one(&selected, 1, 5_500).1;
        assert_eq!(selected_trace.card_uses[0].card_name, "뒤틀린 운명");
        let selected_hit = selected_trace.damage_events.last().unwrap();
        let baseline_hit = baseline_trace.damage_events.last().unwrap();
        assert_eq!(selected_hit.time, baseline_hit.time);
        assert!(selected_hit.time > 4.0 && selected_hit.time < 6.0);
        assert_eq!(selected_hit.hit_id, baseline_hit.hit_id);
        assert!((baseline_hit.formula.damage_increase_multiplier - 1.0).abs() < 1e-9);
        assert!(selected_hit.formula.damage_increase_multiplier > 1.0);
        assert!(selected_hit.result_damage > baseline_hit.result_damage);
    }

    #[test]
    fn frontend_fake_flip_selection_changes_hits_stacks_and_ruin_trace() {
        let mut selected: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-representative-request.json"
        ))
        .unwrap();
        let base: serde_json::Value = serde_json::from_str(include_str!(
            "../fixtures/arcana-sample-request.json"
        ))
        .unwrap();
        let base_destiny = base["skillData"].as_array().unwrap().iter()
            .find(|skill| skill["name"] == "운명의 부름").unwrap().clone();
        selected["character"]["skills"].as_array_mut().unwrap()
            .retain(|skill| skill["name"] == "운명의 부름" || skill["name"] == "셀레스티얼 레인");
        selected["skillData"].as_array_mut().unwrap()
            .retain(|skill| skill["name"] == "운명의 부름" || skill["name"] == "셀레스티얼 레인");
        selected["aplConfig"] = serde_json::json!(
            "skills:\n  - 운명의 부름\n  - 셀레스티얼 레인"
        );
        let mut without = selected.clone();
        *without["skillData"].as_array_mut().unwrap().iter_mut()
            .find(|skill| skill["name"] == "운명의 부름").unwrap() = base_destiny;
        without["character"]["skills"][0]["tripods"] = serde_json::json!([]);
        let selected_trace = engine::trace_one(&builder::build(&selected.to_string()).unwrap(), 1, 3_000).1;
        let baseline_trace = engine::trace_one(&builder::build(&without.to_string()).unwrap(), 1, 3_000).1;
        let destiny_hits = |trace: &crate::constants::TraceData| trace.damage_events.iter()
            .filter(|hit| hit.skill_name == "운명의 부름").count();
        assert_eq!(destiny_hits(&selected_trace), 1);
        assert_eq!(destiny_hits(&baseline_trace), 2);
        let stacks = |trace: &crate::constants::TraceData| trace.casts.iter()
            .find(|cast| cast.skill_name == "운명의 부름").unwrap()
            .target_debuff_details_after_hit.iter()
            .find(|buff| buff.id == "arcana_ruin_stack").map_or(0, |buff| buff.stacks);
        assert_eq!(stacks(&selected_trace), 2);
        assert_eq!(stacks(&baseline_trace), 0);
        assert!(selected_trace.damage_events.iter().any(|hit|
            hit.skill_name == "셀레스티얼 레인" && hit.hit_id == "ruin_damage_stack_2"));
        assert!(!baseline_trace.damage_events.iter().any(|hit|
            hit.skill_name == "셀레스티얼 레인" && hit.hit_id.starts_with("ruin_damage_stack_")));
    }

    #[test]
    fn destiny_dark_fate_buff_applies_after_first_hit_at_the_same_time() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름")).unwrap();
        // Raw first/final effects share phase 0; 어두운 운명 grants +77.5% crit damage on hit.
        request["skillData"][0]["hits"] = serde_json::json!([
            {"hitId": "first_hit", "damageRatio": [0.0], "fixedDamage": [100.0], "phase": 0,
             "selfCritDamageBuff": {"buffId": "191826", "percent": 77.5, "durationMs": 5000}},
            {"hitId": "final_hit", "damageRatio": [0.0], "fixedDamage": [200.0], "phase": 0,
             "selfCritDamageBuff": {"buffId": "191826", "percent": 77.5, "durationMs": 5000}}
        ]);
        let mut profiles = builder::build(&request.to_string()).unwrap();
        profiles.stat.insert(StatField::CritRate, "forced_crit", 100.0);
        let (_, trace) = engine::trace_one(&profiles, 1, 1);

        assert_eq!(trace.damage_events.len(), 2);
        assert_eq!(trace.damage_events[0].hit_id, "first_hit");
        assert_eq!(trace.damage_events[1].hit_id, "final_hit");
        assert!((trace.damage_events[0].result_damage - 200.0).abs() < 1e-9);
        assert!((trace.damage_events[1].result_damage - 555.0).abs() < 1e-9);
    }

    #[test]
    fn target_defense_and_skill_defense_ignore_change_damage() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("운명의 부름"))
                .expect("request should parse");
        request["targetDefense"] = serde_json::json!(1606.0);
        request["skillData"][0]["hits"][0]["defenseIgnore"] = serde_json::json!(0.6);
        request["skillData"][0]["hits"][0]["defenseIgnoreChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let damage = engine::trace_one(&profiles, 1, 1500)
            .1
            .damage_events
            .remove(0);
        let expected_multiplier = 6500.0 / (6500.0 + 1606.0 * 0.4);

        assert!((damage.result_damage - 10.0 * expected_multiplier).abs() < 1e-9);
        assert!((damage.formula.defense_multiplier - expected_multiplier).abs() < 1e-9);
    }

    #[test]
    fn installed_hit_keeps_fixed_delay_after_actor_is_idle() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("다크 리저렉션"))
                .expect("request should parse");
        let skill = &mut request["skillData"][0];
        skill["cooldown"] = serde_json::json!(10.0);
        skill["hits"][0]["actionDelayMs"] = serde_json::json!(500);
        skill["hits"][0]["fixedDelayMs"] = serde_json::json!(1000);

        let mut profiles = builder::build(&request.to_string()).expect("build should succeed");
        profiles
            .stat
            .insert(StatField::AttackSpeed, "test_attack_speed", 1.0);
        let trace = engine::trace_one(&profiles, 1, 1400).1;
        let damage = trace
            .damage_events
            .first()
            .expect("installed hit should remain scheduled");

        // raw 공속 상한 140%: 500ms Action delay / 1.4 + fixed 1000ms.
        assert!((damage.time - 1.357).abs() < 1e-9);
    }

    #[test]
    fn skill_data_runtime_damage_by_target_buff_stacks_reaches_hit_trigger() {
        let profiles = builder::build(&arcana_celestial_with_runtime_damage_input_request())
            .expect("build should succeed");
        let celestial = profiles
            .skills
            .iter()
            .find(|skill| skill.name == "셀레스티얼 레인")
            .expect("Celestial Rain profile should exist");

        assert!(celestial.hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::DealDamageByTargetBuffStacks { buff_id, hits_by_stack, .. }
                if buff_id == "arcana_ruin_stack"
                    && hits_by_stack.len() == 2
                    && (hits_by_stack[1].base_damage - 222.0).abs() < 1e-9
        )));
    }

    #[test]
    fn skill_data_draw_card_reaches_hit_trigger() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_celestial_with_runtime_damage_input_request(),
        ).expect("request should be valid JSON");
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(2);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(0.4);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let triggers = &profiles.skills[0].hits[0].triggers;
        assert_eq!(triggers.iter().filter(|trigger| matches!(
            trigger.effect,
            TriggerEffect::DrawCard
        ) && (trigger.chance - 0.4).abs() < 1e-9).count(), 2);
    }

    #[test]
    fn trace_keeps_cards_drawn_by_each_cast() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!("skills:\n  - 셀레스티얼 레인");
        request["cardData"] = serde_json::json!([{
            "skillId": 19098, "name": "심판", "autoLearn": true, "drawWeight": 1
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 100).1;

        assert!(trace.casts[0].held_cards.is_empty());
        assert_eq!(trace.damage_events[0].held_cards_after_hit[0].card_name, "심판");
    }

    #[test]
    fn card_apl_uses_a_drawn_card_without_delaying_skill_casts() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 심판"
        );
        request["cardData"] = serde_json::json!([
            {"skillId": 19098, "name": "심판", "autoLearn": true}
        ]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert_eq!(trace.card_uses.len(), 2);
        assert_eq!(trace.card_uses[0].card_name, "심판");
        assert_eq!(trace.card_uses[0].time, 0.0);
        assert_eq!(trace.card_uses[1].time, 1.0);
        assert_eq!(trace.casts.len(), 2);
    }

    #[test]
    fn card_apl_can_wait_for_another_card_in_hand() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("셀레스티얼 레인"))
                .expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 심판\n    conditions:\n      - type: card_held\n        card: 균형"
        );
        request["cardData"] = serde_json::json!([
            {"skillId": 19098, "name": "심판", "autoLearn": true, "drawWeight": 1},
            {"skillId": 19097, "name": "균형", "autoLearn": true, "drawWeight": 0.000001}
        ]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert_eq!(trace.card_uses.len(), 1);
        assert_eq!(trace.card_uses[0].card_name, "심판");
        assert_eq!(trace.card_uses[0].time, 1.0);
    }

    #[test]
    fn card_apl_uses_cull_and_judgment_together_at_four_stacks() {
        let mut request: serde_json::Value =
            serde_json::from_str(&arcana_single_hit_skill_request("스크래치 딜러"))
                .expect("request should be valid JSON");
        request["enableAwakeningPotion"] = serde_json::json!(true);
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 스크래치 딜러\ncard_actions:\n  - card: 도태\n    conditions:\n      - type: card_held\n        card: 심판\n      - type: target_debuff_stacks\n        debuff: ruin\n        operator: '>='\n        value: 4\n  - card: 심판\n    conditions:\n      - type: buff_active\n        buff: '192810'"
        );
        request["skillData"][0]["hits"][0]["targetBuffStackGain"] = serde_json::json!({
            "buffId": "arcana_ruin_stack", "stacks": 4, "maxStacks": 4, "durationMs": 10000
        });
        request["cardData"] = serde_json::json!([
            {
                "skillId": 19281, "name": "도태", "autoLearn": true, "drawWeight": 1,
                "runtimeEffects": [{
                    "kind": "self_stat_buff", "buffId": 192810, "durationMs": 4000,
                    "critRatePercent": 100, "critDamagePercent": 50
                }]
            },
            {
                "skillId": 19098, "name": "심판", "autoLearn": true, "drawWeight": 1,
                "runtimeEffects": [{
                    "kind": "force_ruin_stack_damage_buff", "buffId": 190980,
                    "durationMs": 4000, "targetBuffKey": "arcana_ruin_stack", "maxStacks": 4
                }]
            }
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert_eq!(trace.card_uses.len(), 2);
        assert_eq!(trace.card_uses[0].card_name, "도태");
        assert_eq!(trace.card_uses[1].card_name, "심판");
        assert_eq!(trace.card_uses[0].time, trace.card_uses[1].time);
    }

    #[test]
    fn awakening_potion_draws_two_arcana_cards_before_combat() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["enableAwakeningPotion"] = serde_json::json!(true);
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 심판\n  - card: 균형"
        );
        request["cardData"] = serde_json::json!([
            {"skillId": 19098, "name": "심판", "autoLearn": true, "drawWeight": 1},
            {"skillId": 19097, "name": "균형", "autoLearn": true, "drawWeight": 1}
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 0).1;

        assert_eq!(profiles.initial_card_draws, 2);
        assert_eq!(trace.card_uses.len(), 2);
        assert!(trace.card_uses.iter().all(|card| card.time == 0.0));
    }

    #[test]
    fn star_card_waives_mana_cost_then_restores_half_max_mana() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        )
        .expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\n  - 운명의 부름\ncard_actions:\n  - card: 별"
        );
        request["character"]["skills"] = serde_json::json!([
            {"name": "셀레스티얼 레인", "level": 1, "rune": null, "tripods": []},
            {"name": "운명의 부름", "level": 1, "rune": null, "tripods": []}
        ]);
        request["skillData"][0]["cooldown"] = serde_json::json!(100.0);
        request["skillData"][0]["resourceCost"] =
            serde_json::json!({"name": "Mp", "cost": [100.0]});
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);
        let mut second = request["skillData"][0].clone();
        second["name"] = serde_json::json!("운명의 부름");
        second["cooldown"] = serde_json::json!(1.0);
        second["resourceCost"] = serde_json::json!({"name": "Mp", "cost": [50.0]});
        second["hits"][0]["drawCardCount"] = serde_json::json!(0);
        request["skillData"].as_array_mut().unwrap().push(second);
        request["cardData"] = serde_json::json!([{
            "skillId": 19094,
            "name": "별",
            "autoLearn": true,
            "runtimeEffects": [
                {"kind": "mana_cost_freeze_buff", "buffId": 190941, "durationMs": 3000},
                {"kind": "restore_max_mana_percent", "delayMs": 3000, "valuePercent": 50}
            ]
        }]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 5000).1;
        let destiny_casts = trace
            .casts
            .iter()
            .filter(|cast| cast.skill_name == "운명의 부름")
            .map(|cast| cast.time)
            .collect::<Vec<_>>();

        assert_eq!(trace.card_uses[0].time, 0.0);
        assert_eq!(destiny_casts, vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn card_use_can_trigger_destiny_effects() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "체인 드로우", "points": 14,
                    "options": [{
                        "pointRequirement": 14, "rawOptionId": 3193600,
                        "runtimeEffects": [
                            {"kind": "destiny_on_card_use", "cardSkillGroupId": 2190903, "chancePercent": 100},
                            {"kind": "on_destiny_damage_buff", "buffId": 3192600, "durationMs": 5000, "valuePercent": 10}
                        ]
                    }]
                }]
            }"#,
        )).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 심판"
        );
        request["cardData"] = serde_json::json!([
            {"skillId": 19098, "name": "심판", "autoLearn": true}
        ]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert_eq!(trace.card_uses.len(), 2);
        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage - 1.1).abs() < 1e-9);
    }

    #[test]
    fn stack_hold_triggers_destiny_on_every_second_card_use() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request(
            "[]",
            "null",
            r#"{
                "gems": [], "commonCores": [],
                "classCores": [{
                    "name": "스택 홀드", "points": 14,
                    "options": [{
                        "pointRequirement": 14, "rawOptionId": 3195100,
                        "runtimeEffects": [
                            {"kind": "destiny_after_card_uses", "hitCount": 2},
                            {"kind": "on_destiny_damage_buff", "buffId": 3192600, "durationMs": 5000, "valuePercent": 10}
                        ]
                    }]
                }]
            }"#,
        )).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 심판"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19098, "name": "심판", "autoLearn": true
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 2000).1;

        assert_eq!(trace.card_uses.len(), 3);
        assert_eq!(trace.damage_events[1].result_damage, trace.damage_events[0].result_damage);
        assert!((trace.damage_events[2].result_damage
            / trace.damage_events[0].result_damage - 1.1).abs() < 1e-9);
    }

    #[test]
    fn cull_card_effect_applies_to_the_next_hit() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 도태"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19281,
            "name": "도태",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "self_stat_buff",
                "buffId": 192810,
                "durationMs": 4000,
                "critRatePercent": 100,
                "critDamagePercent": 50
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert!(trace.damage_events[0].formula.crit_multiplier.is_none());
        assert_eq!(trace.damage_events[1].formula.crit_multiplier, Some(2.5));
        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage - 2.5).abs() < 1e-9);
    }

    #[test]
    fn moon_card_reduces_cooldowns_started_while_active() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 달"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19092,
            "name": "달",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "self_cooldown_reduction_buff",
                "buffId": 190920,
                "durationMs": 30000,
                "cooldownReductionPercent": 20
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1800).1;

        assert_eq!(
            trace.casts.iter().map(|cast| cast.time).collect::<Vec<_>>(),
            vec![0.0, 1.0, 1.8]
        );
    }

    #[test]
    fn corrosion_card_debuff_affects_hits_after_the_first_proc() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 부식"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19093,
            "name": "부식",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "self_on_hit_target_damage_buff",
                "buffId": 190930,
                "durationMs": 30000,
                "chancePercent": 100,
                "targetBuffId": 190931,
                "targetDurationMs": 5000,
                "valuePercent": 10
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 2000).1;

        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage - 1.0).abs() < 1e-9);
        assert!((trace.damage_events[2].result_damage
            / trace.damage_events[1].result_damage - 1.1).abs() < 1e-9);
    }

    #[test]
    fn madness_card_stacks_cast_speed_for_following_casts() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 광기"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19280,
            "name": "광기",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "self_on_skill_cast_stack_buff",
                "buffId": 192800,
                "durationMs": 30000,
                "stackBuffId": 192801,
                "stackDurationMs": 4000,
                "maxStacks": 3,
                "attackSpeedPercent": 5
            }]
        }]);
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 2952).1;

        assert_eq!(
            trace.casts.iter().map(|cast| cast.time).collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0, 2.952]
        );
    }

    #[test]
    fn twisted_fate_card_applies_one_exclusive_damage_result() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 뒤틀린 운명"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19091,
            "name": "뒤틀린 운명",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "random_self_damage_buff",
                "uniqueGroupId": 190900,
                "durationMs": 4000,
                "resultBuffIds": [190916],
                "damagePercents": [40]
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 1000).1;

        assert!((trace.damage_events[1].result_damage
            / trace.damage_events[0].result_damage - 1.4).abs() < 1e-9);
    }

    #[test]
    fn joy_card_reduces_current_normal_skill_cooldowns() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_single_hit_skill_request("셀레스티얼 레인"),
        ).expect("request should be valid JSON");
        request["aplConfig"] = serde_json::json!(
            "skills:\n  - 셀레스티얼 레인\ncard_actions:\n  - card: 환희"
        );
        request["cardData"] = serde_json::json!([{
            "skillId": 19285,
            "name": "환희",
            "autoLearn": true,
            "runtimeEffects": [{
                "kind": "random_reduce_cooldowns",
                "effectIds": [192838],
                "cooldownReductionPercents": [30]
            }]
        }]);
        request["skillData"][0]["hits"][0]["drawCardCount"] = serde_json::json!(1);
        request["skillData"][0]["hits"][0]["drawCardChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 700).1;

        assert_eq!(
            trace.casts.iter().map(|cast| cast.time).collect::<Vec<_>>(),
            vec![0.0, 0.7]
        );
    }

    #[test]
    fn target_crit_rate_debuff_affects_the_next_hit() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([200]);
        request["skillData"][0]["hits"] = serde_json::json!([
            {
                "effectId": 1,
                "damageRatio": [0.0],
                "fixedDamage": [100.0],
                "fixedDelayMs": 0,
                "targetCritRateDebuff": {
                    "buffId": "test_crit_debuff",
                    "percent": 100.0,
                    "durationMs": 1000
                },
                "identityGain": null
            },
            {
                "effectId": 2,
                "damageRatio": [0.0],
                "fixedDamage": [100.0],
                "fixedDelayMs": 100,
                "targetCritRateDebuff": {
                    "buffId": "test_crit_debuff",
                    "percent": 100.0,
                    "durationMs": 1000
                },
                "identityGain": null
            },
            {
                "effectId": 3,
                "damageRatio": [0.0],
                "fixedDamage": [100.0],
                "fixedDelayMs": 1050,
                "identityGain": null
            }
        ]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (result, trace) = engine::trace_one(&profiles, 1, 1100);

        assert_eq!(trace.damage_events.len(), 3);
        assert!(!trace.damage_events[0].is_crit);
        assert!(trace.damage_events[1].is_crit);
        assert!(trace.damage_events[2].is_crit);
        assert_eq!(result.crit_count, 2);
    }

    #[test]
    fn skill_data_self_crit_rate_stack_reaches_hit_trigger() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).expect("request should be valid JSON");
        request["skillData"][0]["hits"][0]["selfCritRateStack"] = serde_json::json!({
            "buffId": "191542",
            "percentPerStack": 5.52,
            "maxStacks": 5,
            "durationMs": 3000
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect,
            TriggerEffect::ApplyBuff(spec)
                if spec.id == "191542"
                    && spec.max_stacks == 5
                    && spec.duration_ms == 3000
                    && (spec.effects[&StatField::CritRate] - 5.52).abs() < 1e-9
        )));
    }

    #[test]
    fn self_crit_damage_buff_affects_the_next_hit() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"] = serde_json::json!([
            {
                "effectId": 1,
                "damageRatio": [0.0],
                "fixedDamage": [100.0],
                "selfCritDamageBuff": {
                    "buffId": "191826",
                    "percent": 77.5,
                    "durationMs": 5000
                },
                "identityGain": null
            },
            {
                "effectId": 2,
                "damageRatio": [0.0],
                "fixedDamage": [100.0],
                "fixedDelayMs": 1,
                "identityGain": null
            }
        ]);

        let mut profiles = builder::build(&request.to_string()).expect("build should succeed");
        profiles.stat.insert(StatField::CritRate, "test", 100.0);
        let trace = engine::trace_one(&profiles, 1, 1).1;

        assert!((trace.damage_events[0].result_damage - 200.0).abs() < 1e-9);
        assert!((trace.damage_events[1].result_damage - 277.5).abs() < 1e-9);
    }

    #[test]
    fn on_hit_speed_buff_refreshes_following_casts_and_expires_before_later_casts() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(0.1);
        request["skillData"][0]["hits"] = serde_json::json!([{
            "effectId": 1, "damageRatio": [0.0], "fixedDamage": [100.0],
            "actionDelayMs": 500, "fixedDelayMs": 100,
            "selfSpeedBuff": { "buffId": "speed-on-hit", "durationMs": 900,
                "attackSpeedPercent": 30.0, "moveSpeedPercent": 25.0 }
        }]);
        let profiles = builder::build(&request.to_string()).unwrap();
        assert!(profiles.skills[0].hits[0].triggers.iter().any(|trigger| matches!(
            &trigger.effect, TriggerEffect::ApplyBuff(spec)
                if spec.id == "speed-on-hit" && spec.duration_ms == 900 && spec.max_stacks == 1
                    && (spec.effects[&StatField::AttackSpeed] - 0.3).abs() < 1e-12
                    && (spec.effects[&StatField::MovementSpeed] - 0.25).abs() < 1e-12
        )));
        let trace = engine::trace_one(&profiles, 1, 3000).1;
        assert_eq!(trace.casts.iter().map(|c| c.time).collect::<Vec<_>>(), vec![0.0, 1.0, 1.769, 2.538]);
        assert_eq!(trace.damage_events[0].time, 0.6);
        assert!(trace.damage_events.iter().all(|e| (e.result_damage - 100.0).abs() < 1e-9));
        request["skillData"][0]["hits"][0]["selfSpeedBuff"]["durationMs"] = serde_json::json!(300);
        let expired = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&expired, 1, 3000).1;
        assert_eq!(trace.casts.iter().map(|c| c.time).collect::<Vec<_>>(), vec![0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn on_hit_cooldown_reduction_caps_per_cast_and_resets_without_reducing_base_cooldown() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"] = serde_json::json!((1..=10).map(|n| serde_json::json!({
            "effectId": n, "damageRatio": [0.0], "fixedDamage": [100.0], "fixedDelayMs": n * 100,
            "cooldownReductionOnHit": { "amountMs": 1000, "maxPerCastMs": 7000 }
        })).collect::<Vec<_>>());
        let profiles = builder::build(&request.to_string()).unwrap();
        assert_eq!(profiles.skills[0].cooldown_ms, 10000);
        let (result, trace) = engine::trace_one(&profiles, 42, 9000);
        assert_eq!(trace.casts.iter().map(|c| c.time).collect::<Vec<_>>(), vec![0.0, 3.0, 6.0, 9.0]);
        assert_eq!(result.total_damage, 3000.0);
        for hit in request["skillData"][0]["hits"].as_array_mut().unwrap() {
            hit["cooldownReductionOnHit"]["maxPerCastMs"] = serde_json::json!(2500);
        }
        let partial = builder::build(&request.to_string()).unwrap();
        let trace = engine::trace_one(&partial, 42, 9000).1;
        assert_eq!(trace.casts.iter().map(|c| c.time).collect::<Vec<_>>(), vec![0.0, 7.5]);
        for hit in request["skillData"][0]["hits"].as_array_mut().unwrap() {
            hit.as_object_mut().unwrap().remove("cooldownReductionOnHit");
        }
        let absent = builder::build(&request.to_string()).unwrap();
        assert_eq!(engine::trace_one(&absent, 42, 9000).1.casts.len(), 1);
        request["skillData"][0]["hits"][0]["cooldownReductionOnHit"] = serde_json::json!({"amountMs":0,"maxPerCastMs":7000});
        assert!(builder::build(&request.to_string()).unwrap_err().contains("적중 쿨다운 감소량/시전 상한은 양수"));
    }

    #[test]
    fn timed_self_aura_starts_at_notify_and_refreshes_without_a_fake_damage_hit() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(2.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([1000]);
        request["skillData"][0]["hits"] = serde_json::json!([]);
        request["skillData"][0]["timedDots"] = serde_json::json!([{
            "actionDelayMs": 400, "refresh": true, "dot": { "dotId": "self-aura", "hitId": "aura-tick", "name": "aura",
                "chance": 1.0, "damageRatio": [0.0], "fixedDamage": [100.0], "firstTickMs": 500, "tickIntervalMs": 1000, "tickCount": 5 }
        }]);
        let profiles = builder::build(&request.to_string()).unwrap();
        assert!(profiles.skills[0].hits.is_empty());
        let (result, trace) = engine::trace_one(&profiles, 42, 5000);
        assert_eq!(trace.damage_events.iter().map(|e|e.time).collect::<Vec<_>>(),vec![0.9,1.9,2.9,3.9,4.9]);
        assert_eq!(result.total_damage,500.0);
        assert!(trace.damage_events.iter().all(|e|e.damage_source=="dot:self-aura" && e.hit_id=="aura-tick" && e.cast_id.is_none()));
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        let single = builder::build(&request.to_string()).unwrap();
        assert_eq!(engine::trace_one(&single,42,10000).1.damage_events.iter().map(|e|e.time).collect::<Vec<_>>(),vec![0.9,1.9,2.9,3.9,4.9]);
    }

    #[test]
    fn target_damage_stacks_apply_after_hit_cap_refresh_and_expire() {
        let mut request: serde_json::Value = serde_json::from_str(&base_arcana_request("[]", "null", "null")).unwrap();
        request["skillData"][0]["cooldown"] = serde_json::json!(30.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([10000]);
        request["skillData"][0]["hits"] = serde_json::json!([0,500,1000,1500,2000,2500,3000,5500,6000].iter().enumerate().map(|(i,at)|serde_json::json!({
            "effectId":if i==7 {2}else{1},"damageRatio":[0.0],"fixedDamage":[100.0],"fixedDelayMs":at
        })).collect::<Vec<_>>());
        request["skillData"][0]["runtimeTargetDamageBonuses"] = serde_json::json!([{
            "triggerEffectId":1,"targetEffectIds":[1,2],"buffId":"melting","durationMs":3000,"maxStacks":5,"damageIncrease":0.18
        }]);
        let profile=builder::build(&request.to_string()).unwrap();
        let trace=engine::trace_one(&profile,42,10000).1;
        let expected=[100.0,118.0,136.0,154.0,172.0,190.0,190.0,190.0,100.0];
        for (event,expected) in trace.damage_events.iter().zip(expected) { assert!((event.result_damage-expected).abs()<1e-9); }
        assert_eq!(trace.damage_events.len(),expected.len());
        request["skillData"][0]["runtimeTargetDamageBonuses"][0].as_object_mut().unwrap().remove("maxStacks");
        let legacy=builder::build(&request.to_string()).unwrap();
        let trace=engine::trace_one(&legacy,42,10000).1;
        assert!((trace.damage_events[5].result_damage-118.0).abs()<1e-9);
        assert_eq!(trace.damage_events[8].result_damage,100.0);
    }

    #[test]
    fn skill_data_cooldown_reset_allows_the_next_cast() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["castTimesMs"] = serde_json::json!([100]);
        request["skillData"][0]["hits"][0]["resetCooldownChance"] = serde_json::json!(1.0);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 250).1;
        let casts = trace.casts.iter()
            .filter(|cast| cast.skill_name == "셀레스티얼 레인")
            .count();

        assert_eq!(casts, 3);
    }

    #[test]
    fn skill_data_additional_damage_sets_target_stacks() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"][0]["additionalDamage"] = serde_json::json!({
            "effectId": 191704,
            "hitId": "card_increase_additional_hit_1",
            "name": "카드 증가 추가 피해 1",
            "chance": 1.0,
            "damageRatio": [0.0],
            "fixedDamage": [100.0],
            "targetBuffId": "arcana_ruin_stack",
            "targetBuffStacks": 4,
            "targetBuffMaxStacks": 4,
            "targetBuffDurationMs": 30000
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (result, trace) = engine::trace_one(&profiles, 1, 0);

        assert_eq!(trace.damage_events.len(), 2);
        assert_eq!(trace.damage_events[1].damage_source, "additional_effect:191704");
        assert_eq!(trace.damage_events[1].hit_id, "card_increase_additional_hit_1");
        assert_eq!(trace.damage_events[1].hit_name, "카드 증가 추가 피해 1");
        assert!((trace.damage_events[1].result_damage - 100.0).abs() < 1e-9);
        assert!((result.total_damage
            - trace.damage_events.iter().map(|event| event.result_damage).sum::<f64>())
            .abs() < 1e-9);
        assert_eq!(trace.casts[0].target_debuff_details_after_hit[0].stacks, 4);
    }

    #[test]
    fn skill_data_dot_uses_raw_damage_and_first_tick_time() {
        let mut request: serde_json::Value = serde_json::from_str(
            &base_arcana_request("[]", "null", "null"),
        ).expect("request should be valid JSON");
        request["skillData"][0]["cooldown"] = serde_json::json!(10.0);
        request["skillData"][0]["hits"][0]["dot"] = serde_json::json!({
            "dotId": "190330",
            "hitId": "mana_addiction_tick",
            "name": "마나 중독 피해",
            "chance": 1.0,
            "damageRatio": [0.0],
            "fixedDamage": [10.0],
            "firstTickMs": 500,
            "tickIntervalMs": 1000,
            "tickCount": 3
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let trace = engine::trace_one(&profiles, 1, 2500).1;
        let dots: Vec<_> = trace.damage_events.iter()
            .filter(|event| event.damage_source == "dot:190330")
            .collect();

        assert_eq!(dots.len(), 3);
        assert!(dots.iter().all(|event| event.cast_id == Some(trace.casts[0].cast_id)));
        assert!(dots.iter().all(|event| event.hit_id == "mana_addiction_tick"));
        assert!(dots.iter().all(|event| event.hit_name == "마나 중독 피해"));
        assert_eq!(dots.iter().map(|event| event.time).collect::<Vec<_>>(), vec![0.5, 1.5, 2.5]);
        assert!(dots.iter().all(|event| (event.result_damage - 10.0).abs() < 1e-9));
    }

    #[test]
    fn arcana_checkmate_stacks_on_each_card_and_card_increase_raises_the_cap() {
        for card_increase in [false, true] {
            let profiles = builder::build(&arcana_checkmate_request(card_increase))
                .expect("build should succeed");
            let checkmate = profiles
                .skills
                .iter()
                .find(|skill| skill.name == "체크메이트")
                .expect("Checkmate profile should exist");

            assert_eq!(checkmate.hits.len(), 13);
            for (index, hit) in checkmate.hits[..12].iter().enumerate() {
                let expected_cap = if card_increase && index >= 9 { 4 } else { 3 };
                assert!((hit.crit_chance_bonus - 0.4).abs() < 1e-9);
                assert!((hit.damage_increase - 0.8).abs() < 1e-9);
                assert!(matches!(
                    hit.triggers.first().map(|trigger| &trigger.effect),
                    Some(TriggerEffect::ApplyTargetBuffStacks { spec, stacks })
                        if spec.id == "arcana_ruin_stack"
                            && spec.max_stacks == expected_cap
                            && *stacks == 1
                ));
            }
            assert!(checkmate.hits[12].triggers.is_empty());
        }
    }

    #[test]
    fn checkmate_runtime_damage_stack_affects_the_next_hit() {
        for trigger_on in ["hit", "crit"] {
            let mut request: serde_json::Value = serde_json::from_str(
                &arcana_checkmate_request(false),
            ).expect("request should parse");
            for (index, hit) in request["skillData"][0]["hits"]
                .as_array_mut()
                .expect("hits should be an array")
                .iter_mut()
                .enumerate()
            {
                hit["actionDelayMs"] = serde_json::json!(index * 10);
                hit["damageIncrease"] = serde_json::json!(0.0);
                hit["critChanceBonus"] = serde_json::json!(
                    if trigger_on == "crit" { 1.0 } else { 0.0 }
                );
            }
            request["skillData"][0]["runtimeSkillDamageStacks"] = serde_json::json!([{
                "buffId": "checkmate_test",
                "damageIncreasePerStack": 0.1,
                "maxStacks": 16,
                "durationMs": 2500,
                "triggerOn": trigger_on,
                "triggerEffectIds": [190401, 190411, 190413, 190415]
            }]);

            let profiles = builder::build(&request.to_string()).expect("build should succeed");
            let (_result, trace) = engine::trace_one(&profiles, 1, 200);
            let damage = trace.damage_events
                .iter()
                .map(|event| event.result_damage)
                .collect::<Vec<_>>();

            assert_eq!(damage.len(), 13);
            let first = damage[0];
            for (index, value) in damage.iter().enumerate() {
                let expected_stack = index.min(12) as f64;
                assert!((value / first - (1.0 + expected_stack * 0.1)).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn ruin_damage_and_consume_are_attached_only_to_matching_effect_hits() {
        let mut request: serde_json::Value = serde_json::from_str(
            &arcana_celestial_with_runtime_damage_input_request(),
        ).expect("request should parse");
        let skill = &mut request["skillData"][0];
        let mut first = skill["hits"][0].clone();
        first["effectId"] = serde_json::json!(192400);
        let mut second = first.clone();
        second["effectId"] = serde_json::json!(192401);
        skill["hits"] = serde_json::json!([first, second]);
        skill["ruinTriggerEffectIds"] = serde_json::json!([192401]);

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let celestial = profiles.skills.iter()
            .find(|profile| profile.name == "셀레스티얼 레인")
            .expect("Celestial Rain profile should exist");

        assert!(celestial.hits[0].triggers.iter().all(|trigger| !matches!(
            &trigger.effect,
            TriggerEffect::DealDamageByTargetBuffStacks { .. }
                | TriggerEffect::ConsumeTargetBuff { .. }
        )));
        assert!(matches!(
            &celestial.hits[1].triggers[0].effect,
            TriggerEffect::DealDamageByTargetBuffStacks { .. }
        ));
        assert!(matches!(
            &celestial.hits[1].triggers[1].effect,
            TriggerEffect::ConsumeTargetBuff { .. }
        ));
    }

    #[test]
    fn awakening_use_limit_and_amplifier_are_enforced() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [{"name": "프리즈매틱 미러", "level": 1, "tripods": []}],
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [],
                "arkPassive": {"commonNodes": [], "classNodes": [
                    {"name": "각성 증폭기", "level": 3, "values": [3.0]}
                ]},
                "arkGrids": null, "arkPassiveKarma": null
            },
            "aplConfig": "",
            "skillData": [{
                "name": "프리즈매틱 미러", "gameSkillId": 19110,
                "skillControlType": "Point", "skillSlot": "Awakening",
                "maxUses": 5, "cooldown": 0.1, "castTimesMs": [100],
                "hits": [{"effectId": 191101, "damageRatio": [1.0], "fixedDamage": [1.0]}],
                "properties": {}
            }]
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        assert_eq!(profiles.skills[0].max_uses, 8);
        let (result, trace) = engine::trace_one(&profiles, 1, 2_000);
        assert_eq!(result.cast_count, 8);
        assert_eq!(trace.casts.len(), 8);
    }

    #[test]
    fn charged_fury_reduces_the_remaining_awakening_cooldown_when_the_gauge_fills() {
        let request = serde_json::json!({
            "character": {
                "name": "test_arcana", "className": "아르카나",
                "stats": {"maxhp": 100000},
                "skills": [
                    {"name": "프리즈매틱 미러", "level": 1, "tripods": []},
                    {"name": "게이지 타격", "level": 1, "tripods": []}
                ],
                "equipments": [], "accessories": [], "bracelet": null, "stone": null,
                "gems": [], "engravings": [],
                "arkPassive": {"commonNodes": [], "classNodes": [
                    {"name": "충전된 분노", "level": 5, "values": [50.0]}
                ]},
                "arkGrids": null, "arkPassiveKarma": null
            },
            "aplConfig": "",
            "skillData": [{
                "name": "프리즈매틱 미러", "gameSkillId": 19110,
                "skillControlType": "Point", "skillSlot": "Awakening",
                "cooldown": 100.0, "castTimesMs": [100],
                "hits": [{"effectId": 191101, "damageRatio": [1.0], "fixedDamage": [1.0]}],
                "properties": {}
            }, {
                "name": "게이지 타격", "gameSkillId": 19030,
                "skillControlType": "Normal", "skillSlot": "Normal", "maxUses": 1,
                "cooldown": 1.0, "castTimesMs": [100],
                "hits": [{
                    "effectId": 190301, "damageRatio": [1.0], "fixedDamage": [1.0],
                    "ultimatePointGain": 10000.0
                }],
                "properties": {}
            }]
        });

        let profiles = builder::build(&request.to_string()).expect("build should succeed");
        let (_result, trace) = engine::trace_one(&profiles, 1, 60_000);
        let awakening_casts = trace.casts.iter()
            .filter(|cast| cast.skill_name == "프리즈매틱 미러")
            .map(|cast| cast.time)
            .collect::<Vec<_>>();

        assert_eq!(awakening_casts, vec![0.0, 50.05]);
    }

    #[test]
    fn disabling_pet_only_turns_off_the_summoned_stat_buff() {
        let request = |enabled| {
            serde_json::json!({
                "character": {
                    "name": "test_arcana", "className": "아르카나", "stats": {},
                    "bracelet": null, "stone": null, "arkPassive": null,
                    "arkGrids": null, "arkPassiveKarma": null
                },
                "enablePetBuff": enabled,
                "petBuffType": "치명",
                "petTalents": {
                    "additionalDamage": 2.0,
                    "typeDamage": 3.0,
                    "mainStatPercent": 4.0
                }
            })
        };

        let disabled = builder::build(&request(false).to_string()).expect("build should succeed");
        assert_eq!(disabled.stat.crit, 0.0);
        assert_eq!(disabled.stat.base_main_stat, 0.0);
        assert!((disabled.stat.main_stat_mul - 1.04).abs() < 1e-9);
        assert_eq!(disabled.stat.additional_damage["pet:추가피해"], 0.02);
        assert_eq!(disabled.stat.type_damage["pet:계열피해"], 0.03);

        let enabled = builder::build(&request(true).to_string()).expect("build should succeed");
        assert_eq!(enabled.stat.crit, 160.0);
        assert!((enabled.stat.main_stat_mul - 1.04).abs() < 1e-9);
        assert_eq!(enabled.stat.additional_damage["pet:추가피해"], 0.02);
        assert_eq!(enabled.stat.type_damage["pet:계열피해"], 0.03);
    }

    #[test]
    fn collection_combat_stats_add_once_and_remain_separate_from_main_stat_and_pet() {
        let mut request = serde_json::json!({
            "character": { "name": "test", "className": "아르카나", "stats": { "crit": 691, "swiftness": 1692 } },
            "CollectionStats": 870
        });
        let before = builder::build(&request.to_string()).unwrap();
        request["collectionCombatStats"] = serde_json::json!({
            "crit": 76, "specialization": 75, "swiftness": 77,
            "domination": 79, "endurance": 71, "expertise": 75
        });
        let after = builder::build(&request.to_string()).unwrap();
        assert_eq!(before.stat.crit, 0.0);
        assert_eq!(before.stat.swiftness, 0.0);
        assert_eq!(after.stat.crit, 76.0);
        assert_eq!(after.stat.specialization, 75.0);
        assert_eq!(after.stat.swiftness, 77.0);
        assert_eq!(after.stat.domination, 79.0);
        assert_eq!(after.stat.endurance, 71.0);
        assert_eq!(after.stat.expertise, 75.0);
        assert_eq!(after.stat.base_main_stat, before.stat.base_main_stat);
        request["enablePetBuff"] = serde_json::json!(true);
        request["petBuffType"] = serde_json::json!("치명");
        let with_pet = builder::build(&request.to_string()).unwrap();
        assert_eq!(with_pet.stat.crit, 236.0);
        assert_eq!(with_pet.stat.swiftness, 77.0);
        request["collectionCombatStats"]["crit"] = serde_json::json!(-1);
        assert!(builder::build(&request.to_string()).is_err());
    }

    #[test]
    fn collection_species_damage_has_its_own_source_and_rejects_negative_values() {
        let mut request = serde_json::json!({
            "character": { "name": "test", "className": "아르카나", "stats": {} },
            "collectionTypeDamage": 5,
            "enablePetBuff": false,
            "petTalents": { "typeDamage": 0.5 }
        });
        let built = builder::build(&request.to_string()).unwrap();
        assert_eq!(built.stat.type_damage["collection:카드도감계열피해"], 0.05);
        assert_eq!(built.stat.type_damage["pet:계열피해"], 0.005);
        request["collectionTypeDamage"] = serde_json::json!(-1);
        assert!(builder::build(&request.to_string()).is_err());
    }
}
