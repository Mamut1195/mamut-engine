//! Groups of bolts and welds.
//!
//! [`Elastic`] shares any action among springs by their stiffness, in the plane and out of it,
//! and gives the stiffness of the group. [`Ultimate`] gives the strength in the plane with the
//! load-deformation curve of each connector: the group turns about an instantaneous center
//! until one connector reaches its limit. For bolts that a plate presses against a support,
//! out of the plane, see [`crate::contact`].

mod curve;
mod elastic;
mod strength;
mod ultimate;

pub use curve::{ByAngle, Exponential, Polyline, Response};
pub use elastic::{Elastic, ElasticState, Stiffness};
pub use strength::{weld_peak, weld_used, BoltStrength, Slip};
pub use ultimate::{Ultimate, UltimateState};
