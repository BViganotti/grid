//! One thousand randomized networks: every case converges with a validated
//! residual or fails explicitly. Silent failure is a test failure.

use grid_fuzz::{generate_network, Rng};
use grid_solver::{compute_flows, solve_load_flow, LoadFlowOptions, SystemBase};

#[test]
fn one_thousand_random_grids_are_explicit() {
    let mut rng = Rng::new(0x5eed_1234_abcd_9876);
    let options = LoadFlowOptions::default();
    let mut converged = 0usize;
    let mut nonconverged = 0usize;
    let mut rejected = 0usize;
    for iteration in 0..1_000 {
        let network = generate_network(&mut rng).unwrap_or_else(|| {
            panic!("generator produced an invalid model at iteration {iteration}")
        });
        let base = SystemBase::from_network(&network);
        match solve_load_flow(&network, &base, &options) {
            Ok(flow) if flow.converged() => {
                converged += 1;
                assert!(flow.max_mismatch() <= options.tolerance);
                assert!(flow.residual_history.len() <= options.max_iterations + 1);
                let flows = compute_flows(&network, &base, &flow).expect("converged flows");
                assert!(flows.balance_residual_mw().abs() < 1e-5);
                assert!(flows.balance_residual_mvar().abs() < 1e-4);
            }
            Ok(flow) => {
                nonconverged += 1;
                assert!(!flow.converged());
                assert!(!matches!(flow.status, grid_solver::SolveStatus::Converged));
                assert!(!flow.residual_history.is_empty());
                assert!(flow.max_mismatch().is_finite());
            }
            Err(error) => {
                rejected += 1;
                assert!(!error.to_string().is_empty());
            }
        }
    }
    assert_eq!(converged + nonconverged + rejected, 1_000);
    assert!(converged > 700, "only {converged} converged");
    assert!(nonconverged + rejected < 300);
}
