//! Struts and ties for Python, from `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::call;
use engine_design::struts::{strut_width, Concrete, Grid, NodeForce, Truss, TrussBar, Zone};
use pyo3::prelude::*;

/// Nodes, bars with their strengths in compression and tension, and supports.
type TrussValues = (
    Vec<[f64; 2]>,
    Vec<([usize; 2], f64, f64)>,
    Vec<(usize, [bool; 2])>,
);
/// Thickness, stress of the struts, faces, and sides and stress of each node.
type ConcreteValues = (f64, f64, [f64; 2], Vec<([f64; 2], f64)>);
/// Names and points of the nodes, nodes in each plane, and names, parts, and nodes of the bars.
type LayoutValues = (
    Vec<(String, [f64; 2])>,
    usize,
    Vec<(String, String, [usize; 2])>,
);
/// Factor, forces, reactions, and shares of the faces.
type Resisted = (f64, Vec<f64>, Vec<[f64; 2]>, Vec<f64>);

fn as_concrete((thickness, strut_stress, faces, zones): ConcreteValues) -> Concrete {
    let zone = |(size, stress)| Zone { size, stress };
    Concrete {
        thickness,
        strut_stress,
        faces,
        zones: zones.into_iter().map(zone).collect(),
    }
}

/// Strength of each strut between two nodes.
#[pyfunction]
pub fn truss_struts(
    py: Python<'_>,
    concrete: ConcreteValues,
    nodes: Vec<[f64; 2]>,
    struts: Vec<[usize; 2]>,
) -> PyResult<Vec<f64>> {
    let concrete = as_concrete(concrete);
    call(py, || {
        let strength = |bar: &[usize; 2]| concrete.strut(&nodes, *bar);
        struts.iter().map(strength).collect()
    })
}

#[pyfunction]
pub fn truss_grid(
    py: Python<'_>,
    planes: Vec<f64>,
    faces: [f64; 2],
    node: [f64; 2],
    columns: Option<usize>,
) -> PyResult<LayoutValues> {
    let grid = Grid {
        planes,
        faces,
        node,
        columns,
    };
    let layout = call(py, || grid.layout())?;
    let nodes = layout.nodes.iter().enumerate();
    let nodes = nodes.map(|(i, at)| (layout.node_name(i), *at)).collect();
    let bars = layout.bars.iter();
    let bars = bars.map(|b| (b.name(), format!("{:?}", b.part).to_lowercase(), b.nodes));
    Ok((nodes, layout.columns, bars.collect()))
}

#[pyfunction]
pub fn truss_strength(
    py: Python<'_>,
    truss: TrussValues,
    fixed: Vec<NodeForce>,
    load: Vec<NodeForce>,
    concrete: Option<ConcreteValues>,
) -> PyResult<Option<Resisted>> {
    let (nodes, bars, supports) = truss;
    call(py, || {
        let bar = |(nodes, compression, tension)| TrussBar {
            nodes,
            compression,
            tension,
        };
        let mut truss = Truss::new(nodes, bars.into_iter().map(bar).collect(), supports)?;
        if let Some(concrete) = concrete {
            truss = truss.within(&as_concrete(concrete))?;
        }
        let strength = truss.strength(&fixed, &load)?;
        Ok(strength.map(|s| (s.factor, s.forces, s.reactions, s.faces)))
    })
}

#[pyfunction]
pub fn truss_strut_width(py: Python<'_>, bearing: f64, tie: f64, angle: f64) -> PyResult<f64> {
    call(py, || strut_width(bearing, tie, angle))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(truss_strength, module)?)?;
    module.add_function(wrap_pyfunction!(truss_struts, module)?)?;
    module.add_function(wrap_pyfunction!(truss_grid, module)?)?;
    module.add_function(wrap_pyfunction!(truss_strut_width, module)?)
}
