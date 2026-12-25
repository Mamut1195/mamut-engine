//! Rectangular tank of one or more cells: what pushes on each wall and each floor.
use super::wall::hydrostatic;
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};
use engine_geo::earth_pressure::Distribution;
use engine_geo::footing::Load;

/// Rectangular tank divided in cells by walls that cross it from side to side. Walls have no
/// thickness here: give clear sizes for the pressures, or sizes between middles for the load on
/// the ground.
///
/// It gives pressures, not the bending of the plates, which needs a plate model or tables.
#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    /// Sizes of the cells along x, m.
    pub along_x: Vec<Real>,
    /// Sizes of the cells along y, m.
    pub along_y: Vec<Real>,
    /// Height of the walls, m.
    pub height: Real,
}

/// Which cells hold liquid. In a tank of rows and columns, the alternate fillings and the full
/// one give every wall and floor its two extremes: loaded on one side only, on the other only,
/// and on both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filling {
    /// All of them, as in a test for leaks before the backfill.
    Full,
    /// None, with the soil and the ground water outside.
    Empty,
    /// As the squares of a chessboard, starting with the first cell full.
    Alternate,
    /// The other squares.
    AlternateOther,
}

/// Side of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Toward lower x.
    MinX,
    /// Toward higher x.
    MaxX,
    /// Toward lower y.
    MinY,
    /// Toward higher y.
    MaxY,
}

/// What is on the other face of a wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbor {
    /// Another cell, by its index.
    Cell(usize),
    /// The ground or the air.
    Outside,
}

/// A wall between two corners of a cell, with the pressure on each face, apart.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelLoad {
    /// Cell on its first face, `ix + iy·(number along x)`.
    pub cell: usize,
    /// Side of that cell.
    pub side: Side,
    /// What is behind it. A wall between two cells appears once.
    pub neighbor: Neighbor,
    /// Horizontal length, m.
    pub span: Real,
    /// Pressure from the cell, by depth below the top; `None` if it is empty.
    pub inside: Option<Distribution>,
    /// Pressure from the neighbor.
    pub behind: Option<Distribution>,
}

impl Cells {
    fn check(&self) -> EResult<()> {
        if self.along_x.is_empty() || self.along_y.is_empty() {
            return Err(invalid(
                "Tank cells: give at least one size along x and one along y.",
            ));
        }
        for &size in self.along_x.iter().chain(&self.along_y) {
            positive(size, "size of a cell (m)")?;
        }
        positive(self.height, "height of the walls (m)")?;
        Ok(())
    }

    /// Number of cells.
    pub fn count(&self) -> usize {
        self.along_x.len() * self.along_y.len()
    }

    /// Depth of liquid in each cell for a filling, `depth` in the full ones, m.
    pub fn depths(&self, filling: Filling, depth: Real) -> Vec<Real> {
        let n = self.along_x.len().max(1);
        (0..self.count())
            .map(|i| {
                let first = (i % n + i / n) % 2 == 0;
                let full = match filling {
                    Filling::Full => true,
                    Filling::Empty => false,
                    Filling::Alternate => first,
                    Filling::AlternateOther => !first,
                };
                if full {
                    depth
                } else {
                    0.0
                }
            })
            .collect()
    }

    fn check_depths(&self, depths: &[Real]) -> EResult<()> {
        self.check()?;
        if depths.len() != self.count() {
            return Err(invalid(format!(
                "Tank cells: give one depth of liquid per cell, {} in all.",
                self.count()
            )));
        }
        for &d in depths {
            if not_negative(d, "depth of liquid in a cell (m)")? > self.height {
                return Err(invalid(
                    "Tank cells: the liquid must not be deeper than the walls are high.",
                ));
            }
        }
        Ok(())
    }

    /// Pressure on both faces of every wall, cell by cell. `outside` acts on the outer walls.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for sizes or a unit weight
    /// that are not positive, a number of depths other than that of cells, or liquid above the
    /// walls.
    pub fn walls(
        &self,
        depths: &[Real],
        unit_weight: Real,
        outside: Option<&Distribution>,
    ) -> EResult<Vec<PanelLoad>> {
        self.check_depths(depths)?;
        positive(unit_weight, "unit weight of the liquid (N/m³)")?;
        let liquid = |cell: usize| -> EResult<Option<Distribution>> {
            (depths[cell] > 0.0)
                .then(|| hydrostatic(self.height - depths[cell], self.height, unit_weight))
                .transpose()
        };
        let (nx, ny) = (self.along_x.len(), self.along_y.len());
        let mut panels = Vec::new();
        for cell in 0..self.count() {
            let (ix, iy) = (cell % nx, cell / nx);
            // The wall toward a lower index already appeared with that cell.
            let sides = [
                (Side::MinX, self.along_y[iy], (ix == 0).then_some(None)),
                (
                    Side::MaxX,
                    self.along_y[iy],
                    Some((ix + 1 < nx).then_some(cell + 1)),
                ),
                (Side::MinY, self.along_x[ix], (iy == 0).then_some(None)),
                (
                    Side::MaxY,
                    self.along_x[ix],
                    Some((iy + 1 < ny).then_some(cell + nx)),
                ),
            ];
            for (side, span, neighbor) in sides {
                let Some(neighbor) = neighbor else { continue };
                panels.push(PanelLoad {
                    cell,
                    side,
                    neighbor: neighbor.map_or(Neighbor::Outside, Neighbor::Cell),
                    span,
                    inside: liquid(cell)?,
                    behind: match neighbor {
                        Some(other) => liquid(other)?,
                        None => outside.cloned(),
                    },
                });
            }
        }
        Ok(panels)
    }

    /// Pressure of the liquid on the floor of each cell, Pa, downward. The ground water below
    /// pushes up with its own unit weight times its height above the underside.
    ///
    /// # Errors
    /// Those of [`Self::walls`].
    pub fn floors(&self, depths: &[Real], unit_weight: Real) -> EResult<Vec<Real>> {
        self.check_depths(depths)?;
        positive(unit_weight, "unit weight of the liquid (N/m³)")?;
        depths
            .iter()
            .map(|d| finite(unit_weight * d, "pressure on a floor (Pa)"))
            .collect()
    }

    /// Weight of the liquid with its moments about the corner of the first cell, where x and y
    /// are zero: the load for the ground pressure of [`engine_geo::footing`]. A filling that is
    /// not even tilts the tank.
    ///
    /// # Errors
    /// Those of [`Self::walls`].
    pub fn liquid_load(&self, depths: &[Real], unit_weight: Real) -> EResult<Load> {
        let pressures = self.floors(depths, unit_weight)?;
        let (mut n, mut mx, mut my) = (0.0, 0.0, 0.0);
        let mut cells = pressures.iter();
        let mut y = 0.0;
        for b in &self.along_y {
            let mut x = 0.0;
            for a in &self.along_x {
                let weight = cells.next().map_or(0.0, |p| p * a * b);
                n += weight;
                mx -= weight * (y + b / 2.0);
                my += weight * (x + a / 2.0);
                x += a;
            }
            y += b;
        }
        Ok(Load {
            n: finite(n, "weight of the liquid (N)")?,
            mx: finite(mx, "moment of the liquid (N·m)")?,
            my: finite(my, "moment of the liquid (N·m)")?,
            about: [0.0, 0.0],
        })
    }
}
