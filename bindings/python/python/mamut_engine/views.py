"""Lectura de results/1 por caso, nudo y elemento, sin copiar ni recalcular.

Los valores salen en las unidades de los resultados; data es el documento, en SI."""
from __future__ import annotations

from dataclasses import dataclass
import math
from typing import Any, Generic, Literal, Sequence, TypeVar, cast

from .types import (
    ResultCable_critical, ResultCable_network, ResultCable_peak, ResultCable_point, ResultPower_line,
    ResultBuckling_mode, ResultCase, ResultChosen_options, ResultConcrete_capacity_shear, ResultConcrete_deflection, ResultConcrete_footing, ResultConcrete_joint, ResultConcrete_member, ResultConcrete_slab, ResultConcrete_strap, ResultConcrete_strip, ResultConcrete_truss, ResultConcrete_wall, ResultDrift_range, ResultEnvelope, ResultFooting, ResultFooting_bending, ResultFooting_check, ResultFooting_crack, ResultFooting_shear, ResultFooting_stress, ResultHistory_peak, ResultMember, ResultRetaining_crack, ResultRetaining_part, ResultRetaining_stress, ResultRetaining_wall, ResultSlab_crack, ResultSlab_options, ResultSlab_stress,
    ResultMember_history, ResultMemberIdentity, ResultMode, ResultNode, ResultNode_history, ResultParticipation,
    ResultPushover_result, ResultSection_state, ResultSeismic_combination, ResultSeismic_forces, ResultShell, ResultStory, ResultStory_group, ResultStory_identity,
    ResultStory_points, ResultStrip, ResultTime_history_result,
)
from .units import Quantity, Units

_D = TypeVar("_D")
_B = TypeVar("_B", ResultMember, ResultStrip)
_C = TypeVar("_C", ResultConcrete_member, ResultConcrete_strap, ResultConcrete_strip,
             ResultConcrete_wall)
Force = Literal["N", "Vy", "Vz", "T", "My", "Mz"]
_MOTION: tuple[Quantity, ...] = ("length",) * 3 + ("angle",) * 3
_ACCELERATION: tuple[Quantity, ...] = ("acceleration",) * 3 + ("angle",) * 3
_ACTION: tuple[Quantity, ...] = ("force",) * 3 + ("moment",) * 3
# Axil y dos momentos.
_COUPLED: tuple[Quantity, ...] = ("force", "moment", "moment")
# Un momento por ancho es una fuerza.
_SHELL: tuple[Quantity, ...] = (("force_per_length",) * 3 + ("force",) * 3
                                + ("force_per_length",) * 2)


class Scale:
    """Pasa los valores del motor, en SI, a las unidades de los resultados."""

    def __init__(self, units: Units, members: Sequence[ResultMemberIdentity]) -> None:
        self.units = units
        self._members = members
        self._identities: dict[int, ResultMemberIdentity] | None = None

    def end_forces(self, id: int, count: int) -> Sequence[Quantity]:
        """Magnitud de cada valor de end_forces de una barra o un resorte."""
        if self._identities is None:
            self._identities = {member["id"]: member for member in self._members}
        member = self._identities[id]
        if "end_dofs" in member:
            return ["moment" if ".R" in label else "force" for label in member["end_dofs"]]
        node: tuple[Quantity, ...] = ("force",)
        if member["element"].startswith("frame2d"):
            node = ("force", "force", "moment")
        elif member["element"].startswith("frame3d"):
            node = _ACTION
        return node * (count // len(node))


def _values(scale: Scale | None, values: Sequence[float],
            quantities: Sequence[Quantity]) -> tuple[float, ...]:
    if scale is None:
        return tuple(values)
    return tuple(scale.units.from_si(v, q) for v, q in zip(values, quantities))


class _View(Generic[_D]):
    """Vista de un objeto del documento, disponible en data."""

    __slots__ = ("data", "_scale")

    def __init__(self, data: _D, scale: Scale | None = None) -> None:
        self.data = data
        self._scale = scale

    def _value(self, value: float, quantity: Quantity) -> float:
        return value if self._scale is None else self._scale.units.from_si(value, quantity)

    def _options(self, found: ResultChosen_options) -> ChosenOptions:
        return ChosenOptions(
            tuple(ChosenBars(b["group"], b["option"], self._value(b["area"], "area"), b["count"])
                  for b in found["bars"]),
            tuple(ChosenStirrups(s["web"], s["option"], self._value(s["area"], "area"), s["legs"],
                                 self._value(s["spacing"], "length")) for s in found["stirrups"]),
            self._value(found["bar_area"], "area"), found["enough"])

    def _sides(self, chosen: ResultSlab_options) -> dict[str, ChosenOptions]:
        return {name: self._options(found)
                for name, found in (("along", chosen.get("along")),
                                    ("across", chosen.get("across"))) if found is not None}

    def __repr__(self) -> str:
        return f"{type(self).__name__}({self.data!r})"


class NodeResults(_View[ResultNode]):
    """Desplazamientos (longitud, rad) y reacciones de un nudo, en ejes globales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def displacements(self) -> tuple[float, ...]:
        """(Ux, Uy, Uz, Rx, Ry, Rz)."""
        return _values(self._scale, self.data["displacements"], _MOTION)

    @property
    def reactions(self) -> tuple[float, ...]:
        """(Fx, Fy, Fz, Mx, My, Mz)."""
        return _values(self._scale, self.data["reactions"], _ACTION)

    @property
    def ux(self) -> float:
        return self._value(self.data["displacements"][0], "length")

    @property
    def uy(self) -> float:
        return self._value(self.data["displacements"][1], "length")

    @property
    def uz(self) -> float:
        return self._value(self.data["displacements"][2], "length")

    @property
    def rx(self) -> float:
        return self.data["displacements"][3]

    @property
    def ry(self) -> float:
        return self.data["displacements"][4]

    @property
    def rz(self) -> float:
        return self.data["displacements"][5]


class FiberState(_View[ResultSection_state]):
    """Estado de una sección calculada de una barra de fibras; tracción positiva."""

    __slots__ = ()

    @property
    def position(self) -> float:
        """x/L desde el primer nudo."""
        return self.data["position"]

    @property
    def axial_strain(self) -> float:
        """Deformación en el eje de la barra."""
        return self.data["axial_strain"]

    @property
    def curvature(self) -> float:
        """Curvatura, 1/longitud."""
        value = self.data["curvature"]
        # De 1/m a 1/longitud: la inversa de una longitud.
        return value if self._scale is None else self._scale.units.to_si(value, "length")

    @property
    def axial_force(self) -> float:
        """Axil que resisten las fibras."""
        return self._value(self.data["axial_force"], "force")

    @property
    def moment(self) -> float:
        """Momento según z local que resisten las fibras."""
        return self._value(self.data["moment"], "moment")

    @property
    def strains(self) -> dict[str, tuple[float, float]]:
        """Deformación menor y mayor de cada material, por su nombre."""
        return {s["law"]: (s["min"], s["max"]) for s in self.data["strains"]}


class _Bar(_View[_B]):
    """Lo que dan igual una barra y una banda: sus fuerzas internas en ejes locales."""

    __slots__ = ()

    @property
    def stations(self) -> list[tuple[float, tuple[float, ...]]]:
        """Secciones: (x/L, (N, Vy, Vz, T, My, Mz))."""
        return [(s["position"], _values(self._scale, s["forces_local"], _ACTION))
                for s in self.data["stations"]]

    @property
    def concurrent(self) -> list[tuple[tuple[float, ...], ...]]:
        """Solo en un espectro: por sección, (N, My, Mz) cuando N tiene su valor de stations,
        luego cuando lo tiene My y luego Mz.

        En Envelope, los signos de una terna solo pueden cambiar todos a la vez; en
        SeismicCombination son los definitivos."""
        return [tuple(_values(self._scale, row, _COUPLED)
                      for row in s["concurrent"])
                for s in self.data["stations"] if "concurrent" in s]


class StripResults(_Bar[ResultStrip]):
    """Fuerzas de una banda, como si fuera una barra.

    Un corte interior tiene dos secciones: antes y después de las cargas y apoyos de sus
    nudos."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]


class MemberResults(_Bar[ResultMember]):
    """Fuerzas internas de una barra o un resorte, en sus ejes locales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def end_forces(self) -> tuple[float, ...]:
        """Acciones en los dos extremos, por nudo y GDL del elemento."""
        forces = self.data["end_forces_local"]
        quantities = () if self._scale is None else self._scale.end_forces(self.id, len(forces))
        return _values(self._scale, forces, quantities)

    @property
    def sections(self) -> list[FiberState]:
        """Las siete secciones calculadas de una barra de fibras; vacía en las demás."""
        return [FiberState(s, self._scale) for s in self.data.get("sections", [])]

    def range(self, force: Force) -> tuple[float, float]:
        """Mínimo y máximo de "N", "Vy", "Vz", "T", "My" o "Mz" a lo largo de la barra."""
        for extremes in self.data["extremes"]:
            if extremes["field"] == force:
                quantity: Quantity = "force" if force in ("N", "Vy", "Vz") else "moment"
                return (self._value(extremes["min"]["value"], quantity),
                        self._value(extremes["max"]["value"], quantity))
        raise KeyError(f"sin extremos de {force!r}; use N, Vy, Vz, T, My o Mz")


class ShellResults(_View[ResultShell]):
    """Fuerzas por unidad de ancho de un elemento de muro o losa."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def points(self) -> list[tuple[float, ...]]:
        """(Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy) en el centro y en las esquinas."""
        return [_values(self._scale, point["resultants"], _SHELL)
                for point in self.data["points"]]


@dataclass(frozen=True)
class Drift:
    """Deriva de una línea vertical."""

    value: float
    """Desplazamiento relativo entre la altura del piso, sin unidades."""
    node: int
    """Nudo de la línea en el nivel superior."""


@dataclass(frozen=True)
class DriftRange:
    """Deriva mayor y menor entre las líneas verticales de un piso."""

    max: Drift
    min: Drift

    @property
    def peak(self) -> Drift:
        """La de mayor magnitud, con su signo."""
        return self.max if abs(self.max.value) >= abs(self.min.value) else self.min


@dataclass(frozen=True)
class CutConcurrent:
    """Axil y momentos que un muro resiste juntos: (Fz, Mx, My), o (Fy, Mx, Mz) en 2D.

    Una terna por cada uno de los tres, cuando tiene su valor de bottom o top. En Envelope,
    los signos de una terna solo pueden cambiar todos a la vez."""

    bottom: tuple[tuple[float, ...], ...]
    top: tuple[tuple[float, ...], ...]


class GroupResults(_View[ResultStory_group]):
    """Fuerzas (Fx, Fy, Fz, Mx, My, Mz) que lo de arriba aplica sobre lo de abajo en los dos
    niveles de un piso, en ejes globales o en los del grupo que tenga along.

    La gravedad es negativa en vertical y una carga lateral conserva su signo. Los momentos
    son respecto a bottom_point y top_point, que están en Results.story(id)."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def bottom(self) -> tuple[float, ...]:
        """Justo encima del nivel inferior."""
        return _values(self._scale, self.data["bottom"], _ACTION)

    @property
    def top(self) -> tuple[float, ...]:
        """Justo debajo del nivel superior."""
        return _values(self._scale, self.data["top"], _ACTION)

    @property
    def concurrent(self) -> CutConcurrent | None:
        """Fuerzas que actúan juntas, para diseñar un muro; solo en un espectro."""
        data = self.data.get("concurrent")
        if data is None:
            return None

        def rows(values: list[list[float]]) -> tuple[tuple[float, ...], ...]:
            return tuple(_values(self._scale, row, _COUPLED) for row in values)

        return CutConcurrent(rows(data["bottom"]), rows(data["top"]))


@dataclass(frozen=True)
class StoryStiffness:
    """Cómo resiste un piso una carga sísmica, según su dirección.

    Las normas limitan estos cocientes para detectar pisos blandos y edificios que giran;
    aquí no hay límites. None sin fuerza, sin desplazamiento o sin pisos encima."""

    stiffness: float | None
    """Fuerza del piso entre la media de sus desplazamientos relativos mayor y menor."""
    ratio_above: float | None
    """Entre la rigidez del piso de encima."""
    ratio_three_above: float | None
    """Entre la rigidez media de los tres de encima, o de los que haya."""
    torsion_ratio: float | None
    """Deriva mayor entre la media de la mayor y la menor: 1 sin giro."""


@dataclass(frozen=True)
class StoryForce:
    """Parte de una carga sísmica que recibe un piso."""

    id: str
    weight: float
    """Peso desde encima de su nivel inferior hasta el superior."""
    force: float
    """Fuerza según la dirección, repartida entre los nudos por su peso."""
    torsion: float
    """Torsión accidental según Z."""
    center: tuple[float, ...] | None
    """(x, y) del peso, donde actúa la fuerza; None sin peso o en 2D."""
    amplification: float | None = None
    """Lo que multiplicó la torsión, ya en ella; None si no se pidió."""


@dataclass(frozen=True)
class StoryTorsion:
    """Torsión accidental de un piso en un espectro, ya sumada a los valores de Envelope."""

    id: str
    force: float
    """Lo que la planta añade al mayor cortante del piso de encima."""
    torsion: float
    """Momento según Z, hacia los dos lados."""
    amplification: float
    """Lo que multiplicó la torsión; 1 sin amplificación."""


class SeismicForces(_View[ResultSeismic_forces]):
    """Fuerza lateral equivalente de un caso."""

    __slots__ = ()

    @property
    def case(self) -> str:
        return self.data["case"]

    @property
    def direction(self) -> list[float]:
        """Dirección unitaria."""
        return self.data["direction"]

    @property
    def weight(self) -> float:
        """Peso sísmico por encima de la base."""
        return self._value(self.data["weight"], "force")

    @property
    def base_shear(self) -> float:
        """Suma de las fuerzas."""
        return self._value(self.data["base_shear"], "force")

    @property
    def stories(self) -> list[StoryForce]:
        """Un valor por piso, en el orden del modelo."""
        return [StoryForce(
            s["id"], self._value(s["weight"], "force"), self._value(s["force"], "force"),
            self._value(s["torsion"], "moment"),
            None if s["center"] is None else _values(self._scale, s["center"], ("length",) * 2),
            s.get("amplification"))
            for s in self.data["stories"]]


def _drift(data: ResultDrift_range | None) -> DriftRange | None:
    return None if data is None else DriftRange(Drift(**data["max"]), Drift(**data["min"]))


class StoryResults(GroupResults):
    """Respuesta de un piso: sus derivas y las fuerzas de todo lo que cruza sus niveles."""

    __slots__ = ()
    data: ResultStory

    @property
    def drift_x(self) -> DriftRange | None:
        """Deriva según X; None sin dos nudos en una misma vertical."""
        return _drift(self.data["drift_x"])

    @property
    def drift_y(self) -> DriftRange | None:
        """Deriva según Y; cero en 2D."""
        return _drift(self.data["drift_y"])

    @property
    def groups(self) -> list[GroupResults]:
        """La parte de cada grupo que llega al piso."""
        return [GroupResults(group, self._scale) for group in self.data["groups"]]

    @property
    def lateral(self) -> StoryStiffness | None:
        """Rigidez según la carga sísmica; solo en los casos de static_linear que la tienen."""
        data = self.data.get("lateral")
        if data is None:
            return None
        value = data["stiffness"]
        return StoryStiffness(None if value is None else self._value(value, "force_per_length"),
                              data["ratio_above"], data["ratio_three_above"],
                              data["torsion_ratio"])

    def group(self, id: str) -> GroupResults:
        """La parte de un grupo; KeyError si no llega al piso."""
        return _by_id(self.groups, id, "grupo")


class StoryPoints(_View[ResultStory_points]):
    """Puntos de los momentos de un piso o grupo: el centroide de lo que cruza cada nivel."""

    __slots__ = ()

    def _point(self, point: Sequence[float] | None) -> tuple[float, ...] | None:
        return None if point is None else _values(self._scale, point, ("length",) * 3)

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def bottom_point(self) -> tuple[float, ...] | None:
        """(x, y, z) en el nivel inferior; None si nada lo cruza."""
        return self._point(self.data["bottom_point"])

    @property
    def top_point(self) -> tuple[float, ...] | None:
        """(x, y, z) en el nivel superior; None si nada lo cruza."""
        return self._point(self.data["top_point"])


class Story(StoryPoints):
    """Piso del modelo; su masa y sus centros no dependen del caso."""

    __slots__ = ()
    data: ResultStory_identity

    @property
    def bottom(self) -> float:
        """Altura del nivel inferior."""
        return self._value(self.data["bottom"], "length")

    @property
    def top(self) -> float:
        """Altura del nivel superior."""
        return self._value(self.data["top"], "length")

    @property
    def mass(self) -> tuple[float, ...]:
        """Masa según X e Y, desde encima del nivel inferior hasta el superior; en 2D solo X.

        Las cargas dan masa en los análisis que la usan, no en el estático."""
        return _values(self._scale, self.data["mass"], ("mass",) * 2)

    @property
    def center_of_mass(self) -> tuple[float, ...] | None:
        """(x, y); None sin masa o en 2D."""
        return self._point(self.data["center_of_mass"])

    @property
    def center_of_rigidity(self) -> tuple[float, ...] | None:
        """(x, y): el punto que no se mueve si un par gira el nivel superior.

        None si no hay exactamente un diafragma en ese nivel."""
        return self._point(self.data["center_of_rigidity"])

    @property
    def groups(self) -> list[StoryPoints]:
        """Los grupos que llegan al piso."""
        return [StoryPoints(group, self._scale) for group in self.data["groups"]]

    def group(self, id: str) -> StoryPoints:
        """Puntos de un grupo; KeyError si no llega al piso."""
        return _by_id(self.groups, id, "grupo")


_I = TypeVar("_I", GroupResults, StoryResults, StoryPoints, Story, StripResults)


def _by_id(items: Sequence[_I], id: str, what: str) -> _I:
    for item in items:
        if item.id == id:
            return item
    raise KeyError(f"no hay {what} {id!r}; hay {[item.id for item in items]}")


_R = TypeVar("_R", ResultCase, ResultEnvelope)


class _Responses(Generic[_R]):
    """Nudos, barras, láminas y pisos, buscados por id."""

    def __init__(self, data: _R, scale: Scale | None = None) -> None:
        self.data = data
        self._scale = scale
        self._indices: dict[str, dict[int, object]] = {}

    def _find(self, key: str, id: int) -> object:
        # El índice se arma una vez: recorrer todos los nudos sigue siendo lineal.
        if key not in self._indices:
            items = cast("Sequence[dict[str, object]]", self.data.get(key, []))
            self._indices[key] = {cast(int, item["id"]): item for item in items}
        try:
            return self._indices[key][id]
        except KeyError:
            raise KeyError(f"no hay {id!r} en {key}") from None

    def node(self, id: int) -> NodeResults:
        """Resultados de un nudo; KeyError si no existe."""
        return NodeResults(cast(ResultNode, self._find("nodes", id)), self._scale)

    def member(self, id: int) -> MemberResults:
        """Resultados de una barra o un resorte; KeyError si no existe."""
        return MemberResults(cast(ResultMember, self._find("members", id)), self._scale)

    def shell(self, id: int) -> ShellResults:
        """Resultados de un elemento de muro o losa; KeyError si no existe."""
        return ShellResults(cast(ResultShell, self._find("shells", id)), self._scale)

    @property
    def nodes(self) -> list[NodeResults]:
        return [NodeResults(node, self._scale) for node in self.data["nodes"]]

    @property
    def members(self) -> list[MemberResults]:
        return [MemberResults(member, self._scale) for member in self.data.get("members", [])]

    @property
    def shells(self) -> list[ShellResults]:
        return [ShellResults(shell, self._scale) for shell in self.data.get("shells", [])]

    @property
    def stories(self) -> list[StoryResults]:
        """Los pisos, en el orden en que se declararon."""
        return [StoryResults(story, self._scale) for story in self.data.get("stories", [])]

    def story(self, id: str) -> StoryResults:
        """Resultados de un piso; KeyError si no existe."""
        return _by_id(self.stories, id, "piso")

    @property
    def strips(self) -> list[StripResults]:
        """Las bandas, en el orden en que se declararon."""
        return [StripResults(strip, self._scale) for strip in self.data.get("strips", [])]

    def strip(self, id: str) -> StripResults:
        """Fuerzas de una banda; KeyError si no existe."""
        return _by_id(self.strips, id, "banda")


class CaseResults(_Responses[ResultCase]):
    """Resultados de un caso o combinación, buscados por id."""


def _shape(nodes: Sequence[ResultNode], scale: Scale | None, factor: float) -> list[NodeResults]:
    """Una forma no tiene tamaño propio: traslaciones por factor y el resto en proporción."""
    if scale is None:
        return [NodeResults(node) for node in nodes]
    factor = scale.units.to_si(factor, "length")

    def scaled(values: Sequence[float], quantities: Sequence[Quantity]) -> list[float]:
        return [value * factor for value in _values(scale, values, quantities)]

    # Copias ya convertidas, sin otra escala.
    return [NodeResults({**node, "displacements": scaled(node["displacements"], _MOTION),
                         "reactions": scaled(node["reactions"], _ACTION)}) for node in nodes]


class Mode(_View[ResultMode]):
    """Modo de vibración, con masa modal unitaria en la unidad de masa de los resultados."""

    __slots__ = ()

    @property
    def period(self) -> float | None:
        """Periodo en s; None en un movimiento rígido."""
        return self.data["period"]

    @property
    def frequency_hz(self) -> float:
        return self.data["frequency_hz"]

    @property
    def shape(self) -> list[NodeResults]:
        return _shape(self.data["shape"], self._scale, self._mass_root)

    @property
    def _mass_root(self) -> float:
        return 1.0 if self._scale is None else math.sqrt(self._scale.units.to_si(1.0, "mass"))

    @property
    def participation(self) -> list[ResultParticipation]:
        """Masa efectiva y acumulada, una entrada por dirección."""
        if self._scale is None:
            return self.data["participation"]
        return [{**p, "total_mass": self._value(p["total_mass"], "mass"),
                 "free_mass": self._value(p["free_mass"], "mass"),
                 "factor": p["factor"] / self._mass_root,
                 "effective_mass": self._value(p["effective_mass"], "mass"),
                 "cumulative_effective_mass": self._value(p["cumulative_effective_mass"], "mass")}
                for p in self.data["participation"]]


@dataclass(frozen=True)
class ShapePoint:
    """Movimiento de una sección interior de una barra."""

    position: float
    """x/L desde el primer extremo."""
    displacements: tuple[float, float, float, float, float, float]
    """[Ux, Uy, Uz, Rx, Ry, Rz] globales."""


@dataclass(frozen=True)
class MemberShape:
    """Forma de una barra entre sus nudos."""

    id: int
    points: list[ShapePoint]


class BucklingMode(_View[ResultBuckling_mode]):
    """Modo de pandeo."""

    __slots__ = ()

    @property
    def factor(self) -> float:
        """Factor sobre el caso de referencia con el que pandea."""
        return self.data["eigenvalue"]

    @property
    def shape(self) -> list[NodeResults]:
        """Forma, sin magnitud física."""
        return _shape(self.data["shape"], self._scale, 1.0)

    @property
    def members(self) -> list[MemberShape]:
        """La misma forma dentro de las barras: una columna puede pandear entre dos nudos
        que no se mueven. Vacía con member_parts=1."""
        turn = 1.0 if self._scale is None else self._scale.units.to_si(1.0, "length")
        found = []
        for member in self.data.get("members", []):
            points = []
            for point in member["points"]:
                x, y, z, rx, ry, rz = point["displacements"]
                points.append(ShapePoint(
                    point["position"], (x, y, z, rx * turn, ry * turn, rz * turn)))
            found.append(MemberShape(member["id"], points))
        return found


class Envelope(_Responses[ResultEnvelope]):
    """Máximos de un espectro de respuesta, buscados por id como en CaseResults.

    No tienen signo, porque el sismo llega a cada uno en los dos sentidos, y no actúan
    juntos. MemberResults.range va de menos el máximo al máximo, y DriftRange.min es la
    línea que menos deriva."""

    @property
    def direction(self) -> list[float] | None:
        """Dirección; None en la combinación de todas."""
        return self.data["direction"]

    @property
    def base_shear(self) -> float:
        """Cortante basal según la dirección; en la combinación, el de todas."""
        return _values(self._scale, (self.data["base_shear"],), ("force",))[0]

    @property
    def scale(self) -> float | None:
        """Lo que multiplicó el espectro para llegar a minimum_shear, ya en todos los valores.

        1 si no hizo falta; None sin mínimo y en la combinación."""
        value = self.data.get("scale")
        return None if value is None else float(value)

    @property
    def accidental_torsion(self) -> list[StoryTorsion]:
        """Un valor por piso, en las direcciones con eccentricity."""
        found = []
        for t in self.data.get("accidental_torsion", []):
            force, torsion = _values(self._scale, (t["force"], t["torsion"]), ("force", "moment"))
            found.append(StoryTorsion(t["id"], force, torsion, t["amplification"]))
        return found

    @property
    def base_force(self) -> tuple[float, ...]:
        """Fuerza sobre el suelo según X, Y y Z."""
        return _values(self._scale, self.data["base_force"], ("force",) * 3)


class SeismicCombination(_View[ResultSeismic_combination]):
    """Cargas estáticas junto con el sismo de un espectro, en los dos sentidos.

    Los valores de maximum no actúan juntos, ni los de minimum. Para diseñar una sección,
    MemberResults.concurrent y GroupResults.concurrent tienen el axil y los momentos que sí."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def spectrum_factor(self) -> float:
        """Lo que multiplica la envolvente de todas las direcciones."""
        return self.data["spectrum_factor"]

    @property
    def maximum(self) -> CaseResults:
        """El mayor valor de cada respuesta, con su signo."""
        return CaseResults(self.data["maximum"], self._scale)

    @property
    def minimum(self) -> CaseResults:
        """El menor valor de cada respuesta, con su signo."""
        return CaseResults(self.data["minimum"], self._scale)

    @property
    def base_force(self) -> tuple[tuple[float, ...], tuple[float, ...]]:
        """Fuerza mayor y menor sobre el suelo según X, Y y Z."""
        force = self.data["base_force"]
        return (_values(self._scale, force["maximum"], ("force",) * 3),
                _values(self._scale, force["minimum"], ("force",) * 3))


class NodeHistory(_View[ResultNode_history]):
    """Movimiento de un nudo en cada paso: (Ux, Uy, Uz, Rx, Ry, Rz) en ejes globales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def displacements(self) -> list[tuple[float, ...]]:
        """Desplazamientos relativos al suelo (longitud, rad)."""
        return [_values(self._scale, row, _MOTION) for row in self.data["displacements"]]

    @property
    def accelerations(self) -> list[tuple[float, ...]]:
        """Aceleraciones absolutas (longitud/s², rad/s²)."""
        return [_values(self._scale, row, _ACCELERATION) for row in self.data["accelerations"]]


class MemberHistory(_View[ResultMember_history]):
    """Fuerzas de extremo de una barra o un resorte en cada paso, en sus ejes locales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def end_forces(self) -> list[tuple[float, ...]]:
        """Una fila por paso, como MemberResults.end_forces; sus valores actúan juntos."""
        rows = self.data["end_forces_local"]
        quantities = () if self._scale is None else self._scale.end_forces(self.id, len(rows[0]))
        return [_values(self._scale, row, quantities) for row in rows]


class TimeHistory(_View[ResultTime_history_result]):
    """Respuesta en el tiempo a acelerogramas; el primer paso es t = 0."""

    __slots__ = ()

    @property
    def time_step(self) -> float:
        """Tiempo entre pasos, s."""
        return self.data["time_step"]

    @property
    def periods(self) -> list[float]:
        """Periodos de los modos que responden dinámicamente, s."""
        return self.data["periods"]

    @property
    def mass_fractions(self) -> list[float | None]:
        """Por acelerograma, parte de la masa libre que representan esos modos."""
        return self.data["mass_fractions"]

    @property
    def base_shear(self) -> list[tuple[float, ...]]:
        """Fuerza sobre el suelo en cada paso, (X, Y, Z) globales."""
        return [_values(self._scale, row, ("force",) * 3) for row in self.data["base_shear"]]

    @property
    def peaks(self) -> list[ResultHistory_peak]:
        """Por acelerograma, instante (s) de su mayor cortante basal, sin static_loads.

        case da el nombre del caso con todos los valores de ese instante."""
        return self.data["peaks"]

    @property
    def nodes(self) -> list[NodeHistory]:
        """Los nudos pedidos."""
        return [NodeHistory(node, self._scale) for node in self.data["nodes"]]

    def node(self, id: int) -> NodeHistory:
        """Historia de un nudo; KeyError si no se pidió."""
        for node in self.data["nodes"]:
            if node["id"] == id:
                return NodeHistory(node, self._scale)
        raise KeyError(f"no hay historia del nudo {id!r}; pídala en nodes")

    @property
    def members(self) -> list[MemberHistory]:
        """Las barras y los resortes pedidos."""
        return [MemberHistory(member, self._scale) for member in self.data["members"]]

    def member(self, id: int) -> MemberHistory:
        """Historia de una barra o un resorte; KeyError si no se pidió."""
        for member in self.data["members"]:
            if member["id"] == id:
                return MemberHistory(member, self._scale)
        raise KeyError(f"no hay historia de la barra {id!r}; pídala en members")


@dataclass(frozen=True)
class PushoverPoint:
    """Punto de la curva de pushover."""

    displacement: float
    """Desplazamiento controlado: longitud o rad."""
    load_factor: float
    """Factor del caso lateral."""
    lateral_force: float
    """Suma del caso lateral según el GDL controlado: el cortante basal que causa."""


class PushoverCurve(_View[ResultPushover_result]):
    """Curva de resistencia, desde el final de la gravedad."""

    __slots__ = ()

    @property
    def steps(self) -> list[PushoverPoint]:
        """Puntos de la curva."""
        turns = self.data["control"]["dof"][0] == "R"
        motion: Quantity = "angle" if turns else "length"
        action: Quantity = "moment" if turns else "force"
        return [PushoverPoint(self._value(s["displacement"], motion), s["load_factor"],
                              self._value(s["lateral_force"], action))
                for s in self.data["steps"]]

    @property
    def stopped(self) -> str | None:
        """Causa por la que la curva acaba antes del último objetivo; None si llega."""
        return self.data["stopped"]


@dataclass(frozen=True)
class ConcretePlace:
    """Punto de una barra donde un valor es mayor.

    source: caso o combinación. side: "maximum" o "minimum", solo con espectro. position: x/L
    desde el primer nudo. value: parte de la resistencia que se usa, hasta 1 resiste; o la
    tensión o el ancho de fisura en servicio. force: (N, My, Mz) comparado. shear y torsion:
    (Vy, Vz) y T. longitudinal: tracción que suman a las barras. Lo que no se aplica es None."""

    source: str
    position: float
    value: float
    side: str | None = None
    force: tuple[float, float, float] | None = None
    shear: tuple[float, float] | None = None
    torsion: float | None = None
    longitudinal: float | None = None


@dataclass(frozen=True)
class Unresisted:
    """Mayores (Vy, Vz) y T que nada en la sección resiste: no se han comprobado."""

    shear: tuple[float, float]
    torsion: float


@dataclass(frozen=True)
class ChosenBars:
    """Opción de un grupo de barras, contados desde 0: área de cada barra y número."""

    group: int
    option: int
    area: float
    count: int


@dataclass(frozen=True)
class ChosenStirrups:
    """Opción de los estribos de un alma: área de todas sus ramas, ramas y separación."""

    web: str
    option: int
    area: float
    legs: int
    spacing: float


@dataclass(frozen=True)
class ChosenOptions:
    """Barras y estribos con menos acero que resisten, entre las opciones de una sección.

    bar_area: área de todas las barras. enough: si resisten; cuando ninguna opción lo hace, son
    las de más acero."""

    bars: tuple[ChosenBars, ...]
    stirrups: tuple[ChosenStirrups, ...]
    bar_area: float
    enough: bool


class ConcreteDeflection(_View[ResultConcrete_deflection]):
    """Mayor flecha de una viga de hormigón, con sus fisuras."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def source(self) -> str:
        """Caso o combinación."""
        return self.data["from"]

    @property
    def length(self) -> float:
        return self._value(self.data["length"], "length")

    @property
    def position(self) -> float:
        """Distancia desde el inicio de la viga."""
        return self._value(self.data["position"], "length")

    @property
    def deflection(self) -> tuple[float, float]:
        """Componentes según y y z locales."""
        y, z = self.data["deflection"]
        return self._value(y, "length"), self._value(z, "length")

    @property
    def cracked(self) -> float:
        """Mayor parte del estado fisurado en la viga, de 0 a 1."""
        return self.data["cracked"]


class ConcreteCapacityShear(_View[ResultConcrete_capacity_shear]):
    """Punto de una fila de barras que más usa su cortante con una rótula en cada extremo."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def source(self) -> str:
        """Caso o combinación."""
        return self.data["from"]

    @property
    def member(self) -> int:
        return self.data["member"]

    @property
    def section(self) -> str:
        return self.data["section"]

    @property
    def position(self) -> float:
        """Posición x/L en la barra."""
        return self.data["position"]

    @property
    def length(self) -> float:
        """Distancia entre rótulas."""
        return self._value(self.data["length"], "length")

    @property
    def hinges(self) -> tuple[float, float]:
        """Momento de la rótula inicial y de la final, sin signo."""
        start, end = self.data["hinges"]
        return self._value(start, "moment"), self._value(end, "moment")

    @property
    def loads(self) -> float:
        """Cortante de las cargas de la fila, como si estuviera biapoyada."""
        return self._value(self.data["loads"], "force")

    @property
    def shear(self) -> float:
        """Cortante con las rótulas."""
        return self._value(self.data["shear"], "force")

    @property
    def stirrups(self) -> float:
        """Parte usada de los estribos."""
        return self.data["stirrups"]

    @property
    def struts(self) -> float:
        """Parte usada de las bielas."""
        return self.data["struts"]

    @property
    def plain(self) -> float:
        """Parte usada de la resistencia sin estribos."""
        return self.data["plain"]

    @property
    def utilization(self) -> float:
        """La mayor de las tres: hasta 1 resiste."""
        return self.data["utilization"]


@dataclass(frozen=True)
class JointStrength:
    """Suma de resistencias a flexión en un nudo, sin factores, donde su cociente es menor.

    source: caso o combinación. ratio: columnas entre vigas."""

    source: str
    columns: float
    beams: float
    ratio: float


@dataclass(frozen=True)
class JointShear:
    """Mayor cortante horizontal de un nudo con rótulas en sus vigas.

    chords: tracciones y compresiones de las vigas que empujan el nudo. columns: cortante de
    las columnas, que lo alivia. shear: la diferencia. utilization: hasta 1 resiste."""

    source: str
    chords: float
    columns: float
    shear: float
    utilization: float


class ConcreteJoint(_View[ResultConcrete_joint]):
    """Nudo de vigas y columnas en una dirección y su contraria."""

    __slots__ = ()

    @property
    def node(self) -> int:
        return self.data["node"]

    @property
    def toward(self) -> tuple[float, float, float]:
        """Dirección, como se dio."""
        x, y, z = self.data["toward"]
        return x, y, z

    @property
    def strength(self) -> JointStrength | None:
        """Columnas frente a vigas; None si ninguna viga flecta en esa dirección."""
        found = self.data.get("strength")
        if found is None:
            return None
        return JointStrength(found["from"], self._value(found["columns"], "moment"),
                             self._value(found["beams"], "moment"), found["ratio"])

    @property
    def shear(self) -> JointShear | None:
        """Cortante del nudo; None si no se dio su resistencia."""
        found = self.data.get("shear")
        if found is None:
            return None
        return JointShear(found["from"], self._value(found["chords"], "force"),
                          self._value(found["columns"], "force"),
                          self._value(found["shear"], "force"), found["utilization"])


class _Checks(_View[_C]):
    """Lo que una sección comparada da igual en una barra, una banda o un muro."""

    __slots__ = ()

    @property
    def section(self) -> str:
        return self.data["section"]

    def _place(self, key: str, value: str,
               quantity: Quantity | None = None) -> ConcretePlace | None:
        found = cast("dict[str, Any]", self.data).get(key)
        if found is None:
            return None
        number, force, shear = found[value], found.get("force"), found.get("shear")
        coupled = None if force is None else _values(self._scale, force, _COUPLED)
        cut = None if shear is None else _values(self._scale, shear, _ACTION)
        return ConcretePlace(
            found["from"], found["position"],
            number if quantity is None else self._value(number, quantity), found.get("side"),
            None if coupled is None else (coupled[0], coupled[1], coupled[2]),
            None if cut is None else (cut[0], cut[1]),
            self._value(found["torsion"], "moment") if shear is not None else None,
            self._value(found["longitudinal"], "force") if shear is not None else None)

    @property
    def strength(self) -> ConcretePlace | None:
        """Axil y momentos frente a la resistencia."""
        return self._place("strength", "utilization")

    @property
    def stirrups(self) -> ConcretePlace | None:
        """Estribos, con cortante y torsión a la vez."""
        return self._place("stirrups", "utilization")

    @property
    def struts(self) -> ConcretePlace | None:
        """Bielas de hormigón, con cortante y torsión a la vez."""
        return self._place("struts", "utilization")

    @property
    def plain(self) -> ConcretePlace | None:
        """Cortante y torsión que la sección resiste sin estribos."""
        return self._place("plain", "utilization")

    @property
    def chosen(self) -> ChosenOptions | None:
        """Barras y estribos elegidos, si la sección tiene opciones."""
        found = self.data.get("chosen")
        return None if found is None else self._options(found)

    @property
    def unresisted(self) -> Unresisted | None:
        """Cortante y torsión que nada en la sección resiste; ceros si todo se comprueba."""
        found = self.data.get("unresisted")
        if found is None:
            return None
        shear = _values(self._scale, found["shear"], _ACTION)
        return Unresisted((shear[0], shear[1]), self._value(found["torsion"], "moment"))

    @property
    def concrete_stress(self) -> ConcretePlace | None:
        """Compresión del hormigón en servicio."""
        return self._place("concrete_stress", "stress", "stress")

    @property
    def steel_stress(self) -> ConcretePlace | None:
        """Tracción de las barras en servicio."""
        return self._place("steel_stress", "stress", "stress")

    @property
    def crack_width(self) -> ConcretePlace | None:
        """Fisura más ancha."""
        return self._place("crack_width", "width", "length")


class ConcreteMember(_Checks[ResultConcrete_member]):
    """Sección de hormigón armado comparada con todos los puntos de una barra.

    Lo que el diseño no pidió es None."""

    __slots__ = ()

    @property
    def member(self) -> int:
        return self.data["member"]

    @property
    def range(self) -> tuple[float, float] | None:
        """Parte comparada de la longitud, x/L; None es toda."""
        found = self.data.get("range")
        return None if found is None else (found[0], found[1])


class ConcreteStrap(_Checks[ResultConcrete_strap]):
    """Sección de hormigón armado comparada a lo largo de una viga de enlace y sus dos zapatas.

    En cada punto, position va de 0, el extremo exterior de la primera zapata, a 1, el de la
    segunda. Lo que el diseño no pidió es None."""

    __slots__ = ()

    @property
    def strap(self) -> str:
        return self.data["strap"]

    @property
    def unstable(self) -> list[str]:
        """Casos en que una zapata se levanta o vuelca, que no se comparan."""
        return self.data.get("unstable", [])


class ConcreteStrip(_Checks[ResultConcrete_strip]):
    """Sección de hormigón armado comparada con todos los cortes de una banda.

    Lo que el diseño no pidió es None."""

    __slots__ = ()

    @property
    def strip(self) -> str:
        return self.data["strip"]

    @property
    def truss(self) -> str | None:
        """Celosía de la que es la sección: las fuerzas no llevan el cortante y el momento que
        ella resiste."""
        return self.data.get("truss")

    @property
    def range(self) -> tuple[float, float] | None:
        """Parte comparada de la longitud, x/L; None es toda."""
        found = self.data.get("range")
        return None if found is None else (found[0], found[1])


@dataclass(frozen=True)
class WallSway:
    """Mayor zona comprimida de un muro que se dobla hacia una dirección, sin factores.

    toward: lado comprimido. source, side y position: caso, extremo y nivel del axil. depth:
    de la cara comprimida al eje neutro. length: largo de la sección en esa dirección.
    moment: resistencia a flexión con ese axil."""

    toward: tuple[float, float, float]
    source: str
    position: float
    axial: float
    depth: float
    length: float
    moment: float
    side: str | None = None


class ConcreteWall(_Checks[ResultConcrete_wall]):
    """Sección de hormigón armado comparada con las fuerzas de un muro en un piso.

    position es 0 en el nivel inferior y 1 en el superior. Lo que el diseño no pidió es None."""

    __slots__ = ()

    @property
    def group(self) -> str:
        return self.data["group"]

    @property
    def story(self) -> str:
        return self.data["story"]

    @property
    def gross_compression(self) -> ConcretePlace | None:
        """Mayor compresión de la sección bruta si fuera elástica."""
        return self._place("gross_compression", "stress", "stress")

    @property
    def sway(self) -> list[WallSway]:
        """Zona comprimida en cada dirección pedida y en su contraria."""
        rows = []
        for row in self.data.get("sway", []):
            x, y, z = row["toward"]
            rows.append(WallSway(
                (x, y, z), row["from"], row["position"], self._value(row["axial"], "force"),
                self._value(row["depth"], "length"), self._value(row["length"], "length"),
                self._value(row["moment"], "moment"), row.get("side")))
        return rows


@dataclass(frozen=True)
class TrussOutside:
    """Mayores fuerzas de una banda que su celosía no resiste: cortante y momento fuera de su
    plano, y torsión.

    utilization: lo que usan de la sección en el caso del registro; None sin sección."""

    shear: float
    moment: float
    torsion: float
    utilization: float | None


@dataclass(frozen=True)
class ChosenTies:
    """Áreas de tirante con menos acero que resisten todo.

    areas: la de cada tirante. options: su lugar en la lista, desde 0. volume: acero de todas
    las barras. enough: si resisten; cuando ninguna lo hace, son las mayores."""

    areas: dict[str, float]
    options: dict[str, int]
    volume: float
    enough: bool


@dataclass(frozen=True)
class SlabMoment:
    """Mayor momento por metro que piden las barras de una cara en una dirección, con la torsión.

    face: bottom o top. direction: along o across. tension: tracción de esas barras por metro.
    resisted: lo que resiste su sección con ella. source, shell y position: caso, lámina y
    coordenadas naturales en ella. column: la columna cuya franja reparte las fuerzas."""

    face: Literal["bottom", "top"]
    direction: Literal["along", "across"]
    moment: float
    source: str
    shell: int
    position: tuple[float, float]
    resisted: float | None = None
    tension: float = 0.0
    column: str | None = None


@dataclass(frozen=True)
class SlabUse:
    """Punto donde las barras están más cerca de su resistencia: hasta 1 resisten.

    moments: según las barras along, perpendicular a ellas y torsión, por metro; los positivos
    estiran la cara inferior. tension: la de las barras along y across, por metro. direction:
    sobre una columna cada dirección se compara sola."""

    utilization: float
    moments: tuple[float, float, float]
    source: str
    shell: int
    position: tuple[float, float]
    tension: tuple[float, float] = (0.0, 0.0)
    direction: Literal["along", "across"] | None = None
    column: str | None = None


@dataclass(frozen=True)
class SlabTension:
    """Mayor tracción que las fuerzas del plano dan a las barras de una dirección, por metro."""

    force: float
    source: str
    shell: int
    position: tuple[float, float]
    column: str | None = None


@dataclass(frozen=True)
class SlabShear:
    """Cortante por metro donde está más cerca de la resistencia: hasta 1 resiste.

    utilization: None si las secciones no dan resistencia; entonces es el mayor cortante."""

    force: float
    source: str
    shell: int
    position: tuple[float, float]
    utilization: float | None = None


@dataclass(frozen=True)
class SlabPunching:
    """Cortante de una losa alrededor de una columna, en el caso que más carga el perímetro.

    distance: de las caras al perímetro. length: su largo, sin lo que quitan bordes y huecos.
    shear: fuerza de la columna sobre la losa, positiva hacia su cara superior. moments: según
    along y su perpendicular en el nudo, con la mano derecha. point: dónde está la mayor tensión
    desde el nudo, en esas direcciones. utilization: hasta 1 resiste."""

    column: str
    distance: float
    length: float
    source: str
    shear: float
    moments: tuple[float, float]
    stress: float
    point: tuple[float, float]
    resisted: float
    utilization: float


@dataclass(frozen=True)
class SlabService:
    """Mayor tensión, o ancho de fisura, en servicio, con el momento y la tracción por metro de
    las barras de una cara y una dirección que lo causan."""

    value: float
    face: Literal["bottom", "top"]
    direction: Literal["along", "across"]
    moment: float
    tension: float
    source: str
    shell: int
    position: tuple[float, float]
    column: str | None = None


class ConcreteSlab(_View[ResultConcrete_slab]):
    """Láminas de una losa con lo que piden sus barras en dos direcciones."""

    __slots__ = ()

    @property
    def slab(self) -> str:
        return self.data["slab"]

    @property
    def required(self) -> list[SlabMoment]:
        """Una entrada por cara y dirección que necesita barras."""
        return [SlabMoment(m["face"], m["direction"], self._value(m["moment"], "force"),
                           m["from"], m["shell"], (m["position"][0], m["position"][1]),
                           self._value(m["resisted"], "force") if "resisted" in m else None,
                           self._value(m.get("tension", 0.0), "force_per_length"),
                           m.get("column"))
                for m in self.data["required"]]

    @property
    def strength(self) -> SlabUse | None:
        """Mayor uso de las barras; None sin secciones."""
        found = self.data.get("strength")
        if found is None:
            return None
        along, across, torsion = (self._value(m, "force") for m in found["moments"])
        first, second = (self._value(n, "force_per_length")
                         for n in found.get("tension", [0.0, 0.0]))
        return SlabUse(found["utilization"], (along, across, torsion), found["from"],
                       found["shell"], (found["position"][0], found["position"][1]),
                       (first, second), found.get("direction"), found.get("column"))

    @property
    def tension(self) -> SlabTension | None:
        found = self.data.get("tension")
        if found is None:
            return None
        return SlabTension(self._value(found["force"], "force_per_length"), found["from"],
                           found["shell"], (found["position"][0], found["position"][1]),
                           found.get("column"))

    @property
    def shear(self) -> SlabShear | None:
        """Mayor cortante fuera de las franjas de las columnas."""
        found = self.data.get("shear")
        if found is None:
            return None
        return SlabShear(self._value(found["force"], "force_per_length"), found["from"],
                         found["shell"], (found["position"][0], found["position"][1]),
                         found.get("utilization"))

    @property
    def punching(self) -> list[SlabPunching]:
        """Una entrada por perímetro de cada columna que lo pide."""
        return [SlabPunching(
            p["column"], self._value(p["distance"], "length"),
            self._value(p["length"], "length"), p["from"], self._value(p["shear"], "force"),
            (self._value(p["moments"][0], "moment"), self._value(p["moments"][1], "moment")),
            self._value(p["stress"], "stress"),
            (self._value(p["point"][0], "length"), self._value(p["point"][1], "length")),
            self._value(p["resisted"], "stress"), p["utilization"])
            for p in self.data.get("punching", [])]

    def _service(self, value: float, at: ResultSlab_stress | ResultSlab_crack) -> SlabService:
        return SlabService(value, at["face"], at["direction"],
                           self._value(at["moment"], "force"),
                           self._value(at.get("tension", 0.0), "force_per_length"), at["from"],
                           at["shell"], (at["position"][0], at["position"][1]),
                           at.get("column"))

    @property
    def concrete_stress(self) -> SlabService | None:
        """Mayor compresión del hormigón en servicio."""
        found = self.data.get("concrete_stress")
        return None if found is None else self._service(
            self._value(found["stress"], "stress"), found)

    @property
    def steel_stress(self) -> SlabService | None:
        """Mayor tracción de las barras en servicio."""
        found = self.data.get("steel_stress")
        return None if found is None else self._service(
            self._value(found["stress"], "stress"), found)

    @property
    def crack_width(self) -> SlabService | None:
        """Fisura más ancha en servicio, en las barras o en la cara."""
        found = self.data.get("crack_width")
        return None if found is None else self._service(
            self._value(found["width"], "length"), found)

    @property
    def chosen(self) -> dict[str, ChosenOptions]:
        """Barras elegidas en along y across, si su sección tiene opciones."""
        return self._sides(self.data.get("chosen", {}))


@dataclass(frozen=True)
class FootingPressure:
    """Mayor presión de contacto y su lugar desde el nudo, según los lados de la zapata.

    utilization: frente a la presión de su suelo, si la da; hasta 1 resiste."""

    pressure: float
    point: tuple[float, float]
    source: str
    utilization: float | None = None


@dataclass(frozen=True)
class FootingContact:
    """Menor parte de la base en contacto con el suelo."""

    fraction: float
    source: str


@dataclass(frozen=True)
class FootingCheck:
    """Lo que vuelca, desliza o levanta la zapata, frente a lo que la sujeta: hasta 1 resiste."""

    demand: float
    resisted: float
    utilization: float
    source: str


@dataclass(frozen=True)
class FootingBearing:
    """Capacidad portante por un método: presión última sobre el área efectiva."""

    method: Literal["terzaghi", "meyerhof", "hansen", "vesic"]
    pressure: float
    area: float
    demand: float
    resisted: float
    utilization: float
    source: str


@dataclass(frozen=True)
class FootingSettlement:
    """Asiento del centro con el de las demás zapatas.

    pressure: la media por encima de la que el suelo ya soportaba."""

    pressure: float
    immediate: float
    consolidation: float
    total: float
    source: str


@dataclass(frozen=True)
class FootingDistortion:
    """Mayor pendiente hacia otra zapata. settlement: el de esta menos el de la otra."""

    other: str
    settlement: float
    distance: float
    slope: float
    source: str


@dataclass(frozen=True)
class FootingBending:
    """Momento por metro que más pide a las barras de una dirección y una cara.

    Es el mayor en las caras de la columna, o el de donde se compara el cortante, con la tracción
    por metro de sus bielas (tension). resisted y utilization: None sin sección.

    En una zapata combinada, node es la columna cuya franja lo toma, en la dirección corta, y at
    su lugar desde el primer nudo, a lo largo de la fila."""

    direction: Literal["along", "across"]
    face: Literal["bottom", "top"]
    moment: float
    source: str
    resisted: float | None = None
    utilization: float | None = None
    tension: float = 0.0
    node: int | None = None
    at: float | None = None


@dataclass(frozen=True)
class FootingShear:
    """Mayor cortante por metro de una dirección. resisted y utilization: None si la sección no
    da resistencia. node y at: como en FootingBending."""

    direction: Literal["along", "across"]
    force: float
    source: str
    resisted: float | None = None
    utilization: float | None = None
    node: int | None = None
    at: float | None = None


@dataclass(frozen=True)
class FootingPunching:
    """Cortante de una zapata alrededor de su columna, en el caso que más carga el perímetro.

    shear: positivo hacia arriba, sin la presión de dentro. moments: según los lados de la
    zapata en el nudo, con la mano derecha. point: dónde está la mayor tensión desde el nudo.
    node: su columna, en una zapata combinada."""

    distance: float
    length: float
    source: str
    shear: float
    moments: tuple[float, float]
    stress: float
    point: tuple[float, float]
    resisted: float
    utilization: float
    node: int | None = None


@dataclass(frozen=True)
class FootingService:
    """Mayor tensión, o ancho de fisura, en servicio, con el momento por metro que lo causa.

    node y at: como en FootingBending."""

    value: float
    direction: Literal["along", "across"]
    face: Literal["bottom", "top"]
    moment: float
    source: str
    node: int | None = None
    at: float | None = None


class Footing(_View[ResultFooting]):
    """Zapata frente a su suelo: cada valor, en el caso donde es peor.

    Lo que no se pidió o no actúa es None."""

    __slots__ = ()

    @property
    def footing(self) -> str:
        return self.data["footing"]

    @property
    def pressure(self) -> FootingPressure | None:
        found = self.data.get("pressure")
        if found is None:
            return None
        x, y = (self._value(v, "length") for v in found["point"])
        return FootingPressure(self._value(found["pressure"], "stress"), (x, y), found["from"],
                               found.get("utilization"))

    @property
    def contact(self) -> FootingContact | None:
        found = self.data.get("contact")
        return None if found is None else FootingContact(found["fraction"], found["from"])

    def _check(self, found: ResultFooting_check | None, unit: Quantity) -> FootingCheck | None:
        if found is None:
            return None
        return FootingCheck(self._value(found["demand"], unit),
                            self._value(found["resisted"], unit), found["utilization"],
                            found["from"])

    @property
    def overturning(self) -> FootingCheck | None:
        """Momentos en el borde donde está más cerca de volcar."""
        return self._check(self.data.get("overturning"), "moment")

    @property
    def sliding(self) -> FootingCheck | None:
        """Fuerza horizontal; None si su suelo no da sliding."""
        return self._check(self.data.get("sliding"), "force")

    @property
    def uplift(self) -> FootingCheck | None:
        """Agua y tracción de la columna frente al peso."""
        return self._check(self.data.get("uplift"), "force")

    @property
    def bearing(self) -> list[FootingBearing]:
        """Una entrada por método pedido."""
        return [FootingBearing(b["method"], self._value(b["pressure"], "stress"),
                               self._value(b["area"], "area"), self._value(b["demand"], "force"),
                               self._value(b["resisted"], "force"), b["utilization"], b["from"])
                for b in self.data.get("bearing", [])]

    @property
    def settlement(self) -> FootingSettlement | None:
        found = self.data.get("settlement")
        if found is None:
            return None
        return FootingSettlement(self._value(found["pressure"], "stress"),
                                 self._value(found["immediate"], "length"),
                                 self._value(found["consolidation"], "length"),
                                 self._value(found["total"], "length"), found["from"])

    @property
    def distortion(self) -> FootingDistortion | None:
        found = self.data.get("distortion")
        if found is None:
            return None
        return FootingDistortion(found["other"], self._value(found["settlement"], "length"),
                                 self._value(found["distance"], "length"), found["slope"],
                                 found["from"])

    @property
    def unstable(self) -> list[str]:
        """Casos que algo del suelo no puede equilibrar; ahí no hay utilization."""
        return list(self.data.get("unstable", []))


class ConcreteFooting(_View[ResultConcrete_footing]):
    """Hormigón de una zapata: cada valor, en el caso donde es peor."""

    __slots__ = ()

    @property
    def footing(self) -> str:
        return self.data["footing"]

    def _strength(self, value: float | None, unit: Quantity) -> float | None:
        return None if value is None else self._value(value, unit)

    def _at(self, found: ResultFooting_bending | ResultFooting_shear | ResultFooting_stress
            | ResultFooting_crack) -> float | None:
        return self._strength(found.get("at"), "length")

    @property
    def bending(self) -> list[FootingBending]:
        """Una entrada por dirección y cara que necesita barras."""
        return [FootingBending(b["direction"], b["face"], self._value(b["moment"], "force"),
                               b["from"], self._strength(b.get("resisted"), "force"),
                               b.get("utilization"),
                               self._value(b.get("tension", 0.0), "force_per_length"),
                               b.get("node"), self._at(b))
                for b in self.data["bending"]]

    @property
    def shear(self) -> list[FootingShear]:
        return [FootingShear(s["direction"], self._value(s["force"], "force_per_length"),
                             s["from"], self._strength(s.get("resisted"), "force_per_length"),
                             s.get("utilization"), s.get("node"), self._at(s))
                for s in self.data["shear"]]

    @property
    def punching(self) -> list[FootingPunching]:
        """Una entrada por perímetro que cabe en la zapata."""
        return [FootingPunching(
            self._value(p["distance"], "length"), self._value(p["length"], "length"), p["from"],
            self._value(p["shear"], "force"),
            (self._value(p["moments"][0], "moment"), self._value(p["moments"][1], "moment")),
            self._value(p["stress"], "stress"),
            (self._value(p["point"][0], "length"), self._value(p["point"][1], "length")),
            self._value(p["resisted"], "stress"), p["utilization"], p.get("node"))
            for p in self.data.get("punching", [])]

    def _service(self, value: float,
                 at: ResultFooting_stress | ResultFooting_crack) -> FootingService:
        return FootingService(value, at["direction"], at["face"],
                              self._value(at["moment"], "force"), at["from"],
                              at.get("node"), self._at(at))

    @property
    def concrete_stress(self) -> FootingService | None:
        """Mayor compresión del hormigón en servicio."""
        found = self.data.get("concrete_stress")
        return None if found is None else self._service(
            self._value(found["stress"], "stress"), found)

    @property
    def steel_stress(self) -> FootingService | None:
        """Mayor tracción de las barras en servicio."""
        found = self.data.get("steel_stress")
        return None if found is None else self._service(
            self._value(found["stress"], "stress"), found)

    @property
    def crack_width(self) -> FootingService | None:
        """Fisura más ancha en servicio."""
        found = self.data.get("crack_width")
        return None if found is None else self._service(
            self._value(found["width"], "length"), found)

    @property
    def chosen(self) -> dict[str, ChosenOptions]:
        """Barras elegidas en along y across, si su sección tiene opciones."""
        return self._sides(self.data.get("chosen", {}))

    @property
    def unstable(self) -> list[str]:
        """Casos sin equilibrio con el suelo, que no se comparan."""
        return list(self.data.get("unstable", []))


@dataclass(frozen=True)
class RetainingState:
    """Muro en un caso, por metro. horizontal: positiva hacia la puntera. passive: lo que resiste
    el terreno de delante. from_toe: lugar de la resultante desde la punta de la puntera.
    pressures: bajo las puntas de puntera y talón. None sin equilibrio."""

    case: str
    vertical: float
    horizontal: float
    passive: float
    from_toe: float | None = None
    pressures: tuple[float, float] | None = None
    fraction: float | None = None


@dataclass(frozen=True)
class RetainingPressure:
    """Mayor presión de contacto y su distancia a la punta de la puntera."""

    pressure: float
    from_toe: float
    source: str
    utilization: float | None = None


@dataclass(frozen=True)
class RetainingBending:
    """Momento por metro que más pide a las barras de la cara que estira.

    axial: negativo en compresión. tension: la que dan las bielas del cortante. resisted: momento
    con ese axil y esa tracción; None sin sección."""

    face: Literal["front", "back", "bottom", "top"]
    moment: float
    source: str
    axial: float = 0.0
    tension: float = 0.0
    resisted: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class RetainingShear:
    """Mayor cortante por metro. resisted: None si la sección no da resistencia."""

    force: float
    source: str
    resisted: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class RetainingService:
    """Mayor tensión, o ancho de fisura, en servicio, con el momento y el axil por metro."""

    value: float
    face: Literal["front", "back", "bottom", "top"]
    moment: float
    axial: float
    source: str


class RetainingPart(_View[ResultRetaining_part]):
    """Sección del hormigón de un muro: cada valor, en el caso donde es peor."""

    __slots__ = ()

    @property
    def part(self) -> Literal["stem", "toe", "heel", "key"]:
        return self.data["part"]

    @property
    def height(self) -> float | None:
        """Altura sobre la base de una sección del alzado."""
        found = self.data.get("height")
        return None if found is None else self._value(found, "length")

    @property
    def section(self) -> str | None:
        return self.data.get("section")

    def _strength(self, value: float | None, unit: Quantity) -> float | None:
        return None if value is None else self._value(value, unit)

    @property
    def bending(self) -> list[RetainingBending]:
        """Una entrada por cara que necesita barras."""
        return [RetainingBending(b["face"], self._value(b["moment"], "force"), b["from"],
                                 self._value(b.get("axial", 0.0), "force_per_length"),
                                 self._value(b.get("tension", 0.0), "force_per_length"),
                                 self._strength(b.get("resisted"), "force"),
                                 b.get("utilization")) for b in self.data["bending"]]

    @property
    def shear(self) -> RetainingShear | None:
        found = self.data.get("shear")
        if found is None:
            return None
        return RetainingShear(self._value(found["force"], "force_per_length"), found["from"],
                              self._strength(found.get("resisted"), "force_per_length"),
                              found.get("utilization"))

    def _service(self, value: float,
                 at: ResultRetaining_stress | ResultRetaining_crack) -> RetainingService:
        return RetainingService(value, at["face"], self._value(at["moment"], "force"),
                                self._value(at.get("axial", 0.0), "force_per_length"),
                                at["from"])

    @property
    def concrete_stress(self) -> RetainingService | None:
        """Mayor compresión del hormigón en servicio."""
        found = self.data.get("concrete_stress")
        return None if found is None else self._service(
            self._value(found["stress"], "stress"), found)

    @property
    def steel_stress(self) -> RetainingService | None:
        """Mayor tracción de las barras en servicio."""
        found = self.data.get("steel_stress")
        return None if found is None else self._service(
            self._value(found["stress"], "stress"), found)

    @property
    def crack_width(self) -> RetainingService | None:
        """Fisura más ancha en servicio."""
        found = self.data.get("crack_width")
        return None if found is None else self._service(
            self._value(found["width"], "length"), found)

    @property
    def chosen(self) -> ChosenOptions | None:
        """Barras elegidas, si su sección tiene opciones."""
        found = self.data.get("chosen")
        return None if found is None else self._options(found)


class RetainingWall(_View[ResultRetaining_wall]):
    """Muro de contención de retainingWalls, por metro: cada valor, en el caso donde es peor.

    Lo que no se pidió o no actúa es None."""

    __slots__ = ()

    @property
    def wall(self) -> str:
        return self.data["wall"]

    @property
    def cases(self) -> list[RetainingState]:
        """Cada caso comparado con el suelo, en el orden pedido."""
        found = []
        for c in self.data.get("cases", []):
            at, p = c.get("from_toe"), c.get("pressures")
            found.append(RetainingState(
                c["case"], self._value(c["vertical"], "force_per_length"),
                self._value(c["horizontal"], "force_per_length"),
                self._value(c["passive"], "force_per_length"),
                None if at is None else self._value(at, "length"),
                None if p is None else (self._value(p[0], "stress"),
                                        self._value(p[1], "stress")), c.get("fraction")))
        return found

    @property
    def pressure(self) -> RetainingPressure | None:
        found = self.data.get("pressure")
        if found is None:
            return None
        return RetainingPressure(self._value(found["pressure"], "stress"),
                                 self._value(found["from_toe"], "length"), found["from"],
                                 found.get("utilization"))

    @property
    def contact(self) -> FootingContact | None:
        found = self.data.get("contact")
        return None if found is None else FootingContact(found["fraction"], found["from"])

    def _check(self, found: ResultFooting_check | None, unit: Quantity) -> FootingCheck | None:
        if found is None:
            return None
        return FootingCheck(self._value(found["demand"], unit),
                            self._value(found["resisted"], unit), found["utilization"],
                            found["from"])

    @property
    def overturning(self) -> FootingCheck | None:
        """Momentos por metro en la punta donde está más cerca de volcar."""
        return self._check(self.data.get("overturning"), "force")

    @property
    def sliding(self) -> FootingCheck | None:
        """Fuerza horizontal por metro; None si su suelo no da sliding."""
        return self._check(self.data.get("sliding"), "force_per_length")

    @property
    def uplift(self) -> FootingCheck | None:
        """Agua bajo la base frente al peso, por metro."""
        return self._check(self.data.get("uplift"), "force_per_length")

    @property
    def bearing(self) -> list[FootingBearing]:
        """Una entrada por método pedido, por metro. area: el ancho efectivo."""
        return [FootingBearing(b["method"], self._value(b["pressure"], "stress"),
                               self._value(b["area"], "length"),
                               self._value(b["demand"], "force_per_length"),
                               self._value(b["resisted"], "force_per_length"),
                               b["utilization"], b["from"])
                for b in self.data.get("bearing", [])]

    @property
    def concrete(self) -> list[RetainingPart]:
        """Secciones del alzado, la puntera, el talón y la llave, en ese orden."""
        return [RetainingPart(p, self._scale) for p in self.data.get("concrete", [])]

    @property
    def unstable(self) -> list[str]:
        """Casos que algo del suelo no puede equilibrar; ahí no hay utilization."""
        return list(self.data.get("unstable", []))


@dataclass(frozen=True)
class CableNode:
    """Desplazamiento de un nudo desde la forma de referencia. reaction: fuerza de su apoyo."""

    node: str
    displacement: tuple[float, ...]
    reaction: tuple[float, ...] | None = None


@dataclass(frozen=True)
class CableMember:
    """Axil en cada extremo, positivo a tracción, y flecha de un cable desde su cuerda."""

    member: str
    forces: tuple[float, ...]
    sag: float | None = None


@dataclass(frozen=True)
class CablePoint:
    """Un equilibrio. negative y zero: autovalores negativos y nulos de la rigidez.

    passed_critical: hay un punto crítico entre el punto anterior y este; None si no se sabe.
    Solo un punto completo tiene members y todos los nudos."""

    load_factor: float
    iterations: int
    negative: int
    zero: int
    passed_critical: bool | None
    nodes: tuple[CableNode, ...]
    members: tuple[CableMember, ...]

    @property
    def stable(self) -> bool:
        """Se sostiene con las cargas fijas."""
        return self.negative == 0 and self.zero == 0


@dataclass(frozen=True)
class CableMode:
    """Nudo en un punto crítico. mode: movimiento que no pide fuerza, sin unidades."""

    node: str
    displacement: tuple[float, ...]
    mode: tuple[float, ...]


@dataclass(frozen=True)
class CableCritical:
    """Punto límite, donde la carga da la vuelta, o bifurcación, donde cruza otro camino."""

    kind: Literal["limit", "bifurcation"]
    load_factor: float
    multiplicity: int
    nodes: tuple[CableMode, ...]


@dataclass(frozen=True)
class CableBranch:
    """Camino que cruza en la primera bifurcación. side: 1 según su modo, -1 al contrario."""

    side: Literal[1, -1]
    points: tuple[CablePoint, ...]
    critical: tuple[CableCritical, ...]
    stopped: str | None = None


@dataclass(frozen=True)
class CableCase:
    """Equilibrios de un caso, en el orden del camino. stopped: por qué acaba antes."""

    case: str
    points: tuple[CablePoint, ...]
    critical: tuple[CableCritical, ...]
    branches: tuple[CableBranch, ...]
    stopped: str | None = None


@dataclass(frozen=True)
class CablePeak:
    """Mayor axil, con su caso (source) y su factor de carga."""

    force: float
    source: str
    load_factor: float
    utilization: float | None = None


@dataclass(frozen=True)
class CableExtremes:
    """Mayores fuerzas de un miembro en todos los puntos de todos los casos."""

    member: str
    tension: CablePeak | None = None
    compression: CablePeak | None = None


@dataclass(frozen=True)
class CableFormMember:
    """Miembro en la forma hallada. unstressed_length: a la que se corta; None sin ea."""

    member: str
    length: float
    force: float
    force_density: float | None = None
    unstressed_length: float | None = None


@dataclass(frozen=True)
class CableForm:
    """Forma en equilibrio. positions: lugar de cada nudo."""

    positions: dict[str, tuple[float, ...]]
    members: tuple[CableFormMember, ...]
    steps: int | None = None


class CableNetwork(_View[ResultCable_network]):
    """Red de cables y barras de cableNetwork."""

    __slots__ = ()

    @property
    def network(self) -> str:
        return self.data["network"]

    def _vector(self, values: Sequence[float], unit: Quantity) -> tuple[float, ...]:
        return _values(self._scale, values, (unit,) * len(values))

    @property
    def form(self) -> CableForm | None:
        """Forma hallada, si se pidió."""
        found = self.data.get("form")
        if found is None:
            return None
        members = []
        for m in found["members"]:
            density, cut = m.get("force_density"), m.get("unstressed_length")
            members.append(CableFormMember(
                m["member"], self._value(m["length"], "length"), self._value(m["force"], "force"),
                None if density is None else self._value(density, "force_per_length"),
                None if cut is None else self._value(cut, "length")))
        return CableForm({n["node"]: self._vector(n["position"], "length")
                          for n in found["nodes"]}, tuple(members), found.get("steps"))

    def _points(self, points: Sequence[ResultCable_point]) -> tuple[CablePoint, ...]:
        found = []
        for p in points:
            nodes = []
            for n in p.get("nodes", []):
                reaction = n.get("reaction")
                nodes.append(CableNode(
                    n["node"], self._vector(n["displacement"], "length"),
                    None if reaction is None else self._vector(reaction, "force")))
            members = []
            for m in p.get("members", []):
                sag = m.get("sag")
                members.append(CableMember(m["member"], self._vector(m["forces"], "force"),
                                           None if sag is None else self._value(sag, "length")))
            found.append(CablePoint(p["load_factor"], p["iterations"], p["negative"], p["zero"],
                                    p.get("passed_critical"), tuple(nodes), tuple(members)))
        return tuple(found)

    def _critical(self, found: Sequence[ResultCable_critical]) -> tuple[CableCritical, ...]:
        return tuple(
            CableCritical(c["kind"], c["load_factor"], c["multiplicity"],
                          tuple(CableMode(n["node"], self._vector(n["displacement"], "length"),
                                          tuple(n["mode"])) for n in c["nodes"]))
            for c in found)

    @property
    def cases(self) -> list[CableCase]:
        """Casos en el orden pedido."""
        return [CableCase(c["case"], self._points(c["points"]),
                          self._critical(c.get("critical", [])),
                          tuple(CableBranch(b["side"], self._points(b["points"]),
                                            self._critical(b.get("critical", [])),
                                            b.get("stopped")) for b in c.get("branches", [])),
                          c.get("stopped"))
                for c in self.data.get("cases", [])]

    def _peak(self, found: ResultCable_peak | None) -> CablePeak | None:
        return None if found is None else CablePeak(
            self._value(found["force"], "force"), found["from"], found["load_factor"],
            found.get("utilization"))

    @property
    def members(self) -> list[CableExtremes]:
        """Mayor tracción y mayor compresión de cada miembro, con el caso que las da."""
        return [CableExtremes(m["member"], self._peak(m.get("tension")),
                              self._peak(m.get("compression")))
                for m in self.data.get("members", [])]


@dataclass(frozen=True)
class LineSection:
    """Vanos entre dos torres de anclaje, al tender. tension: horizontal. governs: tiempo del
    límite que la dio. unstressed_lengths: conductor de cada vano sin fuerza, a cero grados."""

    towers: tuple[str, str]
    ruling_span: float
    tension: float
    unstressed_lengths: tuple[float, ...]
    governs: str | None = None


@dataclass(frozen=True)
class LineSpan:
    """Conductor de un vano. tension: horizontal. sag: desde la cuerda, según la carga.
    swing: ángulo de su plano con la vertical, rad."""

    towers: tuple[str, str]
    tension: float
    sag: float
    support_tensions: tuple[float, ...]
    swing: float
    length: float
    lowest: tuple[float, ...]
    points: tuple[tuple[float, ...], ...] = ()


@dataclass(frozen=True)
class LineTower:
    """Fuerza sobre la torre, lugar del conductor y ángulo de la cadena, rad."""

    tower: str
    force: tuple[float, ...]
    clamp: tuple[float, ...]
    swing: float | None = None


@dataclass(frozen=True)
class LineState:
    """Línea en un estado. spans: los vanos que no están rotos."""

    state: str
    spans: tuple[LineSpan, ...]
    towers: tuple[LineTower, ...]


@dataclass(frozen=True)
class LineTension:
    """Mayor tensión en un apoyo, con su estado (source) y su vano."""

    tension: float
    source: str
    towers: tuple[str, str]
    utilization: float | None = None


@dataclass(frozen=True)
class LineSag:
    """Mayor flecha, con su estado (source) y su vano."""

    sag: float
    source: str
    towers: tuple[str, str]


@dataclass(frozen=True)
class LineSwing:
    """Cadena que más se inclina, rad, con su estado (source)."""

    swing: float
    source: str
    tower: str


def _ends(towers: Sequence[str]) -> tuple[str, str]:
    return towers[0], towers[1]


class PowerLine(_View[ResultPower_line]):
    """Línea eléctrica de powerLines."""

    __slots__ = ()

    @property
    def line(self) -> str:
        return self.data["line"]

    def _vector(self, values: Sequence[float], unit: Quantity) -> tuple[float, ...]:
        return _values(self._scale, values, (unit,) * len(values))

    @property
    def sections(self) -> list[LineSection]:
        """Cada parte entre dos torres de anclaje."""
        return [LineSection(_ends(s["towers"]), self._value(s["ruling_span"], "length"),
                            self._value(s["tension"], "force"),
                            self._vector(s["unstressed_lengths"], "length"), s.get("governs"))
                for s in self.data["sections"]]

    @property
    def states(self) -> list[LineState]:
        """Estados en el orden pedido."""
        found = []
        for state in self.data["states"]:
            spans = tuple(LineSpan(
                _ends(s["towers"]), self._value(s["tension"], "force"),
                self._value(s["sag"], "length"), self._vector(s["support_tensions"], "force"),
                s["swing"], self._value(s["length"], "length"),
                self._vector(s["lowest"], "length"),
                tuple(self._vector(p, "length") for p in s.get("points", [])))
                for s in state["spans"])
            towers = tuple(LineTower(t["tower"], self._vector(t["force"], "force"),
                                     self._vector(t["clamp"], "length"), t.get("swing"))
                           for t in state["towers"])
            found.append(LineState(state["state"], spans, towers))
        return found

    @property
    def worst_tension(self) -> LineTension | None:
        found = self.data.get("worst_tension")
        return None if found is None else LineTension(
            self._value(found["tension"], "force"), found["from"], _ends(found["towers"]),
            found.get("utilization"))

    @property
    def worst_sag(self) -> LineSag | None:
        found = self.data.get("worst_sag")
        return None if found is None else LineSag(
            self._value(found["sag"], "length"), found["from"], _ends(found["towers"]))

    @property
    def worst_swing(self) -> LineSwing | None:
        """None sin cadenas."""
        found = self.data.get("worst_swing")
        return None if found is None else LineSwing(found["swing"], found["from"], found["tower"])


class ConcreteTruss(_View[ResultConcrete_truss]):
    """Celosía de bielas y tirantes comparada con el caso que más la carga en una banda, o con
    una demanda de concreteSections."""

    __slots__ = ()

    @property
    def truss(self) -> str:
        return self.data["truss"]

    @property
    def strip(self) -> str | None:
        """Banda; None sin estructura."""
        return self.data.get("strip")

    @property
    def source(self) -> str:
        """Caso o combinación, o demanda sin estructura."""
        return self.data["from"]

    @property
    def utilization(self) -> float:
        """Demanda entre resistencia, con lo que usa la sección: hasta 1 resiste."""
        return self.data["utilization"]

    @property
    def force(self) -> tuple[float, float, float] | None:
        """Axil, cortante y momento (N, V, M) al inicio de la banda; None sin estructura."""
        found = self.data.get("force")
        if found is None:
            return None
        axial, shear, moment = found
        return (self._value(axial, "force"), self._value(shear, "force"),
                self._value(moment, "moment"))

    @property
    def bars(self) -> dict[str, tuple[float, float]]:
        """Fuerza de cada barra, tracción positiva, y su parte de la resistencia.

        Es uno de los repartos que equilibran la demanda; puede haber otros."""
        return {bar["id"]: (self._value(bar["force"], "force"), bar["utilization"])
                for bar in self.data["bars"]}

    @property
    def bar_nodes(self) -> dict[str, tuple[str, str]]:
        """Nudos de cada barra de una celosía propuesta con grid; vacío en las demás."""
        return {bar["id"]: (bar["nodes"][0], bar["nodes"][1])
                for bar in self.data["bars"] if "nodes" in bar}

    @property
    def nodes(self) -> dict[str, float]:
        """Parte de la resistencia que usa la cara más cargada de cada nudo, si hay concrete."""
        return {node["id"]: node["utilization"] for node in self.data.get("nodes", [])}

    @property
    def points(self) -> dict[str, tuple[float, float]]:
        """Lugar de cada nudo a lo largo y a lo ancho, en una celosía propuesta con grid."""
        return {node["id"]: (self._value(node["at"][0], "length"),
                             self._value(node["at"][1], "length"))
                for node in self.data.get("nodes", []) if "at" in node}

    @property
    def sizes(self) -> dict[str, tuple[float, float]]:
        """Lados de cada nudo a lo largo y a lo ancho, en una celosía propuesta con grid."""
        return {node["id"]: (self._value(node["size"][0], "length"),
                             self._value(node["size"][1], "length"))
                for node in self.data.get("nodes", []) if "size" in node}

    @property
    def outside(self) -> TrussOutside | None:
        """Lo que la celosía no resiste en la banda; None sin estructura."""
        found = self.data.get("outside")
        if found is None:
            return None
        return TrussOutside(self._value(found["shear"], "force"),
                            self._value(found["moment"], "moment"),
                            self._value(found["torsion"], "moment"), found.get("utilization"))

    @property
    def chosen(self) -> ChosenTies | None:
        """Áreas elegidas, si algún tirante tiene varias o el motor elige los nudos."""
        found = self.data.get("chosen")
        if found is None:
            return None
        return ChosenTies(
            {tie["id"]: self._value(tie["area"], "area") for tie in found["ties"]},
            {tie["id"]: tie["option"] for tie in found["ties"]},
            self._value(self._value(found["volume"], "area"), "length"), found["enough"])
