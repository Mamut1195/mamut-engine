//! Fiber sections of `frame2d.fiber`: geometry of the input and its laws.
use crate::{
    extensions::{invalid, Law},
    input::Object,
};
use engine_core::{EResult, EngineError};
use engine_elements_frame::FiberFrame2D;
use engine_laws::section::{Fiber, FiberSection};
use serde::Deserialize;

/// Element that takes its laws from the section.
pub(crate) const KIND: &str = "frame2d.fiber";
/// Strips and bars of one section. Memory and time are proportional to them.
pub const MAX_SECTION_FIBERS: usize = 1_000;

/// Rectangles and bars; y from the member axis along local y, m.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    #[serde(default)]
    patches: Vec<Object<Patch>>,
    #[serde(default)]
    bars: Vec<Object<Bar>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    crushing_length: Option<f64>,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bar {
    law: String,
    area: f64,
    y: f64,
}

impl Input {
    /// Laws in order of appearance, as [`FiberSection::strain_range`] returns them.
    pub fn laws(&self) -> Vec<&str> {
        let patches = self.patches.iter().map(|p| p.0.law.as_str());
        let mut names = Vec::new();
        for name in patches.chain(self.bars.iter().map(|b| b.0.law.as_str())) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Bar of `length` meters with this section.
    pub fn bar(&self, laws: &[Law], second_order: bool, length: f64) -> EResult<FiberFrame2D> {
        let bar = FiberFrame2D::new(
            self.build(laws)?,
            second_order,
            length,
            self.crushing_length()?,
        )?;
        match self.density {
            None => Ok(bar),
            Some(density) => bar.with_mass_per_length(density * self.gross_area()?),
        }
    }

    /// Area of the patches, m²: the bars are inside them.
    fn gross_area(&self) -> EResult<f64> {
        if self.patches.is_empty() {
            return Err(invalid(
                "Fiber section: density needs patches, which give the area.",
            ));
        }
        let area = |Object(p): &Object<Patch>| (p.y[1] - p.y[0]) * (p.z[1] - p.z[0]);
        Ok(self.patches.iter().map(area).sum())
    }

    /// Length over which the concrete crushes, m: by default, the depth of the patches.
    fn crushing_length(&self) -> EResult<f64> {
        let y = |f: fn(f64, f64) -> f64, start: f64| {
            let ends = self.patches.iter().flat_map(|p| p.0.y);
            ends.chain(self.bars.iter().map(|b| b.0.y)).fold(start, f)
        };
        let depth = || y(f64::max, f64::NEG_INFINITY) - y(f64::min, f64::INFINITY);
        let length = self.crushing_length.unwrap_or_else(depth);
        if length > 0.0 && length.is_finite() {
            return Ok(length);
        }
        Err(invalid(
            "Fiber section: it needs some depth and a positive crushing_length.",
        ))
    }

    fn build(&self, laws: &[Law]) -> EResult<FiberSection> {
        let names = self.laws();
        let position = |name: &str| names.iter().position(|n| *n == name).unwrap_or_default();
        let mut count = self.bars.len();
        for Object(patch) in &self.patches {
            count = count.saturating_add(patch.strips);
            if patch.strips == 0 || patch.y[0] >= patch.y[1] || patch.z[0] >= patch.z[1] {
                return Err(invalid(
                    "Fiber patch: y and z must increase, and strips must be at least 1.",
                ));
            }
        }
        if count > MAX_SECTION_FIBERS {
            return Err(invalid(&format!(
                "Limit MAX_SECTION_FIBERS exceeded (maximum {MAX_SECTION_FIBERS})."
            )));
        }
        let mut fibers = Vec::with_capacity(count);
        for Object(patch) in &self.patches {
            let [y0, y1] = patch.y;
            let height = (y1 - y0) / patch.strips as f64;
            fibers.extend((0..patch.strips).map(|i| Fiber {
                area: height * (patch.z[1] - patch.z[0]),
                y: y0 + (i as f64 + 0.5) * height,
                law: position(&patch.law),
            }));
        }
        fibers.extend(self.bars.iter().map(|Object(bar)| Fiber {
            area: bar.area,
            y: bar.y,
            law: position(&bar.law),
        }));
        let built = names
            .iter()
            .map(|name| {
                laws.iter()
                    .find(|law| law.name == *name)
                    .ok_or_else(|| {
                        EngineError::new("ENG-E-0003", format!("Fiber: missing law {name}."))
                    })?
                    .build()
            })
            .collect::<EResult<Vec<_>>>()?;
        FiberSection::new(built, fibers)
    }
}
