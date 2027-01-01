//! Forces of a member or strip in the finished results, in SI, and their diagrams.
use super::infills::Part;
use super::*;
use crate::concrete_sections::Strand;
use engine_design::member::Piece;

/// Forces of one member in one place that act together.
#[derive(Clone)]
pub(in crate::run) struct Forces<'a> {
    pub from: &'a str,
    pub side: Option<&'static str>,
    pub position: f64,
    /// `[N, My, Mz]`; a spectrum has several that go with the same shear.
    pub bending: Vec<[f64; 3]>,
    pub shear: [f64; 2],
    pub torsion: f64,
    /// Largest `[Vy, Vz, T]` that can act with any row of `bending`: with a spectrum, that of
    /// both extremes, because a row of one can come with the shear of the other.
    pub largest: [f64; 3],
    /// Tendons that work here as steel of the section; `bending` is then without them.
    pub tendons: Vec<Crossing<'a>>,
    pub beside: Beside,
    /// What the infills push, already in `bending` and `shear`.
    pub infills: Vec<Part<'a>>,
}

/// Side of a place where the bars of the section change.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::run) enum Beside {
    /// They do not change here.
    #[default]
    Same,
    Before,
    After,
}

/// Tendon where it crosses a section.
#[derive(Clone)]
pub(in crate::run) struct Crossing<'a> {
    pub id: &'a str,
    pub strand: Strand,
}

impl Forces<'_> {
    /// Moment about local y or z and its derivative along the member, by equilibrium.
    pub fn moment(&self, axis: usize) -> [f64; 2] {
        let slope = [self.shear[1], -self.shear[0]];
        [self.bending[0][axis + 1], slope[axis]]
    }
}

/// `[N, My, Mz]` at a share of the way between two places, where the moments follow their
/// shears; exact for loads that change linearly.
pub(super) fn between(a: &Forces<'_>, b: &Forces<'_>, share: f64, distance: f64) -> [f64; 3] {
    let s = share;
    let moment = |axis: usize| {
        let ([m, dm], [n, dn]) = (a.moment(axis), b.moment(axis));
        let rest = 1.0 - s;
        m * (1.0 + 2.0 * s) * rest * rest
            + n * s * s * (3.0 - 2.0 * s)
            + distance * s * rest * (dm * rest - dn * s)
    };
    let axial = a.bending[0][0] * (1.0 - s) + b.bending[0][0] * s;
    [axial, moment(0), moment(1)]
}

/// Whether two places are the two sides of a jump and not a stretch.
pub(super) fn jump(a: &Forces<'_>, b: &Forces<'_>) -> bool {
    b.position - a.position <= 1e-9
}

/// Moment diagram of a member of some `length`, and the piece that ends at each place, or
/// none at the start.
pub(in crate::run) fn diagram(
    found: &[Forces<'_>],
    axis: usize,
    length: f64,
) -> (Vec<Piece>, Vec<Option<usize>>) {
    let mut pieces: Vec<Piece> = Vec::with_capacity(found.len());
    let mut ends = vec![None];
    for pair in found.windows(2) {
        let [a, b] = pair else { continue };
        if !jump(a, b) {
            let from = pieces.last().map_or(a.position * length, |p| p.to);
            let to = b.position * length;
            let middle = between(a, b, 0.5, to - from)[axis + 1];
            pieces.push(Piece {
                from,
                to,
                values: [a.moment(axis)[0], middle, b.moment(axis)[0]],
            });
        }
        ends.push(pieces.len().checked_sub(1));
    }
    (pieces, ends)
}

/// Fills [`Forces::largest`] of all the places of a case, one extreme after the other.
pub(in crate::run) fn pair_extremes(found: &mut [Forces<'_>]) {
    let size = |f: &Forces<'_>| [f.shear[0].abs(), f.shear[1].abs(), f.torsion.abs()];
    let sizes: Vec<_> = found.iter().map(size).collect();
    let sides = if found.iter().any(|f| f.side.is_some()) {
        2
    } else {
        1
    };
    let places = (found.len() / sides).max(1);
    for (i, f) in found.iter_mut().enumerate() {
        let (own, other) = (sizes[i], sizes[(i + places) % sizes.len()]);
        f.largest = own;
        if sides == 2 {
            f.largest = [0, 1, 2].map(|k| own[k].max(other[k]));
        }
    }
}

/// Every mix of the greatest and the least values of three forces, from the rows of both extremes
/// of a spectrum, each with its own force at its value: whatever acts together is between them.
pub(in crate::run) fn mixes(greatest: &[[f64; 3]], least: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mixes = (0..8).map(|mix| {
        [0, 1, 2].map(|i| {
            if mix >> i & 1 == 0 {
                greatest[i][i]
            } else {
                least[i][i]
            }
        })
    });
    mixes.collect()
}

/// Results of a case or combination: one alone, or both extremes of one with a spectrum.
pub(in crate::run) type Extremes<'d> = Vec<(&'d Value, Option<&'static str>)>;

/// Why the values of a case do not act together, if they do not.
fn apart(document: &Value, name: &str) -> Option<&'static str> {
    let extreme = matches!(name, "maximum" | "minimum");
    match document["methods"][0].as_str()? {
        "timeHistory" | "harmonic" if extreme => {
            Some("has extremes that do not act together; use peak1, peak2…")
        }
        "movingLoads" => {
            let crossings = document["moving_loads"]["crossings"].as_array()?;
            let ids = crossings.iter().filter_map(|c| c["id"].as_str());
            ids.flat_map(|id| crate::vibration::moving_loads::cases(id, None))
                .any(|case| case == name)
                .then_some("has extremes that do not act together; use those of its controls")
        }
        _ => None,
    }
}

/// Results of the case or combination called `name`.
pub(in crate::run) fn results<'d>(
    document: &'d Value,
    name: &str,
) -> Result<Extremes<'d>, Failure> {
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let cases = list("cases")
        .filter(|c| c["case"] == name)
        .map(|c| (c, None));
    let combined = list("combinations")
        .filter(|c| c["id"] == name)
        .map(|c| (&c["results"], None));
    let mut results: Vec<_> = cases.chain(combined).collect();
    let mut sources = results.len();
    for c in list("seismic_combinations").filter(|c| c["id"] == name) {
        sources += 1;
        results.push((&c["maximum"], Some("maximum")));
        results.push((&c["minimum"], Some("minimum")));
    }
    let apart = apart(document, name);
    if sources != 1 || apart.is_some() {
        let why = if let Some(why) = apart {
            why
        } else if sources == 0 {
            "is not in the results"
        } else {
            "names more than one case or combination"
        };
        let message = format!("{name} {why}.");
        return Err(EngineError::new("ENG-E-0003", message).into());
    }
    Ok(results)
}

pub(in crate::run) fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// Result of a member or shell in a list. The lists have the order of the model, but a stage
/// only has what exists then, and some cases have none.
pub(in crate::run) fn row(list: &Value, index: usize, id: u32) -> Option<&Value> {
    let same = |row: &&Value| row["id"] == id;
    let near = list.get(index).filter(same);
    near.or_else(|| list.as_array()?.iter().find(same))
}

/// What gives its forces along a line: a member of the model, or one of its strips.
#[derive(Clone, Copy)]
pub(in crate::run) enum Bar<'a> {
    /// ID and position in the list of members.
    Member(u32, usize),
    Strip(&'a str),
}

impl std::fmt::Display for Bar<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Member(id, _) => write!(f, "member {id}"),
            Self::Strip(id) => write!(f, "strip {id}"),
        }
    }
}

impl Bar<'_> {
    /// The same failure, with the bar where it happened.
    pub fn blame(&self, failure: Failure) -> Failure {
        match self {
            Self::Member(id, _) => failure.with("member_id", &json!(id)),
            Self::Strip(id) => failure.with("strip_id", &json!(id)),
        }
    }

    pub fn result<'d>(&self, case: &'d Value) -> Option<&'d Value> {
        match self {
            Self::Member(id, index) => row(&case["members"], *index, *id),
            Self::Strip(id) => case["strips"].as_array()?.iter().find(|s| s["id"] == *id),
        }
    }
}

/// Every place of a bar in the case or combination called `name`.
pub(in crate::run) fn forces<'a>(
    document: &Value,
    name: &'a str,
    bar: Bar<'_>,
) -> Result<Vec<Forces<'a>>, Failure> {
    let mut found = Vec::new();
    for (case, side) in results(document, name)? {
        if let Some(m) = bar.result(case) {
            for station in m["stations"].as_array().into_iter().flatten() {
                let position = number(&station["position"]);
                let f = [0, 1, 2, 3, 4, 5].map(|i| number(&station["forces_local"][i]));
                let rows = station["concurrent"].as_array().into_iter().flatten();
                let mut bending: Vec<_> =
                    rows.map(|row| [0, 1, 2].map(|i| number(&row[i]))).collect();
                if bending.is_empty() {
                    bending.push([f[0], f[4], f[5]]);
                }
                found.push(Forces {
                    from: name,
                    side,
                    position,
                    bending,
                    shear: [f[1], f[2]],
                    torsion: f[3],
                    largest: [0.0; 3],
                    tendons: vec![],
                    beside: Beside::Same,
                    infills: vec![],
                });
            }
        }
    }
    pair_extremes(&mut found);
    Ok(found)
}
