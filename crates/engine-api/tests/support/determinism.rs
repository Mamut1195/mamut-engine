//! In-house SI inputs, shared by repeatability and native/wasm comparison.
pub mod scalar_cases;

use engine_api::{canonical_json, run, CancelToken, Status};

// The SDK hashes the bytes without canonicalizing them. Decoding hex preserves the
// same 32-byte digest previously used by sha2, including the wasm test ABI.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let hex = mamut_canon::sha256_hex(bytes);
    std::array::from_fn(|i| {
        u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("SDK hexadecimal SHA-256")
    })
}

// target is build-specific provenance: it is validated before being
// excluded solely from the comparison. Other fields retain their bytes.
pub fn comparison_document(document: &str) -> Result<String, String> {
    let mut value: serde_json::Value = serde_json::from_str(document).map_err(|e| e.to_string())?;
    if value["target"] != env!("MAMUT_ENGINE_TARGET") {
        return Err("target no corresponde a la compilación".into());
    }
    value
        .as_object_mut()
        .ok_or("results/1 no es objeto")?
        .remove("target");
    canonical_json(&value.to_string()).map_err(|e| e.to_string())
}

pub const FIXTURES: &[(&str, &str)] = &[
    (
        "cantilever",
        include_str!("../fixtures/determinism/cantilever.json"),
    ),
    (
        "inclined-cantilever",
        include_str!("../fixtures/determinism/inclined-cantilever.json"),
    ),
    (
        "modal-1dof",
        include_str!("../fixtures/determinism/modal-1dof.json"),
    ),
    (
        "pdelta",
        include_str!("../fixtures/determinism/pdelta.json"),
    ),
    (
        "modal-coupled",
        include_str!("../fixtures/determinism/modal-coupled.json"),
    ),
    (
        "spectrum-log-cqc",
        include_str!("../fixtures/determinism/spectrum-log-cqc.json"),
    ),
    (
        "pdelta-inclined",
        include_str!("../fixtures/determinism/pdelta-inclined.json"),
    ),
    (
        "modal-inclined",
        include_str!("../fixtures/determinism/modal-inclined.json"),
    ),
    (
        "spectrum-inclined",
        include_str!("../fixtures/determinism/spectrum-inclined.json"),
    ),
    (
        "frame3d-inclined-static",
        include_str!("../fixtures/determinism/frame3d-inclined-static.json"),
    ),
    (
        "frame3d-inclined-modal",
        include_str!("../fixtures/determinism/frame3d-inclined-modal.json"),
    ),
    // 120 free DOFs: large enough for the sparse LDLᵀ and sparse modes.
    (
        "frame3d-sparse-static",
        include_str!("../fixtures/sparse/frame3d-static.json"),
    ),
    (
        "frame3d-sparse-modal",
        include_str!("../fixtures/sparse/frame3d-modal.json"),
    ),
    (
        "shell-wall-slab",
        include_str!("../../fixtures/input/valid/shell-wall-slab.json"),
    ),
    (
        "time-history",
        include_str!("../../fixtures/input/valid/time-history.json"),
    ),
    (
        "pushover-column",
        include_str!("../../fixtures/input/valid/pushover-column.json"),
    ),
    (
        "pushover-space",
        include_str!("../../fixtures/input/valid/pushover-space.json"),
    ),
    (
        "pushover-hinges",
        include_str!("../../fixtures/input/valid/pushover-hinges.json"),
    ),
    (
        "pushover-building",
        include_str!("../../fixtures/input/valid/pushover-building.json"),
    ),
    (
        "pushover-wall",
        include_str!("../../fixtures/input/valid/pushover-wall.json"),
    ),
    (
        "nonlinear-history",
        include_str!("../../fixtures/input/valid/nonlinear-history.json"),
    ),
    (
        "isolated-building",
        include_str!("../../fixtures/input/valid/isolated-building.json"),
    ),
    (
        "stories-building",
        include_str!("../../fixtures/input/valid/stories-building.json"),
    ),
    (
        "area-loads",
        include_str!("../../fixtures/input/valid/area-loads.json"),
    ),
    (
        "spectrum-building",
        include_str!("../../fixtures/input/valid/spectrum-building.json"),
    ),
    (
        "seismic-building",
        include_str!("../../fixtures/input/valid/seismic-building.json"),
    ),
    (
        "spectrum-torsion",
        include_str!("../../fixtures/input/valid/spectrum-torsion.json"),
    ),
    (
        "p-delta-combinations",
        include_str!("../../fixtures/input/valid/p-delta-combinations.json"),
    ),
    (
        "member-parts",
        include_str!("../../fixtures/input/valid/member-parts.json"),
    ),
    (
        "spectrum-gravity",
        include_str!("../../fixtures/input/valid/spectrum-gravity.json"),
    ),
    (
        "concrete-sections",
        include_str!("../../fixtures/input/valid/concrete-sections.json"),
    ),
    (
        "concrete-design",
        include_str!("../../fixtures/input/valid/concrete-design.json"),
    ),
    (
        "concrete-reinforcement",
        include_str!("../../fixtures/input/valid/concrete-reinforcement.json"),
    ),
    (
        "concrete-capacity",
        include_str!("../../fixtures/input/valid/concrete-capacity.json"),
    ),
    (
        "concrete-walls",
        include_str!("../../fixtures/input/valid/concrete-walls.json"),
    ),
    (
        "strips",
        include_str!("../../fixtures/input/valid/strips.json"),
    ),
    (
        "concrete-trusses",
        include_str!("../../fixtures/input/valid/concrete-trusses.json"),
    ),
    (
        "concrete-slabs",
        include_str!("../../fixtures/input/valid/concrete-slabs.json"),
    ),
    (
        "foundations",
        include_str!("../../fixtures/input/valid/foundations.json"),
    ),
    (
        "combined-foundations",
        include_str!("../../fixtures/input/valid/combined-foundations.json"),
    ),
    (
        "retaining-walls",
        include_str!("../../fixtures/input/valid/retaining-walls.json"),
    ),
    (
        "connections",
        include_str!("../../fixtures/input/valid/connections.json"),
    ),
    (
        "base-plate-anchorage",
        include_str!("../../fixtures/input/valid/base-plate-anchorage.json"),
    ),
    (
        "steel-connections",
        include_str!("../../fixtures/input/valid/steel-connections.json"),
    ),
    (
        "cable-network",
        include_str!("../../fixtures/input/valid/cable-network.json"),
    ),
    (
        "power-lines",
        include_str!("../../fixtures/input/valid/power-lines.json"),
    ),
    (
        "tanks",
        include_str!("../../fixtures/input/valid/tanks.json"),
    ),
    (
        "silos",
        include_str!("../../fixtures/input/valid/silos.json"),
    ),
    (
        "gravity-dams",
        include_str!("../../fixtures/input/valid/gravity-dams.json"),
    ),
    (
        "masonry",
        include_str!("../../fixtures/input/valid/masonry.json"),
    ),
    (
        "steel-members",
        include_str!("../../fixtures/input/valid/steel-members.json"),
    ),
    (
        "steel-design",
        include_str!("../../fixtures/input/valid/steel-design.json"),
    ),
    (
        "load-envelopes",
        include_str!("../../fixtures/input/valid/load-envelopes.json"),
    ),
    (
        "connection-design",
        include_str!("../../fixtures/input/valid/connection-design.json"),
    ),
    (
        "semi-rigid",
        include_str!("../../fixtures/input/valid/semi-rigid.json"),
    ),
    (
        "masonry-design",
        include_str!("../../fixtures/input/valid/masonry-design.json"),
    ),
    (
        "slopes",
        include_str!("../../fixtures/input/valid/slopes.json"),
    ),
    (
        "liquefaction",
        include_str!("../../fixtures/input/valid/liquefaction.json"),
    ),
    (
        "sheet-walls",
        include_str!("../../fixtures/input/valid/sheet-walls.json"),
    ),
    (
        "site-response",
        include_str!("../../fixtures/input/valid/site-response.json"),
    ),
    (
        "piles",
        include_str!("../../fixtures/input/valid/piles.json"),
    ),
    (
        "member-beds",
        include_str!("../../fixtures/input/valid/member-beds.json"),
    ),
    (
        "footings",
        include_str!("../../fixtures/input/valid/footings.json"),
    ),
    (
        "pile-foundations",
        include_str!("../../fixtures/input/valid/pile-foundations.json"),
    ),
    (
        "tower-foundations",
        include_str!("../../fixtures/input/valid/tower-foundations.json"),
    ),
    (
        "solids",
        include_str!("../../fixtures/input/valid/solids.json"),
    ),
    (
        "time-forces",
        include_str!("../../fixtures/input/valid/time-forces.json"),
    ),
    (
        "harmonic",
        include_str!("../../fixtures/input/valid/harmonic.json"),
    ),
    (
        "random-vibration",
        include_str!("../../fixtures/input/valid/random-vibration.json"),
    ),
    (
        "moving-loads",
        include_str!("../../fixtures/input/valid/moving-loads.json"),
    ),
    (
        "footfall",
        include_str!("../../fixtures/input/valid/footfall.json"),
    ),
    (
        "shell-triangles",
        include_str!("../../fixtures/input/valid/shell-triangles.json"),
    ),
    (
        "shell-raft",
        include_str!("../../fixtures/input/valid/shell-raft.json"),
    ),
    (
        "shell-sections",
        include_str!("../../fixtures/input/valid/shell-sections.json"),
    ),
    ("raft", include_str!("../../fixtures/input/valid/raft.json")),
    (
        "slab-uplift",
        include_str!("../../fixtures/input/valid/slab-uplift.json"),
    ),
    (
        "staged-construction",
        include_str!("../../fixtures/input/valid/staged-construction.json"),
    ),
    (
        "staged-second-order",
        include_str!("../../fixtures/input/valid/staged-second-order.json"),
    ),
    (
        "slender-steel-sections",
        include_str!("../../fixtures/input/valid/slender-steel-sections.json"),
    ),
    (
        "composite-sections",
        include_str!("../../fixtures/input/valid/composite-sections.json"),
    ),
    (
        "composite-beams",
        include_str!("../../fixtures/input/valid/composite-beams.json"),
    ),
    (
        "prestressed-design",
        include_str!("../../fixtures/input/valid/prestressed-design.json"),
    ),
    (
        "case-settlements",
        include_str!("../../fixtures/input/valid/case-settlements.json"),
    ),
    (
        "concrete-stations",
        include_str!("../../fixtures/input/valid/concrete-stations.json"),
    ),
    (
        "profile-properties",
        include_str!("../../fixtures/input/valid/profile-properties.json"),
    ),
    (
        "rigid-links",
        include_str!("../../fixtures/input/valid/rigid-links.json"),
    ),
    (
        "record-spectrum",
        include_str!("../../fixtures/input/valid/record-spectrum.json"),
    ),
    (
        "edge-moments",
        include_str!("../../fixtures/input/valid/edge-moments.json"),
    ),
];

pub fn case_count() -> usize {
    FIXTURES.len() + scalar_cases::NAMES.len()
}

pub fn case_name(index: usize) -> Option<&'static str> {
    if let Some(&(name, _)) = FIXTURES.get(index) {
        Some(name)
    } else {
        scalar_cases::NAMES
            .get(index.checked_sub(FIXTURES.len())?)
            .copied()
    }
}

pub fn case_hash(index: usize) -> Result<[u8; 32], String> {
    if let Some(&(name, input)) = FIXTURES.get(index) {
        let outcome = run(input, &CancelToken::new(), |_| {});
        // A warning, such as the one of every diaphragm, also comes with the results.
        if !matches!(outcome.status, Status::Ok | Status::Warning) {
            return Err(format!("{name}: {}", outcome.document));
        }
        Ok(sha256(comparison_document(&outcome.document)?.as_bytes()))
    } else {
        let scalar = index.checked_sub(FIXTURES.len()).ok_or("Índice inválido")?;
        scalar_cases::hash(scalar)
    }
}
