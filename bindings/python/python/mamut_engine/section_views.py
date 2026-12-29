"""Lectura de results/1.concrete_sections, en las unidades de los resultados."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Sequence

from .sections import Balanced, BalancedSteel, CrackWidth, MeanState, StrengthPoint
from .types import (
    ResultBalanced_state, ResultComposite_beam, ResultComposite_beam_part, ResultConcrete_section,
    ResultConnector_force, ResultConnector_stretch,
    ResultService_demand, ResultStrength_point, ResultWeb_usage,
)
from .views import ChosenOptions, _View


@dataclass(frozen=True)
class SectionStrength:
    """utilization: demanda entre resistencia con las tres fuerzas creciendo a la vez; hasta 1
    resiste. resisted: el punto de la superficie en esa dirección; None sin demanda."""

    utilization: float
    resisted: StrengthPoint | None


@dataclass(frozen=True)
class SectionService:
    """Estado fisurado de una demanda, con los campos de sections.ServiceState.

    stiffness: momento entre curvatura. crack_spacing: la separación que sale de la adherencia.
    mean: deformaciones medias entre fisuras. profiles: tensión menor y mayor de cada perfil."""

    strains: tuple[float, float, float]
    angle: float
    face_strain: float
    far_strain: float
    concrete_stress: list[float]
    bars: list[tuple[float, float]]
    stiffness: float | None
    crack_width: CrackWidth | None
    crack_spacing: float | None
    mean: MeanState | None
    profiles: list[tuple[float, float]]


@dataclass(frozen=True)
class SectionPart:
    """Pieza de una sección al final de una etapa. stress: tensión menor y mayor. initial:
    deformación propia cuando el contorno no tiene ninguna; None en un tendón sin adherencia."""

    stress: tuple[float, float]
    initial: tuple[float, float, float] | None


@dataclass(frozen=True)
class SectionStage:
    """Etapa de una sección. strains: plano desde la primera, con fluencia y retracción. parts:
    las piezas con id que ya existen; el contorno es section."""

    id: str
    strains: tuple[float, float, float]
    parts: dict[str, SectionPart]


@dataclass(frozen=True)
class ShearUse:
    """Partes de la resistencia de los estribos, de las bielas y sin estribos, hasta 1.

    longitudinal: tracción que el cortante y la torsión suman a las barras."""

    stirrups: float
    struts: float
    longitudinal: float
    plain: float | None


@dataclass(frozen=True)
class SectionWeb:
    """Resistencia de un alma: concrete, steel, crushing y total, que es la que vale.

    torsion: stirrups, longitudinal, crushing y total. demands: el uso de cada una por su id."""

    id: str
    strut_cot: float
    shear: dict[str, float]
    torsion: dict[str, float]
    demands: dict[str, ShearUse]


class ConcreteSection(_View[ResultConcrete_section]):
    """Sección de hormigón armado con sus demandas, por el id de cada una."""

    __slots__ = ()

    @property
    def id(self) -> str:
        return self.data["id"]

    @property
    def pure_axial(self) -> tuple[float, float] | None:
        """Resistencia a compresión pura y a tracción pura, ya con factor; None sin strength."""
        found = self.data.get("strength")
        if found is None:
            return None
        return (self._value(found["pure_compression"], "force"),
                self._value(found["pure_tension"], "force"))

    @property
    def strength(self) -> dict[str, SectionStrength]:
        found = self.data.get("strength")
        return {} if found is None else {
            d["id"]: SectionStrength(d["utilization"], self._point(d["resisted"])
                                     if "resisted" in d else None) for d in found["demands"]}

    @property
    def diagrams(self) -> list[tuple[float, list[StrengthPoint]]]:
        """Ángulo de la cara comprimida y puntos de cada curva de interacción pedida."""
        found = self.data.get("strength")
        return [] if found is None else [
            (d["angle"], [self._point(p) for p in d["points"]]) for d in found["diagrams"]]

    @property
    def balanced(self) -> list[Balanced]:
        """Estados equilibrados pedidos en strength, en su orden."""
        found = self.data.get("strength")
        return [] if found is None else [self._balanced(b) for b in found.get("balanced", [])]

    @property
    def service(self) -> dict[str, SectionService]:
        found = self.data.get("service")
        return {} if found is None else {d["id"]: self._state(d) for d in found["demands"]}

    @property
    def construction(self) -> list[SectionStage]:
        """Tensiones elásticas de cada etapa de construction; vacío sin ella."""
        return [SectionStage(
            stage["id"], self._plane(stage["strains"]),
            {part["id"]: SectionPart(
                (self._value(part["stress"][0], "stress"), self._value(part["stress"][1], "stress")),
                self._plane(part["initial"]) if "initial" in part else None)
             for part in stage["parts"]}) for stage in self.data.get("construction", [])]

    @property
    def webs(self) -> list[SectionWeb]:
        return [SectionWeb(
            web["id"], web["strut_cot"],
            {key: self._value(web["shear"][key], "force")
             for key in ("concrete", "steel", "crushing", "total")},
            {key: self._value(web["torsion"][key], "moment")
             for key in ("stirrups", "longitudinal", "crushing", "total")}
            if "torsion" in web else {},
            self._uses(web["demands"])) for web in self.data.get("webs", [])]

    @property
    def shear(self) -> dict[str, ShearUse]:
        """Uso con las dos direcciones de cortante y la torsión a la vez."""
        found = self.data.get("shear")
        return {} if found is None else self._uses(found["demands"])

    @property
    def chosen(self) -> ChosenOptions | None:
        """Barras y estribos elegidos entre las opciones; None sin opciones."""
        found = self.data.get("chosen")
        return None if found is None else self._options(found)

    def _balanced(self, b: ResultBalanced_state) -> Balanced:
        steel = None
        if "steel" in b:
            s = b["steel"]
            needed = s["balanced_area"]
            steel = BalancedSteel(
                self._value(s["area"], "area"), self._value(s["depth"], "length"),
                self._value(s["effective_area"], "area"),
                None if needed is None else self._value(needed, "area"),
                self._value(s["concrete_area"], "area"))
        return Balanced(self._point(b["point"]), self._value(b["neutral_axis"], "length"), steel)

    def _point(self, p: ResultStrength_point) -> StrengthPoint:
        axial, my, mz = p["force"]
        return StrengthPoint(
            (self._value(axial, "force"), self._value(my, "moment"), self._value(mz, "moment")),
            p["factor"], p["angle"], p["face_strain"], p["bar_strain"], p["capped"])

    def _plane(self, strains: Sequence[float]) -> tuple[float, float, float]:
        # Las curvaturas van en 1 entre longitud.
        axial, about_y, about_z = strains
        length = self._value(1.0, "length")
        return axial, about_y / length, about_z / length

    def _state(self, d: ResultService_demand) -> SectionService:
        stiffness, width = d.get("stiffness"), d.get("crack_width")
        cracks, mean = d.get("cracks"), d.get("mean")
        return SectionService(
            self._plane(d["strains"]), d["angle"], d["face_strain"], d["far_strain"],
            [self._value(s, "stress") for s in d["concrete_stress"]],
            [(b["strain"], self._value(b["stress"], "stress")) for b in d["bars"]],
            None if stiffness is None
            else self._value(self._value(stiffness, "moment"), "length"),
            None if width is None else CrackWidth(
                self._value(width["bar"], "length"), self._value(width["face"], "length")),
            None if cracks is None else self._value(cracks["spacing"], "length"),
            None if mean is None else MeanState(self._plane(mean["strains"]), mean["cracked"]),
            [(self._value(low, "stress"), self._value(high, "stress"))
             for low, high in d.get("profiles", [])])

    def _uses(self, demands: Sequence[ResultWeb_usage]) -> dict[str, ShearUse]:
        return {d["id"]: ShearUse(d["stirrups"], d["struts"],
                                  self._value(d["longitudinal"], "force"), d.get("plain"))
                for d in demands}


@dataclass(frozen=True)
class BeamPeak:
    """Mayor valor con su signo, y a qué distancia del inicio está."""

    at: float
    value: float


@dataclass(frozen=True)
class CompositeBeamPart:
    """Fuerzas de una parte. moment es respecto a su centroide; stress, en sus dos faces."""

    axial: float
    moment: float
    stress: tuple[float, float] | None


@dataclass(frozen=True)
class CompositeBeamStation:
    """Sección de una viga mixta. deflection es positiva hacia arriba y moment, si comprime la cara
    superior. slip: lo que desliza la parte de arriba. connection: lo que resisten los conectores
    hasta el punto sin momento más cercano, por el lado que resiste menos; un lado que acaba en un
    empotramiento no limita. upper y slip son None con lower_only."""

    at: float
    deflection: float
    moment: float
    upper: CompositeBeamPart | None
    lower: CompositeBeamPart
    slip: float | None
    connection: float | None


@dataclass(frozen=True)
class ConnectorStretch:
    """Tramo de conectores. forces: distancia al inicio de la viga y fuerza por longitud, con el
    signo del deslizamiento, en cada sección del tramo; largest es la mayor. utilization: esa fuerza
    entre la resistencia, 1 si fluyen, o None sin resistencia."""

    range: tuple[float, float]
    forces: list[tuple[float, float]]
    largest: tuple[float, float]
    utilization: float | None


@dataclass(frozen=True)
class CompositeBeamLoad:
    """Viga mixta con una carga. connectors está vacío con lower_only."""

    load: str
    stations: list[CompositeBeamStation]
    largest_deflection: BeamPeak
    largest_slip: BeamPeak | None
    connectors: list[ConnectorStretch]


class CompositeBeam(_View[ResultComposite_beam]):
    """Viga de compositeBeams con cada una de sus cargas."""

    __slots__ = ()

    @property
    def beam(self) -> str:
        return self.data["beam"]

    @property
    def stiffness(self) -> tuple[float, float]:
        """Rigidez a flexión sin conexión y con una rígida, fuerza por longitud al cuadrado."""
        loose, rigid = self.data["stiffness"]
        return (self._value(self._value(loose, "moment"), "length"),
                self._value(self._value(rigid, "moment"), "length"))

    def _part(self, found: ResultComposite_beam_part) -> CompositeBeamPart:
        stress = found.get("stress")
        return CompositeBeamPart(
            self._value(found["axial"], "force"), self._value(found["moment"], "moment"),
            None if stress is None
            else (self._value(stress[0], "stress"), self._value(stress[1], "stress")))

    def _length(self, value: float | None) -> float | None:
        return None if value is None else self._value(value, "length")

    def _connectors(self, found: ResultConnector_stretch) -> ConnectorStretch:
        def place(f: ResultConnector_force) -> tuple[float, float]:
            force = self._value(f["force"], "force") / self._value(1.0, "length")
            return self._value(f["at"], "length"), force
        start, end = found["range"]
        return ConnectorStretch(
            (self._value(start, "length"), self._value(end, "length")),
            [place(f) for f in found["forces"]], place(found["largest"]), found.get("utilization"))

    @property
    def loads(self) -> dict[str, CompositeBeamLoad]:
        """Resultados de cada carga, por su id."""
        found = {}
        for load in self.data["loads"]:
            stations = [CompositeBeamStation(
                self._value(s["at"], "length"), self._value(s["deflection"], "length"),
                self._value(s["moment"], "moment"),
                self._part(s["upper"]) if "upper" in s else None, self._part(s["lower"]),
                self._length(s.get("slip")),
                self._value(s["connection"], "force") if "connection" in s else None)
                for s in load["stations"]]
            down, slip = load["largest_deflection"], load.get("largest_slip")
            found[load["load"]] = CompositeBeamLoad(
                load["load"], stations,
                BeamPeak(self._value(down["at"], "length"), self._value(down["value"], "length")),
                None if slip is None else BeamPeak(
                    self._value(slip["at"], "length"), self._value(slip["value"], "length")),
                [self._connectors(c) for c in load.get("connectors", [])])
        return found
