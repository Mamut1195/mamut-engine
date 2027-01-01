"""Lectura de los resultados del método masonry, en las unidades de los resultados."""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Literal, Sequence

from .types import (
    ResultMasonry_beam_force, ResultMasonry_building_pier, ResultMasonry_building_wall,
    ResultMasonry_confinement, ResultMasonry_design_results,
    ResultMasonry_end_forces, ResultMasonry_governing, ResultMasonry_mechanism, ResultMasonry_modes,
    ResultMasonry_results, ResultMasonry_section_check, ResultMasonry_shared_force,
    ResultMasonry_slender_demand,
    ResultMasonry_story, ResultMasonry_strut_check, ResultMasonry_tie_force, ResultMasonry_wall_check,
    ResultMasonry_worst,
)
from .units import Quantity
from .views import _View

Pair = tuple[float, float]


@dataclass(frozen=True)
class MasonryWorst:
    """Demanda que más pide. utilization: demanda entre resistencia; None si nada resiste."""

    source: str
    mode: str | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class MasonryStrength:
    """Resistencia a cortante por modos, con sus factores, y el que gobierna.

    cracking: el que agrieta la mampostería de un muro con castillos o barras, sin factor.
    utilization: None sin cortante, o con resistencia nula."""

    source: str
    modes: dict[str, float]
    mode: str
    strength: float
    cracking: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class MasonryPier:
    """Muro suelto, con sus demandas en el orden pedido."""

    pier: str
    demands: list[MasonryStrength]
    worst: MasonryWorst | None = None


@dataclass(frozen=True)
class MasonryPierSize:
    """Machón: su centro y su longitud a lo largo del muro, y las alturas entre las que se dobla."""

    center: float
    length: float
    between: Pair


@dataclass(frozen=True)
class MasonryPierForces:
    """compression: la que añade la carga lateral; negativa si lo levanta. moments: abajo y
    arriba, positivos si cada uno lo dobla como un extremo fijo."""

    shear: float
    compression: float
    moments: Pair


@dataclass(frozen=True)
class MasonryPerforatedWall:
    """Muro con huecos. demands: fuerzas de cada machón, por el id de la demanda."""

    wall: str
    stiffness: float
    solid_stiffness: float
    piers: list[MasonryPierSize]
    demands: dict[str, list[MasonryPierForces]]


@dataclass(frozen=True)
class MasonryWallForces:
    """Muro de un edificio en un caso, de su inicio a su final. shear: el que se compara.
    compression: la de la gravedad, en la base y arriba."""

    case: str
    direct: float
    torsion: float
    shear: float
    moment: float
    moment_above: float
    compression: Pair


@dataclass(frozen=True)
class MasonryBuildingPier(MasonryStrength):
    """Machón de un edificio en el caso donde es peor; un muro macizo tiene uno."""

    length: float = 0.0
    between: Pair = (0.0, 0.0)
    shear: float = 0.0
    compression: Pair = (0.0, 0.0)
    moments: Pair = (0.0, 0.0)


@dataclass(frozen=True)
class MasonryBuildingWall:
    """Muro de un piso, con una entrada de forces por caso."""

    wall: str
    stiffness: float
    forces: list[MasonryWallForces]
    piers: list[MasonryBuildingPier]


@dataclass(frozen=True)
class MasonryStoryCase:
    """Piso en un caso: la carga de su losa y de las de encima. Con diafragma rígido, también el
    torsor respecto al centro de rigidez, y su desplazamiento y giro (rad) sobre el piso
    inferior."""

    case: str
    force: Pair
    torque: float | None = None
    displacement: Pair | None = None
    turn: float | None = None


@dataclass(frozen=True)
class MasonryGoverning:
    """Machón que más pide. pier: desde 0 al inicio del muro. story: desde 0 abajo."""

    story: int
    wall: str
    pier: int
    source: str
    mode: str
    utilization: float | None = None


@dataclass(frozen=True)
class MasonryStory:
    """Piso. density: área de sus machones entre la de su losa, en x y en y. center y
    torsional_stiffness: None con diafragma flexible."""

    density: Pair
    cases: list[MasonryStoryCase]
    walls: list[MasonryBuildingWall]
    governing: MasonryGoverning | None = None
    center: Pair | None = None
    torsional_stiffness: float | None = None


@dataclass(frozen=True)
class MasonryBuilding:
    """Edificio, con sus pisos de abajo arriba."""

    building: str
    stories: list[MasonryStory]
    governing: MasonryGoverning | None = None


@dataclass(frozen=True)
class MasonryEndForces:
    """Cortantes y momentos en los extremos; primero, el que está junto a la diagonal."""

    shears: Pair
    moments: Pair


@dataclass(frozen=True)
class MasonryInfillFrame:
    """Lo que la diagonal hace al marco. seats: longitudes de columna y viga que empuja."""

    force: float
    seats: Pair
    column: MasonryEndForces
    beam: MasonryEndForces


@dataclass(frozen=True)
class MasonryInfill:
    """Diagonal de un relleno: longitud, ancho, contacto con columna y viga, y resistencia."""

    infill: str
    diagonal: float
    width: float
    contact: Pair
    lateral_stiffness: float
    modes: dict[str, float]
    mode: str
    strength: float
    frame: MasonryInfillFrame | None = None
    worst: MasonryWorst | None = None


@dataclass(frozen=True)
class MasonryArch:
    """Arco. pressure: la que resiste, con su factor. thrust: sobre los apoyos, sin él."""

    arch: str
    pressure: float
    thrust: float
    contact: float
    deflection: float
    snaps: bool
    worst: MasonryWorst | None = None


@dataclass(frozen=True)
class MasonryPiece:
    """Parte de un panel que gira sobre un lado."""

    side: Literal["left", "right", "bottom", "top"]
    corners: list[Pair]


@dataclass(frozen=True)
class MasonryPanel:
    """Panel. pressure: la que resiste, con su factor. Las líneas de rotura separan pieces."""

    panel: str
    pressure: float
    pieces: list[MasonryPiece]
    worst: MasonryWorst | None = None


@dataclass(frozen=True)
class MasonrySlenderDemand:
    """Muro esbelto con una demanda. eccentricity, at y stress: los de su forma doblada, None
    sin equilibrio. pressure: la mayor que resiste con su compresión."""

    source: str
    mode: Literal["compression", "pressure"]
    eccentricity: float | None = None
    at: float | None = None
    stress: float | None = None
    pressure: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class MasonrySlenderWall:
    """Muro esbelto, por longitud. compression: la mayor sin presión, con el factor."""

    wall: str
    compression: float
    demands: list[MasonrySlenderDemand]
    worst: MasonryWorst | None = None


@dataclass(frozen=True)
class MasonryCurvePoint:
    """Giro (rad) y desplazamiento, y la parte de los pesos que allí está en equilibrio."""

    turn: float
    displacement: float
    multiplier: float


@dataclass(frozen=True)
class MasonryMechanism:
    """Mecanismo de una fachada. multiplier: parte de los pesos que lo inicia; con cero o menos,
    cae sin sismo. mass_share: parte de los pesos que participa."""

    id: str
    height: float
    multiplier: float
    mass_share: float
    curve: list[MasonryCurvePoint]
    utilization: float | None = None


@dataclass(frozen=True)
class MasonryFacade:
    """Fachada, con sus mecanismos en el orden pedido."""

    facade: str
    mechanisms: list[MasonryMechanism]
    worst: MasonryWorst | None = None


def _worst(found: ResultMasonry_worst | None) -> MasonryWorst | None:
    if found is None:
        return None
    return MasonryWorst(found["from"], found.get("mode"), found.get("utilization"))


def _governing(found: ResultMasonry_governing | None, story: int) -> MasonryGoverning | None:
    if found is None:
        return None
    return MasonryGoverning(found.get("story", story), found["wall"], found["pier"],
                            found["from"], found["mode"], found.get("utilization"))


class Masonry(_View[ResultMasonry_results]):
    """Resultados de masonry, cada lista en el orden pedido."""

    __slots__ = ()

    def _pair(self, values: Sequence[float], quantity: Quantity) -> Pair:
        return self._value(values[0], quantity), self._value(values[1], quantity)

    def _maybe(self, value: float | None, quantity: Quantity) -> float | None:
        return None if value is None else self._value(value, quantity)

    def _modes(self, modes: ResultMasonry_modes) -> dict[str, float]:
        found = {"sliding": modes["sliding"], "diagonal": modes["diagonal"],
                 "toe_crushing": modes.get("toe_crushing"), "rocking": modes.get("rocking"),
                 "flexure": modes.get("flexure")}
        return {name: self._value(v, "force") for name, v in found.items() if v is not None}

    @property
    def piers(self) -> list[MasonryPier]:
        """Muros sueltos."""
        return [MasonryPier(p["pier"], [
            MasonryStrength(d["id"], self._modes(d["modes"]), d["mode"],
                            self._value(d["strength"], "force"),
                            self._maybe(d.get("cracking"), "force"), d.get("utilization"))
            for d in p["demands"]], _worst(p.get("worst"))) for p in self.data.get("piers", [])]

    @property
    def perforated_walls(self) -> list[MasonryPerforatedWall]:
        """Muros con huecos."""
        found = []
        for w in self.data.get("perforated_walls", []):
            sizes = [MasonryPierSize(self._value(p["center"], "length"),
                                     self._value(p["length"], "length"),
                                     self._pair(p["between"], "length")) for p in w["piers"]]
            demands = {d["id"]: [MasonryPierForces(self._value(p["shear"], "force"),
                                                   self._value(p["compression"], "force"),
                                                   self._pair(p["moments"], "moment"))
                                 for p in d["piers"]] for d in w["demands"]}
            found.append(MasonryPerforatedWall(
                w["wall"], self._value(w["stiffness"], "force_per_length"),
                self._value(w["solid_stiffness"], "force_per_length"), sizes, demands))
        return found

    def _pier(self, p: ResultMasonry_building_pier) -> MasonryBuildingPier:
        return MasonryBuildingPier(
            p["from"], self._modes(p["modes"]), p["mode"], self._value(p["strength"], "force"),
            self._maybe(p.get("cracking"), "force"), p.get("utilization"),
            self._value(p["length"], "length"), self._pair(p["between"], "length"),
            self._value(p["shear"], "force"), self._pair(p["compression"], "force"),
            self._pair(p["moments"], "moment"))

    def _wall(self, w: ResultMasonry_building_wall) -> MasonryBuildingWall:
        forces = [MasonryWallForces(
            f["case"], self._value(f["direct"], "force"), self._value(f["torsion"], "force"),
            self._value(f["shear"], "force"), self._value(f["moment"], "moment"),
            self._value(f["moment_above"], "moment"), self._pair(f["compression"], "force"))
            for f in w["forces"]]
        return MasonryBuildingWall(w["wall"], self._value(w["stiffness"], "force_per_length"),
                                   forces, [self._pier(p) for p in w["piers"]])

    def _story(self, s: ResultMasonry_story, index: int) -> MasonryStory:
        cases = []
        for c in s["cases"]:
            moved = c.get("displacement")
            cases.append(MasonryStoryCase(
                c["case"], self._pair(c["force"], "force"),
                self._maybe(c.get("torque"), "moment"),
                None if moved is None else self._pair(moved, "length"), c.get("turn")))
        center = s.get("center")
        return MasonryStory((s["density"][0], s["density"][1]), cases,
                            [self._wall(w) for w in s["walls"]],
                            _governing(s.get("governing"), index),
                            None if center is None else self._pair(center, "length"),
                            self._maybe(s.get("torsional_stiffness"), "moment"))

    @property
    def buildings(self) -> list[MasonryBuilding]:
        """Edificios completos."""
        return [MasonryBuilding(b["building"],
                                [self._story(s, i) for i, s in enumerate(b["stories"])],
                                _governing(b.get("governing"), 0))
                for b in self.data.get("buildings", [])]

    def _ends(self, found: ResultMasonry_end_forces) -> MasonryEndForces:
        return MasonryEndForces(self._pair(found["shears"], "force"),
                                self._pair(found["moments"], "moment"))

    @property
    def infills(self) -> list[MasonryInfill]:
        """Rellenos de marcos."""
        found = []
        for i in self.data.get("infills", []):
            modes = {"compression": i["modes"]["compression"], "corner": i["modes"]["corner"],
                     "sliding": i["modes"].get("sliding"), "diagonal": i["modes"]["diagonal"]}
            push = i.get("frame")
            frame = None if push is None else MasonryInfillFrame(
                self._value(push["force"], "force"), self._pair(push["seats"], "length"),
                self._ends(push["column"]), self._ends(push["beam"]))
            found.append(MasonryInfill(
                i["infill"], self._value(i["diagonal"], "length"),
                self._value(i["width"], "length"), self._pair(i["contact"], "length"),
                self._value(i["lateral_stiffness"], "force_per_length"),
                {name: self._value(v, "force") for name, v in modes.items() if v is not None},
                i["mode"], self._value(i["strength"], "force"), frame, _worst(i.get("worst"))))
        return found

    @property
    def arches(self) -> list[MasonryArch]:
        """Muros que trabajan como arco."""
        return [MasonryArch(a["arch"], self._value(a["pressure"], "stress"),
                            self._value(a["thrust"], "force_per_length"),
                            self._value(a["contact"], "length"),
                            self._value(a["deflection"], "length"), a["snaps"],
                            _worst(a.get("worst"))) for a in self.data.get("arches", [])]

    @property
    def panels(self) -> list[MasonryPanel]:
        """Paneles por líneas de rotura."""
        return [MasonryPanel(p["panel"], self._value(p["pressure"], "stress"),
                             [MasonryPiece(x["side"],
                                           [self._pair(c, "length") for c in x["corners"]])
                              for x in p["pieces"]], _worst(p.get("worst")))
                for p in self.data.get("panels", [])]

    def _slender(self, d: ResultMasonry_slender_demand) -> MasonrySlenderDemand:
        pressure = self._maybe(d.get("pressure"), "stress")
        state = d.get("state")
        if state is None:
            return MasonrySlenderDemand(d["id"], d["mode"], pressure=pressure,
                                        utilization=d.get("utilization"))
        return MasonrySlenderDemand(d["id"], d["mode"],
                                    self._value(state["eccentricity"], "length"),
                                    self._value(state["at"], "length"),
                                    self._value(state["stress"], "stress"), pressure,
                                    d.get("utilization"))

    @property
    def slender_walls(self) -> list[MasonrySlenderWall]:
        """Muros que se doblan entre dos pisos."""
        return [MasonrySlenderWall(w["wall"], self._value(w["compression"], "force_per_length"),
                                   [self._slender(d) for d in w["demands"]],
                                   _worst(w.get("worst")))
                for w in self.data.get("slender_walls", [])]

    def _mechanism(self, m: ResultMasonry_mechanism) -> MasonryMechanism:
        curve = [MasonryCurvePoint(p["turn"], self._value(p["displacement"], "length"),
                                   p["multiplier"]) for p in m.get("curve", [])]
        return MasonryMechanism(m["id"], self._value(m["height"], "length"), m["multiplier"],
                                m["mass_share"], curve, m.get("utilization"))

    @property
    def facades(self) -> list[MasonryFacade]:
        """Fachadas que vuelcan."""
        return [MasonryFacade(f["facade"], [self._mechanism(m) for m in f["mechanisms"]],
                              _worst(f.get("worst"))) for f in self.data.get("facades", [])]


Side = Literal["maximum", "minimum"]


@dataclass(frozen=True)
class MasonrySectionCheck:
    """Una comprobación de una sección en su plano, en el sitio donde es peor.

    demand y strength: fuerzas en axial, sliding y diagonal, y momentos en toe_crushing, rocking
    y flexure. position: x/L, o 0 y 1 en los niveles de un piso. utilization: None si nada
    resiste. compression: con el tirante; negativa si tira."""

    check: str
    source: str
    position: float
    demand: float
    strength: float
    compression: float
    shear: float
    moment: float
    utilization: float | None = None
    side: Side | None = None


@dataclass(frozen=True)
class MasonryLeaning:
    """Muro entre dos forjados que se dobla fuera de su plano, por longitud.

    moments: abajo y arriba. pressure: la que equilibra los cortantes de los dos extremos.
    eccentricity, at y stress: los de su forma doblada, None si no hay equilibrio; entonces
    utilization también es None y el muro cae."""

    source: str
    compression: float
    moments: Pair
    pressure: float
    eccentricity: float | None = None
    at: float | None = None
    stress: float | None = None
    utilization: float | None = None
    side: Side | None = None


@dataclass(frozen=True)
class MasonryLeftOut:
    """Mayores fuerzas que nada compara: momento y cortante fuera del plano, y torsión."""

    moment: float
    shear: float
    torsion: float


@dataclass(frozen=True)
class MasonryCracking:
    """Cortante de un muro y el que agrieta su mampostería con esa compresión, strength, sin factor.

    position: x/L, o 0 y 1 en los niveles de un piso. utilization: None si la tracción no deja
    nada que resista."""

    source: str
    position: float
    compression: float
    shear: float
    strength: float
    utilization: float | None = None
    side: Side | None = None


@dataclass(frozen=True)
class MasonryTieForce:
    """Fuerza de un castillo, en magnitud, y la sección del muro de donde sale.

    strength y utilization: de su sección, None si no la tiene para esa fuerza."""

    source: str
    position: float
    force: float
    strength: float | None = None
    utilization: float | None = None
    side: Side | None = None


@dataclass(frozen=True)
class MasonryTie:
    """Castillo de un muro agrietado, con la mayor de cada fuerza.

    compression: en el extremo donde llega un puntal, con toda su parte vertical, así que es una
    cota superior. shear: empuje de un puntal en uno de sus extremos. tension y compression: None si no ocurren."""

    tie: str
    shear: MasonryTieForce
    tension: MasonryTieForce | None = None
    compression: MasonryTieForce | None = None


@dataclass(frozen=True)
class MasonryBeamForce:
    """Fuerza de una dala; strength y utilization: None si no tiene sección para ella."""

    force: float
    strength: float | None = None
    utilization: float | None = None


@dataclass(frozen=True)
class MasonryTiedPanel:
    """Panel entre dos castillos, en el caso de su mayor cortante.

    strut: compresión de su diagonal. beam_tension y beam_shear: tracción de las dalas de arriba y
    de abajo, y empuje vertical del puntal sobre ellas."""

    ties: tuple[str, str]
    source: str
    position: float
    shear: float
    strut: float
    beam_tension: MasonryBeamForce
    beam_shear: MasonryBeamForce
    side: Side | None = None


@dataclass(frozen=True)
class MasonryConfinement:
    """Castillos y dalas de un muro cuando su mampostería se agrieta.

    state: uncracked, sin fuerzas; diagonal, si algún caso llega al cortante que lo agrieta; lifted,
    si ninguno llega pero alguno tira del muro entero. Las fuerzas sustituyen a las que el análisis
    da a las mismas barras: no se suman."""

    state: Literal["uncracked", "diagonal", "lifted"]
    cracking: MasonryCracking
    ties: list[MasonryTie]
    panels: list[MasonryTiedPanel]


@dataclass(frozen=True)
class MasonryWallCheck:
    """Muro, machón o dintel; un grupo tiene uno por piso. governing: la peor de checks, sin contar
    confinement."""

    wall: str
    checks: list[MasonrySectionCheck]
    story: str | None = None
    governing: MasonrySectionCheck | None = None
    out_of_plane: MasonryLeaning | None = None
    left_out: MasonryLeftOut | None = None
    confinement: MasonryConfinement | None = None


@dataclass(frozen=True)
class MasonryStrutCheck:
    """Barra que hace de diagonal de un relleno, en el caso source donde más se usa.

    stiffness_share: E·A de la barra entre el de la diagonal; 1 si el modelo tiene su rigidez.
    tension: la mayor tracción de la barra, que un relleno no toma."""

    infill: str
    member: int
    width: float
    mode: str
    strength: float
    source: str
    force: float
    utilization: float | None = None
    side: Side | None = None
    stiffness_share: float | None = None
    tension: float | None = None


@dataclass(frozen=True)
class MasonrySharingWall:
    """Muro de un castillo compartido: su piso y su estado, y el id del castillo en él."""

    wall: str
    tie: str
    state: Literal["uncracked", "diagonal", "lifted"]
    story: str | None = None


@dataclass(frozen=True)
class MasonrySharedForce:
    """Fuerza de un castillo de varios muros, en magnitud: la suma de walls y bars.

    walls: lo que pone cada muro, en su orden; 0 si no se agrieta. bars: lo que hace que el axil de
    las barras cuente una vez. seismic: con espectro, la parte del sismo; walls y bars son los que
    actúan con force. strength y utilization: None sin sección."""

    source: str
    position: float
    force: float
    walls: list[float]
    bars: float
    seismic: float | None = None
    strength: float | None = None
    utilization: float | None = None
    side: Side | None = None


@dataclass(frozen=True)
class MasonrySharedCase:
    """MasonrySharedTie en un caso, cada fuerza en su peor sitio. None si no ocurre."""

    source: str
    tension: MasonrySharedForce | None = None
    compression: MasonrySharedForce | None = None


@dataclass(frozen=True)
class MasonrySharedTie:
    """Castillo de varios muros entre dos alturas, ends, en las que empieza o acaba alguno.

    Sustituye a la tracción y la compresión de ese castillo en cada muro; los cortantes siguen en
    cada uno. members: barras del modelo que están en él. tension y compression: None si no ocurren.
    cases: cada caso, con shared_ties_detail, que también da los tramos de un solo muro."""

    tie: str
    ends: tuple[tuple[float, float, float], tuple[float, float, float]]
    walls: list[MasonrySharingWall]
    members: list[int]
    tension: MasonrySharedForce | None = None
    compression: MasonrySharedForce | None = None
    cases: list[MasonrySharedCase] = field(default_factory=list)


class MasonryDesign(_View[ResultMasonry_design_results]):
    """Resultados de Structure.masonry_design, en el orden pedido."""

    __slots__ = ()

    def _maybe(self, value: float | None, quantity: Quantity) -> float | None:
        return None if value is None else self._value(value, quantity)

    def _check(self, c: ResultMasonry_section_check) -> MasonrySectionCheck:
        own: Quantity = "force" if c["check"] in ("axial", "sliding", "diagonal") else "moment"
        return MasonrySectionCheck(
            c["check"], c["from"], c["position"], self._value(c["demand"], own),
            self._value(c["strength"], own), self._value(c["compression"], "force"),
            self._value(c["shear"], "force"), self._value(c["moment"], "moment"),
            c.get("utilization"), c.get("side"))

    def _tie(self, f: ResultMasonry_tie_force) -> MasonryTieForce:
        return MasonryTieForce(
            f["from"], f["position"], self._value(f["force"], "force"),
            self._maybe(f.get("strength"), "force"), f.get("utilization"), f.get("side"))

    def _beam(self, f: ResultMasonry_beam_force) -> MasonryBeamForce:
        return MasonryBeamForce(self._value(f["force"], "force"),
                                self._maybe(f.get("strength"), "force"), f.get("utilization"))

    def _confinement(self, c: ResultMasonry_confinement) -> MasonryConfinement:
        crack = c["cracking"]
        return MasonryConfinement(
            c["state"],
            MasonryCracking(
                crack["from"], crack["position"], self._value(crack["compression"], "force"),
                self._value(crack["shear"], "force"), self._value(crack["strength"], "force"),
                crack.get("utilization"), crack.get("side")),
            [MasonryTie(t["tie"], self._tie(t["shear"]),
                        self._tie(t["tension"]) if "tension" in t else None,
                        self._tie(t["compression"]) if "compression" in t else None)
             for t in c.get("ties", [])],
            [MasonryTiedPanel(
                (p["ties"][0], p["ties"][1]), p["from"], p["position"],
                self._value(p["shear"], "force"), self._value(p["strut"], "force"),
                self._beam(p["beam_tension"]), self._beam(p["beam_shear"]), p.get("side"))
             for p in c.get("panels", [])])

    def _shared(self, f: ResultMasonry_shared_force) -> MasonrySharedForce:
        return MasonrySharedForce(
            f["from"], f["position"], self._value(f["force"], "force"),
            [self._value(own, "force") for own in f["walls"]], self._value(f["bars"], "force"),
            self._maybe(f.get("seismic"), "force"), self._maybe(f.get("strength"), "force"),
            f.get("utilization"), f.get("side"))

    def _point(self, p: list[float]) -> tuple[float, float, float]:
        x, y, z = (self._value(own, "length") for own in p)
        return x, y, z

    def _wall(self, w: ResultMasonry_wall_check) -> MasonryWallCheck:
        governing, across, left = w.get("governing"), w.get("out_of_plane"), w.get("left_out")
        leaning = None
        if across is not None:
            state = across.get("state")
            bottom, top = across["moments"]
            leaning = MasonryLeaning(
                across["from"], self._value(across["compression"], "force_per_length"),
                # Un momento por longitud es una fuerza.
                (self._value(bottom, "force"), self._value(top, "force")),
                self._value(across["pressure"], "stress"),
                None if state is None else self._value(state["eccentricity"], "length"),
                None if state is None else self._value(state["at"], "length"),
                None if state is None else self._value(state["stress"], "stress"),
                across.get("utilization"), across.get("side"))
        return MasonryWallCheck(
            w["wall"], [self._check(c) for c in w["checks"]], w.get("story"),
            None if governing is None else self._check(governing), leaning,
            None if left is None else MasonryLeftOut(
                self._value(left["moment"], "moment"), self._value(left["shear"], "force"),
                self._value(left["torsion"], "moment")),
            self._confinement(w["confinement"]) if "confinement" in w else None)

    @property
    def walls(self) -> list[MasonryWallCheck]:
        """Muros, machones y dinteles."""
        return [self._wall(w) for w in self.data.get("walls", [])]

    def _strut(self, s: ResultMasonry_strut_check) -> MasonryStrutCheck:
        worst = s["worst"]
        return MasonryStrutCheck(
            s["infill"], s["member"], self._value(s["width"], "length"), s["mode"],
            self._value(s["strength"], "force"), worst["from"],
            self._value(worst["force"], "force"), worst.get("utilization"), worst.get("side"),
            s.get("stiffness_share"), self._maybe(s.get("tension"), "force"))

    @property
    def struts(self) -> list[MasonryStrutCheck]:
        """Diagonales de los rellenos, una por barra."""
        return [self._strut(s) for s in self.data.get("struts", [])]

    @property
    def shared_ties(self) -> list[MasonrySharedTie]:
        return [MasonrySharedTie(
            t["tie"], (self._point(t["ends"][0]), self._point(t["ends"][1])),
            [MasonrySharingWall(w["wall"], w["tie"], w["state"], w.get("story"))
             for w in t["walls"]],
            list(t.get("members", [])),
            self._shared(t["tension"]) if "tension" in t else None,
            self._shared(t["compression"]) if "compression" in t else None,
            [MasonrySharedCase(
                c["from"], self._shared(c["tension"]) if "tension" in c else None,
                self._shared(c["compression"]) if "compression" in c else None)
             for c in t.get("cases", [])])
            for t in self.data.get("shared_ties", [])]
