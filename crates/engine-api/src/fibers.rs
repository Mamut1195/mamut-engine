//! Fiber sections of `frame2d.fiber` and `frame3d.fiber`: geometry of the input and its laws.
use crate::{
    extensions::{invalid, Law},
    input::Object,
};
use engine_contracts::UniaxialLaw;
use engine_core::{EResult, EngineError};
use engine_elements_frame::FiberFrame2D;
use engine_elements_frame3d::PlasticFrame3D;
use engine_laws::section::{polygon, ring, Cell, Fiber, FiberSection};
use engine_laws::section::{SpatialFiber, SpatialFiberSection};
use serde::Deserialize;
use std::sync::Arc;

/// Element of the plane that takes its laws from the section.
pub(crate) const PLANE: &str = "frame2d.fiber";
/// Element of space that takes its laws from the section.
pub(crate) const SPACE: &str = "frame3d.fiber";
/// Fibers of one section. Memory and time are proportional to them.
pub const MAX_SECTION_FIBERS: usize = 1_000;

/// Whether an element takes its laws from the section.
pub(crate) fn is(kind: &str) -> bool {
    kind == PLANE || kind == SPACE
}

fn one() -> usize {
    1
}

/// Areas and bars; y and z from the member axis along its local axes, m.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    #[serde(default)]
    patches: Vec<Object<Patch>>,
    #[serde(default)]
    polygons: Vec<Object<Polygon>>,
    #[serde(default)]
    circles: Vec<Object<Circle>>,
    #[serde(default)]
    bars: Vec<Object<Bar>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    crushing_length: Option<f64>,
    /// Whether the results also give the strains on the laws as they are written.
    #[serde(default)]
    pub law_strains: bool,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    torsion: Option<f64>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    density: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    law: String,
    y: [f64; 2],
    z: [f64; 2],
    strips: usize,
    #[serde(default = "one")]
    strips_z: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Polygon {
    law: String,
    points: Vec<[f64; 2]>,
    #[serde(default)]
    holes: Vec<Vec<[f64; 2]>>,
    strips: usize,
    #[serde(default = "one")]
    strips_z: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Circle {
    law: String,
    center: [f64; 2],
    radius: f64,
    #[serde(default)]
    inner_radius: f64,
    rings: usize,
    sectors: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bar {
    law: String,
    area: f64,
    y: f64,
    #[serde(default)]
    z: f64,
}

/// Fibers of the input: the first `gross` are areas, and the rest, bars.
struct Fibers {
    all: Vec<SpatialFiber>,
    gross: usize,
    laws: Vec<Arc<dyn UniaxialLaw>>,
}

impl Input {
    /// Laws in order of appearance, as the sections return the strains of each one.
    pub fn laws(&self) -> Vec<&str> {
        let patches = self.patches.iter().map(|p| p.0.law.as_str());
        let polygons = self.polygons.iter().map(|p| p.0.law.as_str());
        let circles = self.circles.iter().map(|c| c.0.law.as_str());
        let bars = self.bars.iter().map(|b| b.0.law.as_str());
        let mut names = Vec::new();
        for name in patches.chain(polygons).chain(circles).chain(bars) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Bar of the plane, of `length` meters, with this section.
    pub fn plane(&self, laws: &[Law], second_order: bool, length: f64) -> EResult<FiberFrame2D> {
        let fibers = self.build(laws)?;
        let gross = area(&fibers.all[..fibers.gross]);
        let flat = fibers.all.iter().map(|f| Fiber {
            area: f.area,
            y: f.y,
            law: f.law,
        });
        let section = FiberSection::new(fibers.laws, flat.collect())?;
        let crushing = self.crushing_length(self.depths()[0])?;
        let bar = FiberFrame2D::new(section, second_order, length, crushing)?;
        match self.density {
            None => Ok(bar),
            Some(density) => bar.with_mass_per_length(density * weighed(gross)?),
        }
    }

    /// Bar of space, of `length` meters, with this section.
    pub fn space(
        &self,
        laws: &[Law],
        orientation: [f64; 3],
        second_order: bool,
        length: f64,
    ) -> EResult<PlasticFrame3D> {
        let fibers = self.build(laws)?;
        let torsion = self.torsion.ok_or_else(|| {
            invalid("Fiber section: frame3d.fiber needs torsion, its elastic GJ in N·m².")
        })?;
        let solid = &fibers.all[..fibers.gross];
        let polar = solid.iter().map(|f| f.area * (f.y * f.y + f.z * f.z)).sum();
        let gross = area(solid);
        let section = SpatialFiberSection::new(fibers.laws, fibers.all, torsion)?;
        let [y, z] = self.depths();
        let crushing = self.crushing_length(y.min(z))?;
        let bar = PlasticFrame3D::fibers(&section, orientation, second_order, length, crushing)?;
        match self.density {
            None => Ok(bar),
            Some(density) => bar.with_mass(density, weighed(gross)?, polar),
        }
    }

    /// Depth of the section along y and z, m.
    fn depths(&self) -> [f64; 2] {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        let mut add = |point: [f64; 2]| {
            for (axis, value) in point.into_iter().enumerate() {
                low[axis] = low[axis].min(value);
                high[axis] = high[axis].max(value);
            }
        };
        for Object(p) in &self.patches {
            add([p.y[0], p.z[0]]);
            add([p.y[1], p.z[1]]);
        }
        for Object(p) in &self.polygons {
            p.points.iter().for_each(|point| add(*point));
        }
        for Object(c) in &self.circles {
            add(c.center.map(|v| v - c.radius));
            add(c.center.map(|v| v + c.radius));
        }
        for Object(b) in &self.bars {
            add([b.y, b.z]);
        }
        [high[0] - low[0], high[1] - low[1]]
    }

    /// Length over which the concrete crushes, m.
    fn crushing_length(&self, depth: f64) -> EResult<f64> {
        let length = self.crushing_length.unwrap_or(depth);
        if length > 0.0 && length.is_finite() {
            return Ok(length);
        }
        Err(invalid(
            "Fiber section: it needs some depth and a positive crushing_length.",
        ))
    }

    fn build(&self, laws: &[Law]) -> EResult<Fibers> {
        let names = self.laws();
        let position = |name: &str| names.iter().position(|n| *n == name).unwrap_or_default();
        let limit = |count: usize| {
            if count <= MAX_SECTION_FIBERS {
                return Ok(());
            }
            Err(invalid(&format!(
                "Limit MAX_SECTION_FIBERS exceeded (maximum {MAX_SECTION_FIBERS})."
            )))
        };
        let mut all = Vec::new();
        let mut put = |law: &str, cells: Vec<Cell>| {
            all.extend(cells.into_iter().map(|cell| SpatialFiber {
                area: cell.area,
                y: cell.center[0],
                z: cell.center[1],
                law: position(law),
            }));
            limit(all.len())
        };
        for Object(patch) in &self.patches {
            let ([y0, y1], [z0, z1]) = (patch.y, patch.z);
            if patch.strips == 0 || patch.strips_z == 0 || y0 >= y1 || z0 >= z1 {
                return Err(invalid(
                    "Fiber patch: y and z must increase, and strips must be at least 1.",
                ));
            }
            limit(patch.strips.saturating_mul(patch.strips_z))?;
            let height = (y1 - y0) / patch.strips as f64;
            let width = (z1 - z0) / patch.strips_z as f64;
            let mut cells = Vec::with_capacity(patch.strips * patch.strips_z);
            for i in 0..patch.strips {
                let y = y0 + (i as f64 + 0.5) * height;
                cells.extend((0..patch.strips_z).map(|j| Cell {
                    area: height * width,
                    center: [y, z0 + (j as f64 + 0.5) * width],
                }));
            }
            put(&patch.law, cells)?;
        }
        for Object(p) in &self.polygons {
            // The cells of the grid outside the polygon are not fibers, but they take time.
            limit(p.strips.saturating_mul(p.strips_z) / 10)?;
            let cells = polygon(&p.points, &p.holes, [p.strips, p.strips_z])?;
            put(&p.law, cells)?;
        }
        for Object(c) in &self.circles {
            limit(c.rings.saturating_mul(c.sectors))?;
            let radii = [c.inner_radius, c.radius];
            put(&c.law, ring(c.center, radii, c.rings, c.sectors)?)?;
        }
        let gross = all.len();
        all.extend(self.bars.iter().map(|Object(bar)| SpatialFiber {
            area: bar.area,
            y: bar.y,
            z: bar.z,
            law: position(&bar.law),
        }));
        limit(all.len())?;
        let built = names
            .iter()
            .map(|name| {
                let law = laws.iter().find(|law| law.name == *name);
                law.ok_or_else(|| {
                    EngineError::new("ENG-E-0003", format!("Fiber: missing law {name}."))
                })?
                .build()
            })
            .collect::<EResult<Vec<_>>>()?;
        Ok(Fibers {
            all,
            gross,
            laws: built,
        })
    }
}

fn area(fibers: &[SpatialFiber]) -> f64 {
    fibers.iter().map(|f| f.area).sum()
}

/// Area with density, m²: the bars are inside the others.
fn weighed(gross: f64) -> EResult<f64> {
    if gross > 0.0 {
        return Ok(gross);
    }
    Err(invalid(
        "Fiber section: density needs patches, polygons, or circles, which give the area.",
    ))
}
