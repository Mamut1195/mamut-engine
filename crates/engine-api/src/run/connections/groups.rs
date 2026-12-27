//! Bolts and welds, under their own actions and those that other pieces send.
use super::*;
use crate::connections::{Connectors, Group, GroupMethod, Stiffness};
use engine_connections::bearing::{slotted_bearing, BearingStress};
use engine_connections::group::{
    self, weld_peak, weld_used, BoltStrength, Elastic, ElasticState, Ultimate,
};
use engine_connections::{Action, Bolt, Motion, Point};
use engine_core::math;

pub(super) struct Groups<'a> {
    options: &'a Options,
    solvers: Vec<Solver<'a>>,
    /// Whether to look for the instantaneous centers.
    searches: bool,
}

struct Solver<'a> {
    group: &'a Group,
    connectors: Connectors,
    elastic: Elastic,
    curves: Vec<Box<dyn group::Response>>,
    rows: Rows,
}

impl<'a> Groups<'a> {
    /// The groups with their own actions solved.
    pub fn new(options: &'a Options, searches: bool) -> Result<Self, EngineError> {
        let mut solvers = Vec::with_capacity(options.groups.len());
        for Object(group) in &options.groups {
            let place = within(format!("group {}", group.id));
            let mut solver = Solver::new(group, options.all_limits).map_err(&place)?;
            for Object(load) in &group.actions {
                solver
                    .solve(None, &load.id, &load.action(), searches)
                    .map_err(within(format!("action {}", load.id)))
                    .map_err(&place)?;
            }
            solvers.push(solver);
        }
        Ok(Self {
            options,
            solvers,
            searches,
        })
    }

    /// Solves the group `id` for an action that a piece sends to it, and returns what governs.
    pub fn send(
        &mut self,
        id: &str,
        piece: &str,
        action: &str,
        load: &Action,
    ) -> Result<Option<Limit>, EngineError> {
        let solver = &mut self.solvers[self.options.group(id)?];
        let found = solver.solve(Some(piece), action, load, self.searches);
        let mut found = found.map_err(within(format!("group {id}")))?;
        if let Some(limit) = &mut found {
            limit.piece = Some(id.into());
        }
        Ok(found)
    }

    pub fn centroid(&self, id: &str) -> Result<Point, EngineError> {
        self.solvers[self.options.group(id)?].elastic.centroid()
    }

    pub fn finish(self) -> Vec<Value> {
        let results = self.solvers.into_iter().map(|solver| {
            let mut piece = json!({"id": solver.group.id});
            if solver.group.is_stiff() {
                piece["stiffness"] = json!(solver.elastic.stiffness());
            }
            solver.rows.write(&mut piece);
            piece
        });
        results.collect()
    }
}

impl<'a> Solver<'a> {
    fn new(group: &'a Group, every: bool) -> Result<Self, EngineError> {
        let connectors = group.connectors()?;
        // Equal connectors share the load in the same way with any stiffness.
        let stiffness = |given: &Option<Object<Stiffness>>| match given {
            Some(Object(k)) => group::Stiffness {
                shear: k.shear,
                axial: k.axial,
            },
            None => group::Stiffness {
                shear: 1.0,
                axial: 1.0,
            },
        };
        let mut elastic = Elastic::new();
        for (Object(set), bolts) in group.bolts.iter().zip(&connectors.bolts) {
            elastic = elastic.with_bolts(bolts, stiffness(&set.stiffness))?;
        }
        for (Object(set), welds) in group.welds.iter().zip(&connectors.welds) {
            elastic = elastic.with_welds(welds, stiffness(&set.stiffness))?;
        }
        let curves = match group.method {
            GroupMethod::Elastic => vec![],
            GroupMethod::InstantaneousCenter => group.curves()?,
        };
        Ok(Self {
            group,
            connectors,
            elastic,
            curves,
            rows: Rows::new(every),
        })
    }

    /// Adds a row for an action, and returns what governs it.
    fn solve(
        &mut self,
        piece: Option<&str>,
        action: &str,
        load: &Action,
        searches: bool,
    ) -> Result<Option<Limit>, EngineError> {
        let mut row = json!({"action": action});
        if let Some(piece) = piece {
            row["piece"] = json!(piece);
        }
        let governing = match self.group.method {
            GroupMethod::Elastic => self.share(&mut row, action, load)?,
            GroupMethod::InstantaneousCenter if searches => self.turn(&mut row, action, load)?,
            GroupMethod::InstantaneousCenter => Worst::default(),
        };
        let copy = governing.most.clone();
        self.rows.add(row, governing);
        Ok(copy)
    }

    /// Elastic forces, and what they use of bolts, welds, and plates.
    fn share(&self, row: &mut Value, action: &str, load: &Action) -> Result<Worst, EngineError> {
        let state = self.elastic.solve(load)?;
        row["bolts"] = json!(state.bolts);
        row["welds"] = json!(state.welds);
        if self.group.is_stiff() {
            row["motion"] = motion(&state.motion);
        }
        let mut worst = Worst::default();
        let mut index = 0;
        for (Object(set), bolts) in self.group.bolts.iter().zip(&self.connectors.bolts) {
            if let Some(Object(s)) = &set.strength {
                let strength = BoltStrength {
                    shear: s.shear,
                    tension: s.tension,
                    exponent: s.interaction,
                };
                for (i, force) in state.bolts[index..index + bolts.len()].iter().enumerate() {
                    let used = strength.used(*force)?;
                    let at = Some(index + i);
                    worst.add(used, || limit(action, "bolt", at, used));
                    let [x, y, z] = *force;
                    if let Some(shear) = s.shear {
                        let force = math::hypot(x, y);
                        worst.part(action, "bolt_shear", at, (force, shear, "N"));
                    }
                    if let Some(tension) = s.tension {
                        worst.part(action, "bolt_tension", at, (z.max(0.0), tension, "N"));
                    }
                }
            }
            if let Some(Object(slip)) = &set.slip {
                let slip = slip.slip()?;
                for (i, force) in state.bolts[index..index + bolts.len()].iter().enumerate() {
                    let ([shear, tension], used) = slip.used(*force);
                    let at = Some(index + i);
                    worst.add(used, || limit(action, "slip", at, used));
                    worst.part(action, "slip_shear", at, (shear, slip.strength, "N"));
                    worst.part(action, "slip_tension", at, (tension, slip.pretension, "N"));
                }
            }
            index += bolts.len();
        }
        let mut index = 0;
        for (Object(set), welds) in self.group.welds.iter().zip(&self.connectors.welds) {
            if let Some(stress) = set.strength {
                for (i, weld) in welds.iter().enumerate() {
                    let ends = &state.welds[index + i];
                    let used = weld_used(weld, ends, stress)?;
                    let strength = stress * weld.throat;
                    worst.add(used, || {
                        let own = limit(action, "weld", Some(index + i), used);
                        own.of(weld_peak(ends), strength, "N/m")
                    });
                }
            }
            for (i, ends) in state.welds[index..index + welds.len()].iter().enumerate() {
                for (part, Object(metal)) in set.base.iter().enumerate() {
                    let (peak, strength) = (weld_peak(ends), metal.thickness * metal.strength);
                    let used = peak / strength;
                    worst.add(used, || {
                        let own = limit(action, "base_metal", Some(index + i), used);
                        own.of(peak, strength, "N/m").on_plate(part)
                    });
                }
            }
            index += welds.len();
        }
        self.press(&mut worst, action, &state)?;
        Ok(worst)
    }

    /// Bearing and tearing of each plate at its bolts.
    fn press(
        &self,
        worst: &mut Worst,
        action: &str,
        state: &ElasticState,
    ) -> Result<(), EngineError> {
        if self.group.plates.is_empty() {
            return Ok(());
        }
        let bolts: Vec<Bolt> = self.connectors.bolts.concat();
        for (i, Object(plate)) in self.group.plates.iter().enumerate() {
            // The force of the state goes from the loaded part to the bolt, and from the bolt to
            // the part that holds the group.
            let side = if plate.loaded { -1.0 } else { 1.0 };
            let forces = state.bolts.iter().map(|f| [side * f[0], side * f[1]]);
            let stress = BearingStress {
                crushing: plate.crushing,
                tearing: plate.tearing,
            };
            let slot = plate.slot.as_ref().map(|Object(s)| s.slot());
            let forces: Vec<_> = forces.collect();
            let found = slotted_bearing(&plate.plate()?, &bolts, slot, &forces, stress);
            let found = found.map_err(within(format!("plates {i}")))?;
            for (bolt, at) in found.iter().enumerate() {
                let Some(at) = at else { continue };
                // Of equal ones, crushing governs.
                for (name, strength) in [("bearing", at.crushing), ("tearing", at.tearing)] {
                    let used = at.force / strength;
                    worst.add(used, || {
                        let own = limit(action, name, Some(bolt), used);
                        own.of(at.force, strength, "N").on_plate(i)
                    });
                }
            }
        }
        Ok(())
    }

    /// Forces when the first connector reaches its limit. Without load nothing turns.
    fn turn(&self, row: &mut Value, action: &str, load: &Action) -> Result<Worst, EngineError> {
        let mut worst = Worst::default();
        if load.force == [0.0; 3] && load.moment == [0.0; 3] {
            return Ok(worst);
        }
        let mut group = Ultimate::new();
        let (bolts, welds) = self.curves.split_at(self.connectors.bolts.len());
        for (bolts, curve) in self.connectors.bolts.iter().zip(bolts) {
            group = group.with_bolts(bolts, curve.as_ref())?;
        }
        for ((Object(set), welds), curve) in self
            .group
            .welds
            .iter()
            .zip(&self.connectors.welds)
            .zip(welds)
        {
            group = group.with_welds(welds, set.pieces, curve.as_ref())?;
        }
        let state = group.strength(load)?;
        let count: usize = self.connectors.bolts.iter().map(Vec::len).sum();
        let bolts = state.forces[..count].iter().map(|[x, y]| [*x, *y, 0.0]);
        row["bolts"] = json!(bolts.collect::<Vec<_>>());
        row["motion"] = motion(&state.motion);
        if let Some(center) = state.center {
            row["center"] = json!(center);
        }
        let used = 1.0 / state.factor;
        let (name, index) = if state.critical < count {
            ("bolt", state.critical)
        } else {
            ("weld", self.weld(state.critical - count))
        };
        worst.add(used, || limit(action, name, Some(index), used));
        Ok(worst)
    }

    /// Weld that has a piece.
    fn weld(&self, mut piece: usize) -> usize {
        let mut index = 0;
        for (Object(set), welds) in self.group.welds.iter().zip(&self.connectors.welds) {
            let pieces = welds.len() * set.pieces;
            if piece < pieces {
                return index + piece / set.pieces;
            }
            piece -= pieces;
            index += welds.len();
        }
        index
    }
}

fn motion(motion: &Motion) -> Value {
    json!({"translation": motion.translation, "rotation": motion.rotation})
}
