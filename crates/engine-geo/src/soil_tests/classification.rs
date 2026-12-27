//! Groups of the unified system and of AASHTO, from the sieves and the limits of a sample.
//!
//! Both are read as published for soil under 75 mm: what is coarser is taken out first. Peat and
//! highly organic soils are told by eye, and no sieve finds them.
use super::{finite, fraction, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Opening that parts gravel from cobbles, m.
const COBBLES: Real = 75e-3;
/// Sieve no. 4, that parts sand from gravel, m.
const GRAVEL: Real = 4.75e-3;
/// Sieves no. 10 and no. 40, m.
const MIDDLE: [Real; 2] = [2e-3, 0.425e-3];
/// Sieve no. 200, that parts fines from sand, m.
const FINES: Real = 75e-6;

/// Atterberg limits, fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Water content at the liquid limit.
    pub liquid: Real,
    /// Water content at the plastic limit, not above the liquid one.
    pub plastic: Real,
}

impl Limits {
    /// Plasticity index, fraction.
    pub fn plasticity(&self) -> Real {
        self.liquid - self.plastic
    }

    fn check(&self) -> EResult<()> {
        positive(self.liquid, "liquid limit")?;
        if not_negative(self.plastic, "plastic limit")? > self.liquid {
            return Err(invalid(
                "the plastic limit is above the liquid one; without a plastic limit the soil is not plastic, and has no limits.",
            ));
        }
        Ok(())
    }
}

/// Grading curve: straight between its readings with the logarithm of the size.
#[derive(Clone, Debug, PartialEq)]
pub struct Grading {
    /// Size, m, and fraction finer, both increasing.
    points: Vec<[Real; 2]>,
}

impl Grading {
    /// Takes `[size (m), fraction finer]`, from fine to coarse or the other way.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for fewer than two readings,
    /// sizes that repeat or are not in order, or a fraction that falls with the size.
    pub fn new(mut points: Vec<[Real; 2]>) -> EResult<Self> {
        for [size, finer] in &points {
            positive(*size, "size of a sieve (m)")?;
            fraction(*finer, "fraction finer")?;
        }
        if points.len() < 2 {
            return Err(invalid("a grading needs two readings or more."));
        }
        if points[0][0] > points[1][0] {
            points.reverse();
        }
        if points
            .windows(2)
            .any(|p| p[1][0] <= p[0][0] || p[1][1] < p[0][1])
        {
            return Err(invalid(
                "the readings of a grading go in order of size, without repeating one, and a larger sieve lets at least as much through.",
            ));
        }
        Ok(Self { points })
    }

    /// Fraction finer than a size, m.
    ///
    /// # Errors
    /// `ENG-E-0010` for a size out of the readings, unless all or nothing passed by their end.
    pub fn finer(&self, size: Real) -> EResult<Real> {
        positive(size, "size (m)")?;
        let (first, last) = (self.points[0], self.points[self.points.len() - 1]);
        if size >= last[0] && last[1] == 1.0 {
            return Ok(1.0);
        }
        if size <= first[0] && first[1] == 0.0 {
            return Ok(0.0);
        }
        for pair in self.points.windows(2) {
            let ([s0, f0], [s1, f1]) = (pair[0], pair[1]);
            if (s0..=s1).contains(&size) {
                return Ok(f0 + (f1 - f0) * (math::ln(size / s0) / math::ln(s1 / s0)));
            }
        }
        Err(invalid(format!(
            "the grading does not reach {} mm; add a reading there.",
            1e3 * size
        )))
    }

    /// Size that a fraction is finer than, m; `None` out of the readings.
    pub fn diameter(&self, finer: Real) -> Option<Real> {
        self.points.windows(2).find_map(|pair| {
            let ([s0, f0], [s1, f1]) = (pair[0], pair[1]);
            (f1 > f0 && (f0..=f1).contains(&finer))
                .then(|| s0 * math::powf(s1 / s0, (finer - f0) / (f1 - f0)))
        })
    }

    /// The curve of what is under 75 mm.
    fn without_cobbles(&self) -> EResult<Self> {
        let last = self.points[self.points.len() - 1];
        if last[1] < 1.0 && last[0] < COBBLES {
            return Err(invalid(format!(
                "at {} mm, the coarsest reading of the grading, not all passed; add the sieve where all did, or that of 75 mm.",
                1e3 * last[0]
            )));
        }
        let kept = self.finer(COBBLES)?;
        if kept <= 0.0 {
            return Err(invalid(
                "nothing is finer than 75 mm; there is no soil to classify.",
            ));
        }
        let mut points: Vec<_> = self
            .points
            .iter()
            .filter(|p| p[0] < COBBLES)
            .map(|p| [p[0], (p[1] / kept).min(1.0)])
            .collect();
        points.push([COBBLES, 1.0]);
        Ok(Self { points })
    }
}

/// What a sieve analysis says of the shape of a grading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uniformity {
    /// `D60/D10`.
    pub uniformity: Real,
    /// `D30²/(D10·D60)`.
    pub curvature: Real,
}

/// Fractions of what is under 75 mm, and the shape of its grading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proportions {
    /// Between 4.75 mm and 75 mm.
    pub gravel: Real,
    /// Between 0.075 mm and 4.75 mm.
    pub sand: Real,
    /// Under 0.075 mm.
    pub fines: Real,
    /// `None` if the grading does not reach its 10 %.
    pub shape: Option<Uniformity>,
}

/// Proportions of a grading.
///
/// # Errors
/// `ENG-E-0010` if the grading does not reach 0.075 mm, or where all passed.
pub fn proportions(grading: &Grading) -> EResult<Proportions> {
    let grading = grading.without_cobbles()?;
    let (fines, sandy) = (grading.finer(FINES)?, grading.finer(GRAVEL)?);
    let sizes = [0.1, 0.3, 0.6].map(|f| grading.diameter(f));
    let shape = match sizes {
        [Some(d10), Some(d30), Some(d60)] => Some(Uniformity {
            uniformity: d60 / d10,
            curvature: d30 * d30 / (d10 * d60),
        }),
        _ => None,
    };
    Ok(Proportions {
        gravel: 1.0 - sandy,
        sand: sandy - fines,
        fines,
        shape,
    })
}

/// Group of the unified system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unified {
    /// Such as `SP-SM`.
    pub symbol: String,
    /// Such as `poorly graded sand with silt and gravel`.
    pub name: String,
}

/// Behaviour of the fines on the plasticity chart.
#[derive(Clone, Copy, PartialEq)]
enum Fines {
    Silt,
    Clay,
    SiltyClay,
}

/// The fines, and whether their liquid limit is 50 or more.
fn fines(limits: Option<Limits>) -> (Fines, bool) {
    let Some(limits) = limits else {
        return (Fines::Silt, false);
    };
    let (liquid, index) = (100.0 * limits.liquid, 100.0 * limits.plasticity());
    // Limits as 0.45 − 0.20 leave a rounding that must not cross a line of the chart.
    let slack = 1e-9;
    let high = liquid >= 50.0 - slack;
    let over = index >= 0.73 * (liquid - 20.0) - slack;
    let kind = if high {
        if over {
            Fines::Clay
        } else {
            Fines::Silt
        }
    } else if over && index > 7.0 + slack {
        Fines::Clay
    } else if over && index >= 4.0 - slack {
        Fines::SiltyClay
    } else {
        Fines::Silt
    };
    (kind, high)
}

/// Group of the unified system, by the flow charts of the laboratory procedure.
///
/// Without `limits` the fines are not plastic. `organic` is for fines whose liquid limit falls
/// under three quarters after drying in the oven.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a grading that does not reach 0.075 mm, limits out of order,
/// or a coarse soil with 12 % of fines or less whose grading does not reach its 10 %.
pub fn unified(grading: &Grading, limits: Option<Limits>, organic: bool) -> EResult<Unified> {
    if let Some(limits) = limits {
        limits.check()?;
    }
    let parts = proportions(grading)?;
    let (kind, high) = fines(limits);
    if parts.fines >= 0.5 {
        return Ok(fine_soil(&parts, kind, high, organic));
    }
    let gravelly = parts.gravel > parts.sand;
    let (letter, noun, other, other_name, least) = if gravelly {
        ('G', "gravel", parts.sand, "sand", 4.0)
    } else {
        ('S', "sand", parts.gravel, "gravel", 6.0)
    };
    let more = other >= 0.15;
    if parts.fines > 0.12 {
        let (symbol, first) = match kind {
            Fines::Silt => (format!("{letter}M"), "silty"),
            Fines::Clay => (format!("{letter}C"), "clayey"),
            Fines::SiltyClay => (format!("{letter}C-{letter}M"), "silty, clayey"),
        };
        let mut name = format!("{first} {noun}");
        match (organic, more) {
            (true, true) => name += &format!(" with organic fines and {other_name}"),
            (true, false) => name += " with organic fines",
            (false, true) => name += &format!(" with {other_name}"),
            (false, false) => {}
        }
        return Ok(Unified { symbol, name });
    }
    let shape = parts.shape.ok_or_else(|| {
        invalid(
            "the grading does not reach the size that 10 % is finer than, and with 12 % of fines or less the group depends on it; add a finer reading, from a hydrometer if need be.",
        )
    })?;
    let well = shape.uniformity >= least && (1.0..=3.0).contains(&shape.curvature);
    let (grade, first) = if well {
        ('W', "well graded")
    } else {
        ('P', "poorly graded")
    };
    let mut symbol = format!("{letter}{grade}");
    let mut name = format!("{first} {noun}");
    if parts.fines >= 0.05 {
        let (second, with) = match kind {
            Fines::Silt => ('M', "silt"),
            Fines::Clay => ('C', "clay"),
            Fines::SiltyClay => ('C', "silty clay"),
        };
        symbol += &format!("-{letter}{second}");
        name += &format!(" with {with}");
        if more {
            name += &format!(" and {other_name}");
        }
    } else if more {
        name += &format!(" with {other_name}");
    }
    Ok(Unified { symbol, name })
}

fn fine_soil(parts: &Proportions, kind: Fines, high: bool, organic: bool) -> Unified {
    let (symbol, noun) = match (organic, high, kind) {
        (true, true, Fines::Silt) => ("OH", "organic silt"),
        (true, true, _) => ("OH", "organic clay"),
        (true, false, Fines::Silt) => ("OL", "organic silt"),
        (true, false, _) => ("OL", "organic clay"),
        (false, true, Fines::Silt) => ("MH", "elastic silt"),
        (false, true, _) => ("CH", "fat clay"),
        (false, false, Fines::Silt) => ("ML", "silt"),
        (false, false, Fines::Clay) => ("CL", "lean clay"),
        (false, false, Fines::SiltyClay) => ("CL-ML", "silty clay"),
    };
    let sandy = parts.sand >= parts.gravel;
    let (first, second, less, less_name) = if sandy {
        ("sandy", "sand", parts.gravel, "gravel")
    } else {
        ("gravelly", "gravel", parts.sand, "sand")
    };
    let coarse = parts.sand + parts.gravel;
    let name = if coarse < 0.15 {
        noun.to_owned()
    } else if coarse < 0.3 {
        format!("{noun} with {second}")
    } else if less < 0.15 {
        format!("{first} {noun}")
    } else {
        format!("{first} {noun} with {less_name}")
    };
    Unified {
        symbol: symbol.to_owned(),
        name,
    }
}

/// Group of AASHTO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aashto {
    /// From `A-1-a` to `A-7-6`.
    pub group: &'static str,
    /// Group index: 0 for a good subgrade, 20 or more for a very poor one.
    pub index: u32,
}

/// Group of AASHTO, the first of its table that fits, and its group index.
///
/// Percentages are rounded to whole numbers first, as its table and index take them.
///
/// # Errors
/// As [`unified`], but it does not need the 10 % size.
pub fn aashto(grading: &Grading, limits: Option<Limits>) -> EResult<Aashto> {
    if let Some(limits) = limits {
        limits.check()?;
    }
    let grading = grading.without_cobbles()?;
    // A half is rounded up also when the product with 100 falls a rounding short of it.
    let whole = |value: Real| (100.0 * value + 1e-9).round();
    let fines = whole(grading.finer(FINES)?);
    let [ten, forty] = MIDDLE;
    let (ten, forty) = (whole(grading.finer(ten)?), whole(grading.finer(forty)?));
    let (liquid, index) = limits.map_or((0.0, 0.0), |l| {
        let liquid = whole(l.liquid);
        (liquid, liquid - whole(l.plastic))
    });
    let (high, plastic) = (liquid > 40.0, index > 10.0);
    let group = if ten <= 50.0 && forty <= 30.0 && fines <= 15.0 && index <= 6.0 {
        "A-1-a"
    } else if forty <= 50.0 && fines <= 25.0 && index <= 6.0 {
        "A-1-b"
    } else if forty > 50.0 && fines <= 10.0 && index == 0.0 {
        "A-3"
    } else {
        match (fines <= 35.0, high, plastic) {
            (true, false, false) => "A-2-4",
            (true, true, false) => "A-2-5",
            (true, false, true) => "A-2-6",
            (true, true, true) => "A-2-7",
            (false, false, false) => "A-4",
            (false, true, false) => "A-5",
            (false, false, true) => "A-6",
            (false, true, true) if index <= liquid - 30.0 => "A-7-5",
            (false, true, true) => "A-7-6",
        }
    };
    let plastic_part = 0.01 * (fines - 15.0) * (index - 10.0);
    let found = match group {
        "A-1-a" | "A-1-b" | "A-3" | "A-2-4" | "A-2-5" => 0.0,
        "A-2-6" | "A-2-7" => plastic_part,
        _ => (fines - 35.0) * (0.2 + 0.005 * (liquid - 40.0)) + plastic_part,
    };
    let found = finite(found, "group index")?;
    Ok(Aashto {
        group,
        index: (found + 1e-9).round().max(0.0) as u32,
    })
}
