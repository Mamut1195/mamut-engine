//! Loads of walls and slabs that change inside them or act on a side, and their temperature.
use crate::extensions::optional;
use crate::input::Execution;
use crate::shell_sections::Body;
use crate::shells::Input as Shell;
use engine_contracts::{ElementCtx, MemberLoad};
use engine_core::{EResult, EngineError};
use engine_elements_shell::ShellElement;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Change of temperature of some shells, linear between their faces.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Temperature {
    pub shells: Vec<u32>,
    /// At the middle between the faces.
    delta_t_kelvin: f64,
    /// Along local z.
    #[serde(default)]
    gradient_kelvin_per_m: f64,
    /// Only for shells without `section`, whose materials have their own.
    #[serde(default, deserialize_with = "optional")]
    alpha_per_kelvin: Option<f64>,
}

/// Force per area with a value at each node.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Varying {
    pub shell: u32,
    /// Global.
    #[serde(default, deserialize_with = "optional")]
    force_per_area: Option<Vec<[f64; 3]>>,
    /// Along the local +z.
    #[serde(default, deserialize_with = "optional")]
    pressure: Option<Vec<f64>>,
}

/// Force along a side, global, with a value at each of its two nodes.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edge {
    pub shell: u32,
    nodes: [u32; 2],
    force_per_length: [[f64; 3]; 2],
}

/// Those of one case.
#[derive(Clone, Default)]
pub(crate) struct Case {
    pub temperatures: Vec<Temperature>,
    pub varying: Vec<Varying>,
    pub edges: Vec<Edge>,
}

impl Case {
    /// The shell of every record.
    pub fn shells(&self) -> impl Iterator<Item = &u32> + Clone {
        let heated = self.temperatures.iter().flat_map(|l| &l.shells);
        let varying = self.varying.iter().map(|l| &l.shell);
        heated
            .chain(varying)
            .chain(self.edges.iter().map(|l| &l.shell))
    }

    pub fn is_empty(&self) -> bool {
        self.shells().next().is_none()
    }
}

fn invalid(text: String) -> EngineError {
    EngineError::new("ENG-E-0010", text)
}

enum Load<'a> {
    Temperature(&'a Temperature),
    Varying(&'a Varying),
    Edge(&'a Edge),
}

/// The loads of every case by shell.
pub(crate) struct ByShell<'a>(BTreeMap<u32, Vec<(usize, Load<'a>)>>);

impl<'a> ByShell<'a> {
    pub fn new(e: &'a Execution) -> Self {
        let mut all: BTreeMap<u32, Vec<_>> = BTreeMap::new();
        for (case, loads) in e.shell_loads.iter().enumerate() {
            let mut add = |shell, load| all.entry(shell).or_default().push((case, load));
            for load in &loads.temperatures {
                for shell in &load.shells {
                    add(*shell, Load::Temperature(load));
                }
            }
            for load in &loads.varying {
                add(load.shell, Load::Varying(load));
            }
            for load in &loads.edges {
                add(load.shell, Load::Edge(load));
            }
        }
        Self(all)
    }

    /// Adds those of a shell to its loads of each case.
    pub fn add_to(
        &self,
        loads: &mut [Vec<MemberLoad>],
        shell: &Shell,
        body: &Body<'_>,
        element: &dyn ShellElement,
        ctx: &ElementCtx<'_>,
    ) -> EResult<()> {
        for (case, load) in self.0.get(&shell.id).into_iter().flatten() {
            let nodal = |forces: Vec<f64>| MemberLoad::SurfaceNodal {
                forces: forces
                    .chunks_exact(6)
                    .map(|f| std::array::from_fn(|i| f[i]))
                    .collect(),
            };
            loads[*case].push(match load {
                Load::Temperature(load) => {
                    let free = body.free_strain(
                        load.alpha_per_kelvin,
                        load.delta_t_kelvin,
                        load.gradient_kelvin_per_m,
                    )?;
                    MemberLoad::SurfaceStrain {
                        membrane: free.membrane,
                        curvature: free.curvature,
                    }
                }
                Load::Varying(load) => {
                    match (&load.force_per_area, &load.pressure) {
                        (Some(force), None) => nodal(element.varying_load(ctx, force)?),
                        (None, Some(pressure)) => nodal(element.varying_pressure(ctx, pressure)?),
                        _ => return Err(invalid(
                            "Varying load: give `force_per_area` or `pressure`, one of them, with \
                             a value for each node."
                                .into(),
                        )),
                    }
                }
                Load::Edge(load) => {
                    let [a, b] = load.nodes;
                    let mut sides = shell.sides();
                    let found = sides.position(|side| side == [a, b] || side == [b, a]);
                    let side = found.ok_or_else(|| {
                        invalid(format!(
                            "Edge load: {a} and {b} are not the ends of a side of the shell."
                        ))
                    })?;
                    // From the first node of the side.
                    let [start, end] = load.force_per_length;
                    let forces = if shell.nodes[side] == a {
                        [start, end]
                    } else {
                        [end, start]
                    };
                    nodal(element.edge_load(ctx, side, forces)?)
                }
            });
        }
        Ok(())
    }
}
