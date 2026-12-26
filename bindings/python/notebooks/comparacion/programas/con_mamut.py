"""El propio motor, con las mismas etapas que los demás.

montar es la función de modelos.py: escribe el modelo con Structure. calcular incluye pasar el
documento al motor, analizar, sacar los diagramas y volver a Python."""
import mamut_engine as me

from comun import AMORTIGUA, PARTES, PASO, Reloj, empuje

NOMBRE = "mamut-engine"


def version() -> str:
    return me.version()["engine_version"]


def resolver(funcion, tarea, modos=6):
    r, valores = Reloj(), {}
    s = funcion()
    r.marca("montar")
    if tarea.startswith("estatico"):
        res = s.static_linear()
        r.marca("calcular")
        caso = res.case(tarea.split(":")[1])
        valores["u"] = {n.id: n.displacements[:3] for n in caso.nodes}
        [m.end_forces for m in caso.members]
        r.marca("leer")
    elif tarea == "pdelta":
        # Aquí y en pandeo, una parte por barra: la misma malla que los demás.
        res = s.p_delta("G", "H", member_parts=1)
        r.marca("calcular")
        caso = res.combination("pDelta")
        valores["u"] = {n.id: n.displacements[:3] for n in caso.nodes}
    elif tarea == "pandeo":
        valores["factor"] = s.buckling("P", 1, member_parts=1).buckling_modes[0].factor
        r.marca("calcular")
    elif tarea.startswith("pushover"):
        nudo, final, paso = empuje(tarea)
        curva = s.pushover("H", (nudo, "Ux"), [final], step=paso, gravity=["P"],
                           second_order=False).pushover
        r.marca("calcular")
        fuerza = me.units.Units(s.units).to_si(1.0, "force")
        valores["curva"] = ([p.displacement for p in curva.steps],
                            [p.lateral_force * fuerza for p in curva.steps])
    elif tarea.startswith("historia"):
        from modelos import suelo

        nudos = [int(n) for n in tarea.split(":")[1].split(",")]
        res = s.time_history(
            motions=[((1, 0, 0), suelo())], time_step=PASO, nodes=nudos, static_loads=["G"],
            direct={"substeps": PARTES}, nonlinear={"rayleigh": {"mass": AMORTIGUA}}).time_history
        assert res.stopped is None, res.stopped
        r.marca("calcular")
        valores["historia"] = {n: [u[0] for u in res.node(n).displacements] for n in nudos}
    else:
        res = s.modal(modos)
        r.marca("calcular")
        valores["periodos"] = [m.period for m in res.modes[:modos]]
    # Las traslaciones salen en la unidad del modelo; aquí se comparan en m.
    if "u" in valores:
        metro = me.units.Units(s.units).to_si(1.0, "length")
        valores["u"] = {n: tuple(v * metro for v in u) for n, u in valores["u"].items()}
    return valores, r.tiempos
