//! Settlement of saturated sand as the pore pressure of the earthquake drains, with the relations
//! of Yoshimine et al. in the form of Idriss and Boulanger (2008) and of Yi (2010).
use super::{finite, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Test that stands for the density of a sand: the `clean_sand` of an
/// [`Assessment`](super::Assessment).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Density {
    /// Blows `(N1)60cs`; Idriss and Boulanger.
    Blows(Real),
    /// Tip resistance `qc1Ncs`, over 100 kPa; Idriss and Boulanger.
    Cone(Real),
    /// Shear wave velocity `Vs1cs`, m/s; Yi.
    Velocity(Real),
}

/// Saturated sand layer after an earthquake.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SandLayer {
    /// Thickness, m.
    pub thickness: Real,
    /// Its density.
    pub density: Density,
    /// Factor of safety against liquefaction; `None` does not strain.
    pub factor: Option<Real>,
}

/// Strains of a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strain {
    /// Largest shear strain in the earthquake; `None` if the relation gives no bound, as the one
    /// of Yi for low factors. The volume strain does not grow from 8 % of it.
    pub shear: Option<Real>,
    /// Vertical strain as the water drains.
    pub volume: Real,
}

/// Settlement of the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Settlement {
    /// At the surface, m.
    pub total: Real,
    /// Strains of each layer, in the order given.
    pub strains: Vec<Strain>,
}

/// Settlement of level ground as the pore pressure of an earthquake drains: the vertical strain
/// of each layer times its thickness.
///
/// The ground does not spread sideways and carries no building: the shear under a footing, and
/// sand that comes out to the surface, add to it. It does not count the sand above the water
/// table, which also densifies. Observed settlements scatter to half and twice the computed ones.
/// Densities under the data of the relations take the strain of the lowest one.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a thickness or factor that is
/// not positive, or a negative density.
pub fn reconsolidation(layers: &[SandLayer]) -> EResult<Settlement> {
    let mut total = 0.0;
    let mut strains = Vec::with_capacity(layers.len());
    for layer in layers {
        let strain = strain(layer.density, layer.factor)?;
        total += strain.volume * positive(layer.thickness, "thickness (m)")?;
        strains.push(strain);
    }
    finite(total, "settlement (m)")?;
    Ok(Settlement { total, strains })
}

/// A relation at one density.
struct Relation {
    /// Factor of safety under which the shear strain is the limiting one.
    lowest_factor: Real,
    /// Largest shear strain of the sand.
    limit: Option<Real>,
    /// Exponent of the volume strain.
    exponent: Real,
}

impl Relation {
    fn new(density: Density) -> EResult<Self> {
        let limit = |root: Real| {
            let t = root.max(0.0);
            Some(1.859 * t * t * t)
        };
        Ok(match density {
            Density::Blows(n) => {
                let root = math::sqrt(not_negative(n, "blow count")?);
                let r = root.max(math::sqrt(7.0));
                Self {
                    lowest_factor: 0.032 + 0.69 * r - 0.13 * r * r,
                    limit: limit(1.1 - root / math::sqrt(46.0)),
                    exponent: -0.369 * root,
                }
            }
            Density::Cone(q) => {
                let power = |least: Real| math::powf(q.max(least), 0.264);
                not_negative(q, "tip resistance")?;
                let (t, r) = (power(21.0), power(69.0));
                Self {
                    lowest_factor: -11.74 + 8.34 * r - 1.371 * r * r,
                    limit: limit(2.163 - 0.478 * t),
                    exponent: 2.551 - 1.147 * t,
                }
            }
            Density::Velocity(v) => {
                let v = not_negative(v, "shear wave velocity (m/s)")?.max(140.0);
                let t = math::powf(v / 100.0, 1.976);
                Self {
                    lowest_factor: 0.032 + 0.836 * t - 0.190 * t * t,
                    limit: None,
                    exponent: -0.449 * t,
                }
            }
        })
    }
}

fn strain(density: Density, factor: Option<Real>) -> EResult<Strain> {
    let relation = Relation::new(density)?;
    let least = relation.lowest_factor;
    let shear = match factor {
        None => Some(0.0),
        Some(f) if positive(f, "factor of safety")? >= 2.0 => Some(0.0),
        Some(f) if f <= least => relation.limit,
        Some(f) => {
            let shear = 0.035 * (2.0 - f) * (1.0 - least) / (f - least);
            Some(relation.limit.map_or(shear, |l| shear.min(l)))
        }
    };
    let volume = 1.5 * math::exp(relation.exponent) * shear.map_or(0.08, |s| s.min(0.08));
    Ok(Strain { shear, volume })
}
