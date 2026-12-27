//! Shear of a base plate, and the limits of its anchors, lugs, and concrete.
use super::*;
use crate::connections::{BasePlate, Holding, PlateMethod};
use engine_connections::anchorage::transfer::Transferred;
use engine_connections::anchorage::{worst, Body, Check, Limit, Quantity};
use engine_connections::yield_line::plastic_moment;
use engine_connections::Action;
use engine_core::math;

/// A base plate in equilibrium under an action.
pub(super) struct Case<'a> {
    pub plate: &'a BasePlate,
    pub holding: &'a Holding<'a>,
    pub held: &'a Transferred,
    /// Side of the column with the largest moment per width, and that moment.
    pub bent: Option<(usize, f64)>,
    pub given: &'a Action,
    pub action: &'a str,
}

fn name(limit: Limit) -> &'static str {
    match limit {
        Limit::AnchorTension => "anchor",
        Limit::AnchorShear => "anchor_shear",
        Limit::AnchorBending => "anchor_bending",
        Limit::AnchorCombined => "anchor_combined",
        Limit::BreakoutTension => "anchor_concrete_breakout_tension",
        Limit::Pullout => "anchor_pullout",
        Limit::SideBlowout => "anchor_side_blowout",
        Limit::Bond => "anchor_bond",
        Limit::BreakoutShear => "anchor_concrete_breakout_shear",
        Limit::Pryout => "anchor_pryout",
        Limit::Interaction => "anchor_interaction",
        Limit::Friction => "friction",
        Limit::LugBearing => "lug_bearing",
        Limit::LugBending => "lug_bending",
        Limit::LugShear => "lug_shear",
        Limit::LugCombined => "lug_combined",
        Limit::LugBreakout => "lug_breakout",
    }
}

fn quantity(quantity: Quantity) -> &'static str {
    match quantity {
        Quantity::Force => "force",
        Quantity::Moment => "moment",
        Quantity::Ratio => "ratio",
    }
}

fn body(body: &Body) -> Value {
    json!({"area": body.area, "full_area": body.full_area, "single": body.single,
        "reach": body.reach, "eccentricity": body.eccentricity,
        "eccentricity_factor": body.eccentricity_factor, "edge_factor": body.edge_factor,
        "splitting_factor": body.splitting_factor, "thickness_factor": body.thickness_factor})
}

/// Checks of an action, as they go to the results.
struct Checks<'a> {
    action: &'a str,
    list: Vec<Value>,
}

impl Checks<'_> {
    fn add(
        &mut self,
        most: &mut Worst,
        name: &str,
        index: Option<usize>,
        quantity: &str,
        [demand, strength]: [f64; 2],
    ) -> &mut Value {
        let used = demand / strength;
        most.add(used, || limit(self.action, name, index, used));
        let mut own = json!({"limit": name, "quantity": quantity, "demand": demand,
            "strength": strength, "utilization": used});
        if let Some(index) = index {
            own["index"] = json!(index);
        }
        let last = self.list.len();
        self.list.push(own);
        &mut self.list[last]
    }

    /// What governs in a group, as a part of its strength.
    fn sent(&mut self, most: &mut Worst, found: Worst) {
        if let Some((used, limit)) = found.0 {
            let mut own = json!({"limit": limit["limit"], "piece": limit["piece"],
                "quantity": "ratio", "demand": used, "strength": 1.0, "utilization": used});
            if let Some(index) = limit.get("index") {
                own["index"] = index.clone();
            }
            self.list.push(own);
            most.add(used, || limit);
        }
    }
}

impl Case<'_> {
    /// Adds the forces and `checks` to the row. It returns false when some shear has nothing
    /// that takes it.
    pub fn compare(
        &self,
        row: &mut Value,
        most: &mut Worst,
        groups: &mut Groups<'_>,
    ) -> Result<bool, EngineError> {
        let (holding, held, plate) = (self.holding, self.held, self.plate);
        let elastic = plate.method == PlateMethod::Elastic;
        let mut checks = Checks {
            action: self.action,
            list: vec![],
        };
        if let Some(strength) = plate.strength.filter(|_| elastic) {
            let of = [held.state.peak_pressure, strength];
            checks.add(most, "pressure", None, "stress", of);
        }
        if let (Some((side, moment)), Some(stress)) = (self.bent, plate.stress()) {
            let of = [moment, plastic_moment(plate.thickness(), stress)?];
            checks.add(most, "plate", Some(side), "moment_per_length", of);
        }

        let mut tensions = held.state.anchors.clone();
        let mut forces = Vec::with_capacity(tensions.len());
        let mut pried: Option<(usize, [f64; 2])> = None;
        for (i, anchor) in holding.anchors.iter().enumerate() {
            let shear = held.anchors[i];
            let mut own = json!({"tension": tensions[i], "shear": shear});
            if let Some(flange) = &anchor.flange {
                let of = [tensions[i], flange.strength()?.total];
                if pried.is_none_or(|(_, [d, s])| of[0] / of[1] > d / s) {
                    pried = Some((i, of));
                }
                let state = flange.under(tensions[i])?;
                tensions[i] = state.bolt;
                own["tension"] = json!(state.bolt);
                own["prying"] = json!(state.prying);
            }
            forces.push(own);
        }
        if let Some((i, of)) = pried {
            checks.add(most, "prying", Some(i), "force", of);
        }
        row["anchor_forces"] = json!(forces);

        for check in self.limits(&tensions)? {
            let index = check.index.map(|i| match check.limit {
                Limit::BreakoutShear | Limit::SideBlowout | Limit::LugBreakout => {
                    plate.concrete_side(i)
                }
                _ => i,
            });
            let of = [check.demand, check.strength];
            let own = checks.add(most, name(check.limit), index, quantity(check.quantity), of);
            if !check.anchors.is_empty() {
                own["anchors"] = json!(check.anchors);
            }
            if let Some(found) = &check.body {
                own["body"] = body(found);
            }
        }

        self.send(&mut checks, most, groups)?;
        row["checks"] = json!(checks.list);
        if plate.takes_shear() {
            row["base_shear"] = json!({"friction": held.friction,
                "friction_strength": held.friction_strength, "lugs": held.lugs});
        }
        let alone = holding.transfer.friction.is_some()
            && holding.lugs.is_empty()
            && !plate.takes_torsion();
        let slides = alone && held.friction_strength == 0.0 && self.shear() > 0.0;
        Ok(!held.unbalanced && !slides)
    }

    fn shear(&self) -> f64 {
        math::hypot(self.given.force[0], self.given.force[1])
    }

    /// The worst of each limit of friction, lugs, rods, and concrete.
    fn limits(&self, tensions: &[f64]) -> Result<Vec<Check>, EngineError> {
        let (holding, held) = (self.holding, self.held);
        let mut found = Vec::new();
        let alone = holding.lugs.is_empty() && !self.plate.takes_torsion();
        if alone && held.friction_strength > 0.0 {
            found.push(Check {
                limit: Limit::Friction,
                index: None,
                anchors: vec![],
                quantity: Quantity::Force,
                demand: self.shear(),
                strength: held.friction_strength,
                body: None,
            });
        }
        for (i, (lug, force)) in holding.lugs.iter().zip(&held.lugs).enumerate() {
            let breakout = lug.breakout.as_ref().zip(holding.concrete.as_ref());
            found.extend(lug.plate.checks(i, *force, &lug.strength, breakout)?);
        }
        for (i, anchor) in holding.anchors.iter().enumerate() {
            let [x, y] = held.anchors[i];
            if let Some(rod) = &anchor.rod {
                found.extend(rod.checks(i, tensions[i], math::hypot(x, y))?);
            } else if let Some(strength) = anchor.strength {
                found.push(Check {
                    limit: Limit::AnchorTension,
                    index: Some(i),
                    anchors: vec![],
                    quantity: Quantity::Force,
                    demand: tensions[i],
                    strength,
                    body: None,
                });
            }
        }
        if let Some(anchorage) = &holding.anchorage {
            let at: Vec<_> = holding.anchors.iter().map(|a| a.at).collect();
            found.extend(anchorage.checks(&at, tensions, &held.anchors)?);
        }
        let mut found = worst(found);
        if let Some((rule, steel)) = &holding.interaction {
            let share = |limits: &[Limit]| {
                let own = found.iter().filter(|c| limits.contains(&c.limit));
                own.fold(0.0, |m: f64, c| m.max(c.utilization()))
            };
            let mut pulled = vec![
                Limit::BreakoutTension,
                Limit::Pullout,
                Limit::SideBlowout,
                Limit::Bond,
            ];
            let mut sheared = vec![Limit::BreakoutShear, Limit::Pryout];
            if *steel {
                pulled.push(Limit::AnchorTension);
                sheared.push(Limit::AnchorShear);
            }
            let check = rule.of(share(&pulled), share(&sheared))?;
            found.extend(check);
        }
        // With the method `plastic`, a rod that yields without prying is still in the limit.
        if self.plate.method == PlateMethod::Plastic {
            let pried = |c: &Check| {
                let own = c.index.and_then(|i| holding.anchors.get(i));
                own.is_some_and(|a| a.flange.is_some())
            };
            found.retain(|c| c.limit != Limit::AnchorTension || pried(c));
        }
        Ok(found)
    }

    /// Sends to the groups of welds the force of each lug and of the washer with most shear.
    fn send(
        &self,
        checks: &mut Checks<'_>,
        most: &mut Worst,
        groups: &mut Groups<'_>,
    ) -> Result<(), EngineError> {
        let (holding, held) = (self.holding, self.held);
        for (lug, force) in holding.lugs.iter().zip(&held.lugs) {
            if let Some(id) = lug.group {
                let load = lug.plate.action(*force);
                let found = groups.send(id, &self.plate.id, self.action, &load)?;
                checks.sent(most, found);
            }
        }
        let mut washers: Vec<(&str, [f64; 2])> = Vec::new();
        for (anchor, shear) in holding.anchors.iter().zip(&held.anchors) {
            let Some(id) = anchor.washer_group else {
                continue;
            };
            let size = |v: [f64; 2]| math::hypot(v[0], v[1]);
            match washers.iter_mut().find(|w| w.0 == id) {
                Some(own) if size(*shear) > size(own.1) => own.1 = *shear,
                Some(_) => {}
                None => washers.push((id, *shear)),
            }
        }
        for (id, shear) in washers {
            let load = Action::in_plane(shear, [0.0; 2]);
            let found = groups.send(id, &self.plate.id, self.action, &load)?;
            checks.sent(most, found);
        }
        Ok(())
    }
}
