"""Tipos públicos de los documentos JSON del motor.

Los de engine-input/1 y results/1 salen de sus esquemas en _schema_types.py. Aquí están los demás:
capacidades, métodos, progreso y validación. Los campos opcionales se omiten.
"""
from __future__ import annotations

from typing import Literal, TypeAlias, TypedDict

from ._schema_types import *  # noqa: F403
from ._schema_types import ResultDiagnostic

JSONValue: TypeAlias = "None | bool | int | float | str | list[JSONValue] | dict[str, JSONValue]"
JSONDocument: TypeAlias = dict[str, JSONValue]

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

class UsageFinding(TypedDict):
    kind: Literal["unknown_path", "already_available", "undecided_area", "undeclared_use",
                  "contradiction", "incomplete_feature", "repeated_feature"]
    feature: str | None
    path: str | None
    cause: str


class UsageReport(TypedDict):
    """Diferencias entre una aplicación y el motor: usage-report/1."""
    schema: Literal["usage-report/1"]
    app: str
    engine_version: str
    ok: bool
    used: list[str]
    not_used: list[str]
    findings: list[UsageFinding]


class MatrixPart(TypedDict, total=False):
    """Una sola de ellas."""
    member: int
    shell: int
    cell: int


class MatrixEntries(TypedDict):
    """Fila, columna y valor de lo que no es cero, desde cero."""
    rows: list[int]
    cols: list[int]
    values: list[float]


class MatrixLoads(TypedDict):
    case: str
    values: list[float]


class MatrixJoint(TypedDict):
    node: int
    member: int
    position: float


class _MatrixLocalRequired(TypedDict):
    axes: list[list[float]]
    order: int
    displacements: MatrixEntries
    entries: MatrixEntries


class MatrixLocal(_MatrixLocalRequired, total=False):
    """Una pieza en sus ejes: sus fuerzas de extremo son k d - loads, con d = T u."""
    loads: list[MatrixLoads]


class _MatricesRequired(TypedDict):
    schema: Literal["matrices/1"]
    engine_version: str
    input_sha256: str | None
    status: Literal["ok", "warning", "invalid", "unsupported", "notConverged", "unstable",
                    "cancelled", "timeout", "internalError"]
    diagnostics: list[ResultDiagnostic]


class MatricesDocument(_MatricesRequired, total=False):
    """Ecuaciones de un modelo o de una pieza: matrices/1."""
    matrix: Literal["stiffness", "mass", "geometric"]
    part: MatrixPart
    free: bool
    order: int
    dofs: list[tuple[int, Literal["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]]]
    entries: MatrixEntries
    loads: list[MatrixLoads]
    joints: list[MatrixJoint]
    local: MatrixLocal


class ValidationReport(TypedDict):
    """Diagnósticos topológicos, sin comprobar estabilidad."""
    diagnostics: list[ResultDiagnostic]
