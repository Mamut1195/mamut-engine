"""Lo que comparten los programas: leer el modelo, repetir y medir.

Todos los programas reciben el documento engine-input/1 de modelos.py, en SI (N, m, kg, s). Así
el modelo se escribe una sola vez. Cada programa tiene una función resolver(doc, tarea, modos)
que devuelve (valores, tiempos):

- valores: "u", desplazamientos {nudo: (ux, uy, uz)}; "periodos"; "factor" de pandeo; "curva",
  (desplazamientos, fuerzas) de un pushover; o "historia", {nudo: ux en cada instante}.
- tiempos, en s: montar, desde el documento hasta el modelo del programa; calcular, el análisis;
  y leer, sacar todos los desplazamientos y las fuerzas de extremo de las barras.
"""
from __future__ import annotations

import math
from time import perf_counter


def empuje(tarea: str) -> tuple[int, float, float]:
    """Nudo, desplazamiento final y paso, en m, de "pushover:nudo:final:paso". Empuja según X."""
    _, nudo, final, paso = tarea.split(":")
    return int(nudo), float(final), float(paso)


def sin_no_lineal(tarea: str) -> None:
    """Para los programas que aquí no llevan estos casos."""
    if tarea.startswith(("pushover", "historia")):
        raise NotImplementedError("caso no lineal: aquí solo se ha preparado para OpenSees")


# Suelo de "historia:nudo,nudo": amortiguamiento proporcional a la masa, 1/s, y partes del paso.
AMORTIGUA, PARTES, PASO = 0.2, 4, 0.01


class Reloj:
    """Tiempos de las tres etapas."""

    def __init__(self) -> None:
        self.tiempos: dict[str, float] = {}
        self._antes = perf_counter()

    def marca(self, etapa: str) -> None:
        ahora = perf_counter()
        self.tiempos[etapa] = ahora - self._antes
        self._antes = ahora


def cruz(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unitario(a):
    n = math.sqrt(sum(v * v for v in a))
    return tuple(v / n for v in a)


class Barra:
    """Barra con sus propiedades y sus ejes locales: x de i a j; y = z x x."""

    def __init__(self, m, nudos, secciones, leyes, plano):
        self.id, (self.i, self.j) = m["id"], m["nodes"]
        self.nombre = m["section"]
        self.seccion, self.ley = secciones[m["section"]], leyes.get(m["law"], {})
        a, b = nudos[self.i], nudos[self.j]
        d = tuple(q - p for p, q in zip(a, b))
        self.L = math.sqrt(sum(v * v for v in d))
        self.x = unitario(d)
        if plano:
            self.z = (0.0, 0.0, 1.0)
        else:
            v = m["orientation"]
            self.z = unitario(tuple(p - sum(s * t for s, t in zip(v, self.x)) * q
                                    for p, q in zip(v, self.x)))
        self.y = cruz(self.z, self.x)

    def local(self, q):
        """Componentes locales de un vector global."""
        return tuple(sum(a * b for a, b in zip(eje, q)) for eje in (self.x, self.y, self.z))


class Modelo:
    """El documento, listo para recorrerlo."""

    def __init__(self, doc: dict) -> None:
        m = doc["model"]
        self.plano = m["nodes"][0]["dim"] == "D2"
        self.nudos = {n["id"]: tuple(n["coordinates"]) for n in m["nodes"]}
        secciones = {s["id"]: {p["name"]: p["value"] for p in s["properties"]}
                     for s in m["sections"]}
        self.leyes = {x["name"]: {p["name"]: p["value"] for p in x["parameters"]}
                      for x in m["laws"]}
        self.barras = [Barra(b, self.nudos, secciones, self.leyes, self.plano)
                       for b in m["members"]]
        self.por_id = {b.id: b for b in self.barras}
        self.apoyos: dict[int, set[str]] = {}
        for s in m["supports"]:
            self.apoyos.setdefault(s["node"], set()).update(s["restrained"])
        self.masas = {a["node"]: {v["dof"]: v["value"] for v in a["values"]}
                      for a in m["masses"]}
        self.laminas = m.get("shells", [])
        self.fibras = {s["id"]: s["fibers"] for s in m["sections"] if "fibers" in s}
        self.fisuradas = {s["id"]: s["reinforced"] for s in m.get("shell_sections", [])}
        self.aisladores, self.muelles = m.get("isolators", []), m.get("springs", [])
        self.diafragmas = m.get("diaphragms", [])
        self.casos = {c["name"]: c for c in doc["cases"]}

    def exigir_masa_igual(self):
        """Para los programas que ponen la misma masa en todas las direcciones."""
        ejes = ("Ux", "Uy") if self.plano else ("Ux", "Uy", "Uz")
        if any(len({a.get(e, 0.0) for e in ejes}) > 1 for a in self.masas.values()):
            raise NotImplementedError("sin masa distinta en cada dirección")

    def cargas(self, caso: str):
        """Fuerzas de nudo {nudo: [fx, fy, fz, mx, my, mz]} y uniformes {barra: (qx, qy, qz)}.

        La carga por área de una lámina plana va por cuartos a sus nudos."""
        c, nudos = self.casos[caso], {}
        for carga in c["loads"]:
            f = nudos.setdefault(carga["node"], [0.0] * 6)
            for v in carga["values"]:
                f[("Ux", "Uy", "Uz", "Rx", "Ry", "Rz").index(v["dof"])] += v["value"]
        por_id = {s["id"]: s for s in self.laminas}
        for carga in c.get("surface_loads", []):
            esquinas = por_id[carga["shell"]]["nodes"]
            a, b, d, e = (self.nudos[n] for n in esquinas)
            n = cruz(tuple(q - p for p, q in zip(a, d)), tuple(q - p for p, q in zip(b, e)))
            area = math.sqrt(sum(v * v for v in n)) / 2
            for nudo in esquinas:
                f = nudos.setdefault(nudo, [0.0] * 6)
                for k in range(3):
                    f[k] += carga["force_per_area"][k] * area / 4
        uniformes = {q["member"]: tuple(q["force_per_length"]) for q in c.get("member_loads", [])}
        return nudos, uniformes
