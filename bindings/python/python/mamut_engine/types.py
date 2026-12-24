"""DTO públicos de engine-input/1 y results/1, derivados de los schemas propios.

Las colecciones conservan identidad y orden. Campos opcionales se omiten; no
se rellenan constantes físicas. Los documentos de runtime preservan extensiones.
"""
from __future__ import annotations

from typing import Literal, TypeAlias, TypedDict

JSONValue: TypeAlias = "None | bool | int | float | str | list[JSONValue] | dict[str, JSONValue]"
JSONDocument: TypeAlias = dict[str, JSONValue]

class InputUniformLoad(TypedDict):
    """Campos requeridos del contrato InputUniformLoad."""
    member: InputId
    force_per_length: list[float]
    moment_per_length: list[float]

class InputTrapezoidal_load(TypedDict):
    """Campos requeridos del contrato InputTrapezoidal_load."""
    member: InputId
    start: float
    end: float
    force_per_length_start: list[float]
    force_per_length_end: list[float]

class InputPoint_load(TypedDict):
    """Campos requeridos del contrato InputPoint_load."""
    member: InputId
    position: float
    force: list[float]
    moment: list[float]

class InputSurface_load(TypedDict):
    """Campos requeridos del contrato InputSurface_load."""
    shell: InputId
    force_per_area: list[float]

class InputPressure_loadRequired(TypedDict):
    """Campos requeridos del contrato InputPressure_load."""
    shells: list[InputId]
    level: float

class InputPressure_load(InputPressure_loadRequired, total=False):
    """Campos opcionales; cero si faltan."""
    unit_weight: float
    pressure: float

class InputArea_loadRequired(TypedDict):
    """Campos requeridos del contrato InputArea_load."""
    nodes: list[InputId]
    force_per_area: list[float]

class InputArea_load(InputArea_loadRequired, total=False):
    """Sin span, el panel trabaja en dos direcciones."""
    span: list[float]

class InputShellRequired(TypedDict):
    """Campos requeridos del contrato InputShell."""
    id: InputId
    nodes: list[InputId]
    thickness: float
    law: str

class InputShell(InputShellRequired, total=False):
    """Eje local opcional; sin él lo dan los lados."""
    axis: list[float]

class InputUniform_temperatureRequired(TypedDict):
    """Campos requeridos del contrato InputUniform_temperature."""
    member: InputId
    alpha_per_kelvin: float
    delta_t_kelvin: float

class InputUniform_temperature(InputUniform_temperatureRequired, total=False):
    """Gradiente opcional en los ejes locales; solo en pórticos."""
    gradient_y_kelvin_per_m: float
    gradient_z_kelvin_per_m: float

class InputPrescribed(TypedDict):
    """Campos requeridos del contrato InputPrescribed."""
    node: InputId
    dof: InputDof
    value: float

class InputDiaphragm(TypedDict):
    """Campos requeridos del contrato InputDiaphragm."""
    master: InputId
    slaves: list[InputId]

InputId: TypeAlias = int

InputDof: TypeAlias = Literal['Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']

InputMethod: TypeAlias = Literal['linearStatic', 'pDelta', 'pDeltaCombinations', 'modal', 'responseSpectrum', 'nonlinearStatic', 'soilProfile', 'consolidation1d', 'buckling.linear', 'timeHistory', 'pushover', 'concreteSections']

class InputNode(TypedDict):
    """Campos requeridos del contrato InputNode."""
    id: InputId
    dim: Literal['D2', 'D3']
    coordinates: list[float]
    dofs: list[InputDof]

class InputMemberRequired(TypedDict):
    """Campos requeridos del contrato InputMember."""
    id: InputId
    nodes: list[InputId]
    section: str
    law: str

class InputMember(InputMemberRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    element: str
    orientation: list[float]
    release_i: bool | list[bool]
    release_j: bool | list[bool]
    winkler: InputWinkler
    offset_i: list[float]
    offset_j: list[float]

class InputParameter(TypedDict):
    """Campos requeridos del contrato InputParameter."""
    name: str
    value: float

class InputFiber_patch(TypedDict):
    """Rectángulo de una sección de fibras, dividido en franjas según y local; m."""
    law: str
    y: list[float]
    z: list[float]
    strips: int

class InputFiber_bar(TypedDict):
    """Área en una y local, m² y m, como una capa de armadura."""
    law: str
    area: float
    y: float

class InputFibers(TypedDict, total=False):
    """Sección de frame2d.fiber; las barras no descuentan el hormigón que ocupan."""
    patches: list[InputFiber_patch]
    bars: list[InputFiber_bar]
    crushing_length: float
    density: float

class InputSectionRequired(TypedDict):
    """Campos requeridos del contrato InputSection."""
    id: str
    properties: list[InputParameter]

class InputSection(InputSectionRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    fibers: InputFibers

class InputLawRequired(TypedDict):
    """Campos requeridos del contrato InputLaw."""
    name: str
    parameters: list[InputParameter]

class InputLaw(InputLawRequired, total=False):
    """Selección opcional de ley uniaxial."""
    kind: Literal["elastic", "steel.bilinear_kinematic", "concrete.parabolic", "multilinear_elastic", "elastic.cubic"]
    points: list[list[float]]
    mode: Literal["both", "compression_only", "tension_only"]

class InputSupport(TypedDict):
    """Campos requeridos del contrato InputSupport."""
    id: str
    node: InputId
    restrained: list[InputDof]

class InputDofValue(TypedDict):
    """Campos requeridos del contrato InputDofValue."""
    dof: InputDof
    value: float

class InputMass(TypedDict):
    """Campos requeridos del contrato InputMass."""
    id: str
    node: InputId
    values: list[InputDofValue]

class InputLoad(TypedDict):
    """Campos requeridos del contrato InputLoad."""
    node: InputId
    values: list[InputDofValue]

class InputTorsion_amplification(TypedDict):
    """Campos requeridos del contrato InputTorsion_amplification."""
    limit: float
    maximum: float

class InputSeismic_loadRequired(TypedDict):
    """Campos requeridos del contrato InputSeismic_load."""
    direction: list[float]
    weight: list[InputTerm]
    exponent: float

class InputSeismic_load(InputSeismic_loadRequired, total=False):
    """Uno de coefficient y base_shear; los demás son opcionales."""
    coefficient: float
    base_shear: float
    eccentricity: float
    torsion_amplification: InputTorsion_amplification
    base: float

class InputCaseRequired(TypedDict):
    """Campos requeridos del contrato InputCase."""
    name: str
    loads: list[InputLoad]

class InputCase(InputCaseRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    member_loads: list[InputUniformLoad]
    member_trapezoidal_loads: list[InputTrapezoidal_load]
    member_point_loads: list[InputPoint_load]
    temperature_loads: list[InputUniform_temperature]
    surface_loads: list[InputSurface_load]
    pressure_loads: list[InputPressure_load]
    area_loads: list[InputArea_load]
    seismic_load: InputSeismic_load
    self_weight: list[float]

class InputCombination(TypedDict):
    """Campos requeridos del contrato InputCombination."""
    id: str
    terms: list[InputTerm]

class InputTerm(TypedDict):
    """Campos requeridos del contrato InputTerm."""
    case: str
    factor: float

class InputBuckling_optionsRequired(TypedDict):
    """Campos requeridos del contrato InputBuckling_options."""
    mode_count: int
    reference: InputTerm

class InputBuckling_options(InputBuckling_optionsRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    member_parts: Literal[1, 2, 4, 8]

InputAnalysis: TypeAlias = "LinearStaticAnalysis | PDeltaAnalysis | PDeltaCombinationsAnalysis | ModalAnalysis | SpectrumAnalysis | NonlinearStaticAnalysis | SoilProfileAnalysis | Consolidation1dAnalysis | BucklingLinearAnalysis | TimeHistoryAnalysis | PushoverAnalysis | ConcreteSectionsAnalysis"

class InputStory(TypedDict):
    """Campos requeridos del contrato InputStory."""
    id: str
    bottom: float
    top: float

class InputGroupRequired(TypedDict):
    """Campos requeridos del contrato InputGroup."""
    id: str

class InputGroup(InputGroupRequired, total=False):
    """Barras y láminas del grupo; al menos una."""
    members: list[InputId]
    shells: list[InputId]
    along: list[float]

class InputModelRequired(TypedDict):
    """Campos requeridos del contrato InputModel."""
    axes: Literal['Z-up']
    nodes: list[InputNode]
    members: list[InputMember]
    sections: list[InputSection]
    laws: list[InputLaw]
    supports: list[InputSupport]
    masses: list[InputMass]

class InputModel(InputModelRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    prescribed: list[InputPrescribed]
    diaphragms: list[InputDiaphragm]
    springs: list[InputSpring]
    shells: list[InputShell]
    stories: list[InputStory]
    groups: list[InputGroup]
    strips: list[InputStrip]

class InputMass_case(TypedDict):
    """Campos requeridos del contrato InputMass_case."""
    case: str
    factor: float

class InputMassSourceRequired(TypedDict):
    """Campos requeridos del contrato InputMassSource."""
    method: Literal['masses_from_case', 'system_case', 'masses_from_system_case']
    case: str
    factor: float
    direction: list[float]
    gravity: float

class InputMassSource(InputMassSourceRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    additional_cases: list[InputMass_case]

class InputPDeltaOptionsRequired(TypedDict):
    """Campos requeridos del contrato InputPDeltaOptions."""
    gravity: InputTerm
    lateral: InputTerm
    tolerance: float
    max_iterations: int
    displacement_scale: float
    rotation_scale: float

class InputPDeltaOptions(InputPDeltaOptionsRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    member_parts: Literal[1, 2, 4, 8]

class InputModalOptionsRequired(TypedDict):
    """Campos requeridos del contrato InputModalOptions."""
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    directions: list[list[float]]

class InputModalOptions(InputModalOptionsRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    mass_source: InputMassSource

class InputSpectrumTable(TypedDict):
    """Campos requeridos del contrato InputSpectrumTable."""
    pairs: list[list[float]]
    units: Literal['periodSecondsAccelerationMetersPerSecondSquared', 'frequencyHertzAccelerationMetersPerSecondSquared']
    damping: float
    interpolation: Literal['linear', 'logLog']
    extrapolation: Literal['error', 'plateau']

class InputSpectrumDirectionRequired(TypedDict):
    """Campos requeridos del contrato InputSpectrumDirection."""
    direction: list[float]
    spectra: list[InputSpectrumTable]

class InputSpectrumDirection(InputSpectrumDirectionRequired, total=False):
    """Campos opcionales: aceleración de la masa fuera de los modos, m/s², cortante, N, y torsión."""
    residual_acceleration: float
    minimum_base_shear: float
    eccentricity: float
    torsion_amplification: InputTorsion_amplification

class InputSpectrum_combination(TypedDict):
    """Cargas estáticas junto con el sismo de todas las direcciones, en los dos sentidos."""
    id: str
    static_loads: list[InputTerm]
    spectrum_factor: float

class InputSpectrumOptionsRequired(TypedDict):
    """Campos requeridos del contrato InputSpectrumOptions."""
    mode_count: int
    mass_kind: Literal['lumped', 'consistent']
    directions: list[InputSpectrumDirection]
    modal_combination: Literal['srss', 'cqc']
    directional_combination: Literal['srss', 'weightedSum', 'percentage', 'cqc3']
    directional_factors: list[float]

class InputSpectrumOptions(InputSpectrumOptionsRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    secondary_factor: float
    combinations: list[InputSpectrum_combination]
    mass_source: InputMassSource

class LinearStaticAnalysis(TypedDict):
    """Selección explícita del análisis linearStatic."""
    method: Literal['linearStatic']

class PDeltaAnalysis(TypedDict):
    """Selección explícita del análisis pDelta."""
    method: Literal['pDelta']
    options: InputPDeltaOptions

class InputP_delta_combinations_optionsRequired(TypedDict):
    """Campos requeridos del contrato InputP_delta_combinations_options."""
    tolerance: float
    max_iterations: int

class InputP_delta_combinations_options(InputP_delta_combinations_optionsRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    member_parts: Literal[1, 2, 4, 8]

class PDeltaCombinationsAnalysis(TypedDict):
    """Selección explícita del análisis pDeltaCombinations."""
    method: Literal['pDeltaCombinations']
    options: InputP_delta_combinations_options

class ModalAnalysis(TypedDict):
    """Selección explícita del análisis modal."""
    method: Literal['modal']
    options: InputModalOptions

class SpectrumAnalysis(TypedDict):
    """Selección explícita del análisis responseSpectrum."""
    method: Literal['responseSpectrum']
    options: InputSpectrumOptions

class InputOptions(TypedDict, total=False):
    """Opciones del registro; pDelta Stable no requiere consentimiento."""
    allow_experimental: bool

class ModelDocumentRequired(TypedDict):
    """Campos obligatorios."""
    schema: Literal['engine-input/1']
    units: Literal['SI']
    model: InputModel
    cases: list[InputCase]
    combinations: list[InputCombination]
    analyses: list[InputAnalysis]
    options: InputOptions


class ModelDocument(ModelDocumentRequired, total=False):
    """Campos requeridos del contrato ModelDocument."""
    foundations: InputFoundations
    concrete_design: InputConcrete_design

class ResultNodeIdentity(TypedDict):
    """Campos requeridos del contrato ResultNodeIdentity."""
    id: ResultId
    dim: Literal['D2', 'D3']
    coordinates: list[float]
    dofs: list[ResultDof]

ResultDof: TypeAlias = Literal['Ux', 'Uy', 'Uz', 'Rx', 'Ry', 'Rz']

class ResultMemberIdentityRequired(TypedDict):
    """Campos requeridos del contrato ResultMemberIdentity."""
    id: ResultId
    nodes: list[ResultId]
    element: str
    section: str
    law: str

class ResultMemberIdentity(ResultMemberIdentityRequired, total=False):
    """Etiquetas opcionales de recuperación de resortes."""
    end_dofs: list[str]

class ResultCombination(TypedDict):
    """Campos requeridos del contrato ResultCombination."""
    id: str
    results: ResultCase

ResultId: TypeAlias = int

ResultVector6: TypeAlias = list[float]

class ResultNode(TypedDict):
    """Campos requeridos del contrato ResultNode."""
    id: ResultId
    displacements: ResultVector6
    prescribed_displacements: list[float | None]
    reactions: ResultVector6

class ResultStationRequired(TypedDict):
    """Campos requeridos del contrato ResultStation."""
    position: float
    forces_local: ResultVector6

class ResultStation(ResultStationRequired, total=False):
    """Presente solo en los resultados de un espectro."""
    concurrent: list[list[float]]

class ResultExtreme(TypedDict):
    """Campos requeridos del contrato ResultExtreme."""
    value: float
    at_station: float

class ResultFieldExtremes(TypedDict):
    """Campos requeridos del contrato ResultFieldExtremes."""
    field: Literal['N', 'Vy', 'Vz', 'T', 'My', 'Mz']
    max: ResultExtreme
    min: ResultExtreme

class ResultStrainRange(TypedDict):
    """Deformación menor y mayor de las fibras de una ley."""
    law: str
    min: float
    max: float

class ResultSection_state(TypedDict):
    """Sección calculada de una barra de fibras; curvatura en 1/m."""
    position: float
    axial_strain: float
    curvature: float
    axial_force: float
    moment: float
    strains: list[ResultStrainRange]

class ResultMemberRequired(TypedDict):
    """Campos requeridos del contrato ResultMember."""
    id: ResultId
    end_forces_local: list[float]
    stations: list[ResultStation]
    extremes: list[ResultFieldExtremes]

class ResultMember(ResultMemberRequired, total=False):
    """Campos opcionales: solo las barras de fibras tienen secciones."""
    sections: list[ResultSection_state]

class ResultShell_identity(TypedDict):
    """Campos requeridos del contrato ResultShell_identity."""
    id: ResultId
    nodes: list[ResultId]
    thickness: float
    law: str
    kind: str
    axes: list[list[float]]

class ResultShellPoint(TypedDict):
    """Un punto de ResultShell, con [Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy] por metro."""
    position: list[float]
    resultants: list[float]

class ResultShell(TypedDict):
    """Campos requeridos del contrato ResultShell."""
    id: ResultId
    points: list[ResultShellPoint]

class ResultStory_points(TypedDict):
    """Campos requeridos del contrato ResultStory_points."""
    id: str
    bottom_point: list[float] | None
    top_point: list[float] | None

class ResultStory_identity(ResultStory_points):
    """Campos requeridos del contrato ResultStory_identity."""
    bottom: float
    top: float
    mass: list[float]
    center_of_mass: list[float] | None
    center_of_rigidity: list[float] | None
    groups: list[ResultStory_points]

class ResultDrift(TypedDict):
    """Campos requeridos del contrato ResultDrift."""
    value: float
    node: ResultId

class ResultDrift_range(TypedDict):
    """Campos requeridos del contrato ResultDrift_range."""
    max: ResultDrift
    min: ResultDrift

class ResultCut_concurrent(TypedDict):
    """Axil y momentos que un muro resiste juntos, en cada nivel."""
    bottom: list[list[float]]
    top: list[list[float]]

class ResultStory_groupRequired(TypedDict):
    """Campos requeridos del contrato ResultStory_group."""
    id: str
    bottom: list[float]
    top: list[float]

class ResultStory_group(ResultStory_groupRequired, total=False):
    """Presente solo en los resultados de un espectro."""
    concurrent: ResultCut_concurrent

class ResultStory_stiffness(TypedDict):
    """Campos requeridos del contrato ResultStory_stiffness."""
    stiffness: float | None
    ratio_above: float | None
    ratio_three_above: float | None
    torsion_ratio: float | None

class ResultStoryRequired(ResultStory_groupRequired):
    """Campos requeridos del contrato ResultStory."""
    drift_x: ResultDrift_range | None
    drift_y: ResultDrift_range | None
    groups: list[ResultStory_group]

class ResultStory(ResultStoryRequired, total=False):
    """lateral, solo en los casos estáticos con seismic_load; concurrent, en un espectro."""
    lateral: ResultStory_stiffness
    concurrent: ResultCut_concurrent

class ResultStory_torsion(TypedDict):
    """Campos requeridos del contrato ResultStory_torsion."""
    id: str
    force: float
    torsion: float
    amplification: float

class ResultStory_forceRequired(TypedDict):
    """Campos requeridos del contrato ResultStory_force."""
    id: str
    weight: float
    force: float
    torsion: float
    center: list[float] | None

class ResultStory_force(ResultStory_forceRequired, total=False):
    """Presente solo con torsion_amplification."""
    amplification: float

class ResultSeismic_forces(TypedDict):
    """Campos requeridos del contrato ResultSeismic_forces."""
    case: str
    direction: list[float]
    weight: float
    base_shear: float
    stories: list[ResultStory_force]

class ResultCaseRequired(TypedDict):
    """Campos requeridos del contrato ResultCase."""
    case: str
    factor: float
    nodes: list[ResultNode]
    members: list[ResultMember]

class ResultCase(ResultCaseRequired, total=False):
    """Presentes solo si el modelo tiene láminas, pisos o bandas."""
    shells: list[ResultShell]
    stories: list[ResultStory]
    strips: list[ResultStrip]

class ResultEntity(TypedDict):
    """Campos requeridos del contrato ResultEntity."""
    kind: Literal['node', 'member', 'dof', 'case', 'law']
    id: int | str

class ResultDiagnostic(TypedDict):
    """Campos requeridos del contrato ResultDiagnostic."""
    code: str
    severity: Literal['info', 'warning', 'error']
    entities: list[ResultEntity]
    cause: str
    hint: str | None

class ResultParticipation(TypedDict):
    """Campos requeridos del contrato ResultParticipation."""
    direction: list[float]
    total_mass: float
    free_mass: float
    factor: float
    effective_mass: float
    cumulative_effective_mass: float
    mass_fraction: float | None
    cumulative_mass_fraction: float | None

class ResultSpectrumResponse(TypedDict):
    """Campos requeridos del contrato ResultSpectrumResponse."""
    direction: list[float]
    damping: float
    spectral_acceleration: float
    modal_displacement: float
    equivalent_forces: list[float]
    nodes: list[ResultNode]
    base_shear: float

class ResultMode(TypedDict):
    """Campos requeridos del contrato ResultMode."""
    mode: int
    eigenvalue: float
    angular_frequency: float
    frequency_hz: float
    period: float | None
    normalization: Literal['mass']
    shape: list[ResultNode]
    participation: list[ResultParticipation]
    spectrum_responses: list[ResultSpectrumResponse]

class ResultEnvelopeRequired(TypedDict):
    """Campos requeridos del contrato ResultEnvelope."""
    direction: None | list[float]
    factor: float | None
    nodes: list[ResultNode]
    base_shear: float

class ResultEnvelope(ResultEnvelopeRequired, total=False):
    """Ausentes en resultados anteriores, o si el modelo no tiene láminas, pisos o bandas."""
    base_force: list[float]
    scale: float
    accidental_torsion: list[ResultStory_torsion]
    members: list[ResultMember]
    shells: list[ResultShell]
    stories: list[ResultStory]
    strips: list[ResultStrip]

class ResultSeismic_combination_base_force(TypedDict):
    """Fuerza mayor y menor sobre el suelo según X, Y y Z, N."""
    maximum: list[float]
    minimum: list[float]

class ResultSeismic_combination(TypedDict):
    """Campos requeridos del contrato ResultSeismic_combination."""
    id: str
    spectrum_factor: float
    base_force: ResultSeismic_combination_base_force
    maximum: ResultCase
    minimum: ResultCase

class ResultCaseFactor(TypedDict):
    """Campos requeridos del contrato ResultCaseFactor."""
    case: str
    factor: float

class ResultPDeltaIterationRequired(TypedDict):
    """Campos requeridos del contrato ResultPDeltaIteration."""
    iteration: int
    relative_displacement_change: float
    free_residual_norm: float
    relative_free_residual: float

class ResultPDeltaIteration(ResultPDeltaIterationRequired, total=False):
    """Criterio por GDL añadido en MAM-581; ausente en resultados anteriores."""
    residual_convergence_ratio: float

class ResultPDeltaConvergence(TypedDict):
    """Campos requeridos del contrato ResultPDeltaConvergence."""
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

class ResultP_delta_combination_report(TypedDict):
    """Cómo terminó una combinación: corrección relativa y autovalores de K + Kg."""
    id: str
    status: Literal['ok', 'notConverged', 'unstable']
    iterations: int
    correction: float
    inertia: list[int]

class ResultP_delta_combinations_convergence(TypedDict):
    """Campos requeridos del contrato ResultP_delta_combinations_convergence."""
    method: Literal['pDeltaCombinations']
    status: Literal['ok', 'notConverged', 'unstable']
    tolerance: float
    max_iterations: int
    combinations: list[ResultP_delta_combination_report]

class ResultsDocumentRequired(TypedDict):
    """Campos requeridos del contrato ResultsDocument."""
    schema: Literal['results/1']
    engine_version: str
    contracts: list[str]
    methods: list[Literal['linearStatic', 'pDelta', 'pDeltaCombinations', 'modal', 'responseSpectrum', 'nonlinearStatic', 'soilProfile', 'consolidation1d', 'buckling.linear', 'timeHistory', 'pushover', 'concreteSections']]
    input_sha256: str | None
    status: Literal['ok', 'invalid', 'unsupported', 'cancelled', 'notConverged', 'unstable', 'warning', 'timeout', 'internalError']
    nodes: list[ResultNodeIdentity]
    members: list[ResultMemberIdentity]
    modes: list[ResultMode]
    cases: list[ResultCase]
    envelopes: list[ResultEnvelope]
    convergence: None | ResultPDeltaConvergence | ResultP_delta_combinations_convergence | ResultNewton_convergence
    diagnostics: list[ResultDiagnostic]
    combinations: list[ResultCombination]

class ResultsDocument(ResultsDocumentRequired, total=False):
    """Procedencia opcional para admitir documentos results/1 anteriores."""
    git_commit: str | None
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
    concrete_deflections: list[ResultConcrete_deflection]
    concrete_capacity_shears: list[ResultConcrete_capacity_shear]
    concrete_joints: list[ResultConcrete_joint]

class VersionInfo(TypedDict):
    """Versión del motor y contratos publicados."""
    engine_version: str
    contracts: list[str]

class MethodCapability(TypedDict):
    """Disponibilidad del método en el dominio y en run."""
    engine: bool
    run: bool

class MethodQuantity(TypedDict):
    """Magnitud declarada por el registro de métodos Rust."""
    name: str
    dimension: str
    unit: str

class MethodParameter(TypedDict):
    """Parámetro declarado por el registro de métodos Rust."""
    name: str
    required: bool
    dimension: str
    unit: str

class MethodDimensions(TypedDict):
    """Entradas y salidas del descriptor del método."""
    inputs: list[MethodQuantity]
    outputs: list[MethodQuantity]

class WorkflowMethodRequired(TypedDict):
    """Descriptor SDK transportado por engine-api, sin otra API de workflow."""
    method_id: str
    method_version: int
    capability_slot: str
    dimensions: MethodDimensions
    consumes: list[str]
    produces: list[str]
    parameters: list[MethodParameter]

class WorkflowMethod(WorkflowMethodRequired, total=False):
    """Contexto opcional de fallo publicado por el registro."""
    failure: str

class MethodDescriptor(TypedDict):
    """Contrato method-descriptor/1 y evidencia original del motor."""
    schema: Literal['method-descriptor/1']
    workflow: WorkflowMethod
    status: Literal['Experimental', 'Stable', 'Validated', 'Deprecated']
    input_schema: Literal['engine-input/1', 'results/1']
    output_schema: Literal['results/1']
    fixtures: list[str]
    citations: list[str]
    provenance: list[str]

class SchemaCapability(TypedDict, total=False):
    """Operaciones disponibles para un contrato."""
    validate: bool
    emit: bool

class CombinationCapability(TypedDict):
    """Disponibilidad del postproceso de combinaciones."""
    run: bool

class CapabilitiesRequired(TypedDict):
    """Capacidades reales del motor instalado."""
    run: bool
    operations: list[str]
    schemas: dict[str, SchemaCapability]
    validation: Literal['topology']
    combinations: CombinationCapability
    elements: list[str]
    methods: dict[str, MethodCapability]
    method_descriptors: list[MethodDescriptor]

class Capabilities(CapabilitiesRequired, total=False):
    """Error opcional si Rust no pudo construir su registro."""
    registry_error: str
    laws: list[str]
    end_releases: list[str]

class NodeDisplacement(TypedDict):
    """Desplazamiento nodal en el orden de results/1."""
    id: int
    displacements: list[float]

class CaseDisplacements(TypedDict):
    """Desplazamientos de un caso de carga."""
    case: str
    nodes: list[NodeDisplacement]

class Progress(TypedDict):
    """Evento diferido; completed y total cuentan etapas del motor."""
    operation: str
    stage: str
    completed: int
    total: int

class ValidationReport(TypedDict):
    """Diagnósticos topológicos, sin comprobar estabilidad."""
    diagnostics: list[ResultDiagnostic]

class InputWinklerK(TypedDict):
    """Campos requeridos de la rama winkler con k."""
    k: float


class InputWinklerKyKz(TypedDict):
    """Campos requeridos de la rama winkler con ky y kz."""
    ky: float
    kz: float


InputWinkler: TypeAlias = InputWinklerK | InputWinklerKyKz

class InputSpringRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    id: InputId
    nodes: list[InputId]
    kind: Literal['spring.linear', 'spring.nonlinear']
    dof: InputDof

class InputSpring(InputSpringRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    k: float
    law: str
    direction: list[float]
    rotation: list[list[float]]


class InputNewton_optionsRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    case: str
    load_factors: list[float]
    tolerance: float
    max_iterations: int
    force_scale: float

class InputNewton_options(InputNewton_optionsRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    displacement_tolerance: float
    energy_tolerance: float
    displacement_scale: float
    energy_scale: float


class InputGeo_parameter(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    value: float
    provenance: Literal['measured', 'assumed']


class InputSoil_layerRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    thickness_m: float

class InputSoil_layer(InputSoil_layerRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    gamma_kn_m3: InputGeo_parameter
    gamma_sat_kn_m3: InputGeo_parameter


class InputSoil_optionsRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    layers: list[InputSoil_layer]
    depths_m: list[float]

class InputSoil_options(InputSoil_optionsRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    groundwater_depth_m: InputGeo_parameter
    water_unit_weight_kn_m3: InputGeo_parameter


class InputConsolidation_layerRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    thickness_m: InputGeo_parameter
    elements: int

class InputConsolidation_layer(InputConsolidation_layerRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    cv_m2_s: InputGeo_parameter
    mv_per_kpa: InputGeo_parameter
    k_m_s: InputGeo_parameter


class InputConsolidation_loadRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    time_s: float

class InputConsolidation_load(InputConsolidation_loadRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    delta_stress_kpa: InputGeo_parameter


class InputConsolidation_optionsRequired(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    layers: list[InputConsolidation_layer]
    drainage: Literal['top', 'bottom', 'double']
    history: list[InputConsolidation_load]
    output_times_s: list[float]
    theta: float
    max_step_s: float

class InputConsolidation_options(InputConsolidation_optionsRequired, total=False):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    water_unit_weight_kn_m3: InputGeo_parameter


class ResultNewton_step(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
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
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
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
    """Factor opcional de un intento con tangente singular."""
    failed_factor: float

class ResultSoil_state(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    depth_m: float
    total_vertical_kpa: float
    pore_pressure_kpa: float
    effective_vertical_kpa: float
    assumed_parameters: list[str]


class ResultSoil_result(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    method: Literal['soilProfile']
    states: list[ResultSoil_state]


class ResultConsolidation_state(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    time_s: float
    delta_stress_kpa: float
    excess_pore_pressure_kpa: list[float]
    settlement_m: float
    mean_degree: float | None


class ResultConsolidation_result(TypedDict):
    """Campos del contrato SFC-010; unidades según el esquema publicado."""
    method: Literal['consolidation1d']
    depths_m: list[float]
    assumed_parameters: list[str]
    states: list[ResultConsolidation_state]


class NonlinearStaticAnalysis(TypedDict):
    """Selección del análisis SFC-010."""
    method: Literal["nonlinearStatic"]
    options: InputNewton_options

class SoilProfileAnalysis(TypedDict):
    """Selección del análisis SFC-010."""
    method: Literal["soilProfile"]
    options: InputSoil_options

class Consolidation1dAnalysis(TypedDict):
    """Selección del análisis SFC-010."""
    method: Literal["consolidation1d"]
    options: InputConsolidation_options

class ResultShape_point(TypedDict):
    """Movimiento de una sección interior de una barra."""
    position: float
    displacements: list[float]

class ResultMember_shape(TypedDict):
    """Forma de una barra entre sus nudos."""
    id: int
    points: list[ResultShape_point]

class ResultBuckling_modeRequired(TypedDict):
    """Un factor de K + lambda Kg = 0 y su forma global."""
    mode: int
    eigenvalue: float
    normalization: Literal["negative_kg"]
    shape: list[ResultNode]

class ResultBuckling_mode(ResultBuckling_modeRequired, total=False):
    """Solo con member_parts mayor que 1."""
    members: list[ResultMember_shape]

class ResultBuckling_result(TypedDict):
    """Factores finitos más bajos. La página de Timoshenko-Gere sigue desconocida."""
    rigid_mode_count: int
    modes: list[ResultBuckling_mode]

class BucklingLinearAnalysis(TypedDict):
    """Selección explícita del análisis buckling.linear."""
    method: Literal["buckling.linear"]
    options: InputBuckling_options

class InputGround_motion(TypedDict):
    """Aceleración del suelo en una dirección, m/s², a pasos iguales desde t = 0."""
    direction: list[float]
    accelerations: list[float]

class InputTime_history_optionsRequired(TypedDict):
    """Campos requeridos del contrato InputTime_history_options."""
    mode_count: int
    mass_kind: Literal["lumped", "consistent"]
    damping: float
    time_step: float
    motions: list[InputGround_motion]
    history_nodes: list[int]

class InputTime_history_options(InputTime_history_optionsRequired, total=False):
    """Campos opcionales, sin valores físicos implícitos."""
    mass_source: InputMassSource
    history_members: list[int]
    static_loads: list[InputTerm]

class TimeHistoryAnalysis(TypedDict):
    """Selección explícita del análisis timeHistory."""
    method: Literal["timeHistory"]
    options: InputTime_history_options

class ResultNode_history(TypedDict):
    """Movimiento de un nudo, una fila por paso."""
    id: int
    displacements: list[list[float]]
    accelerations: list[list[float]]

class ResultMember_history(TypedDict):
    """Fuerzas de extremo de una barra, una fila por paso."""
    id: int
    end_forces_local: list[list[float]]

class ResultHistory_peak(TypedDict):
    """Instante del mayor cortante basal de un acelerograma, s."""
    case: str
    time: float

class ResultTime_history_result(TypedDict):
    """Respuesta en el tiempo; la primera fila es t = 0."""
    time_step: float
    periods: list[float]
    mass_fractions: list[float | None]
    base_shear: list[list[float]]
    peaks: list[ResultHistory_peak]
    nodes: list[ResultNode_history]
    members: list[ResultMember_history]

class InputPushoverControl(TypedDict):
    """Desplazamiento que se controla."""
    node: int
    dof: InputDof

class InputPushover_options(TypedDict):
    """Opciones explícitas de pushover; targets y step en m o rad."""
    gravity: list[InputTerm]
    lateral: str
    control: InputPushoverControl
    targets: list[float]
    step: float
    second_order: bool
    tolerance: float
    max_iterations: int

class PushoverAnalysis(TypedDict):
    """Selección explícita del análisis pushover."""
    method: Literal["pushover"]
    options: InputPushover_options

class ResultPushover_step(TypedDict):
    """Punto de la curva; m o rad, y N o N·m."""
    displacement: float
    load_factor: float
    lateral_force: float
    iterations: int

class ResultPushover_result(TypedDict):
    """Curva desde el final de la gravedad."""
    control: InputPushoverControl
    steps: list[ResultPushover_step]
    stopped: str | None

class InputConcrete_block(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['block']
    stress: float
    depth_ratio: float

class InputConcrete_parabola(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['parabola']
    strength: float
    peak_strain: float
    exponent: float

class InputCurve_points(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['points']
    points: list[list[float]]

class InputDesign_concreteRequired(TypedDict):
    """Campos obligatorios."""
    id: str

class InputDesign_concrete(InputDesign_concreteRequired, total=False):
    """Dato de concreteSections, en SI."""
    curve: InputConcrete_block | InputConcrete_parabola | InputCurve_points | InputConcrete_mander
    service_modulus: float
    hinge_curve: InputConcrete_block | InputConcrete_parabola | InputCurve_points | InputConcrete_mander

class InputSteel_elastic_plastic(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['elastic_plastic']
    modulus: float
    yield_stress: float

class InputDesign_steelRequired(TypedDict):
    """Campos obligatorios."""
    id: str

class InputDesign_steel(InputDesign_steelRequired, total=False):
    """Dato de concreteSections, en SI."""
    curve: InputSteel_elastic_plastic | InputCurve_points
    service_modulus: float
    hinge_curve: InputSteel_elastic_plastic | InputCurve_points

class InputOutline_rectangleRequired(TypedDict):
    """Campos obligatorios."""
    kind: Literal['rectangle']
    width: float
    height: float

class InputOutline_rectangle(InputOutline_rectangleRequired, total=False):
    """Dato de concreteSections, en SI."""
    holes: list[list[list[float]]]

class InputOutline_circleRequired(TypedDict):
    """Campos obligatorios."""
    kind: Literal['circle']
    diameter: float

class InputOutline_circle(InputOutline_circleRequired, total=False):
    """Dato de concreteSections, en SI."""
    holes: list[list[list[float]]]

class InputOutline_polygonRequired(TypedDict):
    """Campos obligatorios."""
    kind: Literal['polygon']
    points: list[list[float]]

class InputOutline_polygon(InputOutline_polygonRequired, total=False):
    """Dato de concreteSections, en SI."""
    holes: list[list[list[float]]]

InputSection_outline: TypeAlias = "InputOutline_rectangle | InputOutline_circle | InputOutline_polygon"

class InputSection_region(TypedDict):
    """Dato de concreteSections, en SI."""
    concrete: str
    shape: InputSection_outline

class InputBars_points(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['points']
    points: list[list[float]]

class InputBars_rectangle(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['rectangle']
    width: float
    height: float
    cover: float
    along_width: int
    along_height: int

class InputBars_circle(TypedDict):
    """Dato de concreteSections, en SI."""
    kind: Literal['circle']
    radius: float
    count: int

class InputSection_barsRequired(TypedDict):
    """Campos obligatorios."""
    steel: str

class InputSection_bars(InputSection_barsRequired, total=False):
    """Dato de concreteSections, en SI."""
    area: float
    layout: InputBars_points | InputBars_rectangle | InputBars_circle
    options: list[InputBar_option]

class InputSection_demand(TypedDict):
    """Dato de concreteSections, en SI."""
    id: str
    force: list[float]

class InputSection_diagram(TypedDict):
    """Dato de concreteSections, en SI."""
    angle: float
    points: int

class InputStrength_optionsRequired(TypedDict):
    """Campos obligatorios."""
    crushing: float

class InputStrength_options(InputStrength_optionsRequired, total=False):
    """Dato de concreteSections, en SI."""
    uniform: float
    steel_limit: float
    factors: list[list[float]]
    compression_cap: float
    demands: list[InputSection_demand]
    diagrams: list[InputSection_diagram]

class InputSection_cracks(TypedDict):
    """Dato de concreteSections, en SI."""
    spacing: float
    stiffening: float

class InputService_options(TypedDict, total=False):
    """Dato de concreteSections, en SI."""
    demands: list[InputSection_demand]
    cracks: InputSection_cracks
    bond: InputBond_options
    curvature: InputCurvature_options
    widest_crack: float

class InputWeb_stirrups(TypedDict):
    """Dato de concreteSections, en SI."""
    area: float
    legs: int
    spacing: float
    strength: float

class InputWeb_torsion_options(TypedDict):
    """Dato de concreteSections, en SI."""
    thickness: float
    longitudinal_area: float
    longitudinal_strength: float

class InputWeb_demandRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    shear: float

class InputWeb_demand(InputWeb_demandRequired, total=False):
    """Dato de concreteSections, en SI."""
    torsion: float

class InputDesign_webRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    width: float
    lever_arm: float
    concrete: float
    strut_stress: float

class InputDesign_web(InputDesign_webRequired, total=False):
    """Dato de concreteSections, en SI."""
    strut_cot: float
    stirrups: InputWeb_stirrups
    demands: list[InputWeb_demand]
    torsion: InputWeb_torsion_options
    strut_cot_range: list[float]
    stirrup_options: list[InputWeb_stirrups]

class InputDesign_sectionRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    concrete: str
    shape: InputSection_outline

class InputDesign_section(InputDesign_sectionRequired, total=False):
    """Dato de concreteSections, en SI."""
    centered: bool
    regions: list[InputSection_region]
    bars: list[InputSection_bars]
    strength: InputStrength_options
    service: InputService_options
    webs: list[InputDesign_web]
    shear: InputShear_options
    hinge: InputHinge_options

class InputConcrete_sections_options(TypedDict, total=False):
    """Dato de concreteSections, en SI. Necesita sections o trusses."""
    concretes: list[InputDesign_concrete]
    sections: list[InputDesign_section]
    trusses: list[InputTruss_design]
    steels: list[InputDesign_steel]

class ResultStrength_point(TypedDict):
    """Resultado de concreteSections, en SI."""
    force: list[float]
    factor: float
    angle: float
    face_strain: float
    bar_strain: float
    capped: bool

class ResultStrength_demandRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    utilization: float

class ResultStrength_demand(ResultStrength_demandRequired, total=False):
    """Resultado de concreteSections, en SI."""
    resisted: ResultStrength_point

class ResultStrength_diagram(TypedDict):
    """Resultado de concreteSections, en SI."""
    angle: float
    points: list[ResultStrength_point]

class ResultSection_strength(TypedDict):
    """Resultado de concreteSections, en SI."""
    pure_compression: float
    pure_tension: float
    demands: list[ResultStrength_demand]
    diagrams: list[ResultStrength_diagram]

class ResultBar_state(TypedDict):
    """Resultado de concreteSections, en SI."""
    strain: float
    stress: float

class ResultCrack_width(TypedDict):
    """Resultado de concreteSections, en SI."""
    bar: float
    face: float

class ResultService_demandRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    strains: list[float]
    angle: float
    face_strain: float
    far_strain: float
    concrete_stress: list[float]
    bars: list[ResultBar_state]

class ResultService_demand(ResultService_demandRequired, total=False):
    """Resultado de concreteSections, en SI."""
    stiffness: float
    crack_width: ResultCrack_width
    cracks: ResultCrack_spacing
    mean: ResultMean_strains

class ResultSection_service(TypedDict):
    """Resultado de concreteSections, en SI."""
    demands: list[ResultService_demand]

class ResultWeb_shear(TypedDict):
    """Resultado de concreteSections, en SI."""
    concrete: float
    steel: float
    crushing: float
    total: float

class ResultWeb_torsion(TypedDict):
    """Resultado de concreteSections, en SI."""
    stirrups: float
    longitudinal: float
    crushing: float
    total: float

class ResultWeb_usageRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    stirrups: float
    struts: float
    longitudinal: float

class ResultWeb_usage(ResultWeb_usageRequired, total=False):
    """Resultado de concreteSections, en SI."""
    plain: float

class ResultSection_webRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    strut_cot: float
    shear: ResultWeb_shear
    demands: list[ResultWeb_usage]

class ResultSection_web(ResultSection_webRequired, total=False):
    """Resultado de concreteSections, en SI."""
    torsion: ResultWeb_torsion

class ResultConcrete_sectionRequired(TypedDict):
    """Campos obligatorios."""
    id: str

class ResultConcrete_section(ResultConcrete_sectionRequired, total=False):
    """Resultado de concreteSections, en SI."""
    strength: ResultSection_strength
    service: ResultSection_service
    webs: list[ResultSection_web]
    shear: ResultSection_shear
    chosen: ResultChosen_options

class ConcreteSectionsAnalysis(TypedDict):
    """Selección explícita del análisis concreteSections."""
    method: Literal["concreteSections"]
    options: InputConcrete_sections_options


class InputBond_optionsRequired(TypedDict):
    """Campos obligatorios."""
    depth: float
    cover_factor: float
    bond_factor: float
    tensile_strength: float
    modular_ratio: float
    mean_tension: float

class InputBond_options(InputBond_optionsRequired, total=False):
    """Dato de concrete_design, en SI."""
    least_strain: float


class InputShear_demandRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    shear: list[float]

class InputShear_demand(InputShear_demandRequired, total=False):
    """Dato de concrete_design, en SI."""
    torsion: float


class InputShear_options(TypedDict, total=False):
    """Dato de concrete_design, en SI."""
    y: str
    z: str
    exponent: float
    demands: list[InputShear_demand]
    plain: InputPlain_strength


class InputMember_designRequired(TypedDict):
    """Campos obligatorios."""
    section: str

class InputMember_design(InputMember_designRequired, total=False):
    """Dato de concrete_design, en SI."""
    members: list[int]
    range: list[float]
    strength: list[str]
    service: list[str]
    shear_tension: bool
    slenderness: InputSlenderness_options
    strips: list[str]


class InputConcrete_design(TypedDict, total=False):
    """Dato de concrete_design, en SI. trusses, slabs y footings pueden ir sin concretes
    ni sections."""
    concretes: list[InputDesign_concrete]
    sections: list[InputDesign_section]
    steels: list[InputDesign_steel]
    members: list[InputMember_design]
    deflections: list[InputBeam_deflection]
    capacity_shears: list[InputCapacity_shear]
    joints: list[InputConcrete_joint]
    walls: list[InputWall_design]
    trusses: list[InputTruss_design]
    slabs: list[InputSlab_design]
    footings: list[InputFooting_design]


class ResultCrack_spacing(TypedDict):
    """Resultado de concrete_design, en SI."""
    spacing: float
    stiffening: float
    ratio: float
    cover: float
    diameter: float


class ResultSection_shear(TypedDict):
    """Resultado de concrete_design, en SI."""
    demands: list[ResultWeb_usage]


_ResultMember_strength = TypedDict("_ResultMember_strength", {"from": "str", "position": "float", "utilization": "float", "force": "list[float]"})


class ResultMember_strength(_ResultMember_strength, total=False):
    """Resultado de concrete_design, en SI."""
    side: Literal['maximum', 'minimum']
    resisted: ResultStrength_point


_ResultMember_shear = TypedDict("_ResultMember_shear", {"from": "str", "position": "float", "utilization": "float", "shear": "list[float]", "torsion": "float", "longitudinal": "float"})


class ResultMember_shear(_ResultMember_shear, total=False):
    """Resultado de concrete_design, en SI."""
    side: Literal['maximum', 'minimum']


_ResultMember_stress = TypedDict("_ResultMember_stress", {"from": "str", "position": "float", "force": "list[float]", "stress": "float"})


class ResultMember_stress(_ResultMember_stress, total=False):
    """Resultado de concrete_design, en SI."""
    side: Literal['maximum', 'minimum']


_ResultMember_crack = TypedDict("_ResultMember_crack", {"from": "str", "position": "float", "force": "list[float]", "width": "float"})


class ResultMember_crack(_ResultMember_crack, total=False):
    """Resultado de concrete_design, en SI."""
    side: Literal['maximum', 'minimum']


class ResultMember_unresisted(TypedDict):
    """Resultado de concrete_design, en SI."""
    shear: list[float]
    torsion: float


class ResultConcrete_memberRequired(TypedDict):
    """Campos obligatorios."""
    member: int
    section: str

class ResultConcrete_member(ResultConcrete_memberRequired, total=False):
    """Resultado de concrete_design, en SI."""
    range: list[float]
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    crack_width: ResultMember_crack
    plain: ResultMember_shear
    chosen: ResultChosen_options


class InputHoops_circle(TypedDict):
    """Dato de concrete_design, en SI."""
    kind: Literal['circle']
    diameter: float
    area: float


class InputHoops_spiral(TypedDict):
    """Dato de concrete_design, en SI."""
    kind: Literal['spiral']
    diameter: float
    area: float


class InputHoops_rectangle(TypedDict):
    """Dato de concrete_design, en SI."""
    kind: Literal['rectangle']
    width: float
    height: float
    area_along_width: float
    area_along_height: float
    gaps: list[float]


class InputConcrete_hoops(TypedDict):
    """Dato de concrete_design, en SI."""
    core: InputHoops_circle | InputHoops_spiral | InputHoops_rectangle
    spacing: float
    clear_spacing: float
    strength: float
    longitudinal_area: float


class InputConcrete_manderRequired(TypedDict):
    """Campos obligatorios."""
    kind: Literal['mander']
    strength: float
    peak_strain: float
    modulus: float
    last_strain: float

class InputConcrete_mander(InputConcrete_manderRequired, total=False):
    """Dato de concrete_design, en SI."""
    hoops: InputConcrete_hoops


class InputBar_option(TypedDict):
    """Dato de concrete_design, en SI."""
    area: float
    layout: InputBars_points | InputBars_rectangle | InputBars_circle


class InputCurvature_optionsRequired(TypedDict):
    """Campos obligatorios."""
    tensile_strength: float
    persistence: float

class InputCurvature_options(InputCurvature_optionsRequired, total=False):
    """Dato de concrete_design, en SI."""
    shrinkage: float


class InputPlain_strength(TypedDict, total=False):
    """Dato de concrete_design, en SI."""
    y: float
    z: float
    torsion: float


class InputSlenderness_optionsRequired(TypedDict):
    """Campos obligatorios."""
    stiffness: list[float]

class InputSlenderness_options(InputSlenderness_optionsRequired, total=False):
    """Dato de concrete_design, en SI."""
    length_factors: list[float]
    bow: list[float]


class InputBeam_deflectionRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    members: list[int]
    service: list[str]

class InputBeam_deflection(InputBeam_deflectionRequired, total=False):
    """Dato de concrete_design, en SI."""
    reference: Literal['chord', 'start', 'end']


class ResultMean_strains(TypedDict):
    """Resultado de concrete_design, en SI."""
    strains: list[float]
    cracked: float


class ResultChosen_bars(TypedDict):
    """Resultado de concrete_design, en SI."""
    group: int
    option: int
    area: float
    count: int


class ResultChosen_stirrups(TypedDict):
    """Resultado de concrete_design, en SI."""
    web: str
    option: int
    area: float
    legs: int
    spacing: float


class ResultChosen_options(TypedDict):
    """Resultado de concrete_design, en SI."""
    bars: list[ResultChosen_bars]
    stirrups: list[ResultChosen_stirrups]
    bar_area: float
    enough: bool


_ResultConcrete_deflection = TypedDict("_ResultConcrete_deflection", {"id": "str", "from": "str", "length": "float", "position": "float", "deflection": "list[float]", "cracked": "float"})


class ResultConcrete_deflection(_ResultConcrete_deflection, total=False):
    """Resultado de concrete_design, en SI."""


class InputHinge_optionsRequired(TypedDict):
    """Campos obligatorios."""
    crushing: float

class InputHinge_options(InputHinge_optionsRequired, total=False):
    """Dato de concrete_design, en SI."""
    uniform: float
    steel_limit: float
    factor: float


class InputCapacity_shear(TypedDict):
    """Dato de concrete_design, en SI."""
    id: str
    members: list[int]
    axis: Literal['y', 'z']
    strength: list[str]


class InputJoint_directionRequired(TypedDict):
    """Campos obligatorios."""
    toward: list[float]

class InputJoint_direction(InputJoint_directionRequired, total=False):
    """Dato de concrete_design, en SI."""
    shear_strength: float


class InputConcrete_joint(TypedDict):
    """Dato de concrete_design, en SI."""
    node: int
    strength: list[str]
    directions: list[InputJoint_direction]


_ResultConcrete_capacity_shear = TypedDict("_ResultConcrete_capacity_shear", {"id": "str", "from": "str", "member": "int", "section": "str", "position": "float", "length": "float", "hinges": "list[float]", "loads": "float", "shear": "float", "stirrups": "float", "struts": "float", "plain": "float", "utilization": "float"})


class ResultConcrete_capacity_shear(_ResultConcrete_capacity_shear, total=False):
    """Resultado de concrete_design, en SI."""


_ResultJoint_strength = TypedDict("_ResultJoint_strength", {"from": "str", "columns": "float", "beams": "float", "ratio": "float"})


class ResultJoint_strength(_ResultJoint_strength, total=False):
    """Resultado de concrete_design, en SI."""


_ResultJoint_shear = TypedDict("_ResultJoint_shear", {"from": "str", "chords": "float", "columns": "float", "shear": "float", "utilization": "float"})


class ResultJoint_shear(_ResultJoint_shear, total=False):
    """Resultado de concrete_design, en SI."""


class ResultConcrete_jointRequired(TypedDict):
    """Campos obligatorios."""
    node: int
    toward: list[float]

class ResultConcrete_joint(ResultConcrete_jointRequired, total=False):
    """Resultado de concrete_design, en SI."""
    strength: ResultJoint_strength
    shear: ResultJoint_shear


class InputWall_designRequired(TypedDict):
    """Campos obligatorios."""
    group: str
    section: str
    along: list[float]

class InputWall_design(InputWall_designRequired, total=False):
    """Dato de concrete_design, en SI."""
    stories: list[str]
    origin: list[float]
    strength: list[str]
    service: list[str]
    shear_tension: bool
    shear_factor: float
    slenderness: InputSlenderness_options
    sway: list[list[float]]


_ResultWall_sway = TypedDict("_ResultWall_sway", {"toward": "list[float]", "from": "str", "position": "float", "axial": "float", "depth": "float", "length": "float", "moment": "float"})


class ResultWall_sway(_ResultWall_sway, total=False):
    """Resultado de concrete_design, en SI."""
    side: Literal['maximum', 'minimum']


class ResultConcrete_wallRequired(TypedDict):
    """Campos obligatorios."""
    group: str
    story: str
    section: str

class ResultConcrete_wall(ResultConcrete_wallRequired, total=False):
    """Resultado de concrete_design, en SI."""
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    plain: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    crack_width: ResultMember_crack
    chosen: ResultChosen_options
    gross_compression: ResultMember_stress
    sway: list[ResultWall_sway]


_InputStrip = TypedDict("_InputStrip", {"id": "str", "from": "list[float]", "to": "list[float]"})


class InputStrip(_InputStrip, total=False):
    """Barras y láminas que se leen como una barra, en SI."""
    members: list[InputId]
    shells: list[InputId]
    orientation: list[float]
    positions: list[float]


class ResultStrip(TypedDict):
    """Fuerzas de una banda, en SI."""
    id: str
    stations: list[ResultStation]


class ResultConcrete_stripRequired(TypedDict):
    """Campos obligatorios."""
    strip: str
    section: str

class ResultConcrete_strip(ResultConcrete_stripRequired, total=False):
    """Resultado de concrete_design, en SI."""
    truss: str
    range: list[float]
    strength: ResultMember_strength
    stirrups: ResultMember_shear
    struts: ResultMember_shear
    unresisted: ResultMember_unresisted
    concrete_stress: ResultMember_stress
    steel_stress: ResultMember_stress
    crack_width: ResultMember_crack
    plain: ResultMember_shear
    chosen: ResultChosen_options


class InputTruss_nodeRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    at: list[float]

class InputTruss_node(InputTruss_nodeRequired, total=False):
    """Dato de concrete_design, en SI."""
    size: list[float]
    stress: float


class InputTruss_barRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    nodes: list[str]

class InputTruss_bar(InputTruss_barRequired, total=False):
    """Dato de concrete_design, en SI."""
    compression: float
    tension: float
    strut: bool
    tie: str


class InputTruss_gridRequired(TypedDict):
    """Campos obligatorios."""
    edge: str
    floor: str

class InputTruss_grid(InputTruss_gridRequired, total=False):
    """Dato de concrete_design, en SI."""
    size: list[float]
    steel_ratio: float
    planes: list[float]
    columns: int
    web: str


class InputTruss_concrete(TypedDict):
    """Dato de concrete_design, en SI."""
    thickness: float
    faces: list[float]
    strut_stress: float
    node_stress: float


class InputTruss_tie(TypedDict):
    """Dato de concrete_design, en SI."""
    id: str
    stress: float
    areas: list[float]


class InputTruss_force(TypedDict):
    """Dato de concreteSections, en SI."""
    node: str
    force: list[float]


class InputTruss_demand(TypedDict):
    """Dato de concreteSections, en SI."""
    id: str
    forces: list[InputTruss_force]


class InputTruss_loadRequired(TypedDict):
    """Campos obligatorios."""
    nodes: list[str]

class InputTruss_load(InputTruss_loadRequired, total=False):
    """Dato de concrete_design, en SI."""
    shear: list[str]


class InputSlab_reinforcement(TypedDict):
    """Pernos o ramas verticales que cruzan un perímetro, en SI."""
    area: float
    spacing: float
    strength: float
    strut_cot: float


class InputSlab_perimeterRequired(TypedDict):
    """Campos obligatorios."""
    distance: float
    depth: float
    strength: float

class InputSlab_perimeter(InputSlab_perimeterRequired, total=False):
    """Perímetro de punzonamiento, en SI."""
    reinforcement: InputSlab_reinforcement


class InputSlab_punchingRequired(TypedDict):
    """Campos obligatorios."""
    corners: Literal["rounded", "square"]
    moment_shares: list[float]
    perimeters: list[InputSlab_perimeter]

class InputSlab_punching(InputSlab_punchingRequired, total=False):
    """Punzonamiento de una losa en una columna, en SI."""
    overhang: float
    opening_distance: float


class InputSlab_columnRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    node: int

class InputSlab_column(InputSlab_columnRequired, total=False):
    """Columna de una losa, en SI, con size o diameter."""
    size: list[float]
    diameter: float
    bands: list[float]
    punching: InputSlab_punching


class InputSlab_designRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    shells: list[int]
    along: list[float]
    strength: list[str]

class InputSlab_design(InputSlab_designRequired, total=False):
    """Dato de concrete_design, en SI."""
    across: list[float]
    up: list[float]
    sections: list[str]
    shear_tension: bool
    centers: bool
    service: list[str]
    columns: list[InputSlab_column]


ResultSlab_momentRequired = TypedDict("ResultSlab_momentRequired", {"face": "Literal['bottom', 'top']", "direction": "Literal['along', 'across']", "moment": "float", "from": "str", "shell": "int", "position": "list[float]"})

class ResultSlab_moment(ResultSlab_momentRequired, total=False):
    """Resultado de una losa, en SI."""
    resisted: float
    tension: float
    column: str


ResultSlab_useRequired = TypedDict("ResultSlab_useRequired", {"utilization": "float", "moments": "list[float]", "from": "str", "shell": "int", "position": "list[float]"})

class ResultSlab_use(ResultSlab_useRequired, total=False):
    """Resultado de una losa, en SI."""
    tension: list[float]
    direction: Literal["along", "across"]
    column: str


ResultSlab_tensionRequired = TypedDict("ResultSlab_tensionRequired", {"force": "float", "from": "str", "shell": "int", "position": "list[float]"})

class ResultSlab_tension(ResultSlab_tensionRequired, total=False):
    """Resultado de una losa, en SI."""
    column: str


ResultSlab_shearRequired = TypedDict("ResultSlab_shearRequired", {"force": "float", "from": "str", "shell": "int", "position": "list[float]"})

class ResultSlab_shear(ResultSlab_shearRequired, total=False):
    """Resultado de una losa, en SI."""
    utilization: float


ResultSlab_punching = TypedDict("ResultSlab_punching", {"column": "str", "distance": "float", "length": "float", "from": "str", "shear": "float", "moments": "list[float]", "stress": "float", "point": "list[float]", "resisted": "float", "utilization": "float"})


ResultSlab_stressRequired = TypedDict("ResultSlab_stressRequired", {"stress": "float", "face": "Literal['bottom', 'top']", "direction": "Literal['along', 'across']", "moment": "float", "from": "str", "shell": "int", "position": "list[float]"})

class ResultSlab_stress(ResultSlab_stressRequired, total=False):
    """Resultado de una losa, en SI."""
    tension: float
    column: str


ResultSlab_crackRequired = TypedDict("ResultSlab_crackRequired", {"width": "float", "face": "Literal['bottom', 'top']", "direction": "Literal['along', 'across']", "moment": "float", "from": "str", "shell": "int", "position": "list[float]"})

class ResultSlab_crack(ResultSlab_crackRequired, total=False):
    """Resultado de una losa, en SI."""
    tension: float
    column: str


class ResultSlab_options(TypedDict, total=False):
    """Resultado de una losa, en SI."""
    along: ResultChosen_options
    across: ResultChosen_options


class ResultConcrete_slabRequired(TypedDict):
    """Campos obligatorios."""
    slab: str
    required: list[ResultSlab_moment]

class ResultConcrete_slab(ResultConcrete_slabRequired, total=False):
    """Resultado de concrete_design, en SI."""
    strength: ResultSlab_use
    tension: ResultSlab_tension
    shear: ResultSlab_shear
    punching: list[ResultSlab_punching]
    concrete_stress: ResultSlab_stress
    steel_stress: ResultSlab_stress
    crack_width: ResultSlab_crack
    chosen: ResultSlab_options


class InputFoundation_footingRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    node: int
    size: list[float]
    thickness: float

class InputFoundation_footing(InputFoundation_footingRequired, total=False):
    """Dato de una zapata, en SI."""
    along: list[float]
    offset: list[float]
    weight: float
    water_pressure: float
    passive: float
    depth: float
    overburden: float
    soil: str
    strength: list[str]


class InputFoundation_bearingRequired(TypedDict):
    """Campos obligatorios."""
    methods: list[Literal["terzaghi", "meyerhof", "hansen", "vesic"]]
    cohesion: float
    friction_angle: float
    unit_weight: float

class InputFoundation_bearing(InputFoundation_bearingRequired, total=False):
    """Dato de una zapata, en SI."""
    base_adhesion: float


class InputFoundation_slidingRequired(TypedDict):
    """Campos obligatorios."""
    friction: float

class InputFoundation_sliding(InputFoundation_slidingRequired, total=False):
    """Dato de una zapata, en SI."""
    adhesion: float


class InputFoundation_soilRequired(TypedDict):
    """Campos obligatorios."""
    id: str

class InputFoundation_soil(InputFoundation_soilRequired, total=False):
    """Dato de una zapata, en SI."""
    pressure: float
    sliding: InputFoundation_sliding
    bearing: InputFoundation_bearing


class InputFoundation_indicesRequired(TypedDict):
    """Campos obligatorios."""
    compression: float
    recompression: float
    void_ratio: float

class InputFoundation_indices(InputFoundation_indicesRequired, total=False):
    """Dato de una zapata, en SI."""
    preconsolidation: float
    overconsolidation_ratio: float


class InputFoundation_consolidation(TypedDict, total=False):
    """Dato de una zapata, en SI."""
    volume_compressibility: float
    indices: InputFoundation_indices


class InputFoundation_layerRequired(TypedDict):
    """Campos obligatorios."""
    thickness: float
    modulus: float
    poisson: float
    unit_weight: float

class InputFoundation_layer(InputFoundation_layerRequired, total=False):
    """Dato de una zapata, en SI."""
    consolidation: InputFoundation_consolidation


class InputFoundation_settlement(TypedDict):
    """Dato de una zapata, en SI."""
    service: list[str]
    layers: list[InputFoundation_layer]


class InputFoundation_resistance_factors(TypedDict, total=False):
    """Dato de una zapata, en SI."""
    overturning: float
    sliding: float
    uplift: float
    bearing: float


InputFoundation_weight_factor = TypedDict("InputFoundation_weight_factor", {"from": "str", "factor": "float"})


class InputFoundationsRequired(TypedDict):
    """Campos obligatorios."""
    footings: list[InputFoundation_footing]

class InputFoundations(InputFoundationsRequired, total=False):
    """Dato de una zapata, en SI."""
    soils: list[InputFoundation_soil]
    weight_factors: list[InputFoundation_weight_factor]
    resistance_factors: InputFoundation_resistance_factors
    settlement: InputFoundation_settlement


class InputFooting_designRequired(TypedDict):
    """Campos obligatorios."""
    footing: str
    strength: list[str]

class InputFooting_design(InputFooting_designRequired, total=False):
    """Dato de una zapata, en SI."""
    size: list[float]
    diameter: float
    service: list[str]
    sections: list[str]
    shear_distances: list[float]
    shear_tension: bool
    bands: list[float]
    punching: InputSlab_punching



ResultFooting_pressureRequired = TypedDict("ResultFooting_pressureRequired", {"from": "str", "pressure": "float", "point": "list[float]"})

class ResultFooting_pressure(ResultFooting_pressureRequired, total=False):
    """Resultado de una zapata, en SI."""
    utilization: float


ResultFooting_contact = TypedDict("ResultFooting_contact", {"from": "str", "fraction": "float"})


ResultFooting_check = TypedDict("ResultFooting_check", {"from": "str", "demand": "float", "resisted": "float", "utilization": "float"})


ResultFooting_bearing = TypedDict("ResultFooting_bearing", {"method": "Literal['terzaghi', 'meyerhof', 'hansen', 'vesic']", "from": "str", "pressure": "float", "area": "float", "demand": "float", "resisted": "float", "utilization": "float"})


ResultFooting_settlement = TypedDict("ResultFooting_settlement", {"from": "str", "pressure": "float", "immediate": "float", "consolidation": "float", "total": "float"})


ResultFooting_distortion = TypedDict("ResultFooting_distortion", {"from": "str", "other": "str", "settlement": "float", "distance": "float", "slope": "float"})


class ResultFootingRequired(TypedDict):
    """Campos obligatorios."""
    footing: str

class ResultFooting(ResultFootingRequired, total=False):
    """Resultado de una zapata, en SI."""
    pressure: ResultFooting_pressure
    contact: ResultFooting_contact
    overturning: ResultFooting_check
    sliding: ResultFooting_check
    uplift: ResultFooting_check
    bearing: list[ResultFooting_bearing]
    settlement: ResultFooting_settlement
    distortion: ResultFooting_distortion
    unstable: list[str]


ResultFooting_bendingRequired = TypedDict("ResultFooting_bendingRequired", {"direction": "Literal['along', 'across']", "face": "Literal['bottom', 'top']", "from": "str", "moment": "float"})

class ResultFooting_bending(ResultFooting_bendingRequired, total=False):
    """Resultado de una zapata, en SI."""
    tension: float
    resisted: float
    utilization: float


ResultFooting_shearRequired = TypedDict("ResultFooting_shearRequired", {"direction": "Literal['along', 'across']", "from": "str", "force": "float"})

class ResultFooting_shear(ResultFooting_shearRequired, total=False):
    """Resultado de una zapata, en SI."""
    resisted: float
    utilization: float


ResultFooting_punching = TypedDict("ResultFooting_punching", {"distance": "float", "length": "float", "from": "str", "shear": "float", "moments": "list[float]", "stress": "float", "point": "list[float]", "resisted": "float", "utilization": "float"})


ResultFooting_stress = TypedDict("ResultFooting_stress", {"stress": "float", "direction": "Literal['along', 'across']", "face": "Literal['bottom', 'top']", "from": "str", "moment": "float"})


ResultFooting_crack = TypedDict("ResultFooting_crack", {"width": "float", "direction": "Literal['along', 'across']", "face": "Literal['bottom', 'top']", "from": "str", "moment": "float"})


class ResultConcrete_footingRequired(TypedDict):
    """Campos obligatorios."""
    footing: str
    bending: list[ResultFooting_bending]
    shear: list[ResultFooting_shear]

class ResultConcrete_footing(ResultConcrete_footingRequired, total=False):
    """Resultado de una zapata, en SI."""
    punching: list[ResultFooting_punching]
    concrete_stress: ResultFooting_stress
    steel_stress: ResultFooting_stress
    crack_width: ResultFooting_crack
    chosen: ResultSlab_options
    unstable: list[str]



class InputTruss_slendernessRequired(TypedDict):
    """Campos obligatorios."""
    stiffness: float

class InputTruss_slenderness(InputTruss_slendernessRequired, total=False):
    """Dato de concrete_design, en SI."""
    length_factor: float
    bow: float


class InputTruss_designRequired(TypedDict):
    """Campos obligatorios."""
    id: str

class InputTruss_design(InputTruss_designRequired, total=False):
    """Dato de concrete_design y concreteSections, en SI."""
    strips: list[str]
    across: Literal['y', 'z']
    nodes: list[InputTruss_node]
    bars: list[InputTruss_bar]
    supports: list[str]
    loads: list[InputTruss_load]
    strength: list[str]
    grid: InputTruss_grid
    concrete: InputTruss_concrete
    ties: list[InputTruss_tie]
    section: str
    slenderness: InputTruss_slenderness
    demands: list[InputTruss_demand]


class ResultTruss_bar_forceRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    force: float
    utilization: float

class ResultTruss_bar_force(ResultTruss_bar_forceRequired, total=False):
    """Resultado de una celosía, en SI."""
    nodes: list[str]


class ResultTruss_node_useRequired(TypedDict):
    """Campos obligatorios."""
    id: str
    utilization: float

class ResultTruss_node_use(ResultTruss_node_useRequired, total=False):
    """Resultado de una celosía, en SI."""
    at: list[float]
    size: list[float]


class ResultTruss_outsideRequired(TypedDict):
    """Campos obligatorios."""
    shear: float
    moment: float
    torsion: float

class ResultTruss_outside(ResultTruss_outsideRequired, total=False):
    """Resultado de una celosía, en SI."""
    utilization: float


class ResultChosen_tie(TypedDict):
    """Resultado de una celosía, en SI."""
    id: str
    option: int
    area: float


class ResultChosen_ties(TypedDict):
    """Resultado de una celosía, en SI."""
    ties: list[ResultChosen_tie]
    volume: float
    enough: bool


ResultConcrete_trussRequired = TypedDict("ResultConcrete_trussRequired", {"truss": "str", "from": "str", "utilization": "float", "bars": "list[ResultTruss_bar_force]"})

class ResultConcrete_truss(ResultConcrete_trussRequired, total=False):
    """Resultado de concrete_design y concreteSections, en SI."""
    strip: str
    force: list[float]
    nodes: list[ResultTruss_node_use]
    outside: ResultTruss_outside
    chosen: ResultChosen_ties
