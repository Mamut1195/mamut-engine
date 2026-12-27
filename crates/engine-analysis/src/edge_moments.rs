//! Moments of walls and slabs at the edges of their elements, corrected by equilibrium.
//!
//! The moment that bends a quadrilateral along one of its directions is even along it, so at a
//! support or at a face it repeats the one of the middle, which is too low. The shear says how
//! much it changes from there: `∂m₁₁/∂s₁ + ∂m₁₂/∂s₂ = v₁`, and the same across. Here those slopes
//! replace those of the element. The correction is linear in the results, so it also holds for each
//! mode of a spectrum before they are combined. See `provenance/ENG-ANL-024.md`.
use crate::cuts::dot;
use crate::results::SurfaceResult;
use engine_core::math;
use engine_core::{EResult, EngineError, EntityRef, MemberId, NodeId, Real};
use std::collections::BTreeMap;

/// Natural coordinates of the corners, in the order of the results.
const CORNERS: [[Real; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
/// For each corner, the other end of its side along the first direction, and along the second.
const ACROSS: [[usize; 4]; 2] = [[1, 0, 3, 2], [3, 2, 1, 0]];
/// Least cosine between the normals of two elements that continue one another.
const FLAT: Real = 0.9;

/// Wall or slab element, as [`EdgeMoments::new`] takes it.
#[derive(Clone, Debug)]
pub struct PanelPart {
    /// Element.
    pub id: MemberId,
    /// Three or four nodes in order around it, with their coordinates, m.
    pub nodes: Vec<(NodeId, [Real; 3])>,
    /// Local axes, unit and in global components.
    pub axes: [[Real; 3]; 3],
}

/// A quadrilateral and what its neighbours bring to its twist.
#[derive(Clone, Debug)]
struct Element {
    id: MemberId,
    /// Unit directions of the element in its local axes, and the rows that take a vector to
    /// them.
    along: [[Real; 2]; 2],
    dual: [[Real; 2]; 2],
    /// From the center to the middle of the sides, m.
    half: [Real; 2],
    /// For each corner, elements that meet there, their corner, and what each moment of theirs
    /// gives to the twist here.
    twist: [Vec<(MemberId, usize, [Real; 3])>; 4],
}

/// `[Mx, My, Mxy]` at each corner of an element.
pub(crate) type Corners = [[Real; 3]; 4];

/// Panels whose moments are corrected. Empty by default.
#[derive(Clone, Debug, Default)]
pub struct EdgeMoments {
    elements: Vec<Element>,
}

impl EdgeMoments {
    /// Joins the elements of each panel through their shared nodes. The twist at a node is the
    /// mean of those that meet there and are almost in the same plane. Triangles keep their
    /// moments, but count in that mean.
    ///
    /// # Errors
    /// ENG-E-0002 for an element in two places; ENG-E-0010 for one without area.
    pub fn new(panels: &[Vec<PanelPart>]) -> EResult<Self> {
        let mut elements = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for panel in panels {
            let mut meeting: BTreeMap<NodeId, Vec<(&PanelPart, usize)>> = BTreeMap::new();
            for part in panel {
                if !seen.insert(part.id) {
                    return Err(wrong("ENG-E-0002", "is repeated", part.id));
                }
                for (corner, (node, _)) in part.nodes.iter().enumerate() {
                    meeting.entry(*node).or_default().push((part, corner));
                }
            }
            for part in panel.iter().filter(|p| p.nodes.len() == 4) {
                elements.push(Element::new(part, &meeting)?);
            }
        }
        Ok(Self { elements })
    }

    /// Whether nothing is corrected.
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Changes the bending moments at the corners of the panels; those of the center, the twists
    /// along the sides, and the other results stay. `surfaces` go in ascending order of id.
    ///
    /// # Errors
    /// ENG-E-0012 for an element without results; ENG-E-0008 for nonfinite values.
    pub fn correct(&self, surfaces: &mut [SurfaceResult]) -> EResult<()> {
        let find = |surfaces: &[SurfaceResult], id: MemberId| {
            let found = surfaces.binary_search_by_key(&id, |s| s.id);
            found.map_err(|_| wrong("ENG-E-0012", "has no results", id))
        };
        let mut twists = Vec::with_capacity(self.elements.len());
        for element in &self.elements {
            find(surfaces, element.id)?;
            let mut twist = [0.0; 4];
            for (sum, parts) in twist.iter_mut().zip(&element.twist) {
                for (id, corner, factors) in parts {
                    let points = &surfaces[find(surfaces, *id)?].points;
                    let moments = &points[corner + 1].resultants[3..6];
                    *sum += factors
                        .iter()
                        .zip(moments)
                        .map(|(f, m)| f * m)
                        .sum::<Real>();
                }
            }
            twists.push(twist);
        }
        self.correct_with(surfaces, &twists)
    }

    /// [`Self::correct`] with the twists at the corners of each element already known. An
    /// element without results is left out.
    pub(crate) fn correct_with(
        &self,
        surfaces: &mut [SurfaceResult],
        twists: &[[Real; 4]],
    ) -> EResult<()> {
        for (element, twist) in self.elements.iter().zip(twists) {
            let Ok(own) = surfaces.binary_search_by_key(&element.id, |s| s.id) else {
                continue;
            };
            let corrections = element.corrections(&surfaces[own], *twist);
            for (point, added) in surfaces[own].points[1..].iter_mut().zip(corrections) {
                for (value, added) in point.resultants[3..6].iter_mut().zip(added) {
                    *value += added;
                    crate::finite(&[*value])?;
                }
            }
        }
        Ok(())
    }

    /// Every element that takes part, also those that only count in the mean of others.
    pub(crate) fn takes(&self) -> std::collections::BTreeSet<MemberId> {
        let parts = self.elements.iter().flat_map(|e| e.twist.iter().flatten());
        parts.map(|(id, ..)| *id).collect()
    }

    /// Twists at the corners of each element from the moments of those that exist: the mean of
    /// the ones that meet there. Zero for an element that does not.
    pub(crate) fn twists(&self, corners: &BTreeMap<MemberId, Corners>) -> Vec<[Real; 4]> {
        let of = |element: &Element| {
            if !corners.contains_key(&element.id) {
                return [0.0; 4];
            }
            element.twist.each_ref().map(|parts| {
                let (mut sum, mut there) = (0.0, 0);
                for (id, corner, factors) in parts {
                    let Some(moments) = corners.get(id) else {
                        continue;
                    };
                    let moments = &moments[*corner];
                    sum += factors
                        .iter()
                        .zip(moments)
                        .map(|(f, m)| f * m)
                        .sum::<Real>();
                    there += 1;
                }
                // The factors already count all of them.
                sum * parts.len() as Real / there as Real
            })
        };
        self.elements.iter().map(of).collect()
    }
}

impl Element {
    fn new(
        part: &PanelPart,
        meeting: &BTreeMap<NodeId, Vec<(&PanelPart, usize)>>,
    ) -> EResult<Self> {
        let [x, y, normal] = &part.axes;
        // Half of the way between the middles of opposite sides, in the plane.
        let mut way = [[0.0; 2]; 2];
        for ((_, point), natural) in part.nodes.iter().zip(CORNERS) {
            let at = [dot(point, x), dot(point, y)];
            for (way, sign) in way.iter_mut().zip(natural) {
                *way = [0, 1].map(|k| way[k] + sign * at[k] / 4.0);
            }
        }
        let half = way.map(|w| math::hypot(w[0], w[1]));
        let det = (way[0][0] * way[1][1] - way[0][1] * way[1][0]) / (half[0] * half[1]);
        if det.is_nan() || det.abs() <= 1e-6 {
            return Err(wrong("ENG-E-0010", "has no area", part.id));
        }
        let along = [0, 1].map(|i| way[i].map(|v| v / half[i]));
        let [a, b] = along;
        let dual = [[b[1] / det, -b[0] / det], [-a[1] / det, a[0] / det]];
        let global = dual.map(|d| [0, 1, 2].map(|k| d[0] * x[k] + d[1] * y[k]));
        let twist = [0, 1, 2, 3].map(|corner| {
            let others = meeting.get(&part.nodes[corner].0);
            let near = others.into_iter().flatten().filter_map(|(other, corner)| {
                let facing = dot(&other.axes[2], normal);
                let sign = if facing < 0.0 { -1.0 } else { 1.0 };
                (facing.abs() >= FLAT).then(|| {
                    let [x, y, _] = &other.axes;
                    let [p, q] = global.map(|g| [dot(&g, x), dot(&g, y)]);
                    let factors = [p[0] * q[0], p[1] * q[1], p[0] * q[1] + p[1] * q[0]];
                    (other.id, *corner, factors.map(|f| sign * f))
                })
            });
            let mut near: Vec<_> = near.collect();
            let count = near.len() as Real;
            for (_, _, factors) in &mut near {
                *factors = factors.map(|f| f / count);
            }
            near
        });
        Ok(Self {
            id: part.id,
            along,
            dual,
            half,
            twist,
        })
    }

    /// What `[Mx, My, Mxy]` gain at each corner.
    fn corrections(&self, own: &SurfaceResult, twist: [Real; 4]) -> [[Real; 3]; 4] {
        let mut added = [[0.0; 3]; 4];
        let center = &own.points[0].resultants;
        for direction in 0..2 {
            let other = 1 - direction;
            let (d, t) = (self.dual[direction], self.along[direction]);
            let bending = |corner: usize| {
                let m = &own.points[corner + 1].resultants[3..6];
                d[0] * d[0] * m[0] + d[1] * d[1] * m[1] + 2.0 * d[0] * d[1] * m[2]
            };
            let turn: Real = (0..4).map(|n| twist[n] * CORNERS[n][other] / 4.0).sum();
            let shear = d[0] * center[6] + d[1] * center[7];
            let rise = self.half[direction] * (shear - turn / self.half[other]);
            for (n, added) in added.iter_mut().enumerate() {
                let change = (bending(ACROSS[direction][n]) - bending(n)) / 2.0
                    + CORNERS[n][direction] * rise;
                for (sum, shape) in added
                    .iter_mut()
                    .zip([t[0] * t[0], t[1] * t[1], t[0] * t[1]])
                {
                    *sum += change * shape;
                }
            }
        }
        added
    }
}

fn wrong(code: &'static str, what: &str, id: MemberId) -> EngineError {
    let mut error = EngineError::new(code, format!("Edge moments: shell {} {what}.", id.0));
    error.entities.push(EntityRef::Member(id));
    error
}
