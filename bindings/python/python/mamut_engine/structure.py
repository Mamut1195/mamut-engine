"""Modelos escritos con funciones. Arma engine-input/1 y delega el cálculo en run.

Los nombres y el documento son los de engine_api::Structure; test_structure.py exige
la misma huella que la prueba de Rust.
"""
from __future__ import annotations

from copy import deepcopy
from dataclasses import dataclass, replace
from operator import index
import sys
from typing import Any, Iterable, Literal, Mapping, Sequence, Union, cast
import warnings

from ._areas import MODULES
from .facade import CancelToken, Model, Results, _execute_own
from .types import (
    InputConcrete_design, InputConnection_design, InputDof, InputFoundations, InputMasonry_design, InputPushover_pattern, InputStaged_combination, InputStaged_material,
    InputStaged_shortening, InputSteel_design, InputSteel_shape, ModelDocument,
)
from .units import Quantity, UnitSystem, UnitsWarning, Value, units_of

# Métodos con números en unidades y el atajo que los convierte.
_SHORTCUTS = {"raft": "raft", "responseSpectrum": "response_spectrum", "pushover": "pushover",
              "movingLoads": "moving_loads"}
_ALL = ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz")
_PLANE = ("Ux", "Uy", "Rz")

_SCALE_WARNINGS = ("API-W-INPUT-SCALE", "API-W-LARGE-DISPLACEMENT")

Vector = Sequence[float]
Values = Sequence[Value]
Force = Literal["N", "Vy", "Vz", "T", "My", "Mz"]
# Puntos (f, valor), con f en Hz.
Curve = Iterable[Sequence[float]]
# Un valor, uno por modo, o los campos de Rayleigh.
Damping = Union[float, Sequence[float], Mapping[str, Any]]
# (id, nudos, dirección, coeficiente[, exponente de la velocidad])
Damper = Union[tuple[str, Sequence[int], Vector, Value],
               tuple[str, Sequence[int], Vector, float, float]]
# (caso, puntos (t, valor)[, factor[, retraso]])
TimeForce = Union[tuple[str, Sequence[Sequence[float]]],
                  tuple[str, Sequence[Sequence[float]], float],
                  tuple[str, Sequence[Sequence[float]], float, float]]


def _vector(values: Vector) -> list[float]:
    """Dos o tres componentes; la que falta es cero."""
    result = [float(v) for v in values]
    return result + [0.0] * (3 - len(result))


def _ids(nodes: Iterable[int]) -> list[int]:
    """Enteros propios; admite los de NumPy."""
    return [index(node) for node in nodes]


def _term(case: str | tuple[str, float]) -> dict[str, Any]:
    name, factor = (case, 1.0) if isinstance(case, str) else case
    return {"case": name, "factor": float(factor)}


def _amplification(rule: tuple[float, float]) -> dict[str, float]:
    limit, maximum = rule
    return {"limit": float(limit), "maximum": float(maximum)}


def _points(points: Iterable[Sequence[float]], factor: float = 1.0) -> list[list[float]]:
    return [[float(x), float(y) * factor] for x, y in points]


@dataclass(frozen=True)
class PushoverDemand:
    """Sismo cuyo desplazamiento se busca en la curva de pushover.

    spectrum son puntos (periodo en s, aceleración) del espectro elástico, con damping. Se da
    corner_period, el fin de la aceleración constante, para el método N2 de Fajfar; o
    coefficients = (periodos, R, valores), con una fila por periodo y un coeficiente por cada
    R, la fuerza elástica entre la de fluencia. secant: sin él, la curva bilineal es
    horizontal tras fluir; con él, endurece o ablanda, y su primera recta corta la curva en
    esa parte de la fuerza de fluencia. iterate ajusta la curva hasta el desplazamiento
    hallado en vez de hasta el final. control_ratio: desplazamiento de control entre el del
    oscilador; si falta, el factor de participación."""

    direction: Vector
    spectrum: Sequence[tuple[float, Value]]
    damping: float
    corner_period: float | None = None
    coefficients: tuple[Sequence[float], Sequence[float], Sequence[Sequence[float]]] | None = None
    secant: float | None = None
    iterate: bool = True
    control_ratio: float | None = None


class Structure:
    """Estructura en el plano X-Y (dim=2) o en el espacio (dim=3), con Z arriba.

    units fija las unidades de los números que recibe y de los resultados:

        sistema   fuerza  longitud  tensión  masa        densidad
        "SI"      N       m         Pa       kg          kg/m³
        "kN-m"    kN      m         kPa      t           t/m³
        "N-mm"    N       mm        MPa      t           t/mm³
        "tonf-m"  tonf    m         tonf/m²  tonf·s²/m   tonf·s²/m⁴
        "kip-in"  kip     in        ksi      kip·s²/in   kip·s²/in⁴

    Las demás magnitudes salen de estas; units.table(sistema) las da todas. El tiempo va
    en s, los ángulos en rad y los cambios de temperatura en K. Cualquier valor admite
    también su propia unidad, como E="200 GPa"; una de otra magnitud lanza
    InvalidInputError. El motor calcula siempre en SI.

    Cada nudo recibe los GDL que usan sus elementos: con solo cerchas, no gira. Los
    defectos del modelo los comunica el análisis, no estas funciones.

        s = Structure(dim=2, units="kN-m")
        s.node(1, (0, 0))
        s.node(2, (4, 0))
        s.material("steel", E="200 GPa")
        s.section("beam", A=0.01, I="8000 cm4")
        s.member(1, (1, 2), "beam", "steel")
        s.fixed(1)
        s.node_load("Q", 2, fy=-12)
        s.static_linear().case("Q").node(2).uy  # -0.016 m
    """

    def __init__(self, dim: int = 3, *, units: UnitSystem = "SI") -> None:
        if dim not in (2, 3):
            raise ValueError("dim debe ser 2 o 3")
        self.dim = dim
        self._units = units_of(units)
        self._si = self._units.to_si
        self._dofs = _ALL if dim == 3 else _PLANE
        self._translations = _ALL[:dim]
        self._nodes: list[tuple[int, list[float]]] = []
        self._active: dict[int, set[str]] = {}
        self._members: list[dict[str, Any]] = []
        self._sections: list[dict[str, Any]] = []
        self._laws: list[dict[str, Any]] = []
        self._supports: list[tuple[int, str | tuple[str, ...]]] = []
        self._masses: list[dict[str, Any]] = []
        self._prescribed: list[dict[str, Any]] = []
        self._diaphragms: list[dict[str, Any]] = []
        self._rigid_links: list[dict[str, Any]] = []
        self._base_springs: list[dict[str, Any]] = []
        self._edge_moments: list[dict[str, Any]] = []
        self._springs: list[dict[str, Any]] = []
        self._shells: list[dict[str, Any]] = []
        self._stories: list[dict[str, Any]] = []
        self._groups: list[dict[str, Any]] = []
        self._strips: list[dict[str, Any]] = []
        self._struts: list[dict[str, Any]] = []
        self._shell_beds: list[dict[str, Any]] = []
        self._member_beds: list[dict[str, Any]] = []
        self._shell_materials: list[dict[str, Any]] = []
        self._shell_sections: list[dict[str, Any]] = []
        self._hinges: list[dict[str, Any]] = []
        self._isolators: list[dict[str, Any]] = []
        self._cases: dict[str, dict[str, Any]] = {}
        self._combinations: list[dict[str, Any]] = []
        self._mass_source: dict[str, Any] | None = None
        self._concrete_design: dict[str, Any] | None = None
        self._steel_design: dict[str, Any] | None = None
        self._connection_design: dict[str, Any] | None = None
        self._masonry_design: dict[str, Any] | None = None
        self._load_envelopes: list[dict[str, Any]] = []
        self._foundations: dict[str, Any] | None = None
        self._allow_experimental = False

    def _activate(self, nodes: Iterable[int], dofs: Iterable[str]) -> list[int]:
        ids, names = _ids(nodes), tuple(dofs)
        for node in ids:
            self._active.setdefault(node, set()).update(names)
        return ids

    @property
    def units(self) -> UnitSystem:
        """Sistema de unidades de los números y de los resultados."""
        return self._units.system

    def _values(self, values: Values, quantity: Quantity) -> list[float]:
        return _vector([self._si(v, quantity) for v in values])

    def _pair(self, values: Values, quantity: Quantity) -> list[float]:
        first, second = values
        return [self._si(first, quantity), self._si(second, quantity)]

    def _components(self, values: Values, first: Quantity,
                    last: Quantity) -> list[dict[str, Any]]:
        converted = [self._si(v, first if i < 3 else last) for i, v in enumerate(values)]
        return [{"dof": dof, "value": v} for dof, v in zip(_ALL, converted) if v != 0]

    def node(self, id: int, coordinates: Values) -> None:
        """Añade un nudo."""
        self._nodes.append((index(id), self._values(coordinates, "length")))

    def material(self, name: str, *, E: Value, G: Value | None = None,
                 rho: Value = 0.0) -> None:
        """Material elástico; rho es masa por volumen. Pórticos en 3D y láminas usan G."""
        values = [("E", self._si(E, "stress"))]
        if G is not None:
            values.append(("G", self._si(G, "stress")))
        values.append(("rho", self._si(rho, "density")))
        self._laws.append({"name": name, "parameters": [
            {"name": key, "value": value} for key, value in values]})

    def _nonlinear(self, name: str, kind: str, **values: float) -> None:
        self._laws.append({"name": name, "kind": kind, "parameters": [
            {"name": key, "value": value} for key, value in values.items()]})

    def concrete(self, name: str, *, fc: Value, ec0: float, fcu: Value, ecu: float) -> None:
        """Hormigón para fibras, sin resistencia a tracción.

        Sube en parábola hasta fc con la deformación ec0 y baja en recta hasta fcu en ecu. Las
        cuatro son magnitudes positivas."""
        self._nonlinear(name, "concrete.parabolic", fc=self._si(fc, "stress"), ec0=float(ec0),
                        fcu=self._si(fcu, "stress"), ecu=float(ecu))

    def steel(self, name: str, *, E: Value, fy: Value, b: float) -> None:
        """Acero para fibras; b es la rigidez después de fluir, dividida por E."""
        self._nonlinear(name, "steel.bilinear_kinematic", E=self._si(E, "stress"),
                        fy=self._si(fy, "stress"), b=float(b))

    def fiber_section(self, name: str, *,
                      patches: Iterable[tuple[str, Values, Values, int | tuple[int, int]]] = (),
                      polygons: Iterable[Sequence[Any]] = (),
                      circles: Iterable[Sequence[Any]] = (),
                      bars: Iterable[Sequence[Any]] = (),
                      torsion: float | None = None,
                      crushing_length: Value | None = None,
                      density: Value | None = None, law_strains: bool = False) -> None:
        """Sección de fibras para fiber_member, con y y z locales medidas desde el eje.

        Las franjas son un número, según y, o (según y, según z); en el espacio hacen falta
        varias en cada dirección.

        patches: (material, (y menor, y mayor), (z menor, z mayor), franjas), rectángulos.
        polygons: (material, vértices (y, z), franjas) y si acaso una lista de huecos.
        circles: (material, centro (y, z), radio, anillos, sectores) y si acaso el radio
        interior. bars: (material, área, y) y si acaso z, la armadura; no descuentan el
        hormigón que ocupan. Los materiales son de concrete, steel o material.

        torsion: GJ elástico, fuerza por longitud al cuadrado; obligatorio en el espacio.
        crushing_length: longitud de barra en la que el hormigón se aplasta con las
        deformaciones de su ley; por defecto, el canto, y en el espacio el lado menor. De ella
        depende la resistencia después del máximo, y no de en cuántas barras se divida la
        columna. density: la de toda el área menos bars, para self_weight. law_strains: los
        resultados dan también law_min y law_max, las deformaciones en las leyes escritas."""
        def strips(count: int | tuple[int, int]) -> dict[str, int]:
            if isinstance(count, tuple):
                return {"strips": index(count[0]), "strips_z": index(count[1])}
            return {"strips": index(count)}

        def path(points: Iterable[Values]) -> list[list[float]]:
            return [self._pair(point, "length") for point in points]

        fibers: dict[str, Any] = {
            "patches": [{"law": material, "y": self._pair(y, "length"),
                         "z": self._pair(z, "length"), **strips(count)}
                        for material, y, z, count in patches],
            "bars": [{"law": material, "area": self._si(area, "area"),
                      "y": self._si(y, "length"),
                      **({"z": self._si(z[0], "length")} if z else {})}
                     for material, area, y, *z in bars]}
        found = [{"law": material, "points": path(points), **strips(count),
                  **({"holes": [path(hole) for hole in holes[0]]} if holes else {})}
                 for material, points, count, *holes in polygons]
        if found:
            fibers["polygons"] = found
        found = [{"law": material, "center": self._pair(center, "length"),
                  "radius": self._si(radius, "length"), "rings": index(rings),
                  "sectors": index(sectors),
                  **({"inner_radius": self._si(inner[0], "length")} if inner else {})}
                 for material, center, radius, rings, sectors, *inner in circles]
        if found:
            fibers["circles"] = found
        if torsion is not None:
            fibers["torsion"] = self._si(self._si(float(torsion), "length"), "moment")
        if crushing_length is not None:
            fibers["crushing_length"] = self._si(crushing_length, "length")
        if density is not None:
            fibers["density"] = self._si(density, "density")
        if law_strains:
            fibers["law_strains"] = True
        self._sections.append({"id": name, "properties": [], "fibers": fibers})

    def fiber_member(self, id: int, nodes: Sequence[int], section: str, *,
                     orientation: Vector | None = None,
                     offset_i: Values | None = None, offset_j: Values | None = None,
                     hinge_i: str | None = None, hinge_j: str | None = None) -> None:
        """Viga o columna que puede agrietarse y fluir en cualquier punto.

        La usan pushover, nonlinearStatic y time_history con nonlinear. orientation, los
        brazos y las rótulas son los de member."""
        self.member(id, nodes, section, "", orientation=orientation, offset_i=offset_i,
                    offset_j=offset_j, hinge_i=hinge_i, hinge_j=hinge_j)
        self._members[-1]["element"] = f"frame{self.dim}d.fiber"

    def hinge(self, id: str, capacity: Iterable[tuple[Value, Values, Values]], *,
              exponent: float, curve_y: Curve, curve_z: Curve, repeated: float) -> None:
        """Rótula plástica P-My-Mz para hinge_i y hinge_j de member.

        capacity: (axil, (My negativo, My positivo), (Mz negativo, Mz positivo)), en orden de
        axil y con los momentos como magnitudes; recta entre puntos. exponent, mayor que 1, es
        el de la superficie que une los dos momentos: 2 es una elipse. curve_y y curve_z:
        (rotación plástica, parte de la capacidad), desde rotación 0. repeated: parte del giro
        repetido que también gasta la curva, de 0, que sigue la envolvente, a 1."""
        self._hinges.append({
            "id": id, "exponent": float(exponent), "repeated": float(repeated),
            "curve_y": _points(curve_y), "curve_z": _points(curve_z),
            "capacity": [{"axial": self._si(axial, "force"),
                          "about_y": self._pair(y, "moment"),
                          "about_z": self._pair(z, "moment")}
                         for axial, y, z in capacity]})

    def section(self, name: str, *, A: Value, I: Value | None = None,
                J: Value | None = None, Iy: Value | None = None, Iz: Value | None = None,
                Asy: Value | None = None, Asz: Value | None = None, Iw: Value | None = None,
                ys: Value | None = None, zs: Value | None = None,
                beta_y: Value | None = None, beta_z: Value | None = None) -> None:
        """Sección: A en cerchas; A e I en 2D; A, J, Iy e Iz en 3D.

        Asy y Asz, opcionales, son áreas de cortante. También son opcionales, en 3D: la
        constante de alabeo Iw, el centro de cortante ys y zs desde el centroide, y las
        asimetrías beta_y = ∫y(y²+z²)dA/Iz − 2ys y beta_z = ∫z(y²+z²)dA/Iy − 2zs, en los ejes
        locales, que son los principales. profile_section los calcula."""
        self._sections.append({"id": name, "properties": self._properties(
            A=A, I=I, J=J, Iy=Iy, Iz=Iz, Asy=Asy, Asz=Asz, Iw=Iw, ys=ys, zs=zs, beta_y=beta_y,
            beta_z=beta_z)})

    def profile_section(self, name: str, shape: InputSteel_shape, *, A: Value | None = None,
                        J: Value | None = None, Iy: Value | None = None,
                        Iz: Value | None = None, Iw: Value | None = None,
                        Asy: Value | None = None, Asz: Value | None = None) -> None:
        """Sección de un perfil de acero para vigas y columnas en 3D, con su alabeo y su centro
        de cortante.

        shape es un steel_shape del esquema, con sus medidas en las unidades de la estructura:
        {"kind": "i_section", "height": 0.3, "flange_width": 0.15, "flange_thickness": 0.0107,
        "web_thickness": 0.0071}. Su altura va en y local. Los demás valores, como los de una
        tabla, reemplazan a los suyos."""
        self._sections.append({
            "id": name, "profile": self._lengths(shape),
            "properties": self._properties(A=A, J=J, Iy=Iy, Iz=Iz, Iw=Iw, Asy=Asy, Asz=Asz)})

    def _properties(self, **values: Value | None) -> list[dict[str, Any]]:
        kinds: dict[str, Quantity] = {"Iw": "warping", "ys": "length", "zs": "length",
                                      "beta_y": "length", "beta_z": "length"}
        return [{"name": key, "value": self._si(
                    value, kinds.get(key, "area" if key[0] == "A" else "inertia"))}
                for key, value in values.items() if value is not None]

    def _lengths(self, value: Any, key: str = "") -> Any:
        """El mismo valor con todos sus números, que son longitudes, en SI."""
        if isinstance(value, Mapping):
            return {name: self._lengths(item, name) for name, item in value.items()}
        if key in ("kind", "closed"):
            return value
        if isinstance(value, (str, int, float)):
            return self._si(value, "length")
        return [self._lengths(item) for item in value]

    def member(self, id: int, nodes: Sequence[int], section: str, material: str, *,
               orientation: Vector | None = None,
               release_i: Sequence[bool] | None = None,
               release_j: Sequence[bool] | None = None,
               spring_i: Mapping[Literal["t", "my", "mz"], Value] | None = None,
               spring_j: Mapping[Literal["t", "my", "mz"], Value] | None = None,
               offset_i: Values | None = None, offset_j: Values | None = None,
               hinge_i: str | None = None, hinge_j: str | None = None,
               load_point: Values | None = None,
               winkler: Values | None = None) -> None:
        """Añade una viga o columna.

        orientation: referencia global de z local; por defecto +Z, o +X si es vertical.
        release_i, release_j: momentos [T, My, Mz] liberados; en 2D solo cuenta Mz.
        spring_i, spring_j: rigidez de la unión en cada eje local, momento por rad, como
        {"mz": 4e7}; sin ella es rígida.
        offset_i, offset_j: brazos rígidos, vectores globales.
        hinge_i, hinge_j: rótulas plásticas de hinge(); solo en 3D, para pushover,
        nonlinearStatic y time_history con nonlinear.
        load_point: punto (y, z), desde el centroide y en ejes locales, donde actúan sus cargas
        de vano, como el ala bajo una losa; solo en 3D. El peso propio sigue en el centroide.
        winkler: suelo elástico a lo largo de la barra, que empuja y tira: (ky, kz) en sus ejes
        locales, o (k,) en 2D, en fuerza por longitud y por desplazamiento, como el módulo de
        balasto por el ancho. member_bed da lo que hace ese suelo."""
        member: dict[str, Any] = {"id": index(id), "section": section, "law": material,
                                  "nodes": self._activate(nodes, self._dofs)}
        for key, release in (("release_i", release_i), ("release_j", release_j)):
            if release is not None:
                member[key] = ([bool(r) for r in release] if self.dim == 3
                               else bool(release[2]))
        if orientation is not None:
            member["orientation"] = _vector(orientation)
        for key, springs in (("spring_i", spring_i), ("spring_j", spring_j)):
            if springs is not None:
                member[key] = {axis: self._si(k, "moment") for axis, k in springs.items()}
        for key, arm in (("offset_i", offset_i), ("offset_j", offset_j)):
            if arm is not None:
                member[key] = self._values(arm, "length")
        for key, hinge in (("hinge_i", hinge_i), ("hinge_j", hinge_j)):
            if hinge is not None:
                member[key] = hinge
        if load_point is not None:
            member["load_point"] = self._pair(load_point, "length")
        if winkler is not None:
            names = ("k",) if self.dim == 2 else ("ky", "kz")
            member["element"] = f"frame{self.dim}d.winkler"
            stiffnesses = [self._si(k, "stress") for k in winkler]
            member["winkler"] = dict(zip(names, stiffnesses, strict=True))
        self._members.append(member)

    def truss(self, id: int, nodes: Sequence[int], section: str, material: str) -> None:
        """Añade una barra que solo trabaja a axil."""
        self._members.append({"id": index(id), "section": section, "law": material,
                              "nodes": self._activate(nodes, self._translations),
                              "element": f"truss{self.dim}d.linear"})

    def shell(self, id: int, nodes: Sequence[int], thickness: Value, material: str, *,
              axis: Vector | None = None) -> None:
        """Añade un elemento de muro o losa, con sus tres o cuatro nudos en orden alrededor.

        axis: dirección global de x local; sin ella la dan los lados."""
        shell: dict[str, Any] = {"id": index(id), "nodes": self._activate(nodes, _ALL),
                                 "thickness": self._si(thickness, "length"), "law": material}
        if axis is not None:
            shell["axis"] = _vector(axis)
        self._shells.append(shell)

    def section_shell(self, id: int, nodes: Sequence[int], section: str, *,
                      axis: Vector | None = None) -> None:
        """Añade un elemento de muro o losa con una sección en vez de espesor y material.

        axis hace falta si la sección no es igual en todas las direcciones."""
        shell: dict[str, Any] = {"id": index(id), "nodes": self._activate(nodes, _ALL),
                                 "section": section}
        if axis is not None:
            shell["axis"] = _vector(axis)
        self._shells.append(shell)

    def shell_material(self, id: str, modulus: Value, *, modulus_across: Value | None = None,
                       poisson: float = 0.0, shear_modulus: Value | None = None,
                       transverse_shear: Values | None = None, density: Value = 0.0,
                       expansion: Sequence[float] | None = None) -> None:
        """Material para capas, nervios y chapas. Isótropo sin modulus_across.

        Con él hacen falta shear_modulus y transverse_shear, (G13, G23); G23 es el cortante de
        rodadura de la madera. expansion: dilatación en 1 y 2, 1/K."""
        material: dict[str, Any] = {"id": id, "modulus": self._si(modulus, "stress"),
                                    "poisson": float(poisson),
                                    "density": self._si(density, "density")}
        for key, value in (("modulus_across", modulus_across), ("shear_modulus", shear_modulus)):
            if value is not None:
                material[key] = self._si(value, "stress")
        if transverse_shear is not None:
            material["transverse_shear"] = [self._si(v, "stress") for v in transverse_shear]
        if expansion is not None:
            material["expansion"] = [float(v) for v in expansion]
        self._shell_materials.append(material)

    def layered_section(self, id: str, layers: Iterable[tuple[str, Value, float]], *,
                        bottom: Value | None = None) -> None:
        """Sección por capas (material, espesor, ángulo en rad), de la cara -z a la +z.

        bottom: altura de la cara -z sobre los nudos; sin ella, la sección va centrada."""
        section: dict[str, Any] = {"id": id, "layers": [self._layer(layer) for layer in layers]}
        if bottom is not None:
            section["bottom"] = self._si(bottom, "length")
        self._shell_sections.append(section)

    def _layer(self, layer: tuple[str, Value, float]) -> dict[str, Any]:
        material, thickness, angle = layer
        return {"material": material, "thickness": self._si(thickness, "length"),
                "angle": float(angle)}

    def ribbed_section(self, id: str, slab: tuple[str, Value, float], *,
                       ribs_x: tuple[str, Value, Value, Value] | None = None,
                       ribs_y: tuple[str, Value, Value, Value] | None = None,
                       deck: tuple[str, float, float, float] | None = None,
                       middle: Value = 0.0, ribs_above: bool = False) -> None:
        """Losa maciza con nervios, chapa o las dos cosas.

        slab: (material, espesor, ángulo). ribs_x y ribs_y, según x e y locales: (material, ancho,
        canto desde la cara de la losa, separación). deck ayuda según x: (material, área por
        ancho, inercia por ancho, distancia de la cara a su centroide). middle: altura del
        centro de la losa sobre los nudos."""
        ribbed: dict[str, Any] = {"slab": self._layer(slab), "ribs_above": ribs_above,
                                  "middle": self._si(middle, "length")}
        for key, ribs in (("ribs_x", ribs_x), ("ribs_y", ribs_y)):
            if ribs is not None:
                material, width, depth, spacing = ribs
                ribbed[key] = {"material": material, "width": self._si(width, "length"),
                               "depth": self._si(depth, "length"),
                               "spacing": self._si(spacing, "length")}
        if deck is not None:
            material, area, inertia, depth = deck
            meter = self._si(1.0, "length")
            ribbed["deck"] = {"material": material, "area": self._si(area, "length"),
                              "inertia": inertia * meter * meter * meter,
                              "depth": self._si(depth, "length")}
        self._shell_sections.append({"id": id, "ribbed": ribbed})

    def reinforced_section(self, id: str, *, thickness: Value, strips: int, fc: Value,
                           ec0: float, fcu: Value, ecu: float, ft: Value = 0.0,
                           fracture_energy: Value = 0.0, density: Value = 0.0,
                           crushing_length: Value | None = None,
                           bars: Iterable[tuple[str, Value, Value, float]] = ()) -> None:
        """Muro o losa de hormigón que se fisura y se aplasta, con capas de barras que fluyen;
        para pushover y nonlinearStatic, en láminas de cuatro nudos.

        strips divide el espesor: unas diez en una losa. fc, ec0, fcu y ecu son los de concrete;
        crushing_length, la longitud que se aplasta con ecu, por defecto el espesor. ft y
        fracture_energy (fuerza por longitud) son los de la fisura. bars: (material de steel(),
        área por ancho, altura sobre los nudos, ángulo desde x local en rad). strains de cada
        lámina tiene las deformaciones."""
        found: dict[str, Any] = {
            "thickness": self._si(thickness, "length"), "strips": index(strips),
            "concrete": {"fc": self._si(fc, "stress"), "ec0": float(ec0),
                         "fcu": self._si(fcu, "stress"), "ecu": float(ecu),
                         "ft": self._si(ft, "stress"),
                         "fracture_energy": self._si(fracture_energy, "force_per_length"),
                         "density": self._si(density, "density")},
            "bars": [{"law": law, "area": self._si(area, "length"), "z": self._si(z, "length"),
                      "angle": float(angle)} for law, area, z, angle in bars]}
        if crushing_length is not None:
            found["crushing_length"] = self._si(crushing_length, "length")
        self._shell_sections.append({"id": id, "reinforced": found})

    def stiffness_section(self, id: str, *, thickness: Value, membrane: Sequence[Values],
                          bending: Sequence[Values], shear: Sequence[Values],
                          coupling: Sequence[Values] | None = None,
                          mass_per_area: float = 0.0, expansion: float | None = None) -> None:
        """Sección por sus matrices, en ejes locales: membrana A y cortante, fuerza por
        longitud; flexión D, momento; acoplamiento B, fuerza. mass_per_area: densidad por
        longitud, como t/m² en kN-m."""
        def matrix(rows: Sequence[Values], quantity: Quantity) -> list[list[float]]:
            return [[self._si(v, quantity) for v in row] for row in rows]
        stiffness: dict[str, Any] = {
            "thickness": self._si(thickness, "length"),
            "membrane": matrix(membrane, "force_per_length"),
            "bending": matrix(bending, "moment"), "shear": matrix(shear, "force_per_length"),
            "mass_per_area": self._si(float(mass_per_area), "density") * self._si(1.0, "length")}
        if coupling is not None:
            stiffness["coupling"] = matrix(coupling, "force")
        if expansion is not None:
            stiffness["expansion"] = float(expansion)
        self._shell_sections.append({"id": id, "stiffness": stiffness})

    def shell_bed(self, id: str, shells: Iterable[int], modulus: Value, *,
                  node_moduli: Mapping[int, Value] | None = None, friction: Value = 0.0,
                  shear_stiffness: Value = 0.0, beyond: bool | None = None,
                  toward: Vector | None = None, compression_only: bool = False) -> None:
        """Apoya láminas en un suelo elástico, que empuja y tira, o solo empuja con
        compression_only, para static_nonlinear.

        modulus: módulo de balasto, presión por asiento. node_moduli: nudos con otro módulo.
        friction: tensión tangencial por deslizamiento; sin ella, otra cosa debe sujetar la losa
        en su plano. shear_stiffness: segundo parámetro de Pasternak y Vlasov, fuerza por
        longitud; pide decir en beyond si el terreno sigue fuera de la losa y ayuda allí.
        toward: dirección global hacia el suelo; por defecto, abajo. case(...).ground(id) da las
        presiones, negativas donde el suelo tendría que tirar."""
        bed: dict[str, Any] = {"id": id, "shells": _ids(shells),
                               "modulus": self._si(modulus, "unit_weight"),
                               "friction": self._si(friction, "unit_weight"),
                               "shear_stiffness": self._si(shear_stiffness, "force_per_length")}
        if node_moduli:
            bed["node_moduli"] = [{"node": index(node), "modulus": self._si(k, "unit_weight")}
                                  for node, k in node_moduli.items()]
        if beyond is not None:
            bed["beyond"] = beyond
        if toward is not None:
            bed["toward"] = _vector(toward)
        if compression_only:
            bed["compression_only"] = True
        self._shell_beds.append(bed)

    def member_bed(self, id: str, members: Iterable[int], *, width: Value | None = None,
                   toward: Vector | None = None, stations: int | None = None,
                   compression_only: bool = False) -> None:
        """Pide el suelo a lo largo de barras con winkler, como una sola viga de cimentación:
        case(...).member_ground(id) da su fuerza, su momento y su carga por estaciones.

        width: ancho de contacto; con él sale también la presión. toward: dirección global hacia
        el suelo; por defecto, abajo. stations: secciones iguales en cada barra, 5 por defecto.
        compression_only: el suelo no tira y las barras se despegan, para static_nonlinear."""
        bed: dict[str, Any] = {"id": id, "members": _ids(members)}
        if width is not None:
            bed["width"] = self._si(width, "length")
        if toward is not None:
            bed["toward"] = _vector(toward)
        if stations is not None:
            bed["stations"] = index(stations)
        if compression_only:
            bed["compression_only"] = True
        self._member_beds.append(bed)

    def spring(self, id: int, nodes: Sequence[int], dof: InputDof, stiffness: Value) -> None:
        """Resorte lineal en un GDL global: a tierra con un nudo, o entre dos.

        stiffness: fuerza por longitud, o momento por rad en un giro."""
        quantity: Quantity = "rotational_stiffness" if dof[0] == "R" else "force_per_length"
        self._springs.append({"id": index(id), "kind": "spring.linear",
                              "nodes": self._activate(nodes, (dof,)),
                              "dof": dof, "k": self._si(stiffness, quantity)})

    def base_springs(self, id: int, nodes: Sequence[int], *, width_x: Value, width_y: Value,
                     shear_modulus: Value, poisson: float, depth: Value = 0.0,
                     density: Value | None = None, frequency: float | None = None,
                     rotation: Sequence[Vector] | None = None) -> None:
        """Los seis resortes del suelo bajo una zapata rígida, en 3D, con seis ids desde id.

        Van del nudo de la zapata a tierra, o entre dos en el mismo sitio, con el apoyo primero.
        width_x y width_y son los lados según X e Y, o según las dos primeras filas de rotation.
        depth: de la base, con terreno firme contra los lados. shear_modulus y poisson, del suelo,
        con el módulo a la deformación que tendrá. density y frequency (1/s) van juntas y dan la
        rigidez a esa frecuencia; sin ellas es la estática."""
        base: dict[str, Any] = {
            "id": index(id), "nodes": self._activate(nodes, self._dofs),
            "width_x": self._si(width_x, "length"), "width_y": self._si(width_y, "length"),
            "depth": self._si(depth, "length"),
            "shear_modulus": self._si(shear_modulus, "stress"), "poisson": float(poisson)}
        if density is not None:
            base["density"] = self._si(density, "density")
        if frequency is not None:
            base["frequency"] = float(frequency)
        if rotation is not None:
            base["rotation"] = [_vector(row) for row in rotation]
        self._base_springs.append(base)

    def limited_spring(self, id: int, nodes: Sequence[int], dof: InputDof, *, stiffness: Value,
                       positive: Value | None = None, negative: Value | None = None) -> None:
        """Resorte en un GDL global con una fuerza máxima, o un momento, en cada sentido.

        positive y negative son magnitudes, para desplazamientos positivos y negativos; None no
        tiene límite. Al pasarlo la fuerza sigue igual, y descarga con stiffness. Cero suelta sin
        dejar holgura: una zapata que se levanta y se hunde es dof="Uz", positive=0 y negative su
        carga de hundimiento. A tierra con un nudo, o entre dos. Lo usan static_nonlinear,
        pushover y time_history con nonlinear."""
        turns = dof[0] == "R"
        name = f"limited_spring {index(id)}"
        values = {"E": self._si(stiffness, "rotational_stiffness" if turns else "force_per_length")}
        for key, limit in (("positive", positive), ("negative", negative)):
            if limit is not None:
                values[key] = self._si(limit, "moment" if turns else "force")
        self._nonlinear(name, "elastic_plastic", **values)
        self._springs.append({"id": index(id), "kind": "spring.nonlinear", "law": name,
                              "nodes": self._activate(nodes, (dof,)), "dof": dof})

    def yielding_spring(self, id: int, nodes: Sequence[int], direction: Vector, *,
                        stiffness: Value, yield_force: Value, hardening: float) -> None:
        """Disipador histerético o riostra que fluye igual en tracción y en compresión.

        Trabaja según direction, fija y global, a tierra con un nudo o entre dos. stiffness es
        la inicial, y hardening, la parte que queda después de fluir. Lo usan static_nonlinear,
        pushover y time_history con nonlinear."""
        name = f"yielding_spring {index(id)}"
        self._nonlinear(name, "steel.bilinear_kinematic", E=self._si(stiffness, "force_per_length"),
                        fy=self._si(yield_force, "force"), b=float(hardening))
        dofs: tuple[InputDof, ...] = ("Ux", "Uy", "Uz") if self.dim == 3 else ("Ux", "Uy")
        self._springs.append({"id": index(id), "kind": "spring.nonlinear", "law": name,
                              "nodes": self._activate(nodes, dofs), "dof": "Ux",
                              "direction": _vector(direction)})

    def isolator(self, id: int, nodes: Sequence[int],
                 kind: Literal["rubber", "lead_rubber", "friction_pendulum"], *,
                 vertical_stiffness: Value, tension_stiffness: Value | None = None,
                 stiffness: Value | None = None, initial_stiffness: Value | None = None,
                 strength: Value | None = None, radius: Value | None = None,
                 friction: float | None = None, moment_at_bottom: float | None = None) -> None:
        """Aislador sísmico vertical, en 3D: del nudo inferior al superior, o del suelo a un nudo.

        rubber: stiffness horizontal. lead_rubber: además initial_stiffness, antes de fluir, y
        strength, la fuerza de un ciclo ancho sin desplazamiento. friction_pendulum: radius,
        friction, constante, e initial_stiffness antes de deslizar; se levanta en vez de tirar.
        tension_stiffness: por defecto, la de compresión, y no la lleva un péndulo.
        moment_at_bottom: parte del momento del peso sobre el desplazamiento que toma el nudo
        inferior; por defecto 0.5, y 1 si el plato de un péndulo está abajo.

        Lo usan static_nonlinear, pushover y time_history con nonlinear."""
        isolator: dict[str, Any] = {"id": index(id), "kind": kind,
                                    "nodes": self._activate(nodes, self._dofs)}
        values: tuple[tuple[str, Value | None, Quantity], ...] = (
            ("vertical_stiffness", vertical_stiffness, "force_per_length"),
            ("tension_stiffness", tension_stiffness, "force_per_length"),
            ("stiffness", stiffness, "force_per_length"),
            ("initial_stiffness", initial_stiffness, "force_per_length"),
            ("strength", strength, "force"), ("radius", radius, "length"))
        isolator.update((key, self._si(value, quantity)) for key, value, quantity in values
                        if value is not None)
        isolator.update((key, float(value)) for key, value in (
            ("friction", friction), ("moment_at_bottom", moment_at_bottom)) if value is not None)
        self._isolators.append(isolator)

    def fixed(self, *nodes: int) -> None:
        """Restringe todos los GDL de cada nudo."""
        self._supports.extend((node, "fixed") for node in _ids(nodes))

    def pinned(self, *nodes: int) -> None:
        """Restringe las traslaciones de cada nudo."""
        self._supports.extend((node, "pinned") for node in _ids(nodes))

    def support(self, node: int, dofs: Sequence[InputDof]) -> None:
        """Restringe los GDL indicados, como ("Uy", "Rz")."""
        self._activate((node,), dofs)
        self._supports.append((index(node), tuple(dofs)))

    def settlement(self, node: int, dof: InputDof, value: Value, *,
                   case: str | None = None) -> None:
        """Impone un desplazamiento o un giro en rad, en todos los casos y sin factores de carga.

        Con case, solo en ese caso, y el factor del caso lo multiplica. El GDL tiene que estar
        restringido, porque los demás casos lo sujetan."""
        imposed = {"node": index(node), "dof": dof,
                   "value": self._si(value, "angle" if dof[0] == "R" else "length")}
        if case is not None:
            self._load(case, "prescribed", imposed)
            return
        self._activate((node,), (dof,))
        self._prescribed.append(imposed)

    def diaphragm(self, master: int, slaves: Sequence[int]) -> None:
        """Une los nudos de un piso horizontal a su maestro como sólido rígido en X-Y."""
        first, *others = self._activate((master, *slaves), _PLANE)
        self._diaphragms.append({"master": first, "slaves": others})

    def rigid_link(self, master: int, slaves: Sequence[int],
                   dofs: Sequence[str] | None = None) -> None:
        """Hace que unos nudos sigan a su maestro como si los uniera una pieza rígida, con giros
        pequeños. dofs: componentes que lo siguen, en ejes globales; por defecto, todas."""
        first, = self._activate((master,), self._dofs if dofs is None else dofs)
        link: dict[str, Any] = {"master": first, "slaves": [index(n) for n in slaves]}
        if dofs is not None:
            self._activate(slaves, dofs)
            link["dofs"] = list(dofs)
        self._rigid_links.append(link)

    def edge_moments(self, shells: Sequence[int]) -> None:
        """Lleva los momentos de unas láminas a sus bordes por equilibrio, también para
        concrete_design. shells: las de un mismo muro o losa, unidas entre sí."""
        self._edge_moments.append({"shells": [index(s) for s in shells]})

    def story(self, id: str, bottom: Value, top: Value) -> None:
        """Declara el piso entre dos alturas: Z en 3D e Y en 2D.

        Cada caso da entonces su deriva y las fuerzas que cruzan sus dos niveles, en
        case(...).story(id), y Results.stories da su masa y sus centros. La carga de un nivel
        cuenta en el piso de abajo."""
        self._stories.append({"id": id, "bottom": self._si(bottom, "length"),
                              "top": self._si(top, "length")})

    def group(self, id: str, *, members: Iterable[int] = (), shells: Iterable[int] = (),
              along: Sequence[float] | None = None) -> None:
        """Nombra barras y láminas cuyas fuerzas se leen juntas en cada piso.

        Sirve para un muro o para todas las columnas de los pórticos. Dos grupos pueden
        compartir barras.

        along es la dirección horizontal del primer eje de sus fuerzas; el tercero es Z. Sin
        ella van en ejes globales. Un muro que no sigue X ni Y la necesita en un espectro,
        que combina los modos en esos ejes, para tener su propio cortante."""
        group: dict[str, Any] = {"id": id, "members": _ids(members), "shells": _ids(shells)}
        if along is not None:
            group["along"] = _vector(along)
        self._groups.append(group)

    def strip(self, id: str, start: Sequence[Value], end: Sequence[Value], *,
              members: Iterable[int] = (), shells: Iterable[int] = (),
              orientation: Sequence[float] | None = None,
              positions: Sequence[float] = ()) -> None:
        """Lee barras y láminas como si fueran una sola barra, solo en 3D.

        Sirve para una viga de acople o un muro hechos con láminas, para una franja de losa o
        para una viga con su losa. case(...).strip(id) da sus fuerzas, y concrete_design las
        compara con una sección en strips.

        start y end: puntos del eje; los momentos son respecto a él. orientation: referencia
        de z local; por defecto Z, o X si es vertical. positions: cortes, x/L de 0 a 1; por
        defecto, los extremos y cada línea de nudos."""
        strip: dict[str, Any] = {"id": id, "members": _ids(members), "shells": _ids(shells),
                                 "from": [self._si(v, "length") for v in start],
                                 "to": [self._si(v, "length") for v in end]}
        if orientation is not None:
            strip["orientation"] = _vector(orientation)
        if len(positions):
            strip["positions"] = [float(p) for p in positions]
        self._strips.append(strip)

    def strut(self, id: str, members: Sequence[int]) -> None:
        """Hace que las dos barras que cruzan un vano trabajen como un solo puntal.

        members: dos barras articuladas, cada una con la mitad del área del puntal. En cada caso
        y combinación de static_linear, la que se comprime al ladearse el vano lleva toda la fuerza y la
        otra, ninguna; case(...).struts da cuál y cuánta. Los demás análisis lo rechazan.
        Requiere allow_experimental."""
        self._struts.append({"id": id, "members": _ids(members)})

    def mass(self, node: int, *, ux: Value = 0.0, uy: Value = 0.0, uz: Value = 0.0,
             rx: Value = 0.0, ry: Value = 0.0, rz: Value = 0.0) -> None:
        """Añade masa al nudo en cada GDL; en los giros, masa por longitud al cuadrado."""
        self._masses.append({"id": f"m{len(self._masses) + 1}", "node": index(node),
                             "values": self._components((ux, uy, uz, rx, ry, rz), "mass",
                                                        "rotational_mass")})

    def mass_from_case(self, case: str, factor: float = 1.0, *, gravity: Value) -> None:
        """Toma la masa de las cargas hacia abajo de un caso, incluidas las de elementos.

        La masa es factor por la carga entre gravity, una aceleración. Excluye mass()."""
        self.mass_from_cases({case: factor}, gravity=gravity)

    def mass_from_cases(self, factors: Mapping[str, float], *, gravity: Value) -> None:
        """Como mass_from_case, con varios casos: {"dead": 1.0, "live": 0.25}."""
        if not factors:
            raise ValueError("factors necesita al menos un caso")
        first, *others = (_term(t) for t in factors.items())
        self._mass_source = {"method": "system_case", **first, "direction": self._down(1.0),
                             "gravity": self._si(gravity, "acceleration")}
        if others:
            self._mass_source["additional_cases"] = others

    def _down(self, value: float) -> list[float]:
        return [0.0, -value, 0.0] if self.dim == 2 else [0.0, 0.0, -value]

    def self_weight(self, case: str, *, gravity: Value) -> None:
        """Añade al caso el peso de todas las barras, muros y losas, con el rho de su material.

        gravity es una aceleración hacia abajo: "9.80665 m/s2" en la Tierra. Con
        mass_from_case, el mismo caso da también la masa de la estructura."""
        self.case(case)
        self._cases[case]["self_weight"] = self._down(self._si(gravity, "acceleration"))

    def case(self, name: str) -> None:
        """Declara un caso; las cargas también declaran el suyo al usarlo."""
        self._cases.setdefault(name, {"name": name, "loads": []})

    def _load(self, case: str, key: str, value: dict[str, Any]) -> None:
        self.case(case)
        self._cases[case].setdefault(key, []).append(value)

    def node_load(self, case: str, node: int, *, fx: Value = 0.0, fy: Value = 0.0,
                  fz: Value = 0.0, mx: Value = 0.0, my: Value = 0.0,
                  mz: Value = 0.0) -> None:
        """Carga un nudo con fuerzas y momentos en ejes globales."""
        self._load(case, "loads", {"node": index(node), "values": self._components(
            (fx, fy, fz, mx, my, mz), "force", "moment")})

    def uniform_load(self, case: str, member: int, force: Values) -> None:
        """Carga una barra completa con una fuerza global constante por longitud."""
        self._load(case, "member_loads", {"member": index(member),
                   "force_per_length": self._values(force, "force_per_length"), 
                   "moment_per_length": [0.0] * 3})

    def trapezoidal_load(self, case: str, member: int, span: Sequence[float],
                         start: Values, end: Values) -> None:
        """Carga una barra entre dos posiciones x/L con una fuerza global por longitud, que
        va de start a end."""
        self._load(case, "member_trapezoidal_loads", {
            "member": index(member), "start": float(span[0]), "end": float(span[1]),
            "force_per_length_start": self._values(start, "force_per_length"),
            "force_per_length_end": self._values(end, "force_per_length")})

    def point_load(self, case: str, member: int, position: float, *, fx: Value = 0.0,
                   fy: Value = 0.0, fz: Value = 0.0, mx: Value = 0.0, my: Value = 0.0,
                   mz: Value = 0.0) -> None:
        """Carga una barra en x/L = position, estrictamente dentro de ella; ejes globales."""
        self._load(case, "member_point_loads", {
            "member": index(member), "position": float(position),
            "force": self._values((fx, fy, fz), "force"),
            "moment": self._values((mx, my, mz), "moment")})

    def temperature_load(self, case: str, member: int, expansion: Value, change: Value, *,
                         gradient: Values = (0.0, 0.0)) -> None:
        """Calienta una barra change kelvin, con expansion en 1/K.

        gradient: K por longitud según y y z locales."""
        load: dict[str, Any] = {"member": index(member), 
                                "alpha_per_kelvin": self._si(expansion, "expansion"),
                                "delta_t_kelvin": self._si(change, "temperature")}
        for axis, value in zip("yz", gradient):
            per_meter = self._si(value, "temperature_gradient")
            if per_meter != 0:
                load[f"gradient_{axis}_kelvin_per_m"] = per_meter
        self._load(case, "temperature_loads", load)

    def surface_load(self, case: str, shell: int, force: Values) -> None:
        """Carga un elemento de muro o losa con una fuerza global por área."""
        self._load(case, "surface_loads",
                   {"shell": index(shell), "force_per_area": self._values(force, "stress")})

    def varying_load(self, case: str, shell: int, forces: Sequence[Values]) -> None:
        """Carga una lámina con una fuerza global por área en cada nudo, en su orden."""
        self._load(case, "varying_loads", {
            "shell": index(shell), "force_per_area": [self._values(f, "stress") for f in forces]})

    def varying_pressure(self, case: str, shell: int, pressures: Values) -> None:
        """Empuja una lámina según su +z local con una presión en cada nudo, en su orden."""
        self._load(case, "varying_loads", {
            "shell": index(shell), "pressure": [self._si(p, "stress") for p in pressures]})

    def edge_load(self, case: str, shell: int, nodes: Sequence[int],
                  forces: Sequence[Values]) -> None:
        """Carga el lado de una lámina entre dos nudos, con la fuerza global por longitud en cada
        uno. En un lado que comparten dos láminas, cargue solo una."""
        self._load(case, "edge_loads", {
            "shell": index(shell), "nodes": [index(n) for n in nodes],
            "force_per_length": [self._values(f, "force_per_length") for f in forces]})

    def shell_temperature(self, case: str, shells: Iterable[int], change: Value, *,
                          gradient: Value = 0.0, expansion: Value | None = None) -> None:
        """Calienta láminas change kelvin en el medio entre sus caras.

        gradient: K por longitud según z local. expansion, en 1/K, solo en láminas de espesor y
        material o con una sección reinforced: otra sección tiene la de sus materiales."""
        load: dict[str, Any] = {
            "shells": _ids(shells), "delta_t_kelvin": self._si(change, "temperature"),
            "gradient_kelvin_per_m": self._si(gradient, "temperature_gradient")}
        if expansion is not None:
            load["alpha_per_kelvin"] = self._si(expansion, "expansion")
        self._load(case, "shell_temperatures", load)

    def pressure_load(self, case: str, shells: Iterable[int], *, level: Value,
                      unit_weight: Value = 0.0, pressure: Value = 0.0) -> None:
        """Empuja muros o losas según su +z local con la presión de agua o tierra.

        Vale pressure a la altura level (Z global), crece con unit_weight por la profundidad y
        es cero por encima. El nivel puede cortar un elemento. Valores negativos empujan
        según -z. En tierra, unit_weight es el coeficiente de empuje por el peso del suelo."""
        self._load(case, "pressure_loads", {
            "shells": _ids(shells), "level": self._si(level, "length"),
            "unit_weight": self._si(unit_weight, "unit_weight"),
            "pressure": self._si(pressure, "stress")})

    def area_load(self, case: str, nodes: Iterable[int], force: Values, *,
                  span: Sequence[float] | None = None) -> None:
        """Carga por área global un paño plano y convexo sin láminas: piso, cubierta o fachada.

        nodes: sus esquinas en orden. Los bordes pasan la carga a las barras que los siguen, o
        a los muros donde no hay barra. span es la dirección en la que trabaja el paño; sin
        ella trabaja en dos direcciones y debe ser un rectángulo. La fuerza es por área del
        paño, también si está inclinado."""
        load: dict[str, Any] = {"nodes": _ids(nodes),
                                "force_per_area": self._values(force, "stress")}
        if span is not None:
            load["span"] = _vector(span)
        self._load(case, "area_loads", load)

    def seismic_load(self, case: str, direction: Vector, *, weight: Mapping[str, float],
                     exponent: float, coefficient: float | None = None,
                     base_shear: Value | None = None, eccentricity: float = 0.0,
                     amplification: tuple[float, float] | None = None,
                     base: Value | None = None) -> None:
        """Hace del caso la fuerza lateral equivalente de un sismo; no lleva otras cargas.

        weight: casos cuyo peso cuenta, con su factor, como {"dead": 1.0, "live": 0.25}.
        El cortante basal es coefficient por ese peso, o base_shear. Cada piso recibe una
        parte proporcional a su peso por su altura elevada a exponent, y la pasa a sus nudos
        por su peso. eccentricity es la excentricidad accidental entre el ancho del piso, como
        0.05 o -0.05; la positiva gira según +Z. amplification, como (límite, máximo), aumenta
        esa torsión en los pisos que ya giran: la multiplica por (r/límite)², entre 1 y el
        máximo, con r el mayor desplazamiento del piso entre la media de sus extremos. base es la altura de la base, por defecto la
        del piso más bajo. Exige un story por planta. Ningún valor sale de una norma.

        Results.seismic_load(case) tiene la fuerza de cada piso, y case(...).story(id).lateral,
        su rigidez, para detectar pisos blandos."""
        if (coefficient is None) == (base_shear is None):
            raise ValueError("indique coefficient o base_shear, solo uno")
        load: dict[str, Any] = {"direction": _vector(direction),
                                "weight": [_term(t) for t in weight.items()],
                                "exponent": float(exponent), "eccentricity": float(eccentricity)}
        if coefficient is not None:
            load["coefficient"] = float(coefficient)
        if base_shear is not None:
            load["base_shear"] = self._si(base_shear, "force")
        if amplification is not None:
            load["torsion_amplification"] = _amplification(amplification)
        if base is not None:
            load["base"] = self._si(base, "length")
        self.case(case)
        self._cases[case]["seismic_load"] = load

    def combination(self, id: str, factors: Mapping[str, float]) -> None:
        """Combina casos, como {"dead": 1.2, "live": 1.6}; la usa static_linear."""
        self._combinations.append({"id": id, "terms": [_term(t) for t in factors.items()]})

    def allow_experimental(self) -> None:
        """Acepta los métodos que capabilities() marca Experimental, como el pandeo."""
        self._allow_experimental = True

    def _node_dofs(self, node: int) -> list[str]:
        active = self._active.get(node)
        return [d for d in _ALL if d in active] if active else list(self._dofs)

    def _orientation(self, nodes: Sequence[int],
                     coordinates: Mapping[int, list[float]]) -> list[float] | None:
        try:
            i, j = (coordinates[n] for n in nodes)
        except KeyError:
            return None  # El motor identifica el nudo que falta.
        dx, dy, dz = (abs(b - a) for a, b in zip(i, j))
        vertical = dx <= 1e-3 * dz and dy <= 1e-3 * dz
        return [1.0, 0.0, 0.0] if vertical else [0.0, 0.0, 1.0]

    def model(self, analysis: Mapping[str, Any]) -> Model:
        """Documento engine-input/1 para una entrada de analyses, como {"method": "linearStatic"}.

        Va siempre en SI. Es una copia: seguir editando la estructura no lo cambia."""
        return Model.from_dict(cast(ModelDocument, deepcopy(self._document(analysis))))

    def _document(self, analysis: Mapping[str, Any]) -> dict[str, Any]:
        coordinates = dict(self._nodes)
        supports = []
        for number, (node, hold) in enumerate(self._supports, 1):
            held = list(hold) if isinstance(hold, tuple) else self._node_dofs(node)
            if hold == "pinned":
                held = [d for d in held if d[0] == "U"]
            supports.append({"id": f"s{number}", "node": node, "restrained": held})
        members = self._members
        if self.dim == 3:
            members = []
            for member in self._members:
                if ("orientation" not in member
                        and member.get("element", "frame3d.fiber")
                        in ("frame3d.fiber", "frame3d.winkler")):
                    reference = self._orientation(member["nodes"], coordinates)
                    if reference is not None:
                        member = {**member, "orientation": reference}
                members.append(member)
        model: dict[str, Any] = {
            "axes": "Z-up",
            "nodes": [{"id": id, "dim": f"D{self.dim}", "coordinates": xyz,
                       "dofs": self._node_dofs(id)} for id, xyz in self._nodes],
            "members": members, "sections": self._sections, "laws": self._laws,
            "supports": supports, "masses": self._masses}
        for key, items in (("prescribed", self._prescribed), ("diaphragms", self._diaphragms),
                           ("rigid_links", self._rigid_links),
                           ("edge_moments", self._edge_moments),
                           ("springs", self._springs),
                           ("base_springs", self._base_springs),
                           ("isolators", self._isolators), ("shells", self._shells),
                           ("stories", self._stories), ("groups", self._groups),
                           ("strips", self._strips), ("struts", self._struts),
                           ("shell_beds", self._shell_beds),
                           ("member_beds", self._member_beds),
                           ("shell_materials", self._shell_materials),
                           ("shell_sections", self._shell_sections), ("hinges", self._hinges)):
            if items:
                model[key] = items
        combined = analysis.get("method") in ("linearStatic", "pDeltaCombinations", "raft")
        document = {"schema": "engine-input/1", "units": "SI", "model": model,
                    "cases": list(self._cases.values()),
                    "combinations": self._combinations if combined else [],
                    "analyses": [dict(analysis)],
                    "options": {"allow_experimental": True} if self._allow_experimental else {}}
        bare = analysis.get("method") in ("modal", "buckling.linear", "randomVibration",
                                         "footfall")
        if self._concrete_design is not None and not bare:
            document["concrete_design"] = self._concrete_design
        if self._steel_design is not None and not bare:
            document["steel_design"] = self._steel_design
        if self._connection_design is not None and not bare:
            document["connection_design"] = self._connection_design
        if self._masonry_design is not None and not bare:
            document["masonry_design"] = self._masonry_design
        if self._foundations is not None and not bare:
            document["foundations"] = self._foundations
        if self._load_envelopes and not bare:
            document["load_envelopes"] = self._load_envelopes
        return document

    def concrete_design(self, design: InputConcrete_design) -> None:
        """Compara secciones de hormigón armado con las fuerzas de los análisis que siguen.

        design es el concrete_design del esquema engine-input/1, en SI aunque units sea otro, y
        entonces avisa: materiales, secciones y las barras que las llevan, con los casos y
        combinaciones que las cargan. Reemplaza al anterior. Results.concrete_members da el peor
        punto de cada barra;
        concrete_walls, concrete_strips, concrete_trusses, concrete_slabs, concrete_footings y
        concrete_straps, el de muros, bandas, celosías, losas, zapatas y vigas de enlace. modal,
        buckling, random_vibration y footfall no dan fuerzas que actúen juntas y lo omiten.
        infill_pushes suma a las barras lo que empujan los rellenos de masonry_design.
        Requiere allow_experimental."""
        self._reads_si("concrete_design")
        self._concrete_design = deepcopy(cast("dict[str, Any]", design))

    def steel_design(self, design: InputSteel_design) -> None:
        """Compara barras de acero con las fuerzas de los análisis que siguen.

        design es el steel_design del esquema engine-input/1, en SI aunque units sea otro, y
        entonces avisa: perfiles, aceros, reglas y las barras que los llevan, con los casos y
        combinaciones que las cargan. Reemplaza al anterior. Results.steel_members da el peor punto de cada barra con su causa. modal y
        buckling no dan fuerzas y lo omiten. Requiere allow_experimental."""
        self._reads_si("steel_design")
        self._steel_design = deepcopy(cast("dict[str, Any]", design))

    def connection_design(self, design: InputConnection_design) -> None:
        """Compara conexiones y placas base con las fuerzas de los análisis que siguen.

        pieces tiene las listas de connections, sin actions, y checks dice en qué nudo está cada
        pieza y qué extremo de barra la carga; sin member, la reacción del nudo. Con un espectro,
        cada axil con sus dos momentos se junta con los dos extremos de cada cortante y de la
        torsión. Los números van en SI, no en las unidades de la estructura. Los resultados están
        en Results.connection_design, y el detalle de lo que manda, en Results.connections. modal,
        buckling, random_vibration y footfall lo omiten. Requiere allow_experimental."""
        self._reads_si("connection_design")
        self._connection_design = deepcopy(cast("dict[str, Any]", design))

    def masonry_design(self, design: InputMasonry_design) -> None:
        """Compara la mampostería con las fuerzas de los análisis que siguen.

        masonries tiene los materiales de masonry. Cada elemento de walls es un muro, machón o
        dintel que toma sus fuerzas de una barra, una banda o un grupo por pisos, en su plano y,
        con out_of_plane, fuera de él; con confinement da las fuerzas de sus castillos y dalas
        cuando se agrieta, y con shared en un castillo, la de uno de varios muros. struts dice qué barras hacen de diagonal de cada elemento de infills.
        Los números van en SI, no en las unidades de la estructura. Los resultados están en
        Results.masonry_design. modal, buckling, random_vibration y footfall lo omiten. Requiere
        allow_experimental."""
        self._reads_si("masonry_design")
        self._masonry_design = deepcopy(cast("dict[str, Any]", design))

    def load_envelope(self, id: str, of: Sequence[str], stations: int | None = None) -> None:
        """Envolvente de los análisis que siguen sobre algunos de sus casos y combinaciones.

        Da el mayor y el menor de cada respuesta de nudos, barras, muros, losas, pisos, bandas y
        suelo, qué la causa y qué actúa a la vez. Si dos empatan, manda el primero de of. Los
        resultados están en Results.load_envelopes. modal, buckling, random_vibration y footfall
        la omiten. stations dice en cuántos puntos repartidos de extremo a extremo se quiere la
        curva de cada barra, y cada carga puntual añade otros dos, antes y después de su salto;
        sin él son las secciones comunes a todos. Requiere allow_experimental."""
        envelope: dict[str, Any] = {"id": id, "of": list(of)}
        if stations is not None:
            envelope["stations"] = index(stations)
        self._load_envelopes.append(envelope)

    def foundations(self, foundations: InputFoundations) -> None:
        """Compara zapatas rígidas bajo apoyos con su suelo en los análisis que siguen.

        foundations es el del esquema engine-input/1, en SI aunque units sea otro, y entonces
        avisa: zapatas, con una columna o varias, vigas de enlace, suelos, factores, capas para el
        asiento, arranque y resortes de la base, y grupos de pilotes en piles, que salen en
        Results.pile_groups. Reemplaza al anterior. Results.footings da el peor caso de cada
        comprobación; footings en concrete_design les da las barras. modal y buckling no dan
        reacciones y lo omiten. Requiere allow_experimental."""
        self._reads_si("foundations")
        self._foundations = deepcopy(cast("dict[str, Any]", foundations))

    def _reads_si(self, name: str, converts: str = "") -> None:
        """Avisa en la línea de quien llama de que name no usa las unidades de la estructura."""
        if self.units != "SI":
            warnings.warn(f"{name} lee aquí sus números en SI, aunque la estructura use "
                          f"{self.units}{converts}", UnitsWarning, stacklevel=3)

    def run(self, analysis: Mapping[str, Any], *,
            cancel: CancelToken | None = None) -> Results:
        """Ejecuta una entrada de analyses con las opciones del esquema engine-input/1, en SI.

        Los demás métodos son atajos de este. units solo cambia los resultados: las opciones van
        en SI con cualquier sistema. raft, responseSpectrum, pushover, movingLoads,
        consolidation1d y un método sin estructura, como piles, avisan si no es SI: sus atajos
        raft(...), response_spectrum(...), pushover(...) y moving_loads(...), y
        mamut_engine.piles.run y las de las demás áreas sí convierten lo que reciben."""
        method = analysis.get("method")
        if method in MODULES:
            self._reads_si(method, f"; mamut_engine.{MODULES[method]}.run los convierte")
        elif method in _SHORTCUTS:
            self._reads_si(method, f"; Structure.{_SHORTCUTS[method]} los convierte")
        elif method == "consolidation1d":
            self._reads_si(method)
        elif method == "stagedConstruction":
            self._reads_si(method, "; Structure.staged_construction los convierte")
        return self._run(analysis, cancel)

    def _run(self, analysis: Mapping[str, Any], cancel: CancelToken | None = None,
             with_loads: bool = False) -> Results:
        """run para un atajo que ya convirtió sus opciones a SI."""
        document = self._document(analysis)
        if with_loads:
            document["combinations"] = self._combinations
        results = _execute_own(cast(ModelDocument, document), cancel)
        for diagnostic in results._data["diagnostics"]:
            if diagnostic["code"] in _SCALE_WARNINGS:
                # Señala la línea de quien llama, también a través de los atajos.
                level = 1
                while sys._getframe(level).f_code.co_filename == __file__:
                    level += 1
                warnings.warn(diagnostic["cause"], UnitsWarning, stacklevel=level + 1)
        return results if self.units == "SI" else replace(results, _units=self._units)

    def static_linear(self) -> Results:
        """Estático lineal de todos los casos y combinaciones."""
        return self._run({"method": "linearStatic"})

    def static_nonlinear(self, case: str, force: Value,
                         factors: Iterable[float] = (1.0,), *,
                         second_order: bool = False) -> Results:
        """Un caso con lo que no es lineal: resortes con ley, barras de fibras y suelo que no
        tira (shell_bed con compression_only); exige allow_experimental().

        Las cargas que actúan juntas van en case, porque estos resultados no se suman. factors
        las multiplica, paso a paso; con suelo basta uno. Los resultados son los del último.
        No queda ninguna fuerza ni momento sin equilibrar mayor que 1e-9 veces force, una
        fuerza del orden de las cargas. second_order suma P-Delta en barras y láminas, como en
        pushover."""
        options: dict[str, Any] = {
            "case": case, "load_factors": [float(f) for f in factors], "tolerance": 1e-9,
            "max_iterations": 50, "force_scale": self._si(force, "force")}
        if second_order:
            options["second_order"] = True
        return self._run({"method": "nonlinearStatic", "options": options})

    def _dynamic(self, method: str, options: dict[str, Any], with_loads: bool = False) -> Results:
        if self._mass_source is not None:
            options["mass_source"] = self._mass_source
        return self._run({"method": method, "options": options}, with_loads=with_loads)

    def modal(self, modes: int) -> Results:
        """Los primeros modos de vibración, con participación según X e Y. Los de igual
        frecuencia que el último, habituales en edificios simétricos, vienen con él."""
        return self._dynamic("modal", {"mode_count": modes, "mass_kind": "lumped",
                                       "directions": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]})

    def response_spectrum(self, modes: int, spectra: Iterable[
            tuple[Vector, Sequence[tuple[float, Value]]]], *, damping: float,
                          modal: Literal["cqc", "srss"] = "cqc",
                          directions: Literal["srss", "percentage", "cqc3"] = "srss",
                          secondary: float | None = None,
                          residual: Iterable[Value] = (),
                          minimum_shear: Iterable[Value] = (),
                          eccentricity: float = 0.0,
                          amplification: tuple[float, float] | None = None,
                          combinations: Iterable[tuple[
                              str, Iterable[str | tuple[str, float]], float]] = (),
                          with_loads: bool = False) -> Results:
        """Espectro de respuesta.

        spectra: pares (dirección, tabla), con la tabla en (periodo en s, aceleración).
        modal suma los modos: "cqc", que vale siempre, o "srss", solo para periodos separados.
        directions suma las direcciones: "srss"; "percentage", cada una entera con la parte
        secondary de las demás, como 0.3, y el mayor resultado; o "cqc3", el ángulo más
        desfavorable de los dos primeros espectros, que deben ser perpendiculares.
        residual: la aceleración de la masa que los modos no representan, una por espectro;
        suele ser la del periodo cero. Sin ella, esa masa no cuenta.
        minimum_shear: el menor cortante basal admitido, uno por espectro; 0 no pide ninguno.
        Si el calculado es menor, todos los valores de esa dirección crecen en la misma
        proporción, también las derivas; envelopes[i].scale dice cuánto.
        eccentricity: excentricidad accidental entre el ancho de cada piso, como 0.05. Suma a
        cada valor la torsión del cortante de cada piso, hacia el lado más desfavorable, y
        exige un story por planta. amplification la aumenta como en seismic_load.
        envelopes[i].accidental_torsion tiene los momentos.

        combinations: ternas (id, cargas estáticas, factor del sismo), como
        ("1.2D+L+E", [("D", 1.2), "L"], 1.0). seismic_combination(id) tiene el mayor y el
        menor valor de cada respuesta con el sismo en los dos sentidos. with_loads resuelve
        además las de combination, sin sismo, en Results.combinations: así las envolventes y
        los diseños las toman todas juntas.

        envelopes tiene los máximos de cada dirección y, al final, los de todas. No tienen
        signo ni actúan juntos."""
        excitations: list[dict[str, Any]] = [{"direction": _vector(direction), "spectra": [{
            "pairs": [[float(t), self._si(a, "acceleration")] for t, a in table],
            "units": "periodSecondsAccelerationMetersPerSecondSquared",
            "damping": float(damping), "interpolation": "linear", "extrapolation": "error"}]}
            for direction, table in spectra]
        accelerations = [self._si(a, "acceleration") for a in residual]
        if accelerations and len(accelerations) != len(excitations):
            raise ValueError("residual necesita una aceleración por espectro")
        for excitation, acceleration in zip(excitations, accelerations):
            excitation["residual_acceleration"] = acceleration
        shears = [self._si(v, "force") for v in minimum_shear]
        if shears and len(shears) != len(excitations):
            raise ValueError("minimum_shear necesita un cortante por espectro")
        for excitation, shear in zip(excitations, shears):
            excitation["minimum_base_shear"] = shear
        for excitation in excitations:
            if eccentricity:
                excitation["eccentricity"] = float(eccentricity)
            if amplification is not None:
                excitation["torsion_amplification"] = _amplification(amplification)
        options: dict[str, Any] = {
            "mode_count": modes, "mass_kind": "lumped", "directions": excitations,
            "modal_combination": modal, "directional_combination": directions,
            "directional_factors": [1.0] * len(excitations)}
        if secondary is not None:
            options["secondary_factor"] = float(secondary)
        options["combinations"] = [
            {"id": id, "static_loads": [_term(case) for case in cases],
             "spectrum_factor": float(factor)} for id, cases, factor in combinations]
        return self._dynamic("responseSpectrum", options, with_loads)

    def _vibration(self, modes: int | None, damping: Damping | None,
                   static_loads: Iterable[str | tuple[str, float]]) -> dict[str, Any]:
        options: dict[str, Any] = {"mass_kind": "lumped",
                                   "static_loads": [_term(case) for case in static_loads]}
        if modes is not None:
            options["mode_count"] = index(modes)
        if isinstance(damping, Mapping):
            options["rayleigh"] = dict(damping)
        elif isinstance(damping, Sequence):
            options["mode_damping"] = [float(ratio) for ratio in damping]
        elif damping is not None:
            options["damping"] = float(damping)
        return options

    def _local_damping(self, dampers: Iterable[Damper], rotation_dampers: Iterable[Damper],
                       part_damping: Iterable[Mapping[str, Any]]) -> dict[str, Any]:
        found = []
        every = [(damper, False) for damper in dampers]
        every += [(damper, True) for damper in rotation_dampers]
        for (id, nodes, direction, coefficient, *exponent), rotation in every:
            node, *other = _ids(nodes)
            damper: dict[str, Any] = {"id": id, "node": node, "direction": _vector(direction)}
            if other:
                damper["other_node"], = other
            if rotation:
                damper.update(rotation=True, coefficient=self._si(coefficient, "moment"))
                if exponent:
                    damper["exponent"] = float(exponent[0])
            elif exponent:
                power = float(exponent[0])
                unit = self._si(1.0, "force") / self._si(1.0, "length") ** power
                damper.update(coefficient=float(coefficient) * unit, exponent=power)
            else:
                damper["coefficient"] = self._si(coefficient, "force_per_length")
            found.append(damper)
        return {"dampers": found, "part_damping": [dict(part) for part in part_damping]}

    def _motion(self, values: Mapping[tuple[int, InputDof], Value]) -> list[dict[str, Any]]:
        return [{"node": index(node), "dof": dof,
                 "value": self._si(value, "angle" if dof[0] == "R" else "length")}
                for (node, dof), value in values.items()]

    def time_history(self, modes: int | None = None,
                     motions: Iterable[tuple[Vector, Sequence[Value]]] = (), *,
                     time_step: float, damping: Damping | None = None,
                     static_loads: Iterable[str | tuple[str, float]] = (),
                     nodes: Iterable[int] = (), members: Iterable[int] = (),
                     forces: Iterable[TimeForce] = (), steps: int | None = None,
                     displacements: Mapping[tuple[int, InputDof], Value] | None = None,
                     velocities: Mapping[tuple[int, InputDof], Value] | None = None,
                     released: Iterable[str | tuple[str, float]] = (),
                     direct: Mapping[str, Any] | None = None, dampers: Iterable[Damper] = (),
                     rotation_dampers: Iterable[Damper] = (),
                     part_damping: Iterable[Mapping[str, Any]] = (),
                     nonlinear: Mapping[str, Any] | None = None) -> Results:
        """Respuesta en el tiempo a acelerogramas y fuerzas simultáneos; exige
        allow_experimental().

        motions: pares (dirección, aceleraciones), separadas time_step segundos y, sin nada
        más, todos con el mismo número de puntos. Los primeros modes modos responden
        dinámicamente con el amortiguamiento damping, y el resto de forma estática. damping es
        un valor, una lista con uno por modo, o el de Rayleigh: {"frequencies": [f1, f2],
        "ratios": [z1, z2]}, en Hz, o {"mass": a, "stiffness": b}. static_loads son casos,
        como la gravedad, que se suman en todo instante; admiten factor, como en p_delta.

        forces: (caso, puntos (t, valor)), y si acaso factor y retraso en s. Multiplica las
        cargas del caso por esa función, recta entre puntos y nula fuera de ellos. steps es el
        número de instantes; sin él, los del acelerograma más largo. displacements y velocities
        dan el estado inicial como {(nudo, gdl): valor}, y released, los casos cuya deformación
        se suelta en t = 0.

        direct integra las matrices completas, con todos los modos y sin modes: {} usa la
        aceleración media, y {"rule": "hht_alpha", "alpha": -0.05, "substeps": 4} cambia el
        método y divide el paso. Admite dampers, como (id, (nudo, nudo) o (nudo,), dirección,
        coeficiente), y part_damping, como {"members": [1], "stiffness": 0.001}, en s.
        rotation_dampers son iguales, pero actúan con los giros de los nudos alrededor de la
        dirección, como el suelo bajo una zapata que cabecea: coeficiente en momento·s/rad.

        nonlinear={} deja que fluyan, se fisuren o deslicen las barras de fibras, las rótulas,
        los resortes, las láminas y los apoyos que no son lineales, desde el equilibrio con
        static_loads; exige direct. Admite "tolerance" (1e-8), "max_iterations" (30) y
        "second_order" (False). damping es entonces el de Rayleigh, o el de los primeros modes
        modos, que se suma a {"mass": …, "stiffness": …} dado en nonlinear como "rayleigh". Un
        amortiguador puede llevar el exponente de la velocidad después del coeficiente, que es
        una fuerza por (tiempo/longitud)^exponente. "ritz_tolerance": 0.02 es el análisis no lineal
        rápido: la estructura se mueve como suma de unas pocas formas, las que hagan falta para
        ese error, y solo pueden ser no lineales los aisladores, los resortes y los
        amortiguadores. "ritz_vectors": 90, en su lugar, fija cuántas. El error medido está en
        time_history.ritz_error, y si es grande hay un aviso. Si un paso no encuentra equilibrio,
        la respuesta acaba ahí y time_history.stopped dice por qué.

        En nonlinear, "histories": {"hinges": [{"member": 1, "end": "i"}], "isolators": [301],
        "stories": True, "every": 5} guarda en time_history.histories esos estados en el tiempo,
        uno de cada every instantes y el último. "energy_groups": [{"id": "suelo", "members": [310],
        "shells": [], "dampers": ["d1"]}] separa la energía de esas partes, en
        time_history.energy_groups, y el trabajo plástico de las rótulas, en hinge_energy.
        "rotation_limit": 0.1, rad, acaba la respuesta antes de que un nudo, una barra o un lado
        de lámina gire más, porque el cálculo supone giros pequeños.
        "damping_state": "after_static_loads" amortigua los modos de la estructura con
        static_loads puestas, y "rest", los de reposo; con cualquiera de los dos,
        time_history.periods y damping_ratios los dan. Un part_damping con "elastic_part": True
        no cuenta el giro plástico de las rótulas de sus barras: la rótula siente también el
        momento del amortiguamiento, y la suma nunca pasa de lo que resiste.

        case("maximum") y case("minimum") tienen los extremos de cada valor, que no son
        simultáneos. case("peak1"), case("peak2")… tienen los valores que actúan juntos cuando
        el cortante basal de cada acelerograma, o la fuerza según cada eje, es máximo.
        time_history tiene el cortante basal, el movimiento de nodes y las fuerzas de members
        en cada paso."""
        options = self._vibration(modes, damping, static_loads)
        options.update({
            "time_step": float(time_step), "motions": [
                {"direction": _vector(direction),
                 "accelerations": [self._si(a, "acceleration") for a in record]}
                for direction, record in motions],
            "history_nodes": _ids(nodes), "history_members": _ids(members)})
        if steps is not None:
            options["steps"] = index(steps)
        functions = []
        for number, (case, points, *rest) in enumerate(forces, 1):
            factor, delay = (*rest, *(1.0, 0.0)[len(rest):])
            functions.append(({"id": f"f{number}", "points": [[float(t), float(v)] for t, v in points]},
                              {"case": case, "function": f"f{number}", "factor": float(factor),
                               "delay": float(delay)}))
        if functions:
            options["functions"] = [function for function, _ in functions]
            options["forces"] = [force for _, force in functions]
        initial = {"displacements": self._motion(displacements or {}),
                   "velocities": self._motion(velocities or {}),
                   "released": [_term(case) for case in released]}
        if any(initial.values()):
            options["initial"] = initial
        local = self._local_damping(dampers, rotation_dampers, part_damping)
        if nonlinear is not None:
            own = {"tolerance": 1e-8, "max_iterations": 30, **nonlinear}
            if "rayleigh" in own:
                options["rayleigh"] = dict(own.pop("rayleigh"))
            options["nonlinear"] = {**own, "dampers": local.pop("dampers")}
        if direct is not None:
            options["direct"] = {"rule": "average_acceleration", **direct, **local}
        elif any(local.values()):
            raise ValueError("dampers, rotation_dampers y part_damping exigen direct, por ejemplo direct={}")
        return self._dynamic("timeHistory", options)

    def harmonic(self, modes: int | None, frequencies: Iterable[float],
                 loads: Iterable[Mapping[str, Any]], *, damping: Damping | None = None,
                 loss_factor: float = 0.0,
                 static_loads: Iterable[str | tuple[str, float]] = (),
                 nodes: Iterable[int] = (), members: Iterable[int] = (),
                 dampers: Iterable[Damper] = (),
                 rotation_dampers: Iterable[Damper] = (),
                 part_damping: Iterable[Mapping[str, Any]] = ()) -> Results:
        """Vibración permanente en cada frecuencia, en Hz; exige allow_experimental().

        loads son {"case": caso} o, para el suelo, {"direction": dirección}, con "factor" (una
        aceleración, si es el suelo), "factors", con uno por frecuencia, o "unbalance", la masa
        por excentricidad de un rotor sobre un caso con una fuerza unidad, en las unidades de la
        estructura. "phase", en rad, adelanta el coseno.

        Los primeros modes modos responden dinámicamente con damping, como en time_history, o
        con loss_factor, el amortiguamiento histerético: en una resonancia vale el doble que
        damping. modes=None resuelve las matrices completas y admite dampers, rotation_dampers y
        part_damping, que aquí puede llevar "loss_factor". Cerca de una resonancia, las frecuencias deben estar
        más juntas que su amortiguamiento por ella.

        case("maximum") y case("minimum") suman a static_loads la mayor amplitud de cada valor,
        que no son simultáneas; case("peak1") y case("opposite1")… son los dos extremos del
        ciclo con mayor fuerza sobre el suelo según cada eje. harmonic tiene la amplitud y la
        fase en cada frecuencia."""
        options = self._vibration(modes, damping, static_loads)
        found = []
        for load in loads:
            load = dict(load)
            if "direction" in load:
                load["direction"] = _vector(load["direction"])
                if "factor" in load:
                    load["factor"] = self._si(load["factor"], "acceleration")
                if "factors" in load:
                    load["factors"] = [self._si(f, "acceleration") for f in load["factors"]]
            found.append(load)
        options.update({"frequencies": [float(f) for f in frequencies], "loads": found,
                        "loss_factor": float(loss_factor),
                        "history_nodes": _ids(nodes), "history_members": _ids(members)})
        local = self._local_damping(dampers, rotation_dampers, part_damping)
        if modes is None:
            options["direct"] = local
        elif any(local.values()):
            raise ValueError("dampers, rotation_dampers y part_damping exigen modes=None")
        return self._dynamic("harmonic", options)

    def random_vibration(self, modes: int, *, damping: Damping, duration: float,
                         sources: Iterable[tuple[str, str | Vector, Curve]] = (),
                         correlations: Iterable[tuple[str, str, Curve]] = (),
                         gusts: Iterable[tuple[str, Values, Value, Curve]] = (),
                         decay: Vector | None = None, acceleration_weight: Curve = (),
                         static_loads: Iterable[str | tuple[str, float]] = (),
                         nodes: Iterable[int] = ()) -> Results:
        """Vibración aleatoria estacionaria por modos; exige allow_experimental() y necesita
        sources o gusts.

        sources: (id, caso o dirección del suelo, puntos (f, S)) de su densidad espectral
        unilateral, con f en Hz: en 1/Hz para un caso y en aceleración²/Hz para el suelo.
        correlations: (id, id, puntos (f, S)) del coespectro de dos de ellas; sin él son
        independientes. gusts: (caso, posición, velocidad media, puntos (f, S)) de cada parte
        del edificio, con las cargas de su viento medio y el espectro de la turbulencia en
        velocidad²/Hz; decay son los coeficientes de la coherencia exponencial de Davenport
        según X, Y y Z. El viento medio entra una vez en los resultados, sin pedirlo en
        static_loads.

        case("rms") tiene la media cuadrática de cada valor, sin signo; case("maximum") y
        case("minimum"), los extremos esperados en duration segundos con el factor de pico de
        Davenport. Los valores de un caso no actúan juntos. random_vibration tiene las
        aceleraciones de nodes, multiplicadas por los puntos (f, factor) de
        acceleration_weight."""
        units: dict[str, float] = {}
        found = []
        for id, source, density in sources:
            entry: dict[str, Any] = {"id": id}
            if isinstance(source, str):
                units[id], entry["case"] = 1.0, source
            else:
                units[id] = self._si(1.0, "acceleration")
                entry["direction"] = _vector(source)
            entry["density"] = _points(density, units[id] ** 2)
            found.append(entry)
        options = self._vibration(modes, damping, static_loads)
        options.update({"duration": float(duration), "sources": found, "correlations": [
            {"sources": [a, b], "density": _points(
                density, units.get(a, 1.0) * units.get(b, 1.0))}
            for a, b, density in correlations], "history_nodes": _ids(nodes)})
        weight = _points(acceleration_weight)
        if weight:
            options["acceleration_weight"] = weight
        square = self._si(1.0, "length") ** 2
        points = [{"case": case, "position": [self._si(x, "length") for x in position],
                   "mean_speed": self._si(speed, "length"),
                   "turbulence": _points(turbulence, square)}
                  for case, position, speed, turbulence in gusts]
        if points:
            if decay is None:
                raise ValueError("gusts exige decay, los coeficientes de la coherencia")
            options["gusts"] = {"points": points, "decay": _vector(decay)}
        return self._dynamic("randomVibration", options)

    def moving_loads(self, line: Iterable[int], direction: Vector, *, spacing: Value,
                     trains: Mapping[str, Iterable[tuple[Value, Value]]],
                     crossings: Mapping[str, str | tuple[str, Value]],
                     controls: Mapping[str, tuple[int, float, Force] | tuple[int, InputDof]]
                     | None = None,
                     modes: int | None = None, damping: Damping | None = None,
                     time_step: float | None = None, tail: float = 0.0,
                     static_loads: Iterable[str | tuple[str, float]] = (),
                     nodes: Iterable[int] = ()) -> Results:
        """Trenes de fuerzas que recorren line, barras unidas una tras otra; exige
        allow_experimental().

        trains: {id: [(distancia detrás de la primera, fuerza según direction)]}. crossings:
        {id: tren}, estático, o {id: (tren, velocidad)}, con la inercia de la estructura, que
        necesita modes, damping y time_step; tail son los segundos que se siguen tras salir.
        controls: {id: (barra, x/L, fuerza)} o {id: (nudo, gdl)}. spacing separa las posiciones
        de la fuerza unidad: la vigésima parte del vano da un error de un 0,4 % en la flecha
        entre ellas. Las fuerzas no dependen de la vibración: el vehículo no tiene masa ni
        suspensión.

        case("cruce:maximum") y case("cruce:minimum") tienen los extremos de cada valor, que no
        son simultáneos; case("cruce:control:maximum") y case("cruce:control:minimum"), lo que
        actúa junto con los de ese control. moving_loads tiene las líneas de influencia y las
        historias de nodes."""
        found = []
        for id, train in crossings.items():
            name, *speed = (train,) if isinstance(train, str) else train
            crossing: dict[str, Any] = {"id": id, "train": name}
            if speed:
                crossing["speed"] = self._si(speed[0], "length")
            found.append(crossing)
        values = []
        for id, place in (controls or {}).items():
            if len(place) == 3:
                values.append({"id": id, "member": index(place[0]), "position": float(place[1]),
                               "force": place[2]})
            else:
                values.append({"id": id, "node": index(place[0]), "dof": place[1]})
        options: dict[str, Any] = {
            "line": _ids(line), "direction": _vector(direction),
            "spacing": self._si(spacing, "length"), "trains": [
                {"id": id, "axles": [[self._si(offset, "length"), self._si(force, "force")]
                                     for offset, force in axles]}
                for id, axles in trains.items()],
            "crossings": found, "controls": values, "history_nodes": _ids(nodes),
            "static_loads": [_term(case) for case in static_loads]}
        if modes is not None:
            if time_step is None:
                raise ValueError("modes exige time_step, los segundos entre pasos")
            dynamic = self._vibration(modes, damping, ())
            del dynamic["static_loads"]
            options["dynamic"] = {**dynamic, "time_step": float(time_step), "tail": float(tail)}
        return self._dynamic("movingLoads", options)

    def footfall(self, modes: int, weight: str | tuple[str, float],
                 harmonics: Iterable[Sequence[float]], paces: Iterable[float], *,
                 damping: Damping, nodes: Iterable[int],
                 walk: tuple[float, float] | None = None,
                 impulse: tuple[Curve, float] | None = None) -> Results:
        """Vibración de pisos, pasarelas y escaleras por una persona o un grupo; exige
        allow_experimental().

        weight es el caso con su peso donde camina, y si acaso un factor, como el del grupo.
        harmonics: (múltiplo, coeficiente) y si acaso la fase en rad, de la guía que se aplica;
        el múltiplo 1 es un ciclo por paso. paces son pasos por segundo. walk es (duración,
        ventana), en s: la vibración desde el reposo con su mayor media cuadrática en esa
        ventana; con fase −π/2, un seno, no arranca con un golpe. impulse es (puntos (f, impulso), segundos entre pasos): un paso como un golpe,
        para pisos de alta frecuencia, con el impulso eficaz para la frecuencia de cada modo.

        Solo se mueven los modos pedidos, que deben pasar bien del último armónico. No hay
        casos: footfall tiene las aceleraciones de nodes en cada paso y la peor de todas."""
        found = []
        for multiple, coefficient, *phase in harmonics:
            harmonic = {"multiple": float(multiple), "coefficient": float(coefficient)}
            if phase:
                harmonic["phase"], = map(float, phase)
            found.append(harmonic)
        options = self._vibration(modes, damping, ())
        del options["static_loads"]
        options.update({"weight": _term(weight), "harmonics": found,
                        "paces": [float(pace) for pace in paces], "history_nodes": _ids(nodes)})
        if walk is not None:
            options["walk"] = {"duration": float(walk[0]), "window": float(walk[1])}
        if impulse is not None:
            options["impulse"] = {"impulses": _points(impulse[0], self._si(1.0, "force")),
                                  "duration": float(impulse[1])}
        return self._dynamic("footfall", options)

    def pushover(self, lateral: str | InputPushover_pattern | Iterable[str | tuple[str, float]],
                 control: tuple[int, InputDof | float], targets: Iterable[Value], *,
                 step: Value, gravity: Iterable[str | tuple[str, float]] = (),
                 second_order: bool = True, states: Iterable[Value] = (),
                 performance: PushoverDemand | None = None) -> Results:
        """Empuja la estructura hasta que el GDL de control pasa por targets; exige
        allow_experimental().

        gravity son casos constantes, con factor opcional. lateral se escala en cada punto,
        separados como mucho step, y la curva sigue después de la resistencia máxima. Es un
        caso; una lista de casos con factor, como [("X", 1.0), ("Y", 0.3)]; o un reparto según
        la masa: {"kind": "uniform", "direction": [1, 0, 0]}, o {"kind": "modal", "direction":
        ..., "mode_count": 3}, con el modo de más masa o el que diga "mode". Un reparto modal
        con "combination": "srss", o "cqc" y "damping", empuja con cada modo hasta su punto de
        desempeño; envelopes[0] tiene la combinación de lo que cada uno suma a la gravedad.
        Un reparto según la masa admite "eccentricity", la parte del ancho de cada piso, de -1 a
        1, que mueve su fuerza a un lado: añade un momento, positivo según +Z, y pide story.
        control es un nudo y su GDL, o un nudo y un ángulo en planta, en rad, desde X hacia Y:
        el desplazamiento y el cortante de la curva van según él.
        Varios targets hacen ciclos. second_order suma P-Delta y exige barras de fibras, o
        elásticas en el espacio; en láminas basta con varias por piso. states pide los resultados en otros
        desplazamientos: case("state1"), case("state2")... performance busca lo que pide un
        sismo: pushover.performance y case("performance").

        pushover tiene la curva; case("gravity"), case("peak") y case("final"), los resultados
        al empezar, con el mayor factor y al acabar. Si no llega al último objetivo, acaba
        antes y pushover.stopped dice por qué. Basta una barra por viga o columna."""
        node, along = control
        turns = isinstance(along, str) and along[0] == "R"
        quantity: Quantity = "angle" if turns else "length"
        options: dict[str, Any] = {
            "gravity": [_term(case) for case in gravity],
            "control": ({"node": index(node), "dof": along} if isinstance(along, str)
                        else {"node": index(node), "angle": float(along)}),
            "targets": [self._si(t, quantity) for t in targets],
            "step": self._si(step, quantity), "second_order": bool(second_order),
            "tolerance": 1e-8, "max_iterations": 25}
        if isinstance(lateral, str):
            options["lateral"] = lateral
        elif isinstance(lateral, Mapping):
            options["lateral_pattern"] = {**lateral, "direction": _vector(lateral["direction"])}
        else:
            options["lateral_cases"] = [_term(case) for case in lateral]
        asked = [self._si(t, quantity) for t in states]
        if asked:
            options["states"] = asked
        if performance is not None:
            options["performance"] = self._demand(performance)
        if performance is None and "lateral_pattern" not in options:
            return self._run({"method": "pushover", "options": options})
        options["mass_kind"] = "lumped"
        return self._dynamic("pushover", options)

    def _demand(self, demand: PushoverDemand) -> dict[str, Any]:
        if (demand.corner_period is None) == (demand.coefficients is None):
            raise ValueError("performance necesita corner_period o coefficients, solo uno")
        rule: dict[str, Any] = {"kind": "n2", "corner_period": demand.corner_period}
        if demand.coefficients is not None:
            periods, strengths, values = demand.coefficients
            rule = {"kind": "coefficients", "periods": [float(t) for t in periods],
                    "strengths": [float(r) for r in strengths],
                    "values": [[float(c) for c in row] for row in values]}
        fit = ({"kind": "plastic"} if demand.secant is None
               else {"kind": "hardening", "secant": float(demand.secant)})
        found = {"direction": _vector(demand.direction), "rule": rule, "fit": fit,
                 "iterate": bool(demand.iterate), "spectrum": {
                     "pairs": [[float(t), self._si(a, "acceleration")]
                               for t, a in demand.spectrum],
                     "units": "periodSecondsAccelerationMetersPerSecondSquared",
                     "damping": float(demand.damping), "interpolation": "linear",
                     "extrapolation": "error"}}
        if demand.control_ratio is not None:
            found["control_ratio"] = float(demand.control_ratio)
        return found

    def p_delta(self, gravity: str | tuple[str, float],
                lateral: str | tuple[str, float], *, member_parts: int = 2) -> Results:
        """P-Delta con un caso de gravedad y uno lateral, cada uno con su factor.

        combination("pDelta") de los resultados tiene los dos juntos. member_parts (1, 2, 4
        u 8) divide por dentro cada barra de pórtico: con 2, el momento de una columna queda
        a un 0,1 % hasta 0,3 veces su carga de Euler. Los resultados no cambian de barras."""
        return self._run({"method": "pDelta", "options": {
            "gravity": _term(gravity), "lateral": _term(lateral), "tolerance": 1e-8,
            "max_iterations": 100, "displacement_scale": 1.0, "rotation_scale": 1.0,
            "member_parts": member_parts}})

    def p_delta_combinations(self, *, member_parts: int = 2) -> Results:
        """P-Delta de cada combinación, con todas sus cargas a la vez; exige
        allow_experimental().

        combination(id) da cada una, con los axiles que causan sus propias cargas. Los
        resultados de segundo orden no se suman: se combinan las cargas. member_parts es el
        de p_delta."""
        return self._run({"method": "pDeltaCombinations", "options": {
            "tolerance": 1e-8, "max_iterations": 50, "member_parts": member_parts}})

    def raft(self, shells: Iterable[int], layers: Iterable[Sequence[Any]], *,
             friction: Value = 0.0, overburden: Value = 0.0) -> Results:
        """Cada combinación con losas sobre un terreno por capas que solo empuja; exige
        allow_experimental().

        shells: rectángulos de cuatro nudos, al mismo nivel y con el mismo giro. layers, desde la
        base hacia abajo: (espesor, módulo, Poisson, peso específico efectivo) y si acaso lo que
        consolida: la compresibilidad volumétrica, deformación por tensión, o {"compression",
        "recompression", "void_ratio", "overconsolidation_ratio"}. Bajo la última capa nada se
        deforma. friction: tensión tangencial por deslizamiento; sin ella, otra cosa debe sujetar
        la losa en su plano. overburden: tensión efectiva en la base antes de construir, que solo
        piden los índices.

        combination(id).raft tiene presiones, asientos y la parte de la base que apoya: si es
        menor que 1, la losa se despega. Cada punto asienta con toda la base, así que bordes y
        centro difieren sin elegir módulos por zonas. No hay casos, y los resultados no se suman:
        se combinan las cargas."""
        ground = []
        for thickness, modulus, poisson, unit_weight, *more in layers:
            layer: dict[str, Any] = {
                "thickness": self._si(thickness, "length"), "modulus": self._si(modulus, "stress"),
                "poisson": float(poisson), "unit_weight": self._si(unit_weight, "unit_weight")}
            if more:
                consolidation, = more
                layer["consolidation"] = (
                    {"indices": {key: float(v) for key, v in consolidation.items()}}
                    if isinstance(consolidation, Mapping) else
                    {"volume_compressibility": float(consolidation) / self._si(1.0, "stress")})
            ground.append(layer)
        return self._run({"method": "raft", "options": {
            "shells": _ids(shells), "layers": ground,
            "overburden": self._si(overburden, "stress"),
            "friction": self._si(friction, "unit_weight")}})

    def staged_construction(
            self, stages: Iterable[Mapping[str, Any]], *,
            materials: Iterable[InputStaged_material] = (),
            tendons: Iterable[Mapping[str, Any]] = (),
            combinations: Iterable[InputStaged_combination] = (), steps: int | None = None,
            member_parts: int | None = None, changes: bool = False,
            second_order: bool = False,
            shortening: InputStaged_shortening | None = None) -> Results:
        """La estructura a lo largo de su construcción, con fluencia, retracción y pretensado;
        exige allow_experimental().

        Cada lista lleva los campos de InputStaged_stage, InputStaged_material, InputStaged_tendon
        e InputStaged_combination, con las longitudes, áreas, fuerzas y tensiones en las unidades de
        la estructura. Los tiempos y las edades van en una sola unidad, como días. Los apoyos son
        "s1", "s2"…, en el orden en que se crearon.

        Results.case(id) da el estado acumulado de cada etapa y Results.combination(id) el de cada
        combinación. concrete_design admite los dos nombres. Results.staged tiene los tendones y
        el acortamiento de las columnas. Las combinaciones de la estructura no intervienen.

        Con second_order, el axil acumulado en cada momento actúa sobre la estructura deformada,
        también con lo que añade la fluencia; si pandea, el error dice la etapa y el instante. En
        3D las vigas pueden volcar de lado, con el alabeo de profile_section y la carga en su
        load_point; con pocas member_parts avisa API-W-LATERAL-PARTS. Avisa con API-W-LONG-TERM-BUCKLING si
        la fluencia hará pandear lo que ahora aguanta, y con API-W-LARGE-ROTATION, también sin
        second_order, si algo gira más de 0,1 rad."""
        turns = ("Rx", "Ry", "Rz")
        sent = []
        for given in stages:
            stage = dict(given)
            if "settlements" in stage:
                stage["settlements"] = [
                    {**s, "value": float(s["value"]) if s["dof"] in turns
                     else self._si(s["value"], "length")} for s in stage["settlements"]]
            sent.append(stage)
        options: dict[str, Any] = {
            "stages": sent, "materials": [dict(m) for m in materials],
            "tendons": [self._tendon(t) for t in tendons],
            "combinations": [dict(c) for c in combinations], "changes": changes,
            "second_order": second_order}
        for key, value in (("steps", steps), ("member_parts", member_parts),
                           ("shortening", shortening)):
            if value is not None:
                options[key] = value
        return self._run({"method": "stagedConstruction", "options": options})

    def _tendon(self, given: Mapping[str, Any]) -> dict[str, Any]:
        """Un tendón con sus medidas en SI."""
        tendon = dict(given)
        units: dict[str, Quantity] = {
            "area": "area", "modulus": "stress", "force": "force"}
        for key, quantity in units.items():
            if key in tendon:
                tendon[key] = self._si(tendon[key], quantity)
        for key in ("start", "from_point", "to_point"):
            if key in tendon:
                tendon[key] = [self._si(v, "length") for v in tendon[key]]
        if "wobble" in tendon:
            tendon["wobble"] = float(tendon["wobble"]) / self._si(1.0, "length")
        if "relaxation" in tendon:
            tendon["relaxation"] = {**tendon["relaxation"], "reference": self._si(
                tendon["relaxation"]["reference"], "stress")}
        if "jacking" in tendon:
            tendon["jacking"] = [
                {**j, "force": self._si(j["force"], "force"),
                 "slip": self._si(j.get("slip", 0.0), "length")} for j in tendon["jacking"]]
        pieces = []
        for piece in tendon["pieces"]:
            piece = {**piece, "to": self._si(piece["to"], "length")}
            for key in ("offset", "middle"):
                if key in piece:
                    piece[key] = [self._si(v, "length") for v in piece[key]]
            pieces.append(piece)
        tendon["pieces"] = pieces
        return tendon

    def buckling(self, case: str | tuple[str, float], modes: int, *,
                 member_parts: int = 4) -> Results:
        """Los factores más bajos que hacen pandear el caso; exige allow_experimental().

        member_parts (1, 2, 4 u 8) divide por dentro cada barra de pórtico, para que una
        columna pueda pandear entre sus nudos: con 4, el factor queda a menos de un 1 %."""
        return self._run({"method": "buckling.linear", "options": {
            "mode_count": modes, "reference": _term(case), "member_parts": member_parts}})
