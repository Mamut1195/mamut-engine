// SPDX-License-Identifier: AGPL-3.0-only

//! Fields of the TOML blocks that match JSON. Written by scripts/generate-fields.py:
//! change the schema.

use super::fields::{
    may, need, Field,
    Kind::{Flag, Integer, Integers, Number, Numbers, PairLists, Pairs, Rows, Table, Tables, Text, Texts},
};

const CONCRETE_HOOPS_CORE: &[Field] = &[
    need("kind", Text),
    may("diameter", Number),
    may("area", Number),
    may("width", Number),
    may("height", Number),
    may("area_along_width", Number),
    may("area_along_height", Number),
    may("gaps", Numbers),
];

const CONCRETE_HOOPS: &[Field] = &[
    need("core", Table(CONCRETE_HOOPS_CORE)),
    need("spacing", Number),
    need("clear_spacing", Number),
    need("strength", Number),
    need("longitudinal_area", Number),
];

const DESIGN_CONCRETE_CURVE: &[Field] = &[
    need("kind", Text),
    may("stress", Number),
    may("depth_ratio", Number),
    may("strength", Number),
    may("peak_strain", Number),
    may("exponent", Number),
    may("points", Pairs),
    may("modulus", Number),
    may("last_strain", Number),
    may("hoops", Table(CONCRETE_HOOPS)),
];

const DESIGN_CONCRETE: &[Field] = &[
    need("id", Text),
    may("curve", Table(DESIGN_CONCRETE_CURVE)),
    may("hinge_curve", Table(DESIGN_CONCRETE_CURVE)),
    may("service_modulus", Number),
];

const DESIGN_STEEL_CURVE: &[Field] = &[
    need("kind", Text),
    may("modulus", Number),
    may("yield_stress", Number),
    may("points", Pairs),
];

const DESIGN_STEEL: &[Field] = &[
    need("id", Text),
    may("curve", Table(DESIGN_STEEL_CURVE)),
    may("hinge_curve", Table(DESIGN_STEEL_CURVE)),
    may("service_modulus", Number),
];

const SECTION_OUTLINE: &[Field] = &[
    need("kind", Text),
    may("width", Number),
    may("height", Number),
    may("holes", PairLists),
    may("diameter", Number),
    may("points", Pairs),
];

const SECTION_REGION: &[Field] = &[
    need("concrete", Text),
    need("shape", Table(SECTION_OUTLINE)),
];

const SECTION_BARS_LAYOUT: &[Field] = &[
    need("kind", Text),
    may("points", Pairs),
    may("width", Number),
    may("height", Number),
    may("cover", Number),
    may("along_width", Integer),
    may("along_height", Integer),
    may("radius", Number),
    may("count", Integer),
];

const BAR_OPTION: &[Field] = &[
    need("area", Number),
    need("layout", Table(SECTION_BARS_LAYOUT)),
];

const SECTION_BARS: &[Field] = &[
    need("steel", Text),
    may("area", Number),
    may("layout", Table(SECTION_BARS_LAYOUT)),
    may("options", Tables(BAR_OPTION)),
];

const SECTION_DEMAND: &[Field] = &[
    need("id", Text),
    need("force", Numbers),
];

const SECTION_DIAGRAM: &[Field] = &[
    need("angle", Number),
    need("points", Integer),
];

const STRENGTH_OPTIONS: &[Field] = &[
    need("crushing", Number),
    may("uniform", Number),
    may("steel_limit", Number),
    may("factors", Pairs),
    may("compression_cap", Number),
    may("demands", Tables(SECTION_DEMAND)),
    may("diagrams", Tables(SECTION_DIAGRAM)),
];

const HINGE_OPTIONS: &[Field] = &[
    need("crushing", Number),
    may("uniform", Number),
    may("steel_limit", Number),
    may("factor", Number),
];

const SECTION_CRACKS: &[Field] = &[
    need("spacing", Number),
    need("stiffening", Number),
];

const BOND_OPTIONS: &[Field] = &[
    need("depth", Number),
    need("cover_factor", Number),
    need("bond_factor", Number),
    need("tensile_strength", Number),
    need("modular_ratio", Number),
    need("mean_tension", Number),
    may("least_strain", Number),
];

const CURVATURE_OPTIONS: &[Field] = &[
    need("tensile_strength", Number),
    need("persistence", Number),
    may("shrinkage", Number),
];

const SERVICE_OPTIONS: &[Field] = &[
    may("cracks", Table(SECTION_CRACKS)),
    may("bond", Table(BOND_OPTIONS)),
    may("widest_crack", Number),
    may("curvature", Table(CURVATURE_OPTIONS)),
    may("demands", Tables(SECTION_DEMAND)),
];

const WEB_STIRRUPS: &[Field] = &[
    need("area", Number),
    need("legs", Integer),
    need("spacing", Number),
    need("strength", Number),
];

const WEB_TORSION_OPTIONS: &[Field] = &[
    need("thickness", Number),
    need("longitudinal_area", Number),
    need("longitudinal_strength", Number),
];

const WEB_DEMAND: &[Field] = &[
    need("id", Text),
    need("shear", Number),
    may("torsion", Number),
];

const DESIGN_WEB: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("lever_arm", Number),
    need("concrete", Number),
    need("strut_stress", Number),
    may("strut_cot", Number),
    may("strut_cot_range", Numbers),
    may("stirrups", Table(WEB_STIRRUPS)),
    may("stirrup_options", Tables(WEB_STIRRUPS)),
    may("torsion", Table(WEB_TORSION_OPTIONS)),
    may("demands", Tables(WEB_DEMAND)),
];

const PLAIN_STRENGTH: &[Field] = &[
    may("y", Number),
    may("z", Number),
    may("torsion", Number),
];

const SHEAR_DEMAND: &[Field] = &[
    need("id", Text),
    need("shear", Numbers),
    may("torsion", Number),
];

const SHEAR_OPTIONS: &[Field] = &[
    may("y", Text),
    may("z", Text),
    may("exponent", Number),
    may("plain", Table(PLAIN_STRENGTH)),
    may("demands", Tables(SHEAR_DEMAND)),
];

const DESIGN_SECTION: &[Field] = &[
    need("id", Text),
    need("concrete", Text),
    may("centered", Flag),
    need("shape", Table(SECTION_OUTLINE)),
    may("regions", Tables(SECTION_REGION)),
    may("bars", Tables(SECTION_BARS)),
    may("strength", Table(STRENGTH_OPTIONS)),
    may("hinge", Table(HINGE_OPTIONS)),
    may("service", Table(SERVICE_OPTIONS)),
    may("webs", Tables(DESIGN_WEB)),
    may("shear", Table(SHEAR_OPTIONS)),
];

const TRUSS_SLENDERNESS: &[Field] = &[
    need("stiffness", Number),
    may("length_factor", Number),
    may("bow", Number),
];

const TRUSS_GRID: &[Field] = &[
    may("planes", Numbers),
    may("columns", Integer),
    may("size", Numbers),
    may("steel_ratio", Number),
    need("edge", Text),
    need("floor", Text),
    may("web", Text),
];

const TRUSS_CONCRETE: &[Field] = &[
    need("thickness", Number),
    need("faces", Numbers),
    need("strut_stress", Number),
    need("node_stress", Number),
];

const TRUSS_TIE: &[Field] = &[
    need("id", Text),
    need("stress", Number),
    need("areas", Numbers),
];

const TRUSS_NODE: &[Field] = &[
    need("id", Text),
    need("at", Numbers),
    may("size", Numbers),
    may("stress", Number),
];

const TRUSS_BAR: &[Field] = &[
    need("id", Text),
    need("nodes", Texts),
    may("compression", Number),
    may("tension", Number),
    may("strut", Flag),
    may("tie", Text),
];

const TRUSS_LOAD: &[Field] = &[
    need("nodes", Texts),
    may("shear", Texts),
];

const TRUSS_FORCE: &[Field] = &[
    need("node", Text),
    need("force", Numbers),
];

const TRUSS_DEMAND: &[Field] = &[
    need("id", Text),
    need("forces", Tables(TRUSS_FORCE)),
];

const TRUSS_DESIGN: &[Field] = &[
    need("id", Text),
    may("strips", Texts),
    may("across", Text),
    may("supports", Texts),
    may("section", Text),
    may("slenderness", Table(TRUSS_SLENDERNESS)),
    may("strength", Texts),
    may("grid", Table(TRUSS_GRID)),
    may("concrete", Table(TRUSS_CONCRETE)),
    may("ties", Tables(TRUSS_TIE)),
    may("nodes", Tables(TRUSS_NODE)),
    may("bars", Tables(TRUSS_BAR)),
    may("loads", Tables(TRUSS_LOAD)),
    may("demands", Tables(TRUSS_DEMAND)),
];

pub(super) const CONCRETE_SECTIONS_OPTIONS: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
    may("trusses", Tables(TRUSS_DESIGN)),
];

const SLENDERNESS_OPTIONS: &[Field] = &[
    need("stiffness", Numbers),
    may("length_factors", Numbers),
    may("bow", Numbers),
];

const MEMBER_DESIGN: &[Field] = &[
    may("members", Integers),
    may("strips", Texts),
    need("section", Text),
    may("range", Numbers),
    may("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("slenderness", Table(SLENDERNESS_OPTIONS)),
];

const WALL_DESIGN: &[Field] = &[
    need("group", Text),
    may("stories", Texts),
    need("section", Text),
    need("along", Numbers),
    may("origin", Numbers),
    may("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("shear_factor", Number),
    may("slenderness", Table(SLENDERNESS_OPTIONS)),
    may("sway", Rows),
];

const SLAB_PUNCHING_PERIMETERS_REINFORCEMENT: &[Field] = &[
    need("area", Number),
    need("spacing", Number),
    need("strength", Number),
    need("strut_cot", Number),
];

const SLAB_PUNCHING_PERIMETERS: &[Field] = &[
    need("distance", Number),
    need("depth", Number),
    need("strength", Number),
    may("reinforcement", Table(SLAB_PUNCHING_PERIMETERS_REINFORCEMENT)),
];

const SLAB_PUNCHING: &[Field] = &[
    need("corners", Text),
    need("moment_shares", Numbers),
    may("overhang", Number),
    may("opening_distance", Number),
    need("perimeters", Tables(SLAB_PUNCHING_PERIMETERS)),
];

const SLAB_COLUMN: &[Field] = &[
    need("id", Text),
    need("node", Integer),
    may("size", Numbers),
    may("diameter", Number),
    may("bands", Numbers),
    may("punching", Table(SLAB_PUNCHING)),
];

const SLAB_DESIGN: &[Field] = &[
    need("id", Text),
    need("shells", Integers),
    need("along", Numbers),
    may("across", Numbers),
    may("up", Numbers),
    need("strength", Texts),
    may("sections", Texts),
    may("shear_tension", Flag),
    may("centers", Flag),
    may("service", Texts),
    may("columns", Tables(SLAB_COLUMN)),
];

const FOOTING_DESIGN_MORE_COLUMNS: &[Field] = &[
    need("node", Integer),
    may("size", Numbers),
    may("diameter", Number),
    may("punching", Table(SLAB_PUNCHING)),
];

const FOOTING_DESIGN: &[Field] = &[
    need("footing", Text),
    may("size", Numbers),
    may("diameter", Number),
    need("strength", Texts),
    may("service", Texts),
    may("sections", Texts),
    may("shear_distances", Numbers),
    may("shear_tension", Flag),
    may("bands", Numbers),
    may("punching", Table(SLAB_PUNCHING)),
    may("more_columns", Tables(FOOTING_DESIGN_MORE_COLUMNS)),
];

const STRAP_DESIGN_COLUMNS: &[Field] = &[
    may("size", Numbers),
    may("diameter", Number),
];

const STRAP_DESIGN: &[Field] = &[
    need("strap", Text),
    need("columns", Tables(STRAP_DESIGN_COLUMNS)),
    need("section", Text),
    may("strength", Texts),
    may("service", Texts),
    may("shear_distance", Number),
    may("shear_tension", Flag),
];

const BEAM_DEFLECTION: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    need("service", Texts),
    may("reference", Text),
];

const CAPACITY_SHEAR: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    need("axis", Text),
    need("strength", Texts),
];

const JOINT_DIRECTION: &[Field] = &[
    need("toward", Numbers),
    may("shear_strength", Number),
];

const CONCRETE_JOINT: &[Field] = &[
    need("node", Integer),
    need("strength", Texts),
    need("directions", Tables(JOINT_DIRECTION)),
];

pub(super) const CONCRETE_DESIGN: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
    may("members", Tables(MEMBER_DESIGN)),
    may("walls", Tables(WALL_DESIGN)),
    may("trusses", Tables(TRUSS_DESIGN)),
    may("slabs", Tables(SLAB_DESIGN)),
    may("footings", Tables(FOOTING_DESIGN)),
    may("straps", Tables(STRAP_DESIGN)),
    may("deflections", Tables(BEAM_DEFLECTION)),
    may("capacity_shears", Tables(CAPACITY_SHEAR)),
    may("joints", Tables(CONCRETE_JOINT)),
];

const FOUNDATION_FOOTING: &[Field] = &[
    need("id", Text),
    need("node", Integer),
    may("more_nodes", Integers),
    need("size", Numbers),
    need("thickness", Number),
    may("along", Numbers),
    may("offset", Numbers),
    may("weight", Number),
    may("water_pressure", Number),
    may("passive", Number),
    may("depth", Number),
    may("overburden", Number),
    may("soil", Text),
    may("strength", Texts),
];

const FOUNDATIONS_STRAPS: &[Field] = &[
    need("id", Text),
    need("footings", Texts),
];

const FOUNDATION_SOIL_SLIDING: &[Field] = &[
    need("friction", Number),
    may("adhesion", Number),
];

const FOUNDATION_SOIL_BEARING_RIGIDITY: &[Field] = &[
    need("shear_modulus", Number),
    may("volumetric_strain", Number),
];

const FOUNDATION_SOIL_BEARING_SEISMIC: &[Field] = &[
    need("from", Texts),
    need("horizontal", Number),
    may("vertical", Number),
];

const FOUNDATION_SOIL_BEARING: &[Field] = &[
    need("methods", Texts),
    need("cohesion", Number),
    need("friction_angle", Number),
    need("unit_weight", Number),
    may("base_adhesion", Number),
    may("local_shear", Flag),
    may("rigidity", Table(FOUNDATION_SOIL_BEARING_RIGIDITY)),
    may("seismic", Table(FOUNDATION_SOIL_BEARING_SEISMIC)),
];

const FOUNDATION_SOIL: &[Field] = &[
    need("id", Text),
    may("pressure", Number),
    may("sliding", Table(FOUNDATION_SOIL_SLIDING)),
    may("bearing", Table(FOUNDATION_SOIL_BEARING)),
];

const FOUNDATIONS_WEIGHT_FACTORS: &[Field] = &[
    need("from", Text),
    need("factor", Number),
];

const FOUNDATIONS_RESISTANCE_FACTORS: &[Field] = &[
    may("overturning", Number),
    may("sliding", Number),
    may("uplift", Number),
    may("bearing", Number),
];

const FOUNDATION_LAYER_CONSOLIDATION_INDICES: &[Field] = &[
    need("compression", Number),
    need("recompression", Number),
    need("void_ratio", Number),
    may("preconsolidation", Number),
    may("overconsolidation_ratio", Number),
];

const FOUNDATION_LAYER_CONSOLIDATION: &[Field] = &[
    may("volume_compressibility", Number),
    may("indices", Table(FOUNDATION_LAYER_CONSOLIDATION_INDICES)),
];

const FOUNDATION_LAYER: &[Field] = &[
    need("thickness", Number),
    need("modulus", Number),
    need("poisson", Number),
    need("unit_weight", Number),
    may("consolidation", Table(FOUNDATION_LAYER_CONSOLIDATION)),
];

const FOUNDATIONS_SETTLEMENT: &[Field] = &[
    need("service", Texts),
    need("layers", Tables(FOUNDATION_LAYER)),
];

pub(super) const FOUNDATIONS: &[Field] = &[
    need("footings", Tables(FOUNDATION_FOOTING)),
    may("straps", Tables(FOUNDATIONS_STRAPS)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("weight_factors", Tables(FOUNDATIONS_WEIGHT_FACTORS)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("settlement", Table(FOUNDATIONS_SETTLEMENT)),
];

const RETAINING_WALL_STEM: &[Field] = &[
    need("height", Number),
    need("top", Number),
    may("front_batter", Number),
    may("back_batter", Number),
];

const RETAINING_WALL_KEY: &[Field] = &[
    need("from_toe", Number),
    need("width", Number),
    need("depth", Number),
];

const RETAINING_LAYER: &[Field] = &[
    need("thickness", Number),
    need("unit_weight", Number),
    may("saturated_unit_weight", Number),
    may("friction_angle", Number),
    may("cohesion", Number),
    may("overconsolidation_ratio", Number),
];

const RETAINING_BACKFILL: &[Field] = &[
    need("height", Number),
    may("slope", Number),
    need("layers", Tables(RETAINING_LAYER)),
    may("water_depth", Number),
    may("surcharge", Number),
    may("crack_water", Flag),
];

const RETAINING_PRESSURE: &[Field] = &[
    need("method", Text),
    may("wall_friction", Number),
    may("coefficients", Numbers),
    may("inclination", Number),
    may("seismic_increments", Numbers),
];

const RETAINING_FRONT_PASSIVE: &[Field] = &[
    need("pressure", Table(RETAINING_PRESSURE)),
    may("ignored_depth", Number),
    may("factor", Number),
];

const RETAINING_FRONT: &[Field] = &[
    need("height", Number),
    need("layers", Tables(RETAINING_LAYER)),
    may("water_depth", Number),
    may("passive", Table(RETAINING_FRONT_PASSIVE)),
];

const RETAINING_SEISMIC: &[Field] = &[
    need("horizontal", Number),
    may("vertical", Number),
    need("height_ratio", Number),
    may("inertia", Number),
    may("surcharge", Number),
];

const RETAINING_STEM_CUT: &[Field] = &[
    may("height", Number),
    may("section", Text),
    may("shear_distance", Number),
];

const RETAINING_CUT: &[Field] = &[
    may("section", Text),
    may("shear_distance", Number),
];

const RETAINING_WALL_CONCRETE: &[Field] = &[
    need("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("stem", Tables(RETAINING_STEM_CUT)),
    may("toe", Table(RETAINING_CUT)),
    may("heel", Table(RETAINING_CUT)),
    may("key", Table(RETAINING_CUT)),
];

const RETAINING_WALL: &[Field] = &[
    need("id", Text),
    need("toe", Number),
    need("heel", Number),
    need("base_thickness", Number),
    need("stem", Table(RETAINING_WALL_STEM)),
    may("key", Table(RETAINING_WALL_KEY)),
    need("unit_weight", Number),
    need("backfill", Table(RETAINING_BACKFILL)),
    may("front", Table(RETAINING_FRONT)),
    may("water_unit_weight", Number),
    may("uplift", Numbers),
    need("plane_pressure", Table(RETAINING_PRESSURE)),
    may("stem_pressure", Table(RETAINING_PRESSURE)),
    may("seismic", Table(RETAINING_SEISMIC)),
    may("soil", Text),
    may("depth", Number),
    may("overburden", Number),
    may("strength", Texts),
    may("concrete", Table(RETAINING_WALL_CONCRETE)),
];

const RETAINING_CASE_FACTORS: &[Field] = &[
    may("concrete", Number),
    may("heel_soil", Number),
    may("toe_soil", Number),
    may("surcharge_weight", Number),
    may("earth", Number),
    may("surcharge", Number),
    may("water", Number),
    may("seismic", Number),
    may("inertia", Number),
    may("uplift", Number),
    may("passive", Number),
];

const RETAINING_CASE: &[Field] = &[
    need("id", Text),
    need("factors", Table(RETAINING_CASE_FACTORS)),
];

const RETAINING_WALLS_CONCRETE_DESIGN: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
];

pub(super) const RETAINING_WALLS: &[Field] = &[
    need("walls", Tables(RETAINING_WALL)),
    need("cases", Tables(RETAINING_CASE)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("concrete_design", Table(RETAINING_WALLS_CONCRETE_DESIGN)),
];
