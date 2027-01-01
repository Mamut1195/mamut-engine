"""Types of engine-input/1 and results/1. Written by scripts/generate-fields.py: change the schema."""
from __future__ import annotations

from typing import Literal, TypeAlias, TypedDict

class InputUniformLoad(TypedDict):
    member: InputId
    force_per_length: list[float]
    moment_per_length: list[float]

class InputTrapezoidal_load(TypedDict):
    """Force per length that varies linearly between two sections and is zero outside. Global axes,
    N/m. Elastic and Winkler frames only."""
    member: InputId
    # Start section x/L from node i, less than end.
    start: float
    # End section x/L.
    end: float
    force_per_length_start: InputVector3
    force_per_length_end: InputVector3

class InputPoint_load(TypedDict):
    """Concentrated force (N) and moment (N·m) inside a member. Global axes. Elastic and Winkler
    frames only. At an end, use a nodal load."""
    member: InputId
    # Section x/L from node i.
    position: float
    force: InputVector3
    moment: InputVector3

class InputSurface_load(TypedDict):
    """Uniform force per area over one shell. Global axes, N/m²."""
    shell: InputId
    force_per_area: InputVector3

class InputPressure_loadRequired(TypedDict):
    shells: list[InputId]
    # Global Z of the free surface, m.
    level: float

class InputPressure_load(InputPressure_loadRequired, total=False):
    """Pressure of a fluid or a soil over some shells, along the local +z of each one: pressure +
    unit_weight * (level - Z) where Z is below level, and zero above. The surface may cut a shell.
    Negative values push along -z."""
    # Increase of the pressure per meter of depth, N/m³: 9806.65 for water, or the coefficient of
    # the soil by its weight.
    unit_weight: float
    # Pressure at the free surface and below, N/m², such as a surcharge.
    pressure: float

class InputArea_loadRequired(TypedDict):
    # Corners in order around the panel. Nodes between two corners are found, not listed.
    nodes: list[InputId]
    # Global axes, N/m² of panel, also if it is inclined.
    force_per_area: InputVector3

class InputArea_load(InputArea_loadRequired, total=False):
    """Uniform force over a flat convex panel without shells, such as a floor, a roof, or a facade.
    Its edges pass it to the members along them, or to the sides of the shells where there is no
    member."""
    # Global direction that the panel spans, one way. Without it, two ways, and the panel must be a
    # rectangle.
    span: InputVector3

class InputTorsion_amplification(TypedDict):
    """Multiplies an accidental torsion by (r / limit)^2, from 1 to maximum. r is the greatest
    displacement of the nodes of the upper level along the direction over the mean of the greatest
    and the least. Both numbers come from a code."""
    limit: float
    maximum: float

class InputSeismic_loadRequired(TypedDict):
    # Horizontal global direction; normalized.
    direction: InputVector3
    # Cases whose downward loads are the seismic weight, with nonnegative factors: nodal loads,
    # loads on elements, and self_weight.
    weight: list[InputTerm]
    # k of the height above the base: 1 is an inverted triangle.
    exponent: float

class InputSeismic_load(InputSeismic_loadRequired, total=False):
    """Equivalent lateral force of an earthquake: a base shear V shared among model.stories as V W
    h^k / sum(W h^k), and in each story among its nodes by their weight. It becomes nodal loads,
    so every analysis and combination accepts the case, which has no other loads. Declare either
    coefficient or base_shear. No code values are built in."""
    # Base shear over the weight above the base.
    coefficient: float
    # Base shear, N.
    base_shear: float
    # Accidental eccentricity over the width of the nodes at the upper level, across the direction,
    # such as 0.05. The torsion is force by eccentricity by width, positive about +Z. Only 0 in D2.
    eccentricity: float
    # Rule for the torsion of each story, with the displacements of this case and its torsion
    # without amplification. Needs an eccentricity and a structure without nonlinear springs.
    torsion_amplification: InputTorsion_amplification
    # Height of the base, m; by default the lowest story level. Weight at the base or below it gets
    # no force.
    base: float

class InputShellRequired(TypedDict):
    id: InputId
    # Distinct D3 nodes with six DOFs, in order around a triangle or a convex quadrilateral. The
    # normal z follows the right-hand rule.
    nodes: list[InputId]

class InputShell(InputShellRequired, total=False):
    """Elastic element of three or four nodes for walls and slabs, with membrane and bending, for
    every analysis of members. In nonlinearStatic, pushover, and timeHistory with nonlinear it
    stays elastic, unless its section is reinforced. Its law is elastic with E and G; nu = E/(2G)
    - 1. rho counts only for self_weight: mass comes from nodes or from load cases. Ids share one
    sequence with members and springs."""
    # Constant thickness, m. Required, with law, unless there is a section.
    thickness: float
    law: str
    # Id in shell_sections, instead of thickness and law. Its axes x and y are the local ones, so
    # axis is required unless the section is the same in every direction.
    section: str
    # Global direction whose projection on the shell is local x. Absent: from the middle of side 4-1
    # to the middle of side 2-3, or along side 1-2 of a triangle.
    axis: InputVector3

class InputShell_bedRequired(TypedDict):
    id: str
    shells: list[InputId]
    # Modulus of subgrade reaction, positive: pressure over settlement, N/m³.
    modulus: float

class InputShell_bed(InputShell_bedRequired, total=False):
    """Elastic ground under walls and slabs, consistent with their shapes: springs along the normal,
    with friction and the shear stiffness of the ground if given. It pushes and pulls, so the
    response is linear, unless compression_only; a negative pressure in the results is ground that
    would have to pull. Each shell rests on one bed at most."""
    # Nodes with another modulus, which varies between nodes with the shapes of the shell: stiffer
    # borders, or zones of the ground.
    node_moduli: list[InputNode_modulus]
    # Shear stress over the sliding of the face on the ground, equal in every direction, N/m³. It
    # acts at half the thickness from the nodes. Without it, supports or walls must hold the slab in
    # its plane.
    friction: float
    # Second parameter G of Pasternak and Vlasov, N/m: the ground presses with k w - G lap(w).
    shear_stiffness: float
    # Required with shear_stiffness. Whether the ground goes on outside the border of the shells and
    # helps there, openings included. It needs free ground for a few times sqrt(G/k).
    beyond: bool
    # Global direction from the shells to the ground. By default [0, 0, -1], below.
    toward: InputVector3
    # The ground does not pull and the shells come off it, wherever that is inside each shell. Only
    # in nonlinearStatic and without shear_stiffness; friction goes on where they come off.
    compression_only: bool

class InputNode_modulus(TypedDict):
    node: InputId
    # N/m³; 0 is a hole in the ground.
    modulus: float

class InputShell_materialRequired(TypedDict):
    id: str
    # Young's modulus along direction 1, positive, Pa. In the direction 3, normal to the shell,
    # there is no stress.
    modulus: float

class InputShell_material(InputShell_materialRequired, total=False):
    """Material of a layer, a rib, or a deck of shell_sections. Isotropic without modulus_across."""
    # Along direction 2, Pa. With it, shear_modulus and transverse_shear are required.
    modulus_across: float
    # Strain along 2 over the one of a stress along 1, with its sign changed.
    poisson: float
    # In the plane, Pa. Isotropic: E/(2(1 + poisson)) by default.
    shear_modulus: float
    # [G13, G23], Pa. G23 is the rolling shear of timber. Isotropic: shear_modulus by default.
    transverse_shear: list[float]
    # kg/m³, for self_weight.
    density: float
    # Along 1 and 2, 1/K. Required to heat a shell of this material.
    expansion: list[float]

class InputShell_sectionRequired(TypedDict):
    id: str

class InputShell_section(InputShell_sectionRequired, total=False):
    """What a wall or slab is made of: exactly one of layers, ribbed, stiffness, and reinforced.
    Without slip between its parts."""
    # From the -z face to the +z one. Cross-laminated timber has layers at 0 and pi/2.
    layers: list[InputShell_layer]
    # Height of the -z face over the plane of the nodes, m, only with layers. By default they are
    # centered on the nodes.
    bottom: float
    ribbed: InputShell_ribbed
    stiffness: InputShell_stiffness
    reinforced: InputShell_reinforced

class InputShell_reinforcedRequired(TypedDict):
    # Positive, m.
    thickness: float
    # Strips of the thickness, each with its plane stress. One is enough for a wall bent only in its
    # plane; a slab needs about ten.
    strips: int
    concrete: InputCracked_concrete

class InputShell_reinforced(InputShell_reinforcedRequired, total=False):
    """Concrete that cracks and crushes, centered on the nodes, with layers of bars that yield: for
    walls and slabs up to damage. Only in nonlinearStatic, pushover, and timeHistory with
    nonlinear, in shells of four nodes. Transverse shear is elastic, so it does not see punching."""
    # Length of the zone that crushes with the strain ecu, m; by default, the thickness.
    crushing_length: float
    bars: list[InputShell_bars]

class InputCracked_concreteRequired(TypedDict):
    # Strength in compression, Pa.
    fc: float
    # Strain at the strength.
    ec0: float
    # Stress kept after crushing, Pa.
    fcu: float
    # Strain where the stress is fcu, over crushing_length; greater than ec0.
    ecu: float

class InputCracked_concrete(InputCracked_concreteRequired, total=False):
    """Concrete in plane stress, with cracks that turn with the strains, and no Poisson effect. All
    are positive magnitudes. The modulus is 2 fc/ec0."""
    # Strength in tension, Pa.
    ft: float
    # Energy that opens a crack, J/m2; needed with ft. It makes the result independent of the mesh.
    fracture_energy: float
    # Of the section with its bars, kg/m3.
    density: float

class InputShell_barsRequired(TypedDict):
    # Name in model.laws, such as one of kind steel.bilinear_kinematic.
    law: str
    # Area per width, m2/m.
    area: float
    # Height over the plane of the nodes along local z, m.
    z: float

class InputShell_bars(InputShell_barsRequired, total=False):
    # From local x to the bars, about local z, rad.
    angle: float

class InputShell_layerRequired(TypedDict):
    # Id in shell_materials.
    material: str
    # Positive, m.
    thickness: float

class InputShell_layer(InputShell_layerRequired, total=False):
    # From local x to direction 1, about local z, rad.
    angle: float

class InputShell_ribbedRequired(TypedDict):
    slab: InputShell_layer

class InputShell_ribbed(InputShell_ribbedRequired, total=False):
    """Solid slab with ribs in one or two directions, spread over their spacing, and a deck that
    helps along x. The bending between ribs is not in the results."""
    # Ribs that go along local x.
    ribs_x: InputShell_ribs
    ribs_y: InputShell_ribs
    deck: InputShell_deck
    # Height of the middle of the solid slab over the plane of the nodes, m.
    middle: float
    # Ribs on the +z face instead of the -z one.
    ribs_above: bool

class InputShell_ribs(TypedDict):
    # Id in shell_materials. Its modulus acts along the rib.
    material: str
    # m.
    width: float
    # From the face of the solid slab, m.
    depth: float
    # Between the middles of the ribs, m.
    spacing: float

class InputShell_deck(TypedDict):
    # Id in shell_materials.
    material: str
    # Per width, m²/m.
    area: float
    # About its own centroid, per width, m⁴/m.
    inertia: float
    # From the face of the solid slab to the centroid, m.
    depth: float

class InputShell_stiffnessRequired(TypedDict):
    # Distance between the faces, positive, m. It places what acts on them and spreads the
    # temperature.
    thickness: float
    # A, N/m.
    membrane: list[list[float]]
    # D, N·m.
    bending: list[list[float]]
    # Transverse, with its correction already in it, N/m.
    shear: list[list[float]]

class InputShell_stiffness(InputShell_stiffnessRequired, total=False):
    """Known matrices, in local axes and with strains exx, eyy, gxy and curvatures kxx, kyy, kxy."""
    # B, N. By default zero.
    coupling: list[list[float]]
    # kg/m², for self_weight.
    mass_per_area: float
    # 1/K, as a homogeneous shell. Required to heat it.
    expansion: float

class InputShell_temperatureRequired(TypedDict):
    shells: list[InputId]
    # At the middle between the faces, K.
    delta_t_kelvin: float

class InputShell_temperature(InputShell_temperatureRequired, total=False):
    """Change of temperature of walls and slabs. Free ones deform without forces."""
    # Linear change along local z, K/m.
    gradient_kelvin_per_m: float
    # Linear expansion coefficient, 1/K. Required for shells with thickness and law, and for those
    # with a reinforced section, whose concrete and bars stretch alike; the other sections take it
    # from their materials.
    alpha_per_kelvin: float

class InputVarying_loadRequired(TypedDict):
    shell: InputId

class InputVarying_load(InputVarying_loadRequired, total=False):
    """Force per area of one shell with a value at each node, in their order, interpolated with its
    shapes. Exactly one of force_per_area and pressure."""
    # Global, N/m².
    force_per_area: list[InputVector3]
    # Along the local +z, N/m².
    pressure: list[float]

class InputEdge_load(TypedDict):
    """Force along one side of a shell, linear between its ends. On a side that two shells share,
    load only one."""
    shell: InputId
    # Ends of the side.
    nodes: list[InputId]
    # At each of the nodes, global, N/m.
    force_per_length: list[InputVector3]

class InputUniform_temperatureRequired(TypedDict):
    member: InputId
    # Linear expansion coefficient, 1/K.
    alpha_per_kelvin: float
    # Temperature change at the centroid, K.
    delta_t_kelvin: float

class InputUniform_temperature(InputUniform_temperatureRequired, total=False):
    # Linear change along local y, K/m. Frames only.
    gradient_y_kelvin_per_m: float
    # Linear change along local z, K/m. frame3d kinds only.
    gradient_z_kelvin_per_m: float

class InputPrescribed(TypedDict):
    """Displacement in m, or rotation in rad, imposed on a DOF in global axes."""
    node: InputId
    dof: InputDof
    value: float

class InputStory(TypedDict):
    """Story between two heights in m, Z in D3 and Y in D2, with nodes at both (within 1 mm). Adds
    drifts, forces that cross each level, mass, and centers to the results. Loads at a level
    belong to the story below it. Every analysis of members accepts it."""
    id: str
    bottom: float
    top: float

class InputGroupRequired(TypedDict):
    id: str

class InputGroup(InputGroupRequired, total=False):
    """Members, springs, and shells whose forces are read together in each story, such as a wall or
    all the frames. Not empty; it may share members with other groups. Needs stories. along is the
    horizontal direction of the first axis of its forces, and Z that of the third; without it,
    they are in global axes. A spectrum combines the forces in these axes, so a wall in any
    direction needs it to have its own shear."""
    members: list[InputId]
    shells: list[InputId]
    along: list[float]

class InputRigid_linkRequired(TypedDict):
    master: InputId
    slaves: list[InputId]

class InputRigid_link(InputRigid_linkRequired, total=False):
    """Nodes that follow a master as if a rigid piece joined them, for small rotations: u = u_m + θ_m
    × r and θ = θ_m. dofs are the components that follow it, in global axes, all those of each
    slave without it; the others stay free. The master needs the rotations that move its slaves. A
    component follows only one node, also with diaphragms, and cannot have a support; a master can
    follow another one."""
    dofs: list[InputDof]

class InputEdge_panel(TypedDict):
    """Shells of one wall or slab, joined to one another, whose bending moments at the corners follow
    from those of the center and the shear by equilibrium. An element of four nodes repeats at its
    edge the moment of its middle, which is too low at a support. The results of shells and all
    that reads them, such as concrete_design.slabs, have the corrected ones, also in each mode of
    a spectrum. Triangles keep theirs."""
    shells: list[InputId]

class InputDiaphragm(TypedDict):
    master: InputId
    slaves: list[InputId]

class InputNode(TypedDict):
    id: InputId
    dim: Literal['D2', 'D3']
    coordinates: list[float]
    dofs: list[InputDof]

class InputMemberRequired(TypedDict):
    id: InputId
    nodes: list[InputId]
    section: str
    # Empty in frame2d.fiber and frame3d.fiber, whose laws are in the section.
    law: str

class InputMember(InputMemberRequired, total=False):
    # If absent: frame2d.euler_elastic for D2, frame3d.euler_elastic for D3. frame2d.fiber and
    # frame3d.fiber take a section with fibers and run in nonlinearStatic, pushover, and timeHistory
    # with nonlinear. Unknown kind: Unsupported.
    element: str
    orientation: list[float]
    # Local z moment in D2; local [T,My,Mz] in D3. Euler only.
    release_i: bool | list[bool]
    release_j: bool | list[bool]
    winkler: InputWinkler
    spring_i: InputEnd_springs
    spring_j: InputEnd_springs
    # Rigid arm: global vector from the first node to the start of the deformable part, m. Z must be
    # 0 in D2. Frames only. Loads, stations and end forces refer to the deformable part.
    offset_i: InputVector3
    # Rigid arm at the second node, from the node to the end of the deformable part, m.
    offset_j: InputVector3
    # Id in hinges: plastic hinge at the start of the deformable part. frame3d.euler_elastic and
    # frame3d.fiber only, in nonlinearStatic, pushover, and timeHistory with nonlinear, and not
    # beside a release at the same end.
    hinge_i: str
    # The same at its end.
    hinge_j: str
    # Where the loads of its span act, [y, z] from the centroid of the section in local axes, m,
    # such as the top flange that a slab loads. They twist the member if it is not the shear center,
    # and with second_order of stagedConstruction they push it over from there. Without it they act
    # on the centroid. Its own weight always does. frame3d.euler_elastic only, without hinges, and
    # not with second_order of nonlinearStatic, pushover, or timeHistory.
    load_point: list[float]  # m

class InputParameter(TypedDict):
    name: str
    value: float

class InputSectionRequired(TypedDict):
    id: str
    properties: list[InputParameter]

class InputSection(InputSectionRequired, total=False):
    """Members of frame3d.euler_elastic need A, J, Iy, and Iz in properties, or a profile. Optional
    there: the shear areas Asy and Asz, m²; the warping constant Iw, m⁶; the shear center ys and
    zs from the centroid, m; and beta_y = ∫y(y²+z²)dA/Iz − 2ys and beta_z = ∫z(y²+z²)dA/Iy − 2zs,
    m. Those not given are zero, and with none of the last five the member has only Saint-Venant
    torsion."""
    fibers: InputFibers
    # Shape of a member of frame3d.euler_elastic, which gives A, J, Iy, Iz, Iw, ys, zs, beta_y, and
    # beta_z. A value of properties, such as that of a table, replaces its own. Its principal axes
    # must be y and z, which are those of the member.
    profile: InputSteel_shape

class InputHinge(TypedDict):
    """Plastic hinge without length at the end of a spatial member. It does not turn until the
    moments reach the surface (|My|/cy)^exponent + (|Mz|/cz)^exponent = 1, with the capacities of
    its axial force; exponent exceeds 1, and 2 is an ellipse. curve_y and curve_z have [plastic
    rotation, part of the capacity] from rotation 0, in rad, for bending about local y and z:
    straight between points, and the last part holds beyond them. repeated is the part of the
    rotation inside the greatest one reached that also moves along the curve: 0 follows the
    envelope and 1 counts every cycle in full. The axial force moves the surface, but there is no
    plastic elongation."""
    id: str
    capacity: list[InputHinge_capacity]
    exponent: float
    curve_y: list[list[float]]
    curve_z: list[list[float]]
    repeated: float

class InputIsolatorRequired(TypedDict):
    id: InputId
    nodes: list[InputId]
    kind: Literal['rubber', 'lead_rubber', 'friction_pendulum']
    vertical_stiffness: float

class InputIsolator(InputIsolatorRequired, total=False):
    """Seismic isolator with a vertical axis, from its lower node to the upper one on the same
    vertical, or from the ground to its only node; D3. id shares the members namespace. It needs
    nonlinearStatic, pushover, or timeHistory with nonlinear. rubber has stiffness, horizontal,
    N/m. lead_rubber adds initial_stiffness, before yielding, and strength, N, its force at zero
    displacement in a wide cycle; stiffness is then the one after yielding. friction_pendulum has
    radius, m, that of its motion, friction, a constant coefficient, and initial_stiffness, before
    sliding; it lifts instead of pulling. Both horizontal directions work together.
    vertical_stiffness, N/m, is that in compression, and tension_stiffness the same unless given.
    The axial force on the displacement and the shear on the height give moments: moment_at_bottom
    is the part of the lower node, 0.5 unless given, and 1 for a pendulum with its dish below."""
    tension_stiffness: float
    stiffness: float
    initial_stiffness: float
    strength: float
    radius: float
    friction: float
    moment_at_bottom: float

class InputHinge_capacity(TypedDict):
    """Moments resisted with one axial force, N, positive in tension: magnitudes of the negative and
    the positive one about local y and z, N·m, with the signs of the stations. The points go in
    increasing order of axial; straight between them, and constant beyond the first and the last."""
    axial: float
    about_y: list[float]
    about_z: list[float]

class InputFibers(TypedDict, total=False):
    """Section of frame2d.fiber or frame3d.fiber, with at least one area or bar and at most 1000
    fibers. Local y and z are measured from the member axis, wherever the centroid is. Bars add to
    the other areas: the area they displace is not removed. crushing_length is the length of
    member, m, over which the concrete crushes with the strains of its law; by default, the depth
    of the section along y and, in frame3d.fiber, the lesser of its depths along y and z. torsion
    is GJ in N·m2, elastic: frame3d.fiber requires it and frame2d.fiber does not use it. density,
    in kg/m3 over the area without bars, is only for self_weight. The properties of the section
    are not used. law_strains also gives law_min and law_max in strains: those of the laws as they
    are written, before the falling branch of the concrete is stretched to crushing_length."""
    patches: list[InputFiber_patch]
    polygons: list[InputFiber_polygon]
    circles: list[InputFiber_circle]
    bars: list[InputFiber_bar]
    crushing_length: float
    law_strains: bool
    torsion: float
    density: float

class InputFiber_patchRequired(TypedDict):
    law: str
    y: list[float]
    z: list[float]
    strips: int

class InputFiber_patch(InputFiber_patchRequired, total=False):
    """Rectangle between two values of local y and two of local z, m, in ascending order. It is
    divided into equal strips along y and into strips_z along z, one by default: frame3d.fiber
    needs several to bend about y."""
    strips_z: int

class InputFiber_polygonRequired(TypedDict):
    law: str
    points: list[list[float]]
    strips: int

class InputFiber_polygon(InputFiber_polygonRequired, total=False):
    """Polygon with corners [y, z] in order, m, in either sense; it may be concave, but its sides
    must not cross. holes are polygons inside it. A grid of strips along y and strips_z along z,
    one by default, cuts its bounding box, and each fiber has the exact area and centroid of its
    part."""
    holes: list[list[list[float]]]
    strips_z: int

class InputFiber_circleRequired(TypedDict):
    law: str
    center: list[float]
    radius: float
    rings: int
    sectors: int

class InputFiber_circle(InputFiber_circleRequired, total=False):
    """Circle about center [y, z], or a tube with inner_radius, m, divided into rings of equal
    thickness and equal sectors. Each fiber has the exact area and centroid of its part."""
    inner_radius: float

class InputFiber_barRequired(TypedDict):
    law: str
    area: float
    y: float

class InputFiber_bar(InputFiber_barRequired, total=False):
    """Area at one point, m2 and m, such as a reinforcing bar. Without z, 0: a layer, in the plane."""
    z: float

class InputLawRequired(TypedDict):
    name: str
    parameters: list[InputParameter]

class InputLaw(InputLawRequired, total=False):
    # If absent, preserves historical parameter handling. Nonlinear laws connect to spring.nonlinear
    # and to the fibers of a section. concrete.parabolic takes fc, ec0, fcu, and ecu as positive
    # magnitudes, Pa and strain: a parabola up to fc at ec0, a line down to fcu at ecu, and no
    # tension; it unloads with slope 2 fc/ec0. elastic_plastic takes the stiffness E and the limits
    # positive and negative, magnitudes: beyond them the force stays and unloading follows E;
    # without one there is no limit on that side, and with zero that side lets go and leaves no gap,
    # as ground under a footing.
    kind: Literal['elastic', 'steel.bilinear_kinematic', 'concrete.parabolic', 'multilinear_elastic', 'elastic.cubic', 'elastic_plastic']
    points: list[list[float]]
    mode: Literal['both', 'compression_only', 'tension_only']

class InputSupport(TypedDict):
    id: str
    node: InputId
    restrained: list[InputDof]

class InputDofValue(TypedDict):
    dof: InputDof
    value: float

class InputMass(TypedDict):
    id: str
    node: InputId
    values: list[InputDofValue]

class InputLoad(TypedDict):
    node: InputId
    values: list[InputDofValue]

class InputCaseRequired(TypedDict):
    name: str
    # At most 200000 load records of any kind in all cases.
    loads: list[InputLoad]

class InputCase(InputCaseRequired, total=False):
    member_loads: list[InputUniformLoad]
    member_trapezoidal_loads: list[InputTrapezoidal_load]
    member_point_loads: list[InputPoint_load]
    # Temperature change of one member, constant along its length: linear expansion coefficient per
    # kelvin, change at the centroid in kelvin, and on frames an optional linear gradient over the
    # section. At most one record per member and case.
    temperature_loads: list[InputUniform_temperature]
    surface_loads: list[InputSurface_load]
    pressure_loads: list[InputPressure_load]
    shell_temperatures: list[InputShell_temperature]
    varying_loads: list[InputVarying_load]
    edge_loads: list[InputEdge_load]
    area_loads: list[InputArea_load]
    seismic_load: InputSeismic_load
    # Displacements, m, and rotations, rad, that supports are given in this case only; combinations
    # multiply them by the factor of the case. Each DOF must be in a support or in the prescribed of
    # the model, whose values must then be zero: every other case holds it still, so all of them
    # share one stiffness. For linearStatic, nonlinearStatic, which multiplies them by its load
    # factor too, pDeltaCombinations, and the static loads of responseSpectrum.
    prescribed: list[InputPrescribed]
    # Gravity in global axes, m/s², such as [0, 0, -9.80665], or [0, -9.80665, 0] in the plane. It
    # weighs all members and shells with their density, besides the loads of the case. Springs do
    # not weigh, and rigid arms do not either. A truss passes half of its weight to each node, and
    # its results have the shear and moment of a bar on two hinges.
    self_weight: list[float]

class InputCombination(TypedDict):
    id: str
    terms: list[InputTerm]

class InputTerm(TypedDict):
    case: str
    factor: float

class LinearStaticAnalysis(TypedDict):
    method: Literal['linearStatic']

class PDeltaAnalysis(TypedDict):
    method: Literal['pDelta']
    options: InputPDeltaOptions

class PDeltaCombinationsAnalysis(TypedDict):
    method: Literal['pDeltaCombinations']
    options: InputP_delta_combinations_options

class ModalAnalysis(TypedDict):
    method: Literal['modal']
    options: InputModalOptions

class SpectrumAnalysis(TypedDict):
    method: Literal['responseSpectrum']
    options: InputSpectrumOptions

class NonlinearStaticAnalysis(TypedDict):
    method: Literal['nonlinearStatic']
    options: InputNewton_options

class SoilProfileAnalysis(TypedDict):
    method: Literal['soilProfile']
    options: InputSoil_options

class Consolidation1dAnalysis(TypedDict):
    method: Literal['consolidation1d']
    options: InputConsolidation_options

class BucklingLinearAnalysis(TypedDict):
    method: Literal['buckling.linear']
    options: InputBuckling_options

class TimeHistoryAnalysis(TypedDict):
    method: Literal['timeHistory']
    options: InputTime_history_options

class PushoverAnalysis(TypedDict):
    method: Literal['pushover']
    options: InputPushover_options

class ConcreteSectionsAnalysis(TypedDict):
    method: Literal['concreteSections']
    options: InputConcrete_sections_options

class RetainingWallsAnalysis(TypedDict):
    method: Literal['retainingWalls']
    options: InputRetaining_walls

class ConnectionsAnalysis(TypedDict):
    method: Literal['connections']
    options: InputConnections

class CableNetworkAnalysis(TypedDict):
    method: Literal['cableNetwork']
    options: InputCable_network

class PowerLinesAnalysis(TypedDict):
    method: Literal['powerLines']
    options: InputPower_lines

class TanksAnalysis(TypedDict):
    method: Literal['tanks']
    options: InputTanks

class CompositeBeamsAnalysis(TypedDict):
    method: Literal['compositeBeams']
    options: InputComposite_beams

class SilosAnalysis(TypedDict):
    method: Literal['silos']
    options: InputSilos

class GravityDamsAnalysis(TypedDict):
    method: Literal['gravityDams']
    options: InputGravity_dams

class MasonryAnalysis(TypedDict):
    method: Literal['masonry']
    options: InputMasonry_options

class SteelMembersAnalysis(TypedDict):
    method: Literal['steelMembers']
    options: InputSteel_members

class SlopesAnalysis(TypedDict):
    method: Literal['slopes']
    options: InputSlopes_options

class LiquefactionAnalysis(TypedDict):
    method: Literal['liquefaction']
    options: InputLiquefaction_options

class SheetWallsAnalysis(TypedDict):
    method: Literal['sheetWalls']
    options: InputSheet_walls_options

class SiteResponseAnalysis(TypedDict):
    method: Literal['siteResponse']
    options: InputSite_response_options

class RecordSpectrumAnalysis(TypedDict):
    method: Literal['recordSpectrum']
    options: InputRecord_spectrum_options

class SoilTestsAnalysis(TypedDict):
    method: Literal['soilTests']
    options: InputSoil_tests_options

class GroundImprovementAnalysis(TypedDict):
    method: Literal['groundImprovement']
    options: InputGround_improvement_options

class SoilStructureAnalysis(TypedDict):
    method: Literal['soilStructure']
    options: InputSoil_structure_options

class PilesAnalysis(TypedDict):
    method: Literal['piles']
    options: InputPiles

class HarmonicAnalysis(TypedDict):
    method: Literal['harmonic']
    options: InputHarmonic_options

class RandomVibrationAnalysis(TypedDict):
    method: Literal['randomVibration']
    options: InputRandom_vibration_options

class MovingLoadsAnalysis(TypedDict):
    method: Literal['movingLoads']
    options: InputMoving_loads_options

class FootfallAnalysis(TypedDict):
    method: Literal['footfall']
    options: InputFootfall_options

class RaftAnalysis(TypedDict):
    method: Literal['raft']
    options: InputRaft_options

class StagedConstructionAnalysis(TypedDict):
    method: Literal['stagedConstruction']
    options: InputStaged_options

class SolidsAnalysis(TypedDict):
    method: Literal['solids']
    options: InputSolids

class FootingsAnalysis(TypedDict):
    method: Literal['footings']
    options: InputFootings_options

class InputModelRequired(TypedDict):
    axes: Literal['Z-up']
    nodes: list[InputNode]
    members: list[InputMember]
    sections: list[InputSection]
    laws: list[InputLaw]
    supports: list[InputSupport]
    masses: list[InputMass]

class InputModel(InputModelRequired, total=False):
    prescribed: list[InputPrescribed]
    diaphragms: list[InputDiaphragm]
    rigid_links: list[InputRigid_link]
    edge_moments: list[InputEdge_panel]
    springs: list[InputSpring]
    base_springs: list[InputBase_springs]
    shells: list[InputShell]
    shell_beds: list[InputShell_bed]
    member_beds: list[InputMember_bed]
    shell_materials: list[InputShell_material]
    shell_sections: list[InputShell_section]
    hinges: list[InputHinge]
    isolators: list[InputIsolator]
    stories: list[InputStory]
    groups: list[InputGroup]
    strips: list[InputStrip]
    struts: list[InputBay_strut]

class InputMassSourceRequired(TypedDict):
    method: Literal['masses_from_case', 'system_case', 'masses_from_system_case']
    case: str
    factor: float
    direction: list[float]
    gravity: float

class InputMassSource(InputMassSourceRequired, total=False):
    # Other cases whose mass adds to that of case, each one with its factor.
    additional_cases: list[InputMass_case]

class InputMass_case(TypedDict):
    case: str
    factor: float

class InputPDeltaOptionsRequired(TypedDict):
    gravity: InputTerm
    lateral: InputTerm
    tolerance: float
    max_iterations: int
    displacement_scale: float
    rotation_scale: float

class InputPDeltaOptions(InputPDeltaOptionsRequired, total=False):
    member_parts: InputMember_parts

class InputP_delta_combinations_optionsRequired(TypedDict):
    tolerance: float
    max_iterations: int

class InputP_delta_combinations_options(InputP_delta_combinations_optionsRequired, total=False):
    """Second order of every combination of the model, which needs at least one: (K + Kg)u = sum of
    factor * load, with Kg from the axial forces of the same solution. tolerance is the last
    correction over the solution, in the energy norm."""
    member_parts: InputMember_parts

class InputModalOptionsRequired(TypedDict):
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    directions: list[list[float]]

class InputModalOptions(InputModalOptionsRequired, total=False):
    mass_source: InputMassSource

class InputSpectrumTable(TypedDict):
    pairs: list[list[float]]
    units: Literal['periodSecondsAccelerationMetersPerSecondSquared', 'frequencyHertzAccelerationMetersPerSecondSquared']
    damping: float
    interpolation: Literal['linear', 'logLog']
    extrapolation: Literal['error', 'plateau']

class InputSpectrumDirectionRequired(TypedDict):
    direction: list[float]
    spectra: list[InputSpectrumTable]

class InputSpectrumDirection(InputSpectrumDirectionRequired, total=False):
    # Acceleration of the mass that the modes do not represent, m/s², applied as a static load. It
    # is usually that of the spectrum at period zero. Without it that mass is left out.
    residual_acceleration: float
    # Least base shear along the direction, before directional_factors, N. A smaller one multiplies
    # the spectrum of this direction, so all its values grow in the same proportion; scale in its
    # envelope says how much.
    minimum_base_shear: float
    # Accidental eccentricity over the width of the nodes at the upper level of each story, across
    # the direction, such as 0.05. What each floor adds to the story shear, combined between modes,
    # by that distance is a static torsion to both sides, added to every value of the envelope.
    # Needs model.stories in D3 and a horizontal direction.
    eccentricity: float
    # Rule for the torsion of each story, with the static displacements of the floor forces and
    # their torsion, the worse of both sides. Needs an eccentricity.
    torsion_amplification: InputTorsion_amplification

class InputSpectrum_combination(TypedDict):
    id: str
    # Cases, such as gravity, each one with its factor and without repeating any.
    static_loads: list[InputTerm]
    # Multiplies the last envelope, that of all the directions, which acts in both senses.
    spectrum_factor: float

class InputSpectrumOptionsRequired(TypedDict):
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    directions: list[InputSpectrumDirection]
    modal_combination: Literal['srss', 'cqc']
    # percentage: the greatest of each direction in full with secondary_factor of the others. cqc3:
    # the critical angle of the first two spectra about the third axis; the directions must be
    # perpendicular. directional_factors multiply each spectrum in all of them.
    directional_combination: Literal['srss', 'weightedSum', 'percentage', 'cqc3']
    directional_factors: list[float]

class InputSpectrumOptions(InputSpectrumOptionsRequired, total=False):
    # Required by percentage and only for it, such as 0.3.
    secondary_factor: float
    # Static loads together with the earthquake. seismic_combinations of the results has the
    # greatest and least value of each response.
    combinations: list[InputSpectrum_combination]
    mass_source: InputMassSource

class InputWinklerK(TypedDict):
    k: float

class InputWinklerKyKz(TypedDict):
    ky: float
    kz: float

class InputSpringRequired(TypedDict):
    id: InputId
    nodes: list[InputId]
    kind: Literal['spring.linear', 'spring.nonlinear']
    dof: InputDof

class InputSpring(InputSpringRequired, total=False):
    """One node to ground, two between distinct nodes; id shares the members namespace. One local DOF
    per spring. direction/rotation are mutually exclusive. spring.linear requires k without law;
    spring.nonlinear requires law without k, and also requires nonlinearStatic, pushover, or
    timeHistory with nonlinear. The law is interpreted as F(δ) or M(θ), without material or
    geometry conversion."""
    k: float
    law: str
    direction: list[float]
    rotation: list[list[float]]

class InputNewton_optionsRequired(TypedDict):
    case: str
    load_factors: list[float]
    tolerance: float
    max_iterations: int
    force_scale: float

class InputNewton_options(InputNewton_optionsRequired, total=False):
    """Absolute factors, allowing unloading/repetitions. tolerance measures the residual infinity
    norm/force_scale. Each additional criterion requires its positive scale; all active criteria
    must be satisfied. second_order is that of pushover, false unless given. Combinations are not
    supported."""
    displacement_tolerance: float
    energy_tolerance: float
    displacement_scale: float
    energy_scale: float
    second_order: bool

class InputGeo_parameter(TypedDict):
    """A value in the units of its field, and where it comes from: measured, assumed, correlated,
    from another measurement by a correlation such as those of soilTests, or range, taken from the
    usual range of the soil. It changes no result: the results list the fields of each origin, but
    for the measured ones."""
    value: float
    provenance: Literal['measured', 'assumed', 'correlated', 'range']

class InputSoil_layerRequired(TypedDict):
    thickness_m: float

class InputSoil_layer(InputSoil_layerRequired, total=False):
    gamma_kn_m3: InputGeo_parameter
    gamma_sat_kn_m3: InputGeo_parameter

class InputSoil_optionsRequired(TypedDict):
    layers: list[InputSoil_layer]
    depths_m: list[float]

class InputSoil_options(InputSoil_optionsRequired, total=False):
    """γ required in each layer; γsat required below zw; zw and γw required even in dry conditions.
    Missing data produces ENG-E-0003. The structural model, cases, and combinations must be empty.
    Depth positive downward; stresses in kPa with compression positive."""
    groundwater_depth_m: InputGeo_parameter
    water_unit_weight_kn_m3: InputGeo_parameter

class InputConsolidation_layerRequired(TypedDict):
    thickness_m: InputGeo_parameter
    elements: int

class InputConsolidation_layer(InputConsolidation_layerRequired, total=False):
    """Layer that consolidates. Give at least two of cv_m2_s, mv_per_kpa and k_m_s: with cv =
    k/(mv·γw), the third is derived and reported in derived. With all three, cv may differ from
    that by 1e-10 relative at most. kh_m_s, horizontal permeability, is for drains, and
    secondary_ratio, Cα/(1 + e0), the strain in each tenfold time, for secondary; a layer without
    secondary_ratio has none."""
    cv_m2_s: InputGeo_parameter
    mv_per_kpa: InputGeo_parameter
    k_m_s: InputGeo_parameter
    kh_m_s: InputGeo_parameter
    secondary_ratio: InputGeo_parameter

class InputMember_bedRequired(TypedDict):
    id: str
    members: list[InputId]

class InputMember_bed(InputMember_bedRequired, total=False):
    """Members with winkler whose ground is wanted, taken as one foundation beam: its force, its
    moment about their middle, and its load by stations, in member_ground of every case,
    combination, and spectrum. It changes nothing in the structure, except with compression_only."""
    # Width of the contact, m, positive. With it the results have the pressure, positive where the
    # ground pushes.
    width: float
    # Only with width or compression_only: global direction from the members to the ground. By
    # default down: [0, 0, -1] in D3 and [0, -1, 0] in D2. The pressure is that of the local axis
    # nearest to it.
    toward: InputVector3
    # Even places along each member, both ends included.
    stations: int
    # The ground does not pull: the members come off it where they move away, only in
    # nonlinearStatic. It is that of the local axis nearest to toward; the other axis still pushes
    # and pulls.
    compression_only: bool

class InputConsolidation_loadRequired(TypedDict):
    time_s: float

class InputConsolidation_load(InputConsolidation_loadRequired, total=False):
    delta_stress_kpa: InputGeo_parameter

class InputConsolidation_drains_smear(TypedDict):
    """Soil disturbed around the drain: its diameter, and the horizontal permeability of the soil
    over that of the disturbed one, 1 or more. Without it there is none."""
    diameter_m: float
    permeability_ratio: float

class InputConsolidation_drainsRequired(TypedDict):
    depth_m: float

class InputConsolidation_drains(InputConsolidation_drainsRequired, total=False):
    """Vertical drains, by Barron (1948) with equal strains and with the smear and the drain
    resistance of Hansbo. Every layer needs kh_m_s. They go from the surface to depth_m, which
    must be at a node: end a layer there. The spacing goes as layout and spacing_m, or as
    influence_m, the diameter of the soil of each drain; the size as diameter_m, or as band_m, the
    width and thickness of a band, taken as a circle of diameter (a + b)/2."""
    layout: Literal['triangle', 'square']
    spacing_m: float
    influence_m: float
    diameter_m: float
    band_m: list[float]
    # Soil disturbed around the drain: its diameter, and the horizontal permeability of the soil
    # over that of the disturbed one, 1 or more. Without it there is none.
    smear: InputConsolidation_drains_smear
    # Water that a drain carries under a unit gradient, m³/s. Without it the drain has no
    # resistance.
    discharge_m3_s: float

class InputConsolidation_embankmentRequired(TypedDict):
    half_crest_m: float
    slope_m: float

class InputConsolidation_embankment(InputConsolidation_embankmentRequired, total=False):
    """Long embankment on an elastic half-space: half of the width at its crest, width of each slope
    in plan, 0 without slopes, and distance from its axis to the vertical under study, 0 unless
    given."""
    offset_m: float

class InputConsolidation_liftRequired(TypedDict):
    pressure_kpa: InputGeo_parameter
    placed_s: list[float]

class InputConsolidation_lift(InputConsolidation_liftRequired, total=False):
    """Load placed in a straight line between the two times of placed_s, the same one twice for a
    sudden load, and taken off between those of removed_s. With embankment its stress falls with
    the depth; without it, it is the same at every depth. It adds to history."""
    removed_s: list[float]
    embankment: InputConsolidation_embankment

class InputConsolidation_goal(TypedDict, total=False):
    """One of: settlement_m, primary settlement; degree, that settlement over the final one under the
    loads at the end of history, under 1; and effective_stress_kpa, gained at every depth. The
    result has the first time it is met."""
    settlement_m: float
    degree: float
    effective_stress_kpa: float

class InputConsolidation_secondary(TypedDict):
    """Secondary compression, secondary_ratio·H·log((t − origin_s)/(tp − origin_s)) in each layer
    from the time tp at which the primary one gets to primary_degree of the final one."""
    origin_s: float
    primary_degree: float

class InputConsolidation_optionsRequired(TypedDict):
    layers: list[InputConsolidation_layer]
    drainage: Literal['top', 'bottom', 'double']
    history: list[InputConsolidation_load]
    output_times_s: list[float]
    theta: float
    max_step_s: float

class InputConsolidation_options(InputConsolidation_optionsRequired, total=False):
    """Explicit cv,k,mv and γw with provenance; cv=k/(mv γw). The domain limits are 2048 elements and
    8000000 nodal values; the dense budget at this boundary further restricts the effective mesh.
    Increasing history starting at 0; increasing outputs without extrapolation. The structural
    model, cases, and combinations must be empty. Maximum total work
    MAX_CONSOLIDATION_WORK=50000000: sum of substeps across the entire history (load breakpoints
    and outputs) multiplied by the total element count; exceeding the bound is rejected during
    validation with API-E-CONSOLIDATION-WORK. Also MAX_CONSOLIDATION_COST=500000000: Σ intervals
    n³ + Σ substeps n², n free nodes (elements for single drainage, elements−1 for double
    drainage). Saturating u128 arithmetic, without deducting reused factors;
    MAX_CONSOLIDATION_SEGMENTS=256 when joining breakpoints and outputs across the entire history
    (at most 257 load points), MAX_CONSOLIDATION_SUBSTEPS=100000. Exceeding any of these three
    limits produces API-E-CONSOLIDATION-COST (invalid / exit 2) before integration. This implies
    at most 793 elements for single drainage or 794 for double drainage. Cancellation before
    combine/factorize for each interval, between blocks of up to 16 columns in the reference
    backend and at each substep (API-I-CANCELLED). The times of lifts split the history as its
    points do, and count for these limits. goals and secondary need a history that lasts until
    they are met; the time of a goal is looked for up to the last output."""
    water_unit_weight_kn_m3: InputGeo_parameter
    drains: InputConsolidation_drains
    lifts: list[InputConsolidation_lift]
    goals: list[InputConsolidation_goal]
    secondary: InputConsolidation_secondary

class InputGround_motion(TypedDict):
    """Ground acceleration along a global direction, m/s², at equal steps from t = 0 and linear
    between points. Every motion of an analysis has the same number of points."""
    direction: list[float]
    accelerations: list[float]

class InputTime_history_optionsRequired(TypedDict):
    mass_kind: Literal['lumped', 'consistent']
    time_step: float
    history_nodes: list[InputId]

class InputTime_history_options(InputTime_history_optionsRequired, total=False):
    """Response to motions of the ground, forces, and an initial motion acting together; it needs one
    of them. It is linear unless nonlinear is given. The first mode_count modes respond
    dynamically with one of damping, below 1 with motions alone, mode_damping, and rayleigh,
    integrated in closed form; the rest respond statically. With direct, the whole matrices are
    integrated step by step instead, without mode_count, damping, or mode_damping. time_step in s.
    steps is the number of instants with t = 0, that of the longest motion unless given; forces
    and an initial motion alone need it. history_nodes lists the nodes whose motion is written in
    each step, and history_members the members and springs whose end forces are. static_loads are
    cases, such as gravity, each one with its factor: their linear response adds to every instant."""
    mode_count: int
    damping: float
    # One ratio per requested mode.
    mode_damping: list[float]
    rayleigh: InputRayleigh
    steps: int
    motions: list[InputGround_motion]
    functions: list[InputTime_function]
    forces: list[InputTime_force]
    initial: InputInitial_motion
    direct: InputTime_history_direct
    nonlinear: InputTime_history_nonlinear
    history_members: list[InputId]
    static_loads: list[InputTerm]
    mass_source: InputMassSource

class InputPushoverControlRequired(TypedDict):
    node: InputId

class InputPushoverControl(InputPushoverControlRequired, total=False):
    """Displacement of a node that is controlled: either dof, or the horizontal one along angle, rad,
    from global X towards Y, which needs a node in D3. The base shear of the curve is along it."""
    dof: InputDof
    angle: float  # rad

class InputPushover_optionsRequired(TypedDict):
    gravity: list[InputTerm]
    # Displacement of a node that is controlled: either dof, or the horizontal one along angle, rad,
    # from global X towards Y, which needs a node in D3. The base shear of the curve is along it.
    control: InputPushoverControl
    targets: list[float]
    step: float
    second_order: bool
    tolerance: float
    max_iterations: int

class InputPushover_options(InputPushover_optionsRequired, total=False):
    """The gravity cases act first and stay. Then a lateral pattern is scaled so that the control
    displacement goes through targets, m or rad, in increments of at most step; several targets
    make cycles. The pattern is one of lateral, a case; lateral_cases, a sum of cases with
    factors, such as an earthquake along X and part of another along Y; and lateral_pattern, in
    proportion to the mass. A step that does not converge is halved up to five times; where
    concrete of reinforced shells cracks it may take eight times max_iterations. second_order adds
    P-Delta, with moderate rotations, to members and shells, and needs every member to be
    frame2d.fiber, frame3d.fiber, or frame3d.euler_elastic; a wall needs several shells along its
    height. tolerance is the greatest residual over the greatest internal force. states are
    displacements of the control whose results are given, in cases state1, state2, and so on.
    lateral_pattern and performance need mass_kind, and take the mass of the model or of
    mass_source. Combinations are not supported. Heat can be among the gravity cases, and then it
    stays."""
    lateral: str
    lateral_cases: list[InputTerm]
    lateral_pattern: InputPushover_pattern
    states: list[float]
    mass_kind: Literal['lumped', 'consistent']
    mass_source: InputMassSource
    performance: InputPushover_performance

class InputPushover_patternRequired(TypedDict):
    kind: Literal['uniform', 'modal']
    direction: list[float]

class InputPushover_pattern(InputPushover_patternRequired, total=False):
    """Lateral forces whose resultant along direction is 1 N for a factor of 1. uniform is the mass
    times the direction. modal is the mass times a mode of the structure at rest, with its
    torsion: mode, from 1, or, without it, the one of the first mode_count with the most mass
    along direction. modal needs mode_count. combination is the modal pushover: it pushes up to
    the only target with each of the first mode_count modes that has mass along direction, finds
    the performance point of each, and combines what they add to gravity. It needs performance;
    cqc needs damping, over the critical one, and takes the period of each bilinear curve.
    eccentricity is a share of the width of each floor across the direction, from -1 to 1: it adds
    the force of the floor times it as a moment, about +Z when positive, shared by the masses. It
    needs model.stories in D3 and a horizontal direction."""
    mode_count: int
    mode: int
    combination: Literal['srss', 'cqc']
    damping: float
    eccentricity: float

class InputPushover_performanceRequired(TypedDict):
    direction: list[float]
    spectrum: InputSpectrumTable
    rule: InputDemand_rule
    fit: InputBilinear_fit
    iterate: bool

class InputPushover_performance(InputPushover_performanceRequired, total=False):
    """Displacement that an earthquake along direction asks of the structure as one degree of
    freedom, with the shape of the lateral pattern: its forces over the masses. The curve is made
    bilinear up to that displacement, repeating, with iterate, or up to its end. spectrum is
    elastic, with the damping of the structure. control_ratio is the control displacement over
    that of the oscillator; by default, its participation factor. The control must be a
    translation, and the forces must act where the masses are."""
    control_ratio: float

class InputDemand_ruleRequired(TypedDict):
    kind: Literal['n2', 'coefficients']

class InputDemand_rule(InputDemand_ruleRequired, total=False):
    """From the elastic displacement of the oscillator to the inelastic one. n2 is the N2 method of
    Fajfar and needs corner_period, the end of the constant acceleration, s: equal displacements
    from it on and, below, a ductility of 1 + (R - 1) corner_period/T, with R the elastic force
    over the yield one. coefficients multiplies by values, one row per period of periods, s, with
    one coefficient per ratio of strengths, the elastic force over the yield one: straight between
    them and constant beyond. The caller gives them."""
    corner_period: float
    periods: list[float]
    strengths: list[float]
    values: list[list[float]]

class InputBilinear_fitRequired(TypedDict):
    kind: Literal['plastic', 'hardening']

class InputBilinear_fit(InputBilinear_fitRequired, total=False):
    """Two lines with the energy of the curve. plastic is horizontal after yielding, at the greatest
    force. hardening ends on the curve, and its first line crosses the curve at secant, up to 1,
    times the yield force."""
    secant: float

class InputBuckling_optionsRequired(TypedDict):
    mode_count: int
    reference: InputTerm

class InputBuckling_options(InputBuckling_optionsRequired, total=False):
    """mode_count is the number of lowest finite factors of K + lambda Kg = 0. Zero returns an empty
    spectrum and does not require a compression metric. reference is an existing case and factor;
    its linear solution is the geometric reference and lambda multiplies that Kg. Axial force is
    positive in tension. The Timoshenko-Gere page and table are unknown; see provenance/ENG-
    ANL-006.md."""
    member_parts: InputMember_parts

class InputConcrete_block(TypedDict):
    """Constant stress over depth_ratio times the depth of the neutral axis. It gives strength only."""
    kind: Literal['block']
    stress: float  # Pa
    depth_ratio: float

class InputConcrete_parabola(TypedDict):
    """strength (1 - (1 - strain/peak_strain)^exponent) up to peak_strain, then constant."""
    kind: Literal['parabola']
    strength: float  # Pa
    peak_strain: float
    exponent: float

class InputCurve_points(TypedDict):
    """Straight lines through [strain, stress] from the origin, both positive, constant after the
    last one."""
    kind: Literal['points']
    points: list[list[float]]  # [1, Pa]

class InputDesign_concreteRequired(TypedDict):
    id: str

class InputDesign_concrete(InputDesign_concreteRequired, total=False):
    """curve gives the strength, with any reduction of the material already in it; service_modulus
    gives the cracked state."""
    curve: InputConcrete_block | InputConcrete_parabola | InputCurve_points | InputConcrete_mander
    hinge_curve: InputConcrete_block | InputConcrete_parabola | InputCurve_points | InputConcrete_mander
    service_modulus: float  # Pa

class InputSteel_elastic_plastic(TypedDict):
    kind: Literal['elastic_plastic']
    modulus: float  # Pa
    yield_stress: float  # Pa

class InputDesign_steelRequired(TypedDict):
    id: str

class InputDesign_steel(InputDesign_steelRequired, total=False):
    """Steel of the bars, SI. curve is for strength, and hinge_curve for hinges, which take curve
    without it. In service the stress is service_modulus by the strain, up to service_yield if it
    is given and constant past it, as in the deflections of a structure whose bars yield."""
    curve: InputSteel_elastic_plastic | InputCurve_points
    hinge_curve: InputSteel_elastic_plastic | InputCurve_points
    service_modulus: float  # Pa
    service_yield: float  # Pa

class InputOutline_rectangleRequired(TypedDict):
    kind: Literal['rectangle']
    width: float  # m
    height: float  # m

class InputOutline_rectangle(InputOutline_rectangleRequired, total=False):
    """Centered at the origin: width along z and height along y."""
    holes: list[list[list[float]]]  # m

class InputOutline_circleRequired(TypedDict):
    kind: Literal['circle']
    diameter: float  # m

class InputOutline_circle(InputOutline_circleRequired, total=False):
    holes: list[list[list[float]]]  # m

class InputOutline_polygonRequired(TypedDict):
    kind: Literal['polygon']
    points: list[list[float]]  # m

class InputOutline_polygon(InputOutline_polygonRequired, total=False):
    """Vertices [y, z] in either sense, without repeating the first one."""
    holes: list[list[list[float]]]  # m

class InputSection_region(TypedDict):
    """Another concrete inside the outline, such as a confined core. Regions cannot overlap."""
    concrete: str
    shape: InputSection_outline

class InputBars_points(TypedDict):
    kind: Literal['points']
    points: list[list[float]]  # m

class InputBars_rectangle(TypedDict):
    """Bars next to the four faces of a centered rectangle. cover goes to the center of the bar; the
    counts include the corners."""
    kind: Literal['rectangle']
    width: float  # m
    height: float  # m
    cover: float  # m
    along_width: int
    along_height: int

class InputBars_circle(TypedDict):
    kind: Literal['circle']
    radius: float  # m
    count: int

class InputSection_barsRequired(TypedDict):
    steel: str

class InputSection_bars(InputSection_barsRequired, total=False):
    """Equal bars of one steel; area is that of each one, m². With options instead of area and
    layout, the engine takes the one with least steel that resists. With stress they are tendons:
    it is their stress when the section has no strain or, with construction, when they are
    anchored, before their transfer if pretensioned. bonded false keeps that stress whatever the
    section strains, or strength_stress in strength. anchorage, for bars without stress that are
    not fully anchored in this section; with options, each one has its own."""
    id: str
    stress: float  # Pa
    bonded: bool
    pretensioned: bool
    strength_stress: float  # Pa
    area: float  # m²
    layout: InputBars_points | InputBars_rectangle | InputBars_circle
    anchorage: InputBar_anchorage
    options: list[InputBar_option]

class InputSection_demand(TypedDict):
    """[axial, My, Mz], N and N·m, tension positive, on the axes of concurrent in the results."""
    id: str
    force: list[float]  # [N, N·m, N·m]

class InputSection_diagram(TypedDict):
    """Interaction curve with the compressed face at angle, rad, from +y toward +z."""
    angle: float  # rad
    points: int

class InputSection_balancedRequired(TypedDict):
    angle: float  # rad

class InputSection_balanced(InputSection_balancedRequired, total=False):
    """State where the concrete reaches crushing and the farthest steel yields at once, with the
    compressed face at angle, rad, from +y toward +z. axial is the axial force to balance, tension
    positive, with the reductions of the strength; 0 without it. yield_strain is that of the
    farthest steel; without it, the strain where its curve leaves its first straight line."""
    axial: float  # N
    yield_strain: float

class InputStrength_optionsRequired(TypedDict):
    crushing: float

class InputStrength_options(InputStrength_optionsRequired, total=False):
    """Strain limits, positive. factors are [strain of the most tensioned bar, factor] for codes that
    reduce the section; compression_cap is the share of the reduced pure compression that can be
    used. Without them nothing is reduced. constant_axial also compares each demand with its axial
    force fixed, so that only the moment grows. balanced gives the balanced state of the section
    and its ratio of steel."""
    uniform: float
    steel_limit: float
    factors: list[list[float]]
    compression_cap: float
    constant_axial: bool
    demands: list[InputSection_demand]
    diagrams: list[InputSection_diagram]
    balanced: list[InputSection_balanced]

class InputSection_cracks(TypedDict):
    """Crack spacing, m, and mean strain that the concrete between cracks takes away."""
    spacing: float  # m
    stiffening: float

class InputService_options(TypedDict, total=False):
    """cracks gives the spacing, and bond calculates it. At most one of them. curvature gives the
    mean strains, for deflections. widest_crack, m, limits the options of the bars."""
    cracks: InputSection_cracks
    bond: InputBond_options
    widest_crack: float  # m
    curvature: InputCurvature_options
    demands: list[InputSection_demand]

class InputWeb_stirrups(TypedDict):
    """area is that of all the legs that cross a shear crack, m²; torsion loads only the outer ones,
    one per wall."""
    area: float  # m²
    legs: int
    spacing: float  # m
    strength: float  # Pa

class InputWeb_torsion_options(TypedDict):
    """Wall of the tube just inside the outline, m, and all the bars around it. Holes do not count."""
    thickness: float  # m
    longitudinal_area: float  # m²
    longitudinal_strength: float  # Pa

class InputWeb_demandRequired(TypedDict):
    id: str
    shear: float  # N

class InputWeb_demand(InputWeb_demandRequired, total=False):
    """Magnitudes, N and N·m."""
    torsion: float  # N·m

class InputDesign_webRequired(TypedDict):
    id: str
    width: float  # m
    lever_arm: float  # m
    concrete: float  # N
    strut_stress: float  # Pa

class InputDesign_web(InputDesign_webRequired, total=False):
    """Truss for one direction of shear. concrete is the shear that it takes without stirrups, N. It
    needs strut_cot, or strut_cot_range for the angle that resists most between two limits. It
    needs stirrups, or stirrup_options to take those with least steel that resist; all the webs
    with options take the same one, because they share their hoops."""
    strut_cot: float
    strut_cot_range: list[float]
    stirrups: InputWeb_stirrups
    stirrup_options: list[InputWeb_stirrups]
    torsion: InputWeb_torsion_options
    demands: list[InputWeb_demand]

class InputDesign_sectionRequired(TypedDict):
    id: str
    concrete: str
    shape: InputSection_outline

class InputDesign_section(InputDesign_sectionRequired, total=False):
    """centered moves the origin to the centroid of the outline, where the analysis puts the member
    axis. It needs strength, service, hinge, webs, or shear. construction follows the elastic
    stresses of its parts by stages, with the service_modulus of each material, and gives the
    strain that each one has of its own in the checks; their forces are then the total ones."""
    centered: bool
    regions: list[InputSection_region]
    bars: list[InputSection_bars]
    profiles: list[InputSection_profile]
    additions: list[InputSection_addition]
    construction: list[InputSection_stage]
    strength: InputStrength_options
    hinge: InputHinge_options
    service: InputService_options
    webs: list[InputDesign_web]
    shear: InputShear_options

class InputConcrete_sections_options(TypedDict, total=False):
    """Reinforced concrete sections, and trusses of struts and ties, with given forces. It needs one
    of either. The structural model, cases, and combinations must be empty. The input gives every
    curve, limit, and factor: the engine knows no code."""
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]
    trusses: list[InputTruss_design]

class InputBond_optionsRequired(TypedDict):
    depth: float  # m
    cover_factor: float
    bond_factor: float
    tensile_strength: float  # Pa
    modular_ratio: float
    mean_tension: float

class InputBond_options(InputBond_optionsRequired, total=False):
    """Crack spacing, cover_factor times the clear cover plus bond_factor times the bar diameter over
    the steel ratio of a strip of depth along the face with most tension, m. The concrete between
    cracks takes away mean_tension times the strain of a crack that has just opened, and leaves at
    least least_strain of that of the bar."""
    least_strain: float

class InputShear_demandRequired(TypedDict):
    id: str
    shear: list[float]  # N

class InputShear_demand(InputShear_demandRequired, total=False):
    """[Vy, Vz], N, and torsion, N·m, with any sign."""
    torsion: float  # N·m

class InputShear_options(TypedDict, total=False):
    """Webs that resist the shear along local y and z at once. exponent joins their shares a and b as
    (a^n + b^n)^(1/n): 1 adds them and 2 is an ellipse, exact for a round section. It is needed
    with two webs."""
    y: str
    z: str
    exponent: float
    plain: InputPlain_strength
    demands: list[InputShear_demand]

class InputMember_designRequired(TypedDict):
    section: str

class InputMember_design(InputMember_designRequired, total=False):
    """Members with one section in a part of their length, x/L from the first node. strength and
    service name the cases and combinations that load it. shear_tension adds the longitudinal
    tension of shear and torsion to the axial force. slenderness adds moments to those of
    strength. Members of one entry with options share the choice. strips lists strips of the
    model, compared in the same way. It needs members or strips. tendons are those of
    stagedConstruction that work as steel of the section, each one where it crosses it and with
    the stress of its stage: then strength and service name combinations of the stages with
    primary false, and the section has nothing with stress, initial, construction, or options of
    its own. bars says which groups of the section do not go along the whole member; the places
    where they change are compared too, on both sides. stations gives every place compared with
    strength, in stations of the results, and shear_resisted adds to stirrups, struts, and plain
    the shear that the section resists."""
    members: list[int]
    strips: list[str]
    range: list[float]
    strength: list[str]
    service: list[str]
    shear_tension: bool
    slenderness: InputSlenderness_options
    tendons: list[InputCounted_tendon]
    bars: list[InputCut_bars]
    stations: InputStation_options
    shear_resisted: bool

class InputCut_barsRequired(TypedDict):
    group: int

class InputCut_bars(InputCut_barsRequired, total=False):
    """range is the part of the length, x/L, where a group of bars of the section is, all of it
    without this. anchorage is the length, m, over which the force that the bar can take grows in
    a straight line from zero at each end: 0, as without it, where the bar is held by a hook or
    goes on beyond the member. group is its position in bars of the section. The same group can
    have several parts; where two overlap, the one that works most counts. In service the bars
    work with the same part of their area."""
    range: list[float]
    anchorage: list[float]

class InputStation_options(TypedDict, total=False):
    """count asks for as many even places from end to end of each member, both ends included, besides
    those of its results, where the analysis reads its forces and strength and service are
    compared too; it is not for strips. The rest is what each place has besides its forces and its
    strength: required_steel, the least area of each group of bars that resists; bar_stress, the
    stress and strain of the bars under the forces of strength, with the curves of strength, which
    cannot be a block."""
    count: int
    required_steel: bool
    bar_stress: bool

class InputInfill_push_frameRequired(TypedDict):
    members: list[InputId]

class InputInfill_push_frame(InputInfill_push_frameRequired, total=False):
    clear: list[float]  # m

class InputInfill_pushRequired(TypedDict):
    id: str
    infill: str
    members: list[InputId]
    frame: list[InputInfill_push_frame]

class InputInfill_push(InputInfill_pushRequired, total=False):
    """Shear and moment that the strut of an infill adds to the columns and beams of its bay, because
    it leans beside their nodes and not on them. infill is one of masonry_design. members has the
    diagonals of the model, from corner to corner: one that only pushes, or the two halves of a
    pair, whose strut has the difference between their axial forces. frame has the columns and
    beams that it pushes, each one with its members in a row from corner to corner; clear goes
    from one face to the other of what crosses them, m from its first node, and is all that bends
    without it. Each one works there with both ends held. The checks of members, for strength and
    for service, and capacity_shears add it to the forces of the analysis. With a spectrum, which
    has no sense, the strut can lean to either side with its largest force. With overstrength, in
    strength and in capacity_shears, it pushes to both sides with its strength without factors
    times this."""
    overstrength: float

class InputConcrete_design(TypedDict, total=False):
    """Experimental. Reinforced concrete sections compared with the forces of the analysis in the
    members and walls that have them; concrete_members, concrete_strips, and concrete_walls of the
    results have the worst place of each one. trusses compares struts and ties with the loads of
    strips and gives concrete_trusses. slabs gives the moments that the bars of shells need and
    compares them, in concrete_slabs. footings takes those of foundations and gives
    concrete_footings. infill_pushes adds to members and capacity_shears what the infills of
    masonry_design push. It needs members, walls, trusses, slabs, or footings; concretes and
    sections are optional without members and walls. The input gives every curve, limit, and
    factor: the engine knows no code."""
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]
    members: list[InputMember_design]
    walls: list[InputWall_design]
    trusses: list[InputTruss_design]
    slabs: list[InputSlab_design]
    footings: list[InputFooting_design]
    straps: list[InputStrap_design]
    deflections: list[InputBeam_deflection]
    capacity_shears: list[InputCapacity_shear]
    infill_pushes: list[InputInfill_push]
    joints: list[InputConcrete_joint]

class InputHoops_circle(TypedDict):
    """Round hoops: diameter between center lines, m, and area of the bar, m²."""
    kind: Literal['circle']
    diameter: float  # m
    area: float  # m²

class InputHoops_spiral(TypedDict):
    """Spiral, with the fields of round hoops."""
    kind: Literal['spiral']
    diameter: float  # m
    area: float  # m²

class InputHoops_rectangle(TypedDict):
    """Rectangular hoops and ties: width along z and height along y, between center lines, m; area of
    all the legs that run along each one, m²; and clear distances between neighboring longitudinal
    bars held by a corner or a tie, all around the core, m."""
    kind: Literal['rectangle']
    width: float  # m
    height: float  # m
    area_along_width: float  # m²
    area_along_height: float  # m²
    gaps: list[float]  # m

class InputConcrete_hoops(TypedDict):
    """Hoops around a core: spacing along the member between centers and clear, m, yield stress, Pa,
    and area of the longitudinal bars, m²."""
    core: InputHoops_circle | InputHoops_spiral | InputHoops_rectangle
    spacing: float  # m
    clear_spacing: float  # m
    strength: float  # Pa
    longitudinal_area: float  # m²

class InputConcrete_manderRequired(TypedDict):
    kind: Literal['mander']
    strength: float  # Pa
    peak_strain: float
    modulus: float  # Pa
    last_strain: float

class InputConcrete_mander(InputConcrete_manderRequired, total=False):
    """Curve of Mander, Priestley, and Park (1988). With hoops, a confined core up to last_strain.
    Without them, a cover that falls in a line from twice peak_strain to zero at last_strain."""
    hoops: InputConcrete_hoops

class InputBar_optionRequired(TypedDict):
    area: float  # m²
    layout: InputBars_points | InputBars_rectangle | InputBars_circle

class InputBar_option(InputBar_optionRequired, total=False):
    """Bars that a group can have; area is that of each one, m²."""
    anchorage: InputBar_anchorage

class InputBar_anchorage(TypedDict):
    """Bars that end near the section. available is the straight length that they have beyond it, on
    the side where they end, and needed the one that their whole force needs, m, which you
    calculate with your code. They work with available over needed of their area, up to all of it,
    as at the ends of bars in members. Without it, they work whole."""
    available: float  # m
    needed: float  # m

class InputCurvature_optionsRequired(TypedDict):
    tensile_strength: float  # Pa
    persistence: float

class InputCurvature_options(InputCurvature_optionsRequired, total=False):
    """Mean strains between those without cracks and those of a crack. The share of the crack is 1 -
    persistence (tensile_strength / tension)^2, with the largest tension of the concrete without
    cracks. shrinkage is the free strain of the concrete, positive."""
    shrinkage: float

class InputPlain_strength(TypedDict, total=False):
    """Shear along local y and z, N, and torsion, N·m, that the section resists without stirrups,
    where it has no web or tube. The shares of the three add up."""
    y: float  # N
    z: float  # N
    torsion: float  # N·m

class InputSlenderness_optionsRequired(TypedDict):
    stiffness: list[float]

class InputSlenderness_options(InputSlenderness_optionsRequired, total=False):
    """Moments that a compressed member adds when it bends between its ends, which do not move
    sideways. Values about local y and z: bending stiffness, N·m²; effective length over length, 1
    without it; and initial bow, m, that each bending finds, not both at once."""
    length_factors: list[float]
    bow: list[float]

class InputBeam_deflectionRequired(TypedDict):
    id: str
    members: list[int]
    service: list[str]

class InputBeam_deflection(InputBeam_deflectionRequired, total=False):
    """Members in a row that deflect as one beam, from its start to its end, in the cases and
    combinations of service. reference is the line between both ends, or the tangent at the start
    or at the end for a cantilever. Their sections in members need service.curvature."""
    reference: Literal['chord', 'start', 'end']
    # G·As along local y and z, N, of its cracked or gross sections. With it, the deflection
    # includes that of the shear.
    shear_stiffness: list[float]

class InputHinge_optionsRequired(TypedDict):
    crushing: float

class InputHinge_options(InputHinge_optionsRequired, total=False):
    """Section that has yielded: strain limits as in strength, without reduction, and hinge_curve of
    each material or its curve without it. factor multiplies the moment and the chords, 1 without
    it."""
    uniform: float
    steel_limit: float
    factor: float

class InputCapacity_shearRequired(TypedDict):
    id: str
    members: list[int]
    axis: Literal['y', 'z']
    strength: list[str]

class InputCapacity_shear(InputCapacity_shearRequired, total=False):
    """Shear of members in a row with a hinge at each end, in both senses of sway. axis is the local
    axis about which they bend: y goes with the shear along z. strength names the cases and
    combinations that give the axial force and the loads along the row; their moments at the ends
    do not count. An end that turns freely has no hinge. torsion adds that of the analysis at each
    place, and needs sections that resist it; without it, torsion is not compared. hinge_moments
    gives the moment of every hinge in both senses and in every case."""
    torsion: bool
    hinge_moments: bool

class InputJoint_directionRequired(TypedDict):
    toward: list[float]

class InputJoint_direction(InputJoint_directionRequired, total=False):
    """Horizontal direction toward which the structure sways, and back. shear_strength is what the
    joint resists that way, N; without it, the shear of the joint is not calculated."""
    shear_strength: float

class InputConcrete_joint(TypedDict):
    """Joint of columns and beams. strength names the cases and combinations that give the axial
    forces. Members that turn freely in the node do not count. A member nearer to the vertical
    than to the horizontal is a column."""
    node: int
    strength: list[str]
    directions: list[InputJoint_direction]

class InputWall_designRequired(TypedDict):
    group: str
    section: str
    along: list[float]

class InputWall_design(InputWall_designRequired, total=False):
    """Wall in space: a group of model.groups with one section in some stories, all those that it
    crosses without stories. Its forces are those of the group at both levels of each story. along
    is the horizontal direction of local y of the section, and local x points up. origin is the
    global [x, y] of the origin of the section, m; without it, a centered section has its centroid
    where the group has it at each level. shear_factor multiplies the shear of strength.
    slenderness bends the wall between floors that hold it. sway lists horizontal directions in
    which the wall bends, both ways, to give its compressed zone. The rest is as in members. Its
    stories share the options of the section."""
    stories: list[str]
    origin: list[float]
    strength: list[str]
    service: list[str]
    shear_tension: bool
    shear_factor: float
    slenderness: InputSlenderness_options
    sway: list[list[float]]

class InputBay_strut(TypedDict):
    """Experimental, only with linearStatic. Two truss members that cross a rectangular bay, each one
    with half of the area of an infill or a brace that only pushes, and that work as one: in each
    case and combination the diagonal that the sway compresses takes the difference between both
    axial forces, and the other one has none. The displacements, the forces, and the reactions are
    those of the structure with that strut."""
    id: str
    members: list[InputId]

InputStripRequired = TypedDict("InputStripRequired", {
    "id": "str",
    "from": "list[float]",
    "to": "list[float]",
})

class InputStrip(InputStripRequired, total=False):
    """Members, springs, and shells read as one bar in space, such as a coupling beam, a wall in any
    direction, or a band of a slab. Its axis goes from a point to another, m, and the results have
    its forces [N, Vy, Vz, T, My, Mz] about the axis, on planes normal to it, in local axes like
    those of a member. orientation is the reference for local z: by default Z, or X for a vertical
    strip. positions, x/L in increasing order, are where to cut; without them, at both ends and at
    every line of nodes. A plane between nodes also counts the loads along members and over shells
    beyond it."""
    members: list[InputId]
    shells: list[InputId]
    orientation: list[float]
    positions: list[float]

class InputTruss_nodeRequired(TypedDict):
    id: str
    at: list[float]  # m

class InputTruss_node(InputTruss_nodeRequired, total=False):
    """Node of a truss: distance from the start of the strip along its axis, and from the axis along
    the local axis `across`, m. With concrete, size gives its sides along and across the strip, m,
    and stress what its faces resist, Pa, when it is not node_stress."""
    size: list[float]  # m
    stress: float  # Pa

class InputTruss_barRequired(TypedDict):
    id: str
    nodes: list[str]

class InputTruss_bar(InputTruss_barRequired, total=False):
    """Strut, tie, or both: strength in compression and in tension, N, with the reductions of the
    code. Without one of them, 0. strut takes the compression from concrete, and tie the tension
    from the entry of ties with that id."""
    compression: float  # N
    tension: float  # N
    strut: bool
    tie: str

class InputTruss_loadRequired(TypedDict):
    nodes: list[str]

class InputTruss_load(InputTruss_loadRequired, total=False):
    """Nodes at the same distance along the strip, where the loads of the strip near them enter.
    nodes share the axial force and the moment, as under a rigid plate: a moment needs two of them
    apart. shear lists those that take the shear in equal parts, and it is nodes without it."""
    shear: list[str]

class InputSlab_reinforcement(TypedDict):
    area: float  # m²
    spacing: float  # m
    strength: float  # Pa
    strut_cot: float

class InputSlab_perimeterRequired(TypedDict):
    distance: float  # m
    depth: float  # m
    strength: float  # Pa

class InputSlab_perimeter(InputSlab_perimeterRequired, total=False):
    reinforcement: InputSlab_reinforcement

class InputSlab_punchingRequired(TypedDict):
    corners: Literal['rounded', 'square']
    moment_shares: list[float]
    perimeters: list[InputSlab_perimeter]

class InputSlab_punching(InputSlab_punchingRequired, total=False):
    """Shear of a slab around a column, SI, with the force and the moments that its node gives to the
    shells of the slab in the cases of strength. Every perimeter goes at distance from the faces,
    with rounded or square corners, and takes the shortest way near the free edges. depth is the
    effective one, and strength the stress that the concrete resists; reinforcement adds that of
    the rows of area at spacing from the column, with struts of cotangent strut_cot. moment_shares
    is the part of the moments about along and about its normal that this shear carries. The
    outline and the openings come from the shells: overhang is what the slab goes beyond them at
    its free edges, and opening_distance leaves out the openings farther from the faces. The load
    inside a perimeter is not taken off, which is on the safe side."""
    overhang: float  # m
    opening_distance: float  # m

class InputSlab_columnRequired(TypedDict):
    id: str
    node: InputId

class InputSlab_column(InputSlab_columnRequired, total=False):
    """Column of a slab, m, with size or diameter, and bands, punching, or both. size has its sides
    along the bars of along and normal to them. bands has the width that shares the moment of the
    bars of each direction, across them and centered on the column: the slab is compared there
    with the mean over that width, from the faces of the column outward, and not with the peak of
    the mesh."""
    size: list[float]
    diameter: float
    bands: list[float]
    punching: InputSlab_punching

class InputFoundation_footingRequired(TypedDict):
    id: str
    node: InputId
    size: list[float]  # m
    thickness: float  # m

class InputFoundation_footing(InputFoundation_footingRequired, total=False):
    """Rigid rectangular footing under a node with a support in Uz, which is at its top face; SI.
    size has the sides along along, global X without it, and normal to it, and offset its center
    from the node in those directions. The base takes the reactions, with the moment of the
    horizontal ones over thickness. weight, N, is that of the footing and of what lies on it,
    water_pressure, Pa, acts up under the base, and passive, N, is the horizontal force of the
    ground in front. depth is that of the base below the ground surface, and overburden, Pa, the
    effective stress of the ground there before building. more_nodes has the other supports of a
    combined footing, at the level of node, which stays rigid. strength names the cases and
    combinations compared with the ground, and soil what it resists. results_by_case adds cases to
    its result, one for each case of strength and of settlement.service: what it adds up to there,
    the contact with the ground, and what tips the footing about each edge. strip says that it is
    a slice, across, of the long footing of a wall: size has the width along along and the length
    of the slice, and the node gives the forces of the wall on it. Its ends are no edges, and the
    ground works as under an endless footing. strip_length is that of the whole footing, with the
    slice at its middle, and only its settlement takes it."""
    more_nodes: list[InputId]
    along: list[float]
    offset: list[float]  # m
    weight: float  # N
    water_pressure: float  # Pa
    passive: float  # N
    depth: float  # m
    overburden: float  # Pa
    soil: str
    strength: list[str]
    strip: bool
    strip_length: float  # m
    results_by_case: bool

class InputFoundation_slidingRequired(TypedDict):
    friction: float

class InputFoundation_sliding(InputFoundation_slidingRequired, total=False):
    adhesion: float  # Pa

class InputFoundation_rigidityRequired(TypedDict):
    shear_modulus: float  # Pa

class InputFoundation_rigidity(InputFoundation_rigidityRequired, total=False):
    """The same effect by the rigidity index of Vesic. shear_modulus, Pa, is that of the ground at
    half the width below the base; volumetric_strain is that of the plastic zone, 0 unless given."""
    volumetric_strain: float

InputFoundation_seismicRequired = TypedDict("InputFoundation_seismicRequired", {
    "from": "list[str]",
    "horizontal": "float",
})

class InputFoundation_seismic(InputFoundation_seismicRequired, total=False):
    """Inertia of the ground in the cases and combinations of from, by Paolucci and Pecker, for
    ground without cohesion. horizontal and vertical are coefficients of its weight; vertical is
    positive when it lightens the ground. The inertia of the structure comes with the forces of
    each case."""
    vertical: float

class InputFoundation_soil_bearing_lower_punching(TypedDict):
    coefficient: float
    adhesion: float  # Pa

class InputFoundation_soil_bearing_lowerRequired(TypedDict):
    thickness: float  # m
    cohesion: float  # Pa
    friction_angle: float  # rad
    unit_weight: float  # N/m³

class InputFoundation_soil_bearing_lower(InputFoundation_soil_bearing_lowerRequired, total=False):
    """Ground under that of bearing, which has this thickness below the base, m. It needs one of
    three: for a weaker one, punching, by Meyerhof and Hanna, with the coefficient and the
    adhesion, Pa, of the sides of the block, or projected_area, which spreads the load 2 to 1; for
    a stronger one, failure_depth, m, which the failure would reach in the upper ground alone.
    Loads must be vertical: a horizontal force in a case of strength is an error. It does not go
    with local_shear, rigidity, or seismic."""
    punching: InputFoundation_soil_bearing_lower_punching
    projected_area: bool
    failure_depth: float  # m

class InputFoundation_bearingRequired(TypedDict):
    methods: list[Literal['terzaghi', 'meyerhof', 'hansen', 'vesic']]
    cohesion: float  # Pa
    friction_angle: float  # rad
    unit_weight: float  # N/m³

class InputFoundation_bearing(InputFoundation_bearingRequired, total=False):
    base_adhesion: float  # Pa
    # Two thirds of the cohesion, the adhesion, and the tangent of friction_angle, by Terzaghi, for
    # loose or soft ground.
    local_shear: bool
    # The same effect by the rigidity index of Vesic. shear_modulus, Pa, is that of the ground at
    # half the width below the base; volumetric_strain is that of the plastic zone, 0 unless given.
    rigidity: InputFoundation_rigidity
    # Inertia of the ground in the cases and combinations of from, by Paolucci and Pecker, for
    # ground without cohesion. horizontal and vertical are coefficients of its weight; vertical is
    # positive when it lightens the ground. The inertia of the structure comes with the forces of
    # each case.
    seismic: InputFoundation_seismic
    # Ground under that of bearing, which has this thickness below the base, m. It needs one of
    # three: for a weaker one, punching, by Meyerhof and Hanna, with the coefficient and the
    # adhesion, Pa, of the sides of the block, or projected_area, which spreads the load 2 to 1; for
    # a stronger one, failure_depth, m, which the failure would reach in the upper ground alone.
    # Loads must be vertical: a horizontal force in a case of strength is an error. It does not go
    # with local_shear, rigidity, or seismic.
    lower: InputFoundation_soil_bearing_lower

class InputFoundation_soilRequired(TypedDict):
    id: str

class InputFoundation_soil(InputFoundation_soilRequired, total=False):
    """What the ground resists, SI. pressure is the largest contact pressure. sliding has the
    coefficient of friction and the adhesion of the area in contact, Pa. bearing gives the bearing
    capacity by each of its methods, with friction_angle in rad and the effective unit_weight in
    N/m³."""
    pressure: float  # Pa
    sliding: InputFoundation_sliding
    bearing: InputFoundation_bearing

class InputFoundation_indicesRequired(TypedDict):
    compression: float
    recompression: float
    void_ratio: float

class InputFoundation_indices(InputFoundation_indicesRequired, total=False):
    preconsolidation: float  # Pa
    overconsolidation_ratio: float

class InputFoundation_consolidation(TypedDict, total=False):
    volume_compressibility: float  # m²/N
    indices: InputFoundation_indices

class InputFoundation_layerRequired(TypedDict):
    thickness: float  # m
    modulus: float  # Pa
    poisson: float
    unit_weight: float  # N/m³

class InputFoundation_layer(InputFoundation_layerRequired, total=False):
    """Layer under the bases, SI, with the effective unit_weight, N/m³. consolidation has
    volume_compressibility, 1/Pa, or indices: those of compression and recompression per decade,
    with preconsolidation, Pa, or overconsolidation_ratio."""
    consolidation: InputFoundation_consolidation

class InputFoundation_base_springsRequired(TypedDict):
    footing: str
    shear_modulus: float  # Pa
    poisson: float

class InputFoundation_base_springs(InputFoundation_base_springsRequired, total=False):
    """Asks for the six static springs of a footing on an elastic half space, by Pais and Kausel.
    shear_modulus, Pa, is that of the ground at the strain that it will have, and depth, m, that
    of the base with firm ground against its sides, 0 unless given. The engine does not put them
    in the model."""
    depth: float  # m

class InputFoundation_pullout_coverRequired(TypedDict):
    thickness: float  # m
    unit_weight: float  # N/m³

class InputFoundation_pullout_cover(InputFoundation_pullout_coverRequired, total=False):
    friction: list[float]  # Pa

class InputFoundation_pullout_bearing_aboveRequired(TypedDict):
    resistance: float  # Pa

class InputFoundation_pullout_bearing_above(InputFoundation_pullout_bearing_aboveRequired, total=False):
    shaft_area: float  # m²

class InputFoundation_pulloutRequired(TypedDict):
    footing: str
    strength: list[str]
    cover: list[InputFoundation_pullout_cover]

class InputFoundation_pullout(InputFoundation_pulloutRequired, total=False):
    """Pull of the column of a footing, as that of a tower, against each method asked for, SI. cover
    goes from the surface down to the base, with its unit_weight, N/m³, submerged under water, and
    its friction at the top and at the bottom of the layer, Pa. foundation is the weight of the
    foundation less that of the ground in its place, N, 0 unless given. cone_angle, rad with the
    vertical, takes the weight of the ground in a cone that opens from the base; vertical_shear,
    that of the prism over the base and the friction on its sides; and bearing_above, the
    resistance, Pa, of the ground on the base around the shaft_area, m². The least one governs.
    resistance_factor multiplies all of it, 1 unless given, and weight_factors do not count. The
    neighbours of the footing do not count: where two cones meet, lower the angle."""
    foundation: float  # N
    cone_angle: float  # rad
    vertical_shear: bool
    bearing_above: InputFoundation_pullout_bearing_above
    resistance_factor: float

class InputFoundation_strapRequired(TypedDict):
    id: str
    footings: list[str]

class InputFoundation_strap(InputFoundation_strapRequired, total=False):
    weight: float  # N/m

InputFoundation_weight_factor = TypedDict("InputFoundation_weight_factor", {
    "from": "str",
    "factor": "float",
})

class InputFoundation_resistance_factors(TypedDict, total=False):
    overturning: float
    sliding: float
    uplift: float
    bearing: float

class InputFoundation_settlementRequired(TypedDict):
    service: list[str]
    layers: list[InputFoundation_layer]

class InputFoundation_settlement(InputFoundation_settlementRequired, total=False):
    flexibility: bool

class InputFoundations(TypedDict, total=False):
    """Experimental. Rigid footings compared with their ground, with the reactions of the analysis;
    footings of the results have the worst case of each check. weight_factors multiplies the
    weight of the footings in a case or combination, and resistance_factors what the ground
    resists; each is 1 unless given. straps joins two footings of one column each, from center to
    center, with a rigid beam without ground under it: it takes the moments along it, and leaves
    each footing with a centered resultant in that direction. weight is that of the beam, N/m, on
    its stretch between the footings, with the same weight_factors. A footing, as that at the
    corner of a site, can have two straps, at 30° or more from the same line, and then its
    pressure is even; with more, or in a row, how they share the load depends on stiffnesses that
    are not here, and it is an error. With several columns, or a strap, each extreme force of a
    spectrum can come with any other of the same or another column, which is on the safe side.
    settlement takes the mean pressure of every footing above its overburden, in cases whose
    forces act together, to the layers from the base down: the bases are at the same level, and
    their sides parallel to X and Y. flexibility asks for how much each footing settles per newton
    on each one. Footings do not change the stiffness of the supports. base_springs gives springs
    to put in the model, and pullouts compares a column that pulls with the ground over its
    footing. piles has groups of piles under supports; it needs footings, piles, or both. The
    engine knows no code."""
    footings: list[InputFoundation_footing]
    straps: list[InputFoundation_strap]
    soils: list[InputFoundation_soil]
    weight_factors: list[InputFoundation_weight_factor]
    resistance_factors: InputFoundation_resistance_factors
    settlement: InputFoundation_settlement
    piles: InputFoundation_piles
    base_springs: list[InputFoundation_base_springs]
    pullouts: list[InputFoundation_pullout]

class InputLoaded_column(TypedDict):
    """Column over a footing: its node, and its place in global X and Y, m."""
    node: InputId
    at: list[float]  # m

class InputFooting_forcesRequired(TypedDict):
    node: InputId
    force: list[float]  # N

class InputFooting_forces(InputFooting_forcesRequired, total=False):
    """What a column gives to the top of its footing, in global axes with Z up: force is [Fx, Fy,
    Fz], N, with a negative Fz when it presses, and moment [Mx, My], N·m. force_swing and
    moment_swing are how far each component goes to both sides of its value, as with the extremes
    of a spectrum, which do not happen at once: the checks look for the worst combination. Without
    them the components act together."""
    moment: list[float]  # N·m
    force_swing: list[float]  # N
    moment_swing: list[float]  # N·m

class InputFooting_load_case(TypedDict):
    """Case with the forces of every column."""
    id: str
    forces: list[InputFooting_forces]

class InputFootings_design(TypedDict, total=False):
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]
    footings: list[InputFooting_design]
    straps: list[InputStrap_design]

class InputFootings_optionsRequired(TypedDict):
    columns: list[InputLoaded_column]
    cases: list[InputFooting_load_case]

class InputFootings_options(InputFootings_optionsRequired, total=False):
    """Experimental. Footings with the forces of their columns given, compared with their ground and
    their concrete as foundations and concrete_design do beside an analysis: the fields are the
    same, and so are footings, concrete_footings, and concrete_straps of the results. columns
    places the nodes that the footings name, and strength, service, weight_factors, and the rest
    name cases. The structural model, cases, and combinations must be empty. It needs footings or
    piles, whose group_supports name the nodes of the columns."""
    footings: list[InputFoundation_footing]
    straps: list[InputFoundation_strap]
    soils: list[InputFoundation_soil]
    weight_factors: list[InputFoundation_weight_factor]
    resistance_factors: InputFoundation_resistance_factors
    settlement: InputFoundation_settlement
    base_springs: list[InputFoundation_base_springs]
    pullouts: list[InputFoundation_pullout]
    piles: InputFoundation_piles
    concrete_design: InputFootings_design

class InputStrap_column(TypedDict, total=False):
    size: list[float]  # m
    diameter: float  # m

class InputStrap_designRequired(TypedDict):
    strap: str
    columns: list[InputStrap_column]

class InputStrap_design(InputStrap_designRequired, total=False):
    """Concrete of a strap of foundations, SI. columns has those of its two footings, in their order:
    size, with the sides along those of the footing, or diameter. section has the bars, with z up;
    its moment about y stretches the top when it is positive. The moment is compared outside the
    columns, their faces included, and the shear at shear_distance or more from them; over a
    footing they are those of strap and footing together. shear_tension adds to the bars, where
    the shear is compared, the tension of its struts. stations asks for the moment and the shear
    in as many even sections from end to end, and in those that can govern, in every case of
    strength and service; with it, section can be left out. results_by_case adds cases to the
    result, with each case of strength and service apart and the bars that all of them take."""
    section: str
    strength: list[str]
    service: list[str]
    shear_distance: float  # m
    shear_tension: bool
    results_by_case: bool
    stations: int

class InputFooting_columnRequired(TypedDict):
    node: InputId

class InputFooting_column(InputFooting_columnRequired, total=False):
    size: list[float]  # m
    diameter: float  # m
    punching: InputSlab_punching

class InputFooting_design_cuts(TypedDict):
    direction: Literal['along', 'across']
    at: float  # m

class InputFooting_designRequired(TypedDict):
    footing: str
    strength: list[str]

class InputFooting_design(InputFooting_designRequired, total=False):
    """Concrete of a footing of foundations, SI. size has the sides of the column along those of the
    footing, or diameter. The moment of each direction is taken at the faces of the column, or of
    the square inside a round one, and the shear at shear_distances from them; both are the mean
    over the width of the footing. bands has the width, across the bars of each direction and
    centered on the column, whose bars take the whole moment. shear_tension adds to the bars the
    tension that the struts of shear give them at shear_distances. sections names the section with
    the bars along each side, with the thickness along z and the top face on the +z side; with
    options, it takes the least bars that resist. service names the cases for stresses and cracks.
    The perimeters of punching close around the column and the edges only cut them; the pressure
    inside is taken off, and one that goes beyond every side does not punch. more_columns has the
    columns over the more_nodes of a combined footing, which are in a row along one side: along
    the row it is a beam with all of them, and across it each column takes its load to the ground
    in its own width of bands, which it needs. overhang and opening_distance are only for slabs.
    cuts asks for the moment and the shear in any section across the bars of a direction, at m
    from the node of the footing along that side, and stations, for as many even sections along
    both sides, with their ends, in every case of strength and service. results_by_case adds cases
    to the result, with each case of strength and of service apart and the bars that all of them
    take."""
    size: list[float]  # m
    diameter: float  # m
    service: list[str]
    sections: list[str]
    shear_distances: list[float]  # m
    shear_tension: bool
    bands: list[float]  # m
    punching: InputSlab_punching
    more_columns: list[InputFooting_column]
    results_by_case: bool
    cuts: list[InputFooting_design_cuts]
    stations: int

class InputSlab_deflections_sums_terms(TypedDict):
    state: str
    factor: float

class InputSlab_deflections_sums(TypedDict):
    id: str
    terms: list[InputSlab_deflections_sums_terms]

class InputSlab_deflections_chords(TypedDict):
    id: str
    nodes: list[InputId]

class InputSlab_deflectionsRequired(TypedDict):
    states: list[InputSlab_state]

class InputSlab_deflections(InputSlab_deflectionsRequired, total=False):
    """Deflections of a slab that cracks, only with linearStatic. Each state solves the structure
    again until the moments and the cracks agree; the rest of the structure stays linear.
    with_slabs names other slabs that crack with this one, as the solid zones of one with ribs:
    the results are then those of all of them. with_members names frame3d.euler_elastic members
    that crack too, with their sections of members of concrete_design, which need
    service.curvature and give their bending stiffness; their torsion and axial stiffness stay
    those of the model. sums adds the deflections of some states with a factor, as those after the
    partitions are built. chords measures them also from the straight line between two nodes, as
    two columns, at the nodes of the slab on it. The sections need service.curvature and
    service_modulus, and the bars of both directions are normal to each other."""
    with_slabs: list[str]
    with_members: list[InputId]
    sums: list[InputSlab_deflections_sums]
    chords: list[InputSlab_deflections_chords]

class InputSlab_state_member_stiffness(TypedDict):
    members: list[InputId]
    factor: float

class InputSlab_stateRequired(TypedDict):
    id: str
    load: str

class InputSlab_state(InputSlab_stateRequired, total=False):
    """Slab under a case or a combination, load. creep is the strain of creep of the concrete over
    the elastic one, and divides its service_modulus by 1 + creep. shrinkage and persistence take
    the place of those of service.curvature of the sections. cracked_by names states before this
    one, whose cracks stay open. member_stiffness gives the part of their stiffness that other
    members keep, for their own cracks and creep."""
    creep: float
    shrinkage: float
    persistence: float
    cracked_by: list[str]
    member_stiffness: list[InputSlab_state_member_stiffness]

class InputSlab_designRequired(TypedDict):
    id: str
    shells: list[InputId]
    along: list[float]
    strength: list[str]

class InputSlab_design(InputSlab_designRequired, total=False):
    """Shells with bars in two directions, compared at the center and corners of each one, or only at
    the center with centers. along is the global direction of the first bars, projected on each
    shell, and across that of the others, normal to the first ones without it. up is the global
    direction that the top face looks at, Z without it. strength names the cases and combinations.
    The engine gives the moments that the bars of each face need with torsion, with the least
    steel. sections names the section with the bars along each direction: any width along its
    local y, the thickness along z, and the top face on the +z side. With options, it takes the
    least bars that resist the moment and the tension of each face. Shells with a ribbed section
    need along to follow the ribs, no across, and the section of one rib with its slab, as wide as
    their spacing, or a strip of the solid slab in a direction without ribs; solid shells go in
    another slab. The forces in the plane count when they stretch the bars. The shear strength of
    each section comes from its shear along z, a web or plain. shear_tension adds to the bars the
    tension that the struts of shear give them. service names the cases for stresses and cracks,
    which take the service of the sections. columns shares the moments over each column, and
    compares its punching. deflections has those of the slab with its cracks, creep, and
    shrinkage."""
    across: list[float]
    up: list[float]
    sections: list[str]
    shear_tension: bool
    centers: bool
    service: list[str]
    columns: list[InputSlab_column]
    deflections: InputSlab_deflections

class InputTruss_designRequired(TypedDict):
    id: str

class InputTruss_design(InputTruss_designRequired, total=False):
    """Struts and ties: low walls, short coupling beams, or deep beams. It takes nodes, bars, and
    supports, or grid with concrete. In concrete_design it carries the forces of strips of
    model.strips, in the plane of the strip axis and of the local axis across, and needs strips,
    across, and strength, which names the cases and combinations. supports are pinned nodes at the
    start of the strip; the forces at its other end count as loads, also when they come from a
    support. Every load of the strip goes to the nearest entry of loads, or plane of grid, with
    its moment. In a combination with a spectrum there can be one, and every combination of the
    extremes of its axial force, shear, and moment counts, which is on the safe side. section is
    the whole section of the part, with all its bars: it resists the torsion and the forces out of
    the plane, gives a record in concrete_strips, and its utilization adds to that of the truss,
    so both can count on the same bars. With options, the engine takes the stirrups with least
    steel that some bars and ties can go with, and then the bars and ties with least steel
    together, adding the bars of section over the length of the strip. slenderness adds to the
    moment out of the plane what the compression of the strip causes. The part needs the bars of
    section and the areas of ties; bars that are in both are placed once. In concreteSections it
    has demands instead of strips."""
    strips: list[str]
    across: Literal['y', 'z']
    supports: list[str]
    section: str
    slenderness: InputTruss_slenderness
    strength: list[str]
    grid: InputTruss_grid
    concrete: InputTruss_concrete
    ties: list[InputTruss_tie]
    nodes: list[InputTruss_node]
    bars: list[InputTruss_bar]
    loads: list[InputTruss_load]
    demands: list[InputTruss_demand]

class InputTruss_slendernessRequired(TypedDict):
    stiffness: float  # N·m²

class InputTruss_slenderness(InputTruss_slendernessRequired, total=False):
    """Moments out of the plane of a truss that the axial force of its strip adds when it bends
    between its ends, which do not move sideways: bending stiffness out of the plane, N·m²;
    effective length over that of the strip, 1 without it; and initial bow, m. It needs a strip
    with positions 0 and 1, a place near the middle, and section with strength."""
    length_factor: float
    bow: float  # m

class InputTruss_gridRequired(TypedDict):
    edge: str
    floor: str

class InputTruss_grid(InputTruss_gridRequired, total=False):
    """Draws the truss of a rectangular part: columns of nodes from face to face at the start and at
    every plane, with struts both ways in each panel. planes are the distances of the loaded
    planes from the start, m; without them, the end of the strips. Without columns, those that
    make the struts of the first panel closest to 45°. It needs size or steel_ratio. size gives
    the sides of every node along and across the strip, m. With steel_ratio the engine takes the
    sides, every 0.05 m, that resist with the least steel: one across the strip for the columns at
    the faces, one for those between them, and one along it for the start and for each plane.
    steel_ratio is the largest area of a tie over that of the concrete around it, the side of the
    node that it crosses by the thickness. edge, floor, and web name the entries of ties of the
    bars at the faces, at each plane, and between the faces."""
    planes: list[float]  # m
    columns: int
    size: list[float]  # m
    steel_ratio: float
    web: str

class InputTruss_concrete(TypedDict):
    """Concrete that contains a truss: thickness, m, lower and upper coordinate of the part across
    the strip, m, and stresses that struts and faces of nodes resist, Pa, with the reductions of
    the code. Nodes cannot overlap or leave the part, the push on each face of a node is limited,
    and struts that cross share their concrete."""
    thickness: float  # m
    faces: list[float]  # m
    strut_stress: float  # Pa
    node_stress: float  # Pa

class InputTruss_tie(TypedDict):
    """Steel of one or several bars: stress, Pa, with the reduction of the code, and area, m². With
    several areas, the engine takes those with least steel that resist."""
    id: str
    stress: float  # Pa
    areas: list[float]  # m²

class InputTruss_force(TypedDict):
    """Force on a node along and across the truss, N."""
    node: str
    force: list[float]  # N

class InputTruss_demand(TypedDict):
    """Forces that act together on a truss without a structure."""
    id: str
    forces: list[InputTruss_force]

class InputRetaining_layerRequired(TypedDict):
    thickness: float  # m
    unit_weight: float  # N/m³

class InputRetaining_layer(InputRetaining_layerRequired, total=False):
    """Layer of soil from the surface down, SI and rad. saturated_unit_weight, with the water, is
    needed under the water table, and friction_angle by every method except coefficients.
    overconsolidation_ratio is for at_rest, 1 unless given."""
    saturated_unit_weight: float  # N/m³
    friction_angle: float  # rad
    cohesion: float  # Pa
    overconsolidation_ratio: float

class InputRetaining_pressureRequired(TypedDict):
    method: Literal['at_rest', 'intermediate', 'rankine', 'coulomb', 'coefficients']

class InputRetaining_pressure(InputRetaining_pressureRequired, total=False):
    """Pressure of the soil on a face from its vertical stress. wall_friction, rad, is for coulomb.
    coefficients has one value per layer, and inclination is the angle of their force from the
    horizontal, rad, positive when it pushes the wall down. seismic_increments is what the
    earthquake adds to the coefficient of each layer; without it, Mononobe-Okabe gives it to
    rankine and coulomb. Only rankine on level ground takes cohesion. intermediate is between
    rankine and at_rest on level ground: rest_share, from 0, rankine, to 1, at_rest, says where."""
    wall_friction: float  # rad
    coefficients: list[float]
    inclination: float  # rad
    seismic_increments: list[float]
    rest_share: float

class InputRetaining_backfillRequired(TypedDict):
    height: float  # m
    layers: list[InputRetaining_layer]

class InputRetaining_backfill(InputRetaining_backfillRequired, total=False):
    """Soil behind the wall. height is that of its surface at the back of the stem above the base,
    slope, rad, its rise away from the wall, and water_depth the depth of the level water table
    there. The layers are parallel to the surface. surcharge is a uniform load on it, Pa.
    crack_water fills with water the crack that cohesion opens."""
    slope: float  # rad
    water_depth: float  # m
    surcharge: float  # Pa
    crack_water: bool

class InputRetaining_front_passive_pressures(TypedDict):
    top: float  # m
    bottom: float  # m
    at_top: float  # Pa
    at_bottom: float  # Pa

class InputRetaining_passive(TypedDict, total=False):
    """Resistance of this soil in front of the base and of the key, for the sliding. pressure gives a
    method, or coefficients, one per layer; pressures, instead, the pressures themselves, Pa,
    linear between two depths from its surface, the same during an earthquake. ignored_depth, from
    its surface, does not count. factor is the part that counts, 1 unless given: full passive
    pressure needs a large movement."""
    pressure: InputRetaining_pressure
    pressures: list[InputRetaining_front_passive_pressures]
    ignored_depth: float  # m
    factor: float

class InputRetaining_frontRequired(TypedDict):
    height: float  # m
    layers: list[InputRetaining_layer]

class InputRetaining_front(InputRetaining_frontRequired, total=False):
    """Level soil in front of the wall. height is that of its surface above the base. The layers go
    down to the underside of the base, or of the key, if passive is given."""
    water_depth: float  # m
    # Resistance of this soil in front of the base and of the key, for the sliding. pressure gives a
    # method, or coefficients, one per layer; pressures, instead, the pressures themselves, Pa,
    # linear between two depths from its surface, the same during an earthquake. ignored_depth, from
    # its surface, does not count. factor is the part that counts, 1 unless given: full passive
    # pressure needs a large movement.
    passive: InputRetaining_passive

class InputRetaining_seismicRequired(TypedDict):
    horizontal: float
    height_ratio: float

class InputRetaining_seismic(InputRetaining_seismicRequired, total=False):
    """Coefficients of the weight of the soil; vertical is positive when it lightens the soil, and
    changes its push only: the factors of a case change the weights. The push that the earthquake
    adds acts at height_ratio of the height of each face, from one to two thirds. inertia is the
    horizontal coefficient of the wall and of the soil above its heel, horizontal unless given.
    surcharge is the one that acts with the earthquake, Pa, that of the backfill unless given."""
    vertical: float
    inertia: float
    surcharge: float  # Pa

class InputRetaining_cut(TypedDict, total=False):
    """Section of the toe or the heel at the face of the stem, or of the key at the base. section is
    one of concrete_design, 1 m wide or any other width along its y, with the thickness of the
    wall along z. shear_distance is from there to where the shear is compared, m."""
    section: str
    shear_distance: float  # m

class InputRetaining_stem_cut(TypedDict, total=False):
    """Section of the stem at a height above the base, 0 unless given. shear_distance is only for the
    foot."""
    height: float  # m
    section: str
    shear_distance: float  # m

class InputRetaining_stemRequired(TypedDict):
    height: float  # m
    top: float  # m

class InputRetaining_stem(InputRetaining_stemRequired, total=False):
    """top is the thickness at the top, and front_batter and back_batter what each face adds to it at
    the foot, m."""
    front_batter: float  # m
    back_batter: float  # m

class InputRetaining_key(TypedDict):
    from_toe: float  # m
    width: float  # m
    depth: float  # m

class InputRetaining_concreteRequired(TypedDict):
    strength: list[str]

class InputRetaining_concrete(InputRetaining_concreteRequired, total=False):
    """Where the concrete is compared. strength and service name cases. shear_tension adds to the
    bars the tension that the struts of shear give them, there where the shear is compared."""
    service: list[str]
    shear_tension: bool
    stem: list[InputRetaining_stem_cut]
    toe: InputRetaining_cut
    heel: InputRetaining_cut
    key: InputRetaining_cut

class InputRetaining_wallRequired(TypedDict):
    id: str
    toe: float  # m
    heel: float  # m
    base_thickness: float  # m
    unit_weight: float  # N/m³
    backfill: InputRetaining_backfill
    plane_pressure: InputRetaining_pressure

class InputRetaining_wall(InputRetaining_wallRequired, total=False):
    """Cantilever, gravity, counterfort, or tied retaining wall per metre, SI. It has stem or
    courses. With reinforcement, the soil on its heel is reinforced and its stem is the facing.
    toe and heel are the lengths of the base in front of the stem and behind it. uplift is the
    pressure of the water under their tips, Pa; it is needed when there is water above the
    underside of the base. plane_pressure acts on the vertical plane through the tip of the heel,
    for the stability and the base, and stem_pressure on the back of the stem; without it, both
    take the same method. soil, one of soils, resists under the base in the cases of strength.
    passive, instead of that of front, is the whole resistance of the ground in front against the
    sliding, N/m, typed: it counts when the wall moves toward the toe, before the resistance
    factor of the sliding, and it bends nothing. depth is that of the base below the ground in
    front, m, and overburden the effective vertical stress there, Pa, both for bearing. breakdown
    asks for each action apart, without its factor, on the base, at the foot of the stem, and at
    the faces of the toe and the heel, with its pressures along both faces, and for what they add
    up to in every case that the wall names. stations, with breakdown, asks for as many even
    sections along the stem, the toe, and the heel, with their forces in every case."""
    # top is the thickness at the top, and front_batter and back_batter what each face adds to it at
    # the foot, m.
    stem: InputRetaining_stem
    # Instead of stem, from the base up: steps of stone, masonry, concrete, or gabions.
    courses: list[InputRetaining_course]
    counterforts: InputRetaining_counterforts
    ties: list[InputRetaining_tie]
    top_load: InputRetaining_top_load
    joints: list[InputRetaining_joint]
    reinforcement: InputReinforcement
    key: InputRetaining_key
    front: InputRetaining_front
    passive: float  # N/m
    water_unit_weight: float  # N/m³
    uplift: list[float]  # Pa
    stem_pressure: InputRetaining_pressure
    seismic: InputRetaining_seismic
    soil: str
    depth: float  # m
    overburden: float  # Pa
    strength: list[str]
    # Where the concrete is compared. strength and service name cases. shear_tension adds to the
    # bars the tension that the struts of shear give them, there where the shear is compared.
    concrete: InputRetaining_concrete
    breakdown: bool
    stations: int

class InputRetaining_courseRequired(TypedDict):
    height: float  # m
    width: float  # m

class InputRetaining_course(InputRetaining_courseRequired, total=False):
    """Course of a wall, m. setback is that of its front face from the one below, or from the edge of
    the toe. unit_weight is that of the wall unless given; that of gabions counts their voids. The
    soil behind it rests on its steps."""
    setback: float  # m
    unit_weight: float  # N/m³

class InputRetaining_counterfortsRequired(TypedDict):
    spacing: float  # m
    thickness: float  # m
    poisson: float

class InputRetaining_counterforts(InputRetaining_counterfortsRequired, total=False):
    """Triangular walls behind the stem that join it to the heel, m. spacing is between their
    middles. length is that on the heel, the whole of it unless given, and top that at the top of
    the stem, 0 unless given. poisson, of the concrete, is for the slabs between them. heights,
    above the base, are where the forces of a counterfort are given. They need strength."""
    length: float  # m
    top: float  # m
    heights: list[float]  # m

class InputRetaining_tieRequired(TypedDict):
    height: float  # m
    force: float  # N/m

class InputRetaining_tie(InputRetaining_tieRequired, total=False):
    """Tie or anchor with a known force along it, per metre of wall, at a height above the base.
    inclination is that below the horizontal, rad. It pulls the wall toward the soil. The engine
    does not check the tie or the ground that holds it."""
    inclination: float  # rad

class InputRetaining_top_loadRequired(TypedDict):
    force: float  # N/m

class InputRetaining_top_load(InputRetaining_top_loadRequired, total=False):
    """Vertical load on the top of the stem, downward. eccentricity is from the middle of the top
    toward the toe, m."""
    eccentricity: float  # m

class InputRetaining_jointRequired(TypedDict):
    friction: float

class InputRetaining_joint(InputRetaining_jointRequired, total=False):
    """Section without bars at a height above the base, 0 unless given: a joint between courses or a
    section of plain concrete, compared in the cases of strength. friction is the coefficient.
    cohesion acts on the length that presses. compression and tension are what the material
    resists, Pa; without tension the section opens, and the whole force goes to the part that
    presses."""
    height: float  # m
    cohesion: float  # Pa
    compression: float  # Pa
    tension: float  # Pa

class InputReinforcementRequired(TypedDict):
    unit_weight: float  # N/m³
    friction_angle: float  # rad
    kind: Literal['inextensible', 'extensible']
    method: Literal['simplified', 'coherent_gravity']
    stress_ratio: list[float]
    layers: list[InputReinforcement_layer]
    strength: list[str]

class InputReinforcement(InputReinforcementRequired, total=False):
    """Layers that reinforce the soil on the heel, from the back of the facing. The wall needs
    base_thickness 0, toe 0, and a stem, the facing, as high as the backfill. unit_weight and
    friction_angle are those of the reinforced soil, drained; the backfill is what pushes behind
    it. kind is inextensible, as steel, or extensible, as geogrids and geotextiles, and sets where
    the layers pull most. method is simplified, that of the FHWA, for all of them, or
    coherent_gravity, for steel under level ground, which adds the tilt of the mass. stress_ratio
    is the coefficient of the pressure over the active one at the top of the facing and from
    transition_depth down, in a line between them: [1, 1] for geosynthetics, and more for steel.
    seismic_pullout is the part of the pullout left with an earthquake. strength names the cases
    that load the layers, whose factors heel_soil and surcharge_weight multiply what presses on
    them."""
    transition_depth: float  # m
    seismic_pullout: float

class InputReinforcement_layerRequired(TypedDict):
    depth: float  # m
    strength: float  # N/m
    pullout: list[float]

class InputReinforcement_layer(InputReinforcement_layerRequired, total=False):
    """Layer at a depth from the top of the facing, per metre of wall. length is that from the back
    of the facing, the whole heel unless given. strength is what it resists in the long term with
    the part of the wall that it covers, and connection that of its joint with the facing. pullout
    is the force that the soil holds over the vertical stress and the length behind the line of
    largest pull, C·F*·α·Rc in the notation of the FHWA, at the top and from transition_depth
    down."""
    length: float  # m
    connection: float  # N/m

class InputPropped_piece(TypedDict):
    """Piece of a wall with one thickness, m."""
    height: float  # m
    thickness: float  # m

class InputPropped_supportRequired(TypedDict):
    depth: float  # m

class InputPropped_support(InputPropped_supportRequired, total=False):
    """Floor, strut, or anchor that does not move, at a depth from the top of the wall, m. load is
    what a floor puts on the wall, downward, at eccentricity from its middle toward the front, m.
    inclination is that of an anchor below the horizontal, rad."""
    load: float  # N/m
    eccentricity: float  # m
    inclination: float  # rad

class InputPropped_backfillRequired(TypedDict):
    layers: list[InputRetaining_layer]

class InputPropped_backfill(InputPropped_backfillRequired, total=False):
    """Level soil behind the wall. depth is that of its surface below the top of the wall, 0 unless
    given, and water_depth that of the water below the surface, m."""
    depth: float  # m
    water_depth: float  # m
    surcharge: float  # Pa

class InputPropped_pressure(TypedDict):
    """Straight piece of a pressure that pushes toward the front, Pa, between two depths from the top
    of the wall, m."""
    top: float  # m
    bottom: float  # m
    at_top: float  # Pa
    at_bottom: float  # Pa

class InputPropped_seismicRequired(TypedDict):
    horizontal: float
    methods: list[Literal['wood', 'ostadan', 'seed_whitman', 'candia_sitar', 'mononobe_okabe']]

class InputPropped_seismic(InputPropped_seismicRequired, total=False):
    """What the earthquake adds, once by each method. The methods do not agree and none suits every
    basement: compare several. wood is for a stiff wall on rock or very firm ground, as an upper
    bound. ostadan is for a stiff box on firm ground, with spectral, the acceleration of the soil
    column over gravity at the depth of the base with 30 % of damping, and the poisson of the
    soil. seed_whitman and mononobe_okabe are for a wall that yields, and unsafe for a stiff one
    on firm ground; they need height_ratio, where the push acts over the height, from one half to
    two thirds. candia_sitar is the upper bound of centrifuge tests, for a basement on soil that
    moves with it, and not on rock. horizontal is the acceleration at the surface over gravity,
    and gives the inertia of the wall too."""
    height_ratio: float
    spectral: float
    poisson: float

class InputPropped_footingRequired(TypedDict):
    front: float  # m
    back: float  # m
    thickness: float  # m

class InputPropped_footing(InputPropped_footingRequired, total=False):
    """Strip under the wall. front and back are what it has beyond each face, m. With slab, a slab
    takes the horizontal force of the foot, and the strip does not slide. uplift is the pressure
    of the water under its front and back edges, Pa; it is needed when there is water behind the
    wall."""
    slab: bool
    uplift: list[float]  # Pa

class InputPropped_cutRequired(TypedDict):
    depth: float  # m

class InputPropped_cut(InputPropped_cutRequired, total=False):
    """Section of the wall at a depth from its top, m. shear_distance is from there to where the
    shear is compared, at both sides, m."""
    section: str
    shear_distance: float  # m

class InputPropped_wall_concreteRequired(TypedDict):
    strength: list[str]
    sections: list[InputPropped_cut]

class InputPropped_wall_concrete(InputPropped_wall_concreteRequired, total=False):
    """Where the concrete is compared. strength and service name cases."""
    service: list[str]

class InputPropped_wallRequired(TypedDict):
    id: str
    pieces: list[InputPropped_piece]
    unit_weight: float  # N/m³
    supports: list[InputPropped_support]
    foot: Literal['fixed', 'pinned']
    strength: list[str]

class InputPropped_wall(InputPropped_wallRequired, total=False):
    """Vertical wall held at several depths, per metre, SI: a beam on supports that do not move,
    whose foot is fixed or pinned. pieces go from the top down. pressure takes that of the
    backfill, and a wall whose floors do not let it move needs at_rest or intermediate. pressures
    are added to it as they are, with the factor earth: the apparent pressure of an excavation
    with several rows of anchors, for example. soil, one of soils, resists under the footing with
    pressure and sliding."""
    backfill: InputPropped_backfill
    water_unit_weight: float  # N/m³
    pressure: InputRetaining_pressure
    pressures: list[InputPropped_pressure]
    seismic: InputPropped_seismic
    footing: InputPropped_footing
    soil: str
    # Where the concrete is compared. strength and service name cases.
    concrete: InputPropped_wall_concrete

class InputRetaining_factors(TypedDict, total=False):
    """Factor of each action. One that a wall has and the case lacks is an error; 0 leaves it out.
    earth, surcharge, and water are pushes; heel_soil, toe_soil, and surcharge_weight, weights.
    seismic is what the earthquake adds to the push, and inertia that of the concrete and of the
    soil above the heel. passive is the pressure of the ground in front on the key, as a load that
    bends it. top_load is the load on the top of the stem or of the floors on a wall, and tie the
    force of the ties of walls."""
    concrete: float
    heel_soil: float
    toe_soil: float
    surcharge_weight: float
    earth: float
    surcharge: float
    water: float
    seismic: float
    inertia: float
    uplift: float
    passive: float
    top_load: float
    tie: float

class InputRetaining_case(TypedDict):
    id: str
    # Factor of each action. One that a wall has and the case lacks is an error; 0 leaves it out.
    # earth, surcharge, and water are pushes; heel_soil, toe_soil, and surcharge_weight, weights.
    # seismic is what the earthquake adds to the push, and inertia that of the concrete and of the
    # soil above the heel. passive is the pressure of the ground in front on the key, as a load that
    # bends it. top_load is the load on the top of the stem or of the floors on a wall, and tie the
    # force of the ties of walls.
    factors: InputRetaining_factors

class InputRetaining_design(TypedDict, total=False):
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]

class InputRetaining_wallsRequired(TypedDict):
    cases: list[InputRetaining_case]

class InputRetaining_walls(InputRetaining_wallsRequired, total=False):
    """Experimental. Retaining walls with their soil: walls that stand by their weight, as
    cantilever, gravity, counterfort, and tied ones, and propped_walls, that floors, struts, or
    anchors hold, as those of a basement. It gives their stability, their pressure on the ground,
    and the forces of their sections. It needs walls, propped_walls, or both. The structural
    model, cases, and combinations must be empty. resistance_factors multiplies what the ground
    resists; each is 1 unless given. The input gives every factor: the engine knows no code."""
    walls: list[InputRetaining_wall]
    propped_walls: list[InputPropped_wall]
    soils: list[InputFoundation_soil]
    resistance_factors: InputFoundation_resistance_factors
    concrete_design: InputRetaining_design

class InputConnection_actionRequired(TypedDict):
    id: str

class InputConnection_action(InputConnection_actionRequired, total=False):
    """Force, N, and moment, N·m, that act at the same time at a point of the plane, m; what is
    missing is 0. x and y are in the plane of the connection, and z comes out of it: a positive z
    force separates the parts. Moments follow the right-hand rule, about axes through that point."""
    force: list[float]  # N
    moment: list[float]  # N·m
    at: list[float]  # m

class InputConnection_pull(TypedDict):
    """Size of the force in the direction that the piece resists, N."""
    id: str
    force: float  # N

class InputConnection_buckling_rule(TypedDict):
    """What turns the elastic load that buckles a part into its strength: the reduction of the code
    and its factors."""
    curve: InputSteel_curve
    factors: InputSteel_factors

class InputConnection_web_yieldingRequired(TypedDict):
    depth: float  # m
    slope: float
    stress: float  # Pa

class InputConnection_web_yielding(InputConnection_web_yieldingRequired, total=False):
    """The force spreads over depth, from the face of the flange to the web, slope to each side, and
    yields the web at stress, Pa. Up to end_zone from the end of the member, m, the side of the
    end gains nothing; the web needs it when it has end."""
    end_zone: float  # m

class InputConnection_web_crippling(TypedDict):
    """Fit of tests, N, for each web of thickness t: coefficient·t²·(1 + (slope·bearing/depth +
    offset)·(t/flange)^exponent)·√(modulus·stress·flange/t). flange is the thickness of the flange
    and depth that of the section, m. A code can have other coefficients near the end of a member."""
    coefficient: float
    slope: float
    offset: float
    exponent: float
    flange: float  # m
    depth: float  # m
    modulus: float  # Pa
    stress: float  # Pa

class InputConnection_web_bucklingRequired(TypedDict):
    height: float  # m
    modulus: float  # Pa
    stress: float  # Pa

class InputConnection_web_buckling(InputConnection_web_bucklingRequired, total=False):
    """Two opposite forces, over the height of web between flanges, m. With coefficient, a fit, N,
    for each web of thickness t: coefficient·t³·√(modulus·stress)/height. Without it, the elastic
    load of the plate with its edges on hinges, at any distance from the end, and rule with the
    yield of the width of web that works, m."""
    coefficient: float
    poisson: float
    width: float  # m
    rule: InputConnection_buckling_rule

class InputConnection_web_flange(TypedDict, total=False):
    """What the flange resists when it is pulled, N: strength, or the fit
    coefficient·thickness²·stress."""
    strength: float  # N
    coefficient: float
    thickness: float  # m
    stress: float  # Pa

class InputConnection_webRequired(TypedDict):
    thickness: float  # m
    bearing: float  # m

class InputConnection_web(InputConnection_webRequired, total=False):
    """Web of a member under a force across its flange, over a length bearing of the member, m, and
    end from the middle of that length to the end of the member; without end, it is far. count
    webs share the force, 1 unless given, 2 in a tube. A push can yield, cripple, or buckle the
    web, and a pull can yield it or bend the flange; only what is given is compared."""
    count: int
    end: float  # m
    # The force spreads over depth, from the face of the flange to the web, slope to each side, and
    # yields the web at stress, Pa. Up to end_zone from the end of the member, m, the side of the
    # end gains nothing; the web needs it when it has end.
    yielding: InputConnection_web_yielding
    # Fit of tests, N, for each web of thickness t: coefficient·t²·(1 + (slope·bearing/depth +
    # offset)·(t/flange)^exponent)·√(modulus·stress·flange/t). flange is the thickness of the flange
    # and depth that of the section, m. A code can have other coefficients near the end of a member.
    crippling: InputConnection_web_crippling
    # Two opposite forces, over the height of web between flanges, m. With coefficient, a fit, N,
    # for each web of thickness t: coefficient·t³·√(modulus·stress)/height. Without it, the elastic
    # load of the plate with its edges on hinges, at any distance from the end, and rule with the
    # yield of the width of web that works, m.
    buckling: InputConnection_web_buckling
    # What the flange resists when it is pulled, N: strength, or the fit
    # coefficient·thickness²·stress.
    flange: InputConnection_web_flange
    stiffeners: InputConnection_stiffeners

class InputConnection_stiffeners_flange_weld(TypedDict):
    """Of each line of weld, two for each plate."""
    throat: float  # m
    strength: float  # Pa

class InputConnection_stiffeners_web_weld(TypedDict):
    """Of each line of weld, two for each plate."""
    throat: float  # m
    strength: float  # Pa

class InputConnection_stiffeners_buckling(TypedDict):
    """Column of the plates and a strip of web, m, out of the web. length is that for buckling, with
    its factor."""
    strip: float  # m
    length: float  # m
    modulus: float  # Pa
    stress: float  # Pa
    rule: InputConnection_buckling_rule

class InputConnection_stiffenersRequired(TypedDict):
    count: int
    width: float  # m
    thickness: float  # m
    length: float  # m
    stress: float  # Pa
    shear_stress: float  # Pa

class InputConnection_stiffeners(InputConnection_stiffenersRequired, total=False):
    """Equal plates between flange and web, as continuity plates: count of all, width of each from
    the web, length along the web, and clip, the corner cut to clear the fillet, 0 unless given,
    m. They take what passes the least strength of the web and flange, and at least least, N, 0
    unless given. stress is what the contact with the flange resists, and shear_stress what the
    plate does along the web, Pa."""
    clip: float  # m
    least: float  # N
    # Of each line of weld, two for each plate.
    flange_weld: InputConnection_stiffeners_flange_weld
    # Of each line of weld, two for each plate.
    web_weld: InputConnection_stiffeners_web_weld
    # Column of the plates and a strip of web, m, out of the web. length is that for buckling, with
    # its factor.
    buckling: InputConnection_stiffeners_buckling

class InputConnection_pushRequired(TypedDict):
    id: str
    force: float  # N

class InputConnection_push(InputConnection_pushRequired, total=False):
    """Force across the flange, N, positive when it pulls, and moment about the middle of its length,
    N·m: each half takes its part, and the worse one counts over the whole length."""
    moment: float  # N·m

class InputConnection_web_forceRequired(TypedDict):
    id: str
    web: InputConnection_web

class InputConnection_web_force(InputConnection_web_forceRequired, total=False):
    """Concentrated force on a member, as that of a beam flange on a column."""
    actions: list[InputConnection_push]

class InputConnection_column_flangeRequired(TypedDict):
    id: str
    width: float  # m
    gage: float  # m
    rows: list[float]  # m
    thickness: float  # m
    stress: float  # Pa

class InputConnection_column_flange(InputConnection_column_flangeRequired, total=False):
    """Flange of a column that the bolts of an end plate pull, by yield lines: two columns of bolts,
    gage apart, at both sides of the web. Heights go from the center of the compression flange of
    the beam, m: rows, from the top one down; stiffener, the lower and upper faces of a continuity
    plate between two of them; and end, the free end of the column above them, far unless given.
    axis is the height of the axis of the beam, where the axial force of the actions acts. Only
    the flange is compared."""
    actions: list[InputConnection_turn]
    stiffener: list[float]  # m
    end: float  # m
    axis: float  # m

class InputConnection_slotRequired(TypedDict):
    length: float  # m

class InputConnection_slot(InputConnection_slotRequired, total=False):
    """Holes longer than wide, with round ends: whole length, m, and angle from x to it, rad, 0
    unless given. The width is that of the hole, and the bolt is in the middle."""
    angle: float  # rad

class InputConnection_net_sectionRequired(TypedDict):
    holes: list[list[float]]  # m
    normal_stress: float  # Pa
    shear_stress: float  # Pa

class InputConnection_net_section(InputConnection_net_sectionRequired, total=False):
    """Section without its holes, each one [from, to, width]: two heights and the width that it takes
    away, m. The other fields are as in the whole section."""
    interaction: float
    distribution: Literal['elastic', 'plastic']

class InputConnection_plate_bucklingRequired(TypedDict):
    length: float  # m
    thickness: float  # m
    edges: list[Literal['free', 'simple', 'clamped']]
    modulus: float  # Pa
    shear_modulus: float  # Pa
    stress: float  # Pa
    rule: InputConnection_buckling_rule

class InputConnection_plate_buckling(InputConnection_plate_bucklingRequired, total=False):
    """Flat plate that buckles between two sections, length apart, under the normal and shear stress
    of this one, as the web of a coped beam. edges says how the top and the bottom ones are held;
    range gives their heights, from the lowest, m, the whole section unless given. The elastic
    load is that of the plate, or of a flat bar that turns over when both edges are free, where
    moment_factor, 1 unless given, is for a moment that changes along it. coefficient, if given,
    is that of a code for the worst normal stress, over π²E/(12(1 − ν²))·(thickness/height)².
    stress is that of yield, Pa."""
    range: list[float]  # m
    coefficient: float
    moment_factor: float

class InputConnection_member_section_profile(TypedDict):
    """Total depth, widths and thicknesses of the top and the bottom flange, and thickness of the
    web, m."""
    depth: float  # m
    widths: list[float]  # m
    flanges: list[float]  # m
    web: float  # m

class InputConnection_member_section_grossRequired(TypedDict):
    normal_stress: float  # Pa
    shear_stress: float  # Pa

class InputConnection_member_section_gross(InputConnection_member_section_grossRequired, total=False):
    """Stresses that the whole section resists, Pa. interaction is the exponent of both parts, 1
    unless given. distribution is that of the normal stress: elastic, unless given, at the worst
    edge, or plastic, over the plastic modulus."""
    interaction: float
    distribution: Literal['elastic', 'plastic']

class InputConnection_member_sectionRequired(TypedDict):
    id: str

class InputConnection_member_section(InputConnection_member_sectionRequired, total=False):
    """Section of a member or a plate at one place, as a coped beam or a splice plate: a profile,
    whose middle is at height 0, or slabs, each one [from, to, width], m. web is the thickness
    that takes the shear, that of the profile unless given. The axial force acts at height, the
    centroid unless given, and the shear at eccentricity from the section, m, where it adds
    shear·eccentricity to the moment."""
    actions: list[InputConnection_member_end]
    # Total depth, widths and thicknesses of the top and the bottom flange, and thickness of the
    # web, m.
    profile: InputConnection_member_section_profile
    slabs: list[list[float]]  # m
    web: float  # m
    height: float  # m
    eccentricity: float  # m
    # Stresses that the whole section resists, Pa. interaction is the exponent of both parts, 1
    # unless given. distribution is that of the normal stress: elastic, unless given, at the worst
    # edge, or plastic, over the plastic modulus.
    gross: InputConnection_member_section_gross
    net: InputConnection_net_section
    buckling: InputConnection_plate_buckling

class InputConnection_tie_parts_holes(TypedDict):
    """Hole of a part: its place along the force and across it, from one side, and its size across
    the force, m."""
    at: list[float]  # m
    size: float  # m

class InputConnection_tie_partsRequired(TypedDict):
    width: float  # m
    thickness: float  # m

class InputConnection_tie_parts(InputConnection_tie_partsRequired, total=False):
    """Flat parts, count equal ones, 1 unless given."""
    count: int
    holes: list[InputConnection_tie_parts_holes]

class InputConnection_tie_lag(TypedDict, total=False):
    """Part of the net area that works when only some of the section is joined: a factor, or 1 −
    eccentricity/length, with the distance from the joined plane to the centroid of what it
    carries and the length of the joint, m. tube gives that distance for a rectangular tube on a
    plate, from its sizes along the plate and across it, by the middle of its walls."""
    factor: float
    eccentricity: float  # m
    tube: list[float]  # m
    length: float  # m

class InputConnection_tie_bucklingRequired(TypedDict):
    length: float  # m
    modulus: float  # Pa
    stress: float  # Pa
    rule: InputConnection_buckling_rule

class InputConnection_tie_buckling(InputConnection_tie_bucklingRequired, total=False):
    """length is that for buckling, with its factor, m. Without inertia, each part bends about
    itself."""
    inertia: float  # m⁴

class InputConnection_tieRequired(TypedDict):
    id: str

class InputConnection_tie(InputConnection_tieRequired, total=False):
    """Bar or plate that a force pulls or pushes, with holes. The net width is the least of all the
    lines through its holes, where a slanted piece adds s²/4g. area is that of the whole section,
    m², and parts can then be only those with holes; without it, the parts are the section. stress
    and net_stress are what the gross and the net area resist, Pa. A pull meets both, and a push
    the first one and the buckling."""
    actions: list[InputConnection_axial]
    area: float  # m²
    parts: list[InputConnection_tie_parts]
    # Part of the net area that works when only some of the section is joined: a factor, or 1 −
    # eccentricity/length, with the distance from the joined plane to the centroid of what it
    # carries and the length of the joint, m. tube gives that distance for a rectangular tube on a
    # plate, from its sizes along the plate and across it, by the middle of its walls.
    lag: InputConnection_tie_lag
    stress: float  # Pa
    net_stress: float  # Pa
    # length is that for buckling, with its factor, m. Without inertia, each part bends about
    # itself.
    buckling: InputConnection_tie_buckling

class InputConnection_axial(TypedDict):
    """Force, N, tension positive."""
    id: str
    force: float  # N

class InputConnection_faceRequired(TypedDict):
    length: float  # m
    thickness: float  # m
    normal_stress: float  # Pa
    shear_stress: float  # Pa

class InputConnection_face(InputConnection_faceRequired, total=False):
    """Edge of the plate along a joint, centered at it, and the stresses that it resists, Pa.
    distribution is that of a moment, elastic unless given."""
    interaction: float
    distribution: Literal['elastic', 'plastic']

class InputConnection_punching(TypedDict):
    """Shear of the face around a branch, at stress, Pa, over its thickness. Both sides along the
    tube work whole; of the sides across it, full_sides work whole and the others
    coefficient·(thickness/width)·ratio of their length, up to all of it, for the thickness and
    width of the face."""
    stress: float  # Pa
    coefficient: float
    ratio: float
    full_sides: int

class InputConnection_branch_walls(TypedDict):
    """Walls of the branch, a rectangular tube, m, and the axial stress that they resist, Pa. The
    walls across the chord work in part, as in punching."""
    thickness: float  # m
    stress: float  # Pa
    coefficient: float
    ratio: float
    full_sides: int

class InputConnection_chord(TypedDict):
    """What the stress of the chord leaves of the strength of its face, from tests: (constant −
    linear·n − square·n²)^exponent, up to 1, where n is chord_stress without its sign. With
    over_width, linear goes over the relative width of the branch. With free_in_tension, a chord
    in tension keeps all of it."""
    constant: float
    linear: float
    square: float
    exponent: float
    over_width: bool
    free_in_tension: bool

class InputConnection_branchRequired(TypedDict):
    size: list[float]  # m
    angle: float  # rad

class InputConnection_branch(InputConnection_branchRequired, total=False):
    """Branch of a rectangular tube: its size across the chord and in the plane of the joint, square
    to the branch, m, and its angle from the chord, always from the same end of it, rad. round,
    only with overlap, is a round tube, with its diameter in both sizes."""
    walls: InputConnection_branch_walls
    round: bool

class InputConnection_branch_forcesRequired(TypedDict):
    id: str
    forces: list[float]  # N

class InputConnection_branch_forces(InputConnection_branch_forcesRequired, total=False):
    """Axial force of each branch, N, tension positive, and the stress of the chord over what it
    resists, tension positive. moments has for each branch those in the plane of the joint and out
    of it, N·m."""
    chord_stress: float
    moments: list[list[float]]  # N·m

class InputConnection_tube_joint_fit(TypedDict):
    """Force normal to the face that each branch can bring, N, from tests, in place of the yield
    lines: coefficient·β^width_exponent·γ^slenderness_exponent·stress·thickness², where β is the
    sum of both sizes of both branches over four widths of the chord, and γ half its width over
    its thickness."""
    coefficient: float
    width_exponent: float
    slenderness_exponent: float

class InputConnection_tube_joint_gap_shear(TypedDict):
    """Area of the chord that takes the shear between both branches, m², and its stress, Pa."""
    area: float  # m²
    stress: float  # Pa

class InputConnection_tube_joint_overlap_seam(TypedDict):
    """Shear between the branches and the chord along it, at the stress of each branch, Pa. hidden is
    how many walls across the chord of the branch below count: 1 if the one that the other branch
    hides is not welded, and 2 if it is."""
    stresses: list[float]  # Pa
    hidden: float

class InputConnection_tube_joint_overlapRequired(TypedDict):
    over: int
    length: float  # m
    coefficient: float
    ratio: float
    full_sides: float
    full_width: float

class InputConnection_tube_joint_overlap(InputConnection_tube_joint_overlapRequired, total=False):
    """In place of gap: the branch over, 0 or 1, lands on the other, and their feet share length on
    the chord, m. Of its width, coefficient·(thickness/width)·ratio works on the other branch, for
    the wall thickness and the width of that one, and on the chord what its walls say. Its two
    sides work whole from an overlap full_sides of its foot, and in proportion below it; its wall
    on the chord works whole from full_width. The branch below uses no more of its section than
    the one on top. All of it comes from tests."""
    # Shear between the branches and the chord along it, at the stress of each branch, Pa. hidden is
    # how many walls across the chord of the branch below count: 1 if the one that the other branch
    # hides is not welded, and 2 if it is.
    seam: InputConnection_tube_joint_overlap_seam

class InputConnection_tube_jointRequired(TypedDict):
    id: str
    width: float  # m
    thickness: float  # m
    stress: float  # Pa
    branches: list[InputConnection_branch]

class InputConnection_tube_joint(InputConnection_tube_jointRequired, total=False):
    """Two branches on the same face of a rectangular chord, as in a K joint. width and thickness are
    those of the face, m, and gap goes along it between the branches. Yield lines look for the
    best mechanism with both forces at once, between walls clear_width apart, width less thickness
    unless given; what the moments of the branches use adds up, which is safe. fit has no moments.
    With overlap, each branch needs its walls, and clear_width, fit, punching, chord, gap_shear,
    and moments stay out. In the limits, index is the branch."""
    gap: float  # m
    actions: list[InputConnection_branch_forces]
    clear_width: float  # m
    # Force normal to the face that each branch can bring, N, from tests, in place of the yield
    # lines: coefficient·β^width_exponent·γ^slenderness_exponent·stress·thickness², where β is the
    # sum of both sizes of both branches over four widths of the chord, and γ half its width over
    # its thickness.
    fit: InputConnection_tube_joint_fit
    punching: InputConnection_punching
    chord: InputConnection_chord
    # Area of the chord that takes the shear between both branches, m², and its stress, Pa.
    gap_shear: InputConnection_tube_joint_gap_shear
    # In place of gap: the branch over, 0 or 1, lands on the other, and their feet share length on
    # the chord, m. Of its width, coefficient·(thickness/width)·ratio works on the other branch, for
    # the wall thickness and the width of that one, and on the chord what its walls say. Its two
    # sides work whole from an overlap full_sides of its foot, and in proportion below it; its wall
    # on the chord works whole from full_width. The branch below uses no more of its section than
    # the one on top. All of it comes from tests.
    overlap: InputConnection_tube_joint_overlap

class InputConnection_round_fit_gap(TypedDict):
    """Effect of the gap of a K joint, G = length/thickness, negative where the branches overlap: 1 +
    slenderness[0]·γ^slenderness[1]/(constant + power[0]·G^power[1] +
    exponential[0]·exp(exponential[1]·G))."""
    length: float  # m
    slenderness: list[float]
    constant: float
    power: list[float]
    exponential: list[float]

class InputConnection_round_fitRequired(TypedDict):
    coefficient: float
    width: list[float]
    width_below: float
    slenderness_exponent: float

class InputConnection_round_fit(InputConnection_round_fitRequired, total=False):
    """Fit of tests over the stress of the chord and the square of its thickness: coefficient·(1 +
    width[0]·β^width[1])/(1 − width_below·β)·γ^slenderness_exponent, and the effect of the gap. β
    is the diameter of the branch over that of the chord, and γ half the diameter of the chord
    over its thickness."""
    # Effect of the gap of a K joint, G = length/thickness, negative where the branches overlap: 1 +
    # slenderness[0]·γ^slenderness[1]/(constant + power[0]·G^power[1] +
    # exponential[0]·exp(exponential[1]·G)).
    gap: InputConnection_round_fit_gap

class InputConnection_round_branch_fitRequired(TypedDict):
    axial: InputConnection_round_fit

class InputConnection_round_branch_fit(InputConnection_round_branch_fitRequired, total=False):
    """What the chord resists of the axial force of the branch and of its moments, all times the sine
    of its angle; those of the moments go over its diameter too. exponents are those of the three
    shares together, in this order; 1 adds them, which is safe, unless given."""
    in_plane: InputConnection_round_fit
    out_of_plane: InputConnection_round_fit
    exponents: list[float]

class InputConnection_round_branchRequired(TypedDict):
    diameter: float  # m
    angle: float  # rad

class InputConnection_round_branch(InputConnection_round_branchRequired, total=False):
    """Round branch: its diameter, m, its angle from the chord, always from the same end of it, and
    its place around it, clockwise from the top, rad."""
    around: float  # rad
    # What the chord resists of the axial force of the branch and of its moments, all times the sine
    # of its angle; those of the moments go over its diameter too. exponents are those of the three
    # shares together, in this order; 1 adds them, which is safe, unless given.
    fit: InputConnection_round_branch_fit

class InputConnection_round_loadRequired(TypedDict):
    id: str
    forces: list[float]  # N

class InputConnection_round_load(InputConnection_round_loadRequired, total=False):
    """Axial force of each branch, N, tension positive, and its moments in its plane with the chord
    and out of it, N·m. The one out of it is positive when it pulls the side at the larger around.
    chord_stress is that of the chord over what it resists, tension positive."""
    moments: list[list[float]]  # N·m
    chord_stress: float

class InputConnection_round_joint_ring(TypedDict):
    """The chord bends as a ring of this length, m, which comes from tests, under all the branches at
    once. They are at the same place along the chord, and narrower than it. It takes no moment in
    the plane of a branch."""
    length: float  # m

class InputConnection_round_joint_punching(TypedDict):
    """Shear of the wall of the chord around each branch, at stress, Pa, by the elastic theory."""
    stress: float  # Pa

class InputConnection_round_jointRequired(TypedDict):
    id: str
    diameter: float  # m
    thickness: float  # m
    stress: float  # Pa
    branches: list[InputConnection_round_branch]

class InputConnection_round_joint(InputConnection_round_jointRequired, total=False):
    """Chord of a round tube with its branches: diameter and thickness, m. Give ring, the fit of each
    branch, or both, and punching. In the limits, index is the branch."""
    # The chord bends as a ring of this length, m, which comes from tests, under all the branches at
    # once. They are at the same place along the chord, and narrower than it. It takes no moment in
    # the plane of a branch.
    ring: InputConnection_round_joint_ring
    # Shear of the wall of the chord around each branch, at stress, Pa, by the elastic theory.
    punching: InputConnection_round_joint_punching
    chord: InputConnection_chord
    actions: list[InputConnection_round_load]

class InputConnection_layout_welds(TypedDict):
    """Line of a weld, as in groups."""
    path: list[list[float]]  # m

class InputConnection_layout_row_spacing(TypedDict, total=False):
    """Between neighbors along the rows."""
    least: float  # m
    most: float  # m

class InputConnection_layout_column_spacing(TypedDict, total=False):
    """Between neighbors along the columns, square to the rows."""
    least: float  # m
    most: float  # m

class InputConnection_layout_edgesRequired(TypedDict):
    ends: list[list[float]]  # m

class InputConnection_layout_edges(InputConnection_layout_edgesRequired, total=False):
    """Free edge between two points, m: least and most are for its distance to the nearest bolt, and
    least_weld for that to the line of the nearest weld."""
    least: float  # m
    most: float  # m
    least_weld: float  # m

class InputConnection_layout_weld_length(TypedDict, total=False):
    """Of each weld along its whole path."""
    least: float  # m
    most: float  # m

class InputConnection_layoutRequired(TypedDict):
    id: str

class InputConnection_layout(InputConnection_layoutRequired, total=False):
    """Sizes of a layout against the limits of a code, m: the bolts and welds of a group, or its own
    grid, points, and welds. least_spacing goes from center to center in any direction. The rows
    go at an angle from x, rad, 0 unless given. It has no actions."""
    group: str
    grid: InputConnection_grid
    points: list[list[float]]  # m
    welds: list[InputConnection_layout_welds]
    angle: float  # rad
    least_spacing: float  # m
    # Between neighbors along the rows.
    row_spacing: InputConnection_layout_row_spacing
    # Between neighbors along the columns, square to the rows.
    column_spacing: InputConnection_layout_column_spacing
    edges: list[InputConnection_layout_edges]
    # Of each weld along its whole path.
    weld_length: InputConnection_layout_weld_length
    least_weld_spacing: float  # m

class InputConnection_node_forces_forces(TypedDict, total=False):
    """Force, N, and moment, N·m, of one piece on the node, at a point from it, m; zero unless given."""
    force: list[float]  # N
    moment: list[float]  # N·m
    at: list[float]  # m

class InputConnection_node_forces(TypedDict):
    """Forces that reach a node at the same time."""
    id: str
    forces: list[InputConnection_node_forces_forces]

class InputConnection_balanceRequired(TypedDict):
    id: str

class InputConnection_balance(InputConnection_balanceRequired, total=False):
    """Sum of the forces of several pieces at a node, in any axes. force and moment are the largest
    size of what can be left, N and N·m; without them, the results only have the sum."""
    force: float  # N
    moment: float  # N·m
    actions: list[InputConnection_node_forces]

class InputConnection_hinge_moment_section(TypedDict):
    """Total depth, widths and thicknesses of the top and the bottom flange, and thickness of the
    web, m."""
    depth: float  # m
    widths: list[float]  # m
    flanges: list[float]  # m
    web: float  # m

class InputConnection_hinge_momentRequired(TypedDict):
    stress: float  # Pa
    factor: float

class InputConnection_hinge_moment(InputConnection_hinge_momentRequired, total=False):
    """Moment that a hinge reaches, factor·stress·Z, N·m, where factor has all that raises it over
    the nominal one. Z is the plastic modulus, m³, that of the plates of section unless given;
    with cut, the depth taken from each side of both flanges, m, it loses what those plates lose."""
    modulus: float  # m³
    # Total depth, widths and thicknesses of the top and the bottom flange, and thickness of the
    # web, m.
    section: InputConnection_hinge_moment_section
    cut: float  # m

class InputConnection_beam_loadRequired(TypedDict):
    id: str

class InputConnection_beam_load(InputConnection_beam_loadRequired, total=False):
    """Gravity on the beam between its hinges: load along it, N/m, down, and shear, what the other
    loads add to the shear at the hinge, N."""
    load: float  # N/m
    shear: float  # N

class InputConnection_beam_hinge_sendsRequired(TypedDict):
    part: Literal['with_gravity', 'against_gravity']
    to: list[str]

class InputConnection_beam_hinge_sends(InputConnection_beam_hinge_sendsRequired, total=False):
    """Force that the piece gives to others, by their id, instead of writing it again in their
    actions. It joins them after their own actions, with the id of this one, and piece and part
    say in the results where it came from. Its axial force pulls along x, or across the piece in
    tees, held_bolts, yield_lines, web_forces, and tube_faces; its shear and its moment go as in
    splices. What a piece does not take is its left_out. Both are at the face of the column;
    against_gravity pulls the bottom flange, so its shear and its moment are negative when the
    sway lifts the beam."""
    # That multiplies the force; −1 turns it round. 1 unless given.
    factor: float

class InputConnection_beam_hingeRequired(TypedDict):
    id: str
    hinge: InputConnection_hinge_moment
    distance: float  # m
    clear_span: float  # m
    column: float  # m

class InputConnection_beam_hinge(InputConnection_beam_hingeRequired, total=False):
    """Beam that yields at both ends, at a distance from the faces of its columns, which are
    clear_span apart, m, as with cut flanges or at the end of its plates. column goes from the
    face to the axis of the column, m. other is the hinge at the far end, equal unless given.
    face_strength and shear_strength are what the beam resists at the face, N·m and N. The other
    pieces of the joint take the forces that it gives."""
    actions: list[InputConnection_beam_load]
    other: InputConnection_hinge_moment
    face_strength: float  # N·m
    shear_strength: float  # N
    sends: list[InputConnection_beam_hinge_sends]

class InputConnection_joint_axialsRequired(TypedDict):
    id: str
    compressions: list[float]  # N

class InputConnection_joint_axials(InputConnection_joint_axialsRequired, total=False):
    """Compression of each column, N, and moments of the beams at the axis of the column, N·m,
    besides those of beams, which take the action with the same id."""
    moments: list[float]  # N·m

class InputConnection_column_beam_columnsRequired(TypedDict):
    modulus: float  # m³
    area: float  # m²
    stress: float  # Pa

class InputConnection_column_beam_columns(InputConnection_column_beam_columnsRequired, total=False):
    """Plastic modulus, m³, area, m², and stress, Pa: it takes modulus·(stress − P/area). reach takes
    that moment to the axis of the beam: from there to the face of the beam and to the point
    without moment, m."""
    reach: list[float]  # m

class InputConnection_column_beamRequired(TypedDict):
    id: str
    columns: list[InputConnection_column_beam_columns]
    ratio: float

class InputConnection_column_beam(InputConnection_column_beamRequired, total=False):
    """Columns above and below a joint against the beams at its sides, about its center: the moment
    of the columns is at least ratio times that of the beams. beams names pieces of beam_hinges,
    the first one with gravity and the second one against it."""
    actions: list[InputConnection_joint_axials]
    beams: list[str]

class InputConnection_part_0Required(TypedDict):
    kind: Literal['bar']
    area: float  # m²
    length: float  # m
    modulus: float  # Pa
    stress: float  # Pa
    share: float

class InputConnection_part_0(InputConnection_part_0Required, total=False):
    count: int

class InputConnection_part_1Required(TypedDict):
    kind: Literal['tee']
    arm: float  # m
    overhang: float  # m
    lengths: list[float]  # m
    thickness: float  # m
    stress: float  # Pa
    bolt: float  # N
    modulus: float  # Pa
    bolt_area: float  # m²
    bolt_length: float  # m

class InputConnection_part_1(InputConnection_part_1Required, total=False):
    bolts: int

class InputConnection_part_2_corner(TypedDict):
    """One of the four corners of the frame around the panel: N·m/rad and N·m."""
    stiffness: float  # N·m/rad
    moment: float  # N·m

class InputConnection_part_2Required(TypedDict):
    kind: Literal['panel']
    width: float  # m
    height: float  # m
    thickness: float  # m
    shear_modulus: float  # Pa
    yield_stress: float  # Pa
    shear_ratio: float

class InputConnection_part_2(InputConnection_part_2Required, total=False):
    # One of the four corners of the frame around the panel: N·m/rad and N·m.
    corner: InputConnection_part_2_corner

class InputConnection_part_3(TypedDict):
    kind: Literal['web']
    web: InputConnection_web
    push: bool
    width: float  # m
    height: float  # m
    modulus: float  # Pa
    share: float

class InputConnection_splice_loadRequired(TypedDict):
    id: str

class InputConnection_splice_load(InputConnection_splice_loadRequired, total=False):
    """Forces of the member at the joint, about its centroid: tension positive, N, shear down, and a
    moment that pulls the top flange positive, N·m. The last three go out of the plane of the web
    and need lateral. With x away from the joint, y up, and z = x × y, lateral_shear goes along z,
    lateral_moment pulls the edges of the flanges at −z, and torsion turns about x by the right-
    hand rule."""
    axial: float  # N
    shear: float  # N
    moment: float  # N·m
    lateral_shear: float  # N
    lateral_moment: float  # N·m
    torsion: float  # N·m

class InputConnection_gridRequired(TypedDict):
    count: list[int]
    spacing: list[float]  # m

class InputConnection_grid(InputConnection_gridRequired, total=False):
    """Bolts in columns and rows, spacing apart along x and y, m, around center, the origin unless
    given. They go along x first, from the lowest row. angle turns the grid, rad."""
    center: list[float]  # m
    angle: float  # rad

class InputConnection_stiffness(TypedDict):
    """In the plane and along z: N/m for a bolt, and N/m³, over the area of the throat, for a weld."""
    shear: float
    axial: float

class InputConnection_curve_angle(TypedDict):
    """Curve of a weld whose axis and load make this angle, rad."""
    angle: float  # rad
    points: list[list[float]]

class InputConnection_curve(TypedDict, total=False):
    """Load against deformation up to failure: N for a bolt, and Pa on the throat for a weld. One of
    three forms: ultimate × (1 − e^(−rate × Δ))^exponent up to a deformation limit, m, with rate
    in 1/m; points [deformation, load] from the origin, whose last one is the limit; or, for
    welds, angles, from 0 to π/2."""
    ultimate: float
    rate: float  # 1/m
    exponent: float
    limit: float  # m
    points: list[list[float]]
    angles: list[InputConnection_curve_angle]

class InputConnection_bolts_strength(TypedDict, total=False):
    """Of one bolt, N, over all its shear planes. With both forces, (shearᵉ + tensionᵉ)^(1/e) of
    their parts is the utilization, where e is interaction, 1 unless given. A push along z does
    not count."""
    shear: float  # N
    tension: float  # N
    interaction: float

class InputConnection_bolts_slip(TypedDict):
    """Joint that holds by friction, for one bolt: it slips at factor·friction·pretension·surfaces,
    N, and a tension takes away its part loss of the clamping, 1 in theory: shear over that force
    plus loss·tension over pretension is the utilization. It goes apart from strength."""
    pretension: float  # N
    friction: float
    surfaces: int
    factor: float
    loss: float

class InputConnection_boltsRequired(TypedDict):
    diameter: float  # m

class InputConnection_bolts(InputConnection_boltsRequired, total=False):
    """Equal bolts, m: those of grid and then the loose points. hole is needed by the plates of the
    group."""
    grid: InputConnection_grid
    points: list[list[float]]  # m
    hole: float  # m
    stiffness: InputConnection_stiffness
    # Of one bolt, N, over all its shear planes. With both forces, (shearᵉ + tensionᵉ)^(1/e) of
    # their parts is the utilization, where e is interaction, 1 unless given. A push along z does
    # not count.
    strength: InputConnection_bolts_strength
    curve: InputConnection_curve
    # Joint that holds by friction, for one bolt: it slips at factor·friction·pretension·surfaces,
    # N, and a tension takes away its part loss of the clamping, 1 in theory: shear over that force
    # plus loss·tension over pretension is the utilization. It goes apart from strength.
    slip: InputConnection_bolts_slip

class InputConnection_welds_base(TypedDict):
    """Metal of a joined part beside the weld: the thickness that this line of weld uses, m, one half
    of a plate with a weld at each side, and the stress that it resists, Pa."""
    thickness: float  # m
    strength: float  # Pa

class InputConnection_weldsRequired(TypedDict):
    path: list[list[float]]  # m
    throat: float  # m

class InputConnection_welds(InputConnection_weldsRequired, total=False):
    """Welds along a line of points, m. strength is the stress that the throat resists in any
    direction, Pa. pieces cuts each weld for the instantaneous center, 20 unless given."""
    stiffness: InputConnection_stiffness
    strength: float  # Pa
    curve: InputConnection_curve
    pieces: int
    base: list[InputConnection_welds_base]

class InputConnection_group_plateRequired(TypedDict):
    thickness: float  # m
    crushing: float  # Pa
    tearing: float  # Pa
    loaded: bool

class InputConnection_group_plate(InputConnection_group_plateRequired, total=False):
    """Plate that the bolts push, by its size around the origin or its outline, m. It resists
    crushing, Pa, over the diameter, and tearing, Pa, over the clear distance in front of each
    hole; the least governs. tearing covers both sides of the strip: twice the shear stress.
    loaded says whether the actions act on this plate, or it is the one that holds the group: it
    changes the direction of the push."""
    size: list[float]  # m
    outline: list[list[float]]  # m
    slot: InputConnection_slot

class InputConnection_groupRequired(TypedDict):
    id: str
    method: Literal['elastic', 'instantaneous_center']

class InputConnection_group(InputConnection_groupRequired, total=False):
    """Bolts and welds that join two rigid parts. elastic shares any action by stiffness and compares
    each connector with its strength; stiffness is needed when there are bolts and welds, or bolts
    of several diameters. instantaneous_center takes the curve of each connector and only actions
    in the plane. Other pieces can send their forces to the group, in its axes."""
    bolts: list[InputConnection_bolts]
    welds: list[InputConnection_welds]
    plates: list[InputConnection_group_plate]
    actions: list[InputConnection_action]

class InputConnection_plateRequired(TypedDict):
    thickness: float  # m

class InputConnection_plate(InputConnection_plateRequired, total=False):
    """Flat plate by its size [x, y] around the origin, or by the corners of its outline in order, m."""
    size: list[float]  # m
    outline: list[list[float]]  # m

class InputConnection_frictionRequired(TypedDict):
    coefficient: float

class InputConnection_friction(InputConnection_frictionRequired, total=False):
    """Friction between the plate and its support: the shear that it resists is coefficient times the
    compression, and at most stress, Pa, over the area in contact. It takes the shear before lugs
    and anchors."""
    stress: float  # Pa

class InputConnection_edge_lawRequired(TypedDict):
    coefficient: float
    distance_exponent: float

class InputConnection_edge_law(InputConnection_edge_lawRequired, total=False):
    """Strength against a force toward an edge, far from corners and in a thick block: coefficient ×
    strength^strength_exponent × distance^distance_exponent × length^length_exponent ×
    diameter^diameter_exponent. The last two exponents are 0 unless given. coefficient goes with
    forces in N, lengths in m, and stresses in Pa, whatever the units of the document: one for mm
    and MPa, with an exponent s of the strength and exponents of lengths that add up to e, is
    10^(3e − 6s) times larger here."""
    length_exponent: float
    diameter_exponent: float

class InputConnection_shear_breakoutRequired(TypedDict):
    laws: list[InputConnection_edge_law]
    spread: float
    edge_factor: float
    thickness_exponent: float
    parallel_factor: float
    cracking_factor: float
    factor: float
    narrow: bool

class InputConnection_shear_breakout(InputConnection_shear_breakoutRequired, total=False):
    """Edge of the concrete that a shear breaks. The least of laws is the strength of one anchor. Its
    body spreads spread times the distance to the edge, to both sides and down; the real area over
    the whole one multiplies the strength, and so do edge_factor, for a corner that touches the
    anchor and 1 where the body ends; (spread × distance / thickness)^thickness_exponent in a thin
    block; the factor of the eccentricity, 1/(1 + e/(spread × distance)); cracking_factor; and
    factor, with everything else. A force along the edge counts divided by parallel_factor. rows
    says which anchors break an edge, and lugs do not take it: each row, with its shear and that
    of the anchors in front of it, or only the nearest one with all the shear. narrow, with both
    corners and the bottom inside the body, takes the least distance whose body reaches the
    farthest of them and the next anchor. length and diameter are those of the anchor, m, for the
    laws that use them."""
    rows: Literal['each', 'nearest']
    length: float  # m
    diameter: float  # m

class InputConnection_lugRequired(TypedDict):
    direction: list[float]
    width: float  # m
    thickness: float  # m
    top: float  # m
    depth: float  # m
    share: float

class InputConnection_lug(InputConnection_lugRequired, total=False):
    """Shear lug: a flat plate under the base plate, centered at at, the origin unless given.
    direction goes across its face, whose size is width, m, and it takes share of the shear in
    that direction that friction leaves. The concrete presses from top to depth under the plate,
    m, and at most over bearing_depth; the couple of that push goes back to the plate.
    bearing_stress is what the concrete resists, Pa; stress and shear_stress, Pa, what the lug
    resists in plastic bending at the plate and in shear, with the exponent interaction for both
    at once, 1 unless given. breakout needs the concrete of the plate. group receives the force
    and the moment of the lug at its welds, with its origin at the center of the lug and the axes
    of the plate."""
    at: list[float]  # m
    bearing_depth: float  # m
    bearing_stress: float  # Pa
    stress: float  # Pa
    shear_stress: float  # Pa
    interaction: float
    breakout: InputConnection_shear_breakout
    group: str

class InputConnection_concreteRequired(TypedDict):
    thickness: float  # m
    strength: float  # Pa
    strength_exponent: float

class InputConnection_concrete(InputConnection_concreteRequired, total=False):
    """Block of concrete under a base plate, by its size [x, y] around the origin or by its outline
    in the axes of the plate, m. strength is that in compression, Pa, and strength_exponent its
    power in the laws that tear concrete, 0.5 in most codes. The sides count from 0: each goes
    from its corner to the next one, and a block given by its size has them at the bottom, right,
    top, and left."""
    size: list[float]  # m
    outline: list[list[float]]  # m

class InputConnection_anchorage_tension_breakoutRequired(TypedDict):
    coefficient: float
    depth_exponent: float
    spread: float
    edge_factor: float
    cracking_factor: float
    factor: float
    narrow: bool

class InputConnection_anchorage_tension_breakout(InputConnection_anchorage_tension_breakoutRequired, total=False):
    """Cone of concrete that tension tears out. One anchor resists coefficient ×
    strength^strength_exponent × depth^depth_exponent, N, over a square that goes spread × depth
    to each side. The real area over that one multiplies it, and so do edge_factor, for an edge
    that touches the anchor and 1 where the cone ends; the factor of the eccentricity, 1/(1 +
    e/(spread × depth)) along x and along y; cracking_factor; and factor, with everything else. An
    edge nearer than splitting_distance, m, reduces the strength in proportion. narrow, with three
    or more edges inside the cone, takes the least depth whose cone reaches the farthest of them
    and the next anchor. coefficient goes with forces in N, lengths in m, and stresses in Pa,
    whatever the units of the document: one for mm and MPa, with an exponent s of the strength and
    exponents of lengths that add up to e, is 10^(3e − 6s) times larger here."""
    splitting_distance: float  # m

class InputConnection_anchorage_pullout(TypedDict, total=False):
    """Slip or bearing of each anchor: its strength, N, or bearing_area, m², times the strength of
    the concrete, coefficient, cracking_factor, and factor, the four of them."""
    strength: float  # N
    bearing_area: float  # m²
    coefficient: float
    cracking_factor: float
    factor: float

class InputConnection_anchorage_side_blowoutRequired(TypedDict):
    bearing_area: float  # m²
    coefficient: float
    distance_exponent: float
    area_exponent: float
    spread: float
    edge_factor: float
    clipped: bool
    cracking_factor: float
    factor: float

class InputConnection_anchorage_side_blowout(InputConnection_anchorage_side_blowoutRequired, total=False):
    """Side of the concrete that deep heads burst. One anchor resists coefficient ×
    strength^strength_exponent × distance^distance_exponent × bearing_area^area_exponent, N, over
    a square on the side that goes spread × distance around it. Along the side the squares of a
    group join; with clipped, corners, the surface, and the bottom also cut them. edge_factor is
    that of a corner that touches the anchor, 1 where the square ends. It is compared where depth
    passes depth_ratio times the distance, everywhere unless given. coefficient goes with forces
    in N, lengths in m, and stresses in Pa, whatever the units of the document: one for mm and
    MPa, with an exponent s of the strength and exponents of lengths that add up to e, is 10^(3e −
    6s) times larger here."""
    depth_ratio: float

class InputConnection_anchorage_bondRequired(TypedDict):
    stress: float  # Pa
    diameter: float  # m
    distance: float  # m
    edge_factor: float
    factor: float

class InputConnection_anchorage_bond(InputConnection_anchorage_bondRequired, total=False):
    """Bond of glued anchors: stress, Pa, over π × diameter × depth, on a square that goes distance
    to each side, m, with the area, the edges, the eccentricity, and the splitting of
    tension_breakout."""
    splitting_distance: float  # m

class InputConnection_anchorage_pryout(TypedDict):
    """Cone behind the anchors in shear: coefficient times what tension_breakout and bond give for
    the anchors with shear and its eccentricity, without their factor, times this factor. It needs
    one of both."""
    coefficient: float
    factor: float

class InputConnection_anchorage_interactionRequired(TypedDict):
    exponent: float
    limit: float
    steel: bool

class InputConnection_anchorage_interaction(InputConnection_anchorage_interactionRequired, total=False):
    """Largest share of a strength in tension and in shear at once: (tension^exponent +
    shear^exponent) / limit, to the power 1/exponent. steel says whether the steel of the anchors
    counts with the concrete. It is not compared when one share is up to ignored, 0 unless given."""
    ignored: float

class InputConnection_anchorage_reinforcement_tensionRequired(TypedDict):
    strength: float  # N

class InputConnection_anchorage_reinforcement_tension(InputConnection_anchorage_reinforcement_tensionRequired, total=False):
    """In place of the cone. Without places, strength is that of the bars of each anchor, N. With
    grid or points, it is that of one bar, and each anchor divides its tension in equal parts
    among the bars within reach of it, m."""
    grid: InputConnection_grid
    points: list[list[float]]  # m
    reach: float  # m

class InputConnection_anchorage_reinforcement_shearRequired(TypedDict):
    direction: list[float]
    strength: float  # N
    offset: float  # m

class InputConnection_anchorage_reinforcement_shear(InputConnection_anchorage_reinforcement_shearRequired, total=False):
    """Bars that take the shear in one direction in place of the edge. With count, strength is that
    of one bar, N, and all the anchors share them; without it, that of the bars of each anchor.
    offset is the distance from the shear down to the bars, m, 0 if they touch the anchors at the
    surface; it multiplies their force by 1 + offset/arm, where arm goes from the bars to the
    compression that balances it, m."""
    count: int
    arm: float  # m

class InputConnection_anchorage_reinforcement(TypedDict, total=False):
    """Bars that take the load of the anchors in place of the concrete that would tear. Their
    strength is the lesser of their yield and of what the concrete at both sides of the crack
    holds, with every factor. With tension, tension_breakout is not compared: it only serves
    pryout. shear takes the part of the shear in its directions, square or opposite to one
    another, and leaves the rest to shear_breakout."""
    # In place of the cone. Without places, strength is that of the bars of each anchor, N. With
    # grid or points, it is that of one bar, and each anchor divides its tension in equal parts
    # among the bars within reach of it, m.
    tension: InputConnection_anchorage_reinforcement_tension
    shear: list[InputConnection_anchorage_reinforcement_shear]

class InputConnection_anchorageRequired(TypedDict):
    depth: float  # m

class InputConnection_anchorage(InputConnection_anchorageRequired, total=False):
    """Anchors in concrete, all with the same depth to what bears on it, m. Only the limits given are
    compared. Each one takes the anchors with force, in groups whose bodies overlap, with exact
    areas and the eccentricity of their real forces."""
    # Cone of concrete that tension tears out. One anchor resists coefficient ×
    # strength^strength_exponent × depth^depth_exponent, N, over a square that goes spread × depth
    # to each side. The real area over that one multiplies it, and so do edge_factor, for an edge
    # that touches the anchor and 1 where the cone ends; the factor of the eccentricity, 1/(1 +
    # e/(spread × depth)) along x and along y; cracking_factor; and factor, with everything else. An
    # edge nearer than splitting_distance, m, reduces the strength in proportion. narrow, with three
    # or more edges inside the cone, takes the least depth whose cone reaches the farthest of them
    # and the next anchor. coefficient goes with forces in N, lengths in m, and stresses in Pa,
    # whatever the units of the document: one for mm and MPa, with an exponent s of the strength and
    # exponents of lengths that add up to e, is 10^(3e − 6s) times larger here.
    tension_breakout: InputConnection_anchorage_tension_breakout
    # Slip or bearing of each anchor: its strength, N, or bearing_area, m², times the strength of
    # the concrete, coefficient, cracking_factor, and factor, the four of them.
    pullout: InputConnection_anchorage_pullout
    # Side of the concrete that deep heads burst. One anchor resists coefficient ×
    # strength^strength_exponent × distance^distance_exponent × bearing_area^area_exponent, N, over
    # a square on the side that goes spread × distance around it. Along the side the squares of a
    # group join; with clipped, corners, the surface, and the bottom also cut them. edge_factor is
    # that of a corner that touches the anchor, 1 where the square ends. It is compared where depth
    # passes depth_ratio times the distance, everywhere unless given. coefficient goes with forces
    # in N, lengths in m, and stresses in Pa, whatever the units of the document: one for mm and
    # MPa, with an exponent s of the strength and exponents of lengths that add up to e, is 10^(3e −
    # 6s) times larger here.
    side_blowout: InputConnection_anchorage_side_blowout
    # Bond of glued anchors: stress, Pa, over π × diameter × depth, on a square that goes distance
    # to each side, m, with the area, the edges, the eccentricity, and the splitting of
    # tension_breakout.
    bond: InputConnection_anchorage_bond
    shear_breakout: InputConnection_shear_breakout
    # Cone behind the anchors in shear: coefficient times what tension_breakout and bond give for
    # the anchors with shear and its eccentricity, without their factor, times this factor. It needs
    # one of both.
    pryout: InputConnection_anchorage_pryout
    # Largest share of a strength in tension and in shear at once: (tension^exponent +
    # shear^exponent) / limit, to the power 1/exponent. steel says whether the steel of the anchors
    # counts with the concrete. It is not compared when one share is up to ignored, 0 unless given.
    interaction: InputConnection_anchorage_interaction
    # Bars that take the load of the anchors in place of the concrete that would tear. Their
    # strength is the lesser of their yield and of what the concrete at both sides of the crack
    # holds, with every factor. With tension, tension_breakout is not compared: it only serves
    # pryout. shear takes the part of the shear in its directions, square or opposite to one
    # another, and leaves the rest to shear_breakout.
    reinforcement: InputConnection_anchorage_reinforcement

class InputConnection_anchors_shear_bending(TypedDict):
    """Bending of the rod by a gap or a welded washer: shear × arm / restraint, where arm is the
    distance between both sections, m, and restraint 1 for a rod free to turn at the plate and 2
    for one held at both ends. moment is what the rod resists alone, N·m."""
    arm: float  # m
    restraint: float
    moment: float  # N·m

class InputConnection_anchors_shearRequired(TypedDict):
    strength: float  # N

class InputConnection_anchors_shear(InputConnection_anchors_shearRequired, total=False):
    """Shear of each anchor, which needs its strength in tension too, N. ((tension + bending)^e +
    shear^e)^(1/e) of their parts is the utilization, where e is interaction, 1 unless given.
    Several sets share the shear by stiffness, N/m, which only counts against that of the others.
    washer_group is the group of the welds of one washer, with its origin at the anchor: it
    receives the largest shear of the set. A set without shear takes none."""
    stiffness: float  # N/m
    interaction: float
    # Bending of the rod by a gap or a welded washer: shear × arm / restraint, where arm is the
    # distance between both sections, m, and restraint 1 for a rod free to turn at the plate and 2
    # for one held at both ends. moment is what the rod resists alone, N·m.
    bending: InputConnection_anchors_shear_bending
    washer_group: str

class InputConnection_anchors_pryingRequired(TypedDict):
    arm: float  # m
    overhang: float  # m

class InputConnection_anchors_prying(InputConnection_anchors_pryingRequired, total=False):
    """Plate that each anchor bends, as half a T-stub with the thickness of the plate and
    bending.stress: from the line that holds the plate to the anchor, arm, and from it to the edge
    that presses, overhang, m. lengths are those that yield at both lines, m; without them, yield
    lines give them for a long plate. The anchor takes its tension and the prying in every limit."""
    lengths: list[float]  # m

class InputConnection_anchorsRequired(TypedDict):
    stiffness: float  # N/m

class InputConnection_anchors(InputConnection_anchorsRequired, total=False):
    """Equal anchors, which only pull: stiffness, N/m, as E A / L, and the tension that each one
    resists, N. The options shear and prying add their limits."""
    grid: InputConnection_grid
    points: list[list[float]]  # m
    strength: float  # N
    # Shear of each anchor, which needs its strength in tension too, N. ((tension + bending)^e +
    # shear^e)^(1/e) of their parts is the utilization, where e is interaction, 1 unless given.
    # Several sets share the shear by stiffness, N/m, which only counts against that of the others.
    # washer_group is the group of the welds of one washer, with its origin at the anchor: it
    # receives the largest shear of the set. A set without shear takes none.
    shear: InputConnection_anchors_shear
    # Plate that each anchor bends, as half a T-stub with the thickness of the plate and
    # bending.stress: from the line that holds the plate to the anchor, arm, and from it to the edge
    # that presses, overhang, m. lengths are those that yield at both lines, m; without them, yield
    # lines give them for a long plate. The anchor takes its tension and the prying in every limit.
    prying: InputConnection_anchors_prying

class InputConnection_base_plate_bendingRequired(TypedDict):
    column: list[float]  # m

class InputConnection_base_plate_bending(InputConnection_base_plate_bendingRequired, total=False):
    """Bending of the plate at the four sides of a rectangle column, [x, y], m, around the origin.
    stress, Pa, compares it with the plastic moment of the plate. anchor_width is the width of
    plate that the anchors beyond a side bend, m; with stress and anchors without prying it is
    needed."""
    stress: float  # Pa
    anchor_width: float  # m

class InputConnection_base_plateRequired(TypedDict):
    id: str
    method: Literal['elastic', 'plastic']
    plate: InputConnection_plate
    modulus: float  # Pa/m

class InputConnection_base_plate(InputConnection_base_plateRequired, total=False):
    """Rigid plate that presses on a support and lifts from it, held by anchors. modulus is the
    pressure per displacement of the support, Pa/m, about E over its depth, and strength the
    pressure that it resists, Pa. elastic compares the elastic pressure and tensions with their
    strengths; plastic, the action with the load at which support and anchors yield, and needs all
    the strengths. Compression is negative. Its actions have the z force and the x and y moments;
    with friction, lugs, or the shear of some anchors, also the shear at the underside of the
    plate; and with that of anchors, the moment about z. Friction takes the shear first, then each
    lug its share, and the anchors the rest. concrete is needed by anchorage and by the breakout
    of lugs. With any of them, or with prying, all_limits lists each of their limits."""
    actions: list[InputConnection_action]
    strength: float  # Pa
    anchors: list[InputConnection_anchors]
    # Bending of the plate at the four sides of a rectangle column, [x, y], m, around the origin.
    # stress, Pa, compares it with the plastic moment of the plate. anchor_width is the width of
    # plate that the anchors beyond a side bend, m; with stress and anchors without prying it is
    # needed.
    bending: InputConnection_base_plate_bending
    friction: InputConnection_friction
    lugs: list[InputConnection_lug]
    concrete: InputConnection_concrete
    anchorage: InputConnection_anchorage

class InputConnection_tee_stiffness(TypedDict):
    """Modulus of the flange, Pa, and axial stiffness of the bolt, N/m. It adds the elastic prying."""
    modulus: float  # Pa
    bolt: float  # N/m

class InputConnection_teeRequired(TypedDict):
    id: str
    arm: float  # m
    overhang: float  # m
    lengths: list[float]  # m
    thickness: float  # m
    stress: float  # Pa
    bolt: float  # N

class InputConnection_tee(InputConnection_teeRequired, total=False):
    """Half of a T-stub for one bolt, with prying: from the yield line at the stem to the bolt, arm,
    and from it to the edge that presses, overhang, m. lengths are those of flange that yield at
    the stem and at the bolt line, m, less the hole if it counts. stress is that of the flange,
    Pa, and bolt the strength of the bolt, N. Each force is that of one bolt."""
    actions: list[InputConnection_pull]
    # Modulus of the flange, Pa, and axial stiffness of the bolt, N/m. It adds the elastic prying.
    stiffness: InputConnection_tee_stiffness

class InputConnection_held_boltRequired(TypedDict):
    id: str
    arm: float  # m
    edge: float  # m
    backed: bool
    thickness: float  # m
    stress: float  # Pa

class InputConnection_held_bolt(InputConnection_held_boltRequired, total=False):
    """Plate that a bolt pulls between a line that holds it, at a distance arm, and a free edge, m,
    by yield lines. backed says whether a support behind the plate stops its edge."""
    actions: list[InputConnection_pull]

class InputConnection_turnRequired(TypedDict):
    id: str
    moment: float  # N·m

class InputConnection_turn(InputConnection_turnRequired, total=False):
    """Moment, N·m, and axial force of the beam, N, tension positive, which needs axis in the piece
    and adds axial·axis to the moment about the compression flange. It cannot pull both flanges.
    Only with axial can the moment be negative: then it presses these rows."""
    axial: float  # N

class InputConnection_end_plate_stiffenerRequired(TypedDict):
    end: float  # m

class InputConnection_end_plate_stiffener(InputConnection_end_plate_stiffenerRequired, total=False):
    """Plate in line with the web, from the tension flange to the end plate and up to its free edge,
    at the height end, m. It holds the end plate there as the web does inside. beyond has the
    heights of more rows above outer, from the top one down, m."""
    beyond: list[float]  # m

class InputConnection_end_plateRequired(TypedDict):
    id: str
    width: float  # m
    gage: float  # m
    flange: list[float]  # m
    inner: list[float]  # m
    thickness: float  # m
    stress: float  # Pa

class InputConnection_end_plate(InputConnection_end_plateRequired, total=False):
    """End plate of a beam with two columns of bolts, gage apart, by yield lines. Heights go from the
    center of the compression flange, m: flange, the inner and outer faces of the tension flange;
    outer, a row outside it; and inner, the rows inside from the flange down. axis is the height
    of the axis of the beam, where the axial force of the actions acts. Only the plate is
    compared: its bolts go in tees or joints."""
    actions: list[InputConnection_turn]
    outer: float  # m
    # Plate in line with the web, from the tension flange to the end plate and up to its free edge,
    # at the height end, m. It holds the end plate there as the web does inside. beyond has the
    # heights of more rows above outer, from the top one down, m.
    stiffener: InputConnection_end_plate_stiffener
    axis: float  # m

class InputConnection_face_loadRequired(TypedDict):
    id: str

class InputConnection_face_load(InputConnection_face_loadRequired, total=False):
    """Force normal to the face, N, and moments along and across the tube, N·m. chord_stress is that
    of the tube over what it resists, tension positive."""
    force: float  # N
    moments: list[float]  # N·m
    chord_stress: float

class InputConnection_tube_faceRequired(TypedDict):
    id: str
    width: float  # m
    patch: list[float]  # m
    thickness: float  # m
    stress: float  # Pa

class InputConnection_tube_face(InputConnection_tube_faceRequired, total=False):
    """Face of a rectangular tube, by yield lines. width is that between the lines at its walls,
    patch the size of what is welded to it across and along the tube, 0 for the thickness of a
    plate, and offset the distance between their middles, m. The parts of the three strengths add
    up, which is safe. Near the full width, punching, branch, and side_walls govern: give them
    too. face_width is the whole width of the face for them and for chord, width plus thickness
    unless given. side_walls are the two webs of the tube under the force and the moment along it."""
    actions: list[InputConnection_face_load]
    offset: float  # m
    face_width: float  # m
    chord: InputConnection_chord
    punching: InputConnection_punching
    branch: InputConnection_branch_walls
    side_walls: InputConnection_web

class InputConnection_corners(TypedDict):
    """Places of its nodes, from 0, in order."""
    corners: list[int]

class InputConnection_side(TypedDict):
    """Places of its two nodes, from 0."""
    corners: list[int]

class InputConnection_yield_lineRequired(TypedDict):
    id: str
    nodes: list[list[float]]  # [m, m, 1]
    pieces: list[InputConnection_corners]
    thickness: float  # m
    stress: float  # Pa

class InputConnection_yield_line(InputConnection_yield_lineRequired, total=False):
    """Mechanism of flat pieces, for a plate that the other lists do not have. nodes are [x, y,
    lift], where lift is the movement for a unit movement of the force; every side that two pieces
    share is a hinge, and so is each side of fixed. The strength is that of this mechanism:
    another one can be weaker."""
    actions: list[InputConnection_pull]
    fixed: list[InputConnection_side]

class InputConnection_holesRequired(TypedDict):
    hole: float  # m

class InputConnection_holes(InputConnection_holesRequired, total=False):
    """Equal holes, with any allowance in their diameter, m."""
    grid: InputConnection_grid
    points: list[list[float]]  # m
    slot: InputConnection_slot

class InputConnection_block_shearRequired(TypedDict):
    id: str
    plate: InputConnection_plate
    direction: list[float]
    tension: float  # Pa
    shear_net: float  # Pa
    shear_gross: float  # Pa

class InputConnection_block_shear(InputConnection_block_shearRequired, total=False):
    """Part of a plate that tears out with its bolts, which push along direction, toward the loaded
    edge, or with its welds. The least of all the blocks governs. tension and shear_net are
    stresses on the net areas and shear_gross on the gross one, Pa; the least shear counts. Gaps
    between lines of bolts go from 0 at the right side, looking along direction; those in attached
    cannot tear, as where a flange meets its web. weld_ends are the inner ends of welds along the
    force, m, in place of holes: the plate tears between them and shears from there to the edge."""
    holes: list[InputConnection_holes]
    actions: list[InputConnection_pull]
    attached: list[int]
    weld_ends: list[list[float]]  # m

class InputConnection_whitmore_section_net(TypedDict):
    """The same width without the holes of the last row, m, and what it resists, Pa."""
    hole: float  # m
    stress: float  # Pa

class InputConnection_whitmore_section_buckling_edges(TypedDict):
    """Edge that holds the plate."""
    ends: list[list[float]]  # m

class InputConnection_whitmore_section_bucklingRequired(TypedDict):
    factor: float
    modulus: float  # Pa
    stress: float  # Pa
    rule: InputConnection_buckling_rule

class InputConnection_whitmore_section_buckling(InputConnection_whitmore_section_bucklingRequired, total=False):
    """Strip of plate as wide as the section that a push buckles, over the free length along
    direction up to the edges that hold it: that of the middle, or the mean of the middle and both
    ends, or length, m, in their place. factor is the buckling length over the free one."""
    edges: list[InputConnection_whitmore_section_buckling_edges]
    lengths: Literal['mean', 'middle']
    length: float  # m

class InputConnection_whitmore_sectionRequired(TypedDict):
    id: str
    plate: InputConnection_plate
    points: list[list[float]]  # m
    direction: list[float]
    angle: float  # rad

class InputConnection_whitmore_section(InputConnection_whitmore_sectionRequired, total=False):
    """Width of plate that works at the end of a joint. points are bolts or ends of welds, direction
    goes from the first row to the last, and angle is the spread at each side, rad. stress is what
    the plate resists there, Pa. A push, negative, needs buckling."""
    stress: float  # Pa
    actions: list[InputConnection_axial]
    # The same width without the holes of the last row, m, and what it resists, Pa.
    net: InputConnection_whitmore_section_net
    # Strip of plate as wide as the section that a push buckles, over the free length along
    # direction up to the edges that hold it: that of the middle, or the mean of the middle and both
    # ends, or length, m, in their place. factor is the buckling length over the free one.
    buckling: InputConnection_whitmore_section_buckling

class InputConnection_brace_forceRequired(TypedDict):
    id: str
    force: float  # N

class InputConnection_brace_force(InputConnection_brace_forceRequired, total=False):
    """Force of the brace, N, tension positive. shift is a vertical force moved from the joint with
    the beam to that with the column, N; it leaves a moment in the first one. beam_shear and
    beam_axial are what the beam itself brings to the column, N: down, and tension positive."""
    shift: float  # N
    beam_shear: float  # N
    beam_axial: float  # N

class InputConnection_gussetRequired(TypedDict):
    id: str
    beam: float  # m
    column: float  # m
    along_beam: float  # m
    along_column: float  # m
    angle: float  # rad

class InputConnection_gusset(InputConnection_gussetRequired, total=False):
    """Gusset plate of a brace between a beam and a column, by uniform forces. beam and column are
    half their depths, 0 at the web of a column; along_beam goes from the column face to the
    center of the joint with the beam, and along_column from the beam flange to that with the
    column, m. angle is that of the brace from the vertical, rad. x goes away from the column and
    y up, from where the axes meet. The groups receive the forces of their joints in these axes.
    end_group joins the beam to the column. beam_face and column_face compare the edges of the
    plate, and beam_web and column_web the members behind them, with the length of each joint as
    bearing: index 0 and 1 in the limits."""
    actions: list[InputConnection_brace_force]
    beam_group: str
    column_group: str
    end_group: str
    beam_face: InputConnection_face
    column_face: InputConnection_face
    beam_web: InputConnection_web
    column_web: InputConnection_web

class InputConnection_member_endRequired(TypedDict):
    id: str

class InputConnection_member_end(InputConnection_member_endRequired, total=False):
    """Forces of the member at the joint, about its centroid: tension positive, N, and a moment that
    pulls the top flange positive, N·m."""
    axial: float  # N
    shear: float  # N
    moment: float  # N·m

class InputConnection_splice_section(TypedDict):
    """Total depth, widths and thicknesses of the top and the bottom flange, and thickness of the
    web, m."""
    depth: float  # m
    widths: list[float]  # m
    flanges: list[float]  # m
    web: float  # m

class InputConnection_splice_contact(TypedDict):
    """Ends of the member that touch: the pressure that they resist, Pa, compared in the top flange,
    the bottom one, and the web, index 0 to 2. The plates only take the part share of each
    compression, and all the rest as without contact."""
    stress: float  # Pa
    share: float

class InputConnection_splice_sendsRequired(TypedDict):
    part: Literal['top', 'bottom', 'web']
    to: list[str]

class InputConnection_splice_sends(InputConnection_splice_sendsRequired, total=False):
    """Force that the piece gives to others, by their id, instead of writing it again in their
    actions. It joins them after their own actions, with the id of this one, and piece and part
    say in the results where it came from. Its axial force pulls along x, or across the piece in
    tees, held_bolts, yield_lines, web_forces, and tube_faces; its shear and its moment go as in
    splices. What a piece does not take is its left_out."""
    # That multiplies the force; −1 turns it round. 1 unless given.
    factor: float

class InputConnection_spliceRequired(TypedDict):
    id: str
    # Total depth, widths and thicknesses of the top and the bottom flange, and thickness of the
    # web, m.
    section: InputConnection_splice_section
    sharing: Literal['elastic', 'flanges']

class InputConnection_splice(InputConnection_spliceRequired, total=False):
    """Splice of a flanged member. sharing divides the axial force and the moment: elastic, by area
    and inertia; flanges, only between them. flange_strengths are what the plates of the top and
    the bottom flange resist, N. web_group is the group of the web at one side; its origin is the
    joint at the center of the web, with x away from the joint and y up. top_plates and
    bottom_plates are the areas of plates side by side, m², that divide the force of each flange."""
    actions: list[InputConnection_splice_load]
    flange_strengths: list[float]  # N
    web_group: str
    top_plates: list[float]  # m²
    bottom_plates: list[float]  # m²
    # Ends of the member that touch: the pressure that they resist, Pa, compared in the top flange,
    # the bottom one, and the web, index 0 to 2. The plates only take the part share of each
    # compression, and all the rest as without contact.
    contact: InputConnection_splice_contact
    sends: list[InputConnection_splice_sends]
    # Whether the flanges also take the forces out of the plane of the web. Their shears balance the
    # shear and the torsion, and they share the moment by their inertias; the web takes none. Send
    # top and bottom to a group and a section, seen from above: x away from the joint and y along
    # −z.
    lateral: bool

class InputConnection_plate_sectionRequired(TypedDict):
    at: list[float]  # m
    height: float  # m
    thickness: float  # m

class InputConnection_plate_section(InputConnection_plate_sectionRequired, total=False):
    """Section of the plate across x, with its center, m. normal_stress and shear_stress, Pa, are
    what it resists, compared with the elastic stress at its edges and the mean shear. interaction
    is the exponent of both parts, 1 unless given, which adds them. net goes without its holes,
    and buckling with the plate beside it; their heights go from the center."""
    normal_stress: float  # Pa
    shear_stress: float  # Pa
    interaction: float
    net: InputConnection_net_section
    buckling: InputConnection_plate_buckling

class InputConnection_beam_force(TypedDict):
    """Force of the beam on its connection, N: x goes from the support into the beam and y up, so
    gravity gives a negative y."""
    id: str
    force: list[float]  # N

class InputConnection_shear_plate_throughRequired(TypedDict):
    faces: list[float]  # m

class InputConnection_shear_plate_through(InputConnection_shear_plate_throughRequired, total=False):
    """Plate that crosses a tube and is welded to two of its faces, at these x: the near one and the
    far one, m. The walls turn, so each face takes only a force: the shear and its distance make a
    couple between both, and the near one takes the axial force. groups are those of each face."""
    groups: list[str]

class InputConnection_shear_plateRequired(TypedDict):
    id: str
    hinge: list[float]  # m

class InputConnection_shear_plate(InputConnection_shear_plateRequired, total=False):
    """Shear connection with a plate. hinge is the point without moment, m, which each code sets. The
    groups, as the welds at the support and the bolts at the web, take the force through that
    point, in the same axes."""
    actions: list[InputConnection_beam_force]
    groups: list[str]
    sections: list[InputConnection_plate_section]
    # Plate that crosses a tube and is welded to two of its faces, at these x: the near one and the
    # far one, m. The walls turn, so each face takes only a force: the shear and its distance make a
    # couple between both, and the near one takes the axial force. groups are those of each face.
    through: InputConnection_shear_plate_through

class InputConnection_double_angleRequired(TypedDict):
    id: str
    web_group: str
    support_group: str

class InputConnection_double_angle(InputConnection_double_angleRequired, total=False):
    """Shear connection with two angles and its hinge at the support. web_group joins both to the web
    of the beam, with x from the face of the support; support_group is that of one leg, with x
    from the web along the support. The beam pulls at height, m, in the same y."""
    actions: list[InputConnection_beam_force]
    height: float  # m

class InputConnection_beam_momentsRequired(TypedDict):
    id: str
    moments: list[float]  # N·m

class InputConnection_beam_moments(InputConnection_beam_momentsRequired, total=False):
    """Moments of the beams at both sides, N·m, positive when they turn the joint the same way, and
    shear of the column, N, against that of the flanges."""
    column_shear: float  # N

class InputConnection_doubler_side_weld(TypedDict):
    """Along each column flange."""
    throat: float  # m
    strength: float  # Pa

class InputConnection_doubler_end_weld(TypedDict):
    """Across the column, at the top and at the bottom of the plate."""
    throat: float  # m
    strength: float  # Pa

class InputConnection_doublerRequired(TypedDict):
    thickness: float  # m
    yield_stress: float  # Pa

class InputConnection_doubler(InputConnection_doublerRequired, total=False):
    """Doubler plate of a panel, welded along its four edges: thickness, m, and shear stress at
    yield, Pa. Its width between welds, m, and its shear modulus, Pa, are those of the panel
    unless given. It has the strain of the web, so each one takes shear by its shear modulus and
    area until it yields. Along the four edges goes the same force per length, its shear over its
    width, which one line of weld resists with its throat, m, and strength on it, Pa. With
    develop, the welds resist the yield of the plate instead."""
    width: float  # m
    shear_modulus: float  # Pa
    # Along each column flange.
    side_weld: InputConnection_doubler_side_weld
    # Across the column, at the top and at the bottom of the plate.
    end_weld: InputConnection_doubler_end_weld
    develop: bool

class InputConnection_panel_corner(TypedDict):
    """One of the four corners of the frame around the panel: N·m/rad and N·m."""
    stiffness: float  # N·m/rad
    moment: float  # N·m

class InputConnection_panelRequired(TypedDict):
    id: str
    width: float  # m
    height: float  # m
    thickness: float  # m
    shear_modulus: float  # Pa
    yield_stress: float  # Pa

class InputConnection_panel(InputConnection_panelRequired, total=False):
    """Web of a column between the flanges of its beams: width along the beams, height between the
    centers of their flanges, and thickness, m; shear modulus and shear stress at yield, Pa.
    thickness has the doubler plates in it, unless doublers gives them: then it is that of the web
    alone, and each plate takes its part of the shear."""
    actions: list[InputConnection_beam_moments]
    # One of the four corners of the frame around the panel: N·m/rad and N·m.
    corner: InputConnection_panel_corner
    # beam_hinges at both sides, the first one with gravity and the second one against it. Their
    # moments at the face, under the action with the same id, add to moments.
    beams: list[str]
    doublers: list[InputConnection_doubler]

class InputConnection_spring(TypedDict, total=False):
    """Force against deformation: stiffness, N/m, up to strength, N; or points [deformation, force]
    from the origin. It breaks at capacity, m; without it, it yields without end."""
    stiffness: float  # N/m
    strength: float  # N
    points: list[list[float]]  # [m, N]
    capacity: float  # m
    part: InputConnection_part

class InputConnection_component(TypedDict, total=False):
    """Component of a row, as a spring, or several of them side by side in parallel, in place of the
    other fields. part goes in place of stiffness and strength, with its geometry."""
    stiffness: float  # N/m
    strength: float  # N
    points: list[list[float]]  # [m, N]
    capacity: float  # m
    parallel: list[InputConnection_spring]
    part: InputConnection_part

class InputConnection_joint_row(TypedDict):
    """Components in series at a height from the axis of the member, m. side is the way in which the
    row works."""
    height: float  # m
    side: Literal['tension', 'compression']
    components: list[InputConnection_component]

class InputConnection_row_group(TypedDict):
    """Rows, from 0, that cannot pass a strength together, N. The one farthest from the compression
    takes its part first."""
    rows: list[int]
    strength: float  # N

class InputConnection_joint_loadRequired(TypedDict):
    id: str

class InputConnection_joint_load(InputConnection_joint_loadRequired, total=False):
    """Moment, N·m, positive when it pulls the rows above, and axial force, N, tension positive."""
    moment: float  # N·m
    axial: float  # N
    # For the part panel of the rows, in place of its shear_ratio. With a beam at each side of the
    # column it is 1 − M₂/M₁, with M₂ the moment of the other one and both positive when they pull
    # the top. Below zero the other beam turns the panel back: the strength of the panel still
    # counts, and its deformation goes off the rotation.
    shear_ratio: float

class InputConnection_jointRequired(TypedDict):
    id: str
    rows: list[InputConnection_joint_row]

class InputConnection_joint(InputConnection_jointRequired, total=False):
    """Joint of a member by components: rows of springs between two rigid faces. rotations, rad, asks
    for the moment at each of them, with the axial force of each action and toward its moment."""
    actions: list[InputConnection_joint_load]
    row_groups: list[InputConnection_row_group]
    rotations: list[float]  # rad
    # Whether each action also has its secant_stiffness; false unless given.
    secant: bool

class InputConnections(TypedDict, total=False):
    """Experimental. Pieces of steel connections and base plates, SI, each with its own actions. The
    structural model, cases, and combinations must be empty. An ID names one piece in all the
    lists. Strengths, curves, and stresses go with every factor of the code: the engine knows
    none."""
    groups: list[InputConnection_group]
    base_plates: list[InputConnection_base_plate]
    tees: list[InputConnection_tee]
    held_bolts: list[InputConnection_held_bolt]
    end_plates: list[InputConnection_end_plate]
    tube_faces: list[InputConnection_tube_face]
    yield_lines: list[InputConnection_yield_line]
    block_shears: list[InputConnection_block_shear]
    whitmore_sections: list[InputConnection_whitmore_section]
    gussets: list[InputConnection_gusset]
    splices: list[InputConnection_splice]
    shear_plates: list[InputConnection_shear_plate]
    double_angles: list[InputConnection_double_angle]
    panels: list[InputConnection_panel]
    joints: list[InputConnection_joint]
    # Whether every action also lists each limit with its demand and its strength, and not only the
    # one that governs; false unless given.
    all_limits: bool
    web_forces: list[InputConnection_web_force]
    column_flanges: list[InputConnection_column_flange]
    sections: list[InputConnection_member_section]
    ties: list[InputConnection_tie]
    tube_joints: list[InputConnection_tube_joint]
    beam_hinges: list[InputConnection_beam_hinge]
    column_beams: list[InputConnection_column_beam]
    round_joints: list[InputConnection_round_joint]
    layouts: list[InputConnection_layout]
    balances: list[InputConnection_balance]

class InputCable_nodeRequired(TypedDict):
    id: str
    position: list[float]  # m

class InputCable_node(InputCable_nodeRequired, total=False):
    """Joint of a net: its position, m, with z up, and the directions that a support holds, none
    unless given."""
    fixed: list[Literal['x', 'y', 'z']]

class InputCable_memberRequired(TypedDict):
    id: str
    kind: Literal['cable', 'bar', 'force']
    nodes: list[str]

class InputCable_member(InputCable_memberRequired, total=False):
    """Part between two nodes. A cable hangs in its exact curve; a bar stays straight; force keeps
    its force whatever its length, as a jack. ea is the axial stiffness, N. A cable or a bar has
    either its unstressed_length, m, or the force, N, positive in tension, that it has along its
    chord in the shape of reference with its weight; a bar without either has no force there. The
    shape of reference is the one given or, with form, the one found. force_density, N/m, is for
    the form of that name. weight is per unstressed length, N/m, toward -z. expansion is that of
    the temperature, 1/K. acts is only for bars, both unless given. The resistances, N, are
    compared with the greatest forces."""
    ea: float  # N
    unstressed_length: float  # m
    force: float  # N
    force_density: float  # N/m
    weight: float  # N/m
    expansion: float  # 1/K
    acts: Literal['both', 'tension', 'compression']
    tension_resistance: float  # N
    compression_resistance: float  # N

class InputCable_node_load(TypedDict):
    """Force on a node in global axes, N."""
    node: str
    force: list[float]  # N

class InputCable_member_load(TypedDict):
    """Load per unstressed length of a cable or a bar, in global axes, N/m. That of a bar goes to its
    ends."""
    member: str
    load: list[float]  # N/m

class InputCable_loadRequired(TypedDict):
    id: str

class InputCable_load(InputCable_loadRequired, total=False):
    """Loads that act together. They keep their direction."""
    nodes: list[InputCable_node_load]
    members: list[InputCable_member_load]

class InputCable_factored(TypedDict):
    """A load times a factor."""
    load: str
    factor: float

class InputCable_conditionRequired(TypedDict):
    member: str

class InputCable_condition(InputCable_conditionRequired, total=False):
    """What a member has in the shape sought: one of its length, m, its force, N, and its
    unstressed_length, m."""
    length: float  # m
    force: float  # N
    unstressed_length: float  # m

class InputCable_form_force_densityRequired(TypedDict):
    method: Literal['force_density']

class InputCable_form_force_density(InputCable_form_force_densityRequired, total=False):
    """Shape in equilibrium with the force_density of every member and loads on nodes. conditions
    change those densities as little as they can. The nodes are fixed or free in the three
    directions, and the position of the free ones is not used."""
    loads: list[InputCable_factored]
    conditions: list[InputCable_condition]

class InputCable_form_relaxationRequired(TypedDict):
    method: Literal['relaxation']

class InputCable_form_relaxation(InputCable_form_relaxationRequired, total=False):
    """Shape in equilibrium with loads on nodes, by dynamic relaxation from the positions given: the
    members with force keep it, and those with unstressed_length stretch."""
    loads: list[InputCable_factored]

class InputCable_settlement(TypedDict):
    """Displacement of a support from the shape of reference, m, in the directions that it holds."""
    node: str
    displacement: list[float]  # m

class InputCable_control_loadRequired(TypedDict):
    method: Literal['load']
    factors: list[float]

class InputCable_control_load(InputCable_control_loadRequired, total=False):
    """One equilibrium for each load factor, in order. Past a limit it goes to another stable shape.
    find_critical tells in which steps that happened, and costs tens of solutions for each."""
    find_critical: bool

class InputCable_control_displacementRequired(TypedDict):
    method: Literal['displacement']
    node: str
    axis: Literal['x', 'y', 'z']
    targets: list[float]  # m

class InputCable_control_displacement(InputCable_control_displacementRequired, total=False):
    """The load factor that holds a node at each of targets, m, along an axis. It starts from the
    equilibrium at start_factor, 0 unless given, which is the first point."""
    start_factor: float
    path_nodes: list[str]
    every_state: bool

class InputCable_control_arc_lengthRequired(TypedDict):
    method: Literal['arc_length']
    step: float  # m
    steps: int

class InputCable_control_arc_length(InputCable_control_arc_lengthRequired, total=False):
    """Follows the path through limits of load and displacement, and gives its critical points. step
    is the norm of the change of all the displacements, m; steps shrink where the path bends and
    grow up to max_step, step unless given. It starts from the equilibrium at start_factor, 0
    unless given, with the factor increasing, or decreasing with unloading, and ends out of
    load_range. branch_steps follows the path that crosses at the first bifurcation, to both
    sides."""
    max_step: float  # m
    start_factor: float
    unloading: bool
    load_range: list[float]
    branch_steps: int
    path_nodes: list[str]
    every_state: bool

class InputCable_caseRequired(TypedDict):
    id: str

class InputCable_case(InputCable_caseRequired, total=False):
    """Loads of a net and how they grow: constant, plus the load factor times variable. weight_factor
    multiplies the weight of the members and is needed if any has it; 0 leaves it out.
    temperature_change, K, is that of all the members from the shape of reference. Without control
    there is one equilibrium, with the load factor 1. path_nodes are the nodes whose displacement
    every point of a path gives; only the last point is complete, or all of them with every_state."""
    weight_factor: float
    constant: list[InputCable_factored]
    variable: list[InputCable_factored]
    temperature_change: float  # K
    settlements: list[InputCable_settlement]
    control: InputCable_control

class InputCable_netRequired(TypedDict):
    id: str
    nodes: list[InputCable_node]
    members: list[InputCable_member]

class InputCable_net(InputCable_netRequired, total=False):
    """Net of cables and bars with its own nodes. It needs cases, form, or both; with both, the cases
    start from the shape found, with the members cut for it."""
    loads: list[InputCable_load]
    form: InputCable_form
    cases: list[InputCable_case]

class InputCable_network(TypedDict):
    """Experimental. Nets of cables and bars in space with large displacements and small strains. The
    structural model, cases, and combinations must be empty."""
    networks: list[InputCable_net]

class InputLine_conductorRequired(TypedDict):
    id: str
    ea: float  # N
    weight: float  # N/m
    diameter: float  # m
    expansion: float  # 1/K

class InputLine_conductor(InputLine_conductorRequired, total=False):
    """Conductor or ground wire: ea, N; weight, N/m; diameter, m; expansion, 1/K. strength, N, is
    compared with the greatest tension at a support."""
    strength: float  # N

class InputLine_weatherRequired(TypedDict):
    id: str
    temperature: float  # K

class InputLine_weather(InputLine_weatherRequired, total=False):
    """Weather on a conductor: its temperature, °C or K, the same scale in all; the radial
    ice_thickness, m, and its ice_weight, N/m³; wind_pressure, Pa, across each span on the
    diameter with its ice, with the drag included, positive toward the left of who walks along the
    line; and permanent_strain since stringing, as of creep."""
    ice_thickness: float  # m
    ice_weight: float  # N/m³
    wind_pressure: float  # Pa
    permanent_strain: float

class InputLine_stringRequired(TypedDict):
    length: float  # m
    weight: float  # N

class InputLine_string(InputLine_stringRequired, total=False):
    """Suspension string, hinged at the tower above the conductor: length, m; weight, N; and
    wind_area, m², with its drag relative to that of the conductor."""
    wind_area: float  # m²

class InputLine_towerRequired(TypedDict):
    id: str
    position: list[float]  # m

class InputLine_tower(InputLine_towerRequired, total=False):
    """Tower: position is that of the conductor, m, with z up and its string plumb. Without string
    the conductor is anchored there, as it must be at both ends of the line."""
    string: InputLine_string

class InputLine_limitRequired(TypedDict):
    weather: str

class InputLine_limit(InputLine_limitRequired, total=False):
    """Greatest tension in some weather, N: the horizontal one or the one at the support where it is
    greatest."""
    tension: float  # N
    support_tension: float  # N

class InputLine_stringingRequired(TypedDict):
    weather: str

class InputLine_stringing(InputLine_stringingRequired, total=False):
    """How the conductor was strung, with every string plumb: with the horizontal tension, N, or as
    tight as all the limits allow, supposing the same horizontal tension in the spans between two
    anchored towers."""
    tension: float  # N
    limits: list[InputLine_limit]

class InputLine_span_stateRequired(TypedDict):
    tower: str

class InputLine_span_state(InputLine_span_stateRequired, total=False):
    """The span that begins at a tower, with its own weather or broken."""
    weather: str
    broken: bool

class InputLine_stateRequired(TypedDict):
    id: str
    weather: str

class InputLine_state(InputLine_stateRequired, total=False):
    """State of the whole line; spans are those that differ."""
    spans: list[InputLine_span_state]

class InputPower_lineRequired(TypedDict):
    id: str
    conductor: str
    towers: list[InputLine_tower]
    stringing: InputLine_stringing
    states: list[InputLine_state]

class InputPower_line(InputPower_lineRequired, total=False):
    """Conductor over its towers, in order. The towers do not move. curve_points is how many points
    of each span every state gives, none unless given."""
    curve_points: int

class InputPower_lines(TypedDict):
    """Experimental. Power lines: tension and sag of the conductors in each state, with strings that
    swing. The structural model, cases, and combinations must be empty. Loads and limits come from
    the input, already with their factors."""
    conductors: list[InputLine_conductor]
    weathers: list[InputLine_weather]
    lines: list[InputPower_line]

class InputTank_segment(TypedDict):
    """Pressure along a straight line between two depths from the top of the wall, m and Pa."""
    top: float  # m
    bottom: float  # m
    at_top: float  # Pa
    at_bottom: float  # Pa

class InputTank_wall_load_liquidRequired(TypedDict):
    unit_weight: float  # N/m³

class InputTank_wall_load_liquid(InputTank_wall_load_liquidRequired, total=False):
    """surface is its depth below the top of the wall, m, 0 unless given."""
    surface: float  # m

class InputTank_wall_load_temperature(TypedDict, total=False):
    """mean is the rise at the middle of the thickness, K, and inner_minus_outer the inner face less
    the outer one."""
    mean: float  # K
    inner_minus_outer: float  # K

class InputTank_wall_loadRequired(TypedDict):
    id: str

class InputTank_wall_load(InputTank_wall_loadRequired, total=False):
    """One of liquid, pressures, and temperature. pressures go from the top down to the base,
    positive outward: soil and prestress are negative, a prestress of P per metre of height as −P
    over the radius."""
    # surface is its depth below the top of the wall, m, 0 unless given.
    liquid: InputTank_wall_load_liquid
    pressures: list[InputTank_segment]
    # mean is the rise at the middle of the thickness, K, and inner_minus_outer the inner face less
    # the outer one.
    temperature: InputTank_wall_load_temperature

class InputTank_wall_case_factors(TypedDict):
    load: str
    factor: float

class InputTank_wall_case(TypedDict):
    """Loads that act together, with their factors. A load that it does not name does not act."""
    id: str
    factors: list[InputTank_wall_case_factors]

class InputTank_wallRequired(TypedDict):
    id: str
    radius: float  # m
    height: float  # m
    young: float  # Pa
    poisson: float
    base: Literal['free', 'hinged', 'fixed', 'elastic']
    loads: list[InputTank_wall_load]
    cases: list[InputTank_wall_case]

class InputTank_wall(InputTank_wallRequired, total=False):
    """Cylindrical wall as a thin shell, per metre, SI. radius is that of the middle of the
    thickness. thickness is the same at every depth, or else thicknesses gives [depth, thickness]
    from the top to the base, with two points at the depth of a step. A free base slides. An
    elastic one does not move and turns against base_stiffness, N·m per metre and rad. top is free
    unless given. expansion, 1/K, is needed with temperature. stations is the number of depths in
    the results, 21 unless given."""
    expansion: float  # 1/K
    thickness: float  # m
    thicknesses: list[list[float]]  # m
    top: Literal['free', 'hinged', 'fixed']
    base_stiffness: float  # N·m/m/rad
    stations: int

class InputTank_fillingRequired(TypedDict):
    id: str

class InputTank_filling(InputTank_fillingRequired, total=False):
    """Which cells hold liquid: an arrangement with the depth of the full ones, m, or depths, one per
    cell, first along x. alternate fills them as the squares of a chessboard, the first cell too,
    and alternate_other the rest. outside says whether the pressure outside acts; it is needed if
    the tank has one."""
    arrangement: Literal['full', 'empty', 'alternate', 'alternate_other']
    depth: float  # m
    depths: list[float]  # m
    outside: bool

class InputTank_cellsRequired(TypedDict):
    id: str
    along_x: list[float]  # m
    along_y: list[float]  # m
    height: float  # m
    unit_weight: float  # N/m³
    fillings: list[InputTank_filling]

class InputTank_cells(InputTank_cellsRequired, total=False):
    """Rectangular tank divided by walls from side to side: sizes of the cells, m. unit_weight is
    that of the liquid. outside is the pressure of the ground and its water on the outer walls,
    positive inward, down to their foot. It gives pressures, not the bending of the plates."""
    outside: list[InputTank_segment]

class InputTank_flotation_states(TypedDict):
    id: str
    weight: float  # N
    head: float  # m

class InputTank_flotationRequired(TypedDict):
    id: str
    area: float  # m²
    water_unit_weight: float  # N/m³
    states: list[InputTank_flotation_states]

class InputTank_flotation(InputTank_flotationRequired, total=False):
    """Weight of a tank against the ground water below it. area is that of the underside of its
    floor, m². weight, N, is all that is there, and head, m, the height of the water above that
    underside. resistance_factor multiplies the weight, 1 unless given."""
    resistance_factor: float

class InputTank_motionRequired(TypedDict):
    id: str
    impulsive: float  # m/s²

class InputTank_motion(InputTank_motionRequired, total=False):
    """Accelerations, m/s². impulsive is that of the tank. The convective masses take convective, one
    each and the slowest first, or spectrum, as [period, acceleration] with straight lines between
    its points. vertical adds its pressure to the wall and the floor, 0 unless given."""
    convective: list[float]  # m/s²
    spectrum: list[list[float]]  # [s, m/s²]
    vertical: float  # m/s²

class InputTank_liquidRequired(TypedDict):
    id: str
    depth: float  # m
    density: float  # kg/m³
    method: Literal['housner', 'potential']

class InputTank_liquid(InputTank_liquidRequired, total=False):
    """Liquid of a tank with rigid walls in an earthquake: length along the motion and width, or
    radius. housner is his approximation, with one convective mass, and potential the exact
    solution for small waves, with modes sloshing modes, 1 unless given. gravity is 9.80665 m/s²
    unless given. combine says how the parts of a motion add up; motions need it. freeboard, m, is
    compared with the wave. stations is the number of points of the wall and of the floor in the
    results, 11 unless given."""
    length: float  # m
    width: float  # m
    radius: float  # m
    gravity: float  # m/s²
    modes: int
    combine: Literal['srss', 'sum']
    motions: list[InputTank_motion]
    freeboard: float  # m
    stations: int

class InputTank_shakeRequired(TypedDict):
    id: str

class InputTank_shake(InputTank_shakeRequired, total=False):
    """Acceleration of the slow and of the fast mode, m/s², or spectrum, as [period, acceleration]."""
    accelerations: list[float]  # m/s²
    spectrum: list[list[float]]  # [s, m/s²]

class InputElevated_tank(TypedDict):
    """Tank on a support, as two masses: one of liquids, whose first sloshing mode is the slow mass,
    and structure_mass, kg, the container with the part of the support that moves with it.
    structure_height is that of this mass, and floor_height that of the floor of the liquid, above
    the base of the support, m. support_stiffness is horizontal, at the lower mass, N/m."""
    id: str
    liquid: str
    structure_mass: float  # kg
    structure_height: float  # m
    floor_height: float  # m
    support_stiffness: float  # N/m
    combine: Literal['srss', 'sum']
    motions: list[InputTank_shake]

class InputTanks(TypedDict, total=False):
    """Experimental. Cylindrical walls, pressures of rectangular tanks with cells, flotation, and the
    liquid in an earthquake, also in an elevated tank; at least one of them. The structural model,
    cases, and combinations must be empty."""
    walls: list[InputTank_wall]
    cells: list[InputTank_cells]
    flotation: list[InputTank_flotation]
    liquids: list[InputTank_liquid]
    elevated: list[InputElevated_tank]

class InputSilo_state_factors(TypedDict):
    """Of the pressures of the bin in discharge; without them, those of Janssen."""
    horizontal: float
    friction: float
    vertical: float

class InputSilo_state_hopperRequired(TypedDict):
    method: Literal['filling', 'discharge', 'given']
    wall_friction: float

class InputSilo_state_hopper(InputSilo_state_hopperRequired, total=False):
    """filling and discharge take the ratio between the pressure on the wall and the vertical stress
    from Walker, discharge with internal_angle, that of the solid, rad. given takes wall_ratio."""
    internal_angle: float  # rad
    wall_ratio: float

class InputSilo_stateRequired(TypedDict):
    id: str
    unit_weight: float  # N/m³
    wall_friction: float
    lateral_ratio: float

class InputSilo_state(InputSilo_stateRequired, total=False):
    """Properties of the solid that act together, SI: a high wall_friction loads the walls most, and
    a low one the bottom. lateral_ratio is the horizontal pressure over the vertical stress.
    surcharge is the vertical stress at the surface, Pa, 0 unless given."""
    surcharge: float  # Pa
    # Of the pressures of the bin in discharge; without them, those of Janssen.
    factors: InputSilo_state_factors
    # filling and discharge take the ratio between the pressure on the wall and the vertical stress
    # from Walker, discharge with internal_angle, that of the solid, rad. given takes wall_ratio.
    hopper: InputSilo_state_hopper

class InputSilo_hopperRequired(TypedDict):
    shape: Literal['conical', 'square', 'wedge']
    half_angle: float  # rad
    outlet: float  # m

class InputSilo_hopper(InputSilo_hopperRequired, total=False):
    """half_angle is that of its walls from the vertical, rad, and outlet the width of its opening,
    m. The width at the top is that of the silo. The slot of a wedge goes along the second of
    sides. stations is 11 unless given."""
    stations: int

class InputSiloRequired(TypedDict):
    id: str
    height: float  # m
    states: list[InputSilo_state]

class InputSilo(InputSiloRequired, total=False):
    """Bin with vertical walls: its inner diameter, sides, or area and perimeter, m. height goes from
    the equivalent level surface of the solid to the foot of the walls. stations is the number of
    depths in the results, 21 unless given."""
    diameter: float  # m
    sides: list[float]  # m
    area: float  # m²
    perimeter: float  # m
    # half_angle is that of its walls from the vertical, rad, and outlet the width of its opening,
    # m. The width at the top is that of the silo. The slot of a wedge goes along the second of
    # sides. stations is 11 unless given.
    hopper: InputSilo_hopper
    stations: int

class InputSilos(TypedDict):
    """Experimental. Pressures of a bulk solid by Janssen on the walls of a silo and by Walker on its
    hopper, for concentric filling and discharge. The input gives every factor. The structural
    model, cases, and combinations must be empty."""
    silos: list[InputSilo]

class InputDam_section_drain(TypedDict):
    """Line of drains: where it crosses the section, m, the level where the water leaves, m, and the
    part of the head above it that they take away."""
    x: float  # m
    outlet: float  # m
    effectiveness: float

class InputDam_sectionRequired(TypedDict):
    id: str
    friction: float

class InputDam_section(InputDam_sectionRequired, total=False):
    """Straight cut of the dam, at a level or by a point and its slope, dy/dx, negative when it goes
    down downstream. friction is a coefficient. cohesion, Pa, 0 unless given, acts on the part in
    compression. passive is what the rock downstream resists along the section, N/m."""
    level: float  # m
    point: list[float]  # m
    slope: float
    # Line of drains: where it crosses the section, m, the level where the water leaves, m, and the
    # part of the head above it that they take away.
    drain: InputDam_section_drain
    cohesion: float  # Pa
    passive: float  # N/m

class InputDam_loading_silt(TypedDict):
    """horizontal and vertical are its pressures per metre of depth besides the water, N/m³."""
    level: float  # m
    horizontal: float  # N/m³
    vertical: float  # N/m³

class InputDam_loading_ice(TypedDict):
    """Push downstream, N/m, and its level, m."""
    force: float  # N/m
    level: float  # m

class InputDam_loading_earthquake_reservoirRequired(TypedDict):
    coefficient: float
    bottom: float  # m
    method: Literal['westergaard', 'westergaard_parabola', 'zangar', 'inclined_face']

class InputDam_loading_earthquake_reservoir(InputDam_loading_earthquake_reservoirRequired, total=False):
    """Pressure that it adds to the reservoir, whose bottom is a level, m. westergaard takes the
    period of the motion, s, and the sound_speed in water, m/s; zangar, the peak coefficient of
    his chart; and inclined_face, the angle of the face from the vertical, rad, positive with
    water above it."""
    period: float  # s
    sound_speed: float  # m/s
    peak: float
    angle: float  # rad

class InputDam_loading_earthquakeRequired(TypedDict):
    concrete: float

class InputDam_loading_earthquake(InputDam_loading_earthquakeRequired, total=False):
    """Coefficients of the horizontal acceleration, positive when it pushes downstream. For a
    vertical one, factor the weight and the water."""
    # Pressure that it adds to the reservoir, whose bottom is a level, m. westergaard takes the
    # period of the motion, s, and the sound_speed in water, m/s; zangar, the peak coefficient of
    # his chart; and inclined_face, the angle of the face from the vertical, rad, positive with
    # water above it.
    reservoir: InputDam_loading_earthquake_reservoir

class InputDam_loadingRequired(TypedDict):
    id: str
    uplift: Literal['none', 'full', 'full_to_drains', 'unchanged']

class InputDam_loading(InputDam_loadingRequired, total=False):
    """What acts besides the weight; levels are values of y, m. uplift goes from the headwater to the
    tailwater, broken at the drains, and says what the water does in a crack: full takes the whole
    pressure of its face to the tip, and drains that the crack passes no longer count; with
    full_to_drains they do; unchanged leaves the pressure from before the crack."""
    headwater: float  # m
    tailwater: float  # m
    # horizontal and vertical are its pressures per metre of depth besides the water, N/m³.
    silt: InputDam_loading_silt
    # Push downstream, N/m, and its level, m.
    ice: InputDam_loading_ice
    # Coefficients of the horizontal acceleration, positive when it pushes downstream. For a
    # vertical one, factor the weight and the water.
    earthquake: InputDam_loading_earthquake

class InputDam_combination_factors(TypedDict, total=False):
    """Factor of each action. One that the loading has and lacks its factor is an error; 0 leaves it
    out. inertia is that of the concrete, and hydrodynamic what the earthquake adds to the
    reservoir."""
    weight: float
    headwater: float
    tailwater: float
    silt: float
    ice: float
    uplift: float
    inertia: float
    hydrodynamic: float

class InputDam_combination_limitsRequired(TypedDict):
    sliding: float
    overturning: float
    compression: float  # Pa

class InputDam_combination_limits(InputDam_combination_limitsRequired, total=False):
    """sliding and overturning are the least resistance over demand. compression is the largest
    principal stress at a face, Pa. tension is what the section takes across it before it cracks,
    Pa, 0 unless given. compressed is the least part of the section in compression, 1 unless
    given: a crack is not allowed."""
    tension: float  # Pa
    compressed: float

class InputDam_combination(TypedDict):
    id: str
    loading: str
    # Factor of each action. One that the loading has and lacks its factor is an error; 0 leaves it
    # out. inertia is that of the concrete, and hydrodynamic what the earthquake adds to the
    # reservoir.
    factors: InputDam_combination_factors
    # sliding and overturning are the least resistance over demand. compression is the largest
    # principal stress at a face, Pa. tension is what the section takes across it before it cracks,
    # Pa, 0 unless given. compressed is the least part of the section in compression, 1 unless
    # given: a crack is not allowed.
    limits: InputDam_combination_limits

class InputGravity_damRequired(TypedDict):
    id: str
    profile: list[list[float]]  # m
    unit_weight: float  # N/m³
    water_unit_weight: float  # N/m³
    sections: list[InputDam_section]
    loadings: list[InputDam_loading]
    combinations: list[InputDam_combination]

class InputGravity_dam(InputGravity_damRequired, total=False):
    """Concrete gravity dam per metre, SI, with x downstream and y up. profile and galleries are
    polygons, m. Every section is compared in every combination."""
    galleries: list[list[list[float]]]  # m

class InputGravity_dams(TypedDict):
    """Experimental. Sections of gravity dams by rigid body and beam stresses, with uplift, drains,
    cracks, and earthquake: sliding, overturning, and stresses against the limits of each
    combination. The structural model, cases, and combinations must be empty. The input gives
    every factor and limit: the engine knows no code."""
    dams: list[InputGravity_dam]

class InputMasonry_factors(TypedDict, total=False):
    """What multiplies the strength of each mode: 1 if the strengths are already reduced. A wall
    needs sliding, diagonal, toe_crushing, and rocking; an infill, compression, corner, sliding,
    and diagonal. A mode without its factor is an error."""
    sliding: float
    diagonal: float
    toe_crushing: float
    rocking: float
    compression: float
    corner: float

class InputMasonry_materialRequired(TypedDict):
    id: str

class InputMasonry_material(InputMasonry_materialRequired, total=False):
    """Masonry, SI. What uses it says which fields it lacks. cohesion and friction are those of its
    bed joints, and shear_limit the largest shear stress there. interlock, twice the height of a
    unit over its length, is for a crack in steps, of Mann and Müller. tension is the diagonal
    strength of Turnšek and Čačovič, and shape_factor the largest shear stress over the mean, 1.5
    unless given; shape_by_ratio takes the height over the length of each pier instead, from 1 to
    1.5, which can be unsafe in low walls. crushing is the uniform stress of the compressed toe."""
    unit_weight: float  # N/m³
    modulus: float  # Pa
    shear_modulus: float  # Pa
    cohesion: float  # Pa
    friction: float
    shear_limit: float  # Pa
    interlock: float
    tension: float  # Pa
    shape_factor: float
    shape_by_ratio: bool
    crushing: float  # Pa
    factors: InputMasonry_factors

InputMasonry_openingRequired = TypedDict("InputMasonry_openingRequired", {
    "from": "float",  # m
    "to": "float",  # m
    "head": "float",  # m
})

class InputMasonry_opening(InputMasonry_openingRequired, total=False):
    """Hole from the start of the wall and from its base, m. sill is 0 unless given, as in a door."""
    sill: float  # m

class InputMasonry_reinforcement(TypedDict, total=False):
    """What concrete ties and bars add to a wall, or to a pier, from 0 at the start, of one with
    openings. section, one of concrete_design, gives its bending with each compression, and takes
    the place of toe crushing and rocking; the length of the wall goes along its local y. ties and
    horizontal, N, add to the diagonal strength, up to limit, and dowels to the sliding one, with
    the friction of the clamping that the vertical bars give, which the engine does not count: the
    caller decides how much of each works."""
    pier: int
    section: str
    ties: float  # N
    horizontal: float  # N
    dowels: float  # N
    limit: float  # N

class InputMasonry_pier_demandRequired(TypedDict):
    id: str
    compression: float  # N

class InputMasonry_pier_demand(InputMasonry_pier_demandRequired, total=False):
    """compression at the top and weight of the wall, N. Without shear, N, it only gives the
    strength."""
    weight: float  # N
    shear: float  # N

class InputMasonry_pierRequired(TypedDict):
    id: str
    masonry: str
    length: float  # m
    thickness: float  # m
    height: float  # m
    demands: list[InputMasonry_pier_demand]

class InputMasonry_pier(InputMasonry_pierRequired, total=False):
    """Rectangular wall in its plane, alone. It needs fixed, if both ends keep their rotation, or
    shear_span, from the base to where the moment is zero, m: its height in a cantilever."""
    fixed: bool
    shear_span: float  # m
    reinforcement: InputMasonry_reinforcement

class InputMasonry_wall_demandRequired(TypedDict):
    id: str

class InputMasonry_wall_demand(InputMasonry_wall_demandRequired, total=False):
    """Shear, N, and moment, N·m, at the top of the wall, both toward its far end."""
    shear: float  # N
    moment: float  # N·m

class InputMasonry_perforated_wallRequired(TypedDict):
    id: str
    masonry: str
    length: float  # m
    height: float  # m
    thickness: float  # m
    openings: list[InputMasonry_opening]

class InputMasonry_perforated_wall(InputMasonry_perforated_wallRequired, total=False):
    """Wall of one story with openings, fixed at its base: stiffness, and forces of the piers between
    them, joined by their lintels."""
    demands: list[InputMasonry_wall_demand]

class InputMasonry_story_wallRequired(TypedDict):
    id: str
    masonry: str
    start: list[float]  # m
    end: list[float]  # m
    thickness: float  # m

class InputMasonry_story_wall(InputMasonry_story_wallRequired, total=False):
    """Wall in plan, from start to end, m, as high as its story. stiffness, N/m, is that of a
    cantilever, with its openings, unless given. dead_load and live_load are what its floor puts
    on it, N; its own weight is added. carries names the walls of the story above that rest on it,
    which pass their gravity and moment: the one with the same id unless given. transferred says
    that something other than a wall takes it down."""
    openings: list[InputMasonry_opening]
    stiffness: float  # N/m
    dead_load: float  # N
    live_load: float  # N
    carries: list[str]
    transferred: bool
    reinforcement: list[InputMasonry_reinforcement]

class InputMasonry_storyRequired(TypedDict):
    height: float  # m
    floor_area: float  # m²
    walls: list[InputMasonry_story_wall]

class InputMasonry_story(InputMasonry_storyRequired, total=False):
    """Floor and the walls under it. floor_area, m², is for the density of walls. extent, two
    opposite corners, m, is where a flexible floor spreads its lateral load."""
    extent: list[list[float]]  # m

class InputMasonry_lateralRequired(TypedDict):
    force: list[float]  # N
    at: list[float]  # m

class InputMasonry_lateral(InputMasonry_lateralRequired, total=False):
    """Lateral load of one floor only, N, and where its resultant acts, m, with the eccentricity of
    the code. torque, N·m, from x toward y, is only for rigid floors."""
    torque: float  # N·m

class InputMasonry_caseRequired(TypedDict):
    id: str
    dead: float
    lateral: list[InputMasonry_lateral]

class InputMasonry_case(InputMasonry_caseRequired, total=False):
    """Factors of the gravity loads, and the lateral load of each story, already factored, from the
    lowest up. live is needed if some wall has live_load."""
    live: float

class InputMasonry_buildingRequired(TypedDict):
    id: str
    floor: Literal['rigid', 'flexible']
    stories: list[InputMasonry_story]
    cases: list[InputMasonry_case]

class InputMasonry_building(InputMasonry_buildingRequired, total=False):
    """Whole building, with its stories from the lowest up. A rigid floor shares the load by
    stiffness, with torsion; a flexible one, as simple beams between lines of walls, which go
    along x or y. torsion_helps lets the torsion that opposes the direct shear of a wall reduce
    it; it does not unless given."""
    torsion_helps: bool

class InputMasonry_strut_demand(TypedDict):
    """Force along the diagonal, N."""
    id: str
    force: float  # N

class InputMasonry_frame(TypedDict):
    """Clear lengths of the members around an infill, m. overstrength multiplies the strength of the
    strut without factors, which is what pushes them."""
    column_length: float  # m
    beam_length: float  # m
    overstrength: float

class InputMasonry_infillRequired(TypedDict):
    id: str
    masonry: str
    length: float  # m
    height: float  # m
    thickness: float  # m
    compression: float  # Pa
    corner: float  # Pa
    column_stiffness: float  # N·m²
    beam_stiffness: float  # N·m²

class InputMasonry_infill(InputMasonry_infillRequired, total=False):
    """Solid infill of a frame as a diagonal strut, with its clear length and height. modulus along
    the diagonal is that of its masonry unless given. compression is the strength along the
    diagonal, and corner that against the frame, Pa. weight is the compression that it already
    carries, N. It needs width, m, or width_method: mainstone, narrow, needs column_height between
    beam axes, and contact, wide, comes from the contact lengths of Stafford Smith.
    column_stiffness and beam_stiffness are EI in the plane, N·m²."""
    modulus: float  # Pa
    weight: float  # N
    width_method: Literal['mainstone', 'contact']
    width: float  # m
    column_height: float  # m
    frame: InputMasonry_frame
    demands: list[InputMasonry_strut_demand]

class InputMasonry_pressure(TypedDict):
    """Pressure out of the plane, Pa."""
    id: str
    pressure: float  # Pa

class InputMasonry_archRequired(TypedDict):
    id: str
    masonry: str
    span: float  # m
    thickness: float  # m
    centroid: float
    gap: float  # m
    factor: float

class InputMasonry_arch(InputMasonry_archRequired, total=False):
    """Wall that arches between two supports, with the modulus and crushing of its masonry. centroid
    is the depth of the resultant of a contact over that of the contact: 0.5 for uniform stress.
    It needs contact, the depth of the contacts, m, or best_contact, the depth that resists most,
    which is above some tests. gap is what closes before it touches its supports, m.
    support_stiffness is the thrust per length that opens them 1 m, N/m²; without it they are
    rigid. factor multiplies the pressure that it resists."""
    contact: float  # m
    best_contact: bool
    support_stiffness: float  # N/m²
    demands: list[InputMasonry_pressure]

class InputMasonry_sides(TypedDict, total=False):
    """Moment that each held side resists, N·m/m, 0 where the panel only rests. One that is absent is
    free."""
    left: float  # N·m/m
    right: float  # N·m/m
    bottom: float  # N·m/m
    top: float  # N·m/m

class InputMasonry_panelRequired(TypedDict):
    id: str
    length: float  # m
    height: float  # m
    horizontal: float  # N·m/m
    vertical: float  # N·m/m
    sides: InputMasonry_sides
    factor: float

class InputMasonry_panel(InputMasonry_panelRequired, total=False):
    """Panel held on one to four sides, by yield lines. horizontal is the moment inside that resists
    horizontal spanning, with vertical cracks, and vertical, the other one, N·m/m. They must last
    while the panel turns: the bond of plain masonry does not. factor multiplies the pressure that
    it resists."""
    demands: list[InputMasonry_pressure]

class InputMasonry_slender_demandRequired(TypedDict):
    id: str
    compression: float  # N/m

class InputMasonry_slender_demand(InputMasonry_slender_demandRequired, total=False):
    """Compression, N/m, and pressure, Pa, toward the side of positive eccentricities, or negative
    toward the other."""
    pressure: float  # Pa

class InputMasonry_slender_wall(TypedDict):
    """Plain wall between two floors, per metre, with the effect of its own deflection. It takes the
    modulus and crushing of its masonry. eccentricities are those of the compression at the bottom
    and at the top, m. factor multiplies what it resists."""
    id: str
    masonry: str
    height: float  # m
    thickness: float  # m
    eccentricities: list[float]  # m
    factor: float
    demands: list[InputMasonry_slender_demand]

class InputMasonry_course(TypedDict):
    """Part of a facade: heights of its lower and upper sides, inner and outer faces, m, and weight,
    N. It falls toward its outer face."""
    between: list[float]  # m
    faces: list[float]  # m
    weight: float  # N

class InputMasonry_facade_loadRequired(TypedDict):
    at: list[float]  # m

class InputMasonry_facade_load(InputMasonry_facade_loadRequired, total=False):
    """Load on a facade at a place [across, up], m. weight goes down, N, and inertia is the part of
    it that the earthquake also pushes, all of it unless given. push goes outward, N, and is
    negative for a tie."""
    weight: float  # N
    inertia: float  # N
    push: float  # N

class InputMasonry_curve(TypedDict):
    """Points of the curve from the start to where the wall falls, following the displacement of the
    place [across, up], m."""
    follow: list[float]  # m
    points: int

class InputMasonry_mechanismRequired(TypedDict):
    id: str
    kind: Literal['overturning', 'bending']

class InputMasonry_mechanism(InputMasonry_mechanismRequired, total=False):
    """overturning turns what is above height, the foot unless given, without anything that holds its
    head. bending breaks the wall, held at its foot and its head, at height, or where it is
    weakest unless given. demand is the share of the weights to compare with the multiplier that
    starts it."""
    height: float  # m
    demand: float
    curve: InputMasonry_curve

class InputMasonry_facadeRequired(TypedDict):
    id: str
    courses: list[InputMasonry_course]
    inset: float  # m
    mechanisms: list[InputMasonry_mechanism]

class InputMasonry_facade(InputMasonry_facadeRequired, total=False):
    """Wall that overturns out of its plane as rigid blocks. inset is the depth of its hinges from
    the face, m, half of the block that crushes there."""
    loads: list[InputMasonry_facade_load]

class InputMasonry_options(TypedDict, total=False):
    """Experimental. Masonry without a structure: whole buildings, walls and piers in their plane,
    infills of frames, and walls out of their plane. It needs at least one of these lists. The
    structural model, cases, and combinations must be empty. The input gives every strength and
    factor: the engine knows no code."""
    masonries: list[InputMasonry_material]
    piers: list[InputMasonry_pier]
    perforated_walls: list[InputMasonry_perforated_wall]
    buildings: list[InputMasonry_building]
    infills: list[InputMasonry_infill]
    arches: list[InputMasonry_arch]
    panels: list[InputMasonry_panel]
    slender_walls: list[InputMasonry_slender_wall]
    facades: list[InputMasonry_facade]
    concrete_design: InputRetaining_design

class InputSteel_shape_0Required(TypedDict):
    kind: Literal['i_section']
    height: float  # m
    flange_width: float  # m
    flange_thickness: float  # m
    web_thickness: float  # m

class InputSteel_shape_0(InputSteel_shape_0Required, total=False):
    fillet: float  # m
    bottom_width: float  # m
    bottom_thickness: float  # m

class InputSteel_shape_1Required(TypedDict):
    kind: Literal['channel']
    height: float  # m
    flange_width: float  # m
    flange_thickness: float  # m
    web_thickness: float  # m

class InputSteel_shape_1(InputSteel_shape_1Required, total=False):
    fillet: float  # m

class InputSteel_shape_2Required(TypedDict):
    kind: Literal['tee']
    height: float  # m
    flange_width: float  # m
    flange_thickness: float  # m
    web_thickness: float  # m

class InputSteel_shape_2(InputSteel_shape_2Required, total=False):
    fillet: float  # m

class InputSteel_shape_3Required(TypedDict):
    kind: Literal['angle']
    height: float  # m
    width: float  # m
    thickness: float  # m

class InputSteel_shape_3(InputSteel_shape_3Required, total=False):
    fillet: float  # m

class InputSteel_shape_4(TypedDict):
    kind: Literal['box']
    height: float  # m
    width: float  # m
    web_thickness: float  # m
    flange_thickness: float  # m

class InputSteel_shape_5(TypedDict):
    kind: Literal['tube']
    diameter: float  # m
    thickness: float  # m

class InputSteel_shape_6(TypedDict):
    kind: Literal['rectangle']
    height: float  # m
    width: float  # m

class InputSteel_shape_7(TypedDict):
    kind: Literal['plates']
    plates: list[InputSteel_plate]

class InputSteel_shape_8Required(TypedDict):
    kind: Literal['bent']
    points: list[list[float]]  # m
    thickness: float  # m

class InputSteel_shape_8(InputSteel_shape_8Required, total=False):
    radius: float  # m
    closed: bool

InputSteel_plate = TypedDict("InputSteel_plate", {
    "from": "list[float]",  # m
    "to": "list[float]",  # m
    "thickness": "float",  # m
})

class InputSteel_profile_properties(TypedDict, total=False):
    """Values of a table instead of those of the shape, SI. iy = ∫z²dA is about y and iz = ∫y²dA
    about z, with y along the height: in an upright I the strong axis is z, and tables usually
    call it x or y. Both moduli are about the strong axis and about the weak one."""
    area: float  # m²
    iy: float  # m⁴
    iz: float  # m⁴
    torsion: float  # m⁴
    warping: float  # m^6
    elastic_moduli: list[float]  # m³
    plastic_moduli: list[float]  # m³

class InputSteel_profileRequired(TypedDict):
    id: str
    shape: InputSteel_shape

class InputSteel_profile(InputSteel_profileRequired, total=False):
    """Steel profile, SI. elastic_shear_areas asks for the areas that deform in shear, in the
    results. shear_areas, along y and z, replaces the plastic ones that resist it, and wall_widths
    the flat width of each wall in the limits of the rules, in the order of walls of
    steel_profiles."""
    # Values of a table instead of those of the shape, SI. iy = ∫z²dA is about y and iz = ∫y²dA
    # about z, with y along the height: in an upright I the strong axis is z, and tables usually
    # call it x or y. Both moduli are about the strong axis and about the weak one.
    properties: InputSteel_profile_properties
    shear_areas: list[float]  # m²
    wall_widths: list[float]  # m
    elastic_shear_areas: bool

class InputSteel_gradeRequired(TypedDict):
    id: str
    modulus: float  # Pa
    shear_modulus: float  # Pa
    yield_stress: float  # Pa

class InputSteel_grade(InputSteel_gradeRequired, total=False):
    """Steel, Pa, with its nominal stresses."""
    ultimate_stress: float  # Pa

class InputSteel_curve_0Required(TypedDict):
    kind: Literal['perry']
    imperfection: float
    plateau: float

class InputSteel_curve_0(InputSteel_curve_0Required, total=False):
    weight: float

class InputSteel_curve_1(TypedDict):
    kind: Literal['exponential']
    base: float
    limit: float
    elastic: float

class InputSteel_curve_2(TypedDict):
    kind: Literal['winter']
    first: float
    second: float

class InputSteel_curve_3(TypedDict):
    kind: Literal['points']
    points: list[list[float]]

class InputSteel_factors(TypedDict):
    """What multiplies the yield stress, the critical loads, and the final strength. All of them are
    written, 1 included."""
    yield_stress: float
    stiffness: float
    strength: float

class InputSteel_rules_tensionRequired(TypedDict):
    yielding: float

class InputSteel_rules_tension(InputSteel_rules_tensionRequired, total=False):
    """Factors of yielding on the whole area and of rupture on the net one."""
    rupture: float

class InputSteel_rules_compression_walls(TypedDict, total=False):
    """Largest slenderness with the whole area working."""
    internal: float
    outstand: float
    round: float

class InputSteel_rules_compression(TypedDict):
    """A curve for buckling about each axis and with twist; the least strength counts."""
    factors: InputSteel_factors
    strong: InputSteel_curve
    weak: InputSteel_curve
    twist: InputSteel_curve
    # Largest slenderness with the whole area working.
    walls: InputSteel_rules_compression_walls

class InputSteel_rules_bending_walls(TypedDict, total=False):
    """Rows [stress ratio, plastic, elastic] in increasing order of the ratio, the stress of the less
    compressed end of the wall over that of the other: −1 in a web in pure bending and 1 in
    uniform compression. Up to plastic the wall lets the section reach its plastic moment, and up
    to elastic, elastic_share of the yield one. round is [plastic, elastic] of a tube."""
    internal: list[list[float]]
    outstand: list[list[float]]
    round: list[float]

class InputSteel_rules_bending_lateral_line(TypedDict):
    """Straight line in the length between lateral supports: from the plastic moment at
    plastic_length·r·√(E/f_y), r about the weak axis, to elastic_share of the yield moment, and
    then the critical moment. moment_factor multiplies it, up to the moment of the section."""
    plastic_length: float
    elastic_share: float

class InputSteel_rules_bending_lateral(TypedDict, total=False):
    """Lateral-torsional buckling: curve or line."""
    curve: InputSteel_curve
    # Straight line in the length between lateral supports: from the plastic moment at
    # plastic_length·r·√(E/f_y), r about the weak axis, to elastic_share of the yield moment, and
    # then the critical moment. moment_factor multiplies it, up to the moment of the section.
    line: InputSteel_rules_bending_lateral_line

class InputSteel_rules_bendingRequired(TypedDict):
    factors: InputSteel_factors
    # Rows [stress ratio, plastic, elastic] in increasing order of the ratio, the stress of the less
    # compressed end of the wall over that of the other: −1 in a web in pure bending and 1 in
    # uniform compression. Up to plastic the wall lets the section reach its plastic moment, and up
    # to elastic, elastic_share of the yield one. round is [plastic, elastic] of a tube.
    walls: InputSteel_rules_bending_walls
    gradual: bool
    elastic_share: float
    # Lateral-torsional buckling: curve or line.
    lateral: InputSteel_rules_bending_lateral

class InputSteel_rules_bending(InputSteel_rules_bendingRequired, total=False):
    """gradual goes in a line between both limits of a wall; otherwise the moment falls at once.
    shape_factor limits the plastic moment over the yield one."""
    shape_factor: float

class InputSteel_rules_shear(TypedDict):
    """The curve is for walls that buckle in shear. The factors also go to torsion."""
    factors: InputSteel_factors
    curve: InputSteel_curve

class InputSteel_rules_effective_width(TypedDict):
    """Effective over whole width of slender walls. near_share is the part of it next to the most
    compressed end. In compression the walls take the yield stress, and the effective area lowers
    the slenderness, or the stress at which the member buckles."""
    internal: InputSteel_curve
    outstand: InputSteel_curve
    near_share: float
    stress: Literal['yield', 'member']

class InputSteel_rules_interactionRequired(TypedDict):
    coefficients: list[float]
    exponents: list[float]

class InputSteel_rules_interaction(InputSteel_rules_interactionRequired, total=False):
    """Σ coefficient·ratio^exponent ≤ 1, with the ratios of axial force and of the moments about the
    strong and the weak axis to their strengths, where the axial ratio is from axial_from, 0
    unless given, to axial_to, without end unless given."""
    axial_from: float
    axial_to: float

class InputSteel_rulesRequired(TypedDict):
    id: str
    # Factors of yielding on the whole area and of rupture on the net one.
    tension: InputSteel_rules_tension
    # A curve for buckling about each axis and with twist; the least strength counts.
    compression: InputSteel_rules_compression
    # gradual goes in a line between both limits of a wall; otherwise the moment falls at once.
    # shape_factor limits the plastic moment over the yield one.
    bending: InputSteel_rules_bending
    # The curve is for walls that buckle in shear. The factors also go to torsion.
    shear: InputSteel_rules_shear
    interaction: list[InputSteel_rules_interaction]

class InputSteel_rules(InputSteel_rulesRequired, total=False):
    """What a code adds to the mechanics; the engine knows none. The slenderness of a wall is
    width/thickness·√(f_y/E), and that of a round tube, diameter/thickness·f_y/E. internal is a
    wall held at both ends and outstand at one. amplification is the factor of the elastic
    critical forces in the growth of the moments of a compressed member; without it they do not
    grow. section is the factor of the yield stress when the six forces of each place are compared
    with its section; without it that is not checked."""
    # Effective over whole width of slender walls. near_share is the part of it next to the most
    # compressed end. In compression the walls take the yield stress, and the effective area lowers
    # the slenderness, or the stress at which the member buckles.
    effective_width: InputSteel_rules_effective_width
    amplification: float
    section: float

class InputSteel_lengths(TypedDict):
    """For buckling about the strong axis, about the weak one, and with twist. weak and twist are
    also those of lateral-torsional buckling."""
    strong: float
    weak: float
    twist: float

class InputSteel_span(TypedDict, total=False):
    """Part of a member that is compared at once. It needs lengths, m, or length_factors, over the
    length of the span. moment_factor is that of its diagram over a uniform one, 1 unless given,
    on the safe side. load_height, m, is from the shear center to the load, positive when it
    pushes toward it; without it and its height_factor, the load is at the shear center.
    growth_factors turn the diagrams about both axes into uniform ones in the growth of the
    moments, 1 unless given, on the safe side."""
    range: list[float]
    lengths: InputSteel_lengths
    length_factors: InputSteel_lengths
    moment_factor: float
    load_height: float  # m
    height_factor: float
    monosymmetry_factor: float
    growth_factors: list[float]

class InputSteel_support_springs(TypedDict):
    movement: Literal['strong', 'weak', 'twist', 'strong_slope', 'weak_slope', 'warping']
    stiffness: float  # unit by movement

class InputSteel_supportRequired(TypedDict):
    position: float

class InputSteel_support(InputSteel_supportRequired, total=False):
    """What holds a member at x/L. strong is the displacement of the bending about the strong axis,
    weak that of the other, sideways, and both slopes are their rotations. Springs are in N/m,
    N·m/rad, and N·m³ for warping. point is where the displacements are held, [y, z], m, the shear
    center unless given."""
    holds: list[Literal['strong', 'weak', 'twist', 'strong_slope', 'weak_slope', 'warping']]
    springs: list[InputSteel_support_springs]
    point: list[float]  # m

class InputSteel_buckling(TypedDict, total=False):
    """Effective lengths of the spans, one after the other along the member, or its real supports.
    With supports the engine finds the loads that buckle the whole member with its own diagram of
    moments, and transverse loads act at load_point, [y, z], m, the shear center unless given."""
    spans: list[InputSteel_span]
    supports: list[InputSteel_support]
    load_point: list[float]  # m
    growth_factors: list[float]

class InputSteel_load_pointsRequired(TypedDict):
    force: list[float]  # [N, N, N, N·m, N·m, N·m]

class InputSteel_load_points(InputSteel_load_pointsRequired, total=False):
    """Forces [N, Vy, Vz, T, My, Mz] at x/L, N and N·m, tension positive, with the signs of
    forces_local."""
    position: float

class InputSteel_load(TypedDict):
    """Forces that act at once. One point stands for the whole member; several go from x/L 0 to 1,
    with straight lines between them."""
    id: str
    points: list[InputSteel_load_points]

class InputSteel_memberRequired(TypedDict):
    id: str
    profiles: list[str]
    steel: str
    rules: str
    buckling: InputSteel_buckling
    length: float  # m

class InputSteel_member(InputSteel_memberRequired, total=False):
    """Member with its loads. With several profiles, the engine takes the lightest that resists.
    net_area_share is the net area over the whole one."""
    net_area_share: float
    loads: list[InputSteel_load]

class InputSteel_membersRequired(TypedDict):
    profiles: list[InputSteel_profile]

class InputSteel_members(InputSteel_membersRequired, total=False):
    """Experimental. Steel profiles and members under given forces: properties, buckling, and
    strength. The structural model, cases, and combinations must be empty. The rules give every
    curve, limit, and factor: the engine knows no code."""
    steels: list[InputSteel_grade]
    rules: list[InputSteel_rules]
    members: list[InputSteel_member]

class InputSteel_groupRequired(TypedDict):
    members: list[InputId]
    profiles: list[str]
    steel: str
    rules: str
    strength: list[str]
    buckling: InputSteel_buckling

class InputSteel_group(InputSteel_groupRequired, total=False):
    """Members with one profile: with several, the lightest that resists in all of them. strength
    names the cases and combinations. buckling is over the length of each member, so
    length_factors serve members of any length. net_area_share is the net area over the whole one."""
    net_area_share: float

class InputMasonry_confinement_tiesRequired(TypedDict):
    id: str
    # Its axis from the middle of the length of the wall, m: along a group, or along the local axis
    # of in_plane.
    at: float

class InputMasonry_confinement_ties(InputMasonry_confinement_tiesRequired, total=False):
    # Section of concrete_design with its local y along the wall. Without it, the forces are not
    # compared.
    section: str
    # Name of a tie that belongs to several walls, at a corner or where they cross: the same one in
    # each of them. Its whole force is in shared_ties of the results.
    shared: str

class InputMasonry_confinementRequired(TypedDict):
    # Vertical ties, in order along the wall, with one at each end.
    ties: list[InputMasonry_confinement_ties]

class InputMasonry_confinement(InputMasonry_confinementRequired, total=False):
    """Concrete ties around the panels of a wall. Once a case cracks the masonry along its diagonal,
    or pulls the whole wall, every panel is a strut from corner to corner, and these ties take the
    forces of the whole wall with it. They replace those of the same ties in the analysis. The
    wall goes from one horizontal tie to the next one."""
    # Section of concrete_design of the horizontal ties at both floors, with its local y up.
    beam: str
    # Part of the push of each strut that enters through the vertical ties; the rest enters through
    # the horizontal ones. Without it, both are given the whole push, on the safe side.
    push_on_ties: float

class InputMasonry_design_wall_out_of_plane(TypedDict):
    """Also bends the wall out of its plane between its ends, with the effect of its deflection: use
    forces of first order."""
    # Of the crushing stress.
    factor: float

class InputMasonry_design_wallRequired(TypedDict):
    id: str
    masonry: str
    # In its plane, m: the height of a spandrel.
    length: float
    thickness: float
    # Cases and combinations.
    strength: list[str]

class InputMasonry_design_wall(InputMasonry_design_wallRequired, total=False):
    """Rectangular wall, pier, or spandrel. One of member, strip, and group gives its forces, about
    the middle of its length."""
    member: InputId
    # Strip of the model: with one from floor to floor, the wall can be of shells.
    strip: str
    # Group of the model, with one result for each story.
    group: str
    # Of the group; all those that it crosses without this.
    stories: list[str]
    # Horizontal direction of the length of a group.
    along: list[float]
    # Of a group: [x, y] of the middle of its length, m, about which its moments are. Its centroid
    # unless given; confinement needs it.
    origin: list[float]
    # Local axis of the member or strip along length; y unless given.
    in_plane: Literal['y', 'z']
    # Between floors, m: that of the member, strip, or story unless given.
    height: float
    # Compression that a tie or bars along a spandrel can add to its axial force, N.
    tie: float
    reinforcement: InputMasonry_reinforcement
    # Also bends the wall out of its plane between its ends, with the effect of its deflection: use
    # forces of first order.
    out_of_plane: InputMasonry_design_wall_out_of_plane
    confinement: InputMasonry_confinement

class InputMasonry_design_strut(TypedDict):
    """Members of the model that stand for the diagonals of an infill."""
    infill: str
    members: list[InputId]
    strength: list[str]

class InputMasonry_design_concrete_design(TypedDict, total=False):
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]

class InputMasonry_designRequired(TypedDict):
    masonries: list[InputMasonry_material]

class InputMasonry_design(InputMasonry_designRequired, total=False):
    """Experimental. Masonry under the forces of the analysis that act together in every case and
    combination of strength. In a spectrum, each axial force comes with its moments and with the
    largest shears, on the safe side. The strengths and factors are those of the caller."""
    walls: list[InputMasonry_design_wall]
    # As in masonry, without demands.
    infills: list[InputMasonry_infill]
    struts: list[InputMasonry_design_strut]
    concrete_design: InputMasonry_design_concrete_design
    # Gives each shared tie also in each case, in cases, and between the heights where only one of
    # its walls has it.
    shared_ties_detail: bool

class InputEnd_springs(TypedDict, total=False):
    """Stiffness of a joint about the local axes of the member, between its node, or its rigid arm,
    and its end, N·m/rad. Without one it is rigid. D2 only has mz. Elastic frames only."""
    t: float
    my: float
    mz: float

class InputConnection_check_axes(TypedDict):
    x: list[float]
    y: list[float]

class InputConnection_checkRequired(TypedDict):
    id: str
    # ID in any list of pieces. Many checks can share one.
    piece: str
    node: InputId
    # Cases and combinations.
    strength: list[str]

class InputConnection_check(InputConnection_checkRequired, total=False):
    """Piece at a node. view says how its plane goes: face, across the member, with z from the node
    into it; or side, along the member and its local y, with x from the node into it. Base plates,
    tees, held bolts, tube faces, and yield lines take face, a group has to say it, and the others
    take side. For a reaction, face is horizontal, with z up. axes gives x and y in other
    directions: in the local axes of the member, or in the global ones for a reaction."""
    # Member whose end at the node loads the piece. Without it, the reaction of the support does.
    member: InputId
    # Only for a panel, in place of member.
    beams: list[InputId]
    # Only for a panel: the shear of these columns, or their mean, goes against that of the flanges.
    columns: list[InputId]
    view: Literal['face', 'side']
    axes: InputConnection_check_axes
    # From the face of the member to the origin of the piece, in the axes of the piece, m.
    offset: list[float]
    # Part of the forces that the piece takes, 1 unless given, as one bolt of four.
    share: float
    # Only for joints: cases and combinations whose moments give the end of the member the stiffness
    # of the joint, its moment over its rotation. The analysis repeats until both agree. All the
    # cases share one stiffness, the least.
    semi_rigid: list[str]
    # Whether the stiffness of semi_rigid is that with the axial force of each case; false unless
    # given. The strength always has it.
    axial: bool
    # Only for joints with a panel: member at the other side of the column, in the same plane. In
    # each case the shear_ratio of the panel is 1 − M₂/M₁ with the moments of both, in the strength
    # and in semi_rigid.
    opposite: InputId

class InputConnection_design_iteration(TypedDict, total=False):
    """Of the checks with semi_rigid."""
    # Largest change of a stiffness, relative.
    tolerance: float
    max_iterations: int

class InputConnection_designRequired(TypedDict):
    # As in the method connections, without actions.
    pieces: InputConnections
    checks: list[InputConnection_check]

class InputConnection_design(InputConnection_designRequired, total=False):
    """Experimental. Connections and base plates under the forces of the analysis that act together
    at the face of the member, in every case and combination of strength. With a spectrum, only
    the axial force and both moments of a member are known to act together, so each of these
    states comes with every pair of extremes of the shears and the torsion, on the safe side."""
    # Of the checks with semi_rigid.
    iteration: InputConnection_design_iteration

class InputLoad_envelopeRequired(TypedDict):
    id: str
    # On a tie, the first one governs.
    of: list[str]

class InputLoad_envelope(InputLoad_envelopeRequired, total=False):
    """Experimental. Greatest and least value of each response over some cases and combinations of
    any analysis that gives forces, with what causes it and what acts at the same time. It covers
    nodes, members, shells, stories, strips, and ground."""
    # Places of members[].stations, evenly spaced from end to end, with the greatest and the least
    # of every case there. Each load at a point of the member adds two: its own, with the forces
    # before it, and the next number, with those after it. Without it, those that all the cases
    # share. extremes has the peaks wherever they are.
    stations: int

class InputSteel_design(TypedDict):
    """Experimental. Steel members compared with the forces of the analysis in every station of the
    cases and combinations of strength. The profiles do not change the stiffness of the model.
    With a spectrum, the forces that act together are compared row by row, and with timeHistory,
    peak1, peak2…; supports take then a uniform moment for a spectrum, on the safe side."""
    profiles: list[InputSteel_profile]
    steels: list[InputSteel_grade]
    rules: list[InputSteel_rules]
    members: list[InputSteel_group]

class InputMotion_record(TypedDict):
    """Accelerations at equal steps, m/s² and s."""
    id: str
    step: float  # s
    accelerations: list[float]  # m/s²

class InputSlope_soil_consolidated_undrained(TypedDict):
    cohesion: float  # Pa
    friction_angle: float  # rad

class InputSlope_soilRequired(TypedDict):
    id: str
    unit_weight: float  # N/m³

class InputSlope_soil(InputSlope_soilRequired, total=False):
    """Soil of slopes, SI and rad. It takes friction_angle, with cohesion 0 unless given, in
    effective stresses; or undrained_strength in total stresses, which strength_gradient, Pa/m,
    increases with the depth below the surface, the top of the region, or the level
    strength_level. saturated_unit_weight, with the water, is needed when a state has water. The
    pore pressure is that of the water of each state, unless pore_pressure_ratio gives it as a
    part of the weight above, or dry leaves it out. consolidated_undrained marks a soil that does
    not drain in the states with consolidated_in: the line c + σ tan φ that touches the circles of
    total stress of undrained triaxial tests on samples consolidated the same all around. It goes
    with the effective friction_angle."""
    saturated_unit_weight: float  # N/m³
    cohesion: float  # Pa
    friction_angle: float  # rad
    undrained_strength: float  # Pa
    strength_gradient: float  # Pa/m
    strength_from: Literal['surface', 'region_top', 'level']
    strength_level: float  # m
    pore_pressure_ratio: float
    dry: bool
    consolidated_undrained: InputSlope_soil_consolidated_undrained

class InputSlope_anchor_bond(TypedDict):
    length: float  # m
    resistance: float  # N/m²

class InputSlope_anchorRequired(TypedDict):
    id: str
    head: list[float]  # m
    end: list[float]  # m
    force: float  # N/m
    action: Literal['active', 'passive']

class InputSlope_anchor(InputSlope_anchorRequired, total=False):
    """Anchor or nail from head to end, m. force is that of one over their spacing, N/m. active
    applies all of it, and passive divides it by the factor of safety, like the soil. bond limits
    it to resistance, N/m per metre of slope, along what lies beyond the slip surface of its last
    length. The bond before the surface holds the mass too: head_strength, what the head and the
    facing hold, N/m, with that bond is the third limit; without it the head holds everything. A
    geogrid is an anchor bonded along its whole length."""
    bond: InputSlope_anchor_bond
    head_strength: float  # N/m

class InputSlope_state_waterRequired(TypedDict):
    line: list[list[float]]  # m
    unit_weight: float  # N/m³

class InputSlope_state_water(InputSlope_state_waterRequired, total=False):
    pressure: Literal['piezometric', 'parallel_flow']

InputSlope_state_surcharges = TypedDict("InputSlope_state_surcharges", {
    "from": "float",  # m
    "to": "float",  # m
    "pressure": "float",  # Pa
})

class InputSlope_state_crackRequired(TypedDict):
    depth: float  # m

class InputSlope_state_crack(InputSlope_state_crackRequired, total=False):
    water_height: float  # m
    water_unit_weight: float  # N/m³

class InputSlope_state_seismicRequired(TypedDict):
    horizontal: float

class InputSlope_state_seismic(InputSlope_state_seismicRequired, total=False):
    vertical: float

class InputSlope_state_replacements(TypedDict):
    soil: str
    by: str

class InputSlope_stateRequired(TypedDict):
    id: str

class InputSlope_state(InputSlope_stateRequired, total=False):
    """What acts on a slope besides its weight. The water line goes from side to side of the ground,
    above it where water stands; piezometric, unless given, takes the vertical depth below it.
    surcharges are vertical, Pa, between two x. The crack ends the slip surface uphill, where the
    ground is as deep as it. seismic has the coefficients of the weight; vertical is positive when
    it lightens the soil. replacements puts, in this state, the soil by in the regions of soil:
    undrained strengths at the end of construction, for example. consolidated_in names another
    state, whose water the ground had when it consolidated: this one is then a rapid drawdown, in
    the three stages of Duncan, Wright, and Wong, or, with the same water and seismic, an
    earthquake with undrained strengths. The surcharges of this state act in all the stages, and
    seismic only after the first. required_factor adds states to the result."""
    water: InputSlope_state_water
    surcharges: list[InputSlope_state_surcharges]
    crack: InputSlope_state_crack
    seismic: InputSlope_state_seismic
    replacements: list[InputSlope_state_replacements]
    consolidated_in: str
    required_factor: float

class InputSlope_surfaceRequired(TypedDict):
    id: str

class InputSlope_surface(InputSlope_surfaceRequired, total=False):
    """Slip surface: center and radius of a circle, or the points of a polyline from ground to ground
    by increasing or decreasing x. With points, fellenius and bishop need the axis of their
    moments. refine also moves a polyline to a lower factor, with the other methods."""
    center: list[float]  # m
    radius: float  # m
    points: list[list[float]]  # m
    axis: list[float]  # m
    refine: bool

class InputSlope_searchRequired(TypedDict):
    toe: list[float]  # m
    crest: list[float]  # m

class InputSlope_search(InputSlope_searchRequired, total=False):
    """Search of the critical circle among those that leave the ground in these two ranges of x, m.
    minimum_depth, vertical, leaves out the shallow slides. divisions, 12 unless given, is the
    finesse of the first grid. refine_vertices also turns the circle into a polyline and moves it
    to a lower factor, except in fellenius and bishop."""
    minimum_depth: float  # m
    divisions: int
    refine_vertices: int

class InputSlope_regions(TypedDict):
    soil: str
    outline: list[list[float]]  # m

class InputSlopeRequired(TypedDict):
    id: str
    regions: list[InputSlope_regions]
    states: list[InputSlope_state]
    methods: list[Literal['fellenius', 'bishop', 'janbu', 'spencer', 'morgenstern_price']]

class InputSlope(InputSlopeRequired, total=False):
    """Slope per metre, [x, y] in m with y upward. The regions fill the section without holes or
    overlaps, down to where no slide goes. Every method solves every state on each of surfaces, on
    the critical circle of search, or both. side_force is the function of morgenstern_price, [t,
    f] from t = 0 at the upper end to 1 at the toe; without it, half a sine. slices is 40 unless
    given. critical_acceleration adds the horizontal coefficient that brings each factor to 1 and,
    with records, the displacement of Newmark. forces adds those of every slice. anchor_forces
    writes the force of each anchor that crosses the surface, and what limits it."""
    side_force: list[list[float]]
    anchors: list[InputSlope_anchor]
    surfaces: list[InputSlope_surface]
    search: InputSlope_search
    slices: int
    critical_acceleration: bool
    forces: bool
    anchor_forces: bool

class InputInfinite_slope_seepageRequired(TypedDict):
    height: float  # m
    unit_weight: float  # N/m³

class InputInfinite_slope_seepage(InputInfinite_slope_seepageRequired, total=False):
    flow: float  # rad

class InputInfinite_slope_seismicRequired(TypedDict):
    horizontal: float

class InputInfinite_slope_seismic(InputInfinite_slope_seismicRequired, total=False):
    vertical: float

class InputInfinite_slopeRequired(TypedDict):
    id: str
    inclination: float  # rad
    depth: float  # m
    unit_weight: float  # N/m³
    friction_angle: float  # rad

class InputInfinite_slope(InputInfinite_slopeRequired, total=False):
    """Long slope that slides on a plane parallel to its face at a vertical depth, m, rad, Pa, and
    N/m³. The pore pressure there is pore_pressure, or that of a steady flow whose surface is
    height above the plane, with flow the angle that it leaves the face with, rad, 0 for a flow
    parallel to it."""
    cohesion: float  # Pa
    pore_pressure: float  # Pa
    seepage: InputInfinite_slope_seepage
    seismic: InputInfinite_slope_seismic

class InputSlopes_options(TypedDict, total=False):
    """Experimental. Stability of slopes by limit equilibrium, with every method asked for. The
    structural model, cases, and combinations must be empty. It needs slopes, infinite_slopes, or
    both. records give the displacement of Newmark and need gravity, m/s². Nothing is factored."""
    soils: list[InputSlope_soil]
    slopes: list[InputSlope]
    infinite_slopes: list[InputInfinite_slope]
    records: list[InputMotion_record]
    gravity: float  # m/s²

class InputLiquefaction_ground_layersRequired(TypedDict):
    thickness: float  # m
    unit_weight: float  # N/m³

class InputLiquefaction_ground_layers(InputLiquefaction_ground_layersRequired, total=False):
    saturated_unit_weight: float  # N/m³

class InputLiquefaction_ground(TypedDict):
    """Weights that give the vertical stresses, N/m³ and m, from the surface down."""
    water_depth: float  # m
    water_unit_weight: float  # N/m³
    layers: list[InputLiquefaction_ground_layers]

class InputLiquefaction_layerRequired(TypedDict):
    id: str
    top: float  # m
    bottom: float  # m

class InputLiquefaction_layer(InputLiquefaction_layerRequired, total=False):
    """Layer with one field measurement, at depth, its middle unless given, m. The vertical stresses
    there, Pa, come from the ground of the profile unless given. blows is N60, without overburden
    correction; tip and sleeve are the resistances of the cone, Pa; velocity, that of the shear
    waves, m/s, with cementation, its factor for age, 1 for uncemented soils of the Holocene.
    fines is a fraction, 0 unless given, which is safe. reduction replaces the stress reduction of
    the correlation. excluded marks a soil that cannot liquefy, such as a clay."""
    depth: float  # m
    total_stress: float  # Pa
    effective_stress: float  # Pa
    blows: float
    tip: float  # Pa
    sleeve: float  # Pa
    velocity: float  # m/s
    cementation: float
    fines: float
    reduction: float
    overburden_exponent: float
    excluded: bool

class InputLiquefaction_profileRequired(TypedDict):
    id: str
    layers: list[InputLiquefaction_layer]
    correlations: list[Literal['youd_spt', 'youd_cpt', 'andrus_stokoe', 'boulanger_idriss_spt', 'boulanger_idriss_cpt']]

class InputLiquefaction_profile(InputLiquefaction_profileRequired, total=False):
    """Layers from the surface down. Every correlation assesses all of them that are not excluded or
    above the water of ground, so each one needs its measurement. overburden_exponent, for
    youd_spt and youd_cpt, is 0.7 to 0.8 for loose sands and 0.6 to 0.7 for dense ones; a layer
    may have its own. magnitude_scaling is that of Youd and of Andrus and Stokoe under a magnitude
    of 7.5; idriss, unless given, is the safe end."""
    ground: InputLiquefaction_ground
    overburden_exponent: float
    magnitude_scaling: Literal['idriss', 'andrus_stokoe']

class InputLiquefaction_options_earthquakes(TypedDict):
    id: str
    acceleration: float
    magnitude: float

class InputLiquefaction_options(TypedDict):
    """Experimental. Liquefaction of level ground by the simplified procedure of Seed and Idriss, for
    every earthquake and correlation. acceleration is the peak one at the surface over gravity.
    The structural model, cases, and combinations must be empty."""
    earthquakes: list[InputLiquefaction_options_earthquakes]
    profiles: list[InputLiquefaction_profile]

class InputWall_lawRequired(TypedDict):
    coefficient: float

class InputWall_law(InputWall_lawRequired, total=False):
    """Horizontal pressure: coefficient times the vertical stress plus constant, Pa, which is
    negative for the active pressure of a cohesion."""
    constant: float  # Pa

class InputSheet_wall_layerRequired(TypedDict):
    thickness: float  # m
    unit_weight: float  # N/m³

class InputSheet_wall_layer(InputSheet_wall_layerRequired, total=False):
    """Layer of soil from the top of the wall down, SI and rad, the same on both sides.
    friction_angle and cohesion, or undrained_strength in total stresses, give the pressures of
    Rankine; undrained_strength is that at the top of the layer, and strength_gradient, Pa/m, what
    it grows with the depth in it. active and passive replace them, for example with wall
    friction. saturated_unit_weight, with the water, is needed when there is water. at_rest, the
    coefficient before the wall moves, and subgrade, the modulus of subgrade reaction, Pa/m, are
    for staged."""
    saturated_unit_weight: float  # N/m³
    friction_angle: float  # rad
    cohesion: float  # Pa
    undrained_strength: float  # Pa
    strength_gradient: float  # Pa/m
    active: InputWall_law
    passive: InputWall_law
    at_rest: float
    subgrade: float  # Pa/m

class InputSheet_wall_conditions_pressures(TypedDict):
    top: float  # m
    bottom: float  # m
    at_top: float  # Pa
    at_bottom: float  # Pa

class InputSheet_wall_conditionsRequired(TypedDict):
    excavation: float  # m

class InputSheet_wall_conditions(InputSheet_wall_conditionsRequired, total=False):
    """Depths from the top of the wall, m, and uniform loads on the ground behind and in the
    excavation, Pa. Without its depth there is no water at that side. seepage makes it flow around
    the toe instead of standing still. pressures are any others toward the excavation, Pa, linear
    between two depths."""
    surcharge: float  # Pa
    excavation_surcharge: float  # Pa
    water_behind: float  # m
    water_front: float  # m
    seepage: bool
    pressures: list[InputSheet_wall_conditions_pressures]

class InputSheet_wall_stateRequired(TypedDict):
    id: str
    conditions: InputSheet_wall_conditions
    passive_factor: float

class InputSheet_wall_state(InputSheet_wall_stateRequired, total=False):
    """Excavation for limit equilibrium. passive_factor multiplies the passive pressure: 1 gives the
    wall that is about to fail. support_depth, m, is for free_earth and fixed_earth."""
    support_depth: float  # m

class InputSheet_wall_supportRequired(TypedDict):
    id: str
    depth: float  # m
    stiffness: float  # N/m²

class InputSheet_wall_support(InputSheet_wall_supportRequired, total=False):
    """Strut or anchor, horizontal, per metre of wall: N/m² and N/m. Without strength it never
    yields."""
    preload: float  # N/m
    strength: float  # N/m

class InputSheet_wall_stageRequired(TypedDict):
    id: str
    conditions: InputSheet_wall_conditions

class InputSheet_wall_stage(InputSheet_wall_stageRequired, total=False):
    """Stage of the work. remove takes away supports of previous stages, and place adds others once
    it is excavated: during it they only have their preload."""
    place: list[InputSheet_wall_support]
    remove: list[str]

class InputSheet_wall_stagedRequired(TypedDict):
    length: float  # m
    stiffness: float  # N·m²/m
    mesh: float  # m
    stages: list[InputSheet_wall_stage]

class InputSheet_wall_staged(InputSheet_wall_stagedRequired, total=False):
    """Elastic wall on springs that yield at the active and passive pressures, stage by stage with
    memory. stiffness is E·I, N·m²/m, mesh the longest piece of the wall, m, and initial_water the
    depth of the water before the works, m. soil_pressures adds those of both sides."""
    initial_water: float  # m
    soil_pressures: bool

class InputSheet_wallRequired(TypedDict):
    id: str
    layers: list[InputSheet_wall_layer]

class InputSheet_wall(InputSheet_wallRequired, total=False):
    """Embedded wall per metre. methods find by limit equilibrium the least depth of the toe in each
    of states, and stations is the number of equal parts of the wall where they give the shear and
    the moment, 20 unless given. staged is the elastic wall by stages. It takes one of them or
    both."""
    water_unit_weight: float  # N/m³
    methods: list[Literal['cantilever', 'cantilever_blum', 'free_earth', 'fixed_earth']]
    states: list[InputSheet_wall_state]
    stations: int
    staged: InputSheet_wall_staged

class InputExcavation_bottomRequired(TypedDict):
    id: str
    excavation: float  # m
    width: float  # m
    unit_weight: float  # N/m³
    strength: float  # Pa

class InputExcavation_bottom(InputExcavation_bottomRequired, total=False):
    """Bottom of a braced excavation in clay, in total stresses. strength is the undrained one under
    the bottom, Pa, and side_strength that of the ground beside the excavation, 0 unless given.
    Without length it is endless. firm_depth is that of a firm layer under the bottom, m."""
    length: float  # m
    surcharge: float  # Pa
    side_strength: float  # Pa
    firm_depth: float  # m

class InputExcavation_piping(TypedDict):
    """Water that goes up into a wide excavation: head between both sides and depth of the wall under
    the bottom, m."""
    id: str
    head: float  # m
    embedment: float  # m
    saturated_unit_weight: float  # N/m³
    water_unit_weight: float  # N/m³

class InputAnchor_lengthRequired(TypedDict):
    id: str
    depth: float  # m
    wedge_depth: float  # m
    friction_angle: float  # rad

class InputAnchor_length(InputAnchor_lengthRequired, total=False):
    """Head of an anchor and foot of the wedge that it must cross, depths in m, with the angle of the
    anchor under the horizontal and that of the soil, rad."""
    inclination: float  # rad

class InputSheet_walls_options(TypedDict, total=False):
    """Experimental. Embedded walls, cantilever, anchored, or strutted, and the bottom of their
    excavation. The structural model, cases, and combinations must be empty. It needs at least one
    of the lists."""
    walls: list[InputSheet_wall]
    bottoms: list[InputExcavation_bottom]
    piping: list[InputExcavation_piping]
    anchors: list[InputAnchor_length]

class InputSoil_curve(TypedDict):
    """Points [strain, modulus, damping] by increasing shear strain: the modulus over that of small
    strain, and all of them as fractions, not percentages."""
    id: str
    points: list[list[float]]

class InputSite_layerRequired(TypedDict):
    id: str
    thickness: float  # m
    density: float  # kg/m³
    velocity: float  # m/s

class InputSite_layer(InputSite_layerRequired, total=False):
    """Layer of soil with its shear wave velocity at small strain, SI. curve, one of curves, gives
    its modulus and damping; or damping, as a fraction, one that does not change."""
    curve: str
    damping: float

class InputSite_column_rockRequired(TypedDict):
    kind: Literal['elastic', 'rigid']

class InputSite_column_rock(InputSite_column_rockRequired, total=False):
    density: float  # kg/m³
    velocity: float  # m/s
    damping: float

class InputSite_column(TypedDict):
    """Layers from the surface down over the rock. An elastic rock needs density and velocity, and
    its damping is 0 unless given; a rigid one takes none of them."""
    id: str
    layers: list[InputSite_layer]
    rock: InputSite_column_rock

class InputSite_recordRequired(TypedDict):
    id: str
    step: float  # s
    accelerations: list[float]  # m/s²
    place: Literal['outcrop', 'within']
    strain_ratio: float

class InputSite_record(InputSite_recordRequired, total=False):
    """Accelerations of the rock at equal steps, m/s² and s, times factor, 1 unless given. outcrop is
    on rock at the surface and within at the top of the rock under the soil. strain_ratio is the
    strain that enters the curves over the largest one, often 0.65 or (M - 1)/10."""
    factor: float

class InputSpectrum_recordRequired(TypedDict):
    id: str
    time_step: float  # s
    accelerations: list[float]  # m/s²

class InputSpectrum_record(InputSpectrum_recordRequired, total=False):
    """Accelerations of the ground at equal steps from t = 0, times factor, 1 unless given. Between
    them they change in a straight line."""
    factor: float

class InputRecord_spectrum_options(TypedDict):
    """Experimental. Response spectra of records: the greatest responses of an oscillator of each
    period, with each damping ratio, also after the record. A period of 0 is a rigid body. The
    structural model, cases, and combinations must be empty."""
    records: list[InputSpectrum_record]
    damping: list[float]
    periods: list[float]  # s

class InputSoil_test_ground(TypedDict):
    """Weights of a borehole, that give the vertical stresses of the tests at a depth."""
    id: str
    profile: InputLiquefaction_ground

class InputSoil_test_sampleRequired(TypedDict):
    id: str

class InputSoil_test_sample(InputSoil_test_sampleRequired, total=False):
    """Sample of a laboratory. Contents, limits, and saturation are fractions. At most three of
    water_content, specific_gravity, void_ratio, saturation, unit_weight, and dry_unit_weight,
    that do not repeat each other, give the rest. void_range has the least and greatest void
    ratios, for the relative density. sieves, rows of size, m, and fraction finer, give the groups
    of the unified system and of AASHTO, with the limits unless the soil is not plastic. organic:
    its liquid limit falls under three quarters after drying in the oven. assumed names the fields
    that nobody measured. mean_stress is (σ'v + 2·σ'h)/3, for hardin."""
    water_content: float
    specific_gravity: float
    void_ratio: float
    saturation: float
    unit_weight: float  # N/m³
    dry_unit_weight: float  # N/m³
    void_range: list[float]
    sieves: list[list[float]]  # [m, 1]
    liquid_limit: float
    plastic_limit: float
    organic: bool
    effective_stress: float  # Pa
    mean_stress: float  # Pa
    overconsolidation: float
    correlations: list[Literal['tiwari_ajmera', 'sorensen_okkels', 'sorensen_okkels_low', 'jamiolkowski', 'hardin']]
    assumed: list[Literal['water_content', 'specific_gravity', 'void_ratio', 'saturation', 'unit_weight', 'dry_unit_weight', 'liquid_limit', 'plastic_limit']]

class InputSoil_test_blowsRequired(TypedDict):
    id: str
    blows: float
    energy_ratio: float

class InputSoil_test_blows(InputSoil_test_blowsRequired, total=False):
    """Standard penetration test: blows per 0.3 m as counted, and energy_ratio, the fraction of the
    energy that reaches the rods. Factors not given are 1; rod_length and borehole_diameter take
    them from the table of Skempton. overburden brings N60 to 100 kPa, by boulanger_idriss with
    fines, a fraction. The effective stress is given or comes from ground and depth. kulhawy_mayne
    needs mean_size, that of half of the sand, age in years, and overconsolidation."""
    rod_length: float  # m
    borehole_diameter: float  # m
    rod_factor: float
    borehole_factor: float
    sampler_factor: float
    ground: str
    depth: float  # m
    effective_stress: float  # Pa
    overburden: Literal['liao_whitman', 'boulanger_idriss']
    fines: float
    mean_size: float  # m
    age: float
    overconsolidation: float
    correlations: list[Literal['hatanaka_uchida', 'kulhawy_mayne', 'wair', 'wair_clay', 'wair_sand']]

class InputSoil_test_coneRequired(TypedDict):
    id: str
    tip: float  # Pa
    sleeve: float  # Pa

class InputSoil_test_cone(InputSoil_test_coneRequired, total=False):
    """One reading of the cone. pore is the pressure behind it, with area_ratio, to correct the tip;
    without them the tip counts as it was read. Both stresses are given or come from ground and
    depth. robertson_friction needs constant_volume_angle, some 33° in quartz sands,
    robertson_cabal, specific_gravity, and the correlation cone_factor, that of the site."""
    pore: float  # Pa
    area_ratio: float
    ground: str
    depth: float  # m
    total_stress: float  # Pa
    effective_stress: float  # Pa
    constant_volume_angle: float  # rad
    cone_factor: float
    specific_gravity: float
    correlations: list[Literal['robertson_campanella', 'kulhawy_mayne_friction', 'robertson_friction', 'mayne_friction', 'cone_factor', 'robertson_strength', 'mayne_peuchen', 'kulhawy_mayne_preconsolidation', 'robertson_yield', 'robertson_density', 'robertson_cabal', 'robertson_constrained', 'robertson_young', 'robertson_velocity', 'mayne_velocity', 'robertson_blows']]

class InputSoil_test_waveRequired(TypedDict):
    id: str
    velocity: float  # m/s

class InputSoil_test_wave(InputSoil_test_waveRequired, total=False):
    """Shear wave velocity. With density it gives the shear modulus at small strain, density times
    its square."""
    density: float  # kg/m³
    correlations: list[Literal['dickenson']]

class InputSoil_test_oedometerRequired(TypedDict):
    id: str
    recompression: list[list[float]]  # [Pa, 1]
    compression: list[list[float]]  # [Pa, 1]

class InputSoil_test_oedometer(InputSoil_test_oedometerRequired, total=False):
    """Readings of an oedometer on each branch, rows of effective stress and void ratio. Each branch
    has a line against the logarithm of the stress; those of recompression and compression meet at
    the preconsolidation. Which readings are on each branch is for the caller to say."""
    swelling: list[list[float]]  # [Pa, 1]

class InputSoil_test_strengthRequired(TypedDict):
    id: str
    kind: Literal['direct', 'triaxial']
    specimens: list[list[float]]  # [Pa, Pa]

class InputSoil_test_strength(InputSoil_test_strengthRequired, total=False):
    """Specimens at failure: normal and shear stress, direct, or minor and major principal stress,
    triaxial. Least squares give the cohesion and the friction angle, in effective stresses if
    these are. With cohesionless the line has no cohesion."""
    cohesionless: bool

class InputSoil_tests_options(TypedDict, total=False):
    """Experimental. From field and laboratory tests to the data of a calculation: weights and voids,
    groups of soils, corrected blows and cone, and lines fitted to laboratory tests. A correlation
    is used only where its name is asked. Without water_unit_weight it is 9810 N/m³. The
    structural model, cases, and combinations must be empty."""
    water_unit_weight: float  # N/m³
    grounds: list[InputSoil_test_ground]
    samples: list[InputSoil_test_sample]
    blow_counts: list[InputSoil_test_blows]
    cones: list[InputSoil_test_cone]
    shear_waves: list[InputSoil_test_wave]
    oedometers: list[InputSoil_test_oedometer]
    shear_strengths: list[InputSoil_test_strength]

class InputStone_column_layerRequired(TypedDict):
    thickness: float  # m
    modulus: float  # Pa
    unit_weight: float  # N/m³

class InputStone_column_layer(InputStone_column_layerRequired, total=False):
    """Soil between the columns. modulus is the constrained one, the inverse of mv. unit_weight is
    the submerged one under water. Without poisson it is 1/3, that of the charts of Priebe;
    without friction_angle or cohesion they are 0. undrained_strength is for bulging."""
    poisson: float
    friction_angle: float  # rad
    cohesion: float  # Pa
    undrained_strength: float  # Pa

class InputStone_column_bulging(TypedDict):
    """Bulging by Barksdale and Bachus: bearing_factor times the undrained strength is the stress on
    the column near the top; they give 18 for soft clays with a plasticity index over 30 and 22
    for others. stress_ratio is the most that the column takes over the soil."""
    bearing_factor: float
    stress_ratio: float

class InputStone_columnsRequired(TypedDict):
    id: str
    diameter: float  # m
    friction_angle: float  # rad
    modulus: float  # Pa
    unit_weight: float  # N/m³
    load: float  # Pa
    layers: list[InputStone_column_layer]

class InputStone_columns(InputStone_columnsRequired, total=False):
    """Wide grid of stone columns by Priebe (1995). The grid goes as layout and spacing or as
    cell_area, the ground of one column. friction_angle, the constrained modulus and unit_weight,
    submerged under water, are of the stone. load is an even pressure. layers go along the
    columns, from the top down."""
    layout: Literal['triangle', 'square']
    spacing: float  # m
    cell_area: float  # m²
    bulging: InputStone_column_bulging

class InputRigid_inclusion_platform(TypedDict):
    """Granular platform over the heads. modulus is the constrained one, and friction_angle that at
    constant volume."""
    thickness: float  # m
    modulus: float  # Pa
    pressuremeter_modulus: float  # Pa
    unit_weight: float  # N/m³
    friction_angle: float  # rad

class InputRigid_inclusion_layer(TypedDict):
    """Soil under the heads. modulus is the constrained one. The pressuremeter modulus and ground,
    silt and clay, sand and gravel, or chalk and marl, give the friction against the movement by
    Frank and Zhao, up to shaft_friction."""
    thickness: float  # m
    modulus: float  # Pa
    pressuremeter_modulus: float  # Pa
    shaft_friction: float  # Pa
    ground: Literal['fine', 'coarse', 'chalk']

class InputRigid_inclusionsRequired(TypedDict):
    id: str
    diameter: float  # m
    length: float  # m
    young_modulus: float  # Pa
    toe_resistance: float  # Pa
    installation: Literal['bored', 'driven_closed', 'driven_open']
    platform: InputRigid_inclusion_platform
    layers: list[InputRigid_inclusion_layer]
    load: float  # Pa
    top: Literal['slab', 'fill']

class InputRigid_inclusions(InputRigid_inclusionsRequired, total=False):
    """Cell of a wide grid of rigid inclusions under a platform, by the load transfer of ASIRI. The
    grid goes as layout and spacing or as cell_area. toe_resistance is the largest stress under
    the toe. layers go from the heads to the firm ground, and may go on under the toe. load is an
    even pressure on the platform, that adds its weight. top: a slab settles evenly, a fill loads
    evenly. Without max_element it is 1/400 of the platform and the length."""
    layout: Literal['triangle', 'square']
    spacing: float  # m
    cell_area: float  # m²
    max_element: float  # m

class InputGround_improvement_options(TypedDict, total=False):
    """Experimental. Ground improved with stone columns or rigid inclusions under a wide load:
    settlement, stress on the columns, strength of both as one soil, and forces of the inclusions.
    The structural model, cases, and combinations must be empty."""
    stone_columns: list[InputStone_columns]
    rigid_inclusions: list[InputRigid_inclusions]

class InputBase_springsRequired(TypedDict):
    id: InputId
    nodes: list[InputId]
    width_x: float
    width_y: float
    shear_modulus: float
    poisson: float

class InputBase_springs(InputBase_springsRequired, total=False):
    """Six linear springs of the ground under a rigid rectangular footing, for Ux, Uy, Uz, Rx, Ry,
    and Rz, D3, from its node to the ground or between two nodes at the same place. They take six
    ids from id on, in the namespace of members, and are springs like the others. width_x and
    width_y are the sides, m, along X and Y or along the first two rows of rotation. depth, m, is
    that of the base with firm ground against its sides, 0 unless given. shear_modulus, Pa, and
    poisson are of the ground. density, kg/m³, and frequency, 1/s, go together and give the
    stiffness at that frequency; without them it is static."""
    depth: float
    rotation: list[list[float]]
    density: float
    frequency: float

class InputSoil_structure_massRequired(TypedDict):
    id: str
    direction: Literal['x', 'y']
    mass: float  # kg
    height: float  # m
    damping: float

class InputSoil_structure_mass(InputSoil_structure_massRequired, total=False):
    """Structure as one mass, kg, that moves with its mode along x or y, at a height, m, over the
    base of the footing. period, s, or stiffness, N/m, and damping, a part of critical, are those
    with a fixed base. damping_exponent is 2, for hysteresis, unless given, or 3 for viscous
    damping."""
    period: float  # s
    stiffness: float  # N/m
    damping_exponent: float

class InputSoil_structure_foundationRequired(TypedDict):
    id: str
    width_x: float  # m
    width_y: float  # m
    shear_modulus: float  # Pa
    poisson: float
    density: float  # kg/m³

class InputSoil_structure_foundation(InputSoil_structure_foundationRequired, total=False):
    """Rigid rectangular footing on a half space. shear_modulus, Pa, and soil_damping, a part of
    critical, 0 unless given, are those of the ground at the strain of the earthquake. depth, m,
    is that of the base with firm ground against its sides. It needs frequencies, 1/s, or
    structures."""
    depth: float  # m
    soil_damping: float
    frequencies: list[float]  # 1/s
    structures: list[InputSoil_structure_mass]

class InputSoil_structure_options(TypedDict):
    """Experimental. Ground under footings that shake: stiffness and dashpots by frequency, and the
    longer period and the damping of a structure of one mass on them. The structural model, cases,
    and combinations must be empty."""
    foundations: list[InputSoil_structure_foundation]

class InputSite_response_optionsRequired(TypedDict):
    columns: list[InputSite_column]
    records: list[InputSite_record]

class InputSite_response_options(InputSite_response_optionsRequired, total=False):
    """Experimental. Response of level layers of soil to every record by the equivalent linear
    method. The structural model, cases, and combinations must be empty. tolerance is the relative
    change of modulus and damping that ends the iteration, 0.001 unless given, and max_iterations
    100. frequencies, Hz, ask for the amplification of the surface over the record, and histories
    for the accelerations of the surface."""
    curves: list[InputSoil_curve]
    tolerance: float
    max_iterations: int
    frequencies: list[float]  # 1/s
    histories: bool

class InputPile_layer_alphaRequired(TypedDict):
    adhesion: float

class InputPile_layer_alpha(InputPile_layer_alphaRequired, total=False):
    """Total stresses: the shaft holds adhesion times undrained_strength, and a toe in this layer,
    bearing_factor, Nc, times it."""
    bearing_factor: float

class InputPile_layer_beta(TypedDict, total=False):
    """Effective stresses: the shaft holds beta, or earth_pressure times the tangent of
    interface_angle, rad, times the effective vertical stress, up to limit, Pa. bearing_factor is
    Nq, for a toe in this layer."""
    beta: float
    earth_pressure: float
    interface_angle: float  # rad
    limit: float  # Pa
    bearing_factor: float

class InputPile_layer_meyerhofRequired(TypedDict):
    blows: float

class InputPile_layer_meyerhof(InputPile_layer_meyerhofRequired, total=False):
    """Meyerhof, 1976, from the SPT: blows corrected for the overburden, and the ground of a toe in
    this layer."""
    ground: Literal['sand', 'silt']

class InputPile_layer_brown(TypedDict):
    """Brown, 2001, from the SPT: blows at 60 % of the energy."""
    blows: float

class InputPile_layer_eslami_fellenius(TypedDict):
    """Eslami and Fellenius, 1997, from the CPT: shaft coefficient of the ground."""
    coefficient: float

class InputPile_layer_nottingham_schmertmann(TypedDict):
    """Nottingham and Schmertmann, 1975, from the CPT: shaft friction over sleeve friction."""
    ratio: float
    ground: Literal['sand', 'clay']

class InputPile_layer_p_yRequired(TypedDict):
    kind: Literal['matlock', 'reese', 'points']

class InputPile_layer_p_y(InputPile_layer_p_yRequired, total=False):
    """p-y curves for static load. matlock, soft clay, takes undrained_strength, epsilon_50, and j.
    reese, sand, takes friction_angle, subgrade_modulus, N/m³, and factors, rows of depth over
    width, A, and B. points has rows of displacement, m, from [0, 0, 0], and resistance at the top
    and at the bottom of the layer, N/m."""
    epsilon_50: float
    j: float
    subgrade_modulus: float  # N/m³
    factors: list[list[float]]
    points: list[list[float]]  # [m, N/m, N/m]

class InputPile_layer_t_zRequired(TypedDict):
    kind: Literal['sand', 'clay', 'points']

class InputPile_layer_t_z(InputPile_layer_t_zRequired, total=False):
    """Shape of the t-z curves. sand and clay are those of API RP 2GEO with their movement at the
    peak, m, and clay with residual, the part left after it. points has rows of movement, m, and
    part of the largest friction, from 0 to 1."""
    peak: float  # m
    residual: float
    points: list[list[float]]  # [m, 1]

class InputPile_layerRequired(TypedDict):
    thickness: float  # m
    unit_weight: float  # N/m³

class InputPile_layer(InputPile_layerRequired, total=False):
    """Layer from the ground surface down, SI and rad. Each method of capacity takes the data with
    its name. undrained_strength, Pa, at the top and at the bottom of the layer.
    saturated_unit_weight, with the water, is needed under the water table. tension_ratio is the
    shaft friction in tension over that in compression, needed by a pile that pulls except with
    brown, which has its own. side_resistance, Pa, is that of the ground against itself beside a
    block, instead of undrained_strength. consolidation is for the settlement of a block."""
    saturated_unit_weight: float  # N/m³
    undrained_strength: list[float]  # Pa
    friction_angle: float  # rad
    tension_ratio: float
    # Total stresses: the shaft holds adhesion times undrained_strength, and a toe in this layer,
    # bearing_factor, Nc, times it.
    alpha: InputPile_layer_alpha
    # Effective stresses: the shaft holds beta, or earth_pressure times the tangent of
    # interface_angle, rad, times the effective vertical stress, up to limit, Pa. bearing_factor is
    # Nq, for a toe in this layer.
    beta: InputPile_layer_beta
    # Meyerhof, 1976, from the SPT: blows corrected for the overburden, and the ground of a toe in
    # this layer.
    meyerhof: InputPile_layer_meyerhof
    # Brown, 2001, from the SPT: blows at 60 % of the energy.
    brown: InputPile_layer_brown
    # Eslami and Fellenius, 1997, from the CPT: shaft coefficient of the ground.
    eslami_fellenius: InputPile_layer_eslami_fellenius
    # Nottingham and Schmertmann, 1975, from the CPT: shaft friction over sleeve friction.
    nottingham_schmertmann: InputPile_layer_nottingham_schmertmann
    side_resistance: list[float]  # Pa
    consolidation: InputFoundation_consolidation
    # p-y curves for static load. matlock, soft clay, takes undrained_strength, epsilon_50, and j.
    # reese, sand, takes friction_angle, subgrade_modulus, N/m³, and factors, rows of depth over
    # width, A, and B. points has rows of displacement, m, from [0, 0, 0], and resistance at the top
    # and at the bottom of the layer, N/m.
    p_y: InputPile_layer_p_y
    # Shape of the t-z curves. sand and clay are those of API RP 2GEO with their movement at the
    # peak, m, and clay with residual, the part left after it. points has rows of movement, m, and
    # part of the largest friction, from 0 to 1.
    t_z: InputPile_layer_t_z

class InputPile_soil_coneRequired(TypedDict):
    readings: list[list[float]]  # [m, Pa, Pa, Pa]

class InputPile_soil_cone(InputPile_soil_coneRequired, total=False):
    """Cone test: rows of depth, m, cone stress, sleeve friction, and pore pressure behind the cone,
    Pa. area_ratio is that of the cone, for eslami_fellenius."""
    area_ratio: float

class InputPile_soilRequired(TypedDict):
    id: str
    layers: list[InputPile_layer]

class InputPile_soil(InputPile_soilRequired, total=False):
    """Soil profile. Depths are from the ground surface."""
    water_depth: float  # m
    water_unit_weight: float  # N/m³
    # Cone test: rows of depth, m, cone stress, sleeve friction, and pore pressure behind the cone,
    # Pa. area_ratio is that of the cone, for eslami_fellenius.
    cone: InputPile_soil_cone

class InputPile_capacity_resistance_factors(TypedDict, total=False):
    shaft: float
    toe: float
    tension: float

class InputPile_capacityRequired(TypedDict):
    id: str
    shaft: list[Literal['none', 'alpha', 'beta', 'meyerhof', 'brown', 'eslami_fellenius', 'nottingham_schmertmann']]

class InputPile_capacity(InputPile_capacityRequired, total=False):
    """Capacity of a pile. shaft has one method for all the layers, or one for each from the surface
    to the toe; without toe it does not count. critical_depth, m, is where the stress of beta
    stops growing. toe_limit, Pa. displacement is for meyerhof; installation, factors of the shaft
    and of the toe, for brown; widths_above, widths over the toe that count, for eslami_fellenius.
    resistance_factors are 1 unless given. loads are those compared, all unless given."""
    toe: Literal['alpha', 'beta', 'meyerhof', 'brown', 'eslami_fellenius', 'nottingham_schmertmann']
    critical_depth: float  # m
    toe_limit: float  # Pa
    displacement: Literal['large', 'small']
    installation: list[float]
    widths_above: float
    resistance_factors: InputPile_capacity_resistance_factors
    loads: list[str]

class InputPile_loadsRequired(TypedDict):
    id: str

class InputPile_loads(InputPile_loadsRequired, total=False):
    """On the head, without the weight of the pile. axial is positive when it presses. moment is
    positive when it turns as a positive lateral force above the head."""
    axial: float  # N
    lateral: float  # N
    moment: float  # N·m

class InputPile_neutral_planeRequired(TypedDict):
    capacity: str

class InputPile_neutral_plane(InputPile_neutral_planeRequired, total=False):
    """Drag force of ground that settles, with the resistances of one of capacities without factors.
    negative_ratio multiplies the friction that hangs from the pile, and toe_ratio is the part of
    the toe that works; both are 1 unless given. loads are permanent ones, without factors."""
    negative_ratio: float
    toe_ratio: float
    loads: list[str]

class InputPile_settlementRequired(TypedDict):
    capacity: str

class InputPile_settlement(InputPile_settlementRequired, total=False):
    """Load against settlement with t-z and q-z curves, whose largest values are those of one of
    capacities without factors. toe_curve has rows of movement, m, and part of the toe resistance,
    from [0, 0]; that of API RP 2GEO unless given. ground has rows of depth and settlement of the
    ground, m; if it moves, every layer needs tension_ratio, because what hangs from the pile
    pulls it. toe_settlements, m, asks for points of the curve, and profile for the stations."""
    toe_curve: list[list[float]]  # [m, 1]
    ground: list[list[float]]  # m
    toe_settlements: list[float]  # m
    profile: bool
    loads: list[str]

class InputPile_lateral(TypedDict, total=False):
    """Lateral load on the p-y curves of the layers, with the axial load on the deflection. spring,
    N·m/rad, holds the rotation of the head."""
    head: Literal['free', 'fixed', 'spring']
    spring: float  # N·m/rad
    profile: bool
    loads: list[str]

class InputPile_bromsRequired(TypedDict):
    ground: Literal['clay', 'sand']
    yield_moment: float  # N·m
    head: Literal['free', 'fixed']

class InputPile_broms(InputPile_bromsRequired, total=False):
    """Ultimate lateral load by Broms, 1964, in uniform ground: clay with strength, Pa, or sand with
    its effective unit_weight, N/m³, and passive, Kp. yield_moment, N·m, is that of the section."""
    strength: float  # Pa
    unit_weight: float  # N/m³
    passive: float
    resistance_factor: float
    loads: list[str]

class InputPile_bucklingRequired(TypedDict):
    ground_displacement: float  # m

class InputPile_buckling(InputPile_bucklingRequired, total=False):
    """Axial load that buckles the pile, with its length out of the ground. The head turns as in
    lateral, and cannot move sideways if held. The ground is as stiff as the secant of the p-y
    curves at ground_displacement, m: the larger, the softer. p_multiplier lowers the curves for
    the other piles, 1 unless given."""
    head: Literal['free', 'fixed', 'spring']
    spring: float  # N·m/rad
    held: bool
    p_multiplier: float
    loads: list[str]

class InputPileRequired(TypedDict):
    id: str
    soil: str
    length: float  # m
    width: float  # m
    perimeter: float  # m
    toe_area: float  # m²

class InputPile(InputPileRequired, total=False):
    """One pile, SI. head_depth is below the ground surface, 0 unless given and negative if it stands
    out. perimeter is that in contact with the ground, and area, modulus, and inertia are those of
    the material. Without unit_weight the weight of the pile does not count. spacing, m, is that
    of its stations, half of width unless given."""
    head_depth: float  # m
    area: float  # m²
    modulus: float  # Pa
    inertia: float  # m⁴
    unit_weight: float  # N/m³
    spacing: float  # m
    loads: list[InputPile_loads]
    capacities: list[InputPile_capacity]
    # Drag force of ground that settles, with the resistances of one of capacities without factors.
    # negative_ratio multiplies the friction that hangs from the pile, and toe_ratio is the part of
    # the toe that works; both are 1 unless given. loads are permanent ones, without factors.
    neutral_plane: InputPile_neutral_plane
    # Load against settlement with t-z and q-z curves, whose largest values are those of one of
    # capacities without factors. toe_curve has rows of movement, m, and part of the toe resistance,
    # from [0, 0]; that of API RP 2GEO unless given. ground has rows of depth and settlement of the
    # ground, m; if it moves, every layer needs tension_ratio, because what hangs from the pile
    # pulls it. toe_settlements, m, asks for points of the curve, and profile for the stations.
    settlement: InputPile_settlement
    # Lateral load on the p-y curves of the layers, with the axial load on the deflection. spring,
    # N·m/rad, holds the rotation of the head.
    lateral: InputPile_lateral
    # Ultimate lateral load by Broms, 1964, in uniform ground: clay with strength, Pa, or sand with
    # its effective unit_weight, N/m³, and passive, Kp. yield_moment, N·m, is that of the section.
    broms: InputPile_broms
    # Axial load that buckles the pile, with its length out of the ground. The head turns as in
    # lateral, and cannot move sideways if held. The ground is as stiff as the secant of the p-y
    # curves at ground_displacement, m: the larger, the softer. p_multiplier lowers the curves for
    # the other piles, 1 unless given.
    buckling: InputPile_buckling

class InputPile_shape(TypedDict, total=False):
    """Either diameter or size, m, turned by angle, rad."""
    diameter: float  # m
    size: list[float]  # m
    angle: float  # rad

class InputPile_head_lateralRequired(TypedDict):
    displacement: float  # N/m

class InputPile_head_lateral(InputPile_head_lateralRequired, total=False):
    """Shear = displacement·y + coupling·y', and moment = coupling·y + rotation·y', with y' the slope
    down the pile. A long pile in uniform ground has the three positive."""
    coupling: float  # N/rad
    rotation: float  # N·m/rad

class InputPile_head_resistedRequired(TypedDict):
    compression: float  # N

class InputPile_head_resisted(InputPile_head_resistedRequired, total=False):
    """Largest forces of a pile, N, already with their factors."""
    tension: float  # N

class InputPile_headRequired(TypedDict):
    id: str
    tension: Literal['same', 'none', 'separates']

class InputPile_head(InputPile_headRequired, total=False):
    """Head shared by several piles. axial, N/m, and lateral, one plane for both or one for each, are
    its stiffness; what is not given comes from the curves of pile, one of piles, by iteration.
    Without either there is no lateral stiffness. axial_factor lowers the axial stiffness of pile
    and p_multipliers its p-y curves in planes 1 and 2, for the effect of the other piles; both
    are required when they apply. A pinned head turns freely in the cap. In tension it pulls with
    the same stiffness, takes none of the pull but stays in place, or separates from the cap.
    capacity is one of those of pile, or resisted has the numbers."""
    pile: str
    axial: float  # N/m
    lateral: list[InputPile_head_lateral]
    torsion: float  # N·m/rad
    pinned: bool
    axial_factor: float
    p_multipliers: list[float]
    capacity: str
    # Largest forces of a pile, N, already with their factors.
    resisted: InputPile_head_resisted
    shape: InputPile_shape

class InputPile_concrete_piles(TypedDict):
    """Section of the piles of one of heads. Its y goes along their plane 1, and z along plane 2.
    With the curves of a pile it is compared all along it; with stiffness from numbers, only at
    the head."""
    head: str
    section: str

class InputPile_concrete_cutsRequired(TypedDict):
    cut: str
    section: str

class InputPile_concrete_cuts(InputPile_concrete_cutsRequired, total=False):
    """One of sections of the cap, with a strip whose y goes along the cut, and z up. The shear is
    compared at shear_distance from it, m, toward its normal."""
    shear_distance: float  # m

class InputPile_concrete_punchingRequired(TypedDict):
    punching: InputSlab_punching

class InputPile_concrete_punching(InputPile_concrete_punchingRequired, total=False):
    """Perimeters around a column or a pile, which needs its shape. overhang and opening_distance do
    not apply."""
    column: str
    pile: str

class InputPile_concrete_ties_anchorage(TypedDict):
    """Length of the bars beyond the node of a pile, m, and that which their whole strength needs, m,
    with its hooks."""
    available: float  # m
    needed: float  # m

class InputPile_concrete_tiesRequired(TypedDict):
    area: float  # m²
    strength: float  # Pa

class InputPile_concrete_ties(InputPile_concrete_tiesRequired, total=False):
    """Bars of each tie of struts, m², and the stress that they resist, Pa, already with its factor."""
    # Length of the bars beyond the node of a pile, m, and that which their whole strength needs, m,
    # with its hooks.
    anchorage: InputPile_concrete_ties_anchorage

class InputPile_concrete_struts(TypedDict, total=False):
    """Stresses that the struts and the nodes over the piles and under the column resist, Pa, already
    with their factors: each one that is given is compared. tie_height is that of the concrete
    that the ties grip over a pile, m, 0 unless given. The column and the heads need their shape."""
    strut_stress: float  # Pa
    pile_stress: float  # Pa
    column_stress: float  # Pa
    tie_height: float  # m

class InputPile_concreteRequired(TypedDict):
    strength: list[str]

class InputPile_concrete(InputPile_concreteRequired, total=False):
    """Concrete of a group, with the materials and sections of concrete_design beside groups.
    strength and service name loads of the group. shear_tension adds to the bars the tension of
    the struts of shear, there where it is compared. It needs piles, cuts, punching, ties, or
    struts."""
    service: list[str]
    shear_tension: bool
    piles: list[InputPile_concrete_piles]
    cuts: list[InputPile_concrete_cuts]
    punching: list[InputPile_concrete_punching]
    # Bars of each tie of struts, m², and the stress that they resist, Pa, already with its factor.
    ties: InputPile_concrete_ties
    # Stresses that the struts and the nodes over the piles and under the column resist, Pa, already
    # with their factors: each one that is given is compared. tie_height is that of the concrete
    # that the ties grip over a pile, m, 0 unless given. The column and the heads need their shape.
    struts: InputPile_concrete_struts

class InputPile_group_columnsRequired(TypedDict):
    id: str
    at: list[float]  # m

class InputPile_group_columns(InputPile_group_columnsRequired, total=False):
    """Point where loads act, m."""
    shape: InputPile_shape

class InputPile_group_pilesRequired(TypedDict):
    id: str
    head: str
    at: list[float]  # m

class InputPile_group_piles(InputPile_group_pilesRequired, total=False):
    """Pile of the group, with the place of its head, m. batter is its angle with the vertical, rad,
    and azimuth the direction toward which its toe leans, from x toward y. Plane 1 goes along
    azimuth, also in a vertical pile."""
    batter: float  # rad
    azimuth: float  # rad

class InputPile_group_cap_sections(TypedDict):
    """Vertical section of the whole cap through point, seen from the side of normal."""
    id: str
    point: list[float]  # m
    normal: list[float]

class InputPile_group_cap_punchingRequired(TypedDict):
    id: str

class InputPile_group_cap_punching(InputPile_group_cap_punchingRequired, total=False):
    """Control perimeter around a column or a pile: at a distance from its face, with round corners
    if rounded, or perimeter."""
    column: str
    pile: str
    distance: float  # m
    rounded: bool
    perimeter: list[list[float]]  # m

class InputPile_group_capRequired(TypedDict):
    outline: list[list[float]]  # m

class InputPile_group_cap(InputPile_group_capRequired, total=False):
    """Convex cap. weight, Pa, is that of the cap and of the ground on it. middle is the height of
    the middle of its thickness, for sections."""
    weight: float  # Pa
    middle: float  # m
    sections: list[InputPile_group_cap_sections]
    punching: list[InputPile_group_cap_punching]

class InputPile_group_strutsRequired(TypedDict):
    height: float  # m

class InputPile_group_struts(InputPile_group_strutsRequired, total=False):
    """Struts and ties in space of a cap with one column and two, three, or four piles. height, m, is
    between the ties and the upper nodes, and spread moves each upper node from the column toward
    its pile, as a part of the way below 1. With four piles, ties go along the sides unless given."""
    spread: float
    ties: Literal['sides', 'all_pairs']

class InputPile_group_block_capacityRequired(TypedDict):
    strength: float  # Pa
    efficiency: float

class InputPile_group_block_capacity(InputPile_group_block_capacityRequired, total=False):
    """Block in clay. strength, Pa, is the undrained one in the two widths under it. efficiency
    multiplies the sum of the piles, and resistance_factor the block, 1 unless given."""
    resistance_factor: float

class InputPile_group_block_settlementRequired(TypedDict):
    depth: float  # m
    spread: float
    pressure_spread: float

class InputPile_group_block_settlement(InputPile_group_block_settlementRequired, total=False):
    """Consolidation under an equivalent footing at a depth, wider than the block by spread at each
    side per metre down to it. Below, the pressure widens by pressure_spread. bottom is where the
    ground stops settling, that of the soil unless given."""
    bottom: float  # m
    loads: list[str]

class InputPile_group_blockRequired(TypedDict):
    soil: str
    size: list[float]  # m
    depth: float  # m

class InputPile_group_block(InputPile_group_blockRequired, total=False):
    """The piles and the ground between them as one, from top to depth."""
    top: float  # m
    # Block in clay. strength, Pa, is the undrained one in the two widths under it. efficiency
    # multiplies the sum of the piles, and resistance_factor the block, 1 unless given.
    capacity: InputPile_group_block_capacity
    # Consolidation under an equivalent footing at a depth, wider than the block by spread at each
    # side per metre down to it. Below, the pressure widens by pressure_spread. bottom is where the
    # ground stops settling, that of the soil unless given.
    settlement: InputPile_group_block_settlement

class InputPile_groupRequired(TypedDict):
    id: str
    columns: list[InputPile_group_columns]
    heads: list[InputPile_head]
    piles: list[InputPile_group_piles]

class InputPile_group(InputPile_groupRequired, total=False):
    """Piles under a rigid cap. x and y are horizontal, and z points up."""
    # Convex cap. weight, Pa, is that of the cap and of the ground on it. middle is the height of
    # the middle of its thickness, for sections.
    cap: InputPile_group_cap
    # Struts and ties in space of a cap with one column and two, three, or four piles. height, m, is
    # between the ties and the upper nodes, and spread moves each upper node from the column toward
    # its pile, as a part of the way below 1. With four piles, ties go along the sides unless given.
    struts: InputPile_group_struts
    # The piles and the ground between them as one, from top to depth.
    block: InputPile_group_block
    concrete: InputPile_concrete

class InputPile_group_load_loads_forcesRequired(TypedDict):
    force: list[float]  # N

class InputPile_group_load_loads_forces(InputPile_group_load_loads_forcesRequired, total=False):
    """On the cap at a column, in the axes of the group, N and N·m; a force that presses is negative
    in z. column is needed with several."""
    column: str
    moment: list[float]  # N·m

class InputPile_group_load_loadsRequired(TypedDict):
    id: str
    forces: list[InputPile_group_load_loads_forces]

class InputPile_group_load_loads(InputPile_group_load_loadsRequired, total=False):
    """Forces that act together. weight_factor multiplies the weight of the cap, 1 unless given."""
    weight_factor: float

class InputPile_group_load(TypedDict):
    """Loads of one of groups."""
    group: str
    loads: list[InputPile_group_load_loads]

class InputPile_group_support_columnsRequired(TypedDict):
    node: int

class InputPile_group_support_columns(InputPile_group_support_columnsRequired, total=False):
    """Column of the group at the node of a support in Uz. column is needed with several."""
    column: str

class InputPile_group_supportRequired(TypedDict):
    group: str
    columns: list[InputPile_group_support_columns]
    loads: list[str]

class InputPile_group_support(InputPile_group_supportRequired, total=False):
    """Reactions that load one of groups. Every column of the group needs its node, and several nodes
    must be as far from each other as the columns. along is the horizontal direction of the x axis
    of the group, [1, 0, 0] unless given. loads are cases and combinations, and their names are
    those of the loads of the group."""
    along: list[float]

class InputFoundation_piles_concrete_design(TypedDict, total=False):
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]

class InputFoundation_pilesRequired(TypedDict):
    groups: list[InputPile_group]
    group_supports: list[InputPile_group_support]

class InputFoundation_piles(InputFoundation_pilesRequired, total=False):
    """Groups of piles under supports, with the soils, piles, and groups of the piles method; piles
    and pile_groups of the results have what that method gives. Each group takes the opposite of
    the reactions of its nodes, which act at its columns, in every case or combination of its
    loads, and the weight of its cap with weight_factors. A spectrum has extremes that do not act
    together: a group under one column takes every combination of them, which holds with heads
    whose stiffness are numbers and piles that pull as they press, or do not pull at any extreme;
    anything else is an error. The group does not change the stiffness of the supports."""
    soils: list[InputPile_soil]
    piles: list[InputPile]
    concrete_design: InputFoundation_piles_concrete_design

class InputPiles_concrete_design(TypedDict, total=False):
    concretes: list[InputDesign_concrete]
    steels: list[InputDesign_steel]
    sections: list[InputDesign_section]

class InputPiles(TypedDict, total=False):
    """Experimental. Single piles and groups under a rigid cap: capacity, drag force, settlement,
    lateral load, forces of each pile, and forces inside the cap. It needs piles, groups, or both.
    The structural model, cases, and combinations must be empty. The engine knows no code: every
    factor comes from here."""
    soils: list[InputPile_soil]
    piles: list[InputPile]
    groups: list[InputPile_group]
    group_loads: list[InputPile_group_load]
    concrete_design: InputPiles_concrete_design

class InputRayleigh(TypedDict, total=False):
    """Damping proportional to mass, 1/s, and stiffness, s: either both factors, 0 for a missing one,
    or the ratios at two frequencies, Hz. It is less between them and more outside."""
    mass: float
    stiffness: float
    frequencies: list[float]
    ratios: list[float]

class InputDamperRequired(TypedDict):
    id: str
    node: InputId
    direction: list[float]
    coefficient: float

class InputDamper(InputDamperRequired, total=False):
    """Viscous damper from a node to another, or to the ground without other_node, along a global
    direction: coefficient in N·s/m. With rotation, false unless given, it works with the
    rotations of the nodes about the direction, such as the damping of a footing that rocks:
    coefficient in N·m·s/rad."""
    other_node: InputId
    rotation: bool

class InputPart_damping(TypedDict, total=False):
    """Damping of the material of some members, springs, and shells: viscous, stiffness times their
    stiffness matrix, s, or hysteretic, only in harmonic, loss_factor times it. With elastic_part,
    false unless given and only with nonlinear in timeHistory, the plastic rotation of the hinges
    of its members does not count in the velocity: each hinge feels the moment of the damping
    besides that of the bar, and both together never pass its strength. Those members are elastic
    between their hinges, without fibers."""
    members: list[InputId]
    shells: list[InputId]
    stiffness: float
    loss_factor: float
    elastic_part: bool

class InputTime_function(TypedDict):
    """Straight lines between points [t, value], t in s and in order, and zero before the first and
    after the last. Two points at one instant are a jump."""
    id: str
    points: list[list[float]]

class InputTime_forceRequired(TypedDict):
    case: str
    function: str
    factor: float

class InputTime_force(InputTime_forceRequired, total=False):
    """All the loads of a case times factor times a function of time that starts delay seconds later,
    0 unless given."""
    delay: float

class InputNode_value(TypedDict):
    node: InputId
    dof: InputDof
    value: float

class InputInitial_motion(TypedDict, total=False):
    """Motion at t = 0, zero where it is not given: displacements, m or rad, and velocities, m/s or
    rad/s, of some nodes, and cases whose static deformation is let go at that instant. By modes,
    initial_energy of the results is the part that the modes represent."""
    displacements: list[InputNode_value]
    velocities: list[InputNode_value]
    released: list[InputTerm]

class InputTime_history_directRequired(TypedDict):
    rule: Literal['average_acceleration', 'newmark', 'hht_alpha']

class InputTime_history_direct(InputTime_history_directRequired, total=False):
    """Integration of the whole matrices, with every mode of the model and damping anywhere.
    average_acceleration has no numerical damping, newmark needs beta and gamma, and hht_alpha
    needs alpha, from -1/3 to 0, and damps what the step cannot follow. substeps, 1 unless given,
    divides time_step; a mode needs about 20 of them in its period for 1 % of error in it."""
    alpha: float
    beta: float
    gamma: float
    substeps: int
    dampers: list[InputDamper]
    part_damping: list[InputPart_damping]

class InputHarmonic_load(TypedDict, total=False):
    """factor times cos(2π f t + phase), phase in rad and 0 unless given, times all the loads of a
    case, or as an acceleration of the ground along direction, m/s². factors has one factor per
    frequency instead. unbalance is the mass by eccentricity of a rotor, kg·m, on a case with a
    unit force: its factor is unbalance (2π f)². A force that turns is two loads a quarter of a
    cycle apart."""
    case: str
    direction: list[float]
    factor: float
    factors: list[float]
    unbalance: float
    phase: float

class InputHarmonic_direct(TypedDict, total=False):
    """Solution of the whole matrices at every frequency, with every mode of the model and damping
    anywhere."""
    dampers: list[InputDamper]
    part_damping: list[InputPart_damping]

class InputTime_history_nonlinearRequired(TypedDict):
    tolerance: float
    max_iterations: int

class InputTime_history_nonlinear(InputTime_history_nonlinearRequired, total=False):
    """The members, springs, shells, and beds that are not linear yield, crack, or slide while the
    structure moves, from the equilibrium with static_loads, which stay. It needs direct and no
    initial. Each step ends when the greatest unbalanced force is tolerance times the greatest
    force; one that does not in max_iterations, or eight times as many where concrete of
    reinforced shells cracks, is halved, up to 10 times, and then the response ends there and
    stopped says why. Rayleigh damping takes the stiffness at rest. mode_count with damping or
    mode_damping adds damping to the first modes, which damping_state takes at rest, unless given,
    or with the stiffness in equilibrium with static_loads; given, periods and damping_ratios of
    time_history have them. second_order is that of pushover, false unless given. dampers add to
    those of direct. ritz_vectors is the fast nonlinear analysis: the structure moves as a sum of
    that many Ritz vectors, first what the loads, the motions, and the forces of the isolators,
    nonlinear springs, and dampers do statically, and then the slowest modes. Only those can be
    nonlinear then. An error says the least number, which is not enough for good results. The
    engine integrates again with more vectors, ritz_error of time_history has the change, and a
    warning says when it is above 0.05. ritz_tolerance, between 0 and 1 and instead of
    ritz_vectors, is that error, and the engine chooses the number. histories and energy_groups
    write histories and energy_groups of time_history; energy_groups, also empty, writes
    hinge_energy. rotation_limit, rad, ends the response before the first instant where a node,
    the line between the ends of a member, or a side of a shell turns more, because the analysis
    supposes small rotations; it is an error if static_loads alone pass it. Springs and isolators
    do not count, and a plastic hinge can turn more than the parts that it joins."""
    second_order: bool
    dampers: list[InputPower_damper]
    ritz_vectors: int
    ritz_tolerance: float
    histories: InputHistory_states
    energy_groups: list[InputEnergy_group]
    rotation_limit: float
    damping_state: Literal['rest', 'after_static_loads']

class InputHistory_states(TypedDict, total=False):
    """States written in time: of plastic hinges, of isolators, and, with stories, the drifts of
    every story; it needs one of the three. One of each every instants is written, 1 unless given,
    and always the last one."""
    every: int
    hinges: list[InputHinge_place]
    isolators: list[InputId]
    stories: bool

class InputHinge_place(TypedDict):
    """End of a member, as in hinge_i and hinge_j."""
    member: InputId
    end: Literal['i', 'j']

class InputEnergy_groupRequired(TypedDict):
    id: str

class InputEnergy_group(InputEnergy_groupRequired, total=False):
    """Parts whose energy is counted together: members, springs, and isolators in members, shells,
    and dampers of direct and nonlinear. It needs one part, and each part goes in one group at
    most."""
    members: list[InputId]
    shells: list[InputId]
    dampers: list[str]

class InputPower_damperRequired(TypedDict):
    id: str
    node: InputId
    direction: list[float]
    coefficient: float

class InputPower_damper(InputPower_damperRequired, total=False):
    """Viscous damper as in damper, whose force is coefficient times the velocity to the exponent,
    above 0 and 1 unless given: coefficient in N·(s/m)^exponent, or in N·m·(s/rad)^exponent with
    rotation."""
    other_node: InputId
    exponent: float
    rotation: bool

class InputHarmonic_optionsRequired(TypedDict):
    mass_kind: Literal['lumped', 'consistent']
    frequencies: list[float]
    loads: list[InputHarmonic_load]

class InputHarmonic_options(InputHarmonic_optionsRequired, total=False):
    """Experimental. Steady vibration under loads that follow a cosine, at each of frequencies, Hz.
    By modes, the first mode_count respond with damping, mode_damping, rayleigh, or loss_factor,
    and the rest statically; with direct, the whole matrices do, and mode_count, damping, and
    mode_damping are left out. Near a resonance the frequencies must be closer than the damping
    ratio times its frequency. history_nodes and history_members get their amplitude and phase at
    each frequency. static_loads are cases, such as gravity, around which the structure vibrates."""
    mode_count: int
    # Ratio of every mode.
    damping: float
    # One ratio per requested mode.
    mode_damping: list[float]
    rayleigh: InputRayleigh
    # Hysteretic damping of the whole structure, 0 unless given. At a resonance it is twice a
    # damping ratio.
    loss_factor: float
    direct: InputHarmonic_direct
    history_nodes: list[InputId]
    history_members: list[InputId]
    static_loads: list[InputTerm]
    mass_source: InputMassSource

class InputRandom_sourceRequired(TypedDict):
    id: str
    density: list[list[float]]

class InputRandom_source(InputRandom_sourceRequired, total=False):
    """Loads of a case, or acceleration of the ground along direction, times a Gaussian factor of
    zero mean. density has points [f, S], f in Hz, of its one-sided spectral density, 1/Hz or
    (m/s²)²/Hz, straight between them and zero outside: its integral is the variance."""
    case: str
    direction: list[float]

class InputRandom_correlation(TypedDict):
    """Co-spectrum of two sources, points [f, S] like those of each source and with any sign. Two
    that move as one have the root of the product of their densities."""
    sources: list[str]
    density: list[list[float]]

class InputGust_point(TypedDict):
    """Part of the structure, such as a story. case has the loads of its mean wind, position its
    center, m, mean_speed is in m/s, and turbulence has points [f, S] of the one-sided spectrum of
    the speed along the wind, (m/s)²/Hz."""
    case: str
    position: list[float]
    mean_speed: float
    turbulence: list[list[float]]

class InputGusts(TypedDict):
    """Gusts of wind that are small against its mean speed: they change each load by twice the speed
    of the gust over the mean one. decay has the coefficients of the exponential coherence of
    Davenport for distances along X, Y, and Z. It has no vortex shedding or aerodynamic damping,
    which can be added to that of the modes. The mean wind, each case once, is in the results
    without asking for it in static_loads."""
    points: list[InputGust_point]
    decay: list[float]

class InputRandom_vibration_optionsRequired(TypedDict):
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    duration: float

class InputRandom_vibration_options(InputRandom_vibration_optionsRequired, total=False):
    """Experimental. Stationary random vibration by modes under sources, independent unless
    correlations relates them, or gusts of wind. duration, s, is the time of the expected
    extremes, with the peak factor of Davenport. Every mode needs damping. acceleration_weight has
    points [f, factor] that multiply the accelerations of history_nodes, such as the sensitivity
    of people. static_loads are cases, such as gravity, around which the structure vibrates."""
    # Ratio of every mode.
    damping: float
    # One ratio per requested mode.
    mode_damping: list[float]
    rayleigh: InputRayleigh
    sources: list[InputRandom_source]
    correlations: list[InputRandom_correlation]
    gusts: InputGusts
    acceleration_weight: list[list[float]]
    history_nodes: list[InputId]
    static_loads: list[InputTerm]
    mass_source: InputMassSource

class InputMoving_train(TypedDict):
    """Forces [offset, force]: distance behind the first one, m, and force along direction, N."""
    id: str
    axles: list[list[float]]

class InputMoving_crossingRequired(TypedDict):
    id: str
    train: str

class InputMoving_crossing(InputMoving_crossingRequired, total=False):
    """A train that goes along the whole line. speed, m/s, adds the inertia of the structure and
    needs dynamic; without it, the crossing is static."""
    speed: float

class InputMoving_controlRequired(TypedDict):
    id: str

class InputMoving_control(InputMoving_controlRequired, total=False):
    """Value whose extremes give complete cases: a force of a member at position, x/L, or the
    displacement of a node."""
    member: InputId
    position: float
    force: Literal['N', 'Vy', 'Vz', 'T', 'My', 'Mz']
    node: InputId
    dof: InputDof

class InputMoving_dynamicRequired(TypedDict):
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    time_step: float
    tail: float

class InputMoving_dynamic(InputMoving_dynamicRequired, total=False):
    """For the crossings with speed: modes that respond, one of damping, mode_damping, and rayleigh,
    time between steps, s, and time after the last force leaves, s."""
    # Ratio of every mode.
    damping: float
    # One ratio per requested mode.
    mode_damping: list[float]
    rayleigh: InputRayleigh

class InputMoving_loads_optionsRequired(TypedDict):
    line: list[InputId]
    direction: list[float]
    spacing: float
    trains: list[InputMoving_train]
    crossings: list[InputMoving_crossing]

class InputMoving_loads_options(InputMoving_loads_optionsRequired, total=False):
    """Experimental. Trains of forces along line, members each one joined to the next, from its first
    node. A unit force stands at positions at most spacing apart, m, and between them it is
    shared: a twentieth of the span gives an error of about 0.4 % in the deflection between them.
    The forces do not depend on the vibration: the vehicle has no mass or suspension.
    history_nodes get their motion at every step. static_loads are cases, such as gravity, that
    add to every step."""
    controls: list[InputMoving_control]
    dynamic: InputMoving_dynamic
    history_nodes: list[InputId]
    static_loads: list[InputTerm]
    mass_source: InputMassSource

class InputStep_harmonicRequired(TypedDict):
    multiple: float
    coefficient: float

class InputStep_harmonic(InputStep_harmonicRequired, total=False):
    """Part of the force of a pace: coefficient times the weight times cos(2π multiple pace t +
    phase), phase in rad and 0 unless given. multiple is 1 for one cycle per step."""
    phase: float

class InputFootfall_walk(TypedDict):
    """Vibration from rest during duration, s, and its greatest running RMS over window, s. The
    harmonics start at once at t = 0: with phase 0 they do it with a blow, and with -1.5708, a
    sine, from zero."""
    duration: float
    window: float

class InputFootfall_impulse(TypedDict):
    """One step as a blow, for floors of high frequency: points [f, I] with the effective impulse,
    N·s, for the natural frequency of each mode, zero outside them, and the time between steps, s.
    The blow acts where weight does and along it, whatever its size."""
    impulses: list[list[float]]
    duration: float

class InputFootfall_optionsRequired(TypedDict):
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    weight: InputTerm
    harmonics: list[InputStep_harmonic]
    paces: list[float]
    history_nodes: list[InputId]

class InputFootfall_options(InputFootfall_optionsRequired, total=False):
    """Experimental. Vibration of floors, footbridges, and stairs by a person or a group. weight is
    the case with their weight where they walk, times a factor that also has that of a group.
    harmonics come from the guide that applies, and paces are steps per second. history_nodes are
    where the vibration is read. Every mode needs damping, and only the modes requested move: they
    must go well above the last harmonic."""
    # Ratio of every mode.
    damping: float
    # One ratio per requested mode.
    mode_damping: list[float]
    rayleigh: InputRayleigh
    walk: InputFootfall_walk
    impulse: InputFootfall_impulse
    mass_source: InputMassSource

class InputRaft_optionsRequired(TypedDict):
    shells: list[InputId]
    layers: list[InputFoundation_layer]

class InputRaft_options(InputRaft_optionsRequired, total=False):
    """Experimental. Slabs of model.shells on layered ground that only pushes: each combination is
    solved on its own, and the slab lifts where the ground would have to pull. Every point settles
    with the pressures of the whole base. shells must be rectangles of four nodes at the same
    level, with their sides in the same two directions, and not in shell_beds; they may be of
    several slabs. Each one presses the ground evenly, so the mesh says how fine the pressures
    are. layers go from the base down, and nothing deforms under the last one. overburden is the
    effective vertical stress at the base before building, Pa, which only consolidation by indices
    needs; the pressures are those on top of it. friction is the shear stress over the sliding of
    the base, N/m³, also where the slab lifts; without it, supports must hold the structure
    horizontally. It needs combinations, and cases stays empty."""
    overburden: float
    friction: float

class InputSolid_cells(TypedDict):
    """Cells of one shape and material, each one by its nodes, counted from 0 in nodes of the mesh.
    Corners go counterclockwise, and then the nodes in the middle of the sides 1-2, 2-3, and so
    on. hex8 has a face counterclockwise seen from the opposite one, and then that one; tet10, the
    corners 1 to 3 counterclockwise seen from 4, and the middles of 1-2, 2-3, 3-1, 1-4, 2-4, and
    3-4. quad4 and hex8 serve for everything; quad8 is the most accurate in elasticity, and
    quad8_reduced also in plasticity."""
    shape: Literal['quad4', 'quad8', 'quad8_reduced', 'tri6', 'hex8', 'tet10']
    material: str
    nodes: list[list[int]]

class InputSolid_block(TypedDict):
    """Quadrilateral or hexahedron with straight edges, divided into equal parts. Four corners
    counterclockwise, or eight as those of hex8, m. divisions are the cells from corner 1 to 2,
    from 2 to 3, and in space from 1 to 5. Blocks that touch along a whole side join there, and
    need the same divisions along it."""
    id: str
    shape: Literal['quad4', 'quad8', 'quad8_reduced', 'hex8']
    material: str
    corners: list[list[float]]  # m
    divisions: list[int]

class InputSolid_placeRequired(TypedDict):
    id: str

class InputSolid_place(InputSolid_placeRequired, total=False):
    """Part of the mesh with a name: its nodes counted from 0, those on a line between two points, or
    those in a box between two opposite corners. What acts on sides takes those of the outline
    with all their nodes in the place."""
    nodes: list[int]
    line: list[list[float]]  # m
    box: list[list[float]]  # m

class InputSolid_meshRequired(TypedDict):
    domain: Literal['plane_stress', 'plane_strain', 'axisymmetric', 'solid']

class InputSolid_mesh(InputSolid_meshRequired, total=False):
    """Either nodes and cells, or blocks. Coordinates in m: [x, y] with y up, [r, y] in axisymmetric,
    or [x, y, z] with z up in solid. thickness is required in plane_stress and 1 m in plane_strain
    unless given. At most 50000 nodes in the plane and 16000 in space; a list written in the
    document has at most 16384 entries."""
    thickness: float  # m
    nodes: list[list[float]]  # m
    cells: list[InputSolid_cells]
    blocks: list[InputSolid_block]
    places: list[InputSolid_place]

class InputSolid_groundRequired(TypedDict):
    id: str

class InputSolid_ground(InputSolid_groundRequired, total=False):
    """Conductivity of a material of the mesh to water, m/s. conductivities are those along axis and
    across it, and in space also across the plane of axis and in_plane. Those directions are x and
    y unless given."""
    conductivity: float  # m/s
    conductivities: list[float]  # m/s
    axis: list[float]
    in_plane: list[float]

class InputSolid_headRequired(TypedDict):
    place: str
    head: float  # m

class InputSolid_head(InputSolid_headRequired, total=False):
    """Level of the water in contact with a place, m, measured as the height of the mesh. In the
    stages that take the flow, that water also pushes on the sides of the place, unless pushes is
    false."""
    pushes: bool

class InputSolid_flow_inflows(TypedDict):
    place: str
    rate: float  # m/s

class InputSolid_flowRequired(TypedDict):
    id: str
    free_surface: bool
    heads: list[InputSolid_head]

class InputSolid_flow(InputSolid_flowRequired, total=False):
    """Steady seepage. Without free_surface, every pore is full of water. With it, the ground above
    the surface is dry, and exits are the places open to the air, or drains, where water may come
    out: give all that could be wet. inflows enter through sides, m/s, negative to pump. What is
    not mentioned is impervious."""
    inflows: list[InputSolid_flow_inflows]
    exits: list[str]

class InputSolid_seepageRequired(TypedDict):
    materials: list[InputSolid_ground]
    water_unit_weight: float  # N/m³
    flows: list[InputSolid_flow]

class InputSolid_seepage(InputSolid_seepageRequired, total=False):
    """Seepage by Darcy's law. Every material of the mesh needs its conductivity. points asks for the
    gradient and velocity at the integration points."""
    points: bool

class InputSolid_heat_material_releaseRequired(TypedDict):
    curve: list[list[float]]  # [s, J/m³]

class InputSolid_heat_material_release(InputSolid_heat_material_releaseRequired, total=False):
    activation: float  # K
    reference: float  # K
    kelvin_offset: float  # K

class InputSolid_heat_materialRequired(TypedDict):
    id: str
    capacity: float  # J/m³/K

class InputSolid_heat_material(InputSolid_heat_materialRequired, total=False):
    """Conductivity to heat, W/(m·K), as that of solid_ground, and capacity, J/(m³·K), density times
    specific heat. release is the heat of hydration: curve has points [age, heat], s and J/m³
    given off until then, from [0, 0]. With activation, the activation energy over the gas
    constant, K, the age advances faster above the reference temperature, K; kelvin_offset is what
    to add to the temperatures to have kelvin, 273.15 for degrees Celsius."""
    conductivity: float  # W/m/K
    conductivities: list[float]  # W/m/K
    axis: list[float]
    in_plane: list[float]
    release: InputSolid_heat_material_release

class InputSolid_heat_run_intervals(TypedDict):
    id: str
    step: float  # s
    count: int

class InputSolid_heat_run_temperaturesRequired(TypedDict):
    place: str

class InputSolid_heat_run_temperatures(InputSolid_heat_run_temperaturesRequired, total=False):
    temperature: float  # K
    history: list[list[float]]  # [s, K]

class InputSolid_heat_run_exchangesRequired(TypedDict):
    place: str
    coefficient: float  # W/m²/K

class InputSolid_heat_run_exchanges(InputSolid_heat_run_exchangesRequired, total=False):
    temperature: float  # K
    history: list[list[float]]  # [s, K]

class InputSolid_heat_run_fluxesRequired(TypedDict):
    place: str

class InputSolid_heat_run_fluxes(InputSolid_heat_run_fluxesRequired, total=False):
    flux: float  # W/m²
    history: list[list[float]]  # [s, W/m²]

class InputSolid_heat_run_generationRequired(TypedDict):
    material: str

class InputSolid_heat_run_generation(InputSolid_heat_run_generationRequired, total=False):
    rate: float  # W/m³
    history: list[list[float]]  # [s, W/m³]

class InputSolid_heat_runRequired(TypedDict):
    id: str

class InputSolid_heat_run(InputSolid_heat_runRequired, total=False):
    """Temperature of the body. With intervals it goes in time from initial, and each interval is
    count equal steps, s, with a result at its end. Without them it is steady. temperatures are
    given at places; exchanges are with air or water at a temperature, with coefficient, W/(m²·K);
    fluxes enter through sides, W/m²; and generation, W/m³, is that of a material besides its
    hydration. A value that changes has history instead, points [time, value]. What is not
    mentioned is insulated."""
    initial: float  # K
    intervals: list[InputSolid_heat_run_intervals]
    temperatures: list[InputSolid_heat_run_temperatures]
    exchanges: list[InputSolid_heat_run_exchanges]
    fluxes: list[InputSolid_heat_run_fluxes]
    generation: list[InputSolid_heat_run_generation]

class InputSolid_heatRequired(TypedDict):
    materials: list[InputSolid_heat_material]
    runs: list[InputSolid_heat_run]

class InputSolid_heat(InputSolid_heatRequired, total=False):
    """Heat conduction. Every material of the mesh needs its data. Temperatures may be in kelvin or
    in degrees Celsius, all in the same. points asks for the gradient and flux at the integration
    points."""
    points: bool

class InputSolid_materialRequired(TypedDict):
    id: str
    law: Literal['elastic', 'orthotropic', 'mohr_coulomb', 'drucker_prager']

class InputSolid_material(InputSolid_materialRequired, total=False):
    """Material of the mesh, SI and rad. elastic, mohr_coulomb, and drucker_prager take modulus and
    poisson; orthotropic takes moduli, poissons 12, 23, and 31, and shear_moduli 12, 23, and 31,
    with axis 1 along axis and axis 2 in the plane of axis and in_plane, x and y unless given. The
    last two laws also take cohesion, friction_angle, and dilatancy_angle, from 0 to the friction.
    cone of drucker_prager is plane_strain, which collapses there as mohr_coulomb, compression,
    which is unsafe for slopes and footings, or extension. density, kg/m³, that of the wet ground
    with pore pressure, is required with acceleration, and expansion, 1/K, with temperature."""
    modulus: float  # Pa
    poisson: float
    moduli: list[float]  # Pa
    poissons: list[float]
    shear_moduli: list[float]  # Pa
    axis: list[float]
    in_plane: list[float]
    cohesion: float  # Pa
    friction_angle: float  # rad
    dilatancy_angle: float  # rad
    cone: Literal['plane_strain', 'compression', 'extension']
    density: float  # kg/m³
    expansion: float  # 1/K

class InputSolid_supportRequired(TypedDict):
    place: str
    axes: list[Literal['x', 'y', 'z']]

class InputSolid_support(InputSolid_supportRequired, total=False):
    """Holds a place along some axes, at displacement, m, 0 unless given, from the end of the first
    stage on."""
    displacement: float  # m

class InputSolid_pressureRequired(TypedDict):
    place: str

class InputSolid_pressure(InputSolid_pressureRequired, total=False):
    """Pressure that pushes the sides of a place inwards, Pa; or that of still water up to level, m,
    with unit_weight, N/m³."""
    pressure: float  # Pa
    level: float  # m
    unit_weight: float  # N/m³

class InputSolid_temperature(TypedDict, total=False):
    """Uniform change, K, or the temperatures of a heat run, at the end of interval unless it is
    steady, less reference, the one without stress."""
    change: float  # K
    run: str
    interval: str
    reference: float  # K

class InputSolid_stage_forces(TypedDict):
    place: str
    force: list[float]  # N

class InputSolid_stage_tractions(TypedDict):
    place: str
    traction: list[float]  # Pa

class InputSolid_stageRequired(TypedDict):
    id: str

class InputSolid_stage(InputSolid_stageRequired, total=False):
    """Everything that acts at its end: it replaces what the stage before had, and does not add to
    it. It goes on from the stage before, from the one that after names, or, with restart, from
    the body without loads. acceleration, m/s², gives weight to the materials: [0, -9.81] in the
    plane. force acts on each node of its place, N, that of the whole ring in axisymmetric;
    traction, on its sides, Pa. seepage names a flow, whose pore pressure acts inside and whose
    water pushes outside. steps are those of its change of load, 1 unless given; they are halved
    where needed."""
    after: str
    restart: bool
    acceleration: list[float]  # m/s²
    forces: list[InputSolid_stage_forces]
    pressures: list[InputSolid_pressure]
    tractions: list[InputSolid_stage_tractions]
    seepage: str
    temperature: InputSolid_temperature
    steps: int

class InputSolid_reductionRequired(TypedDict):
    stage: str

class InputSolid_reduction(InputSolid_reductionRequired, total=False):
    """Safety factor of the loads of a stage, applied at once on the body without loads: what divides
    cohesion and tan of the friction until there is no equilibrium. The search starts at first, 1
    unless given, between smallest, 0.1, and largest, 20, and ends within precision, 0.01,
    relative."""
    first: float
    smallest: float
    largest: float
    precision: float

class InputSolid_stressRequired(TypedDict):
    materials: list[InputSolid_material]
    supports: list[InputSolid_support]
    stages: list[InputSolid_stage]

class InputSolid_stress(InputSolid_stressRequired, total=False):
    """Stresses and displacements in stages, and safety factors by strength_reductions. points asks
    for the stresses at the integration points."""
    strength_reductions: list[InputSolid_reduction]
    points: bool

class InputSolidsRequired(TypedDict):
    mesh: InputSolid_mesh

class InputSolids(InputSolidsRequired, total=False):
    """Experimental. Bodies of finite elements: dams, massive concrete, and ground. It needs seepage,
    heat, stress, or several, on the same mesh; the stages of stress take pore pressures and
    temperatures from the other two by their id. The structural model, cases, and combinations
    must be empty."""
    seepage: InputSolid_seepage
    heat: InputSolid_heat
    stress: InputSolid_stress

class InputStaged_growthRequired(TypedDict):
    final: float
    start: float
    delay: float

class InputStaged_growth(InputStaged_growthRequired, total=False):
    """final · ((t − start)^power / (delay + (t − start)^power))^exponent, with t the age: zero
    before start. power and exponent are 1 by default."""
    power: float
    exponent: float

class InputStaged_exponential(TypedDict):
    """exp(rate · (1 − (reference / age)^power)): 1 at the age reference."""
    rate: float
    reference: float
    power: float

class InputStaged_curve(TypedDict, total=False):
    """Value by age, in one of three forms. points are [age, value], linear between them and constant
    outside."""
    points: list[list[float]]
    exponential: InputStaged_exponential
    growth: InputStaged_growth

class InputStaged_creep_termRequired(TypedDict):
    factor: float
    delay: float

class InputStaged_creep_term(InputStaged_creep_termRequired, total=False):
    """factor / (age_shift + age^age_power) · (d^power / (delay + d^power))^exponent, with the age at
    loading and the duration d of the load. age_shift and age_power are 0 by default, which gives
    1/(0 + 1), and power and exponent are 1."""
    age_shift: float
    age_power: float
    power: float
    exponent: float

class InputStaged_creep_table(TypedDict):
    """Creep coefficient by age at loading, one row each, and by duration of the load, from 0. Linear
    between them; an age out of the table takes the nearest one, and a longer duration is
    rejected."""
    ages: list[float]
    durations: list[float]
    values: list[list[float]]

class InputStaged_creep(TypedDict, total=False):
    """Creep coefficient: creep strain over the elastic strain of the same stress with the modulus E
    of the law. The sum of terms, or a table."""
    terms: list[InputStaged_creep_term]
    table: InputStaged_creep_table

class InputStaged_materialRequired(TypedDict):
    id: str
    parts: list[InputId]

class InputStaged_material(InputStaged_materialRequired, total=False):
    """Members and shells that age together with their stage. modulus is over the E of their law.
    shrinkage is the strain without stress, negative when it shortens. ageing_coefficient solves
    each interval between stages in one step with the age-adjusted effective modulus; without it,
    steps add the creep of every past change of stress."""
    modulus: InputStaged_curve
    creep: InputStaged_creep
    shrinkage: InputStaged_curve
    ageing_coefficient: float

class InputStaged_pieceRequired(TypedDict):
    to: float
    offset: list[float]

class InputStaged_piece(InputStaged_pieceRequired, total=False):
    """Part of a tendon until the distance to along its line, m, with its [y, z] offset there, m.
    Straight alone; middle is the offset at half its length and makes it a parabola; joint makes
    two parabolas without slope at both ends that join at that share of the length."""
    middle: list[float]
    joint: float

class InputStaged_jackingRequired(TypedDict):
    end: Literal['start', 'finish']
    force: float

class InputStaged_jacking(InputStaged_jackingRequired, total=False):
    """Pull from one end, N, and the length that its anchorage lets back, m."""
    slip: float

class InputStaged_loss_table(TypedDict):
    """Share of the initial stress lost, a row by ratio of that stress over reference and a value by
    time, from 0. Zero under the first ratio."""
    ratios: list[float]
    times: list[float]
    values: list[list[float]]

class InputStaged_loss_power(TypedDict):
    """factor · exp(rate · r) · (t / time)^(power · (1 − r)), with the ratio r."""
    factor: float
    rate: float
    time: float
    power: float

class InputStaged_loss_logarithmic(TypedDict):
    """log10(1 + t / time) / divisor · (r − threshold), with the ratio r, and zero under threshold."""
    time: float
    divisor: float
    threshold: float

class InputStaged_relaxationRequired(TypedDict):
    reference: float

class InputStaged_relaxation(InputStaged_relaxationRequired, total=False):
    """Loss of the steel at constant strain in one of three forms, by its initial stress over
    reference, Pa. The engine reduces it where the concrete also shortens."""
    table: InputStaged_loss_table
    power: InputStaged_loss_power
    logarithmic: InputStaged_loss_logarithmic

class InputStaged_tendonRequired(TypedDict):
    id: str
    pieces: list[InputStaged_piece]
    area: float
    modulus: float

class InputStaged_tendon(InputStaged_tendonRequired, total=False):
    """Tendon in a row of members on one line, with offsets from their axis in local y and z, or over
    shells from_point to_point, both at the same level, with z up and y to the left. start is its
    offset at the beginning. Its force is one, N, or comes from jacking with friction, per rad,
    and wobble, per m. bonded, true by default, strains each chord with the concrete around it;
    otherwise the whole tendon has one change of force. pretensioned passes force to the structure
    in its stage, and the shortening of that instant takes some away. chords are those of each
    piece, 8 by default."""
    members: list[InputId]
    shells: list[InputId]
    from_point: InputVector3
    to_point: InputVector3
    start: list[float]
    force: float
    jacking: list[InputStaged_jacking]
    friction: float
    wobble: float
    bonded: bool
    pretensioned: bool
    relaxation: InputStaged_relaxation
    chords: int

class InputStaged_loadRequired(TypedDict):
    case: str

class InputStaged_load(InputStaged_loadRequired, total=False):
    """Case that acts from the stage on; only_new, on the nodes and parts that appear in the stage,
    as own weight. It loads only what exists."""
    factor: float
    only_new: bool

class InputStaged_settlement(TypedDict):
    """Movement of a supported node in the stage, m or rad, besides the earlier ones."""
    node: InputId
    dof: InputDof
    value: float

class InputStaged_stageRequired(TypedDict):
    id: str

class InputStaged_stage(InputStaged_stageRequired, total=False):
    """Instant of the construction; all of it happens at time, 0 by default, together. add and remove
    are members, springs, and shells: a new part has no stress where its nodes are, and one that
    goes leaves its forces on the rest. age is that of the new parts, needed by those of
    materials. position is where new nodes start: design levels each floor when it is built, and
    deformed prolongs the structure as it is. A support holds from the start unless some stage
    adds it."""
    time: float
    add: list[InputId]
    remove: list[InputId]
    age: float
    position: Literal['design', 'deformed']
    add_supports: list[str]
    remove_supports: list[str]
    loads: list[InputStaged_load]
    settlements: list[InputStaged_settlement]
    tendons: list[str]

class InputStaged_combinationRequired(TypedDict):
    id: str
    stage: str

class InputStaged_combination(InputStaged_combinationRequired, total=False):
    """State of a stage by its factors, 1 by default: prestress_factor for the effect of the tendons
    since they were stressed, and factor for the rest. loads act on the structure of that stage at
    that time and do not stay. primary false leaves out of the members the force of the tendons
    that balances itself in each section: what is left of prestress are the secondary moments, and
    a section with the tendons as steel resists the result."""
    factor: float
    prestress_factor: float
    loads: list[InputTerm]
    primary: bool

class InputStaged_column(TypedDict):
    """Nodes of a column from the lowest up."""
    id: str
    nodes: list[InputId]

class InputStaged_shortening(TypedDict):
    """Vertical shortening of some columns until a stage, compared with that of reference, one of
    them. All have the same number of nodes, each one built in the design position."""
    stage: str
    reference: str
    columns: list[InputStaged_column]

class InputStaged_optionsRequired(TypedDict):
    stages: list[InputStaged_stage]

class InputStaged_options(InputStaged_optionsRequired, total=False):
    """Experimental. Construction by stages with creep, shrinkage, and prestressing. Times and ages
    are in one unit chosen by the user, such as days, that all of them share. cases of the results
    are the accumulated state after each stage, with its id, and combinations those of this
    object; concrete_design, steel_design, and foundations use both names. steps are those of
    creep between two stages, 20 by default. member_parts divides the members inside, 1 by default
    and 2 with second_order; a tendon needs it so that the deflection between nodes counts.
    second_order makes the axial forces accumulated at each moment act on the displaced structure,
    with what creep adds; a tendon does not bend more the part that holds it, and a structure that
    buckles ends the run with its stage and time. A combination with factors other than 1 then
    follows the whole construction again. changes also writes what changes in each stage.
    combinations and prescribed of the model stay empty."""
    materials: list[InputStaged_material]
    tendons: list[InputStaged_tendon]
    combinations: list[InputStaged_combination]
    steps: int
    member_parts: InputMember_parts
    changes: bool
    second_order: bool
    shortening: InputStaged_shortening

class InputSection_profileRequired(TypedDict):
    steel: str
    shape: InputSection_outline

class InputSection_profile(InputSection_profileRequired, total=False):
    """Structural steel, all inside the outline, where it takes the place of the concrete, or all
    outside. A filled tube is an outline with the core and a profile with a hole. initial is its
    strain at the origin, κy, and κz, 1/m, when the section has none. connection is the axial
    force that its connectors resist between the section and the place without moment, N: beyond
    it the profile slips in strength, and it does not in service."""
    id: str
    initial: list[float]  # [1, 1/m, 1/m]
    connection: float  # N
    local_buckling: InputProfile_buckling

class InputProfile_buckling(TypedDict):
    """Walls of a profile that can buckle by themselves. In strength, what buckles of each one does
    not work; service counts them whole and says how near they are; hinges leave them out. The
    modulus is that of the start of the curve of the steel."""
    poisson: float
    walls: list[InputSlender_wall]

InputSlender_wall_0Required = TypedDict("InputSlender_wall_0Required", {
    "kind": "Literal['flat']",
    "id": "str",
    "from": "list[float]",  # m
    "to": "list[float]",  # m
    "thickness": "float",  # m
    "edges": "list[Literal['free', 'simple', 'clamped']]",
    "curve": "InputSteel_curve",
})

class InputSlender_wall_0(InputSlender_wall_0Required, total=False):
    near_share: float
    against_concrete: bool

class InputSlender_wall_1Required(TypedDict):
    kind: Literal['round']
    id: str
    radius: float  # m
    thickness: float  # m
    curve: InputSteel_curve

class InputSlender_wall_1(InputSlender_wall_1Required, total=False):
    center: list[float]  # m
    against_concrete: bool

class InputSection_additionRequired(TypedDict):
    concrete: str
    shape: InputSection_outline

class InputSection_addition(InputSection_additionRequired, total=False):
    """Concrete outside the outline that started to work at another time, such as a slab on a precast
    beam. initial and connection are as in section_profile. Its concrete and that of the outline
    need a curve that is not a block."""
    id: str
    initial: list[float]  # [1, 1/m, 1/m]
    connection: float  # N

class InputSection_intervalRequired(TypedDict):
    part: str

class InputSection_interval(InputSection_intervalRequired, total=False):
    """What the time before a stage does to a part: creep is the creep strain of the stress that it
    had over its elastic strain, with the ageing coefficient of the stress that changes meanwhile;
    shrinkage is a strain, negative when it shortens; relaxation is the stress that steel loses at
    constant strain, Pa, or all that it loses without bond."""
    creep: float
    ageing: float
    shrinkage: float
    relaxation: float  # Pa

class InputSection_stageRequired(TypedDict):
    id: str

class InputSection_stage(InputSection_stageRequired, total=False):
    """Instant of a section built by stages: first passes the time of interval, and then parts
    appear, tendons are anchored with their stress, and force acts besides the earlier ones,
    [axial, My, Mz] in N and N·m. add names parts by id; the outline is section, and what no stage
    names appears in the first one."""
    interval: list[InputSection_interval]
    add: list[str]
    force: list[float]  # [N, N·m, N·m]

class InputBeam_partRequired(TypedDict):
    modulus: float  # Pa
    area: float  # m²
    inertia: float  # m⁴
    centroid: float  # m

class InputBeam_part(InputBeam_partRequired, total=False):
    """Part of a composite beam. centroid is a level, m, from any one that both parts share; inertia
    is about it. faces are the levels where its stresses are given."""
    faces: list[float]  # m

class InputBeam_connectorsRequired(TypedDict):
    stiffness: float  # N/m²

class InputBeam_connectors(InputBeam_connectorsRequired, total=False):
    """Connectors spread along a range, m, or the whole beam: force per slip and per length, that of
    each one over their spacing. strength is the force per length that they keep while they slip
    more; without it they stay elastic."""
    range: list[float]  # m
    strength: float  # N/m

class InputBeam_supportRequired(TypedDict):
    at: float  # m

class InputBeam_support(InputBeam_supportRequired, total=False):
    """Support at a distance from the start, m. clamped also holds the slope and both parts along the
    beam."""
    clamped: bool

class InputBeam_load_uniformRequired(TypedDict):
    force: float  # N/m

class InputBeam_load_uniform(InputBeam_load_uniformRequired, total=False):
    """Over a range, m, or the whole beam; positive up."""
    range: list[float]  # m

class InputBeam_load_points(TypedDict):
    """Force at a distance from the start; positive up."""
    at: float  # m
    force: float  # N

class InputBeam_loadRequired(TypedDict):
    id: str

class InputBeam_load(InputBeam_loadRequired, total=False):
    """What acts at once. strain is that of the upper part without stress less that of the lower one,
    such as the shrinkage of a slab, negative. lower_only is a load before the upper part and the
    connectors work, such as the wet slab."""
    uniform: list[InputBeam_load_uniform]
    points: list[InputBeam_load_points]
    strain: float
    lower_only: bool

class InputComposite_beamRequired(TypedDict):
    id: str
    length: float  # m
    upper: InputBeam_part
    lower: InputBeam_part
    supports: list[InputBeam_support]
    loads: list[InputBeam_load]

class InputComposite_beam(InputComposite_beamRequired, total=False):
    """Beam of two elastic parts that bend together and slip at their joint, as a slab on a steel
    beam. stations are equal places of the results, 21 by default; supports and point loads are
    added. elements is the least number of pieces, 200 by default."""
    connectors: list[InputBeam_connectors]
    stations: int
    elements: int

class InputComposite_beams(TypedDict):
    """Experimental. Composite beams with deformable connectors, simple or continuous: deflection,
    forces of each part, and slip. The structural model, cases, and combinations must be empty."""
    beams: list[InputComposite_beam]

class InputCounted_tendonRequired(TypedDict):
    id: str
    steel: str

class InputCounted_tendon(InputCounted_tendonRequired, total=False):
    """Tendon of stagedConstruction in a section of concrete_design. steel is the material of the
    design with its curve. strength_stress, Pa, is the stress of one without bond when the section
    reaches its strength; without it, the one it has."""
    strength_stress: float

class InputOptions(TypedDict, total=False):
    # Explicitly enables Experimental methods for this job.
    allow_experimental: bool

class ModelDocumentRequired(TypedDict):
    schema: Literal['engine-input/1']
    units: Literal['SI']
    model: InputModel
    cases: list[InputCase]
    combinations: list[InputCombination]
    analyses: list[InputAnalysis]
    options: InputOptions

class ModelDocument(ModelDocumentRequired, total=False):
    """SI: m, kg, s, N, Pa, rad; moments N·m. D2 in XY, Z=0; D3 with Z up. run: linearStatic, pDelta,
    pDeltaCombinations, modal, responseSpectrum, timeHistory, harmonic, randomVibration,
    movingLoads, footfall, raft, stagedConstruction, pushover, buckling.linear and combinations.
    pDelta is Stable and enabled by default (ENG-BENCH-002 (PR #132), provenance/ENG-
    BENCH-002.md). nonlinearStatic, soilProfile and consolidation1d are Experimental pending ENG-
    VAL-006 and require options.allow_experimental=true at the job root (Jonathan's decision via
    J0 2026-10-20). buckling.linear is Experimental while provenance/ENG-ANL-006.md stays unsigned
    and the Timoshenko-Gere page stays unknown; it requires the same opt-in, and so do
    timeHistory, harmonic, randomVibration, movingLoads, footfall, raft, stagedConstruction,
    pDeltaCombinations concreteSections, which checks sections without a structure,
    retainingWalls, which checks walls and their ground without one, and masonry, which checks
    masonry without one, and compositeBeams, for beams of two parts without one, and tanks, silos,
    and gravityDams, also without one, and connections, which checks pieces of steel connections
    without one, and cableNetwork and powerLines, which have their own nodes and towers, and
    steelMembers, which checks steel members under given forces; slopes, liquefaction, sheetWalls,
    and siteResponse are geotechnical, in SI, without a structure either, and piles, for piles and
    their groups, without one too, and solids, for bodies of finite elements with their own mesh.
    One analysis per run; explicit dynamic options. Nodal masses or a mass source from loads,
    without implicit summation; no suction tolerance (#86). Optional extensions: Winkler,
    releases, springs, uniaxial laws, nonlinearStatic, soilProfile and consolidation1d.
    Geotechnics: units with explicit prefixes kPa and kN/m³."""
    foundations: InputFoundations
    concrete_design: InputConcrete_design
    steel_design: InputSteel_design
    connection_design: InputConnection_design
    masonry_design: InputMasonry_design
    load_envelopes: list[InputLoad_envelope]

InputVector3: TypeAlias = list[float]

InputId: TypeAlias = int

InputDof: TypeAlias = Literal['Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']

InputMethod: TypeAlias = Literal['linearStatic', 'pDelta', 'pDeltaCombinations', 'modal', 'responseSpectrum', 'nonlinearStatic', 'soilProfile', 'consolidation1d', 'buckling.linear', 'timeHistory', 'pushover', 'concreteSections', 'retainingWalls', 'connections', 'cableNetwork', 'powerLines', 'tanks', 'compositeBeams', 'silos', 'gravityDams', 'masonry', 'steelMembers', 'slopes', 'liquefaction', 'sheetWalls', 'siteResponse', 'recordSpectrum', 'soilTests', 'groundImprovement', 'soilStructure', 'piles', 'harmonic', 'randomVibration', 'movingLoads', 'footfall', 'raft', 'stagedConstruction', 'solids', 'footings']

InputAnalysis: TypeAlias = LinearStaticAnalysis | PDeltaAnalysis | PDeltaCombinationsAnalysis | ModalAnalysis | SpectrumAnalysis | NonlinearStaticAnalysis | SoilProfileAnalysis | Consolidation1dAnalysis | BucklingLinearAnalysis | TimeHistoryAnalysis | PushoverAnalysis | ConcreteSectionsAnalysis | RetainingWallsAnalysis | ConnectionsAnalysis | CableNetworkAnalysis | PowerLinesAnalysis | TanksAnalysis | CompositeBeamsAnalysis | SilosAnalysis | GravityDamsAnalysis | MasonryAnalysis | SteelMembersAnalysis | SlopesAnalysis | LiquefactionAnalysis | SheetWallsAnalysis | SiteResponseAnalysis | RecordSpectrumAnalysis | SoilTestsAnalysis | GroundImprovementAnalysis | SoilStructureAnalysis | PilesAnalysis | HarmonicAnalysis | RandomVibrationAnalysis | MovingLoadsAnalysis | FootfallAnalysis | RaftAnalysis | StagedConstructionAnalysis | SolidsAnalysis | FootingsAnalysis

InputMember_parts: TypeAlias = Literal[1, 2, 4, 8]

InputWinkler: TypeAlias = InputWinklerK | InputWinklerKyKz

InputSection_outline: TypeAlias = InputOutline_rectangle | InputOutline_circle | InputOutline_polygon

InputConnection_part: TypeAlias = InputConnection_part_0 | InputConnection_part_1 | InputConnection_part_2 | InputConnection_part_3

InputCable_form: TypeAlias = InputCable_form_force_density | InputCable_form_relaxation

InputCable_control: TypeAlias = InputCable_control_load | InputCable_control_displacement | InputCable_control_arc_length

InputSteel_shape: TypeAlias = InputSteel_shape_0 | InputSteel_shape_1 | InputSteel_shape_2 | InputSteel_shape_3 | InputSteel_shape_4 | InputSteel_shape_5 | InputSteel_shape_6 | InputSteel_shape_7 | InputSteel_shape_8

InputSteel_curve: TypeAlias = InputSteel_curve_0 | InputSteel_curve_1 | InputSteel_curve_2 | InputSteel_curve_3

InputSlender_wall: TypeAlias = InputSlender_wall_0 | InputSlender_wall_1

class ResultNodeIdentity(TypedDict):
    id: ResultId
    dim: Literal['D2', 'D3']
    coordinates: list[float]
    dofs: list[ResultDof]

class ResultMemberIdentityRequired(TypedDict):
    id: ResultId
    nodes: list[ResultId]
    element: str
    section: str
    law: str

class ResultMemberIdentity(ResultMemberIdentityRequired, total=False):
    # Local end_forces_local labels for springs, including moving end j connected to ground.
    # Optional; absent from historical members.
    end_dofs: list[str]

class ResultShell_identityRequired(TypedDict):
    id: ResultId
    nodes: list[ResultId]
    thickness: float
    law: str
    kind: str
    # Global directions of local x, y and the normal z.
    axes: list[list[float]]

class ResultShell_identity(ResultShell_identityRequired, total=False):
    """Walls and slabs of the model. Present only when it has shells. With a section, law is empty
    and thickness is the distance between the faces."""
    section: str

class ResultShellPoint(TypedDict):
    # Natural coordinates of the point: from -1 to 1 with four nodes; with three, the shapes of the
    # second and the third node.
    position: list[float]
    # [Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy] in N/m, N·m/m and N/m. Tension is positive; a positive
    # moment stretches the face of the +z normal.
    resultants: list[float]

class ResultShell_strains(TypedDict):
    law: str
    min: float
    max: float

class ResultShellRequired(TypedDict):
    id: ResultId
    points: list[ResultShellPoint]

class ResultShell(ResultShellRequired, total=False):
    """Resultants per meter of width in local axes: the center first, then the corners in node order."""
    # Only with a reinforced section: least and greatest principal strain of the concrete, and then
    # the strains of each layer of bars, by the name of its law, over the element and its thickness.
    strains: list[ResultShell_strains]

class ResultGroundRequired(TypedDict):
    id: str
    # Force of the ground on the shells, global axes, N, with friction and the ground beyond the
    # border.
    force: list[float]
    max: ResultGround_pressure
    # Negative where the ground would have to pull.
    min: ResultGround_pressure
    # At each node, in ascending order.
    pressures: list[ResultGround_pressure]

class ResultGround(ResultGroundRequired, total=False):
    """Ground of a bed of model.shell_beds. In the extremes of a spectrum or of a time history, each
    value is the extreme of its own."""
    # Only with compression_only: part of the area of the shells that presses the ground.
    contact: float

class ResultGround_pressure(TypedDict):
    node: ResultId
    # Pa, positive where the ground pushes. With shear stiffness it is k w - G lap(w) inside and k w
    # at the nodes of the border, where the ground also has a force along the line, only in force.
    pressure: float

class ResultCombination(TypedDict):
    id: str
    results: ResultCase

class ResultNode(TypedDict):
    id: ResultId
    displacements: ResultVector6
    prescribed_displacements: list[float | None]
    reactions: ResultVector6

class ResultStationRequired(TypedDict):
    position: float
    forces_local: ResultVector6

class ResultStation(ResultStationRequired, total=False):
    # Only in the envelopes and seismic_combinations of a spectrum. Row i has [N, My, Mz] when the
    # i-th of them has the value in forces_local. In an envelope, the signs of a row can only change
    # all together; in a combination they are final.
    concurrent: list[list[float]]

class ResultExtreme(TypedDict):
    value: float
    at_station: float

class ResultFieldExtremes(TypedDict):
    field: Literal['N', 'Vy', 'Vz', 'T', 'My', 'Mz']
    max: ResultExtreme
    min: ResultExtreme

class ResultMemberRequired(TypedDict):
    id: ResultId
    end_forces_local: list[float]
    stations: list[ResultStation]
    extremes: list[ResultFieldExtremes]

class ResultMember(ResultMemberRequired, total=False):
    sections: list[ResultSection_state]
    hinges: list[ResultHinge_state]
    isolator: ResultIsolator_state

class ResultCaseRequired(TypedDict):
    case: str
    factor: float
    nodes: list[ResultNode]
    members: list[ResultMember]

class ResultCase(ResultCaseRequired, total=False):
    shells: list[ResultShell]
    stories: list[ResultStory]
    struts: list[ResultStrut_force]
    strips: list[ResultStrip]
    # Only with model.shell_beds, in its order.
    ground: list[ResultGround]
    # Only with model.member_beds, in its order.
    member_ground: list[ResultMember_ground]
    raft: ResultRaft_result

class ResultEntity(TypedDict):
    kind: Literal['node', 'member', 'dof', 'case', 'law']
    id: int | str

class ResultDiagnostic_data(TypedDict, total=False):
    """Only when a limit was passed or the place is known, in SI whatever the units of the document.
    limit says which one, so that no program has to read cause: mode_count, more modes than
    movements with mass; buckling_factors, fewer positive load factors than modes;
    spectrum_period, a period outside period_range of its table; section_equilibrium, no strains
    balance force, N, My, and Mz, in service; member_buckling, a compression that reaches
    buckling_load; free_movement, nothing holds dof of the node in entities; pattern_force, the
    pattern of a pushover has no force along its direction; rotation_limit, in a nonlinear
    timeHistory something turns rotation, rad, at time, s; MAX_RESULT_ROWS, the results would have
    requested_rows. The others say where: case is the case or combination and position x/L."""
    limit: Literal['mode_count', 'buckling_factors', 'spectrum_period', 'section_equilibrium', 'member_buckling', 'free_movement', 'pattern_force', 'rotation_limit', 'MAX_RESULT_ROWS']
    requested_modes: int
    available_modes: int
    positive_factors: int
    period: float
    period_range: list[float]
    compression: float
    buckling_load: float
    force: list[float]
    dof: Literal['Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']
    section_id: str
    slab_id: str
    member_id: int
    strip_id: str
    case: str
    position: float
    rotation: float
    rotation_limit: float
    time: float
    requested_rows: int
    available_rows: int
    node_id: int
    shell_id: int

class ResultDiagnosticRequired(TypedDict):
    code: str
    severity: Literal['info', 'warning', 'error']
    entities: list[ResultEntity]
    cause: str
    hint: str | None

class ResultDiagnostic(ResultDiagnosticRequired, total=False):
    # Only when a limit was passed or the place is known, in SI whatever the units of the document.
    # limit says which one, so that no program has to read cause: mode_count, more modes than
    # movements with mass; buckling_factors, fewer positive load factors than modes;
    # spectrum_period, a period outside period_range of its table; section_equilibrium, no strains
    # balance force, N, My, and Mz, in service; member_buckling, a compression that reaches
    # buckling_load; free_movement, nothing holds dof of the node in entities; pattern_force, the
    # pattern of a pushover has no force along its direction; rotation_limit, in a nonlinear
    # timeHistory something turns rotation, rad, at time, s; MAX_RESULT_ROWS, the results would have
    # requested_rows. The others say where: case is the case or combination and position x/L.
    data: ResultDiagnostic_data

class ResultParticipation(TypedDict):
    direction: list[float]
    total_mass: float
    free_mass: float
    factor: float
    effective_mass: float
    cumulative_effective_mass: float
    mass_fraction: float | None
    cumulative_mass_fraction: float | None

class ResultSpectrumResponse(TypedDict):
    direction: list[float]
    damping: float
    spectral_acceleration: float
    modal_displacement: float
    equivalent_forces: list[float]
    nodes: list[ResultNode]
    base_shear: float

class ResultMode(TypedDict):
    mode: int
    eigenvalue: float
    angular_frequency: float
    frequency_hz: float
    period: float | None
    normalization: Literal['mass']
    shape: list[ResultNode]
    participation: list[ResultParticipation]
    spectrum_responses: list[ResultSpectrumResponse]

class ResultResidual_response(TypedDict):
    """Static response of the mass outside the modes to residual_acceleration, with its sign, and its
    base shear along the direction, N. The envelope adds its square to that of the modes together."""
    nodes: list[ResultNode]
    base_shear: float

class ResultEnvelopeRequired(TypedDict):
    direction: None | list[float]
    factor: float | None
    nodes: list[ResultNode]
    base_shear: float

class ResultEnvelope(ResultEnvelopeRequired, total=False):
    """Greatest values of a spectrum: one envelope per direction, without its factor, and last their
    combination. They have no sign, since each one can be positive or negative, and do not act
    together. Each value is combined between modes and then between directions. The min of
    extremes is minus the max."""
    # What multiplied the spectrum to reach minimum_base_shear, already in every value. Only in the
    # directions that ask for it.
    scale: float
    # Only in the directions with an eccentricity, one per story. Already in the other values.
    accidental_torsion: list[ResultStory_torsion]
    # Only in the directions with residual_acceleration. Already in the other values.
    residual: ResultResidual_response
    # Force on the ground along X, Y, Z, N.
    base_force: list[float]
    members: list[ResultMember]
    shells: list[ResultShell]
    stories: list[ResultStory]
    strips: list[ResultStrip]
    # Only with model.shell_beds, in its order.
    ground: list[ResultGround]
    # Only with model.member_beds, in its order.
    member_ground: list[ResultMember_ground]

class ResultCaseFactor(TypedDict):
    case: str
    factor: float

class ResultPDeltaIterationRequired(TypedDict):
    iteration: int
    relative_displacement_change: float
    free_residual_norm: float
    relative_free_residual: float

class ResultPDeltaIteration(ResultPDeltaIterationRequired, total=False):
    # Maximum over free DOFs of |r_i|/(tolerance·ref_group + 64·m_i·eps·(|K+Kg||u|)_i); forces and
    # moments have separate references. Converges if <= 1 and the relative displacement change
    # criterion is satisfied.
    residual_convergence_ratio: float

class ResultPDeltaConvergence(TypedDict):
    method: Literal['pDelta']
    status: Literal['ok', 'notConverged', 'unstable']
    gravity: ResultCaseFactor
    lateral: ResultCaseFactor
    tolerance: float
    max_iterations: int
    displacement_scale: float
    rotation_scale: float
    inertia: list[int]
    inertia_uses_2x2: bool | None
    iterations: list[ResultPDeltaIteration]

class ResultP_delta_combinations_convergence(TypedDict):
    method: Literal['pDeltaCombinations']
    status: Literal['ok', 'notConverged', 'unstable']
    tolerance: float
    max_iterations: int
    combinations: list[ResultP_delta_combination_report]

class ResultP_delta_combination_report(TypedDict):
    """correction is the last change of the displacements over the solution, in the energy norm,
    without units. inertia counts the positive, negative and zero eigenvalues of K + Kg: any
    negative one means that the combination buckles the structure."""
    id: str
    status: Literal['ok', 'notConverged', 'unstable']
    iterations: int
    correction: float
    inertia: list[int]

class ResultNewton_step(TypedDict):
    load_factor: float
    iterations: int
    converged: bool
    force_norm: float
    displacement_norm: float
    energy_norm: float
    relative_force_norm: float
    relative_displacement_norm: float
    relative_energy_norm: float
    results: None | ResultCase
    element_states: None | list[list[float]]

class ResultNewton_convergenceRequired(TypedDict):
    method: Literal['nonlinearStatic']
    case: str
    status: Literal['ok', 'notConverged', 'unstable']
    accepted_factor: float | None
    tolerance: float
    max_iterations: int
    force_scale: float
    displacement_tolerance: float | None
    energy_tolerance: float | None
    displacement_scale: float
    energy_scale: float
    steps: list[ResultNewton_step]

class ResultNewton_convergence(ResultNewton_convergenceRequired, total=False):
    # Factor whose attempted step produced a singular tangent; no trial displacements.
    failed_factor: float

class ResultSoil_stateRequired(TypedDict):
    depth_m: float
    total_vertical_kpa: float
    pore_pressure_kpa: float
    effective_vertical_kpa: float
    assumed_parameters: list[str]

class ResultSoil_state(ResultSoil_stateRequired, total=False):
    # Fields whose provenance is correlated; only if there are any.
    correlated_parameters: list[str]
    # Fields whose provenance is range; only if there are any.
    range_parameters: list[str]

class ResultSoil_result(TypedDict):
    method: Literal['soilProfile']
    states: list[ResultSoil_state]

class ResultConsolidation_stateRequired(TypedDict):
    time_s: float
    delta_stress_kpa: float
    excess_pore_pressure_kpa: list[float]
    settlement_m: float
    mean_degree: float | None

class ResultConsolidation_state(ResultConsolidation_stateRequired, total=False):
    """State at an output time. lift_stress_kpa, the stress of lifts at each node, apart from
    delta_stress_kpa, is there with lifts; secondary_m, the settlement by secondary compression,
    apart from settlement_m, with secondary. mean_degree is relative to the loads of that time."""
    lift_stress_kpa: list[float]
    secondary_m: float

class ResultConsolidation_derivedRequired(TypedDict):
    layer: int

class ResultConsolidation_derived(ResultConsolidation_derivedRequired, total=False):
    """Property derived from the other two given for the layer, with cv = k/(mv·γw): exactly one of
    cv_m2_s, m²/s, mv_per_kpa, 1/kPa, and k_m_s, m/s. layer is its index from the top."""
    cv_m2_s: float
    mv_per_kpa: float
    k_m_s: float

class ResultConsolidation_resultRequired(TypedDict):
    method: Literal['consolidation1d']
    depths_m: list[float]
    assumed_parameters: list[str]
    states: list[ResultConsolidation_state]

class ResultConsolidation_result(ResultConsolidation_resultRequired, total=False):
    derived: list[ResultConsolidation_derived]
    # Fields whose provenance is correlated; only if there are any.
    correlated_parameters: list[str]
    # Fields whose provenance is range; only if there are any.
    range_parameters: list[str]
    # Time of each goal, s, in the order given; null if it is not met by the last output.
    goals: list[float | None]
    # Time at which the primary compression got to primary_degree, s, from which the secondary one
    # counts; null if it did not. Only with secondary.
    primary_end_s: float | None

class ResultStory_identity(TypedDict):
    """Stories of the model; only when it has them. bottom_point and top_point are the centroids of
    the areas that cross each level, m: the moments of the cases are about them, and null means
    that nothing crosses. mass is the nodal mass along X and Y above the lower level and up to the
    upper one, kg, as the analysis used it. center_of_rigidity is the point of the upper diaphragm
    that a torque leaves in place; null without exactly one free diaphragm at that level. Centers
    are [x, y] in m, null in D2."""
    id: str
    bottom: float
    top: float
    bottom_point: list[float] | None
    top_point: list[float] | None
    mass: list[float]
    center_of_mass: list[float] | None
    center_of_rigidity: list[float] | None
    groups: list[ResultStory_points]

class ResultStory_points(TypedDict):
    id: str
    bottom_point: list[float] | None
    top_point: list[float] | None

class ResultStoryRequired(TypedDict):
    id: str
    drift_x: None | ResultDrift_range
    drift_y: None | ResultDrift_range
    bottom: ResultVector6
    top: ResultVector6
    groups: list[ResultStory_group]

class ResultStory(ResultStoryRequired, total=False):
    """Forces [Fx, Fy, Fz, Mx, My, Mz] that the part above applies on the part below, just above the
    lower level (bottom) and just below the upper one (top), global axes, N and N·m; those of a
    group with along, in its axes. Moments about bottom_point and top_point of the same story or
    group. groups has only those that reach the story."""
    lateral: ResultStory_stiffness
    concurrent: ResultCut_concurrent

class ResultStory_stiffness(TypedDict):
    """Only in the linearStatic cases with seismic_load, along its direction. stiffness, N/m, is the
    force at the upper level over the mean of the greatest and least relative displacements of the
    vertical lines; null without force or displacement. The ratios are over the story above and
    over the mean of the three stories above, or of those that there are. torsion_ratio is the
    greatest drift over that mean."""
    stiffness: float | None
    ratio_above: float | None
    ratio_three_above: float | None
    torsion_ratio: float | None

class ResultSeismic_forces(TypedDict):
    """Forces of a case with seismic_load: weight above the base and base shear, N, and one entry per
    story of the model."""
    case: str
    direction: list[float]
    weight: float
    base_shear: float
    stories: list[ResultStory_force]

class ResultStory_forceRequired(TypedDict):
    id: str
    weight: float
    force: float
    torsion: float
    center: list[float] | None

class ResultStory_force(ResultStory_forceRequired, total=False):
    """Weight above the lower level and up to the upper one, N; force along the direction, N, at
    center, [x, y] of the weight in m; accidental torsion about Z, N·m, already multiplied by
    amplification, which is only there with torsion_amplification. center is null without weight
    or in D2."""
    amplification: float

class ResultStory_torsion(TypedDict):
    """What a floor adds to the greatest shear of the story above along the direction, N, and its
    accidental torsion about Z to either side, N·m, already multiplied by amplification."""
    id: str
    force: float
    torsion: float
    amplification: float

class ResultStory_groupRequired(TypedDict):
    id: str
    bottom: ResultVector6
    top: ResultVector6

class ResultStory_group(ResultStory_groupRequired, total=False):
    concurrent: ResultCut_concurrent

ResultMasonry_section_checkRequired = TypedDict("ResultMasonry_section_checkRequired", {
    "check": "Literal['axial', 'sliding', 'diagonal', 'toe_crushing', 'rocking', 'flexure']",
    "from": "str",
    "position": "float",
    "demand": "float",
    "strength": "float",
    "compression": "float",
    "shear": "float",
    "moment": "float",
})

class ResultMasonry_section_check(ResultMasonry_section_checkRequired, total=False):
    """demand and strength are forces, N, for axial, sliding, and diagonal, and moments, N·m, for the
    others. Without utilization, nothing resists the demand."""
    side: Literal['maximum', 'minimum']
    utilization: float

class ResultMasonry_leaning_state(TypedDict):
    eccentricity: float
    at: float
    stress: float

ResultMasonry_leaningRequired = TypedDict("ResultMasonry_leaningRequired", {
    "from": "str",
    "compression": "float",
    "moments": "list[float]",
    "pressure": "float",
})

class ResultMasonry_leaning(ResultMasonry_leaningRequired, total=False):
    """Wall between two floors out of its plane, per metre of length: moments at the lower and upper
    end, N, and the pressure that balances their shears, Pa. utilization is the stress over its
    strength; without it, the wall falls."""
    side: Literal['maximum', 'minimum']
    utilization: float
    eccentricities: list[float]
    state: ResultMasonry_leaning_state

ResultMasonry_tie_forceRequired = TypedDict("ResultMasonry_tie_forceRequired", {
    "from": "str",
    "position": "float",
    "force": "float",
})

class ResultMasonry_tie_force(ResultMasonry_tie_forceRequired, total=False):
    """Size of the force and where it comes from. strength is that of its section, if it has one for
    this force."""
    side: Literal['maximum', 'minimum']
    strength: float
    utilization: float

class ResultMasonry_beam_forceRequired(TypedDict):
    force: float

class ResultMasonry_beam_force(ResultMasonry_beam_forceRequired, total=False):
    strength: float
    utilization: float

class ResultMasonry_tieRequired(TypedDict):
    tie: str
    shear: ResultMasonry_tie_force

class ResultMasonry_tie(ResultMasonry_tieRequired, total=False):
    """Vertical tie of a cracked wall, N. compression is at the end where a strut lands, with its
    whole vertical part, so an upper bound. shear is the push of a strut on one of its ends."""
    tension: ResultMasonry_tie_force
    compression: ResultMasonry_tie_force

ResultMasonry_tied_panelRequired = TypedDict("ResultMasonry_tied_panelRequired", {
    "ties": "list[str]",
    "from": "str",
    "position": "float",
    "shear": "float",
    "strut": "float",
    "beam_tension": "ResultMasonry_beam_force",
    "beam_shear": "ResultMasonry_beam_force",
})

class ResultMasonry_tied_panel(ResultMasonry_tied_panelRequired, total=False):
    """Panel between two vertical ties in the case of its largest shear, N: its part of that shear,
    the compression of its strut, and the tension and the vertical push on the horizontal ties
    above and below it."""
    side: Literal['maximum', 'minimum']

ResultMasonry_confinement_crackingRequired = TypedDict("ResultMasonry_confinement_crackingRequired", {
    "from": "str",
    "position": "float",
    "compression": "float",
    "shear": "float",
    "strength": "float",
})

class ResultMasonry_confinement_cracking(ResultMasonry_confinement_crackingRequired, total=False):
    """Largest share of the shear that cracks the masonry along its diagonal, without factor. Without
    utilization, the tension leaves nothing that resists."""
    side: Literal['maximum', 'minimum']
    utilization: float

class ResultMasonry_confinementRequired(TypedDict):
    state: Literal['uncracked', 'diagonal', 'lifted']
    # Largest share of the shear that cracks the masonry along its diagonal, without factor. Without
    # utilization, the tension leaves nothing that resists.
    cracking: ResultMasonry_confinement_cracking

class ResultMasonry_confinement(ResultMasonry_confinementRequired, total=False):
    """Concrete ties of a wall once its masonry cracks: uncracked has no forces; diagonal, a case
    reaches the cracking shear; lifted, none does, but one pulls the whole wall. The forces
    replace those of the same ties in the analysis."""
    ties: list[ResultMasonry_tie]
    panels: list[ResultMasonry_tied_panel]

ResultMasonry_shared_forceRequired = TypedDict("ResultMasonry_shared_forceRequired", {
    "from": "str",
    "position": "float",
    "force": "float",
    "walls": "list[float]",
    "bars": "float",
})

class ResultMasonry_shared_force(ResultMasonry_shared_forceRequired, total=False):
    """Size of the force, N: the sum of what each wall gives, in the order of walls and zero while it
    is not cracked, and of bars, which makes the axial force of the analysis in members count
    once. position goes from the first of ends to the second. With a spectrum the force is
    combined mode by mode, walls and bars are those that act with it, and seismic is the part of
    the earthquake."""
    side: Literal['maximum', 'minimum']
    seismic: float
    strength: float
    utilization: float

ResultMasonry_shared_caseRequired = TypedDict("ResultMasonry_shared_caseRequired", {
    "from": "str",
})

class ResultMasonry_shared_case(ResultMasonry_shared_caseRequired, total=False):
    """Largest tension and compression of a shared tie in one case, each at its worst place. Without
    one of them, nothing pulls it, or presses it."""
    tension: ResultMasonry_shared_force
    compression: ResultMasonry_shared_force

class ResultMasonry_shared_tie_wallsRequired(TypedDict):
    wall: str
    tie: str
    state: Literal['uncracked', 'diagonal', 'lifted']

class ResultMasonry_shared_tie_walls(ResultMasonry_shared_tie_wallsRequired, total=False):
    """A wall of the tie, with the story and the state of its record, and the id of the tie in it."""
    story: str

class ResultMasonry_shared_tieRequired(TypedDict):
    tie: str
    ends: list[list[float]]
    walls: list[ResultMasonry_shared_tie_walls]

class ResultMasonry_shared_tie(ResultMasonry_shared_tieRequired, total=False):
    """Whole axial force of a vertical tie of several walls between two heights, ends, where some of
    them start or end. With shared_ties_detail also where only one wall has it. It replaces the
    tension and the compression of the tie in the record of each wall. The shears stay there."""
    # Those of the model that stand in the tie.
    members: list[int]
    tension: ResultMasonry_shared_force
    compression: ResultMasonry_shared_force
    # One for each case of strength, in its order, with shared_ties_detail.
    cases: list[ResultMasonry_shared_case]

class ResultMasonry_wall_check_left_out(TypedDict):
    """Largest moment and shear out of the plane, and torsion, that nothing here compares."""
    moment: float
    shear: float
    torsion: float

class ResultMasonry_wall_checkRequired(TypedDict):
    wall: str
    checks: list[ResultMasonry_section_check]

class ResultMasonry_wall_check(ResultMasonry_wall_checkRequired, total=False):
    """checks has the worst place of each check in the plane, and governing the worst of them."""
    story: str
    governing: ResultMasonry_section_check
    out_of_plane: ResultMasonry_leaning
    # Largest moment and shear out of the plane, and torsion, that nothing here compares.
    left_out: ResultMasonry_wall_check_left_out
    confinement: ResultMasonry_confinement

ResultMasonry_strut_check_worstRequired = TypedDict("ResultMasonry_strut_check_worstRequired", {
    "from": "str",
    "force": "float",
})

class ResultMasonry_strut_check_worst(ResultMasonry_strut_check_worstRequired, total=False):
    side: Literal['maximum', 'minimum']
    utilization: float

class ResultMasonry_strut_checkRequired(TypedDict):
    infill: str
    member: ResultId
    width: float
    mode: Literal['compression', 'corner', 'sliding', 'diagonal']
    strength: float
    worst: ResultMasonry_strut_check_worst

class ResultMasonry_strut_check(ResultMasonry_strut_checkRequired, total=False):
    # E A of the member over that of the diagonal: 1 if the model has its stiffness.
    stiffness_share: float
    # Largest tension of the member, N, which an infill does not take.
    tension: float

class ResultMasonry_design_results(TypedDict, total=False):
    walls: list[ResultMasonry_wall_check]
    struts: list[ResultMasonry_strut_check]
    shared_ties: list[ResultMasonry_shared_tie]

ResultConnection_check_governingRequired = TypedDict("ResultConnection_check_governingRequired", {
    "utilization": "float",
    "limit": "str",
    "from": "str",
    "action": "str",
    "force": "ResultVector3",
    "moment": "ResultVector3",
})

class ResultConnection_check_governing(ResultConnection_check_governingRequired, total=False):
    """State that uses most of a strength, as in the governing of connections. action names it in the
    piece."""
    index: int
    piece: str

ResultConnection_check_unstable = TypedDict("ResultConnection_check_unstable", {
    "from": "str",
    "action": "str",
    "force": "ResultVector3",
    "moment": "ResultVector3",
})

class ResultConnection_check_left_out(TypedDict):
    """Largest size of each force and moment that this type of piece does not take. Another piece has
    to."""
    force: ResultVector3
    moment: ResultVector3

ResultConnection_check_semi_rigidRequired = TypedDict("ResultConnection_check_semi_rigidRequired", {
    "stiffness": "float",
    "initial": "float",
    "from": "str",
    "moment": "float",
    "rotation": "float",
    "change": "float",
    "iterations": "int",
})

class ResultConnection_check_semi_rigid(ResultConnection_check_semi_rigidRequired, total=False):
    """Stiffness of the joint in the analysis. from, moment, and rotation are those that set it; the
    moment is positive when it pulls the rows above, as in joints."""
    # At which the first row breaks, rad, with axial if it is there and without axial force
    # otherwise.
    rotation_capacity: float
    # Of the end there, N, tension positive, with axial in the check.
    axial: float
    # 1 − M₂/M₁ there, with opposite in the check. Below zero the other beam turns the panel back.
    shear_ratio: float

class ResultConnection_checkRequired(TypedDict):
    id: str
    piece: str
    node: ResultId

class ResultConnection_check(ResultConnection_checkRequired, total=False):
    """Piece of connection_design under the forces of the member on it, N and N·m, in the axes of the
    piece and about its origin."""
    member: ResultId
    # State that uses most of a strength, as in the governing of connections. action names it in the
    # piece.
    governing: ResultConnection_check_governing
    # First state that nothing balances: the piece fails, and governing does not count it.
    unstable: ResultConnection_check_unstable
    # Largest size of each force and moment that this type of piece does not take. Another piece has
    # to.
    left_out: ResultConnection_check_left_out
    # Stiffness of the joint in the analysis. from, moment, and rotation are those that set it; the
    # moment is positive when it pulls the rows above, as in joints.
    semi_rigid: ResultConnection_check_semi_rigid
    limits: list[ResultConnection_check_limit]

ResultEnvelope_peaksRequired = TypedDict("ResultEnvelope_peaksRequired", {
    "rows": "list[list[float | None]]",
    "from": "list[str]",
})

class ResultEnvelope_peaks(ResultEnvelope_peaksRequired, total=False):
    """Row i has all the components when the i-th is extreme, so the extreme is rows[i][i]; from[i]
    is its case or combination and at[i], only in extremes, its x/L. null where a spectrum does
    not say what acts at the same time."""
    at: list[float]

class ResultEnvelope_rows(TypedDict):
    maximum: ResultEnvelope_peaks
    minimum: ResultEnvelope_peaks

class ResultEnvelope_node(TypedDict):
    id: ResultId
    displacements: ResultEnvelope_rows
    reactions: ResultEnvelope_rows

class ResultEnvelope_station(TypedDict):
    """Section that all the cases have, with [N, Vy, Vz, T, My, Mz]."""
    position: float
    maximum: ResultEnvelope_peaks
    minimum: ResultEnvelope_peaks

class ResultEnvelope_member(TypedDict):
    id: ResultId
    stations: list[ResultEnvelope_station]
    # Over all the stations of all the cases, also those where the diagrams of only one turn.
    extremes: ResultEnvelope_rows

class ResultEnvelope_strip(TypedDict):
    id: str
    stations: list[ResultEnvelope_station]
    extremes: ResultEnvelope_rows

class ResultEnvelope_shell_points(TypedDict):
    position: list[float]
    # [Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy], per meter of width.
    resultants: ResultEnvelope_rows

class ResultEnvelope_shell(TypedDict):
    id: ResultId
    points: list[ResultEnvelope_shell_points]

ResultEnvelope_drift = TypedDict("ResultEnvelope_drift", {
    "value": "float",
    "node": "ResultId",
    "from": "str",
})

class ResultEnvelope_drifts(TypedDict):
    """null without two nodes on a vertical line."""
    max: ResultEnvelope_drift
    min: ResultEnvelope_drift

class ResultEnvelope_group(TypedDict):
    id: str
    bottom: ResultEnvelope_rows
    top: ResultEnvelope_rows

class ResultEnvelope_story(TypedDict):
    """Forces and drifts as in the stories of a case."""
    id: str
    bottom: ResultEnvelope_rows
    top: ResultEnvelope_rows
    drift_x: ResultEnvelope_drifts
    drift_y: ResultEnvelope_drifts
    groups: list[ResultEnvelope_group]

ResultEnvelope_pressure = TypedDict("ResultEnvelope_pressure", {
    "node": "ResultId",
    "pressure": "float",
    "from": "str",
})

class ResultEnvelope_ground_pressure(TypedDict):
    max: ResultEnvelope_pressure
    min: ResultEnvelope_pressure

class ResultEnvelope_ground(TypedDict):
    id: str
    force: ResultEnvelope_rows
    pressure: ResultEnvelope_ground_pressure

class ResultMember_pressure(TypedDict):
    member: ResultId
    position: float
    pressure: float

class ResultMember_ground_members_stationsRequired(TypedDict):
    position: float
    # Force of the ground on the member per length along its local y and z, N/m.
    load: list[float]

class ResultMember_ground_members_stations(ResultMember_ground_members_stationsRequired, total=False):
    # Only with width: Pa, positive where the ground pushes.
    pressure: float

class ResultMember_ground_members(TypedDict):
    id: ResultId
    stations: list[ResultMember_ground_members_stations]

class ResultMember_groundRequired(TypedDict):
    id: str
    # Force of the ground on the members, global axes, N.
    force: list[float]
    # Moment of that force about the point about, global axes, N·m.
    moment: list[float]
    # Middle of the members by their length, global axes, m.
    about: list[float]
    members: list[ResultMember_ground_members]

class ResultMember_ground(ResultMember_groundRequired, total=False):
    """Ground along the members of a bed of model.member_beds. In the extremes of a spectrum or of a
    time history, each value is the extreme of its own."""
    max: ResultMember_pressure
    # Negative where the ground would have to pull.
    min: ResultMember_pressure
    # Only with compression_only: part of the length of the members that presses the ground.
    contact: float

ResultEnvelope_member_pressure = TypedDict("ResultEnvelope_member_pressure", {
    "member": "ResultId",
    "position": "float",
    "pressure": "float",
    "from": "str",
})

class ResultEnvelope_member_ground_pressure(TypedDict):
    max: ResultEnvelope_member_pressure
    min: ResultEnvelope_member_pressure

class ResultEnvelope_member_groundRequired(TypedDict):
    id: str
    force: ResultEnvelope_rows
    moment: ResultEnvelope_rows

class ResultEnvelope_member_ground(ResultEnvelope_member_groundRequired, total=False):
    pressure: ResultEnvelope_member_ground_pressure

class ResultLoad_envelopeRequired(TypedDict):
    id: str
    of: list[str]
    nodes: list[ResultEnvelope_node]
    members: list[ResultEnvelope_member]

class ResultLoad_envelope(ResultLoad_envelopeRequired, total=False):
    """Greatest and least value of every response over the cases and combinations of of, with the
    units and axes of a case. On a tie, the first of them governs."""
    shells: list[ResultEnvelope_shell]
    stories: list[ResultEnvelope_story]
    strips: list[ResultEnvelope_strip]
    ground: list[ResultEnvelope_ground]
    member_ground: list[ResultEnvelope_member_ground]

class ResultCut_concurrent(TypedDict):
    """Only where a station has concurrent, and with the same meaning, for [Fz, Mx, My] in D3 and
    [Fy, Mx, Mz] in D2: the axial force and moments that a wall resists together at each level."""
    bottom: ResultCoupled
    top: ResultCoupled

class ResultSeismic_combination_base_force(TypedDict):
    """Force on the ground along X, Y, Z, N."""
    maximum: ResultVector3
    minimum: ResultVector3

class ResultSeismic_combination(TypedDict):
    """Greatest and least value of every response to static loads and a spectrum in both senses. The
    values of a case do not act together; those of a row of concurrent do."""
    id: str
    spectrum_factor: float
    # Force on the ground along X, Y, Z, N.
    base_force: ResultSeismic_combination_base_force
    maximum: ResultCase
    minimum: ResultCase

class ResultDrift_range(TypedDict):
    """Greatest and least drift among the vertical lines with a node at both levels; null without
    any."""
    max: ResultDrift
    min: ResultDrift

class ResultDrift(TypedDict):
    """Relative displacement over the height of the story, and the upper node of the line."""
    value: float
    node: ResultId

class ResultBuckling_modeRequired(TypedDict):
    mode: int
    eigenvalue: float
    normalization: Literal['negative_kg']
    shape: list[ResultNode]

class ResultBuckling_mode(ResultBuckling_modeRequired, total=False):
    """lambda of K + lambda Kg = 0. negative_kg means the free shape satisfies phi^T (-Kg) phi = 1.
    The global shape is a displacement in m and rad. members has the shape between the nodes, only
    with member_parts above 1: a column can buckle between two nodes that do not move."""
    members: list[ResultMember_shape]

class ResultShape_pointRequired(TypedDict):
    position: float
    displacements: ResultVector6

class ResultShape_point(ResultShape_pointRequired, total=False):
    twist_rate: float

class ResultMember_shapeRequired(TypedDict):
    id: ResultId
    points: list[ResultShape_point]

class ResultMember_shape(ResultMember_shapeRequired, total=False):
    """Movement of interior sections of a member, x/L, in global axes: Ux, Uy, Uz, Rx, Ry, and Rz, on
    the scale of the shape. They are the rows of matrices at its joints, with the same
    member_parts. twist_rate, only in a member that warps, is the derivative of its turn about the
    axis from its first node to its last one, rad/m, the same for both parts that meet there, and
    end_twist_rates those of its two ends, which warp freely. They follow from the turns of the
    sections by the stiffness of the member, so they are not unknowns of matrices."""
    end_twist_rates: list[float]

class ResultBuckling_result(TypedDict):
    """Lowest finite buckling factors. A numerically zero factor is a mechanism or rigid mode of K."""
    rigid_mode_count: int
    modes: list[ResultBuckling_mode]

class ResultNode_historyRequired(TypedDict):
    id: ResultId
    displacements: list[ResultVector6]
    accelerations: list[ResultVector6]

class ResultNode_history(ResultNode_historyRequired, total=False):
    """One row per step. Displacements relative to the ground, m and rad; velocities relative to the
    ground, m/s and rad/s, in an analysis with forces, an initial motion, or direct; absolute
    accelerations, m/s² and rad/s². parts is only given to ground motions from rest by modes with
    one damping ratio, without rayleigh or mode_damping."""
    velocities: list[ResultVector6]
    parts: ResultHistory_parts

class ResultHistory_parts(TypedDict):
    """What the displacement of a node, global X, Y, Z, is made of. It is constant, that of
    static_loads, m, plus the sum over the motions of modes times D(t), minus rest times the
    acceleration of the ground. modes has a row per motion with a value per mode of periods: the
    participation factor times the shape. D is the relative displacement of an oscillator with the
    period of the mode and the damping of the analysis under that motion, from rest. rest, s², is
    the static displacement of the mass outside the modes under a unit acceleration."""
    modes: list[list[ResultVector3]]
    rest: list[ResultVector3]
    constant: ResultVector3

class ResultMember_history(TypedDict):
    """One row per step, as end_forces_local of a case. The values of a row act together."""
    id: ResultId
    end_forces_local: list[list[float]]

class ResultHistory_peakRequired(TypedDict):
    case: str
    time: float

class ResultHistory_peak(ResultHistory_peakRequired, total=False):
    """Instant of the greatest force on the ground along direction, that of a motion or a global
    axis, without static_loads, s. The case has every response at that instant."""
    direction: list[float]

class ResultStrainRangeRequired(TypedDict):
    law: str
    min: float
    max: float

class ResultStrainRange(ResultStrainRangeRequired, total=False):
    law_min: float
    law_max: float

class ResultSection_stateRequired(TypedDict):
    position: float
    axial_strain: float
    curvature: float
    axial_force: float
    moment: float
    strains: list[ResultStrainRange]

class ResultSection_state(ResultSection_stateRequired, total=False):
    """Integrated section of a fiber member at x/L: strain at the member axis, curvature about local
    z in 1/m, the axial force and the moment about local z its fibers resist in N and N·m, in
    space curvature_y and moment_y about local y, and the least and greatest fiber strain of each
    law. law_min and law_max, only with law_strains, are those strains on the law as it is
    written: the part past the peak of the concrete, divided by what its falling branch was
    stretched."""
    curvature_y: float
    moment_y: float

class ResultIsolator_state(TypedDict):
    """Isolator: horizontal displacement of its upper end from its axis and horizontal force, along X
    and Y, m and N, axial force, N, positive in tension, and vertical elongation, m, positive
    where a pendulum has lifted."""
    displacement: list[float]
    force: list[float]
    axial_force: float
    elongation: float

class ResultHinge_state(TypedDict):
    """Plastic hinge of a member at x/L 0 or 1: plastic rotation and moment about local [y, z], rad
    and N·m, rotation consumed from its curves, axial force, N, and usage, the moments over what
    it resists now with that axial force: 1 while it turns. With elastic_part in part_damping the
    moments and the axial force include those of the damping."""
    position: float
    plastic_rotation: list[float]
    traveled: float
    axial_force: float
    moment: list[float]
    usage: float

class ResultPushover_step(TypedDict):
    displacement: float
    load_factor: float
    lateral_force: float
    iterations: int

class ResultPushover_resultRequired(TypedDict):
    control: InputPushoverControl
    steps: list[ResultPushover_step]
    stopped: str | None

class ResultPushover_result(ResultPushover_resultRequired, total=False):
    """Curve from the end of gravity: displacement of the control, along its dof or its angle, factor
    of the lateral case, and the sum of that case along the control, which is the base shear it
    causes. unit_force is the resultant of the lateral pattern for a factor of 1, N, along the
    global axes; it is missing with only a case in lateral. mode is that of a modal pattern.
    modes, only with the combination of a modal pattern, has the curve of each one, and the others
    are those of the mode with the most mass; the cases are then gravity and the performance point
    of each mode, mode1, mode2, and so on, and envelopes has their combination, without gravity or
    sign. Combined forces can pass the resistance of a member that has yielded; displacements and
    drifts are what this method estimates. stopped has the cause when the curve ends before the
    last target. The cases gravity, peak, and final have the results at the start, at the greatest
    absolute factor, and at the end."""
    unit_force: list[float]
    mode: int
    performance: ResultPushover_performance_result
    modes: list[ResultPushover_result]

class ResultPushover_performance_result(TypedDict):
    """Performance point. Of the equivalent oscillator: mass, kg, participation factor, yield
    displacement and force of its bilinear curve, m and N, slope after yielding over the one
    before, period, s, elastic spectral acceleration, m/s2, elastic force over the yield one,
    displacement, and ductility. Of the structure: control_displacement, from the end of gravity
    and positive as it is pushed, and the resultant of the pattern there, N. Without within_curve
    the curve ends before the point, and force is that of its end; otherwise the case performance
    has the results."""
    mass: float
    participation: float
    yield_displacement: float
    yield_force: float
    hardening: float
    period: float
    acceleration: float
    strength_ratio: float
    displacement: float
    ductility: float
    control_displacement: float
    force: float
    within_curve: bool

class ResultTime_history_resultRequired(TypedDict):
    time_step: float
    periods: list[float]
    mass_fractions: list[float | None]
    base_shear: list[list[float]]
    peaks: list[ResultHistory_peak]
    nodes: list[ResultNode_history]
    members: list[ResultMember_history]

class ResultTime_history_result(ResultTime_history_resultRequired, total=False):
    """The first row is t = 0. periods in s, of the modes that respond dynamically, with their
    damping_ratios; mass_fractions has the share of the free mass that they represent in each
    motion, and initial_energy those of the initial strain and kinetic energy, null for one that
    is zero. The direct integration has no modes, but for those of damping_state in nonlinear;
    energy has its kinetic, strain, damped, and input energy in each step, J, and the first three
    add up to the initial one plus the last. base_shear is the elastic force on the ground, global
    X, Y, Z, N; dampers that reach it add theirs. cases has maximum and minimum, the extremes in
    time of each value, which are not simultaneous, and those of peaks, with the values that act
    together: one per motion and, with forces or an initial motion, one per global axis.
    Everything includes static_loads. iterations and stopped are only of a nonlinear analysis: the
    iterations of all the steps, and why the response ends before the last one, null if it does
    not. There strain is the work of the elements, recoverable or not, from the equilibrium with
    static_loads, and input includes the work of those loads. ritz_vectors, ritz_error, and
    ritz_residual are only of the fast nonlinear analysis: the number of vectors, their error, and
    the motion that they leave out over that of the structure, as square roots of strain energy,
    which is not the error and can be much less. histories, energy_groups, and hinge_energy are
    those that nonlinear asks for. hinge_energy is the plastic work of every hinge in each step,
    J: it is part of strain, and of the work of the group of its member."""
    damping_ratios: list[float]
    initial_energy: list[float | None]
    energy: list[list[float]]
    dampers: list[ResultDamper_history]
    iterations: int
    stopped: str | None
    ritz_residual: float
    ritz_vectors: int
    ritz_error: ResultRitz_error
    histories: ResultState_histories
    energy_groups: list[ResultGroup_energy]
    hinge_energy: list[float]

class ResultStrength_pointRequired(TypedDict):
    force: list[float]
    factor: float
    angle: float
    face_strain: float
    bar_strain: float
    capped: bool

class ResultStrength_point(ResultStrength_pointRequired, total=False):
    """Point of the strength surface; force has the factor. wall is that of the profiles that loses
    most by local buckling."""
    wall: ResultBuckled_wall

class ResultBuckled_wall(TypedDict):
    """Wall of local_buckling: position of its profile, largest compression and its critical value,
    Pa, buckling coefficient, root of the first over the second, and what works from its curve. In
    service the wall counts whole: a share under 1 says that it buckles before."""
    profile: int
    id: str
    stress: float
    critical: float
    coefficient: float
    slenderness: float
    share: float

class ResultStrength_demandRequired(TypedDict):
    id: str
    utilization: float

class ResultStrength_demand(ResultStrength_demandRequired, total=False):
    """utilization is demand over strength with the three forces growing together: up to 1 it
    resists. A demand of zero has no resisted."""
    resisted: ResultStrength_point
    constant_axial: ResultConstant_axial

class ResultConstant_axialRequired(TypedDict):
    utilization: float | None

class ResultConstant_axial(ResultConstant_axialRequired, total=False):
    """The same demand when its axial force stays and only the moment grows: moment over the one that
    the section resists in that direction, resisted. utilization is null when the section does not
    resist the axial force; without moment there is no resisted."""
    resisted: ResultStrength_point

class ResultStrength_diagram(TypedDict):
    angle: float
    points: list[ResultStrength_point]

class ResultBalanced_steel(TypedDict):
    """Bars with bond that are in tension in a balanced state, SI. area is what they have, depth goes
    from the most compressed concrete to their centroid, and effective_area is that of the
    concrete down to it: b d in a rectangle. balanced_area is what they need, in the same places,
    to balance the concrete, the other bars, and the axial force: with more, the concrete crushes
    before the farthest one yields. It is null if the compression is so large that no steel
    balances it. concrete_area balances the concrete alone, as in a section with bars only in
    tension. ratio, balanced_ratio, and concrete_ratio are each area over effective_area."""
    area: float
    depth: float
    effective_area: float
    ratio: float
    balanced_area: float | None
    balanced_ratio: float | None
    concrete_area: float
    concrete_ratio: float

class ResultBalanced_stateRequired(TypedDict):
    axial: float
    neutral_axis: float
    point: ResultStrength_point

class ResultBalanced_state(ResultBalanced_stateRequired, total=False):
    """The concrete reaches crushing and the farthest steel yields at once. neutral_axis is its depth
    from the most compressed concrete, m, and point the forces with the bars that the section has.
    With profiles there is no steel."""
    steel: ResultBalanced_steel

class ResultSection_strengthRequired(TypedDict):
    pure_compression: float
    pure_tension: float
    demands: list[ResultStrength_demand]
    diagrams: list[ResultStrength_diagram]

class ResultSection_strength(ResultSection_strengthRequired, total=False):
    balanced: list[ResultBalanced_state]

class ResultBar_state(TypedDict):
    strain: float
    stress: float

class ResultCrack_width(TypedDict):
    """At the most tensioned bar and at the face beyond it, m."""
    bar: float
    face: float

class ResultService_demandRequired(TypedDict):
    id: str
    strains: list[float]
    angle: float
    face_strain: float
    far_strain: float
    concrete_stress: list[float]
    bars: list[ResultBar_state]

class ResultService_demand(ResultService_demandRequired, total=False):
    """strains are those of the plane: at the origin, and curvatures about y and z, 1/m.
    concrete_stress has one value for the outline, one per region, and one per addition; profiles,
    the least and greatest of each one, Pa. stiffness is moment over curvature, N·m²."""
    profiles: list[list[float]]
    stiffness: float
    crack_width: ResultCrack_width
    cracks: ResultCrack_spacing
    mean: ResultMean_strains
    wall: ResultBuckled_wall

class ResultSection_service(TypedDict):
    demands: list[ResultService_demand]

class ResultWeb_shear(TypedDict):
    """N."""
    concrete: float
    steel: float
    crushing: float
    total: float

class ResultWeb_torsion(TypedDict):
    """N·m."""
    stirrups: float
    longitudinal: float
    crushing: float
    total: float

class ResultWeb_usageRequired(TypedDict):
    id: str
    stirrups: float
    struts: float
    longitudinal: float

class ResultWeb_usage(ResultWeb_usageRequired, total=False):
    """Shares of the stirrups and of the struts, up to 1, and tension that shear and torsion add to
    the longitudinal bars, N."""
    plain: float

class ResultSection_webRequired(TypedDict):
    id: str
    shear: ResultWeb_shear
    demands: list[ResultWeb_usage]
    strut_cot: float

class ResultSection_web(ResultSection_webRequired, total=False):
    torsion: ResultWeb_torsion

class ResultConcrete_sectionRequired(TypedDict):
    id: str

class ResultConcrete_section(ResultConcrete_sectionRequired, total=False):
    strength: ResultSection_strength
    service: ResultSection_service
    webs: list[ResultSection_web]
    shear: ResultSection_shear
    chosen: ResultChosen_options
    construction: list[ResultSection_stage]

class ResultCrack_spacing(TypedDict):
    """From bond: spacing, m, mean strain taken away, steel ratio, clear cover, m, and equal
    diameter, m."""
    spacing: float
    stiffening: float
    ratio: float
    cover: float
    diameter: float

class ResultSection_shear(TypedDict):
    demands: list[ResultWeb_usage]

class ResultInfill_part(TypedDict):
    """Part of the forces of a place that an entry of infill_pushes adds, already in them: shear,
    [Vy, Vz], N, and moment, [My, Mz], N·m."""
    id: str
    shear: list[float]
    moment: list[float]

class ResultStrut_force(TypedDict):
    """Strut of model.struts: the diagonal that works and its compression, N. The other one has no
    force."""
    id: str
    member: int
    force: float

ResultMember_strengthRequired = TypedDict("ResultMember_strengthRequired", {
    "from": "str",
    "position": "float",
    "utilization": "float",
    "force": "list[float]",
})

class ResultMember_strength(ResultMember_strengthRequired, total=False):
    """Station with the largest utilization, up to 1 it resists. force is [N, My, Mz] compared, N and
    N·m."""
    side: Literal['maximum', 'minimum']
    tendons: list[ResultMember_tendon]
    resisted: ResultStrength_point
    infills: list[ResultInfill_part]

ResultMember_shearRequired = TypedDict("ResultMember_shearRequired", {
    "from": "str",
    "position": "float",
    "utilization": "float",
    "shear": "list[float]",
    "torsion": "float",
    "longitudinal": "float",
})

class ResultMember_shear(ResultMember_shearRequired, total=False):
    """Station with the largest share of the stirrups or of the struts, up to 1; longitudinal is the
    tension that shear and torsion add to the bars, N. resisted, with shear_resisted, is the shear
    along y and z that the section resists, each one alone, N; null where nothing does."""
    side: Literal['maximum', 'minimum']
    resisted: list[float | None]
    infills: list[ResultInfill_part]

ResultMember_wallRequired = TypedDict("ResultMember_wallRequired", {
    "from": "str",
    "position": "float",
    "force": "list[float]",
    "wall": "ResultBuckled_wall",
})

class ResultMember_wall(ResultMember_wallRequired, total=False):
    """Service force that takes a wall of a profile nearest to its local buckling."""
    side: Literal['maximum', 'minimum']
    tendons: list[ResultMember_tendon]
    infills: list[ResultInfill_part]

ResultMember_stressRequired = TypedDict("ResultMember_stressRequired", {
    "from": "str",
    "position": "float",
    "force": "list[float]",
    "stress": "float",
})

class ResultMember_stress(ResultMember_stressRequired, total=False):
    """Largest service stress, Pa."""
    side: Literal['maximum', 'minimum']
    tendons: list[ResultMember_tendon]
    infills: list[ResultInfill_part]

ResultMember_crackRequired = TypedDict("ResultMember_crackRequired", {
    "from": "str",
    "position": "float",
    "force": "list[float]",
    "width": "float",
})

class ResultMember_crack(ResultMember_crackRequired, total=False):
    """Widest crack, m."""
    side: Literal['maximum', 'minimum']
    tendons: list[ResultMember_tendon]
    infills: list[ResultInfill_part]

class ResultMember_unresisted(TypedDict):
    """Largest [Vy, Vz], N, and torsion, N·m, that nothing in the section resists. They are not
    checked."""
    shear: list[float]
    torsion: float

class ResultConcrete_memberRequired(TypedDict):
    member: int
    section: str

class ResultConcrete_member(ResultConcrete_memberRequired, total=False):
    """A section of concrete_design compared with every station of a member, and where each value is
    largest. tendon_stress is that of its tendons in service. stations, if asked for, has every
    place compared with strength."""
    range: list[float]
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    tendon_stress: ResultMember_stress
    wall_stress: ResultMember_wall
    crack_width: ResultMember_crack
    plain: ResultMember_shear
    chosen: ResultChosen_options
    stations: list[ResultConcrete_station]

ResultConcrete_stationRequired = TypedDict("ResultConcrete_stationRequired", {
    "from": "str",
    "position": "float",
})

class ResultConcrete_station(ResultConcrete_stationRequired, total=False):
    """Place of a member in a case or combination: force, N, My, and Mz, SI, with its utilization,
    and the same with a constant axial force. moments are those that the section resists there
    about y and about z, each one negative and positive, with the axial force of the place; null
    when it does not resist one. beside is the side of a place where some bars start or end.
    bar_stress is null when the section does not resist the forces."""
    side: Literal['maximum', 'minimum']
    beside: Literal['before', 'after']
    utilization: float
    force: list[float]
    constant_axial: ResultConstant_axial
    moments: list[list[float | None]]
    shear: ResultStation_shear
    bar_stress: ResultStation_bars | None
    required_steel: list[ResultRequired_steel]
    infills: list[ResultInfill_part]

class ResultStation_shearRequired(TypedDict):
    shear: list[float]
    torsion: float
    longitudinal: float
    resisted: list[float | None]

class ResultStation_shear(ResultStation_shearRequired, total=False):
    """Shear of a place, with the fields of member_shear and all its shares at once."""
    stirrups: float
    struts: float
    plain: float

class ResultStation_bars(TypedDict):
    """Least and largest strain and stress, Pa, of the bars of a place under the forces of strength,
    with 0 when none is on that side; tension is positive. A bar near its cut end has the stress
    that it would have if it worked whole: its force is that of the area that works."""
    strain: list[float]
    stress: list[float]

class ResultRequired_steel(TypedDict):
    """Least area of a group of bars, m², with which the section resists the forces of the place, the
    other groups as they are there; 0 when it is not needed and null when no area up to that of
    the section is enough. provided is the area that works there."""
    group: int
    area: float | None
    provided: float

class ResultMean_strains(TypedDict):
    """Mean strains between cracks, on the axes of strains, and share of the cracked state."""
    strains: list[float]
    cracked: float

class ResultChosen_bars(TypedDict):
    """Option of a group of bars, both counted from 0, with the area of each bar, m², and how many
    there are."""
    group: int
    option: int
    area: float
    count: int

class ResultChosen_stirrups(TypedDict):
    web: str
    option: int
    area: float
    legs: int
    spacing: float

class ResultChosen_options(TypedDict):
    """Options with least steel that resist every demand. enough is false when none does; then they
    are those with most steel. bar_area adds all the bars, m²."""
    bars: list[ResultChosen_bars]
    stirrups: list[ResultChosen_stirrups]
    bar_area: float
    enough: bool

ResultConcrete_deflection = TypedDict("ResultConcrete_deflection", {
    "id": "str",
    "from": "str",
    "length": "float",
    "position": "float",
    "deflection": "list[float]",
    "cracked": "float",
})

ResultConcrete_capacity_shearRequired = TypedDict("ResultConcrete_capacity_shearRequired", {
    "id": "str",
    "from": "str",
    "member": "int",
    "section": "str",
    "position": "float",
    "length": "float",
    "hinges": "list[float]",
    "loads": "float",
    "shear": "float",
    "stirrups": "float",
    "struts": "float",
    "plain": "float",
    "utilization": "float",
})

class ResultConcrete_capacity_shear(ResultConcrete_capacity_shearRequired, total=False):
    """Place of a row of members that uses most of its shear strength with hinges at its ends:
    distance between them, m, their moments, N·m, shear of the loads along it alone and total, N,
    and shares of the stirrups, struts, and strength without stirrups. torsion, N·m, is that of
    the analysis, if the row counts it. utilization is the largest."""
    torsion: float
    hinge_moments: list[ResultHinge_moment]
    infills: list[ResultInfill_part]

ResultHinge_moment = TypedDict("ResultHinge_moment", {
    "from": "str",
    "member": "int",
    "end": "int",
    "axial": "float",
    "moments": "list[float]",
})

ResultJoint_strength = TypedDict("ResultJoint_strength", {
    "from": "str",
    "columns": "float",
    "beams": "float",
    "ratio": "float",
})

ResultJoint_shear = TypedDict("ResultJoint_shear", {
    "from": "str",
    "chords": "float",
    "columns": "float",
    "shear": "float",
    "utilization": "float",
})

class ResultConcrete_jointRequired(TypedDict):
    node: int
    toward: list[float]

class ResultConcrete_joint(ResultConcrete_jointRequired, total=False):
    """Joint in one direction and back. strength is missing if no beam bends that way."""
    strength: ResultJoint_strength
    shear: ResultJoint_shear

ResultWall_swayRequired = TypedDict("ResultWall_swayRequired", {
    "toward": "list[float]",
    "from": "str",
    "position": "float",
    "axial": "float",
    "depth": "float",
    "length": "float",
    "moment": "float",
})

class ResultWall_sway(ResultWall_swayRequired, total=False):
    """Deepest compressed zone of a wall that bends toward a direction, with the axial force of a
    case, N, and strength without reduction factors: depth from the compressed face to the neutral
    axis and length of the section, both along that direction, m, and moment, N·m. Beyond the
    axial strength, the depth is the whole length, or zero in tension."""
    side: Literal['maximum', 'minimum']

class ResultConcrete_wallRequired(TypedDict):
    group: str
    story: str
    section: str

class ResultConcrete_wall(ResultConcrete_wallRequired, total=False):
    """A section of concrete_design compared with the forces of a wall in one story. position is 0 at
    the lower level and 1 at the upper one. gross_compression is the largest compression of the
    gross section if it stayed elastic, Pa. The rest is as in concrete_member."""
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    plain: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    wall_stress: ResultMember_wall
    crack_width: ResultMember_crack
    chosen: ResultChosen_options
    gross_compression: ResultMember_stress
    sway: list[ResultWall_sway]

class ResultStrip(TypedDict):
    """Forces of a strip of the model, on the positive face in its local axes. A cut inside the strip
    has two stations: before and after the loads and supports at its nodes."""
    id: str
    stations: list[ResultStation]

class ResultConcrete_strapRequired(TypedDict):
    strap: str

class ResultConcrete_strap(ResultConcrete_strapRequired, total=False):
    """A section of concrete_design compared along a strap, as in concrete_member. position goes from
    0, at the outer end of the first footing, to 1, at that of the second. unstable names the
    cases where a footing lifts or tips, which are not compared. cases has each case apart, and
    force_diagrams, the moment and the shear, when they are asked for. Without section there are
    only diagrams."""
    section: str
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    wall_stress: ResultMember_wall
    crack_width: ResultMember_crack
    plain: ResultMember_shear
    chosen: ResultChosen_options
    cases: list[ResultConcrete_strap_case]
    force_diagrams: list[ResultStrap_diagram]
    unstable: list[str]

ResultConcrete_strap_caseRequired = TypedDict("ResultConcrete_strap_caseRequired", {
    "from": "str",
    "stable": "bool",
})

class ResultConcrete_strap_case(ResultConcrete_strap_caseRequired, total=False):
    """Strap of concrete_straps in one case, only with results_by_case, with the options that the
    strap took for all its cases. stable is false when a footing joined to it lifts or tips, and
    then the rest is not complete."""
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    wall_stress: ResultMember_wall
    crack_width: ResultMember_crack
    plain: ResultMember_shear

class ResultStrap_stationRequired(TypedDict):
    position: float
    at: float
    moment: list[float]
    shear: list[float]

class ResultStrap_station(ResultStrap_stationRequired, total=False):
    """Forces on the whole section of a strap and the footing under it, if there is one. position is
    that of concrete_strap, and at is from the center of the first footing toward the second, m.
    moment, N·m, is positive when it stretches the bottom, and shear, N, when what is before the
    section is pushed up. Each has its least and its largest value, equal unless the forces of the
    case do not act together. beside is the side of a place where the forces jump: the center of a
    column, or that of a footing with another strap."""
    beside: Literal['before', 'after']

ResultStrap_diagram = TypedDict("ResultStrap_diagram", {
    "from": "str",
    "stations": "list[ResultStrap_station]",
})

class ResultConcrete_stripRequired(TypedDict):
    strip: str
    section: str

class ResultConcrete_strip(ResultConcrete_stripRequired, total=False):
    """A section of concrete_design compared with every station of a strip, as in concrete_member.
    With truss, it is the section of that truss, and the forces leave out the shear and moment
    that the truss takes."""
    truss: str
    range: list[float]
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    tendon_stress: ResultMember_stress
    wall_stress: ResultMember_wall
    crack_width: ResultMember_crack
    plain: ResultMember_shear
    chosen: ResultChosen_options
    stations: list[ResultConcrete_station]

class ResultTruss_bar_forceRequired(TypedDict):
    id: str
    force: float
    utilization: float

class ResultTruss_bar_force(ResultTruss_bar_forceRequired, total=False):
    """Force of a bar, N, tension positive, and its part of the strength in that sense. nodes only
    with grid."""
    nodes: list[str]

ResultSlab_momentRequired = TypedDict("ResultSlab_momentRequired", {
    "face": "Literal['bottom', 'top']",
    "direction": "Literal['along', 'across']",
    "moment": "float",
    "from": "str",
    "shell": "ResultId",
    "position": "list[float]",
})

class ResultSlab_moment(ResultSlab_momentRequired, total=False):
    """Largest moment that the bars of a face in a direction need, N·m per meter across them, with
    their tension in N/m, and what their section resists with it. column is that whose band shares
    the forces. position has the natural coordinates in the shell."""
    column: str
    tension: float
    resisted: float

ResultSlab_useRequired = TypedDict("ResultSlab_useRequired", {
    "utilization": "float",
    "moments": "list[float]",
    "from": "str",
    "shell": "ResultId",
    "position": "list[float]",
})

class ResultSlab_use(ResultSlab_useRequired, total=False):
    """Point where the bars are closest to their strength in any direction, or in the one of
    direction over a column. tension is that of the bars along and across, N/m. moments are
    [along, across, torsion], N·m/m, in the axes of the bars along; positive ones stretch the
    bottom face."""
    column: str
    direction: Literal['along', 'across']
    tension: list[float]

ResultSlab_tensionRequired = TypedDict("ResultSlab_tensionRequired", {
    "force": "float",
    "from": "str",
    "shell": "ResultId",
    "position": "list[float]",
})

class ResultSlab_tension(ResultSlab_tensionRequired, total=False):
    """Largest tension that the forces in the plane give to the bars of a direction, N/m, with the
    shear in the plane."""
    column: str

ResultSlab_shearRequired = TypedDict("ResultSlab_shearRequired", {
    "force": "float",
    "from": "str",
    "shell": "ResultId",
    "position": "list[float]",
})

class ResultSlab_shear(ResultSlab_shearRequired, total=False):
    """Shear in the direction with most, N/m, where it is closest to the strength of the sections, or
    where it is largest if they give none. The bands of the columns are left out. With ribs,
    direction has the bars whose ribs take it."""
    utilization: float
    direction: Literal['along', 'across']

class ResultPunching_pointRequired(TypedDict):
    shear: float
    moments: list[float]
    stress: float
    point: list[float]
    utilization: float

class ResultPunching_point(ResultPunching_pointRequired, total=False):
    """Punching at one point of a nonlinear analysis, with the forces that act together there, as in
    slab_punching. displacement is that of the control of pushover, m or rad, with its
    load_factor; time, s, that of timeHistory; and load_factor alone, that of nonlinearStatic.
    mode is that of a modal combination. previous has the displacement, time, or load factor of
    the point before, where the perimeter still resisted: the first excess is between both."""
    displacement: float
    load_factor: float
    time: float
    mode: int
    previous: float

class ResultPunching_pathRequired(TypedDict):
    worst: ResultPunching_point

class ResultPunching_path(ResultPunching_pathRequired, total=False):
    """Every point of the curve of pushover, every instant of timeHistory with nonlinear, or every
    step of nonlinearStatic, also those that strength does not name. first_exceeded is the first
    one with a utilization above 1, if there is any: the results from there on are not valid,
    because the analysis keeps the connection."""
    first_exceeded: ResultPunching_point

ResultSlab_punchingRequired = TypedDict("ResultSlab_punchingRequired", {
    "column": "str",
    "distance": "float",
    "length": "float",
    "from": "str",
    "shear": "float",
    "moments": "list[float]",
    "stress": "float",
    "point": "list[float]",
    "resisted": "float",
    "utilization": "float",
})

class ResultSlab_punching(ResultSlab_punchingRequired, total=False):
    """Shear stress, Pa, on a perimeter around a column, in the case that loads it most. path, only
    in nonlinear analyses, looks at all their points. shear, N, is positive when the column pushes
    the slab toward its top face, and moments, N·m, act about along and its normal at the node, by
    the right-hand rule. point has the place of the largest stress from the node, m, along those
    directions. Up to 1 in utilization it resists."""
    path: ResultPunching_path

ResultSlab_stressRequired = TypedDict("ResultSlab_stressRequired", {
    "stress": "float",
    "face": "Literal['bottom', 'top']",
    "direction": "Literal['along', 'across']",
    "moment": "float",
    "from": "str",
    "shell": "ResultId",
    "position": "list[float]",
})

class ResultSlab_stress(ResultSlab_stressRequired, total=False):
    """Largest stress in service, Pa, with the moment, N·m/m, and the tension, N/m, of the bars of a
    face and direction."""
    tension: float
    column: str

ResultSlab_crackRequired = TypedDict("ResultSlab_crackRequired", {
    "width": "float",
    "face": "Literal['bottom', 'top']",
    "direction": "Literal['along', 'across']",
    "moment": "float",
    "from": "str",
    "shell": "ResultId",
    "position": "list[float]",
})

class ResultSlab_crack(ResultSlab_crackRequired, total=False):
    """Widest crack in service, m, at the bars or at the face, with the moment, N·m/m, and the
    tension, N/m, of the bars of a face and direction."""
    tension: float
    column: str

ResultFooting_pressureRequired = TypedDict("ResultFooting_pressureRequired", {
    "from": "str",
    "pressure": "float",
    "point": "list[float]",
})

class ResultFooting_pressure(ResultFooting_pressureRequired, total=False):
    """Largest contact pressure, Pa, and its place from the node along the sides of the footing, m.
    utilization compares it with the pressure of its soil."""
    utilization: float

ResultFooting_contact = TypedDict("ResultFooting_contact", {
    "from": "str",
    "fraction": "float",
})

ResultFooting_check = TypedDict("ResultFooting_check", {
    "from": "str",
    "demand": "float",
    "resisted": "float",
    "utilization": "float",
})

class ResultFooting_edgeRequired(TypedDict):
    axis: Literal['along', 'across']
    edge: list[list[float]]
    demand: float
    resisted: float

class ResultFooting_edge(ResultFooting_edgeRequired, total=False):
    """What tips a footing about an edge of its base in one case, against what holds it, with its
    resistance factor, N·m. edge has its ends from the node, along the sides of the footing, m,
    and axis says which side it follows, so along and across are the two axes about which it can
    tip. Without utilization nothing holds it."""
    utilization: float

class ResultFooting_corner(TypedDict):
    """Contact pressure at a corner of the base, Pa, zero where the ground does not touch it. point
    is from the node, along the sides of the footing, m."""
    point: list[float]
    pressure: float

ResultFooting_caseRequired = TypedDict("ResultFooting_caseRequired", {
    "from": "str",
})

class ResultFooting_case(ResultFooting_caseRequired, total=False):
    """A footing in one case, with results_by_case. stable says that the ground balances it in every
    check. vertical, N, positive downward, and horizontal, N along the sides of the footing, are
    the whole load on the ground, weight and water included, and resultant, where it crosses the
    base. The contact pressure at x and y is max(0, plane · [1, x, y]), Pa and Pa/m: corners has
    it at those of the base, and contact_polygon, the corners of the part that touches the ground.
    Places are from the node, along the sides of the footing, m. When the forces of a case do not
    act together, each check has the worst combination of their extremes, and the load and the
    contact are those with the largest pressure. A case of settlement.service has settlement and
    the steepest distortion."""
    stable: bool
    vertical: float
    horizontal: list[float]
    resultant: list[float]
    plane: list[float]
    corners: list[ResultFooting_corner]
    contact_polygon: list[list[float]]
    edges: list[ResultFooting_edge]
    pressure: ResultFooting_pressure
    contact: ResultFooting_contact
    overturning: ResultFooting_check
    sliding: ResultFooting_check
    uplift: ResultFooting_check
    bearing: list[ResultFooting_bearing]
    settlement: ResultFooting_settlement
    distortion: ResultFooting_distortion

ResultFooting_bearing = TypedDict("ResultFooting_bearing", {
    "method": "Literal['terzaghi', 'meyerhof', 'hansen', 'vesic']",
    "from": "str",
    "pressure": "float",
    "area": "float",
    "demand": "float",
    "resisted": "float",
    "utilization": "float",
})

ResultFooting_settlement = TypedDict("ResultFooting_settlement", {
    "from": "str",
    "pressure": "float",
    "immediate": "float",
    "consolidation": "float",
    "total": "float",
})

ResultFooting_distortion = TypedDict("ResultFooting_distortion", {
    "from": "str",
    "other": "str",
    "settlement": "float",
    "distance": "float",
    "slope": "float",
})

ResultFooting_pullout = TypedDict("ResultFooting_pullout", {
    "method": "Literal['cone', 'vertical_shear', 'bearing_above']",
    "from": "str",
    "demand": "float",
    "resisted": "float",
    "utilization": "float",
})

class ResultFooting_springs_springsRequired(TypedDict):
    dof: ResultDof
    k: float

class ResultFooting_springs_springs(ResultFooting_springs_springsRequired, total=False):
    rotation: list[list[float]]

class ResultFooting_springs(TypedDict):
    """Springs of the ground at the center of the base, at, m. Each one has the dof, the k, N/m or
    N·m/rad, and, if the footing is turned, the rotation of a spring of the model."""
    at: list[float]
    springs: list[ResultFooting_springs_springs]

ResultFooting_flexibility = TypedDict("ResultFooting_flexibility", {
    "from": "str",
    "settlements": "list[float]",
})

class ResultFootingRequired(TypedDict):
    footing: str

class ResultFooting(ResultFootingRequired, total=False):
    """Footing of foundations compared with its ground, each value in the case where it is worst.
    unstable names the cases that something in the ground cannot balance, which have no
    utilization there."""
    pressure: ResultFooting_pressure
    contact: ResultFooting_contact
    overturning: ResultFooting_check
    sliding: ResultFooting_check
    uplift: ResultFooting_check
    bearing: list[ResultFooting_bearing]
    settlement: ResultFooting_settlement
    distortion: ResultFooting_distortion
    pullout: list[ResultFooting_pullout]
    springs: ResultFooting_springs
    flexibility: list[ResultFooting_flexibility]
    cases: list[ResultFooting_case]
    unstable: list[str]

ResultFooting_bendingRequired = TypedDict("ResultFooting_bendingRequired", {
    "direction": "Literal['along', 'across']",
    "face": "Literal['bottom', 'top']",
    "from": "str",
    "moment": "float",
})

class ResultFooting_bending(ResultFooting_bendingRequired, total=False):
    """Moment, N·m/m, that asks most of the bars of a direction and face: the largest one at the
    faces of the column, or the one where the shear is compared, with the tension, N/m, of its
    struts. In a combined footing, node is the column whose band takes it, across the row, and at
    the place from the first node, m, along it."""
    node: ResultId
    at: float
    tension: float
    resisted: float
    utilization: float

ResultFooting_shearRequired = TypedDict("ResultFooting_shearRequired", {
    "direction": "Literal['along', 'across']",
    "from": "str",
    "force": "float",
})

class ResultFooting_shear(ResultFooting_shearRequired, total=False):
    """Largest shear, N/m. In a combined footing, node is the column whose band takes it, across the
    row, and at the place from the first node, m, along it."""
    node: ResultId
    at: float
    resisted: float
    utilization: float

class ResultFooting_station(TypedDict):
    """Forces of a footing in one section, per unit width of the whole footing. moment, N·m/m, is
    positive when it stretches the bottom, and shear, N/m, when what is before the section is
    pushed up. Each has its least and its largest value: they are equal except under a load with a
    jump, or when the forces of the case do not act together."""
    at: float
    moment: list[float]
    shear: list[float]

ResultFooting_cut_cases = TypedDict("ResultFooting_cut_cases", {
    "from": "str",
    "moment": "list[float]",
    "shear": "list[float]",
})

class ResultFooting_cutRequired(TypedDict):
    direction: Literal['along', 'across']
    at: float
    cases: list[ResultFooting_cut_cases]

class ResultFooting_cut(ResultFooting_cutRequired, total=False):
    """Section of cuts, at m from the first node along direction, in each case that the ground
    balances. Across a row of columns there is one for each node, with its part of the load in the
    width of its bars, and under the column that of its face. moment, N·m/m, is positive when it
    stretches the bottom, and shear, N/m, when what is before the section is pushed up. Each has
    its least and its largest value: they are equal except under a load with a jump, or when the
    forces of the case do not act together."""
    node: ResultId

ResultFooting_diagramRequired = TypedDict("ResultFooting_diagramRequired", {
    "direction": "Literal['along', 'across']",
    "from": "str",
    "stations": "list[ResultFooting_station]",
})

class ResultFooting_diagram(ResultFooting_diagramRequired, total=False):
    """Moment and shear along one side of a footing in one case, at stations from end to end, m from
    the first node. node is as in footing_cut."""
    node: ResultId

ResultConcrete_footing_caseRequired = TypedDict("ResultConcrete_footing_caseRequired", {
    "from": "str",
    "stable": "bool",
    "bending": "list[ResultFooting_bending]",
    "shear": "list[ResultFooting_shear]",
})

class ResultConcrete_footing_case(ResultConcrete_footing_caseRequired, total=False):
    """Footing of concrete_footings in one case, only with results_by_case. What takes the bars has
    the options that the footing took for all its cases. Without equilibrium, stable is false and
    the lists are empty."""
    punching: list[ResultFooting_punching]
    concrete_stress: ResultFooting_stress
    steel_stress: ResultFooting_stress
    crack_width: ResultFooting_crack

ResultFooting_punchingRequired = TypedDict("ResultFooting_punchingRequired", {
    "distance": "float",
    "length": "float",
    "from": "str",
    "shear": "float",
    "moments": "list[float]",
    "stress": "float",
    "point": "list[float]",
    "resisted": "float",
    "utilization": "float",
})

class ResultFooting_punching(ResultFooting_punchingRequired, total=False):
    """Shear stress, Pa, on a perimeter around the column, in the case that loads it most. shear, N,
    is positive upward, and moments, N·m, act about the sides of the footing at the node, by the
    right-hand rule; the pressure inside is already off. node is its column, in a combined
    footing, and point is from it."""
    node: ResultId

ResultFooting_stressRequired = TypedDict("ResultFooting_stressRequired", {
    "stress": "float",
    "direction": "Literal['along', 'across']",
    "face": "Literal['bottom', 'top']",
    "from": "str",
    "moment": "float",
})

class ResultFooting_stress(ResultFooting_stressRequired, total=False):
    """Largest stress in service, Pa, with its moment, N·m/m. In a combined footing, node is the
    column whose band takes it, across the row, and at the place from the first node, m, along it."""
    node: ResultId
    at: float

ResultFooting_crackRequired = TypedDict("ResultFooting_crackRequired", {
    "width": "float",
    "direction": "Literal['along', 'across']",
    "face": "Literal['bottom', 'top']",
    "from": "str",
    "moment": "float",
})

class ResultFooting_crack(ResultFooting_crackRequired, total=False):
    """Widest crack in service, m, with its moment, N·m/m. In a combined footing, node is the column
    whose band takes it, across the row, and at the place from the first node, m, along it."""
    node: ResultId
    at: float

class ResultSlab_options(TypedDict, total=False):
    along: ResultChosen_options
    across: ResultChosen_options

class ResultConcrete_footingRequired(TypedDict):
    footing: str
    bending: list[ResultFooting_bending]
    shear: list[ResultFooting_shear]

class ResultConcrete_footing(ResultConcrete_footingRequired, total=False):
    """Concrete of a footing, each value in the case where it is worst. unstable names the cases
    without equilibrium with the ground, which are not compared. Up to 1 in utilization it
    resists."""
    punching: list[ResultFooting_punching]
    concrete_stress: ResultFooting_stress
    steel_stress: ResultFooting_stress
    crack_width: ResultFooting_crack
    chosen: ResultSlab_options
    cases: list[ResultConcrete_footing_case]
    cuts: list[ResultFooting_cut]
    force_diagrams: list[ResultFooting_diagram]
    unstable: list[str]

class ResultSlab_deflection_nodes(TypedDict):
    id: ResultId
    deflection: float

class ResultSlab_deflection_chords(TypedDict):
    id: str
    length: float
    node: ResultId
    position: float
    deflection: float

class ResultSlab_deflection_shells(TypedDict):
    id: ResultId
    cracked: list[float]

class ResultSlab_deflection_members(TypedDict):
    id: ResultId
    cracked: float

class ResultSlab_deflectionRequired(TypedDict):
    id: str
    node: ResultId
    deflection: float
    nodes: list[ResultSlab_deflection_nodes]

class ResultSlab_deflection(ResultSlab_deflectionRequired, total=False):
    """Deflection of a slab in a state, or in a sum of states, m, positive away from its top face:
    the largest one with its node, and that of every node, from where the model has them without
    load. chords has the largest one from the line between two nodes, and its position from the
    first one, m. A state also has its load, how many times it solved the structure, and the
    largest share of the cracked state, with that of each shell for the bars along and across, and
    the largest one along each member that cracks too."""
    chords: list[ResultSlab_deflection_chords]
    load: str
    cracked: float
    iterations: int
    shells: list[ResultSlab_deflection_shells]
    members: list[ResultSlab_deflection_members]

class ResultConcrete_slabRequired(TypedDict):
    slab: str
    required: list[ResultSlab_moment]

class ResultConcrete_slab(ResultConcrete_slabRequired, total=False):
    """Moments that the bars of a slab need in each face and direction. strength compares those of
    its sections: up to 1 they resist."""
    strength: ResultSlab_use
    tension: ResultSlab_tension
    shear: ResultSlab_shear
    punching: list[ResultSlab_punching]
    concrete_stress: ResultSlab_stress
    steel_stress: ResultSlab_stress
    crack_width: ResultSlab_crack
    deflections: list[ResultSlab_deflection]
    chosen: ResultSlab_options

ResultConcrete_trussRequired = TypedDict("ResultConcrete_trussRequired", {
    "truss": "str",
    "from": "str",
    "utilization": "float",
    "bars": "list[ResultTruss_bar_force]",
})

class ResultConcrete_truss(ResultConcrete_trussRequired, total=False):
    """Truss compared with the case that loads it most in a strip, or with each demand in
    concreteSections. utilization is demand over strength: up to 1 it resists. force is the axial
    force, shear, and moment [N, V, M] at the start of the strip, N and N·m, with the signs of the
    strip. bars are one way to balance the demand; there can be others. nodes only with concrete,
    and chosen when a tie has several areas or the engine chooses the nodes. With section,
    utilization is that of the bars and nodes plus that of the section."""
    strip: str
    force: list[float]
    nodes: list[ResultTruss_node_use]
    outside: ResultTruss_outside
    chosen: ResultChosen_ties

class ResultTruss_node_useRequired(TypedDict):
    id: str
    utilization: float

class ResultTruss_node_use(ResultTruss_node_useRequired, total=False):
    """Compression on the busiest face of a node over its strength, in the same way to balance the
    demand. at, its place, and size, its sides, along and across the strip, m, only with grid."""
    at: list[float]
    size: list[float]

class ResultTruss_outsideRequired(TypedDict):
    shear: float
    moment: float
    torsion: float

class ResultTruss_outside(ResultTruss_outsideRequired, total=False):
    """Largest shear, N, and moment, N·m, out of the plane of a truss, and torsion, N·m, in any place
    and case. The truss does not resist them. utilization, only with section, is what they use of
    it in the case of the record; that of the truss includes it. moment has what slenderness adds."""
    utilization: float

class ResultChosen_tie(TypedDict):
    """Area taken for a tie, m², and its place in areas."""
    id: str
    option: int
    area: float

class ResultChosen_ties(TypedDict):
    """Areas with least steel that resist every demand, and the volume of all the ties, m³. enough is
    false when none resists; then they are the largest ones."""
    ties: list[ResultChosen_tie]
    volume: float
    enough: bool

class ResultRetaining_stateRequired(TypedDict):
    case: str
    vertical: float
    horizontal: float
    passive: float

class ResultRetaining_state(ResultRetaining_stateRequired, total=False):
    """Wall in one case, per metre: factored forces on the base, N/m, horizontal positive toward the
    toe, and passive, what the ground in front resists. from_toe is the place of the resultant, m,
    pressures those under the tips of the toe and of the heel, Pa, and fraction the part of the
    base in contact; none of them without equilibrium."""
    from_toe: float
    pressures: list[float]
    fraction: float

class ResultRetaining_base_action(TypedDict):
    """One action on the base, per metre and without its factor: vertical, N/m, positive downward,
    and horizontal, positive toward the toe, with their moments about the tip of the toe at the
    underside of the base, N·m/m. restoring holds the wall down, and overturning tips it over its
    toe. Two actions with the same name add up, as the water of both sides."""
    action: Literal['concrete', 'heel_soil', 'toe_soil', 'surcharge_weight', 'uplift', 'earth', 'surcharge', 'water', 'seismic', 'concrete_inertia', 'soil_inertia', 'top_load', 'tie']
    vertical: float
    restoring: float
    horizontal: float
    overturning: float

class ResultRetaining_stem_action(TypedDict):
    """One action at the foot of the stem, per metre and without its factor: compression, N/m, shear,
    positive toward the toe, and moment about the middle of the thickness, N·m/m, positive when it
    stretches the face on the side of the heel."""
    action: Literal['concrete', 'heel_soil', 'toe_soil', 'surcharge_weight', 'uplift', 'earth', 'surcharge', 'water', 'seismic', 'concrete_inertia', 'soil_inertia', 'top_load', 'tie']
    compression: float
    shear: float
    moment: float

class ResultRetaining_slab_action(TypedDict):
    """One action on the toe or the heel at the face of the stem, per metre and without its factor:
    force on what is beyond, N/m, positive upward, and moment, N·m/m, positive when it stretches
    the bottom."""
    action: Literal['concrete', 'heel_soil', 'toe_soil', 'surcharge_weight', 'uplift', 'earth', 'surcharge', 'water', 'seismic', 'concrete_inertia', 'soil_inertia', 'top_load', 'tie']
    force: float
    moment: float

class ResultRetaining_slab_total_contact(TypedDict):
    force: float
    moment: float

class ResultRetaining_slab_total_total(TypedDict):
    force: float
    moment: float

class ResultRetaining_slab_total(TypedDict):
    """Toe or heel at the face of the stem in one case, with its factors: contact is what the ground
    pushes, key_moment what the key brings, and total everything, with the signs of
    retaining_slab_action."""
    contact: ResultRetaining_slab_total_contact
    key_moment: float
    total: ResultRetaining_slab_total_total

class ResultRetaining_slab_station(TypedDict):
    """Section of the toe or the heel, from_face m from the face of the stem: what is beyond it, N/m
    and N·m/m, with the ground and the key."""
    from_face: float
    force: float
    moment: float

class ResultRetaining_face_pressure_actions_segments(TypedDict):
    top: float
    bottom: float
    at_top: float
    at_bottom: float

class ResultRetaining_face_pressure_actions(TypedDict):
    action: Literal['concrete', 'heel_soil', 'toe_soil', 'surcharge_weight', 'uplift', 'earth', 'surcharge', 'water', 'seismic', 'concrete_inertia', 'soil_inertia', 'top_load', 'tie']
    inclination: float
    segments: list[ResultRetaining_face_pressure_actions_segments]

class ResultRetaining_face_pressure(TypedDict):
    """Pressures on a face, one per action and without its factor. Depths are from the surface of the
    backfill at that face, m. Each segment is linear, Pa, positive toward the toe; that of the
    water in front is negative. inclination is the angle of the force from the horizontal, rad,
    positive downward. crack_depth is that of the crack that cohesion opens, with the surcharge."""
    crack_depth: float
    actions: list[ResultRetaining_face_pressure_actions]

class ResultRetaining_breakdown_case_stem(TypedDict):
    compression: float
    shear: float
    moment: float

class ResultRetaining_breakdown_case_overturning_toe(TypedDict):
    demand: float
    resisting: float

class ResultRetaining_breakdown_case_overturning_heel(TypedDict):
    demand: float
    resisting: float

class ResultRetaining_breakdown_case_overturning(TypedDict):
    toe: ResultRetaining_breakdown_case_overturning_toe
    heel: ResultRetaining_breakdown_case_overturning_heel

class ResultRetaining_breakdown_case_stem_stations(TypedDict):
    height: float
    compression: float
    shear: float
    moment: float

class ResultRetaining_breakdown_caseRequired(TypedDict):
    case: str
    vertical: float
    moment: float
    horizontal: float
    stem: ResultRetaining_breakdown_case_stem
    overturning: ResultRetaining_breakdown_case_overturning

class ResultRetaining_breakdown_case(ResultRetaining_breakdown_caseRequired, total=False):
    """Sums of a case with its factors, per metre: vertical and horizontal force on the base, N/m,
    moment about the tip of the toe, N·m/m, positive when it holds the wall down, and the foot of
    the stem. overturning gives about each tip what tips the wall and what holds it, without
    resistance factors. plane is [a, b] of the contact pressure, max(0, a + b·x) at x from the tip
    of the toe, Pa and Pa/m. Without equilibrium with the ground, plane, toe, and heel are left
    out. With stations, stem_stations go up the stem from its foot, height above the base, and
    toe_stations and heel_stations from the face of the stem to the tip; the forces have the signs
    of stem and of the total of toe and heel."""
    plane: list[float]
    toe: ResultRetaining_slab_total
    heel: ResultRetaining_slab_total
    stem_stations: list[ResultRetaining_breakdown_case_stem_stations]
    toe_stations: list[ResultRetaining_slab_station]
    heel_stations: list[ResultRetaining_slab_station]

class ResultRetaining_breakdown_pressures(TypedDict):
    plane: ResultRetaining_face_pressure
    stem: ResultRetaining_face_pressure

class ResultRetaining_breakdownRequired(TypedDict):
    base: list[ResultRetaining_base_action]
    stem: list[ResultRetaining_stem_action]
    pressures: ResultRetaining_breakdown_pressures
    cases: list[ResultRetaining_breakdown_case]

class ResultRetaining_breakdown(ResultRetaining_breakdownRequired, total=False):
    """What breakdown asks for. pressures are on the vertical plane through the tip of the heel, down
    to the underside of the base, and on the back of the stem, down to its foot. toe and heel are
    left out if the wall has none."""
    toe: list[ResultRetaining_slab_action]
    heel: list[ResultRetaining_slab_action]

ResultRetaining_pressureRequired = TypedDict("ResultRetaining_pressureRequired", {
    "from": "str",
    "pressure": "float",
    "from_toe": "float",
})

class ResultRetaining_pressure(ResultRetaining_pressureRequired, total=False):
    """Largest contact pressure, Pa, and its distance from the tip of the toe, m. utilization
    compares it with the pressure of its soil."""
    utilization: float

ResultRetaining_bendingRequired = TypedDict("ResultRetaining_bendingRequired", {
    "face": "Literal['front', 'back', 'bottom', 'top']",
    "from": "str",
    "moment": "float",
})

class ResultRetaining_bending(ResultRetaining_bendingRequired, total=False):
    """Moment, N·m/m, that asks most of the bars of the face that it stretches: that of the section,
    or the one where the shear is compared, with the tension, N/m, of its struts. axial, N/m, is
    negative in compression. resisted is the moment with that axial force and tension, and
    utilization makes all of them grow together."""
    axial: float
    tension: float
    resisted: float
    utilization: float

ResultRetaining_shearRequired = TypedDict("ResultRetaining_shearRequired", {
    "from": "str",
    "force": "float",
})

class ResultRetaining_shear(ResultRetaining_shearRequired, total=False):
    """Largest shear, N/m."""
    resisted: float
    utilization: float

ResultRetaining_stressRequired = TypedDict("ResultRetaining_stressRequired", {
    "stress": "float",
    "face": "Literal['front', 'back', 'bottom', 'top']",
    "from": "str",
    "moment": "float",
})

class ResultRetaining_stress(ResultRetaining_stressRequired, total=False):
    """Largest stress in service, Pa, with its moment, N·m/m."""
    axial: float

ResultRetaining_crackRequired = TypedDict("ResultRetaining_crackRequired", {
    "width": "float",
    "face": "Literal['front', 'back', 'bottom', 'top']",
    "from": "str",
    "moment": "float",
})

class ResultRetaining_crack(ResultRetaining_crackRequired, total=False):
    """Widest crack in service, m, with its moment, N·m/m."""
    axial: float

class ResultRetaining_partRequired(TypedDict):
    part: Literal['stem', 'toe', 'heel', 'key', 'wall']
    bending: list[ResultRetaining_bending]

class ResultRetaining_part(ResultRetaining_partRequired, total=False):
    """Section of the concrete of a wall, each value in the case where it is worst. height, m, is
    that of a section of the stem above the base. wall is a section of one of propped_walls, at
    depth from its top, m."""
    height: float
    depth: float
    section: str
    shear: ResultRetaining_shear
    concrete_stress: ResultRetaining_stress
    steel_stress: ResultRetaining_stress
    crack_width: ResultRetaining_crack
    chosen: ResultChosen_options

class ResultReinforcement_layerRequired(TypedDict):
    depth: float
    spacing: float
    coefficient: float
    active_length: float
    embedded_length: float

class ResultReinforcement_layer(ResultReinforcement_layerRequired, total=False):
    """Layer of reinforcement, each value in the case where it is worst. spacing is the height of
    facing that it holds, m, and coefficient that of its pressure over the vertical stress.
    active_length goes from the facing to where it pulls most, and embedded_length is what is left
    behind, m. tension compares its largest pull, N/m, with its strength, connection with that of
    its joint, and pullout with what the soil holds."""
    tension: ResultFooting_check
    connection: ResultFooting_check
    pullout: ResultFooting_check

ResultReinforcement_base = TypedDict("ResultReinforcement_base", {
    "from": "str",
    "pressure": "float",
    "width": "float",
})

class ResultReinforcementRequired(TypedDict):
    layers: list[ResultReinforcement_layer]

class ResultReinforcement(ResultReinforcementRequired, total=False):
    """Reinforced soil of a wall, per metre."""
    # Largest even pressure under the reinforced soil, Pa, on the width centered on its force, m.
    base: ResultReinforcement_base

ResultRetaining_joint_stressRequired = TypedDict("ResultRetaining_joint_stressRequired", {
    "from": "str",
    "stress": "float",
})

class ResultRetaining_joint_stress(ResultRetaining_joint_stressRequired, total=False):
    """Largest compression, or tension, of a section without bars, Pa."""
    resisted: float
    utilization: float

ResultRetaining_joint_eccentricity = TypedDict("ResultRetaining_joint_eccentricity", {
    "from": "str",
    "eccentricity": "float",
    "length": "float",
})

class ResultRetaining_jointRequired(TypedDict):
    height: float
    thickness: float

class ResultRetaining_joint(ResultRetaining_jointRequired, total=False):
    """Section of a wall without bars at a height above the base, m, each value in the case where it
    is worst. shear is per metre."""
    # Farthest force from the middle of the section, m, positive toward the front, and the length
    # that presses.
    eccentricity: ResultRetaining_joint_eccentricity
    compression: ResultRetaining_joint_stress
    tension: ResultRetaining_joint_stress
    shear: ResultFooting_check

ResultRetaining_slab_momentRequired = TypedDict("ResultRetaining_slab_momentRequired", {
    "place": "Literal['counterfort', 'middle', 'foot', 'along']",
    "from": "str",
    "moment": "float",
    "face": "Literal['front', 'back', 'bottom', 'top']",
})

class ResultRetaining_slab_moment(ResultRetaining_slab_momentRequired, total=False):
    """Largest moment of the stem or the heel between counterforts, N·m/m, with the face that it
    stretches. counterfort and middle bend across the span: at the edge that a counterfort holds
    and midway. foot and along bend the other way: at the edge where the stem and the heel meet
    and inside the slab. height, above the base, is for the stem, and from_stem for the heel, m."""
    height: float
    from_stem: float

ResultRetaining_counterfort_section = TypedDict("ResultRetaining_counterfort_section", {
    "height": "float",
    "depth": "float",
    "from": "str",
    "moment": "float",
    "shear": "float",
    "compression": "float",
    "pull": "float",
})

ResultRetaining_counterforts_heel_pull = TypedDict("ResultRetaining_counterforts_heel_pull", {
    "from": "str",
    "pull": "float",
    "from_stem": "float",
})

class ResultRetaining_counterfortsRequired(TypedDict):
    stem: list[ResultRetaining_slab_moment]
    heel: list[ResultRetaining_slab_moment]
    sections: list[ResultRetaining_counterfort_section]

class ResultRetaining_counterforts(ResultRetaining_counterfortsRequired, total=False):
    """Forces of a wall with counterforts, each in the case where it is worst."""
    # Largest force with which the heel pulls from a counterfort, N/m, and where, m.
    heel_pull: ResultRetaining_counterforts_heel_pull

class ResultRetaining_coefficientsRequired(TypedDict):
    plane: list[float]
    stem: list[float]

class ResultRetaining_coefficients(ResultRetaining_coefficientsRequired, total=False):
    """Of the pressure of each layer on the virtual plane, on the stem, and of the soil in front, and
    what the earthquake adds to them."""
    front: list[float]
    plane_increments: list[float]
    stem_increments: list[float]
    front_increments: list[float]

class ResultRetaining_wallRequired(TypedDict):
    wall: str
    # Of the pressure of each layer on the virtual plane, on the stem, and of the soil in front, and
    # what the earthquake adds to them.
    coefficients: ResultRetaining_coefficients

class ResultRetaining_wall(ResultRetaining_wallRequired, total=False):
    """Wall of retainingWalls, per metre, each value in the case where it is worst. unstable names
    the cases that something in the ground cannot balance, which have no utilization there; the
    toe and the heel do not count those without contact pressure."""
    cases: list[ResultRetaining_state]
    pressure: ResultRetaining_pressure
    contact: ResultFooting_contact
    overturning: ResultFooting_check
    sliding: ResultFooting_check
    uplift: ResultFooting_check
    bearing: list[ResultFooting_bearing]
    joints: list[ResultRetaining_joint]
    counterforts: ResultRetaining_counterforts
    reinforcement: ResultReinforcement
    breakdown: ResultRetaining_breakdown
    concrete: list[ResultRetaining_part]
    unstable: list[str]

class ResultPropped_span(TypedDict):
    """Wall between two supports, from top to bottom, m from its top, with the largest moment that
    stretches each face and the largest shear."""
    top: float
    bottom: float
    back: ResultPropped_moment
    front: ResultPropped_moment
    shear: ResultPropped_shear

class ResultPropped_moment(TypedDict):
    """N·m/m, at a depth from the top of the wall, m."""
    moment: float
    depth: float

class ResultPropped_shear(TypedDict):
    """N/m, at a depth from the top of the wall, m."""
    force: float
    depth: float

class ResultPropped_case_supports(TypedDict):
    """Horizontal force of a support on the wall, N/m, positive when it holds it against the soil,
    and the force along an inclined one."""
    depth: float
    reaction: float
    along: float

class ResultPropped_case_foot(TypedDict):
    """Forces of the wall at its foot, N/m and N·m/m: horizontal, which what is under it resists,
    vertical, downward, and moment, positive when it stretches the back."""
    horizontal: float
    vertical: float
    moment: float

class ResultPropped_case_footingRequired(TypedDict):
    vertical: float

class ResultPropped_case_footing(ResultPropped_case_footingRequired, total=False):
    """Strip under the wall: vertical force, N/m, its place from the front edge, m, the pressure
    under the front and the back edges, Pa, and the part in contact; only the force without
    equilibrium."""
    from_front: float
    pressures: list[float]
    fraction: float

class ResultPropped_caseRequired(TypedDict):
    case: str
    supports: list[ResultPropped_case_supports]
    # Forces of the wall at its foot, N/m and N·m/m: horizontal, which what is under it resists,
    # vertical, downward, and moment, positive when it stretches the back.
    foot: ResultPropped_case_foot
    spans: list[ResultPropped_span]

class ResultPropped_case(ResultPropped_caseRequired, total=False):
    """Propped wall in one case, per metre, and with one seismic method if the earthquake acts in it."""
    seismic_method: Literal['wood', 'ostadan', 'seed_whitman', 'candia_sitar', 'mononobe_okabe']
    # Strip under the wall: vertical force, N/m, its place from the front edge, m, the pressure
    # under the front and the back edges, Pa, and the part in contact; only the force without
    # equilibrium.
    footing: ResultPropped_case_footing

ResultPropped_wall_pressureRequired = TypedDict("ResultPropped_wall_pressureRequired", {
    "from": "str",
    "pressure": "float",
    "from_front": "float",
})

class ResultPropped_wall_pressure(ResultPropped_wall_pressureRequired, total=False):
    """Largest pressure under the strip, Pa, and its distance from the front edge, m."""
    utilization: float

class ResultPropped_wallRequired(TypedDict):
    wall: str
    cases: list[ResultPropped_case]

class ResultPropped_wall(ResultPropped_wallRequired, total=False):
    """Wall of propped_walls, per metre. coefficients are those of the pressure of each layer.
    unstable names the cases that the ground cannot balance."""
    coefficients: list[float]
    # Largest pressure under the strip, Pa, and its distance from the front edge, m.
    pressure: ResultPropped_wall_pressure
    sliding: ResultFooting_check
    concrete: list[ResultRetaining_part]
    unstable: list[str]

class ResultConnection_limitRequired(TypedDict):
    action: str
    limit: Literal['bolt', 'weld', 'bearing', 'tearing', 'pressure', 'anchor', 'plastic', 'plate', 'flange', 'flange_and_bolt', 'block', 'section', 'top_flange', 'bottom_flange', 'panel', 'joint', 'web_yielding', 'web_crippling', 'web_buckling', 'flange_bending', 'stiffener_flange', 'stiffener_web', 'stiffener_flange_weld', 'stiffener_web_weld', 'stiffener_buckling', 'gross_section', 'net_section', 'buckling', 'slip', 'base_metal', 'contact', 'beam_face', 'column_face', 'punching', 'branch', 'gap_shear', 'face_moment', 'beam_shear', 'column_beam', 'prying', 'anchor_shear', 'anchor_bending', 'anchor_combined', 'anchor_concrete_breakout_tension', 'anchor_pullout', 'anchor_side_blowout', 'anchor_bond', 'anchor_concrete_breakout_shear', 'anchor_pryout', 'anchor_interaction', 'friction', 'lug_bearing', 'lug_bending', 'lug_shear', 'lug_combined', 'lug_breakout', 'seam', 'ring', 'chord_fit', 'doubler_side_weld', 'doubler_end_weld', 'anchor_reinforcement_tension', 'anchor_reinforcement_shear']
    utilization: float

class ResultConnection_limit(ResultConnection_limitRequired, total=False):
    """What uses most of its strength: up to 1 it resists. utilization is that of the whole action
    growing in proportion. index is the place, from 0, of the bolt, weld, anchor, side of the
    column or of the concrete, lug, or section. piece is where it governs, when it is another
    piece, as a group of a splice."""
    piece: str
    index: int

class ResultConnection_body(TypedDict):
    """Body of concrete that a group tears out: single × area / full_area × the four factors is its
    strength. area and full_area are the projected areas of the group and of one anchor far from
    edges, m²; single is the strength of that one with its cracking factor and factor, N; reach
    the depth or the distance to the edge that it uses, m; and eccentricity that of the forces, m,
    along x and y, or along the side and 0."""
    area: float
    full_area: float
    single: float
    reach: float
    eccentricity: list[float]
    eccentricity_factor: float
    edge_factor: float
    splitting_factor: float
    thickness_factor: float

class ResultConnection_anchor_forceRequired(TypedDict):
    tension: float
    shear: list[float]

class ResultConnection_anchor_force(ResultConnection_anchor_forceRequired, total=False):
    """Forces of an anchor, N: its tension, with the prying if the input asks for it, and its shear
    along x and y."""
    prying: float

class ResultConnection_base_shear(TypedDict):
    """Shear that friction takes and the most that it resists, N, and force of each lug along x and
    y, N. The anchors have the rest."""
    friction: float
    friction_strength: float
    lugs: list[list[float]]

class ResultConnection_limit_stateRequired(TypedDict):
    limit: str
    demand: float
    strength: float
    unit: Literal['1', 'N', 'N/m', 'N·m', 'N·m/m', 'Pa']
    utilization: float

class ResultConnection_limit_state(ResultConnection_limit_stateRequired, total=False):
    """One limit under an action, with all_limits: utilization is demand over strength, up to 1. A
    limit of several effects at once has unit 1: its demand is the part of the strength in use,
    and its strength is 1. The parts of a limit are also here, as bolt_shear and bolt_tension of
    bolt, and do not govern alone; a row of a joint can use all its strength before the joint
    does. index is the place, from 0, of the bolt, weld, anchor, lug, side of the column or of the
    concrete, section, branch, or row, and plate that of the plate at a bolt or of the metal at a
    weld. anchors are those that tear the concrete together, and body what they tear."""
    index: int
    plate: int
    anchors: list[int]
    body: ResultConnection_body

ResultConnection_check_limitRequired = TypedDict("ResultConnection_check_limitRequired", {
    "from": "str",
    "limit": "str",
    "demand": "float",
    "strength": "float",
    "unit": "Literal['1', 'N', 'N/m', 'N·m', 'N·m/m', 'Pa']",
    "utilization": "float",
})

class ResultConnection_check_limit(ResultConnection_check_limitRequired, total=False):
    """Worst of a limit in a case or combination, as in connection_limit_state. piece is the group
    that has it, when it is not the piece of the check."""
    index: int
    plate: int
    anchors: list[int]
    body: ResultConnection_body
    piece: str

class ResultConnection_web_force_stateRequired(TypedDict):
    action: str
    force: float

class ResultConnection_web_force_state(ResultConnection_web_force_stateRequired, total=False):
    """force is the one that counts with the moment, N, positive when it pulls, and stiffener_force
    what the stiffeners take of it. piece and part say which piece sent the action and which of
    its forces it is, and left_out what this one does not take of it."""
    stiffener_force: float
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_web_forceRequired(TypedDict):
    id: str
    actions: list[ResultConnection_web_force_state]

class ResultConnection_web_force(ResultConnection_web_forceRequired, total=False):
    """Force that each limit of the web and flange resists, N, without stiffeners."""
    yielding: float
    crippling: float
    buckling: float
    flange_bending: float
    governing: ResultConnection_limit

class ResultConnection_buckled(TypedDict):
    """Slenderness of a part, the reduction of its curve, and the force that it resists, N."""
    slenderness: float
    reduction: float
    strength: float

class ResultConnection_section_size(TypedDict):
    """Properties of a section: areas, m², height of the centroid, m, inertia, m⁴, and plastic
    modulus, m³."""
    area: float
    shear_area: float
    centroid: float
    inertia: float
    plastic_modulus: float

class ResultConnection_member_section_stateRequired(TypedDict):
    action: str
    axial: float
    shear: float
    moment: float

class ResultConnection_member_section_state(ResultConnection_member_section_stateRequired, total=False):
    """Forces at the section: N, N, and N·m. piece and part say which piece sent the action and which
    of its forces it is, and left_out what this one does not take of it."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_member_sectionRequired(TypedDict):
    id: str
    gross: ResultConnection_section_size
    actions: list[ResultConnection_member_section_state]

class ResultConnection_member_section(ResultConnection_member_sectionRequired, total=False):
    net: ResultConnection_section_size
    governing: ResultConnection_limit

class ResultConnection_tieRequired(TypedDict):
    id: str
    area: float
    net_area: float
    lag: float
    actions: list[ResultConnection_use]

class ResultConnection_tie(ResultConnection_tieRequired, total=False):
    """Gross and net area, m², and the part of the net one that works."""
    buckling: ResultConnection_buckled
    governing: ResultConnection_limit

class ResultConnection_tube_face_stateRequired(TypedDict):
    action: str

class ResultConnection_tube_face_state(ResultConnection_tube_face_stateRequired, total=False):
    """chord_factor is what the stress of the chord leaves of the strength of its face. piece and
    part say which piece sent the action and which of its forces it is, and left_out what this one
    does not take of it."""
    chord_factor: float
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_tube_joint_stateRequired(TypedDict):
    action: str
    normal: list[float]
    out_of_balance: float
    along: float

class ResultConnection_tube_joint_state(ResultConnection_tube_joint_stateRequired, total=False):
    """normal is what each branch brings across the face, N, and out_of_balance their sum, which the
    chord takes in bending; along is what both bring along the chord, N. With overlap, face_moment
    is that of both along the chord about the middle of their common foot, N·m, positive when it
    pulls the end of the second one."""
    chord_factor: float
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    face_moment: float

class ResultConnection_tube_jointRequired(TypedDict):
    id: str
    actions: list[ResultConnection_tube_joint_state]

class ResultConnection_tube_joint(ResultConnection_tube_jointRequired, total=False):
    """Only with overlap: overlap is that over the foot of the branch on top, and foot the length of
    the common one on the chord, m."""
    governing: ResultConnection_limit
    overlap: float
    foot: float

class ResultConnection_round_joint_stateRequired(TypedDict):
    action: str
    normal: list[float]
    along: float

class ResultConnection_round_joint_state(ResultConnection_round_joint_stateRequired, total=False):
    """normal is what each branch brings across the chord, N, and along what all bring along it, N.
    chord_factor is the least that the stress of the chord leaves of its strength at a branch."""
    chord_factor: float
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]

class ResultConnection_round_jointRequired(TypedDict):
    id: str
    actions: list[ResultConnection_round_joint_state]

class ResultConnection_round_joint(ResultConnection_round_jointRequired, total=False):
    governing: ResultConnection_limit

class ResultConnection_layout_sizeRequired(TypedDict):
    size: Literal['least_spacing', 'least_row_spacing', 'most_row_spacing', 'least_column_spacing', 'most_column_spacing', 'least_edge', 'most_edge', 'least_weld_edge', 'least_weld_length', 'most_weld_length', 'least_weld_spacing']
    value: float

class ResultConnection_layout_size(ResultConnection_layout_sizeRequired, total=False):
    """A size of a layout, m, and the limit of the input. bolts, welds, and edge are the places, from
    0, of those that it goes between."""
    limit: float
    meets: bool
    bolts: list[int]
    welds: list[int]
    edge: int

class ResultConnection_layoutRequired(TypedDict):
    id: str
    sizes: list[ResultConnection_layout_size]

class ResultConnection_layout(ResultConnection_layoutRequired, total=False):
    """The extreme of each size, with or without a limit. unmet names those that pass theirs."""
    unmet: list[Literal['least_spacing', 'least_row_spacing', 'most_row_spacing', 'least_column_spacing', 'most_column_spacing', 'least_edge', 'most_edge', 'least_weld_edge', 'least_weld_length', 'most_weld_length', 'least_weld_spacing']]

class ResultConnection_balance_actions(TypedDict):
    action: str
    force: list[float]
    moment: list[float]

class ResultConnection_balanceRequired(TypedDict):
    id: str
    actions: list[ResultConnection_balance_actions]

class ResultConnection_balance(ResultConnection_balanceRequired, total=False):
    """Sum of the forces of each action, N, and of their moments about the node, N·m. unmet names the
    actions that leave more than the input allows."""
    unmet: list[str]

class ResultConnection_hinge_forces(TypedDict):
    """Shear at the hinge and at the face, N, and moment at the face and at the axis of the column,
    N·m."""
    shear: float
    face_shear: float
    face_moment: float
    axis_moment: float

class ResultConnection_beam_hinge_stateRequired(TypedDict):
    action: str
    with_gravity: ResultConnection_hinge_forces
    against_gravity: ResultConnection_hinge_forces

class ResultConnection_beam_hinge_state(ResultConnection_beam_hinge_stateRequired, total=False):
    """with_gravity is where the shear of the sway goes with that of the loads, and against_gravity
    the other end: index 0 and 1 in the limits."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]

class ResultConnection_beam_hingeRequired(TypedDict):
    id: str
    modulus: float
    moment: float
    actions: list[ResultConnection_beam_hinge_state]

class ResultConnection_beam_hinge(ResultConnection_beam_hingeRequired, total=False):
    """Plastic modulus at the hinge, m³, and the moment that it reaches, N·m."""
    governing: ResultConnection_limit

class ResultConnection_column_beam_stateRequired(TypedDict):
    action: str
    columns: float
    beams: float

class ResultConnection_column_beam_state(ResultConnection_column_beam_stateRequired, total=False):
    """Moments of the columns and of the beams, N·m, and the first over the second."""
    ratio: float
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]

class ResultConnection_column_beamRequired(TypedDict):
    id: str
    actions: list[ResultConnection_column_beam_state]

class ResultConnection_column_beam(ResultConnection_column_beamRequired, total=False):
    governing: ResultConnection_limit

class ResultConnection_component(TypedDict):
    """Initial stiffness, N/m, and strength, N."""
    stiffness: float
    strength: float

class ResultConnection_motion(TypedDict):
    """Movement of the loaded part at the origin, m and rad."""
    translation: list[float]
    rotation: list[float]

class ResultConnection_point_force(TypedDict):
    """Force, N, and moment, N·m, at a point, m."""
    force: list[float]
    moment: list[float]
    at: list[float]

class ResultConnection_group_stateRequired(TypedDict):
    action: str

class ResultConnection_group_state(ResultConnection_group_stateRequired, total=False):
    """Group under an action, its own or one that piece sends. bolts are the forces on each bolt, N,
    and welds those per length at both ends of each weld, N/m; their sum is the action. By the
    instantaneous center, center, m, bolts and motion are those when the group reaches its
    strength, and there are no welds."""
    piece: str
    bolts: list[list[float]]
    welds: list[list[list[float]]]
    motion: ResultConnection_motion
    center: list[float]
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']

class ResultConnection_groupRequired(TypedDict):
    id: str
    actions: list[ResultConnection_group_state]

class ResultConnection_group(ResultConnection_groupRequired, total=False):
    """stiffness is that at the origin for [ux, uy, uz, rx, ry, rz], N/m, N, and N·m, if the input
    gives those of the connectors."""
    stiffness: list[list[float]]
    governing: ResultConnection_limit

class ResultConnection_base_plate_stateRequired(TypedDict):
    motion: ResultConnection_motion
    anchors: list[float]
    compression: float
    peak_pressure: float
    contact_area: float
    stiffness: list[list[float]]

class ResultConnection_base_plate_state(ResultConnection_base_plate_stateRequired, total=False):
    """Equilibrium of the plate: tension of each anchor, N, resultant of the pressure, N, and its
    place, m, largest pressure, Pa, area in contact, m², and tangent stiffness for [uz, rx, ry],
    N/m, N, and N·m."""
    compression_at: list[float]

class ResultConnection_plate_side(TypedDict):
    """Bending at a side of the column: moments of the pressure and of the anchors beyond it, N·m,
    shear, N, and the larger of both moments over its width, N·m/m."""
    side: Literal['right', 'left', 'top', 'bottom']
    width: float
    pressure: float
    anchors: float
    shear: float
    moment_per_width: float

class ResultConnection_anchor_bars(TypedDict, total=False):
    """What the reinforcement takes. bars has the force of each bar with a place, N, and offset is
    the distance from the resultant of the anchors to that of the bars, m, whose couple something
    else has to take. shear is the force that each direction compares with its strength, N, and
    shear_left the sum of the shears of the anchors that no bar takes, N, which shear_breakout
    compares."""
    bars: list[float]
    offset: float
    shear: list[float]
    shear_left: float

class ResultConnection_base_plate_actionRequired(TypedDict):
    action: str

class ResultConnection_base_plate_action(ResultConnection_base_plate_actionRequired, total=False):
    """Without state, nothing balances the action or it passes the plastic limit. base_shear comes
    when something takes shear, and anchor_forces with friction, lugs, anchorage, or the shear or
    prying of the anchors. reinforcement comes with that of the anchorage."""
    state: ResultConnection_base_plate_state
    bending: list[ResultConnection_plate_side]
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    unstable: Literal[True]
    base_shear: ResultConnection_base_shear
    anchor_forces: list[ResultConnection_anchor_force]
    reinforcement: ResultConnection_anchor_bars

class ResultConnection_base_plateRequired(TypedDict):
    id: str
    actions: list[ResultConnection_base_plate_action]

class ResultConnection_base_plate(ResultConnection_base_plateRequired, total=False):
    """unstable names the actions that support and anchors cannot balance, or whose shear nothing
    takes: their utilization, if any, does not count that."""
    governing: ResultConnection_limit
    unstable: list[str]

class ResultConnection_prying(TypedDict):
    """Force at the edge and in the bolt, N, and moments of the flange at the stem and at the bolt
    line, N·m."""
    prying: float
    bolt: float
    stem: float
    bolt_line: float

class ResultConnection_tee_stateRequired(TypedDict):
    action: str

class ResultConnection_tee_state(ResultConnection_tee_stateRequired, total=False):
    """plastic has the least prying with the stem within its moment, and is absent past the strength.
    opening is the elastic one at the stem, m. piece and part say which piece sent the action and
    which of its forces it is, and left_out what this one does not take of it."""
    plastic: ResultConnection_prying
    elastic: ResultConnection_prying
    opening: float
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_teeRequired(TypedDict):
    id: str
    strength: float
    failure: Literal['flange', 'flange_and_bolt', 'bolt']
    flange: float
    flange_and_bolt: float
    bolt: float
    actions: list[ResultConnection_tee_state]

class ResultConnection_tee(ResultConnection_teeRequired, total=False):
    """Loads of the three mechanisms, N, and elastic stiffness, N/m, for one bolt."""
    stiffness: float
    governing: ResultConnection_limit

class ResultConnection_useRequired(TypedDict):
    action: str

class ResultConnection_use(ResultConnection_useRequired, total=False):
    """piece and part say which piece sent the action and which of its forces it is, and left_out
    what this one does not take of it."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_yield_plateRequired(TypedDict):
    id: str
    strength: float
    actions: list[ResultConnection_use]

class ResultConnection_yield_plate(ResultConnection_yield_plateRequired, total=False):
    """strength is a force, N, in held_bolts and yield_lines, and a moment, N·m, in end_plates and
    column_flanges. effective_length is that of the flange of a T-stub with the strength of a held
    bolt, m."""
    mechanism: Literal['fan', 'straight']
    effective_length: float
    governing: ResultConnection_limit

class ResultConnection_tube_faceRequired(TypedDict):
    id: str
    force: float
    actions: list[ResultConnection_tube_face_state]

class ResultConnection_tube_face(ResultConnection_tube_faceRequired, total=False):
    """Strengths of the face to each load alone, N and N·m. branch is the axial strength of its
    walls, N."""
    moment_along: float
    moment_across: float
    governing: ResultConnection_limit
    branch: float

class ResultConnection_block_shearRequired(TypedDict):
    id: str
    strength: float
    tension_area: float
    shear_gross: float
    shear_net: float
    torn: list[int]
    actions: list[ResultConnection_use]

class ResultConnection_block_shear(ResultConnection_block_shearRequired, total=False):
    """Weakest block: its strength, N, its areas, m², and the gaps that tear in tension."""
    governing: ResultConnection_limit

class ResultConnection_whitmore_sectionRequired(TypedDict):
    id: str
    width: float
    spread: float
    ends: list[list[float]]
    actions: list[ResultConnection_use]

class ResultConnection_whitmore_section(ResultConnection_whitmore_sectionRequired, total=False):
    """Width inside the plate, and without its edges, m, ends of the section, m, and force that it
    resists, N."""
    strength: float
    governing: ResultConnection_limit
    net_strength: float
    free_length: float
    buckling: ResultConnection_buckled

class ResultConnection_gusset_stateRequired(TypedDict):
    action: str
    on_beam: ResultConnection_point_force
    on_column: ResultConnection_point_force
    beam_on_column: ResultConnection_point_force
    column_moment: float

class ResultConnection_gusset_state(ResultConnection_gusset_stateRequired, total=False):
    """Forces of the gusset on the beam and on the column, of the beam on the column, only from the
    brace, and the largest moment that they leave in the column, N·m."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]

class ResultConnection_gussetRequired(TypedDict):
    id: str
    uniform_length: float
    actions: list[ResultConnection_gusset_state]

class ResultConnection_gusset(ResultConnection_gussetRequired, total=False):
    """uniform_length is the along_beam that leaves the column without moment at the top of the beam,
    m."""
    governing: ResultConnection_limit

class ResultConnection_section_forces(TypedDict):
    """N and N·m, about the center of the section."""
    axial: float
    shear: float
    moment: float

class ResultConnection_splice_stateRequired(TypedDict):
    action: str
    top: float
    bottom: float
    web: ResultConnection_section_forces

class ResultConnection_splice_state(ResultConnection_splice_stateRequired, total=False):
    """Forces in the plates of both flanges, N, tension positive, and in those of the web at the
    joint. top_plates and bottom_plates are those of each plate. piece and part say which piece
    sent the action and which of its forces it is, and left_out what this one does not take of it.
    flanges are the forces of the top and of the bottom flange in their own planes, with lateral."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    top_plates: list[float]
    bottom_plates: list[float]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces
    flanges: list[ResultConnection_section_forces]

class ResultConnection_spliceRequired(TypedDict):
    id: str
    actions: list[ResultConnection_splice_state]

class ResultConnection_splice(ResultConnection_spliceRequired, total=False):
    governing: ResultConnection_limit

class ResultConnection_plate_section(TypedDict):
    """Forces of a section, N and N·m, normal stress at its top and bottom, and mean shear stress,
    Pa."""
    axial: float
    shear: float
    moment: float
    edges: list[float]
    shear_stress: float

class ResultConnection_shear_plate_stateRequired(TypedDict):
    action: str
    sections: list[ResultConnection_plate_section]

class ResultConnection_shear_plate_state(ResultConnection_shear_plate_stateRequired, total=False):
    """faces are the forces of a through plate on the near face and on the far one, N. piece and part
    say which piece sent the action and which of its forces it is, and left_out what this one does
    not take of it."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    faces: list[list[float]]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_shear_plateRequired(TypedDict):
    id: str
    actions: list[ResultConnection_shear_plate_state]

class ResultConnection_shear_plate(ResultConnection_shear_plateRequired, total=False):
    governing: ResultConnection_limit

class ResultConnection_double_angle_stateRequired(TypedDict):
    action: str
    web_leg: ResultConnection_point_force
    support_leg: ResultConnection_point_force

class ResultConnection_double_angle_state(ResultConnection_double_angle_stateRequired, total=False):
    """Actions on the group in the web, for both angles, and on that of one leg at the support. piece
    and part say which piece sent the action and which of its forces it is, and left_out what this
    one does not take of it."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_double_angleRequired(TypedDict):
    id: str
    actions: list[ResultConnection_double_angle_state]

class ResultConnection_double_angle(ResultConnection_double_angleRequired, total=False):
    governing: ResultConnection_limit

class ResultConnection_doubler_state(TypedDict):
    """Shear of a doubler plate, N, and its force per length along its four edges, N/m, with the sign
    of the shear."""
    shear: float
    flow: float

class ResultConnection_panel_stateRequired(TypedDict):
    action: str
    shear: float

class ResultConnection_panel_state(ResultConnection_panel_stateRequired, total=False):
    """Shear of the panel, N, and what each doubler plate takes of it."""
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    doublers: list[ResultConnection_doubler_state]

class ResultConnection_panelRequired(TypedDict):
    id: str
    strength: float
    stiffness: float
    rotational_stiffness: float
    actions: list[ResultConnection_panel_state]

class ResultConnection_panel(ResultConnection_panelRequired, total=False):
    """Shear with web and corners yielded, N, shear over strain, N, and moment over strain, N·m."""
    governing: ResultConnection_limit

class ResultConnection_joint_stateRequired(TypedDict):
    action: str

class ResultConnection_joint_state(ResultConnection_joint_stateRequired, total=False):
    """strength is the moment that the joint reaches with that axial force, N·m, with the sign of the
    action, and initial_stiffness that without axial force, N·m/rad. rotation, opening, m, and
    forces of the rows, N, are those under the action, and are absent past the strength.
    rotation_capacity is that at which a row breaks. curve has [rotation, moment] up to there. An
    unstable action has only its name. secant_stiffness is the moment over the rotation, N·m/rad,
    or initial_stiffness without moment; it is not there when an axial force turns the joint
    against its moment. shear_ratio is that of the action; below zero, the other beam can turn the
    joint against its moment, initial_stiffness and secant_stiffness are then not there, and there
    is no curve. piece and part say which piece sent the action and which of its forces it is, and
    left_out what this one does not take of it."""
    shear_ratio: float
    strength: float
    initial_stiffness: float
    rotation_capacity: float
    rotation: float
    opening: float
    forces: list[float]
    curve: list[list[float]]
    governing: ResultConnection_limit
    limits: list[ResultConnection_limit_state]
    unstable: Literal[True]
    secant_stiffness: float
    piece: str
    part: Literal['top', 'bottom', 'web', 'with_gravity', 'against_gravity']
    left_out: ResultConnection_section_forces

class ResultConnection_jointRequired(TypedDict):
    id: str
    actions: list[ResultConnection_joint_state]

class ResultConnection_joint(ResultConnection_jointRequired, total=False):
    """unstable names the actions whose axial force alone passes what the rows resist, or whose
    moment has no rows. components are those of each row, when some of them are given by their
    geometry."""
    governing: ResultConnection_limit
    unstable: list[str]
    components: list[list[ResultConnection_component]]

class ResultConnections(TypedDict, total=False):
    """Pieces of connections, in the order given. governing is the worst of those that have a
    strength; unstable names the pieces with an action that nothing balances, which it does not
    count. unmet names the layouts and balances that pass a limit, which governing does not count
    either."""
    groups: list[ResultConnection_group]
    base_plates: list[ResultConnection_base_plate]
    tees: list[ResultConnection_tee]
    held_bolts: list[ResultConnection_yield_plate]
    end_plates: list[ResultConnection_yield_plate]
    tube_faces: list[ResultConnection_tube_face]
    yield_lines: list[ResultConnection_yield_plate]
    block_shears: list[ResultConnection_block_shear]
    whitmore_sections: list[ResultConnection_whitmore_section]
    gussets: list[ResultConnection_gusset]
    splices: list[ResultConnection_splice]
    shear_plates: list[ResultConnection_shear_plate]
    double_angles: list[ResultConnection_double_angle]
    panels: list[ResultConnection_panel]
    joints: list[ResultConnection_joint]
    web_forces: list[ResultConnection_web_force]
    column_flanges: list[ResultConnection_yield_plate]
    sections: list[ResultConnection_member_section]
    ties: list[ResultConnection_tie]
    tube_joints: list[ResultConnection_tube_joint]
    beam_hinges: list[ResultConnection_beam_hinge]
    column_beams: list[ResultConnection_column_beam]
    governing: ResultConnection_limit
    unstable: list[str]
    round_joints: list[ResultConnection_round_joint]
    layouts: list[ResultConnection_layout]
    unmet: list[str]
    balances: list[ResultConnection_balance]

class ResultCable_form_node(TypedDict):
    """Position in the shape found, m."""
    node: str
    position: list[float]

class ResultCable_form_memberRequired(TypedDict):
    member: str
    length: float
    force: float

class ResultCable_form_member(ResultCable_form_memberRequired, total=False):
    """Member in the shape found: length, m; force, N, positive in tension; and force_density, N/m.
    unstressed_length, m, is the one to cut it, and needs the ea of every member."""
    force_density: float
    unstressed_length: float

class ResultCable_formRequired(TypedDict):
    nodes: list[ResultCable_form_node]
    members: list[ResultCable_form_member]

class ResultCable_form(ResultCable_formRequired, total=False):
    """Shape in equilibrium. steps are those of the relaxation."""
    steps: int

class ResultCable_nodeRequired(TypedDict):
    node: str
    displacement: list[float]

class ResultCable_node(ResultCable_nodeRequired, total=False):
    """Displacement from the shape of reference, m, and force of the support on the node, N."""
    reaction: list[float]

class ResultCable_memberRequired(TypedDict):
    member: str
    forces: list[float]

class ResultCable_member(ResultCable_memberRequired, total=False):
    """Axial force at each end, N, positive in tension, and sag of a cable from its chord along its
    load, m."""
    sag: float

class ResultCable_pointRequired(TypedDict):
    load_factor: float
    iterations: int
    negative: int
    zero: int

class ResultCable_point(ResultCable_pointRequired, total=False):
    """Equilibrium. negative and zero count the eigenvalues of the tangent; without any it is stable
    under dead load. passed_critical is true if a limit or a bifurcation lies between the previous
    point and this one, and is missing if that is not known. nodes has all of them only in a
    complete point, which also has members."""
    passed_critical: bool
    nodes: list[ResultCable_node]
    members: list[ResultCable_member]

class ResultCable_mode(TypedDict):
    """Displacement, m, and motion that needs no force, of unit norm over all the nodes."""
    node: str
    displacement: list[float]
    mode: list[float]

class ResultCable_critical(TypedDict):
    """Point where the load turns, or where another path crosses."""
    kind: Literal['limit', 'bifurcation']
    load_factor: float
    multiplicity: int
    nodes: list[ResultCable_mode]

class ResultCable_branchRequired(TypedDict):
    side: Literal[1, -1]
    points: list[ResultCable_point]

class ResultCable_branch(ResultCable_branchRequired, total=False):
    """Path that crosses at the first bifurcation: side is 1 along its mode and -1 against it."""
    critical: list[ResultCable_critical]
    stopped: str

class ResultCable_caseRequired(TypedDict):
    case: str
    points: list[ResultCable_point]

class ResultCable_case(ResultCable_caseRequired, total=False):
    """Equilibria of a case in the order of the path. stopped says why it ends before what was asked."""
    critical: list[ResultCable_critical]
    branches: list[ResultCable_branch]
    stopped: str

ResultCable_peakRequired = TypedDict("ResultCable_peakRequired", {
    "force": "float",
    "from": "str",
    "load_factor": "float",
})

class ResultCable_peak(ResultCable_peakRequired, total=False):
    """Axial force, N, with its case and load factor. utilization compares it with the resistance."""
    utilization: float

class ResultCable_extremesRequired(TypedDict):
    member: str

class ResultCable_extremes(ResultCable_extremesRequired, total=False):
    """Greatest forces of a member over all the points of all the cases, also the unstable ones of a
    path; not those of branches."""
    tension: ResultCable_peak
    compression: ResultCable_peak

class ResultCable_networkRequired(TypedDict):
    network: str

class ResultCable_network(ResultCable_networkRequired, total=False):
    """Net of cableNetwork."""
    form: ResultCable_form
    cases: list[ResultCable_case]
    members: list[ResultCable_extremes]

class ResultLine_sectionRequired(TypedDict):
    towers: list[str]
    ruling_span: float
    tension: float
    unstressed_lengths: list[float]

class ResultLine_section(ResultLine_sectionRequired, total=False):
    """Spans between two anchored towers as strung: ruling_span, m, and horizontal tension, N.
    governs is the weather of the limit that gave it. unstressed_lengths, m, are those of the
    conductor of each span at temperature zero."""
    governs: str

class ResultLine_spanRequired(TypedDict):
    towers: list[str]
    tension: float
    sag: float
    support_tensions: list[float]
    swing: float
    length: float
    lowest: list[float]

class ResultLine_span(ResultLine_spanRequired, total=False):
    """Conductor of a span: horizontal tension along it and tension at each end, N; sag from the
    chord along the load, m; swing of its plane from the vertical, rad; stretched length, m;
    lowest point and points of the curve, m."""
    points: list[list[float]]

class ResultLine_towerRequired(TypedDict):
    tower: str
    force: list[float]
    clamp: list[float]

class ResultLine_tower(ResultLine_towerRequired, total=False):
    """Force of the conductor and the string on the tower, N, place of the conductor, m, and swing of
    the string from the vertical, rad."""
    swing: float

class ResultLine_state(TypedDict):
    """Line in a state. spans has those that are not broken."""
    state: str
    spans: list[ResultLine_span]
    towers: list[ResultLine_tower]

ResultLine_tensionRequired = TypedDict("ResultLine_tensionRequired", {
    "tension": "float",
    "from": "str",
    "towers": "list[str]",
})

class ResultLine_tension(ResultLine_tensionRequired, total=False):
    """Greatest tension at a support, N, with its state and its span. utilization compares it with
    the strength of the conductor."""
    utilization: float

ResultLine_sag = TypedDict("ResultLine_sag", {
    "sag": "float",
    "from": "str",
    "towers": "list[str]",
})

ResultLine_swing = TypedDict("ResultLine_swing", {
    "swing": "float",
    "from": "str",
    "tower": "str",
})

class ResultPower_lineRequired(TypedDict):
    line: str
    sections: list[ResultLine_section]
    states: list[ResultLine_state]

class ResultPower_line(ResultPower_lineRequired, total=False):
    """Line of powerLines."""
    worst_tension: ResultLine_tension
    worst_sag: ResultLine_sag
    worst_swing: ResultLine_swing

ResultTank_peak = TypedDict("ResultTank_peak", {
    "from": "str",
    "value": "float",
    "depth": "float",
})

ResultCase_value = TypedDict("ResultCase_value", {
    "from": "str",
    "value": "float",
})

class ResultTank_station(TypedDict):
    """Wall at a depth below its top, m, per metre: pressure and displacement positive outward, Pa
    and m; hoop, the ring force, positive in tension, N/m; moments positive with tension on the
    outer face, N·m/m, moment in vertical strips and hoop_moment in the rings; and shear, N/m,
    positive when what is above is pushed outward. The largest values may be between two of them."""
    depth: float
    pressure: float
    displacement: float
    hoop: float
    moment: float
    hoop_moment: float
    shear: float

class ResultTank_wall_cases(TypedDict):
    case: str
    stations: list[ResultTank_station]

class ResultTank_wallRequired(TypedDict):
    wall: str
    cases: list[ResultTank_wall_cases]

class ResultTank_wall(ResultTank_wallRequired, total=False):
    """Cylindrical wall of tanks. The largest values of all its cases are searched along the whole
    wall, not only at the stations. outer_moment stretches the outer face, and inner_moment,
    negative, the inner one. One that never happens is left out."""
    displacement: ResultTank_peak
    hoop_tension: ResultTank_peak
    hoop_compression: ResultTank_peak
    outer_moment: ResultTank_peak
    inner_moment: ResultTank_peak
    shear: ResultTank_peak

class ResultTank_panelRequired(TypedDict):
    cell: list[int]
    side: Literal['min_x', 'max_x', 'min_y', 'max_y']
    span: float

class ResultTank_panel(ResultTank_panelRequired, total=False):
    """Wall between two corners of a cell, numbered from 1 along x and y; without neighbor, the
    outside is behind it. Net force of the pressures, N/m, and its moment at the foot, N·m/m, per
    metre of span, in the filling where they are largest: outward goes from the cell to what is
    behind, and inward the other way."""
    neighbor: list[int]
    outward_force: ResultCase_value
    outward_moment: ResultCase_value
    inward_force: ResultCase_value
    inward_moment: ResultCase_value

class ResultTank_cells_fillingsRequired(TypedDict):
    filling: str
    weight: float
    floors: list[float]

class ResultTank_cells_fillings(ResultTank_cells_fillingsRequired, total=False):
    """Weight of the liquid, N, its center from the corner of the first cell, m, and the pressure on
    each floor, Pa, first along x."""
    center: list[float]

class ResultTank_cells(TypedDict):
    """Rectangular tank of tanks."""
    tank: str
    panels: list[ResultTank_panel]
    fillings: list[ResultTank_cells_fillings]

class ResultTank_flotationRequired(TypedDict):
    tank: str
    lifting_head: ResultCase_value

class ResultTank_flotation(ResultTank_flotationRequired, total=False):
    """Water against the factored weight, N, in the worst state, and the least height of the water
    above the underside that would lift the tank, m."""
    uplift: ResultFooting_check

class ResultTank_pressuresRequired(TypedDict):
    impulsive: float
    convective: float
    vertical: float
    total: float

class ResultTank_pressures(ResultTank_pressuresRequired, total=False):
    """Largest pressures that a motion adds, Pa, at a depth below the surface, m, on the wall, or at
    x from the center along the motion, m, on the floor. total joins the three; the pressure at
    rest is apart."""
    depth: float
    x: float

class ResultLiquid_motion(TypedDict):
    """Forces of the liquid alone, without those of the tank: N; the moment at the base of the walls
    and the one below the floor, N·m; and the height of the wave, m, for small waves."""
    motion: str
    shear: float
    moment_walls: float
    moment_with_floor: float
    wave: float
    wall: list[ResultTank_pressures]
    floor: list[ResultTank_pressures]

class ResultTank_liquid_impulsive(TypedDict):
    """Liquid that moves with the tank: kg, and the heights above the floor that give the moment of
    the walls and that of the walls and the floor, m."""
    mass: float
    height_walls: float
    height_with_floor: float

class ResultTank_liquid_convective(TypedDict):
    """Sloshing mode as a mass on a spring, N/m, and its period, s."""
    mass: float
    height_walls: float
    height_with_floor: float
    stiffness: float
    period: float

ResultTank_liquid_waveRequired = TypedDict("ResultTank_liquid_waveRequired", {
    "from": "str",
    "value": "float",
})

class ResultTank_liquid_wave(ResultTank_liquid_waveRequired, total=False):
    """utilization compares it with the freeboard."""
    utilization: float

class ResultTank_liquidRequired(TypedDict):
    liquid: str
    mass: float
    # Liquid that moves with the tank: kg, and the heights above the floor that give the moment of
    # the walls and that of the walls and the floor, m.
    impulsive: ResultTank_liquid_impulsive
    convective: list[ResultTank_liquid_convective]

class ResultTank_liquid(ResultTank_liquidRequired, total=False):
    """Liquid of tanks in an earthquake, with the largest values of its motions."""
    motions: list[ResultLiquid_motion]
    shear: ResultCase_value
    moment_walls: ResultCase_value
    moment_with_floor: ResultCase_value
    # utilization compares it with the freeboard.
    wave: ResultTank_liquid_wave

class ResultElevated_tank_modes(TypedDict):
    """Period, s, displacements of the lower and of the convective mass for a spectral displacement
    of 1, and the mass that the base sees, kg."""
    period: float
    shape: list[float]
    effective_mass: float

class ResultElevated_tank_motions(TypedDict):
    """At the base of the support, N and N·m, with the structure."""
    motion: str
    shear: float
    moment: float

class ResultElevated_tank(TypedDict):
    """Elevated tank of tanks, its slow mode first."""
    tank: str
    modes: list[ResultElevated_tank_modes]
    motions: list[ResultElevated_tank_motions]
    shear: ResultCase_value
    moment: ResultCase_value

ResultSilo_peakRequired = TypedDict("ResultSilo_peakRequired", {
    "from": "str",
    "value": "float",
})

class ResultSilo_peak(ResultSilo_peakRequired, total=False):
    """Largest value, its state, and its depth in the bin or its height above the apex of the hopper,
    m."""
    depth: float
    height: float

class ResultSilo_state_bin(TypedDict):
    """Horizontal pressure, friction down the wall, and mean vertical stress, Pa, and the friction
    added up from the surface, N per metre of perimeter."""
    depth: float
    horizontal: float
    friction: float
    vertical: float
    wall_force: float

class ResultSilo_state_hopper_stations(TypedDict):
    """Pressure normal to the wall, friction along it, and mean vertical stress, Pa, at a height
    above the point where the walls would meet, m, and the vertical force that the walls take from
    there to the bin, N, or N/m in a wedge."""
    height: float
    normal: float
    friction: float
    vertical: float
    wall_force: float

class ResultSilo_state_hopper(TypedDict):
    """wall_ratio is the pressure on the wall over the vertical stress, and wall_friction the
    coefficient that acts, lower than the one given on a flat hopper."""
    wall_ratio: float
    wall_friction: float
    stations: list[ResultSilo_state_hopper_stations]

class ResultSilo_stateRequired(TypedDict):
    state: str
    bin: list[ResultSilo_state_bin]

class ResultSilo_state(ResultSilo_stateRequired, total=False):
    # wall_ratio is the pressure on the wall over the vertical stress, and wall_friction the
    # coefficient that acts, lower than the one given on a flat hopper.
    hopper: ResultSilo_state_hopper

class ResultSilo_hopper(TypedDict):
    """Heights of the outlet and of the bin above the apex, m, and the largest values, searched along
    the whole hopper. per_length says that the forces are per metre, as in a wedge."""
    outlet: float
    top: float
    per_length: bool
    normal: ResultSilo_peak
    friction: ResultSilo_peak
    vertical: ResultSilo_peak
    wall_force: ResultSilo_peak

class ResultSiloRequired(TypedDict):
    silo: str
    states: list[ResultSilo_state]
    horizontal: ResultSilo_peak
    friction: ResultSilo_peak
    vertical: ResultSilo_peak
    wall_force: ResultSilo_peak

class ResultSilo(ResultSiloRequired, total=False):
    """Silo of silos, each value in the state where it is largest."""
    # Heights of the outlet and of the bin above the apex, m, and the largest values, searched along
    # the whole hopper. per_length says that the forces are per metre, as in a wedge.
    hopper: ResultSilo_hopper

class ResultDam_action(TypedDict):
    """Action without its factor and without a crack, per metre: N/m, positive downstream and
    downward, and the moments of the vertical and of the horizontal force about the downstream
    end, N·m/m."""
    loading: str
    action: Literal['weight', 'headwater', 'tailwater', 'silt', 'ice', 'uplift', 'inertia', 'hydrodynamic']
    horizontal: float
    vertical: float
    restoring: float
    overturning: float

class ResultDam_combinationRequired(TypedDict):
    combination: str
    normal: float
    shear: float
    moment: float

class ResultDam_combination(ResultDam_combinationRequired, total=False):
    """Factored forces on the section, across it and along it, N/m, and their moment about the
    downstream end, N·m/m, with the water of the crack. from_downstream is the place of the
    resultant, m, stresses those across the section at the upstream and downstream faces, Pa,
    positive in compression, and compressed the length in compression, m. Without the last two,
    nothing balances it."""
    from_downstream: float
    stresses: list[float]
    compressed: float

ResultDam_stress = TypedDict("ResultDam_stress", {
    "from": "str",
    "face": "Literal['upstream', 'downstream']",
    "stress": "float",
    "utilization": "float",
})

ResultDam_crack = TypedDict("ResultDam_crack", {
    "from": "str",
    "face": "Literal['upstream', 'downstream']",
    "length": "float",
    "compressed": "float",
    "utilization": "float",
})

class ResultDam_sectionRequired(TypedDict):
    section: str
    upstream: list[float]
    downstream: list[float]
    length: float
    actions: list[ResultDam_action]
    combinations: list[ResultDam_combination]

class ResultDam_section(ResultDam_sectionRequired, total=False):
    """Section of a dam, each check in the combination where it is worst; up to 1 in utilization it
    meets its limit. In sliding, N/m, and overturning, N·m/m, resisted is already divided by the
    limit. compression is the largest principal stress, and tension the largest one across a
    section that does not crack. unstable names the combinations that nothing balances, which have
    no utilization there."""
    sliding: ResultFooting_check
    overturning: ResultFooting_check
    compression: ResultDam_stress
    tension: ResultDam_stress
    crack: ResultDam_crack
    unstable: list[str]

ResultGravity_dam_governsRequired = TypedDict("ResultGravity_dam_governsRequired", {
    "section": "str",
    "check": "Literal['equilibrium', 'sliding', 'overturning', 'compression', 'tension', 'crack']",
    "from": "str",
})

class ResultGravity_dam_governs(ResultGravity_dam_governsRequired, total=False):
    """The check closest to its limit, or farthest past it. Without utilization, nothing balances the
    section."""
    utilization: float

class ResultGravity_dam(TypedDict):
    """Dam of gravityDams."""
    dam: str
    # The check closest to its limit, or farthest past it. Without utilization, nothing balances the
    # section.
    governs: ResultGravity_dam_governs
    sections: list[ResultDam_section]

class ResultMasonry_modesRequired(TypedDict):
    sliding: float
    diagonal: float

class ResultMasonry_modes(ResultMasonry_modesRequired, total=False):
    """Shear of each mode with its factor, N. flexure takes the place of toe_crushing and rocking in
    a wall with a section."""
    toe_crushing: float
    rocking: float
    flexure: float

ResultMasonry_worstRequired = TypedDict("ResultMasonry_worstRequired", {
    "from": "str",
})

class ResultMasonry_worst(ResultMasonry_worstRequired, total=False):
    """Demand that asks most, and its mode where there are several. utilization is demand over
    strength; without it, nothing resists."""
    mode: str
    utilization: float

class ResultMasonry_pier_demandRequired(TypedDict):
    id: str
    modes: ResultMasonry_modes
    mode: Literal['sliding', 'diagonal', 'toe_crushing', 'rocking', 'flexure']
    strength: float

class ResultMasonry_pier_demand(ResultMasonry_pier_demandRequired, total=False):
    """strength is that of the mode that governs, N, and cracking, in a wall with ties or bars, the
    shear that cracks its masonry along the diagonal, without factor. With a strength of 0 there
    is no utilization."""
    cracking: float
    utilization: float

class ResultMasonry_pierRequired(TypedDict):
    pier: str
    demands: list[ResultMasonry_pier_demand]

class ResultMasonry_pier(ResultMasonry_pierRequired, total=False):
    """Wall alone, with its demands in the order given."""
    worst: ResultMasonry_worst

class ResultMasonry_pier_size(TypedDict):
    """Pier: its middle along the wall, its length, and the heights between which it bends, m."""
    center: float
    length: float
    between: list[float]

class ResultMasonry_pier_forces(TypedDict):
    """Shear, N, compression that the lateral load adds, N, negative if it lifts, and moments at the
    lower and the upper end, N·m, positive when each bends the pier as a fixed end does."""
    shear: float
    compression: float
    moments: list[float]

class ResultMasonry_wall_demand(TypedDict):
    id: str
    piers: list[ResultMasonry_pier_forces]

class ResultMasonry_perforated_wall(TypedDict):
    """Stiffness of the wall and of the same one without openings, N/m, and its piers from the start."""
    wall: str
    stiffness: float
    solid_stiffness: float
    piers: list[ResultMasonry_pier_size]
    demands: list[ResultMasonry_wall_demand]

class ResultMasonry_wall_forces(TypedDict):
    """Wall in one case, from its start to its end. shear, N, is what is compared: direct, from the
    displacement of the floor, plus torsion, unless torsion opposes it and does not help. moment
    is at its base and moment_above what the walls above leave at its top, N·m. compression is
    that of gravity at its base and at its top, N."""
    case: str
    direct: float
    torsion: float
    shear: float
    moment: float
    moment_above: float
    compression: list[float]

ResultMasonry_building_pierRequired = TypedDict("ResultMasonry_building_pierRequired", {
    "from": "str",
    "length": "float",
    "between": "list[float]",
    "shear": "float",
    "compression": "list[float]",
    "moments": "list[float]",
    "modes": "ResultMasonry_modes",
    "mode": "Literal['sliding', 'diagonal', 'toe_crushing', 'rocking', 'flexure']",
    "strength": "float",
})

class ResultMasonry_building_pier(ResultMasonry_building_pierRequired, total=False):
    """Pier of a wall in the case, and with the direction of the load, where it is worst. A solid
    wall has one. compression is at its base and at its top, N, negative if it is lifted. Without
    utilization, nothing resists."""
    cracking: float
    utilization: float

class ResultMasonry_building_wall(TypedDict):
    """Wall of a story, with its stiffness, N/m."""
    wall: str
    stiffness: float
    forces: list[ResultMasonry_wall_forces]
    piers: list[ResultMasonry_building_pier]

class ResultMasonry_story_caseRequired(TypedDict):
    case: str
    force: list[float]

class ResultMasonry_story_case(ResultMasonry_story_caseRequired, total=False):
    """Load of this floor and of those above, N. A rigid floor also gives the torque about its center
    of stiffness, N·m, and its displacement there, m, and turn, rad, relative to the floor below."""
    torque: float
    displacement: list[float]
    turn: float

ResultMasonry_governingRequired = TypedDict("ResultMasonry_governingRequired", {
    "wall": "str",
    "pier": "int",
    "from": "str",
    "mode": "Literal['sliding', 'diagonal', 'toe_crushing', 'rocking', 'flexure']",
})

class ResultMasonry_governing(ResultMasonry_governingRequired, total=False):
    """Pier that asks most, from 0 at the start of its wall. In a building, story, from 0 at the
    lowest, says where. Without utilization, nothing resists."""
    utilization: float
    story: int

class ResultMasonry_storyRequired(TypedDict):
    density: list[float]
    cases: list[ResultMasonry_story_case]
    walls: list[ResultMasonry_building_wall]

class ResultMasonry_story(ResultMasonry_storyRequired, total=False):
    """density is the area of the piers over that of the floor, along x and along y. A rigid floor
    has the center of stiffness, m, and the torque that turns it 1 rad, N·m."""
    center: list[float]
    torsional_stiffness: float
    governing: ResultMasonry_governing

class ResultMasonry_buildingRequired(TypedDict):
    building: str
    stories: list[ResultMasonry_story]

class ResultMasonry_building(ResultMasonry_buildingRequired, total=False):
    """Building with its stories from the lowest up."""
    governing: ResultMasonry_governing

class ResultMasonry_strut_modesRequired(TypedDict):
    compression: float
    corner: float
    diagonal: float

class ResultMasonry_strut_modes(ResultMasonry_strut_modesRequired, total=False):
    """Force along the diagonal at which each mode comes, with its factor, N. Without sliding,
    friction alone holds it."""
    sliding: float

class ResultMasonry_end_forces(TypedDict):
    """Shear, N, and moment, N·m, at the end next to the strut and at the other one, to add to those
    of the frame."""
    shears: list[float]
    moments: list[float]

class ResultMasonry_infill_frame(TypedDict):
    """What the strut does to the frame with force along it, N: seats are the lengths of column and
    beam that it pushes, m."""
    force: float
    seats: list[float]
    column: ResultMasonry_end_forces
    beam: ResultMasonry_end_forces

class ResultMasonry_infillRequired(TypedDict):
    infill: str
    diagonal: float
    width: float
    contact: list[float]
    lateral_stiffness: float
    modes: ResultMasonry_strut_modes
    mode: Literal['compression', 'corner', 'sliding', 'diagonal']
    strength: float

class ResultMasonry_infill(ResultMasonry_infillRequired, total=False):
    """Strut of an infill: its length and width, the contact with column and beam, m, the horizontal
    force that moves the top 1 m, N/m, and its strength along the diagonal, N."""
    frame: ResultMasonry_infill_frame
    worst: ResultMasonry_worst

class ResultMasonry_archRequired(TypedDict):
    arch: str
    pressure: float
    thrust: float
    contact: float
    deflection: float
    snaps: bool

class ResultMasonry_arch(ResultMasonry_archRequired, total=False):
    """pressure is what it resists, Pa, with its factor. thrust, N/m, is what its supports must
    resist, without it. contact and deflection, m, are those of that state; snaps says that it
    snaps through before its contacts crush."""
    worst: ResultMasonry_worst

class ResultMasonry_piece(TypedDict):
    """Part of a panel that turns about a side, with its corners from the lower left one of the
    panel, m."""
    side: Literal['left', 'right', 'bottom', 'top']
    corners: list[list[float]]

class ResultMasonry_panelRequired(TypedDict):
    panel: str
    pressure: float
    pieces: list[ResultMasonry_piece]

class ResultMasonry_panel(ResultMasonry_panelRequired, total=False):
    """pressure is what it resists, Pa, with its factor; the yield lines are between its pieces."""
    worst: ResultMasonry_worst

class ResultMasonry_slender_state(TypedDict):
    """Largest eccentricity of the bent wall, m, its height, m, and the largest stress, Pa."""
    eccentricity: float
    at: float
    stress: float

class ResultMasonry_slender_demandRequired(TypedDict):
    id: str
    mode: Literal['compression', 'pressure']

class ResultMasonry_slender_demand(ResultMasonry_slender_demandRequired, total=False):
    """state is that of the bent wall; without it there is no equilibrium. pressure is the largest
    one that it resists with its compression, Pa, with the factor, if the demand has any. mode
    says which of them asks more."""
    state: ResultMasonry_slender_state
    pressure: float
    utilization: float

class ResultMasonry_slender_wallRequired(TypedDict):
    wall: str
    compression: float
    demands: list[ResultMasonry_slender_demand]

class ResultMasonry_slender_wall(ResultMasonry_slender_wallRequired, total=False):
    """compression is the largest one without pressure, N/m, with the factor."""
    worst: ResultMasonry_worst

class ResultMasonry_curve_point(TypedDict):
    """Turn of the lower block, rad, displacement of the place followed, m, and share of the weights
    in balance there."""
    turn: float
    displacement: float
    multiplier: float

class ResultMasonry_mechanismRequired(TypedDict):
    id: str
    height: float
    multiplier: float
    mass_share: float

class ResultMasonry_mechanism(ResultMasonry_mechanismRequired, total=False):
    """height of its hinge, m. multiplier is the share of the weights that starts it, and the
    acceleration is multiplier times gravity over mass_share. Zero or less, the wall falls without
    earthquake and has no utilization."""
    curve: list[ResultMasonry_curve_point]
    utilization: float

class ResultMasonry_facadeRequired(TypedDict):
    facade: str
    mechanisms: list[ResultMasonry_mechanism]

class ResultMasonry_facade(ResultMasonry_facadeRequired, total=False):
    worst: ResultMasonry_worst

class ResultMasonry_results(TypedDict, total=False):
    """Results of masonry, each list in the order given."""
    piers: list[ResultMasonry_pier]
    perforated_walls: list[ResultMasonry_perforated_wall]
    buildings: list[ResultMasonry_building]
    infills: list[ResultMasonry_infill]
    arches: list[ResultMasonry_arch]
    panels: list[ResultMasonry_panel]
    slender_walls: list[ResultMasonry_slender_wall]
    facades: list[ResultMasonry_facade]

class ResultElastic_shear_areas(TypedDict):
    """Areas of a profile that deform in shear, m²: strain = V / (G As). along has those for a shear
    along y and along z, Asy and Asz of a section; principal, those for the shear that goes with
    bending about the strong axis and about the weak one."""
    along: list[float]
    principal: list[float]

class ResultSteel_profileRequired(TypedDict):
    profile: str
    area: float
    centroid: list[float]
    iy: float
    iz: float
    iyz: float
    principal: list[float]
    angle: float
    shear_center: list[float]
    torsion: float
    warping: float
    monosymmetry: list[float]
    elastic_moduli: list[list[float]]
    plastic_moduli: list[float]
    walls: list[list[float]]

class ResultSteel_profile(ResultSteel_profileRequired, total=False):
    """Properties of a steel profile, SI. iy = ∫z²dA is about y and iz = ∫y²dA about z, with y along
    the height: in an upright I the strong axis is z. principal has those about the strong and the
    weak axis, and angle, rad, goes from y toward z to the weak axis. Moduli are about the strong
    and the weak axis, the elastic ones for the positive and the negative side. walls has the flat
    width and the thickness of each wall, m."""
    elastic_shear_areas: ResultElastic_shear_areas

ResultSteel_checkRequired = TypedDict("ResultSteel_checkRequired", {
    "check": "Literal['tension', 'compression', 'bending_strong', 'bending_weak', 'shear_y', 'shear_z', 'torsion', 'interaction', 'section']",
    "utilization": "float",
    "from": "str",
    "position": "float",
    "force": "list[float]",
})

class ResultSteel_check(ResultSteel_checkRequired, total=False):
    """One check of a member, where it is worst: up to 1 it resists. force is [N, Vy, Vz, T, My, Mz]
    there, N and N·m. demand and resisted are the force or moment compared, about the principal
    axes. ratios are those of axial force and moments that interaction takes from the whole range,
    with their growth. range is that of the span, if there are several."""
    side: Literal['maximum', 'minimum']
    range: list[float]
    demand: float
    resisted: float
    ratios: list[float]
    slenderness: float
    reduction: float
    mode: Literal['strong', 'weak', 'twist']

class ResultSteel_spanRequired(TypedDict):
    range: list[float]
    tension: float
    bending_strong: list[float | None]
    bending_weak: list[float | None]
    shear: list[float | None]
    critical_forces: list[float | None]
    critical_moments: list[float | None]

class ResultSteel_span(ResultSteel_spanRequired, total=False):
    """Strengths of a span with their factors, N and N·m, and the elastic loads that buckle it:
    compression about the strong axis, about the weak one, and with twist, and moment about the
    strong axis. Moments go for the positive and the negative sign. null is what does not buckle
    or, in a strength, a slender wall without effective_width or a shear that no wall carries.
    With supports, the moments are those of the load where they are closest to their limit."""
    compression: float
    mode: Literal['strong', 'weak', 'twist']
    torsion: float

class ResultSteel_memberRequired(TypedDict):
    profile: str
    walls: list[Literal['plastic', 'partial', 'elastic', 'effective', 'slender']]
    checks: list[ResultSteel_check]
    spans: list[ResultSteel_span]

class ResultSteel_member(ResultSteel_memberRequired, total=False):
    """Steel member compared with its loads: id is that of steelMembers, and member that of
    steel_design. utilization is the largest of checks and cause its name. With several profiles,
    profile is the lightest that resists, and enough is false when none does; then it is the
    heaviest. walls is what they let the section reach in bending about the strong and the weak
    axis."""
    id: str
    member: int
    enough: bool
    utilization: float
    cause: Literal['tension', 'compression', 'bending_strong', 'bending_weak', 'shear_y', 'shear_z', 'torsion', 'interaction', 'section']

class ResultSlope_displacement(TypedDict):
    """Displacement of Newmark, m, and largest velocity, m/s, in the worse sense of a record.
    reversed when that is the opposite one to the record."""
    record: str
    displacement: float
    peak_velocity: float
    reversed: bool

class ResultSlope_doubtRequired(TypedDict):
    kind: Literal['base_tension', 'small_m_alpha', 'side_tension', 'thrust_outside']
    range: list[float]

class ResultSlope_doubt(ResultSlope_doubtRequired, total=False):
    """Reason not to trust a factor, between two x, m: the ground would have to pull at the base or
    between slices, m_alpha is under 0.2, with its lowest value, or the line of thrust leaves the
    mass."""
    lowest: float

class ResultSlope_sliceRequired(TypedDict):
    ends: list[float]
    inclination: float
    length: float
    normal: float
    pore: float
    shear: float

class ResultSlope_slice(ResultSlope_sliceRequired, total=False):
    """Slice from the upper end to the toe: x of its base, m, its inclination, rad, positive down
    toward the toe, and its total normal force, that of the pore water, and the mobilized shear,
    N/m. side_normal, side_shear, N/m, and the level of thrust, m, are those at its downhill side,
    in the methods that find them. undrained says that it has the strength of a soil that does not
    drain, and pore is then 0."""
    side_normal: float
    side_shear: float
    thrust: float
    undrained: bool

class ResultSlope_pull(TypedDict):
    """Anchor that crosses the slip surface: the force that it can give there, N/m, not divided by
    the factor of safety; what limits it, its tendon, the bond beyond the surface, or its head
    with the bond before it; and its length beyond, m."""
    anchor: str
    force: float
    limit: Literal['tendon', 'pullout', 'head']
    beyond: float

class ResultSlope_solutionRequired(TypedDict):
    state: str
    method: Literal['fellenius', 'bishop', 'janbu', 'spencer', 'morgenstern_price']
    kind: Literal['given', 'critical', 'refined']

class ResultSlope_solution(ResultSlope_solutionRequired, total=False):
    """Factor of safety by a method in a state. kind tells a surface of the input from the critical
    circle of the search and from a refined polyline; surface is the ID of the first, or of that
    which was refined. Without factor, reason says why. side_ratio scales the side forces, and
    correction is the factor of Janbu, which factor does not have. ends are the upper end and the
    toe, and depth the greatest vertical one, m. evaluated counts the surfaces tried. at_limit
    says that the toe or the crest ended at a limit of its range: widen it. critical_coefficient
    is the horizontal seismic one that brings the factor to 1."""
    surface: str
    factor: float
    stages: ResultSlope_stages
    reason: str
    side_ratio: float
    correction: float
    ends: list[list[float]]
    depth: float
    center: list[float]
    radius: float
    points: list[list[float]]
    evaluated: int
    at_limit: list[bool]
    doubts: list[ResultSlope_doubt]
    critical_coefficient: float
    displacements: list[ResultSlope_displacement]
    slices: list[ResultSlope_slice]
    anchors: list[ResultSlope_pull]

class ResultSlope_lowestRequired(TypedDict):
    method: Literal['fellenius', 'bishop', 'janbu', 'spencer', 'morgenstern_price']
    state: str
    kind: Literal['given', 'critical', 'refined']
    factor: float

class ResultSlope_lowest(ResultSlope_lowestRequired, total=False):
    """Lowest factor of a method, and where. It may have doubts."""
    surface: str

class ResultSlope_stateRequired(TypedDict):
    method: Literal['fellenius', 'bishop', 'janbu', 'spencer', 'morgenstern_price']
    state: str
    kind: Literal['given', 'critical', 'refined']
    factor: float
    required_factor: float
    utilization: float

class ResultSlope_state(ResultSlope_stateRequired, total=False):
    """Lowest factor of a method in a state with required_factor, and where. utilization is the one
    required over it. It may have doubts."""
    surface: str

class ResultSlope_stages(TypedDict):
    """First two stages of a rapid drawdown: factor of safety of the ground when it consolidated, and
    that with undrained strengths. The factor of the solution is the third, with the drained
    strength where it is lower."""
    before: float
    undrained: float

class ResultSlopeRequired(TypedDict):
    slope: str
    solutions: list[ResultSlope_solution]
    lowest: list[ResultSlope_lowest]

class ResultSlope(ResultSlopeRequired, total=False):
    """Slope of slopes, by states, then surfaces, then methods. states has the lowest factor of each
    method in the states with required_factor."""
    states: list[ResultSlope_state]

class ResultInfinite_slopeRequired(TypedDict):
    slope: str
    factor: float
    critical_coefficient: float

class ResultInfinite_slope(ResultInfinite_slopeRequired, total=False):
    """Long slope: factor of safety, and horizontal seismic coefficient that brings it to 1, negative
    if it fails without earthquake."""
    displacements: list[ResultSlope_displacement]

class ResultLiquefaction_layerRequired(TypedDict):
    layer: str
    state: Literal['sand', 'too_dense', 'clay', 'above_water', 'excluded']

class ResultLiquefaction_layer(ResultLiquefaction_layerRequired, total=False):
    """Only a sand has resistance, the cyclic resistance ratio with both factors in it, and factor,
    its ratio to stress_ratio. too_dense lies beyond the end of the curve. clay is what the cone
    finds; it may soften, which is not checked. normalized is the measurement at 100 kPa and
    clean_sand that of the equivalent clean sand: blows, tip over 100 kPa, or m/s, in every system
    of units. shear_strain is absent where the relation gives no bound."""
    depth: float
    total_stress: float
    effective_stress: float
    reduction: float
    stress_ratio: float
    normalized: float
    clean_sand: float
    magnitude_factor: float
    overburden_factor: float
    resistance: float
    factor: float
    shear_strain: float
    volume_strain: float

class ResultLiquefaction_result(TypedDict):
    """Index of Iwasaki, from 0 to 100, and settlement as the pore water drains, m."""
    earthquake: str
    correlation: Literal['youd_spt', 'youd_cpt', 'andrus_stokoe', 'boulanger_idriss_spt', 'boulanger_idriss_cpt']
    layers: list[ResultLiquefaction_layer]
    potential_index: float
    settlement: float

class ResultLiquefaction_profile_lowest(TypedDict):
    correlation: Literal['youd_spt', 'youd_cpt', 'andrus_stokoe', 'boulanger_idriss_spt', 'boulanger_idriss_cpt']
    earthquake: str
    layer: str
    factor: float

class ResultLiquefaction_profile(TypedDict):
    """Profile of liquefaction, by earthquakes and then correlations. lowest has the lowest factor of
    each correlation, if some layer has one."""
    profile: str
    results: list[ResultLiquefaction_result]
    lowest: list[ResultLiquefaction_profile_lowest]

class ResultWall_section(TypedDict):
    """Forces of an embedded wall at a depth, m, N/m and N·m/m, just below a support: shear is the
    sum of the forces above, positive toward the excavation, and moment is positive with tension
    on the retained side."""
    depth: float
    shear: float
    moment: float

class ResultSheet_wall_equilibrium_pressure(TypedDict):
    top: float
    bottom: float
    at_top: float
    at_bottom: float

class ResultSheet_wall_equilibriumRequired(TypedDict):
    state: str
    method: Literal['cantilever', 'cantilever_blum', 'free_earth', 'fixed_earth']

class ResultSheet_wall_equilibrium(ResultSheet_wall_equilibriumRequired, total=False):
    """Least wall that balances: depth of its toe and embedment under the excavation, m, force of the
    support, N/m, toward the retained ground, and toe_force, that of the ground under the toe in
    cantilever_blum and fixed_earth. pressure is the net one, Pa, linear between two depths.
    Without them, reason says why."""
    toe: float
    embedment: float
    support_force: float
    toe_force: float
    largest_moment: ResultWall_section
    largest_shear: ResultWall_section
    stations: list[ResultWall_section]
    pressure: list[ResultSheet_wall_equilibrium_pressure]
    reason: str

class ResultSheet_wall_governingRequired(TypedDict):
    method: Literal['cantilever', 'cantilever_blum', 'free_earth', 'fixed_earth']
    embedment: float
    embedment_state: str
    moment: float
    moment_state: str
    shear: float
    shear_state: str

class ResultSheet_wall_governing(ResultSheet_wall_governingRequired, total=False):
    """Largest values of a method among the states, each with its state."""
    support_force: float
    support_state: str

class ResultWall_point(TypedDict):
    """Point of a staged wall: deflection toward the excavation, m, and forces as in wall_section."""
    depth: float
    deflection: float
    shear: float
    moment: float

class ResultSheet_wall_stage_supports(TypedDict):
    support: str
    force: float

class ResultSheet_wall_stage_soil(TypedDict):
    depth: float
    behind: float
    front: float

class ResultSheet_wall_stageRequired(TypedDict):
    stage: str
    points: list[ResultWall_point]
    passive_used: float
    supports: list[ResultSheet_wall_stage_supports]

class ResultSheet_wall_stage(ResultSheet_wall_stageRequired, total=False):
    """End of a stage: the wall from top to toe, the force of each support in place, N/m, and the
    force of the soil in front over its passive limit, near 1 without margin. soil is the pressure
    of the soil at both sides, Pa, effective where it drains."""
    soil: list[ResultSheet_wall_stage_soil]

class ResultSheet_wall_peaks_supportsRequired(TypedDict):
    support: str
    stage: str
    force: float

class ResultSheet_wall_peaks_supports(ResultSheet_wall_peaks_supportsRequired, total=False):
    utilization: float

class ResultSheet_wall_peaks(TypedDict):
    """Largest values among the stages, each with its stage and depth. utilization is over the
    strength of the support, if it has one."""
    deflection: float
    deflection_stage: str
    deflection_depth: float
    moment: float
    moment_stage: str
    moment_depth: float
    shear: float
    shear_stage: str
    shear_depth: float
    passive_used: float
    passive_stage: str
    supports: list[ResultSheet_wall_peaks_supports]

class ResultSheet_wallRequired(TypedDict):
    wall: str

class ResultSheet_wall(ResultSheet_wallRequired, total=False):
    """Wall of sheetWalls, per metre. reason says why staged has no stages: the ground or the
    supports do not hold it."""
    equilibrium: list[ResultSheet_wall_equilibrium]
    governing: list[ResultSheet_wall_governing]
    stages: list[ResultSheet_wall_stage]
    peaks: ResultSheet_wall_peaks
    reason: str

class ResultExcavation_bottomRequired(TypedDict):
    bottom: str
    bearing_factor: float
    bjerrum_eide: float

class ResultExcavation_bottom(ResultExcavation_bottomRequired, total=False):
    """Factors of safety of the bottom against heave, with the bearing factor of Skempton in that of
    Bjerrum and Eide and 5.7 in that of Terzaghi, which is absent if the ground beside holds by
    itself."""
    terzaghi: float

class ResultExcavation_piping(TypedDict):
    """Critical gradient over that at the surface next to the wall, and weight of the prism of
    Terzaghi over the push of the water under it."""
    piping: str
    exit_factor: float
    prism_factor: float

class ResultAnchor_length(TypedDict):
    """Least free length for the bond to start behind the wedge, m, without margin."""
    anchor: str
    free_length: float

class ResultSite_layer(TypedDict):
    """Largest shear strain and stress in the middle of a layer, Pa, the modulus, Pa, and the damping
    that go with it, and the largest acceleration at its top, m/s²."""
    layer: str
    strain: float
    stress: float
    modulus: float
    damping: float
    acceleration: float

class ResultSite_motionRequired(TypedDict):
    record: str

class ResultSite_motion(ResultSite_motionRequired, total=False):
    """Column under a record: largest acceleration of the surface and of the top of the rock under
    the soil, m/s², one amplification per frequency, and the history of the surface, with the step
    of the record. Without them, reason says why."""
    surface_acceleration: float
    rock_acceleration: float
    iterations: int
    layers: list[ResultSite_layer]
    amplification: list[float]
    accelerations: list[float]
    reason: str

class ResultSpectrum_point(TypedDict):
    """Greatest responses of an oscillator, without sign: relative displacement, m, and velocity,
    m/s, absolute acceleration, m/s², and the pseudo-acceleration, ω² times the displacement,
    which responseSpectrum takes."""
    period: float
    displacement: float
    velocity: float
    acceleration: float
    pseudo_acceleration: float

class ResultRecord_spectrum(TypedDict):
    """Response spectrum of a record with a damping ratio, one point per period and in their order."""
    record: str
    damping: float
    points: list[ResultSpectrum_point]

class ResultSoil_test_valueRequired(TypedDict):
    quantity: Literal['water_content', 'specific_gravity', 'void_ratio', 'saturation', 'unit_weight', 'dry_unit_weight', 'porosity', 'saturated_unit_weight', 'relative_density', 'liquid_limit', 'plastic_limit', 'plasticity_index', 'liquidity_index', 'gravel', 'sand', 'fines', 'uniformity', 'curvature', 'blows', 'n60', 'n1_60', 'n1_60_clean_sand', 'tip', 'sleeve', 'pore', 'total_tip', 'normalized_tip', 'friction_ratio', 'stress_exponent', 'behaviour_index', 'pore_ratio', 'shear_wave_velocity', 'shear_modulus', 'young_modulus', 'constrained_modulus', 'undrained_strength', 'friction_angle', 'cohesion', 'strength_fit', 'preconsolidation', 'compression_index', 'compression_fit', 'recompression_index', 'recompression_fit', 'swelling_index', 'swelling_fit']
    value: float
    dimension: Literal['ratio', 'angle', 'stress', 'unit_weight', 'velocity']
    origin: Literal['measured', 'assumed', 'calculated', 'fitted', 'estimated']

class ResultSoil_test_value(ResultSoil_test_valueRequired, total=False):
    """Value of a test, in SI, an angle in rad. origin: measured and assumed are data, calculated
    follows from them, fitted is a line of least squares, and estimated comes from a correlation.
    Then range says where that one has data, and in_range whether this value is there, if its
    source gives limits. The fits are coefficients of determination."""
    correlation: str
    range: str
    in_range: bool

class ResultSoil_test_unified(TypedDict):
    symbol: str
    name: str

class ResultSoil_test_aashto(TypedDict):
    group: str
    index: int

class ResultSoil_testRequired(TypedDict):
    id: str
    kind: Literal['sample', 'blow_count', 'cone', 'shear_wave', 'oedometer', 'shear_strength']
    values: list[ResultSoil_test_value]

class ResultSoil_test(ResultSoil_testRequired, total=False):
    """Test of soilTests. behaviour is what the index of a cone says, not a sample. unified and
    aashto are the groups of a sample with sieves."""
    behaviour: Literal['gravelly_sand', 'sand', 'sand_mixture', 'silt_mixture', 'clay', 'organic']
    unified: ResultSoil_test_unified
    aashto: ResultSoil_test_aashto

class ResultImproved_layer(TypedDict):
    """Layer with stone columns: n0, n1, fd, and n2 of Priebe, the stress on the column over that on
    the soil, and share, the part of the load on the columns, that gives the friction angle, rad,
    and the cohesion of both as one soil."""
    basic: float
    compressible: float
    depth_factor: float
    factor: float
    stress_ratio: float
    share: float
    friction_angle: float
    cohesion: float
    settlement: float
    untreated: float

class ResultColumn_bulging(TypedDict):
    """Largest stresses on the columns, on the soil, and their mean, and the index of the layer where
    the columns bulge."""
    column: float
    soil: float
    load: float
    layer: int

class ResultStone_columnsRequired(TypedDict):
    id: str
    area_ratio: float
    settlement: float
    untreated: float
    layers: list[ResultImproved_layer]

class ResultStone_columns(ResultStone_columnsRequired, total=False):
    """Ground with a grid of stone columns. untreated is the settlement without them."""
    bulging: ResultColumn_bulging

class ResultInclusion_station(TypedDict):
    """Cell at a depth from the heads, negative in the platform: settlements of the inclusion, or of
    the platform over it, and of the soil, compression of the first, and vertical stress that the
    load adds to the soil."""
    depth: float
    inclusion: float
    soil: float
    force: float
    stress: float

class ResultRigid_inclusionsRequired(TypedDict):
    id: str
    area_ratio: float
    settlement: float
    untreated: float
    head: float
    soil: float
    head_stress: float
    head_limit: float
    efficacy: float
    largest_force: float
    largest_stress: float
    resistance: float
    toe_stress: float
    stations: list[ResultInclusion_station]

class ResultRigid_inclusions(ResultRigid_inclusionsRequired, total=False):
    """Cell of rigid inclusions in equilibrium. settlement is that of the top of the platform,
    untreated that without inclusions, and head and soil those at the heads. head_limit is the
    largest stress that the platform can give to a head, by Prandtl. efficacy is the part of the
    load on the head. neutral_plane, if any, is the depth where the soil stops hanging from the
    inclusion, and resistance the friction under it and the toe, at their limits."""
    neutral_plane: float

class ResultGround_spring(TypedDict):
    """Stiffness of the ground, N/m or N·m/rad, radiation, the part of critical damping that the
    waves take away, and dashpot, N·s/m or N·m·s/rad, with that and the damping of the ground."""
    dof: Literal['Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']
    stiffness: float
    radiation: float
    dashpot: float

class ResultImpedance(TypedDict):
    """Ground under a footing at a frequency, 1/s. reduced_frequency is 2π·frequency·B/Vs, with B
    half of the short side."""
    frequency: float
    reduced_frequency: float
    springs: list[ResultGround_spring]

class ResultCoupled_structure(TypedDict):
    """Structure on its ground: period, s, that over the one with a fixed base, damping of both
    together, and foundation_damping, the part of it that the ground gives. ground is that at the
    period."""
    id: str
    period: float
    lengthening: float
    damping: float
    foundation_damping: float
    ground: ResultImpedance

class ResultSoil_structure(TypedDict):
    """Footing of soilStructure, with its frequencies and its structures in their order."""
    id: str
    impedances: list[ResultImpedance]
    structures: list[ResultCoupled_structure]

class ResultSite_column_largest(TypedDict):
    record: str
    surface_acceleration: float

class ResultSite_columnRequired(TypedDict):
    column: str
    records: list[ResultSite_motion]

class ResultSite_column(ResultSite_columnRequired, total=False):
    """Column of siteResponse. largest is the record that shakes the surface most."""
    largest: ResultSite_column_largest

ResultPile_useRequired = TypedDict("ResultPile_useRequired", {
    "from": "str",
    "demand": "float",
})

class ResultPile_use(ResultPile_useRequired, total=False):
    """Largest demand, N, with its load. Without resistance there is no utilization; up to 1 it
    resists."""
    resisted: float
    utilization: float

class ResultPile_capacity_friction(TypedDict):
    """Unit friction, Pa, in a straight line between two depths, m."""
    depths: list[float]
    resistance: list[float]

class ResultPile_capacityRequired(TypedDict):
    capacity: str
    shaft: float
    toe: float
    weight: float
    compression: float
    friction: list[ResultPile_capacity_friction]

class ResultPile_capacity(ResultPile_capacityRequired, total=False):
    """Capacity of a pile, N. shaft, shaft_in_tension, toe, and weight are without factors;
    compression and tension, the largest loads on the head, with them. A layer without
    tension_ratio leaves out those in tension."""
    shaft_in_tension: float
    tension: float
    in_compression: ResultPile_use
    in_tension: ResultPile_use

ResultPile_neutral_planeRequired = TypedDict("ResultPile_neutral_planeRequired", {
    "from": "str",
})

class ResultPile_neutral_plane(ResultPile_neutral_planeRequired, total=False):
    """Neutral plane, m, and forces of the pile, N. failure says why there is none."""
    failure: str
    depth: float
    drag_force: float
    largest_force: float
    toe_force: float

class ResultPile_settlement_stations(TypedDict):
    """Force, N, positive when it presses, settlement, m, and friction, Pa, positive when it holds
    the pile."""
    depth: float
    force: float
    settlement: float
    friction: float

ResultPile_settlementRequired = TypedDict("ResultPile_settlementRequired", {
    "from": "str",
})

class ResultPile_settlement(ResultPile_settlementRequired, total=False):
    """Pile under an axial load. neutral_plane is where the ground stops hanging from it. failure
    says why the ground does not hold the load, and then there is nothing else."""
    failure: str
    settlement: float
    toe_load: float
    toe_settlement: float
    largest_force: float
    largest_force_depth: float
    neutral_plane: float
    stations: list[ResultPile_settlement_stations]

class ResultPile_lateral_stations(TypedDict):
    """ground is the force of the ground on the pile, N/m."""
    depth: float
    displacement: float
    slope: float
    moment: float
    shear: float
    ground: float

ResultPile_lateralRequired = TypedDict("ResultPile_lateralRequired", {
    "from": "str",
})

class ResultPile_lateral(ResultPile_lateralRequired, total=False):
    """Pile under a lateral load: displacement, m, and slope of its head, and largest moment, N·m,
    and shear, N. Moments are positive as that of a positive lateral force above the head.
    beyond_curves says that the ground passed the last point of a curve, whose resistance it
    keeps. failure says why the ground does not hold the load, and then there is nothing else."""
    failure: str
    displacement: float
    slope: float
    head_moment: float
    moment: float
    moment_depth: float
    shear: float
    shear_depth: float
    beyond_curves: bool
    stations: list[ResultPile_lateral_stations]

ResultPile_broms = TypedDict("ResultPile_broms", {
    "from": "str",
    "demand": "float",
    "resisted": "float",
    "utilization": "float",
    "failure_mode": "Literal['short', 'intermediate', 'long']",
    "moment": "float",
    "moment_depth": "float",
    "head_moment": "float",
})

ResultPile_buckling_loads = TypedDict("ResultPile_buckling_loads", {
    "from": "str",
    "ratio": "float",
})

class ResultPile_bucklingRequired(TypedDict):
    critical_load: float
    effective_length: float
    loads: list[ResultPile_buckling_loads]

class ResultPile_buckling(ResultPile_bucklingRequired, total=False):
    """Buckling of a perfect elastic pile, without any factor: critical load, N, length of the pinned
    column with the same one, m, and that length over the radius of gyration, if the pile has
    area."""
    slenderness: float

class ResultPile_settlement_curve(TypedDict):
    """Point of the load-settlement curve, N and m."""
    load: float
    settlement: float
    toe_load: float
    toe_settlement: float

class ResultPileRequired(TypedDict):
    pile: str

class ResultPile(ResultPileRequired, total=False):
    """Pile alone. Depths are from the ground surface. Lists follow the order of the loads, and broms
    has the worst one."""
    capacities: list[ResultPile_capacity]
    neutral_planes: list[ResultPile_neutral_plane]
    settlements: list[ResultPile_settlement]
    settlement_curve: list[ResultPile_settlement_curve]
    lateral: list[ResultPile_lateral]
    broms: ResultPile_broms
    buckling: ResultPile_buckling

class ResultPile_force(TypedDict):
    """Head of a pile under one load, N, N·m, and m: axial and settlement along the pile, positive
    when it presses, and the others in its planes 1 and 2. separated says that the cap came off
    it."""
    pile: str
    axial: float
    settlement: float
    displacement: list[float]
    shear: list[float]
    moment: list[float]
    torsion: float
    separated: bool

class ResultPile_group_stateRequired(TypedDict):
    load: str
    force: list[float]
    moment: list[float]

class ResultPile_group_state(ResultPile_group_stateRequired, total=False):
    """Group under one load: everything on the cap about the origin, with its weight, and the
    movement of the cap there. failure says why there is no equilibrium, and then there is nothing
    else."""
    displacement: list[float]
    rotation: list[float]
    piles: list[ResultPile_force]
    failure: str

ResultPile_extremes_momentRequired = TypedDict("ResultPile_extremes_momentRequired", {
    "from": "str",
    "demand": "float",
})

class ResultPile_extremes_moment(ResultPile_extremes_momentRequired, total=False):
    """N·m. distance, m, is from the head down the pile; without it the moment is that of the head,
    because the stiffness came as numbers."""
    distance: float

class ResultPile_extremesRequired(TypedDict):
    pile: str

class ResultPile_extremes(ResultPile_extremesRequired, total=False):
    """Largest forces of a pile of the group, each with the load that governs. shear, at the head,
    and moment join both planes."""
    compression: ResultPile_use
    tension: ResultPile_use
    shear: ResultPile_use
    # N·m. distance, m, is from the head down the pile; without it the moment is that of the head,
    # because the stiffness came as numbers.
    moment: ResultPile_extremes_moment

ResultCap_force = TypedDict("ResultCap_force", {
    "from": "str",
    "moment": "float",
    "shear": "float",
    "axial": "float",
})

class ResultCap_sectionRequired(TypedDict):
    section: str

class ResultCap_section(ResultCap_sectionRequired, total=False):
    """Vertical section of a cap, m wide, with the loads of the largest moment that pulls at the
    bottom and at the top, and of the largest shear."""
    width: float
    bottom: ResultCap_force
    top: ResultCap_force
    shear: ResultCap_force

ResultCap_punching_force = TypedDict("ResultCap_punching_force", {
    "from": "str",
    "force": "float",
    "moment": "list[float]",
})

class ResultCap_punchingRequired(TypedDict):
    punching: str
    outline: list[list[float]]

class ResultCap_punching(ResultCap_punchingRequired, total=False):
    """Control perimeter, with the loads of the largest force and of the largest moment."""
    force: ResultCap_punching_force
    moment: ResultCap_punching_force

ResultCap_strut = TypedDict("ResultCap_strut", {
    "pile": "str",
    "from": "str",
    "force": "float",
    "angle": "float",
    "top": "list[float]",
})

ResultCap_tie = TypedDict("ResultCap_tie", {
    "piles": "list[str]",
    "from": "str",
    "force": "float",
})

ResultPile_block_settlement = TypedDict("ResultPile_block_settlement", {
    "from": "str",
    "load": "float",
    "settlement": "float",
})

class ResultPile_block(TypedDict, total=False):
    """Group as a block: what the sum of the piles and the block hold, N, with their factors, and the
    largest vertical load against the least of both, also if the piles do not hold it."""
    piles: float
    block: float
    in_compression: ResultPile_use
    # Largest settlement, m, with its vertical load, N.
    settlement: ResultPile_block_settlement

class ResultPile_concreteRequired(TypedDict):
    pile: str
    section: str

class ResultPile_concrete(ResultPile_concreteRequired, total=False):
    """Section of a pile compared all along it, and where each value is largest. position goes from 0
    at the head to 1 at the toe."""
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    wall_stress: ResultMember_wall
    crack_width: ResultMember_crack
    plain: ResultMember_shear
    chosen: ResultChosen_options

class ResultCap_cutRequired(TypedDict):
    cut: str
    section: str
    bending: list[ResultRetaining_bending]

class ResultCap_cut(ResultCap_cutRequired, total=False):
    """Section of the cap compared per metre, each value in the load where it is worst."""
    shear: ResultRetaining_shear
    concrete_stress: ResultRetaining_stress
    steel_stress: ResultRetaining_stress
    crack_width: ResultRetaining_crack
    chosen: ResultChosen_options

ResultCap_perimeterRequired = TypedDict("ResultCap_perimeterRequired", {
    "distance": "float",
    "length": "float",
    "from": "str",
    "shear": "float",
    "moments": "list[float]",
    "stress": "float",
    "point": "list[float]",
    "resisted": "float",
    "utilization": "float",
})

class ResultCap_perimeter(ResultCap_perimeterRequired, total=False):
    """Shear stress, Pa, on a perimeter around a column or a pile, in the load that loads it most.
    shear, N, is positive upward, and moments, N·m, act about x and y at the center; what the
    piles and the weight take inside is already off. point is from the center."""
    column: str
    pile: str

ResultCap_tie_use = TypedDict("ResultCap_tie_use", {
    "piles": "list[str]",
    "from": "str",
    "demand": "float",
    "resisted": "float",
    "utilization": "float",
})

ResultCap_stressRequired = TypedDict("ResultCap_stressRequired", {
    "from": "str",
    "resisted": "float",
})

class ResultCap_stress(ResultCap_stressRequired, total=False):
    """Largest compression of the strut of a pile, at its worst end, or of the node of a pile or of
    the column, Pa. Without demand, the resultant of the piles leaves the column, and nothing
    resists it."""
    pile: str
    column: str
    end: Literal['pile', 'column']
    demand: float
    utilization: float

class ResultGroup_concrete(TypedDict, total=False):
    """Concrete of a group, up to a utilization of 1 it resists. anchorages compares the ties with
    what their anchorage holds. unstable names the loads that nothing holds, which are not
    compared."""
    piles: list[ResultPile_concrete]
    cuts: list[ResultCap_cut]
    punching: list[ResultCap_perimeter]
    ties: list[ResultCap_tie_use]
    anchorages: list[ResultCap_tie_use]
    struts: list[ResultCap_stress]
    nodes: list[ResultCap_stress]
    unstable: list[str]

ResultPile_group_struts_failures = TypedDict("ResultPile_group_struts_failures", {
    "from": "str",
    "failure": "str",
})

class ResultPile_groupRequired(TypedDict):
    group: str
    loads: list[ResultPile_group_state]
    piles: list[ResultPile_extremes]

class ResultPile_group(ResultPile_groupRequired, total=False):
    """Group of piles: each load, and then the largest forces of each pile and of the cap among the
    loads in equilibrium. Under a structure, a case of a spectrum is not in loads, because its
    forces do not act together. struts_failures has the loads that a truss of struts from the
    column cannot carry."""
    sections: list[ResultCap_section]
    punching: list[ResultCap_punching]
    struts: list[ResultCap_strut]
    ties: list[ResultCap_tie]
    struts_failures: list[ResultPile_group_struts_failures]
    block: ResultPile_block
    concrete: ResultGroup_concrete

class ResultWave_rows(TypedDict):
    """One row per frequency. The value in time is amplitude times cos(2π f t + phase), phase in rad."""
    amplitude: list[list[float]]
    phase: list[list[float]]

class ResultWave_node(TypedDict):
    """Displacements relative to the ground, m and rad; absolute accelerations, m/s² and rad/s²; and
    elastic reactions, N and N·m."""
    id: ResultId
    displacements: ResultWave_rows
    accelerations: ResultWave_rows
    reactions: ResultWave_rows

class ResultWave_member(TypedDict):
    id: ResultId
    end_forces_local: ResultWave_rows

class ResultWave_damperRequired(TypedDict):
    id: str
    amplitude: list[float]
    phase: list[float]

class ResultWave_damper(ResultWave_damperRequired, total=False):
    """Force of a damper at each frequency, N, positive in tension; with rotation true, moment, N·m."""
    rotation: bool

class ResultHarmonic_peak(TypedDict):
    """Frequency, Hz, of the greatest force on the ground along a global direction. case has every
    response at that instant of the cycle, and opposite half a cycle later; the values of each one
    act together."""
    case: str
    opposite: str
    frequency: float
    direction: list[float]

class ResultHarmonic_result(TypedDict):
    """Steady vibration at frequencies, Hz, without static_loads. natural_frequencies are those of
    the modes, none in the direct solution. base_force is the elastic force on the ground, global
    X, Y, Z, N; the dampers that reach it add theirs. cases has maximum and minimum, static_loads
    plus and minus the greatest amplitude of each value over the frequencies, which do not act
    together, and the two cases of each of peaks."""
    frequencies: list[float]
    natural_frequencies: list[float]
    base_force: ResultWave_rows
    peaks: list[ResultHarmonic_peak]
    nodes: list[ResultWave_node]
    members: list[ResultWave_member]
    dampers: list[ResultWave_damper]

class ResultRitz_error(TypedDict):
    """Greatest difference in time between the response and one with reference vectors, over the
    greatest value: displacements of any mass over the greatest of all and of each node of
    history_nodes over its own, absolute accelerations in the same way along the axes that have
    mass, and base_shear along X and Y over the greatest of both and along Z over the greatest of
    all. It is an estimate, not a bound. settled is false if reference vectors are not enough to
    measure it; then it can be greater. API-W-RITZ-VECTORS warns of that, and of an error above
    ritz_tolerance, or above 0.05 with ritz_vectors."""
    displacements: float
    accelerations: float
    base_shear: float
    reference: int
    settled: bool

class ResultState_histories(TypedDict):
    """States in time, by columns with one value per instant of index, whose time is index times
    time_step."""
    index: list[int]
    hinges: list[ResultHinge_history]
    isolators: list[ResultIsolator_history]
    stories: list[ResultStory_history]

class ResultHinge_historyRequired(TypedDict):
    member: ResultId
    end: Literal['i', 'j']
    plastic_rotation: list[list[float]]
    moment: list[list[float]]
    axial_force: list[float]
    traveled: list[float]
    usage: list[float]

class ResultHinge_history(ResultHinge_historyRequired, total=False):
    """Hinge at an end of a member, with the values, units, and signs of hinge_state. first_turn is
    the first instant, as in index but written or not, where it has turned; it is missing if it
    never does."""
    first_turn: int

class ResultIsolator_history(TypedDict):
    """Isolator, with the values, units, and signs of isolator_state."""
    id: ResultId
    displacement: list[list[float]]
    force: list[list[float]]
    axial_force: list[float]
    elongation: list[float]

class ResultStory_historyRequired(TypedDict):
    id: str

class ResultStory_history(ResultStory_historyRequired, total=False):
    """Drift along X and Y of the vertical line where its size is greatest in each instant, with its
    sign, without units; neither without lines."""
    drift_x: list[float]
    drift_y: list[float]

class ResultGroup_energy(TypedDict):
    """Energy of a group in each step since t = 0, J: work of its elements, recoverable or not, which
    is part of strain, and that spent by its dampers and by part_damping in its parts, which is
    part of damped. The rest of both is of what has no group; rayleigh and the damping of modes
    are always there."""
    id: str
    work: list[float]
    damped: list[float]

class ResultDamper_historyRequired(TypedDict):
    id: str
    forces: list[float]

class ResultDamper_history(ResultDamper_historyRequired, total=False):
    """Force of a damper in each step, N, positive in tension. With rotation true it is a moment
    about its direction, N·m, positive when the second node, or the ground, turns faster than the
    first one."""
    rotation: bool

class ResultRandom_axes(TypedDict):
    """RMS, mean frequency, Hz, and greatest value expected in the duration, along X, Y, and Z, N."""
    rms: list[float]
    frequency: list[float]
    peak: list[float]

class ResultRandom_motion(TypedDict):
    """RMS, mean frequency, Hz, and greatest value expected in the duration, m/s² and rad/s²."""
    rms: list[float]
    frequency: list[float]
    peak: list[float]

class ResultRandom_node(TypedDict):
    """Absolute accelerations, with acceleration_weight."""
    id: ResultId
    accelerations: ResultRandom_motion

class ResultRandom_vibration_result(TypedDict):
    """Random vibration. base_force is the elastic force on the ground without the mean one. cases
    has rms, the RMS of every value without sign, and maximum and minimum, the extremes expected
    in duration, s, around static_loads and the mean wind, each one with its own peak factor. The
    values of a case do not act together."""
    natural_frequencies: list[float]
    damping_ratios: list[float]
    duration: float
    base_force: ResultRandom_axes
    nodes: list[ResultRandom_node]

class ResultInfluence_line(TypedDict):
    """Value of a control, named by component, for a force of 1 N at each position."""
    control: str
    component: Literal['N', 'Vy', 'Vz', 'T', 'My', 'Mz', 'Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']
    values: list[float]

class ResultCrossing_extreme(TypedDict):
    """Extreme of a control, N, N·m, m, or rad, with the place of the first force, m from the start
    of the line. case has every value at that step; they act together."""
    case: str
    value: float
    front: float

class ResultCrossing_control(TypedDict):
    control: str
    maximum: ResultCrossing_extreme
    minimum: ResultCrossing_extreme

class ResultMoving_crossing_resultRequired(TypedDict):
    id: str
    fronts: list[float]
    controls: list[ResultCrossing_control]
    nodes: list[ResultNode_history]

class ResultMoving_crossing_result(ResultMoving_crossing_resultRequired, total=False):
    """fronts are the places of the first force at each step, m from the start of the line, and in
    the last one of a static crossing the train has left; with a speed, m/s, the steps are
    time_step apart, s. nodes have their motion at each step, without velocities and accelerations
    in a static crossing."""
    speed: float
    time_step: float

class ResultMoving_loads_result(TypedDict):
    """Trains along a line. positions of the unit force, m from the start of the line, and periods,
    s, of the modes, none without dynamic. influence lines leave static_loads out, and everything
    else includes them. cases has ID:maximum and ID:minimum for each crossing, the extremes of
    each value, which do not act together, and those of its controls."""
    positions: list[float]
    periods: list[float]
    influence: list[ResultInfluence_line]
    crossings: list[ResultMoving_crossing_result]

class ResultFootfall_motion(TypedDict):
    peak: ResultVector6
    rms: ResultVector6

class ResultFootfall_paceRequired(TypedDict):
    pace: float
    rms: ResultVector6
    peak: ResultVector6
    harmonics: ResultWave_rows

class ResultFootfall_pace(ResultFootfall_paceRequired, total=False):
    """Accelerations of a node at a pace, steps per second: steady ones, with one row per harmonic,
    and those from rest, with their greatest running RMS, m/s² and rad/s²."""
    from_rest: ResultFootfall_motion

class ResultFootfall_nodeRequired(TypedDict):
    id: ResultId
    paces: list[ResultFootfall_pace]

class ResultFootfall_node(ResultFootfall_nodeRequired, total=False):
    # Velocity after one step, m/s and rad/s.
    impulse: ResultFootfall_motion

class ResultFootfall_worst(TypedDict):
    """Greatest RMS of the translations, m/s²: that from rest if there is a walk, and the steady one
    without it."""
    node: ResultId
    dof: ResultDof
    pace: float
    rms: float

class ResultFootfall_result(TypedDict):
    """Vibration by people at the nodes requested, and the worst of all. It has no cases."""
    natural_frequencies: list[float]
    worst: ResultFootfall_worst | None
    nodes: list[ResultFootfall_node]

class ResultRaft_shell(TypedDict):
    id: ResultId
    # Of the ground on the shell, Pa; 0 where it lifts.
    pressure: float
    # Mean of the shell, m, positive down.
    settlement: float
    # Between ground and shell where it lifts, m.
    gap: float
    # Pressure over settlement, N/m³: the modulus of subgrade reaction of this shell in this
    # combination.
    modulus: float

class ResultRaft_pressure(TypedDict):
    """Greatest pressure, Pa."""
    shell: ResultId
    pressure: float

class ResultRaft_settlement(TypedDict):
    """Greatest settlement, m."""
    shell: ResultId
    settlement: float

class ResultRaft_result(TypedDict):
    """Slabs of raft on their layered ground, in one combination. The results of several combinations
    cannot be added."""
    # Force of the ground on the slab, global axes, N.
    force: list[float]
    # Part of the base that presses the ground: below 1, the slab lifts.
    contact: float
    iterations: int
    max_pressure: ResultRaft_pressure
    max_settlement: ResultRaft_settlement
    # In the order of options.shells.
    shells: list[ResultRaft_shell]

class ResultSolid_mesh(TypedDict):
    """Nodes and cells that the blocks gave, in the order that every other list follows, counted from
    0; m."""
    nodes: list[list[float]]
    cells: list[list[int]]

class ResultSolid_flow_point(TypedDict):
    """Integration point: change of head per length, and velocity of Darcy, m/s."""
    cell: int
    position: list[float]
    gradient: list[float]
    velocity: list[float]

class ResultSolid_flow_discharges(TypedDict):
    place: str
    inflow: float

class ResultSolid_flow_largest_gradient(TypedDict):
    gradient: float
    cell: int
    position: list[float]

class ResultSolid_flowRequired(TypedDict):
    flow: str
    heads: list[float]
    pore_pressures: list[float]
    discharges: list[ResultSolid_flow_discharges]
    largest_gradient: ResultSolid_flow_largest_gradient

class ResultSolid_flow(ResultSolid_flowRequired, total=False):
    """Seepage: head, m, and pore pressure, Pa, at each node. inflow is the water that enters through
    each place with a head, and through each exit, m³/s, negative where it leaves; that of the
    whole ring in axisymmetric. A node in two places counts in both. largest_gradient is that of
    an integration point; next to a sharp corner it grows with a finer mesh. free_surface has its
    points on the sides of the cells, without order."""
    free_surface: list[list[float]]
    points: list[ResultSolid_flow_point]

class ResultSolid_heat_point(TypedDict):
    """Integration point: change of temperature per meter, K/m, and heat flux, W/m²."""
    cell: int
    position: list[float]
    gradient: list[float]
    flux: list[float]

class ResultSolid_heat_stateRequired(TypedDict):
    temperatures: list[float]

class ResultSolid_heat_state(ResultSolid_heat_stateRequired, total=False):
    """Temperature at each node, in the degrees of the input, at the end of an interval; without it,
    the steady one."""
    interval: str
    time: float
    points: list[ResultSolid_heat_point]

class ResultSolid_heat_run_largest(TypedDict):
    temperature: float
    node: int
    time: float

class ResultSolid_heat_runRequired(TypedDict):
    run: str
    states: list[ResultSolid_heat_state]

class ResultSolid_heat_run(ResultSolid_heat_runRequired, total=False):
    """Heat run. largest is the highest temperature of all its steps, with its node and time, s."""
    largest: ResultSolid_heat_run_largest

class ResultSolid_stress_peak(TypedDict):
    """Largest principal stress, Pa, positive, from the smooth stresses at the nodes."""
    stress: float
    node: int
    material: str

class ResultSolid_stress_point(TypedDict):
    """Integration point: effective stress, Pa, xx, yy, zz, xy, and in space also yz and zx, and
    accumulated plastic strain."""
    cell: int
    position: list[float]
    stress: list[float]
    plastic_strain: float

class ResultSolid_stage_reactions(TypedDict):
    place: str
    force: list[float]

class ResultSolid_stage_stresses(TypedDict):
    material: str
    nodes: list[int]
    stresses: list[list[float]]
    # The three principal stresses at each of nodes, from the largest to the smallest.
    principal: list[list[float]]

class ResultSolid_stageRequired(TypedDict):
    stage: str
    reached: float

class ResultSolid_stage(ResultSolid_stageRequired, total=False):
    """State at the end of a stage. reached is the part of its change of load that found equilibrium:
    under 1, the results are those of that load. With reason there are no results. reactions are
    the forces of the ground on each support, N, along its axes; a node in two of them counts in
    both, and total_reaction counts it once. stresses are the effective ones, Pa, tension
    positive, xx, yy, zz, xy, and in space also yz and zx, smooth at the nodes of each material.
    stress_error is their estimated error over the whole body, relative, and worst_cell, the cell
    with most of it. plastic_strains has the largest accumulated one of each cell, if some yields."""
    reason: str
    displacements: list[list[float]]
    reactions: list[ResultSolid_stage_reactions]
    total_reaction: list[float]
    stresses: list[ResultSolid_stage_stresses]
    stress_error: float
    worst_cell: int
    largest_tension: ResultSolid_stress_peak
    largest_compression: ResultSolid_stress_peak
    plastic_strains: list[float]
    points: list[ResultSolid_stress_point]

class ResultSolid_reduction_trials(TypedDict):
    factor: float
    reached: float
    largest_displacement: float

class ResultSolid_reductionRequired(TypedDict):
    stage: str
    factor: float
    trials: list[ResultSolid_reduction_trials]
    displacements: list[list[float]]
    plastic_strains: list[float]

class ResultSolid_reduction(ResultSolid_reductionRequired, total=False):
    """Safety factor of a stage: the largest one with equilibrium. collapse is the smallest one
    without it; if it is missing, the body still held at the largest factor asked for.
    displacements and the plastic strain of each cell are those with the strength over factor, and
    draw the mechanism."""
    collapse: float

class ResultSolids_result(TypedDict, total=False):
    """Results of solids. mesh appears when the engine made it from blocks."""
    mesh: ResultSolid_mesh
    seepage: list[ResultSolid_flow]
    heat: list[ResultSolid_heat_run]
    stages: list[ResultSolid_stage]
    strength_reductions: list[ResultSolid_reduction]

class ResultStaged_tendon_force(TypedDict):
    """Force of each chord of a tendon at the end of a stage, N."""
    id: str
    forces: list[float]

class ResultStaged_stageRequired(TypedDict):
    id: str
    time: float
    load: list[float]

class ResultStaged_stage(ResultStaged_stageRequired, total=False):
    """Stage: load is the sum [X, Y, Z] of what acts by then, N. change is what the stage changes,
    with the time since the one before."""
    tendons: list[ResultStaged_tendon_force]
    change: ResultCase

class ResultStaged_tendon(TypedDict):
    """Tendon cut into chords: the distance of both ends of each one along its line, m, the part that
    holds it, and its force just after stressing, N. elongation is that of the steel at the jacks,
    m, without the shortening of the structure."""
    id: str
    places: list[list[float]]
    parts: list[ResultId]
    stressed: list[float]
    elongation: float | None

class ResultStaged_level(TypedDict):
    """Node of a column, built in stage, m. before is how much the level below had gone down by then,
    and after how much this node goes down since it was built; differential is after less that of
    the reference column. raised is how much higher to build it, and longer how much longer to
    make the column under it, so that it ends at its design level."""
    node: ResultId
    stage: str
    before: float
    after: float
    differential: float
    raised: float
    longer: float

class ResultStaged_column(TypedDict):
    """Shortening of a column, from the lowest node up."""
    id: str
    levels: list[ResultStaged_level]

class ResultStaged_resultRequired(TypedDict):
    stages: list[ResultStaged_stage]

class ResultStaged_result(ResultStaged_resultRequired, total=False):
    """Results of stagedConstruction that are not of a case. cases has the accumulated state after
    each stage and combinations those of its options."""
    tendons: list[ResultStaged_tendon]
    columns: list[ResultStaged_column]

class ResultSection_part_stateRequired(TypedDict):
    id: str
    stress: list[float]

class ResultSection_part_state(ResultSection_part_stateRequired, total=False):
    """Part of a section at the end of a stage: its least and greatest stress, Pa, tension positive,
    and its strain at the origin, κy, and κz, 1/m, when the outline has none. Tendons without bond
    have no such strain."""
    initial: list[float]

class ResultSection_stage(TypedDict):
    """Stage of construction: strain at the origin, κy, and κz, 1/m, since the first one, and the
    parts with id that exist then."""
    id: str
    strains: list[float]
    parts: list[ResultSection_part_state]

class ResultBeam_peak(TypedDict):
    """Largest value with its sign, m, and its distance from the start, m."""
    at: float
    value: float

class ResultComposite_beam_partRequired(TypedDict):
    axial: float
    moment: float

class ResultComposite_beam_part(ResultComposite_beam_partRequired, total=False):
    """Axial force, N, tension positive, and moment about its own centroid, N·m. stress is that of
    both faces, Pa."""
    stress: list[float]

class ResultComposite_beam_stationRequired(TypedDict):
    at: float
    deflection: float
    moment: float
    lower: ResultComposite_beam_part

class ResultComposite_beam_station(ResultComposite_beam_stationRequired, total=False):
    """Deflection, m, positive up, and moment of the whole section, N·m, positive when it compresses
    the top. slip is the displacement of the upper part over the lower one, m. connection is what
    the connectors resist from here to the nearest place without moment, on the side where they
    resist less, N. A side that ends in a clamped support does not limit; without connection,
    neither side does, or some connectors have no strength."""
    upper: ResultComposite_beam_part
    slip: float
    connection: float

class ResultConnector_force(TypedDict):
    """Force per length of the connectors, N/m, with the sign of the slip, at a distance from the
    start of the beam, m."""
    at: float
    force: float

class ResultConnector_stretchRequired(TypedDict):
    range: list[float]
    forces: list[ResultConnector_force]
    largest: ResultConnector_force

class ResultConnector_stretch(ResultConnector_stretchRequired, total=False):
    """Stretch of connectors, m, with its force at each station from its start to its end.
    utilization is the largest over the strength: 1 where they yield."""
    utilization: float

class ResultComposite_beam_loadRequired(TypedDict):
    load: str
    stations: list[ResultComposite_beam_station]
    largest_deflection: ResultBeam_peak

class ResultComposite_beam_load(ResultComposite_beam_loadRequired, total=False):
    largest_slip: ResultBeam_peak
    connectors: list[ResultConnector_stretch]

class ResultComposite_beam(TypedDict):
    """stiffness is that of bending without connection and with a rigid one, N·m²."""
    beam: str
    stiffness: list[float]
    loads: list[ResultComposite_beam_load]

class ResultMember_tendon(TypedDict):
    """Tendon that the section has there: its place [y, z], m, and the stress that it would have if
    the section had no strain, Pa."""
    id: str
    at: list[float]
    stress: float

class ResultsDocumentRequired(TypedDict):
    schema: Literal['results/1']
    engine_version: str
    contracts: list[str]
    methods: list[Literal['linearStatic', 'pDelta', 'pDeltaCombinations', 'modal', 'responseSpectrum', 'nonlinearStatic', 'soilProfile', 'consolidation1d', 'buckling.linear', 'timeHistory', 'pushover', 'concreteSections', 'retainingWalls', 'connections', 'cableNetwork', 'powerLines', 'tanks', 'compositeBeams', 'silos', 'gravityDams', 'masonry', 'steelMembers', 'slopes', 'liquefaction', 'sheetWalls', 'siteResponse', 'recordSpectrum', 'soilTests', 'groundImprovement', 'soilStructure', 'piles', 'harmonic', 'randomVibration', 'movingLoads', 'footfall', 'raft', 'stagedConstruction', 'solids', 'footings']]
    # SHA-256 of the input's RFC 8785 (JCS) UTF-8 bytes via mamut-canon v0.1.0; null if
    # parsing/fingerprinting did not complete. Replaces the custom canonicalization from #88.
    input_sha256: str | None
    status: Literal['ok', 'invalid', 'unsupported', 'cancelled', 'notConverged', 'unstable', 'warning', 'timeout', 'internalError']
    nodes: list[ResultNodeIdentity]
    members: list[ResultMemberIdentity]
    modes: list[ResultMode]
    cases: list[ResultCase]
    envelopes: list[ResultEnvelope]
    combinations: list[ResultCombination]
    convergence: None | ResultPDeltaConvergence | ResultP_delta_combinations_convergence | ResultNewton_convergence
    diagnostics: list[ResultDiagnostic]

class ResultsDocument(ResultsDocumentRequired, total=False):
    """Canonical SI results. Mass-normalized modes φᵀMφ=1. buckling holds the factors of K + lambda
    Kg = 0; modes stays the mass-normalized list and is empty for that method. normalization
    negative_kg means phi^T (-Kg) phi = 1. The Timoshenko-Gere page is unknown. P-Delta: cases
    holds the lateral displacements/reactions independent of gravity, with empty members;
    combinations holds one entry, pDelta, with both cases acting together on K + Kg: nodes, end
    actions and diagrams. Its forces keep the axes of the undeformed member and its moments
    include the axial force acting on the deflection. pDeltaCombinations: cases is empty and
    combinations has one entry per combination, solved with all its loads at once and the axial
    forces they cause; convergence has one entry for each, also when another one fails. Spectrum:
    signed modal responses and component envelopes, without simultaneous equilibrium. null
    direction/factor marks the final directional envelope. Errors have no partial responses;
    convergence retains P-Delta diagnostics for notConverged/unstable. SFC-010: geotechnical
    appears only in geotechnical analyses. Newton convergence retains results and histories of
    accepted steps, even after a subsequent failure; cases contains only the last step if the
    entire run completes. Newton extrema are sampled at five stations."""
    # Revision supplied through MAMUT_ENGINE_GIT_COMMIT at build time; null if absent or not a
    # 40/64-character hexadecimal revision. Optional for older documents.
    git_commit: str | None
    # Cargo TARGET triple captured at build time. Optional for older documents.
    target: str
    shells: list[ResultShell_identity]
    stories: list[ResultStory_identity]
    seismic_loads: list[ResultSeismic_forces]
    seismic_combinations: list[ResultSeismic_combination]
    geotechnical: ResultSoil_result | ResultConsolidation_result
    buckling: ResultBuckling_result
    time_history: ResultTime_history_result
    pushover: ResultPushover_result
    concrete_sections: list[ResultConcrete_section]
    concrete_members: list[ResultConcrete_member]
    concrete_strips: list[ResultConcrete_strip]
    concrete_walls: list[ResultConcrete_wall]
    concrete_trusses: list[ResultConcrete_truss]
    concrete_slabs: list[ResultConcrete_slab]
    footings: list[ResultFooting]
    concrete_footings: list[ResultConcrete_footing]
    concrete_straps: list[ResultConcrete_strap]
    concrete_deflections: list[ResultConcrete_deflection]
    concrete_capacity_shears: list[ResultConcrete_capacity_shear]
    concrete_joints: list[ResultConcrete_joint]
    retaining_walls: list[ResultRetaining_wall]
    propped_walls: list[ResultPropped_wall]
    connections: ResultConnections
    cable_networks: list[ResultCable_network]
    power_lines: list[ResultPower_line]
    tank_walls: list[ResultTank_wall]
    tank_cells: list[ResultTank_cells]
    tank_flotation: list[ResultTank_flotation]
    tank_liquids: list[ResultTank_liquid]
    elevated_tanks: list[ResultElevated_tank]
    composite_beams: list[ResultComposite_beam]
    silos: list[ResultSilo]
    gravity_dams: list[ResultGravity_dam]
    masonry: ResultMasonry_results
    steel_profiles: list[ResultSteel_profile]
    steel_members: list[ResultSteel_member]
    load_envelopes: list[ResultLoad_envelope]
    connection_design: list[ResultConnection_check]
    masonry_design: ResultMasonry_design_results
    slopes: list[ResultSlope]
    infinite_slopes: list[ResultInfinite_slope]
    liquefaction: list[ResultLiquefaction_profile]
    sheet_walls: list[ResultSheet_wall]
    excavation_bottoms: list[ResultExcavation_bottom]
    excavation_piping: list[ResultExcavation_piping]
    anchor_lengths: list[ResultAnchor_length]
    site_response: list[ResultSite_column]
    record_spectra: list[ResultRecord_spectrum]
    soil_tests: list[ResultSoil_test]
    stone_columns: list[ResultStone_columns]
    rigid_inclusions: list[ResultRigid_inclusions]
    soil_structure: list[ResultSoil_structure]
    piles: list[ResultPile]
    pile_groups: list[ResultPile_group]
    harmonic: ResultHarmonic_result
    random_vibration: ResultRandom_vibration_result
    moving_loads: ResultMoving_loads_result
    footfall: ResultFootfall_result
    staged: ResultStaged_result
    solids: ResultSolids_result

ResultDof: TypeAlias = Literal['Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']

ResultId: TypeAlias = int

ResultVector6: TypeAlias = list[float]

ResultCoupled: TypeAlias = list[list[float]]

ResultVector3: TypeAlias = list[float]
