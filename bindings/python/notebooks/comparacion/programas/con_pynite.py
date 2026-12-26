"""PyNite. Su eje vertical es Y: en 3D, (X, Y, Z) pasa a (X, Z, -Y)."""
from importlib.metadata import version as _version

from Pynite import FEModel3D

from comun import Modelo, Reloj, sin_no_lineal

NOMBRE = "PyNite"
G = 10.0  # Convierte masa en carga y de vuelta; su valor no influye.


def version() -> str:
    return _version("PyNiteFEA")


def _girar(m, v):
    return tuple(v) if m.plano else (v[0], v[2], -v[1])


def _modelo(m: Modelo):
    if m.diafragmas:
        raise NotImplementedError("sin diafragma rígido")
    if any("Asy" in b.seccion for b in m.barras):
        raise NotImplementedError("sin deformación por cortante en las barras")
    f = FEModel3D()
    for n, xyz in m.nudos.items():
        f.add_node(str(n), *_girar(m, xyz))
        s = m.apoyos.get(n, set())
        if m.plano:
            f.def_support(str(n), "Ux" in s, "Uy" in s, True, True, True, "Rz" in s)
        elif s:
            f.def_support(str(n), *(g in s for g in ("Ux", "Uz", "Uy", "Rx", "Rz", "Ry")))
    for nombre, e in m.leyes.items():
        g = e.get("G", e["E"] / 2)
        f.add_material(nombre, e["E"], g, e["E"] / (2 * g) - 1, 0.0)
    secciones = {}
    for b in m.barras:
        s = b.seccion
        if id(s) not in secciones:
            secciones[id(s)] = f"s{len(secciones)}"
            # Iz de PyNite dobla la viga horizontal en el plano vertical: es Iy del documento.
            f.add_section(secciones[id(s)], s["A"], *(
                (s["I"], s["I"], s["I"]) if m.plano else (s["Iz"], s["Iy"], s["J"])))
        ley = next(k for k, e in m.leyes.items() if e is b.ley)
        f.add_member(f"b{b.id}", str(b.i), str(b.j), ley, secciones[id(s)])
    for q in m.laminas:
        f.add_quad(f"q{q['id']}", *map(str, q["nodes"]), q["thickness"], q["law"])
    return f


def _carga(m, f, caso):
    nudos, uniformes = m.cargas(caso)
    for n, v in nudos.items():
        for eje, x in zip(("FX", "FY", "FZ"), _girar(m, v[:3])):
            if x:
                f.add_node_load(str(n), eje, x, caso)
        for eje, x in zip(("MX", "MY", "MZ"), _girar(m, v[3:])):
            if x:
                f.add_node_load(str(n), eje, x, caso)
    for id, q in uniformes.items():
        for eje, x in zip(("FX", "FY", "FZ"), _girar(m, q)):
            if x:
                f.add_member_dist_load(f"b{id}", eje, x, x, case=caso)


def _leer(m, f, combinacion):
    u = {}
    for n in m.nudos:
        k = f.nodes[str(n)]
        x, y, z = k.DX[combinacion], k.DY[combinacion], k.DZ[combinacion]
        u[n] = (x, y, z) if m.plano else (x, -z, y)
    return u


def resolver(doc, tarea, modos=6):
    sin_no_lineal(tarea)
    r, valores = Reloj(), {}
    m = Modelo(doc)
    f = _modelo(m)
    if tarea.startswith("estatico"):
        caso = tarea.split(":")[1]
        _carga(m, f, caso)
        f.add_load_combo("Q", {caso: 1.0})
        r.marca("montar")
        f.analyze_linear(check_stability=False)
        r.marca("calcular")
        valores["u"] = _leer(m, f, "Q")
        for b in f.members.values():
            b.f("Q")
        r.marca("leer")
    elif tarea == "pdelta":
        for caso in ("G", "H"):
            _carga(m, f, caso)
        f.add_load_combo("Q", {"G": 1.0, "H": 1.0})
        r.marca("montar")
        f.analyze_PDelta(check_stability=False)
        r.marca("calcular")
        valores["u"] = _leer(m, f, "Q")
    elif tarea == "modal":
        m.exigir_masa_igual()
        for n, masa in m.masas.items():
            f.add_node_load(str(n), "FY", masa["Ux"] * G, "M")
        f.add_load_combo("M", {"M": 1.0})
        r.marca("montar")
        f.analyze_modal(modos, "M", "Y", G, check_stability=False)
        r.marca("calcular")
        valores["periodos"] = [1 / h for h in f.frequencies[:modos]]
    else:
        raise NotImplementedError("sin pandeo lineal")
    return valores, r.tiempos
