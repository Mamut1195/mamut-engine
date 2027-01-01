"""Lectura de results/1.connections: una clase por tipo de pieza.

Los valores salen en las unidades de los resultados, y data es el documento, en SI. En cada pieza,
governing es la acción y el límite que más usan de su resistencia; None sin resistencias."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Iterable, Literal, Mapping, Sequence, TypeAlias, TypeVar

from .types import (
    ResultConnection_balance,
    ResultConnection_base_plate, ResultConnection_base_plate_action, ResultConnection_block_shear,
    ResultConnection_check, ResultConnection_body, ResultConnection_double_angle,
    ResultConnection_gusset, ResultConnection_group,
    ResultConnection_buckled,
    ResultConnection_beam_hinge, ResultConnection_column_beam, ResultConnection_hinge_forces,
    ResultConnection_group_state, ResultConnection_joint, ResultConnection_joint_state,
    ResultConnection_layout,
    ResultConnection_limit, ResultConnection_member_section, ResultConnection_motion, ResultConnection_panel,
    ResultConnection_point_force, ResultConnection_prying, ResultConnection_round_joint,
    ResultConnection_shear_plate,
    ResultConnection_section_forces, ResultConnection_section_size,
    ResultConnection_splice, ResultConnection_tee, ResultConnection_tie, ResultConnection_tube_face,
    ResultConnection_tube_face_state, ResultConnection_tube_joint,
    ResultConnection_web_force, ResultConnection_whitmore_section, ResultConnection_yield_plate,
    ResultConnections,
)
from .units import Quantity
from .views import Scale, _View

_D = TypeVar("_D", bound=Mapping[str, Any])
Vector = tuple[float, float, float]
Point = tuple[float, float]
# Un momento por longitud es una fuerza.
_STIFFNESS: tuple[tuple[Quantity, Quantity], ...] = (
    ("force_per_length", "force"), ("force", "moment"))


@dataclass(frozen=True)
class ConnectionLimit:
    """Lo que más usa de su resistencia: hasta 1 resiste.

    utilization: la de toda la acción creciendo en proporción. index: lugar, desde 0, del perno,
    soldadura, anclaje, lado o sección. piece: pieza donde está, si es otra, como el grupo de un
    empalme."""

    action: str
    limit: str
    utilization: float
    index: int | None = None
    piece: str | None = None


LimitQuantity: TypeAlias = Quantity | Literal["moment_per_length"]
# Magnitud de la unidad de cada límite, y la que la convierte: un momento por ancho cambia como una
# fuerza. None es sin unidad.
_QUANTITY: dict[str, tuple[LimitQuantity, Quantity] | None] = {
    "1": None, "N": ("force", "force"), "N/m": ("force_per_length", "force_per_length"),
    "N·m": ("moment", "moment"), "N·m/m": ("moment_per_length", "force"),
    "Pa": ("stress", "stress")}


@dataclass(frozen=True)
class ConcreteBody:
    """Cuerpo de hormigón que arranca un grupo. Resiste single × area / full_area por los cuatro
    factores. reach: profundidad, o distancia al borde, que cuenta."""

    area: float
    full_area: float
    single: float
    reach: float
    eccentricity: Point
    eccentricity_factor: float
    edge_factor: float
    splitting_factor: float
    thickness_factor: float


@dataclass(frozen=True)
class ConnectionStrength:
    """Un límite bajo una acción, con all_limits: utilization es demand entre strength.

    quantity: magnitud de demand y strength; None si suma varios efectos, y entonces demand es la
    parte de la resistencia en uso y strength es 1. index: lugar, desde 0, del perno, soldadura,
    anclaje, lado, sección, rama o fila. plate: el de la placa de un perno o del metal de una
    soldadura. piece: en un grupo, la pieza que manda la acción; en connection_design, el grupo que
    tiene el límite. anchors: los que arrancan juntos el hormigón, y body, lo que arrancan."""

    action: str
    limit: str
    demand: float
    strength: float
    utilization: float
    quantity: LimitQuantity | None = None
    index: int | None = None
    plate: int | None = None
    piece: str | None = None
    anchors: tuple[int, ...] = ()
    body: ConcreteBody | None = None


@dataclass(frozen=True)
class ConnectionForce:
    """Fuerza (x, y, z) y momento en un punto del plano de la conexión."""

    force: Vector
    moment: Vector
    at: Point


@dataclass(frozen=True)
class ConnectionMotion:
    """Movimiento de la parte cargada en el origen: longitud y rad."""

    translation: Vector
    rotation: Vector


def _limit(found: ResultConnection_limit | None) -> ConnectionLimit | None:
    if found is None:
        return None
    return ConnectionLimit(found["action"], found["limit"], found["utilization"],
                           found.get("index"), found.get("piece"))


@dataclass(frozen=True)
class PlateBuckling:
    """Pandeo: esbeltez, reducción de la curva y fuerza que resiste."""

    slenderness: float
    reduction: float
    strength: float


class _Own(_View[_D]):
    """Conversiones que comparten las piezas y sus acciones."""

    __slots__ = ()

    @property
    def governing(self) -> ConnectionLimit | None:
        return _limit(self.data.get("governing"))

    def _strengths(self, rows: Iterable[Any], action: str | None = None,
                   piece: str | None = None) -> list[ConnectionStrength]:
        found = []
        for row in rows:
            own = _QUANTITY[row["unit"]]
            demand, strength = ((v if own is None else self._value(v, own[1]))
                                for v in (row["demand"], row["strength"]))
            found.append(ConnectionStrength(
                row["from"] if action is None else action, row["limit"], demand, strength,
                row["utilization"], None if own is None else own[0], row.get("index"), row.get("plate"),
                row.get("piece", piece), tuple(row.get("anchors", [])),
                self._body(row.get("body"))))
        return found

    def _body(self, body: ResultConnection_body | None) -> ConcreteBody | None:
        return None if body is None else ConcreteBody(
            self._value(body["area"], "area"), self._value(body["full_area"], "area"),
            self._value(body["single"], "force"), self._value(body["reach"], "length"),
            self._point(body["eccentricity"]), body["eccentricity_factor"],
            body["edge_factor"], body["splitting_factor"], body["thickness_factor"])

    def _maybe(self, value: float | None, quantity: Quantity) -> float | None:
        return None if value is None else self._value(value, quantity)

    def _point(self, value: Sequence[float]) -> Point:
        return self._value(value[0], "length"), self._value(value[1], "length")

    def _vector(self, value: Sequence[float], quantity: Quantity) -> Vector:
        x, y, z = (self._value(v, quantity) for v in value)
        return x, y, z

    def _force(self, found: ResultConnection_point_force) -> ConnectionForce:
        return ConnectionForce(self._vector(found["force"], "force"),
                               self._vector(found["moment"], "moment"), self._point(found["at"]))

    def _buckled(self, found: ResultConnection_buckled | None) -> PlateBuckling | None:
        if found is None:
            return None
        return PlateBuckling(found["slenderness"], found["reduction"],
                             self._value(found["strength"], "force"))

    def _motion(self, found: ResultConnection_motion) -> ConnectionMotion:
        rx, ry, rz = found["rotation"]
        return ConnectionMotion(self._vector(found["translation"], "length"), (rx, ry, rz))


@dataclass(frozen=True)
class ReceivedForce:
    """Acción que da otra pieza con sends. part: cuál de sus fuerzas es. left_out: axil, cortante y
    momento que esta pieza no toma; None si los toma todos."""

    action: str
    piece: str
    part: str | None
    left_out: Vector | None
    governing: ConnectionLimit | None


class _Piece(_Own[_D]):
    __slots__ = ()

    @property
    def id(self) -> str:
        found: str = self.data["id"]
        return found

    @property
    def received(self) -> list[ReceivedForce]:
        """Acciones que le dan otras piezas, detrás de las suyas."""
        found = []
        for row in self.data["actions"]:
            if "piece" in row:
                left = row.get("left_out")
                found.append(ReceivedForce(
                    row["action"], row["piece"], row.get("part"),
                    None if left is None else self._section(left), _limit(row.get("governing"))))
        return found

    def _section(self, forces: ResultConnection_section_forces) -> Vector:
        return (self._value(forces["axial"], "force"), self._value(forces["shear"], "force"),
                self._value(forces["moment"], "moment"))

    @property
    def limits(self) -> list[ConnectionStrength]:
        """Todos los límites de todas las acciones, con all_limits."""
        return [limit for row in self.data["actions"]
                for limit in self._strengths(row.get("limits", []), row["action"], row.get("piece"))]


class _Action(_Own[_D]):
    __slots__ = ()

    @property
    def action(self) -> str:
        found: str = self.data["action"]
        return found


class GroupState(_Action[ResultConnection_group_state]):
    """Grupo bajo una acción, suya o de la pieza piece."""

    __slots__ = ()

    @property
    def piece(self) -> str | None:
        return self.data.get("piece")

    @property
    def bolts(self) -> list[Vector]:
        """Fuerza en cada perno. Con el centro instantáneo, las que hay cuando el grupo llega a su
        resistencia, que no son proporcionales a la acción."""
        return [self._vector(f, "force") for f in self.data.get("bolts", [])]

    @property
    def welds(self) -> list[tuple[Vector, Vector]]:
        """Fuerza por longitud en los dos extremos de cada soldadura; solo en el método elástico."""
        return [(self._vector(a, "force_per_length"), self._vector(b, "force_per_length"))
                for a, b in self.data.get("welds", [])]

    @property
    def motion(self) -> ConnectionMotion | None:
        found = self.data.get("motion")
        return None if found is None else self._motion(found)

    @property
    def center(self) -> Point | None:
        """Centro instantáneo; None si el grupo no gira."""
        found = self.data.get("center")
        return None if found is None else self._point(found)


class ConnectionGroup(_Piece[ResultConnection_group]):
    """Grupo de pernos y soldaduras."""

    __slots__ = ()

    @property
    def stiffness(self) -> list[list[float]] | None:
        """En el origen, para [ux, uy, uz, rx, ry, rz], si la entrada da la de los conectores."""
        found = self.data.get("stiffness")
        if found is None:
            return None
        return [[self._value(v, _STIFFNESS[i // 3][j // 3]) for j, v in enumerate(row)]
                for i, row in enumerate(found)]

    @property
    def actions(self) -> list[GroupState]:
        """Sus acciones y, detrás, las que envían otras piezas."""
        return [GroupState(a, self._scale) for a in self.data["actions"]]


@dataclass(frozen=True)
class PlateSide:
    """Flexión de la placa en un lado del pilar: momentos de la presión y de los anclajes, y el
    mayor de los dos sobre su ancho."""

    side: Literal["right", "left", "top", "bottom"]
    width: float
    pressure: float
    anchors: float
    shear: float
    moment_per_width: float


@dataclass(frozen=True)
class BasePlateState:
    """Equilibrio de la placa. stiffness: tangente, para [uz, rx, ry]."""

    motion: ConnectionMotion
    anchors: tuple[float, ...]
    compression: float
    compression_at: Point | None
    peak_pressure: float
    contact_area: float
    stiffness: tuple[Vector, Vector, Vector]


@dataclass(frozen=True)
class BaseShear:
    """Cortante que toman el rozamiento, con el que resiste, y cada llave (x, y)."""

    friction: float
    friction_strength: float
    lugs: tuple[Point, ...]


@dataclass(frozen=True)
class AnchorForce:
    """Fuerzas de un anclaje: tracción, con su palanca si se pide, y cortante (x, y)."""

    tension: float
    shear: Point
    prying: float | None


@dataclass(frozen=True)
class AnchorBars:
    """Armadura de anclaje. bars: fuerza de cada barra con lugar; offset: de la resultante de los
    anclajes a la de las barras; shear: la fuerza que cada dirección compara con su resistencia;
    shear_left: suma de los cortantes de los anclajes que ninguna barra toma."""

    bars: tuple[float, ...]
    offset: float | None
    shear: tuple[float, ...]
    shear_left: float | None


class BasePlateAction(_Action[ResultConnection_base_plate_action]):
    """Placa base bajo una acción."""

    __slots__ = ()

    @property
    def state(self) -> BasePlateState | None:
        """None si nada equilibra la acción, o si pasa el límite plástico."""
        found = self.data.get("state")
        if found is None:
            return None
        at = found.get("compression_at")
        rows = []
        for i, (a, b, c) in enumerate(found["stiffness"]):
            first, other = _STIFFNESS[min(i, 1)]
            rows.append((self._value(a, first), self._value(b, other), self._value(c, other)))
        return BasePlateState(
            self._motion(found["motion"]),
            tuple(self._value(v, "force") for v in found["anchors"]),
            self._value(found["compression"], "force"),
            None if at is None else self._point(at),
            self._value(found["peak_pressure"], "stress"),
            self._value(found["contact_area"], "area"), (rows[0], rows[1], rows[2]))

    @property
    def bending(self) -> list[PlateSide]:
        """En los lados derecho, izquierdo, superior e inferior del pilar."""
        return [PlateSide(s["side"], self._value(s["width"], "length"),
                          self._value(s["pressure"], "moment"),
                          self._value(s["anchors"], "moment"), self._value(s["shear"], "force"),
                          self._value(s["moment_per_width"], "force"))
                for s in self.data.get("bending", [])]

    @property
    def base_shear(self) -> BaseShear | None:
        """Con rozamiento, llaves o anclajes que toman cortante."""
        found = self.data.get("base_shear")
        if found is None:
            return None
        return BaseShear(self._value(found["friction"], "force"),
                         self._value(found["friction_strength"], "force"),
                         tuple(self._pair(f) for f in found["lugs"]))

    @property
    def anchor_forces(self) -> list[AnchorForce]:
        """De cada anclaje, con rozamiento, llaves, anclaje en hormigón, o cortante o palanca."""
        return [AnchorForce(self._value(a["tension"], "force"), self._pair(a["shear"]),
                            self._maybe(a.get("prying"), "force"))
                for a in self.data.get("anchor_forces", [])]

    def _pair(self, value: Sequence[float]) -> Point:
        return self._value(value[0], "force"), self._value(value[1], "force")

    @property
    def reinforcement(self) -> AnchorBars | None:
        """Lo que toma la armadura de los anclajes, si la entrada la tiene."""
        found = self.data.get("reinforcement")
        if found is None:
            return None
        return AnchorBars(tuple(self._value(v, "force") for v in found.get("bars", [])),
                          self._maybe(found.get("offset"), "length"),
                          tuple(self._value(v, "force") for v in found.get("shear", [])),
                          self._maybe(found.get("shear_left"), "force"))


class BasePlate(_Piece[ResultConnection_base_plate]):
    """Placa base."""

    __slots__ = ()

    @property
    def actions(self) -> list[BasePlateAction]:
        return [BasePlateAction(a, self._scale) for a in self.data["actions"]]

    @property
    def unstable(self) -> list[str]:
        """Acciones que el apoyo y los anclajes no pueden equilibrar; no cuentan en governing."""
        return list(self.data.get("unstable", []))


@dataclass(frozen=True)
class Prying:
    """Fuerzas en una T: palanca en el borde, perno, y momentos del ala en el alma y en el perno."""

    prying: float
    bolt: float
    stem: float
    bolt_line: float


@dataclass(frozen=True)
class TeeState:
    """T bajo una fuerza. plastic: con la menor palanca posible; None si no resiste. elastic y
    opening, si la entrada da la rigidez."""

    action: str
    plastic: Prying | None
    elastic: Prying | None
    opening: float | None
    governing: ConnectionLimit | None


class Tee(_Piece[ResultConnection_tee]):
    """T equivalente, por perno."""

    __slots__ = ()

    @property
    def strength(self) -> float:
        return self._value(self.data["strength"], "force")

    @property
    def failure(self) -> Literal["flange", "flange_and_bolt", "bolt"]:
        return self.data["failure"]

    @property
    def mechanisms(self) -> dict[str, float]:
        """Carga de cada mecanismo: flange, flange_and_bolt y bolt."""
        return {"flange": self._value(self.data["flange"], "force"),
                "flange_and_bolt": self._value(self.data["flange_and_bolt"], "force"),
                "bolt": self._value(self.data["bolt"], "force")}

    @property
    def stiffness(self) -> float | None:
        return self._maybe(self.data.get("stiffness"), "force_per_length")

    def _prying(self, found: ResultConnection_prying | None) -> Prying | None:
        if found is None:
            return None
        return Prying(self._value(found["prying"], "force"), self._value(found["bolt"], "force"),
                      self._value(found["stem"], "moment"),
                      self._value(found["bolt_line"], "moment"))

    @property
    def actions(self) -> list[TeeState]:
        return [TeeState(a["action"], self._prying(a.get("plastic")),
                         self._prying(a.get("elastic")),
                         self._maybe(a.get("opening"), "length"), _limit(a.get("governing")))
                for a in self.data["actions"]]


class _Simple(_Piece[_D]):
    """Pieza cuyas acciones solo tienen su límite."""

    __slots__ = ()

    @property
    def actions(self) -> dict[str, ConnectionLimit | None]:
        """Lo que usa cada acción, por su id. Con el mismo id en una acción propia y otras
        recibidas, la peor; received las tiene todas."""
        found: dict[str, ConnectionLimit | None] = {}
        for a in self.data["actions"]:
            limit, old = _limit(a.get("governing")), found.get(a["action"])
            if old is None or limit is not None and limit.utilization > old.utilization:
                found[a["action"]] = limit
        return found


class YieldPlate(_Simple[ResultConnection_yield_plate]):
    """Placa por líneas de rotura: held_bolts, end_plates, yield_lines o column_flanges."""

    __slots__ = ("_unit",)

    def __init__(self, data: ResultConnection_yield_plate, scale: Scale | None = None,
                 unit: Quantity = "force") -> None:
        super().__init__(data, scale)
        self._unit: Quantity = unit

    @property
    def strength(self) -> float:
        """Fuerza, o momento en end_plates y column_flanges."""
        return self._value(self.data["strength"], self._unit)

    @property
    def mechanism(self) -> Literal["fan", "straight"] | None:
        """Mecanismo de un perno de held_bolts."""
        return self.data.get("mechanism")

    @property
    def effective_length(self) -> float | None:
        """Ala de la T con la misma resistencia que un perno de held_bolts."""
        return self._maybe(self.data.get("effective_length"), "length")


class TubeFaceState(_Action[ResultConnection_tube_face_state]):
    """Cara de tubo bajo una acción."""

    __slots__ = ()

    @property
    def chord_factor(self) -> float | None:
        """Lo que el esfuerzo del cordón deja de la resistencia de su cara."""
        return self.data.get("chord_factor")


class TubeFace(_Simple[ResultConnection_tube_face]):
    """Cara de tubo. Resistencia a cada carga sola; los momentos, a lo largo y a través."""

    __slots__ = ()

    @property
    def force(self) -> float:
        return self._value(self.data["force"], "force")

    @property
    def moment_along(self) -> float | None:
        return self._maybe(self.data.get("moment_along"), "moment")

    @property
    def moment_across(self) -> float | None:
        return self._maybe(self.data.get("moment_across"), "moment")

    @property
    def branch(self) -> float | None:
        """Fuerza axial que resisten las paredes de la rama."""
        return self._maybe(self.data.get("branch"), "force")

    @property
    def states(self) -> list[TubeFaceState]:
        return [TubeFaceState(a, self._scale) for a in self.data["actions"]]


class BlockShear(_Simple[ResultConnection_block_shear]):
    """Bloque de cortante más débil. torn: huecos que se rompen a tracción."""

    __slots__ = ()

    @property
    def strength(self) -> float:
        return self._value(self.data["strength"], "force")

    @property
    def tension_area(self) -> float:
        return self._value(self.data["tension_area"], "area")

    @property
    def shear_gross(self) -> float:
        return self._value(self.data["shear_gross"], "area")

    @property
    def shear_net(self) -> float:
        return self._value(self.data["shear_net"], "area")

    @property
    def torn(self) -> list[int]:
        return list(self.data["torn"])


class WhitmoreSection(_Simple[ResultConnection_whitmore_section]):
    """Sección de Whitmore. spread: su ancho sin los bordes de la placa."""

    __slots__ = ()

    @property
    def width(self) -> float:
        return self._value(self.data["width"], "length")

    @property
    def spread(self) -> float:
        return self._value(self.data["spread"], "length")

    @property
    def ends(self) -> tuple[Point, Point]:
        a, b = self.data["ends"]
        return self._point(a), self._point(b)

    @property
    def strength(self) -> float | None:
        return self._maybe(self.data.get("strength"), "force")

    @property
    def net_strength(self) -> float | None:
        """Sin los agujeros de la última fila, si la entrada la pide."""
        return self._maybe(self.data.get("net_strength"), "force")

    @property
    def free_length(self) -> float | None:
        """De la placa que hay delante hasta sus bordes, si la entrada pide su pandeo."""
        return self._maybe(self.data.get("free_length"), "length")

    @property
    def buckling(self) -> PlateBuckling | None:
        return self._buckled(self.data.get("buckling"))


@dataclass(frozen=True)
class GussetState:
    """Fuerzas de la cartela en la viga y en el pilar, y de la viga en el pilar. column_moment:
    mayor momento que dejan en el pilar."""

    action: str
    on_beam: ConnectionForce
    on_column: ConnectionForce
    beam_on_column: ConnectionForce
    column_moment: float
    governing: ConnectionLimit | None


class Gusset(_Piece[ResultConnection_gusset]):
    """Cartela de una riostra."""

    __slots__ = ()

    @property
    def uniform_length(self) -> float:
        """along_beam que deja el pilar sin momento a la altura del ala de la viga."""
        return self._value(self.data["uniform_length"], "length")

    @property
    def actions(self) -> list[GussetState]:
        return [GussetState(a["action"], self._force(a["on_beam"]), self._force(a["on_column"]),
                            self._force(a["beam_on_column"]),
                            self._value(a["column_moment"], "moment"), _limit(a.get("governing")))
                for a in self.data["actions"]]


@dataclass(frozen=True)
class SpliceState:
    """Fuerzas en las placas de cada ala, tracción positiva, y axil, cortante y momento en las del
    alma. top_plates y bottom_plates: en cada placa de un ala, si la entrada las reparte. flanges,
    con lateral: axil, cortante y momento de cada ala en su plano."""

    action: str
    top: float
    bottom: float
    web: Vector
    governing: ConnectionLimit | None
    top_plates: tuple[float, ...] = ()
    bottom_plates: tuple[float, ...] = ()
    flanges: tuple[Vector, ...] = ()


class Splice(_Piece[ResultConnection_splice]):
    """Empalme de una barra con alas."""

    __slots__ = ()

    @property
    def actions(self) -> list[SpliceState]:
        return [SpliceState(a["action"], self._value(a["top"], "force"),
                            self._value(a["bottom"], "force"),
                            (self._value(a["web"]["axial"], "force"),
                             self._value(a["web"]["shear"], "force"),
                             self._value(a["web"]["moment"], "moment")),
                            _limit(a.get("governing")),
                            tuple(self._value(f, "force") for f in a.get("top_plates", [])),
                            tuple(self._value(f, "force") for f in a.get("bottom_plates", [])),
                            tuple(self._section(f) for f in a.get("flanges", [])))
                for a in self.data["actions"]]


@dataclass(frozen=True)
class PlateSection:
    """Fuerzas en una sección de la placa, y tensiones arriba, abajo y tangencial media."""

    axial: float
    shear: float
    moment: float
    edges: Point
    shear_stress: float


@dataclass(frozen=True)
class ShearPlateState:
    """Placa de cortante bajo una fuerza de la viga."""

    action: str
    sections: tuple[PlateSection, ...]
    governing: ConnectionLimit | None
    faces: tuple[Point, Point] | None = None
    """De una placa pasante: fuerzas en la cara cercana y en la lejana."""


class ShearPlate(_Piece[ResultConnection_shear_plate]):
    """Conexión a cortante con placa."""

    __slots__ = ()

    @property
    def actions(self) -> list[ShearPlateState]:
        found = []
        for a in self.data["actions"]:
            sections = tuple(PlateSection(
                self._value(s["axial"], "force"), self._value(s["shear"], "force"),
                self._value(s["moment"], "moment"),
                (self._value(s["edges"][0], "stress"), self._value(s["edges"][1], "stress")),
                self._value(s["shear_stress"], "stress")) for s in a["sections"])
            faces = a.get("faces")
            pair = None if faces is None else [
                (self._value(x, "force"), self._value(y, "force")) for x, y in faces]
            found.append(ShearPlateState(a["action"], sections, _limit(a.get("governing")),
                                         None if pair is None else (pair[0], pair[1])))
        return found


@dataclass(frozen=True)
class DoubleAngleState:
    """Acción en el grupo del alma, de los dos angulares, y en el de un ala en el apoyo."""

    action: str
    web_leg: ConnectionForce
    support_leg: ConnectionForce
    governing: ConnectionLimit | None


class DoubleAngle(_Piece[ResultConnection_double_angle]):
    """Conexión a cortante con dos angulares."""

    __slots__ = ()

    @property
    def actions(self) -> list[DoubleAngleState]:
        return [DoubleAngleState(a["action"], self._force(a["web_leg"]),
                                 self._force(a["support_leg"]), _limit(a.get("governing")))
                for a in self.data["actions"]]


@dataclass(frozen=True)
class DoublerState:
    """Placa de refuerzo del alma: su parte del cortante, y flow, su fuerza por longitud en los
    cuatro bordes."""

    shear: float
    flow: float


@dataclass(frozen=True)
class PanelState:
    """Cortante de la zona de panel. doublers: lo que toma cada placa de refuerzo."""

    action: str
    shear: float
    governing: ConnectionLimit | None
    doublers: tuple[DoublerState, ...] = ()


class PanelZone(_Piece[ResultConnection_panel]):
    """Zona de panel. stiffness y rotational_stiffness: cortante y momento por distorsión."""

    __slots__ = ()

    @property
    def strength(self) -> float:
        return self._value(self.data["strength"], "force")

    @property
    def stiffness(self) -> float:
        return self._value(self.data["stiffness"], "force")

    @property
    def rotational_stiffness(self) -> float:
        return self._value(self.data["rotational_stiffness"], "moment")

    @property
    def actions(self) -> list[PanelState]:
        return [PanelState(
            a["action"], self._value(a["shear"], "force"), _limit(a.get("governing")),
            tuple(DoublerState(self._value(d["shear"], "force"),
                               self._value(d["flow"], "force_per_length"))
                  for d in a.get("doublers", []))) for a in self.data["actions"]]


class JointState(_Action[ResultConnection_joint_state]):
    """Unión bajo un momento y un axil. Una acción inestable solo tiene su nombre."""

    __slots__ = ()

    @property
    def strength(self) -> float | None:
        """Momento que alcanza con ese axil, con el signo de la acción."""
        return self._maybe(self.data.get("strength"), "moment")

    @property
    def shear_ratio(self) -> float | None:
        """Cortante del panel entre la fuerza de su fila, si la acción lo da."""
        return self.data.get("shear_ratio")

    @property
    def initial_stiffness(self) -> float | None:
        """Momento por rad al principio, sin axil; None si la otra viga la gira al revés."""
        return self._maybe(self.data.get("initial_stiffness"), "moment")

    @property
    def secant_stiffness(self) -> float | None:
        """Momento entre giro, si la entrada pide secant. None si el axil la gira al revés."""
        return self._maybe(self.data.get("secant_stiffness"), "moment")

    @property
    def rotation(self) -> float | None:
        """Bajo la acción, rad; None si no resiste."""
        return self.data.get("rotation")

    @property
    def rotation_capacity(self) -> float | None:
        """Giro al que se rompe una fila, rad; None si todas plastifican sin fin."""
        return self.data.get("rotation_capacity")

    @property
    def opening(self) -> float | None:
        """Separación de las caras en el eje."""
        return self._maybe(self.data.get("opening"), "length")

    @property
    def forces(self) -> list[float]:
        """Fuerza de cada fila; tracción positiva."""
        return [self._value(f, "force") for f in self.data.get("forces", [])]

    @property
    def curve(self) -> list[Point]:
        """(giro, momento) en cada uno de rotations, hasta que se rompe una fila."""
        return [(r, self._value(m, "moment")) for r, m in self.data.get("curve", [])]


@dataclass(frozen=True)
class JointComponent:
    """Rigidez inicial y resistencia de un componente."""

    stiffness: float
    strength: float


class ConnectionJoint(_Piece[ResultConnection_joint]):
    """Unión por componentes."""

    __slots__ = ()

    @property
    def components(self) -> list[list[JointComponent]]:
        """Los de cada fila, si alguno se da por su geometría."""
        return [[JointComponent(self._value(c["stiffness"], "force_per_length"),
                                self._value(c["strength"], "force")) for c in row]
                for row in self.data.get("components", [])]

    @property
    def actions(self) -> list[JointState]:
        return [JointState(a, self._scale) for a in self.data["actions"]]

    @property
    def unstable(self) -> list[str]:
        """Acciones cuyo axil ya pasa lo que resisten las filas; no cuentan en governing."""
        return list(self.data.get("unstable", []))


@dataclass(frozen=True)
class WebForceState:
    """Alma bajo una acción. force: la que cuenta con el momento, positiva si tira.
    stiffener_force: lo que toman los rigidizadores, si los hay."""

    action: str
    force: float
    stiffener_force: float | None
    governing: ConnectionLimit | None


class WebForce(_Piece[ResultConnection_web_force]):
    """Alma de una barra con una fuerza a través del ala."""

    __slots__ = ()

    @property
    def strengths(self) -> dict[str, float]:
        """Fuerza de cada límite sin rigidizadores: yielding, crippling, buckling y
        flange_bending."""
        data: Mapping[str, Any] = self.data
        return {name: self._value(data[name], "force")
                for name in ("yielding", "crippling", "buckling", "flange_bending") if name in data}

    @property
    def actions(self) -> list[WebForceState]:
        return [WebForceState(a["action"], self._value(a["force"], "force"),
                              self._maybe(a.get("stiffener_force"), "force"),
                              _limit(a.get("governing"))) for a in self.data["actions"]]


@dataclass(frozen=True)
class SectionSize:
    """Propiedades de una sección. shear_area: la que toma cortante; centroid: su altura."""

    area: float
    shear_area: float
    centroid: float
    inertia: float
    plastic_modulus: float


@dataclass(frozen=True)
class MemberSectionState:
    """Fuerzas en la sección; el momento incluye el del cortante con su excentricidad."""

    action: str
    axial: float
    shear: float
    moment: float
    governing: ConnectionLimit | None


class MemberSection(_Piece[ResultConnection_member_section]):
    """Sección de una barra o de una placa, entera y sin sus agujeros."""

    __slots__ = ()

    def _size(self, found: ResultConnection_section_size) -> SectionSize:
        return SectionSize(
            self._value(found["area"], "area"), self._value(found["shear_area"], "area"),
            self._value(found["centroid"], "length"), self._value(found["inertia"], "inertia"),
            self._value(self._value(found["plastic_modulus"], "area"), "length"))

    @property
    def gross(self) -> SectionSize:
        return self._size(self.data["gross"])

    @property
    def net(self) -> SectionSize | None:
        found = self.data.get("net")
        return None if found is None else self._size(found)

    @property
    def actions(self) -> list[MemberSectionState]:
        return [MemberSectionState(a["action"], self._value(a["axial"], "force"),
                                   self._value(a["shear"], "force"),
                                   self._value(a["moment"], "moment"), _limit(a.get("governing")))
                for a in self.data["actions"]]


class Tie(_Simple[ResultConnection_tie]):
    """Barra o placa en tracción o compresión. lag: parte del área neta que trabaja."""

    __slots__ = ()

    @property
    def area(self) -> float:
        return self._value(self.data["area"], "area")

    @property
    def net_area(self) -> float:
        return self._value(self.data["net_area"], "area")

    @property
    def lag(self) -> float:
        return self.data["lag"]

    @property
    def buckling(self) -> PlateBuckling | None:
        return self._buckled(self.data.get("buckling"))


@dataclass(frozen=True)
class TubeJointState:
    """Nudo de tubos bajo una acción. normal: fuerza de cada rama a través de la cara;
    out_of_balance: su suma, que toma el cordón a flexión; along: la de las dos a lo largo del
    cordón; chord_factor: lo que su esfuerzo deja de la resistencia de la cara; face_moment: con
    solape, el momento de las dos en el centro de su huella común."""

    action: str
    normal: Point
    out_of_balance: float
    along: float
    chord_factor: float | None
    governing: ConnectionLimit | None
    face_moment: float | None = None


class TubeJoint(_Piece[ResultConnection_tube_joint]):
    """Cordón tubular con dos ramas, separadas o con solape."""

    __slots__ = ()

    @property
    def overlap(self) -> float | None:
        """Solape entre la huella de la rama de encima; None si están separadas."""
        return self.data.get("overlap")

    @property
    def foot(self) -> float | None:
        """Largo de la huella común de las dos ramas, si se solapan."""
        return self._maybe(self.data.get("foot"), "length")

    @property
    def actions(self) -> list[TubeJointState]:
        return [TubeJointState(
            a["action"], (self._value(a["normal"][0], "force"), self._value(a["normal"][1], "force")),
            self._value(a["out_of_balance"], "force"), self._value(a["along"], "force"),
            a.get("chord_factor"), _limit(a.get("governing")),
            self._maybe(a.get("face_moment"), "moment")) for a in self.data["actions"]]


@dataclass(frozen=True)
class RoundJointState:
    """Nudo de tubos circulares bajo una acción. normal: fuerza de cada rama a través del cordón;
    along: la de todas a lo largo de él; chord_factor: lo menos que su esfuerzo deja de su
    resistencia en una rama."""

    action: str
    normal: tuple[float, ...]
    along: float
    chord_factor: float | None
    governing: ConnectionLimit | None


class RoundJoint(_Piece[ResultConnection_round_joint]):
    """Cordón tubular circular con sus ramas."""

    __slots__ = ()

    @property
    def actions(self) -> list[RoundJointState]:
        return [RoundJointState(
            a["action"], tuple(self._value(n, "force") for n in a["normal"]),
            self._value(a["along"], "force"), a.get("chord_factor"), _limit(a.get("governing")))
            for a in self.data["actions"]]


@dataclass(frozen=True)
class HingeForces:
    """Cortante en la rótula y en la cara del pilar, y momento en la cara y en su eje."""

    shear: float
    face_shear: float
    face_moment: float
    axis_moment: float


@dataclass(frozen=True)
class BeamHingeState:
    """Rótulas de una viga bajo sus cargas: en el extremo donde el cortante del desplome va con el
    de las cargas, y en el otro."""

    action: str
    with_gravity: HingeForces
    against_gravity: HingeForces
    governing: ConnectionLimit | None


class BeamHinge(_Piece[ResultConnection_beam_hinge]):
    """Viga que plastifica lejos de sus pilares."""

    __slots__ = ()

    @property
    def modulus(self) -> float:
        """Módulo plástico en la rótula."""
        return self._value(self._value(self.data["modulus"], "area"), "length")

    @property
    def moment(self) -> float:
        return self._value(self.data["moment"], "moment")

    def _side(self, found: ResultConnection_hinge_forces) -> HingeForces:
        return HingeForces(
            self._value(found["shear"], "force"), self._value(found["face_shear"], "force"),
            self._value(found["face_moment"], "moment"),
            self._value(found["axis_moment"], "moment"))

    @property
    def actions(self) -> list[BeamHingeState]:
        return [BeamHingeState(a["action"], self._side(a["with_gravity"]),
                               self._side(a["against_gravity"]), _limit(a.get("governing")))
                for a in self.data["actions"]]


@dataclass(frozen=True)
class ColumnBeamState:
    """Momentos de los pilares y de las vigas en un nudo, y su relación."""

    action: str
    columns: float
    beams: float
    ratio: float | None
    governing: ConnectionLimit | None


class ColumnBeam(_Piece[ResultConnection_column_beam]):
    """Pilares de un nudo frente a sus vigas."""

    __slots__ = ()

    @property
    def actions(self) -> list[ColumnBeamState]:
        return [ColumnBeamState(a["action"], self._value(a["columns"], "moment"),
                                self._value(a["beams"], "moment"), a.get("ratio"),
                                _limit(a.get("governing"))) for a in self.data["actions"]]


@dataclass(frozen=True)
class LayoutSize:
    """Medida de una disposición, con el límite de la entrada si lo hay, y si lo cumple. bolts, welds
    y edge: lugares, desde 0, de lo que une."""

    size: str
    value: float
    limit: float | None
    meets: bool | None
    bolts: tuple[int, ...] = ()
    welds: tuple[int, ...] = ()
    edge: int | None = None


class ConnectionLayout(_View[ResultConnection_layout]):
    """Separaciones y distancias a los bordes de pernos y soldaduras."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def sizes(self) -> list[LayoutSize]:
        """El extremo de cada medida."""
        return [LayoutSize(
            s["size"], self._value(s["value"], "length"),
            None if "limit" not in s else self._value(s["limit"], "length"), s.get("meets"),
            tuple(s.get("bolts", [])), tuple(s.get("welds", [])), s.get("edge"))
            for s in self.data["sizes"]]

    @property
    def unmet(self) -> list[str]:
        """Medidas que no cumplen su límite."""
        return list(self.data.get("unmet", []))


@dataclass(frozen=True)
class BalanceState:
    """Lo que dejan las fuerzas de una acción en un nudo, y su momento en él."""

    action: str
    force: Vector
    moment: Vector


class ConnectionBalance(_Own[ResultConnection_balance]):
    """Suma de las fuerzas de varias piezas en un nudo."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def actions(self) -> list[BalanceState]:
        return [BalanceState(a["action"], self._vector(a["force"], "force"),
                             self._vector(a["moment"], "moment")) for a in self.data["actions"]]

    @property
    def unmet(self) -> list[str]:
        """Acciones que dejan más de lo que admite la entrada."""
        return list(self.data.get("unmet", []))


class Connections(_View[ResultConnections]):
    """Piezas de connections, una lista por tipo y en el orden pedido."""

    __slots__ = ()

    @property
    def governing(self) -> ConnectionLimit | None:
        """La peor de todas las piezas con resistencia."""
        return _limit(self.data.get("governing"))

    @property
    def unstable(self) -> list[str]:
        """Piezas con alguna acción que nada equilibra; no cuentan en governing."""
        return list(self.data.get("unstable", []))

    @property
    def unmet(self) -> list[str]:
        """Disposiciones y equilibrios que no cumplen algún límite; no cuentan en governing."""
        return list(self.data.get("unmet", []))

    @property
    def balances(self) -> list[ConnectionBalance]:
        return [ConnectionBalance(p, self._scale) for p in self.data.get("balances", [])]

    @property
    def layouts(self) -> list[ConnectionLayout]:
        return [ConnectionLayout(p, self._scale) for p in self.data.get("layouts", [])]

    @property
    def groups(self) -> list[ConnectionGroup]:
        return [ConnectionGroup(p, self._scale) for p in self.data.get("groups", [])]

    @property
    def base_plates(self) -> list[BasePlate]:
        return [BasePlate(p, self._scale) for p in self.data.get("base_plates", [])]

    @property
    def tees(self) -> list[Tee]:
        return [Tee(p, self._scale) for p in self.data.get("tees", [])]

    def _plates(self, found: Iterable[ResultConnection_yield_plate],
                unit: Quantity) -> list[YieldPlate]:
        return [YieldPlate(p, self._scale, unit) for p in found]

    @property
    def held_bolts(self) -> list[YieldPlate]:
        return self._plates(self.data.get("held_bolts", []), "force")

    @property
    def end_plates(self) -> list[YieldPlate]:
        return self._plates(self.data.get("end_plates", []), "moment")

    @property
    def yield_lines(self) -> list[YieldPlate]:
        return self._plates(self.data.get("yield_lines", []), "force")

    @property
    def tube_faces(self) -> list[TubeFace]:
        return [TubeFace(p, self._scale) for p in self.data.get("tube_faces", [])]

    @property
    def block_shears(self) -> list[BlockShear]:
        return [BlockShear(p, self._scale) for p in self.data.get("block_shears", [])]

    @property
    def whitmore_sections(self) -> list[WhitmoreSection]:
        return [WhitmoreSection(p, self._scale) for p in self.data.get("whitmore_sections", [])]

    @property
    def gussets(self) -> list[Gusset]:
        return [Gusset(p, self._scale) for p in self.data.get("gussets", [])]

    @property
    def splices(self) -> list[Splice]:
        return [Splice(p, self._scale) for p in self.data.get("splices", [])]

    @property
    def shear_plates(self) -> list[ShearPlate]:
        return [ShearPlate(p, self._scale) for p in self.data.get("shear_plates", [])]

    @property
    def double_angles(self) -> list[DoubleAngle]:
        return [DoubleAngle(p, self._scale) for p in self.data.get("double_angles", [])]

    @property
    def panels(self) -> list[PanelZone]:
        return [PanelZone(p, self._scale) for p in self.data.get("panels", [])]

    @property
    def joints(self) -> list[ConnectionJoint]:
        return [ConnectionJoint(p, self._scale) for p in self.data.get("joints", [])]

    @property
    def web_forces(self) -> list[WebForce]:
        return [WebForce(p, self._scale) for p in self.data.get("web_forces", [])]

    @property
    def column_flanges(self) -> list[YieldPlate]:
        return self._plates(self.data.get("column_flanges", []), "moment")

    @property
    def sections(self) -> list[MemberSection]:
        return [MemberSection(p, self._scale) for p in self.data.get("sections", [])]

    @property
    def ties(self) -> list[Tie]:
        return [Tie(p, self._scale) for p in self.data.get("ties", [])]

    @property
    def tube_joints(self) -> list[TubeJoint]:
        return [TubeJoint(p, self._scale) for p in self.data.get("tube_joints", [])]

    @property
    def round_joints(self) -> list[RoundJoint]:
        return [RoundJoint(p, self._scale) for p in self.data.get("round_joints", [])]

    @property
    def beam_hinges(self) -> list[BeamHinge]:
        return [BeamHinge(p, self._scale) for p in self.data.get("beam_hinges", [])]

    @property
    def column_beams(self) -> list[ColumnBeam]:
        return [ColumnBeam(p, self._scale) for p in self.data.get("column_beams", [])]


@dataclass(frozen=True)
class ConnectionState:
    """Fuerzas de la barra, o de la estructura sobre el terreno, que actúan a la vez en una
    pieza, en sus ejes y en su origen."""

    source: str
    """Caso o combinación que las da."""
    action: str
    """Su nombre en Results.connections."""
    force: Vector
    moment: Vector


@dataclass(frozen=True)
class SemiRigidEnd:
    """Rigidez que una unión da a su extremo de barra."""

    stiffness: float
    """La del análisis, momento por rad."""
    initial: float
    change: float
    """Diferencia relativa con la de la unión en ese giro. Por encima de la tolerancia, no
    convergió."""
    iterations: int
    source: str
    """Caso o combinación que la fija."""
    moment: float
    rotation: float
    rotation_capacity: float | None = None
    axial: float | None = None
    """Axil de ese caso, tracción positiva, si cuenta en la rigidez."""
    shear_ratio: float | None = None
    """Cortante del panel entre el de esta viga sola, con una viga al otro lado. Negativo si la
    otra gira el panel a favor de esta."""


class JoinedConnection(_Own[ResultConnection_check]):
    """Pieza de Structure.connection_design en un nudo."""

    __slots__ = ()

    @property
    def limits(self) -> list[ConnectionStrength]:
        """El peor valor de cada límite en cada caso o combinación, que es su action, con
        all_limits."""
        return self._strengths(self.data.get("limits", []))

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def piece(self) -> str:
        return self.data["piece"]

    @property
    def node(self) -> int:
        return self.data["node"]

    @property
    def member(self) -> int | None:
        """Barra que la carga; None en un panel o si la carga la reacción."""
        return self.data.get("member")

    def _vectors(self, force: Sequence[float], moment: Sequence[float]) -> tuple[Vector, Vector]:
        x, y, z = (self._value(v, "force") for v in force)
        mx, my, mz = (self._value(v, "moment") for v in moment)
        return (x, y, z), (mx, my, mz)

    def _state(self, found: Any) -> ConnectionState | None:
        if found is None:
            return None
        force, moment = self._vectors(found["force"], found["moment"])
        return ConnectionState(found["from"], found["action"], force, moment)

    @property
    def governing(self) -> ConnectionLimit | None:
        """El límite que más se usa; None sin resistencias."""
        found = self.data.get("governing")
        if found is None:
            return None
        return ConnectionLimit(found["action"], found["limit"], found["utilization"],
                               found.get("index"), found.get("piece"))

    @property
    def state(self) -> ConnectionState | None:
        """Las fuerzas de governing."""
        return self._state(self.data.get("governing"))

    @property
    def unstable(self) -> ConnectionState | None:
        """Primer estado que nada equilibra: la pieza falla, y governing no lo cuenta."""
        return self._state(self.data.get("unstable"))

    @property
    def left_out(self) -> tuple[Vector, Vector] | None:
        """Mayor tamaño de cada fuerza y momento que este tipo de pieza no toma."""
        found = self.data.get("left_out")
        return None if found is None else self._vectors(found["force"], found["moment"])

    @property
    def semi_rigid(self) -> SemiRigidEnd | None:
        """La rigidez de la unión en el análisis, si el check la pide."""
        found = self.data.get("semi_rigid")
        if found is None:
            return None
        return SemiRigidEnd(
            self._value(found["stiffness"], "moment"), self._value(found["initial"], "moment"),
            found["change"], found["iterations"], found["from"],
            self._value(found["moment"], "moment"), found["rotation"],
            found.get("rotation_capacity"), self._maybe(found.get("axial"), "force"),
            found.get("shear_ratio"))
