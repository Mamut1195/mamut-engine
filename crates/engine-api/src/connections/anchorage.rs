//! What holds a base plate down and takes its shear: friction, lugs, and anchors in concrete.
use super::{invalid, missing, BasePlate, Object, Options};
use crate::concrete_sections::within;
use crate::extensions::optional;
use engine_connections::anchorage::lug::{Lug as LugPlate, LugStrength};
use engine_connections::anchorage::steel::{Rod, RodBending};
use engine_connections::anchorage::transfer::{Friction as Rub, Transfer};
use engine_connections::anchorage::{
    self as core, Anchorage as Anchored, EdgeBreakout, EdgeLaw as Law, Rows, ShearBars, TensionBars,
};
use engine_connections::tee::Tee as Flange;
use engine_connections::yield_line::{plastic_moment, HeldBolt};
use engine_core::EResult;
use serde::Deserialize;

/// Friction between the plate and its support.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Friction {
    coefficient: f64,
    /// Largest shear stress over the area in contact, Pa.
    #[serde(default, deserialize_with = "optional")]
    stress: Option<f64>,
}

/// Shear that each anchor of a set takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AnchorShear {
    strength: f64,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    #[serde(default = "super::one")]
    interaction: f64,
    #[serde(default, deserialize_with = "optional")]
    bending: Option<Object<AnchorBending>>,
    /// Group of the welds of one washer.
    #[serde(default, deserialize_with = "optional")]
    washer_group: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnchorBending {
    arm: f64,
    restraint: f64,
    moment: f64,
}

/// Plate around each anchor of a set, as half a T-stub.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AnchorPrying {
    arm: f64,
    overhang: f64,
    /// That yield at the column and at the anchor; without them, by yield lines.
    #[serde(default, deserialize_with = "optional")]
    lengths: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lug {
    #[serde(default)]
    at: [f64; 2],
    direction: [f64; 2],
    width: f64,
    thickness: f64,
    top: f64,
    depth: f64,
    share: f64,
    #[serde(default, deserialize_with = "optional")]
    bearing_depth: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    bearing_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    shear_stress: Option<f64>,
    #[serde(default = "super::one")]
    interaction: f64,
    #[serde(default, deserialize_with = "optional")]
    breakout: Option<Object<ShearBreakout>>,
    /// Group of the welds of the lug.
    #[serde(default, deserialize_with = "optional")]
    group: Option<String>,
}

/// Block under the plate.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Concrete {
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    #[serde(default)]
    outline: Vec<[f64; 2]>,
    thickness: f64,
    strength: f64,
    strength_exponent: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Anchorage {
    depth: f64,
    #[serde(default, deserialize_with = "optional")]
    tension_breakout: Option<Object<TensionBreakout>>,
    #[serde(default, deserialize_with = "optional")]
    pullout: Option<Object<Pullout>>,
    #[serde(default, deserialize_with = "optional")]
    side_blowout: Option<Object<SideBlowout>>,
    #[serde(default, deserialize_with = "optional")]
    bond: Option<Object<Bond>>,
    #[serde(default, deserialize_with = "optional")]
    shear_breakout: Option<Object<ShearBreakout>>,
    #[serde(default, deserialize_with = "optional")]
    pryout: Option<Object<Pryout>>,
    #[serde(default, deserialize_with = "optional")]
    interaction: Option<Object<Interaction>>,
    #[serde(default, deserialize_with = "optional")]
    reinforcement: Option<Object<Reinforcement>>,
}

/// Bars that take the tension or the shear in place of the concrete.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reinforcement {
    #[serde(default, deserialize_with = "optional")]
    tension: Option<Object<BarsInTension>>,
    #[serde(default)]
    shear: Vec<Object<BarsInShear>>,
}

/// Those of each anchor, or bars at some places.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BarsInTension {
    strength: f64,
    #[serde(default, deserialize_with = "optional")]
    grid: Option<Object<super::Grid>>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    reach: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BarsInShear {
    direction: [f64; 2],
    strength: f64,
    #[serde(default, deserialize_with = "optional")]
    count: Option<usize>,
    offset: f64,
    #[serde(default, deserialize_with = "optional")]
    arm: Option<f64>,
}

impl Reinforcement {
    fn build(&self) -> EResult<core::Reinforcement> {
        if self.tension.is_none() && self.shear.is_empty() {
            return Err(missing(
                "`reinforcement` needs `tension`, `shear`, or both.",
            ));
        }
        let tension = self.tension.as_ref().map(|Object(own)| {
            let placed = own.grid.is_some() || !own.points.is_empty();
            match (placed, own.reach) {
                (false, None) => Ok(TensionBars::Own(own.strength)),
                (true, Some(reach)) => Ok(TensionBars::Shared {
                    at: super::places(own.grid.as_ref(), &own.points)?,
                    reach,
                    strength: own.strength,
                }),
                _ => Err(missing(
                    "`tension` of `reinforcement` needs the places of its bars, `grid` or `points`, and their `reach`; without both, `strength` is that of the bars of each anchor.",
                )),
            }
        });
        let shear = self.shear.iter().map(|Object(own)| ShearBars {
            direction: own.direction,
            strength: own.strength,
            count: own.count,
            offset: own.offset,
            arm: own.arm,
        });
        Ok(core::Reinforcement {
            tension: tension.transpose()?,
            shear: shear.collect(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TensionBreakout {
    coefficient: f64,
    depth_exponent: f64,
    spread: f64,
    edge_factor: f64,
    cracking_factor: f64,
    factor: f64,
    #[serde(default, deserialize_with = "optional")]
    splitting_distance: Option<f64>,
    narrow: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pullout {
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    bearing_area: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    coefficient: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cracking_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    factor: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SideBlowout {
    bearing_area: f64,
    coefficient: f64,
    distance_exponent: f64,
    area_exponent: f64,
    spread: f64,
    edge_factor: f64,
    clipped: bool,
    cracking_factor: f64,
    factor: f64,
    #[serde(default, deserialize_with = "optional")]
    depth_ratio: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bond {
    stress: f64,
    diameter: f64,
    distance: f64,
    edge_factor: f64,
    factor: f64,
    #[serde(default, deserialize_with = "optional")]
    splitting_distance: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShearBreakout {
    laws: Vec<Object<EdgeLaw>>,
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    diameter: Option<f64>,
    spread: f64,
    edge_factor: f64,
    thickness_exponent: f64,
    parallel_factor: f64,
    cracking_factor: f64,
    factor: f64,
    /// Only for anchors.
    #[serde(default, deserialize_with = "optional")]
    rows: Option<EdgeRows>,
    narrow: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EdgeRows {
    Each,
    Nearest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EdgeLaw {
    coefficient: f64,
    distance_exponent: f64,
    #[serde(default)]
    length_exponent: f64,
    #[serde(default)]
    diameter_exponent: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pryout {
    coefficient: f64,
    factor: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interaction {
    exponent: f64,
    limit: f64,
    /// Whether the steel of the anchors counts in both shares.
    steel: bool,
    #[serde(default)]
    ignored: f64,
}

impl ShearBreakout {
    fn edge(&self) -> EdgeBreakout {
        let law = |Object(law): &Object<EdgeLaw>| Law {
            coefficient: law.coefficient,
            distance_exponent: law.distance_exponent,
            length_exponent: law.length_exponent,
            diameter_exponent: law.diameter_exponent,
        };
        EdgeBreakout {
            laws: self.laws.iter().map(law).collect(),
            length: self.length,
            diameter: self.diameter,
            spread: self.spread,
            edge_factor: self.edge_factor,
            thickness_exponent: self.thickness_exponent,
            parallel_factor: self.parallel_factor,
            cracking_factor: self.cracking_factor,
            factor: self.factor,
            narrow: self.narrow,
        }
    }
}

impl Pullout {
    fn build(&self) -> EResult<core::Pullout> {
        let head = [
            self.bearing_area,
            self.coefficient,
            self.cracking_factor,
            self.factor,
        ];
        match (self.strength, head) {
            (Some(strength), [None, None, None, None]) => Ok(core::Pullout::Force(strength)),
            (None, [Some(area), Some(coefficient), Some(cracking), Some(factor)]) => {
                Ok(core::Pullout::Bearing {
                    area,
                    coefficient,
                    factor: cracking * factor,
                })
            }
            _ => Err(invalid(
                "`pullout` needs its `strength`, or `bearing_area`, `coefficient`, `cracking_factor`, and `factor`.",
            )),
        }
    }
}

impl Concrete {
    fn build(&self) -> EResult<core::Concrete> {
        Ok(core::Concrete {
            block: super::plate(self.size, &self.outline, self.thickness)?,
            strength: self.strength,
            strength_exponent: self.strength_exponent,
        })
    }

    /// Side of the input, from its corner to the next one, for one of the engine, which goes
    /// counterclockwise.
    fn side(&self, index: usize) -> usize {
        let corners = self.outline.len();
        let turned = self.outline.iter().zip(self.outline.iter().cycle().skip(1));
        let area: f64 = turned.map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
        if area < 0.0 {
            (2 * corners - 2 - index) % corners
        } else {
            index
        }
    }
}

impl Anchorage {
    fn build(&self, concrete: core::Concrete) -> EResult<Anchored> {
        let mut found = Anchored::new(concrete, self.depth);
        found.breakout = self
            .tension_breakout
            .as_ref()
            .map(|Object(own)| core::Breakout {
                coefficient: own.coefficient,
                depth_exponent: own.depth_exponent,
                spread: own.spread,
                edge_factor: own.edge_factor,
                cracking_factor: own.cracking_factor,
                factor: own.factor,
                splitting_distance: own.splitting_distance,
                narrow: own.narrow,
            });
        found.pullout = self.pullout.as_ref().map(|own| own.0.build()).transpose()?;
        found.blowout = self.side_blowout.as_ref().map(|Object(own)| core::Blowout {
            bearing_area: own.bearing_area,
            coefficient: own.coefficient,
            distance_exponent: own.distance_exponent,
            area_exponent: own.area_exponent,
            spread: own.spread,
            edge_factor: own.edge_factor,
            clipped: own.clipped,
            cracking_factor: own.cracking_factor,
            factor: own.factor,
            depth_ratio: own.depth_ratio,
        });
        found.bond = self.bond.as_ref().map(|Object(own)| core::Bond {
            stress: own.stress,
            diameter: own.diameter,
            distance: own.distance,
            edge_factor: own.edge_factor,
            factor: own.factor,
            splitting_distance: own.splitting_distance,
        });
        if let Some(Object(own)) = &self.shear_breakout {
            let rows = match own.rows {
                Some(EdgeRows::Each) => Rows::Each,
                Some(EdgeRows::Nearest) => Rows::Nearest,
                None => {
                    return Err(missing(
                        "`shear_breakout` needs `rows`: `each` or `nearest`.",
                    ))
                }
            };
            found.edge = Some((own.edge(), rows));
        }
        found.pryout = self.pryout.as_ref().map(|Object(own)| core::Pryout {
            coefficient: own.coefficient,
            factor: own.factor,
        });
        let bars = self.reinforcement.as_ref().map(|own| own.0.build());
        found.reinforcement = bars.transpose()?;
        Ok(found)
    }

    fn has_shear(&self) -> bool {
        let bars = self.reinforcement.as_ref();
        self.shear_breakout.is_some()
            || self.pryout.is_some()
            || self.interaction.is_some()
            || bars.is_some_and(|own| !own.0.shear.is_empty())
    }

    /// The rule for tension and shear at once, and whether it counts the steel.
    fn interaction(&self) -> Option<(core::Interaction, bool)> {
        let Object(own) = self.interaction.as_ref()?;
        let rule = core::Interaction {
            exponent: own.exponent,
            limit: own.limit,
            ignored: own.ignored,
        };
        Some((rule, own.steel))
    }
}

/// A lug ready to compute.
pub(crate) struct BuiltLug<'a> {
    pub plate: LugPlate,
    pub strength: LugStrength,
    pub breakout: Option<EdgeBreakout>,
    pub group: Option<&'a str>,
}

/// One anchor of the plate.
pub(crate) struct BuiltAnchor<'a> {
    pub at: [f64; 2],
    /// Strength in tension.
    pub strength: Option<f64>,
    pub flange: Option<Flange>,
    pub rod: Option<Rod>,
    pub washer_group: Option<&'a str>,
}

/// What a base plate gives besides its contact.
pub(crate) struct Holding<'a> {
    pub anchors: Vec<BuiltAnchor<'a>>,
    pub transfer: Transfer,
    pub lugs: Vec<BuiltLug<'a>>,
    pub concrete: Option<core::Concrete>,
    pub anchorage: Option<Anchored>,
    pub interaction: Option<(core::Interaction, bool)>,
}

impl Lug {
    fn build(&self) -> BuiltLug<'_> {
        BuiltLug {
            plate: LugPlate {
                at: self.at,
                direction: self.direction,
                width: self.width,
                thickness: self.thickness,
                top: self.top,
                depth: self.depth,
                bearing_depth: self.bearing_depth,
                share: self.share,
            },
            strength: LugStrength {
                bearing: self.bearing_stress,
                normal: self.stress,
                shear: self.shear_stress,
                exponent: self.interaction,
            },
            breakout: self.breakout.as_ref().map(|own| own.0.edge()),
            group: self.group.as_deref(),
        }
    }
}

impl AnchorPrying {
    fn build(&self, bolt: f64, thickness: f64, stress: f64) -> EResult<Flange> {
        let plastic = plastic_moment(thickness, stress)?;
        let lengths = match self.lengths {
            Some(lengths) => lengths,
            None => {
                let held = HeldBolt {
                    arm: self.arm,
                    edge: self.overhang,
                    backed: true,
                };
                // The flange that yields at both lines under the same force.
                [held.strength(1.0)?.0 * self.arm / 2.0; 2]
            }
        };
        Ok(Flange {
            arm: self.arm,
            overhang: self.overhang,
            stem: plastic * lengths[0],
            bolt_line: plastic * lengths[1],
            bolt,
        })
    }
}

impl AnchorShear {
    fn rod(&self, tension: f64) -> Rod {
        Rod {
            tension,
            shear: self.strength,
            exponent: self.interaction,
            bending: self.bending.as_ref().map(|Object(own)| RodBending {
                arm: own.arm,
                restraint: own.restraint,
                moment: own.moment,
            }),
        }
    }
}

impl BasePlate {
    /// Whether it gives anything of this file, so that its results have `checks`.
    pub fn holds(&self) -> bool {
        self.takes_shear()
            || self.anchorage.is_some()
            || self.anchors.iter().any(|set| set.0.prying.is_some())
    }

    /// Whether its actions can have shear.
    pub fn takes_shear(&self) -> bool {
        self.friction.is_some() || !self.lugs.is_empty() || self.takes_torsion()
    }

    /// Whether its actions can have a moment about z, which only anchors take.
    pub fn takes_torsion(&self) -> bool {
        self.anchors.iter().any(|set| set.0.shear.is_some())
    }

    /// Side of the concrete as the input gives it.
    pub fn concrete_side(&self, index: usize) -> usize {
        let concrete = self.concrete.as_ref();
        concrete.map_or(index, |own| own.0.side(index))
    }

    /// Rows that an action sends to groups.
    pub(super) fn sent(&self) -> usize {
        let lugs = self.lugs.iter().filter(|l| l.0.group.is_some()).count();
        let washers = self.anchors.iter().filter_map(|set| set.0.shear.as_ref());
        lugs + washers.filter(|s| s.0.washer_group.is_some()).count()
    }

    pub fn holding(&self) -> EResult<Holding<'_>> {
        let mut anchors = Vec::new();
        let mut stiffnesses = Vec::new();
        let sets = self.anchors.iter().filter_map(|set| set.0.shear.as_ref());
        let given: Vec<bool> = sets.map(|s| s.0.stiffness.is_some()).collect();
        if given.len() > 1 && !given.iter().all(|g| *g) {
            return Err(missing(
                "several sets of `anchors` with `shear` share it by `stiffness`: give it in the `shear` of each one.",
            ));
        }
        for (i, Object(set)) in self.anchors.iter().enumerate() {
            let place = within(format!("anchors {i}"));
            let flange = match (&set.prying, set.strength, self.stress()) {
                (None, ..) => None,
                (Some(Object(own)), Some(bolt), Some(stress)) => {
                    let flange = own.build(bolt, self.thickness(), stress).map_err(&place)?;
                    flange.strength().map_err(&place)?;
                    Some(flange)
                }
                _ => {
                    return Err(place(missing(
                        "`prying` needs the `strength` of the anchors and `bending.stress`.",
                    )))
                }
            };
            let shear = set.shear.as_ref().map(|s| &s.0);
            let rod = match (shear, set.strength) {
                (None, _) => None,
                (Some(own), Some(tension)) => {
                    let rod = own.rod(tension);
                    rod.checks(0, 0.0, 0.0).map_err(&place)?;
                    Some(rod)
                }
                _ => {
                    return Err(place(missing(
                        "`shear` needs the `strength` of the anchors in tension too.",
                    )))
                }
            };
            for at in super::places(set.grid.as_ref(), &set.points).map_err(&place)? {
                stiffnesses.push(shear.map(|own| own.stiffness.unwrap_or(1.0)));
                anchors.push(BuiltAnchor {
                    at,
                    strength: set.strength,
                    flange,
                    rod,
                    washer_group: shear.and_then(|own| own.washer_group.as_deref()),
                });
            }
        }
        let lugs: Vec<_> = self.lugs.iter().map(|l| l.0.build()).collect();
        let transfer = Transfer {
            friction: self.friction.as_ref().map(|Object(own)| Rub {
                coefficient: own.coefficient,
                stress: own.stress,
            }),
            lugs: lugs.iter().map(|l| l.plate).collect(),
            anchors: stiffnesses,
        };
        transfer.check()?;
        let concrete = self.concrete.as_ref().map(|own| own.0.build());
        let concrete = concrete.transpose().map_err(within("concrete".into()))?;
        let anchorage = match (&self.anchorage, &concrete) {
            (None, _) => None,
            (Some(Object(own)), Some(concrete)) => {
                let place = within("anchorage".into());
                let found = own.build(concrete.clone()).map_err(&place)?;
                let at: Vec<_> = anchors.iter().map(|a| a.at).collect();
                found.check(&at).map_err(&place)?;
                Some(found)
            }
            _ => return Err(missing("`anchorage` needs the `concrete`.")),
        };
        let interaction = self.anchorage.as_ref().and_then(|own| own.0.interaction());
        Ok(Holding {
            anchors,
            transfer,
            lugs,
            concrete,
            anchorage,
            interaction,
        })
    }

    /// Checks what [`Self::holding`] cannot: what needs other pieces or other fields.
    pub(super) fn check_holding(&self, options: &Options) -> EResult<()> {
        let holding = self.holding()?;
        if let Some((rule, _)) = holding.interaction {
            rule.of(1.0, 1.0).map_err(within("anchorage".into()))?;
        }
        if let Some(Object(own)) = &self.anchorage {
            if holding.anchors.is_empty() {
                return Err(missing("`anchorage` needs `anchors`."));
            }
            if own.has_shear() && !self.takes_torsion() {
                return Err(missing(
                    "`shear_breakout`, `pryout`, `interaction`, and the `shear` of `reinforcement` need the `shear` of some `anchors`.",
                ));
            }
        }
        for (i, own) in holding.lugs.iter().enumerate() {
            let place = within(format!("lugs {i}"));
            let breakout = match (&own.breakout, &holding.concrete) {
                (None, _) => None,
                (Some(edge), Some(concrete)) => Some((edge, concrete)),
                _ => return Err(place(missing("`breakout` needs the `concrete`."))),
            };
            own.plate
                .checks(i, own.plate.normal(), &own.strength, breakout)
                .map_err(&place)?;
            let rows = self.lugs[i].0.breakout.as_ref().and_then(|b| b.0.rows);
            if rows.is_some() {
                return Err(place(invalid("`rows` is only for anchors: leave it out.")));
            }
            if let Some(group) = own.group {
                options.takes_any(group).map_err(&place)?;
            }
        }
        for anchor in &holding.anchors {
            if let Some(group) = anchor.washer_group {
                options.takes_any(group)?;
            }
        }
        Ok(())
    }
}

impl Options {
    /// Fails if a group is missing or cannot take a force out of its plane.
    fn takes_any(&self, id: &str) -> EResult<()> {
        let Object(group) = &self.groups[self.group(id)?];
        if group.method == super::GroupMethod::InstantaneousCenter {
            return Err(invalid(format!(
                "group {id} receives a moment out of its plane: it needs the method `elastic`."
            )));
        }
        Ok(())
    }
}
