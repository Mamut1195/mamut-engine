//! Places of bolts and welds against the limits of a code.
use super::{invalid, missing, places, Grid, Object, Options, Piece};
use crate::concrete_sections::within;
use crate::extensions::{nonempty, optional};
use engine_connections::layout::{self, Segment};
use engine_core::EResult;
use serde::Deserialize;

/// Bolts and welds, own ones or those of a group. It has no actions.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    group: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    grid: Option<Object<Grid>>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    #[serde(default)]
    welds: Vec<Object<Path>>,
    /// Of the rows of bolts from x, rad.
    #[serde(default)]
    angle: f64,
    #[serde(default, deserialize_with = "optional")]
    least_spacing: Option<f64>,
    /// Between neighbors along a row, and along a column.
    #[serde(default, deserialize_with = "optional")]
    row_spacing: Option<Object<Range>>,
    #[serde(default, deserialize_with = "optional")]
    column_spacing: Option<Object<Range>>,
    #[serde(default)]
    edges: Vec<Object<LayoutEdge>>,
    #[serde(default, deserialize_with = "optional")]
    weld_length: Option<Object<Range>>,
    #[serde(default, deserialize_with = "optional")]
    least_weld_spacing: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Path {
    path: Vec<[f64; 2]>,
}

/// Limits of a size, m.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Range {
    #[serde(default, deserialize_with = "optional")]
    least: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    most: Option<f64>,
}

/// Free edge, with the limits of its distance to the nearest bolt and to the nearest weld.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutEdge {
    ends: Segment,
    #[serde(default, deserialize_with = "optional")]
    least: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    most: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    least_weld: Option<f64>,
}

/// A size of a layout, m, with its limit.
pub(crate) struct Measured {
    pub name: &'static str,
    pub value: f64,
    pub limit: Option<f64>,
    pub bolts: Vec<usize>,
    pub welds: Vec<usize>,
    pub edge: Option<usize>,
}

impl Measured {
    fn new(name: &'static str, value: f64, limit: Option<f64>) -> Self {
        Self {
            name,
            value,
            limit,
            bolts: vec![],
            welds: vec![],
            edge: None,
        }
    }

    /// Whether it is within its limit. A size equal to it is, whatever rounding does.
    pub fn meets(&self) -> Option<bool> {
        let limit = self.limit?;
        Some(if self.name.starts_with("least") {
            self.value >= limit * (1.0 - 1e-9)
        } else {
            self.value <= limit * (1.0 + 1e-9)
        })
    }
}

type Lines = Vec<Vec<[f64; 2]>>;

impl Layout {
    fn connectors(&self, options: &Options) -> EResult<(Vec<[f64; 2]>, Lines)> {
        let bolted = self.grid.is_some() || !self.points.is_empty();
        if let Some(id) = &self.group {
            if bolted || !self.welds.is_empty() {
                return Err(invalid(
                    "give the `group` or its own `grid`, `points`, and `welds`, and not both.",
                ));
            }
            let Object(group) = &options.groups[options.group(id)?];
            let bolts = group.connectors()?.bolts;
            let bolts = bolts.iter().flatten().map(|b| b.at).collect();
            let welds = group.welds.iter().map(|w| w.0.path.clone()).collect();
            return Ok((bolts, welds));
        }
        let bolts = if bolted {
            places(self.grid.as_ref(), &self.points)?
        } else {
            vec![]
        };
        if let Some(i) = self.welds.iter().position(|w| w.0.path.len() < 2) {
            return Err(invalid(format!(
                "welds {i}: a `path` has at least two points."
            )));
        }
        let welds: Lines = self.welds.iter().map(|w| w.0.path.clone()).collect();
        if bolts.is_empty() && welds.is_empty() {
            return Err(missing(
                "give a `group`, or a `grid`, `points`, or `welds`.",
            ));
        }
        Ok((bolts, welds))
    }

    /// Every size that the bolts, the welds, and the edges have.
    pub fn sizes(&self, options: &Options) -> EResult<Vec<Measured>> {
        self.check_limits()?;
        let (bolts, welds) = self.connectors(options)?;
        let mut found = Vec::new();
        if let Some(least) = layout::spacing(&bolts)? {
            let mut own = Measured::new("least_spacing", least.value, self.least_spacing);
            own.bolts = least.between.to_vec();
            found.push(own);
        }
        let right = std::f64::consts::FRAC_PI_2;
        for (range, angle, field, names) in [
            (
                &self.row_spacing,
                self.angle,
                "row_spacing",
                ["least_row_spacing", "most_row_spacing"],
            ),
            (
                &self.column_spacing,
                self.angle + right,
                "column_spacing",
                ["least_column_spacing", "most_column_spacing"],
            ),
        ] {
            let Some(gaps) = layout::row_gaps(&bolts, angle)? else {
                if range.is_some() && bolts.len() > 1 {
                    return Err(invalid(format!(
                        "`{field}` finds no two bolts in line: give the `angle` of the rows from x, or leave it out."
                    )));
                }
                continue;
            };
            let range = range.as_ref().map_or(Range::default(), |r| r.0);
            for ((name, gap), limit) in names.into_iter().zip(gaps).zip([range.least, range.most]) {
                let mut own = Measured::new(name, gap.value, limit);
                own.bolts = gap.between.to_vec();
                found.push(own);
            }
        }
        for (i, Object(edge)) in self.edges.iter().enumerate() {
            let place = within(format!("edges {i}"));
            if edge.ends[0] == edge.ends[1] {
                return Err(place(invalid("its two `ends` are the same point.")));
            }
            if let Some((value, bolt)) = layout::edge_distance(&bolts, edge.ends).map_err(&place)? {
                let both = [("least_edge", edge.least), ("most_edge", edge.most)];
                for (name, limit) in both {
                    if name == "least_edge" || limit.is_some() {
                        let mut own = Measured::new(name, value, limit);
                        (own.bolts, own.edge) = (vec![bolt], Some(i));
                        found.push(own);
                    }
                }
            }
            if let Some((value, weld)) =
                layout::weld_edge_distance(&welds, edge.ends).map_err(&place)?
            {
                let mut own = Measured::new("least_weld_edge", value, edge.least_weld);
                (own.welds, own.edge) = (vec![weld], Some(i));
                found.push(own);
            }
        }
        let lengths = welds.iter().map(|w| layout::weld_length(w)).enumerate();
        let range = self.weld_length.as_ref().map_or(Range::default(), |r| r.0);
        let least = lengths.clone().min_by(|a, b| a.1.total_cmp(&b.1));
        let most = lengths.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        for (name, found_length, limit) in [
            ("least_weld_length", least, range.least),
            ("most_weld_length", most, range.most),
        ] {
            if let Some((weld, value)) = found_length {
                let mut own = Measured::new(name, value, limit);
                own.welds = vec![weld];
                found.push(own);
            }
        }
        if let Some(least) = layout::weld_spacing(&welds)? {
            let limit = self.least_weld_spacing;
            let mut own = Measured::new("least_weld_spacing", least.value, limit);
            own.welds = least.between.to_vec();
            found.push(own);
        }
        Ok(found)
    }

    fn check_limits(&self) -> EResult<()> {
        let ranges = [&self.row_spacing, &self.column_spacing, &self.weld_length];
        let ranges = ranges.into_iter().flatten().map(|r| [r.0.least, r.0.most]);
        let edges = self.edges.iter();
        let edges = edges.flat_map(|e| [[e.0.least, e.0.most], [e.0.least_weld, None]]);
        let alone = [[self.least_spacing, None], [self.least_weld_spacing, None]];
        for [least, most] in ranges.chain(edges).chain(alone) {
            if least.iter().chain(&most).any(|v| *v < 0.0) {
                return Err(invalid("the limits of a size cannot be negative."));
            }
            if least.zip(most).is_some_and(|(least, most)| least > most) {
                return Err(invalid("the `least` of a size cannot pass its `most`."));
            }
        }
        Ok(())
    }
}

impl Piece for Layout {
    fn id(&self) -> &String {
        &self.id
    }
    fn actions(&self) -> Vec<&String> {
        vec![]
    }
    fn check(&self, options: &Options) -> EResult<()> {
        self.sizes(options).map(|_| ())
    }
}
