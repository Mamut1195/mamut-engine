//! A truss for a rectangular part: columns of nodes with struts both ways in every panel.
//!
//! The strength of a [`Truss`](super::Truss) uses the bars that help and leaves the others at
//! zero, so a grid with more bars than needed finds its own load paths.
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Rectangular part held at x = 0, with loads at some planes across x.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// Distances of the loaded planes from the held end, m, in increasing order.
    pub planes: Vec<Real>,
    /// Lower and upper y of the part, m.
    pub faces: [Real; 2],
    /// Sides of every node along x and y, m. The outer nodes touch the faces.
    pub node: [Real; 2],
    /// Columns of nodes; without it, those that make the struts of the lowest panel closest to
    /// 45°, and always at least two.
    pub columns: Option<usize>,
}

/// What a bar of a [`Grid`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Along x at a face.
    Edge,
    /// Along x between the faces.
    Web,
    /// Along y at a loaded plane.
    Floor,
    /// Across a panel, away from the lower face as x grows.
    Rising,
    /// Across a panel, toward the lower face as x grows.
    Falling,
}

/// Bar of a [`Layout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridBar {
    /// What it does.
    pub part: Part,
    /// Column, or that on its lower side, from 0.
    pub column: usize,
    /// Panel, from 1; a floor closes the panel with its number.
    pub panel: usize,
    /// Positions of its nodes in the list of the layout.
    pub nodes: [usize; 2],
}

impl GridBar {
    /// Name with its column and panel, such as `edge0.1`.
    #[must_use]
    pub fn name(&self) -> String {
        let part = match self.part {
            Part::Edge => "edge",
            Part::Web => "web",
            Part::Floor => "floor",
            Part::Rising => "rising",
            Part::Falling => "falling",
        };
        format!("{part}{}.{}", self.column, self.panel)
    }
}

/// Nodes and bars of a [`Grid`]. Those of the held end go first, then those of each plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Nodes at `[x, y]`, m.
    pub nodes: Vec<[Real; 2]>,
    /// Nodes in each plane.
    pub columns: usize,
    /// Bars.
    pub bars: Vec<GridBar>,
}

impl Layout {
    /// Name of a node with its column and plane, such as `node0.1`. Plane 0 is the held end.
    #[must_use]
    pub fn node_name(&self, node: usize) -> String {
        format!("node{}.{}", node % self.columns, node / self.columns)
    }
}

/// Most nodes of a grid.
pub const MAX_GRID_NODES: usize = 100;

impl Grid {
    /// Draws the truss.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or nodes that do not fit.
    pub fn layout(&self) -> EResult<Layout> {
        let mut last = 0.0;
        for plane in &self.planes {
            positive(
                finite(*plane, "plane (m)")? - last,
                "distance between planes (m)",
            )?;
            last = *plane;
        }
        let Some(first) = self.planes.first() else {
            return Err(invalid("A grid needs at least one plane."));
        };
        for side in self.node {
            positive(side, "side of a node (m)")?;
        }
        let [low, high] = [
            finite(self.faces[0], "face (m)")? + self.node[1] / 2.0,
            finite(self.faces[1], "face (m)")? - self.node[1] / 2.0,
        ];
        let span = high - low;
        if span < self.node[1] {
            return Err(invalid("Two nodes do not fit between the faces."));
        }
        let columns = match self.columns {
            Some(columns) => columns,
            None => {
                // As a count, so it is never too large to convert.
                let mut bays = 1;
                while bays < MAX_GRID_NODES && span / (bays as Real + 0.5) > *first {
                    bays += 1;
                }
                bays + 1
            }
        };
        if columns < 2 || columns.saturating_mul(self.planes.len() + 1) > MAX_GRID_NODES {
            return Err(invalid(format!(
                "A grid needs at least 2 columns and at most {MAX_GRID_NODES} nodes."
            )));
        }
        let step = span / (columns - 1) as Real;
        let mut nodes = Vec::with_capacity(columns * (self.planes.len() + 1));
        for x in [0.0].iter().chain(&self.planes) {
            nodes.extend((0..columns).map(|c| [*x, low + step * c as Real]));
        }
        let mut bars = Vec::new();
        for panel in 1..=self.planes.len() {
            let below = |c: usize| (panel - 1) * columns + c;
            let above = |c: usize| panel * columns + c;
            let mut add = |part, column, nodes| {
                bars.push(GridBar {
                    part,
                    column,
                    panel,
                    nodes,
                });
            };
            for c in 0..columns {
                let outer = c == 0 || c == columns - 1;
                let part = if outer { Part::Edge } else { Part::Web };
                add(part, c, [below(c), above(c)]);
            }
            for c in 0..columns - 1 {
                add(Part::Floor, c, [above(c), above(c + 1)]);
                add(Part::Rising, c, [below(c), above(c + 1)]);
                add(Part::Falling, c, [below(c + 1), above(c)]);
            }
        }
        Ok(Layout {
            nodes,
            columns,
            bars,
        })
    }
}
