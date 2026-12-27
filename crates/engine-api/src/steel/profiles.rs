//! Profiles from their dimensions, with the values that a table changes.
use super::{invalid, Shape};
use crate::extensions::{nonempty, optional};
use crate::foundations::positive;
use crate::input::Object;
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_design::steel::{Flange, Plate, Profile, Properties};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfileInput {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    shape: Object<ShapeInput>,
    #[serde(default, deserialize_with = "optional")]
    properties: Option<Object<Table>>,
    #[serde(default, deserialize_with = "optional")]
    shear_areas: Option<[f64; 2]>,
    /// Of each flat wall, for the limits of the rules, m.
    #[serde(default)]
    wall_widths: Vec<f64>,
    /// Asks for the areas that deform in shear.
    #[serde(default)]
    elastic_shear_areas: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ShapeInput {
    ISection {
        height: f64,
        flange_width: f64,
        flange_thickness: f64,
        #[serde(default, deserialize_with = "optional")]
        bottom_width: Option<f64>,
        #[serde(default, deserialize_with = "optional")]
        bottom_thickness: Option<f64>,
        web_thickness: f64,
        #[serde(default)]
        fillet: f64,
    },
    Channel {
        height: f64,
        flange_width: f64,
        flange_thickness: f64,
        web_thickness: f64,
        #[serde(default)]
        fillet: f64,
    },
    Tee {
        height: f64,
        flange_width: f64,
        flange_thickness: f64,
        web_thickness: f64,
        #[serde(default)]
        fillet: f64,
    },
    Angle {
        height: f64,
        width: f64,
        thickness: f64,
        #[serde(default)]
        fillet: f64,
    },
    Box {
        height: f64,
        width: f64,
        web_thickness: f64,
        flange_thickness: f64,
    },
    Tube {
        diameter: f64,
        thickness: f64,
    },
    /// Solid.
    Rectangle {
        height: f64,
        width: f64,
    },
    Plates {
        plates: Vec<Object<PlateInput>>,
    },
    Bent {
        points: Vec<[f64; 2]>,
        thickness: f64,
        /// To the middle of the thickness.
        #[serde(default)]
        radius: f64,
        #[serde(default)]
        closed: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlateInput {
    from: [f64; 2],
    to: [f64; 2],
    thickness: f64,
}

/// Values of a table, instead of those of the shape.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
#[derive(Default)]
struct Table {
    #[serde(deserialize_with = "optional")]
    area: Option<f64>,
    #[serde(deserialize_with = "optional")]
    iy: Option<f64>,
    #[serde(deserialize_with = "optional")]
    iz: Option<f64>,
    #[serde(deserialize_with = "optional")]
    torsion: Option<f64>,
    #[serde(deserialize_with = "optional")]
    warping: Option<f64>,
    /// About the strong and the weak axis, as those below.
    #[serde(deserialize_with = "optional")]
    elastic_moduli: Option<[f64; 2]>,
    #[serde(deserialize_with = "optional")]
    plastic_moduli: Option<[f64; 2]>,
}

impl ShapeInput {
    fn build(&self) -> EResult<Profile> {
        let flange = |width: f64, thickness: f64| Flange { width, thickness };
        match self {
            Self::ISection {
                height,
                flange_width,
                flange_thickness,
                bottom_width,
                bottom_thickness,
                web_thickness,
                fillet,
            } => Profile::i_section(
                *height,
                flange(*flange_width, *flange_thickness),
                flange(
                    bottom_width.unwrap_or(*flange_width),
                    bottom_thickness.unwrap_or(*flange_thickness),
                ),
                *web_thickness,
                *fillet,
            ),
            Self::Channel {
                height,
                flange_width,
                flange_thickness,
                web_thickness,
                fillet,
            } => Profile::channel(
                *height,
                flange(*flange_width, *flange_thickness),
                *web_thickness,
                *fillet,
            ),
            Self::Tee {
                height,
                flange_width,
                flange_thickness,
                web_thickness,
                fillet,
            } => Profile::tee(
                *height,
                flange(*flange_width, *flange_thickness),
                *web_thickness,
                *fillet,
            ),
            Self::Angle {
                height,
                width,
                thickness,
                fillet,
            } => Profile::angle(*height, *width, *thickness, *fillet),
            Self::Box {
                height,
                width,
                web_thickness,
                flange_thickness,
            } => Profile::box_section(*height, *width, *web_thickness, *flange_thickness),
            Self::Tube {
                diameter,
                thickness,
            } => Profile::tube(*diameter, *thickness),
            Self::Rectangle { height, width } => Profile::rectangle(*height, *width),
            Self::Plates { plates } => {
                let plate = |Object(p): &Object<PlateInput>| Plate {
                    from: p.from,
                    to: p.to,
                    thickness: p.thickness,
                };
                Profile::plates(&plates.iter().map(plate).collect::<Vec<_>>())
            }
            Self::Bent {
                points,
                thickness,
                radius,
                closed,
            } => Profile::bent(points, *thickness, *radius, *closed),
        }
    }
}

impl ShapeInput {
    /// Values of a section of `frame3d.euler_elastic`, from the centroid and along y and z.
    pub fn section_values(&self) -> EResult<[(&'static str, f64); 9]> {
        let p = *self.build()?.properties();
        let gross = &p.gross;
        let values = |[iy, iz]: [f64; 2], [ys, zs]: [f64; 2], [beta_y, beta_z]: [f64; 2]| {
            [
                ("A", gross.area),
                ("J", p.torsion),
                ("Iy", iy),
                ("Iz", iz),
                ("Iw", p.warping),
                ("ys", ys),
                ("zs", zs),
                ("beta_y", beta_y),
                ("beta_z", beta_z),
            ]
        };
        let [strong, weak] = gross.principal;
        let [u, v] = p.monosymmetry;
        if gross.iyz.abs() > 1e-9 * strong {
            let own = values([weak, strong], p.principal_position(p.shear_center), [u, v]);
            let own = own.map(|(name, value)| format!("{name} = {value:.6e}"));
            return Err(EngineError::new("ENG-E-0010", format!(
                "the principal axes of this profile are not y and z, and those of a member are: they are at {:.6} rad from y toward z. Give in `properties`, instead of `profile`, {}, and turn `orientation` that angle.",
                gross.angle,
                own.join(", ")
            )));
        }
        let (sin, cos) = (math::sin(gross.angle), math::cos(gross.angle));
        Ok(values(
            [gross.iy, gross.iz],
            [0, 1].map(|k| p.shear_center[k] - gross.centroid[k]),
            [cos * u - sin * v, sin * u + cos * v],
        ))
    }
}

impl Table {
    fn change(&self, p: &mut Properties) -> EResult<()> {
        let pairs = [self.elastic_moduli, self.plastic_moduli];
        let given = [self.area, self.iy, self.iz, self.torsion];
        let mut values = given
            .iter()
            .flatten()
            .chain(pairs.iter().flatten().flatten());
        if !values.all(|v| positive(*v)) {
            return Err(invalid(
                "the values of `properties` must be strictly positive.",
            ));
        }
        if self.warping.is_some_and(|v| !(v >= 0.0 && v.is_finite())) {
            return Err(invalid("`warping` cannot be negative."));
        }
        if self.iy.is_some() || self.iz.is_some() {
            if p.gross.iyz != 0.0 {
                return Err(invalid(
                    "`iy` and `iz` are for profiles whose principal axes are y and z.",
                ));
            }
            let strong_is_z = p.gross.iz >= p.gross.iy;
            p.gross.iy = self.iy.unwrap_or(p.gross.iy);
            p.gross.iz = self.iz.unwrap_or(p.gross.iz);
            let (large, small) = (p.gross.iz.max(p.gross.iy), p.gross.iz.min(p.gross.iy));
            let equal = large - small <= 1e-9 * large;
            if !equal && (p.gross.iz >= p.gross.iy) != strong_is_z {
                return Err(invalid(
                    "`iy` and `iz` change which axis is the strong one: Iz, about z, goes with the height along y.",
                ));
            }
            p.gross.principal = [large, small];
        }
        p.gross.area = self.area.unwrap_or(p.gross.area);
        p.torsion = self.torsion.unwrap_or(p.torsion);
        p.warping = self.warping.unwrap_or(p.warping);
        if let Some(moduli) = self.elastic_moduli {
            p.elastic = moduli.map(|w| [w; 2]);
        }
        p.plastic = self.plastic_moduli.unwrap_or(p.plastic);
        if (0..2).any(|k| p.plastic[k] < p.elastic[k][0].min(p.elastic[k][1]) * (1.0 - 1e-6)) {
            return Err(invalid(
                "a plastic modulus is below the elastic one: give both, about the strong axis first.",
            ));
        }
        Ok(())
    }
}

impl ProfileInput {
    pub fn build(&self) -> EResult<Shape> {
        let profile = self.shape.0.build()?;
        let mut properties = *profile.properties();
        if let Some(Object(table)) = &self.properties {
            table.change(&mut properties)?;
        }
        let given = self.shear_areas.iter().flatten().chain(&self.wall_widths);
        if !given.into_iter().all(|v| positive(*v)) {
            return Err(invalid(
                "`shear_areas` and `wall_widths` must be strictly positive.",
            ));
        }
        let walls = profile.flats().len();
        if !self.wall_widths.is_empty() && self.wall_widths.len() != walls {
            return Err(invalid(format!(
                "it has {walls} flat walls, and `wall_widths` gives {}: `walls` of steel_profiles lists them.",
                self.wall_widths.len()
            )));
        }
        Ok(Shape {
            id: self.id.clone(),
            profile,
            properties,
            shear_areas: self.shear_areas,
            wall_widths: self.wall_widths.clone(),
            elastic_shear_areas: self.elastic_shear_areas,
        })
    }
}
