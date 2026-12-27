//! Joints of rectangular tubes: what a face takes besides its bending, and two branches with a
//! gap or that overlap.
use super::{invalid, missing, named, Object, Options, Piece};
use crate::extensions::{nonempty, optional};
use engine_connections::overlap::{Overlap, OverlapBranch};
use engine_connections::tube_joint::{
    effective_width, uneven_branch, ChordEffect, FaceFit, Perimeter,
};
use engine_connections::yield_line::{plastic_moment, GapFace, TubeFace, TubeStrength};
use engine_core::math;
use engine_core::EResult;
use serde::Deserialize;
use std::f64::consts::PI;

/// Effect of the stress of the chord on the bending of its face.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Chord {
    constant: f64,
    linear: f64,
    square: f64,
    exponent: f64,
    over_width: bool,
    free_in_tension: bool,
}

impl Chord {
    /// Factor for a stress over the strength of the chord and a relative width of the branch.
    pub fn factor(&self, used: f64, width: f64) -> EResult<f64> {
        let effect = ChordEffect {
            constant: self.constant,
            linear: self.linear,
            square: self.square,
            exponent: self.exponent,
            over_width: self.over_width,
            free_in_tension: self.free_in_tension,
        };
        effect.factor(used, width)
    }
}

/// Shear of the face around a branch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Punching {
    pub stress: f64,
    coefficient: f64,
    ratio: f64,
    full_sides: usize,
}

/// Walls of a tube of which only a part works.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Walls {
    thickness: f64,
    stress: f64,
    coefficient: f64,
    ratio: f64,
    full_sides: usize,
}

/// Line around a branch, across and along the tube, on a face `[width, thickness]`.
fn perimeter(
    size: [f64; 2],
    face: [f64; 2],
    [coefficient, ratio]: [f64; 2],
    full_sides: usize,
) -> EResult<Perimeter> {
    // A plate along the tube has no sides across it.
    let effective = if size[0] == 0.0 {
        0.0
    } else {
        effective_width(size[0], [face[1], face[0]], coefficient, ratio)?
    };
    Ok(Perimeter {
        size,
        effective,
        full_sides,
    })
}

impl Punching {
    pub fn perimeter(&self, size: [f64; 2], face: [f64; 2]) -> EResult<Perimeter> {
        if self.stress <= 0.0 {
            return Err(invalid(
                "the `stress` of `punching` must be strictly positive.",
            ));
        }
        let own = [self.coefficient, self.ratio];
        let found = perimeter(size, face, own, self.full_sides)?;
        found.length()?;
        Ok(found)
    }
}

impl Walls {
    /// Axial force that a branch of some size across and along the tube resists, N.
    pub fn strength(&self, size: [f64; 2], face: [f64; 2]) -> EResult<f64> {
        let own = [self.coefficient, self.ratio];
        let around = perimeter(size, face, own, self.full_sides)?;
        uneven_branch(&around, self.thickness, self.stress)
    }

    /// Largest force per length of the walls under moments along and across the tube, N·m, and
    /// what they resist, N/m. The middle line of the walls takes them.
    fn bent(&self, size: [f64; 2], face: [f64; 2], moments: [f64; 2]) -> EResult<[f64; 2]> {
        let own = [self.coefficient, self.ratio];
        let mut around = perimeter(size, face, own, self.full_sides)?;
        around.size = around.size.map(|s| s - self.thickness);
        around.effective = (around.effective - self.thickness).max(0.0);
        Ok([around.peak(0.0, moments)?, self.thickness * self.stress])
    }
}

/// Two branches on the same face of a chord, with a gap or with an overlap.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TubeJoint {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of the face of the chord, m.
    pub width: f64,
    thickness: f64,
    stress: f64,
    #[serde(default, deserialize_with = "optional")]
    gap: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    overlap: Option<Object<OverlapInput>>,
    /// Between the yield lines at the walls, m; the width less one thickness without it.
    #[serde(default, deserialize_with = "optional")]
    clear_width: Option<f64>,
    branches: Vec<Object<Branch>>,
    #[serde(default, deserialize_with = "optional")]
    pub fit: Option<Object<Fit>>,
    #[serde(default, deserialize_with = "optional")]
    pub punching: Option<Object<Punching>>,
    #[serde(default, deserialize_with = "optional")]
    pub chord: Option<Object<Chord>>,
    #[serde(default, deserialize_with = "optional")]
    pub gap_shear: Option<Object<GapShear>>,
    #[serde(default)]
    pub actions: Vec<Object<BranchForces>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Branch {
    /// Across the chord and in the plane of the joint, square to the branch, m.
    size: [f64; 2],
    /// From the chord to the branch, rad.
    angle: f64,
    #[serde(default)]
    round: bool,
    #[serde(default, deserialize_with = "optional")]
    walls: Option<Object<Walls>>,
}

/// One branch that lands in part on the other.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverlapInput {
    /// Place of the branch on top.
    over: usize,
    length: f64,
    /// Of its effective width on the other branch, as in [`Walls`].
    coefficient: f64,
    ratio: f64,
    full_sides: f64,
    full_width: f64,
    #[serde(default, deserialize_with = "optional")]
    seam: Option<Object<Seam>>,
}

/// Shear between both branches and the face of the chord.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seam {
    stresses: [f64; 2],
    hidden: f64,
}

/// Fit of tests in place of the yield lines.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fit {
    coefficient: f64,
    width_exponent: f64,
    slenderness_exponent: f64,
}

/// Section of the chord that takes the shear between both branches.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GapShear {
    pub area: f64,
    pub stress: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BranchForces {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Along each branch, tension positive, N.
    pub forces: [f64; 2],
    /// Of each branch, in the plane of the joint and out of it, N·m.
    #[serde(default)]
    pub moments: [[f64; 2]; 2],
    /// Of the chord over what it resists, tension positive.
    #[serde(default)]
    pub chord_stress: f64,
}

impl BranchForces {
    fn turns(&self) -> bool {
        self.moments.as_flattened().iter().any(|m| *m != 0.0)
    }

    /// Moments of a branch on the face, along the chord and across it, N·m. The rest of the one
    /// out of the plane twists the branch about the line normal to the face.
    pub fn on_face(&self, branch: usize, angle: f64) -> [f64; 2] {
        let [inside, out] = self.moments[branch];
        [inside, out * math::sin(angle)]
    }
}

/// Overlap of a [`TubeJoint`] and its strengths.
pub(crate) struct Overlapped {
    pub joint: Overlap,
    /// Axial, of each branch, N.
    pub strengths: [f64; 2],
    /// Along the chord, N.
    pub seam: Option<f64>,
}

/// Geometry of a [`TubeJoint`].
pub(crate) struct Joined {
    pub face: GapFace,
    pub angles: [f64; 2],
    /// Of the branches over the chord.
    pub width: f64,
    pub plastic: f64,
}

impl TubeJoint {
    fn both(&self) -> EResult<[&Branch; 2]> {
        match self.branches.as_slice() {
            [Object(a), Object(b)] => Ok([a, b]),
            _ => Err(invalid(
                "a tube joint has two `branches`; for one, use `tube_faces`.",
            )),
        }
    }

    /// The strengths of the branches, if they overlap.
    pub fn overlapped(&self) -> EResult<Option<Overlapped>> {
        let Some(Object(own)) = &self.overlap else {
            return Ok(None);
        };
        let both = self.both()?;
        if own.over > 1 {
            return Err(invalid("`over` is the place of the branch on top, 0 or 1."));
        }
        let mut walls = Vec::new();
        for branch in both {
            let Some(Object(own)) = &branch.walls else {
                return Err(missing("with `overlap`, each branch needs its `walls`."));
            };
            if own.full_sides != 0 {
                return Err(invalid(
                    "with `overlap`, `full_sides` of `walls` is 0: `full_width` says when a wall works whole.",
                ));
            }
            walls.push(own);
        }
        let one = |i: usize| {
            let (branch, walls) = (both[i], walls[i]);
            let effective = effective_width(
                branch.size[0],
                [self.thickness, self.width],
                walls.coefficient,
                walls.ratio,
            )?;
            Ok(OverlapBranch {
                size: branch.size,
                round: branch.round,
                thickness: walls.thickness,
                angle: branch.angle,
                stress: walls.stress,
                effective,
            })
        };
        let below = 1 - own.over;
        let between = effective_width(
            both[own.over].size[0],
            [walls[below].thickness, both[below].size[0]],
            own.coefficient,
            own.ratio,
        )?;
        let joint = Overlap {
            branches: [one(0)?, one(1)?],
            over: own.over,
            length: own.length,
            between,
            full_sides: own.full_sides,
            full_width: own.full_width,
        };
        let seam = own.seam.as_ref();
        Ok(Some(Overlapped {
            strengths: joint.strengths()?,
            seam: seam
                .map(|Object(s)| joint.seam(s.stresses, s.hidden))
                .transpose()?,
            joint,
        }))
    }

    /// What only two branches with a gap have.
    fn check_overlap(&self) -> EResult<()> {
        let others = [
            ("gap", self.gap.is_some()),
            ("clear_width", self.clear_width.is_some()),
            ("fit", self.fit.is_some()),
            ("punching", self.punching.is_some()),
            ("chord", self.chord.is_some()),
            ("gap_shear", self.gap_shear.is_some()),
        ];
        if let Some((name, _)) = others.iter().find(|(_, given)| *given) {
            return Err(invalid(format!(
                "`{name}` is for branches with a gap, and these have an `overlap`: leave it out. For the face under both, give their `out_of_balance` and `face_moment` to a piece of `tube_faces`.",
            )));
        }
        for Object(action) in &self.actions {
            if action.turns() || action.chord_stress != 0.0 {
                return Err(invalid(format!(
                    "action {}: with `overlap`, only `forces` load the branches; leave out `moments` and `chord_stress`.",
                    action.id
                )));
            }
        }
        plastic_moment(self.thickness, self.stress)?;
        self.overlapped().map(|_| ())
    }

    pub fn joined(&self) -> EResult<Joined> {
        let both = self.both()?;
        for branch in both {
            if !(branch.angle > 0.0 && branch.angle < PI) {
                return Err(invalid(
                    "the `angle` of a branch goes from 0 to π rad, from the chord.",
                ));
            }
            if branch.size.iter().any(|s| *s <= 0.0) {
                return Err(invalid("the `size` of a branch must be strictly positive."));
            }
            if branch.round {
                return Err(invalid(
                    "a `round` branch goes with `overlap`; with a gap, give the `size` of a square one that the code takes as equal.",
                ));
            }
        }
        let angles = both.map(|b| b.angle);
        let patches = both.map(|b| [b.size[0], b.size[1] / math::sin(b.angle)]);
        let face = GapFace {
            width: self.clear_width.unwrap_or(self.width - self.thickness),
            patches,
            gap: self.gap.ok_or_else(|| {
                missing("give the `gap` between the branches, or their `overlap`.")
            })?,
        };
        face.check()?;
        let sizes: f64 = both.iter().map(|b| b.size[0] + b.size[1]).sum();
        Ok(Joined {
            face,
            angles,
            width: sizes / (4.0 * self.width),
            plastic: plastic_moment(self.thickness, self.stress)?,
        })
    }

    fn face(&self) -> [f64; 2] {
        [self.width, self.thickness]
    }

    /// Strength of the face to the moments of each branch, if some action has them.
    pub fn turning(&self, joined: &Joined) -> EResult<Option<[TubeStrength; 2]>> {
        if !self.actions.iter().any(|a| a.0.turns()) {
            return Ok(None);
        }
        let [a, b] = joined.face.patches.map(|patch| {
            let face = TubeFace {
                width: joined.face.width,
                patch,
                offset: 0.0,
            };
            face.strength(joined.plastic)
        });
        Ok(Some([a?, b?]))
    }

    /// Force normal to the face that the fit gives to each branch, N.
    pub fn fitted(&self, joined: &Joined) -> EResult<Option<f64>> {
        let fit = self.fit.as_ref().map(|Object(f)| {
            let fit = FaceFit {
                coefficient: f.coefficient,
                width_exponent: f.width_exponent,
                slenderness_exponent: f.slenderness_exponent,
            };
            fit.strength(joined.width, self.face(), self.stress)
        });
        fit.transpose()
    }

    /// Largest force per length that the face takes around each branch, and its size there.
    pub fn around(&self, joined: &Joined) -> EResult<Option<([Perimeter; 2], f64)>> {
        let Some(Object(punching)) = &self.punching else {
            return Ok(None);
        };
        let [a, b] = joined
            .face
            .patches
            .map(|p| punching.perimeter(p, self.face()));
        Ok(Some(([a?, b?], punching.stress * self.thickness)))
    }

    /// Axial strength of each branch, N, where the input has its walls.
    pub fn walls(&self) -> EResult<[Option<f64>; 2]> {
        let [a, b] = self.both()?.map(|branch| {
            let walls = branch.walls.as_ref();
            walls
                .map(|Object(w)| w.strength(branch.size, self.face()))
                .transpose()
        });
        Ok([a?, b?])
    }

    /// Demand and strength of the walls of a branch, N/m, under its moments, if it has both.
    pub fn bent(&self, i: usize, moments: [f64; 2]) -> EResult<Option<[f64; 2]>> {
        let branch = self.both()?[i];
        let walls = branch.walls.as_ref().filter(|_| moments != [0.0; 2]);
        walls
            .map(|Object(w)| w.bent(branch.size, self.face(), moments))
            .transpose()
    }
}

named!(TubeJoint);

impl Piece for TubeJoint {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn width(&self) -> usize {
        8
    }
    fn check(&self, _: &Options) -> EResult<()> {
        if self.overlap.is_some() {
            return self.check_overlap();
        }
        let joined = self.joined()?;
        self.fitted(&joined)?;
        self.around(&joined)?;
        self.walls()?;
        if let Some(Object(shear)) = &self.gap_shear {
            if !(shear.area > 0.0 && shear.stress > 0.0) {
                return Err(invalid(
                    "the `area` and `stress` of `gap_shear` must be strictly positive.",
                ));
            }
        }
        for Object(action) in &self.actions {
            for (i, moments) in action.moments.iter().enumerate() {
                self.bent(i, *moments)?;
            }
            if action.turns() && self.fit.is_some() {
                return Err(invalid(format!(
                    "action {}: `fit` only has the forces of the branches; for `moments`, leave it out and the yield lines take both.",
                    action.id
                )));
            }
            if action.chord_stress != 0.0 && self.chord.is_none() {
                return Err(missing(format!(
                    "action {}: `chord_stress` needs `chord`, its effect on the face.",
                    action.id
                )));
            }
            if let Some(Object(chord)) = &self.chord {
                chord.factor(action.chord_stress, joined.width)?;
            }
        }
        Ok(())
    }
}
