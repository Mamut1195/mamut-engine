//! Conductor and the weather on it.
use crate::catenary::Cable;
use crate::vector::Vector;
use crate::{finite, not_negative, positive};
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Bare conductor or ground wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conductor {
    /// Axial stiffness, N.
    pub ea: Real,
    /// Weight per length, N/m.
    pub weight: Real,
    /// Outer diameter, m.
    pub diameter: Real,
    /// Coefficient of thermal expansion, 1/K.
    pub expansion: Real,
}

/// Weather on a conductor, and what it has stretched for good.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    /// Temperature of the conductor, °C or K, always in the same scale.
    pub temperature: Real,
    /// Radial thickness of ice, m.
    pub ice_thickness: Real,
    /// Weight of ice per volume, N/m³.
    pub ice_weight: Real,
    /// Force of the wind per area projected by the conductor with its ice, Pa, with the drag
    /// included. Positive toward the left of someone who walks along the span.
    pub wind_pressure: Real,
    /// Permanent elongation since stringing, m/m, as of creep.
    pub permanent_strain: Real,
}

impl Conductor {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.ea, "Axial stiffness of the conductor (N)")?;
        positive(self.weight, "Weight of the conductor (N/m)")?;
        positive(self.diameter, "Diameter of the conductor (m)")?;
        not_negative(self.expansion, "Thermal expansion of the conductor (1/K)")?;
        Ok(())
    }

    /// Vertical and transverse load per length, N/m: weight with ice, and wind.
    pub fn loads(&self, weather: &Weather) -> EResult<[Real; 2]> {
        self.check()?;
        let ice = not_negative(weather.ice_thickness, "Thickness of ice (m)")?;
        not_negative(weather.ice_weight, "Weight of ice (N/m³)")?;
        finite(weather.wind_pressure, "Pressure of the wind (Pa)")?;
        let ring = PI * ice * (self.diameter + ice);
        Ok([
            self.weight + weather.ice_weight * ring,
            weather.wind_pressure * (self.diameter + 2.0 * ice),
        ])
    }

    /// Cable whose length without force is `length` at temperature zero and without permanent
    /// elongation, in this weather. `left` is the horizontal unit vector across the span.
    pub(super) fn cable(&self, length: Real, weather: &Weather, left: Vector) -> EResult<Cable> {
        let [down, side] = self.loads(weather)?;
        let load = [side * left[0], side * left[1], -down];
        Cable::new(length, self.ea, load)?.elongated(self.free_strain(weather)?)
    }

    /// Length without force, at temperature zero and without permanent elongation, of the
    /// conductor that in this weather has the horizontal `tension` between ends `chord` apart.
    /// `along` and `left` are the horizontal unit vectors of the span.
    pub(super) fn length_for(
        &self,
        chord: Vector,
        weather: &Weather,
        [along, left]: [Vector; 2],
        tension: Real,
    ) -> EResult<Real> {
        let [down, side] = self.loads(weather)?;
        let strain = self.free_strain(weather)?;
        let factor = positive(1.0 + strain, "One plus the free strain of the conductor")?;
        // The load is per length at temperature zero.
        let load = [side * left[0], side * left[1], -down].map(|v| v / factor);
        let cable = Cable::from_tension(chord, self.ea, load, along, tension)?;
        Ok(cable.unstressed_length() / factor)
    }

    /// Strain without force from temperature zero.
    fn free_strain(&self, weather: &Weather) -> EResult<Real> {
        finite(weather.temperature, "Temperature of the conductor")?;
        finite(weather.permanent_strain, "Permanent elongation")?;
        let hot = 1.0 + self.expansion * weather.temperature;
        Ok(hot * (1.0 + weather.permanent_strain) - 1.0)
    }
}
