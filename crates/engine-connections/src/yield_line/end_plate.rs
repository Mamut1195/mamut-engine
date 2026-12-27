//! End plate of a beam, with two columns of bolts, one at each side of the web.
use super::column_flange::Above;
use super::{least, ColumnFlange, Mechanism, Node, Pattern};
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Stiffener of an [`EndPlate`]: a plate in line with the web, between the tension flange and the end
/// plate, up to its free edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Rib {
    /// Height of that edge, m.
    pub end: Real,
    /// Heights of more rows outside the flange, above [`EndPlate::outer`], from the top one down, m.
    pub beyond: Vec<Real>,
}

/// End plate on the tension side of a beam.
///
/// Heights go from the center of the compression flange, about which the beam turns. The beam
/// pulls the plate along its web and its tension flange, and the bolts hold it. The plate goes
/// far enough below the inner rows for the pattern and, without a stiffener, above the outer one.
#[derive(Clone, Debug, PartialEq)]
pub struct EndPlate {
    /// Width of the plate, m. Codes limit it to that of the flange plus an allowance.
    pub width: Real,
    /// Distance between the two columns of bolts, m.
    pub gage: Real,
    /// Heights of the inner and outer faces of the tension flange, m.
    pub flange: [Real; 2],
    /// Height of the row of bolts outside the flange, m.
    pub outer: Option<Real>,
    /// Stiffener outside the flange, if there is one. It holds the plate there as the web does
    /// inside, and is stronger than the plate.
    pub rib: Option<Rib>,
    /// Heights of the rows inside, from the flange down, m; one to four.
    pub inner: Vec<Real>,
}

impl EndPlate {
    /// Best pattern for a unit rotation of the beam. Its work, m, times the plastic moment per
    /// width is the moment, N·m. The mechanism is one half of the plate, with half the work,
    /// and moves relative to the beam.
    ///
    /// The search moves the hinges above and below the inner rows, and the ends of the hinges
    /// at the web between rows.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not positive or rows out of order.
    pub fn moment(&self) -> EResult<Pattern> {
        self.check()?;
        let first = self.inner[0];
        let last = self.inner[self.inner.len() - 1];
        let small = 1e-3 * self.gage;
        let mut bounds = vec![[small, self.flange[0] - first], [small, last]];
        if let Some(outer) = self.outer {
            bounds.push([small, outer - self.flange[1]]);
        }
        // The outer row does not depend on the others: with them, it would add a dimension.
        let gap = if self.outer.is_some() {
            bounds.pop()
        } else {
            None
        };
        bounds.extend(self.inner.windows(2).map(|w| [w[1], w[0]]));
        let (at, inner) = least(&bounds, |p| self.inside(p).work())?;
        let mut mechanism = self.inside(&at);
        let mut half = inner;
        if let (Some(height), Some(gap)) = (self.outer, gap) {
            if let Some(rib) = &self.rib {
                let above = self.ribbed(rib, height)?;
                half += above.work / 2.0;
                append(&mut mechanism, above.mechanism);
            } else {
                let (at, work) = least(&[gap], |p| self.outside(height, p[0]).work())?;
                half += work;
                append(&mut mechanism, self.outside(height, at[0]));
            }
        }
        Ok(Pattern {
            work: 2.0 * half,
            mechanism,
        })
    }

    /// Checks the sizes without searching.
    ///
    /// # Errors
    /// As [`Self::moment`].
    pub fn check(&self) -> EResult<()> {
        positive(self.width, "width of the end plate (m)")?;
        if positive(self.gage, "distance between columns of bolts (m)")? >= self.width {
            return Err(invalid("The columns of bolts must fit in the end plate."));
        }
        if self.inner.is_empty() || self.inner.len() > 4 {
            return Err(invalid(
                "An end plate pattern takes from one to four rows inside the flange.",
            ));
        }
        let mut above = finite(self.flange[0], "inner face of the flange (m)")?;
        for row in &self.inner {
            if positive(*row, "height of a row (m)")? >= above {
                return Err(invalid(
                    "Rows inside go from the flange down, all below its inner face.",
                ));
            }
            above = *row;
        }
        if finite(self.flange[1], "outer face of the flange (m)")? <= self.flange[0] {
            return Err(invalid(
                "The outer face of the flange is above the inner one.",
            ));
        }
        if let Some(rib) = &self.rib {
            let Some(outer) = self.outer else {
                return Err(invalid(
                    "A stiffener goes with a row of bolts outside the flange; give that row.",
                ));
            };
            if rib.beyond.len() > 3 {
                return Err(invalid(
                    "An end plate takes up to four rows outside the flange.",
                ));
            }
            let mut above = finite(rib.end, "edge of the end plate (m)")?;
            for row in rib.beyond.iter().chain([&outer]) {
                if finite(*row, "height of a row (m)")? >= above {
                    return Err(invalid(
                        "Rows outside go from the edge of the end plate down to the outer one.",
                    ));
                }
                above = *row;
            }
        }
        match self.outer {
            Some(row) if finite(row, "height of the outer row (m)")? <= self.flange[1] => Err(
                invalid("The outer row must be above the outer face of the flange."),
            ),
            _ => Ok(()),
        }
    }

    /// Half of the pattern inside the flange. Movements are relative to the beam: zero where
    /// the plate follows it, and minus the height where the bolts hold the plate.
    fn inside(&self, p: &[Real]) -> Mechanism {
        rows([self.gage, self.width], &self.inner, p)
    }

    /// Pattern outside the flange beside a stiffener. The plate folds about it and about the flange,
    /// as the flange of a column does about its web and a continuity plate, near the end of the
    /// column.
    fn ribbed(&self, rib: &Rib, outer: Real) -> EResult<Pattern> {
        let mut rows = rib.beyond.clone();
        rows.push(outer);
        let end = rib.end - rows[0];
        let plate = ColumnFlange {
            width: self.width,
            gage: self.gage,
            rows,
            stiffener: None,
            end: Some(rib.end),
        };
        plate.group(&plate.rows, Above::End(end), outer - self.flange[1])
    }

    /// Half of the pattern outside the flange: hinges at the row and at a distance `gap` below.
    fn outside(&self, height: Real, gap: Real) -> Mechanism {
        let edge = self.width / 2.0;
        let node = |x: Real, y: Real, lift: Real| Node { at: [x, y], lift };
        let (low, top) = (height - gap, height + self.gage);
        Mechanism {
            nodes: vec![
                node(0.0, low, 0.0),
                node(edge, low, 0.0),
                node(edge, height, -height),
                node(0.0, height, -height),
                node(edge, top, -top),
                node(0.0, top, -top),
            ],
            pieces: vec![vec![0, 1, 2, 3], vec![3, 2, 4, 5]],
            fixed: vec![[0, 1]],
        }
    }
}

pub(super) fn append(to: &mut Mechanism, other: Mechanism) {
    let start = to.nodes.len();
    to.nodes.extend(other.nodes);
    let pieces = other.pieces.into_iter();
    to.pieces
        .extend(pieces.map(|p| p.into_iter().map(|i| i + start).collect()));
    let fixed = other.fixed.into_iter();
    to.fixed.extend(fixed.map(|f| f.map(|i| i + start)));
}

/// Half of the pattern around some rows of bolts, from the top one down, beside a web that holds
/// the plate. The plate follows its web, and the bolts take it away in proportion to their
/// height. `p` has the distances of the hinges above and below, and the points at the web between
/// rows.
pub(super) fn rows([gage, width]: [Real; 2], inner: &[Real], p: &[Real]) -> Mechanism {
    let (first, last) = (inner[0], inner[inner.len() - 1]);
    let (bolt, edge) = (gage / 2.0, width / 2.0);
    let with_beam = |x: Real, y: Real| Node {
        at: [x, y],
        lift: 0.0,
    };
    let held = |x: Real, y: Real| Node {
        at: [x, y],
        lift: -y,
    };
    let rows = inner.len();
    // Points at the web, from the top hinge to the lowest one, and then the bolts.
    let mut nodes = vec![with_beam(0.0, first + p[0])];
    nodes.extend(p[2..].iter().map(|y| with_beam(0.0, *y)));
    nodes.push(with_beam(0.0, last - p[1]));
    nodes.extend(inner.iter().map(|y| held(bolt, *y)));
    let (web, row) = (|i: usize| i, |i: usize| rows + 1 + i);
    let mut pieces = Vec::new();
    let mut fixed = Vec::new();
    for i in 0..rows {
        pieces.push(vec![web(i), row(i), web(i + 1)]);
        fixed.push([web(i), web(i + 1)]);
        if i + 1 < rows {
            pieces.push(vec![web(i + 1), row(i), row(i + 1)]);
        }
    }
    // The same heights at the edge of the plate.
    let side = nodes.len();
    nodes.extend([
        with_beam(edge, first + p[0]),
        held(edge, first),
        held(edge, last),
        with_beam(edge, last - p[1]),
    ]);
    pieces.push(vec![web(0), side, side + 1, row(0)]);
    fixed.push([web(0), side]);
    if rows > 1 {
        let mut plate = vec![side + 1, side + 2];
        plate.extend((0..rows).rev().map(row));
        pieces.push(plate);
        pieces.push(vec![row(rows - 1), side + 2, side + 3, web(rows)]);
    } else {
        pieces.push(vec![row(0), side + 1, side + 3, web(1)]);
    }
    fixed.push([web(rows), side + 3]);
    Mechanism {
        nodes,
        pieces,
        fixed,
    }
}
