"""Methods without a structure, one function each. Written by scripts/generate-fields.py: change the
schema. Each module of MODULES has its own as run."""
from __future__ import annotations

from ._standalone import run_alone
from .facade import CancelToken, Results
from .types import (
    InputAnchor_length,
    InputCable_net,
    InputComposite_beam,
    InputConnection_balance,
    InputConnection_base_plate,
    InputConnection_beam_hinge,
    InputConnection_block_shear,
    InputConnection_column_beam,
    InputConnection_column_flange,
    InputConnection_double_angle,
    InputConnection_end_plate,
    InputConnection_group,
    InputConnection_gusset,
    InputConnection_held_bolt,
    InputConnection_joint,
    InputConnection_layout,
    InputConnection_member_section,
    InputConnection_panel,
    InputConnection_round_joint,
    InputConnection_shear_plate,
    InputConnection_splice,
    InputConnection_tee,
    InputConnection_tie,
    InputConnection_tube_face,
    InputConnection_tube_joint,
    InputConnection_web_force,
    InputConnection_whitmore_section,
    InputConnection_yield_line,
    InputDesign_concrete,
    InputDesign_section,
    InputDesign_steel,
    InputElevated_tank,
    InputExcavation_bottom,
    InputExcavation_piping,
    InputFooting_load_case,
    InputFootings_design,
    InputFoundation_base_springs,
    InputFoundation_footing,
    InputFoundation_piles,
    InputFoundation_pullout,
    InputFoundation_resistance_factors,
    InputFoundation_settlement,
    InputFoundation_soil,
    InputFoundation_strap,
    InputFoundation_weight_factor,
    InputGravity_dam,
    InputInfinite_slope,
    InputLine_conductor,
    InputLine_weather,
    InputLiquefaction_options_earthquakes,
    InputLiquefaction_profile,
    InputLoaded_column,
    InputMasonry_arch,
    InputMasonry_building,
    InputMasonry_facade,
    InputMasonry_infill,
    InputMasonry_material,
    InputMasonry_panel,
    InputMasonry_perforated_wall,
    InputMasonry_pier,
    InputMasonry_slender_wall,
    InputMotion_record,
    InputPile,
    InputPile_group,
    InputPile_group_load,
    InputPile_soil,
    InputPiles_concrete_design,
    InputPower_line,
    InputPropped_wall,
    InputRetaining_case,
    InputRetaining_design,
    InputRetaining_wall,
    InputRigid_inclusions,
    InputSheet_wall,
    InputSilo,
    InputSite_column,
    InputSite_record,
    InputSlope,
    InputSlope_soil,
    InputSoil_curve,
    InputSoil_structure_foundation,
    InputSoil_test_blows,
    InputSoil_test_cone,
    InputSoil_test_ground,
    InputSoil_test_oedometer,
    InputSoil_test_sample,
    InputSoil_test_strength,
    InputSoil_test_wave,
    InputSolid_heat,
    InputSolid_mesh,
    InputSolid_seepage,
    InputSolid_stress,
    InputSpectrum_record,
    InputSteel_grade,
    InputSteel_member,
    InputSteel_profile,
    InputSteel_rules,
    InputStone_columns,
    InputTank_cells,
    InputTank_flotation,
    InputTank_liquid,
    InputTank_wall,
    InputTruss_design,
)
from .units import UnitSystem

MODULES = {
    "retainingWalls": "retaining_walls",
    "connections": "connections",
    "cableNetwork": "cables",
    "powerLines": "power_lines",
    "tanks": "tanks",
    "compositeBeams": "composite_beams",
    "silos": "silos",
    "gravityDams": "dams",
    "masonry": "masonry",
    "steelMembers": "steel",
    "slopes": "slopes",
    "liquefaction": "liquefaction",
    "sheetWalls": "sheet_walls",
    "siteResponse": "site_response",
    "recordSpectrum": "record_spectrum",
    "soilTests": "soil_tests",
    "groundImprovement": "ground_improvement",
    "soilStructure": "soil_structure",
    "piles": "piles",
    "concreteSections": "concrete",
    "solids": "solids",
    "footings": "footings",
}


def retaining_walls(
        *, cases: list[InputRetaining_case],
        walls: list[InputRetaining_wall] | None = None,
        propped_walls: list[InputPropped_wall] | None = None,
        soils: list[InputFoundation_soil] | None = None,
        resistance_factors: InputFoundation_resistance_factors | None = None,
        concrete_design: InputRetaining_design | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Retaining walls with their soil: walls that stand by their weight, as
    cantilever, gravity, counterfort, and tied ones, and propped_walls, that floors, struts,
    or anchors hold, as those of a basement. It gives their stability, their pressure on the
    ground, and the forces of their sections. It needs walls, propped_walls, or both.
    resistance_factors multiplies what the ground resists; each is 1 unless given. The input
    gives every factor: the engine knows no code.

    walls: Cantilever, gravity, counterfort, or tied retaining wall per metre, SI.

    propped_walls: Vertical wall held at several depths, per metre, SI: a beam on supports
    that do not move, whose foot is fixed or pinned.

    soils: What the ground resists, SI.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("retainingWalls",
        {"walls": walls, "propped_walls": propped_walls, "cases": cases, "soils": soils,
         "resistance_factors": resistance_factors, "concrete_design": concrete_design},
         units, cancel)


def connections(
        *, groups: list[InputConnection_group] | None = None,
        base_plates: list[InputConnection_base_plate] | None = None,
        tees: list[InputConnection_tee] | None = None,
        held_bolts: list[InputConnection_held_bolt] | None = None,
        end_plates: list[InputConnection_end_plate] | None = None,
        tube_faces: list[InputConnection_tube_face] | None = None,
        yield_lines: list[InputConnection_yield_line] | None = None,
        block_shears: list[InputConnection_block_shear] | None = None,
        whitmore_sections: list[InputConnection_whitmore_section] | None = None,
        gussets: list[InputConnection_gusset] | None = None,
        splices: list[InputConnection_splice] | None = None,
        shear_plates: list[InputConnection_shear_plate] | None = None,
        double_angles: list[InputConnection_double_angle] | None = None,
        panels: list[InputConnection_panel] | None = None,
        joints: list[InputConnection_joint] | None = None,
        all_limits: bool | None = None,
        web_forces: list[InputConnection_web_force] | None = None,
        column_flanges: list[InputConnection_column_flange] | None = None,
        sections: list[InputConnection_member_section] | None = None,
        ties: list[InputConnection_tie] | None = None,
        tube_joints: list[InputConnection_tube_joint] | None = None,
        beam_hinges: list[InputConnection_beam_hinge] | None = None,
        column_beams: list[InputConnection_column_beam] | None = None,
        round_joints: list[InputConnection_round_joint] | None = None,
        layouts: list[InputConnection_layout] | None = None,
        balances: list[InputConnection_balance] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Pieces of steel connections and base plates, SI, each with its own actions.
    An ID names one piece in all the lists. Strengths, curves, and stresses go with every
    factor of the code: the engine knows none.

    groups: Bolts and welds that join two rigid parts.

    base_plates: Rigid plate that presses on a support and lifts from it, held by anchors.

    tees: Half of a T-stub for one bolt, with prying: from the yield line at the stem to the
    bolt, arm, and from it to the edge that presses, overhang, m.

    held_bolts: Plate that a bolt pulls between a line that holds it, at a distance arm, and a
    free edge, m, by yield lines.

    end_plates: End plate of a beam with two columns of bolts, gage apart, by yield lines.

    tube_faces: Face of a rectangular tube, by yield lines.

    yield_lines: Mechanism of flat pieces, for a plate that the other lists do not have.

    block_shears: Part of a plate that tears out with its bolts, which push along direction,
    toward the loaded edge, or with its welds.

    whitmore_sections: Width of plate that works at the end of a joint.

    gussets: Gusset plate of a brace between a beam and a column, by uniform forces.

    splices: Splice of a flanged member.

    shear_plates: Shear connection with a plate.

    double_angles: Shear connection with two angles and its hinge at the support.

    panels: Web of a column between the flanges of its beams: width along the beams, height
    between the centers of their flanges, and thickness, m; shear modulus and shear stress at
    yield, Pa.

    joints: Joint of a member by components: rows of springs between two rigid faces.

    all_limits: Whether every action also lists each limit with its demand and its strength,
    and not only the one that governs; false unless given.

    web_forces: Concentrated force on a member, as that of a beam flange on a column.

    column_flanges: Flange of a column that the bolts of an end plate pull, by yield lines:
    two columns of bolts, gage apart, at both sides of the web.

    sections: Section of a member or a plate at one place, as a coped beam or a splice plate:
    a profile, whose middle is at height 0, or slabs, each one [from, to, width], m.

    ties: Bar or plate that a force pulls or pushes, with holes.

    tube_joints: Two branches on the same face of a rectangular chord, as in a K joint.

    beam_hinges: Beam that yields at both ends, at a distance from the faces of its columns,
    which are clear_span apart, m, as with cut flanges or at the end of its plates.

    column_beams: Columns above and below a joint against the beams at its sides, about its
    center: the moment of the columns is at least ratio times that of the beams.

    round_joints: Chord of a round tube with its branches: diameter and thickness, m.

    layouts: Sizes of a layout against the limits of a code, m: the bolts and welds of a
    group, or its own grid, points, and welds.

    balances: Sum of the forces of several pieces at a node, in any axes.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("connections",
        {"groups": groups, "base_plates": base_plates, "tees": tees, "held_bolts":
         held_bolts, "end_plates": end_plates, "tube_faces": tube_faces, "yield_lines":
         yield_lines, "block_shears": block_shears, "whitmore_sections":
         whitmore_sections, "gussets": gussets, "splices": splices, "shear_plates":
         shear_plates, "double_angles": double_angles, "panels": panels, "joints":
         joints, "all_limits": all_limits, "web_forces": web_forces, "column_flanges":
         column_flanges, "sections": sections, "ties": ties, "tube_joints": tube_joints,
         "beam_hinges": beam_hinges, "column_beams": column_beams, "round_joints":
         round_joints, "layouts": layouts, "balances": balances}, units, cancel)


def cable_network(
        *, networks: list[InputCable_net],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Nets of cables and bars in space with large displacements and small strains.

    networks: Net of cables and bars with its own nodes.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("cableNetwork",
        {"networks": networks}, units, cancel)


def power_lines(
        *, conductors: list[InputLine_conductor],
        weathers: list[InputLine_weather],
        lines: list[InputPower_line],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Power lines: tension and sag of the conductors in each state, with strings
    that swing. Loads and limits come from the input, already with their factors.

    conductors: Conductor or ground wire: ea, N; weight, N/m; diameter, m; expansion, 1/K.

    weathers: Weather on a conductor: its temperature, °C or K, the same scale in all; the
    radial ice_thickness, m, and its ice_weight, N/m³; wind_pressure, Pa, across each span on
    the diameter with its ice, with the drag included, positive toward the left of who walks
    along the line; and permanent_strain since stringing, as of creep.

    lines: Conductor over its towers, in order.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("powerLines",
        {"conductors": conductors, "weathers": weathers, "lines": lines}, units, cancel)


def tanks(
        *, walls: list[InputTank_wall] | None = None,
        cells: list[InputTank_cells] | None = None,
        flotation: list[InputTank_flotation] | None = None,
        liquids: list[InputTank_liquid] | None = None,
        elevated: list[InputElevated_tank] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Cylindrical walls, pressures of rectangular tanks with cells, flotation, and
    the liquid in an earthquake, also in an elevated tank; at least one of them.

    walls: Cylindrical wall as a thin shell, per metre, SI.

    cells: Rectangular tank divided by walls from side to side: sizes of the cells, m.

    flotation: Weight of a tank against the ground water below it.

    liquids: Liquid of a tank with rigid walls in an earthquake: length along the motion and
    width, or radius.

    elevated: Tank on a support, as two masses: one of liquids, whose first sloshing mode is
    the slow mass, and structure_mass, kg, the container with the part of the support that
    moves with it.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("tanks",
        {"walls": walls, "cells": cells, "flotation": flotation, "liquids": liquids,
         "elevated": elevated}, units, cancel)


def composite_beams(
        *, beams: list[InputComposite_beam],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Composite beams with deformable connectors, simple or continuous:
    deflection, forces of each part, and slip.

    beams: Beam of two elastic parts that bend together and slip at their joint, as a slab on
    a steel beam.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("compositeBeams",
        {"beams": beams}, units, cancel)


def silos(
        *, silos: list[InputSilo],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Pressures of a bulk solid by Janssen on the walls of a silo and by Walker on
    its hopper, for concentric filling and discharge. The input gives every factor.

    silos: Bin with vertical walls: its inner diameter, sides, or area and perimeter, m.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("silos",
        {"silos": silos}, units, cancel)


def gravity_dams(
        *, dams: list[InputGravity_dam],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Sections of gravity dams by rigid body and beam stresses, with uplift,
    drains, cracks, and earthquake: sliding, overturning, and stresses against the limits of
    each combination. The input gives every factor and limit: the engine knows no code.

    dams: Concrete gravity dam per metre, SI, with x downstream and y up.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("gravityDams",
        {"dams": dams}, units, cancel)


def masonry(
        *, masonries: list[InputMasonry_material] | None = None,
        piers: list[InputMasonry_pier] | None = None,
        perforated_walls: list[InputMasonry_perforated_wall] | None = None,
        buildings: list[InputMasonry_building] | None = None,
        infills: list[InputMasonry_infill] | None = None,
        arches: list[InputMasonry_arch] | None = None,
        panels: list[InputMasonry_panel] | None = None,
        slender_walls: list[InputMasonry_slender_wall] | None = None,
        facades: list[InputMasonry_facade] | None = None,
        concrete_design: InputRetaining_design | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Masonry without a structure: whole buildings, walls and piers in their
    plane, infills of frames, and walls out of their plane. It needs at least one of these
    lists. The input gives every strength and factor: the engine knows no code.

    masonries: Masonry, SI.

    piers: Rectangular wall in its plane, alone.

    perforated_walls: Wall of one story with openings, fixed at its base: stiffness, and
    forces of the piers between them, joined by their lintels.

    buildings: Whole building, with its stories from the lowest up.

    infills: Solid infill of a frame as a diagonal strut, with its clear length and height.

    arches: Wall that arches between two supports, with the modulus and crushing of its
    masonry.

    panels: Panel held on one to four sides, by yield lines.

    slender_walls: Plain wall between two floors, per metre, with the effect of its own
    deflection.

    facades: Wall that overturns out of its plane as rigid blocks.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("masonry",
        {"masonries": masonries, "piers": piers, "perforated_walls": perforated_walls,
         "buildings": buildings, "infills": infills, "arches": arches, "panels": panels,
         "slender_walls": slender_walls, "facades": facades, "concrete_design":
         concrete_design}, units, cancel)


def steel_members(
        *, profiles: list[InputSteel_profile],
        steels: list[InputSteel_grade] | None = None,
        rules: list[InputSteel_rules] | None = None,
        members: list[InputSteel_member] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Steel profiles and members under given forces: properties, buckling, and
    strength. The rules give every curve, limit, and factor: the engine knows no code.

    profiles: Steel profile, SI.

    steels: Steel, Pa, with its nominal stresses.

    rules: What a code adds to the mechanics; the engine knows none.

    members: Member with its loads.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("steelMembers",
        {"profiles": profiles, "steels": steels, "rules": rules, "members": members},
         units, cancel)


def slopes(
        *, soils: list[InputSlope_soil] | None = None,
        slopes: list[InputSlope] | None = None,
        infinite_slopes: list[InputInfinite_slope] | None = None,
        records: list[InputMotion_record] | None = None,
        gravity: float | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Stability of slopes by limit equilibrium, with every method asked for. It
    needs slopes, infinite_slopes, or both. records give the displacement of Newmark and need
    gravity, m/s². Nothing is factored.

    soils: Soil of slopes, SI and rad.

    slopes: Slope per metre, [x, y] in m with y upward.

    infinite_slopes: Long slope that slides on a plane parallel to its face at a vertical
    depth, m, rad, Pa, and N/m³.

    records: Accelerations at equal steps, m/s² and s.

    gravity: In m/s²

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("slopes",
        {"soils": soils, "slopes": slopes, "infinite_slopes": infinite_slopes,
         "records": records, "gravity": gravity}, units, cancel)


def liquefaction(
        *, earthquakes: list[InputLiquefaction_options_earthquakes],
        profiles: list[InputLiquefaction_profile],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Liquefaction of level ground by the simplified procedure of Seed and Idriss,
    for every earthquake and correlation. acceleration is the peak one at the surface over
    gravity.

    profiles: Layers from the surface down.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("liquefaction",
        {"earthquakes": earthquakes, "profiles": profiles}, units, cancel)


def sheet_walls(
        *, walls: list[InputSheet_wall] | None = None,
        bottoms: list[InputExcavation_bottom] | None = None,
        piping: list[InputExcavation_piping] | None = None,
        anchors: list[InputAnchor_length] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Embedded walls, cantilever, anchored, or strutted, and the bottom of their
    excavation. It needs at least one of the lists.

    walls: Embedded wall per metre.

    bottoms: Bottom of a braced excavation in clay, in total stresses.

    piping: Water that goes up into a wide excavation: head between both sides and depth of
    the wall under the bottom, m.

    anchors: Head of an anchor and foot of the wedge that it must cross, depths in m, with the
    angle of the anchor under the horizontal and that of the soil, rad.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("sheetWalls",
        {"walls": walls, "bottoms": bottoms, "piping": piping, "anchors": anchors},
         units, cancel)


def site_response(
        *, columns: list[InputSite_column],
        records: list[InputSite_record],
        curves: list[InputSoil_curve] | None = None,
        tolerance: float | None = None,
        max_iterations: int | None = None,
        frequencies: list[float] | None = None,
        histories: bool | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Response of level layers of soil to every record by the equivalent linear
    method. tolerance is the relative change of modulus and damping that ends the iteration,
    0.001 unless given, and max_iterations 100. frequencies, Hz, ask for the amplification of
    the surface over the record, and histories for the accelerations of the surface.

    columns: Layers from the surface down over the rock.

    records: Accelerations of the rock at equal steps, m/s² and s, times factor, 1 unless
    given.

    curves: Points [strain, modulus, damping] by increasing shear strain: the modulus over
    that of small strain, and all of them as fractions, not percentages.

    frequencies: In 1/s

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("siteResponse",
        {"columns": columns, "records": records, "curves": curves, "tolerance":
         tolerance, "max_iterations": max_iterations, "frequencies": frequencies,
         "histories": histories}, units, cancel)


def record_spectrum(
        *, records: list[InputSpectrum_record],
        damping: list[float],
        periods: list[float],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Response spectra of records: the greatest responses of an oscillator of each
    period, with each damping ratio, also after the record. A period of 0 is a rigid body.

    records: Accelerations of the ground at equal steps from t = 0, times factor, 1 unless
    given.

    periods: In s

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("recordSpectrum",
        {"records": records, "damping": damping, "periods": periods}, units, cancel)


def soil_tests(
        *, water_unit_weight: float | None = None,
        grounds: list[InputSoil_test_ground] | None = None,
        samples: list[InputSoil_test_sample] | None = None,
        blow_counts: list[InputSoil_test_blows] | None = None,
        cones: list[InputSoil_test_cone] | None = None,
        shear_waves: list[InputSoil_test_wave] | None = None,
        oedometers: list[InputSoil_test_oedometer] | None = None,
        shear_strengths: list[InputSoil_test_strength] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. From field and laboratory tests to the data of a calculation: weights and
    voids, groups of soils, corrected blows and cone, and lines fitted to laboratory tests. A
    correlation is used only where its name is asked. Without water_unit_weight it is 9810
    N/m³.

    water_unit_weight: In N/m³

    grounds: Weights of a borehole, that give the vertical stresses of the tests at a depth.

    samples: Sample of a laboratory.

    blow_counts: Standard penetration test: blows per 0.3 m as counted, and energy_ratio, the
    fraction of the energy that reaches the rods.

    cones: One reading of the cone.

    shear_waves: Shear wave velocity.

    oedometers: Readings of an oedometer on each branch, rows of effective stress and void
    ratio.

    shear_strengths: Specimens at failure: normal and shear stress, direct, or minor and major
    principal stress, triaxial.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("soilTests",
        {"water_unit_weight": water_unit_weight, "grounds": grounds, "samples": samples,
         "blow_counts": blow_counts, "cones": cones, "shear_waves": shear_waves,
         "oedometers": oedometers, "shear_strengths": shear_strengths}, units, cancel)


def ground_improvement(
        *, stone_columns: list[InputStone_columns] | None = None,
        rigid_inclusions: list[InputRigid_inclusions] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Ground improved with stone columns or rigid inclusions under a wide load:
    settlement, stress on the columns, strength of both as one soil, and forces of the
    inclusions.

    stone_columns: Wide grid of stone columns by Priebe (1995).

    rigid_inclusions: Cell of a wide grid of rigid inclusions under a platform, by the load
    transfer of ASIRI.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("groundImprovement",
        {"stone_columns": stone_columns, "rigid_inclusions": rigid_inclusions}, units,
         cancel)


def soil_structure(
        *, foundations: list[InputSoil_structure_foundation],
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Ground under footings that shake: stiffness and dashpots by frequency, and
    the longer period and the damping of a structure of one mass on them.

    foundations: Rigid rectangular footing on a half space.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("soilStructure",
        {"foundations": foundations}, units, cancel)


def piles(
        *, soils: list[InputPile_soil] | None = None,
        piles: list[InputPile] | None = None,
        groups: list[InputPile_group] | None = None,
        group_loads: list[InputPile_group_load] | None = None,
        concrete_design: InputPiles_concrete_design | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Single piles and groups under a rigid cap: capacity, drag force, settlement,
    lateral load, forces of each pile, and forces inside the cap. It needs piles, groups, or
    both. The engine knows no code: every factor comes from here.

    soils: Soil profile.

    piles: One pile, SI.

    groups: Piles under a rigid cap.

    group_loads: Loads of one of groups.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("piles",
        {"soils": soils, "piles": piles, "groups": groups, "group_loads": group_loads,
         "concrete_design": concrete_design}, units, cancel)


def concrete_sections(
        *, concretes: list[InputDesign_concrete] | None = None,
        steels: list[InputDesign_steel] | None = None,
        sections: list[InputDesign_section] | None = None,
        trusses: list[InputTruss_design] | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Reinforced concrete sections, and trusses of struts and ties, with given forces. It needs
    one of either. The input gives every curve, limit, and factor: the engine knows no code.

    concretes: curve gives the strength, with any reduction of the material already in it;
    service_modulus gives the cracked state.

    steels: Steel of the bars, SI.

    sections: centered moves the origin to the centroid of the outline, where the analysis
    puts the member axis.

    trusses: Struts and ties: low walls, short coupling beams, or deep beams.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("concreteSections",
        {"concretes": concretes, "steels": steels, "sections": sections, "trusses":
         trusses}, units, cancel)


def solids(
        *, mesh: InputSolid_mesh,
        seepage: InputSolid_seepage | None = None,
        heat: InputSolid_heat | None = None,
        stress: InputSolid_stress | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Bodies of finite elements: dams, massive concrete, and ground. It needs
    seepage, heat, stress, or several, on the same mesh; the stages of stress take pore
    pressures and temperatures from the other two by their id.

    mesh: Either nodes and cells, or blocks.

    seepage: Seepage by Darcy's law.

    heat: Heat conduction.

    stress: Stresses and displacements in stages, and safety factors by strength_reductions.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is. Those with W or J are the same in every system.
    """
    return run_alone("solids",
        {"mesh": mesh, "seepage": seepage, "heat": heat, "stress": stress}, units,
         cancel)


def footings(
        *, columns: list[InputLoaded_column],
        cases: list[InputFooting_load_case],
        footings: list[InputFoundation_footing] | None = None,
        straps: list[InputFoundation_strap] | None = None,
        soils: list[InputFoundation_soil] | None = None,
        weight_factors: list[InputFoundation_weight_factor] | None = None,
        resistance_factors: InputFoundation_resistance_factors | None = None,
        settlement: InputFoundation_settlement | None = None,
        base_springs: list[InputFoundation_base_springs] | None = None,
        pullouts: list[InputFoundation_pullout] | None = None,
        piles: InputFoundation_piles | None = None,
        concrete_design: InputFootings_design | None = None,
        units: UnitSystem = "SI",
        cancel: CancelToken | None = None) -> Results:
    """Experimental. Footings with the forces of their columns given, compared with their ground
    and their concrete as foundations and concrete_design do beside an analysis: the fields
    are the same, and so are footings, concrete_footings, and concrete_straps of the results.
    columns places the nodes that the footings name, and strength, service, weight_factors,
    and the rest name cases. It needs footings or piles, whose group_supports name the nodes
    of the columns.

    columns: Column over a footing: its node, and its place in global X and Y, m.

    cases: Case with the forces of every column.

    footings: Rigid rectangular footing under a node with a support in Uz, which is at its top
    face; SI.

    soils: What the ground resists, SI.

    base_springs: Asks for the six static springs of a footing on an elastic half space, by
    Pais and Kausel.

    pullouts: Pull of the column of a footing, as that of a tower, against each method asked
    for, SI.

    piles: Groups of piles under supports, with the soils, piles, and groups of the piles
    method; piles and pile_groups of the results have what that method gives.

    The numbers go in units, and so do the results; an SI unit in these texts says which
    quantity a number is.
    """
    return run_alone("footings",
        {"columns": columns, "cases": cases, "footings": footings, "straps": straps,
         "soils": soils, "weight_factors": weight_factors, "resistance_factors":
         resistance_factors, "settlement": settlement, "base_springs": base_springs,
         "pullouts": pullouts, "piles": piles, "concrete_design": concrete_design},
         units, cancel)
