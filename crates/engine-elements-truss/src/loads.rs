//! Global uniform axial forces; explicit rejection of moments/transverse loads.
//! The own weight is the exception: a bar at any angle has it. Each node receives half,
//! and N varies along the bar with the axial part. The part across the axis bends the
//! bar between its hinges: that shear and moment follow from statics alone.
//!
//! Uniform temperature on a bar fixed at both ends is a separate axial resultant.
//! It is not a `MemberLoad`: a force per length cannot keep N constant and
//! independent of L. A thermal gradient is not represented.
use crate::{finite, geometry::Geometry, invalid, vector as check_vector, LinearTruss};
use engine_contracts::MemberLoad;
use engine_core::{EResult, Real};

fn in_plane(g: &Geometry, force: &[Real; 3]) -> EResult<()> {
    check_vector(force, 3, "Weight (N/m)")?;
    if g.axes == 2 && force[2] != 0.0 {
        return Err(invalid("Truss: the weight is outside the XY plane."));
    }
    Ok(())
}

/// Part of the own weight along local y and z; zero for the other loads.
pub(crate) fn transverse(g: &Geometry, loads: &[MemberLoad]) -> EResult<[Real; 2]> {
    let mut q = [0.0; 2];
    for load in loads {
        let MemberLoad::Weight { force_per_length } = load else {
            continue;
        };
        for (q, axis) in q.iter_mut().zip(g.transverse()) {
            let part: Real = axis.iter().zip(force_per_length).map(|(a, f)| a * f).sum();
            *q = finite(*q + part, "Transverse weight (N/m)")?;
        }
    }
    Ok(q)
}

pub(crate) fn axial(g: &Geometry, load: &MemberLoad) -> EResult<Real> {
    if let MemberLoad::Weight { force_per_length } = *load {
        in_plane(g, &force_per_length)?;
        let mut q = 0.0;
        for (d, f) in g.d.iter().zip(force_per_length) {
            q = finite(q + d * f, "Axial weight (N/m)")?;
        }
        return Ok(q);
    }
    let (force, moment) = load.uniform()?;
    check_vector(&force, 3, "q (N/m)")?;
    check_vector(&moment, 3, "Moment per length (N)")?;
    if moment != [0.0; 3] || (g.axes == 2 && force[2] != 0.0) {
        return Err(invalid(
            "Truss: moments or out-of-plane loads are not allowed.",
        ));
    }
    let mut q = 0.0;
    for (d, f) in g.d.iter().zip(force).take(g.axes) {
        q = finite(q + d * f, "q axial (N/m)")?;
    }
    // Relative projection tolerance: rounding only, without an absolute threshold
    // that would allow a small transverse load to be omitted.
    let magnitude = force.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    for (d, f) in g.d.iter().zip(force).take(g.axes) {
        let residual = finite(f - q * d, "Transverse q (N/m)")?;
        if residual.abs() > 64.0 * f64::EPSILON * magnitude {
            return Err(invalid(
                "Truss: only uniform load parallel to the axis, with no transverse component.",
            ));
        }
    }
    Ok(q)
}
/// What a span load adds to the mean of N over the bar, besides EA(uj−ui)/L.
///
/// The bar stays straight, so Kg depends only on that mean. A uniform load adds
/// qL/2 at end i and −qL/2 at end j, whose mean is zero; a stress-free elongation
/// adds −EA ε₀ everywhere.
pub(crate) fn mean_axial(bar: &LinearTruss, g: &Geometry, load: &MemberLoad) -> EResult<Real> {
    match *load {
        MemberLoad::InitialStrain {
            axial,
            curvature: [0.0, 0.0],
        } => fixed_end_uniform_temperature(bar.ea, axial, 1.0),
        MemberLoad::InitialStrain { .. } => Err(invalid("Truss: no curvature is allowed.")),
        _ => self::axial(g, load).map(|_| 0.0),
    }
}
pub(crate) fn vector(g: &Geometry, load: &MemberLoad) -> EResult<Vec<Real>> {
    if let MemberLoad::Weight { force_per_length } = *load {
        in_plane(g, &force_per_length)?;
        return (0..2 * g.axes)
            .map(|i| {
                let half = force_per_length[i % g.axes] * (g.length / 2.0);
                finite(half, "Weight at the node (N)")
            })
            .collect();
    }
    let half = finite(axial(g, load)? * (g.length / 2.0), "Equivalent load (N)")?;
    (0..2 * g.axes)
        .map(|i| finite(half * g.d[i % g.axes], "Equivalent F (N)"))
        .collect()
}

/// Tension-positive axial force when both ends are fixed and ΔT is uniform.
///
/// N = -(E A α ΔT). The product E A α ΔT is the magnitude of the prevented
/// expansion. Length and direction do not enter. No gradient term is accepted.
pub(crate) fn fixed_end_uniform_temperature(
    ea: Real,
    alpha_per_kelvin: Real,
    delta_t_kelvin: Real,
) -> EResult<Real> {
    finite(alpha_per_kelvin, "α (1/K)")?;
    finite(delta_t_kelvin, "ΔT (K)")?;
    let expansion = finite(alpha_per_kelvin * delta_t_kelvin, "αΔT")?;
    let prevented = finite(ea * expansion, "EA αΔT (N)")?;
    // Tension positive: prevented expansion is compression.
    finite(-prevented, "N (N)")
}

/// Global joint forces of that restrained state, in `load_vector` order.
///
/// f = -N b with b = [-d, d]. Heating (N < 0) pushes the joints outward.
pub(crate) fn fixed_end_uniform_temperature_forces(
    g: &Geometry,
    axial_force: Real,
) -> EResult<Vec<Real>> {
    g.b()
        .into_iter()
        .map(|component| finite(-axial_force * component, "Equivalent F (N)"))
        .collect()
}
