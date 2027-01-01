//! What `foundations` gives of the ground under a footing besides its checks: the springs of its
//! base, and the resistance to a pull with the ground over it.
use super::{invalid, missing, not_negative, positive, Footing, Options, STRAIGHT};
use crate::concrete_members::named;
use crate::concrete_sections::{unique, within};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_core::{Dof, EResult};
use engine_geo::base_springs;
use engine_geo::pile::capacity::{Friction, Shaft};
use engine_geo::pile::uplift::{Base, Cover};
use serde::Deserialize;

/// Static springs of a footing on an elastic half space; see [`engine_geo::base_springs`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BaseSprings {
    pub footing: String,
    /// Of the ground at the strain that it will have, Pa.
    shear_modulus: f64,
    poisson: f64,
    /// Of the base, with firm ground against the sides, m. Without it, the base is at the surface.
    #[serde(default)]
    depth: f64,
}

/// Springs at the center of a base, in the directions of its sides.
pub(crate) struct Springs {
    pub at: [f64; 3],
    /// Axes of the footing, if they are not those of the model.
    pub rotation: Option<[[f64; 3]; 3]>,
    pub list: [(Dof, f64); 6],
}

/// A footing that pulls up the ground over it, as those of a tower.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pullout {
    pub footing: String,
    /// Cases and combinations.
    pub strength: Vec<String>,
    /// From the surface down to the base.
    cover: Vec<Object<CoverInput>>,
    /// Weight of the foundation less that of the ground in its place, N.
    #[serde(default)]
    foundation: f64,
    /// Of the sides of the cone with the vertical, rad.
    #[serde(default, deserialize_with = "optional")]
    cone_angle: Option<f64>,
    /// Adds the prism over the base with the `friction` of its cover.
    #[serde(default)]
    vertical_shear: bool,
    #[serde(default, deserialize_with = "optional")]
    bearing_above: Option<Object<Above>>,
    #[serde(default, deserialize_with = "optional")]
    resistance_factor: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CoverInput {
    thickness: f64,
    /// Submerged under water, N/m³.
    unit_weight: f64,
    /// On the sides of the prism, at the top and at the bottom of the layer, Pa.
    #[serde(default, deserialize_with = "optional")]
    friction: Option<[f64; 2]>,
}

/// The base pulls through the ground above it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Above {
    #[serde(default)]
    shaft_area: f64,
    /// Pa.
    resistance: f64,
}

impl BaseSprings {
    fn find(&self, e: &Execution, footing: &Footing) -> EResult<Springs> {
        let k = base_springs::Base {
            width_x: footing.size[0],
            width_y: footing.size[1],
            depth: self.depth,
            shear_modulus: self.shear_modulus,
            poisson: self.poisson,
        }
        .stiffness()?;
        let axes = footing.axes()?;
        let [x, y] = footing.center(e)?;
        let top = super::place(e, footing.node)?[2];
        Ok(Springs {
            at: [x, y, top - footing.thickness],
            rotation: ((axes[0][0] - 1.0).abs() > STRAIGHT).then_some(axes),
            list: [
                (Dof::Ux, k.x),
                (Dof::Uy, k.y),
                (Dof::Uz, k.z),
                (Dof::Rx, k.rotation_x),
                (Dof::Ry, k.rotation_y),
                (Dof::Rz, k.rotation_z),
            ],
        })
    }
}

impl Pullout {
    /// Factored resistance by each method asked for, N.
    pub fn resisted(&self, footing: &Footing) -> EResult<Vec<(&'static str, f64)>> {
        let base = Base::Rectangle(footing.size);
        let cover = self.cover.iter().map(|c| Cover {
            thickness: c.0.thickness,
            unit_weight: c.0.unit_weight,
        });
        let cover: Vec<_> = cover.collect();
        let mut found = Vec::with_capacity(3);
        if let Some(angle) = self.cone_angle {
            found.push(("cone", base.cone(&cover, angle, self.foundation)?.total));
        }
        if self.vertical_shear {
            let mut pieces = Vec::new();
            let mut top = 0.0;
            for Object(layer) in &self.cover {
                let bottom = top + layer.thickness;
                if let Some(resistance) = layer.friction {
                    pieces.push(Friction {
                        depths: [top, bottom],
                        resistance,
                    });
                }
                top = bottom;
            }
            if pieces.is_empty() {
                return Err(missing("`vertical_shear` needs `friction` in its `cover`."));
            }
            let sides = Shaft::new(base.perimeter(), pieces)?;
            let held = base.vertical_shear(&cover, &sides, self.foundation)?;
            found.push(("vertical_shear", held.total));
        }
        if let Some(Object(above)) = &self.bearing_above {
            let held = base.bearing_above(above.shaft_area, above.resistance)?;
            found.push(("bearing_above", held + self.foundation));
        }
        let factor = self.resistance_factor.unwrap_or(1.0);
        Ok(found
            .into_iter()
            .map(|(m, held)| (m, factor * held))
            .collect())
    }

    fn check(&self, footing: &Footing, known: Option<&[&str]>) -> EResult<()> {
        if self.strength.is_empty() {
            return Err(invalid("it needs `strength`."));
        }
        named(known, &self.strength).map_err(missing)?;
        if self.resistance_factor.is_some_and(|f| !positive(f)) {
            return Err(invalid("`resistance_factor` must be strictly positive."));
        }
        let friction = self.cover.iter().filter_map(|c| c.0.friction);
        if !friction.flatten().all(not_negative) {
            return Err(invalid("`friction` cannot be negative."));
        }
        let found = self.resisted(footing)?;
        if found.is_empty() {
            return Err(invalid(
                "it needs `cone_angle`, `vertical_shear`, or `bearing_above`.",
            ));
        }
        if found.iter().any(|(_, held)| !positive(*held)) {
            return Err(invalid("nothing holds the footing down."));
        }
        Ok(())
    }
}

impl Options {
    pub fn springs(&self, e: &Execution, footing: &Footing) -> EResult<Option<Springs>> {
        let mut all = self.base_springs.iter().map(|s| &s.0);
        let asked = all.find(|s| s.footing == footing.id);
        asked.map(|s| s.find(e, footing)).transpose()
    }

    pub(super) fn check_ground(&self, e: &Execution, known: Option<&[&str]>) -> EResult<()> {
        unique(
            "base springs of footing",
            self.base_springs.iter().map(|s| &s.0.footing),
        )?;
        for Object(springs) in &self.base_springs {
            let place = within(format!("base springs of footing {}", springs.footing));
            self.footing(&springs.footing)
                .and_then(|footing| springs.find(e, footing))
                .map_err(place)?;
        }
        unique(
            "pullout of footing",
            self.pullouts.iter().map(|p| &p.0.footing),
        )?;
        for Object(pullout) in &self.pullouts {
            let place = within(format!("pullout of footing {}", pullout.footing));
            let footing = self.footing(&pullout.footing).map_err(&place)?;
            if self.straps_of(&footing.id).next().is_some() {
                return Err(place(invalid("a footing with a strap has none.")));
            }
            pullout.check(footing, known).map_err(place)?;
        }
        Ok(())
    }
}
