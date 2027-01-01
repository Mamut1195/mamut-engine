"""Lectura de results/1 por caso, nudo y elemento, sin copiar ni recalcular.

Los valores salen en las unidades de los resultados; data es el documento, en SI."""
from __future__ import annotations

from dataclasses import dataclass
import math
from typing import Any, Generic, Literal, Sequence, TypeVar, cast

from .types import (
    InputDof,
    ResultCable_critical, ResultCable_network, ResultCable_peak, ResultCable_point, ResultPower_line,
    ResultCase_value, ResultDam_section, ResultDam_stress, ResultElevated_tank, ResultGravity_dam, ResultSilo, ResultSilo_peak, ResultTank_cells, ResultTank_flotation, ResultTank_liquid, ResultTank_peak, ResultTank_pressures, ResultTank_wall,
    ResultInfinite_slope, ResultLiquefaction_profile, ResultLiquefaction_result, ResultSheet_wall, ResultSheet_wall_equilibrium, ResultSheet_wall_stage, ResultRecord_spectrum, ResultSoil_test, ResultStone_columns, ResultImpedance, ResultSoil_structure, ResultRigid_inclusions, ResultSite_column, ResultSite_motion, ResultSlope, ResultSlope_displacement, ResultSlope_solution, ResultWall_section,
    ResultCap_cut, ResultCap_force, ResultCap_punching_force, ResultGroup_concrete, ResultPile_concrete, ResultPile, ResultPile_group, ResultPile_use,
    ResultBuckling_mode, ResultCase, ResultChosen_options, ResultConcrete_capacity_shear, ResultConcrete_deflection, ResultConcrete_footing, ResultConcrete_footing_case, ResultConcrete_joint, ResultConcrete_member, ResultConcrete_slab, ResultConcrete_strap, ResultConcrete_strap_case, ResultConcrete_strip, ResultConcrete_truss, ResultConcrete_wall, ResultDrift_range, ResultEnvelope, ResultFooting, ResultFooting_bending, ResultFooting_case, ResultFooting_check, ResultFooting_crack, ResultFooting_shear, ResultFooting_stress, ResultHistory_peak, ResultMember, ResultRetaining_breakdown, ResultRetaining_crack, ResultRetaining_face_pressure, ResultRetaining_slab_action, ResultRetaining_slab_station, ResultRetaining_slab_total, ResultRetaining_part, ResultRetaining_stress, ResultRetaining_wall, ResultSlab_crack, ResultSlab_options, ResultSlab_stress, ResultSteel_member, ResultSteel_profile,
    ResultPropped_case, ResultPropped_wall, ResultRetaining_counterforts, ResultRetaining_joint, ResultRetaining_joint_stress,
    ResultReinforcement, ResultReinforcement_layer,
    ResultEnvelope_drifts, ResultEnvelope_member, ResultEnvelope_peaks, ResultEnvelope_strip, ResultLoad_envelope,
    ResultGround, ResultGround_pressure, ResultMember_ground, ResultMember_pressure, ResultRaft_result,
    ResultMember_history, ResultMemberIdentity, ResultMode, ResultNode, ResultHistory_parts, ResultNode_history, ResultParticipation, ResultPunching_point,
    ResultHinge_history, ResultHinge_state, ResultIsolator_history, ResultIsolator_state, ResultState_histories, ResultPushover_performance_result, ResultPushover_result, ResultSection_state, ResultSeismic_combination, ResultSeismic_forces, ResultShell, ResultStory, ResultStory_group, ResultStory_identity,
    ResultStory_points, ResultStrip, ResultTime_history_result,
    ResultDamper_history, ResultHarmonic_peak, ResultHarmonic_result, ResultWave_damper, ResultWave_member, ResultWave_node, ResultWave_rows,
    ResultCrossing_extreme, ResultFootfall_motion, ResultFootfall_node, ResultFootfall_result,
    ResultFootfall_worst, ResultMoving_crossing_result, ResultMoving_loads_result,
    ResultRandom_axes, ResultRandom_motion, ResultRandom_node, ResultRandom_vibration_result,
)
from .units import Quantity, Units

_D = TypeVar("_D")
_B = TypeVar("_B", ResultMember, ResultStrip)
_P = TypeVar("_P", ResultPile, ResultPile_group)
_F = TypeVar("_F", ResultFooting, ResultFooting_case)
_CF = TypeVar("_CF", ResultConcrete_footing, ResultConcrete_footing_case)
_S = TypeVar("_S", ResultRetaining_part, ResultCap_cut)
_C = TypeVar("_C", ResultPile_concrete, ResultConcrete_member, ResultConcrete_strap, ResultConcrete_strap_case,
             ResultConcrete_strip, ResultConcrete_wall)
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


def _damper_unit(damper: ResultDamper_history | ResultWave_damper) -> Quantity:
    return "moment" if damper.get("rotation") else "force"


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


class IsolatorState(_View[ResultIsolator_state]):
    """Estado de un aislador."""

    __slots__ = ()

    @property
    def displacement(self) -> tuple[float, float]:
        """Desplazamiento horizontal del extremo superior respecto a su eje, según X e Y."""
        x, y = self.data["displacement"]
        return self._value(x, "length"), self._value(y, "length")

    @property
    def force(self) -> tuple[float, float]:
        """Fuerza horizontal según X e Y."""
        x, y = self.data["force"]
        return self._value(x, "force"), self._value(y, "force")

    @property
    def axial_force(self) -> float:
        """Axil, positivo en tracción."""
        return self._value(self.data["axial_force"], "force")

    @property
    def elongation(self) -> float:
        """Alargamiento vertical; positivo en un péndulo que se ha levantado."""
        return self._value(self.data["elongation"], "length")


class HingeState(_View[ResultHinge_state]):
    """Estado de una rótula plástica en un extremo de una barra."""

    __slots__ = ()

    @property
    def position(self) -> float:
        """x/L desde el primer nudo: 0 o 1."""
        return self.data["position"]

    @property
    def plastic_rotation(self) -> tuple[float, float]:
        """Rotación plástica según (y, z) locales, rad."""
        y, z = self.data["plastic_rotation"]
        return y, z

    @property
    def traveled(self) -> float:
        """Rotación gastada de sus curvas, rad."""
        return self.data["traveled"]

    @property
    def axial_force(self) -> float:
        """Axil, positivo en tracción."""
        return self._value(self.data["axial_force"], "force")

    @property
    def moment(self) -> tuple[float, float]:
        """Momento según (y, z) locales, con los signos de stations."""
        y, z = self.data["moment"]
        return self._value(y, "moment"), self._value(z, "moment")

    @property
    def usage(self) -> float:
        """Momentos sobre lo que resiste ahora con su axil: 1 mientras gira."""
        return self.data["usage"]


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
        """Curvatura según z local, 1/longitud."""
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
    def curvature_y(self) -> float | None:
        """Curvatura según y local, 1/longitud; solo en el espacio."""
        value = self.data.get("curvature_y")
        if value is None or self._scale is None:
            return value
        return self._scale.units.to_si(value, "length")

    @property
    def moment_y(self) -> float | None:
        """Momento según y local que resisten las fibras; solo en el espacio."""
        value = self.data.get("moment_y")
        return None if value is None else self._value(value, "moment")

    @property
    def strains(self) -> dict[str, tuple[float, float]]:
        """Deformación menor y mayor de cada material, por su nombre."""
        return {s["law"]: (s["min"], s["max"]) for s in self.data["strains"]}

    @property
    def law_strains(self) -> dict[str, tuple[float, float]]:
        """Las mismas en cada ley como está escrita, solo con law_strains en fiber_section: lo
        que pasa del máximo del hormigón va referido a su crushing_length, y se compara con ecu."""
        return {s["law"]: (s["law_min"], s["law_max"])
                for s in self.data["strains"] if "law_min" in s}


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

    @property
    def hinges(self) -> list[HingeState]:
        """Sus rótulas plásticas, desde el primer extremo; vacía sin ellas."""
        return [HingeState(h, self._scale) for h in self.data.get("hinges", [])]

    @property
    def isolator(self) -> IsolatorState | None:
        """Desplazamiento y fuerza si es un aislador de Structure.isolator."""
        found = self.data.get("isolator")
        return IsolatorState(found, self._scale) if found is not None else None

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

    @property
    def strains(self) -> list[tuple[str, float, float]]:
        """Solo con reinforced_section: (material, menor, mayor). Primero "concrete", con las
        deformaciones principales, y luego cada capa de barras."""
        return [(s["law"], s["min"], s["max"]) for s in self.data.get("strains", [])]


class GroundResults(_View[ResultGround]):
    """Suelo de un apoyo de láminas."""

    __slots__ = ()

    def _pressure(self, point: ResultGround_pressure) -> tuple[int, float]:
        return point["node"], self._value(point["pressure"], "stress")

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def force(self) -> tuple[float, ...]:
        """(Fx, Fy, Fz) del suelo sobre las láminas, con rozamiento y terreno de fuera."""
        return _values(self._scale, self.data["force"], ("force",) * 3)

    @property
    def max(self) -> tuple[int, float]:
        """(nudo, presión) de la mayor presión."""
        return self._pressure(self.data["max"])

    @property
    def min(self) -> tuple[int, float]:
        """(nudo, presión) de la menor; negativa donde el suelo tendría que tirar."""
        return self._pressure(self.data["min"])

    @property
    def pressures(self) -> dict[int, float]:
        """Presión en cada nudo."""
        return dict(self._pressure(point) for point in self.data["pressures"])

    @property
    def contact(self) -> float | None:
        """Parte del área que apoya; None si el suelo no es compression_only."""
        return self.data.get("contact")


@dataclass(frozen=True)
class GroundStation:
    """Suelo en una sección de una barra."""

    position: float
    """x/L desde el primer nudo."""
    load: tuple[float, ...]
    """Fuerza del suelo sobre la barra por longitud, en sus ejes locales y, z."""
    pressure: float | None
    """Positiva donde empuja; None si el member_bed no tiene width."""


class MemberGround(_View[ResultMember_ground]):
    """Suelo a lo largo de las barras de un member_bed, como una sola viga."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def force(self) -> tuple[float, ...]:
        """(Fx, Fy, Fz) del suelo sobre las barras."""
        return _values(self._scale, self.data["force"], ("force",) * 3)

    @property
    def moment(self) -> tuple[float, ...]:
        """(Mx, My, Mz) de esa fuerza respecto a about."""
        return _values(self._scale, self.data["moment"], ("moment",) * 3)

    @property
    def about(self) -> tuple[float, ...]:
        """Centro de las barras, en ejes globales."""
        return _values(self._scale, self.data["about"], ("length",) * 3)

    def _pressure(self, found: ResultMember_pressure | None) -> tuple[int, float, float] | None:
        if found is None:
            return None
        return found["member"], found["position"], self._value(found["pressure"], "stress")

    @property
    def max(self) -> tuple[int, float, float] | None:
        """(barra, x/L, presión) de la mayor presión; None sin width."""
        return self._pressure(self.data.get("max"))

    @property
    def min(self) -> tuple[int, float, float] | None:
        """(barra, x/L, presión) de la menor; negativa donde el suelo tendría que tirar."""
        return self._pressure(self.data.get("min"))

    @property
    def contact(self) -> float | None:
        """Parte de la longitud que aprieta el suelo; None sin compression_only."""
        return self.data.get("contact")

    @property
    def members(self) -> dict[int, tuple[GroundStation, ...]]:
        """Las secciones de cada barra."""
        found = {}
        for member in self.data["members"]:
            stations = []
            for s in member["stations"]:
                pressure = s.get("pressure")
                stations.append(GroundStation(
                    s["position"], _values(self._scale, s["load"], ("force_per_length",) * 2),
                    None if pressure is None else self._value(pressure, "stress")))
            found[member["id"]] = tuple(stations)
        return found


@dataclass(frozen=True)
class RaftShell:
    """Lámina de una losa sobre terreno por capas."""

    id: int
    pressure: float
    """Del terreno, igual en toda la lámina; 0 donde se despega."""
    settlement: float
    """Medio de la lámina, positivo hacia abajo."""
    gap: float
    """Entre terreno y lámina donde se despega; 0 en las demás."""
    modulus: float
    """Presión entre asiento: el módulo de balasto de esta lámina en esta combinación."""


class RaftResults(_View[ResultRaft_result]):
    """Losas de Structure.raft y su terreno en una combinación."""

    __slots__ = ()

    @property
    def force(self) -> tuple[float, ...]:
        """(Fx, Fy, Fz) del terreno sobre la losa, con el rozamiento."""
        return _values(self._scale, self.data["force"], ("force",) * 3)

    @property
    def contact(self) -> float:
        """Parte de la base que apoya; menor que 1 si la losa se despega."""
        return self.data["contact"]

    @property
    def iterations(self) -> int:
        """Pasos del cálculo; uno si ninguna capa consolida por índices."""
        return self.data["iterations"]

    @property
    def max_pressure(self) -> tuple[int, float]:
        """(lámina, presión) de la mayor presión."""
        found = self.data["max_pressure"]
        return found["shell"], self._value(found["pressure"], "stress")

    @property
    def max_settlement(self) -> tuple[int, float]:
        """(lámina, asiento) del mayor asiento."""
        found = self.data["max_settlement"]
        return found["shell"], self._value(found["settlement"], "length")

    @property
    def shells(self) -> list[RaftShell]:
        """Una por lámina, en el orden dado."""
        return [RaftShell(s["id"], self._value(s["pressure"], "stress"),
                          self._value(s["settlement"], "length"), self._value(s["gap"], "length"),
                          self._value(s["modulus"], "unit_weight"))
                for s in self.data["shells"]]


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


_I = TypeVar("_I", GroupResults, StoryResults, StoryPoints, Story, StripResults,
             GroundResults, MemberGround)


def _by_id(items: Sequence[_I], id: str, what: str) -> _I:
    for item in items:
        if item.id == id:
            return item
    raise KeyError(f"no hay {what} {id!r}; hay {[item.id for item in items]}")


_R = TypeVar("_R", ResultCase, ResultEnvelope)


@dataclass(frozen=True)
class StrutForce:
    """Puntal de dos diagonales cruzadas: member es la que trabaja y force, su compresión; la otra
    no tiene fuerza."""

    id: str
    member: int
    force: float


class _Responses(Generic[_R]):
    """Nudos, barras, láminas y pisos, buscados por id."""

    def __init__(self, data: _R, scale: Scale | None = None) -> None:
        self.data: _R = data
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

    @property
    def struts(self) -> list[StrutForce]:
        """Los puntales de Structure.strut, en el orden en que se declararon."""
        return [StrutForce(s["id"], s["member"], *_values(self._scale, (s["force"],), ("force",)))
                for s in cast("dict[str, Any]", self.data).get("struts", [])]

    @property
    def grounds(self) -> list[GroundResults]:
        """El suelo de cada apoyo de láminas, en el orden en que se declararon."""
        return [GroundResults(bed, self._scale) for bed in self.data.get("ground", [])]

    def ground(self, id: str) -> GroundResults:
        """El suelo de un apoyo de láminas; KeyError si no existe."""
        return _by_id(self.grounds, id, "suelo")

    @property
    def member_grounds(self) -> list[MemberGround]:
        """El suelo de cada member_bed, en el orden en que se declararon."""
        return [MemberGround(bed, self._scale) for bed in self.data.get("member_ground", [])]

    def member_ground(self, id: str) -> MemberGround:
        """El suelo a lo largo de las barras de un member_bed; KeyError si no existe."""
        return _by_id(self.member_grounds, id, "suelo")


class CaseResults(_Responses[ResultCase]):
    """Resultados de un caso o combinación, buscados por id."""

    @property
    def raft(self) -> RaftResults | None:
        """Losa y terreno por capas; None si el análisis no fue Structure.raft."""
        found = self.data.get("raft")
        return None if found is None else RaftResults(found, self._scale)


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
    twist_rate: float | None = None
    """Derivada del giro alrededor del eje, del primer extremo al segundo; None si no alabea."""


@dataclass(frozen=True)
class MemberShape:
    """Forma de una barra entre sus nudos."""

    id: int
    points: list[ShapePoint]
    end_twist_rates: tuple[float, float] | None = None
    """twist_rate en sus dos extremos."""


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
                rate = point.get("twist_rate")
                points.append(ShapePoint(
                    point["position"], (x, y, z, rx * turn, ry * turn, rz * turn),
                    None if rate is None else rate * turn * turn))
            ends = member.get("end_twist_rates")
            found.append(MemberShape(member["id"], points, None if ends is None else (
                ends[0] * turn * turn, ends[1] * turn * turn)))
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
    def residual(self) -> tuple[float, dict[int, NodeResults]] | None:
        """Lo que añade la masa fuera de los modos, en las direcciones con residual.

        Es una respuesta estática con su signo: el cortante basal y los nudos por id. La
        envolvente suma su cuadrado al de los modos juntos."""
        found = self.data.get("residual")
        if found is None:
            return None
        shear, = _values(self._scale, (found["base_shear"],), ("force",))
        return shear, {n["id"]: NodeResults(n, self._scale) for n in found["nodes"]}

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

    @property
    def velocities(self) -> list[tuple[float, ...]]:
        """Velocidades relativas al suelo (longitud/s, rad/s).

        Vacía si el análisis solo tiene acelerogramas."""
        return [_values(self._scale, row, _MOTION) for row in self.data.get("velocities", [])]

    @property
    def parts(self) -> ResultHistory_parts | None:
        """De qué se compone el desplazamiento (Ux, Uy, Uz), para seguirlo a mano.

        Es constant, más la suma por acelerograma de modes · D - rest · a: D es el
        desplazamiento de un oscilador con el periodo de cada modo y a la aceleración del
        suelo. constant va en unidades de longitud y rest en s². None si hay fuerzas, un
        estado inicial, otro amortiguamiento o integración directa."""
        found = self.data.get("parts")
        if found is None:
            return None
        constant = _values(self._scale, found["constant"], ("length",) * 3)
        return {**found, "constant": list(constant)}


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


class HingeHistory(_View[ResultHinge_history]):
    """Una rótula en el tiempo: cada lista tiene un valor por instante de index."""

    __slots__ = ()

    @property
    def member(self) -> int:
        return self.data["member"]

    @property
    def end(self) -> Literal["i", "j"]:
        return self.data["end"]

    @property
    def plastic_rotation(self) -> list[tuple[float, ...]]:
        """Rotación plástica según (y, z) locales, rad."""
        return [tuple(row) for row in self.data["plastic_rotation"]]

    @property
    def moment(self) -> list[tuple[float, ...]]:
        """Momento según (y, z) locales, con los signos de stations."""
        return [_values(self._scale, row, ("moment",) * 2) for row in self.data["moment"]]

    @property
    def axial_force(self) -> list[float]:
        """Axil, positivo en tracción."""
        return [self._value(value, "force") for value in self.data["axial_force"]]

    @property
    def traveled(self) -> list[float]:
        """Rotación gastada de sus curvas, rad."""
        return self.data["traveled"]

    @property
    def usage(self) -> list[float]:
        """Momentos entre lo que resiste entonces con su axil: 1 mientras gira."""
        return self.data["usage"]

    @property
    def first_turn(self) -> int | None:
        """Primer instante en que ya ha girado, esté o no en index; None si no gira."""
        return self.data.get("first_turn")


class IsolatorHistory(_View[ResultIsolator_history]):
    """Un aislador en el tiempo: cada lista tiene un valor por instante de index."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def displacement(self) -> list[tuple[float, ...]]:
        """Desplazamiento horizontal del extremo superior respecto a su eje, según X e Y."""
        return [_values(self._scale, row, ("length",) * 2) for row in self.data["displacement"]]

    @property
    def force(self) -> list[tuple[float, ...]]:
        """Fuerza horizontal según X e Y."""
        return [_values(self._scale, row, ("force",) * 2) for row in self.data["force"]]

    @property
    def axial_force(self) -> list[float]:
        """Axil, positivo en tracción."""
        return [self._value(value, "force") for value in self.data["axial_force"]]

    @property
    def elongation(self) -> list[float]:
        """Alargamiento vertical."""
        return [self._value(value, "length") for value in self.data["elongation"]]


@dataclass(frozen=True)
class StoryHistory:
    """Derivas de un piso en el tiempo, sin unidades.

    drift_x y drift_y: en cada instante, la de la línea vertical donde es mayor en valor absoluto,
    con su signo. Vacías sin líneas."""

    id: str
    drift_x: list[float]
    drift_y: list[float]


class StateHistories(_View[ResultState_histories]):
    """Estados en el tiempo de las rótulas, los aisladores y los pisos pedidos en histories."""

    __slots__ = ()

    @property
    def index(self) -> list[int]:
        """Instantes guardados; el tiempo es este número por time_step."""
        return self.data["index"]

    @property
    def hinges(self) -> list[HingeHistory]:
        return [HingeHistory(hinge, self._scale) for hinge in self.data["hinges"]]

    def hinge(self, member: int, end: Literal["i", "j"]) -> HingeHistory:
        """Historia de una rótula; KeyError si no se pidió."""
        for hinge in self.data["hinges"]:
            if hinge["member"] == member and hinge["end"] == end:
                return HingeHistory(hinge, self._scale)
        raise KeyError(f"no hay historia de la rótula {end!r} de la barra {member!r}")

    @property
    def isolators(self) -> list[IsolatorHistory]:
        return [IsolatorHistory(isolator, self._scale) for isolator in self.data["isolators"]]

    def isolator(self, id: int) -> IsolatorHistory:
        """Historia de un aislador; KeyError si no se pidió."""
        for isolator in self.data["isolators"]:
            if isolator["id"] == id:
                return IsolatorHistory(isolator, self._scale)
        raise KeyError(f"no hay historia del aislador {id!r}")

    @property
    def stories(self) -> dict[str, StoryHistory]:
        """Los pisos, por su id."""
        return {story["id"]: StoryHistory(story["id"], story.get("drift_x", []),
                                          story.get("drift_y", []))
                for story in self.data["stories"]}


@dataclass(frozen=True)
class GroupEnergy:
    """Energía de un grupo en cada paso desde t = 0, fuerza por longitud.

    work: trabajo de sus elementos, recuperable o no; es parte de la energía de deformación.
    damped: lo que disipan sus amortiguadores y su part_damping."""

    work: list[float]
    damped: list[float]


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
        """Por acelerograma, instante (s) de su mayor cortante basal, sin static_loads. Con
        fuerzas o un estado inicial, también el de la mayor fuerza según cada eje global.

        case da el nombre del caso con todos los valores de ese instante."""
        return self.data["peaks"]

    @property
    def damping_ratios(self) -> list[float]:
        """Amortiguamiento de cada modo; vacía si solo hay acelerogramas. Con nonlinear, solo si
        se pide damping_state."""
        return self.data.get("damping_ratios", [])

    @property
    def initial_energy(self) -> list[float | None] | None:
        """Partes de la energía inicial, de deformación y cinética, que dan los modos."""
        return self.data.get("initial_energy")

    @property
    def energy(self) -> list[tuple[float, ...]]:
        """Energía cinética, de deformación, disipada y aportada en cada paso (fuerza por
        longitud); solo en la integración directa."""
        return [_values(self._scale, row, ("moment",) * 4) for row in self.data.get("energy", [])]

    @property
    def dampers(self) -> dict[str, list[float]]:
        """Fuerza de cada amortiguador en cada paso, positiva en tracción. Los de giro dan su
        momento, positivo si el segundo nudo gira más deprisa que el primero."""
        return {damper["id"]: [self._value(force, _damper_unit(damper))
                               for force in damper["forces"]]
                for damper in self.data.get("dampers", [])}

    @property
    def iterations(self) -> int:
        """Iteraciones de todos los pasos; solo con nonlinear."""
        return self.data.get("iterations", 0)

    @property
    def stopped(self) -> str | None:
        """Por qué una respuesta no lineal acaba antes del último paso; None si llega."""
        return self.data.get("stopped")

    @property
    def histories(self) -> StateHistories | None:
        """Estados en el tiempo pedidos en nonlinear con histories."""
        found = self.data.get("histories")
        return None if found is None else StateHistories(found, self._scale)

    @property
    def energy_groups(self) -> dict[str, GroupEnergy]:
        """Energía de cada grupo pedido en nonlinear, por su id. Lo que falta hasta energy es de
        lo que no está en ningún grupo y del amortiguamiento de toda la estructura."""
        def joined(values: list[float]) -> list[float]:
            return [self._value(value, "moment") for value in values]
        return {group["id"]: GroupEnergy(joined(group["work"]), joined(group["damped"]))
                for group in self.data.get("energy_groups", [])}

    @property
    def hinge_energy(self) -> list[float]:
        """Trabajo plástico de todas las rótulas en cada paso; vacía si no se pidió energy_groups.
        Es parte de la energía de deformación y del work del grupo de su barra: no lo reste dos
        veces."""
        return [self._value(value, "moment") for value in self.data.get("hinge_energy", [])]

    @property
    def ritz_residual(self) -> float | None:
        """En el análisis rápido, lo que los vectores dejan fuera del movimiento, entre el total.
        No es el error, que puede ser mucho mayor: está en ritz_error."""
        return self.data.get("ritz_residual")

    @property
    def ritz_vectors(self) -> int | None:
        """Número de vectores del análisis no lineal rápido; None en la integración directa."""
        return self.data.get("ritz_vectors")

    @property
    def ritz_error(self) -> RitzError | None:
        """Error de esos vectores, medido con más; None en la integración directa. Por encima
        de ritz_tolerance, o de 0.05 con ritz_vectors, hay un aviso, API-W-RITZ-VECTORS."""
        found = self.data.get("ritz_error")
        return None if found is None else RitzError(**found)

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
class Waves:
    """Amplitud y fase de varios valores, con una fila por frecuencia.

    En el tiempo, cada valor es amplitude·cos(2π f t + phase)."""

    amplitude: list[tuple[float, ...]]
    phase: list[tuple[float, ...]]
    """Ángulo por delante del coseno, rad."""


def _waves(scale: Scale | None, rows: ResultWave_rows, quantities: Sequence[Quantity]) -> Waves:
    return Waves([_values(scale, row, quantities) for row in rows["amplitude"]],
                 [tuple(row) for row in rows["phase"]])


class HarmonicNode(_View[ResultWave_node]):
    """Vibración de un nudo: (Ux, Uy, Uz, Rx, Ry, Rz) en ejes globales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def displacements(self) -> Waves:
        """Relativos al suelo (longitud, rad)."""
        return _waves(self._scale, self.data["displacements"], _MOTION)

    @property
    def accelerations(self) -> Waves:
        """Absolutas (longitud/s², rad/s²)."""
        return _waves(self._scale, self.data["accelerations"], _ACCELERATION)

    @property
    def reactions(self) -> Waves:
        """Reacciones elásticas (fuerza, momento)."""
        return _waves(self._scale, self.data["reactions"], _ACTION)


class HarmonicMember(_View[ResultWave_member]):
    """Vibración de una barra o un resorte, en sus ejes locales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def end_forces(self) -> Waves:
        """Fuerzas de extremo, en el orden de MemberResults.end_forces."""
        rows = self.data["end_forces_local"]
        count = len(rows["amplitude"][0])
        quantities = () if self._scale is None else self._scale.end_forces(self.id, count)
        return _waves(self._scale, rows, quantities)


class Harmonic(_View[ResultHarmonic_result]):
    """Vibración permanente en cada frecuencia, sin static_loads."""

    __slots__ = ()

    @property
    def frequencies(self) -> list[float]:
        """Frecuencias, Hz."""
        return self.data["frequencies"]

    @property
    def natural_frequencies(self) -> list[float]:
        """Frecuencias de los modos, Hz; vacía en la solución directa."""
        return self.data["natural_frequencies"]

    @property
    def base_force(self) -> Waves:
        """Fuerza elástica sobre el suelo, (X, Y, Z) globales; los amortiguadores que llegan
        a él suman la suya."""
        return _waves(self._scale, self.data["base_force"], ("force",) * 3)

    @property
    def peaks(self) -> list[ResultHarmonic_peak]:
        """Frecuencia de la mayor fuerza sobre el suelo según cada eje global que la tiene.

        case y opposite nombran los casos de los dos extremos de ese ciclo."""
        return self.data["peaks"]

    @property
    def nodes(self) -> list[HarmonicNode]:
        """Los nudos pedidos."""
        return [HarmonicNode(node, self._scale) for node in self.data["nodes"]]

    def node(self, id: int) -> HarmonicNode:
        """Vibración de un nudo; KeyError si no se pidió."""
        for node in self.data["nodes"]:
            if node["id"] == id:
                return HarmonicNode(node, self._scale)
        raise KeyError(f"no hay respuesta del nudo {id!r}; pídala en nodes")

    @property
    def members(self) -> list[HarmonicMember]:
        """Las barras y los resortes pedidos."""
        return [HarmonicMember(member, self._scale) for member in self.data["members"]]

    def member(self, id: int) -> HarmonicMember:
        """Vibración de una barra o un resorte; KeyError si no se pidió."""
        for member in self.data["members"]:
            if member["id"] == id:
                return HarmonicMember(member, self._scale)
        raise KeyError(f"no hay respuesta de la barra {id!r}; pídala en members")

    @property
    def dampers(self) -> dict[str, tuple[list[float], list[float]]]:
        """Amplitud y fase de la fuerza de cada amortiguador, positiva en tracción, o del
        momento de los de giro."""
        return {damper["id"]: ([self._value(force, _damper_unit(damper))
                                for force in damper["amplitude"]],
                               damper["phase"]) for damper in self.data["dampers"]}


@dataclass(frozen=True)
class RandomValues:
    """Valores aleatorios de media nula."""

    rms: tuple[float, ...]
    """Media cuadrática."""
    frequency: tuple[float, ...]
    """Frecuencia media, Hz."""
    peak: tuple[float, ...]
    """Mayor valor esperado en la duración."""


def _random(scale: Scale | None, found: ResultRandom_axes | ResultRandom_motion,
            quantities: Sequence[Quantity]) -> RandomValues:
    return RandomValues(_values(scale, found["rms"], quantities), tuple(found["frequency"]),
                        _values(scale, found["peak"], quantities))


class RandomNode(_View[ResultRandom_node]):
    """Vibración aleatoria de un nudo: (Ux, Uy, Uz, Rx, Ry, Rz) en ejes globales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def accelerations(self) -> RandomValues:
        """Absolutas, con acceleration_weight (longitud/s², rad/s²)."""
        return _random(self._scale, self.data["accelerations"], _ACCELERATION)


class RandomVibration(_View[ResultRandom_vibration_result]):
    """Vibración aleatoria estacionaria, sin la parte media."""

    __slots__ = ()

    @property
    def natural_frequencies(self) -> list[float]:
        """Frecuencias de los modos, Hz."""
        return self.data["natural_frequencies"]

    @property
    def damping_ratios(self) -> list[float]:
        """Amortiguamiento de cada modo."""
        return self.data["damping_ratios"]

    @property
    def base_force(self) -> RandomValues:
        """Fuerza elástica sobre el suelo, (X, Y, Z) globales."""
        return _random(self._scale, self.data["base_force"], ("force",) * 3)

    @property
    def nodes(self) -> list[RandomNode]:
        """Los nudos pedidos."""
        return [RandomNode(node, self._scale) for node in self.data["nodes"]]

    def node(self, id: int) -> RandomNode:
        """Vibración de un nudo; KeyError si no se pidió."""
        for node in self.data["nodes"]:
            if node["id"] == id:
                return RandomNode(node, self._scale)
        raise KeyError(f"no hay respuesta del nudo {id!r}; pídala en nodes")


@dataclass(frozen=True)
class ControlExtreme:
    """Extremo de un control en un cruce."""

    case: str
    """Caso con todo lo que actúa junto con él."""
    value: float
    front: float
    """Posición de la primera fuerza desde el inicio de la línea."""


def _quantity(component: str) -> Quantity:
    if component in ("N", "Vy", "Vz"):
        return "force"
    if component in ("T", "My", "Mz"):
        return "moment"
    return "length" if component[0] == "U" else "angle"


class TrainCrossing(_View[ResultMoving_crossing_result]):
    """Un tren que recorrió la línea, con static_loads."""

    __slots__ = ("_components",)

    def __init__(self, data: ResultMoving_crossing_result, scale: Scale | None,
                 components: dict[str, str]) -> None:
        super().__init__(data, scale)
        self._components = components

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def speed(self) -> float | None:
        """Velocidad (longitud/s); None si es estático."""
        speed = self.data.get("speed")
        return None if speed is None else self._value(speed, "length")

    @property
    def time_step(self) -> float | None:
        """Segundos entre pasos; None si es estático."""
        return self.data.get("time_step")

    @property
    def fronts(self) -> list[float]:
        """Posición de la primera fuerza en cada paso, desde el inicio de la línea."""
        return [self._value(front, "length") for front in self.data["fronts"]]

    def _extreme(self, found: ResultCrossing_extreme, component: str) -> ControlExtreme:
        return ControlExtreme(found["case"], self._value(found["value"], _quantity(component)),
                              self._value(found["front"], "length"))

    def control(self, id: str) -> tuple[ControlExtreme, ControlExtreme]:
        """Máximo y mínimo de un control; KeyError si no existe."""
        for found in self.data["controls"]:
            if found["control"] == id:
                component = self._components[id]
                return (self._extreme(found["maximum"], component),
                        self._extreme(found["minimum"], component))
        raise KeyError(f"no hay control {id!r}")

    def node(self, id: int) -> NodeHistory:
        """Historia de un nudo; en un cruce estático solo tiene desplazamientos. KeyError si no
        se pidió."""
        for node in self.data["nodes"]:
            if node["id"] == id:
                return NodeHistory(node, self._scale)
        raise KeyError(f"no hay historia del nudo {id!r}; pídala en nodes")


class MovingLoads(_View[ResultMoving_loads_result]):
    """Trenes de fuerzas a lo largo de una línea de barras."""

    __slots__ = ()

    @property
    def positions(self) -> list[float]:
        """Posiciones de la fuerza unidad, desde el inicio de la línea."""
        return [self._value(position, "length") for position in self.data["positions"]]

    @property
    def periods(self) -> list[float]:
        """Periodos de los modos, en s; vacía si ningún cruce tiene velocidad."""
        return self.data["periods"]

    def influence(self, control: str) -> list[float]:
        """Línea de influencia de un control: su valor con una fuerza unidad en cada posición,
        sin static_loads. KeyError si no existe."""
        for line in self.data["influence"]:
            if line["control"] == control:
                unit = 1.0 if self._scale is None else self._scale.units.to_si(1.0, "force")
                quantity = _quantity(line["component"])
                return [self._value(value * unit, quantity) for value in line["values"]]
        raise KeyError(f"no hay control {control!r}")

    @property
    def crossings(self) -> list[TrainCrossing]:
        """Los cruces, en su orden."""
        components: dict[str, str] = {
            line["control"]: line["component"] for line in self.data["influence"]}
        return [TrainCrossing(found, self._scale, components) for found in self.data["crossings"]]

    def crossing(self, id: str) -> TrainCrossing:
        """Un cruce; KeyError si no existe."""
        for found in self.crossings:
            if found.id == id:
                return found
        raise KeyError(f"no hay cruce {id!r}")


@dataclass(frozen=True)
class FootfallMotion:
    """Máximo y media cuadrática de cada componente, (Ux, Uy, Uz, Rx, Ry, Rz)."""

    peak: tuple[float, ...]
    rms: tuple[float, ...]


@dataclass(frozen=True)
class FootfallPace:
    """Aceleraciones de un nudo a un paso (longitud/s², rad/s²)."""

    pace: float
    """Pasos por segundo."""
    steady: FootfallMotion
    """Vibración permanente."""
    harmonics: Waves
    """La permanente, con una fila por armónico."""
    from_rest: FootfallMotion | None
    """Desde el reposo, con su mayor media cuadrática en la ventana; None sin walk."""


class FootfallNode(_View[ResultFootfall_node]):
    """Vibración de un nudo por pisadas."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    def _motion(self, found: ResultFootfall_motion) -> FootfallMotion:
        return FootfallMotion(_values(self._scale, found["peak"], _ACCELERATION),
                              _values(self._scale, found["rms"], _ACCELERATION))

    @property
    def paces(self) -> list[FootfallPace]:
        """Una por paso pedido."""
        found = []
        for pace in self.data["paces"]:
            rest = pace.get("from_rest")
            found.append(FootfallPace(
                pace["pace"], self._motion({"peak": pace["peak"], "rms": pace["rms"]}),
                _waves(self._scale, pace["harmonics"], _ACCELERATION),
                None if rest is None else self._motion(rest)))
        return found

    @property
    def impulse(self) -> FootfallMotion | None:
        """Velocidad tras un paso (longitud/s, rad/s); None sin impulse."""
        found = self.data.get("impulse")
        return None if found is None else FootfallMotion(
            _values(self._scale, found["peak"], _MOTION),
            _values(self._scale, found["rms"], _MOTION))


class Footfall(_View[ResultFootfall_result]):
    """Vibración por personas en los nudos pedidos."""

    __slots__ = ()

    @property
    def natural_frequencies(self) -> list[float]:
        """Frecuencias de los modos, Hz."""
        return self.data["natural_frequencies"]

    @property
    def worst(self) -> ResultFootfall_worst | None:
        """Mayor media cuadrática de una traslación, con su nudo, componente y paso: la que
        parte del reposo si hay walk, y la permanente si no. None si nada se mueve."""
        found = self.data["worst"]
        if found is None:
            return None
        return {**found, "rms": self._value(found["rms"], "acceleration")}

    @property
    def nodes(self) -> list[FootfallNode]:
        """Los nudos pedidos."""
        return [FootfallNode(node, self._scale) for node in self.data["nodes"]]

    def node(self, id: int) -> FootfallNode:
        """Vibración de un nudo; KeyError si no se pidió."""
        for node in self.data["nodes"]:
            if node["id"] == id:
                return FootfallNode(node, self._scale)
        raise KeyError(f"no hay respuesta del nudo {id!r}; pídala en nodes")


@dataclass(frozen=True)
class PushoverPoint:
    """Punto de la curva de pushover."""

    displacement: float
    """Desplazamiento controlado: longitud o rad."""
    load_factor: float
    """Factor del caso lateral."""
    lateral_force: float
    """Suma del caso lateral según el GDL controlado: el cortante basal que causa."""


class PerformancePoint(_View[ResultPushover_performance_result]):
    """Desplazamiento que pide un sismo a la estructura como un solo grado de libertad."""

    __slots__ = ()

    @property
    def period(self) -> float:
        """Periodo de la curva bilineal del oscilador, s."""
        return self.data["period"]

    @property
    def strength_ratio(self) -> float:
        """Fuerza elástica entre la de fluencia."""
        return self.data["strength_ratio"]

    @property
    def ductility(self) -> float:
        """Desplazamiento entre el de fluencia."""
        return self.data["ductility"]

    @property
    def participation(self) -> float:
        """Factor de participación de la forma del reparto."""
        return self.data["participation"]

    @property
    def mass(self) -> float:
        """Masa del oscilador."""
        return self._value(self.data["mass"], "mass")

    @property
    def yield_displacement(self) -> float:
        """Desplazamiento de fluencia del oscilador."""
        return self._value(self.data["yield_displacement"], "length")

    @property
    def yield_force(self) -> float:
        """Fuerza de fluencia del oscilador."""
        return self._value(self.data["yield_force"], "force")

    @property
    def hardening(self) -> float:
        """Pendiente tras fluir entre la de antes."""
        return self.data["hardening"]

    @property
    def acceleration(self) -> float:
        """Aceleración espectral elástica en ese periodo."""
        return self._value(self.data["acceleration"], "acceleration")

    @property
    def displacement(self) -> float:
        """Desplazamiento del oscilador."""
        return self._value(self.data["displacement"], "length")

    @property
    def control_displacement(self) -> float:
        """El del GDL de control desde el final de la gravedad, positivo al empujar."""
        return self._value(self.data["control_displacement"], "length")

    @property
    def force(self) -> float:
        """Resultante del reparto ahí, o al final de la curva si no llega."""
        return self._value(self.data["force"], "force")

    @property
    def within_curve(self) -> bool:
        """Si la curva llega; entonces case("performance") tiene los resultados."""
        return self.data["within_curve"]


class PushoverCurve(_View[ResultPushover_result]):
    """Curva de resistencia, desde el final de la gravedad."""

    __slots__ = ()

    @property
    def steps(self) -> list[PushoverPoint]:
        """Puntos de la curva."""
        turns = self.data["control"].get("dof", "U")[0] == "R"
        motion: Quantity = "angle" if turns else "length"
        action: Quantity = "moment" if turns else "force"
        return [PushoverPoint(self._value(s["displacement"], motion), s["load_factor"],
                              self._value(s["lateral_force"], action))
                for s in self.data["steps"]]

    @property
    def stopped(self) -> str | None:
        """Causa por la que la curva acaba antes del último objetivo; None si llega."""
        return self.data["stopped"]

    @property
    def unit_force(self) -> tuple[float, ...]:
        """Resultante del reparto lateral según X, Y y Z con factor 1."""
        return tuple(self._value(f, "force") for f in self.data["unit_force"])

    @property
    def mode(self) -> int | None:
        """Modo de un reparto modal, desde 1."""
        return self.data.get("mode")

    @property
    def performance(self) -> PerformancePoint | None:
        """Lo que pide el sismo; None si no se dio."""
        found = self.data.get("performance")
        return None if found is None else PerformancePoint(found, self._scale)

    @property
    def modes(self) -> list[PushoverCurve]:
        """La curva de cada modo si se combinan; lo demás es del que mueve más masa."""
        return [PushoverCurve(curve, self._scale) for curve in self.data.get("modes", [])]


@dataclass(frozen=True)
class InfillPart:
    """Parte de las fuerzas de un punto que añade un relleno de infill_pushes, ya sumada en ellas.

    shear: (Vy, Vz). moment: (My, Mz)."""

    id: str
    shear: tuple[float, float]
    moment: tuple[float, float]


@dataclass(frozen=True)
class ConcretePlace:
    """Punto de una barra donde un valor es mayor.

    source: caso o combinación. side: "maximum" o "minimum", solo con espectro. position: x/L
    desde el primer nudo. value: parte de la resistencia que se usa, hasta 1 resiste; o la
    tensión o el ancho de fisura en servicio. force: (N, My, Mz) comparado. shear y torsion:
    (Vy, Vz) y T. longitudinal: tracción que suman a las barras. resisted: cortante según y y
    según z que la sección resiste, cada uno solo, con shear_resisted. infills: lo que empujan
    los rellenos, ya en las fuerzas. Lo que no se aplica es None."""

    source: str
    position: float
    value: float
    side: str | None = None
    force: tuple[float, float, float] | None = None
    shear: tuple[float, float] | None = None
    torsion: float | None = None
    longitudinal: float | None = None
    resisted: tuple[float | None, float | None] | None = None
    infills: tuple[InfillPart, ...] = ()


@dataclass(frozen=True)
class HingeMoment:
    """Rótula de un extremo de la fila, 0 o 1, en un caso: momento en el sentido negativo y en el
    positivo, con su signo."""

    source: str
    member: int
    end: int
    axial: float
    moments: tuple[float, float]


@dataclass(frozen=True)
class RequiredSteel:
    """Área mínima de un grupo de barras con la que la sección resiste, con los demás grupos como
    están; None si ninguna basta. provided es la que trabaja ahí."""

    group: int
    area: float | None
    provided: float


@dataclass(frozen=True)
class ConcreteStation:
    """Punto de una barra en un caso: lo que se pide ahí y lo que la sección resiste.

    beside: "before" o "after" donde empiezan o acaban barras. utilization y force: con las tres
    fuerzas creciendo a la vez. moment_utilization: con el axil constante; None si no resiste el
    axil. moments: resistidos según y y según z, cada uno (negativo, positivo). shear, torsion y
    shear_resisted: cortante pedido y resistido. stirrups, struts y plain: partes usadas.
    bar_stress: menor y mayor tensión de las barras; None si no se pidió o no resiste. infills:
    lo que empujan los rellenos, ya en las fuerzas."""

    source: str
    position: float
    side: str | None
    beside: str | None
    utilization: float | None
    force: tuple[float, float, float] | None
    moment_utilization: float | None
    moments: tuple[tuple[float | None, float | None], tuple[float | None, float | None]] | None
    shear: tuple[float, float] | None
    torsion: float | None
    shear_resisted: tuple[float | None, float | None] | None
    stirrups: float | None
    struts: float | None
    plain: float | None
    bar_stress: tuple[float, float] | None
    required_steel: list[RequiredSteel]
    infills: tuple[InfillPart, ...] = ()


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
    def hinge_moments(self) -> list[HingeMoment]:
        """Todas las rótulas de la fila en cada caso, si se pide hinge_moments."""
        return [HingeMoment(h["from"], h["member"], h["end"], self._value(h["axial"], "force"),
                            (self._value(h["moments"][0], "moment"),
                             self._value(h["moments"][1], "moment")))
                for h in self.data.get("hinge_moments", [])]

    @property
    def infills(self) -> tuple[InfillPart, ...]:
        """Lo que empujan los rellenos en ese punto, ya en las fuerzas."""
        return _infill_parts(self._scale, cast("dict[str, Any]", self.data))

    @property
    def torsion(self) -> float | None:
        """Torsión del análisis en ese punto; None si la fila no la cuenta."""
        found = self.data.get("torsion")
        return None if found is None else self._value(found, "moment")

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


def _infill_parts(scale: Scale | None, found: dict[str, Any]) -> tuple[InfillPart, ...]:
    parts = []
    for p in found.get("infills", []):
        vy, vz = _values(scale, p["shear"], ("force", "force"))
        my, mz = _values(scale, p["moment"], ("moment", "moment"))
        parts.append(InfillPart(p["id"], (vy, vz), (my, mz)))
    return tuple(parts)


class _Checks(_View[_C]):
    """Lo que una sección comparada da igual en una barra, una banda o un muro."""

    __slots__ = ()

    @property
    def section(self) -> str:
        """Vacío si no hay una propia: una viga de enlace solo con diagramas, o uno de sus casos."""
        return cast("dict[str, Any]", self.data).get("section", "")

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
            self._value(found["longitudinal"], "force") if shear is not None else None,
            self._pair(found.get("resisted"), "force") if shear is not None else None,
            _infill_parts(self._scale, found))

    def _pair(self, found: Sequence[float | None] | None,
              quantity: Quantity) -> tuple[float | None, float | None] | None:
        if found is None:
            return None
        a, b = (None if v is None else self._value(v, quantity) for v in found)
        return a, b

    @property
    def stations(self) -> list[ConcreteStation]:
        """Todos los puntos comparados con strength, si el diseño pide stations."""
        return [self._station(s) for s in cast("dict[str, Any]", self.data).get("stations", [])]

    def _station(self, s: dict[str, Any]) -> ConcreteStation:
        shear, bars = s.get("shear"), s.get("bar_stress")
        force = None if "force" not in s else _values(self._scale, s["force"], _COUPLED)
        cut = None if shear is None else _values(self._scale, shear["shear"], _ACTION)
        moments = [self._pair(m, "moment") for m in s.get("moments", [])]
        steel = [RequiredSteel(
            g["group"], None if g["area"] is None else self._value(g["area"], "area"),
            self._value(g["provided"], "area")) for g in s.get("required_steel", [])]
        return ConcreteStation(
            s["from"], s["position"], s.get("side"), s.get("beside"), s.get("utilization"),
            None if force is None else (force[0], force[1], force[2]),
            s["constant_axial"]["utilization"] if "constant_axial" in s else None,
            (moments[0], moments[1]) if len(moments) == 2 and moments[0] and moments[1] else None,
            None if cut is None else (cut[0], cut[1]),
            None if shear is None else self._value(shear["torsion"], "moment"),
            None if shear is None else self._pair(shear["resisted"], "force"),
            None if shear is None else shear.get("stirrups"),
            None if shear is None else shear.get("struts"),
            None if shear is None else shear.get("plain"),
            None if bars is None else (self._value(bars["stress"][0], "stress"),
                                       self._value(bars["stress"][1], "stress")),
            steel, _infill_parts(self._scale, s))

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
    def tendon_stress(self) -> ConcretePlace | None:
        """Tracción en servicio de los tendones que la sección cuenta como acero."""
        return self._place("tendon_stress", "stress", "stress")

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


@dataclass(frozen=True)
class StrapSection:
    """Momento y cortante en una sección de una viga de enlace, con la zapata que tenga debajo.

    position va de 0 a 1 como en ConcreteStrap, y at es la distancia desde el centro de la primera
    zapata hacia la segunda. Cada valor es (menor, mayor): iguales salvo que las fuerzas del caso
    no actúen a la vez. moment: positivo si estira la cara de abajo. shear: positivo si lo anterior
    a la sección sube. beside: lado de un punto donde las fuerzas saltan, el centro de una columna
    o el de una zapata con otra viga."""

    position: float
    at: float
    moment: tuple[float, float]
    shear: tuple[float, float]
    beside: Literal["before", "after"] | None = None


@dataclass(frozen=True)
class StrapDiagram:
    """Momento y cortante de extremo a extremo de una viga de enlace, en un caso."""

    source: str
    stations: tuple[StrapSection, ...]


class ConcreteStrapCase(_Checks[ResultConcrete_strap_case]):
    """Viga de enlace en un caso, con results_by_case y las barras de todos ellos."""

    __slots__ = ()

    @property
    def source(self) -> str:
        """Caso o combinación."""
        return self.data["from"]

    @property
    def stable(self) -> bool:
        """Si el suelo equilibra todas las zapatas unidas a ella; si no, lo demás no está
        completo."""
        return self.data["stable"]


class ConcreteStrap(_Checks[ResultConcrete_strap]):
    """Sección de hormigón armado comparada a lo largo de una viga de enlace y sus dos zapatas.

    En cada punto, position va de 0, el extremo exterior de la primera zapata, a 1, el de la
    segunda. Lo que el diseño no pidió es None."""

    __slots__ = ()

    @property
    def strap(self) -> str:
        return self.data["strap"]

    @property
    def cases(self) -> list[ConcreteStrapCase]:
        """Cada caso por separado, si la viga pide results_by_case."""
        return [ConcreteStrapCase(c, self._scale) for c in self.data.get("cases", [])]

    @property
    def force_diagrams(self) -> list[StrapDiagram]:
        """En cada caso que el suelo equilibra, si se pide stations."""
        def pair(found: Sequence[float], quantity: Quantity) -> tuple[float, float]:
            return self._value(found[0], quantity), self._value(found[1], quantity)

        return [StrapDiagram(d["from"], tuple(
            StrapSection(s["position"], self._value(s["at"], "length"),
                         pair(s["moment"], "moment"), pair(s["shear"], "force"), s.get("beside"))
            for s in d["stations"])) for d in self.data.get("force_diagrams", [])]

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

    utilization: None si las secciones no dan resistencia; entonces es el mayor cortante.
    direction: `along` o `across`, las barras cuyos nervios lo toman; None en una losa maciza."""

    force: float
    source: str
    shell: int
    position: tuple[float, float]
    utilization: float | None = None
    direction: str | None = None


@dataclass(frozen=True)
class RitzError:
    """Error del análisis no lineal rápido: mayor diferencia en el tiempo con más vectores, entre
    el mayor valor. Es una estimación, no una cota.

    displacements y accelerations: de cualquier masa entre la mayor de todas, y de cada nudo
    pedido entre la suya; las aceleraciones son absolutas y según los ejes con masa. base_shear:
    según X e Y, entre la mayor de las dos, y según Z, entre la mayor de las tres. reference: vectores con que se
    midió. settled: False si esos no bastan; entonces el error puede ser mayor."""

    displacements: float
    accelerations: float
    base_shear: float
    reference: int
    settled: bool


@dataclass(frozen=True)
class PunchingPoint:
    """Punzonamiento en un punto de un cálculo no lineal, con las fuerzas simultáneas de ahí.

    shear, moments, stress, point y utilization, como en SlabPunching. displacement: el del
    control del pushover, longitud o rad. load_factor: el del pushover o el de static_nonlinear.
    time: instante de la historia, s. mode: el de una combinación modal. previous: desplazamiento,
    instante o factor del punto anterior al primero que supera la resistencia, que está entre
    los dos."""

    shear: float
    moments: tuple[float, float]
    stress: float
    point: tuple[float, float]
    utilization: float
    displacement: float | None = None
    load_factor: float | None = None
    time: float | None = None
    mode: int | None = None
    previous: float | None = None


@dataclass(frozen=True)
class SlabPunching:
    """Cortante de una losa alrededor de una columna, en el caso que más carga el perímetro.

    distance: de las caras al perímetro. length: su largo, sin lo que quitan bordes y huecos.
    shear: fuerza de la columna sobre la losa, positiva hacia su cara superior. moments: según
    along y su perpendicular en el nudo, con la mano derecha. point: dónde está la mayor tensión
    desde el nudo, en esas direcciones. utilization: hasta 1 resiste.

    En un cálculo no lineal, worst es el peor punto de toda la curva o la historia, y
    first_exceeded el primero que supera la resistencia, o None. El cálculo conserva la
    conexión, así que sus resultados desde ese punto no son válidos."""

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
    worst: PunchingPoint | None = None
    first_exceeded: PunchingPoint | None = None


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


@dataclass(frozen=True)
class SlabChord:
    """Mayor flecha de una losa respecto a la recta entre dos nudos; position desde el primero."""

    id: str
    length: float
    node: int
    position: float
    deflection: float


@dataclass(frozen=True)
class SlabDeflection:
    """Flecha de una losa fisurada en un estado o en una suma de estados, positiva hacia su cara
    inferior.

    node y deflection: la mayor, desde donde el modelo tiene los nudos. nodes: la de cada nudo.
    load, cracked, iterations y shells son solo de un estado: su carga, la mayor parte fisurada,
    de 0 a 1, cuántas veces resolvió la estructura, la parte fisurada de cada lámina en las
    barras along y across, y members, la mayor a lo largo de cada barra que se fisura con ella."""

    id: str
    node: int
    deflection: float
    nodes: dict[int, float]
    chords: list[SlabChord]
    load: str | None = None
    cracked: float | None = None
    iterations: int | None = None
    shells: dict[int, tuple[float, float]] | None = None
    members: dict[int, float] | None = None


class ConcreteSlab(_View[ResultConcrete_slab]):
    """Láminas de una losa con lo que piden sus barras en dos direcciones."""

    __slots__ = ("_turns",)

    def __init__(self, data: ResultConcrete_slab, scale: Scale | None = None,
                 turns: bool = False) -> None:
        super().__init__(data, scale)
        self._turns = turns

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
                         found.get("utilization"), found.get("direction"))

    @property
    def deflections(self) -> list[SlabDeflection]:
        """Sus estados y después sus sumas."""
        return [SlabDeflection(
            d["id"], d["node"], self._value(d["deflection"], "length"),
            {n["id"]: self._value(n["deflection"], "length") for n in d["nodes"]},
            [SlabChord(c["id"], self._value(c["length"], "length"), c["node"],
                       self._value(c["position"], "length"),
                       self._value(c["deflection"], "length")) for c in d.get("chords", [])],
            d.get("load"), d.get("cracked"), d.get("iterations"),
            {s["id"]: (s["cracked"][0], s["cracked"][1]) for s in d["shells"]}
            if "shells" in d else None,
            {m["id"]: m["cracked"] for m in d["members"]} if "members" in d else None)
            for d in self.data.get("deflections", [])]

    @property
    def punching(self) -> list[SlabPunching]:
        """Una entrada por perímetro de cada columna que lo pide."""
        return [SlabPunching(
            p["column"], self._value(p["distance"], "length"),
            self._value(p["length"], "length"), p["from"], self._value(p["shear"], "force"),
            (self._value(p["moments"][0], "moment"), self._value(p["moments"][1], "moment")),
            self._value(p["stress"], "stress"),
            (self._value(p["point"][0], "length"), self._value(p["point"][1], "length")),
            self._value(p["resisted"], "stress"), p["utilization"],
            self._punching_point(p["path"]["worst"] if "path" in p else None),
            self._punching_point(p["path"].get("first_exceeded") if "path" in p else None))
            for p in self.data.get("punching", [])]

    def _punching_point(self, at: ResultPunching_point | None) -> PunchingPoint | None:
        if at is None:
            return None
        moved = at.get("displacement")
        motion: Quantity = "angle" if self._turns else "length"
        previous = at.get("previous")
        if moved is not None:
            moved = self._value(moved, motion)
            previous = None if previous is None else self._value(previous, motion)
        return PunchingPoint(
            self._value(at["shear"], "force"),
            (self._value(at["moments"][0], "moment"), self._value(at["moments"][1], "moment")),
            self._value(at["stress"], "stress"),
            (self._value(at["point"][0], "length"), self._value(at["point"][1], "length")),
            at["utilization"], moved, at.get("load_factor"), at.get("time"), at.get("mode"),
            previous)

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


@dataclass(frozen=True)
class FootingPullout:
    """Tracción del pilar frente al terreno sobre la zapata, por un método."""

    method: Literal["cone", "vertical_shear", "bearing_above"]
    demand: float
    resisted: float
    utilization: float
    source: str


@dataclass(frozen=True)
class FootingSprings:
    """Resortes del terreno en el centro de la base (at), por GDL, para Structure.spring.

    rotation: ejes de la zapata, si no son los del modelo; van en rotation de un resorte del
    documento."""

    at: tuple[float, float, float]
    springs: dict[InputDof, float]
    rotation: tuple[tuple[float, ...], ...] | None = None


@dataclass(frozen=True)
class FootingEdge:
    """Vuelco de una zapata respecto a un borde de su base. axis: el lado que sigue el borde.
    edge: sus extremos. utilization: None si nada la sujeta."""

    axis: Literal["along", "across"]
    edge: tuple[tuple[float, float], tuple[float, float]]
    demand: float
    resisted: float
    utilization: float | None = None


class _FootingChecks(_View[_F]):
    """Lo que comparten una zapata y cada uno de sus casos."""

    __slots__ = ()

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


class FootingCase(_FootingChecks[ResultFooting_case]):
    """Zapata en un caso, con results_by_case. Los lugares van desde el nudo, según sus lados.

    Si las fuerzas del caso no actúan a la vez, cada comprobación lleva su peor combinación de
    extremos, y la carga y el contacto son los de la mayor presión."""

    __slots__ = ()

    @property
    def source(self) -> str:
        return self.data["from"]

    @property
    def stable(self) -> bool | None:
        """Si el suelo lo equilibra en todo; None en un caso que solo es de asiento."""
        return self.data.get("stable")

    def _point(self, point: Sequence[float]) -> tuple[float, float]:
        return self._value(point[0], "length"), self._value(point[1], "length")

    @property
    def vertical(self) -> float | None:
        """Toda la carga sobre el suelo, positiva hacia abajo."""
        found = self.data.get("vertical")
        return None if found is None else self._value(found, "force")

    @property
    def horizontal(self) -> tuple[float, float] | None:
        found = self.data.get("horizontal")
        return None if found is None else (self._value(found[0], "force"),
                                           self._value(found[1], "force"))

    @property
    def resultant(self) -> tuple[float, float] | None:
        """Dónde corta la carga a la base."""
        found = self.data.get("resultant")
        return None if found is None else self._point(found)

    @property
    def plane(self) -> tuple[float, float, float] | None:
        """(a, b, c): la presión en (x, y) es max(0, a + b·x + c·y)."""
        found = self.data.get("plane")
        if found is None:
            return None
        a, b, c = (self._value(v, "stress") for v in found)
        metre = self._value(1.0, "length")
        return a, b / metre, c / metre

    @property
    def corners(self) -> list[tuple[tuple[float, float], float]]:
        """Esquinas de la base y su presión."""
        return [(self._point(c["point"]), self._value(c["pressure"], "stress"))
                for c in self.data.get("corners", [])]

    @property
    def contact_polygon(self) -> list[tuple[float, float]]:
        """Esquinas de la parte de la base que toca el suelo."""
        return [self._point(p) for p in self.data.get("contact_polygon", [])]

    @property
    def edges(self) -> list[FootingEdge]:
        """Vuelco respecto a cada borde."""
        return [FootingEdge(e["axis"], (self._point(e["edge"][0]), self._point(e["edge"][1])),
                            self._value(e["demand"], "moment"),
                            self._value(e["resisted"], "moment"), e.get("utilization"))
                for e in self.data.get("edges", [])]


class Footing(_FootingChecks[ResultFooting]):
    """Zapata frente a su suelo: cada valor, en el caso donde es peor.

    Lo que no se pidió o no actúa es None."""

    __slots__ = ()

    @property
    def footing(self) -> str:
        return self.data["footing"]

    @property
    def cases(self) -> list[FootingCase]:
        """Cada caso por separado; vacía si la zapata no pide results_by_case."""
        return [FootingCase(c, self._scale) for c in self.data.get("cases", [])]

    @property
    def pullout(self) -> list[FootingPullout]:
        """Una entrada por método pedido en pullouts."""
        return [FootingPullout(p["method"], self._value(p["demand"], "force"),
                               self._value(p["resisted"], "force"), p["utilization"], p["from"])
                for p in self.data.get("pullout", [])]

    @property
    def springs(self) -> FootingSprings | None:
        """Lo que pide base_springs. Para ponerlos en el modelo, Structure.base_springs."""
        found = self.data.get("springs")
        if found is None:
            return None
        x, y, z = (self._value(v, "length") for v in found["at"])
        rotation = found["springs"][0].get("rotation")
        return FootingSprings((x, y, z), {
            s["dof"]: self._value(s["k"], "rotational_stiffness" if s["dof"][0] == "R"
                                  else "force_per_length") for s in found["springs"]},
            None if rotation is None else tuple(tuple(row) for row in rotation))

    @property
    def flexibility(self) -> dict[str, list[float]]:
        """Por caso, lo que baja el centro por unidad de fuerza en cada zapata, en su orden."""
        return {f["from"]: [self._value(v, "length") / self._value(1.0, "force")
                            for v in f["settlements"]]
                for f in self.data.get("flexibility", [])}

    @property
    def unstable(self) -> list[str]:
        """Casos que algo del suelo no puede equilibrar; ahí no hay utilization."""
        return list(self.data.get("unstable", []))


@dataclass(frozen=True)
class FootingSection:
    """Momento y cortante por metro en una sección de la zapata, at desde el primer nudo.

    Cada valor es (menor, mayor): iguales salvo que las fuerzas del caso no actúen a la vez.
    moment: positivo si estira la cara de abajo. shear: positivo si lo anterior a la sección
    sube."""

    at: float
    moment: tuple[float, float]
    shear: tuple[float, float]


@dataclass(frozen=True)
class FootingCut:
    """Sección pedida en cuts, con una entrada por caso. node: como en FootingBending."""

    direction: Literal["along", "across"]
    at: float
    cases: dict[str, FootingSection]
    node: int | None = None


@dataclass(frozen=True)
class FootingDiagram:
    """Momento y cortante a lo largo de un lado, en un caso. node: como en FootingBending."""

    direction: Literal["along", "across"]
    source: str
    stations: tuple[FootingSection, ...]
    node: int | None = None


class _FootingStrength(_View[_CF]):
    __slots__ = ()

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


class ConcreteFootingCase(_FootingStrength[ResultConcrete_footing_case]):
    """Hormigón de una zapata en un caso, con results_by_case y las barras de todos ellos."""

    __slots__ = ()

    @property
    def source(self) -> str:
        """Caso o combinación."""
        return self.data["from"]

    @property
    def stable(self) -> bool:
        """Si el suelo lo equilibra; si no, no hay nada más."""
        return self.data["stable"]


class ConcreteFooting(_FootingStrength[ResultConcrete_footing]):
    """Hormigón de una zapata: cada valor, en el caso donde es peor."""

    __slots__ = ()

    @property
    def footing(self) -> str:
        return self.data["footing"]

    @property
    def cases(self) -> list[ConcreteFootingCase]:
        """Cada caso por separado, si la zapata pide results_by_case."""
        return [ConcreteFootingCase(c, self._scale) for c in self.data.get("cases", [])]

    @property
    def chosen(self) -> dict[str, ChosenOptions]:
        """Barras elegidas en along y across, si su sección tiene opciones."""
        return self._sides(self.data.get("chosen", {}))

    def _section(self, at: float, moment: Sequence[float],
                 shear: Sequence[float]) -> FootingSection:
        return FootingSection(
            self._value(at, "length"),
            (self._value(moment[0], "force"), self._value(moment[1], "force")),
            (self._value(shear[0], "force_per_length"), self._value(shear[1], "force_per_length")))

    @property
    def cuts(self) -> list[FootingCut]:
        """Secciones pedidas en cuts, en cada caso que el suelo equilibra."""
        return [FootingCut(c["direction"], self._value(c["at"], "length"),
                           {f["from"]: self._section(c["at"], f["moment"], f["shear"])
                            for f in c["cases"]}, c.get("node"))
                for c in self.data.get("cuts", [])]

    @property
    def force_diagrams(self) -> list[FootingDiagram]:
        """A lo largo de cada lado y en cada caso, si se pide stations."""
        return [FootingDiagram(d["direction"], d["from"], tuple(
            self._section(s["at"], s["moment"], s["shear"]) for s in d["stations"]), d.get("node"))
            for d in self.data.get("force_diagrams", [])]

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


class _PerMetre(_View[_S]):
    """Sección por metro del hormigón de un muro o de un encepado."""

    __slots__ = ()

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


class RetainingPart(_PerMetre[ResultRetaining_part]):
    """Sección del hormigón de un muro: cada valor, en el caso donde es peor."""

    __slots__ = ()

    @property
    def part(self) -> Literal["stem", "toe", "heel", "key", "wall"]:
        """wall en propped_walls."""
        return self.data["part"]

    @property
    def depth(self) -> float | None:
        """Desde la coronación, en una sección de propped_walls."""
        found = self.data.get("depth")
        return None if found is None else self._value(found, "length")

    @property
    def height(self) -> float | None:
        """Altura sobre la base de una sección del alzado."""
        found = self.data.get("height")
        return None if found is None else self._value(found, "length")


@dataclass(frozen=True)
class RetainingBaseAction:
    """Una acción en la base, por metro y sin su factor. Momentos respecto a la punta de la
    puntera: restoring sujeta el muro y overturning lo vuelca. vertical: positiva hacia abajo;
    horizontal, hacia la puntera."""

    action: str
    vertical: float
    restoring: float
    horizontal: float
    overturning: float


@dataclass(frozen=True)
class RetainingStemForces:
    """Esfuerzos por metro al pie del alzado. moment: positivo si estira la cara del talón.
    action: None en la suma de un caso."""

    compression: float
    shear: float
    moment: float
    action: str | None = None


@dataclass(frozen=True)
class RetainingSlabForces:
    """Esfuerzos por metro de la puntera o el talón en la cara del alzado. force: positiva hacia
    arriba. moment: positivo si estira la cara de abajo. action: None en una suma."""

    force: float
    moment: float
    action: str | None = None


@dataclass(frozen=True)
class RetainingFacePressure:
    """Presión de una acción, sin su factor. segments: (top, bottom, at_top, at_bottom), con la
    profundidad desde la superficie en esa cara. inclination: rad, positiva hacia abajo."""

    action: str
    inclination: float
    segments: tuple[tuple[float, float, float, float], ...]


@dataclass(frozen=True)
class RetainingFace:
    """Presiones en el plano vertical del talón o en el trasdós, y profundidad de la grieta."""

    crack_depth: float
    actions: tuple[RetainingFacePressure, ...]


@dataclass(frozen=True)
class RetainingSlabSum:
    """Puntera o talón en un caso: lo que empuja el suelo, lo que trae la llave y el total."""

    contact: RetainingSlabForces
    key_moment: float
    total: RetainingSlabForces


@dataclass(frozen=True)
class RetainingSums:
    """Un caso con sus factores, por metro. moment: respecto a la punta de la puntera, positivo si
    sujeta. overturning: (vuelca, sujeta) en toe y heel. plane: (a, b) de la presión de contacto
    max(0, a + b·x); None sin equilibrio, como toe y heel. Con stations, stem_stations, de abajo
    arriba, y toe_stations y heel_stations, desde la cara del alzado, son pares (posición,
    esfuerzos)."""

    case: str
    vertical: float
    moment: float
    horizontal: float
    stem: RetainingStemForces
    overturning: dict[str, tuple[float, float]]
    plane: tuple[float, float] | None = None
    toe: RetainingSlabSum | None = None
    heel: RetainingSlabSum | None = None
    stem_stations: tuple[tuple[float, RetainingStemForces], ...] = ()
    toe_stations: tuple[tuple[float, RetainingSlabForces], ...] = ()
    heel_stations: tuple[tuple[float, RetainingSlabForces], ...] = ()


class RetainingBreakdown(_View[ResultRetaining_breakdown]):
    """Cada acción de un muro por separado y sin su factor, y sus sumas en cada caso."""

    __slots__ = ()

    @property
    def base(self) -> list[RetainingBaseAction]:
        return [RetainingBaseAction(a["action"], self._value(a["vertical"], "force_per_length"),
                                    self._value(a["restoring"], "force"),
                                    self._value(a["horizontal"], "force_per_length"),
                                    self._value(a["overturning"], "force"))
                for a in self.data["base"]]

    @property
    def stem(self) -> list[RetainingStemForces]:
        return [RetainingStemForces(self._value(a["compression"], "force_per_length"),
                                    self._value(a["shear"], "force_per_length"),
                                    self._value(a["moment"], "force"), a["action"])
                for a in self.data["stem"]]

    def _slab(self, found: list[ResultRetaining_slab_action]) -> list[RetainingSlabForces]:
        return [RetainingSlabForces(self._value(a["force"], "force_per_length"),
                                    self._value(a["moment"], "force"), a["action"])
                for a in found]

    @property
    def toe(self) -> list[RetainingSlabForces]:
        return self._slab(self.data.get("toe", []))

    @property
    def heel(self) -> list[RetainingSlabForces]:
        return self._slab(self.data.get("heel", []))

    def _face(self, found: ResultRetaining_face_pressure) -> RetainingFace:
        return RetainingFace(self._value(found["crack_depth"], "length"), tuple(
            RetainingFacePressure(a["action"], a["inclination"], tuple(
                (self._value(s["top"], "length"), self._value(s["bottom"], "length"),
                 self._value(s["at_top"], "stress"), self._value(s["at_bottom"], "stress"))
                for s in a["segments"])) for a in found["actions"]))

    @property
    def pressures(self) -> dict[str, RetainingFace]:
        """En plane, el plano vertical de la punta del talón, y en stem, el trasdós."""
        found = self.data["pressures"]
        return {"plane": self._face(found["plane"]), "stem": self._face(found["stem"])}

    def _sum(self, found: ResultRetaining_slab_total | None) -> RetainingSlabSum | None:
        if found is None:
            return None
        contact, total = (RetainingSlabForces(self._value(c["force"], "force_per_length"),
                                              self._value(c["moment"], "force"))
                          for c in (found["contact"], found["total"]))
        return RetainingSlabSum(contact, self._value(found["key_moment"], "force"), total)

    def _along(self, found: list[ResultRetaining_slab_station]) -> tuple[
            tuple[float, RetainingSlabForces], ...]:
        return tuple((self._value(s["from_face"], "length"), RetainingSlabForces(
            self._value(s["force"], "force_per_length"), self._value(s["moment"], "force")))
            for s in found)

    @property
    def cases(self) -> list[RetainingSums]:
        found = []
        for c in self.data["cases"]:
            stem, tips, plane = c["stem"], c["overturning"], c.get("plane")
            found.append(RetainingSums(
                c["case"], self._value(c["vertical"], "force_per_length"),
                self._value(c["moment"], "force"),
                self._value(c["horizontal"], "force_per_length"),
                RetainingStemForces(self._value(stem["compression"], "force_per_length"),
                                    self._value(stem["shear"], "force_per_length"),
                                    self._value(stem["moment"], "force")),
                {name: (self._value(tip["demand"], "force"),
                        self._value(tip["resisting"], "force"))
                 for name, tip in (("toe", tips["toe"]), ("heel", tips["heel"]))},
                None if plane is None else (
                    self._value(plane[0], "stress"),
                    self._value(plane[1], "stress") / self._value(1.0, "length")),
                self._sum(c.get("toe")), self._sum(c.get("heel")),
                tuple((self._value(s["height"], "length"), RetainingStemForces(
                    self._value(s["compression"], "force_per_length"),
                    self._value(s["shear"], "force_per_length"),
                    self._value(s["moment"], "force"))) for s in c.get("stem_stations", [])),
                self._along(c.get("toe_stations", [])), self._along(c.get("heel_stations", []))))
        return found


@dataclass(frozen=True)
class JointStress:
    """Mayor compresión, o tracción, de una sección sin armar. resisted: la de su material."""

    stress: float
    source: str
    resisted: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class JointEccentricity:
    """Fuerza más alejada del centro, positiva hacia delante, y longitud que aprieta."""

    eccentricity: float
    length: float
    source: str


class RetainingJoint(_View[ResultRetaining_joint]):
    """Sección sin armar de un muro, por metro: cada valor, en el caso donde es peor."""

    __slots__ = ()

    @property
    def height(self) -> float:
        """Sobre la base."""
        return self._value(self.data["height"], "length")

    @property
    def thickness(self) -> float:
        return self._value(self.data["thickness"], "length")

    @property
    def eccentricity(self) -> JointEccentricity | None:
        found = self.data.get("eccentricity")
        return None if found is None else JointEccentricity(
            self._value(found["eccentricity"], "length"),
            self._value(found["length"], "length"), found["from"])

    def _stress(self, found: ResultRetaining_joint_stress | None) -> JointStress | None:
        if found is None:
            return None
        resisted = found.get("resisted")
        return JointStress(self._value(found["stress"], "stress"), found["from"],
                           None if resisted is None else self._value(resisted, "stress"),
                           found.get("utilization"))

    @property
    def compression(self) -> JointStress | None:
        return self._stress(self.data.get("compression"))

    @property
    def tension(self) -> JointStress | None:
        """None si nada tira o si la junta no da tension: entonces se abre."""
        return self._stress(self.data.get("tension"))

    @property
    def shear(self) -> FootingCheck | None:
        """Fuerza por metro."""
        found = self.data.get("shear")
        return None if found is None else FootingCheck(
            self._value(found["demand"], "force_per_length"),
            self._value(found["resisted"], "force_per_length"), found["utilization"],
            found["from"])


@dataclass(frozen=True)
class CounterfortMoment:
    """Mayor momento por metro del alzado o del talón entre contrafuertes, y la cara que estira.

    counterfort y middle flectan entre contrafuertes; foot y along, en el otro sentido. at: altura
    sobre la base en el alzado, y distancia al alzado en el talón."""

    place: Literal["counterfort", "middle", "foot", "along"]
    moment: float
    face: Literal["front", "back", "bottom", "top"]
    at: float
    source: str


@dataclass(frozen=True)
class CounterfortSection:
    """Fuerzas enteras de un contrafuerte con su parte de alzado, a una altura sobre la base.

    moment: positivo si estira el trasdós. pull: lo que el alzado tira de él, por altura."""

    height: float
    depth: float
    moment: float
    shear: float
    compression: float
    pull: float
    source: str


@dataclass(frozen=True)
class HeelPull:
    """Mayor fuerza por longitud con la que el talón tira de un contrafuerte, y dónde."""

    pull: float
    from_stem: float
    source: str


class RetainingCounterforts(_View[ResultRetaining_counterforts]):
    """Fuerzas para armar un muro con contrafuertes, cada una en el caso donde es peor."""

    __slots__ = ()

    def _moments(self, name: Literal["stem", "heel"]) -> list[CounterfortMoment]:
        return [CounterfortMoment(
            m["place"], self._value(m["moment"], "force"), m["face"],
            self._value(m.get("height", m.get("from_stem", 0.0)), "length"), m["from"])
            for m in self.data[name]]

    @property
    def stem(self) -> list[CounterfortMoment]:
        return self._moments("stem")

    @property
    def heel(self) -> list[CounterfortMoment]:
        return self._moments("heel")

    @property
    def sections(self) -> list[CounterfortSection]:
        """De un contrafuerte, a cada altura pedida."""
        return [CounterfortSection(
            self._value(c["height"], "length"), self._value(c["depth"], "length"),
            self._value(c["moment"], "moment"), self._value(c["shear"], "force"),
            self._value(c["compression"], "force"), self._value(c["pull"], "force_per_length"),
            c["from"]) for c in self.data["sections"]]

    @property
    def heel_pull(self) -> HeelPull | None:
        found = self.data.get("heel_pull")
        return None if found is None else HeelPull(
            self._value(found["pull"], "force_per_length"),
            self._value(found["from_stem"], "length"), found["from"])


@dataclass(frozen=True)
class ReinforcementBase:
    """Mayor presión uniforme bajo el suelo reforzado, en el ancho centrado en su fuerza."""

    pressure: float
    width: float
    source: str


class ReinforcementLayer(_View[ResultReinforcement_layer]):
    """Capa de refuerzo, por metro: cada valor, en el caso donde es peor."""

    __slots__ = ()

    @property
    def depth(self) -> float:
        """Desde la coronación del paramento."""
        return self._value(self.data["depth"], "length")

    @property
    def spacing(self) -> float:
        """Altura de paramento que sujeta."""
        return self._value(self.data["spacing"], "length")

    @property
    def coefficient(self) -> float:
        """Del empuje sobre la tensión vertical."""
        return self.data["coefficient"]

    @property
    def active_length(self) -> float:
        """Del paramento a donde más tira."""
        return self._value(self.data["active_length"], "length")

    @property
    def embedded_length(self) -> float:
        """La que queda detrás."""
        return self._value(self.data["embedded_length"], "length")

    def _check(self, found: ResultFooting_check | None) -> FootingCheck | None:
        return None if found is None else FootingCheck(
            self._value(found["demand"], "force_per_length"),
            self._value(found["resisted"], "force_per_length"), found["utilization"],
            found["from"])

    @property
    def tension(self) -> FootingCheck | None:
        """Tracción frente a la rotura."""
        return self._check(self.data.get("tension"))

    @property
    def connection(self) -> FootingCheck | None:
        """Tracción frente a la unión con el paramento; None si no se dio."""
        return self._check(self.data.get("connection"))

    @property
    def pullout(self) -> FootingCheck | None:
        """Tracción frente al arranque; None si no queda longitud detrás."""
        return self._check(self.data.get("pullout"))


class Reinforcement(_View[ResultReinforcement]):
    """Suelo reforzado de un muro."""

    __slots__ = ()

    @property
    def layers(self) -> list[ReinforcementLayer]:
        """De arriba abajo."""
        return [ReinforcementLayer(c, self._scale) for c in self.data["layers"]]

    @property
    def base(self) -> ReinforcementBase | None:
        found = self.data.get("base")
        return None if found is None else ReinforcementBase(
            self._value(found["pressure"], "stress"), self._value(found["width"], "length"),
            found["from"])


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
    def breakdown(self) -> RetainingBreakdown | None:
        """Cada acción por separado; None si el muro no pide breakdown."""
        found = self.data.get("breakdown")
        return None if found is None else RetainingBreakdown(found, self._scale)

    @property
    def joints(self) -> list[RetainingJoint]:
        """Secciones sin armar, en el orden pedido."""
        return [RetainingJoint(j, self._scale) for j in self.data.get("joints", [])]

    @property
    def reinforcement(self) -> Reinforcement | None:
        """None si el suelo no lleva refuerzo."""
        found = self.data.get("reinforcement")
        return None if found is None else Reinforcement(found, self._scale)

    @property
    def counterforts(self) -> RetainingCounterforts | None:
        """None sin contrafuertes."""
        found = self.data.get("counterforts")
        return None if found is None else RetainingCounterforts(found, self._scale)

    @property
    def unstable(self) -> list[str]:
        """Casos que algo del suelo no puede equilibrar; ahí no hay utilization."""
        return list(self.data.get("unstable", []))


@dataclass(frozen=True)
class ProppedSupport:
    """Apoyo de un muro de propped_walls, por metro. reaction: horizontal, positiva si lo sujeta
    contra el suelo. along: la fuerza a lo largo de un apoyo inclinado."""

    depth: float
    reaction: float
    along: float


@dataclass(frozen=True)
class ProppedFoot:
    """Fuerzas del pie por metro. moment: positivo si estira el trasdós."""

    horizontal: float
    vertical: float
    moment: float


@dataclass(frozen=True)
class ProppedPeak:
    """Mayor momento, o cortante, por metro de un vano, y su profundidad."""

    value: float
    depth: float


@dataclass(frozen=True)
class ProppedSpan:
    """Muro entre dos apoyos. back y front: el mayor momento que estira cada cara."""

    top: float
    bottom: float
    back: ProppedPeak
    front: ProppedPeak
    shear: ProppedPeak


@dataclass(frozen=True)
class ProppedFooting:
    """Zapata corrida bajo el muro. from_front y pressures: desde el borde delantero; None sin
    equilibrio."""

    vertical: float
    from_front: float | None = None
    pressures: tuple[float, float] | None = None
    fraction: float | None = None


@dataclass(frozen=True)
class ProppedPressure:
    """Mayor presión bajo la zapata corrida y su distancia al borde delantero."""

    pressure: float
    from_front: float
    source: str
    utilization: float | None = None


class ProppedCase(_View[ResultPropped_case]):
    """Muro de propped_walls en un caso y, si hay sismo, con un método."""

    __slots__ = ()

    @property
    def case(self) -> str:
        return self.data["case"]

    @property
    def seismic_method(self) -> str | None:
        return self.data.get("seismic_method")

    @property
    def supports(self) -> list[ProppedSupport]:
        return [ProppedSupport(self._value(s["depth"], "length"),
                               self._value(s["reaction"], "force_per_length"),
                               self._value(s["along"], "force_per_length"))
                for s in self.data["supports"]]

    @property
    def foot(self) -> ProppedFoot:
        found = self.data["foot"]
        return ProppedFoot(self._value(found["horizontal"], "force_per_length"),
                           self._value(found["vertical"], "force_per_length"),
                           self._value(found["moment"], "force"))

    @property
    def spans(self) -> list[ProppedSpan]:
        """De arriba abajo."""
        def peak(value: float, unit: Quantity, depth: float) -> ProppedPeak:
            return ProppedPeak(self._value(value, unit), self._value(depth, "length"))
        return [ProppedSpan(
            self._value(s["top"], "length"), self._value(s["bottom"], "length"),
            peak(s["back"]["moment"], "force", s["back"]["depth"]),
            peak(s["front"]["moment"], "force", s["front"]["depth"]),
            peak(s["shear"]["force"], "force_per_length", s["shear"]["depth"]))
            for s in self.data["spans"]]

    @property
    def footing(self) -> ProppedFooting | None:
        found = self.data.get("footing")
        if found is None:
            return None
        at, p = found.get("from_front"), found.get("pressures")
        return ProppedFooting(
            self._value(found["vertical"], "force_per_length"),
            None if at is None else self._value(at, "length"),
            None if p is None else (self._value(p[0], "stress"), self._value(p[1], "stress")),
            found.get("fraction"))


class ProppedWall(_View[ResultPropped_wall]):
    """Muro sujeto por forjados, puntales o anclajes, por metro."""

    __slots__ = ()

    @property
    def wall(self) -> str:
        return self.data["wall"]

    @property
    def coefficients(self) -> list[float]:
        """Del empuje de cada capa."""
        return list(self.data.get("coefficients", []))

    @property
    def cases(self) -> list[ProppedCase]:
        """Cada caso, una vez por método si actúa el sismo."""
        return [ProppedCase(c, self._scale) for c in self.data["cases"]]

    @property
    def pressure(self) -> ProppedPressure | None:
        found = self.data.get("pressure")
        return None if found is None else ProppedPressure(
            self._value(found["pressure"], "stress"),
            self._value(found["from_front"], "length"), found["from"], found.get("utilization"))

    @property
    def sliding(self) -> FootingCheck | None:
        """Fuerza horizontal del pie por metro; None si la toma una solera."""
        found = self.data.get("sliding")
        return None if found is None else FootingCheck(
            self._value(found["demand"], "force_per_length"),
            self._value(found["resisted"], "force_per_length"), found["utilization"],
            found["from"])

    @property
    def concrete(self) -> list[RetainingPart]:
        """Secciones, en el orden pedido."""
        return [RetainingPart(p, self._scale) for p in self.data.get("concrete", [])]

    @property
    def unstable(self) -> list[str]:
        """Casos que el suelo no puede equilibrar."""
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


@dataclass(frozen=True)
class CaseValue:
    """Mayor valor de varios, con su signo, y de dónde sale."""

    value: float
    source: str


@dataclass(frozen=True)
class TankPeak:
    """Mayor valor de una pared, con su signo, y su profundidad bajo la coronación."""

    value: float
    depth: float
    source: str


@dataclass(frozen=True)
class TankStation:
    """Pared cilíndrica a una profundidad, por metro.

    pressure y displacement: positivos hacia fuera. hoop: fuerza del anillo, positiva en tracción.
    moment, en franjas verticales, y hoop_moment, en los anillos: positivos si estiran la cara de
    fuera. shear: positivo si empuja hacia fuera lo de arriba."""

    depth: float
    pressure: float
    displacement: float
    hoop: float
    moment: float
    hoop_moment: float
    shear: float


class TankWall(_View[ResultTank_wall]):
    """Pared cilíndrica de tanks. Los mayores valores se buscan en toda la altura y en todos los
    casos; None si no hay."""

    __slots__ = ()

    @property
    def wall(self) -> str:
        return self.data["wall"]

    @property
    def cases(self) -> dict[str, list[TankStation]]:
        """Estaciones de cada caso, de la coronación a la base."""
        return {c["case"]: [TankStation(self._value(s["depth"], "length"),
                                        self._value(s["pressure"], "stress"),
                                        self._value(s["displacement"], "length"),
                                        self._value(s["hoop"], "force_per_length"),
                                        self._value(s["moment"], "force"),
                                        self._value(s["hoop_moment"], "force"),
                                        self._value(s["shear"], "force_per_length"))
                            for s in c["stations"]] for c in self.data["cases"]}

    def _peak(self, found: ResultTank_peak | None, unit: Quantity) -> TankPeak | None:
        return None if found is None else TankPeak(
            self._value(found["value"], unit), self._value(found["depth"], "length"),
            found["from"])

    @property
    def displacement(self) -> TankPeak | None:
        return self._peak(self.data.get("displacement"), "length")

    @property
    def hoop_tension(self) -> TankPeak | None:
        return self._peak(self.data.get("hoop_tension"), "force_per_length")

    @property
    def hoop_compression(self) -> TankPeak | None:
        """Negativa."""
        return self._peak(self.data.get("hoop_compression"), "force_per_length")

    @property
    def outer_moment(self) -> TankPeak | None:
        """Momento vertical que estira la cara de fuera."""
        return self._peak(self.data.get("outer_moment"), "force")

    @property
    def inner_moment(self) -> TankPeak | None:
        """Momento vertical que estira la cara de dentro, negativo."""
        return self._peak(self.data.get("inner_moment"), "force")

    @property
    def shear(self) -> TankPeak | None:
        return self._peak(self.data.get("shear"), "force_per_length")


@dataclass(frozen=True)
class TankPanel:
    """Pared entre dos esquinas de una celda, numerada desde 1 en x e y; neighbor es None al
    exterior. Fuerza neta por metro y su momento en el pie, en el llenado que da el mayor."""

    cell: tuple[int, int]
    side: Literal["min_x", "max_x", "min_y", "max_y"]
    neighbor: tuple[int, int] | None
    span: float
    outward_force: CaseValue | None
    outward_moment: CaseValue | None
    inward_force: CaseValue | None
    inward_moment: CaseValue | None


@dataclass(frozen=True)
class TankFilling:
    """Depósito con un llenado: peso del líquido, su centro y la presión en cada fondo, primero
    a lo largo de x."""

    filling: str
    weight: float
    floors: tuple[float, ...]
    center: tuple[float, float] | None = None


class TankCells(_View[ResultTank_cells]):
    """Depósito rectangular por celdas de tanks."""

    __slots__ = ()

    @property
    def tank(self) -> str:
        return self.data["tank"]

    def _worst(self, found: ResultCase_value | None, unit: Quantity) -> CaseValue | None:
        return None if found is None else CaseValue(self._value(found["value"], unit),
                                                    found["from"])

    @property
    def panels(self) -> list[TankPanel]:
        found = []
        for p in self.data["panels"]:
            other = p.get("neighbor")
            found.append(TankPanel(
                (p["cell"][0], p["cell"][1]), p["side"],
                None if other is None else (other[0], other[1]),
                self._value(p["span"], "length"),
                self._worst(p.get("outward_force"), "force_per_length"),
                self._worst(p.get("outward_moment"), "force"),
                self._worst(p.get("inward_force"), "force_per_length"),
                self._worst(p.get("inward_moment"), "force")))
        return found

    @property
    def fillings(self) -> list[TankFilling]:
        found = []
        for f in self.data["fillings"]:
            at = f.get("center")
            found.append(TankFilling(
                f["filling"], self._value(f["weight"], "force"),
                tuple(self._value(p, "stress") for p in f["floors"]),
                None if at is None else (self._value(at[0], "length"),
                                         self._value(at[1], "length"))))
        return found


class TankFlotation(_View[ResultTank_flotation]):
    """Flotación de un depósito de tanks."""

    __slots__ = ()

    @property
    def tank(self) -> str:
        return self.data["tank"]

    @property
    def uplift(self) -> FootingCheck | None:
        """Empuje del agua frente al peso, en el peor estado; None sin agua."""
        found = self.data.get("uplift")
        return None if found is None else FootingCheck(
            self._value(found["demand"], "force"), self._value(found["resisted"], "force"),
            found["utilization"], found["from"])

    @property
    def lifting_head(self) -> CaseValue:
        """Menor altura de agua sobre el fondo que levantaría el depósito."""
        found = self.data["lifting_head"]
        return CaseValue(self._value(found["value"], "length"), found["from"])


@dataclass(frozen=True)
class ImpulsiveMass:
    """Líquido que se mueve con el depósito, y sus alturas sobre el fondo: la que da el momento
    de las paredes, y la de las paredes con el fondo."""

    mass: float
    height_walls: float
    height_with_floor: float


@dataclass(frozen=True)
class ConvectiveMass:
    """Modo del oleaje como masa con muelle. period: s."""

    mass: float
    height_walls: float
    height_with_floor: float
    stiffness: float
    period: float


@dataclass(frozen=True)
class LiquidPressure:
    """Mayores presiones que añade un sismo. at: profundidad en la pared, o distancia al centro
    en el fondo."""

    at: float
    impulsive: float
    convective: float
    vertical: float
    total: float


@dataclass(frozen=True)
class LiquidMotion:
    """Fuerzas del líquido en un sismo, sin las del propio depósito."""

    motion: str
    shear: float
    moment_walls: float
    moment_with_floor: float
    wave: float
    wall: tuple[LiquidPressure, ...]
    floor: tuple[LiquidPressure, ...]


@dataclass(frozen=True)
class TankWave:
    """Mayor ola. utilization: frente al resguardo; None sin él."""

    value: float
    source: str
    utilization: float | None = None


class TankLiquid(_View[ResultTank_liquid]):
    """Líquido de un depósito de tanks en sismo. Los mayores valores son None sin motions."""

    __slots__ = ()

    @property
    def liquid(self) -> str:
        return self.data["liquid"]

    @property
    def mass(self) -> float:
        return self._value(self.data["mass"], "mass")

    @property
    def impulsive(self) -> ImpulsiveMass:
        found = self.data["impulsive"]
        return ImpulsiveMass(self._value(found["mass"], "mass"),
                             self._value(found["height_walls"], "length"),
                             self._value(found["height_with_floor"], "length"))

    @property
    def convective(self) -> list[ConvectiveMass]:
        """Modos del oleaje, el más lento primero."""
        return [ConvectiveMass(self._value(c["mass"], "mass"),
                               self._value(c["height_walls"], "length"),
                               self._value(c["height_with_floor"], "length"),
                               self._value(c["stiffness"], "force_per_length"), c["period"])
                for c in self.data["convective"]]

    def _pressures(self, found: Sequence[ResultTank_pressures]) -> tuple[LiquidPressure, ...]:
        return tuple(LiquidPressure(self._value(p.get("depth", p.get("x", 0.0)), "length"),
                                    self._value(p["impulsive"], "stress"),
                                    self._value(p["convective"], "stress"),
                                    self._value(p["vertical"], "stress"),
                                    self._value(p["total"], "stress")) for p in found)

    @property
    def motions(self) -> list[LiquidMotion]:
        return [LiquidMotion(m["motion"], self._value(m["shear"], "force"),
                             self._value(m["moment_walls"], "moment"),
                             self._value(m["moment_with_floor"], "moment"),
                             self._value(m["wave"], "length"), self._pressures(m["wall"]),
                             self._pressures(m["floor"])) for m in self.data.get("motions", [])]

    def _worst(self, found: ResultCase_value | None, unit: Quantity) -> CaseValue | None:
        return None if found is None else CaseValue(self._value(found["value"], unit),
                                                    found["from"])

    @property
    def shear(self) -> CaseValue | None:
        return self._worst(self.data.get("shear"), "force")

    @property
    def moment_walls(self) -> CaseValue | None:
        """En la base de las paredes."""
        return self._worst(self.data.get("moment_walls"), "moment")

    @property
    def moment_with_floor(self) -> CaseValue | None:
        """Bajo el fondo, con su presión."""
        return self._worst(self.data.get("moment_with_floor"), "moment")

    @property
    def wave(self) -> TankWave | None:
        found = self.data.get("wave")
        return None if found is None else TankWave(self._value(found["value"], "length"),
                                                   found["from"], found.get("utilization"))


@dataclass(frozen=True)
class ElevatedMode:
    """Modo de un depósito elevado. shape: desplazamientos de la masa de abajo y de la convectiva
    para un desplazamiento espectral de 1. effective_mass: la que ve la base."""

    period: float
    shape: tuple[float, float]
    effective_mass: float


@dataclass(frozen=True)
class ElevatedMotion:
    """Cortante y momento en la base del soporte."""

    motion: str
    shear: float
    moment: float


class ElevatedTank(_View[ResultElevated_tank]):
    """Depósito elevado de tanks, con su estructura."""

    __slots__ = ()

    @property
    def tank(self) -> str:
        return self.data["tank"]

    @property
    def modes(self) -> list[ElevatedMode]:
        """El lento primero."""
        return [ElevatedMode(m["period"], (m["shape"][0], m["shape"][1]),
                             self._value(m["effective_mass"], "mass"))
                for m in self.data["modes"]]

    @property
    def motions(self) -> list[ElevatedMotion]:
        return [ElevatedMotion(m["motion"], self._value(m["shear"], "force"),
                               self._value(m["moment"], "moment"))
                for m in self.data["motions"]]

    @property
    def shear(self) -> CaseValue:
        found = self.data["shear"]
        return CaseValue(self._value(found["value"], "force"), found["from"])

    @property
    def moment(self) -> CaseValue:
        found = self.data["moment"]
        return CaseValue(self._value(found["value"], "moment"), found["from"])


@dataclass(frozen=True)
class SiloPeak:
    """Mayor valor. at: profundidad en la celda, o altura sobre el vértice en la tolva."""

    value: float
    at: float
    source: str


@dataclass(frozen=True)
class BinStation:
    """Silo a una profundidad. wall_force: rozamiento sumado desde arriba, por metro de
    perímetro."""

    depth: float
    horizontal: float
    friction: float
    vertical: float
    wall_force: float


@dataclass(frozen=True)
class HopperStation:
    """Tolva a una altura sobre su vértice. wall_force: vertical que toman las paredes de ahí
    arriba; por metro en una cuña."""

    height: float
    normal: float
    friction: float
    vertical: float
    wall_force: float


@dataclass(frozen=True)
class HopperState:
    """wall_ratio: presión en la pared entre la tensión vertical. wall_friction: el que actúa,
    menor que el dado en una tolva tendida."""

    wall_ratio: float
    wall_friction: float
    stations: tuple[HopperStation, ...]


@dataclass(frozen=True)
class SiloState:
    """Silo en un estado; hopper es None sin tolva."""

    state: str
    bin: tuple[BinStation, ...]
    hopper: HopperState | None = None


@dataclass(frozen=True)
class SiloHopper:
    """Mayores valores de la tolva. outlet y top: alturas sobre su vértice. per_length: las
    fuerzas son por metro, como en una cuña."""

    outlet: float
    top: float
    per_length: bool
    normal: SiloPeak
    friction: SiloPeak
    vertical: SiloPeak
    wall_force: SiloPeak


class Silo(_View[ResultSilo]):
    """Silo de silos: cada valor, en el estado que da el mayor."""

    __slots__ = ()

    @property
    def silo(self) -> str:
        return self.data["silo"]

    def _hopper_force(self) -> Quantity:
        hopper = self.data.get("hopper")
        return "force_per_length" if hopper is not None and hopper["per_length"] else "force"

    @property
    def states(self) -> list[SiloState]:
        force = self._hopper_force()
        found = []
        for s in self.data["states"]:
            hopper = s.get("hopper")
            found.append(SiloState(
                s["state"],
                tuple(BinStation(self._value(b["depth"], "length"),
                                 self._value(b["horizontal"], "stress"),
                                 self._value(b["friction"], "stress"),
                                 self._value(b["vertical"], "stress"),
                                 self._value(b["wall_force"], "force_per_length"))
                      for b in s["bin"]),
                None if hopper is None else HopperState(
                    hopper["wall_ratio"], hopper["wall_friction"],
                    tuple(HopperStation(self._value(h["height"], "length"),
                                        self._value(h["normal"], "stress"),
                                        self._value(h["friction"], "stress"),
                                        self._value(h["vertical"], "stress"),
                                        self._value(h["wall_force"], force))
                          for h in hopper["stations"]))))
        return found

    def _peak(self, found: ResultSilo_peak, unit: Quantity) -> SiloPeak:
        at = found.get("depth", found.get("height", 0.0))
        return SiloPeak(self._value(found["value"], unit), self._value(at, "length"),
                        found["from"])

    @property
    def horizontal(self) -> SiloPeak:
        """Presión en las paredes."""
        return self._peak(self.data["horizontal"], "stress")

    @property
    def friction(self) -> SiloPeak:
        return self._peak(self.data["friction"], "stress")

    @property
    def vertical(self) -> SiloPeak:
        return self._peak(self.data["vertical"], "stress")

    @property
    def wall_force(self) -> SiloPeak:
        """Rozamiento sumado desde arriba, por metro de perímetro."""
        return self._peak(self.data["wall_force"], "force_per_length")

    @property
    def hopper(self) -> SiloHopper | None:
        found = self.data.get("hopper")
        if found is None:
            return None
        return SiloHopper(self._value(found["outlet"], "length"),
                          self._value(found["top"], "length"), found["per_length"],
                          self._peak(found["normal"], "stress"),
                          self._peak(found["friction"], "stress"),
                          self._peak(found["vertical"], "stress"),
                          self._peak(found["wall_force"], self._hopper_force()))


@dataclass(frozen=True)
class DamAction:
    """Acción sin factor ni grieta, por metro: fuerzas positivas hacia aguas abajo y hacia abajo,
    y momentos de la vertical y de la horizontal en el extremo de aguas abajo."""

    loading: str
    action: Literal["weight", "headwater", "tailwater", "silt", "ice", "uplift", "inertia",
                    "hydrodynamic"]
    horizontal: float
    vertical: float
    restoring: float
    overturning: float


@dataclass(frozen=True)
class DamCombination:
    """Fuerzas mayoradas en la sección, con el agua de la grieta, por metro.

    from_downstream: lugar de la resultante. stresses: en los paramentos de aguas arriba y abajo,
    positivas en compresión. compressed: longitud comprimida. None si nada la equilibra."""

    combination: str
    normal: float
    shear: float
    moment: float
    from_downstream: float | None = None
    stresses: tuple[float, float] | None = None
    compressed: float | None = None


@dataclass(frozen=True)
class DamStress:
    """Mayor tensión frente a su límite."""

    stress: float
    face: Literal["upstream", "downstream"]
    utilization: float
    source: str


@dataclass(frozen=True)
class DamCrack:
    """Grieta más larga. compressed: parte de la sección en compresión."""

    length: float
    face: Literal["upstream", "downstream"]
    compressed: float
    utilization: float
    source: str


@dataclass(frozen=True)
class DamGoverning:
    """La comprobación más cerca de su límite, o más pasada. utilization: None si nada equilibra
    la sección."""

    section: str
    check: Literal["equilibrium", "sliding", "overturning", "compression", "tension", "crack"]
    source: str
    utilization: float | None = None


class DamSection(_View[ResultDam_section]):
    """Sección de una presa: cada comprobación, en la combinación donde es peor."""

    __slots__ = ()

    @property
    def section(self) -> str:
        return self.data["section"]

    @property
    def ends(self) -> tuple[tuple[float, float], tuple[float, float]]:
        """Extremos de aguas arriba y de aguas abajo."""
        a, b = self.data["upstream"], self.data["downstream"]
        return ((self._value(a[0], "length"), self._value(a[1], "length")),
                (self._value(b[0], "length"), self._value(b[1], "length")))

    @property
    def length(self) -> float:
        return self._value(self.data["length"], "length")

    @property
    def actions(self) -> list[DamAction]:
        """Cada acción de cada hipótesis, sin factores."""
        return [DamAction(a["loading"], a["action"],
                          self._value(a["horizontal"], "force_per_length"),
                          self._value(a["vertical"], "force_per_length"),
                          self._value(a["restoring"], "force"),
                          self._value(a["overturning"], "force")) for a in self.data["actions"]]

    @property
    def combinations(self) -> list[DamCombination]:
        found = []
        for c in self.data["combinations"]:
            at, stresses, left = c.get("from_downstream"), c.get("stresses"), c.get("compressed")
            found.append(DamCombination(
                c["combination"], self._value(c["normal"], "force_per_length"),
                self._value(c["shear"], "force_per_length"), self._value(c["moment"], "force"),
                None if at is None else self._value(at, "length"),
                None if stresses is None else (self._value(stresses[0], "stress"),
                                               self._value(stresses[1], "stress")),
                None if left is None else self._value(left, "length")))
        return found

    def _check(self, found: ResultFooting_check | None, unit: Quantity) -> FootingCheck | None:
        return None if found is None else FootingCheck(
            self._value(found["demand"], unit), self._value(found["resisted"], unit),
            found["utilization"], found["from"])

    @property
    def sliding(self) -> FootingCheck | None:
        """Fuerza a lo largo de la sección; resisted ya va dividida por el límite."""
        return self._check(self.data.get("sliding"), "force_per_length")

    @property
    def overturning(self) -> FootingCheck | None:
        """Momentos en el extremo de aguas abajo; resisted ya va dividido por el límite."""
        return self._check(self.data.get("overturning"), "force")

    def _stress(self, found: ResultDam_stress | None) -> DamStress | None:
        return None if found is None else DamStress(
            self._value(found["stress"], "stress"), found["face"], found["utilization"],
            found["from"])

    @property
    def compression(self) -> DamStress | None:
        """Mayor tensión principal en un paramento."""
        return self._stress(self.data.get("compression"))

    @property
    def tension(self) -> DamStress | None:
        """Mayor tracción en una sección que no se agrieta."""
        return self._stress(self.data.get("tension"))

    @property
    def crack(self) -> DamCrack | None:
        found = self.data.get("crack")
        return None if found is None else DamCrack(
            self._value(found["length"], "length"), found["face"], found["compressed"],
            found["utilization"], found["from"])

    @property
    def unstable(self) -> list[str]:
        """Combinaciones que nada equilibra; ahí no hay utilization."""
        return list(self.data.get("unstable", []))


class GravityDam(_View[ResultGravity_dam]):
    """Presa de gravityDams, por metro."""

    __slots__ = ()

    @property
    def dam(self) -> str:
        return self.data["dam"]

    @property
    def governs(self) -> DamGoverning:
        found = self.data["governs"]
        return DamGoverning(found["section"], found["check"], found["from"],
                            found.get("utilization"))

    @property
    def sections(self) -> list[DamSection]:
        return [DamSection(s, self._scale) for s in self.data["sections"]]


@dataclass(frozen=True)
class SteelCheck:
    """Comprobación de una barra de acero donde es peor: hasta 1 resiste.

    check: tension, compression, bending_strong, bending_weak, shear_y, shear_z, torsion,
    interaction o section. source: carga, caso o combinación. position: x/L. force: (N, Vy, Vz, T,
    My, Mz) en ese punto. demand y resisted: la fuerza o el momento comparado, en los ejes
    principales. ratios: las de axil y momentos que entran en interaction, ya amplificadas. range:
    la de su tramo, si hay varios. mode: cómo pandea. Lo que no se aplica es None."""

    check: str
    utilization: float
    source: str
    position: float
    force: tuple[float, ...]
    side: str | None = None
    range: tuple[float, float] | None = None
    demand: float | None = None
    resisted: float | None = None
    ratios: tuple[float, float, float] | None = None
    slenderness: float | None = None
    reduction: float | None = None
    mode: str | None = None


@dataclass(frozen=True)
class SteelSpan:
    """Resistencias de un tramo, con sus factores, y cargas elásticas que lo pandean.

    critical_forces: compresión según el eje fuerte, el débil y con giro. Los pares de momentos son
    para el signo positivo y el negativo. None: no pandea o, en una resistencia, una pared esbelta
    sin effective_width o un cortante que ninguna pared lleva."""

    range: tuple[float, float]
    tension: float
    compression: float | None
    mode: str | None
    bending_strong: tuple[float | None, ...]
    bending_weak: tuple[float | None, ...]
    shear: tuple[float | None, ...]
    torsion: float | None
    critical_forces: tuple[float | None, ...]
    critical_moments: tuple[float | None, ...]


class SteelProfile(_View[ResultSteel_profile]):
    """Propiedades de un perfil de acero; y es su altura y z su ancho."""

    __slots__ = ()

    def _power(self, value: float, exponent: int) -> float:
        for _ in range(exponent):
            value = self._value(value, "length")
        return value

    def _pair(self, values: Sequence[float], exponent: int) -> tuple[float, float]:
        return self._power(values[0], exponent), self._power(values[1], exponent)

    @property
    def profile(self) -> str:
        return self.data["profile"]

    @property
    def area(self) -> float:
        return self._value(self.data["area"], "area")

    @property
    def centroid(self) -> tuple[float, float]:
        """(y, z) desde el origen de la forma."""
        return self._pair(self.data["centroid"], 1)

    @property
    def shear_center(self) -> tuple[float, float]:
        """(y, z) desde el origen de la forma."""
        return self._pair(self.data["shear_center"], 1)

    @property
    def iy(self) -> float:
        """∫z²dA, alrededor de y: crece con el ancho."""
        return self._power(self.data["iy"], 4)

    @property
    def iz(self) -> float:
        """∫y²dA, alrededor de z: crece con la altura. En una I de pie es la mayor."""
        return self._power(self.data["iz"], 4)

    @property
    def iyz(self) -> float:
        return self._power(self.data["iyz"], 4)

    @property
    def principal(self) -> tuple[float, float]:
        """Inercias según el eje fuerte y el débil."""
        return self._pair(self.data["principal"], 4)

    @property
    def angle(self) -> float:
        """De y hacia z hasta el eje débil, rad."""
        return self.data["angle"]

    @property
    def torsion(self) -> float:
        """Constante de torsión."""
        return self._power(self.data["torsion"], 4)

    @property
    def warping(self) -> float:
        """Constante de alabeo."""
        return self._power(self.data["warping"], 6)

    @property
    def monosymmetry(self) -> tuple[float, float]:
        """Parámetros para la flexión según el eje fuerte y el débil."""
        return self._pair(self.data["monosymmetry"], 1)

    @property
    def elastic_moduli(self) -> tuple[tuple[float, float], ...]:
        """Según el eje fuerte y el débil, cada uno para el lado positivo y el negativo."""
        return tuple(self._pair(pair, 3) for pair in self.data["elastic_moduli"])

    @property
    def plastic_moduli(self) -> tuple[float, float]:
        """Según el eje fuerte y el débil."""
        return self._pair(self.data["plastic_moduli"], 3)

    @property
    def walls(self) -> list[tuple[float, float]]:
        """Ancho plano y espesor de cada pared."""
        return [self._pair(wall, 1) for wall in self.data["walls"]]

    @property
    def elastic_shear_areas(self) -> tuple[float, float] | None:
        """Áreas que se deforman por cortante según y y según z, Asy y Asz de una sección, si el
        perfil las pide."""
        areas = self.data.get("elastic_shear_areas")
        if areas is None:
            return None
        return self._value(areas["along"][0], "area"), self._value(areas["along"][1], "area")

    @property
    def principal_shear_areas(self) -> tuple[float, float] | None:
        """Lo mismo para el cortante de la flexión según el eje fuerte y el débil."""
        areas = self.data.get("elastic_shear_areas")
        if areas is None:
            return None
        y, z = areas["principal"]
        return self._value(y, "area"), self._value(z, "area")


@dataclass(frozen=True)
class EnvelopePeak:
    """Valor que manda en una envolvente."""

    value: float
    source: str
    """Caso o combinación que lo da."""
    row: tuple[float | None, ...]
    """Toda la fila en ese momento, con value en su sitio. None donde un espectro no dice qué
    actúa a la vez."""
    at: float | None = None
    """x/L, solo en EnvelopeLine.extremes."""


@dataclass(frozen=True)
class EnvelopeRows:
    """El mayor y el menor de cada respuesta de una fila, en su orden."""

    maximum: tuple[EnvelopePeak, ...]
    minimum: tuple[EnvelopePeak, ...]


@dataclass(frozen=True)
class EnvelopeLine:
    """Barra o banda de una envolvente: (N, Vy, Vz, T, My, Mz)."""

    stations: tuple[tuple[float, EnvelopeRows], ...]
    """x/L y valores: las secciones que todos los casos tienen o, con `stations`, las pedidas."""
    extremes: EnvelopeRows
    """Sobre todas las secciones, también las que solo tiene una combinación."""


@dataclass(frozen=True)
class EnvelopeStory:
    """Piso o grupo de una envolvente: (Fx, Fy, Fz, Mx, My, Mz) en los dos niveles."""

    bottom: EnvelopeRows
    top: EnvelopeRows
    drifts: tuple[tuple[EnvelopePeak, EnvelopePeak] | None, ...] = ()
    """Mayor y menor deriva en X y en Y; row es (deriva,). Vacío en un grupo."""


class LoadEnvelope(_View[ResultLoad_envelope]):
    """El mayor y el menor de cada respuesta sobre varios casos y combinaciones."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def of(self) -> tuple[str, ...]:
        """Casos y combinaciones, en el orden que decide los empates."""
        return tuple(self.data["of"])

    def _peaks(self, found: ResultEnvelope_peaks,
               units: Sequence[Quantity]) -> tuple[EnvelopePeak, ...]:
        at: Sequence[float | None] = found.get("at", [None] * len(found["rows"]))
        peaks = []
        for i, (row, source, place) in enumerate(zip(found["rows"], found["from"], at)):
            values = tuple(None if v is None else self._value(v, q) for v, q in zip(row, units))
            peaks.append(EnvelopePeak(cast(float, values[i]), source, values, place))
        return tuple(peaks)

    def _rows(self, found: Any, units: Sequence[Quantity]) -> EnvelopeRows:
        return EnvelopeRows(self._peaks(found["maximum"], units),
                            self._peaks(found["minimum"], units))

    def _line(self, found: ResultEnvelope_member | ResultEnvelope_strip) -> EnvelopeLine:
        stations = ((s["position"], self._rows(s, _ACTION)) for s in found["stations"])
        return EnvelopeLine(tuple(stations), self._rows(found["extremes"], _ACTION))

    def _find(self, key: str, id: int | str) -> Any:
        for item in cast("dict[str, Any]", self.data).get(key, []):
            if item["id"] == id:
                return item
        raise KeyError(id)

    def displacements(self, node: int) -> EnvelopeRows:
        """(Ux, Uy, Uz, Rx, Ry, Rz) de un nudo."""
        return self._rows(self._find("nodes", node)["displacements"], _MOTION)

    def reactions(self, node: int) -> EnvelopeRows:
        """(Fx, Fy, Fz, Mx, My, Mz) de un nudo."""
        return self._rows(self._find("nodes", node)["reactions"], _ACTION)

    def member(self, id: int) -> EnvelopeLine:
        return self._line(self._find("members", id))

    def strip(self, id: str) -> EnvelopeLine:
        return self._line(self._find("strips", id))

    def shell(self, id: int) -> tuple[EnvelopeRows, ...]:
        """(Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy) por ancho en el centro y en cada esquina."""
        return tuple(self._rows(p["resultants"], _SHELL) for p in self._find("shells", id)["points"])

    def _drift(self, found: ResultEnvelope_drifts | None) -> tuple[EnvelopePeak, EnvelopePeak] | None:
        if found is None:
            return None
        ends = [EnvelopePeak(d["value"], d["from"], (d["value"],))
                for d in (found["max"], found["min"])]
        return ends[0], ends[1]

    def story(self, id: str, group: str | None = None) -> EnvelopeStory:
        """Un piso entero, o uno de sus grupos."""
        found = self._find("stories", id)
        drifts: tuple[tuple[EnvelopePeak, EnvelopePeak] | None, ...] = ()
        if group is None:
            drifts = (self._drift(found["drift_x"]), self._drift(found["drift_y"]))
        else:
            found = next((g for g in found["groups"] if g["id"] == group), None)
            if found is None:
                raise KeyError(group)
        return EnvelopeStory(self._rows(found["bottom"], _ACTION),
                             self._rows(found["top"], _ACTION), drifts)

    def ground_force(self, id: str) -> EnvelopeRows:
        """(Fx, Fy, Fz) del suelo de un shell_bed sobre las láminas."""
        return self._rows(self._find("ground", id)["force"], _ACTION)

    def member_ground_force(self, id: str) -> EnvelopeRows:
        """(Fx, Fy, Fz) del suelo de un member_bed sobre sus barras."""
        return self._rows(self._find("member_ground", id)["force"], _ACTION)

    def member_ground_moment(self, id: str) -> EnvelopeRows:
        """(Mx, My, Mz) de esa fuerza respecto al centro de las barras."""
        return self._rows(self._find("member_ground", id)["moment"], _ACTION[3:])

    def member_ground_pressure(self, id: str) -> tuple[EnvelopePeak, EnvelopePeak] | None:
        """Mayor y menor presión; row es (presión,) y at, x/L en su barra. None sin width."""
        found = self._find("member_ground", id).get("pressure")
        if found is None:
            return None
        ends = [EnvelopePeak(v, p["from"], (v,), p["position"]) for p in (found["max"], found["min"])
                for v in [self._value(p["pressure"], "stress")]]
        return ends[0], ends[1]

    def ground_pressure(self, id: str) -> tuple[EnvelopePeak, EnvelopePeak]:
        """Mayor y menor presión; row es (presión,)."""
        found = self._find("ground", id)["pressure"]
        ends = [EnvelopePeak(v, p["from"], (v,)) for p in (found["max"], found["min"])
                for v in [self._value(p["pressure"], "stress")]]
        return ends[0], ends[1]


class SteelMember(_View[ResultSteel_member]):
    """Barra de acero comparada con sus cargas."""

    __slots__ = ()

    @property
    def id(self) -> str | None:
        """Nombre en steelMembers."""
        return self.data.get("id")

    @property
    def member(self) -> int | None:
        """Barra de la estructura, con Structure.steel_design."""
        return self.data.get("member")

    @property
    def profile(self) -> str:
        """Perfil, o el más ligero de sus opciones que resiste."""
        return self.data["profile"]

    @property
    def enough(self) -> bool | None:
        """Con varias opciones, si alguna resiste; si no, profile es la más pesada."""
        return self.data.get("enough")

    @property
    def utilization(self) -> float | None:
        """La mayor de checks: hasta 1 resiste. None sin cargas."""
        return self.data.get("utilization")

    @property
    def cause(self) -> str | None:
        """Nombre de esa comprobación."""
        return self.data.get("cause")

    @property
    def walls(self) -> tuple[str, str]:
        """Lo que las paredes dejan alcanzar en flexión según el eje fuerte y el débil."""
        return self.data["walls"][0], self.data["walls"][1]

    def _maybe(self, value: float | None, quantity: Quantity) -> float | None:
        return None if value is None else self._value(value, quantity)

    def _some(self, values: Sequence[float | None], quantity: Quantity) -> tuple[float | None, ...]:
        return tuple(self._maybe(v, quantity) for v in values)

    @property
    def checks(self) -> list[SteelCheck]:
        """Cada comprobación, donde es peor."""
        found = []
        for c in self.data["checks"]:
            bends = c["check"] in ("bending_strong", "bending_weak", "torsion")
            unit: Quantity = "moment" if bends else "force"
            ratios, part = c.get("ratios"), c.get("range")
            found.append(SteelCheck(
                c["check"], c["utilization"], c["from"], c["position"],
                _values(self._scale, c["force"], _ACTION), c.get("side"),
                None if part is None else (part[0], part[1]),
                self._maybe(c.get("demand"), unit), self._maybe(c.get("resisted"), unit),
                None if ratios is None else (ratios[0], ratios[1], ratios[2]),
                c.get("slenderness"), c.get("reduction"), c.get("mode")))
        return found

    @property
    def spans(self) -> list[SteelSpan]:
        """Resistencias de cada tramo."""
        return [SteelSpan(
            (s["range"][0], s["range"][1]), self._value(s["tension"], "force"),
            self._maybe(s.get("compression"), "force"), s.get("mode"),
            self._some(s["bending_strong"], "moment"), self._some(s["bending_weak"], "moment"),
            self._some(s["shear"], "force"), self._maybe(s.get("torsion"), "moment"),
            self._some(s["critical_forces"], "force"),
            self._some(s["critical_moments"], "moment")) for s in self.data["spans"]]


@dataclass(frozen=True)
class SlopeDisplacement:
    """Desplazamiento de Newmark con un registro, en su peor sentido. peak_velocity: longitud por
    segundo. reversed: el peor sentido es el contrario al del registro."""

    record: str
    displacement: float
    peak_velocity: float
    reversed: bool


@dataclass(frozen=True)
class SlopeDoubt:
    """Motivo para no fiarse de un factor, entre dos x. lowest: menor valor de small_m_alpha."""

    kind: Literal["base_tension", "small_m_alpha", "side_tension", "thrust_outside"]
    range: tuple[float, float]
    lowest: float | None = None


@dataclass(frozen=True)
class SlopeLowest:
    """Menor factor de un método. Puede llevar dudas."""

    method: str
    state: str
    kind: Literal["given", "critical", "refined"]
    factor: float
    surface: str | None = None


@dataclass(frozen=True)
class SlopeSlice:
    """Fuerzas de una rebanada por metro de talud, desde el extremo de arriba hasta el pie.

    ends: x de su base. inclination: rad, positiva hacia abajo hacia el pie. side_normal,
    side_shear y thrust: a su lado de abajo, en los métodos que los hallan. undrained: tiene la
    resistencia de un suelo que no drena, y pore es 0."""

    ends: tuple[float, float]
    inclination: float
    length: float
    normal: float
    pore: float
    shear: float
    side_normal: float | None = None
    side_shear: float | None = None
    thrust: float | None = None
    undrained: bool = False


@dataclass(frozen=True)
class SlopeState(SlopeLowest):
    """Menor factor de un método en un estado con required_factor. utilization: el exigido entre
    el menor."""

    required_factor: float = 0.0
    utilization: float = 0.0


@dataclass(frozen=True)
class SlopeStages:
    """Dos primeras etapas de un desembalse rápido: el factor del terreno cuando se consolidó y el
    de las resistencias sin drenaje. El de la tercera es factor."""

    before: float
    undrained: float


@dataclass(frozen=True)
class SlopePull:
    """Anclaje que cruza la superficie, por metro de talud. force: la que puede dar ahí, sin
    dividir por el factor. limit: su barra, el bulbo de detrás, o la cabeza con el de delante."""

    anchor: str
    force: float
    limit: Literal["tendon", "pullout", "head"]
    beyond: float


class SlopeSolution(_View[ResultSlope_solution]):
    """Factor de seguridad de una superficie por un método, en un estado."""

    __slots__ = ()

    @property
    def state(self) -> str:
        return self.data["state"]

    @property
    def method(self) -> str:
        return self.data["method"]

    @property
    def kind(self) -> Literal["given", "critical", "refined"]:
        """Dada, círculo crítico de la búsqueda, o poligonal refinada."""
        return self.data["kind"]

    @property
    def surface(self) -> str | None:
        return self.data.get("surface")

    @property
    def factor(self) -> float | None:
        """Sin la corrección de Janbu; None si no hay solución, y reason dice por qué."""
        return self.data.get("factor")

    @property
    def stages(self) -> SlopeStages | None:
        """Solo en un estado con consolidated_in."""
        found = self.data.get("stages")
        return None if found is None else SlopeStages(found["before"], found["undrained"])

    @property
    def reason(self) -> str | None:
        return self.data.get("reason")

    @property
    def side_ratio(self) -> float | None:
        """Escala de las fuerzas entre rebanadas, en spencer y morgenstern_price."""
        return self.data.get("side_ratio")

    @property
    def correction(self) -> float | None:
        """Factor por el que Janbu multiplicaba el suyo."""
        return self.data.get("correction")

    def _point(self, point: Sequence[float]) -> tuple[float, float]:
        return self._value(point[0], "length"), self._value(point[1], "length")

    @property
    def ends(self) -> tuple[tuple[float, float], tuple[float, float]] | None:
        """Extremo de arriba y pie de la superficie."""
        found = self.data.get("ends")
        return None if found is None else (self._point(found[0]), self._point(found[1]))

    @property
    def depth(self) -> float | None:
        """Mayor profundidad vertical."""
        found = self.data.get("depth")
        return None if found is None else self._value(found, "length")

    @property
    def center(self) -> tuple[float, float] | None:
        found = self.data.get("center")
        return None if found is None else self._point(found)

    @property
    def radius(self) -> float | None:
        found = self.data.get("radius")
        return None if found is None else self._value(found, "length")

    @property
    def points(self) -> list[tuple[float, float]]:
        """Vértices de una poligonal refinada."""
        return [self._point(p) for p in self.data.get("points", [])]

    @property
    def at_limit(self) -> tuple[bool, bool] | None:
        """Si el pie o la coronación acabaron en un límite de su rango, que hay que ampliar."""
        found = self.data.get("at_limit")
        return None if found is None else (found[0], found[1])

    @property
    def doubts(self) -> list[SlopeDoubt]:
        """Fuerzas que el terreno no puede dar."""
        return [SlopeDoubt(d["kind"], self._point(d["range"]), d.get("lowest"))
                for d in self.data.get("doubts", [])]

    @property
    def critical_coefficient(self) -> float | None:
        """Coeficiente sísmico horizontal que lleva el factor a 1."""
        return self.data.get("critical_coefficient")

    @property
    def displacements(self) -> list[SlopeDisplacement]:
        return _displacements(self, self.data.get("displacements", []))

    @property
    def anchors(self) -> list[SlopePull]:
        """Solo con anchor_forces."""
        return [SlopePull(a["anchor"], self._value(a["force"], "force_per_length"), a["limit"],
                          self._value(a["beyond"], "length")) for a in self.data.get("anchors", [])]

    @property
    def slices(self) -> list[SlopeSlice]:
        """Solo con forces."""
        def line(value: float | None) -> float | None:
            return None if value is None else self._value(value, "force_per_length")

        found = []
        for s in self.data.get("slices", []):
            level = s.get("thrust")
            found.append(SlopeSlice(
                self._point(s["ends"]), s["inclination"], self._value(s["length"], "length"),
                self._value(s["normal"], "force_per_length"),
                self._value(s["pore"], "force_per_length"),
                self._value(s["shear"], "force_per_length"),
                line(s.get("side_normal")), line(s.get("side_shear")),
                None if level is None else self._value(level, "length"),
                s.get("undrained", False)))
        return found


def _displacements(view: _View[Any],
                   found: Sequence[ResultSlope_displacement]) -> list[SlopeDisplacement]:
    return [SlopeDisplacement(d["record"], view._value(d["displacement"], "length"),
                              view._value(d["peak_velocity"], "length"), d["reversed"])
            for d in found]


class Slope(_View[ResultSlope]):
    """Talud de slopes."""

    __slots__ = ()

    @property
    def slope(self) -> str:
        return self.data["slope"]

    @property
    def states(self) -> list[SlopeState]:
        """El menor factor de cada método en los estados con required_factor."""
        return [SlopeState(x["method"], x["state"], x["kind"], x["factor"], x.get("surface"),
                           x["required_factor"], x["utilization"])
                for x in self.data.get("states", [])]

    @property
    def solutions(self) -> list[SlopeSolution]:
        """Por estados, luego superficies, luego métodos."""
        return [SlopeSolution(s, self._scale) for s in self.data["solutions"]]

    @property
    def lowest(self) -> list[SlopeLowest]:
        """Menor factor de cada método que tiene alguno."""
        return [SlopeLowest(f["method"], f["state"], f["kind"], f["factor"], f.get("surface"))
                for f in self.data["lowest"]]


class InfiniteSlope(_View[ResultInfinite_slope]):
    """Talud largo que desliza sobre un plano paralelo a su cara."""

    __slots__ = ()

    @property
    def slope(self) -> str:
        return self.data["slope"]

    @property
    def factor(self) -> float:
        return self.data["factor"]

    @property
    def critical_coefficient(self) -> float:
        """Negativo si falla sin sismo."""
        return self.data["critical_coefficient"]

    @property
    def displacements(self) -> list[SlopeDisplacement]:
        return _displacements(self, self.data.get("displacements", []))


@dataclass(frozen=True)
class LiquefactionLayer:
    """Capa en un sismo con una correlación. Solo state sand tiene resistance y factor.

    normalized y clean_sand conservan las unidades de la correlación: golpes, punta sobre
    100 kPa o m/s. shear_strain: None si la relación no da límite."""

    layer: str
    state: Literal["sand", "too_dense", "clay", "above_water", "excluded"]
    depth: float | None = None
    total_stress: float | None = None
    effective_stress: float | None = None
    reduction: float | None = None
    stress_ratio: float | None = None
    normalized: float | None = None
    clean_sand: float | None = None
    magnitude_factor: float | None = None
    overburden_factor: float | None = None
    resistance: float | None = None
    factor: float | None = None
    shear_strain: float | None = None
    volume_strain: float | None = None


@dataclass(frozen=True)
class LiquefactionLowest:
    """Menor factor de una correlación."""

    correlation: str
    earthquake: str
    layer: str
    factor: float


class LiquefactionResult(_View[ResultLiquefaction_result]):
    """Perfil en un sismo con una correlación."""

    __slots__ = ()

    @property
    def earthquake(self) -> str:
        return self.data["earthquake"]

    @property
    def correlation(self) -> str:
        return self.data["correlation"]

    @property
    def layers(self) -> list[LiquefactionLayer]:
        found = []
        for layer in self.data["layers"]:
            values: dict[str, Any] = dict(layer)
            for key, unit in _LIQUEFACTION_UNITS:
                if key in values:
                    values[key] = self._value(values[key], unit)
            found.append(LiquefactionLayer(**values))
        return found

    @property
    def potential_index(self) -> float:
        """Índice de Iwasaki, de 0 a 100."""
        return self.data["potential_index"]

    @property
    def settlement(self) -> float:
        """Asiento al drenar la presión de poros."""
        return self._value(self.data["settlement"], "length")


_LIQUEFACTION_UNITS: tuple[tuple[str, Quantity], ...] = (
    ("depth", "length"), ("total_stress", "stress"), ("effective_stress", "stress"))


class LiquefactionProfile(_View[ResultLiquefaction_profile]):
    """Perfil de liquefaction."""

    __slots__ = ()

    @property
    def profile(self) -> str:
        return self.data["profile"]

    @property
    def results(self) -> list[LiquefactionResult]:
        """Por sismos y luego por correlaciones."""
        return [LiquefactionResult(r, self._scale) for r in self.data["results"]]

    @property
    def lowest(self) -> list[LiquefactionLowest]:
        return [LiquefactionLowest(f["correlation"], f["earthquake"], f["layer"], f["factor"])
                for f in self.data["lowest"]]


@dataclass(frozen=True)
class WallSection:
    """Fuerzas de una pantalla por metro, justo debajo de un apoyo. shear: positivo hacia la
    excavación. moment: positivo con tracción en el lado del terreno."""

    depth: float
    shear: float
    moment: float


@dataclass(frozen=True)
class WallPressure:
    """Presión neta entre dos profundidades, lineal, positiva hacia la excavación."""

    top: float
    bottom: float
    at_top: float
    at_bottom: float


@dataclass(frozen=True)
class WallPoint:
    """Punto de una pantalla por fases, por metro. deflection: hacia la excavación."""

    depth: float
    deflection: float
    shear: float
    moment: float


@dataclass(frozen=True)
class SoilPressures:
    """Presión del suelo a los dos lados, efectiva donde drena."""

    depth: float
    behind: float
    front: float


@dataclass(frozen=True)
class SheetWallGoverning:
    """Mayores valores de un método entre los estados, cada uno con el suyo."""

    method: str
    embedment: float
    embedment_state: str
    moment: float
    moment_state: str
    shear: float
    shear_state: str
    support_force: float | None = None
    support_state: str | None = None


@dataclass(frozen=True)
class SupportPeak:
    """Mayor fuerza de un puntal o anclaje entre las fases. utilization: None sin strength."""

    support: str
    stage: str
    force: float
    utilization: float | None = None


@dataclass(frozen=True)
class SheetWallPeaks:
    """Mayores valores entre las fases, cada uno con su fase y su profundidad.

    passive_used: fuerza del suelo de delante sobre su límite pasivo; sin margen vale casi 1."""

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
    supports: tuple[SupportPeak, ...]


class _WallView(_View[_D]):
    __slots__ = ()

    def _length(self, value: float) -> float:
        return self._value(value, "length")

    def _line(self, value: float) -> float:
        return self._value(value, "force_per_length")

    def _section(self, s: ResultWall_section) -> WallSection:
        # Un momento por metro es una fuerza.
        return WallSection(self._length(s["depth"]), self._line(s["shear"]),
                           self._value(s["moment"], "force"))


class SheetWallEquilibrium(_WallView[ResultSheet_wall_equilibrium]):
    """La pantalla más corta que equilibra un estado, por metro. Sin equilibrio, todo es None y
    reason dice por qué."""

    __slots__ = ()

    @property
    def state(self) -> str:
        return self.data["state"]

    @property
    def method(self) -> str:
        return self.data["method"]

    @property
    def reason(self) -> str | None:
        return self.data.get("reason")

    @property
    def toe(self) -> float | None:
        """Profundidad de la punta desde la cabeza."""
        found = self.data.get("toe")
        return None if found is None else self._length(found)

    @property
    def embedment(self) -> float | None:
        """Bajo el fondo de la excavación."""
        found = self.data.get("embedment")
        return None if found is None else self._length(found)

    @property
    def support_force(self) -> float | None:
        found = self.data.get("support_force")
        return None if found is None else self._line(found)

    @property
    def toe_force(self) -> float | None:
        """La que representa al terreno bajo la punta."""
        found = self.data.get("toe_force")
        return None if found is None else self._line(found)

    @property
    def largest_moment(self) -> WallSection | None:
        found = self.data.get("largest_moment")
        return None if found is None else self._section(found)

    @property
    def largest_shear(self) -> WallSection | None:
        found = self.data.get("largest_shear")
        return None if found is None else self._section(found)

    @property
    def stations(self) -> list[WallSection]:
        return [self._section(s) for s in self.data.get("stations", [])]

    @property
    def pressure(self) -> list[WallPressure]:
        return [WallPressure(self._length(p["top"]), self._length(p["bottom"]),
                             self._value(p["at_top"], "stress"),
                             self._value(p["at_bottom"], "stress"))
                for p in self.data.get("pressure", [])]


class SheetWallStage(_WallView[ResultSheet_wall_stage]):
    """Final de una fase de excavación."""

    __slots__ = ()

    @property
    def stage(self) -> str:
        return self.data["stage"]

    @property
    def points(self) -> list[WallPoint]:
        """De la cabeza a la punta."""
        return [WallPoint(self._length(p["depth"]), self._length(p["deflection"]),
                          self._line(p["shear"]), self._value(p["moment"], "force"))
                for p in self.data["points"]]

    @property
    def supports(self) -> dict[str, float]:
        """Fuerza de cada puntal o anclaje colocado, por metro."""
        return {s["support"]: self._line(s["force"]) for s in self.data["supports"]}

    @property
    def passive_used(self) -> float:
        return self.data["passive_used"]

    @property
    def soil(self) -> list[SoilPressures]:
        """Solo con soil_pressures."""
        return [SoilPressures(self._length(s["depth"]), self._value(s["behind"], "stress"),
                              self._value(s["front"], "stress"))
                for s in self.data.get("soil", [])]


class SheetWall(_WallView[ResultSheet_wall]):
    """Pantalla de sheetWalls, por metro. reason: por qué el terreno no sostiene las fases."""

    __slots__ = ()

    @property
    def wall(self) -> str:
        return self.data["wall"]

    @property
    def equilibrium(self) -> list[SheetWallEquilibrium]:
        """Por estados y luego por métodos."""
        return [SheetWallEquilibrium(e, self._scale) for e in self.data.get("equilibrium", [])]

    @property
    def governing(self) -> list[SheetWallGoverning]:
        found = []
        for g in self.data.get("governing", []):
            force = g.get("support_force")
            found.append(SheetWallGoverning(
                g["method"], self._length(g["embedment"]), g["embedment_state"],
                self._value(g["moment"], "force"), g["moment_state"], self._line(g["shear"]),
                g["shear_state"], None if force is None else self._line(force),
                g.get("support_state")))
        return found

    @property
    def stages(self) -> list[SheetWallStage]:
        return [SheetWallStage(s, self._scale) for s in self.data.get("stages", [])]

    @property
    def peaks(self) -> SheetWallPeaks | None:
        """Mayores valores entre las fases."""
        p = self.data.get("peaks")
        if p is None:
            return None
        return SheetWallPeaks(
            self._length(p["deflection"]), p["deflection_stage"],
            self._length(p["deflection_depth"]), self._value(p["moment"], "force"),
            p["moment_stage"], self._length(p["moment_depth"]), self._line(p["shear"]),
            p["shear_stage"], self._length(p["shear_depth"]), p["passive_used"],
            p["passive_stage"],
            tuple(SupportPeak(s["support"], s["stage"], self._line(s["force"]),
                              s.get("utilization")) for s in p["supports"]))

    @property
    def reason(self) -> str | None:
        return self.data.get("reason")


@dataclass(frozen=True)
class ExcavationBottom:
    """Factores del fondo de una excavación en arcilla. terzaghi: None si el terreno de al lado se
    sostiene solo."""

    bottom: str
    bearing_factor: float
    bjerrum_eide: float
    terzaghi: float | None = None


@dataclass(frozen=True)
class ExcavationPiping:
    """Factores frente al agua que sube: gradiente de salida y prisma de Terzaghi."""

    piping: str
    exit_factor: float
    prism_factor: float


@dataclass(frozen=True)
class AnchorLength:
    """Longitud libre mínima de un anclaje, sin margen."""

    anchor: str
    free_length: float


@dataclass(frozen=True)
class SiteLayer:
    """Máximos de una capa: deformación y tensión en su centro y aceleración arriba, con el módulo
    y el amortiguamiento que les corresponden."""

    layer: str
    strain: float
    stress: float
    modulus: float
    damping: float
    acceleration: float


class SiteMotion(_View[ResultSite_motion]):
    """Columna con un registro. Sin respuesta, todo es None y reason dice por qué."""

    __slots__ = ()

    @property
    def record(self) -> str:
        return self.data["record"]

    @property
    def reason(self) -> str | None:
        return self.data.get("reason")

    @property
    def surface_acceleration(self) -> float | None:
        """Mayor aceleración de la superficie."""
        found = self.data.get("surface_acceleration")
        return None if found is None else self._value(found, "acceleration")

    @property
    def rock_acceleration(self) -> float | None:
        """La mayor en lo alto de la roca, bajo el suelo."""
        found = self.data.get("rock_acceleration")
        return None if found is None else self._value(found, "acceleration")

    @property
    def layers(self) -> list[SiteLayer]:
        return [SiteLayer(s["layer"], s["strain"], self._value(s["stress"], "stress"),
                          self._value(s["modulus"], "stress"), s["damping"],
                          self._value(s["acceleration"], "acceleration"))
                for s in self.data.get("layers", [])]

    @property
    def amplification(self) -> list[float]:
        """De la superficie sobre el registro, una por frecuencia pedida."""
        return list(self.data.get("amplification", []))

    @property
    def accelerations(self) -> list[float]:
        """De la superficie, con el paso del registro; solo con histories."""
        return [self._value(a, "acceleration") for a in self.data.get("accelerations", [])]


@dataclass(frozen=True)
class SpectrumPoint:
    """Mayor respuesta de un oscilador, sin signo. pseudo_acceleration: ω² por el desplazamiento,
    la que toma responseSpectrum. acceleration: la absoluta."""

    period: float
    displacement: float
    velocity: float
    acceleration: float
    pseudo_acceleration: float


class RecordSpectrum(_View[ResultRecord_spectrum]):
    """Espectro de respuesta de un registro con un amortiguamiento."""

    __slots__ = ()

    @property
    def record(self) -> str:
        return self.data["record"]

    @property
    def damping(self) -> float:
        return self.data["damping"]

    @property
    def points(self) -> list[SpectrumPoint]:
        """Uno por periodo, en el orden pedido."""
        value = self._value
        return [SpectrumPoint(p["period"], value(p["displacement"], "length"),
                              value(p["velocity"], "length"),
                              value(p["acceleration"], "acceleration"),
                              value(p["pseudo_acceleration"], "acceleration"))
                for p in self.data["points"]]


@dataclass(frozen=True)
class SoilTestValue:
    """Valor de un ensayo. dimension: ratio, angle (rad), stress, unit_weight o velocity. origin:
    measured, assumed, calculated, fitted o estimated. Si es estimado, correlation dice con cuál,
    range, dónde tiene datos, e in_range, si este valor está ahí; None si su fuente no lo dice."""

    quantity: str
    value: float
    dimension: str
    origin: str
    correlation: str | None = None
    range: str | None = None
    in_range: bool | None = None


# Una velocidad cambia como su longitud: el tiempo va siempre en s.
_SOIL_TEST_UNITS: dict[str, Quantity] = {
    "stress": "stress", "unit_weight": "unit_weight", "velocity": "length"}


class SoilTest(_View[ResultSoil_test]):
    """Ensayo de soilTests con todo lo que sale de él."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def kind(self) -> str:
        """sample, blow_count, cone, shear_wave, oedometer o shear_strength."""
        return self.data["kind"]

    @property
    def behaviour(self) -> str | None:
        """Cómo se comporta el suelo según el cono; no sustituye a una muestra."""
        return self.data.get("behaviour")

    @property
    def unified(self) -> tuple[str, str] | None:
        """Símbolo y nombre del grupo unificado, de una muestra con tamices."""
        found = self.data.get("unified")
        return None if found is None else (found["symbol"], found["name"])

    @property
    def aashto(self) -> tuple[str, int] | None:
        """Grupo de AASHTO y su índice, de una muestra con tamices."""
        found = self.data.get("aashto")
        return None if found is None else (found["group"], found["index"])

    @property
    def values(self) -> list[SoilTestValue]:
        """En el orden hallado: primero los datos y lo que sale de ellos, después lo estimado."""
        found = []
        for v in self.data["values"]:
            unit = _SOIL_TEST_UNITS.get(v["dimension"])
            value = v["value"] if unit is None else self._value(v["value"], unit)
            found.append(SoilTestValue(v["quantity"], value, v["dimension"], v["origin"],
                                       v.get("correlation"), v.get("range"), v.get("in_range")))
        return found

    def value(self, quantity: str) -> float:
        """Primer valor de una magnitud; medido, calculado o ajustado antes que estimado."""
        for v in self.values:
            if v.quantity == quantity:
                return v.value
        raise KeyError(quantity)

    def estimate(self, correlation: str) -> SoilTestValue:
        """Lo que dio una correlación pedida."""
        for v in self.values:
            if v.correlation == correlation:
                return v
        raise KeyError(correlation)


@dataclass(frozen=True)
class ImprovedLayer:
    """Estrato con columnas de grava: n0 en basic, n1 en compressible, fd en depth_factor y n2 en
    factor, el asiento sin columnas entre el que tiene con ellas. stress_ratio es la tensión en la
    columna entre la del suelo, y share, la parte de la carga en las columnas con la que salen el
    ángulo (rad) y la cohesión de los dos como un solo suelo."""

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


@dataclass(frozen=True)
class ColumnBulging:
    """Tensiones máximas en la columna, en el suelo y su media, y el estrato donde se abomba."""

    column: float
    soil: float
    load: float
    layer: int


class StoneColumns(_View[ResultStone_columns]):
    """Terreno con una malla de columnas de grava."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def area_ratio(self) -> float:
        """Área de una columna entre la de su celda."""
        return self.data["area_ratio"]

    @property
    def settlement(self) -> float:
        return self._value(self.data["settlement"], "length")

    @property
    def untreated(self) -> float:
        """Asiento sin columnas."""
        return self._value(self.data["untreated"], "length")

    @property
    def layers(self) -> list[ImprovedLayer]:
        """De arriba abajo."""
        value = self._value
        return [ImprovedLayer(v["basic"], v["compressible"], v["depth_factor"], v["factor"],
                              v["stress_ratio"], v["share"], v["friction_angle"],
                              value(v["cohesion"], "stress"), value(v["settlement"], "length"),
                              value(v["untreated"], "length")) for v in self.data["layers"]]

    @property
    def bulging(self) -> ColumnBulging | None:
        """Carga que abomba las columnas, si se pidió."""
        found = self.data.get("bulging")
        if found is None:
            return None
        value = self._value
        return ColumnBulging(value(found["column"], "stress"), value(found["soil"], "stress"),
                             value(found["load"], "stress"), found["layer"])


@dataclass(frozen=True)
class InclusionStation:
    """Celda a una profundidad desde las cabezas, negativa en la plataforma: asientos de la
    inclusión, o de la plataforma sobre ella, y del suelo, compresión de la primera y tensión
    vertical que la carga añade al suelo."""

    depth: float
    inclusion: float
    soil: float
    force: float
    stress: float


class RigidInclusions(_View[ResultRigid_inclusions]):
    """Celda de una malla de inclusiones rígidas, en equilibrio."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def area_ratio(self) -> float:
        """Área de una inclusión entre la de su celda."""
        return self.data["area_ratio"]

    @property
    def efficacy(self) -> float:
        """Parte de la carga en las cabezas."""
        return self.data["efficacy"]

    @property
    def settlement(self) -> float:
        """En lo alto de la plataforma."""
        return self._value(self.data["settlement"], "length")

    @property
    def untreated(self) -> float:
        """Asiento sin inclusiones."""
        return self._value(self.data["untreated"], "length")

    @property
    def head(self) -> float:
        """Asiento de las cabezas."""
        return self._value(self.data["head"], "length")

    @property
    def soil(self) -> float:
        """Asiento del suelo junto a las cabezas."""
        return self._value(self.data["soil"], "length")

    @property
    def head_stress(self) -> float:
        return self._value(self.data["head_stress"], "stress")

    @property
    def head_limit(self) -> float:
        """La mayor tensión que la plataforma puede dar a una cabeza."""
        return self._value(self.data["head_limit"], "stress")

    @property
    def largest_stress(self) -> float:
        """largest_force entre el área de la inclusión."""
        return self._value(self.data["largest_stress"], "stress")

    @property
    def toe_stress(self) -> float:
        return self._value(self.data["toe_stress"], "stress")

    @property
    def largest_force(self) -> float:
        return self._value(self.data["largest_force"], "force")

    @property
    def resistance(self) -> float:
        """Rozamiento bajo el plano neutro y punta, en sus límites."""
        return self._value(self.data["resistance"], "force")

    @property
    def neutral_plane(self) -> float | None:
        """Profundidad donde el suelo deja de colgarse de la inclusión; None si no la hay."""
        found = self.data.get("neutral_plane")
        return None if found is None else self._value(found, "length")

    @property
    def stations(self) -> list[InclusionStation]:
        """De arriba abajo."""
        value = self._value
        return [InclusionStation(value(s["depth"], "length"), value(s["inclusion"], "length"),
                                 value(s["soil"], "length"), value(s["force"], "force"),
                                 value(s["stress"], "stress")) for s in self.data["stations"]]


@dataclass(frozen=True)
class GroundSpring:
    """Suelo en una componente: rigidez, radiation, la parte del amortiguamiento crítico que se
    llevan las ondas, y dashpot, el amortiguador, con esa y la del propio suelo."""

    dof: str
    stiffness: float
    radiation: float
    dashpot: float


@dataclass(frozen=True)
class Impedance:
    """Suelo bajo una zapata a una frecuencia (1/s). springs va por componentes: Ux, Uy, Uz, Rx,
    Ry y Rz, según los lados. reduced_frequency es ωB/Vs, con medio lado corto."""

    frequency: float
    reduced_frequency: float
    springs: dict[str, GroundSpring]


@dataclass(frozen=True)
class CoupledStructure:
    """Estructura de una masa sobre su suelo: periodo (s), alargamiento respecto a la base fija,
    amortiguamiento del conjunto y la parte que pone el suelo. ground es el suelo a ese periodo."""

    id: str
    period: float
    lengthening: float
    damping: float
    foundation_damping: float
    ground: Impedance


class SoilStructure(_View[ResultSoil_structure]):
    """Cimentación de soilStructure."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    def _impedance(self, found: ResultImpedance) -> Impedance:
        springs: dict[str, GroundSpring] = {}
        for s in found["springs"]:
            unit: Quantity = "rotational_stiffness" if s["dof"][0] == "R" else "force_per_length"
            springs[s["dof"]] = GroundSpring(
                s["dof"], self._value(s["stiffness"], unit), s["radiation"],
                self._value(s["dashpot"], unit))
        return Impedance(found["frequency"], found["reduced_frequency"], springs)

    @property
    def impedances(self) -> list[Impedance]:
        """Una por frecuencia, en el orden pedido."""
        return [self._impedance(v) for v in self.data["impedances"]]

    @property
    def structures(self) -> list[CoupledStructure]:
        """En el orden pedido."""
        return [CoupledStructure(s["id"], s["period"], s["lengthening"], s["damping"],
                                 s["foundation_damping"], self._impedance(s["ground"]))
                for s in self.data["structures"]]


class SiteColumn(_View[ResultSite_column]):
    """Columna de siteResponse."""

    __slots__ = ()

    @property
    def column(self) -> str:
        return self.data["column"]

    @property
    def records(self) -> list[SiteMotion]:
        return [SiteMotion(r, self._scale) for r in self.data["records"]]

    @property
    def largest(self) -> tuple[str, float] | None:
        """Registro que más sacude la superficie, y su aceleración."""
        found = self.data.get("largest")
        if found is None:
            return None
        return found["record"], self._value(found["surface_acceleration"], "acceleration")


@dataclass(frozen=True)
class PileUse:
    """Mayor demanda en un pilote y lo que la resiste: hasta 1 resiste. resisted y utilization:
    None si la entrada no lo da."""

    demand: float
    source: str
    resisted: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class PileCapacity:
    """Capacidad axial. shaft, shaft_in_tension, toe y weight, sin factores; compression y
    tension, la mayor carga en la cabeza, con ellos. friction: profundidades de dos puntos y
    rozamiento unitario en ellos. Sin tension_ratio en una capa, la tracción es None."""

    capacity: str
    shaft: float
    toe: float
    weight: float
    compression: float
    friction: list[tuple[tuple[float, float], tuple[float, float]]]
    shaft_in_tension: float | None = None
    tension: float | None = None
    in_compression: PileUse | None = None
    in_tension: PileUse | None = None


@dataclass(frozen=True)
class PileDrag:
    """Plano neutro y rozamiento negativo bajo una carga. failure: por qué no lo hay."""

    source: str
    failure: str | None = None
    depth: float | None = None
    drag_force: float | None = None
    largest_force: float | None = None
    toe_force: float | None = None


@dataclass(frozen=True)
class PileAxialStation:
    """Punto de un pilote con carga axial. friction: positiva si lo sujeta."""

    depth: float
    force: float
    settlement: float
    friction: float


@dataclass(frozen=True)
class PileSettlement:
    """Pilote bajo una carga axial. neutral_plane: donde el terreno deja de colgarse de él.
    failure: por qué el terreno no la aguanta; entonces no hay nada más."""

    source: str
    failure: str | None = None
    settlement: float | None = None
    toe_load: float | None = None
    toe_settlement: float | None = None
    largest_force: float | None = None
    largest_force_depth: float | None = None
    neutral_plane: float | None = None
    stations: tuple[PileAxialStation, ...] = ()


@dataclass(frozen=True)
class PileCurvePoint:
    """Punto de la curva carga-asiento."""

    load: float
    settlement: float
    toe_load: float
    toe_settlement: float


@dataclass(frozen=True)
class PileStation:
    """Punto de un pilote con carga lateral. ground: fuerza del terreno por longitud."""

    depth: float
    displacement: float
    slope: float
    moment: float
    shear: float
    ground: float


@dataclass(frozen=True)
class PileLateral:
    """Pilote bajo una carga lateral, con curvas p-y. Los momentos son positivos como el de una
    fuerza lateral positiva sobre la cabeza. beyond_curves: el terreno pasó del último punto de
    una curva. failure: por qué el terreno no la aguanta; entonces no hay nada más."""

    source: str
    failure: str | None = None
    displacement: float | None = None
    slope: float | None = None
    head_moment: float | None = None
    moment: float | None = None
    moment_depth: float | None = None
    shear: float | None = None
    shear_depth: float | None = None
    beyond_curves: bool | None = None
    stations: tuple[PileStation, ...] = ()


@dataclass(frozen=True)
class PileBroms:
    """Peor carga lateral frente a la última de Broms. Los momentos son los de esta."""

    demand: float
    resisted: float
    utilization: float
    source: str
    failure_mode: Literal["short", "intermediate", "long"]
    moment: float
    moment_depth: float
    head_moment: float


@dataclass(frozen=True)
class PileBuckling:
    """Pandeo de un pilote elástico y perfecto, sin ningún factor. effective_length es la longitud
    de la columna biarticulada con la misma carga crítica, y slenderness, esa longitud entre el
    radio de giro, si el pilote tiene area. ratios: compresión de cada carga entre la crítica."""

    critical_load: float
    effective_length: float
    slenderness: float | None
    ratios: dict[str, float]


class _Piles(_View[_P]):
    """Conversiones comunes de un pilote solo y de un grupo."""

    __slots__ = ()

    def _maybe(self, value: float | None, unit: Quantity) -> float | None:
        return None if value is None else self._value(value, unit)

    def _use(self, found: ResultPile_use | None) -> PileUse | None:
        if found is None:
            return None
        return PileUse(self._value(found["demand"], "force"), found["from"],
                       self._maybe(found.get("resisted"), "force"), found.get("utilization"))


class Pile(_Piles[ResultPile]):
    """Pilote solo de piles. Las profundidades van desde la superficie del terreno, y las listas,
    en el orden de las cargas."""

    __slots__ = ()

    @property
    def pile(self) -> str:
        return self.data["pile"]

    @property
    def capacities(self) -> list[PileCapacity]:
        found = []
        for c in self.data.get("capacities", []):
            shaft, toe, weight, compression = (
                self._value(v, "force")
                for v in (c["shaft"], c["toe"], c["weight"], c["compression"]))
            friction = []
            for f in c["friction"]:
                top, bottom = (self._value(z, "length") for z in f["depths"])
                first, last = (self._value(r, "stress") for r in f["resistance"])
                friction.append(((top, bottom), (first, last)))
            found.append(PileCapacity(
                c["capacity"], shaft, toe, weight, compression, friction,
                self._maybe(c.get("shaft_in_tension"), "force"),
                self._maybe(c.get("tension"), "force"),
                self._use(c.get("in_compression")), self._use(c.get("in_tension"))))
        return found

    @property
    def neutral_planes(self) -> list[PileDrag]:
        return [PileDrag(p["from"], p.get("failure"), self._maybe(p.get("depth"), "length"),
                         self._maybe(p.get("drag_force"), "force"),
                         self._maybe(p.get("largest_force"), "force"),
                         self._maybe(p.get("toe_force"), "force"))
                for p in self.data.get("neutral_planes", [])]

    @property
    def settlements(self) -> list[PileSettlement]:
        return [PileSettlement(
            s["from"], s.get("failure"), self._maybe(s.get("settlement"), "length"),
            self._maybe(s.get("toe_load"), "force"),
            self._maybe(s.get("toe_settlement"), "length"),
            self._maybe(s.get("largest_force"), "force"),
            self._maybe(s.get("largest_force_depth"), "length"),
            self._maybe(s.get("neutral_plane"), "length"),
            tuple(PileAxialStation(self._value(a["depth"], "length"),
                                   self._value(a["force"], "force"),
                                   self._value(a["settlement"], "length"),
                                   self._value(a["friction"], "stress"))
                  for a in s.get("stations", [])))
            for s in self.data.get("settlements", [])]

    @property
    def settlement_curve(self) -> list[PileCurvePoint]:
        """Un punto por cada asiento de la punta pedido."""
        return [PileCurvePoint(self._value(p["load"], "force"),
                               self._value(p["settlement"], "length"),
                               self._value(p["toe_load"], "force"),
                               self._value(p["toe_settlement"], "length"))
                for p in self.data.get("settlement_curve", [])]

    @property
    def lateral(self) -> list[PileLateral]:
        return [PileLateral(
            b["from"], b.get("failure"), self._maybe(b.get("displacement"), "length"),
            b.get("slope"), self._maybe(b.get("head_moment"), "moment"),
            self._maybe(b.get("moment"), "moment"),
            self._maybe(b.get("moment_depth"), "length"),
            self._maybe(b.get("shear"), "force"),
            self._maybe(b.get("shear_depth"), "length"), b.get("beyond_curves"),
            tuple(PileStation(self._value(a["depth"], "length"),
                              self._value(a["displacement"], "length"), a["slope"],
                              self._value(a["moment"], "moment"),
                              self._value(a["shear"], "force"),
                              self._value(a["ground"], "force_per_length"))
                  for a in b.get("stations", [])))
            for b in self.data.get("lateral", [])]

    @property
    def broms(self) -> PileBroms | None:
        b = self.data.get("broms")
        if b is None:
            return None
        return PileBroms(self._value(b["demand"], "force"), self._value(b["resisted"], "force"),
                         b["utilization"], b["from"], b["failure_mode"],
                         self._value(b["moment"], "moment"),
                         self._value(b["moment_depth"], "length"),
                         self._value(b["head_moment"], "moment"))

    @property
    def buckling(self) -> PileBuckling | None:
        b = self.data.get("buckling")
        if b is None:
            return None
        return PileBuckling(self._value(b["critical_load"], "force"),
                            self._value(b["effective_length"], "length"), b.get("slenderness"),
                            {v["from"]: v["ratio"] for v in b["loads"]})


@dataclass(frozen=True)
class PileForce:
    """Cabeza de un pilote de un grupo bajo una carga. axial y settlement: positivos si aprieta.
    displacement, shear y moment: en sus planos 1 y 2. separated: el encepado se despegó."""

    pile: str
    axial: float
    settlement: float
    displacement: tuple[float, float]
    shear: tuple[float, float]
    moment: tuple[float, float]
    torsion: float
    separated: bool


@dataclass(frozen=True)
class PileGroupLoad:
    """Grupo bajo una carga: todo lo que actúa en el encepado respecto al origen, con su peso, y
    su movimiento ahí. failure: por qué no hay equilibrio; entonces no hay movimiento."""

    load: str
    force: tuple[float, float, float]
    moment: tuple[float, float, float]
    failure: str | None = None
    displacement: tuple[float, float, float] | None = None
    rotation: tuple[float, float, float] | None = None
    piles: tuple[PileForce, ...] = ()


@dataclass(frozen=True)
class PileMoment:
    """Mayor momento de un pilote, con los dos planos juntos. distance: desde la cabeza; None si
    la rigidez se dio con números, y entonces es el de la cabeza."""

    demand: float
    source: str
    distance: float | None = None


@dataclass(frozen=True)
class PileExtremes:
    """Mayores fuerzas de un pilote del grupo, cada una con la carga que gobierna. shear: en la
    cabeza, con los dos planos juntos."""

    pile: str
    compression: PileUse | None
    tension: PileUse | None
    shear: PileUse | None
    moment: PileMoment | None


@dataclass(frozen=True)
class CapForce:
    """Fuerzas de toda la sección. moment: positivo si estira abajo. axial: positivo si estira."""

    moment: float
    shear: float
    axial: float
    source: str


@dataclass(frozen=True)
class CapSection:
    """Sección vertical del encepado. bottom y top: con el mayor momento que estira abajo y
    arriba. shear: con el mayor cortante."""

    section: str
    width: float | None
    bottom: CapForce | None
    top: CapForce | None
    shear: CapForce | None


@dataclass(frozen=True)
class CapPunchingForce:
    """Fuerza vertical, negativa si aprieta un pilar, y momentos en X e Y en el centro."""

    force: float
    moment: tuple[float, float]
    source: str


@dataclass(frozen=True)
class CapPunching:
    """Perímetro de punzonamiento, con la mayor fuerza y con el mayor momento."""

    punching: str
    outline: list[tuple[float, float]]
    force: CapPunchingForce | None
    moment: CapPunchingForce | None


@dataclass(frozen=True)
class CapStrut:
    """Mayor compresión de la biela que va a un pilote, su ángulo con la horizontal y su nudo de
    arriba."""

    pile: str
    force: float
    angle: float
    top: tuple[float, float]
    source: str


@dataclass(frozen=True)
class CapTie:
    """Mayor tracción entre dos pilotes."""

    piles: tuple[str, str]
    force: float
    source: str


@dataclass(frozen=True)
class PileBlock:
    """Grupo como un bloque. piles y block: lo que aguantan la suma de los pilotes y el bloque.
    settlement: el mayor asiento, con su carga vertical load."""

    piles: float | None = None
    block: float | None = None
    in_compression: PileUse | None = None
    settlement: float | None = None
    load: float | None = None
    source: str | None = None


class PileConcrete(_Checks[ResultPile_concrete]):
    """Sección de hormigón comparada a lo largo de un pilote de un grupo. position va de 0 en la
    cabeza a 1 en la punta."""

    __slots__ = ()

    @property
    def pile(self) -> str:
        return self.data["pile"]


class CapCut(_PerMetre[ResultCap_cut]):
    """Sección del encepado comparada por metro: cada valor, en la carga donde es peor."""

    __slots__ = ()

    @property
    def cut(self) -> str:
        """Una de las sections del encepado."""
        return self.data["cut"]


@dataclass(frozen=True)
class CapPerimeter:
    """Cortante alrededor de un pilar (column) o de un pilote (pile), en la carga que más carga el
    perímetro.

    shear: positivo hacia arriba, sin lo que toman dentro los pilotes y el peso. moments: en X e Y
    en el centro. point: dónde está la mayor tensión desde el centro."""

    distance: float
    length: float
    source: str
    shear: float
    moments: tuple[float, float]
    stress: float
    point: tuple[float, float]
    resisted: float
    utilization: float
    column: str | None = None
    pile: str | None = None


@dataclass(frozen=True)
class CapTieUse:
    """Mayor tracción entre dos pilotes frente a sus barras."""

    piles: tuple[str, str]
    demand: float
    resisted: float
    utilization: float
    source: str


class GroupConcrete(_View[ResultGroup_concrete]):
    """Hormigón de un grupo de pilotes. Hasta 1 de utilization, resiste."""

    __slots__ = ()

    @property
    def piles(self) -> list[PileConcrete]:
        return [PileConcrete(p, self._scale) for p in self.data.get("piles", [])]

    @property
    def cuts(self) -> list[CapCut]:
        return [CapCut(c, self._scale) for c in self.data.get("cuts", [])]

    @property
    def punching(self) -> list[CapPerimeter]:
        return [CapPerimeter(
            self._value(p["distance"], "length"), self._value(p["length"], "length"), p["from"],
            self._value(p["shear"], "force"),
            (self._value(p["moments"][0], "moment"), self._value(p["moments"][1], "moment")),
            self._value(p["stress"], "stress"),
            (self._value(p["point"][0], "length"), self._value(p["point"][1], "length")),
            self._value(p["resisted"], "stress"), p["utilization"], p.get("column"),
            p.get("pile")) for p in self.data.get("punching", [])]

    @property
    def ties(self) -> list[CapTieUse]:
        return [CapTieUse((t["piles"][0], t["piles"][1]), self._value(t["demand"], "force"),
                          self._value(t["resisted"], "force"), t["utilization"], t["from"])
                for t in self.data.get("ties", [])]

    @property
    def unstable(self) -> list[str]:
        """Cargas que nada sujeta, que no se comparan."""
        return self.data.get("unstable", [])


class PileGroup(_Piles[ResultPile_group]):
    """Grupo de piles: cada carga, y los mayores esfuerzos entre las que están en equilibrio."""

    __slots__ = ()

    @property
    def group(self) -> str:
        return self.data["group"]

    def _three(self, values: list[float], unit: Quantity) -> tuple[float, float, float]:
        return (self._value(values[0], unit), self._value(values[1], unit),
                self._value(values[2], unit))

    def _two(self, values: list[float], unit: Quantity) -> tuple[float, float]:
        return self._value(values[0], unit), self._value(values[1], unit)

    @property
    def loads(self) -> list[PileGroupLoad]:
        found = []
        for g in self.data["loads"]:
            moved, turned = g.get("displacement"), g.get("rotation")
            found.append(PileGroupLoad(
                g["load"], self._three(g["force"], "force"), self._three(g["moment"], "moment"),
                g.get("failure"), None if moved is None else self._three(moved, "length"),
                None if turned is None else self._three(turned, "angle"),
                tuple(PileForce(p["pile"], self._value(p["axial"], "force"),
                                self._value(p["settlement"], "length"),
                                self._two(p["displacement"], "length"),
                                self._two(p["shear"], "force"),
                                self._two(p["moment"], "moment"),
                                self._value(p["torsion"], "moment"), p["separated"])
                      for p in g.get("piles", []))))
        return found

    @property
    def piles(self) -> list[PileExtremes]:
        found = []
        for p in self.data["piles"]:
            m = p.get("moment")
            found.append(PileExtremes(
                p["pile"], self._use(p.get("compression")), self._use(p.get("tension")),
                self._use(p.get("shear")),
                None if m is None else PileMoment(self._value(m["demand"], "moment"), m["from"],
                                                  self._maybe(m.get("distance"), "length"))))
        return found

    def _cap(self, f: ResultCap_force | None) -> CapForce | None:
        if f is None:
            return None
        return CapForce(self._value(f["moment"], "moment"), self._value(f["shear"], "force"),
                        self._value(f["axial"], "force"), f["from"])

    @property
    def sections(self) -> list[CapSection]:
        return [CapSection(s["section"], self._maybe(s.get("width"), "length"),
                           self._cap(s.get("bottom")), self._cap(s.get("top")),
                           self._cap(s.get("shear"))) for s in self.data.get("sections", [])]

    def _punching(self, f: ResultCap_punching_force | None) -> CapPunchingForce | None:
        if f is None:
            return None
        return CapPunchingForce(self._value(f["force"], "force"),
                                self._two(f["moment"], "moment"), f["from"])

    @property
    def punching(self) -> list[CapPunching]:
        return [CapPunching(p["punching"], [self._two(at, "length") for at in p["outline"]],
                            self._punching(p.get("force")), self._punching(p.get("moment")))
                for p in self.data.get("punching", [])]

    @property
    def struts(self) -> list[CapStrut]:
        return [CapStrut(s["pile"], self._value(s["force"], "force"), s["angle"],
                         self._two(s["top"], "length"), s["from"])
                for s in self.data.get("struts", [])]

    @property
    def ties(self) -> list[CapTie]:
        return [CapTie((t["piles"][0], t["piles"][1]), self._value(t["force"], "force"),
                       t["from"]) for t in self.data.get("ties", [])]

    @property
    def struts_failures(self) -> dict[str, str]:
        """Cargas que las bielas desde el pilar no pueden llevar, y por qué."""
        return {f["from"]: f["failure"] for f in self.data.get("struts_failures", [])}

    @property
    def concrete(self) -> GroupConcrete | None:
        """Hormigón de los pilotes y del encepado; None si no se pidió."""
        found = self.data.get("concrete")
        return None if found is None else GroupConcrete(found, self._scale)

    @property
    def block(self) -> PileBlock | None:
        b = self.data.get("block")
        if b is None:
            return None
        s = b.get("settlement")
        used = self._use(b.get("in_compression"))
        piles, own = self._maybe(b.get("piles"), "force"), self._maybe(b.get("block"), "force")
        if s is None:
            return PileBlock(piles, own, used)
        return PileBlock(piles, own, used, self._value(s["settlement"], "length"),
                         self._value(s["load"], "force"), s["from"])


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
