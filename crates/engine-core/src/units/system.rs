//! Compound units and consistent unit systems for model boundaries.
//!
//! This is the only catalog: the Rust and Python libraries take their factors from here.
//!
//! ```
//! use engine_core::units::{Dimension, UnitExpression, UnitSystem};
//! let system = UnitSystem::KilonewtonMeter;
//! assert_eq!(system.read("200 GPa", Dimension::STRESS)?, 200e6); // kPa
//! assert_eq!(system.symbol(Dimension::DENSITY), "t/m³");
//! assert!(system.read("200 kN", Dimension::STRESS).is_err());
//! let (from, to) = (UnitExpression::parse("ft")?, UnitExpression::parse("in")?);
//! assert_eq!(from.convert(10.0, to)?, 120.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::DEGREE_TO_RADIAN;
use crate::{EResult, EngineError, Real};

/// Exponents of force, length, time, temperature, and angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimension {
    force: i32,
    length: i32,
    time: i32,
    temperature: i32,
    angle: i32,
}

impl Dimension {
    const fn new(force: i32, length: i32, time: i32) -> Self {
        Self {
            force,
            length,
            time,
            temperature: 0,
            angle: 0,
        }
    }
    const fn thermal(length: i32, temperature: i32) -> Self {
        Self {
            temperature,
            ..Self::new(0, length, 0)
        }
    }
    const fn angular(force: i32, length: i32, angle: i32) -> Self {
        Self {
            angle,
            ..Self::new(force, length, 0)
        }
    }

    /// Without dimension.
    pub const NONE: Self = Self::new(0, 0, 0);
    /// Length.
    pub const LENGTH: Self = Self::new(0, 1, 0);
    /// Area.
    pub const AREA: Self = Self::new(0, 2, 0);
    /// Second moment of area and torsion constant.
    pub const INERTIA: Self = Self::new(0, 4, 0);
    /// Warping constant of a section.
    pub const WARPING: Self = Self::new(0, 6, 0);
    /// Force, and moment per width of a shell.
    pub const FORCE: Self = Self::new(1, 0, 0);
    /// Moment of a force.
    pub const MOMENT: Self = Self::new(1, 1, 0);
    /// Stress, pressure, elastic modulus, and force per area.
    pub const STRESS: Self = Self::new(1, -2, 0);
    /// Force per length, and stiffness of a translational spring.
    pub const FORCE_PER_LENGTH: Self = Self::new(1, -1, 0);
    /// Stiffness of a rotational spring.
    pub const ROTATIONAL_STIFFNESS: Self = Self::angular(1, 1, -1);
    /// Mass.
    pub const MASS: Self = Self::new(1, -1, 2);
    /// Rotational mass.
    pub const ROTATIONAL_MASS: Self = Self::new(1, 1, 2);
    /// Weight per volume.
    pub const UNIT_WEIGHT: Self = Self::new(1, -3, 0);
    /// Mass per volume.
    pub const DENSITY: Self = Self::new(1, -4, 2);
    /// Acceleration.
    pub const ACCELERATION: Self = Self::new(0, 1, -2);
    /// Time.
    pub const TIME: Self = Self::new(0, 0, 1);
    /// Angle.
    pub const ANGLE: Self = Self::angular(0, 0, 1);
    /// Change of temperature.
    pub const TEMPERATURE: Self = Self::thermal(0, 1);
    /// Change of temperature per length.
    pub const TEMPERATURE_GRADIENT: Self = Self::thermal(-1, 1);
    /// Coefficient of thermal expansion.
    pub const EXPANSION: Self = Self::thermal(0, -1);

    /// Quantity with this name in [`QUANTITIES`].
    pub fn named(name: &str) -> Option<Self> {
        QUANTITIES.iter().find(|q| q.0 == name).map(|q| q.1)
    }

    fn name(self) -> &'static str {
        QUANTITIES
            .iter()
            .find(|q| q.1 == self)
            .map_or("value", |q| q.0)
    }

    fn plus(self, other: Self, times: i32) -> Self {
        Self {
            force: self.force + times * other.force,
            length: self.length + times * other.length,
            time: self.time + times * other.time,
            temperature: self.temperature + times * other.temperature,
            angle: self.angle + times * other.angle,
        }
    }
}

/// Names of the quantities of a model.
pub const QUANTITIES: [(&str, Dimension); 19] = [
    ("length", Dimension::LENGTH),
    ("area", Dimension::AREA),
    ("inertia", Dimension::INERTIA),
    ("force", Dimension::FORCE),
    ("moment", Dimension::MOMENT),
    ("stress", Dimension::STRESS),
    ("force_per_length", Dimension::FORCE_PER_LENGTH),
    ("rotational_stiffness", Dimension::ROTATIONAL_STIFFNESS),
    ("mass", Dimension::MASS),
    ("rotational_mass", Dimension::ROTATIONAL_MASS),
    ("density", Dimension::DENSITY),
    ("acceleration", Dimension::ACCELERATION),
    ("time", Dimension::TIME),
    ("angle", Dimension::ANGLE),
    ("temperature", Dimension::TEMPERATURE),
    ("temperature_gradient", Dimension::TEMPERATURE_GRADIENT),
    ("expansion", Dimension::EXPANSION),
    ("unit_weight", Dimension::UNIT_WEIGHT),
    ("warping", Dimension::WARPING),
];

/// Unit written as a product, such as `kN/m²`, with its exact ratio to SI.
///
/// The numerator and the denominator are kept apart so that decimal units round once:
/// `400 cm` is exactly `4 m`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitExpression {
    dimension: Dimension,
    numerator: Real,
    denominator: Real,
}

const fn unit(dimension: Dimension, numerator: Real, denominator: Real) -> UnitExpression {
    UnitExpression {
        dimension,
        numerator,
        denominator,
    }
}

const INCH: UnitExpression = unit(Dimension::LENGTH, 127.0, 5000.0);
const KIP: UnitExpression = unit(Dimension::FORCE, 44_482_216_152_605.0, 1e10);
const TONNE_FORCE: UnitExpression = unit(Dimension::FORCE, 980_665.0, 100.0);
const PSI: Real = 44_482_216_152_605.0 * 25e6;

// kgf, lbf, and in are exact by definition: 9.80665 N, 4.4482216152605 N, and 0.0254 m.
const ATOMS: [(&str, UnitExpression); 35] = [
    ("1", unit(Dimension::NONE, 1.0, 1.0)),
    ("m", unit(Dimension::LENGTH, 1.0, 1.0)),
    ("cm", unit(Dimension::LENGTH, 1.0, 100.0)),
    ("mm", unit(Dimension::LENGTH, 1.0, 1000.0)),
    ("in", INCH),
    ("ft", unit(Dimension::LENGTH, 381.0, 1250.0)),
    ("N", unit(Dimension::FORCE, 1.0, 1.0)),
    ("kN", unit(Dimension::FORCE, 1e3, 1.0)),
    ("MN", unit(Dimension::FORCE, 1e6, 1.0)),
    ("kgf", unit(Dimension::FORCE, 980_665.0, 1e5)),
    ("tonf", TONNE_FORCE),
    ("lbf", unit(Dimension::FORCE, 44_482_216_152_605.0, 1e13)),
    ("kip", KIP),
    ("Nm", unit(Dimension::MOMENT, 1.0, 1.0)),
    ("kNm", unit(Dimension::MOMENT, 1e3, 1.0)),
    ("MNm", unit(Dimension::MOMENT, 1e6, 1.0)),
    ("Pa", unit(Dimension::STRESS, 1.0, 1.0)),
    ("kPa", unit(Dimension::STRESS, 1e3, 1.0)),
    ("MPa", unit(Dimension::STRESS, 1e6, 1.0)),
    ("GPa", unit(Dimension::STRESS, 1e9, 1.0)),
    ("psi", unit(Dimension::STRESS, PSI, 16_129.0 * 1e13)),
    ("ksi", unit(Dimension::STRESS, PSI, 16_129.0 * 1e10)),
    ("kg", unit(Dimension::MASS, 1.0, 1.0)),
    ("t", unit(Dimension::MASS, 1e3, 1.0)),
    ("s", unit(Dimension::TIME, 1.0, 1.0)),
    ("rad", unit(Dimension::ANGLE, 1.0, 1.0)),
    ("deg", unit(Dimension::ANGLE, DEGREE_TO_RADIAN, 1.0)),
    ("°", unit(Dimension::ANGLE, DEGREE_TO_RADIAN, 1.0)),
    ("K", unit(Dimension::TEMPERATURE, 1.0, 1.0)),
    ("°C", unit(Dimension::TEMPERATURE, 1.0, 1.0)),
    ("degC", unit(Dimension::TEMPERATURE, 1.0, 1.0)),
    ("°F", unit(Dimension::TEMPERATURE, 5.0, 9.0)),
    ("degF", unit(Dimension::TEMPERATURE, 5.0, 9.0)),
    (
        "kip-in",
        unit(Dimension::MOMENT, 44_482_216_152_605.0 * 127.0, 5e13),
    ),
    (
        "kip-ft",
        unit(Dimension::MOMENT, 44_482_216_152_605.0 * 381.0, 1.25e13),
    ),
];

fn unknown(message: String) -> EngineError {
    EngineError::new("ENG-E-0001", message)
}

fn finite(value: Real) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            "A quantity with units is not a finite number.",
        ))
    }
}

fn atom(text: &str) -> Option<UnitExpression> {
    ATOMS.iter().find(|a| a.0 == text).map(|a| a.1)
}

/// One factor of a product: `m`, `m2`, `m^2`, `m²`, or `s^-2`.
fn factor(text: &str) -> Option<(UnitExpression, i32)> {
    if let Some(found) = atom(text) {
        return Some((found, 1));
    }
    let digit = text.chars().next_back()?;
    let power = match digit {
        '²' => 2,
        '³' => 3,
        '⁴' => 4,
        _ => i32::try_from(digit.to_digit(10)?).ok()?,
    };
    let base = text.strip_suffix(digit)?;
    let (base, sign) = match base.strip_suffix("^-") {
        Some(base) => (base, -1),
        None => (base.strip_suffix('^').unwrap_or(base), 1),
    };
    Some((atom(base)?, sign * power))
}

impl UnitExpression {
    /// Reads a unit such as `kN`, `kN·m`, `kgf/cm2`, or `t/m³`, with case sensitivity.
    ///
    /// Products use `·`, `*`, or `.`; `/` divides by the next factor only. `tonf` is the
    /// metric tonne-force; `kg` and `t` are masses. `°C` and `°F` are changes of temperature.
    ///
    /// # Errors
    ///
    /// Returns `ENG-E-0001` if a factor is not recognized.
    pub fn parse(text: &str) -> EResult<Self> {
        let fail = || unknown(format!("The specified unit is not recognized: «{text}»."));
        let mut result = unit(Dimension::NONE, 1.0, 1.0);
        let mut rest = text.trim();
        // «1.2e-5 /K» leaves «/K».
        let mut sign = 1;
        if let Some(divided) = rest.strip_prefix('/') {
            (rest, sign) = (divided, -1);
        }
        loop {
            let end = rest.find(['·', '*', '.', '/']).unwrap_or(rest.len());
            let (next, tail) = rest.split_at(end);
            let (base, power) = factor(next.trim()).ok_or_else(fail)?;
            result = result.times(base, sign * power);
            let Some(separator) = tail.chars().next() else {
                break;
            };
            sign = if separator == '/' { -1 } else { 1 };
            rest = &tail[separator.len_utf8()..];
        }
        let ratio = result.numerator / result.denominator;
        if ratio.is_finite() && ratio > 0.0 {
            Ok(result)
        } else {
            Err(fail())
        }
    }

    fn times(mut self, base: Self, power: i32) -> Self {
        for _ in 0..power.unsigned_abs() {
            if power > 0 {
                self.numerator *= base.numerator;
                self.denominator *= base.denominator;
            } else {
                self.numerator *= base.denominator;
                self.denominator *= base.numerator;
            }
        }
        self.dimension = self.dimension.plus(base.dimension, power);
        self
    }

    /// Quantity of the unit.
    pub fn dimension(self) -> Dimension {
        self.dimension
    }

    /// Numerator and denominator of the unit in SI.
    pub fn ratio(self) -> (Real, Real) {
        (self.numerator, self.denominator)
    }

    /// Value in SI. The caller validates that it is finite.
    pub fn to_si(self, value: Real) -> Real {
        value * self.numerator / self.denominator
    }

    /// SI value in this unit. The caller validates that it is finite.
    pub fn from_si(self, value: Real) -> Real {
        value * self.denominator / self.numerator
    }

    /// Converts a value to another unit of the same quantity.
    ///
    /// # Errors
    ///
    /// Returns `ENG-E-0010` if the quantities differ and `ENG-E-0008` if a value is not
    /// finite.
    pub fn convert(self, value: Real, to: Self) -> EResult<Real> {
        if self.dimension != to.dimension {
            return Err(EngineError::new(
                "ENG-E-0010",
                format!(
                    "The units measure different quantities: {} and {}.",
                    UnitSystem::Si.symbol(self.dimension),
                    UnitSystem::Si.symbol(to.dimension)
                ),
            ));
        }
        let numerator = self.numerator * to.denominator;
        finite(finite(value)? * numerator / (self.denominator * to.numerator))
    }
}

/// Unit systems in which force = mass × length / s² without extra factors.
///
/// Time is in s, angles in rad, and changes of temperature in K in all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnitSystem {
    /// N, m, Pa, and kg.
    #[default]
    Si,
    /// kN, m, kPa, and t.
    KilonewtonMeter,
    /// N, mm, MPa, and t.
    NewtonMillimeter,
    /// Metric tonf, m, tonf/m², and tonf·s²/m.
    TonneForceMeter,
    /// kip, in, ksi, and kip·s²/in.
    KipInch,
}

impl UnitSystem {
    /// Every system.
    pub const ALL: [Self; 5] = [
        Self::Si,
        Self::KilonewtonMeter,
        Self::NewtonMillimeter,
        Self::TonneForceMeter,
        Self::KipInch,
    ];

    /// `SI`, `kN-m`, `N-mm`, `tonf-m`, or `kip-in`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Si => "SI",
            Self::KilonewtonMeter => "kN-m",
            Self::NewtonMillimeter => "N-mm",
            Self::TonneForceMeter => "tonf-m",
            Self::KipInch => "kip-in",
        }
    }

    /// Finds a system by its exact name.
    ///
    /// # Errors
    ///
    /// Returns `ENG-E-0001`, with the list of names, for any other text.
    pub fn parse(name: &str) -> EResult<Self> {
        Self::ALL
            .into_iter()
            .find(|system| system.name() == name)
            .ok_or_else(|| {
                let names = Self::ALL.map(Self::name).join(", ");
                unknown(format!(
                    "Unknown unit system «{name}»; use one of: {names}."
                ))
            })
    }

    /// Symbols of force, length, stress, and mass; the last two only if they have their own.
    const fn symbols(self) -> [&'static str; 4] {
        match self {
            Self::Si => ["N", "m", "Pa", "kg"],
            Self::KilonewtonMeter => ["kN", "m", "kPa", "t"],
            Self::NewtonMillimeter => ["N", "mm", "MPa", "t"],
            Self::TonneForceMeter => ["tonf", "m", "", ""],
            Self::KipInch => ["kip", "in", "ksi", ""],
        }
    }

    /// Unit of a quantity in this system.
    pub fn unit(self, dimension: Dimension) -> UnitExpression {
        let one = unit(Dimension::NONE, 1.0, 1.0);
        let millimeter = unit(Dimension::LENGTH, 1.0, 1000.0);
        let (force, length) = match self {
            Self::Si => (one, one),
            Self::KilonewtonMeter => (unit(Dimension::FORCE, 1e3, 1.0), one),
            Self::NewtonMillimeter => (one, millimeter),
            Self::TonneForceMeter => (TONNE_FORCE, one),
            Self::KipInch => (KIP, INCH),
        };
        UnitExpression {
            dimension,
            ..one
                .times(force, dimension.force)
                .times(length, dimension.length)
        }
    }

    /// Symbol of the unit of a quantity, which [`UnitExpression::parse`] reads.
    pub fn symbol(self, dimension: Dimension) -> String {
        let [force, length, stress, mass] = self.symbols();
        let Dimension {
            force: f,
            length: l,
            time: t,
            ..
        } = dimension;
        let mechanical = if dimension == Dimension::STRESS && !stress.is_empty() {
            [(stress, 1), ("", 0), ("", 0)]
        } else if (f, t) == (1, 2) && !mass.is_empty() {
            [(mass, 1), (length, l + 1), ("", 0)]
        } else {
            [(force, f), ("s", t), (length, l)]
        };
        let (mut above, mut below) = (vec![], String::new());
        let thermal = [("K", dimension.temperature), ("rad", dimension.angle)];
        for (symbol, power) in mechanical.into_iter().chain(thermal) {
            let mark = match power.unsigned_abs() {
                0 => continue,
                1 => String::new(),
                2 => "²".into(),
                3 => "³".into(),
                4 => "⁴".into(),
                other => format!("^{other}"),
            };
            if power > 0 {
                above.push(format!("{symbol}{mark}"));
            } else {
                below.push_str(&format!("/{symbol}{mark}"));
            }
        }
        if above.is_empty() {
            above.push("1".into());
        }
        above.join("·") + &below
    }

    /// Reads a value with its unit, such as `200 GPa`, and returns it in this system.
    ///
    /// # Errors
    ///
    /// Returns `ENG-E-0001` if the number or the unit is missing or not recognized,
    /// `ENG-E-0010` if the unit measures another quantity, and `ENG-E-0008` if the value
    /// is not finite.
    pub fn read(self, text: &str, expected: Dimension) -> EResult<Real> {
        let example = self.symbol(expected);
        let trimmed = text.trim();
        let (number, written) = split(trimmed);
        let value: Real = number.parse().map_err(|_| {
            unknown(format!(
                "«{text}» does not start with a number; write it as «1.5 {example}»."
            ))
        })?;
        if written.trim().is_empty() {
            return Err(unknown(format!(
                "«{text}» has no unit; write it as «{trimmed} {example}», or pass a number."
            )));
        }
        let found = UnitExpression::parse(written)?;
        if found.dimension != expected {
            // Per unit of acceleration, a mass is a force.
            let hint = if found.dimension.plus(Dimension::ACCELERATION, 1) == expected {
                " kg and t are masses; for a force, use kgf or tonf."
            } else if expected.plus(Dimension::ACCELERATION, 1) == found.dimension {
                " It is a weight, and a mass is needed: 1 kgf weighs 1 kg."
            } else {
                ""
            };
            return Err(EngineError::new(
                "ENG-E-0010",
                format!(
                    "«{text}» is not valid for {}: use a unit compatible with {example}.{hint}",
                    expected.name()
                ),
            ));
        }
        found.convert(value, self.unit(expected))
    }
}

/// Splits after the decimal number at the start: `-1.5e3kN` gives `-1.5e3` and `kN`.
fn split(text: &str) -> (&str, &str) {
    let bytes = text.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let signed = |at: usize| at + usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
    let mut end = digits(signed(0));
    if bytes.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let start = signed(end + 1);
        let exponent = digits(start);
        if exponent > start {
            end = exponent;
        }
    }
    text.split_at(end)
}

#[cfg(test)]
mod tests {
    use super::super::Unit;
    use super::*;

    fn read(system: UnitSystem, text: &str, quantity: Dimension) -> Real {
        system.read(text, quantity).unwrap()
    }

    #[test]
    fn systems_are_consistent_and_their_symbols_read_back() {
        for system in UnitSystem::ALL {
            assert_eq!(UnitSystem::parse(system.name()).unwrap(), system);
            for (name, dimension) in QUANTITIES {
                assert_eq!(Dimension::named(name), Some(dimension));
                let (symbol, own) = (system.symbol(dimension), system.unit(dimension));
                let written = UnitExpression::parse(&symbol).unwrap();
                assert_eq!(written.dimension(), dimension, "{symbol}");
                assert!((written.to_si(1.0) / own.to_si(1.0) - 1.0).abs() < 1e-15);
            }
        }
        let symbols = |d| UnitSystem::ALL.map(|s| s.symbol(d));
        assert_eq!(
            symbols(Dimension::STRESS),
            ["Pa", "kPa", "MPa", "tonf/m²", "ksi"]
        );
        assert_eq!(
            symbols(Dimension::MASS),
            ["kg", "t", "t", "tonf·s²/m", "kip·s²/in"]
        );
        assert_eq!(
            symbols(Dimension::DENSITY),
            ["kg/m³", "t/m³", "t/mm³", "tonf·s²/m⁴", "kip·s²/in⁴"]
        );
    }

    #[test]
    fn known_equivalences() {
        use UnitSystem::{KipInch, NewtonMillimeter, Si};
        for (system, text, quantity, expected) in [
            // Decimal units round once: these are exact.
            (Si, "400 cm", Dimension::LENGTH, 4.0),
            (Si, "8000cm4", Dimension::INERTIA, 8e-5),
            (Si, "8e7 mm^4", Dimension::INERTIA, 8e-5),
            (Si, "-12 kN", Dimension::FORCE, -12e3),
            (Si, "1.2e-5 1/°C", Dimension::EXPANSION, 1.2e-5),
            (Si, "1.2e-5 /K", Dimension::EXPANSION, 1.2e-5),
            (Si, "36 degF", Dimension::TEMPERATURE, 20.0),
            (Si, "2.4 t/m3", Dimension::DENSITY, 2400.0),
            (Si, "5 kN.m/rad", Dimension::ROTATIONAL_STIFFNESS, 5e3),
            (Si, "981 cm*s^-2", Dimension::ACCELERATION, 9.81),
            (NewtonMillimeter, "200 GPa", Dimension::STRESS, 200e3),
            (NewtonMillimeter, "3 kN·m", Dimension::MOMENT, 3e6),
            (NewtonMillimeter, "7850 kg/m³", Dimension::DENSITY, 7.85e-9),
            (KipInch, "10 ft", Dimension::LENGTH, 120.0),
            (KipInch, "3 kip-ft", Dimension::MOMENT, 36.0),
            (KipInch, "50 ksi", Dimension::STRESS, 50.0),
        ] {
            let actual = read(system, text, quantity);
            assert!(
                (actual / expected - 1.0).abs() < 1e-15,
                "{text}: {actual} != {expected}"
            );
        }
        assert_eq!(read(Si, "400 cm", Dimension::LENGTH), 4.0);
        assert_eq!(read(Si, "8000 cm4", Dimension::INERTIA), 8e-5);
        // Published to 7 digits: 1 kgf/cm² = 98.0665 kPa and 1 ksi = 6.894757 MPa.
        assert_eq!(read(Si, "1 kgf/cm2", Dimension::STRESS), 98_066.5);
        assert!((read(Si, "1 ksi", Dimension::STRESS) / 6.894_757e6 - 1.0).abs() < 1e-7);
        assert!((read(Si, "1000 psi", Dimension::STRESS) / 6.894_757e6 - 1.0).abs() < 1e-7);
    }

    #[test]
    fn agrees_with_the_simple_units() {
        for name in [
            "m", "cm", "mm", "N", "kN", "MN", "N·m", "kNm", "MN*m", "Pa", "kPa", "MPa", "GPa",
            "rad", "deg", "1",
        ] {
            let simple = super::super::to_si(3.0, Unit::parse(name).unwrap());
            let compound = UnitExpression::parse(name).unwrap().to_si(3.0);
            assert!((simple / compound - 1.0).abs() < 1e-15, "{name}");
        }
    }

    #[test]
    fn wrong_texts_say_what_is_missing() {
        for (text, quantity, code, part) in [
            ("200", Dimension::STRESS, "ENG-E-0001", "no unit"),
            ("GPa", Dimension::STRESS, "ENG-E-0001", "number"),
            ("", Dimension::STRESS, "ENG-E-0001", "number"),
            ("nan m", Dimension::LENGTH, "ENG-E-0001", "number"),
            ("3,5 m", Dimension::LENGTH, "ENG-E-0001", ",5 m"),
            ("5 ton", Dimension::FORCE, "ENG-E-0001", "ton"),
            ("5 kn", Dimension::FORCE, "ENG-E-0001", "kn"),
            (
                "5 kN//m",
                Dimension::FORCE_PER_LENGTH,
                "ENG-E-0001",
                "kN//m",
            ),
            ("1e999 m", Dimension::LENGTH, "ENG-E-0008", "finite"),
            ("200 kN", Dimension::STRESS, "ENG-E-0010", "stress"),
            ("5 mm", Dimension::ANGLE, "ENG-E-0010", "rad"),
            ("2.1e6 kg/cm2", Dimension::STRESS, "ENG-E-0010", "kgf"),
            ("24 kN/m3", Dimension::DENSITY, "ENG-E-0010", "weight"),
        ] {
            let error = UnitSystem::Si.read(text, quantity).unwrap_err();
            assert_eq!(error.code, code, "{text}: {}", error.message);
            assert!(error.message.contains(part), "{}", error.message);
        }
        assert!(UnitSystem::parse("kN,m")
            .unwrap_err()
            .message
            .contains("tonf-m"));
    }
}
