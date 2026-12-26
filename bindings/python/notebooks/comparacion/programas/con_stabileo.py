"""Stabileo, por el paquete de npm stabileo-engine, que lleva su motor en WebAssembly.

STABILEO es la ruta de su dist/index.js. Usa kN, m y MPa, y el plano x-z en 2D. Su análisis
devuelve todos los desplazamientos y fuerzas de una vez: calcular ya incluye leer. El paso del
modelo de Python a Node no se cuenta."""
import atexit
import json
import os
from pathlib import Path
import subprocess

from comun import Modelo, Reloj, sin_no_lineal

NOMBRE = "Stabileo (stabileo-engine)"
_proceso = None
_version = ""


def _node():
    global _proceso, _version
    if _proceso is None:
        _proceso = subprocess.Popen(
            ["node", Path(__file__).with_suffix(".mjs"), os.environ["STABILEO"]],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        atexit.register(lambda: (_proceso.kill(), _proceso.wait()))
        _version = json.loads(_proceso.stdout.readline())["version"]
    return _proceso


def version() -> str:
    _node()
    return _version


def _pedir(metodo, *args):
    p = _node()
    p.stdin.write(json.dumps({"metodo": metodo, "args": args}) + "\n")
    p.stdin.flush()
    r = json.loads(p.stdout.readline())
    if "error" in r:
        raise RuntimeError(r["error"])
    return r["resultado"], r["segundos"]


def _entrada(m: Modelo, casos):
    if m.diafragmas:
        raise NotImplementedError("sin traducir el diafragma")
    leyes = {n: k for k, n in enumerate(m.leyes, 1)}
    e = {"nodes": {}, "materials": {}, "sections": {}, "elements": {}, "supports": {},
         "loads": []}
    # Los números empiezan en 1.
    num = {n: k for k, n in enumerate(m.nudos, 1)}
    for n, (x, y, z) in m.nudos.items():
        e["nodes"][num[n]] = {"id": num[n], **({"x": x, "z": y} if m.plano else
                                                {"x": x, "y": y, "z": z})}
    for n, k in leyes.items():
        p = m.leyes[n]
        e["materials"][k] = {"id": k, "e": p["E"] / 1e6,
                             "nu": p["E"] / (2 * p.get("G", p["E"] / 2)) - 1}
    secciones = {}
    for b in m.barras:
        s = b.seccion
        if id(s) not in secciones:
            k = secciones[id(s)] = len(secciones) + 1
            propias = {"iz": s["I"]} if m.plano else {"iy": s["Iy"], "iz": s["Iz"], "j": s["J"]}
            if "Asy" in s:
                propias["asY"] = s["Asy"]
            e["sections"][k] = {"id": k, "a": s["A"], **propias}
        ley = next(k for n, k in leyes.items() if m.leyes[n] is b.ley)
        barra = {"id": b.id, "type": "frame", "nodeI": num[b.i], "nodeJ": num[b.j],
                 "materialId": ley, "sectionId": secciones[id(s)]}
        if not m.plano:
            barra |= dict(zip(("localYx", "localYy", "localYz"), b.y))
        e["elements"][b.id] = barra
    if m.laminas:
        e["quads"] = {q["id"]: {"id": q["id"], "nodes": [num[n] for n in q["nodes"]],
                                "materialId": leyes[q["law"]], "thickness": q["thickness"]}
                      for q in m.laminas}
    tipos = {frozenset({"Ux", "Uy", "Rz"}): "fixed", frozenset({"Ux", "Uy"}): "pinned",
             frozenset({"Uy"}): "rollerX", frozenset({"Ux"}): "rollerZ"}
    for k, (n, s) in enumerate(m.apoyos.items(), 1):
        if m.plano:
            e["supports"][k] = {"id": k, "nodeId": num[n], "type": tipos[frozenset(s)]}
        else:
            e["supports"][k] = {"nodeId": num[n], **{a: g in s for a, g in zip(
                ("rx", "ry", "rz", "rrx", "rry", "rrz"), ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz"))}}
    for caso in casos:
        nudos, uniformes = m.cargas(caso)
        for n, f in nudos.items():
            f = [v / 1e3 for v in f]
            datos = ({"fx": f[0], "fz": f[1], "my": f[5]} if m.plano else
                     dict(zip(("fx", "fy", "fz", "mx", "my", "mz"), f)))
            e["loads"].append({"type": "nodal", "data": {"nodeId": num[n], **datos}})
        for id_, q in uniformes.items():
            x, y, z = (v / 1e3 for v in m.por_id[id_].local(q))
            if abs(x) > 1e-12 * max(abs(y), abs(z)):
                raise NotImplementedError("sin carga repartida a lo largo de la barra")
            datos = {"qI": y, "qJ": y} if m.plano else {"qYI": y, "qYJ": y, "qZI": z, "qZJ": z}
            e["loads"].append({"type": "distributed", "data": {"elementId": id_, **datos}})
    return e, {k: n for n, k in num.items()}


def resolver(doc, tarea, modos=6):
    sin_no_lineal(tarea)
    if tarea == "modal":
        raise NotImplementedError("la masa solo sale de la densidad, sin masas de nudo")
    r, valores = Reloj(), {}
    m = Modelo(doc)
    dim = "2D" if m.plano else "3D"
    casos = {"pdelta": ["G", "H"], "pandeo": ["P"]}.get(tarea) or [tarea.split(":")[1]]
    entrada, nombre = _entrada(m, casos)
    r.marca("montar")
    if tarea == "pandeo":
        res, s = _pedir("solveBuckling" + dim, entrada, 1)
        valores["factor"] = res["modes"][0]["loadFactor"]
    else:
        if tarea == "pdelta":
            res, s = _pedir("solvePDelta" + dim, entrada, 50, 1e-10)
            if not res["converged"]:
                raise RuntimeError("P-Delta no converge")
            res = res["results"]
        else:
            res, s = _pedir("solve" + dim, entrada)
        valores["u"] = {nombre[d["nodeId"]]: (d["ux"], d["uz"], 0.0) if m.plano else
                        (d["ux"], d["uy"], d["uz"]) for d in res["displacements"]}
    r.tiempos["calcular"] = s
    return valores, r.tiempos
