// SPDX-License-Identifier: AGPL-3.0-only

//! Fields of the TOML blocks that match JSON. Written by scripts/generate-fields.py:
//! change the schema.

use super::fields::{
    may, need, Field,
    Kind::{Flag, Integer, IntegerRows, Integers, Number, Numbers, PairLists, Pairs, Rows, Table, Tables, Text, Texts},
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
    may("service_yield", Number),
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

const BAR_ANCHORAGE: &[Field] = &[
    need("available", Number),
    need("needed", Number),
];

const BAR_OPTION: &[Field] = &[
    need("area", Number),
    need("layout", Table(SECTION_BARS_LAYOUT)),
    may("anchorage", Table(BAR_ANCHORAGE)),
];

const SECTION_BARS: &[Field] = &[
    may("id", Text),
    need("steel", Text),
    may("stress", Number),
    may("bonded", Flag),
    may("pretensioned", Flag),
    may("strength_stress", Number),
    may("area", Number),
    may("layout", Table(SECTION_BARS_LAYOUT)),
    may("anchorage", Table(BAR_ANCHORAGE)),
    may("options", Tables(BAR_OPTION)),
];

const STEEL_CURVE: &[Field] = &[
    need("kind", Text),
    may("imperfection", Number),
    may("plateau", Number),
    may("weight", Number),
    may("base", Number),
    may("limit", Number),
    may("elastic", Number),
    may("first", Number),
    may("second", Number),
    may("points", Pairs),
];

const SLENDER_WALL: &[Field] = &[
    need("kind", Text),
    need("id", Text),
    may("from", Numbers),
    may("to", Numbers),
    need("thickness", Number),
    may("edges", Texts),
    may("near_share", Number),
    may("against_concrete", Flag),
    need("curve", Table(STEEL_CURVE)),
    may("center", Numbers),
    may("radius", Number),
];

const PROFILE_BUCKLING: &[Field] = &[
    need("poisson", Number),
    need("walls", Tables(SLENDER_WALL)),
];

const SECTION_PROFILE: &[Field] = &[
    may("id", Text),
    need("steel", Text),
    need("shape", Table(SECTION_OUTLINE)),
    may("initial", Numbers),
    may("connection", Number),
    may("local_buckling", Table(PROFILE_BUCKLING)),
];

const SECTION_ADDITION: &[Field] = &[
    may("id", Text),
    need("concrete", Text),
    need("shape", Table(SECTION_OUTLINE)),
    may("initial", Numbers),
    may("connection", Number),
];

const SECTION_INTERVAL: &[Field] = &[
    need("part", Text),
    may("creep", Number),
    may("ageing", Number),
    may("shrinkage", Number),
    may("relaxation", Number),
];

const SECTION_STAGE: &[Field] = &[
    need("id", Text),
    may("interval", Tables(SECTION_INTERVAL)),
    may("add", Texts),
    may("force", Numbers),
];

const SECTION_DEMAND: &[Field] = &[
    need("id", Text),
    need("force", Numbers),
];

const SECTION_DIAGRAM: &[Field] = &[
    need("angle", Number),
    need("points", Integer),
];

const SECTION_BALANCED: &[Field] = &[
    need("angle", Number),
    may("axial", Number),
    may("yield_strain", Number),
];

const STRENGTH_OPTIONS: &[Field] = &[
    need("crushing", Number),
    may("uniform", Number),
    may("steel_limit", Number),
    may("factors", Pairs),
    may("compression_cap", Number),
    may("constant_axial", Flag),
    may("demands", Tables(SECTION_DEMAND)),
    may("diagrams", Tables(SECTION_DIAGRAM)),
    may("balanced", Tables(SECTION_BALANCED)),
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
    may("profiles", Tables(SECTION_PROFILE)),
    may("additions", Tables(SECTION_ADDITION)),
    may("construction", Tables(SECTION_STAGE)),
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

const COUNTED_TENDON: &[Field] = &[
    need("id", Text),
    need("steel", Text),
    may("strength_stress", Number),
];

const CUT_BARS: &[Field] = &[
    need("group", Integer),
    may("range", Numbers),
    may("anchorage", Numbers),
];

const STATION_OPTIONS: &[Field] = &[
    may("count", Integer),
    may("required_steel", Flag),
    may("bar_stress", Flag),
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
    may("tendons", Tables(COUNTED_TENDON)),
    may("bars", Tables(CUT_BARS)),
    may("stations", Table(STATION_OPTIONS)),
    may("shear_resisted", Flag),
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

const SLAB_STATE_MEMBER_STIFFNESS: &[Field] = &[
    need("members", Integers),
    need("factor", Number),
];

const SLAB_STATE: &[Field] = &[
    need("id", Text),
    need("load", Text),
    may("creep", Number),
    may("shrinkage", Number),
    may("persistence", Number),
    may("cracked_by", Texts),
    may("member_stiffness", Tables(SLAB_STATE_MEMBER_STIFFNESS)),
];

const SLAB_DEFLECTIONS_SUMS_TERMS: &[Field] = &[
    need("state", Text),
    need("factor", Number),
];

const SLAB_DEFLECTIONS_SUMS: &[Field] = &[
    need("id", Text),
    need("terms", Tables(SLAB_DEFLECTIONS_SUMS_TERMS)),
];

const SLAB_DEFLECTIONS_CHORDS: &[Field] = &[
    need("id", Text),
    need("nodes", Integers),
];

const SLAB_DEFLECTIONS: &[Field] = &[
    may("with_slabs", Texts),
    may("with_members", Integers),
    need("states", Tables(SLAB_STATE)),
    may("sums", Tables(SLAB_DEFLECTIONS_SUMS)),
    may("chords", Tables(SLAB_DEFLECTIONS_CHORDS)),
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
    may("deflections", Table(SLAB_DEFLECTIONS)),
];

const FOOTING_DESIGN_MORE_COLUMNS: &[Field] = &[
    need("node", Integer),
    may("size", Numbers),
    may("diameter", Number),
    may("punching", Table(SLAB_PUNCHING)),
];

const FOOTING_DESIGN_CUTS: &[Field] = &[
    need("direction", Text),
    need("at", Number),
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
    may("results_by_case", Flag),
    may("cuts", Tables(FOOTING_DESIGN_CUTS)),
    may("stations", Integer),
];

const STRAP_DESIGN_COLUMNS: &[Field] = &[
    may("size", Numbers),
    may("diameter", Number),
];

const STRAP_DESIGN: &[Field] = &[
    need("strap", Text),
    need("columns", Tables(STRAP_DESIGN_COLUMNS)),
    may("section", Text),
    may("strength", Texts),
    may("service", Texts),
    may("shear_distance", Number),
    may("shear_tension", Flag),
    may("results_by_case", Flag),
    may("stations", Integer),
];

const BEAM_DEFLECTION: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    need("service", Texts),
    may("reference", Text),
    may("shear_stiffness", Numbers),
];

const CAPACITY_SHEAR: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    need("axis", Text),
    need("strength", Texts),
    may("torsion", Flag),
    may("hinge_moments", Flag),
];

const INFILL_PUSH_FRAME: &[Field] = &[
    need("members", Integers),
    may("clear", Numbers),
];

const INFILL_PUSH: &[Field] = &[
    need("id", Text),
    need("infill", Text),
    need("members", Integers),
    need("frame", Tables(INFILL_PUSH_FRAME)),
    may("overstrength", Number),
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
    may("infill_pushes", Tables(INFILL_PUSH)),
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
    may("strip", Flag),
    may("strip_length", Number),
    may("results_by_case", Flag),
];

const FOUNDATIONS_STRAPS: &[Field] = &[
    need("id", Text),
    need("footings", Texts),
    may("weight", Number),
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

const FOUNDATION_SOIL_BEARING_LOWER_PUNCHING: &[Field] = &[
    need("coefficient", Number),
    need("adhesion", Number),
];

const FOUNDATION_SOIL_BEARING_LOWER: &[Field] = &[
    need("thickness", Number),
    need("cohesion", Number),
    need("friction_angle", Number),
    need("unit_weight", Number),
    may("punching", Table(FOUNDATION_SOIL_BEARING_LOWER_PUNCHING)),
    may("projected_area", Flag),
    may("failure_depth", Number),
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
    may("lower", Table(FOUNDATION_SOIL_BEARING_LOWER)),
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
    may("flexibility", Flag),
    need("layers", Tables(FOUNDATION_LAYER)),
];

const PILE_LAYER_ALPHA: &[Field] = &[
    need("adhesion", Number),
    may("bearing_factor", Number),
];

const PILE_LAYER_BETA: &[Field] = &[
    may("beta", Number),
    may("earth_pressure", Number),
    may("interface_angle", Number),
    may("limit", Number),
    may("bearing_factor", Number),
];

const PILE_LAYER_MEYERHOF: &[Field] = &[
    need("blows", Number),
    may("ground", Text),
];

const PILE_LAYER_BROWN: &[Field] = &[
    need("blows", Number),
];

const PILE_LAYER_ESLAMI_FELLENIUS: &[Field] = &[
    need("coefficient", Number),
];

const PILE_LAYER_NOTTINGHAM_SCHMERTMANN: &[Field] = &[
    need("ratio", Number),
    need("ground", Text),
];

const PILE_LAYER_P_Y: &[Field] = &[
    need("kind", Text),
    may("epsilon_50", Number),
    may("j", Number),
    may("subgrade_modulus", Number),
    may("factors", Rows),
    may("points", Rows),
];

const PILE_LAYER_T_Z: &[Field] = &[
    need("kind", Text),
    may("peak", Number),
    may("residual", Number),
    may("points", Pairs),
];

const PILE_LAYER: &[Field] = &[
    need("thickness", Number),
    need("unit_weight", Number),
    may("saturated_unit_weight", Number),
    may("undrained_strength", Numbers),
    may("friction_angle", Number),
    may("tension_ratio", Number),
    may("alpha", Table(PILE_LAYER_ALPHA)),
    may("beta", Table(PILE_LAYER_BETA)),
    may("meyerhof", Table(PILE_LAYER_MEYERHOF)),
    may("brown", Table(PILE_LAYER_BROWN)),
    may("eslami_fellenius", Table(PILE_LAYER_ESLAMI_FELLENIUS)),
    may("nottingham_schmertmann", Table(PILE_LAYER_NOTTINGHAM_SCHMERTMANN)),
    may("side_resistance", Numbers),
    may("consolidation", Table(FOUNDATION_LAYER_CONSOLIDATION)),
    may("p_y", Table(PILE_LAYER_P_Y)),
    may("t_z", Table(PILE_LAYER_T_Z)),
];

const PILE_SOIL_CONE: &[Field] = &[
    may("area_ratio", Number),
    need("readings", Rows),
];

const PILE_SOIL: &[Field] = &[
    need("id", Text),
    need("layers", Tables(PILE_LAYER)),
    may("water_depth", Number),
    may("water_unit_weight", Number),
    may("cone", Table(PILE_SOIL_CONE)),
];

const PILE_LOADS: &[Field] = &[
    need("id", Text),
    may("axial", Number),
    may("lateral", Number),
    may("moment", Number),
];

const PILE_CAPACITY_RESISTANCE_FACTORS: &[Field] = &[
    may("shaft", Number),
    may("toe", Number),
    may("tension", Number),
];

const PILE_CAPACITY: &[Field] = &[
    need("id", Text),
    need("shaft", Texts),
    may("toe", Text),
    may("critical_depth", Number),
    may("toe_limit", Number),
    may("displacement", Text),
    may("installation", Numbers),
    may("widths_above", Number),
    may("resistance_factors", Table(PILE_CAPACITY_RESISTANCE_FACTORS)),
    may("loads", Texts),
];

const PILE_NEUTRAL_PLANE: &[Field] = &[
    need("capacity", Text),
    may("negative_ratio", Number),
    may("toe_ratio", Number),
    may("loads", Texts),
];

const PILE_SETTLEMENT: &[Field] = &[
    need("capacity", Text),
    may("toe_curve", Pairs),
    may("ground", Pairs),
    may("toe_settlements", Numbers),
    may("profile", Flag),
    may("loads", Texts),
];

const PILE_LATERAL: &[Field] = &[
    may("head", Text),
    may("spring", Number),
    may("profile", Flag),
    may("loads", Texts),
];

const PILE_BROMS: &[Field] = &[
    need("ground", Text),
    may("strength", Number),
    may("unit_weight", Number),
    may("passive", Number),
    need("yield_moment", Number),
    need("head", Text),
    may("resistance_factor", Number),
    may("loads", Texts),
];

const PILE_BUCKLING: &[Field] = &[
    may("head", Text),
    may("spring", Number),
    may("held", Flag),
    need("ground_displacement", Number),
    may("p_multiplier", Number),
    may("loads", Texts),
];

const PILE: &[Field] = &[
    need("id", Text),
    need("soil", Text),
    may("head_depth", Number),
    need("length", Number),
    need("width", Number),
    need("perimeter", Number),
    need("toe_area", Number),
    may("area", Number),
    may("modulus", Number),
    may("inertia", Number),
    may("unit_weight", Number),
    may("spacing", Number),
    may("loads", Tables(PILE_LOADS)),
    may("capacities", Tables(PILE_CAPACITY)),
    may("neutral_plane", Table(PILE_NEUTRAL_PLANE)),
    may("settlement", Table(PILE_SETTLEMENT)),
    may("lateral", Table(PILE_LATERAL)),
    may("broms", Table(PILE_BROMS)),
    may("buckling", Table(PILE_BUCKLING)),
];

const PILE_SHAPE: &[Field] = &[
    may("diameter", Number),
    may("size", Numbers),
    may("angle", Number),
];

const PILE_GROUP_COLUMNS: &[Field] = &[
    need("id", Text),
    need("at", Numbers),
    may("shape", Table(PILE_SHAPE)),
];

const PILE_HEAD_LATERAL: &[Field] = &[
    need("displacement", Number),
    may("coupling", Number),
    may("rotation", Number),
];

const PILE_HEAD_RESISTED: &[Field] = &[
    need("compression", Number),
    may("tension", Number),
];

const PILE_HEAD: &[Field] = &[
    need("id", Text),
    may("pile", Text),
    may("axial", Number),
    may("lateral", Tables(PILE_HEAD_LATERAL)),
    may("torsion", Number),
    may("pinned", Flag),
    may("axial_factor", Number),
    may("p_multipliers", Numbers),
    need("tension", Text),
    may("capacity", Text),
    may("resisted", Table(PILE_HEAD_RESISTED)),
    may("shape", Table(PILE_SHAPE)),
];

const PILE_GROUP_PILES: &[Field] = &[
    need("id", Text),
    need("head", Text),
    need("at", Numbers),
    may("batter", Number),
    may("azimuth", Number),
];

const PILE_GROUP_CAP_SECTIONS: &[Field] = &[
    need("id", Text),
    need("point", Numbers),
    need("normal", Numbers),
];

const PILE_GROUP_CAP_PUNCHING: &[Field] = &[
    need("id", Text),
    may("column", Text),
    may("pile", Text),
    may("distance", Number),
    may("rounded", Flag),
    may("perimeter", Pairs),
];

const PILE_GROUP_CAP: &[Field] = &[
    need("outline", Pairs),
    may("weight", Number),
    may("middle", Number),
    may("sections", Tables(PILE_GROUP_CAP_SECTIONS)),
    may("punching", Tables(PILE_GROUP_CAP_PUNCHING)),
];

const PILE_GROUP_STRUTS: &[Field] = &[
    need("height", Number),
    may("spread", Number),
    may("ties", Text),
];

const PILE_GROUP_BLOCK_CAPACITY: &[Field] = &[
    need("strength", Number),
    need("efficiency", Number),
    may("resistance_factor", Number),
];

const PILE_GROUP_BLOCK_SETTLEMENT: &[Field] = &[
    need("depth", Number),
    need("spread", Number),
    need("pressure_spread", Number),
    may("bottom", Number),
    may("loads", Texts),
];

const PILE_GROUP_BLOCK: &[Field] = &[
    need("soil", Text),
    need("size", Numbers),
    may("top", Number),
    need("depth", Number),
    may("capacity", Table(PILE_GROUP_BLOCK_CAPACITY)),
    may("settlement", Table(PILE_GROUP_BLOCK_SETTLEMENT)),
];

const PILE_CONCRETE_PILES: &[Field] = &[
    need("head", Text),
    need("section", Text),
];

const PILE_CONCRETE_CUTS: &[Field] = &[
    need("cut", Text),
    need("section", Text),
    may("shear_distance", Number),
];

const PILE_CONCRETE_PUNCHING: &[Field] = &[
    may("column", Text),
    may("pile", Text),
    need("punching", Table(SLAB_PUNCHING)),
];

const PILE_CONCRETE_TIES: &[Field] = &[
    need("area", Number),
    need("strength", Number),
    may("anchorage", Table(BAR_ANCHORAGE)),
];

const PILE_CONCRETE_STRUTS: &[Field] = &[
    may("strut_stress", Number),
    may("pile_stress", Number),
    may("column_stress", Number),
    may("tie_height", Number),
];

const PILE_CONCRETE: &[Field] = &[
    need("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("piles", Tables(PILE_CONCRETE_PILES)),
    may("cuts", Tables(PILE_CONCRETE_CUTS)),
    may("punching", Tables(PILE_CONCRETE_PUNCHING)),
    may("ties", Table(PILE_CONCRETE_TIES)),
    may("struts", Table(PILE_CONCRETE_STRUTS)),
];

const PILE_GROUP: &[Field] = &[
    need("id", Text),
    need("columns", Tables(PILE_GROUP_COLUMNS)),
    need("heads", Tables(PILE_HEAD)),
    need("piles", Tables(PILE_GROUP_PILES)),
    may("cap", Table(PILE_GROUP_CAP)),
    may("struts", Table(PILE_GROUP_STRUTS)),
    may("block", Table(PILE_GROUP_BLOCK)),
    may("concrete", Table(PILE_CONCRETE)),
];

const PILE_GROUP_SUPPORT_COLUMNS: &[Field] = &[
    may("column", Text),
    need("node", Integer),
];

const PILE_GROUP_SUPPORT: &[Field] = &[
    need("group", Text),
    need("columns", Tables(PILE_GROUP_SUPPORT_COLUMNS)),
    may("along", Numbers),
    need("loads", Texts),
];

const FOUNDATION_PILES_CONCRETE_DESIGN: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
];

const FOUNDATION_PILES: &[Field] = &[
    may("soils", Tables(PILE_SOIL)),
    may("piles", Tables(PILE)),
    need("groups", Tables(PILE_GROUP)),
    need("group_supports", Tables(PILE_GROUP_SUPPORT)),
    may("concrete_design", Table(FOUNDATION_PILES_CONCRETE_DESIGN)),
];

const FOUNDATION_BASE_SPRINGS: &[Field] = &[
    need("footing", Text),
    need("shear_modulus", Number),
    need("poisson", Number),
    may("depth", Number),
];

const FOUNDATION_PULLOUT_COVER: &[Field] = &[
    need("thickness", Number),
    need("unit_weight", Number),
    may("friction", Numbers),
];

const FOUNDATION_PULLOUT_BEARING_ABOVE: &[Field] = &[
    may("shaft_area", Number),
    need("resistance", Number),
];

const FOUNDATION_PULLOUT: &[Field] = &[
    need("footing", Text),
    need("strength", Texts),
    need("cover", Tables(FOUNDATION_PULLOUT_COVER)),
    may("foundation", Number),
    may("cone_angle", Number),
    may("vertical_shear", Flag),
    may("bearing_above", Table(FOUNDATION_PULLOUT_BEARING_ABOVE)),
    may("resistance_factor", Number),
];

pub(super) const FOUNDATIONS: &[Field] = &[
    may("footings", Tables(FOUNDATION_FOOTING)),
    may("straps", Tables(FOUNDATIONS_STRAPS)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("weight_factors", Tables(FOUNDATIONS_WEIGHT_FACTORS)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("settlement", Table(FOUNDATIONS_SETTLEMENT)),
    may("piles", Table(FOUNDATION_PILES)),
    may("base_springs", Tables(FOUNDATION_BASE_SPRINGS)),
    may("pullouts", Tables(FOUNDATION_PULLOUT)),
];

const RETAINING_WALL_STEM: &[Field] = &[
    need("height", Number),
    need("top", Number),
    may("front_batter", Number),
    may("back_batter", Number),
];

const RETAINING_COURSE: &[Field] = &[
    need("height", Number),
    need("width", Number),
    may("setback", Number),
    may("unit_weight", Number),
];

const RETAINING_COUNTERFORTS: &[Field] = &[
    need("spacing", Number),
    need("thickness", Number),
    may("length", Number),
    may("top", Number),
    need("poisson", Number),
    may("heights", Numbers),
];

const RETAINING_TIE: &[Field] = &[
    need("height", Number),
    may("inclination", Number),
    need("force", Number),
];

const RETAINING_TOP_LOAD: &[Field] = &[
    need("force", Number),
    may("eccentricity", Number),
];

const RETAINING_JOINT: &[Field] = &[
    may("height", Number),
    need("friction", Number),
    may("cohesion", Number),
    may("compression", Number),
    may("tension", Number),
];

const REINFORCEMENT_LAYER: &[Field] = &[
    need("depth", Number),
    may("length", Number),
    need("strength", Number),
    may("connection", Number),
    need("pullout", Numbers),
];

const REINFORCEMENT: &[Field] = &[
    need("unit_weight", Number),
    need("friction_angle", Number),
    need("kind", Text),
    need("method", Text),
    need("stress_ratio", Numbers),
    may("transition_depth", Number),
    may("seismic_pullout", Number),
    need("layers", Tables(REINFORCEMENT_LAYER)),
    need("strength", Texts),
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
    may("rest_share", Number),
];

const RETAINING_FRONT_PASSIVE_PRESSURES: &[Field] = &[
    need("top", Number),
    need("bottom", Number),
    need("at_top", Number),
    need("at_bottom", Number),
];

const RETAINING_FRONT_PASSIVE: &[Field] = &[
    may("pressure", Table(RETAINING_PRESSURE)),
    may("pressures", Tables(RETAINING_FRONT_PASSIVE_PRESSURES)),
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
    may("stem", Table(RETAINING_WALL_STEM)),
    may("courses", Tables(RETAINING_COURSE)),
    may("counterforts", Table(RETAINING_COUNTERFORTS)),
    may("ties", Tables(RETAINING_TIE)),
    may("top_load", Table(RETAINING_TOP_LOAD)),
    may("joints", Tables(RETAINING_JOINT)),
    may("reinforcement", Table(REINFORCEMENT)),
    may("key", Table(RETAINING_WALL_KEY)),
    need("unit_weight", Number),
    need("backfill", Table(RETAINING_BACKFILL)),
    may("front", Table(RETAINING_FRONT)),
    may("passive", Number),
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
    may("breakdown", Flag),
    may("stations", Integer),
];

const PROPPED_PIECE: &[Field] = &[
    need("height", Number),
    need("thickness", Number),
];

const PROPPED_SUPPORT: &[Field] = &[
    need("depth", Number),
    may("load", Number),
    may("eccentricity", Number),
    may("inclination", Number),
];

const PROPPED_BACKFILL: &[Field] = &[
    may("depth", Number),
    need("layers", Tables(RETAINING_LAYER)),
    may("water_depth", Number),
    may("surcharge", Number),
];

const PROPPED_SEISMIC: &[Field] = &[
    need("horizontal", Number),
    need("methods", Texts),
    may("height_ratio", Number),
    may("spectral", Number),
    may("poisson", Number),
];

const PROPPED_FOOTING: &[Field] = &[
    need("front", Number),
    need("back", Number),
    need("thickness", Number),
    may("slab", Flag),
    may("uplift", Numbers),
];

const PROPPED_CUT: &[Field] = &[
    need("depth", Number),
    may("section", Text),
    may("shear_distance", Number),
];

const PROPPED_WALL_CONCRETE: &[Field] = &[
    need("strength", Texts),
    may("service", Texts),
    need("sections", Tables(PROPPED_CUT)),
];

const PROPPED_WALL: &[Field] = &[
    need("id", Text),
    need("pieces", Tables(PROPPED_PIECE)),
    need("unit_weight", Number),
    need("supports", Tables(PROPPED_SUPPORT)),
    need("foot", Text),
    may("backfill", Table(PROPPED_BACKFILL)),
    may("water_unit_weight", Number),
    may("pressure", Table(RETAINING_PRESSURE)),
    may("pressures", Tables(RETAINING_FRONT_PASSIVE_PRESSURES)),
    may("seismic", Table(PROPPED_SEISMIC)),
    may("footing", Table(PROPPED_FOOTING)),
    may("soil", Text),
    need("strength", Texts),
    may("concrete", Table(PROPPED_WALL_CONCRETE)),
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
    may("top_load", Number),
    may("tie", Number),
];

const RETAINING_CASE: &[Field] = &[
    need("id", Text),
    need("factors", Table(RETAINING_CASE_FACTORS)),
];

pub(super) const RETAINING_WALLS: &[Field] = &[
    may("walls", Tables(RETAINING_WALL)),
    may("propped_walls", Tables(PROPPED_WALL)),
    need("cases", Tables(RETAINING_CASE)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("concrete_design", Table(FOUNDATION_PILES_CONCRETE_DESIGN)),
];

const CONNECTION_GRID: &[Field] = &[
    need("count", Integers),
    need("spacing", Numbers),
    may("center", Numbers),
    may("angle", Number),
];

const CONNECTION_STIFFNESS: &[Field] = &[
    need("shear", Number),
    need("axial", Number),
];

const CONNECTION_BOLTS_STRENGTH: &[Field] = &[
    may("shear", Number),
    may("tension", Number),
    may("interaction", Number),
];

const CONNECTION_CURVE_ANGLE: &[Field] = &[
    need("angle", Number),
    need("points", Pairs),
];

const CONNECTION_CURVE: &[Field] = &[
    may("ultimate", Number),
    may("rate", Number),
    may("exponent", Number),
    may("limit", Number),
    may("points", Pairs),
    may("angles", Tables(CONNECTION_CURVE_ANGLE)),
];

const CONNECTION_BOLTS_SLIP: &[Field] = &[
    need("pretension", Number),
    need("friction", Number),
    need("surfaces", Integer),
    need("factor", Number),
    need("loss", Number),
];

const CONNECTION_BOLTS: &[Field] = &[
    need("diameter", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("hole", Number),
    may("stiffness", Table(CONNECTION_STIFFNESS)),
    may("strength", Table(CONNECTION_BOLTS_STRENGTH)),
    may("curve", Table(CONNECTION_CURVE)),
    may("slip", Table(CONNECTION_BOLTS_SLIP)),
];

const CONNECTION_WELDS_BASE: &[Field] = &[
    need("thickness", Number),
    need("strength", Number),
];

const CONNECTION_WELDS: &[Field] = &[
    need("path", Pairs),
    need("throat", Number),
    may("stiffness", Table(CONNECTION_STIFFNESS)),
    may("strength", Number),
    may("curve", Table(CONNECTION_CURVE)),
    may("pieces", Integer),
    may("base", Tables(CONNECTION_WELDS_BASE)),
];

const CONNECTION_SLOT: &[Field] = &[
    need("length", Number),
    may("angle", Number),
];

const CONNECTION_GROUP_PLATE: &[Field] = &[
    need("thickness", Number),
    need("crushing", Number),
    need("tearing", Number),
    need("loaded", Flag),
    may("size", Numbers),
    may("outline", Pairs),
    may("slot", Table(CONNECTION_SLOT)),
];

const CONNECTION_ACTION: &[Field] = &[
    need("id", Text),
    may("force", Numbers),
    may("moment", Numbers),
    may("at", Numbers),
];

const CONNECTION_GROUP: &[Field] = &[
    need("id", Text),
    need("method", Text),
    may("bolts", Tables(CONNECTION_BOLTS)),
    may("welds", Tables(CONNECTION_WELDS)),
    may("plates", Tables(CONNECTION_GROUP_PLATE)),
    may("actions", Tables(CONNECTION_ACTION)),
];

const CONNECTION_PLATE: &[Field] = &[
    need("thickness", Number),
    may("size", Numbers),
    may("outline", Pairs),
];

const CONNECTION_ANCHORS_SHEAR_BENDING: &[Field] = &[
    need("arm", Number),
    need("restraint", Number),
    need("moment", Number),
];

const CONNECTION_ANCHORS_SHEAR: &[Field] = &[
    need("strength", Number),
    may("stiffness", Number),
    may("interaction", Number),
    may("bending", Table(CONNECTION_ANCHORS_SHEAR_BENDING)),
    may("washer_group", Text),
];

const CONNECTION_ANCHORS_PRYING: &[Field] = &[
    need("arm", Number),
    need("overhang", Number),
    may("lengths", Numbers),
];

const CONNECTION_ANCHORS: &[Field] = &[
    need("stiffness", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("strength", Number),
    may("shear", Table(CONNECTION_ANCHORS_SHEAR)),
    may("prying", Table(CONNECTION_ANCHORS_PRYING)),
];

const CONNECTION_BASE_PLATE_BENDING: &[Field] = &[
    need("column", Numbers),
    may("stress", Number),
    may("anchor_width", Number),
];

const CONNECTION_FRICTION: &[Field] = &[
    need("coefficient", Number),
    may("stress", Number),
];

const CONNECTION_EDGE_LAW: &[Field] = &[
    need("coefficient", Number),
    need("distance_exponent", Number),
    may("length_exponent", Number),
    may("diameter_exponent", Number),
];

const CONNECTION_SHEAR_BREAKOUT: &[Field] = &[
    need("laws", Tables(CONNECTION_EDGE_LAW)),
    need("spread", Number),
    need("edge_factor", Number),
    need("thickness_exponent", Number),
    need("parallel_factor", Number),
    need("cracking_factor", Number),
    need("factor", Number),
    need("narrow", Flag),
    may("rows", Text),
    may("length", Number),
    may("diameter", Number),
];

const CONNECTION_LUG: &[Field] = &[
    need("direction", Numbers),
    need("width", Number),
    need("thickness", Number),
    need("top", Number),
    need("depth", Number),
    need("share", Number),
    may("at", Numbers),
    may("bearing_depth", Number),
    may("bearing_stress", Number),
    may("stress", Number),
    may("shear_stress", Number),
    may("interaction", Number),
    may("breakout", Table(CONNECTION_SHEAR_BREAKOUT)),
    may("group", Text),
];

const CONNECTION_CONCRETE: &[Field] = &[
    need("thickness", Number),
    need("strength", Number),
    need("strength_exponent", Number),
    may("size", Numbers),
    may("outline", Pairs),
];

const CONNECTION_ANCHORAGE_TENSION_BREAKOUT: &[Field] = &[
    need("coefficient", Number),
    need("depth_exponent", Number),
    need("spread", Number),
    need("edge_factor", Number),
    need("cracking_factor", Number),
    need("factor", Number),
    need("narrow", Flag),
    may("splitting_distance", Number),
];

const CONNECTION_ANCHORAGE_PULLOUT: &[Field] = &[
    may("strength", Number),
    may("bearing_area", Number),
    may("coefficient", Number),
    may("cracking_factor", Number),
    may("factor", Number),
];

const CONNECTION_ANCHORAGE_SIDE_BLOWOUT: &[Field] = &[
    need("bearing_area", Number),
    need("coefficient", Number),
    need("distance_exponent", Number),
    need("area_exponent", Number),
    need("spread", Number),
    need("edge_factor", Number),
    need("clipped", Flag),
    need("cracking_factor", Number),
    need("factor", Number),
    may("depth_ratio", Number),
];

const CONNECTION_ANCHORAGE_BOND: &[Field] = &[
    need("stress", Number),
    need("diameter", Number),
    need("distance", Number),
    need("edge_factor", Number),
    need("factor", Number),
    may("splitting_distance", Number),
];

const CONNECTION_ANCHORAGE_PRYOUT: &[Field] = &[
    need("coefficient", Number),
    need("factor", Number),
];

const CONNECTION_ANCHORAGE_INTERACTION: &[Field] = &[
    need("exponent", Number),
    need("limit", Number),
    need("steel", Flag),
    may("ignored", Number),
];

const CONNECTION_ANCHORAGE_REINFORCEMENT_TENSION: &[Field] = &[
    need("strength", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("reach", Number),
];

const CONNECTION_ANCHORAGE_REINFORCEMENT_SHEAR: &[Field] = &[
    need("direction", Numbers),
    need("strength", Number),
    may("count", Integer),
    need("offset", Number),
    may("arm", Number),
];

const CONNECTION_ANCHORAGE_REINFORCEMENT: &[Field] = &[
    may("tension", Table(CONNECTION_ANCHORAGE_REINFORCEMENT_TENSION)),
    may("shear", Tables(CONNECTION_ANCHORAGE_REINFORCEMENT_SHEAR)),
];

const CONNECTION_ANCHORAGE: &[Field] = &[
    need("depth", Number),
    may("tension_breakout", Table(CONNECTION_ANCHORAGE_TENSION_BREAKOUT)),
    may("pullout", Table(CONNECTION_ANCHORAGE_PULLOUT)),
    may("side_blowout", Table(CONNECTION_ANCHORAGE_SIDE_BLOWOUT)),
    may("bond", Table(CONNECTION_ANCHORAGE_BOND)),
    may("shear_breakout", Table(CONNECTION_SHEAR_BREAKOUT)),
    may("pryout", Table(CONNECTION_ANCHORAGE_PRYOUT)),
    may("interaction", Table(CONNECTION_ANCHORAGE_INTERACTION)),
    may("reinforcement", Table(CONNECTION_ANCHORAGE_REINFORCEMENT)),
];

const CONNECTION_BASE_PLATE: &[Field] = &[
    need("id", Text),
    need("method", Text),
    need("plate", Table(CONNECTION_PLATE)),
    need("modulus", Number),
    may("actions", Tables(CONNECTION_ACTION)),
    may("strength", Number),
    may("anchors", Tables(CONNECTION_ANCHORS)),
    may("bending", Table(CONNECTION_BASE_PLATE_BENDING)),
    may("friction", Table(CONNECTION_FRICTION)),
    may("lugs", Tables(CONNECTION_LUG)),
    may("concrete", Table(CONNECTION_CONCRETE)),
    may("anchorage", Table(CONNECTION_ANCHORAGE)),
];

const CONNECTION_PULL: &[Field] = &[
    need("id", Text),
    need("force", Number),
];

const CONNECTION_TEE_STIFFNESS: &[Field] = &[
    need("modulus", Number),
    need("bolt", Number),
];

const CONNECTION_TEE: &[Field] = &[
    need("id", Text),
    need("arm", Number),
    need("overhang", Number),
    need("lengths", Numbers),
    need("thickness", Number),
    need("stress", Number),
    need("bolt", Number),
    may("actions", Tables(CONNECTION_PULL)),
    may("stiffness", Table(CONNECTION_TEE_STIFFNESS)),
];

const CONNECTION_HELD_BOLT: &[Field] = &[
    need("id", Text),
    need("arm", Number),
    need("edge", Number),
    need("backed", Flag),
    need("thickness", Number),
    need("stress", Number),
    may("actions", Tables(CONNECTION_PULL)),
];

const CONNECTION_TURN: &[Field] = &[
    need("id", Text),
    need("moment", Number),
    may("axial", Number),
];

const CONNECTION_END_PLATE_STIFFENER: &[Field] = &[
    need("end", Number),
    may("beyond", Numbers),
];

const CONNECTION_END_PLATE: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("gage", Number),
    need("flange", Numbers),
    need("inner", Numbers),
    need("thickness", Number),
    need("stress", Number),
    may("actions", Tables(CONNECTION_TURN)),
    may("outer", Number),
    may("stiffener", Table(CONNECTION_END_PLATE_STIFFENER)),
    may("axis", Number),
];

const CONNECTION_FACE_LOAD: &[Field] = &[
    need("id", Text),
    may("force", Number),
    may("moments", Numbers),
    may("chord_stress", Number),
];

const CONNECTION_CHORD: &[Field] = &[
    need("constant", Number),
    need("linear", Number),
    need("square", Number),
    need("exponent", Number),
    need("over_width", Flag),
    need("free_in_tension", Flag),
];

const CONNECTION_PUNCHING: &[Field] = &[
    need("stress", Number),
    need("coefficient", Number),
    need("ratio", Number),
    need("full_sides", Integer),
];

const CONNECTION_BRANCH_WALLS: &[Field] = &[
    need("thickness", Number),
    need("stress", Number),
    need("coefficient", Number),
    need("ratio", Number),
    need("full_sides", Integer),
];

const CONNECTION_WEB_YIELDING: &[Field] = &[
    need("depth", Number),
    need("slope", Number),
    need("stress", Number),
    may("end_zone", Number),
];

const CONNECTION_WEB_CRIPPLING: &[Field] = &[
    need("coefficient", Number),
    need("slope", Number),
    need("offset", Number),
    need("exponent", Number),
    need("flange", Number),
    need("depth", Number),
    need("modulus", Number),
    need("stress", Number),
];

const STEEL_FACTORS: &[Field] = &[
    need("yield_stress", Number),
    need("stiffness", Number),
    need("strength", Number),
];

const CONNECTION_BUCKLING_RULE: &[Field] = &[
    need("curve", Table(STEEL_CURVE)),
    need("factors", Table(STEEL_FACTORS)),
];

const CONNECTION_WEB_BUCKLING: &[Field] = &[
    need("height", Number),
    need("modulus", Number),
    need("stress", Number),
    may("coefficient", Number),
    may("poisson", Number),
    may("width", Number),
    may("rule", Table(CONNECTION_BUCKLING_RULE)),
];

const CONNECTION_WEB_FLANGE: &[Field] = &[
    may("strength", Number),
    may("coefficient", Number),
    may("thickness", Number),
    may("stress", Number),
];

const CONNECTION_STIFFENERS_FLANGE_WELD: &[Field] = &[
    need("throat", Number),
    need("strength", Number),
];

const CONNECTION_STIFFENERS_BUCKLING: &[Field] = &[
    need("strip", Number),
    need("length", Number),
    need("modulus", Number),
    need("stress", Number),
    need("rule", Table(CONNECTION_BUCKLING_RULE)),
];

const CONNECTION_STIFFENERS: &[Field] = &[
    need("count", Integer),
    need("width", Number),
    need("thickness", Number),
    need("length", Number),
    need("stress", Number),
    need("shear_stress", Number),
    may("clip", Number),
    may("least", Number),
    may("flange_weld", Table(CONNECTION_STIFFENERS_FLANGE_WELD)),
    may("web_weld", Table(CONNECTION_STIFFENERS_FLANGE_WELD)),
    may("buckling", Table(CONNECTION_STIFFENERS_BUCKLING)),
];

const CONNECTION_WEB: &[Field] = &[
    need("thickness", Number),
    need("bearing", Number),
    may("count", Integer),
    may("end", Number),
    may("yielding", Table(CONNECTION_WEB_YIELDING)),
    may("crippling", Table(CONNECTION_WEB_CRIPPLING)),
    may("buckling", Table(CONNECTION_WEB_BUCKLING)),
    may("flange", Table(CONNECTION_WEB_FLANGE)),
    may("stiffeners", Table(CONNECTION_STIFFENERS)),
];

const CONNECTION_TUBE_FACE: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("patch", Numbers),
    need("thickness", Number),
    need("stress", Number),
    may("actions", Tables(CONNECTION_FACE_LOAD)),
    may("offset", Number),
    may("face_width", Number),
    may("chord", Table(CONNECTION_CHORD)),
    may("punching", Table(CONNECTION_PUNCHING)),
    may("branch", Table(CONNECTION_BRANCH_WALLS)),
    may("side_walls", Table(CONNECTION_WEB)),
];

const CONNECTION_CORNERS: &[Field] = &[
    need("corners", Integers),
];

const CONNECTION_YIELD_LINE: &[Field] = &[
    need("id", Text),
    need("nodes", Rows),
    need("pieces", Tables(CONNECTION_CORNERS)),
    need("thickness", Number),
    need("stress", Number),
    may("actions", Tables(CONNECTION_PULL)),
    may("fixed", Tables(CONNECTION_CORNERS)),
];

const CONNECTION_HOLES: &[Field] = &[
    need("hole", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("slot", Table(CONNECTION_SLOT)),
];

const CONNECTION_BLOCK_SHEAR: &[Field] = &[
    need("id", Text),
    need("plate", Table(CONNECTION_PLATE)),
    may("holes", Tables(CONNECTION_HOLES)),
    need("direction", Numbers),
    need("tension", Number),
    need("shear_net", Number),
    need("shear_gross", Number),
    may("actions", Tables(CONNECTION_PULL)),
    may("attached", Integers),
    may("weld_ends", Pairs),
];

const CONNECTION_WHITMORE_SECTION_NET: &[Field] = &[
    need("hole", Number),
    need("stress", Number),
];

const CONNECTION_WHITMORE_SECTION_BUCKLING_EDGES: &[Field] = &[
    need("ends", Pairs),
];

const CONNECTION_WHITMORE_SECTION_BUCKLING: &[Field] = &[
    need("factor", Number),
    need("modulus", Number),
    need("stress", Number),
    need("rule", Table(CONNECTION_BUCKLING_RULE)),
    may("edges", Tables(CONNECTION_WHITMORE_SECTION_BUCKLING_EDGES)),
    may("lengths", Text),
    may("length", Number),
];

const CONNECTION_WHITMORE_SECTION: &[Field] = &[
    need("id", Text),
    need("plate", Table(CONNECTION_PLATE)),
    need("points", Pairs),
    need("direction", Numbers),
    need("angle", Number),
    may("stress", Number),
    may("actions", Tables(CONNECTION_PULL)),
    may("net", Table(CONNECTION_WHITMORE_SECTION_NET)),
    may("buckling", Table(CONNECTION_WHITMORE_SECTION_BUCKLING)),
];

const CONNECTION_BRACE_FORCE: &[Field] = &[
    need("id", Text),
    need("force", Number),
    may("shift", Number),
    may("beam_shear", Number),
    may("beam_axial", Number),
];

const CONNECTION_FACE: &[Field] = &[
    need("length", Number),
    need("thickness", Number),
    need("normal_stress", Number),
    need("shear_stress", Number),
    may("interaction", Number),
    may("distribution", Text),
];

const CONNECTION_GUSSET: &[Field] = &[
    need("id", Text),
    need("beam", Number),
    need("column", Number),
    need("along_beam", Number),
    need("along_column", Number),
    need("angle", Number),
    may("actions", Tables(CONNECTION_BRACE_FORCE)),
    may("beam_group", Text),
    may("column_group", Text),
    may("end_group", Text),
    may("beam_face", Table(CONNECTION_FACE)),
    may("column_face", Table(CONNECTION_FACE)),
    may("beam_web", Table(CONNECTION_WEB)),
    may("column_web", Table(CONNECTION_WEB)),
];

const CONNECTION_SPLICE_SECTION: &[Field] = &[
    need("depth", Number),
    need("widths", Numbers),
    need("flanges", Numbers),
    need("web", Number),
];

const CONNECTION_SPLICE_LOAD: &[Field] = &[
    need("id", Text),
    may("axial", Number),
    may("shear", Number),
    may("moment", Number),
    may("lateral_shear", Number),
    may("lateral_moment", Number),
    may("torsion", Number),
];

const CONNECTION_SPLICE_CONTACT: &[Field] = &[
    need("stress", Number),
    need("share", Number),
];

const CONNECTION_SPLICE_SENDS: &[Field] = &[
    need("part", Text),
    need("to", Texts),
    may("factor", Number),
];

const CONNECTION_SPLICE: &[Field] = &[
    need("id", Text),
    need("section", Table(CONNECTION_SPLICE_SECTION)),
    need("sharing", Text),
    may("actions", Tables(CONNECTION_SPLICE_LOAD)),
    may("flange_strengths", Numbers),
    may("web_group", Text),
    may("top_plates", Numbers),
    may("bottom_plates", Numbers),
    may("contact", Table(CONNECTION_SPLICE_CONTACT)),
    may("sends", Tables(CONNECTION_SPLICE_SENDS)),
    may("lateral", Flag),
];

const CONNECTION_NET_SECTION: &[Field] = &[
    need("holes", Rows),
    need("normal_stress", Number),
    need("shear_stress", Number),
    may("interaction", Number),
    may("distribution", Text),
];

const CONNECTION_PLATE_BUCKLING: &[Field] = &[
    need("length", Number),
    need("thickness", Number),
    need("edges", Texts),
    need("modulus", Number),
    need("shear_modulus", Number),
    need("stress", Number),
    need("rule", Table(CONNECTION_BUCKLING_RULE)),
    may("range", Numbers),
    may("coefficient", Number),
    may("moment_factor", Number),
];

const CONNECTION_PLATE_SECTION: &[Field] = &[
    need("at", Numbers),
    need("height", Number),
    need("thickness", Number),
    may("normal_stress", Number),
    may("shear_stress", Number),
    may("interaction", Number),
    may("net", Table(CONNECTION_NET_SECTION)),
    may("buckling", Table(CONNECTION_PLATE_BUCKLING)),
];

const CONNECTION_SHEAR_PLATE_THROUGH: &[Field] = &[
    need("faces", Numbers),
    may("groups", Texts),
];

const CONNECTION_SHEAR_PLATE: &[Field] = &[
    need("id", Text),
    need("hinge", Numbers),
    may("actions", Tables(SECTION_DEMAND)),
    may("groups", Texts),
    may("sections", Tables(CONNECTION_PLATE_SECTION)),
    may("through", Table(CONNECTION_SHEAR_PLATE_THROUGH)),
];

const CONNECTION_DOUBLE_ANGLE: &[Field] = &[
    need("id", Text),
    need("web_group", Text),
    need("support_group", Text),
    may("actions", Tables(SECTION_DEMAND)),
    may("height", Number),
];

const CONNECTION_BEAM_MOMENTS: &[Field] = &[
    need("id", Text),
    need("moments", Numbers),
    may("column_shear", Number),
];

const CONNECTION_PANEL_CORNER: &[Field] = &[
    need("stiffness", Number),
    need("moment", Number),
];

const CONNECTION_DOUBLER: &[Field] = &[
    need("thickness", Number),
    need("yield_stress", Number),
    may("width", Number),
    may("shear_modulus", Number),
    may("side_weld", Table(CONNECTION_STIFFENERS_FLANGE_WELD)),
    may("end_weld", Table(CONNECTION_STIFFENERS_FLANGE_WELD)),
    may("develop", Flag),
];

const CONNECTION_PANEL: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("height", Number),
    need("thickness", Number),
    need("shear_modulus", Number),
    need("yield_stress", Number),
    may("actions", Tables(CONNECTION_BEAM_MOMENTS)),
    may("corner", Table(CONNECTION_PANEL_CORNER)),
    may("beams", Texts),
    may("doublers", Tables(CONNECTION_DOUBLER)),
];

const CONNECTION_PART: &[Field] = &[
    need("kind", Text),
    may("area", Number),
    may("length", Number),
    may("modulus", Number),
    may("stress", Number),
    may("share", Number),
    may("count", Integer),
    may("arm", Number),
    may("overhang", Number),
    may("lengths", Numbers),
    may("thickness", Number),
    may("bolt", Number),
    may("bolt_area", Number),
    may("bolt_length", Number),
    may("bolts", Integer),
    may("width", Number),
    may("height", Number),
    may("shear_modulus", Number),
    may("yield_stress", Number),
    may("shear_ratio", Number),
    may("corner", Table(CONNECTION_PANEL_CORNER)),
    may("web", Table(CONNECTION_WEB)),
    may("push", Flag),
];

const CONNECTION_SPRING: &[Field] = &[
    may("stiffness", Number),
    may("strength", Number),
    may("points", Pairs),
    may("capacity", Number),
    may("part", Table(CONNECTION_PART)),
];

const CONNECTION_COMPONENT: &[Field] = &[
    may("stiffness", Number),
    may("strength", Number),
    may("points", Pairs),
    may("capacity", Number),
    may("parallel", Tables(CONNECTION_SPRING)),
    may("part", Table(CONNECTION_PART)),
];

const CONNECTION_JOINT_ROW: &[Field] = &[
    need("height", Number),
    need("side", Text),
    need("components", Tables(CONNECTION_COMPONENT)),
];

const CONNECTION_JOINT_LOAD: &[Field] = &[
    need("id", Text),
    may("moment", Number),
    may("axial", Number),
    may("shear_ratio", Number),
];

const CONNECTION_ROW_GROUP: &[Field] = &[
    need("rows", Integers),
    need("strength", Number),
];

const CONNECTION_JOINT: &[Field] = &[
    need("id", Text),
    need("rows", Tables(CONNECTION_JOINT_ROW)),
    may("actions", Tables(CONNECTION_JOINT_LOAD)),
    may("row_groups", Tables(CONNECTION_ROW_GROUP)),
    may("rotations", Numbers),
    may("secant", Flag),
];

const CONNECTION_PUSH: &[Field] = &[
    need("id", Text),
    need("force", Number),
    may("moment", Number),
];

const CONNECTION_WEB_FORCE: &[Field] = &[
    need("id", Text),
    need("web", Table(CONNECTION_WEB)),
    may("actions", Tables(CONNECTION_PUSH)),
];

const CONNECTION_COLUMN_FLANGE: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("gage", Number),
    need("rows", Numbers),
    need("thickness", Number),
    need("stress", Number),
    may("actions", Tables(CONNECTION_TURN)),
    may("stiffener", Numbers),
    may("end", Number),
    may("axis", Number),
];

const CONNECTION_MEMBER_END: &[Field] = &[
    need("id", Text),
    may("axial", Number),
    may("shear", Number),
    may("moment", Number),
];

const CONNECTION_MEMBER_SECTION_GROSS: &[Field] = &[
    need("normal_stress", Number),
    need("shear_stress", Number),
    may("interaction", Number),
    may("distribution", Text),
];

const CONNECTION_MEMBER_SECTION: &[Field] = &[
    need("id", Text),
    may("actions", Tables(CONNECTION_MEMBER_END)),
    may("profile", Table(CONNECTION_SPLICE_SECTION)),
    may("slabs", Rows),
    may("web", Number),
    may("height", Number),
    may("eccentricity", Number),
    may("gross", Table(CONNECTION_MEMBER_SECTION_GROSS)),
    may("net", Table(CONNECTION_NET_SECTION)),
    may("buckling", Table(CONNECTION_PLATE_BUCKLING)),
];

const CONNECTION_TIE_PARTS_HOLES: &[Field] = &[
    need("at", Numbers),
    need("size", Number),
];

const CONNECTION_TIE_PARTS: &[Field] = &[
    need("width", Number),
    need("thickness", Number),
    may("count", Integer),
    may("holes", Tables(CONNECTION_TIE_PARTS_HOLES)),
];

const CONNECTION_TIE_LAG: &[Field] = &[
    may("factor", Number),
    may("eccentricity", Number),
    may("tube", Numbers),
    may("length", Number),
];

const CONNECTION_TIE_BUCKLING: &[Field] = &[
    need("length", Number),
    need("modulus", Number),
    need("stress", Number),
    need("rule", Table(CONNECTION_BUCKLING_RULE)),
    may("inertia", Number),
];

const CONNECTION_TIE: &[Field] = &[
    need("id", Text),
    may("actions", Tables(CONNECTION_PULL)),
    may("area", Number),
    may("parts", Tables(CONNECTION_TIE_PARTS)),
    may("lag", Table(CONNECTION_TIE_LAG)),
    may("stress", Number),
    may("net_stress", Number),
    may("buckling", Table(CONNECTION_TIE_BUCKLING)),
];

const CONNECTION_BRANCH: &[Field] = &[
    need("size", Numbers),
    need("angle", Number),
    may("walls", Table(CONNECTION_BRANCH_WALLS)),
    may("round", Flag),
];

const CONNECTION_BRANCH_FORCES: &[Field] = &[
    need("id", Text),
    need("forces", Numbers),
    may("chord_stress", Number),
    may("moments", Pairs),
];

const CONNECTION_TUBE_JOINT_FIT: &[Field] = &[
    need("coefficient", Number),
    need("width_exponent", Number),
    need("slenderness_exponent", Number),
];

const CONNECTION_TUBE_JOINT_GAP_SHEAR: &[Field] = &[
    need("area", Number),
    need("stress", Number),
];

const CONNECTION_TUBE_JOINT_OVERLAP_SEAM: &[Field] = &[
    need("stresses", Numbers),
    need("hidden", Number),
];

const CONNECTION_TUBE_JOINT_OVERLAP: &[Field] = &[
    need("over", Integer),
    need("length", Number),
    need("coefficient", Number),
    need("ratio", Number),
    need("full_sides", Number),
    need("full_width", Number),
    may("seam", Table(CONNECTION_TUBE_JOINT_OVERLAP_SEAM)),
];

const CONNECTION_TUBE_JOINT: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("thickness", Number),
    need("stress", Number),
    may("gap", Number),
    need("branches", Tables(CONNECTION_BRANCH)),
    may("actions", Tables(CONNECTION_BRANCH_FORCES)),
    may("clear_width", Number),
    may("fit", Table(CONNECTION_TUBE_JOINT_FIT)),
    may("punching", Table(CONNECTION_PUNCHING)),
    may("chord", Table(CONNECTION_CHORD)),
    may("gap_shear", Table(CONNECTION_TUBE_JOINT_GAP_SHEAR)),
    may("overlap", Table(CONNECTION_TUBE_JOINT_OVERLAP)),
];

const CONNECTION_HINGE_MOMENT: &[Field] = &[
    need("stress", Number),
    need("factor", Number),
    may("modulus", Number),
    may("section", Table(CONNECTION_SPLICE_SECTION)),
    may("cut", Number),
];

const CONNECTION_BEAM_LOAD: &[Field] = &[
    need("id", Text),
    may("load", Number),
    may("shear", Number),
];

const CONNECTION_BEAM_HINGE: &[Field] = &[
    need("id", Text),
    need("hinge", Table(CONNECTION_HINGE_MOMENT)),
    need("distance", Number),
    need("clear_span", Number),
    need("column", Number),
    may("actions", Tables(CONNECTION_BEAM_LOAD)),
    may("other", Table(CONNECTION_HINGE_MOMENT)),
    may("face_strength", Number),
    may("shear_strength", Number),
    may("sends", Tables(CONNECTION_SPLICE_SENDS)),
];

const CONNECTION_COLUMN_BEAM_COLUMNS: &[Field] = &[
    need("modulus", Number),
    need("area", Number),
    need("stress", Number),
    may("reach", Numbers),
];

const CONNECTION_JOINT_AXIALS: &[Field] = &[
    need("id", Text),
    need("compressions", Numbers),
    may("moments", Numbers),
];

const CONNECTION_COLUMN_BEAM: &[Field] = &[
    need("id", Text),
    need("columns", Tables(CONNECTION_COLUMN_BEAM_COLUMNS)),
    need("ratio", Number),
    may("actions", Tables(CONNECTION_JOINT_AXIALS)),
    may("beams", Texts),
];

const CONNECTION_ROUND_FIT_GAP: &[Field] = &[
    need("length", Number),
    need("slenderness", Numbers),
    need("constant", Number),
    need("power", Numbers),
    need("exponential", Numbers),
];

const CONNECTION_ROUND_FIT: &[Field] = &[
    need("coefficient", Number),
    need("width", Numbers),
    need("width_below", Number),
    need("slenderness_exponent", Number),
    may("gap", Table(CONNECTION_ROUND_FIT_GAP)),
];

const CONNECTION_ROUND_BRANCH_FIT: &[Field] = &[
    need("axial", Table(CONNECTION_ROUND_FIT)),
    may("in_plane", Table(CONNECTION_ROUND_FIT)),
    may("out_of_plane", Table(CONNECTION_ROUND_FIT)),
    may("exponents", Numbers),
];

const CONNECTION_ROUND_BRANCH: &[Field] = &[
    need("diameter", Number),
    need("angle", Number),
    may("around", Number),
    may("fit", Table(CONNECTION_ROUND_BRANCH_FIT)),
];

const CONNECTION_ROUND_JOINT_RING: &[Field] = &[
    need("length", Number),
];

const CONNECTION_ROUND_JOINT_PUNCHING: &[Field] = &[
    need("stress", Number),
];

const CONNECTION_ROUND_LOAD: &[Field] = &[
    need("id", Text),
    need("forces", Numbers),
    may("moments", Pairs),
    may("chord_stress", Number),
];

const CONNECTION_ROUND_JOINT: &[Field] = &[
    need("id", Text),
    need("diameter", Number),
    need("thickness", Number),
    need("stress", Number),
    need("branches", Tables(CONNECTION_ROUND_BRANCH)),
    may("ring", Table(CONNECTION_ROUND_JOINT_RING)),
    may("punching", Table(CONNECTION_ROUND_JOINT_PUNCHING)),
    may("chord", Table(CONNECTION_CHORD)),
    may("actions", Tables(CONNECTION_ROUND_LOAD)),
];

const CONNECTION_LAYOUT_WELDS: &[Field] = &[
    need("path", Pairs),
];

const CONNECTION_LAYOUT_ROW_SPACING: &[Field] = &[
    may("least", Number),
    may("most", Number),
];

const CONNECTION_LAYOUT_EDGES: &[Field] = &[
    need("ends", Pairs),
    may("least", Number),
    may("most", Number),
    may("least_weld", Number),
];

const CONNECTION_LAYOUT: &[Field] = &[
    need("id", Text),
    may("group", Text),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("welds", Tables(CONNECTION_LAYOUT_WELDS)),
    may("angle", Number),
    may("least_spacing", Number),
    may("row_spacing", Table(CONNECTION_LAYOUT_ROW_SPACING)),
    may("column_spacing", Table(CONNECTION_LAYOUT_ROW_SPACING)),
    may("edges", Tables(CONNECTION_LAYOUT_EDGES)),
    may("weld_length", Table(CONNECTION_LAYOUT_ROW_SPACING)),
    may("least_weld_spacing", Number),
];

const CONNECTION_NODE_FORCES_FORCES: &[Field] = &[
    may("force", Numbers),
    may("moment", Numbers),
    may("at", Numbers),
];

const CONNECTION_NODE_FORCES: &[Field] = &[
    need("id", Text),
    need("forces", Tables(CONNECTION_NODE_FORCES_FORCES)),
];

const CONNECTION_BALANCE: &[Field] = &[
    need("id", Text),
    may("force", Number),
    may("moment", Number),
    may("actions", Tables(CONNECTION_NODE_FORCES)),
];

pub(super) const CONNECTIONS: &[Field] = &[
    may("groups", Tables(CONNECTION_GROUP)),
    may("base_plates", Tables(CONNECTION_BASE_PLATE)),
    may("tees", Tables(CONNECTION_TEE)),
    may("held_bolts", Tables(CONNECTION_HELD_BOLT)),
    may("end_plates", Tables(CONNECTION_END_PLATE)),
    may("tube_faces", Tables(CONNECTION_TUBE_FACE)),
    may("yield_lines", Tables(CONNECTION_YIELD_LINE)),
    may("block_shears", Tables(CONNECTION_BLOCK_SHEAR)),
    may("whitmore_sections", Tables(CONNECTION_WHITMORE_SECTION)),
    may("gussets", Tables(CONNECTION_GUSSET)),
    may("splices", Tables(CONNECTION_SPLICE)),
    may("shear_plates", Tables(CONNECTION_SHEAR_PLATE)),
    may("double_angles", Tables(CONNECTION_DOUBLE_ANGLE)),
    may("panels", Tables(CONNECTION_PANEL)),
    may("joints", Tables(CONNECTION_JOINT)),
    may("all_limits", Flag),
    may("web_forces", Tables(CONNECTION_WEB_FORCE)),
    may("column_flanges", Tables(CONNECTION_COLUMN_FLANGE)),
    may("sections", Tables(CONNECTION_MEMBER_SECTION)),
    may("ties", Tables(CONNECTION_TIE)),
    may("tube_joints", Tables(CONNECTION_TUBE_JOINT)),
    may("beam_hinges", Tables(CONNECTION_BEAM_HINGE)),
    may("column_beams", Tables(CONNECTION_COLUMN_BEAM)),
    may("round_joints", Tables(CONNECTION_ROUND_JOINT)),
    may("layouts", Tables(CONNECTION_LAYOUT)),
    may("balances", Tables(CONNECTION_BALANCE)),
];

const CABLE_NODE: &[Field] = &[
    need("id", Text),
    need("position", Numbers),
    may("fixed", Texts),
];

const CABLE_MEMBER: &[Field] = &[
    need("id", Text),
    need("kind", Text),
    need("nodes", Texts),
    may("ea", Number),
    may("unstressed_length", Number),
    may("force", Number),
    may("force_density", Number),
    may("weight", Number),
    may("expansion", Number),
    may("acts", Text),
    may("tension_resistance", Number),
    may("compression_resistance", Number),
];

const CABLE_MEMBER_LOAD: &[Field] = &[
    need("member", Text),
    need("load", Numbers),
];

const CABLE_LOAD: &[Field] = &[
    need("id", Text),
    may("nodes", Tables(TRUSS_FORCE)),
    may("members", Tables(CABLE_MEMBER_LOAD)),
];

const CABLE_FACTORED: &[Field] = &[
    need("load", Text),
    need("factor", Number),
];

const CABLE_CONDITION: &[Field] = &[
    need("member", Text),
    may("length", Number),
    may("force", Number),
    may("unstressed_length", Number),
];

const CABLE_FORM: &[Field] = &[
    need("method", Text),
    may("loads", Tables(CABLE_FACTORED)),
    may("conditions", Tables(CABLE_CONDITION)),
];

const CABLE_SETTLEMENT: &[Field] = &[
    need("node", Text),
    need("displacement", Numbers),
];

const CABLE_CONTROL: &[Field] = &[
    need("method", Text),
    may("factors", Numbers),
    may("find_critical", Flag),
    may("node", Text),
    may("axis", Text),
    may("targets", Numbers),
    may("start_factor", Number),
    may("path_nodes", Texts),
    may("every_state", Flag),
    may("step", Number),
    may("max_step", Number),
    may("steps", Integer),
    may("unloading", Flag),
    may("load_range", Numbers),
    may("branch_steps", Integer),
];

const CABLE_CASE: &[Field] = &[
    need("id", Text),
    may("weight_factor", Number),
    may("constant", Tables(CABLE_FACTORED)),
    may("variable", Tables(CABLE_FACTORED)),
    may("temperature_change", Number),
    may("settlements", Tables(CABLE_SETTLEMENT)),
    may("control", Table(CABLE_CONTROL)),
];

const CABLE_NET: &[Field] = &[
    need("id", Text),
    need("nodes", Tables(CABLE_NODE)),
    need("members", Tables(CABLE_MEMBER)),
    may("loads", Tables(CABLE_LOAD)),
    may("form", Table(CABLE_FORM)),
    may("cases", Tables(CABLE_CASE)),
];

pub(super) const CABLE_NETWORK: &[Field] = &[
    need("networks", Tables(CABLE_NET)),
];

const LINE_CONDUCTOR: &[Field] = &[
    need("id", Text),
    need("ea", Number),
    need("weight", Number),
    need("diameter", Number),
    need("expansion", Number),
    may("strength", Number),
];

const LINE_WEATHER: &[Field] = &[
    need("id", Text),
    need("temperature", Number),
    may("ice_thickness", Number),
    may("ice_weight", Number),
    may("wind_pressure", Number),
    may("permanent_strain", Number),
];

const LINE_STRING: &[Field] = &[
    need("length", Number),
    need("weight", Number),
    may("wind_area", Number),
];

const LINE_TOWER: &[Field] = &[
    need("id", Text),
    need("position", Numbers),
    may("string", Table(LINE_STRING)),
];

const LINE_LIMIT: &[Field] = &[
    need("weather", Text),
    may("tension", Number),
    may("support_tension", Number),
];

const LINE_STRINGING: &[Field] = &[
    need("weather", Text),
    may("tension", Number),
    may("limits", Tables(LINE_LIMIT)),
];

const LINE_SPAN_STATE: &[Field] = &[
    need("tower", Text),
    may("weather", Text),
    may("broken", Flag),
];

const LINE_STATE: &[Field] = &[
    need("id", Text),
    need("weather", Text),
    may("spans", Tables(LINE_SPAN_STATE)),
];

const POWER_LINE: &[Field] = &[
    need("id", Text),
    need("conductor", Text),
    need("towers", Tables(LINE_TOWER)),
    need("stringing", Table(LINE_STRINGING)),
    need("states", Tables(LINE_STATE)),
    may("curve_points", Integer),
];

pub(super) const POWER_LINES: &[Field] = &[
    need("conductors", Tables(LINE_CONDUCTOR)),
    need("weathers", Tables(LINE_WEATHER)),
    need("lines", Tables(POWER_LINE)),
];

const TANK_WALL_LOAD_LIQUID: &[Field] = &[
    may("surface", Number),
    need("unit_weight", Number),
];

const TANK_WALL_LOAD_TEMPERATURE: &[Field] = &[
    may("mean", Number),
    may("inner_minus_outer", Number),
];

const TANK_WALL_LOAD: &[Field] = &[
    need("id", Text),
    may("liquid", Table(TANK_WALL_LOAD_LIQUID)),
    may("pressures", Tables(RETAINING_FRONT_PASSIVE_PRESSURES)),
    may("temperature", Table(TANK_WALL_LOAD_TEMPERATURE)),
];

const TANK_WALL_CASE: &[Field] = &[
    need("id", Text),
    need("factors", Tables(CABLE_FACTORED)),
];

const TANK_WALL: &[Field] = &[
    need("id", Text),
    need("radius", Number),
    need("height", Number),
    need("young", Number),
    need("poisson", Number),
    may("expansion", Number),
    may("thickness", Number),
    may("thicknesses", Pairs),
    may("top", Text),
    need("base", Text),
    may("base_stiffness", Number),
    need("loads", Tables(TANK_WALL_LOAD)),
    need("cases", Tables(TANK_WALL_CASE)),
    may("stations", Integer),
];

const TANK_FILLING: &[Field] = &[
    need("id", Text),
    may("arrangement", Text),
    may("depth", Number),
    may("depths", Numbers),
    may("outside", Flag),
];

const TANK_CELLS: &[Field] = &[
    need("id", Text),
    need("along_x", Numbers),
    need("along_y", Numbers),
    need("height", Number),
    need("unit_weight", Number),
    may("outside", Tables(RETAINING_FRONT_PASSIVE_PRESSURES)),
    need("fillings", Tables(TANK_FILLING)),
];

const TANK_FLOTATION_STATES: &[Field] = &[
    need("id", Text),
    need("weight", Number),
    need("head", Number),
];

const TANK_FLOTATION: &[Field] = &[
    need("id", Text),
    need("area", Number),
    need("water_unit_weight", Number),
    may("resistance_factor", Number),
    need("states", Tables(TANK_FLOTATION_STATES)),
];

const TANK_MOTION: &[Field] = &[
    need("id", Text),
    need("impulsive", Number),
    may("convective", Numbers),
    may("spectrum", Pairs),
    may("vertical", Number),
];

const TANK_LIQUID: &[Field] = &[
    need("id", Text),
    may("length", Number),
    may("width", Number),
    may("radius", Number),
    need("depth", Number),
    need("density", Number),
    may("gravity", Number),
    need("method", Text),
    may("modes", Integer),
    may("combine", Text),
    may("motions", Tables(TANK_MOTION)),
    may("freeboard", Number),
    may("stations", Integer),
];

const TANK_SHAKE: &[Field] = &[
    need("id", Text),
    may("accelerations", Numbers),
    may("spectrum", Pairs),
];

const ELEVATED_TANK: &[Field] = &[
    need("id", Text),
    need("liquid", Text),
    need("structure_mass", Number),
    need("structure_height", Number),
    need("floor_height", Number),
    need("support_stiffness", Number),
    need("combine", Text),
    need("motions", Tables(TANK_SHAKE)),
];

pub(super) const TANKS: &[Field] = &[
    may("walls", Tables(TANK_WALL)),
    may("cells", Tables(TANK_CELLS)),
    may("flotation", Tables(TANK_FLOTATION)),
    may("liquids", Tables(TANK_LIQUID)),
    may("elevated", Tables(ELEVATED_TANK)),
];

const BEAM_PART: &[Field] = &[
    need("modulus", Number),
    need("area", Number),
    need("inertia", Number),
    need("centroid", Number),
    may("faces", Numbers),
];

const BEAM_CONNECTORS: &[Field] = &[
    may("range", Numbers),
    need("stiffness", Number),
    may("strength", Number),
];

const BEAM_SUPPORT: &[Field] = &[
    need("at", Number),
    may("clamped", Flag),
];

const BEAM_LOAD_UNIFORM: &[Field] = &[
    may("range", Numbers),
    need("force", Number),
];

const BEAM_LOAD_POINTS: &[Field] = &[
    need("at", Number),
    need("force", Number),
];

const BEAM_LOAD: &[Field] = &[
    need("id", Text),
    may("uniform", Tables(BEAM_LOAD_UNIFORM)),
    may("points", Tables(BEAM_LOAD_POINTS)),
    may("strain", Number),
    may("lower_only", Flag),
];

const COMPOSITE_BEAM: &[Field] = &[
    need("id", Text),
    need("length", Number),
    need("upper", Table(BEAM_PART)),
    need("lower", Table(BEAM_PART)),
    may("connectors", Tables(BEAM_CONNECTORS)),
    need("supports", Tables(BEAM_SUPPORT)),
    need("loads", Tables(BEAM_LOAD)),
    may("stations", Integer),
    may("elements", Integer),
];

pub(super) const COMPOSITE_BEAMS: &[Field] = &[
    need("beams", Tables(COMPOSITE_BEAM)),
];

const SILO_HOPPER: &[Field] = &[
    need("shape", Text),
    need("half_angle", Number),
    need("outlet", Number),
    may("stations", Integer),
];

const SILO_STATE_FACTORS: &[Field] = &[
    need("horizontal", Number),
    need("friction", Number),
    need("vertical", Number),
];

const SILO_STATE_HOPPER: &[Field] = &[
    need("method", Text),
    need("wall_friction", Number),
    may("internal_angle", Number),
    may("wall_ratio", Number),
];

const SILO_STATE: &[Field] = &[
    need("id", Text),
    need("unit_weight", Number),
    need("wall_friction", Number),
    need("lateral_ratio", Number),
    may("surcharge", Number),
    may("factors", Table(SILO_STATE_FACTORS)),
    may("hopper", Table(SILO_STATE_HOPPER)),
];

const SILO: &[Field] = &[
    need("id", Text),
    may("diameter", Number),
    may("sides", Numbers),
    may("area", Number),
    may("perimeter", Number),
    need("height", Number),
    may("hopper", Table(SILO_HOPPER)),
    need("states", Tables(SILO_STATE)),
    may("stations", Integer),
];

pub(super) const SILOS: &[Field] = &[
    need("silos", Tables(SILO)),
];

const DAM_SECTION_DRAIN: &[Field] = &[
    need("x", Number),
    need("outlet", Number),
    need("effectiveness", Number),
];

const DAM_SECTION: &[Field] = &[
    need("id", Text),
    may("level", Number),
    may("point", Numbers),
    may("slope", Number),
    may("drain", Table(DAM_SECTION_DRAIN)),
    need("friction", Number),
    may("cohesion", Number),
    may("passive", Number),
];

const DAM_LOADING_SILT: &[Field] = &[
    need("level", Number),
    need("horizontal", Number),
    need("vertical", Number),
];

const DAM_LOADING_ICE: &[Field] = &[
    need("force", Number),
    need("level", Number),
];

const DAM_LOADING_EARTHQUAKE_RESERVOIR: &[Field] = &[
    need("coefficient", Number),
    need("bottom", Number),
    need("method", Text),
    may("period", Number),
    may("sound_speed", Number),
    may("peak", Number),
    may("angle", Number),
];

const DAM_LOADING_EARTHQUAKE: &[Field] = &[
    need("concrete", Number),
    may("reservoir", Table(DAM_LOADING_EARTHQUAKE_RESERVOIR)),
];

const DAM_LOADING: &[Field] = &[
    need("id", Text),
    may("headwater", Number),
    may("tailwater", Number),
    may("silt", Table(DAM_LOADING_SILT)),
    may("ice", Table(DAM_LOADING_ICE)),
    need("uplift", Text),
    may("earthquake", Table(DAM_LOADING_EARTHQUAKE)),
];

const DAM_COMBINATION_FACTORS: &[Field] = &[
    may("weight", Number),
    may("headwater", Number),
    may("tailwater", Number),
    may("silt", Number),
    may("ice", Number),
    may("uplift", Number),
    may("inertia", Number),
    may("hydrodynamic", Number),
];

const DAM_COMBINATION_LIMITS: &[Field] = &[
    need("sliding", Number),
    need("overturning", Number),
    need("compression", Number),
    may("tension", Number),
    may("compressed", Number),
];

const DAM_COMBINATION: &[Field] = &[
    need("id", Text),
    need("loading", Text),
    need("factors", Table(DAM_COMBINATION_FACTORS)),
    need("limits", Table(DAM_COMBINATION_LIMITS)),
];

const GRAVITY_DAM: &[Field] = &[
    need("id", Text),
    need("profile", Pairs),
    may("galleries", PairLists),
    need("unit_weight", Number),
    need("water_unit_weight", Number),
    need("sections", Tables(DAM_SECTION)),
    need("loadings", Tables(DAM_LOADING)),
    need("combinations", Tables(DAM_COMBINATION)),
];

pub(super) const GRAVITY_DAMS: &[Field] = &[
    need("dams", Tables(GRAVITY_DAM)),
];

const MASONRY_FACTORS: &[Field] = &[
    may("sliding", Number),
    may("diagonal", Number),
    may("toe_crushing", Number),
    may("rocking", Number),
    may("compression", Number),
    may("corner", Number),
];

const MASONRY_MATERIAL: &[Field] = &[
    need("id", Text),
    may("unit_weight", Number),
    may("modulus", Number),
    may("shear_modulus", Number),
    may("cohesion", Number),
    may("friction", Number),
    may("shear_limit", Number),
    may("interlock", Number),
    may("tension", Number),
    may("shape_factor", Number),
    may("shape_by_ratio", Flag),
    may("crushing", Number),
    may("factors", Table(MASONRY_FACTORS)),
];

const MASONRY_REINFORCEMENT: &[Field] = &[
    may("pier", Integer),
    may("section", Text),
    may("ties", Number),
    may("horizontal", Number),
    may("dowels", Number),
    may("limit", Number),
];

const MASONRY_PIER_DEMAND: &[Field] = &[
    need("id", Text),
    need("compression", Number),
    may("weight", Number),
    may("shear", Number),
];

const MASONRY_PIER: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    need("length", Number),
    need("thickness", Number),
    need("height", Number),
    may("fixed", Flag),
    may("shear_span", Number),
    may("reinforcement", Table(MASONRY_REINFORCEMENT)),
    need("demands", Tables(MASONRY_PIER_DEMAND)),
];

const MASONRY_OPENING: &[Field] = &[
    need("from", Number),
    need("to", Number),
    may("sill", Number),
    need("head", Number),
];

const MASONRY_WALL_DEMAND: &[Field] = &[
    need("id", Text),
    may("shear", Number),
    may("moment", Number),
];

const MASONRY_PERFORATED_WALL: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    need("length", Number),
    need("height", Number),
    need("thickness", Number),
    need("openings", Tables(MASONRY_OPENING)),
    may("demands", Tables(MASONRY_WALL_DEMAND)),
];

const MASONRY_STORY_WALL: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    need("start", Numbers),
    need("end", Numbers),
    need("thickness", Number),
    may("openings", Tables(MASONRY_OPENING)),
    may("stiffness", Number),
    may("dead_load", Number),
    may("live_load", Number),
    may("carries", Texts),
    may("transferred", Flag),
    may("reinforcement", Tables(MASONRY_REINFORCEMENT)),
];

const MASONRY_STORY: &[Field] = &[
    need("height", Number),
    need("floor_area", Number),
    may("extent", Pairs),
    need("walls", Tables(MASONRY_STORY_WALL)),
];

const MASONRY_LATERAL: &[Field] = &[
    need("force", Numbers),
    need("at", Numbers),
    may("torque", Number),
];

const MASONRY_CASE: &[Field] = &[
    need("id", Text),
    need("dead", Number),
    may("live", Number),
    need("lateral", Tables(MASONRY_LATERAL)),
];

const MASONRY_BUILDING: &[Field] = &[
    need("id", Text),
    need("floor", Text),
    may("torsion_helps", Flag),
    need("stories", Tables(MASONRY_STORY)),
    need("cases", Tables(MASONRY_CASE)),
];

const MASONRY_FRAME: &[Field] = &[
    need("column_length", Number),
    need("beam_length", Number),
    need("overstrength", Number),
];

const MASONRY_INFILL: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    need("length", Number),
    need("height", Number),
    need("thickness", Number),
    may("modulus", Number),
    need("compression", Number),
    need("corner", Number),
    may("weight", Number),
    may("width_method", Text),
    may("width", Number),
    need("column_stiffness", Number),
    need("beam_stiffness", Number),
    may("column_height", Number),
    may("frame", Table(MASONRY_FRAME)),
    may("demands", Tables(CONNECTION_PULL)),
];

const MASONRY_PRESSURE: &[Field] = &[
    need("id", Text),
    need("pressure", Number),
];

const MASONRY_ARCH: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    need("span", Number),
    need("thickness", Number),
    need("centroid", Number),
    may("contact", Number),
    may("best_contact", Flag),
    need("gap", Number),
    may("support_stiffness", Number),
    need("factor", Number),
    may("demands", Tables(MASONRY_PRESSURE)),
];

const MASONRY_SIDES: &[Field] = &[
    may("left", Number),
    may("right", Number),
    may("bottom", Number),
    may("top", Number),
];

const MASONRY_PANEL: &[Field] = &[
    need("id", Text),
    need("length", Number),
    need("height", Number),
    need("horizontal", Number),
    need("vertical", Number),
    need("sides", Table(MASONRY_SIDES)),
    need("factor", Number),
    may("demands", Tables(MASONRY_PRESSURE)),
];

const MASONRY_SLENDER_DEMAND: &[Field] = &[
    need("id", Text),
    need("compression", Number),
    may("pressure", Number),
];

const MASONRY_SLENDER_WALL: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    need("height", Number),
    need("thickness", Number),
    need("eccentricities", Numbers),
    need("factor", Number),
    need("demands", Tables(MASONRY_SLENDER_DEMAND)),
];

const MASONRY_COURSE: &[Field] = &[
    need("between", Numbers),
    need("faces", Numbers),
    need("weight", Number),
];

const MASONRY_FACADE_LOAD: &[Field] = &[
    need("at", Numbers),
    may("weight", Number),
    may("inertia", Number),
    may("push", Number),
];

const MASONRY_CURVE: &[Field] = &[
    need("follow", Numbers),
    need("points", Integer),
];

const MASONRY_MECHANISM: &[Field] = &[
    need("id", Text),
    need("kind", Text),
    may("height", Number),
    may("demand", Number),
    may("curve", Table(MASONRY_CURVE)),
];

const MASONRY_FACADE: &[Field] = &[
    need("id", Text),
    need("courses", Tables(MASONRY_COURSE)),
    may("loads", Tables(MASONRY_FACADE_LOAD)),
    need("inset", Number),
    need("mechanisms", Tables(MASONRY_MECHANISM)),
];

pub(super) const MASONRY_OPTIONS: &[Field] = &[
    may("masonries", Tables(MASONRY_MATERIAL)),
    may("piers", Tables(MASONRY_PIER)),
    may("perforated_walls", Tables(MASONRY_PERFORATED_WALL)),
    may("buildings", Tables(MASONRY_BUILDING)),
    may("infills", Tables(MASONRY_INFILL)),
    may("arches", Tables(MASONRY_ARCH)),
    may("panels", Tables(MASONRY_PANEL)),
    may("slender_walls", Tables(MASONRY_SLENDER_WALL)),
    may("facades", Tables(MASONRY_FACADE)),
    may("concrete_design", Table(FOUNDATION_PILES_CONCRETE_DESIGN)),
];

const STEEL_PLATE: &[Field] = &[
    need("from", Numbers),
    need("to", Numbers),
    need("thickness", Number),
];

pub(super) const STEEL_SHAPE: &[Field] = &[
    need("kind", Text),
    may("height", Number),
    may("flange_width", Number),
    may("flange_thickness", Number),
    may("web_thickness", Number),
    may("fillet", Number),
    may("bottom_width", Number),
    may("bottom_thickness", Number),
    may("width", Number),
    may("thickness", Number),
    may("diameter", Number),
    may("plates", Tables(STEEL_PLATE)),
    may("points", Pairs),
    may("radius", Number),
    may("closed", Flag),
];

const STEEL_PROFILE_PROPERTIES: &[Field] = &[
    may("area", Number),
    may("iy", Number),
    may("iz", Number),
    may("torsion", Number),
    may("warping", Number),
    may("elastic_moduli", Numbers),
    may("plastic_moduli", Numbers),
];

const STEEL_PROFILE: &[Field] = &[
    need("id", Text),
    need("shape", Table(STEEL_SHAPE)),
    may("properties", Table(STEEL_PROFILE_PROPERTIES)),
    may("shear_areas", Numbers),
    may("wall_widths", Numbers),
    may("elastic_shear_areas", Flag),
];

const STEEL_GRADE: &[Field] = &[
    need("id", Text),
    need("modulus", Number),
    need("shear_modulus", Number),
    need("yield_stress", Number),
    may("ultimate_stress", Number),
];

const STEEL_RULES_TENSION: &[Field] = &[
    need("yielding", Number),
    may("rupture", Number),
];

const STEEL_RULES_COMPRESSION_WALLS: &[Field] = &[
    may("internal", Number),
    may("outstand", Number),
    may("round", Number),
];

const STEEL_RULES_COMPRESSION: &[Field] = &[
    need("factors", Table(STEEL_FACTORS)),
    need("strong", Table(STEEL_CURVE)),
    need("weak", Table(STEEL_CURVE)),
    need("twist", Table(STEEL_CURVE)),
    need("walls", Table(STEEL_RULES_COMPRESSION_WALLS)),
];

const STEEL_RULES_BENDING_WALLS: &[Field] = &[
    may("internal", Rows),
    may("outstand", Rows),
    may("round", Numbers),
];

const STEEL_RULES_BENDING_LATERAL_LINE: &[Field] = &[
    need("plastic_length", Number),
    need("elastic_share", Number),
];

const STEEL_RULES_BENDING_LATERAL: &[Field] = &[
    may("curve", Table(STEEL_CURVE)),
    may("line", Table(STEEL_RULES_BENDING_LATERAL_LINE)),
];

const STEEL_RULES_BENDING: &[Field] = &[
    need("factors", Table(STEEL_FACTORS)),
    need("walls", Table(STEEL_RULES_BENDING_WALLS)),
    need("gradual", Flag),
    need("elastic_share", Number),
    may("shape_factor", Number),
    need("lateral", Table(STEEL_RULES_BENDING_LATERAL)),
];

const STEEL_RULES_SHEAR: &[Field] = &[
    need("factors", Table(STEEL_FACTORS)),
    need("curve", Table(STEEL_CURVE)),
];

const STEEL_RULES_EFFECTIVE_WIDTH: &[Field] = &[
    need("internal", Table(STEEL_CURVE)),
    need("outstand", Table(STEEL_CURVE)),
    need("near_share", Number),
    need("stress", Text),
];

const STEEL_RULES_INTERACTION: &[Field] = &[
    may("axial_from", Number),
    may("axial_to", Number),
    need("coefficients", Numbers),
    need("exponents", Numbers),
];

const STEEL_RULES: &[Field] = &[
    need("id", Text),
    need("tension", Table(STEEL_RULES_TENSION)),
    need("compression", Table(STEEL_RULES_COMPRESSION)),
    need("bending", Table(STEEL_RULES_BENDING)),
    need("shear", Table(STEEL_RULES_SHEAR)),
    may("effective_width", Table(STEEL_RULES_EFFECTIVE_WIDTH)),
    need("interaction", Tables(STEEL_RULES_INTERACTION)),
    may("amplification", Number),
    may("section", Number),
];

const STEEL_LENGTHS: &[Field] = &[
    need("strong", Number),
    need("weak", Number),
    need("twist", Number),
];

const STEEL_SPAN: &[Field] = &[
    may("range", Numbers),
    may("lengths", Table(STEEL_LENGTHS)),
    may("length_factors", Table(STEEL_LENGTHS)),
    may("moment_factor", Number),
    may("load_height", Number),
    may("height_factor", Number),
    may("monosymmetry_factor", Number),
    may("growth_factors", Numbers),
];

const STEEL_SUPPORT_SPRINGS: &[Field] = &[
    need("movement", Text),
    need("stiffness", Number),
];

const STEEL_SUPPORT: &[Field] = &[
    need("position", Number),
    may("holds", Texts),
    may("springs", Tables(STEEL_SUPPORT_SPRINGS)),
    may("point", Numbers),
];

const STEEL_BUCKLING: &[Field] = &[
    may("spans", Tables(STEEL_SPAN)),
    may("supports", Tables(STEEL_SUPPORT)),
    may("load_point", Numbers),
    may("growth_factors", Numbers),
];

const STEEL_LOAD_POINTS: &[Field] = &[
    may("position", Number),
    need("force", Numbers),
];

const STEEL_LOAD: &[Field] = &[
    need("id", Text),
    need("points", Tables(STEEL_LOAD_POINTS)),
];

const STEEL_MEMBER: &[Field] = &[
    need("id", Text),
    need("profiles", Texts),
    need("steel", Text),
    need("rules", Text),
    need("buckling", Table(STEEL_BUCKLING)),
    may("net_area_share", Number),
    need("length", Number),
    may("loads", Tables(STEEL_LOAD)),
];

pub(super) const STEEL_MEMBERS: &[Field] = &[
    need("profiles", Tables(STEEL_PROFILE)),
    may("steels", Tables(STEEL_GRADE)),
    may("rules", Tables(STEEL_RULES)),
    may("members", Tables(STEEL_MEMBER)),
];

const STEEL_GROUP: &[Field] = &[
    need("members", Integers),
    need("profiles", Texts),
    need("steel", Text),
    need("rules", Text),
    need("strength", Texts),
    need("buckling", Table(STEEL_BUCKLING)),
    may("net_area_share", Number),
];

pub(super) const STEEL_DESIGN: &[Field] = &[
    need("profiles", Tables(STEEL_PROFILE)),
    need("steels", Tables(STEEL_GRADE)),
    need("rules", Tables(STEEL_RULES)),
    need("members", Tables(STEEL_GROUP)),
];

const SLOPE_SOIL_CONSOLIDATED_UNDRAINED: &[Field] = &[
    need("cohesion", Number),
    need("friction_angle", Number),
];

const SLOPE_SOIL: &[Field] = &[
    need("id", Text),
    need("unit_weight", Number),
    may("saturated_unit_weight", Number),
    may("cohesion", Number),
    may("friction_angle", Number),
    may("undrained_strength", Number),
    may("strength_gradient", Number),
    may("strength_from", Text),
    may("strength_level", Number),
    may("pore_pressure_ratio", Number),
    may("dry", Flag),
    may("consolidated_undrained", Table(SLOPE_SOIL_CONSOLIDATED_UNDRAINED)),
];

const SLOPE_REGIONS: &[Field] = &[
    need("soil", Text),
    need("outline", Pairs),
];

const SLOPE_STATE_WATER: &[Field] = &[
    need("line", Pairs),
    need("unit_weight", Number),
    may("pressure", Text),
];

const SLOPE_STATE_SURCHARGES: &[Field] = &[
    need("from", Number),
    need("to", Number),
    need("pressure", Number),
];

const SLOPE_STATE_CRACK: &[Field] = &[
    need("depth", Number),
    may("water_height", Number),
    may("water_unit_weight", Number),
];

const SLOPE_STATE_SEISMIC: &[Field] = &[
    need("horizontal", Number),
    may("vertical", Number),
];

const SLOPE_STATE_REPLACEMENTS: &[Field] = &[
    need("soil", Text),
    need("by", Text),
];

const SLOPE_STATE: &[Field] = &[
    need("id", Text),
    may("water", Table(SLOPE_STATE_WATER)),
    may("surcharges", Tables(SLOPE_STATE_SURCHARGES)),
    may("crack", Table(SLOPE_STATE_CRACK)),
    may("seismic", Table(SLOPE_STATE_SEISMIC)),
    may("replacements", Tables(SLOPE_STATE_REPLACEMENTS)),
    may("consolidated_in", Text),
    may("required_factor", Number),
];

const SLOPE_ANCHOR_BOND: &[Field] = &[
    need("length", Number),
    need("resistance", Number),
];

const SLOPE_ANCHOR: &[Field] = &[
    need("id", Text),
    need("head", Numbers),
    need("end", Numbers),
    need("force", Number),
    need("action", Text),
    may("bond", Table(SLOPE_ANCHOR_BOND)),
    may("head_strength", Number),
];

const SLOPE_SURFACE: &[Field] = &[
    need("id", Text),
    may("center", Numbers),
    may("radius", Number),
    may("points", Pairs),
    may("axis", Numbers),
    may("refine", Flag),
];

const SLOPE_SEARCH: &[Field] = &[
    need("toe", Numbers),
    need("crest", Numbers),
    may("minimum_depth", Number),
    may("divisions", Integer),
    may("refine_vertices", Integer),
];

const SLOPE: &[Field] = &[
    need("id", Text),
    need("regions", Tables(SLOPE_REGIONS)),
    need("states", Tables(SLOPE_STATE)),
    need("methods", Texts),
    may("side_force", Pairs),
    may("anchors", Tables(SLOPE_ANCHOR)),
    may("surfaces", Tables(SLOPE_SURFACE)),
    may("search", Table(SLOPE_SEARCH)),
    may("slices", Integer),
    may("critical_acceleration", Flag),
    may("forces", Flag),
    may("anchor_forces", Flag),
];

const INFINITE_SLOPE_SEEPAGE: &[Field] = &[
    need("height", Number),
    need("unit_weight", Number),
    may("flow", Number),
];

const INFINITE_SLOPE: &[Field] = &[
    need("id", Text),
    need("inclination", Number),
    need("depth", Number),
    need("unit_weight", Number),
    need("friction_angle", Number),
    may("cohesion", Number),
    may("pore_pressure", Number),
    may("seepage", Table(INFINITE_SLOPE_SEEPAGE)),
    may("seismic", Table(SLOPE_STATE_SEISMIC)),
];

const MOTION_RECORD: &[Field] = &[
    need("id", Text),
    need("step", Number),
    need("accelerations", Numbers),
];

pub(super) const SLOPES_OPTIONS: &[Field] = &[
    may("soils", Tables(SLOPE_SOIL)),
    may("slopes", Tables(SLOPE)),
    may("infinite_slopes", Tables(INFINITE_SLOPE)),
    may("records", Tables(MOTION_RECORD)),
    may("gravity", Number),
];

const LIQUEFACTION_OPTIONS_EARTHQUAKES: &[Field] = &[
    need("id", Text),
    need("acceleration", Number),
    need("magnitude", Number),
];

const LIQUEFACTION_LAYER: &[Field] = &[
    need("id", Text),
    need("top", Number),
    need("bottom", Number),
    may("depth", Number),
    may("total_stress", Number),
    may("effective_stress", Number),
    may("blows", Number),
    may("tip", Number),
    may("sleeve", Number),
    may("velocity", Number),
    may("cementation", Number),
    may("fines", Number),
    may("reduction", Number),
    may("overburden_exponent", Number),
    may("excluded", Flag),
];

const LIQUEFACTION_GROUND_LAYERS: &[Field] = &[
    need("thickness", Number),
    need("unit_weight", Number),
    may("saturated_unit_weight", Number),
];

const LIQUEFACTION_GROUND: &[Field] = &[
    need("water_depth", Number),
    need("water_unit_weight", Number),
    need("layers", Tables(LIQUEFACTION_GROUND_LAYERS)),
];

const LIQUEFACTION_PROFILE: &[Field] = &[
    need("id", Text),
    need("layers", Tables(LIQUEFACTION_LAYER)),
    need("correlations", Texts),
    may("ground", Table(LIQUEFACTION_GROUND)),
    may("overburden_exponent", Number),
    may("magnitude_scaling", Text),
];

pub(super) const LIQUEFACTION_OPTIONS: &[Field] = &[
    need("earthquakes", Tables(LIQUEFACTION_OPTIONS_EARTHQUAKES)),
    need("profiles", Tables(LIQUEFACTION_PROFILE)),
];

const WALL_LAW: &[Field] = &[
    need("coefficient", Number),
    may("constant", Number),
];

const SHEET_WALL_LAYER: &[Field] = &[
    need("thickness", Number),
    need("unit_weight", Number),
    may("saturated_unit_weight", Number),
    may("friction_angle", Number),
    may("cohesion", Number),
    may("undrained_strength", Number),
    may("strength_gradient", Number),
    may("active", Table(WALL_LAW)),
    may("passive", Table(WALL_LAW)),
    may("at_rest", Number),
    may("subgrade", Number),
];

const SHEET_WALL_CONDITIONS: &[Field] = &[
    need("excavation", Number),
    may("surcharge", Number),
    may("excavation_surcharge", Number),
    may("water_behind", Number),
    may("water_front", Number),
    may("seepage", Flag),
    may("pressures", Tables(RETAINING_FRONT_PASSIVE_PRESSURES)),
];

const SHEET_WALL_STATE: &[Field] = &[
    need("id", Text),
    need("conditions", Table(SHEET_WALL_CONDITIONS)),
    need("passive_factor", Number),
    may("support_depth", Number),
];

const SHEET_WALL_SUPPORT: &[Field] = &[
    need("id", Text),
    need("depth", Number),
    need("stiffness", Number),
    may("preload", Number),
    may("strength", Number),
];

const SHEET_WALL_STAGE: &[Field] = &[
    need("id", Text),
    need("conditions", Table(SHEET_WALL_CONDITIONS)),
    may("place", Tables(SHEET_WALL_SUPPORT)),
    may("remove", Texts),
];

const SHEET_WALL_STAGED: &[Field] = &[
    need("length", Number),
    need("stiffness", Number),
    need("mesh", Number),
    need("stages", Tables(SHEET_WALL_STAGE)),
    may("initial_water", Number),
    may("soil_pressures", Flag),
];

const SHEET_WALL: &[Field] = &[
    need("id", Text),
    need("layers", Tables(SHEET_WALL_LAYER)),
    may("water_unit_weight", Number),
    may("methods", Texts),
    may("states", Tables(SHEET_WALL_STATE)),
    may("stations", Integer),
    may("staged", Table(SHEET_WALL_STAGED)),
];

const EXCAVATION_BOTTOM: &[Field] = &[
    need("id", Text),
    need("excavation", Number),
    need("width", Number),
    need("unit_weight", Number),
    need("strength", Number),
    may("length", Number),
    may("surcharge", Number),
    may("side_strength", Number),
    may("firm_depth", Number),
];

const EXCAVATION_PIPING: &[Field] = &[
    need("id", Text),
    need("head", Number),
    need("embedment", Number),
    need("saturated_unit_weight", Number),
    need("water_unit_weight", Number),
];

const ANCHOR_LENGTH: &[Field] = &[
    need("id", Text),
    need("depth", Number),
    need("wedge_depth", Number),
    need("friction_angle", Number),
    may("inclination", Number),
];

pub(super) const SHEET_WALLS_OPTIONS: &[Field] = &[
    may("walls", Tables(SHEET_WALL)),
    may("bottoms", Tables(EXCAVATION_BOTTOM)),
    may("piping", Tables(EXCAVATION_PIPING)),
    may("anchors", Tables(ANCHOR_LENGTH)),
];

const SITE_LAYER: &[Field] = &[
    need("id", Text),
    need("thickness", Number),
    need("density", Number),
    need("velocity", Number),
    may("curve", Text),
    may("damping", Number),
];

const SITE_COLUMN_ROCK: &[Field] = &[
    need("kind", Text),
    may("density", Number),
    may("velocity", Number),
    may("damping", Number),
];

const SITE_COLUMN: &[Field] = &[
    need("id", Text),
    need("layers", Tables(SITE_LAYER)),
    need("rock", Table(SITE_COLUMN_ROCK)),
];

const SITE_RECORD: &[Field] = &[
    need("id", Text),
    need("step", Number),
    need("accelerations", Numbers),
    need("place", Text),
    need("strain_ratio", Number),
    may("factor", Number),
];

const SOIL_CURVE: &[Field] = &[
    need("id", Text),
    need("points", Rows),
];

pub(super) const SITE_RESPONSE_OPTIONS: &[Field] = &[
    need("columns", Tables(SITE_COLUMN)),
    need("records", Tables(SITE_RECORD)),
    may("curves", Tables(SOIL_CURVE)),
    may("tolerance", Number),
    may("max_iterations", Integer),
    may("frequencies", Numbers),
    may("histories", Flag),
];

const PILE_GROUP_LOAD_LOADS_FORCES: &[Field] = &[
    may("column", Text),
    need("force", Numbers),
    may("moment", Numbers),
];

const PILE_GROUP_LOAD_LOADS: &[Field] = &[
    need("id", Text),
    need("forces", Tables(PILE_GROUP_LOAD_LOADS_FORCES)),
    may("weight_factor", Number),
];

const PILE_GROUP_LOAD: &[Field] = &[
    need("group", Text),
    need("loads", Tables(PILE_GROUP_LOAD_LOADS)),
];

pub(super) const PILES: &[Field] = &[
    may("soils", Tables(PILE_SOIL)),
    may("piles", Tables(PILE)),
    may("groups", Tables(PILE_GROUP)),
    may("group_loads", Tables(PILE_GROUP_LOAD)),
    may("concrete_design", Table(FOUNDATION_PILES_CONCRETE_DESIGN)),
];

const RAYLEIGH: &[Field] = &[
    may("mass", Number),
    may("stiffness", Number),
    may("frequencies", Numbers),
    may("ratios", Numbers),
];

const GROUND_MOTION: &[Field] = &[
    need("direction", Numbers),
    need("accelerations", Numbers),
];

const TIME_FUNCTION: &[Field] = &[
    need("id", Text),
    need("points", Pairs),
];

const TIME_FORCE: &[Field] = &[
    need("case", Text),
    need("function", Text),
    need("factor", Number),
    may("delay", Number),
];

const NODE_VALUE: &[Field] = &[
    need("node", Integer),
    need("dof", Text),
    need("value", Number),
];

const TERM: &[Field] = &[
    need("case", Text),
    need("factor", Number),
];

const INITIAL_MOTION: &[Field] = &[
    may("displacements", Tables(NODE_VALUE)),
    may("velocities", Tables(NODE_VALUE)),
    may("released", Tables(TERM)),
];

const DAMPER: &[Field] = &[
    need("id", Text),
    need("node", Integer),
    may("other_node", Integer),
    need("direction", Numbers),
    need("coefficient", Number),
    may("rotation", Flag),
];

const PART_DAMPING: &[Field] = &[
    may("members", Integers),
    may("shells", Integers),
    may("stiffness", Number),
    may("loss_factor", Number),
    may("elastic_part", Flag),
];

const TIME_HISTORY_DIRECT: &[Field] = &[
    need("rule", Text),
    may("alpha", Number),
    may("beta", Number),
    may("gamma", Number),
    may("substeps", Integer),
    may("dampers", Tables(DAMPER)),
    may("part_damping", Tables(PART_DAMPING)),
];

const POWER_DAMPER: &[Field] = &[
    need("id", Text),
    need("node", Integer),
    may("other_node", Integer),
    need("direction", Numbers),
    need("coefficient", Number),
    may("exponent", Number),
    may("rotation", Flag),
];

const HINGE_PLACE: &[Field] = &[
    need("member", Integer),
    need("end", Text),
];

const HISTORY_STATES: &[Field] = &[
    may("every", Integer),
    may("hinges", Tables(HINGE_PLACE)),
    may("isolators", Integers),
    may("stories", Flag),
];

const ENERGY_GROUP: &[Field] = &[
    need("id", Text),
    may("members", Integers),
    may("shells", Integers),
    may("dampers", Texts),
];

const TIME_HISTORY_NONLINEAR: &[Field] = &[
    need("tolerance", Number),
    need("max_iterations", Integer),
    may("second_order", Flag),
    may("dampers", Tables(POWER_DAMPER)),
    may("ritz_vectors", Integer),
    may("ritz_tolerance", Number),
    may("histories", Table(HISTORY_STATES)),
    may("energy_groups", Tables(ENERGY_GROUP)),
    may("rotation_limit", Number),
    may("damping_state", Text),
];

const MASSSOURCE: &[Field] = &[
    need("method", Text),
    need("case", Text),
    need("factor", Number),
    need("direction", Numbers),
    need("gravity", Number),
    may("additional_cases", Tables(TERM)),
];

pub(super) const TIME_HISTORY_OPTIONS: &[Field] = &[
    may("mode_count", Integer),
    need("mass_kind", Text),
    may("damping", Number),
    may("mode_damping", Numbers),
    may("rayleigh", Table(RAYLEIGH)),
    need("time_step", Number),
    may("steps", Integer),
    may("motions", Tables(GROUND_MOTION)),
    may("functions", Tables(TIME_FUNCTION)),
    may("forces", Tables(TIME_FORCE)),
    may("initial", Table(INITIAL_MOTION)),
    may("direct", Table(TIME_HISTORY_DIRECT)),
    may("nonlinear", Table(TIME_HISTORY_NONLINEAR)),
    need("history_nodes", Integers),
    may("history_members", Integers),
    may("static_loads", Tables(TERM)),
    may("mass_source", Table(MASSSOURCE)),
];

const HARMONIC_LOAD: &[Field] = &[
    may("case", Text),
    may("direction", Numbers),
    may("factor", Number),
    may("factors", Numbers),
    may("unbalance", Number),
    may("phase", Number),
];

const HARMONIC_DIRECT: &[Field] = &[
    may("dampers", Tables(DAMPER)),
    may("part_damping", Tables(PART_DAMPING)),
];

pub(super) const HARMONIC_OPTIONS: &[Field] = &[
    may("mode_count", Integer),
    need("mass_kind", Text),
    may("damping", Number),
    may("mode_damping", Numbers),
    may("rayleigh", Table(RAYLEIGH)),
    may("loss_factor", Number),
    need("frequencies", Numbers),
    need("loads", Tables(HARMONIC_LOAD)),
    may("direct", Table(HARMONIC_DIRECT)),
    may("history_nodes", Integers),
    may("history_members", Integers),
    may("static_loads", Tables(TERM)),
    may("mass_source", Table(MASSSOURCE)),
];

const RANDOM_SOURCE: &[Field] = &[
    need("id", Text),
    may("case", Text),
    may("direction", Numbers),
    need("density", Pairs),
];

const RANDOM_CORRELATION: &[Field] = &[
    need("sources", Texts),
    need("density", Pairs),
];

const GUST_POINT: &[Field] = &[
    need("case", Text),
    need("position", Numbers),
    need("mean_speed", Number),
    need("turbulence", Pairs),
];

const GUSTS: &[Field] = &[
    need("points", Tables(GUST_POINT)),
    need("decay", Numbers),
];

pub(super) const RANDOM_VIBRATION_OPTIONS: &[Field] = &[
    need("mode_count", Integer),
    need("mass_kind", Text),
    may("damping", Number),
    may("mode_damping", Numbers),
    may("rayleigh", Table(RAYLEIGH)),
    need("duration", Number),
    may("sources", Tables(RANDOM_SOURCE)),
    may("correlations", Tables(RANDOM_CORRELATION)),
    may("gusts", Table(GUSTS)),
    may("acceleration_weight", Pairs),
    may("history_nodes", Integers),
    may("static_loads", Tables(TERM)),
    may("mass_source", Table(MASSSOURCE)),
];

const MOVING_TRAIN: &[Field] = &[
    need("id", Text),
    need("axles", Pairs),
];

const MOVING_CROSSING: &[Field] = &[
    need("id", Text),
    need("train", Text),
    may("speed", Number),
];

const MOVING_CONTROL: &[Field] = &[
    need("id", Text),
    may("member", Integer),
    may("position", Number),
    may("force", Text),
    may("node", Integer),
    may("dof", Text),
];

const MOVING_DYNAMIC: &[Field] = &[
    need("mode_count", Integer),
    need("mass_kind", Text),
    may("damping", Number),
    may("mode_damping", Numbers),
    may("rayleigh", Table(RAYLEIGH)),
    need("time_step", Number),
    need("tail", Number),
];

pub(super) const MOVING_LOADS_OPTIONS: &[Field] = &[
    need("line", Integers),
    need("direction", Numbers),
    need("spacing", Number),
    need("trains", Tables(MOVING_TRAIN)),
    need("crossings", Tables(MOVING_CROSSING)),
    may("controls", Tables(MOVING_CONTROL)),
    may("dynamic", Table(MOVING_DYNAMIC)),
    may("history_nodes", Integers),
    may("static_loads", Tables(TERM)),
    may("mass_source", Table(MASSSOURCE)),
];

const STEP_HARMONIC: &[Field] = &[
    need("multiple", Number),
    need("coefficient", Number),
    may("phase", Number),
];

const FOOTFALL_WALK: &[Field] = &[
    need("duration", Number),
    need("window", Number),
];

const FOOTFALL_IMPULSE: &[Field] = &[
    need("impulses", Pairs),
    need("duration", Number),
];

pub(super) const FOOTFALL_OPTIONS: &[Field] = &[
    need("mode_count", Integer),
    need("mass_kind", Text),
    may("damping", Number),
    may("mode_damping", Numbers),
    may("rayleigh", Table(RAYLEIGH)),
    need("weight", Table(TERM)),
    need("harmonics", Tables(STEP_HARMONIC)),
    need("paces", Numbers),
    may("walk", Table(FOOTFALL_WALK)),
    may("impulse", Table(FOOTFALL_IMPULSE)),
    need("history_nodes", Integers),
    may("mass_source", Table(MASSSOURCE)),
];

const NODE_MODULUS: &[Field] = &[
    need("node", Integer),
    need("modulus", Number),
];

pub(super) const SHELL_BED: &[Field] = &[
    need("id", Text),
    need("shells", Integers),
    need("modulus", Number),
    may("node_moduli", Tables(NODE_MODULUS)),
    may("friction", Number),
    may("shear_stiffness", Number),
    may("beyond", Flag),
    may("toward", Numbers),
    may("compression_only", Flag),
];

pub(super) const MEMBER_BED: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    may("width", Number),
    may("toward", Numbers),
    may("stations", Integer),
    may("compression_only", Flag),
];

pub(super) const SHELL_MATERIAL: &[Field] = &[
    need("id", Text),
    need("modulus", Number),
    may("modulus_across", Number),
    may("poisson", Number),
    may("shear_modulus", Number),
    may("transverse_shear", Numbers),
    may("density", Number),
    may("expansion", Numbers),
];

const SHELL_LAYER: &[Field] = &[
    need("material", Text),
    need("thickness", Number),
    may("angle", Number),
];

const SHELL_RIBS: &[Field] = &[
    need("material", Text),
    need("width", Number),
    need("depth", Number),
    need("spacing", Number),
];

const SHELL_DECK: &[Field] = &[
    need("material", Text),
    need("area", Number),
    need("inertia", Number),
    need("depth", Number),
];

const SHELL_RIBBED: &[Field] = &[
    need("slab", Table(SHELL_LAYER)),
    may("ribs_x", Table(SHELL_RIBS)),
    may("ribs_y", Table(SHELL_RIBS)),
    may("deck", Table(SHELL_DECK)),
    may("middle", Number),
    may("ribs_above", Flag),
];

const SHELL_STIFFNESS: &[Field] = &[
    need("thickness", Number),
    need("membrane", Rows),
    need("bending", Rows),
    may("coupling", Rows),
    need("shear", Pairs),
    may("mass_per_area", Number),
    may("expansion", Number),
];

const CRACKED_CONCRETE: &[Field] = &[
    need("fc", Number),
    need("ec0", Number),
    need("fcu", Number),
    need("ecu", Number),
    may("ft", Number),
    may("fracture_energy", Number),
    may("density", Number),
];

const SHELL_BARS: &[Field] = &[
    need("law", Text),
    need("area", Number),
    need("z", Number),
    may("angle", Number),
];

const SHELL_REINFORCED: &[Field] = &[
    need("thickness", Number),
    need("strips", Integer),
    need("concrete", Table(CRACKED_CONCRETE)),
    may("crushing_length", Number),
    may("bars", Tables(SHELL_BARS)),
];

pub(super) const SHELL_SECTION: &[Field] = &[
    need("id", Text),
    may("layers", Tables(SHELL_LAYER)),
    may("bottom", Number),
    may("ribbed", Table(SHELL_RIBBED)),
    may("stiffness", Table(SHELL_STIFFNESS)),
    may("reinforced", Table(SHELL_REINFORCED)),
];

const SPECTRUM_RECORD: &[Field] = &[
    need("id", Text),
    need("time_step", Number),
    need("accelerations", Numbers),
    may("factor", Number),
];

pub(super) const RECORD_SPECTRUM_OPTIONS: &[Field] = &[
    need("records", Tables(SPECTRUM_RECORD)),
    need("damping", Numbers),
    need("periods", Numbers),
];

const SOIL_TEST_GROUND: &[Field] = &[
    need("id", Text),
    need("profile", Table(LIQUEFACTION_GROUND)),
];

const SOIL_TEST_SAMPLE: &[Field] = &[
    need("id", Text),
    may("water_content", Number),
    may("specific_gravity", Number),
    may("void_ratio", Number),
    may("saturation", Number),
    may("unit_weight", Number),
    may("dry_unit_weight", Number),
    may("void_range", Numbers),
    may("sieves", Pairs),
    may("liquid_limit", Number),
    may("plastic_limit", Number),
    may("organic", Flag),
    may("effective_stress", Number),
    may("mean_stress", Number),
    may("overconsolidation", Number),
    may("correlations", Texts),
    may("assumed", Texts),
];

const SOIL_TEST_BLOWS: &[Field] = &[
    need("id", Text),
    need("blows", Number),
    need("energy_ratio", Number),
    may("rod_length", Number),
    may("borehole_diameter", Number),
    may("rod_factor", Number),
    may("borehole_factor", Number),
    may("sampler_factor", Number),
    may("ground", Text),
    may("depth", Number),
    may("effective_stress", Number),
    may("overburden", Text),
    may("fines", Number),
    may("mean_size", Number),
    may("age", Number),
    may("overconsolidation", Number),
    may("correlations", Texts),
];

const SOIL_TEST_CONE: &[Field] = &[
    need("id", Text),
    need("tip", Number),
    need("sleeve", Number),
    may("pore", Number),
    may("area_ratio", Number),
    may("ground", Text),
    may("depth", Number),
    may("total_stress", Number),
    may("effective_stress", Number),
    may("constant_volume_angle", Number),
    may("cone_factor", Number),
    may("specific_gravity", Number),
    may("correlations", Texts),
];

const SOIL_TEST_WAVE: &[Field] = &[
    need("id", Text),
    need("velocity", Number),
    may("density", Number),
    may("correlations", Texts),
];

const SOIL_TEST_OEDOMETER: &[Field] = &[
    need("id", Text),
    need("recompression", Pairs),
    need("compression", Pairs),
    may("swelling", Pairs),
];

const SOIL_TEST_STRENGTH: &[Field] = &[
    need("id", Text),
    need("kind", Text),
    need("specimens", Pairs),
    may("cohesionless", Flag),
];

pub(super) const SOIL_TESTS_OPTIONS: &[Field] = &[
    may("water_unit_weight", Number),
    may("grounds", Tables(SOIL_TEST_GROUND)),
    may("samples", Tables(SOIL_TEST_SAMPLE)),
    may("blow_counts", Tables(SOIL_TEST_BLOWS)),
    may("cones", Tables(SOIL_TEST_CONE)),
    may("shear_waves", Tables(SOIL_TEST_WAVE)),
    may("oedometers", Tables(SOIL_TEST_OEDOMETER)),
    may("shear_strengths", Tables(SOIL_TEST_STRENGTH)),
];

const STONE_COLUMN_LAYER: &[Field] = &[
    need("thickness", Number),
    need("modulus", Number),
    need("unit_weight", Number),
    may("poisson", Number),
    may("friction_angle", Number),
    may("cohesion", Number),
    may("undrained_strength", Number),
];

const STONE_COLUMN_BULGING: &[Field] = &[
    need("bearing_factor", Number),
    need("stress_ratio", Number),
];

const STONE_COLUMNS: &[Field] = &[
    need("id", Text),
    need("diameter", Number),
    may("layout", Text),
    may("spacing", Number),
    may("cell_area", Number),
    need("friction_angle", Number),
    need("modulus", Number),
    need("unit_weight", Number),
    need("load", Number),
    need("layers", Tables(STONE_COLUMN_LAYER)),
    may("bulging", Table(STONE_COLUMN_BULGING)),
];

const RIGID_INCLUSION_PLATFORM: &[Field] = &[
    need("thickness", Number),
    need("modulus", Number),
    need("pressuremeter_modulus", Number),
    need("unit_weight", Number),
    need("friction_angle", Number),
];

const RIGID_INCLUSION_LAYER: &[Field] = &[
    need("thickness", Number),
    need("modulus", Number),
    need("pressuremeter_modulus", Number),
    need("shaft_friction", Number),
    need("ground", Text),
];

const RIGID_INCLUSIONS: &[Field] = &[
    need("id", Text),
    need("diameter", Number),
    may("layout", Text),
    may("spacing", Number),
    may("cell_area", Number),
    need("length", Number),
    need("young_modulus", Number),
    need("toe_resistance", Number),
    need("installation", Text),
    need("platform", Table(RIGID_INCLUSION_PLATFORM)),
    need("layers", Tables(RIGID_INCLUSION_LAYER)),
    need("load", Number),
    need("top", Text),
    may("max_element", Number),
];

pub(super) const GROUND_IMPROVEMENT_OPTIONS: &[Field] = &[
    may("stone_columns", Tables(STONE_COLUMNS)),
    may("rigid_inclusions", Tables(RIGID_INCLUSIONS)),
];

const SOIL_STRUCTURE_MASS: &[Field] = &[
    need("id", Text),
    need("direction", Text),
    need("mass", Number),
    need("height", Number),
    need("damping", Number),
    may("period", Number),
    may("stiffness", Number),
    may("damping_exponent", Number),
];

const SOIL_STRUCTURE_FOUNDATION: &[Field] = &[
    need("id", Text),
    need("width_x", Number),
    need("width_y", Number),
    may("depth", Number),
    need("shear_modulus", Number),
    need("poisson", Number),
    need("density", Number),
    may("soil_damping", Number),
    may("frequencies", Numbers),
    may("structures", Tables(SOIL_STRUCTURE_MASS)),
];

pub(super) const SOIL_STRUCTURE_OPTIONS: &[Field] = &[
    need("foundations", Tables(SOIL_STRUCTURE_FOUNDATION)),
];

pub(super) const BASE_SPRINGS: &[Field] = &[
    need("id", Integer),
    need("nodes", Integers),
    need("width_x", Number),
    need("width_y", Number),
    may("depth", Number),
    need("shear_modulus", Number),
    need("poisson", Number),
    may("rotation", Rows),
    may("density", Number),
    may("frequency", Number),
];

const CONSOLIDATION_DRAINS_SMEAR: &[Field] = &[
    need("diameter_m", Number),
    need("permeability_ratio", Number),
];

pub(super) const CONSOLIDATION_DRAINS: &[Field] = &[
    may("layout", Text),
    may("spacing_m", Number),
    may("influence_m", Number),
    may("diameter_m", Number),
    may("band_m", Numbers),
    need("depth_m", Number),
    may("smear", Table(CONSOLIDATION_DRAINS_SMEAR)),
    may("discharge_m3_s", Number),
];

const GEO_PARAMETER: &[Field] = &[
    need("value", Number),
    need("provenance", Text),
];

const CONSOLIDATION_EMBANKMENT: &[Field] = &[
    need("half_crest_m", Number),
    need("slope_m", Number),
    may("offset_m", Number),
];

pub(super) const CONSOLIDATION_LIFT: &[Field] = &[
    need("pressure_kpa", Table(GEO_PARAMETER)),
    need("placed_s", Numbers),
    may("removed_s", Numbers),
    may("embankment", Table(CONSOLIDATION_EMBANKMENT)),
];

pub(super) const CONSOLIDATION_GOAL: &[Field] = &[
    may("settlement_m", Number),
    may("degree", Number),
    may("effective_stress_kpa", Number),
];

pub(super) const CONSOLIDATION_SECONDARY: &[Field] = &[
    need("origin_s", Number),
    need("primary_degree", Number),
];

pub(super) const SHELL_TEMPERATURE: &[Field] = &[
    need("shells", Integers),
    need("delta_t_kelvin", Number),
    may("gradient_kelvin_per_m", Number),
    may("alpha_per_kelvin", Number),
];

pub(super) const VARYING_LOAD: &[Field] = &[
    need("shell", Integer),
    may("force_per_area", Rows),
    may("pressure", Numbers),
];

pub(super) const EDGE_LOAD: &[Field] = &[
    need("shell", Integer),
    need("nodes", Integers),
    need("force_per_length", Rows),
];

pub(super) const RAFT_OPTIONS: &[Field] = &[
    need("shells", Integers),
    need("layers", Tables(FOUNDATION_LAYER)),
    may("overburden", Number),
    may("friction", Number),
];

const SOLID_CELLS: &[Field] = &[
    need("shape", Text),
    need("material", Text),
    need("nodes", IntegerRows),
];

const SOLID_BLOCK: &[Field] = &[
    need("id", Text),
    need("shape", Text),
    need("material", Text),
    need("corners", Rows),
    need("divisions", Integers),
];

const SOLID_PLACE: &[Field] = &[
    need("id", Text),
    may("nodes", Integers),
    may("line", Rows),
    may("box", Rows),
];

const SOLID_MESH: &[Field] = &[
    need("domain", Text),
    may("thickness", Number),
    may("nodes", Rows),
    may("cells", Tables(SOLID_CELLS)),
    may("blocks", Tables(SOLID_BLOCK)),
    may("places", Tables(SOLID_PLACE)),
];

const SOLID_GROUND: &[Field] = &[
    need("id", Text),
    may("conductivity", Number),
    may("conductivities", Numbers),
    may("axis", Numbers),
    may("in_plane", Numbers),
];

const SOLID_HEAD: &[Field] = &[
    need("place", Text),
    need("head", Number),
    may("pushes", Flag),
];

const SOLID_FLOW_INFLOWS: &[Field] = &[
    need("place", Text),
    need("rate", Number),
];

const SOLID_FLOW: &[Field] = &[
    need("id", Text),
    need("free_surface", Flag),
    need("heads", Tables(SOLID_HEAD)),
    may("inflows", Tables(SOLID_FLOW_INFLOWS)),
    may("exits", Texts),
];

const SOLID_SEEPAGE: &[Field] = &[
    need("materials", Tables(SOLID_GROUND)),
    need("water_unit_weight", Number),
    need("flows", Tables(SOLID_FLOW)),
    may("points", Flag),
];

const SOLID_HEAT_MATERIAL_RELEASE: &[Field] = &[
    need("curve", Pairs),
    may("activation", Number),
    may("reference", Number),
    may("kelvin_offset", Number),
];

const SOLID_HEAT_MATERIAL: &[Field] = &[
    need("id", Text),
    may("conductivity", Number),
    may("conductivities", Numbers),
    may("axis", Numbers),
    may("in_plane", Numbers),
    need("capacity", Number),
    may("release", Table(SOLID_HEAT_MATERIAL_RELEASE)),
];

const SOLID_HEAT_RUN_INTERVALS: &[Field] = &[
    need("id", Text),
    need("step", Number),
    need("count", Integer),
];

const SOLID_HEAT_RUN_TEMPERATURES: &[Field] = &[
    need("place", Text),
    may("temperature", Number),
    may("history", Pairs),
];

const SOLID_HEAT_RUN_EXCHANGES: &[Field] = &[
    need("place", Text),
    need("coefficient", Number),
    may("temperature", Number),
    may("history", Pairs),
];

const SOLID_HEAT_RUN_FLUXES: &[Field] = &[
    need("place", Text),
    may("flux", Number),
    may("history", Pairs),
];

const SOLID_HEAT_RUN_GENERATION: &[Field] = &[
    need("material", Text),
    may("rate", Number),
    may("history", Pairs),
];

const SOLID_HEAT_RUN: &[Field] = &[
    need("id", Text),
    may("initial", Number),
    may("intervals", Tables(SOLID_HEAT_RUN_INTERVALS)),
    may("temperatures", Tables(SOLID_HEAT_RUN_TEMPERATURES)),
    may("exchanges", Tables(SOLID_HEAT_RUN_EXCHANGES)),
    may("fluxes", Tables(SOLID_HEAT_RUN_FLUXES)),
    may("generation", Tables(SOLID_HEAT_RUN_GENERATION)),
];

const SOLID_HEAT: &[Field] = &[
    need("materials", Tables(SOLID_HEAT_MATERIAL)),
    need("runs", Tables(SOLID_HEAT_RUN)),
    may("points", Flag),
];

const SOLID_MATERIAL: &[Field] = &[
    need("id", Text),
    need("law", Text),
    may("modulus", Number),
    may("poisson", Number),
    may("moduli", Numbers),
    may("poissons", Numbers),
    may("shear_moduli", Numbers),
    may("axis", Numbers),
    may("in_plane", Numbers),
    may("cohesion", Number),
    may("friction_angle", Number),
    may("dilatancy_angle", Number),
    may("cone", Text),
    may("density", Number),
    may("expansion", Number),
];

const SOLID_SUPPORT: &[Field] = &[
    need("place", Text),
    need("axes", Texts),
    may("displacement", Number),
];

const SOLID_STAGE_FORCES: &[Field] = &[
    need("place", Text),
    need("force", Numbers),
];

const SOLID_PRESSURE: &[Field] = &[
    need("place", Text),
    may("pressure", Number),
    may("level", Number),
    may("unit_weight", Number),
];

const SOLID_STAGE_TRACTIONS: &[Field] = &[
    need("place", Text),
    need("traction", Numbers),
];

const SOLID_TEMPERATURE: &[Field] = &[
    may("change", Number),
    may("run", Text),
    may("interval", Text),
    may("reference", Number),
];

const SOLID_STAGE: &[Field] = &[
    need("id", Text),
    may("after", Text),
    may("restart", Flag),
    may("acceleration", Numbers),
    may("forces", Tables(SOLID_STAGE_FORCES)),
    may("pressures", Tables(SOLID_PRESSURE)),
    may("tractions", Tables(SOLID_STAGE_TRACTIONS)),
    may("seepage", Text),
    may("temperature", Table(SOLID_TEMPERATURE)),
    may("steps", Integer),
];

const SOLID_REDUCTION: &[Field] = &[
    need("stage", Text),
    may("first", Number),
    may("smallest", Number),
    may("largest", Number),
    may("precision", Number),
];

const SOLID_STRESS: &[Field] = &[
    need("materials", Tables(SOLID_MATERIAL)),
    need("supports", Tables(SOLID_SUPPORT)),
    need("stages", Tables(SOLID_STAGE)),
    may("strength_reductions", Tables(SOLID_REDUCTION)),
    may("points", Flag),
];

pub(super) const SOLIDS: &[Field] = &[
    need("mesh", Table(SOLID_MESH)),
    may("seepage", Table(SOLID_SEEPAGE)),
    may("heat", Table(SOLID_HEAT)),
    may("stress", Table(SOLID_STRESS)),
];

pub(super) const LOAD_ENVELOPE: &[Field] = &[
    need("id", Text),
    need("of", Texts),
    may("stations", Integer),
];

const CONNECTION_CHECK_AXES: &[Field] = &[
    need("x", Numbers),
    need("y", Numbers),
];

const CONNECTION_CHECK: &[Field] = &[
    need("id", Text),
    need("piece", Text),
    need("node", Integer),
    need("strength", Texts),
    may("member", Integer),
    may("beams", Integers),
    may("columns", Integers),
    may("view", Text),
    may("axes", Table(CONNECTION_CHECK_AXES)),
    may("offset", Numbers),
    may("share", Number),
    may("semi_rigid", Texts),
    may("axial", Flag),
    may("opposite", Integer),
];

const CONNECTION_DESIGN_ITERATION: &[Field] = &[
    may("tolerance", Number),
    may("max_iterations", Integer),
];

pub(super) const CONNECTION_DESIGN: &[Field] = &[
    need("pieces", Table(CONNECTIONS)),
    need("checks", Tables(CONNECTION_CHECK)),
    may("iteration", Table(CONNECTION_DESIGN_ITERATION)),
];

const MASONRY_DESIGN_WALL_OUT_OF_PLANE: &[Field] = &[
    need("factor", Number),
];

const MASONRY_CONFINEMENT_TIES: &[Field] = &[
    need("id", Text),
    need("at", Number),
    may("section", Text),
    may("shared", Text),
];

const MASONRY_CONFINEMENT: &[Field] = &[
    need("ties", Tables(MASONRY_CONFINEMENT_TIES)),
    may("beam", Text),
    may("push_on_ties", Number),
];

const MASONRY_DESIGN_WALL: &[Field] = &[
    need("id", Text),
    need("masonry", Text),
    may("member", Integer),
    may("strip", Text),
    may("group", Text),
    may("stories", Texts),
    may("along", Numbers),
    may("origin", Numbers),
    need("length", Number),
    need("thickness", Number),
    may("in_plane", Text),
    may("height", Number),
    may("tie", Number),
    need("strength", Texts),
    may("reinforcement", Table(MASONRY_REINFORCEMENT)),
    may("out_of_plane", Table(MASONRY_DESIGN_WALL_OUT_OF_PLANE)),
    may("confinement", Table(MASONRY_CONFINEMENT)),
];

const MASONRY_DESIGN_STRUT: &[Field] = &[
    need("infill", Text),
    need("members", Integers),
    need("strength", Texts),
];

pub(super) const MASONRY_DESIGN: &[Field] = &[
    need("masonries", Tables(MASONRY_MATERIAL)),
    may("walls", Tables(MASONRY_DESIGN_WALL)),
    may("infills", Tables(MASONRY_INFILL)),
    may("struts", Tables(MASONRY_DESIGN_STRUT)),
    may("concrete_design", Table(FOUNDATION_PILES_CONCRETE_DESIGN)),
    may("shared_ties_detail", Flag),
];

const FIBER_PATCH: &[Field] = &[
    need("law", Text),
    need("y", Numbers),
    need("z", Numbers),
    need("strips", Integer),
    may("strips_z", Integer),
];

const FIBER_POLYGON: &[Field] = &[
    need("law", Text),
    need("points", Pairs),
    may("holes", PairLists),
    need("strips", Integer),
    may("strips_z", Integer),
];

const FIBER_CIRCLE: &[Field] = &[
    need("law", Text),
    need("center", Numbers),
    need("radius", Number),
    may("inner_radius", Number),
    need("rings", Integer),
    need("sectors", Integer),
];

const FIBER_BAR: &[Field] = &[
    need("law", Text),
    need("area", Number),
    need("y", Number),
    may("z", Number),
];

pub(super) const FIBERS: &[Field] = &[
    may("patches", Tables(FIBER_PATCH)),
    may("polygons", Tables(FIBER_POLYGON)),
    may("circles", Tables(FIBER_CIRCLE)),
    may("bars", Tables(FIBER_BAR)),
    may("crushing_length", Number),
    may("law_strains", Flag),
    may("torsion", Number),
    may("density", Number),
];

const HINGE_CAPACITY: &[Field] = &[
    need("axial", Number),
    need("about_y", Numbers),
    need("about_z", Numbers),
];

pub(super) const HINGE: &[Field] = &[
    need("id", Text),
    need("capacity", Tables(HINGE_CAPACITY)),
    need("exponent", Number),
    need("curve_y", Pairs),
    need("curve_z", Pairs),
    need("repeated", Number),
];

pub(super) const ISOLATOR: &[Field] = &[
    need("id", Integer),
    need("nodes", Integers),
    need("kind", Text),
    need("vertical_stiffness", Number),
    may("tension_stiffness", Number),
    may("stiffness", Number),
    may("initial_stiffness", Number),
    may("strength", Number),
    may("radius", Number),
    may("friction", Number),
    may("moment_at_bottom", Number),
];

pub(super) const RIGID_LINK: &[Field] = &[
    need("master", Integer),
    need("slaves", Integers),
    may("dofs", Texts),
];

pub(super) const EDGE_PANEL: &[Field] = &[
    need("shells", Integers),
];

pub(super) const BAY_STRUT: &[Field] = &[
    need("id", Text),
    need("members", Integers),
];

const PUSHOVER_PATTERN: &[Field] = &[
    need("kind", Text),
    need("direction", Numbers),
    may("mode_count", Integer),
    may("mode", Integer),
    may("combination", Text),
    may("damping", Number),
    may("eccentricity", Number),
];

const PUSHOVER_OPTIONS_CONTROL: &[Field] = &[
    need("node", Integer),
    may("dof", Text),
    may("angle", Number),
];

const SPECTRUMTABLE: &[Field] = &[
    need("pairs", Pairs),
    need("units", Text),
    need("damping", Number),
    need("interpolation", Text),
    need("extrapolation", Text),
];

const DEMAND_RULE: &[Field] = &[
    need("kind", Text),
    may("corner_period", Number),
    may("periods", Numbers),
    may("strengths", Numbers),
    may("values", Rows),
];

const BILINEAR_FIT: &[Field] = &[
    need("kind", Text),
    may("secant", Number),
];

const PUSHOVER_PERFORMANCE: &[Field] = &[
    need("direction", Numbers),
    need("spectrum", Table(SPECTRUMTABLE)),
    need("rule", Table(DEMAND_RULE)),
    need("fit", Table(BILINEAR_FIT)),
    need("iterate", Flag),
    may("control_ratio", Number),
];

pub(super) const PUSHOVER_OPTIONS: &[Field] = &[
    need("gravity", Tables(TERM)),
    may("lateral", Text),
    may("lateral_cases", Tables(TERM)),
    may("lateral_pattern", Table(PUSHOVER_PATTERN)),
    need("control", Table(PUSHOVER_OPTIONS_CONTROL)),
    need("targets", Numbers),
    need("step", Number),
    need("second_order", Flag),
    need("tolerance", Number),
    need("max_iterations", Integer),
    may("states", Numbers),
    may("mass_kind", Text),
    may("mass_source", Table(MASSSOURCE)),
    may("performance", Table(PUSHOVER_PERFORMANCE)),
];

const STAGED_LOAD: &[Field] = &[
    need("case", Text),
    may("factor", Number),
    may("only_new", Flag),
];

const STAGED_STAGE: &[Field] = &[
    need("id", Text),
    may("time", Number),
    may("add", Integers),
    may("remove", Integers),
    may("age", Number),
    may("position", Text),
    may("add_supports", Texts),
    may("remove_supports", Texts),
    may("loads", Tables(STAGED_LOAD)),
    may("settlements", Tables(NODE_VALUE)),
    may("tendons", Texts),
];

const STAGED_EXPONENTIAL: &[Field] = &[
    need("rate", Number),
    need("reference", Number),
    need("power", Number),
];

const STAGED_GROWTH: &[Field] = &[
    need("final", Number),
    need("start", Number),
    need("delay", Number),
    may("power", Number),
    may("exponent", Number),
];

const STAGED_CURVE: &[Field] = &[
    may("points", Pairs),
    may("exponential", Table(STAGED_EXPONENTIAL)),
    may("growth", Table(STAGED_GROWTH)),
];

const STAGED_CREEP_TERM: &[Field] = &[
    need("factor", Number),
    may("age_shift", Number),
    may("age_power", Number),
    need("delay", Number),
    may("power", Number),
    may("exponent", Number),
];

const STAGED_CREEP_TABLE: &[Field] = &[
    need("ages", Numbers),
    need("durations", Numbers),
    need("values", Rows),
];

const STAGED_CREEP: &[Field] = &[
    may("terms", Tables(STAGED_CREEP_TERM)),
    may("table", Table(STAGED_CREEP_TABLE)),
];

const STAGED_MATERIAL: &[Field] = &[
    need("id", Text),
    need("parts", Integers),
    may("modulus", Table(STAGED_CURVE)),
    may("creep", Table(STAGED_CREEP)),
    may("shrinkage", Table(STAGED_CURVE)),
    may("ageing_coefficient", Number),
];

const STAGED_PIECE: &[Field] = &[
    need("to", Number),
    need("offset", Numbers),
    may("middle", Numbers),
    may("joint", Number),
];

const STAGED_JACKING: &[Field] = &[
    need("end", Text),
    need("force", Number),
    may("slip", Number),
];

const STAGED_LOSS_TABLE: &[Field] = &[
    need("ratios", Numbers),
    need("times", Numbers),
    need("values", Rows),
];

const STAGED_LOSS_POWER: &[Field] = &[
    need("factor", Number),
    need("rate", Number),
    need("time", Number),
    need("power", Number),
];

const STAGED_LOSS_LOGARITHMIC: &[Field] = &[
    need("time", Number),
    need("divisor", Number),
    need("threshold", Number),
];

const STAGED_RELAXATION: &[Field] = &[
    need("reference", Number),
    may("table", Table(STAGED_LOSS_TABLE)),
    may("power", Table(STAGED_LOSS_POWER)),
    may("logarithmic", Table(STAGED_LOSS_LOGARITHMIC)),
];

const STAGED_TENDON: &[Field] = &[
    need("id", Text),
    may("members", Integers),
    may("shells", Integers),
    may("from_point", Numbers),
    may("to_point", Numbers),
    may("start", Numbers),
    need("pieces", Tables(STAGED_PIECE)),
    need("area", Number),
    need("modulus", Number),
    may("force", Number),
    may("jacking", Tables(STAGED_JACKING)),
    may("friction", Number),
    may("wobble", Number),
    may("bonded", Flag),
    may("pretensioned", Flag),
    may("relaxation", Table(STAGED_RELAXATION)),
    may("chords", Integer),
];

const STAGED_COMBINATION: &[Field] = &[
    need("id", Text),
    need("stage", Text),
    may("factor", Number),
    may("prestress_factor", Number),
    may("loads", Tables(TERM)),
    may("primary", Flag),
];

const STAGED_SHORTENING: &[Field] = &[
    need("stage", Text),
    need("reference", Text),
    need("columns", Tables(SLAB_DEFLECTIONS_CHORDS)),
];

pub(super) const STAGED_OPTIONS: &[Field] = &[
    need("stages", Tables(STAGED_STAGE)),
    may("materials", Tables(STAGED_MATERIAL)),
    may("tendons", Tables(STAGED_TENDON)),
    may("combinations", Tables(STAGED_COMBINATION)),
    may("steps", Integer),
    may("member_parts", Integer),
    may("changes", Flag),
    may("second_order", Flag),
    may("shortening", Table(STAGED_SHORTENING)),
];

const LOADED_COLUMN: &[Field] = &[
    need("node", Integer),
    need("at", Numbers),
];

const FOOTING_FORCES: &[Field] = &[
    need("node", Integer),
    need("force", Numbers),
    may("moment", Numbers),
    may("force_swing", Numbers),
    may("moment_swing", Numbers),
];

const FOOTING_LOAD_CASE: &[Field] = &[
    need("id", Text),
    need("forces", Tables(FOOTING_FORCES)),
];

const FOOTINGS_OPTIONS_CONCRETE_DESIGN: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
    may("footings", Tables(FOOTING_DESIGN)),
    may("straps", Tables(STRAP_DESIGN)),
];

pub(super) const FOOTINGS_OPTIONS: &[Field] = &[
    need("columns", Tables(LOADED_COLUMN)),
    need("cases", Tables(FOOTING_LOAD_CASE)),
    may("footings", Tables(FOUNDATION_FOOTING)),
    may("straps", Tables(FOUNDATIONS_STRAPS)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("weight_factors", Tables(FOUNDATIONS_WEIGHT_FACTORS)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("settlement", Table(FOUNDATIONS_SETTLEMENT)),
    may("base_springs", Tables(FOUNDATION_BASE_SPRINGS)),
    may("pullouts", Tables(FOUNDATION_PULLOUT)),
    may("piles", Table(FOUNDATION_PILES)),
    may("concrete_design", Table(FOOTINGS_OPTIONS_CONCRETE_DESIGN)),
];

pub(super) const PRESCRIBED: &[Field] = NODE_VALUE;
