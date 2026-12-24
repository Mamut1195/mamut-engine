"""OpenSees 3, por OpenSeesPy."""
import math
import os

import openseespy.opensees as ops

from comun import Modelo, Reloj

NOMBRE = "OpenSees (OpenSeesPy)"
# El más rápido en el edificio entre SparseSYM, UmfPack, SuperLU, ProfileSPD y BandSPD. En los
# modos se deja el método de OpenSees por defecto: con SparseSYM salen mal y con UmfPack tarda más.
SOLVER = os.environ.get("OPS_SOLVER", "SparseSYM")


def version() -> str:
    return ops.version()


def _modelo(m: Modelo, transformacion="Linear", lamina="ShellMITC4"):
    ops.wipe()
    plano = m.plano
    gdl = ("Ux", "Uy", "Rz") if plano else ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz")
    ops.model("basic", "-ndm", 2 if plano else 3, "-ndf", len(gdl))
    for n, xyz in m.nudos.items():
        ops.node(n, *(xyz[:2] if plano else xyz))
    maestros = {d["master"] for d in m.diafragmas}
    for n, sujetos in m.apoyos.items():
        ops.fix(n, *(int(g in sujetos) for g in gdl))
    for n in maestros:  # Fuera del plano, el maestro no toca nada.
        ops.fix(n, 0, 0, 1, 1, 1, 0)
    for n, masa in m.masas.items():
        ops.mass(n, *(masa.get(g, 0.0) for g in gdl))
    vectores = {}
    for b in m.barras:
        s, e = b.seccion, b.ley
        clave = () if plano else b.z
        if clave not in vectores:
            vectores[clave] = len(vectores) + 1
            ops.geomTransf(transformacion, vectores[clave], *clave)
        t = vectores[clave]
        if plano and "Asy" in s:
            ops.element("ElasticTimoshenkoBeam", b.id, b.i, b.j, e["E"], e["G"], s["A"], s["I"],
                        s["Asy"], t)
        elif plano:
            ops.element("elasticBeamColumn", b.id, b.i, b.j, s["A"], e["E"], s["I"], t)
        else:
            ops.element("elasticBeamColumn", b.id, b.i, b.j, s["A"], e["E"], e["G"], s["J"],
                        s["Iy"], s["Iz"], t)
    secciones = {}
    for q in m.laminas:
        clave = (q["thickness"], q["law"])
        if clave not in secciones:
            secciones[clave] = len(secciones) + 1
            e = m.leyes[q["law"]]
            ops.section("ElasticMembranePlateSection", secciones[clave], e["E"],
                        e["E"] / (2 * e["G"]) - 1, q["thickness"], 0.0)
        ops.element(lamina, q["id"], *q["nodes"], secciones[clave])
    for d in m.diafragmas:
        ops.rigidDiaphragm(3, d["master"], *d["slaves"])


def _carga(m: Modelo, caso: str, patron: int):
    ops.timeSeries("Linear", patron)
    ops.pattern("Plain", patron, patron)
    nudos, uniformes = m.cargas(caso)
    for n, f in nudos.items():
        ops.load(n, *((f[0], f[1], f[5]) if m.plano else f))
    for id, q in uniformes.items():
        x, y, z = m.por_id[id].local(q)
        ops.eleLoad("-ele", id, "-type", "-beamUniform", *((y, x) if m.plano else (y, z, x)))


def _analisis(m: Modelo, algoritmo: str):
    ops.constraints("Transformation" if m.diafragmas else "Plain")
    ops.numberer("RCM")
    ops.system(SOLVER)
    if algoritmo == "Newton":
        ops.test("NormUnbalance", 1e-8, 50)
    ops.algorithm(algoritmo)
    ops.integrator("LoadControl", 1.0)
    ops.analysis("Static")


def _leer(m: Modelo):
    if m.plano:
        return {n: (ops.nodeDisp(n, 1), ops.nodeDisp(n, 2), 0.0) for n in m.nudos}
    return {n: tuple(ops.nodeDisp(n)[:3]) for n in m.nudos}


def resolver(doc, tarea, modos=6, lamina="ShellMITC4"):
    r, valores = Reloj(), {}
    m = Modelo(doc)
    if tarea.startswith("estatico"):
        _modelo(m, lamina=lamina)
        _carga(m, tarea.split(":")[1], 1)
        r.marca("montar")
        _analisis(m, "Linear")
        assert ops.analyze(1) == 0
        r.marca("calcular")
        valores["u"] = _leer(m)
        for b in m.barras:
            ops.eleResponse(b.id, "localForce")
        r.marca("leer")
    elif tarea == "pdelta":
        _modelo(m, "PDelta")
        _carga(m, "G", 1)
        _carga(m, "H", 2)
        r.marca("montar")
        _analisis(m, "Newton")
        assert ops.analyze(1) == 0
        r.marca("calcular")
        valores["u"] = _leer(m)
    elif tarea == "modal":
        _modelo(m)
        r.marca("montar")
        if m.diafragmas:
            ops.constraints("Transformation")
        # El método iterativo no da todos los modos con masa; entonces sirve el denso.
        con_masa = sum(1 for a in m.masas.values() for v in a.values() if v)
        metodo = ("-fullGenLapack",) if modos >= con_masa else ()
        valores["periodos"] = [2 * math.pi / math.sqrt(w) for w in ops.eigen(*metodo, modos)]
        r.marca("calcular")
    else:
        raise NotImplementedError("sin una orden directa para el factor de pandeo")
    return valores, r.tiempos
