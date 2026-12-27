//! Parts of a section besides its outline and plain bars: profiles, concrete cast later,
//! tendons, and the stages in which all of them start to work.
use super::{invalid, material, within, Choice, Input, Options, Outline};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use crate::steel::CurveInput;
use engine_core::{EResult, EngineError};
use engine_design::composite::{Added, Construction, Interval, Piece, Stage, StageState};
use engine_design::section::{Bar, Shape, SlenderWall, SlenderWalls, Steel, WallCheck, WallForm};
use engine_design::steel::{Edge, Plate};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Name of the outline in the stages.
const OUTLINE: &str = "section";

/// Structural steel inside the outline or beside it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    #[serde(default, deserialize_with = "optional")]
    pub id: Option<String>,
    pub steel: String,
    pub shape: Object<Outline>,
    #[serde(default, deserialize_with = "optional")]
    pub initial: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    pub connection: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub local_buckling: Option<Object<LocalInput>>,
}

/// Walls of a profile that can buckle by themselves.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalInput {
    poisson: f64,
    walls: Vec<Object<WallInput>>,
    /// The same ones ready, from the first time that a section asks for them.
    #[serde(skip)]
    ready: OnceLock<EResult<SlenderWalls>>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WallInput {
    Flat {
        #[serde(deserialize_with = "nonempty")]
        id: String,
        from: [f64; 2],
        to: [f64; 2],
        thickness: f64,
        edges: [EdgeInput; 2],
        #[serde(default, deserialize_with = "optional")]
        near_share: Option<f64>,
        #[serde(default)]
        against_concrete: bool,
        curve: Object<CurveInput>,
    },
    Round {
        #[serde(deserialize_with = "nonempty")]
        id: String,
        #[serde(default)]
        center: [f64; 2],
        radius: f64,
        thickness: f64,
        #[serde(default)]
        against_concrete: bool,
        curve: Object<CurveInput>,
    },
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum EdgeInput {
    Free,
    Simple,
    Clamped,
}

impl WallInput {
    fn id(&self) -> &String {
        match self {
            Self::Flat { id, .. } | Self::Round { id, .. } => id,
        }
    }

    fn build(&self) -> EResult<SlenderWall> {
        Ok(match self {
            Self::Flat {
                from,
                to,
                thickness,
                edges,
                near_share,
                against_concrete,
                curve,
                ..
            } => {
                if !edges.contains(&EdgeInput::Free) && near_share.is_none() {
                    return Err(invalid("With both edges held it needs `near_share`."));
                }
                SlenderWall {
                    form: WallForm::Flat {
                        plate: Plate {
                            from: *from,
                            to: *to,
                            thickness: *thickness,
                        },
                        edges: edges.map(|edge| match edge {
                            EdgeInput::Free => Edge::Free,
                            EdgeInput::Simple => Edge::Simple,
                            EdgeInput::Clamped => Edge::Clamped,
                        }),
                        near_share: near_share.unwrap_or(1.0),
                    },
                    against: *against_concrete,
                    curve: curve.0.build(),
                }
            }
            Self::Round {
                center,
                radius,
                thickness,
                against_concrete,
                curve,
                ..
            } => SlenderWall {
                form: WallForm::Round {
                    center: *center,
                    radius: *radius,
                    thickness: *thickness,
                },
                against: *against_concrete,
                curve: curve.0.build(),
            },
        })
    }
}

impl LocalInput {
    pub fn build(&self) -> EResult<&SlenderWalls> {
        let ready = self.ready.get_or_init(|| self.find());
        ready.as_ref().map_err(Clone::clone)
    }

    fn find(&self) -> EResult<SlenderWalls> {
        super::unique("wall", self.walls.iter().map(|w| w.0.id()))?;
        let wall = |w: &Object<WallInput>| {
            let place = within(format!("wall {}", w.0.id()));
            w.0.build().map_err(place)
        };
        let walls = self.walls.iter().map(wall).collect::<EResult<_>>()?;
        SlenderWalls::new(walls, self.poisson)
    }
}

/// Concrete beside the outline that started to work at another time.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Addition {
    #[serde(default, deserialize_with = "optional")]
    pub id: Option<String>,
    pub concrete: String,
    pub shape: Object<Outline>,
    #[serde(default, deserialize_with = "optional")]
    pub initial: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    pub connection: Option<f64>,
}

/// Instant where parts of the section appear or forces act on it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StageInput {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    interval: Vec<Object<IntervalInput>>,
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    force: [f64; 3],
}

/// What the time before a stage does to a part.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntervalInput {
    part: String,
    #[serde(default)]
    creep: f64,
    #[serde(default, deserialize_with = "optional")]
    ageing: Option<f64>,
    #[serde(default)]
    shrinkage: f64,
    #[serde(default)]
    relaxation: f64,
}

/// Tendon of the structure where it crosses a section.
#[derive(Clone, Debug)]
pub(crate) struct Strand {
    /// On the axes of the results.
    pub bar: Bar,
    pub steel: String,
    /// Stress when the section has no strain, Pa; without bond, the one it keeps.
    pub stress: f64,
    pub bonded: bool,
    /// Stress without bond when the section reaches its strength.
    pub strength_stress: Option<f64>,
}

impl Strand {
    /// Its bar on the axes of the shapes, where the origin of the results is at `origin`.
    pub fn placed(&self, [y, z]: [f64; 2]) -> Bar {
        Bar {
            y: self.bar.y + y,
            z: self.bar.z + z,
            ..self.bar
        }
    }
}

/// Strains and stresses that each part has when the stages end.
pub(super) struct Built {
    pub states: Vec<StageState>,
    /// Strain of each part when the outline has none, and its middle stress: bars, then
    /// profiles, then additions. No strain for tendons without bond.
    pub parts: Vec<(Option<[f64; 3]>, f64)>,
}

/// The same plane of strains from another origin.
fn moved([origin, ky, kz]: [f64; 3], [y, z]: [f64; 2]) -> [f64; 3] {
    [origin + ky * z - kz * y, ky, kz]
}

/// Steel that already has a stress: by its curve, which can have passed its elastic range.
pub(super) fn stretched(
    steel: &Steel,
    elastic: [f64; 3],
    stress: f64,
    e: f64,
) -> EResult<[f64; 3]> {
    let more = steel.strain_at(stress)? - stress / e;
    Ok([elastic[0] + more, elastic[1], elastic[2]])
}

impl Input {
    /// Whether some wall of its profiles can buckle.
    pub fn has_slender_walls(&self) -> bool {
        self.profiles.iter().any(|p| p.0.local_buckling.is_some())
    }

    /// The wall that loses most, or, if none does, the nearest to its critical stress.
    pub fn governing(&self, walls: &[WallCheck]) -> Option<Value> {
        let order = |a: &&WallCheck, b: &&WallCheck| {
            let share = a.share.total_cmp(&b.share);
            share.then(b.slenderness.total_cmp(&a.slenderness))
        };
        let wall = walls.iter().min_by(order)?;
        let [profile, at] = wall.place;
        let local = self.profiles.get(profile)?.0.local_buckling.as_ref()?;
        Some(
            json!({"profile": profile, "id": local.0.walls.get(at)?.0.id(),
            "stress": wall.stress, "critical": wall.critical, "coefficient": wall.coefficient,
            "slenderness": wall.slenderness, "share": wall.share}),
        )
    }

    /// Whether it has more than an outline and its bars.
    pub fn is_composite(&self) -> bool {
        !self.profiles.is_empty() || !self.additions.is_empty()
    }

    /// Whether tendons of the structure can go in it: all of its parts start together and
    /// without stress, and nothing is left to choose.
    pub fn takes_tendons(&self) -> bool {
        let profiles = self.profiles.iter().any(|p| p.0.initial.is_some());
        let additions = self.additions.iter().any(|a| a.0.initial.is_some());
        let stressed = self.bars.iter().any(|b| b.0.stress.is_some());
        let own = !self.construction.is_empty() || profiles || additions || stressed;
        !own && !self.has_options()
    }

    /// Whether it has the strains of its stages.
    pub fn has_construction(&self) -> bool {
        !self.construction.is_empty()
    }

    /// Where the origin of the results is on the axes of the shapes.
    pub(super) fn origin(&self, outline: &Shape) -> [f64; 2] {
        if self.centered {
            outline.properties().centroid
        } else {
            [0.0; 2]
        }
    }

    /// Name of each part, after the outline: bars, profiles, and additions.
    fn names(&self) -> Vec<Option<&str>> {
        let bars = self.bars.iter().map(|b| b.0.id.as_deref());
        let profiles = self.profiles.iter().map(|p| p.0.id.as_deref());
        let additions = self.additions.iter().map(|a| a.0.id.as_deref());
        let all = bars.chain(profiles).chain(additions);
        std::iter::once(Some(OUTLINE)).chain(all).collect()
    }

    pub(super) fn check_parts(&self) -> EResult<()> {
        for Object(b) in &self.bars {
            if b.bonded == Some(false) && b.stress.is_none() {
                return Err(invalid("Tendons without bond need `stress`."));
            }
            if b.strength_stress.is_some() && b.bonded != Some(false) {
                return Err(invalid(
                    "`strength_stress` is for tendons without bond: with bond, the section gives the stress.",
                ));
            }
            if b.stress.is_some_and(|s| s <= 0.0) || b.strength_stress.is_some_and(|s| s <= 0.0) {
                return Err(invalid("The stress of a tendon must be strictly positive."));
            }
            if b.pretensioned && (b.stress.is_none() || self.construction.is_empty()) {
                return Err(invalid(
                    "`pretensioned` needs `stress` and a `construction` that transfers it.",
                ));
            }
        }
        if self.construction.is_empty() {
            return Ok(());
        }
        if !self.regions.is_empty() {
            return Err(invalid(
                "`construction` does not follow `regions`: make them `additions`, with a hole in the outline if they are inside.",
            ));
        }
        let initial = self.profiles.iter().map(|p| p.0.initial);
        let mut initial = initial.chain(self.additions.iter().map(|a| a.0.initial));
        if initial.any(|i| i.is_some()) {
            return Err(invalid(
                "`construction` finds each `initial`: do not give both.",
            ));
        }
        let mut seen = BTreeSet::new();
        for name in self.names().into_iter().flatten() {
            if name.is_empty() || !seen.insert(name) {
                return Err(EngineError::new(
                    "ENG-E-0002",
                    format!("part «{name}» is repeated or empty; the outline is «{OUTLINE}»."),
                ));
            }
        }
        super::unique("stage", self.construction.iter().map(|s| &s.0.id))
    }
}

impl Options {
    /// Follows the stages of a section with one choice among its options.
    pub(super) fn follow(&self, input: &Input, choice: &Choice) -> EResult<Option<Built>> {
        if input.construction.is_empty() {
            return Ok(None);
        }
        let place = within("`construction`".into());
        self.stages(input, choice).map(Some).map_err(place)
    }

    /// The outline, its bars, profiles, additions, and regions, without the area that each one
    /// takes from its concrete, nor that of the `holes`.
    fn pieces(&self, input: &Input, choice: &Choice, holes: &[Bar]) -> EResult<Vec<Piece>> {
        let steel = |id: &str| -> EResult<f64> {
            let modulus = material(&self.steels, id)?.service_modulus;
            modulus.ok_or_else(|| needed("steel", id))
        };
        let concrete = |id: &str| -> EResult<f64> {
            let modulus = material(&self.concretes, id)?.service_modulus;
            modulus.ok_or_else(|| needed("concrete", id))
        };
        let outline = input.shape.0.build()?;
        let mut first = Piece::new(&outline, concrete(&input.concrete)?)?;
        // Concretes besides the first one: additions, and then regions.
        let mut others = Vec::with_capacity(input.additions.len() + input.regions.len());
        for Object(a) in &input.additions {
            let shape = a.shape.0.build()?;
            others.push((Piece::new(&shape, concrete(&a.concrete)?)?, shape));
        }
        for Object(r) in &input.regions {
            let shape = r.shape.0.build()?;
            let piece = Piece::new(&shape, concrete(&r.concrete)?)?;
            first = first.without(&piece);
            others.push((piece, shape));
        }
        let mut take = |bar: &Bar| -> EResult<()> {
            let own = Piece::bars(std::slice::from_ref(bar), 1.0)?;
            let point = [bar.y, bar.z];
            let host = others.iter_mut().find(|(_, shape)| shape.contains(point));
            let host = host.map_or(&mut first, |(piece, _)| piece);
            *host = host.clone().without(&own);
            Ok(())
        };
        let mut pieces = vec![];
        for (i, Object(bars)) in input.bars.iter().enumerate() {
            let placed = bars.build(choice.bars.get(i).copied().unwrap_or(0))?;
            // Each bar takes the place of the concrete around it.
            placed.iter().try_for_each(&mut take)?;
            pieces.push(if bars.bonded == Some(false) {
                Piece::unbonded(&placed)?
            } else {
                Piece::bars(&placed, steel(&bars.steel)?)?
            });
        }
        holes.iter().try_for_each(take)?;
        for Object(p) in &input.profiles {
            let shape = p.shape.0.build()?;
            let piece = Piece::new(&shape, steel(&p.steel)?)?;
            let host = others.iter_mut().find(|(_, other)| other.overlaps(&shape));
            if let Some((host, _)) = host {
                *host = host.clone().without(&piece);
            } else if outline.overlaps(&shape) {
                first = first.without(&piece);
            }
            pieces.push(piece);
        }
        pieces.insert(0, first);
        pieces.extend(others.into_iter().map(|(piece, _)| piece));
        Ok(pieces)
    }

    /// Strain at the origin, κy, and κz of the section without cracks under some forces, with
    /// everything in it at once and the `strands` out of it.
    pub(crate) fn uncracked(
        &self,
        input: &Input,
        strands: &[Strand],
        [n, my, mz]: [f64; 3],
    ) -> EResult<[f64; 3]> {
        let origin = input.origin(&input.shape.0.build()?);
        let holes: Vec<_> = strands.iter().map(|s| s.placed(origin)).collect();
        let pieces = self.pieces(input, &Choice::default(), &holes)?;
        let add = |piece: usize| Added {
            piece,
            stress: 0.0,
            pretensioned: false,
        };
        let stage = Stage {
            interval: vec![],
            add: (0..pieces.len()).map(add).collect(),
            force: [n, my + n * origin[1], mz - n * origin[0]],
        };
        let states = Construction::new(pieces)?.run(&[stage])?;
        Ok(moved(states[0].strains, origin))
    }

    fn stages(&self, input: &Input, choice: &Choice) -> EResult<Built> {
        let pieces = self.pieces(input, choice, &[])?;
        let outline = input.shape.0.build()?;
        let origin = input.origin(&outline);
        let stages = input.stages(origin)?;
        let states = Construction::new(pieces)?.run(&stages)?;
        let last = states.last().map_or(&[][..], |s| &s.pieces);
        let base = last.first().copied().flatten().and_then(|p| p.elastic);
        let base = base.ok_or_else(|| missing(OUTLINE))?;
        let mut parts = Vec::with_capacity(last.len().saturating_sub(1));
        for (state, name) in last.iter().zip(input.names()).skip(1) {
            let state = state.ok_or_else(|| missing(name.unwrap_or_default()))?;
            let middle = (state.stress[0] + state.stress[1]) / 2.0;
            let own = state.elastic.map(|e| [0, 1, 2].map(|i| e[i] - base[i]));
            parts.push((own, middle));
        }
        Ok(Built { states, parts })
    }

    /// Results of the stages of a section.
    pub(crate) fn construction(&self, input: &Input, choice: &Choice) -> EResult<Option<Value>> {
        let Some(built) = self.follow(input, choice)? else {
            return Ok(None);
        };
        let origin = input.origin(&input.shape.0.build()?);
        let names = input.names();
        let stages = built.states.iter().zip(&input.construction);
        let written = stages.map(|(state, Object(stage))| {
            let base = state.pieces[0].and_then(|p| p.elastic);
            let parts = names.iter().zip(&state.pieces).filter_map(|(name, piece)| {
                let piece = piece.as_ref()?;
                let mut record = json!({"id": (*name)?, "stress": piece.stress});
                if let (Some(own), Some(base)) = (piece.elastic, base) {
                    let initial = [0, 1, 2].map(|i| own[i] - base[i]);
                    record["initial"] = json!(moved(initial, origin));
                }
                Some(record)
            });
            json!({"id": stage.id, "strains": moved(state.strains, origin),
                "parts": parts.collect::<Vec<_>>()})
        });
        Ok(Some(written.collect()))
    }
}

fn needed(what: &str, id: &str) -> EngineError {
    EngineError::new(
        "ENG-E-0003",
        format!("{what} {id} needs `service_modulus`."),
    )
}

fn missing(name: &str) -> EngineError {
    invalid(format!("no stage adds part «{name}»."))
}

impl Input {
    /// Stages of the core. What no stage names appears in the first one.
    fn stages(&self, [y, z]: [f64; 2]) -> EResult<Vec<Stage>> {
        let names = self.names();
        let find = |id: &str| {
            let found = names.iter().position(|n| *n == Some(id));
            found.ok_or_else(|| {
                EngineError::new(
                    "ENG-E-0003",
                    format!("part {id} of a stage does not exist."),
                )
            })
        };
        let bars = |piece: usize| piece.checked_sub(1).and_then(|i| self.bars.get(i));
        let added = |piece: usize| Added {
            piece,
            stress: bars(piece).and_then(|b| b.0.stress).unwrap_or(0.0),
            pretensioned: bars(piece).is_some_and(|b| b.0.pretensioned),
        };
        let mut left: BTreeSet<usize> = (0..names.len()).collect();
        let mut stages = Vec::with_capacity(self.construction.len());
        for Object(s) in &self.construction {
            let mut add = Vec::with_capacity(s.add.len());
            for id in &s.add {
                let piece = find(id)?;
                left.remove(&piece);
                add.push(added(piece));
            }
            let mut interval = Vec::with_capacity(s.interval.len());
            for Object(i) in &s.interval {
                if i.creep != 0.0 && i.ageing.is_none() {
                    return Err(invalid(format!(
                        "part {} creeps: it needs `ageing`.",
                        i.part
                    )));
                }
                interval.push(Interval {
                    piece: find(&i.part)?,
                    creep: i.creep,
                    ageing: i.ageing.unwrap_or(1.0),
                    shrinkage: i.shrinkage,
                    relaxation: i.relaxation,
                });
            }
            let [n, my, mz] = s.force;
            stages.push(Stage {
                interval,
                add,
                force: [n, my + n * z, mz - n * y],
            });
        }
        if let Some(first) = stages.first_mut() {
            first.add.extend(left.into_iter().map(added));
        }
        Ok(stages)
    }
}
