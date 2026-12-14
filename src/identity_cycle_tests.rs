use crate::{builder, engine, profile_transfer};

#[test]
fn slayer_reused_effect_gains_hold_at_9999_then_activate_and_exhaust() {
    let profile = builder::build_raid(include_str!(
        "../fixtures/identity-cycle/slayer-shared-effect.json"
    ))
    .unwrap();
    let (_, trace) = engine::trace_one(&profile, 42, 180000);
    let events = &trace.identity_events;
    let entry = events
        .iter()
        .position(|e| e.phase == 1)
        .expect("never entered burst");
    assert!(events[..entry]
        .iter()
        .any(|e| e.phase == 0 && e.gauge == 9999.));
    assert!(
        events[entry].time > 10.,
        "entered before another measured hit filled the final point"
    );
    assert!(events.iter().any(|e| e.phase == 2), "never exhausted");
    let ground = trace
        .damage_events
        .iter()
        .find(|e| !e.resource_gains.is_empty())
        .expect("missing measured gain");
    assert!(ground
        .resource_gains
        .iter()
        .any(|e| e.resource == "Fury" && e.amount == 287.));
}

#[test]
fn sourced_sorceress_build_enters_drains_exits_and_reenters_in_one_combat() {
    let profile = builder::build_raid(include_str!(
        "../fixtures/identity-cycle/sorceress-request.json"
    ))
    .unwrap();
    assert_eq!(
        profile
            .identity_cycle
            .as_ref()
            .unwrap()
            .rules
            .hit_gains
            .len(),
        31
    );
    let (result, trace) = engine::trace_one(&profile, 42, 240000);
    let entries = trace
        .casts
        .iter()
        .filter(|c| c.skill_name == "마력 방출")
        .count();
    assert!(
        entries >= 2,
        "expected repeat automatic entry, got {entries}"
    );
    assert!(result.total_damage > 0.);
    let serialized = profile_transfer::encode(&profile).unwrap();
    let restored = profile_transfer::decode(&serialized).unwrap();
    assert_eq!(
        serde_json::to_value(&engine::trace_one(&restored, 42, 240000).0).unwrap(),
        serde_json::to_value(&result).unwrap()
    );
}

#[test]
fn six_existing_builds_compile_into_live_profiles_and_preserve_worker_transport() {
    for (name, text) in [
        (
            "igniter",
            include_str!("../fixtures/identity-cycle/sorceress-igniter.json"),
        ),
        (
            "reflux",
            include_str!("../fixtures/identity-cycle/sorceress-reflux.json"),
        ),
        (
            "technique",
            include_str!("../fixtures/identity-cycle/berserker-technique.json"),
        ),
        (
            "mayhem",
            include_str!("../fixtures/identity-cycle/berserker-mayhem.json"),
        ),
        (
            "punisher",
            include_str!("../fixtures/identity-cycle/slayer-punisher.json"),
        ),
        (
            "predator",
            include_str!("../fixtures/identity-cycle/slayer-predator.json"),
        ),
    ] {
        let profile = builder::build_raid(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let original = engine::trace_one(&profile, 42, 180000);
        assert!(original.0.total_damage > 0., "{name}");
        let events = &original.1.identity_events;
        if name == "reflux" {
            assert!(events.iter().all(|e| e.phase == 0));
            assert!(
                original.1.casts.iter().any(|c| c.skill_name == "점멸"),
                "reflux never spent its meter"
            );
        } else if name == "mayhem" {
            assert!(events.iter().any(|e| e.phase == 1 && e.stacks > 0));
            assert!(events.iter().all(|e| e.phase != 2));
        } else {
            assert!(events.iter().any(|e|e.phase==profile.identity_cycle.as_ref().unwrap().rules.active_phase),"{name}: never entered");
            assert!(
                events
                    .windows(2)
                    .any(|p| p[0].phase != 0 && p[1].phase == 0
                        || p[0].phase == 1 && p[1].phase == 2),
                "{name}: never exited"
            );
        }
        if name == "technique" {
            for stage in 1..=3 {
                assert!(
                    original
                        .1
                        .casts
                        .iter()
                        .any(|c| c.skill_name == format!("블러디 러쉬 {stage}")),
                    "rush stage {stage} missing"
                );
            }
        }
        let restored =
            profile_transfer::decode(&profile_transfer::encode(&profile).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&original.0).unwrap(),
            serde_json::to_value(&engine::trace_one(&restored, 42, 180000).0).unwrap(),
            "{name}"
        );
    }
}
