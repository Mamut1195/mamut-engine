"""El propio motor, con las mismas etapas que los demás.

montar es la función de modelos.py: escribe el modelo con Structure. calcular incluye pasar el
documento al motor, analizar, sacar los diagramas y volver a Python."""
import mamut_engine as me

from comun import Reloj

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
    else:
        res = s.modal(modos)
        r.marca("calcular")
        valores["periodos"] = [m.period for m in res.modes[:modos]]
    # Las traslaciones salen en la unidad del modelo; aquí se comparan en m.
    if "u" in valores:
        metro = me.units.Units(s.units).to_si(1.0, "length")
        valores["u"] = {n: tuple(v * metro for v in u) for n, u in valores["u"].items()}
    return valores, r.tiempos
