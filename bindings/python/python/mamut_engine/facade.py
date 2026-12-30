"""Fachada Python tipada: transporte, contratos y procedencia, sin física."""
from __future__ import annotations

from collections.abc import Iterable, Mapping
from copy import deepcopy
from dataclasses import dataclass, field
import json
from functools import lru_cache
from typing import Any, Callable, Literal, ParamSpec, TypeAlias, TypeVar, cast

from . import _native
from . import _validation as checks
from .arrays import ArrayResults, export
from .connection_views import Connections, JoinedConnection
from .masonry_views import Masonry, MasonryDesign
from .solid_views import Solids
from .staged_views import Staged
from .views import (
    CableNetwork, PowerLine,
    BucklingMode, CaseResults, ConcreteCapacityShear, ConcreteDeflection, ConcreteFooting, ConcreteJoint, ConcreteMember, ConcreteSlab, ConcreteStrap, ConcreteStrip, ConcreteTruss, ConcreteWall, Envelope, Footing, Mode, Pile, PileGroup, PushoverCurve, ProppedWall, RetainingWall, Scale,
    ElevatedTank, GravityDam, Silo, TankCells, TankFlotation, TankLiquid, TankWall, SteelMember, SteelProfile, LoadEnvelope,
    AnchorLength, ExcavationBottom, ExcavationPiping, InfiniteSlope, LiquefactionProfile, SheetWall,
    RecordSpectrum, SiteColumn, Slope, SoilTest, StoneColumns, RigidInclusions, SoilStructure,
    SeismicCombination,
    SeismicForces, Story, TimeHistory, Harmonic, Footfall, MovingLoads, RandomVibration,
)
from .errors import (
    AnalysisError, Cancelled, EngineError, InternalEngineError, InvalidInputError,
    NotConverged, StaleResultsError, Unstable, Unsupported,
)
from .types import (
    Capabilities, CaseDisplacements, JSONDocument, JSONValue, ModelDocument, Progress,
    ResultDiagnostic, ResultsDocument, ResultStaged_result, MatricesDocument, MatrixPart, UsageReport, ValidationReport, VersionInfo,
)
from .units import Units, UnitSystem

_P = ParamSpec("_P")
_T = TypeVar("_T")


def _translate(err: Any) -> EngineError:
    code: str = getattr(err, "code", "ENG-E-0012")
    cls = {"ENG-E-0006": Unstable, "ENG-E-0007": NotConverged,
           "ENG-E-0013": Unsupported, "ENG-E-0009": Unsupported,
           "API-I-CANCELLED": Cancelled, "ENG-E-0012": InternalEngineError}.get(code)
    if cls is None:
        cls = AnalysisError if isinstance(err, _native.AnalysisError) else InvalidInputError
    document: str | None = getattr(err, "document", None)
    diagnostics: list[ResultDiagnostic] = getattr(err, "diagnostics", [])
    first = next((d for d in diagnostics if d["severity"] == "error"), None)
    result = cls(getattr(err, "cause", str(err)), code=code,
                 entities=deepcopy(getattr(err, "entities", [])),
                 severity=first["severity"] if first else "error",
                 details=cast(JSONDocument, deepcopy(first)) if first else {})
    result.document = document
    result.diagnostics = deepcopy(diagnostics)
    if document is not None:
        try:
            result.results = Results.from_json(document)
        except EngineError:
            # La interpretación secundaria nunca oculta el fallo original.
            # document y diagnostics conservan toda la salida recibida.
            pass
    return result


def _call(function: Callable[_P, _T], *args: _P.args, **kwargs: _P.kwargs) -> _T:
    try:
        return function(*args, **kwargs)
    except _native.EngineError as err:
        raise _translate(err) from None


def version() -> VersionInfo:
    """Versión del motor y contratos, sin información local del entorno."""
    return cast(VersionInfo, _call(_native.version))


def capabilities() -> Capabilities:
    """Operaciones, elementos y métodos realmente disponibles en Rust."""
    return cast(Capabilities, _call(_native.capabilities))


def check_usage(declaration: Mapping[str, Any],
                documents: Iterable[ModelLike] = ()) -> UsageReport:
    """Compara lo que una aplicación declara, un engine-usage/1, con lo que tiene este motor.

    documents son modelos que la aplicación escribe, como los de sus pruebas: lo que llevan debe
    estar declarado."""
    return cast(UsageReport, _call(
        _native.check_usage, json.dumps(declaration), [_input(d) for d in documents]))


def schema(name: str, version: int | None = None) -> JSONDocument:
    """Schema local: schema('engine-input', 1) o schema('engine-input/1')."""
    if not isinstance(name, str) or (version is not None and type(version) is not int):
        raise checks.invalid("schema requiere nombre str y versión int")
    if version is not None:
        if "/" in name:
            raise checks.invalid("use nombre sin versión cuando especifica version")
        name = f"{name}/{version}"
    return cast(JSONDocument, _call(_native.schema, name))


@lru_cache(maxsize=2)
def _structure(name: str) -> Callable[[object, str], None]:
    """Comprobador del schema name; los resultados admiten campos de versiones posteriores."""
    return checks.structure(cast(dict[str, Any], schema(name)), extensions=name == "results/1")


def _language(lang: str) -> None:
    """Validate language before crossing the native boundary."""
    if not isinstance(lang, str) or lang not in ("en", "es", "pt"):
        raise checks.invalid('lang must be "en", "es", or "pt"')


def explain(code: str, *, lang: str = "en") -> str:
    """Explicación original del catálogo engine-api; código ausente es error."""
    if not isinstance(code, str):
        raise checks.invalid("code debe ser str")
    _language(lang)
    return _call(_native.explain, code, lang=lang)


@dataclass
class Model:
    """Documento engine-input/1 mutable y explícito, incluido el trabajo.

    data conserva ids, orden y campos opcionales. No añade unidades, gravedad,
    orientación, masas ni opciones físicas; Rust decide la semántica numérica.
    """

    data: ModelDocument

    def __post_init__(self) -> None:
        _input(self)

    @classmethod
    def from_json(cls, source: str) -> Model:
        """Lee JSON estricto sin coerciones ni claves duplicadas."""
        return cls(cast(ModelDocument, checks.parse(source)))

    @classmethod
    def from_toml(cls, source: str) -> Model:
        """Lee el texto de un modelo en TOML; un error dice la línea y la columna.

            engine.run(engine.Model.from_toml(Path("portico.toml").read_text()))
        """
        if not isinstance(source, str):
            raise checks.invalid("from_toml requiere el texto del documento")
        return cls.from_json(_call(_native.toml_to_json, source))

    @classmethod
    def from_dict(cls, document: ModelDocument) -> Model:
        """Conserva la referencia mutable para detectar cambios después de run."""
        return cls(document)

    def to_dict(self) -> ModelDocument:
        """Copia independiente sin perder campos opcionales u orden."""
        _input(self)
        return deepcopy(self.data)

    def to_toml(self) -> str:
        """El modelo en TOML, con las listas ordenadas por id. from_toml lo lee."""
        return _call(_native.json_to_toml, _input(self))

    def to_json(self) -> str:
        """JSON canónico del motor: -0.0 → 0.0, f64, orden de arrays intacto."""
        return _canonical(_input(self))

    @property
    def input_sha256(self) -> str:
        """Huella RFC 8785/JCS de engine-api; no hashea to_json()."""
        return _fingerprint(_input(self))


ModelLike: TypeAlias = Model | ModelDocument | str


_MEMBER_LOADS = ("member_loads", "member_trapezoidal_loads", "member_point_loads",
                 "temperature_loads", "surface_loads", "pressure_loads", "area_loads",
                 "shell_temperatures", "varying_loads", "edge_loads")


def _input(model: ModelLike) -> str:
    if isinstance(model, str):
        source = model
        document = checks.parse(model)
    else:
        document = cast(JSONDocument, model.data if isinstance(model, Model) else model)
        if type(document) is not dict:
            raise checks.invalid("model debe ser Model, documento dict o JSON str")
        source = checks.dumps(document)
    checks.contract(document, "engine-input/1")
    _structure("engine-input/1")(document, "$")
    cases = cast(list[dict[str, Any]], document["cases"])
    if sum(
        len(c["loads"]) + sum(len(c.get(key, [])) for key in _MEMBER_LOADS)
        for c in cases
    ) > checks.MAX_LOADS:
        raise checks.invalid(f"máximo total {checks.MAX_LOADS} registros de cargas", "$.cases")
    for analysis in cast(list[dict[str, Any]], document["analyses"]):
        options = analysis.get("options", {})
        if options.get("mode_count", 0) * len(options.get("directions", [])) > 16384:
            raise checks.invalid("mode_count * directions supera 16384", "$.analyses")
    return source


def _canonical(source: str) -> str:
    return _call(_native.canonical_json, source)


def _fingerprint(source: str) -> str:
    return _call(_native.input_sha256, source)


@dataclass(frozen=True)
class Results:
    """Snapshot results/1 con JSON original y vínculo al input de run.

    Los accesos comprueban stale; las copias exportadas son independientes.
    Los documentos incompletos pueden inspeccionarse desde EngineError.results,
    con partial=True, pero run nunca los devuelve como éxito.

    case, combination, modes, buckling_modes, envelopes, time_history, harmonic,
    random_vibration, moving_loads, footfall y pushover usan las unidades de units;
    data, to_json, to_dict, to_arrays y to_numpy dan el documento, siempre en SI.
    """

    _document: str = field(repr=False)
    _data: ResultsDocument = field(repr=False)
    _source: ModelLike | None = field(default=None, repr=False, compare=False)
    _fingerprint: str | None = field(default=None, repr=False, compare=False)
    _units: Units | None = field(default=None, repr=False, compare=False)

    @classmethod
    def from_json(cls, source: str, *, model: ModelLike | None = None) -> Results:
        """Importa results/1 preservando bytes y extensiones opcionales.

        Si se proporciona model, comprueba input_sha256 y vincula los accesos.
        Sin model solo conserva la procedencia declarada, no la autentica.
        """
        document = checks.parse(source, bounded=False)
        checks.contract(document, "results/1")
        _structure("results/1")(document, "$")
        digest = document["input_sha256"]
        if digest is not None and (not isinstance(digest, str) or len(digest) != 64
                                   or any(c not in "0123456789abcdef" for c in digest)):
            raise checks.invalid("input_sha256 debe ser SHA-256 hexadecimal o null")
        result = cls(source, cast(ResultsDocument, document), model, digest)
        result.assert_current(model)
        return result

    @property
    def is_stale(self) -> bool:
        """True si cambió el input original, incluso si ahora es inválido."""
        source = self._source
        if source is None or isinstance(source, str):
            return False  # Un str es inmutable: run y from_json ya comprobaron su huella.
        # La huella igual identifica el input que ya se validó.
        data = source.data if isinstance(source, Model) else source
        try:
            return _fingerprint(checks.dumps(data)) != self._fingerprint
        except EngineError:
            return True

    def assert_current(self, model: ModelLike | None = None) -> None:
        """Verifica el vínculo o un input externo; falla con PY-E-STALE."""
        stale = self.is_stale
        if model is not None:
            try:
                stale = stale or _fingerprint(_input(model)) != self._fingerprint
            except EngineError:
                stale = True
        if stale:
            raise StaleResultsError("Results pertenece a otro estado del input",
                                    code="PY-E-STALE",
                                    details={"input_sha256": self._fingerprint})

    @property
    def data(self) -> ResultsDocument:
        """Copia tipada del documento completo, tras verificar stale."""
        self.assert_current()
        # Releer el JSON da otra copia independiente y cuesta menos que deepcopy.
        return cast(ResultsDocument, json.loads(self._document))

    def to_dict(self) -> ResultsDocument:
        """Exporta todos los campos y su orden sin alterar el snapshot."""
        return self.data

    def to_json(self) -> str:
        """Devuelve exactamente el JSON recibido de Rust o de from_json."""
        self.assert_current()
        return self._document

    def to_arrays(self) -> ArrayResults:
        """Exporta tablas con listas independientes, IDs, GDL, unidades y estado."""
        return export(self.data, numpy=False)

    def to_numpy(self) -> ArrayResults:
        """Exporta copias ndarray float64 C; requiere mamut-engine[numpy]."""
        return export(self.data, numpy=True)

    @property
    def units(self) -> UnitSystem:
        """Sistema de unidades de los resultados: el de la Structure, o SI."""
        return "SI" if self._units is None else self._units.system

    @property
    def _scale(self) -> Scale | None:
        return None if self._units is None else Scale(self._units, self._data["members"])

    def case(self, name: str) -> CaseResults:
        """Resultados de un caso de carga; KeyError si no existe."""
        self.assert_current()
        for case in self._data["cases"]:
            if case["case"] == name:
                return CaseResults(case, self._scale)
        raise KeyError(f"no hay caso {name!r}; hay {[c['case'] for c in self._data['cases']]}")

    def combination(self, id: str) -> CaseResults:
        """Resultados de una combinación; en P-Delta, "pDelta" suma gravedad y lateral."""
        self.assert_current()
        items = self._data["combinations"]
        for combination in items:
            if combination["id"] == id:
                return CaseResults(combination["results"], self._scale)
        raise KeyError(f"no hay combinación {id!r}; hay {[c['id'] for c in items]}")

    @property
    def stories(self) -> list[Story]:
        """Pisos del modelo, con su masa y sus centros."""
        self.assert_current()
        scale = self._scale
        return [Story(story, scale) for story in self._data.get("stories", [])]

    def story(self, id: str) -> Story:
        """Un piso del modelo; KeyError si no existe."""
        for story in self.stories:
            if story.id == id:
                return story
        raise KeyError(f"no hay piso {id!r}; hay {[s.id for s in self.stories]}")

    def seismic_load(self, case: str) -> SeismicForces:
        """Fuerza lateral equivalente de un caso con seismic_load; KeyError si no la tiene."""
        self.assert_current()
        items = self._data.get("seismic_loads", [])
        for load in items:
            if load["case"] == case:
                return SeismicForces(load, self._scale)
        raise KeyError(f"no hay carga sísmica en {case!r}; hay {[l['case'] for l in items]}")

    @property
    def seismic_combinations(self) -> list[SeismicCombination]:
        """Las combinations de response_spectrum, en su orden."""
        self.assert_current()
        items = self._data.get("seismic_combinations", [])
        return [SeismicCombination(item, self._scale) for item in items]

    def seismic_combination(self, id: str) -> SeismicCombination:
        """Cargas estáticas junto con el espectro; KeyError si no existe."""
        items = self.seismic_combinations
        for item in items:
            if item.id == id:
                return item
        raise KeyError(f"no hay combinación con sismo {id!r}; hay {[c.id for c in items]}")

    @property
    def concrete_members(self) -> list[ConcreteMember]:
        """Barras de Structure.concrete_design con sus secciones, en el orden pedido."""
        self.assert_current()
        items = self._data.get("concrete_members", [])
        return [ConcreteMember(item, self._scale) for item in items]

    @property
    def concrete_sections(self) -> list[ConcreteSection]:
        """Secciones de concreteSections o de Structure.concrete_design, en el orden pedido."""
        self.assert_current()
        items = self._data.get("concrete_sections", [])
        return [ConcreteSection(item, self._scale) for item in items]

    @property
    def concrete_strips(self) -> list[ConcreteStrip]:
        """Bandas de Structure.concrete_design con sus secciones, en el orden pedido."""
        self.assert_current()
        items = self._data.get("concrete_strips", [])
        return [ConcreteStrip(item, self._scale) for item in items]

    @property
    def concrete_walls(self) -> list[ConcreteWall]:
        """Muros de Structure.concrete_design, uno por muro y piso."""
        self.assert_current()
        items = self._data.get("concrete_walls", [])
        return [ConcreteWall(item, self._scale) for item in items]

    @property
    def concrete_trusses(self) -> list[ConcreteTruss]:
        """Bielas y tirantes: uno por celosía y banda de Structure.concrete_design, o uno por
        celosía y demanda de concreteSections."""
        self.assert_current()
        items = self._data.get("concrete_trusses", [])
        return [ConcreteTruss(item, self._scale) for item in items]

    @property
    def concrete_slabs(self) -> list[ConcreteSlab]:
        """Losas de Structure.concrete_design, en el orden pedido."""
        self.assert_current()
        items = self._data.get("concrete_slabs", [])
        # El control de un pushover puede ser un giro.
        curve = self._data.get("pushover")
        turns = curve is not None and curve["control"].get("dof", "U")[0] == "R"
        return [ConcreteSlab(item, self._scale, turns) for item in items]

    @property
    def footings(self) -> list[Footing]:
        """Zapatas de Structure.foundations frente a su suelo, en el orden pedido."""
        self.assert_current()
        items = self._data.get("footings", [])
        return [Footing(item, self._scale) for item in items]

    @property
    def concrete_footings(self) -> list[ConcreteFooting]:
        """Barras, cortante y punzonamiento de las zapatas de Structure.concrete_design."""
        self.assert_current()
        items = self._data.get("concrete_footings", [])
        return [ConcreteFooting(item, self._scale) for item in items]

    @property
    def concrete_straps(self) -> list[ConcreteStrap]:
        """Vigas de enlace de Structure.concrete_design, en el orden pedido."""
        self.assert_current()
        items = self._data.get("concrete_straps", [])
        return [ConcreteStrap(item, self._scale) for item in items]

    @property
    def retaining_walls(self) -> list[RetainingWall]:
        """Muros de contención de retainingWalls, en el orden pedido."""
        self.assert_current()
        items = self._data.get("retaining_walls", [])
        return [RetainingWall(item, self._scale) for item in items]

    @property
    def propped_walls(self) -> list[ProppedWall]:
        """Muros de propped_walls de retainingWalls, en el orden pedido."""
        self.assert_current()
        return [ProppedWall(item, self._scale) for item in self._data.get("propped_walls", [])]

    @property
    def connections(self) -> Connections:
        """Piezas de connections o de Structure.connection_design, una lista por tipo."""
        self.assert_current()
        return Connections(self._data.get("connections", {}), self._scale)

    @property
    def connection_design(self) -> list[JoinedConnection]:
        """Conexiones de Structure.connection_design, en el orden pedido."""
        self.assert_current()
        items = self._data.get("connection_design", [])
        return [JoinedConnection(item, self._scale) for item in items]

    @property
    def cable_networks(self) -> list[CableNetwork]:
        """Redes de cables y barras de cableNetwork, en el orden pedido."""
        self.assert_current()
        items = self._data.get("cable_networks", [])
        return [CableNetwork(item, self._scale) for item in items]

    @property
    def power_lines(self) -> list[PowerLine]:
        """Líneas eléctricas de powerLines, en el orden pedido."""
        self.assert_current()
        items = self._data.get("power_lines", [])
        return [PowerLine(item, self._scale) for item in items]

    @property
    def tank_walls(self) -> list[TankWall]:
        """Paredes cilíndricas de tanks, en el orden pedido."""
        self.assert_current()
        items = self._data.get("tank_walls", [])
        return [TankWall(item, self._scale) for item in items]

    @property
    def tank_cells(self) -> list[TankCells]:
        """Depósitos rectangulares por celdas de tanks, en el orden pedido."""
        self.assert_current()
        items = self._data.get("tank_cells", [])
        return [TankCells(item, self._scale) for item in items]

    @property
    def tank_flotation(self) -> list[TankFlotation]:
        """Flotación de tanks, en el orden pedido."""
        self.assert_current()
        items = self._data.get("tank_flotation", [])
        return [TankFlotation(item, self._scale) for item in items]

    @property
    def tank_liquids(self) -> list[TankLiquid]:
        """Líquidos en sismo de tanks, en el orden pedido."""
        self.assert_current()
        items = self._data.get("tank_liquids", [])
        return [TankLiquid(item, self._scale) for item in items]

    @property
    def elevated_tanks(self) -> list[ElevatedTank]:
        """Depósitos elevados de tanks, en el orden pedido."""
        self.assert_current()
        items = self._data.get("elevated_tanks", [])
        return [ElevatedTank(item, self._scale) for item in items]

    @property
    def composite_beams(self) -> list[CompositeBeam]:
        """Vigas de composite_beams, en el orden pedido."""
        self.assert_current()
        items = self._data.get("composite_beams", [])
        return [CompositeBeam(item, self._scale) for item in items]

    @property
    def silos(self) -> list[Silo]:
        """Silos de silos, en el orden pedido."""
        self.assert_current()
        items = self._data.get("silos", [])
        return [Silo(item, self._scale) for item in items]

    @property
    def gravity_dams(self) -> list[GravityDam]:
        """Presas de gravityDams, en el orden pedido."""
        self.assert_current()
        items = self._data.get("gravity_dams", [])
        return [GravityDam(item, self._scale) for item in items]

    @property
    def masonry(self) -> Masonry:
        """Muros, edificios, rellenos y fachadas de masonry; vacío con otro método."""
        self.assert_current()
        return Masonry(self._data.get("masonry", {}), self._scale)

    @property
    def masonry_design(self) -> MasonryDesign:
        """Mampostería de Structure.masonry_design; vacía sin ella."""
        self.assert_current()
        return MasonryDesign(self._data.get("masonry_design", {}), self._scale)

    @property
    def staged(self) -> Staged:
        """Tendones, columnas y cambios de Structure.staged_construction; vacío con otro método."""
        self.assert_current()
        empty: ResultStaged_result = {"stages": []}
        return Staged(self._data.get("staged", empty), self._scale)

    @property
    def solids(self) -> Solids:
        """Filtración, calor, etapas y factores de seguridad de solids; vacío con otro método."""
        self.assert_current()
        return Solids(self._data.get("solids", {}), self._scale)

    @property
    def steel_profiles(self) -> list[SteelProfile]:
        """Propiedades de los perfiles de acero, en el orden dado."""
        self.assert_current()
        items = self._data.get("steel_profiles", [])
        return [SteelProfile(item, self._scale) for item in items]

    @property
    def steel_members(self) -> list[SteelMember]:
        """Barras de acero de steelMembers o Structure.steel_design, en el orden pedido."""
        self.assert_current()
        items = self._data.get("steel_members", [])
        return [SteelMember(item, self._scale) for item in items]

    @property
    def load_envelopes(self) -> list[LoadEnvelope]:
        """Envolventes de Structure.load_envelope, en el orden pedido."""
        self.assert_current()
        return [LoadEnvelope(item, self._scale) for item in self._data.get("load_envelopes", [])]

    @property
    def slopes(self) -> list[Slope]:
        """Taludes de slopes, en el orden pedido."""
        self.assert_current()
        return [Slope(item, self._scale) for item in self._data.get("slopes", [])]

    @property
    def infinite_slopes(self) -> list[InfiniteSlope]:
        """Taludes largos de slopes, en el orden pedido."""
        self.assert_current()
        items = self._data.get("infinite_slopes", [])
        return [InfiniteSlope(item, self._scale) for item in items]

    @property
    def liquefaction(self) -> list[LiquefactionProfile]:
        """Perfiles de liquefaction, en el orden pedido."""
        self.assert_current()
        items = self._data.get("liquefaction", [])
        return [LiquefactionProfile(item, self._scale) for item in items]

    @property
    def sheet_walls(self) -> list[SheetWall]:
        """Pantallas de sheetWalls, en el orden pedido."""
        self.assert_current()
        return [SheetWall(item, self._scale) for item in self._data.get("sheet_walls", [])]

    @property
    def excavation_bottoms(self) -> list[ExcavationBottom]:
        """Fondos de excavación de sheetWalls, en el orden pedido."""
        self.assert_current()
        return [ExcavationBottom(b["bottom"], b["bearing_factor"], b["bjerrum_eide"],
                                 b.get("terzaghi"))
                for b in self._data.get("excavation_bottoms", [])]

    @property
    def excavation_piping(self) -> list[ExcavationPiping]:
        """Sifonamientos de sheetWalls, en el orden pedido."""
        self.assert_current()
        items = self._data.get("excavation_piping", [])
        return [ExcavationPiping(p["piping"], p["exit_factor"], p["prism_factor"]) for p in items]

    @property
    def anchor_lengths(self) -> list[AnchorLength]:
        """Anclajes de sheetWalls, en el orden pedido."""
        self.assert_current()
        scale = self._scale
        return [AnchorLength(a["anchor"], a["free_length"] if scale is None
                             else scale.units.from_si(a["free_length"], "length"))
                for a in self._data.get("anchor_lengths", [])]

    @property
    def site_response(self) -> list[SiteColumn]:
        """Columnas de siteResponse, en el orden pedido."""
        self.assert_current()
        items = self._data.get("site_response", [])
        return [SiteColumn(item, self._scale) for item in items]

    @property
    def record_spectra(self) -> list[RecordSpectrum]:
        """Espectros de recordSpectrum: los amortiguamientos de cada registro, en su orden."""
        self.assert_current()
        return [RecordSpectrum(item, self._scale) for item in self._data.get("record_spectra", [])]

    @property
    def soil_tests(self) -> list[SoilTest]:
        """Ensayos de soilTests, por clases y en el orden pedido."""
        self.assert_current()
        return [SoilTest(item, self._scale) for item in self._data.get("soil_tests", [])]

    @property
    def stone_columns(self) -> list[StoneColumns]:
        """Mallas de columnas de grava de groundImprovement, en el orden pedido."""
        self.assert_current()
        return [StoneColumns(item, self._scale) for item in self._data.get("stone_columns", [])]

    @property
    def rigid_inclusions(self) -> list[RigidInclusions]:
        """Mallas de inclusiones rígidas de groundImprovement, en el orden pedido."""
        self.assert_current()
        return [RigidInclusions(item, self._scale)
                for item in self._data.get("rigid_inclusions", [])]

    @property
    def soil_structure(self) -> list[SoilStructure]:
        """Cimentaciones de soilStructure, en el orden pedido."""
        self.assert_current()
        return [SoilStructure(item, self._scale) for item in self._data.get("soil_structure", [])]

    @property
    def piles(self) -> list[Pile]:
        """Pilotes solos de piles, en el orden pedido."""
        self.assert_current()
        return [Pile(item, self._scale) for item in self._data.get("piles", [])]

    @property
    def pile_groups(self) -> list[PileGroup]:
        """Grupos con encepado de piles, en el orden pedido."""
        self.assert_current()
        return [PileGroup(item, self._scale) for item in self._data.get("pile_groups", [])]

    @property
    def concrete_deflections(self) -> list[ConcreteDeflection]:
        """Mayor flecha de cada viga de Structure.concrete_design en cada caso."""
        self.assert_current()
        items = self._data.get("concrete_deflections", [])
        return [ConcreteDeflection(item, self._scale) for item in items]

    @property
    def concrete_capacity_shears(self) -> list[ConcreteCapacityShear]:
        """Cortante de cada fila de barras con rótulas en sus extremos."""
        self.assert_current()
        items = self._data.get("concrete_capacity_shears", [])
        return [ConcreteCapacityShear(item, self._scale) for item in items]

    @property
    def concrete_joints(self) -> list[ConcreteJoint]:
        """Nudos de Structure.concrete_design, uno por dirección."""
        self.assert_current()
        items = self._data.get("concrete_joints", [])
        return [ConcreteJoint(item, self._scale) for item in items]

    @property
    def modes(self) -> list[Mode]:
        """Modos de vibración, por frecuencia ascendente."""
        self.assert_current()
        scale = self._scale
        return [Mode(mode, scale) for mode in self._data["modes"]]

    @property
    def buckling_modes(self) -> list[BucklingMode]:
        """Modos de pandeo, por factor ascendente."""
        self.assert_current()
        buckling = self._data.get("buckling")
        scale = self._scale
        return [] if buckling is None else [BucklingMode(m, scale) for m in buckling["modes"]]

    @property
    def time_history(self) -> TimeHistory | None:
        """Respuesta en el tiempo; None si el análisis no fue Structure.time_history."""
        self.assert_current()
        history = self._data.get("time_history")
        return None if history is None else TimeHistory(history, self._scale)

    @property
    def harmonic(self) -> Harmonic | None:
        """Vibración permanente; None si el análisis no fue Structure.harmonic."""
        self.assert_current()
        found = self._data.get("harmonic")
        return None if found is None else Harmonic(found, self._scale)

    @property
    def random_vibration(self) -> RandomVibration | None:
        """Vibración aleatoria; None si el análisis no fue Structure.random_vibration."""
        self.assert_current()
        found = self._data.get("random_vibration")
        return None if found is None else RandomVibration(found, self._scale)

    @property
    def moving_loads(self) -> MovingLoads | None:
        """Líneas de influencia y cruces; None si el análisis no fue Structure.moving_loads."""
        self.assert_current()
        found = self._data.get("moving_loads")
        return None if found is None else MovingLoads(found, self._scale)

    @property
    def footfall(self) -> Footfall | None:
        """Vibración por pisadas; None si el análisis no fue Structure.footfall."""
        self.assert_current()
        found = self._data.get("footfall")
        return None if found is None else Footfall(found, self._scale)

    @property
    def pushover(self) -> PushoverCurve | None:
        """Curva de resistencia; None si el análisis no fue Structure.pushover."""
        self.assert_current()
        curve = self._data.get("pushover")
        return None if curve is None else PushoverCurve(curve, self._scale)

    @property
    def envelopes(self) -> list[Envelope]:
        """Espectro: una por dirección y, al final, la combinación de todas."""
        self.assert_current()
        scale = self._scale
        return [Envelope(envelope, scale) for envelope in self._data["envelopes"]]

    @property
    def input_sha256(self) -> str | None:
        """Hash canónico del input; null si Rust no terminó de parsearlo."""
        self.assert_current()
        return self._data["input_sha256"]

    @property
    def version(self) -> VersionInfo:
        """Procedencia del productor del resultado, sin consultar otro motor."""
        self.assert_current()
        return {"engine_version": self._data["engine_version"],
                "contracts": list(self._data["contracts"])}

    @property
    def status(self) -> str:
        """Estado results/1 original, incluidos fallos importados."""
        self.assert_current()
        return self._data["status"]

    @property
    def partial(self) -> bool:
        """Marca documentos incompletos/fallidos, aunque no contengan respuestas."""
        return self.status not in ("ok", "warning")

    @property
    def diagnostics(self) -> list[ResultDiagnostic]:
        """Todos los diagnósticos originales, en orden y sin deduplicación."""
        self.assert_current()
        return deepcopy(self._data["diagnostics"])


class CancelToken:
    """Token Python que posee el token atómico privado del motor.

    Cancelar es idempotente y permanente; otro hilo puede cancelar durante run.
    """

    def __init__(self) -> None:
        self._token = _native.CancelToken()

    def cancel(self) -> None:
        """Solicita cancelación cooperativa en el siguiente punto de control."""
        self._token.cancel()

    @property
    def is_cancelled(self) -> bool:
        """Consulta si se solicitó cancelar; nunca restablece el token."""
        return self._token.is_cancelled


def validate(model: ModelLike, *, lang: str = "en") -> ValidationReport:
    """Valida argumentos antes del FFI y delega la topología en Rust.

    Los defectos topológicos se devuelven como diagnósticos, igual que engine-api.
    No comprueba estabilidad ni ejecuta el solver. Cuando `run` ya rechaza
    antes del solver, los diagnósticos coinciden en código, texto y orden:
    temperatura o `member_loads` en la referencia geométrica, un documento
    sin exactamente un análisis, y la precedencia que `run` ya tenía
    (método experimental, elemento, ensamblado, combinaciones y pasos).
    Un modelo inválido con temperatura en la referencia sigue en invalid.
    `run` no cambia. El caso lateral y un caso que no es la referencia no
    se rechazan aquí. Esta fachada ya exige un solo análisis en el esquema
    antes de la llamada Rust.
    """
    _language(lang)
    return cast(ValidationReport, _call(_native.validate, _input(model), lang=lang))


def run(model: ModelLike, *, lang: str = "en", cancel: CancelToken | None = None,
        progress: Callable[[Progress], object] | None = None) -> Results:
    """Ejecuta Rust; solo ok/warning devuelven Results, con procedencia y stale.

    El progreso se entrega en orden al terminar Rust, también en fallos. Las
    excepciones del callback se propagan; un fallo del motor tiene prioridad.
    """
    _language(lang)
    if progress is not None and not callable(progress):
        raise checks.invalid("progress debe ser callable o None")
    return _execute(_input(model), model, lang=lang, cancel=cancel, progress=progress)


def _execute(source: str, model: ModelLike, *, lang: str = "en",
             cancel: CancelToken | None = None,
             progress: Callable[[Progress], object] | None = None) -> Results:
    """Ejecuta el texto que devolvió _input, ya validado; model es el origen de stale."""
    if cancel is not None and not isinstance(cancel, CancelToken):
        raise checks.invalid("cancel debe ser CancelToken o None")
    result: dict[str, Any] = {}
    document = _call(_native.run, source, progress=progress,
                     cancel=cancel._token if cancel is not None else None, lang=lang, into=result)
    # El motor emite JSON estricto conforme al schema que publica esta misma
    # biblioteca; from_json conserva la validación completa para otros orígenes.
    data = cast(ResultsDocument, result)
    if data["schema"] != "results/1" or data["input_sha256"] is None:
        raise InternalEngineError("el resultado no identifica el input ejecutado",
                                  code="ENG-E-0012")
    return Results(document, data, model, data["input_sha256"])


def _execute_own(document: ModelDocument, cancel: CancelToken | None) -> Results:
    """Ejecuta un documento que escribió Structure, sin validarlo antes en Python.

    El motor comprueba lo mismo. Solo si algo falla se busca aquí la ruta del campo."""
    try:
        # El texto, inmutable, separa los resultados de los cambios posteriores en la estructura.
        source = json.dumps(document, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        return _execute(source, source, cancel=cancel)
    except (EngineError, TypeError, ValueError):
        _input(document)
        raise


def matrices(model: ModelLike, *,
             matrix: Literal["stiffness", "mass", "geometric"] = "stiffness",
             part: MatrixPart | None = None, free: bool = False, loads: bool = False,
             lang: str = "en", cancel: CancelToken | None = None) -> MatricesDocument:
    """Las ecuaciones que resuelve run: del modelo entero, o de una pieza con part.

        engine.matrices(model, part={"member": 1}, loads=True)

    part es {"member": id}, {"shell": id} o {"cell": posición en la malla de solids}. free deja
    solo las ecuaciones que se resuelven, sin apoyos ni desplazamientos ligados; loads añade las
    fuerzas de cada caso. entries trae el triángulo inferior por filas, columnas y valores, que
    es lo que piden numpy y scipy.sparse. Todo en SI y ejes globales; local, en los de la pieza.
    """
    _language(lang)
    if cancel is not None and not isinstance(cancel, CancelToken):
        raise checks.invalid("cancel debe ser CancelToken o None")
    selection: dict[str, Any] = {"matrix": matrix, "free": free, "loads": loads}
    if part is not None:
        selection["part"] = part
    return cast(MatricesDocument, _call(
        _native.matrices, _input(model), checks.dumps(selection),
        cancel=cancel._token if cancel is not None else None, lang=lang))


class PreparedLinear:
    """Modelo linearStatic factorizado una vez.

    displacements() vuelve a resolver y devuelve los nodos de cada caso en el
    mismo orden que results/1, sin reconstruir ese documento. Las cargas de
    temperatura uniforme entran con las mismas fuerzas de nudo equivalentes
    que run(). run() no cambia. Otro análisis, una combinación o un resorte
    no lineal se rechazan.
    """

    def __init__(self, native: _native.PreparedLinear) -> None:
        self._native = native

    def displacements(self) -> list[CaseDisplacements]:
        """Desplazamientos nodales [Ux, Uy, Uz, Rx, Ry, Rz] de cada caso."""
        return cast(list[CaseDisplacements], _call(self._native.displacements))


def prepare(model: ModelLike) -> PreparedLinear:
    """Prepara un linearStatic sin combinaciones.

    Aplica temperature_loads igual que run(). La preparación y cada
    displacements() mantienen el GIL: el trabajo que se repite es solo la
    resolución, no el documento.
    """
    return PreparedLinear(_call(_native.prepare, _input(model)))


class Engine:
    """Fachada sin estado; los métodos tienen el mismo contrato que las funciones."""

    validate = staticmethod(validate)
    run = staticmethod(run)
    prepare = staticmethod(prepare)
    matrices = staticmethod(matrices)
    capabilities = staticmethod(capabilities)
    schema = staticmethod(schema)
    explain = staticmethod(explain)
    version = staticmethod(version)


# Al final: usa sections, que toma _call de este módulo.
from .section_views import CompositeBeam, ConcreteSection  # noqa: E402
