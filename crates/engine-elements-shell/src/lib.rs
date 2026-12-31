//! Elastic shells for walls and slabs, with six DOFs per node: [`Shell`] has four nodes and
//! [`Triangle`] three.
//!
//! [`Shell`] is a flat element on the mean plane of its nodes, thin or moderately thick:
//! - membrane: bilinear displacements plus two incompatible modes per component, so a
//!   wall one element deep bends without locking;
//! - normal rotation: tied with modulus G to the rotation of the membrane, including the
//!   incompatible modes, so beams can frame into the wall and there is no factor to tune;
//! - bending: independent rotations, with the transverse shear strain interpolated from
//!   the midpoints of the sides, so thin plates do not lock;
//! - nodes out of the mean plane are joined to it by rigid arms along the normal.
//!
//! Both are linear, for small displacements. `new` makes them homogeneous and isotropic;
//! `with_section` takes any [`section`]: orthotropic, made of plies, or ribbed.
//! [`ShellElement`] adds temperature and loads that change inside an element, and [`soil`]
//! the ground under a slab. [`reinforced::ReinforcedShell`] is the four-node one with concrete
//! that cracks and crushes and bars that yield, and [`second_order::SecondOrderSlab`] is an
//! elastic one whose membrane forces act on its deformed shape. Derivations in `provenance/ENG-ELM-008.md`,
//! `provenance/ENG-ELM-012.md`, and `provenance/ENG-ELM-015.md`.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod geometry;
mod loads;
mod matrices;
mod quad;
pub mod reinforced;
pub mod second_order;
pub mod section;
mod slab;
pub mod soil;
mod triangle;

use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfaceElement,
    SurfacePoint,
};
use engine_core::{ContractId, Dof, EResult, EngineError, Real};
use engine_linalg::DMat;
use geometry::Geometry;
pub use loads::ShellElement;
use matrices::{Condensed, Vector};
use section::Section;
pub use slab::Slab;
pub use soil::Founded;
pub use triangle::Triangle;

/// Four-node shell of constant section, SI properties.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shell {
    section: Section,
    axis: Option<[Real; 3]>,
}

impl Shell {
    /// Homogeneous and isotropic, centered on its nodes.
    /// E > 0 (Pa), −1 < ν < 0.5, thickness > 0 (m), density ≥ 0 (kg/m³).
    /// `axis` is a global direction whose projection on the shell is local x; without it,
    /// local x joins the midpoints of sides 4-1 and 2-3.
    /// ENG-E-0010 for values out of range, ENG-E-0008 for nonfinite ones.
    pub fn new(
        e: Real,
        nu: Real,
        thickness: Real,
        density: Real,
        axis: Option<[Real; 3]>,
    ) -> EResult<Self> {
        finite(&[e, nu, thickness, density])?;
        finite(&axis.unwrap_or([0.0; 3]))?;
        let section = Section::isotropic(e, nu, thickness, density)?;
        Ok(Self { section, axis })
    }

    /// Any section, with its axes x and y along those of the shell. `axis` is as in
    /// [`Self::new`], and only a section that is the same in every direction can do without.
    /// ENG-E-0008 for a nonfinite axis.
    pub fn with_section(section: Section, axis: Option<[Real; 3]>) -> EResult<Self> {
        finite(&axis.unwrap_or([0.0; 3]))?;
        Ok(Self { section, axis })
    }

    pub(crate) fn of(self, section: Section) -> Self {
        Self { section, ..self }
    }

    fn geometry(&self, ctx: &ElementCtx<'_>) -> EResult<Geometry> {
        Geometry::new(ctx, self.axis)
    }

    fn matrix(rows: &matrices::Matrix) -> EResult<DMat> {
        DMat::new(24, 24, rows.iter().flatten().copied().collect())
    }
}

impl Element for Shell {
    fn kind(&self) -> &'static str {
        "shell.quad_elastic"
    }
    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }
    fn n_nodes(&self) -> usize {
        4
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        size(committed, 0)?;
        size(u_e, 24)?;
        let g = self.geometry(ctx)?;
        let k = g.global_matrix(&Condensed::new(&self.section, &g)?.stiffness);
        let force: Vec<Real> = k
            .iter()
            .map(|row| row.iter().zip(u_e).map(|(k, u)| k * u).sum())
            .collect();
        finite(&force)?;
        Ok(ElementResponse {
            internal_force: force,
            tangent: Self::matrix(&k)?,
            trial_state: vec![],
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        if self.section.mass == 0.0 {
            return Ok(None);
        }
        let g = self.geometry(ctx)?;
        Self::matrix(&matrices::mass(&self.section, &g, kind)).map(Some)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        let force_per_area = acceleration.map(|g| self.section.mass * g);
        finite(&acceleration)?;
        finite(&force_per_area)?;
        Ok(MemberLoad::Surface { force_per_area })
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        size(committed, 0)?;
        size(u_e, 24)?;
        let g = self.geometry(ctx)?;
        let kg = g.global_matrix(&matrices::geometric(
            &self.section,
            &g,
            &g.local_vector(u_e),
            &[0.0; 9],
        )?);
        finite(kg.as_flattened())?;
        Self::matrix(&kg).map(Some)
    }
    /// The membrane forces come from the displacements and the strains without stress: a load
    /// on the surface only changes them through the mesh.
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        match loads::strain_of(loads)? {
            Some(free) => {
                size(committed, 0)?;
                self.geometric_stiffness_with(ctx, u_e, &free).map(Some)
            }
            None => self.geometric_stiffness(ctx, u_e, committed),
        }
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        match load {
            MemberLoad::SurfaceNodal { forces } => return loads::nodal(forces, self.n_nodes()),
            MemberLoad::SurfaceStrain { .. } => {
                let free = loads::strain_of(std::slice::from_ref(load))?.unwrap_or_default();
                return self.free_strain_load(ctx, &free);
            }
            _ => {}
        }
        let g = self.geometry(ctx)?;
        let mut f = [0.0; 24];
        match *load {
            MemberLoad::Surface { force_per_area } => {
                finite(&force_per_area)?;
                let p = g.to_local(force_per_area);
                for point in g.gauss() {
                    for (i, n) in point.n.iter().enumerate() {
                        for (axis, p) in p.iter().enumerate() {
                            f[6 * i + axis] += n * p * point.area;
                        }
                    }
                }
            }
            MemberLoad::Pressure {
                level,
                at_level,
                gradient,
            } => {
                finite(&[level, at_level, gradient])?;
                for (depth, point) in g.below(ctx.coords, level) {
                    let p = at_level + gradient * depth;
                    for (i, n) in point.n.iter().enumerate() {
                        f[6 * i + 2] += n * p * point.area;
                    }
                }
            }
            _ => return Err(unsupported_load()),
        }
        let f = g.global_vector(&f);
        finite(&f)?;
        Ok(f.to_vec())
    }
    fn recover(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
        _loads: &[MemberLoad],
        _stations: &[Real],
    ) -> EResult<ElementOutput> {
        Err(EngineError::new(
            "ENG-E-0013",
            "Shell: results are recovered at points, not at stations.",
        ))
    }
}

impl SurfaceElement for Shell {
    fn axes(&self, ctx: &ElementCtx<'_>) -> EResult<[[Real; 3]; 3]> {
        Ok(self.geometry(ctx)?.axes)
    }
    fn recover_loaded_surface(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        match loads::strain_of(loads)? {
            Some(free) => self.recover_with(ctx, u_e, &free),
            None => self.recover_surface(ctx, u_e),
        }
    }
    fn recover_surface(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<Vec<SurfacePoint>> {
        size(u_e, 24)?;
        let g = self.geometry(ctx)?;
        let u: Vector = g.local_vector(u_e);
        let sampled = Condensed::new(&self.section, &g)?.resultants(&self.section, &u);
        spread(&sampled)
    }
}

/// Center and corners of the bilinear field through the four Gauss points, where the values
/// are best.
fn spread(sampled: &[[Real; 8]; 4]) -> EResult<Vec<SurfacePoint>> {
    [
        [0.0, 0.0],
        [-1.0, -1.0],
        [1.0, -1.0],
        [1.0, 1.0],
        [-1.0, 1.0],
    ]
    .into_iter()
    .map(|natural| {
        let weights = geometry::shape(natural.map(|x| x / geometry::GAUSS)).0;
        let mut resultants = [0.0; 8];
        for (values, w) in sampled.iter().zip(weights) {
            for (sum, v) in resultants.iter_mut().zip(values) {
                *sum += w * v;
            }
        }
        finite(&resultants)?;
        Ok(SurfacePoint {
            natural,
            resultants,
        })
    })
    .collect()
}

fn unsupported_load() -> EngineError {
    EngineError::new("ENG-E-0013", "Shell: only surface loads are supported.")
}
fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}
fn finite(values: &[Real]) -> EResult<()> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(EngineError::new(
            "ENG-E-0008",
            "Shell: non-finite input or result.",
        ));
    }
    Ok(())
}
fn size(values: &[Real], expected: usize) -> EResult<()> {
    if values.len() != expected {
        return Err(invalid("Shell: incompatible vector size."));
    }
    finite(values)
}
