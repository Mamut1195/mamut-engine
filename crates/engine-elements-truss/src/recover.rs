//! Axial equilibrium dN/dx=−q; N(x)=N_elástico+N_ΔT+qL(1/2−x/L).
//!
//! The own weight also bends the bar as a beam on two hinges, with w across the axis:
//! V(x)=w(L/2−x) and |M(x)|=w x(L−x)/2, at most wL²/8. It needs no inertia. The product of
//! N by the deflection is not included, because a truss does not know its inertia.
use crate::{finite, geometry::Geometry, invalid, loads, stiffness, LinearTruss};
use engine_contracts::{ElementOutput, MemberLoad, StationResult};
use engine_core::{EResult, Real};

pub(crate) fn output(
    bar: &LinearTruss,
    g: &Geometry,
    u: &[Real],
    committed: &[Real],
    member_loads: &[MemberLoad],
    stations: &[Real],
) -> EResult<ElementOutput> {
    let elastic = stiffness::axial(bar, g, u, committed)?;
    // Constant tension-positive thermal axial. Independent of L, and present
    // when the displacement is zero. A gradient is not added here.
    let n = finite(elastic + bar.fixed_end_temperature_axial, "N (N)")?;
    let mut q = 0.0;
    for load in member_loads {
        q = finite(q + loads::axial(g, load)?, "Sum of axial q (N/m)")?;
    }
    let half = finite(q * (g.length / 2.0), "qL/2 (N)")?;
    let mut end_forces_local = vec![0.0; 2 * g.axes];
    end_forces_local[0] = finite(-n - half, "Action i (N)")?;
    end_forces_local[g.axes] = finite(n - half, "Action j (N)")?;
    // Half of the transverse weight, N, and the shear at the ends that balances it.
    let bending = loads::transverse(g, member_loads)?.map(|w| w * (g.length / 2.0));
    for (axis, half) in bending.into_iter().enumerate().take(g.axes - 1) {
        finite(half, "wL/2 (N)")?;
        if half != 0.0 {
            end_forces_local[1 + axis] = -half;
            end_forces_local[g.axes + 1 + axis] = -half;
        }
    }
    let mut out = Vec::new();
    out.try_reserve_exact(stations.len())
        .map_err(|_| invalid("Could not allocate memory for result stations."))?;
    for &position in stations {
        finite(position, "Station x/L")?;
        if !(0.0..=1.0).contains(&position) {
            return Err(invalid("Station is outside [0,1]."));
        }
        // This form avoids overflowing qL when both end actions fit.
        let axial = finite(n + half * (1.0 - 2.0 * position), "Station N (N)")?;
        let mut forces_local = [axial, 0.0, 0.0, 0.0, 0.0, 0.0];
        let [y, z] = bending;
        if y != 0.0 || z != 0.0 {
            let shear = 1.0 - 2.0 * position;
            let arm = position * (1.0 - position) * g.length;
            forces_local[1] = y * shear;
            forces_local[2] = z * shear;
            forces_local[4] = finite(z * arm, "Station My (N·m)")?;
            forces_local[5] = finite(-y * arm, "Station Mz (N·m)")?;
        }
        out.push(StationResult {
            position,
            forces_local,
        });
    }
    let stations = out;
    Ok(ElementOutput {
        end_forces_local,
        stations,
    })
}
