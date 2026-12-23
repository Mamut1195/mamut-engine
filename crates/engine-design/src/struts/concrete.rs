//! Concrete of the struts and nodes: how much each one resists from its size, and whether they
//! fit in the part.
use super::{Shared, Truss};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Rectangle of concrete around a node, where its bars meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// Sides along x and y, m. The side along x is the height that a tie along y grips, and the
    /// side along y, the length on which a bar along x bears.
    pub size: [Real; 2],
    /// Stress that its faces resist, Pa, which depends on how many ties it anchors.
    pub stress: Real,
}

/// Concrete part that contains a truss.
#[derive(Clone, Debug, PartialEq)]
pub struct Concrete {
    /// Thickness, m.
    pub thickness: Real,
    /// Stress that a strut resists, Pa.
    pub strut_stress: Real,
    /// Lower and upper y of the part, m.
    pub faces: [Real; 2],
    /// One for each node of the truss.
    pub zones: Vec<Zone>,
}

/// Rectangle with any direction: center, unit vector, and half sides along and across it.
struct Band {
    center: [Real; 2],
    along: [Real; 2],
    half: [Real; 2],
}

impl Band {
    /// Whether two of them share an area, by the axes that could separate them.
    fn overlaps(&self, other: &Self) -> bool {
        let apart = [0, 1].map(|i| other.center[i] - self.center[i]);
        let axes = [self, other].into_iter().flat_map(|band| {
            let [x, y] = band.along;
            [[x, y], [-y, x]]
        });
        let dot = |a: [Real; 2], b: [Real; 2]| a[0] * b[0] + a[1] * b[1];
        let mut axes = axes;
        axes.all(|axis| {
            let reach = |band: &Self| {
                let [x, y] = band.along;
                band.half[0] * dot(axis, [x, y]).abs() + band.half[1] * dot(axis, [-y, x]).abs()
            };
            let both = reach(self) + reach(other);
            dot(apart, axis).abs() < both * (1.0 - 1e-9)
        })
    }
}

impl Concrete {
    fn check(&self, points: &[[Real; 2]]) -> EResult<()> {
        positive(self.thickness, "thickness (m)")?;
        positive(self.strut_stress, "strut stress (Pa)")?;
        let [low, high] = self.faces;
        positive(
            finite(high, "face (m)")? - finite(low, "face (m)")?,
            "depth between faces (m)",
        )?;
        if self.zones.len() != points.len() {
            return Err(invalid("The concrete needs one zone for each node."));
        }
        let near = 1e-9 * (high - low);
        for (i, (zone, [x, y])) in self.zones.iter().zip(points).enumerate() {
            for side in zone.size {
                positive(side, "side of a node (m)")?;
            }
            positive(zone.stress, "node stress (Pa)")?;
            let half = zone.size[1] / 2.0;
            if y - half < low - near || y + half > high + near {
                return Err(invalid(format!(
                    "The node at ({x}, {y}) m does not fit between the faces of the part."
                )));
            }
            for (other, [u, v]) in self.zones[..i].iter().zip(points) {
                let far = |a: Real, b: Real, axis: usize| {
                    (a - b).abs() >= (zone.size[axis] + other.size[axis]) / 2.0 - near
                };
                if !(far(*x, *u, 0) || far(*y, *v, 1)) {
                    return Err(invalid(format!(
                        "The nodes at ({u}, {v}) and ({x}, {y}) m overlap."
                    )));
                }
            }
        }
        Ok(())
    }

    /// Width of a strut between two nodes, m: the least that they show in its direction.
    fn width(&self, points: &[[Real; 2]], nodes: [usize; 2]) -> EResult<Real> {
        let [Some(a), Some(b)] = nodes.map(|n| points.get(n)) else {
            return Err(invalid("A bar names a node that is not in the truss."));
        };
        let [x, y] = [b[0] - a[0], b[1] - a[1]];
        let length = positive(math::hypot(x, y), "bar length (m)")?;
        let shown = nodes.map(|n| {
            let [along, across] = self.zones[n].size;
            (x.abs() * across + y.abs() * along) / length
        });
        Ok(shown[0].min(shown[1]))
    }

    /// Strength in compression, N, of a strut between two of the nodes at `points`: its width
    /// between both nodes, the thickness, and the stress of the strut. The faces of the nodes
    /// are apart, in [`Truss::within`].
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or nodes that do not fit.
    pub fn strut(&self, points: &[[Real; 2]], nodes: [usize; 2]) -> EResult<Real> {
        self.check(points)?;
        Ok(self.width(points, nodes)? * self.thickness * self.strut_stress)
    }
}

impl Truss {
    /// The truss with the limits that its concrete adds to those of each bar:
    ///
    /// - the bars that push on one face of a node do not exceed its area times its stress;
    /// - two struts that cross without a common node share the concrete, so their parts of the
    ///   strength add up to 1 at most.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or nodes that overlap or leave the
    /// part.
    pub fn within(mut self, concrete: &Concrete) -> EResult<Self> {
        concrete.check(&self.points)?;
        self.shared.clear();
        for (node, zone) in concrete.zones.iter().enumerate() {
            for axis in [0, 1] {
                let most = zone.size[1 - axis] * concrete.thickness * zone.stress;
                for sense in [1.0, -1.0] {
                    let pushes = |bar| (bar, sense * self.pull(bar, node, axis));
                    let parts: Vec<_> = (0..self.bars.len())
                        .map(pushes)
                        .filter(|&(bar, share)| share > 1e-9 && self.bars[bar].compression > 0.0)
                        .collect();
                    if !parts.is_empty() {
                        self.shared.push(Shared {
                            parts,
                            most,
                            node: Some(node),
                        });
                    }
                }
            }
        }
        let mut bands = Vec::new();
        for (i, bar) in self.bars.iter().enumerate() {
            if bar.compression > 0.0 {
                let [a, b] = bar.nodes.map(|n| self.points[n]);
                let width = concrete.width(&self.points, bar.nodes)?;
                let band = Band {
                    center: [0, 1].map(|k| (a[k] + b[k]) / 2.0),
                    along: self.along[i],
                    half: [math::hypot(b[0] - a[0], b[1] - a[1]) / 2.0, width / 2.0],
                };
                bands.push((i, band));
            }
        }
        for (place, (i, band)) in bands.iter().enumerate() {
            for (j, other) in &bands[..place] {
                let [a, b] = [*i, *j].map(|k| self.bars[k]);
                let meet = a.nodes.iter().any(|n| b.nodes.contains(n));
                if !meet && band.overlaps(other) {
                    let least = a.compression.min(b.compression);
                    let share = |bar: usize| (bar, least / self.bars[bar].compression);
                    self.shared.push(Shared {
                        parts: vec![share(*j), share(*i)],
                        most: least,
                        node: None,
                    });
                }
            }
        }
        Ok(self)
    }
}
