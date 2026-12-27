//! What reaches each piece of a member end, and the piece that governs a connection.
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Axial force, shear, and moment at the end of a member.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndForces {
    /// Axial force at the centroid, N; tension positive.
    pub axial: Real,
    /// Shear along the web, N.
    pub shear: Real,
    /// Moment, N·m; positive pulls the top flange.
    pub moment: Real,
}

impl EndForces {
    pub(crate) fn check(&self) -> EResult<()> {
        finite(self.axial, "axial force (N)")?;
        finite(self.shear, "shear (N)")?;
        finite(self.moment, "moment (N·m)").map(|_| ())
    }
}

/// Flanged section as two thin flanges and a web.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flanged {
    /// Areas of the top and bottom flanges, m².
    pub flanges: [Real; 2],
    /// Heights of the centers of both flanges, m, from any origin.
    pub heights: [Real; 2],
    /// Area of the web, m². It is a rectangle between the flanges, at its own center.
    pub web: Real,
    /// Height of the web itself, m.
    pub web_height: Real,
    /// Height of its center, m.
    pub web_center: Real,
}

/// Forces at the end of a member out of the plane of its web, at the centroid. With x along the
/// member and y up the web, z goes as in a right-handed system.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AcrossWeb {
    /// Shear along z, N.
    pub shear: Real,
    /// Moment about the web, N·m; positive pulls the edges of the flanges at −z.
    pub moment: Real,
    /// Moment about x, N·m, by the right-hand rule.
    pub torsion: Real,
}

/// Rule that divides the moment and axial force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    /// By area and inertia, as in the elastic section.
    Elastic,
    /// The flanges take everything as a couple; the web only takes shear. It suits thin webs
    /// and connections without moment capacity in the web.
    Flanges,
}

/// Forces that reach each piece. Together they equal those of the member.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shared {
    /// Force in the top flange, N; tension positive.
    pub top: Real,
    /// Force in the bottom flange, N.
    pub bottom: Real,
    /// Forces in the web, about its own center.
    pub web: EndForces,
}

impl Flanged {
    /// Doubly symmetric section of total `depth`, with its origin at the center.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not positive or flanges thicker than
    /// half the depth.
    pub fn symmetric(depth: Real, width: Real, flange: Real, web: Real) -> EResult<Self> {
        Self::plates(depth, [width; 2], [flange; 2], web)
    }

    /// Section of total `depth` whose flanges may differ: `widths` and thicknesses `flanges` of
    /// the top and the bottom one, with the origin at the middle of the depth.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not positive or flanges that leave no web.
    pub fn plates(depth: Real, widths: [Real; 2], flanges: [Real; 2], web: Real) -> EResult<Self> {
        let [mut areas, mut heights] = [[0.0; 2]; 2];
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            positive(widths[i], "flange width (m)")?;
            positive(flanges[i], "flange thickness (m)")?;
            areas[i] = widths[i] * flanges[i];
            heights[i] = side * (depth - flanges[i]) / 2.0;
        }
        positive(web, "web thickness (m)")?;
        let clear = positive(depth, "depth (m)")? - flanges[0] - flanges[1];
        positive(clear, "web height between flanges (m)")?;
        Ok(Self {
            flanges: areas,
            heights,
            web: web * clear,
            web_height: clear,
            web_center: (flanges[1] - flanges[0]) / 2.0,
        })
    }

    /// Height of the centroid, m.
    pub fn centroid(&self) -> Real {
        let [a, b] = self.flanges;
        let first = a * self.heights[0] + b * self.heights[1] + self.web * self.web_center;
        first / (a + b + self.web)
    }

    /// Divides axial force, shear, and moment, given at the centroid, among flanges and web.
    ///
    /// The bending of each flange about itself is left out, and the whole shear goes to the
    /// web.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn share(&self, end: &EndForces, sharing: Sharing) -> EResult<Shared> {
        end.check()?;
        self.check()?;
        let center = self.centroid();
        let [top, bottom] = self.heights.map(|y| y - center);
        if sharing == Sharing::Flanges {
            // Two forces whose sum is the axial force and whose moment is the moment.
            let arm = top - bottom;
            return Ok(Shared {
                top: (end.moment - end.axial * bottom) / arm,
                bottom: (end.axial * top - end.moment) / arm,
                web: EndForces {
                    axial: 0.0,
                    shear: end.shear,
                    moment: 0.0,
                },
            });
        }
        let web = self.web_center - center;
        let own = self.web * self.web_height * self.web_height / 12.0;
        let [a, b] = self.flanges;
        let area = a + b + self.web;
        let inertia = a * top * top + b * bottom * bottom + self.web * web * web + own;
        let force = |part: Real, y: Real| part * (end.axial / area + end.moment * y / inertia);
        Ok(Shared {
            top: force(a, top),
            bottom: force(b, bottom),
            web: EndForces {
                axial: force(self.web, web),
                shear: end.shear,
                moment: end.moment * own / inertia,
            },
        })
    }

    /// Shear and moment in the plane of the top and of the bottom flange, from the forces out of
    /// the plane of the web, given at the centroid.
    ///
    /// The web is thin and hinged by its bolts, so it takes none of them. Then the two shears
    /// come from equilibrium alone: they add up to the shear, and their couple is the torsion.
    /// Both flanges bend with the same curvature and share the moment by their `inertias` about
    /// the web, m⁴.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn share_across(&self, inertias: [Real; 2], load: &AcrossWeb) -> EResult<[[Real; 2]; 2]> {
        self.check()?;
        finite(load.shear, "shear across the web (N)")?;
        finite(load.moment, "moment about the web (N·m)")?;
        finite(load.torsion, "torsion (N·m)")?;
        for inertia in inertias {
            positive(inertia, "inertia of a flange about the web (m⁴)")?;
        }
        let center = self.centroid();
        let [top, bottom] = self.heights.map(|y| y - center);
        let arm = top - bottom;
        let moment = load.moment / (inertias[0] + inertias[1]);
        Ok([
            [
                (load.torsion - load.shear * bottom) / arm,
                moment * inertias[0],
            ],
            [
                (load.shear * top - load.torsion) / arm,
                moment * inertias[1],
            ],
        ])
    }

    fn check(&self) -> EResult<()> {
        positive(self.flanges[0], "top flange area (m²)")?;
        positive(self.flanges[1], "bottom flange area (m²)")?;
        positive(self.web, "web area (m²)")?;
        positive(self.web_height, "web height (m)")?;
        finite(self.web_center, "height of the web center (m)")?;
        if finite(self.heights[0], "height of the top flange (m)")?
            <= finite(self.heights[1], "height of the bottom flange (m)")?
        {
            return Err(invalid("The top flange must be above the bottom one."));
        }
        Ok(())
    }
}

/// One check of a connection: what reaches a piece and what it resists, in the same unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Name of the piece and of its limit, for the report.
    pub name: String,
    /// What reaches it.
    pub demand: Real,
    /// What it resists.
    pub strength: Real,
}

/// Check that uses most of its strength, and how much: up to 1 the connection resists.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for no checks, a negative demand, or a strength that is not
/// positive.
pub fn governing(checks: &[Check]) -> EResult<(&Check, Real)> {
    let mut worst: Option<(&Check, Real)> = None;
    for check in checks {
        not_negative(check.demand, &format!("demand of “{}”", check.name))?;
        positive(check.strength, &format!("strength of “{}”", check.name))?;
        let used = check.demand / check.strength;
        if worst.is_none_or(|w| used > w.1) {
            worst = Some((check, used));
        }
    }
    worst.ok_or_else(|| invalid("Give at least one check."))
}

/// Use of a piece that takes several effects at once, from the share of its strength that each
/// one uses alone: `(Σ shareᵉ)^(1/e)`. It grows in proportion to the load. With an exponent of 1
/// the shares add up, which is safe for any convex interaction; 2 is a circle.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a negative share or an exponent below 1.
pub fn combined(shares: &[Real], exponent: Real) -> EResult<Real> {
    if finite(exponent, "exponent of the interaction")? < 1.0 {
        return Err(invalid("The exponent of the interaction is at least 1."));
    }
    let mut most: Real = 0.0;
    for share in shares {
        most = most.max(not_negative(*share, "share of a strength")?);
    }
    if most == 0.0 {
        return Ok(0.0);
    }
    // Over the largest one, so that no power overflows.
    let sum: Real = shares.iter().map(|s| math::powf(s / most, exponent)).sum();
    Ok(most * math::powf(sum, 1.0 / exponent))
}
