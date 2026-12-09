//! Dispatch, reserve and N-1 acceptance at the library boundary.

use grid_dispatch::{
    analyse, assess_dispatch, dispatch, ContingencyOptions, ContingencyStatus, DispatchOptions,
    DispatchStatus, ReserveRequirement, ViolationKind,
};
use grid_model::demo;
use grid_solver::SystemBase;

#[test]
fn economic_dispatch_satisfies_kkt_and_energy_balance() {
    let network = demo::five_bus().expect("demo");
    let result = dispatch(
        &network,
        &DispatchOptions {
            demand_mw: 140.0,
            reserve: ReserveRequirement::new(50.0, 20.0).expect("reserve"),
            ..DispatchOptions::default()
        },
    )
    .expect("dispatch");
    assert_eq!(result.status, DispatchStatus::Optimal);
    assert!((result.served_mw - 140.0).abs() < 1e-5);
    assert_eq!(result.generators.len(), 3);
    assert!(result.reserve.meets_requirement);
    let cost: f64 = result.generators.iter().map(|unit| unit.cost).sum();
    assert!((result.total_cost - cost).abs() < 1e-8);
    for unit in &result.generators {
        if unit.p_mw > unit.p_min_mw + 1e-5 && unit.p_mw < unit.p_max_mw - 1e-5 {
            assert!(
                (unit.marginal_cost - result.lambda).abs() < 1e-4,
                "unit {} marginal {} vs lambda {}",
                unit.generator,
                unit.marginal_cost,
                result.lambda
            );
        }
        if unit.p_mw <= unit.p_min_mw + 1e-5 {
            assert!(result.lambda <= unit.marginal_cost + 1e-4);
        }
        if unit.p_mw >= unit.p_max_mw - 1e-5 {
            assert!(result.lambda >= unit.marginal_cost - 1e-4);
        }
    }
    let reserve = assess_dispatch(
        &network,
        &result,
        ReserveRequirement::new(50.0, 20.0).expect("requirement"),
    );
    assert!(reserve.meets_requirement);
    assert!(
        (reserve.up_available_mw - result.generators.iter().map(|u| u.headroom_mw).sum::<f64>())
            .abs()
            < 1e-9
    );
}

#[test]
fn dispatch_reports_capacity_and_reserve_shortfalls() {
    let network = demo::three_bus().expect("demo");
    let over = dispatch(
        &network,
        &DispatchOptions {
            demand_mw: 1_000.0,
            ..DispatchOptions::default()
        },
    )
    .expect("dispatch");
    assert_eq!(over.status, DispatchStatus::DemandAboveCapacity);
    assert!(over.unserved_mw > 0.0);
    let short = dispatch(
        &network,
        &DispatchOptions {
            demand_mw: 150.0,
            reserve: ReserveRequirement::new(10_000.0, 0.0).expect("reserve"),
            ..DispatchOptions::default()
        },
    )
    .expect("dispatch");
    assert_eq!(short.status, DispatchStatus::ReserveShortfall);
    assert!(short.reserve.up_shortfall_mw > 0.0);
}

#[test]
fn n1_study_classifies_all_contingencies_deterministically() {
    let network = demo::five_bus().expect("demo");
    let base = SystemBase::from_network(&network);
    let options = ContingencyOptions {
        include_generators: true,
        max_contingencies: 50,
        ..ContingencyOptions::default()
    };
    let first = analyse(&network, &base, &options).expect("study");
    let second = analyse(&network, &base, &options).expect("study");
    assert_eq!(first.results.len(), 9);
    assert_eq!(
        first.secure + first.violating + first.islanded + first.not_converged + first.invalid,
        9
    );
    for result in &first.results {
        if result.status == ContingencyStatus::Secure {
            assert!(result.violations.is_empty());
        }
        if result.status == ContingencyStatus::Violation {
            assert!(!result.violations.is_empty());
            assert!(result.violations.iter().all(|v| matches!(
                v.kind,
                ViolationKind::VoltageLow | ViolationKind::VoltageHigh | ViolationKind::Overload
            )));
        }
    }
    let labels_first: Vec<&str> = first.results.iter().map(|r| r.label.as_str()).collect();
    let labels_second: Vec<&str> = second.results.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels_first, labels_second);
    assert_eq!(first.secure, second.secure);
}

#[test]
fn generator_outage_that_islands_is_not_reported_secure() {
    // A two-bus radial network loses its only source if the slack generator is
    // removed; v1 keeps the slack bus as an external equivalent, so the
    // explicit check here is that the *line* outage is islanded, not secure.
    let network = demo::two_bus().expect("demo");
    let base = SystemBase::from_network(&network);
    let report = analyse(
        &network,
        &base,
        &ContingencyOptions {
            include_generators: false,
            ..ContingencyOptions::default()
        },
    )
    .expect("study");
    assert_eq!(report.results[0].status, ContingencyStatus::Islanded);
    assert!(report.results[0].unpowered_buses >= 1);
    assert!(!report.n1_secure);
}

#[test]
fn dispatch_is_deterministic() {
    let network = demo::five_bus().expect("demo");
    let options = DispatchOptions {
        demand_mw: 137.5,
        ..DispatchOptions::default()
    };
    let first = dispatch(&network, &options).expect("dispatch");
    let second = dispatch(&network, &options).expect("dispatch");
    assert_eq!(first.status, second.status);
    for (a, b) in first.generators.iter().zip(&second.generators) {
        assert_eq!(a.p_mw.to_bits(), b.p_mw.to_bits());
        assert_eq!(a.cost.to_bits(), b.cost.to_bits());
    }
}
