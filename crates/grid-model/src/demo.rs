//! Built-in deterministic example networks.
//!
//! These are also the Studio's starting scenarios. They are ordinary model
//! builders, validated like any user input; failures are returned, not hidden.

use crate::bus::BusKind;
use crate::error::ModelError;
use crate::generator::{CostCurve, Generator};
use crate::ids::{BusId, GeneratorId, LineId, LoadId, TransformerId};
use crate::line::Line;
use crate::load::Load;
use crate::network::Network;
use crate::transformer::Transformer;

/// A meshed three-bus, 230 kV network with one slack and one PV generator.
///
/// Bus 0 is the angle reference; bus 1 holds 1.01 pu; bus 2 carries the load.
pub fn three_bus() -> Result<Network, ModelError> {
    let mut network = Network::new("Three-bus mesh")?
        .with_base_mva(100.0)?
        .with_frequency(50.0)?;
    network.add_bus(
        crate::bus::Bus::new(BusId::from_raw(0), "North", 230.0, BusKind::Slack)?
            .with_voltage_setpoint(1.02)?
            .with_layout(0.20, 0.50)?,
    )?;
    network.add_bus(
        crate::bus::Bus::new(BusId::from_raw(1), "Mid", 230.0, BusKind::Pv)?
            .with_voltage_setpoint(1.01)?
            .with_layout(0.50, 0.25)?,
    )?;
    network.add_bus(
        crate::bus::Bus::new(BusId::from_raw(2), "South", 230.0, BusKind::Pq)?
            .with_voltage_setpoint(1.0)?
            .with_layout(0.80, 0.55)?
            .with_shunt(0.0, 12.0)?,
    )?;
    network.add_line(
        Line::new(
            LineId::from_raw(0),
            "North-Mid",
            BusId::from_raw(0),
            BusId::from_raw(1),
            2.0,
            20.0,
        )?
        .with_rating(250.0)?
        .with_charging(2.5e-4)?,
    )?;
    network.add_line(
        Line::new(
            LineId::from_raw(1),
            "Mid-South",
            BusId::from_raw(1),
            BusId::from_raw(2),
            3.0,
            30.0,
        )?
        .with_rating(200.0)?
        .with_charging(2.0e-4)?,
    )?;
    network.add_line(
        Line::new(
            LineId::from_raw(2),
            "North-South",
            BusId::from_raw(0),
            BusId::from_raw(2),
            4.0,
            40.0,
        )?
        .with_rating(200.0)?
        .with_charging(2.0e-4)?,
    )?;
    network.add_generator(
        Generator::new(
            GeneratorId::from_raw(0),
            "North Gen",
            BusId::from_raw(0),
            100.0,
            300.0,
        )?
        .with_p_limits(20.0, 300.0)?
        .with_q_limits(-150.0, 200.0)?
        .with_rating(350.0)?
        .with_cost(CostCurve::new(500.0, 28.0, 0.006)?)?
        .with_dynamics(5.0, 4.0, 2.0)?,
    )?;
    network.add_generator(
        Generator::new(
            GeneratorId::from_raw(1),
            "Mid Gen",
            BusId::from_raw(1),
            80.0,
            200.0,
        )?
        .with_p_limits(10.0, 200.0)?
        .with_q_limits(-80.0, 120.0)?
        .with_rating(220.0)?
        .with_cost(CostCurve::new(300.0, 22.0, 0.010)?)?
        .with_dynamics(4.0, 5.0, 2.5)?,
    )?;
    network.add_load(Load::new(
        LoadId::from_raw(0),
        "South City",
        BusId::from_raw(2),
        150.0,
        45.0,
    )?)?;
    Ok(network)
}

/// A five-bus, 110 kV network combining a transformer and a weakly meshed loop.
///
/// Generation is deliberately cheap at bus 1 and expensive at bus 3 so that
/// economic dispatch has an interior solution.
pub fn five_bus() -> Result<Network, ModelError> {
    let mut network = Network::new("Five-bus valley")?
        .with_base_mva(100.0)?
        .with_frequency(60.0)?;
    let layout = [
        (0.18, 0.50),
        (0.42, 0.20),
        (0.45, 0.78),
        (0.72, 0.32),
        (0.82, 0.70),
    ];
    let names = ["Hydro", "Gas", "Junction", "Steel", "Town"];
    let kinds = [
        BusKind::Slack,
        BusKind::Pv,
        BusKind::Pq,
        BusKind::Pq,
        BusKind::Pq,
    ];
    for index in 0..5 {
        network.add_bus(
            crate::bus::Bus::new(
                BusId::from_raw(index as u32),
                names[index],
                if index == 4 { 230.0 } else { 110.0 },
                kinds[index],
            )?
            .with_voltage_setpoint(if index == 0 { 1.01 } else { 1.0 })?
            .with_layout(layout[index].0, layout[index].1)?,
        )?;
    }
    let lines = [
        (0u32, 1u32, 1.2, 12.0, 180.0),
        (0, 2, 1.5, 15.0, 160.0),
        (1, 2, 0.8, 9.0, 160.0),
        (1, 3, 1.0, 11.0, 140.0),
        (2, 3, 1.1, 12.0, 140.0),
    ];
    for (index, (from, to, r, x, rating)) in lines.into_iter().enumerate() {
        network.add_line(
            Line::new(
                LineId::from_raw(index as u32),
                format!("LINE-{index}"),
                BusId::from_raw(from),
                BusId::from_raw(to),
                r,
                x,
            )?
            .with_rating(rating)?
            .with_charging(1.5e-4)?,
        )?;
    }
    network.add_transformer(
        Transformer::new(
            TransformerId::from_raw(0),
            "Town Transformer",
            BusId::from_raw(3),
            BusId::from_raw(4),
            120.0,
            0.08,
            0.008,
        )?
        .with_tap(1.02)?,
    )?;
    network.add_generator(
        Generator::new(
            GeneratorId::from_raw(0),
            "Hydro Unit",
            BusId::from_raw(0),
            45.0,
            120.0,
        )?
        .with_q_limits(-40.0, 80.0)?
        .with_rating(140.0)?
        .with_cost(CostCurve::new(200.0, 14.0, 0.004)?)?
        .with_dynamics(3.0, 4.0, 1.8)?,
    )?;
    network.add_generator(
        Generator::new(
            GeneratorId::from_raw(1),
            "Gas Unit",
            BusId::from_raw(1),
            80.0,
            200.0,
        )?
        .with_q_limits(-60.0, 100.0)?
        .with_rating(220.0)?
        .with_cost(CostCurve::new(700.0, 32.0, 0.012)?)?
        .with_dynamics(5.0, 5.0, 2.2)?,
    )?;
    network.add_generator(
        Generator::new(
            GeneratorId::from_raw(2),
            "Steel CHP",
            BusId::from_raw(3),
            30.0,
            80.0,
        )?
        .with_q_limits(-30.0, 50.0)?
        .with_rating(90.0)?
        .with_cost(CostCurve::new(150.0, 18.0, 0.009)?)?
        .with_dynamics(3.5, 5.0, 2.0)?,
    )?;
    network.add_load(Load::new(
        LoadId::from_raw(0),
        "Steel Works",
        BusId::from_raw(3),
        60.0,
        25.0,
    )?)?;
    network.add_load(Load::new(
        LoadId::from_raw(1),
        "Junction",
        BusId::from_raw(2),
        35.0,
        12.0,
    )?)?;
    network.add_load(Load::new(
        LoadId::from_raw(2),
        "Town",
        BusId::from_raw(4),
        45.0,
        18.0,
    )?)?;
    Ok(network)
}

/// Two-bus radial network used in analytic tests and tutorials.
pub fn two_bus() -> Result<Network, ModelError> {
    let mut network = Network::new("Two-bus radial")?
        .with_base_mva(100.0)?
        .with_frequency(50.0)?;
    network.add_bus(
        crate::bus::Bus::new(BusId::from_raw(0), "Source", 110.0, BusKind::Slack)?
            .with_layout(0.2, 0.5)?,
    )?;
    network.add_bus(
        crate::bus::Bus::new(BusId::from_raw(1), "Load", 110.0, BusKind::Pq)?
            .with_layout(0.8, 0.5)?,
    )?;
    network.add_line(
        Line::new(
            LineId::from_raw(0),
            "Radial",
            BusId::from_raw(0),
            BusId::from_raw(1),
            1.0,
            10.0,
        )?
        .with_rating(120.0)?,
    )?;
    network.add_generator(
        Generator::new(
            GeneratorId::from_raw(0),
            "Source Gen",
            BusId::from_raw(0),
            50.0,
            100.0,
        )?
        .with_q_limits(-60.0, 60.0)?,
    )?;
    network.add_load(Load::new(
        LoadId::from_raw(0),
        "Load",
        BusId::from_raw(1),
        50.0,
        20.0,
    )?)?;
    Ok(network)
}

/// Default network shown by the Studio.
pub fn studio_demo() -> Result<Network, ModelError> {
    three_bus()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demos_validate() {
        for network in [
            three_bus().expect("demo"),
            five_bus().expect("demo"),
            two_bus().expect("demo"),
        ] {
            network.validate().expect("valid demo");
            assert!(network.topology().is_connected());
            assert!(network.topology().all_islands_referenced());
        }
    }

    #[test]
    fn three_bus_has_expected_shape() {
        let network = three_bus().expect("demo");
        assert_eq!(network.buses().len(), 3);
        assert_eq!(network.lines().len(), 3);
        assert_eq!(network.generators().len(), 2);
        assert_eq!(network.loads().len(), 1);
        assert!((network.summary().load_mw - 150.0).abs() < 1e-12);
    }

    #[test]
    fn five_bus_has_transformer() {
        let network = five_bus().expect("demo");
        assert_eq!(network.transformers().len(), 1);
        assert_eq!(network.buses().len(), 5);
        assert_eq!(network.frequency_hz(), 60.0);
    }
}
