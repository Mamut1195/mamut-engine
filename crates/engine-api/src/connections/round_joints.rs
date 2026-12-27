//! Joints of round tubes: a chord that bends as a ring, fits of tests, and the shear around each
//! branch.
use super::tubes::Chord;
use super::{invalid, missing, named, Object, Options, Piece};
use crate::extensions::{nonempty, optional};
use engine_connections::round_tube::{mean_radius, GapFit, RoundBranch, RoundFit};
use engine_connections::yield_line::plastic_moment;
use engine_core::math;
use engine_core::EResult;
use serde::Deserialize;
use std::f64::consts::PI;

/// Round chord with its branches.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundJoint {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub diameter: f64,
    pub thickness: f64,
    pub stress: f64,
    pub branches: Vec<Object<RoundInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub ring: Option<Object<RingInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub punching: Option<Object<RoundPunching>>,
    #[serde(default, deserialize_with = "optional")]
    pub chord: Option<Object<Chord>>,
    #[serde(default)]
    pub actions: Vec<Object<RoundLoad>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundInput {
    diameter: f64,
    /// From the chord to the branch, rad.
    angle: f64,
    /// Around the chord, clockwise from its top, rad.
    #[serde(default)]
    around: f64,
    #[serde(default, deserialize_with = "optional")]
    pub fit: Option<Object<ChordFit>>,
}

/// What tests say that the chord resists, over its stress and the square of its thickness.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChordFit {
    axial: Object<Fit>,
    #[serde(default, deserialize_with = "optional")]
    in_plane: Option<Object<Fit>>,
    #[serde(default, deserialize_with = "optional")]
    out_of_plane: Option<Object<Fit>>,
    /// Of the three shares together; 1 adds them, which is safe.
    #[serde(default = "ones")]
    pub exponents: [f64; 3],
}

fn ones() -> [f64; 3] {
    [1.0; 3]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit {
    coefficient: f64,
    width: [f64; 2],
    width_below: f64,
    slenderness_exponent: f64,
    #[serde(default, deserialize_with = "optional")]
    gap: Option<Object<GapInput>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GapInput {
    length: f64,
    slenderness: [f64; 2],
    constant: f64,
    power: [f64; 2],
    exponential: [f64; 2],
}

/// Length of the chord that bends as a ring, m.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RingInput {
    pub length: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundPunching {
    pub stress: f64,
}

/// What each branch brings, in the order of the branches.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Along each branch, tension positive, N.
    pub forces: Vec<f64>,
    /// In the plane of each branch and the chord, and out of it, N·m.
    #[serde(default)]
    moments: Vec<[f64; 2]>,
    /// Of the chord over what it resists, tension positive.
    #[serde(default)]
    pub chord_stress: f64,
}

impl RoundLoad {
    /// Of a branch: force normal to the chord, N, and moments along and across it, N·m.
    pub fn on_chord(&self, i: usize, angle: f64) -> (f64, [f64; 2]) {
        let [inside, out] = self.moments.get(i).copied().unwrap_or_default();
        let sin = math::sin(angle);
        (self.forces[i] * sin, [inside, out * sin])
    }
}

impl Fit {
    fn value(&self, branch: f64, chord: [f64; 2]) -> EResult<f64> {
        let fit = RoundFit {
            coefficient: self.coefficient,
            width: self.width,
            width_below: self.width_below,
            slenderness_exponent: self.slenderness_exponent,
            gap: self.gap.as_ref().map(|Object(g)| GapFit {
                gap: g.length,
                slenderness: g.slenderness,
                constant: g.constant,
                power: g.power,
                exponential: g.exponential,
            }),
        };
        fit.value(branch, chord)
    }
}

impl RoundJoint {
    pub fn chord(&self) -> [f64; 2] {
        [self.diameter, self.thickness]
    }

    pub fn branches(&self) -> Vec<RoundBranch> {
        let branches = self.branches.iter().map(|Object(b)| RoundBranch {
            diameter: b.diameter,
            angle: b.angle,
            around: b.around,
        });
        branches.collect()
    }

    /// Of a branch: force across the chord, N, and moments times the sine of its angle, N·m, that
    /// its fit gives.
    pub fn fitted(&self, i: usize) -> EResult<Option<[Option<f64>; 3]>> {
        let Object(branch) = &self.branches[i];
        let Some(Object(fit)) = &branch.fit else {
            return Ok(None);
        };
        let base = self.stress * self.thickness * self.thickness;
        let value = |fit: &Object<Fit>| Ok(base * fit.0.value(branch.diameter, self.chord())?);
        let moment = |fit: &Option<Object<Fit>>| {
            let value = fit.as_ref().map(value).transpose()?;
            Ok(value.map(|v| v * branch.diameter))
        };
        Ok(Some([
            Some(value(&fit.axial)?),
            moment(&fit.in_plane)?,
            moment(&fit.out_of_plane)?,
        ]))
    }

    /// What the stress of the chord leaves of its strength at each branch.
    pub fn left(&self, load: &RoundLoad) -> EResult<Option<Vec<f64>>> {
        let Some(Object(chord)) = &self.chord else {
            return Ok(None);
        };
        let widths = self.branches.iter().map(|b| b.0.diameter / self.diameter);
        let left = widths.map(|w| chord.factor(load.chord_stress, w));
        Ok(Some(left.collect::<EResult<_>>()?))
    }

    /// The ring takes the branches at one place of the chord, so no two of them share a part of
    /// its turn: with a gap along the chord, their forces would hide each other.
    fn check_ring(&self, branches: &[RoundBranch]) -> EResult<()> {
        let Some(Object(ring)) = &self.ring else {
            return Ok(());
        };
        if ring.length <= 0.0 {
            return Err(invalid("the `length` of `ring` must be strictly positive."));
        }
        let half = |b: &RoundBranch| {
            let width = b.diameter / self.diameter;
            math::atan2(width, math::sqrt(1.0 - width * width))
        };
        for (i, one) in branches.iter().enumerate() {
            one.saddles(self.chord(), 0.0, 0.0)
                .map_err(crate::concrete_sections::within(format!("branch {i}")))?;
            for (j, other) in branches.iter().enumerate().skip(i + 1) {
                let turn = 2.0 * PI;
                let apart = (one.around - other.around).abs();
                let apart = apart - turn * (apart / turn).floor();
                if apart.min(turn - apart) < half(one) + half(other) - 1e-9 {
                    return Err(invalid(format!(
                        "branches {i} and {j} meet the same part of the chord, so they are not at the same place along it: `ring` does not see the gap. Use the `fit` of each branch, or one piece for each.",
                    )));
                }
            }
        }
        Ok(())
    }

    fn check_load(&self, load: &RoundLoad) -> EResult<()> {
        let count = self.branches.len();
        if load.forces.len() != count || !(load.moments.is_empty() || load.moments.len() == count) {
            return Err(invalid(
                "`forces`, and `moments` if given, have one entry for each branch.",
            ));
        }
        if load.chord_stress != 0.0 && self.chord.is_none() {
            return Err(missing(
                "`chord_stress` needs `chord`, its effect on the strength.",
            ));
        }
        self.left(load)?;
        for (i, Object(branch)) in self.branches.iter().enumerate() {
            let [inside, out] = load.moments.get(i).copied().unwrap_or_default();
            let fit = branch.fit.as_ref().map(|Object(f)| f);
            let lost = |name: &str| {
                missing(format!(
                    "the moment of branch {i} needs `{name}` in its `fit`."
                ))
            };
            if inside != 0.0
                && (fit.is_some_and(|f| f.in_plane.is_none())
                    || fit.is_none() && self.ring.is_some())
            {
                // The ring only bends in its own plane.
                return Err(lost("in_plane"));
            }
            if out != 0.0 && fit.is_some_and(|f| f.out_of_plane.is_none()) {
                return Err(lost("out_of_plane"));
            }
        }
        Ok(())
    }
}

named!(RoundJoint);

impl Piece for RoundJoint {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn width(&self) -> usize {
        1 + 5 * self.branches.len()
    }
    fn check(&self, _: &Options) -> EResult<()> {
        if self.branches.is_empty() {
            return Err(invalid("it needs `branches`."));
        }
        mean_radius(self.chord())?;
        plastic_moment(self.thickness, self.stress)?;
        let branches = self.branches();
        for (i, branch) in branches.iter().enumerate() {
            let place = crate::concrete_sections::within(format!("branch {i}"));
            branch.check(self.diameter).map_err(&place)?;
            self.fitted(i).map_err(&place)?;
            if let Some(Object(fit)) = &self.branches[i].0.fit {
                if fit.exponents.iter().any(|e| *e < 1.0) {
                    return Err(place(invalid("`exponents` are at least 1.")));
                }
            }
        }
        self.check_ring(&branches)?;
        if self.punching.as_ref().is_some_and(|p| p.0.stress <= 0.0) {
            return Err(invalid(
                "the `stress` of `punching` must be strictly positive.",
            ));
        }
        for Object(load) in &self.actions {
            let place = crate::concrete_sections::within(format!("action {}", load.id));
            self.check_load(load).map_err(place)?;
        }
        Ok(())
    }
}
