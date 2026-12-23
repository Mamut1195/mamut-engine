"""Bielas y tirantes: muros bajos, vigas de acople cortas, vigas de gran canto y ménsulas.

La pieza se modela como una celosía plana: bielas de hormigón, que solo empujan, y tirantes de
acero. Su resistencia es la mayor carga con fuerzas en equilibrio que no superan ninguna barra.
Es segura si las barras son dúctiles, no necesita rigideces y suma varios caminos de carga. La
celosía y la resistencia de cada barra las da quien llama. No convierte unidades: use las de una
misma fila de units.

    from mamut_engine import struts
    # Muro de 4 por 3 m empujado arriba: una biela y el tirante del borde.
    wall = struts.Truss(
        nodes={"a": (0, 0), "b": (4, 0), "c": (0, 3)},
        bars={"edge": struts.tie("a", "c", 300e3), "strut": struts.strut("b", "c", 2e6)},
        supports={"a": (True, True), "b": (True, True)},
    )
    wall.strength({"c": (100e3, 0)}).factor  # 4.0

Con concrete, la resistencia de las bielas sale de su ancho y se comprueban los nudos. grid
propone la celosía de una pieza rectangular.
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable, Mapping

from . import _native
from .facade import _call

Force = tuple[float, float]


@dataclass(frozen=True)
class Bar:
    """Barra entre dos nudos, con su resistencia a compresión y a tracción, positivas.

    compression None es la que da el hormigón de la celosía según el ancho de la barra."""

    start: str
    end: str
    compression: float | None
    tension: float


def strut(start: str, end: str, strength: float | None = None) -> Bar:
    """Biela: solo empuja. Sin strength, resiste lo que dé el hormigón de la celosía."""
    return Bar(start, end, strength, 0.0)


def tie(start: str, end: str, strength: float) -> Bar:
    """Tirante: solo tira."""
    return Bar(start, end, 0.0, strength)


@dataclass(frozen=True)
class Zone:
    """Rectángulo de hormigón de un nudo. size: lados en x y en y. stress: la tensión que
    resisten sus caras, que depende de cuántos tirantes ancla."""

    size: tuple[float, float]
    stress: float


@dataclass(frozen=True)
class Concrete:
    """Hormigón que contiene la celosía. faces: y menor y mayor de la pieza. zones: una por nudo.

    Los nudos no pueden solaparse ni salir de la pieza. Lo que empuja sobre cada cara de un nudo
    no supera su área por su tensión, y dos bielas que se cruzan comparten el hormigón."""

    thickness: float
    strut_stress: float
    faces: tuple[float, float]
    zones: Mapping[str, Zone]


@dataclass(frozen=True)
class Strength:
    """Mayor carga que resiste la celosía.

    factor: veces la carga, además de las fijas; 0 si ninguna fuerza la equilibra. forces: la de
    cada barra con esa carga, tracción positiva; puede haber otro reparto igual de válido.
    reactions: fuerza del apoyo sobre cada nudo apoyado. faces: parte de la resistencia que usa
    la cara más cargada de cada nudo; vacío sin concrete."""

    factor: float
    forces: dict[str, float]
    reactions: dict[str, Force]
    faces: dict[str, float]


@dataclass(frozen=True)
class Truss:
    """Celosía plana. supports dice si cada nudo apoyado está sujeto en x y en y."""

    nodes: Mapping[str, tuple[float, float]]
    bars: Mapping[str, Bar]
    supports: Mapping[str, tuple[bool, bool]]
    concrete: Concrete | None = None

    def strength(self, load: Mapping[str, Force],
                 fixed: Mapping[str, Force] | None = None) -> Strength | None:
        """Mayor factor de load, junto con las cargas fijas, como la gravedad en un sismo.

        None si no resiste ni las fijas. Para el sentido contrario, cambie el signo de load."""
        places = {name: i for i, name in enumerate(self.nodes)}

        def place(name: str) -> int:
            if name not in places:
                raise ValueError(f"El nudo {name!r} no está en la celosía.")
            return places[name]

        def forces(values: Mapping[str, Force]) -> list[tuple[int, list[float]]]:
            return [(place(name), [float(v) for v in force]) for name, force in values.items()]

        points = [[float(v) for v in point] for point in self.nodes.values()]
        bars = [([place(b.start), place(b.end)], b) for b in self.bars.values()]
        struts = [ends for ends, b in bars if b.compression is None]
        concrete, given = None, iter(list[float]())
        if self.concrete is not None:
            c = self.concrete
            if set(c.zones) != set(self.nodes):
                raise ValueError("concrete.zones necesita una zona por nudo.")
            zones = [c.zones[name] for name in self.nodes]
            concrete = (c.thickness, c.strut_stress, [float(v) for v in c.faces],
                        [([float(v) for v in z.size], z.stress) for z in zones])
            strengths: list[float] = _call(_native.truss_struts, concrete, points, struts)
            given = iter(strengths)
        elif struts:
            raise ValueError("Una biela sin resistencia necesita concrete.")
        truss = (
            points,
            [(ends, next(given) if b.compression is None else b.compression, b.tension)
             for ends, b in bars],
            [(place(name), list(held)) for name, held in self.supports.items()],
        )
        found = _call(_native.truss_strength, truss, forces(fixed or {}), forces(load),
                      concrete)
        if found is None:
            return None
        factor, carried, reactions, faces = found
        return Strength(factor, dict(zip(self.bars, carried)),
                        {name: (reactions[place(name)][0], reactions[place(name)][1])
                         for name in self.supports},
                        {} if concrete is None else dict(zip(self.nodes, faces)))


def grid(planes: Iterable[float], *, faces: tuple[float, float], node: tuple[float, float],
         thickness: float, strut_stress: float, node_stress: float, edge: float, floor: float,
         web: float = 0.0, columns: int | None = None) -> Truss:
    """Propone la celosía de una pieza rectangular apoyada en x = 0.

    planes: distancia de cada plano de carga al apoyo. node: lados de cada nudo en x y en y; los
    de fuera tocan faces. edge, floor y web: resistencia a tracción de los tirantes de borde, de
    cada plano y de las columnas interiores. columns: cuántas columnas de nudos; sin él, las que
    acercan las bielas a 45°. Hay bielas en los dos sentidos y la resistencia usa las que ayudan.
    Los nudos se llaman node{columna}.{plano}, desde 0; el plano 0 es el apoyo."""
    nodes, count, bars = _call(_native.truss_grid, [float(p) for p in planes],
                               [float(v) for v in faces], [float(v) for v in node], columns)
    names = [name for name, _ in nodes]
    ties = {"edge": edge, "floor": floor, "web": web}
    zone = Zone((float(node[0]), float(node[1])), node_stress)
    return Truss(
        nodes={name: (point[0], point[1]) for name, point in nodes},
        bars={name: Bar(names[ends[0]], names[ends[1]], None, ties.get(part, 0.0))
              for name, part, ends in bars},
        supports={name: (True, True) for name in names[:count]},
        concrete=Concrete(thickness, strut_stress, faces, {name: zone for name in names}))


def strut_width(*, bearing: float, tie_height: float, angle: float) -> float:
    """Ancho de una biela en un nudo con apoyo y tirante perpendiculares.

    bearing: largo del apoyo en la dirección del tirante. tie_height: alto del hormigón que
    abraza el tirante. angle: entre la biela y el tirante, en radianes."""
    return _call(_native.truss_strut_width, bearing, tie_height, angle)
