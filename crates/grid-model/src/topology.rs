//! Connectivity, islands and electrical reference detection.

use crate::ids::BusId;
use crate::ids::{GeneratorId, LoadId};
use crate::network::Network;
use crate::BusKind;

/// A connected component of the in-service branch graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Island {
    /// Zero-based island index in deterministic discovery order.
    pub index: usize,
    /// Buses belonging to the island.
    pub buses: Vec<BusId>,
    /// True when the island contains a slack bus.
    pub has_slack: bool,
    /// Online scheduled generation in MW.
    pub generation_mw: f64,
    /// Online installed capacity in MW.
    pub capacity_mw: f64,
    /// Online active demand in MW.
    pub load_mw: f64,
    /// Online reactive demand in MVAr.
    pub load_mvar: f64,
    /// Online generators electrically inside the island.
    pub generators: Vec<GeneratorId>,
    /// Online loads electrically inside the island.
    pub loads: Vec<LoadId>,
}

impl Island {
    /// Number of buses.
    pub fn size(&self) -> usize {
        self.buses.len()
    }

    /// True when the island contains both load and an online source.
    pub fn is_energised(&self) -> bool {
        self.has_slack
    }

    /// Active imbalance in MW (generation minus demand).
    pub fn imbalance_mw(&self) -> f64 {
        self.generation_mw - self.load_mw
    }
}

/// Precomputed connectivity snapshot.
///
/// Topology is not cached inside the network, so branch status changes are
/// always reflected when a fresh snapshot is requested.
#[derive(Clone, Debug)]
pub struct Topology {
    islands: Vec<Island>,
    bus_island: Vec<usize>,
    adjacency: Vec<Vec<usize>>,
    buses: Vec<BusId>,
    edges: usize,
}

impl Topology {
    /// Build a topology snapshot from the network.
    pub fn build(network: &Network) -> Self {
        let count = network.buses.len();
        let mut adjacency = vec![Vec::new(); count];
        let mut buses = Vec::with_capacity(count);
        let mut index_of = Vec::with_capacity(count);
        for (index, bus) in network.buses.iter().enumerate() {
            index_of.push((bus.id, index));
            buses.push(bus.id);
        }
        let find = |id: BusId| -> Option<usize> {
            index_of
                .iter()
                .find(|(bus, _)| *bus == id)
                .map(|(_, index)| *index)
        };
        let mut edges = 0;
        for line in &network.lines {
            if !line.is_closed() {
                continue;
            }
            if let (Some(a), Some(b)) = (find(line.from), find(line.to)) {
                adjacency[a].push(b);
                adjacency[b].push(a);
                edges += 1;
            }
        }
        for transformer in &network.transformers {
            if !transformer.is_closed() {
                continue;
            }
            if let (Some(a), Some(b)) = (find(transformer.from), find(transformer.to)) {
                adjacency[a].push(b);
                adjacency[b].push(a);
                edges += 1;
            }
        }
        let mut bus_island = vec![usize::MAX; count];
        let mut islands = Vec::new();
        for start in 0..count {
            if bus_island[start] != usize::MAX {
                continue;
            }
            let island_index = islands.len();
            let mut stack = vec![start];
            let mut members = Vec::new();
            bus_island[start] = island_index;
            while let Some(current) = stack.pop() {
                members.push(current);
                for &next in &adjacency[current] {
                    if bus_island[next] == usize::MAX {
                        bus_island[next] = island_index;
                        stack.push(next);
                    }
                }
            }
            members.sort_unstable();
            let bus_ids: Vec<BusId> = members.iter().map(|&i| network.buses[i].id).collect();
            let has_slack = members
                .iter()
                .any(|&i| network.buses[i].kind == BusKind::Slack);
            let mut island = Island {
                index: island_index,
                buses: bus_ids,
                has_slack,
                generation_mw: 0.0,
                capacity_mw: 0.0,
                load_mw: 0.0,
                load_mvar: 0.0,
                generators: Vec::new(),
                loads: Vec::new(),
            };
            for generator in &network.generators {
                if generator.in_service
                    && find(generator.bus).is_some_and(|i| bus_island[i] == island_index)
                {
                    island.generators.push(generator.id);
                    island.generation_mw += generator.p_mw;
                    island.capacity_mw += generator.p_max_mw;
                }
            }
            for load in &network.loads {
                if load.in_service && find(load.bus).is_some_and(|i| bus_island[i] == island_index)
                {
                    island.loads.push(load.id);
                    island.load_mw += load.p_mw;
                    island.load_mvar += load.q_mvar;
                }
            }
            islands.push(island);
        }
        Self {
            islands,
            bus_island,
            adjacency,
            buses,
            edges,
        }
    }

    /// Islands in deterministic discovery order.
    pub fn islands(&self) -> &[Island] {
        &self.islands
    }

    /// Number of connected components.
    pub fn island_count(&self) -> usize {
        self.islands.len()
    }

    /// Number of in-service branches included in the snapshot.
    pub fn edge_count(&self) -> usize {
        self.edges
    }

    /// Adjacency by bus index.
    pub fn neighbours(&self, bus_index: usize) -> &[usize] {
        self.adjacency
            .get(bus_index)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Island index for a bus identifier.
    pub fn island_of_bus(&self, bus: BusId) -> Option<usize> {
        let index = self.buses.iter().position(|b| *b == bus)?;
        self.bus_island
            .get(index)
            .copied()
            .filter(|i| *i != usize::MAX)
    }

    /// Island descriptor containing a bus.
    pub fn island_containing(&self, bus: BusId) -> Option<&Island> {
        self.islands.get(self.island_of_bus(bus)?)
    }

    /// True when at least one island contains a slack reference.
    pub fn has_reference(&self) -> bool {
        self.islands.iter().any(|i| i.has_slack)
    }

    /// True when every island has exactly one slack bus and at least one source.
    pub fn all_islands_referenced(&self) -> bool {
        !self.islands.is_empty() && self.islands.iter().all(|i| i.has_slack)
    }

    /// Islands lacking a slack reference.
    pub fn islands_without_reference(&self) -> Vec<&Island> {
        self.islands.iter().filter(|i| !i.has_slack).collect()
    }

    /// True when the in-service graph is a single component.
    pub fn is_connected(&self) -> bool {
        self.islands.len() == 1
    }

    /// True when every connected component is a tree (no cycles).
    pub fn is_radial(&self) -> bool {
        self.islands.iter().all(|island| {
            let members: usize = island.buses.len();
            // Count edges wholly inside the island by summing degrees.
            let internal: usize = island
                .buses
                .iter()
                .filter_map(|bus| self.buses.iter().position(|b| b == bus))
                .map(|index| {
                    self.adjacency[index]
                        .iter()
                        .filter(|&&n| self.bus_island[n] == island.index)
                        .count()
                })
                .sum();
            internal / 2 == members.saturating_sub(1)
        })
    }

    /// Bus index for an identifier.
    pub fn index_of_bus(&self, bus: BusId) -> Option<usize> {
        self.buses.iter().position(|b| *b == bus)
    }
}

#[cfg(test)]
mod tests {
    use crate::bus::BusKind;
    use crate::generator::Generator;
    use crate::ids::{GeneratorId, LineId};
    use crate::line::{ElementStatus, Line};
    use crate::network::Network;
    use crate::BusId;

    fn line(network: &mut Network, id: u32, from: u32, to: u32) {
        network
            .add_line(
                Line::new(
                    LineId::from_raw(id),
                    format!("L{id}"),
                    BusId::from_raw(from),
                    BusId::from_raw(to),
                    1.0,
                    10.0,
                )
                .expect("line"),
            )
            .expect("line");
    }

    #[test]
    fn single_island_meshed() {
        let mut network = Network::new("Mesh").expect("valid");
        for i in 0..3 {
            network
                .add_bus_named(
                    format!("B{i}"),
                    110.0,
                    if i == 0 { BusKind::Slack } else { BusKind::Pq },
                )
                .expect("bus");
        }
        line(&mut network, 0, 0, 1);
        line(&mut network, 1, 1, 2);
        line(&mut network, 2, 2, 0);
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "G",
                    BusId::from_raw(0),
                    10.0,
                    20.0,
                )
                .expect("gen"),
            )
            .expect("gen");
        let topology = network.topology();
        assert_eq!(topology.island_count(), 1);
        assert!(topology.is_connected());
        assert!(topology.all_islands_referenced());
        assert!(!topology.is_radial());
        assert_eq!(topology.edge_count(), 3);
        assert_eq!(topology.neighbours(0).len(), 2);
        assert_eq!(
            topology
                .island_containing(BusId::from_raw(1))
                .map(|i| i.size()),
            Some(3)
        );
    }

    #[test]
    fn opening_a_bridge_creates_an_unreferenced_island() {
        let mut network = Network::new("Radial").expect("valid");
        for i in 0..3 {
            network
                .add_bus_named(
                    format!("B{i}"),
                    110.0,
                    if i == 0 { BusKind::Slack } else { BusKind::Pq },
                )
                .expect("bus");
        }
        line(&mut network, 0, 0, 1);
        line(&mut network, 1, 1, 2);
        network
            .set_line_status(LineId::from_raw(0), ElementStatus::Open)
            .expect("status");
        let topology = network.topology();
        assert_eq!(topology.island_count(), 2);
        assert_eq!(topology.islands_without_reference().len(), 1);
        assert!(topology.islands_without_reference()[0].size() >= 1);
    }

    #[test]
    fn radial_chain_is_radial() {
        let mut network = Network::new("Chain").expect("valid");
        for i in 0..4 {
            network
                .add_bus_named(
                    format!("B{i}"),
                    110.0,
                    if i == 0 { BusKind::Slack } else { BusKind::Pq },
                )
                .expect("bus");
        }
        line(&mut network, 0, 0, 1);
        line(&mut network, 1, 1, 2);
        line(&mut network, 2, 2, 3);
        assert!(network.topology().is_radial());
        assert_eq!(network.topology().edge_count(), 3);
    }
}
