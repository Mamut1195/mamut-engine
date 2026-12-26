"""OpenSees 3, por OpenSeesPy."""
import math
import os

import openseespy.opensees as ops

from comun import AMORTIGUA, PARTES, PASO, Modelo, Reloj, empuje

NOMBRE = "OpenSees (OpenSeesPy)"
# El más rápido en el edificio entre SparseSYM, UmfPack, SuperLU, ProfileSPD y BandSPD. En los
# modos se deja el método de OpenSees por defecto: con SparseSYM salen mal y con UmfPack tarda más.
SOLVER = os.environ.get("OPS_SOLVER", "SparseSYM")
# En los casos no lineales, el más rápido de los que convergen entre ProfileSPD, BandSPD, BandGeneral,
# UmfPack, SuperLU y SparseSYM; y entre Newton, KrylovNewton y ModifiedNewton, este último solo
# gana en la historia.
NO_LINEAL = os.environ.get("OPS_NO_LINEAL", "ProfileSPD")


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
    en_barras = {n for b in m.barras for n in (b.i, b.j)}
    for n in maestros - en_barras:  # Fuera del plano, el maestro no toca nada.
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
        if b.nombre in m.fibras:
            _barra_de_fibras(m, b, t)
        elif plano and "Asy" in s:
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


LOBATTO = ((0.0, 1 / 42), (0.0848880518607165, 0.1384130236807830), (0.2655756032646429, 0.2158726906049313),
           (0.5, 0.2438095238095238), (0.7344243967353571, 0.2158726906049313),
           (0.9151119481392835, 0.1384130236807830), (1.0, 1 / 42))


def _ley(ley, etiqueta, estira=1.0):
    """Ley de un material. estira alarga la bajada del hormigón, que se junta en una sección."""
    if "fc" in ley:
        ops.uniaxialMaterial("Concrete01", etiqueta, -ley["fc"], -ley["ec0"], -ley["fcu"],
                             -(ley["ec0"] + (ley["ecu"] - ley["ec0"]) * estira))
    else:
        ops.uniaxialMaterial("Steel01", etiqueta, ley["fy"], ley["E"], ley["b"])


def _barra_de_fibras(m: Modelo, b, t: int):
    """forceBeamColumn con los siete puntos de Lobatto que usa mamut-engine. Como él, estira la
    bajada del hormigón en crushing_length / (peso del punto x L): si no, el daño dependería de
    la malla."""
    f, puntos = m.fibras[b.nombre], []
    for n, (_, peso) in enumerate(LOBATTO):
        base = 1000 * b.id + 10 * n
        etiquetas = {nombre: base + k for k, nombre in enumerate(m.leyes)}
        for nombre, ley in m.leyes.items():
            _ley(ley, etiquetas[nombre], f["crushing_length"] / (peso * b.L))
        ops.section("Fiber", base)
        for p in f["patches"]:
            ops.patch("rect", etiquetas[p["law"]], p["strips"], 1, p["y"][0], p["z"][0], p["y"][1],
                      p["z"][1])
        for h in f["bars"]:
            ops.fiber(h["y"], 0.0, h["area"], etiquetas[h["law"]])
        puntos.append(base)
    ops.beamIntegration("UserDefined", b.id, 7, *puntos, *(x for x, _ in LOBATTO),
                        *(w for _, w in LOBATTO))
    ops.element("forceBeamColumn", b.id, b.i, b.j, t, b.id, "-iter", 30, 1e-12)


def _muro(m: Modelo, partes: int = 12, fibras: int = 40):
    """El muro como una columna de elementos MVLEM: fibras verticales y un muelle de cortante.

    No es el modelo de láminas de mamut-engine: aquí las secciones siguen planas y el cortante es
    elástico. Lleva las mismas leyes, barras, axil y dimensiones, y elementos de la altura que se
    aplasta, crushing_length."""
    (r,) = m.fisuradas.values()
    xs, zs = [[p[k] for p in m.nudos.values()] for k in (0, 2)]
    largo, alto = max(xs) - min(xs), max(zs) - min(zs)
    ops.wipe()
    ops.model("basic", "-ndm", 2, "-ndf", 3)
    for i in range(partes + 1):
        ops.node(i, 0.0, alto * i / partes)
    ops.fix(0, 1, 1, 1)
    vertical = next(b for b in r["bars"] if abs(b["angle"]) > 1)
    _ley(r["concrete"], 1)
    _ley(m.leyes[vertical["law"]], 2)
    modulo = 2 * r["concrete"]["fc"] / r["concrete"]["ec0"]
    ops.uniaxialMaterial("Elastic", 3, modulo / 2.4 * 5 / 6 * largo * r["thickness"] / (alto / partes))
    for i in range(partes):
        ops.element("MVLEM", i + 1, 0.0, i, i + 1, fibras, 0.4, "-thick", *[r["thickness"]] * fibras,
                    "-width", *[largo / fibras] * fibras,
                    "-rho", *[vertical["area"] / r["thickness"]] * fibras,
                    "-matConcrete", *[1] * fibras, "-matSteel", *[2] * fibras, "-matShear", 3)
    nudos, _ = m.cargas("P")
    ops.timeSeries("Linear", 1)
    ops.pattern("Plain", 1, 1)
    ops.load(partes, 0.0, sum(f[2] for f in nudos.values()), 0.0)
    nudos, _ = m.cargas("H")
    ops.timeSeries("Linear", 2)
    return partes, sum(f[0] for f in nudos.values())


def _aisladores(m: Modelo):
    """Goma con plomo: elastomericBearingPlasticity de longitud cero, del suelo a su nudo."""
    ops.uniaxialMaterial("Elastic", 1, 1.0)  # giros, casi libres; en N·m/rad
    for k, a in enumerate(m.aisladores):
        if a["kind"] != "lead_rubber":
            raise NotImplementedError("solo se ha escrito la goma con plomo")
        (arriba,), abajo = a["nodes"], a["id"]
        ops.node(abajo, *m.nudos[arriba])
        ops.fix(abajo, 1, 1, 1, 1, 1, 1)
        ops.uniaxialMaterial("Elastic", 2 + k, a["vertical_stiffness"])
        ops.element("elastomericBearingPlasticity", a["id"], abajo, arriba, a["initial_stiffness"],
                    a["strength"], a["stiffness"] / a["initial_stiffness"], 0.0, 1.0, "-P", 2 + k,
                    "-T", 1, "-My", 1, "-Mz", 1, "-orient", 0, 0, 1, 1, 0, 0)
    for s in m.muelles:
        (nudo,), eje = s["nodes"], ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz").index(s["dof"]) + 1
        ops.uniaxialMaterial("Elastic", s["id"], s["k"])
        ops.node(s["id"], *m.nudos[nudo])
        ops.fix(s["id"], 1, 1, 1, 1, 1, 1)
        ops.element("zeroLength", s["id"], s["id"], nudo, "-mat", s["id"], "-dir", eje)


def _pushover(m: Modelo, tarea: str, r: Reloj):
    nudo, final, paso = empuje(tarea)
    if m.fisuradas:
        nudo, total = _muro(m)
        cargas = {nudo: (total, 0.0, 0.0)}
    else:
        _modelo(m)
        _carga(m, "P", 1)
        cargas = {n: (f[0], f[1], f[5]) for n, f in m.cargas("H")[0].items()}
        total = sum(f[0] for f in cargas.values())
        ops.timeSeries("Linear", 2)
    r.marca("montar")
    ops.constraints("Plain")
    ops.numberer("RCM")
    ops.system(NO_LINEAL)
    ops.test("NormDispIncr", 1e-9, 50)
    ops.algorithm("Newton")
    ops.integrator("LoadControl", 0.1)
    ops.analysis("Static")
    assert ops.analyze(10) == 0, "sin equilibrio con el axil"
    ops.loadConst("-time", 0.0)
    ops.pattern("Plain", 2, 2)
    for n, f in cargas.items():
        ops.load(n, *f)
    u, F = [ops.nodeDisp(nudo, 1)], [0.0]
    ops.integrator("DisplacementControl", nudo, 1, paso)
    for _ in range(round(final / paso)):
        if ops.analyze(1) != 0:
            break
        u.append(ops.nodeDisp(nudo, 1))
        F.append(ops.getTime() * total)
    r.marca("calcular")
    return u, F


def _historia(m: Modelo, tarea: str, r: Reloj):
    from modelos import suelo

    nudos = [int(n) for n in tarea.split(":")[1].split(",")]
    _modelo(m)
    _aisladores(m)
    _carga(m, "G", 1)
    a = suelo()
    ops.timeSeries("Path", 2, "-dt", PASO, "-values", *a, "-factor", 1.0)
    r.marca("montar")
    ops.constraints("Transformation")
    ops.numberer("RCM")
    ops.system(NO_LINEAL)
    ops.test("NormDispIncr", 1e-10, 50)
    ops.algorithm("Newton")
    ops.integrator("LoadControl", 1.0)
    ops.analysis("Static")
    assert ops.analyze(1) == 0, "sin equilibrio con el peso"
    ops.loadConst("-time", 0.0)
    ops.wipeAnalysis()
    ops.rayleigh(AMORTIGUA, 0.0, 0.0, 0.0)
    ops.pattern("UniformExcitation", 2, 1, "-accel", 2)
    ops.constraints("Transformation")
    ops.numberer("RCM")
    ops.system(NO_LINEAL)
    ops.test("NormDispIncr", 1e-10, 50)
    ops.algorithm("ModifiedNewton")
    ops.integrator("Newmark", 0.5, 0.25)
    ops.analysis("Transient")
    historia = {n: [ops.nodeDisp(n, 1)] for n in nudos}
    for _ in a[1:]:
        assert ops.analyze(PARTES, PASO / PARTES) == 0, "sin equilibrio en el sismo"
        for n in nudos:
            historia[n].append(ops.nodeDisp(n, 1))
    r.marca("calcular")
    return historia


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
    elif tarea.startswith("pushover"):
        valores["curva"] = _pushover(m, tarea, r)
    elif tarea.startswith("historia"):
        valores["historia"] = _historia(m, tarea, r)
    else:
        raise NotImplementedError("sin una orden directa para el factor de pandeo")
    return valores, r.tiempos
