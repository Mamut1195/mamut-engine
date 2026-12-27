//! Parts of the structure and the data of each one that do not change with the stages.
use super::hosts::minus;
use super::invalid;
use engine_assembly::DofMap;
use engine_contracts::{Element, ElementCtx, ElementParams, MemberLoad, SurfaceElement};
use engine_core::math;
use engine_core::{Dim, Dof, DofIndex, EResult, EntityRef, MemberId, NodeId, Real};
use engine_linalg::DMat;

/// Element of a part.
#[derive(Clone, Copy)]
pub enum Body<'a> {
    /// Member or spring.
    Member(&'a dyn Element),
    /// Wall or slab element.
    Surface(&'a dyn SurfaceElement),
}

impl Body<'_> {
    pub(super) fn dofs(&self) -> &'static [Dof] {
        match self {
            Self::Member(e) => e.dofs_per_node(),
            Self::Surface(e) => e.dofs_per_node(),
        }
    }

    pub(super) fn load_vector(
        &self,
        ctx: &ElementCtx<'_>,
        load: &MemberLoad,
    ) -> EResult<Vec<Real>> {
        match self {
            Self::Member(e) => e.load_vector(ctx, load),
            Self::Surface(e) => e.load_vector(ctx, load),
        }
    }
}

/// Element that a stage can add or remove, with its loads.
pub struct Part<'a> {
    /// Unique among members and surfaces.
    pub id: MemberId,
    /// Nodes in the order of the element.
    pub nodes: &'a [NodeId],
    /// Dimension of its context.
    pub dim: Dim,
    /// Resolved parameters.
    pub params: &'a ElementParams,
    /// The element, linear and without history.
    pub body: Body<'a>,
    /// Loads of each case of the model. An initial strain of a truss is allowed here.
    pub loads: &'a [Vec<MemberLoad>],
    /// Places of a member, x/L, where its forces are read besides those of any case.
    pub places: &'a [Real],
    /// Position in [`super::Job::ageing`]; none is elastic.
    pub ageing: Option<usize>,
}

/// Strain without stress that is not a uniform expansion: that of the load of a member
/// `[0, ry′, rz′, 0, 0, 0]`, or of a surface `[membrane, curvature]`.
pub(super) type Strain = [Real; 6];

/// Constant data of a part.
pub(super) struct Fixed {
    pub coords: Vec<[Real; 3]>,
    pub location: Vec<DofIndex>,
    /// Stiffness with the modulus of the model.
    pub stiffness: DMat,
    /// Displacements of a unit uniform expansion.
    pub expansion: Vec<Real>,
    /// Of a spring between separated nodes.
    pub line: Option<Line>,
}

/// Line between the nodes of a spring. The part of its force along it turns with the line, so
/// it pushes the nodes sideways, in directions that the spring itself may not have.
pub(super) struct Line {
    /// Translations of a node, and which ones of both nodes the structure has, by position.
    pub dofs: &'static [Dof],
    pub places: Vec<usize>,
    /// Their global indices.
    pub location: Vec<DofIndex>,
    /// `(I − n nᵀ)/L` on them: the geometric stiffness of a unit tension.
    pub unit: DMat,
    /// Tension from the forces of the spring on its own directions.
    pub pull: Vec<Real>,
}

impl Line {
    fn of(part: &Part<'_>, coords: &[[Real; 3]], map: &DofMap) -> EResult<Option<Self>> {
        let own = part.body.dofs();
        let Body::Member(e) = part.body else {
            return Ok(None);
        };
        let turns = own.iter().any(|d| d.index() >= 3);
        let (true, false, [a, b]) = (e.kind().starts_with("spring"), turns, coords) else {
            return Ok(None);
        };
        let along = minus(*b, *a);
        let length = math::hypot(math::hypot(along[0], along[1]), along[2]);
        if length == 0.0 {
            return Ok(None);
        }
        let axis = along.map(|v| v / length);
        let dofs = &part.dim.dofs()[..if part.dim == Dim::D2 { 2 } else { 3 }];
        let (mut places, mut location) = (vec![], vec![]);
        for (k, &node) in part.nodes.iter().enumerate() {
            for (i, &dof) in dofs.iter().enumerate() {
                // What the structure does not have does not move.
                if let Ok(index) = map.global_index(node, dof) {
                    places.push(k * dofs.len() + i);
                    location.push(index);
                }
            }
        }
        let mut unit = Vec::with_capacity(places.len() * places.len());
        for &p in &places {
            for &q in &places {
                let (i, j) = (p % dofs.len(), q % dofs.len());
                let across = Real::from(u8::from(i == j)) - axis[i] * axis[j];
                let sign = if p / dofs.len() == q / dofs.len() {
                    1.0
                } else {
                    -1.0
                };
                unit.push(sign * across / length);
            }
        }
        let far = own.iter().map(|d| axis[d.index()]);
        Ok(Some(Self {
            dofs,
            unit: DMat::new(places.len(), places.len(), unit)?,
            places,
            location,
            pull: vec![0.0; own.len()].into_iter().chain(far).collect(),
        }))
    }
}

/// A load, already multiplied by its factor, as the state of a part takes it.
#[derive(Clone, Debug, Default)]
pub(super) struct Applied {
    /// Forces.
    pub loads: Vec<MemberLoad>,
    /// Uniform strain.
    pub axial: Real,
    pub strain: Strain,
}

impl Part<'_> {
    pub(super) fn fixed(&self, map: &DofMap) -> EResult<Fixed> {
        let located = || -> EResult<Fixed> {
            let coords = self
                .nodes
                .iter()
                .map(|n| map.coordinates(*n))
                .collect::<EResult<Vec<_>>>()?;
            let dofs = self.body.dofs();
            let mut location = Vec::with_capacity(dofs.len() * coords.len());
            for &node in self.nodes {
                for &dof in dofs {
                    location.push(map.global_index(node, dof)?);
                }
            }
            let still = vec![0.0; location.len()];
            let ctx = self.ctx(&coords);
            let (stiffness, ends) = match self.body {
                Body::Member(e) => {
                    if e.state_len() > 0 {
                        return Err(engine_core::EngineError::new(
                            "ENG-E-0013",
                            format!("{}: stages need elements without history.", e.kind()),
                        ));
                    }
                    (e.respond(&ctx, &still, &[])?.tangent, e.span(&ctx)?)
                }
                Body::Surface(e) => (e.respond(&ctx, &still, &[])?.tangent, coords.clone()),
            };
            // Arms between the nodes and the ends of a member do not expand.
            let origin = ends.first().copied().unwrap_or_default();
            let mut places = ends;
            if let Body::Member(e) = self.body {
                // The joints inside a member follow its ends.
                if places.len() == 2 {
                    let [a, b] = [places[0], places[1]];
                    places.extend(
                        e.joints()
                            .iter()
                            .map(|s| [0, 1, 2].map(|i| a[i] + s * (b[i] - a[i]))),
                    );
                }
            }
            let mut expansion = Vec::with_capacity(location.len());
            for k in 0..self.nodes.len() {
                let place = places.get(k).copied().unwrap_or(origin);
                for dof in dofs {
                    let i = dof.index();
                    expansion.push(if i < 3 { place[i] - origin[i] } else { 0.0 });
                }
            }
            Ok(Fixed {
                line: Line::of(self, &coords, map)?,
                coords,
                location,
                stiffness,
                expansion,
            })
        };
        located().map_err(|e| self.named(e))
    }

    pub(super) fn named(&self, mut e: engine_core::EngineError) -> engine_core::EngineError {
        let known = |v: &EntityRef| matches!(v, EntityRef::Member(id) if *id == self.id);
        if !e.entities.iter().any(known) {
            e.entities.push(EntityRef::Member(self.id));
        }
        e
    }

    pub(super) fn ctx<'b>(&'b self, coords: &'b [[Real; 3]]) -> ElementCtx<'b> {
        ElementCtx {
            dim: self.dim,
            coords,
            params: self.params,
        }
    }

    /// Whether the element also rests on the ground, which does not creep with it.
    pub(super) fn founded(&self) -> bool {
        matches!(self.body, Body::Member(e) if e.kind().ends_with(".winkler"))
    }

    pub(super) fn apply(
        &self,
        loads: &[MemberLoad],
        factor: Real,
        to: &mut Applied,
    ) -> EResult<()> {
        for load in loads {
            match (load.scaled(factor)?, self.body) {
                (MemberLoad::InitialStrain { axial, curvature }, Body::Member(_)) => {
                    to.axial += axial;
                    to.strain[1] += curvature[0];
                    to.strain[2] += curvature[1];
                }
                (
                    MemberLoad::SurfaceStrain {
                        membrane,
                        curvature,
                    },
                    Body::Surface(_),
                ) => {
                    for i in 0..3 {
                        to.strain[i] += membrane[i];
                        to.strain[3 + i] += curvature[i];
                    }
                }
                (load, _) => to.loads.push(load),
            }
        }
        if to.axial != 0.0 && self.founded() {
            return Err(invalid(
                "a member on its own foundation does not take a uniform strain by stages: put the ground in springs.",
            ));
        }
        Ok(())
    }

    /// The load of a [`Strain`]; none if it is zero.
    pub(super) fn strain_load(&self, strain: &Strain) -> Option<MemberLoad> {
        if strain.iter().all(|v| *v == 0.0) {
            return None;
        }
        Some(match self.body {
            Body::Member(_) => MemberLoad::InitialStrain {
                axial: 0.0,
                curvature: [strain[1], strain[2]],
            },
            Body::Surface(_) => MemberLoad::SurfaceStrain {
                membrane: [strain[0], strain[1], strain[2]],
                curvature: [strain[3], strain[4], strain[5]],
            },
        })
    }
}

/// `matrix · u` for a square matrix.
pub(super) fn product(matrix: &DMat, u: &[Real]) -> Vec<Real> {
    matrix
        .values()
        .chunks_exact(u.len())
        .map(|row| row.iter().zip(u).map(|(k, u)| k * u).sum())
        .collect()
}
