//! Results of `tanks`, `silos`, and `gravityDams`.
use super::{FootingCheck, Scale};
use engine_core::units::UnitExpression;
use serde::Deserialize;

/// Largest value of several, and where it comes from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CaseValue {
    /// Filling, state, or motion.
    pub from: String,
    /// With its sign.
    pub value: f64,
}

/// Cylindrical wall of `tanks`, per length. The largest values of all its cases are searched along
/// the whole wall; `None` if there is none.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankWall {
    /// Wall ID.
    pub wall: String,
    /// In the order given.
    pub cases: Vec<TankWallCase>,
    /// Radial displacement of either sign.
    #[serde(default)]
    pub displacement: Option<TankPeak>,
    /// Ring force in tension.
    #[serde(default)]
    pub hoop_tension: Option<TankPeak>,
    /// Ring force in compression, negative.
    #[serde(default)]
    pub hoop_compression: Option<TankPeak>,
    /// Vertical moment that stretches the outer face.
    #[serde(default)]
    pub outer_moment: Option<TankPeak>,
    /// Vertical moment that stretches the inner face, negative.
    #[serde(default)]
    pub inner_moment: Option<TankPeak>,
    /// Shear of either sign.
    #[serde(default)]
    pub shear: Option<TankPeak>,
}

/// Largest value of a [`TankWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankPeak {
    /// Case.
    pub from: String,
    /// With its sign.
    pub value: f64,
    /// Below the top.
    pub depth: f64,
}

/// A [`TankWall`] in one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankWallCase {
    /// Case.
    pub case: String,
    /// From the top to the base.
    pub stations: Vec<TankStation>,
}

/// A [`TankWall`] at one depth, per length.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct TankStation {
    /// Below the top.
    pub depth: f64,
    /// Positive outward.
    pub pressure: f64,
    /// Radial, positive outward.
    pub displacement: f64,
    /// Ring force, positive in tension.
    pub hoop: f64,
    /// In vertical strips, positive with tension on the outer face.
    pub moment: f64,
    /// In the rings, with the same sign.
    pub hoop_moment: f64,
    /// Positive when what is above is pushed outward.
    pub shear: f64,
}

/// Rectangular tank of `tanks`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankCells {
    /// Its ID.
    pub tank: String,
    /// Every wall of every cell.
    pub panels: Vec<TankPanel>,
    /// In the order given.
    pub fillings: Vec<TankFilling>,
}

/// Wall between two corners of a cell of [`TankCells`]: net force of the pressures and its moment
/// at the foot, per length, in the filling where they are largest. `None` if there is none.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankPanel {
    /// Place of the cell along x and y, from 1.
    pub cell: [usize; 2],
    /// `min_x`, `max_x`, `min_y`, or `max_y`.
    pub side: String,
    /// Cell behind it; `None` outside.
    #[serde(default)]
    pub neighbor: Option<[usize; 2]>,
    /// Between its corners.
    pub span: f64,
    /// From the cell to what is behind.
    #[serde(default)]
    pub outward_force: Option<CaseValue>,
    /// Of the pressures from the cell.
    #[serde(default)]
    pub outward_moment: Option<CaseValue>,
    /// Toward the cell.
    #[serde(default)]
    pub inward_force: Option<CaseValue>,
    /// Of the pressures toward the cell.
    #[serde(default)]
    pub inward_moment: Option<CaseValue>,
}

/// [`TankCells`] with one filling.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankFilling {
    /// Its ID.
    pub filling: String,
    /// Of the liquid.
    pub weight: f64,
    /// Pressure on each floor, first along x.
    pub floors: Vec<f64>,
    /// Of the weight, from the corner of the first cell; `None` without liquid.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
}

/// Flotation of a tank of `tanks`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankFlotation {
    /// Its ID.
    pub tank: String,
    /// Force of the water against the factored weight, in the worst state.
    #[serde(default)]
    pub uplift: Option<FootingCheck>,
    /// Least height of the water above the underside that would lift the tank.
    pub lifting_head: CaseValue,
}

/// Liquid of `tanks` in an earthquake, with the largest values of its motions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankLiquid {
    /// Its ID.
    pub liquid: String,
    /// All of it.
    pub mass: f64,
    /// What moves with the tank.
    pub impulsive: ImpulsiveMass,
    /// Sloshing modes, the slowest first.
    pub convective: Vec<ConvectiveMass>,
    /// In the order given.
    #[serde(default)]
    pub motions: Vec<LiquidMotion>,
    /// Horizontal force.
    #[serde(default)]
    pub shear: Option<CaseValue>,
    /// At the base of the walls.
    #[serde(default)]
    pub moment_walls: Option<CaseValue>,
    /// Below the floor, with its pressure.
    #[serde(default)]
    pub moment_with_floor: Option<CaseValue>,
    /// Height of the wave.
    #[serde(default)]
    pub wave: Option<TankWave>,
}

/// Mass of a [`TankLiquid`] that moves with the tank, and its heights above the floor.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ImpulsiveMass {
    /// Mass.
    pub mass: f64,
    /// That gives the moment of the walls.
    pub height_walls: f64,
    /// That gives the moment of the walls and the floor.
    pub height_with_floor: f64,
}

/// Sloshing mode of a [`TankLiquid`] as a mass on a spring.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ConvectiveMass {
    /// Mass.
    pub mass: f64,
    /// That gives the moment of the walls.
    pub height_walls: f64,
    /// That gives the moment of the walls and the floor.
    pub height_with_floor: f64,
    /// Force per length.
    pub stiffness: f64,
    /// Seconds.
    pub period: f64,
}

/// A [`TankLiquid`] in one motion, without the forces of the tank itself.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LiquidMotion {
    /// Its ID.
    pub motion: String,
    /// Horizontal force.
    pub shear: f64,
    /// At the base of the walls.
    pub moment_walls: f64,
    /// Below the floor, with its pressure.
    pub moment_with_floor: f64,
    /// Height of the wave.
    pub wave: f64,
    /// By depth below the surface.
    pub wall: Vec<LiquidPressure>,
    /// By distance from the center.
    pub floor: Vec<LiquidPressure>,
}

/// Largest pressures that a motion adds at a point, without the one at rest.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct LiquidPressure {
    /// Below the surface; `None` on the floor.
    #[serde(default)]
    pub depth: Option<f64>,
    /// From the center along the motion; `None` on the wall.
    #[serde(default)]
    pub x: Option<f64>,
    /// Of the liquid that moves with the tank.
    pub impulsive: f64,
    /// Of the sloshing.
    pub convective: f64,
    /// Of the vertical motion.
    pub vertical: f64,
    /// The three together.
    pub total: f64,
}

/// Highest wave of a [`TankLiquid`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TankWave {
    /// Motion.
    pub from: String,
    /// Height.
    pub value: f64,
    /// Over the freeboard: up to 1 it stays inside.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Elevated tank of `tanks`, with its structure.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ElevatedTank {
    /// Its ID.
    pub tank: String,
    /// The slow one first.
    pub modes: Vec<ElevatedMode>,
    /// In the order given.
    pub motions: Vec<ElevatedMotion>,
    /// Largest at the base of the support.
    pub shear: CaseValue,
    /// Largest at the base of the support.
    pub moment: CaseValue,
}

/// Mode of an [`ElevatedTank`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ElevatedMode {
    /// Seconds.
    pub period: f64,
    /// Displacements of the lower and of the convective mass for a spectral displacement of 1.
    pub shape: [f64; 2],
    /// That the base sees.
    pub effective_mass: f64,
}

/// An [`ElevatedTank`] in one motion.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ElevatedMotion {
    /// Its ID.
    pub motion: String,
    /// At the base of the support.
    pub shear: f64,
    /// At the base of the support.
    pub moment: f64,
}

/// Silo of `silos`, each value in the state where it is largest.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Silo {
    /// Its ID.
    pub silo: String,
    /// In the order given.
    pub states: Vec<SiloState>,
    /// Pressure on the walls.
    pub horizontal: SiloPeak,
    /// Down the walls.
    pub friction: SiloPeak,
    /// Mean vertical stress.
    pub vertical: SiloPeak,
    /// Friction added up from the surface, per length of perimeter.
    pub wall_force: SiloPeak,
    /// Largest values of the hopper.
    #[serde(default)]
    pub hopper: Option<SiloHopper>,
}

/// Largest value of a [`Silo`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiloPeak {
    /// State.
    pub from: String,
    /// Value.
    pub value: f64,
    /// Below the surface of the solid; `None` in the hopper.
    #[serde(default)]
    pub depth: Option<f64>,
    /// Above the apex of the hopper; `None` in the bin.
    #[serde(default)]
    pub height: Option<f64>,
}

/// A [`Silo`] in one state.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiloState {
    /// Its ID.
    pub state: String,
    /// From the surface to the foot of the walls.
    pub bin: Vec<BinStation>,
    /// Under the bin.
    #[serde(default)]
    pub hopper: Option<HopperState>,
}

/// Bin of a [`Silo`] at one depth.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct BinStation {
    /// Below the surface of the solid.
    pub depth: f64,
    /// Pressure on the walls.
    pub horizontal: f64,
    /// Down the walls.
    pub friction: f64,
    /// Mean vertical stress.
    pub vertical: f64,
    /// Friction added up from the surface, per length of perimeter.
    pub wall_force: f64,
}

/// Hopper of a [`Silo`] in one state.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HopperState {
    /// Pressure on the wall over the vertical stress.
    pub wall_ratio: f64,
    /// Coefficient that acts, lower than the one given on a flat hopper.
    pub wall_friction: f64,
    /// From the outlet to the bin.
    pub stations: Vec<HopperStation>,
}

/// Hopper of a [`Silo`] at one height.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct HopperStation {
    /// Above the point where the walls would meet.
    pub height: f64,
    /// Pressure across the wall.
    pub normal: f64,
    /// Along the wall.
    pub friction: f64,
    /// Mean vertical stress.
    pub vertical: f64,
    /// Vertical force that the walls take from there to the bin; per length in a wedge.
    pub wall_force: f64,
}

/// Largest values of the hopper of a [`Silo`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiloHopper {
    /// Height of the outlet above the apex.
    pub outlet: f64,
    /// Height of the bin above the apex.
    pub top: f64,
    /// Whether the forces are per length, as in a wedge.
    pub per_length: bool,
    /// Pressure across the wall.
    pub normal: SiloPeak,
    /// Along the wall.
    pub friction: SiloPeak,
    /// Mean vertical stress.
    pub vertical: SiloPeak,
    /// Vertical force that the walls take.
    pub wall_force: SiloPeak,
}

/// Dam of `gravityDams`, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GravityDam {
    /// Its ID.
    pub dam: String,
    /// The check closest to its limit, or farthest past it.
    pub governs: DamGoverning,
    /// In the order given.
    pub sections: Vec<DamSection>,
}

/// What governs a [`GravityDam`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamGoverning {
    /// Section.
    pub section: String,
    /// `equilibrium`, `sliding`, `overturning`, `compression`, `tension`, or `crack`.
    pub check: String,
    /// Combination.
    pub from: String,
    /// Up to 1 it meets its limit; `None` if nothing balances the section.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Section of a [`GravityDam`], each check in the combination where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamSection {
    /// Its ID.
    pub section: String,
    /// Upstream end.
    pub upstream: [f64; 2],
    /// Downstream end.
    pub downstream: [f64; 2],
    /// Between them.
    pub length: f64,
    /// Each action of each loading, without factors.
    pub actions: Vec<DamAction>,
    /// In the order given.
    pub combinations: Vec<DamCombination>,
    /// Force along the section; `resisted` is already divided by the limit.
    #[serde(default)]
    pub sliding: Option<FootingCheck>,
    /// Moments about the downstream end; `resisted` is already divided by the limit.
    #[serde(default)]
    pub overturning: Option<FootingCheck>,
    /// Largest principal stress at a face.
    #[serde(default)]
    pub compression: Option<DamStress>,
    /// Largest tension across a section that does not crack.
    #[serde(default)]
    pub tension: Option<DamStress>,
    /// Longest crack.
    #[serde(default)]
    pub crack: Option<DamCrack>,
    /// Combinations that nothing balances: they have no utilization there.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// Action on a [`DamSection`], without its factor and without a crack.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamAction {
    /// Loading.
    pub loading: String,
    /// `weight`, `headwater`, `tailwater`, `silt`, `ice`, `uplift`, `inertia`, or `hydrodynamic`.
    pub action: String,
    /// Positive downstream.
    pub horizontal: f64,
    /// Positive downward.
    pub vertical: f64,
    /// Moment of the vertical force about the downstream end.
    pub restoring: f64,
    /// Moment of the horizontal force about the downstream end.
    pub overturning: f64,
}

/// Factored forces on a [`DamSection`], with the water of its crack.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamCombination {
    /// Its ID.
    pub combination: String,
    /// Across the section, positive in compression.
    pub normal: f64,
    /// Along the section, positive downstream.
    pub shear: f64,
    /// About the downstream end.
    pub moment: f64,
    /// Place of the resultant.
    #[serde(default)]
    pub from_downstream: Option<f64>,
    /// Across the section at the upstream and downstream faces, positive in compression; `None`
    /// if nothing balances it.
    #[serde(default)]
    pub stresses: Option<[f64; 2]>,
    /// Length in compression; `None` if nothing balances it.
    #[serde(default)]
    pub compressed: Option<f64>,
}

/// Largest stress of a [`DamSection`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamStress {
    /// Combination.
    pub from: String,
    /// `upstream` or `downstream`.
    pub face: String,
    /// Stress.
    pub stress: f64,
    /// Over its limit.
    pub utilization: f64,
}

/// Longest crack of a [`DamSection`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamCrack {
    /// Combination.
    pub from: String,
    /// That opens: `upstream` or `downstream`.
    pub face: String,
    /// Of the crack.
    pub length: f64,
    /// Part of the section in compression.
    pub compressed: f64,
    /// Against its limit.
    pub utilization: f64,
}

fn change(values: &mut [(&mut f64, UnitExpression)]) {
    for (value, unit) in values {
        **value = unit.from_si(**value);
    }
}

// A moment per length is a force.
impl Scale {
    pub(super) fn tank_wall(&self, wall: &mut TankWall) {
        for (peak, unit) in [
            (&mut wall.displacement, self.length),
            (&mut wall.hoop_tension, self.per_length),
            (&mut wall.hoop_compression, self.per_length),
            (&mut wall.outer_moment, self.force),
            (&mut wall.inner_moment, self.force),
            (&mut wall.shear, self.per_length),
        ] {
            if let Some(p) = peak {
                change(&mut [(&mut p.value, unit), (&mut p.depth, self.length)]);
            }
        }
        for s in wall.cases.iter_mut().flat_map(|c| &mut c.stations) {
            change(&mut [
                (&mut s.depth, self.length),
                (&mut s.pressure, self.stress),
                (&mut s.displacement, self.length),
                (&mut s.hoop, self.per_length),
                (&mut s.moment, self.force),
                (&mut s.hoop_moment, self.force),
                (&mut s.shear, self.per_length),
            ]);
        }
    }

    pub(super) fn tank_cells(&self, tank: &mut TankCells) {
        for panel in &mut tank.panels {
            panel.span = self.length.from_si(panel.span);
            for (found, unit) in [
                (&mut panel.outward_force, self.per_length),
                (&mut panel.outward_moment, self.force),
                (&mut panel.inward_force, self.per_length),
                (&mut panel.inward_moment, self.force),
            ] {
                if let Some(found) = found {
                    found.value = unit.from_si(found.value);
                }
            }
        }
        for filling in &mut tank.fillings {
            filling.weight = self.force.from_si(filling.weight);
            for floor in &mut filling.floors {
                *floor = self.stress.from_si(*floor);
            }
            filling.center = filling.center.map(|c| c.map(|v| self.length.from_si(v)));
        }
    }

    pub(super) fn tank_flotation(&self, tank: &mut TankFlotation) {
        if let Some(c) = &mut tank.uplift {
            change(&mut [(&mut c.demand, self.force), (&mut c.resisted, self.force)]);
        }
        tank.lifting_head.value = self.length.from_si(tank.lifting_head.value);
    }

    pub(super) fn tank_liquid(&self, liquid: &mut TankLiquid) {
        let rigid = &mut liquid.impulsive;
        change(&mut [
            (&mut liquid.mass, self.mass),
            (&mut rigid.mass, self.mass),
            (&mut rigid.height_walls, self.length),
            (&mut rigid.height_with_floor, self.length),
        ]);
        for c in &mut liquid.convective {
            change(&mut [
                (&mut c.mass, self.mass),
                (&mut c.height_walls, self.length),
                (&mut c.height_with_floor, self.length),
                (&mut c.stiffness, self.per_length),
            ]);
        }
        for m in &mut liquid.motions {
            change(&mut [
                (&mut m.shear, self.force),
                (&mut m.moment_walls, self.moment),
                (&mut m.moment_with_floor, self.moment),
                (&mut m.wave, self.length),
            ]);
            for p in m.wall.iter_mut().chain(&mut m.floor) {
                p.depth = p.depth.map(|v| self.length.from_si(v));
                p.x = p.x.map(|v| self.length.from_si(v));
                change(&mut [
                    (&mut p.impulsive, self.stress),
                    (&mut p.convective, self.stress),
                    (&mut p.vertical, self.stress),
                    (&mut p.total, self.stress),
                ]);
            }
        }
        for (found, unit) in [
            (&mut liquid.shear, self.force),
            (&mut liquid.moment_walls, self.moment),
            (&mut liquid.moment_with_floor, self.moment),
        ] {
            if let Some(found) = found {
                found.value = unit.from_si(found.value);
            }
        }
        if let Some(wave) = &mut liquid.wave {
            wave.value = self.length.from_si(wave.value);
        }
    }

    pub(super) fn elevated_tank(&self, tank: &mut ElevatedTank) {
        for mode in &mut tank.modes {
            mode.effective_mass = self.mass.from_si(mode.effective_mass);
        }
        for m in &mut tank.motions {
            change(&mut [(&mut m.shear, self.force), (&mut m.moment, self.moment)]);
        }
        change(&mut [
            (&mut tank.shear.value, self.force),
            (&mut tank.moment.value, self.moment),
        ]);
    }

    pub(super) fn silo(&self, silo: &mut Silo) {
        let peak = |p: &mut SiloPeak, unit: UnitExpression| {
            p.value = unit.from_si(p.value);
            p.depth = p.depth.map(|v| self.length.from_si(v));
            p.height = p.height.map(|v| self.length.from_si(v));
        };
        peak(&mut silo.horizontal, self.stress);
        peak(&mut silo.friction, self.stress);
        peak(&mut silo.vertical, self.stress);
        peak(&mut silo.wall_force, self.per_length);
        let mut force = self.force;
        if let Some(h) = &mut silo.hopper {
            if h.per_length {
                force = self.per_length;
            }
            change(&mut [(&mut h.outlet, self.length), (&mut h.top, self.length)]);
            peak(&mut h.normal, self.stress);
            peak(&mut h.friction, self.stress);
            peak(&mut h.vertical, self.stress);
            peak(&mut h.wall_force, force);
        }
        for state in &mut silo.states {
            for s in &mut state.bin {
                change(&mut [
                    (&mut s.depth, self.length),
                    (&mut s.horizontal, self.stress),
                    (&mut s.friction, self.stress),
                    (&mut s.vertical, self.stress),
                    (&mut s.wall_force, self.per_length),
                ]);
            }
            for s in state.hopper.iter_mut().flat_map(|h| &mut h.stations) {
                change(&mut [
                    (&mut s.height, self.length),
                    (&mut s.normal, self.stress),
                    (&mut s.friction, self.stress),
                    (&mut s.vertical, self.stress),
                    (&mut s.wall_force, force),
                ]);
            }
        }
    }

    pub(super) fn gravity_dam(&self, dam: &mut GravityDam) {
        for section in &mut dam.sections {
            section.length = self.length.from_si(section.length);
            for v in section.upstream.iter_mut().chain(&mut section.downstream) {
                *v = self.length.from_si(*v);
            }
            for a in &mut section.actions {
                change(&mut [
                    (&mut a.horizontal, self.per_length),
                    (&mut a.vertical, self.per_length),
                    (&mut a.restoring, self.force),
                    (&mut a.overturning, self.force),
                ]);
            }
            for c in &mut section.combinations {
                change(&mut [
                    (&mut c.normal, self.per_length),
                    (&mut c.shear, self.per_length),
                    (&mut c.moment, self.force),
                ]);
                c.from_downstream = c.from_downstream.map(|v| self.length.from_si(v));
                c.stresses = c.stresses.map(|s| s.map(|v| self.stress.from_si(v)));
                c.compressed = c.compressed.map(|v| self.length.from_si(v));
            }
            for (check, unit) in [
                (&mut section.sliding, self.per_length),
                (&mut section.overturning, self.force),
            ] {
                if let Some(c) = check {
                    change(&mut [(&mut c.demand, unit), (&mut c.resisted, unit)]);
                }
            }
            for s in [&mut section.compression, &mut section.tension]
                .into_iter()
                .flatten()
            {
                s.stress = self.stress.from_si(s.stress);
            }
            if let Some(c) = &mut section.crack {
                c.length = self.length.from_si(c.length);
            }
        }
    }
}
