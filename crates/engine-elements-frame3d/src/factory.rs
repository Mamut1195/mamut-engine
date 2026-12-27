//! Internal SI schema; owned parameters independent of ModelView.
use crate::{finite, invalid, EulerFrame3D, MomentReleases, ThinWalledFrame3D, ThinWalls};
use engine_contracts::{Element, ElementFactory, JsonValue, ModelView};
use engine_core::{Dim, EResult, EngineError};
use std::collections::BTreeSet;

/// frame3d.euler_elastic factory; E,G,A,J,Iy,Iz,rho and orientation required.
/// Optional Asy, Asz: shear areas. Optional release_i/j: arrays of three local booleans `[T,My,Mz]`.
/// With any of Iw, ys, zs, beta_y, and beta_z it builds a [`ThinWalledFrame3D`], where those not
/// given are zero.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameFactory;
impl ElementFactory for FrameFactory {
    fn kind(&self) -> &'static str {
        "frame3d.euler_elastic"
    }
    fn params_schema(&self) -> String {
        r#"{"type":"object","properties":{"E":{"type":"number","exclusiveMinimum":0,"description":"Young (Pa)"},"G":{"type":"number","exclusiveMinimum":0,"description":"Corte (Pa)"},"A":{"type":"number","exclusiveMinimum":0,"description":"Área (m²)"},"J":{"type":"number","exclusiveMinimum":0,"description":"Saint-Venant (m⁴)"},"Iy":{"type":"number","exclusiveMinimum":0},"Iz":{"type":"number","exclusiveMinimum":0},"rho":{"type":"number","minimum":0},"Asy":{"type":"number","exclusiveMinimum":0,"description":"Área de cortante en y local (m²); sin ella ese plano no se deforma por cortante"},"Asz":{"type":"number","exclusiveMinimum":0,"description":"Área de cortante en z local (m²)"},"Iw":{"type":"number","minimum":0,"description":"Constante de alabeo (m⁶)"},"ys":{"type":"number","description":"Centro de cortante en y local desde el centroide (m)"},"zs":{"type":"number","description":"Centro de cortante en z local desde el centroide (m)"},"beta_y":{"type":"number","description":"∫y(y²+z²)dA/Iz − 2ys (m)"},"beta_z":{"type":"number","description":"∫z(y²+z²)dA/Iy − 2zs (m)"},"orientation":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Referencia global de z local, no nula ni paralela al miembro"},"release_i":{"type":"array","items":{"type":"boolean"},"minItems":3,"maxItems":3,"default":[false,false,false]},"release_j":{"type":"array","items":{"type":"boolean"},"minItems":3,"maxItems":3,"default":[false,false,false]}},"required":["E","G","A","J","Iy","Iz","rho","orientation"],"additionalProperties":false}"#.into()
    }
    fn build(&self, params: &JsonValue, model: &ModelView<'_>) -> EResult<Box<dyn Element>> {
        build_member(params, model, false)
    }
}

/// Names of what [`ThinWalls`] has.
pub const THIN_WALLS: [&str; 5] = ["Iw", "ys", "zs", "beta_y", "beta_z"];

/// The element of [`FrameFactory`]. `part` says that it is one of those of a divided member.
pub fn build_member(
    params: &JsonValue,
    model: &ModelView<'_>,
    part: bool,
) -> EResult<Box<dyn Element>> {
    let mut plain = params.clone();
    let mut found = [None; 5];
    if let JsonValue::Object(fields) = &mut plain {
        for (value, key) in found.iter_mut().zip(THIN_WALLS) {
            *value = match fields.remove(key) {
                None => None,
                Some(JsonValue::Number(v)) => Some(v),
                Some(_) => return Err(invalid(&format!("Beam: {key} must be a number."))),
            };
        }
    }
    let beam = build_frame(&plain, model)?;
    if found == [None; 5] {
        return Ok(Box::new(beam));
    }
    let [warping, ys, zs, beta_y, beta_z] = found.map(|v| v.unwrap_or(0.0));
    let walls = ThinWalls {
        warping,
        shear_center: [ys, zs],
        monosymmetry: [beta_y, beta_z],
    };
    let member = ThinWalledFrame3D::new(beam, walls)?;
    Ok(Box::new(if part { member.part() } else { member }))
}

/// The beam that [`FrameFactory`] builds without the names of [`THIN_WALLS`], which it rejects,
/// with its own type.
pub fn build_frame(params: &JsonValue, model: &ModelView<'_>) -> EResult<EulerFrame3D> {
    if model.dim != Dim::D3 {
        return Err(invalid("Spatial beam factory: requires D3."));
    }
    let mut ids = BTreeSet::new();
    for (id, p) in model.nodes {
        if !ids.insert(*id) {
            return Err(EngineError::new("ENG-E-0002", "ModelView: duplicate id."));
        }
        for &x in p {
            finite(x, "ModelView coordinate")?;
        }
    }
    let JsonValue::Object(fields) = params else {
        return Err(invalid("Beam: expected an SI object."));
    };
    if fields.keys().any(|k| {
        ![
            "E",
            "G",
            "A",
            "J",
            "Iy",
            "Iz",
            "rho",
            "Asy",
            "Asz",
            "orientation",
            "release_i",
            "release_j",
        ]
        .contains(&k.as_str())
    }) {
        return Err(invalid("Beam: unknown property."));
    }
    let number = |key| match fields.get(key) {
        Some(JsonValue::Number(v)) => Ok(*v),
        _ => Err(invalid(&format!("Beam: numeric {key} is required."))),
    };
    let area = |key| match fields.contains_key(key) {
        true => number(key).map(Some),
        false => Ok(None),
    };
    let Some(JsonValue::Array(values)) = fields.get("orientation") else {
        return Err(invalid("orientation requires an array of three numbers."));
    };
    if values.len() != 3 {
        return Err(invalid("orientation requires three components."));
    }
    let mut orientation = [0.0; 3];
    for (r, v) in orientation.iter_mut().zip(values) {
        let JsonValue::Number(v) = v else {
            return Err(invalid("orientation requires numbers."));
        };
        *r = *v;
    }
    let releases = |key| -> EResult<[bool; 3]> {
        let mut out = [false; 3];
        if let Some(v) = fields.get(key) {
            let JsonValue::Array(v) = v else {
                return Err(invalid("Release requires a boolean array."));
            };
            if v.len() != 3 {
                return Err(invalid("Release requires three components."));
            }
            for (r, v) in out.iter_mut().zip(v) {
                let JsonValue::Bool(v) = v else {
                    return Err(invalid("Release must be boolean."));
                };
                *r = *v;
            }
        }
        Ok(out)
    };
    EulerFrame3D::new(
        number("E")?,
        number("G")?,
        number("A")?,
        number("J")?,
        number("Iy")?,
        number("Iz")?,
        number("rho")?,
        orientation,
        MomentReleases {
            i: releases("release_i")?,
            j: releases("release_j")?,
        },
    )?
    .with_shear_areas([area("Asy")?, area("Asz")?])
}

/// `frame3d.winkler` factory: Euler properties and ky, kz≥0 in N/m².
/// No end releases; orientation and axes as in FrameFactory.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinklerFactory;
impl ElementFactory for WinklerFactory {
    fn kind(&self) -> &'static str {
        "frame3d.winkler"
    }
    fn params_schema(&self) -> String {
        r#"{"type":"object","properties":{"E":{"type":"number","exclusiveMinimum":0,"description":"Young (Pa)"},"G":{"type":"number","exclusiveMinimum":0,"description":"Corte (Pa)"},"A":{"type":"number","exclusiveMinimum":0,"description":"Área (m²)"},"J":{"type":"number","exclusiveMinimum":0,"description":"Saint-Venant (m⁴)"},"Iy":{"type":"number","exclusiveMinimum":0},"Iz":{"type":"number","exclusiveMinimum":0},"rho":{"type":"number","minimum":0},"orientation":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Referencia global de z local, no nula ni paralela al miembro"},"ky":{"type":"number","minimum":0,"description":"Rigidez distribuida transversal local (N/m²)"},"kz":{"type":"number","minimum":0,"description":"Rigidez distribuida transversal local (N/m²)"}},"required":["E","G","A","J","Iy","Iz","rho","orientation","ky","kz"],"additionalProperties":false}"#.into()
    }
    fn build(&self, params: &JsonValue, model: &ModelView<'_>) -> EResult<Box<dyn Element>> {
        let JsonValue::Object(fields) = params else {
            return Err(invalid("Winkler: expected an SI object."));
        };
        if fields.contains_key("release_i") || fields.contains_key("release_j") {
            return Err(invalid("Winkler: end releases are not allowed."));
        }
        let number = |key| match fields.get(key) {
            Some(JsonValue::Number(v)) => Ok(*v),
            _ => Err(invalid("Winkler: numeric stiffness is required.")),
        };
        let mut beam_fields = fields.clone();
        beam_fields.remove("ky");
        beam_fields.remove("kz");
        Ok(Box::new(crate::WinklerFrame3D::new(
            build_frame(&JsonValue::Object(beam_fields), model)?,
            number("ky")?,
            number("kz")?,
        )?))
    }
}
