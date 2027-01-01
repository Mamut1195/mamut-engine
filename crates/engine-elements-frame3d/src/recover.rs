//! Positive-face equilibrium: F′=−q, M′=−x×V−m.
use crate::{
    finite,
    geometry::{multiply, Geometry},
    invalid,
    loads::Loads,
    release, stiffness, EulerFrame3D,
};
use engine_contracts::{ElementOutput, MemberLoad, StationResult};
use engine_core::{EResult, Real};

pub(crate) fn output(
    beam: &EulerFrame3D,
    g: &Geometry,
    u: &[Real],
    member_loads: &[MemberLoad],
    stations: &[Real],
) -> EResult<ElementOutput> {
    let u: [Real; 12] = g.local_vector(u)?;
    let loads = Loads::new(g, member_loads)?;
    let f = release::load(
        beam,
        g,
        &loads.vector(g.length, beam.rigidity(), beam.shear_ratios(g.length)?)?,
    )?;
    // Kc u−fc is algebraically equal to K u_rec−f at retained DOFs.
    // Avoids subtracting huge forces from internal rotations; released rows are zero.
    let elastic = multiply(&stiffness::condensed(beam, g)?, &u)?;
    let mut ends = [0.0; 12];
    for i in 0..12 {
        ends[i] = finite(elastic[i] - f[i], "End action")?;
    }
    Ok(ElementOutput {
        end_forces_local: ends.to_vec(),
        stations: self::stations(g.length, &ends, &loads, stations)?,
    })
}

/// `[N, Vy, Vz, T, My, Mz]` that balance the end actions and the loads before each station.
pub(crate) fn stations(
    l: Real,
    ends: &[Real; 12],
    loads: &Loads,
    stations: &[Real],
) -> EResult<Vec<StationResult>> {
    let mut out = Vec::new();
    out.try_reserve_exact(stations.len())
        .map_err(|_| invalid("Could not allocate stations."))?;
    for &position in stations {
        out.push(StationResult {
            position,
            forces_local: station(l, ends, loads, position)?,
        });
    }
    Ok(out)
}

/// [`stations`] at one place.
pub(crate) fn station(
    l: Real,
    ends: &[Real; 12],
    loads: &Loads,
    position: Real,
) -> EResult<[Real; 6]> {
    finite(position, "Station x/L")?;
    if !(0.0..=1.0).contains(&position) {
        return Err(invalid("Station is outside [0,1]."));
    }
    let q = loads.uniform;
    let x = position * l;
    let d = loads.before(l, position)?;
    Ok([
        finite(-ends[0] - q[0] * x + d[0], "Station N")?,
        finite(-ends[1] - q[1] * x + d[1], "Station Vy")?,
        finite(-ends[2] - q[2] * x + d[2], "Station Vz")?,
        finite(-ends[3] - q[3] * x + d[3], "Station T")?,
        finite(
            -ends[4] - ends[2] * x - (q[2] * (x / 2.0)) * x - q[4] * x + d[4],
            "Station My",
        )?,
        finite(
            -ends[5] + ends[1] * x + (q[1] * (x / 2.0)) * x - q[5] * x + d[5],
            "Station Mz",
        )?,
    ])
}
