"""Modelos escritos con funciones. Arma engine-input/1 y delega el cálculo en run.

Los nombres y el documento son los de engine_api::Structure; test_structure.py exige
la misma huella que la prueba de Rust.
"""
from __future__ import annotations

from copy import deepcopy
from operator import index
from typing import Any, Iterable, Mapping, Sequence, cast

from . import _validation as checks
from .facade import CancelToken, Model, Results, run
from .types import InputDof, ModelDocument

_ALL = ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz")
_PLANE = ("Ux", "Uy", "Rz")

Vector = Sequence[float]


def _vector(values: Vector) -> list[float]:
    """Dos o tres componentes; la que falta es cero."""
    result = [float(v) for v in values]
    return result + [0.0] * (3 - len(result))


def _components(values: Iterable[float]) -> list[dict[str, Any]]:
    return [{"dof": dof, "value": float(v)} for dof, v in zip(_ALL, values) if v != 0]


def _ids(nodes: Iterable[int]) -> list[int]:
    """Enteros propios; admite los de NumPy."""
    return [index(node) for node in nodes]


def _term(case: str | tuple[str, float]) -> dict[str, Any]:
    name, factor = (case, 1.0) if isinstance(case, str) else case
    return {"case": name, "factor": float(factor)}


class Structure:
    """Estructura en el plano X-Y (dim=2) o en el espacio (dim=3), en SI y con Z arriba.

    Cada nudo recibe los GDL que usan sus elementos: con solo cerchas, no gira. Los
    defectos del modelo los comunica el análisis, no estas funciones.

        s = Structure(dim=2)
        s.node(1, (0, 0))
        s.node(2, (4, 0))
        s.material("steel", E=200e9)
        s.section("beam", A=0.01, I=8e-5)
        s.member(1, (1, 2), "beam", "steel")
        s.fixed(1)
        s.node_load("Q", 2, fy=-12e3)
        s.static_linear().case("Q").node(2).uy  # -0.016 m
    """

    def __init__(self, dim: int = 3) -> None:
        if dim not in (2, 3):
            raise ValueError("dim debe ser 2 o 3")
        self.dim = dim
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
        self._springs: list[dict[str, Any]] = []
        self._shells: list[dict[str, Any]] = []
        self._cases: dict[str, dict[str, Any]] = {}
        self._combinations: list[dict[str, Any]] = []
        self._mass_source: dict[str, Any] | None = None
        self._allow_experimental = False

    def _activate(self, nodes: Iterable[int], dofs: Iterable[str]) -> list[int]:
        ids, names = _ids(nodes), tuple(dofs)
        for node in ids:
            self._active.setdefault(node, set()).update(names)
        return ids

    def node(self, id: int, coordinates: Vector) -> None:
        """Añade un nudo, en m."""
        self._nodes.append((index(id), _vector(coordinates)))

    def material(self, name: str, *, E: float, G: float | None = None,
                 rho: float = 0.0) -> None:
        """Material elástico: E y G en Pa, rho en kg/m³. Pórticos en 3D y láminas usan G."""
        values = [("E", E)] + ([] if G is None else [("G", G)]) + [("rho", rho)]
        self._laws.append({"name": name, "parameters": [
            {"name": key, "value": float(value)} for key, value in values]})

    def section(self, name: str, *, A: float, I: float | None = None,
                J: float | None = None, Iy: float | None = None, Iz: float | None = None,
                Asy: float | None = None, Asz: float | None = None) -> None:
        """Sección en m² y m⁴: A en cerchas; A e I en 2D; A, J, Iy e Iz en 3D.

        Asy y Asz, opcionales, son áreas de cortante."""
        self._sections.append({"id": name, "properties": [
            {"name": key, "value": float(value)} for key, value in (
                ("A", A), ("I", I), ("J", J), ("Iy", Iy), ("Iz", Iz), ("Asy", Asy),
                ("Asz", Asz)) if value is not None]})

    def member(self, id: int, nodes: Sequence[int], section: str, material: str, *,
               orientation: Vector | None = None,
               release_i: Sequence[bool] | None = None,
               release_j: Sequence[bool] | None = None,
               offset_i: Vector | None = None, offset_j: Vector | None = None) -> None:
        """Añade una viga o columna.

        orientation: referencia global de z local; por defecto +Z, o +X si es vertical.
        release_i, release_j: momentos [T, My, Mz] liberados; en 2D solo cuenta Mz.
        offset_i, offset_j: brazos rígidos, vectores globales en m."""
        member: dict[str, Any] = {"id": index(id), "section": section, "law": material,
                                  "nodes": self._activate(nodes, self._dofs)}
        for key, release in (("release_i", release_i), ("release_j", release_j)):
            if release is not None:
                member[key] = ([bool(r) for r in release] if self.dim == 3
                               else bool(release[2]))
        for key, vector in (("orientation", orientation), ("offset_i", offset_i),
                            ("offset_j", offset_j)):
            if vector is not None:
                member[key] = _vector(vector)
        self._members.append(member)

    def truss(self, id: int, nodes: Sequence[int], section: str, material: str) -> None:
        """Añade una barra que solo trabaja a axil."""
        self._members.append({"id": index(id), "section": section, "law": material,
                              "nodes": self._activate(nodes, self._translations),
                              "element": f"truss{self.dim}d.linear"})

    def shell(self, id: int, nodes: Sequence[int], thickness: float, material: str, *,
              axis: Vector | None = None) -> None:
        """Añade un elemento de muro o losa, con sus cuatro nudos en orden alrededor.

        axis: dirección global de x local; sin ella la dan los lados."""
        shell: dict[str, Any] = {"id": index(id), "nodes": self._activate(nodes, _ALL),
                                 "thickness": float(thickness), "law": material}
        if axis is not None:
            shell["axis"] = _vector(axis)
        self._shells.append(shell)

    def spring(self, id: int, nodes: Sequence[int], dof: InputDof, stiffness: float) -> None:
        """Resorte lineal en un GDL global, N/m o N·m/rad: a tierra con un nudo, o entre dos."""
        self._springs.append({"id": index(id), "kind": "spring.linear",
                              "nodes": self._activate(nodes, (dof,)),
                              "dof": dof, "k": float(stiffness)})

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

    def settlement(self, node: int, dof: InputDof, value: float) -> None:
        """Impone un desplazamiento, m o rad, en todos los casos y sin factores de carga."""
        self._activate((node,), (dof,))
        self._prescribed.append({"node": index(node), "dof": dof, "value": float(value)})

    def diaphragm(self, master: int, slaves: Sequence[int]) -> None:
        """Une los nudos de un piso horizontal a su maestro como sólido rígido en X-Y."""
        first, *others = self._activate((master, *slaves), _PLANE)
        self._diaphragms.append({"master": first, "slaves": others})

    def mass(self, node: int, *, ux: float = 0.0, uy: float = 0.0, uz: float = 0.0,
             rx: float = 0.0, ry: float = 0.0, rz: float = 0.0) -> None:
        """Añade masa al nudo en cada GDL, kg y kg·m²."""
        self._masses.append({"id": f"m{len(self._masses) + 1}", "node": index(node),
                             "values": _components((ux, uy, uz, rx, ry, rz))})

    def mass_from_case(self, case: str, factor: float = 1.0, *, gravity: float) -> None:
        """Toma la masa de las cargas hacia abajo de un caso, incluidas las de elementos.

        La masa es factor por la carga entre gravity, m/s². Excluye mass()."""
        down = [0.0, -1.0, 0.0] if self.dim == 2 else [0.0, 0.0, -1.0]
        self._mass_source = {"method": "system_case", "case": case, "factor": float(factor),
                             "direction": down, "gravity": float(gravity)}

    def case(self, name: str) -> None:
        """Declara un caso; las cargas también declaran el suyo al usarlo."""
        self._cases.setdefault(name, {"name": name, "loads": []})

    def _load(self, case: str, key: str, value: dict[str, Any]) -> None:
        self.case(case)
        self._cases[case].setdefault(key, []).append(value)

    def node_load(self, case: str, node: int, *, fx: float = 0.0, fy: float = 0.0,
                  fz: float = 0.0, mx: float = 0.0, my: float = 0.0,
                  mz: float = 0.0) -> None:
        """Carga un nudo en ejes globales, N y N·m."""
        self._load(case, "loads",
                   {"node": index(node), "values": _components((fx, fy, fz, mx, my, mz))})

    def uniform_load(self, case: str, member: int, force: Vector) -> None:
        """Carga una barra completa con una fuerza global constante, N/m."""
        self._load(case, "member_loads", {"member": index(member),
                   "force_per_length": _vector(force), "moment_per_length": [0.0] * 3})

    def trapezoidal_load(self, case: str, member: int, span: Sequence[float],
                         start: Vector, end: Vector) -> None:
        """Carga una barra entre dos posiciones x/L con una fuerza global de start a end, N/m."""
        self._load(case, "member_trapezoidal_loads", {
            "member": index(member), "start": float(span[0]), "end": float(span[1]),
            "force_per_length_start": _vector(start), "force_per_length_end": _vector(end)})

    def point_load(self, case: str, member: int, position: float, *, fx: float = 0.0,
                   fy: float = 0.0, fz: float = 0.0, mx: float = 0.0, my: float = 0.0,
                   mz: float = 0.0) -> None:
        """Carga una barra en x/L = position, estrictamente dentro de ella; ejes globales."""
        self._load(case, "member_point_loads", {
            "member": index(member), "position": float(position),
            "force": _vector((fx, fy, fz)), "moment": _vector((mx, my, mz))})

    def temperature_load(self, case: str, member: int, expansion: float, change: float, *,
                         gradient: Sequence[float] = (0.0, 0.0)) -> None:
        """Calienta una barra change kelvin, con gradient en K/m según y y z locales."""
        load: dict[str, Any] = {"member": index(member), "alpha_per_kelvin": float(expansion),
                                "delta_t_kelvin": float(change)}
        for axis, value in zip("yz", gradient):
            if value != 0:
                load[f"gradient_{axis}_kelvin_per_m"] = float(value)
        self._load(case, "temperature_loads", load)

    def surface_load(self, case: str, shell: int, force: Vector) -> None:
        """Carga un elemento de muro o losa con una fuerza global por área, N/m²."""
        self._load(case, "surface_loads",
                   {"shell": index(shell), "force_per_area": _vector(force)})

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

        Es una copia: seguir editando la estructura no lo cambia."""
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
                if "element" not in member and "orientation" not in member:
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
                           ("springs", self._springs), ("shells", self._shells)):
            if items:
                model[key] = items
        static = analysis.get("method") == "linearStatic"
        return {"schema": "engine-input/1", "units": "SI", "model": model,
                "cases": list(self._cases.values()),
                "combinations": self._combinations if static else [],
                "analyses": [dict(analysis)],
                "options": {"allow_experimental": True} if self._allow_experimental else {}}

    def run(self, analysis: Mapping[str, Any], *,
                cancel: CancelToken | None = None) -> Results:
        """Ejecuta una entrada de analyses con las opciones del esquema engine-input/1.

        Los demás métodos son atajos de este."""
        return run(checks.dumps(self._document(analysis)), cancel=cancel)

    def static_linear(self) -> Results:
        """Estático lineal de todos los casos y combinaciones."""
        return self.run({"method": "linearStatic"})

    def _dynamic(self, method: str, options: dict[str, Any]) -> Results:
        if self._mass_source is not None:
            options["mass_source"] = self._mass_source
        return self.run({"method": method, "options": options})

    def modal(self, modes: int) -> Results:
        """Los primeros modos de vibración, con participación según X e Y."""
        return self._dynamic("modal", {"mode_count": modes, "mass_kind": "lumped",
                                       "directions": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]})

    def response_spectrum(self, modes: int, spectra: Iterable[
            tuple[Vector, Sequence[tuple[float, float]]]], *, damping: float) -> Results:
        """Espectro de respuesta: CQC entre modos y SRSS entre direcciones.

        spectra: pares (dirección, tabla), con la tabla en (periodo en s, m/s²)."""
        directions = [{"direction": _vector(direction), "spectra": [{
            "pairs": [[float(t), float(a)] for t, a in table],
            "units": "periodSecondsAccelerationMetersPerSecondSquared",
            "damping": float(damping), "interpolation": "linear", "extrapolation": "error"}]}
            for direction, table in spectra]
        return self._dynamic("responseSpectrum", {
            "mode_count": modes, "mass_kind": "lumped", "directions": directions,
            "modal_combination": "cqc", "directional_combination": "srss",
            "directional_factors": [1.0] * len(directions)})

    def p_delta(self, gravity: str | tuple[str, float],
                lateral: str | tuple[str, float]) -> Results:
        """P-Delta con un caso de gravedad y uno lateral, cada uno con su factor.

        combination("pDelta") de los resultados tiene los dos juntos."""
        return self.run({"method": "pDelta", "options": {
            "gravity": _term(gravity), "lateral": _term(lateral), "tolerance": 1e-8,
            "max_iterations": 100, "displacement_scale": 1.0, "rotation_scale": 1.0}})

    def buckling(self, case: str | tuple[str, float], modes: int) -> Results:
        """Los factores más bajos que hacen pandear el caso; exige allow_experimental()."""
        return self.run({"method": "buckling.linear", "options": {
            "mode_count": modes, "reference": _term(case)}})
