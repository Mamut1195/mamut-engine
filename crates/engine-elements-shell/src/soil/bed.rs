//! The ground under one element.
use super::contact::{self, Point};
use super::{add_square, mirrored, no_loads, no_stations, not_negative, DOFS};
use crate::geometry::{cross, Geometry};
use crate::triangle::Plane;
use crate::{finite, invalid, size};
use engine_contracts::{Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;

/// Face of the shell that rests on the ground. The +z normal follows the order of the nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// The −z face: a slab whose +z looks up.
    Negative,
    /// The +z face.
    Positive,
}

/// Whether the ground can pull.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    /// It pushes and pulls: the response is linear.
    Bonded,
    /// It only pushes. The slab may lift off it, and the response is not linear.
    NoTension,
}

/// How the pressure follows the settlement inside an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spread {
    /// Each point presses with its own settlement.
    Pointwise,
    /// The element presses evenly, with its mean settlement. It is the pressure that a
    /// calculation of settlements with one uniform pressure per element takes.
    Mean,
}

/// Elastic ground under an element.
#[derive(Clone, Debug, PartialEq)]
pub struct Soil {
    /// Modulus of subgrade reaction at each node, N/m³, interpolated with the shapes of the
    /// element. Three or four values.
    pub normal: Vec<Real>,
    /// The same along the plane of the slab, equal in every direction. Empty without friction.
    /// It acts on the whole element even where the slab lifts off.
    pub tangential: Vec<Real>,
    /// Shear stiffness of the ground, the second parameter of Pasternak and Vlasov, N/m.
    pub shear: Real,
    /// Face that rests on the ground.
    pub face: Face,
    /// Distance from the plane of the nodes to that face, m. Friction acts there.
    pub depth: Real,
    /// Whether the ground can pull.
    pub contact: Contact,
    /// How the pressure follows the settlement.
    pub spread: Spread,
}

impl Soil {
    /// Springs along the normal alone, under the −z face, that push and pull.
    pub fn winkler(normal: Vec<Real>) -> Self {
        Self {
            normal,
            tangential: vec![],
            shear: 0.0,
            face: Face::Negative,
            depth: 0.0,
            contact: Contact::Bonded,
            spread: Spread::Pointwise,
        }
    }
}

/// Reaction of the ground under an element.
#[derive(Clone, Debug, PartialEq)]
pub struct SoilReaction {
    /// Pressure of the springs at each node, `k` times the settlement, Pa. With
    /// [`Spread::Mean`] all of them are equal. With shear stiffness the ground presses with
    /// `k w − G ∇²w`: add `nodal_forces` over the elements around a node and divide by the sum
    /// of `nodal_areas`.
    pub pressures: Vec<Real>,
    /// Force of the ground on the slab, global axes, N.
    pub force: [Real; 3],
    /// Its moment about the global origin, N·m.
    pub moment: [Real; 3],
    /// Push of the ground on each node along the normal, N.
    pub nodal_forces: Vec<Real>,
    /// Area that goes with each node, m².
    pub nodal_areas: Vec<Real>,
    /// Area that presses the ground, m².
    pub contact_area: Real,
}

/// Pressure at a node of an element times the area that goes with the node, as factors of the
/// displacements of the element. The sum over the elements around a node, divided by the sum
/// of their areas, is the pressure there.
#[derive(Clone, Debug, PartialEq)]
pub struct PressureRow {
    /// Of the springs alone, `k w`.
    pub springs: Vec<Real>,
    /// Of the whole ground, `k w − G ∇²w`. At the border of the slab it also has the force
    /// along the line that the shear stiffness puts there, which is not a pressure.
    pub ground: Vec<Real>,
    /// Area that goes with the node, m².
    pub area: Real,
}

/// Elastic ground under a [`Shell`](crate::Shell) or a [`Triangle`](crate::Triangle), with
/// the same nodes in the same order.
///
/// The matrix is consistent with the shapes of the element. Without tension, `respond` cuts
/// out the part of the element that presses the ground, whatever the mesh, and gives the
/// exact residual and tangent.
///
/// ```
/// use engine_contracts::{Element, ElementCtx, ElementParams};
/// use engine_core::Dim;
/// use engine_elements_shell::soil::{Soil, SoilBed};
/// let bed = SoilBed::new(Soil::winkler(vec![20e6; 4]))?;
/// let ctx = ElementCtx {
///     dim: Dim::D3,
///     coords: &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
///     params: &ElementParams::default(),
/// };
/// // The slab goes down 5 mm.
/// let mut u = [0.0; 24];
/// for node in 0..4 {
///     u[6 * node + 2] = -0.005;
/// }
/// let reaction = bed.reaction(&ctx, &u)?;
/// assert!((reaction.pressures[0] - 100e3).abs() < 1e-6);
/// assert!((reaction.force[2] - 200e3).abs() < 1e-6);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct SoilBed {
    soil: Soil,
}

/// Geometry of the element that the bed supports.
enum Shape {
    Quad(Box<Geometry>),
    Triangle(Plane),
}

impl Shape {
    /// Displacements of the plane in local axes.
    fn local(&self, u: &[Real]) -> Vec<Real> {
        match self {
            Self::Quad(g) => g.local_vector(u).to_vec(),
            Self::Triangle(p) => p.local_vector(u).to_vec(),
        }
    }

    /// Row over the global displacements for a row over the local ones.
    fn global(&self, row: &[Real; 24]) -> Vec<Real> {
        match self {
            Self::Quad(g) => g.global_vector(row).to_vec(),
            Self::Triangle(p) => p.global_vector(&std::array::from_fn(|i| row[i])).to_vec(),
        }
    }

    fn whole(&self) -> Vec<Point> {
        match self {
            Self::Quad(g) => contact::quad(g),
            Self::Triangle(p) => contact::pressed_triangle(p, [1.0; 3]),
        }
    }

    fn pressed(&self, settlements: &[Real]) -> Vec<Point> {
        if settlements.iter().all(|w| *w >= 0.0) {
            return self.whole();
        }
        if settlements.iter().all(|w| *w <= 0.0) {
            return vec![];
        }
        match self {
            Self::Quad(g) => contact::pressed_quad(g, std::array::from_fn(|i| settlements[i])),
            Self::Triangle(p) => {
                contact::pressed_triangle(p, std::array::from_fn(|i| settlements[i]))
            }
        }
    }
}

impl SoilBed {
    /// Checks the ground.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for other than three or four
    /// moduli, negative ones, a negative depth or shear stiffness, or ground with shear
    /// stiffness that cannot pull: where the slab lifts, its surface moves apart from the
    /// slab, and these elements have no displacement for it.
    pub fn new(soil: Soil) -> EResult<Self> {
        let nodes = soil.normal.len();
        if !(3..=4).contains(&nodes) || ![0, nodes].contains(&soil.tangential.len()) {
            return Err(invalid(
                "Soil: give one modulus per node, three or four, and as many along the plane or \
                 none.",
            ));
        }
        not_negative(&soil.normal, "the modulus of subgrade reaction")?;
        not_negative(&soil.tangential, "the modulus along the plane")?;
        not_negative(&[soil.shear], "the shear stiffness")?;
        not_negative(&[soil.depth], "the distance to the face")?;
        if soil.contact == Contact::NoTension && soil.shear > 0.0 {
            return Err(invalid(
                "Soil: ground with shear stiffness cannot be without tension here; use springs \
                 alone or a layered ground.",
            ));
        }
        Ok(Self { soil })
    }

    /// The ground it was made of.
    pub fn soil(&self) -> &Soil {
        &self.soil
    }

    fn shape(&self, ctx: &ElementCtx<'_>) -> EResult<Shape> {
        if ctx.coords.len() != self.soil.normal.len() {
            return Err(invalid(&format!(
                "Soil: moduli for {} nodes under an element of {}.",
                self.soil.normal.len(),
                ctx.coords.len()
            )));
        }
        Ok(if ctx.coords.len() == 4 {
            Shape::Quad(Box::new(Geometry::new(ctx, None)?))
        } else {
            Shape::Triangle(Plane::new(ctx, None)?)
        })
    }

    /// +1 when the ground is pressed by a displacement along +z.
    fn sign(&self) -> Real {
        match self.soil.face {
            Face::Negative => -1.0,
            Face::Positive => 1.0,
        }
    }

    /// Settlement of each node into the ground.
    fn settlements(&self, shape: &Shape, u: &[Real]) -> Vec<Real> {
        let local = shape.local(u);
        let w = local.iter().skip(2).step_by(6);
        w.map(|w| self.sign() * w).collect()
    }

    /// Where the springs along the normal act.
    fn pressed(&self, shape: &Shape, settlements: &[Real]) -> Vec<Point> {
        match (self.soil.contact, self.soil.spread) {
            (Contact::Bonded, _) => shape.whole(),
            (Contact::NoTension, Spread::Pointwise) => shape.pressed(settlements),
            (Contact::NoTension, Spread::Mean) => {
                let points = shape.whole();
                let mean: Real = points.iter().map(|p| p.area * of(p, settlements)).sum();
                if mean > 0.0 {
                    points
                } else {
                    vec![]
                }
            }
        }
    }

    /// `∫dA`, `∫k dA`, and `∫Nᵢ dA`.
    fn totals(&self, points: &[Point]) -> (Real, Real, [Real; 4]) {
        let mut out = (0.0, 0.0, [0.0; 4]);
        for p in points {
            out.0 += p.area;
            out.1 += p.area * of(p, &self.soil.normal);
            for (sum, n) in out.2.iter_mut().zip(p.n) {
                *sum += p.area * n;
            }
        }
        out
    }

    fn matrix(&self, shape: &Shape, u: &[Real]) -> EResult<DMat> {
        let soil = &self.soil;
        let size = 6 * soil.normal.len();
        let mut k = vec![0.0; size * size];
        let mut add = |values: &[Real; 4], dof: usize, arm: Option<(usize, Real)>, factor: Real| {
            let mut row = [0.0; 24];
            for (node, value) in row.chunks_exact_mut(6).zip(values) {
                node[dof] = *value;
                if let Some((spin, arm)) = arm {
                    node[spin] = arm * value;
                }
            }
            add_square(&mut k, &shape.global(&row), factor);
        };
        let pressed = self.pressed(shape, &self.settlements(shape, u));
        match soil.spread {
            Spread::Pointwise => {
                for p in &pressed {
                    add(&p.n, 2, None, p.area * of(p, &soil.normal));
                }
            }
            Spread::Mean if !pressed.is_empty() => {
                let (area, stiffness, shares) = self.totals(&pressed);
                add(&shares.map(|n| n / area), 2, None, stiffness);
            }
            Spread::Mean => {}
        }
        if soil.shear > 0.0 || !soil.tangential.is_empty() {
            let height = self.sign() * soil.depth;
            for p in shape.whole() {
                if soil.shear > 0.0 {
                    for slope in &p.dx {
                        add(slope, 2, None, p.area * soil.shear);
                    }
                }
                if !soil.tangential.is_empty() {
                    let factor = p.area * of(&p, &soil.tangential);
                    add(&p.n, 0, Some((4, height)), factor);
                    add(&p.n, 1, Some((3, -height)), factor);
                }
            }
        }
        mirrored(k, size)
    }

    /// Pressures, resultant, and contact of the ground for some displacements.
    ///
    /// # Errors
    /// As `Element::respond`.
    pub fn reaction(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<SoilReaction> {
        let nodes = self.soil.normal.len();
        let response = self.respond(ctx, u_e, &[])?;
        let shape = self.shape(ctx)?;
        let settlements = self.settlements(&shape, u_e);
        let pressed = self.pressed(&shape, &settlements);
        let contact_area = pressed.iter().map(|p| p.area).sum();
        let pressures = match self.soil.spread {
            Spread::Pointwise => {
                let pressure = |(k, w): (&Real, &Real)| match self.soil.contact {
                    Contact::Bonded => k * w,
                    Contact::NoTension => k * w.max(0.0),
                };
                let pairs = self.soil.normal.iter().zip(&settlements);
                pairs.map(pressure).collect()
            }
            Spread::Mean if !pressed.is_empty() => {
                let (area, stiffness, shares) = self.totals(&pressed);
                let volume: Real = shares.iter().zip(&settlements).map(|(n, w)| n * w).sum();
                vec![stiffness * volume / area / area; nodes]
            }
            Spread::Mean => vec![0.0; nodes],
        };
        let (_, _, shares) = self.totals(&shape.whole());
        let normal = match &shape {
            Shape::Quad(g) => g.axes[2],
            Shape::Triangle(p) => p.axes[2],
        };
        let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
        let mut nodal_forces = Vec::with_capacity(nodes);
        for (f, x) in response.internal_force.chunks_exact(6).zip(ctx.coords) {
            // The ground pushes the slab against what the slab does to it.
            let push = [-f[0], -f[1], -f[2]];
            let turn = cross(*x, push);
            for axis in 0..3 {
                force[axis] += push[axis];
                moment[axis] += turn[axis] - f[3 + axis];
            }
            nodal_forces.push(-self.sign() * crate::geometry::dot(push, normal));
        }
        finite(&force)?;
        finite(&moment)?;
        Ok(SoilReaction {
            pressures,
            force,
            moment,
            nodal_forces,
            nodal_areas: shares[..nodes].to_vec(),
            contact_area,
        })
    }

    /// Pressure at each node of the element, positive in compression, for ground that pushes
    /// and pulls at each point.
    ///
    /// # Errors
    /// `ENG-E-0013` for ground without tension or that presses evenly; otherwise as
    /// `Element::respond`.
    pub fn pressure_rows(&self, ctx: &ElementCtx<'_>) -> EResult<Vec<PressureRow>> {
        if (self.soil.contact, self.soil.spread) != (Contact::Bonded, Spread::Pointwise) {
            return Err(engine_core::EngineError::new(
                "ENG-E-0013",
                "Soil: only ground that pushes and pulls at each point has constant factors.",
            ));
        }
        let size = 6 * self.soil.normal.len();
        let shape = self.shape(ctx)?;
        let stiffness = self.matrix(&shape, &vec![0.0; size])?;
        let (_, _, areas) = self.totals(&shape.whole());
        let normal = match &shape {
            Shape::Quad(g) => g.axes[2],
            Shape::Triangle(p) => p.axes[2],
        };
        let nodes = self.soil.normal.iter().zip(areas).enumerate();
        let rows = nodes.map(|(node, (modulus, area))| {
            let mut row = [0.0; 24];
            row[6 * node + 2] = self.sign() * modulus * area;
            let force = |j: usize| -> Real {
                let along =
                    (0..3).map(|i| normal[i] * stiffness.values()[size * (6 * node + i) + j]);
                self.sign() * along.sum::<Real>()
            };
            PressureRow {
                springs: shape.global(&row),
                ground: (0..size).map(force).collect(),
                area,
            }
        });
        Ok(rows.collect())
    }

    /// `[∫w² dA, ∫|∇w|² dA]` of the settlement under the element, m⁴ and m²; with those of
    /// [`SoilEdge`](super::SoilEdge) and [`SoilCorner`](super::SoilCorner) they give the decay
    /// of Vlasov's ground.
    ///
    /// # Errors
    /// As `Element::respond`.
    pub fn field(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<[Real; 2]> {
        size(u_e, 6 * self.soil.normal.len())?;
        let shape = self.shape(ctx)?;
        let settlements = self.settlements(&shape, u_e);
        let mut out = [0.0; 2];
        for p in shape.whole() {
            let w = of(&p, &settlements);
            out[0] += p.area * w * w;
            for slope in &p.dx {
                let slope = crate::matrices::dot(slope, &settlements);
                out[1] += p.area * slope * slope;
            }
        }
        finite(&out)?;
        Ok(out)
    }
}

/// Value at a point of a field given at the nodes.
fn of(p: &Point, nodal: &[Real]) -> Real {
    p.n.iter().zip(nodal).map(|(n, v)| n * v).sum()
}

impl Element for SoilBed {
    fn kind(&self) -> &'static str {
        "soil.bed"
    }
    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }
    fn n_nodes(&self) -> usize {
        self.soil.normal.len()
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        &DOFS
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        size(committed, 0)?;
        size(u_e, 6 * self.soil.normal.len())?;
        let tangent = self.matrix(&self.shape(ctx)?, u_e)?;
        // The pressure is zero where the contact ends, so the force is the tangent times the
        // displacements and the tangent has no term for the motion of that line.
        let rows = tangent.values().chunks_exact(u_e.len());
        let internal_force: Vec<Real> = rows.map(|row| crate::matrices::dot(row, u_e)).collect();
        finite(&internal_force)?;
        Ok(ElementResponse {
            internal_force,
            tangent,
            trial_state: vec![],
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, _kind: MassKind) -> EResult<Option<DMat>> {
        self.shape(ctx)?;
        Ok(None)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        size(committed, 0)?;
        size(u_e, 6 * self.soil.normal.len())?;
        self.shape(ctx)?;
        Ok(None)
    }
    fn load_vector(&self, _ctx: &ElementCtx<'_>, _load: &MemberLoad) -> EResult<Vec<Real>> {
        Err(no_loads())
    }
    fn recover(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
        _loads: &[MemberLoad],
        _stations: &[Real],
    ) -> EResult<ElementOutput> {
        Err(no_stations())
    }
}
