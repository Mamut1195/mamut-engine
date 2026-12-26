"""Ejecuta los modelos en cada programa instalado y guarda valores y tiempos en resultados.csv.

    python medir.py                      todos los programas y casos
    python medir.py con_pynite           solo ese
    python medir.py con_opensees --caso cubierta_8

Cada pareja de programa y caso corre en su propio proceso, con un hilo. La primera vuelta no
cuenta; de las demás sale la mediana. Las filas de otros programas y de otras máquinas no se
tocan. Cada fila anota la carga de la máquina: load, la media de un minuto de `uptime` al empezar,
que incluye la medición anterior; y other_cores, los núcleos que ocuparon otros procesos mientras
medía. Si alguna es alta, avisa: ese tiempo no vale. Rutas: FRAME3DD, el ejecutable de Frame3DD, y STABILEO, el dist/index.js de stabileo-engine.
"""
from __future__ import annotations

import argparse
import csv
import importlib
import json
import math
import os
from pathlib import Path
import platform
import signal
from statistics import median
import subprocess
import sys
from time import perf_counter

AQUI = Path(__file__).resolve().parent
sys.path[:0] = [str(AQUI), str(AQUI / "programas")]
RESULTADOS, SIN_DATOS = AQUI / "resultados.csv", AQUI / "sin_datos.csv"
COLUMNAS = ["program", "version", "model", "quantity", "value", "unit", "seconds", "computer",
            "source", "build_seconds", "read_seconds", "threads", "runs", "load", "other_cores"]
PROGRAMAS = ("con_mamut", "con_opensees", "con_pynite", "con_frame3dd", "con_stabileo")
LAMINAS_OPENSEES = ("ShellMITC4", "ShellDKGQ", "ASDShellQ4")
PULGADA, PIE = 0.0254, 0.3048
TAMAÑOS = ((2, 2), (4, 4), (6, 8), (8, 12), (10, 20))
FIBRAS, AISLADOS = ((1, 1), (2, 3), (3, 6)), ((2, 3), (4, 6))  # vanos y pisos
LIMITE = 300  # s por proceso
CARGA_ALTA = 1.5  # La medición anterior deja hasta 1.
OTROS_ALTO = 0.3  # núcleos
VUELTAS, TOPE = 7, 60  # Siete vueltas, o las que quepan en 60 s, y al menos una.


def _en(curva, x):
    """Fuerza de un pushover en el desplazamiento x; nan si no llegó."""
    for (u0, f0), (u1, f1) in zip(zip(*curva), list(zip(*curva))[1:]):
        if u0 <= x + 1e-12 and x <= u1 + 1e-9 and u1 > u0:
            return f0 + (f1 - f0) * min(1.0, (x - u0) / (u1 - u0))
    return math.nan


def _casos():
    """{nombre: (función y argumentos, tarea, modos, [(cantidad, unidad, valor(resultado))])}"""
    def u(nudo, eje, unidad="m", metros=1.0):
        return [(f"u{'xyz'[eje]} nudo {nudo}", unidad, lambda v: v["u"][nudo][eje] / metros)]

    def periodos(n):
        return [(f"T{k + 1}", "s", lambda v, k=k: v["periodos"][k]) for k in range(n)]

    c = {
        "voladizo": (("voladizo",), "estatico:Q", 0, u(2, 1)),
        "portico_simple": (("portico_simple",), "estatico:Q", 0, u(5, 1, "in", PULGADA)),
        "portico_pandeo": (("portico_pandeo",), "pandeo", 0,
                           [("carga crítica", "kip", lambda v: v["factor"])]),
        "portico_7_pisos": (("portico_7_pisos",), "estatico:LAT", 0, u(22, 0, "in", PULGADA)),
        "portico_7_pisos_modos": (("portico_7_pisos",), "modal", 7, periodos(7)),
        "bathe_wilson": (("bathe_wilson",), "modal", 3, [
            (f"ω² {k + 1}", "1/s²", lambda v, k=k: (2 * math.pi / v["periodos"][k]) ** 2)
            for k in range(3)]),
        "edificio_2_pisos": (("edificio_2_pisos",), "modal", 4, periodos(4)),
        "columna_pdelta": (("columna_pdelta",), "pdelta", 0, u(9, 0)),
        "voladizo_modos": (("voladizo_modos",), "modal", 3, periodos(3)),
    }
    for n in (1, 2, 4, 16):
        c[f"columna_pdelta_{n}"] = (("columna_pdelta", n), "pdelta", 0, u(n + 1, 0))
    for n in (4, 6, 8, 16, 32):
        c[f"cubierta_{n}"] = (("cubierta", n), "estatico:G", 0, u(0, 2, "ft", PIE))
    for n in (4, 16):
        c[f"placa_{n}"] = (("placa", n), "estatico:Q", 0, [
            ("flecha nudo 0", "in", lambda v: -v["u"][0][2] / PULGADA)])
    for (vanos, pisos), final in zip(FIBRAS, (0.10, 0.15, 0.20)):
        nudo = (vanos + 1) * (pisos + 1)
        c[f"fibras_{vanos}x{pisos}"] = (
            ("portico_fibras", vanos, pisos), f"pushover:{nudo}:{final}:0.001", 0,
            [("fuerza máxima", "kN", lambda v: max(v["curva"][1]) / 1000),
             *[(f"fuerza a {1000 * x:g} mm", "kN", lambda v, x=x: _en(v["curva"], x) / 1000)
               for x in (final / 10, final / 4, final / 2, 3 * final / 4, final)]])
    c["muro_fisurado"] = (("muro_fisurado",), "pushover:121:0.05:0.001", 0, [
        ("fuerza máxima", "kN", lambda v: max(v["curva"][1]) / 1000),
        *[(f"fuerza a {1000 * x:g} mm", "kN", lambda v, x=x: _en(v["curva"], x) / 1000)
          for x in (0.005, 0.01, 0.02, 0.03, 0.04, 0.05)]])
    for vanos, pisos in AISLADOS:
        planta = (vanos + 1) ** 2
        base, techo = 1, planta * (pisos + 1)
        c[f"aislado_{vanos}x{pisos}"] = (
            ("aislado", vanos, pisos), f"historia:{base},{techo}", 0,
            [(f"máximo de ux, nudo {n}", "m", lambda v, n=n: max(map(abs, v["historia"][n])))
             for n in (base, techo)])
    # El mismo edificio sin giro sobre los aisladores: explica la diferencia del anterior.
    c["aislado_2x3_sin_giro"] = (("aislado", 2, 3, False), *c["aislado_2x3"][1:])
    for vanos, pisos in TAMAÑOS:
        esquina = (vanos + 1) ** 2 * pisos + 1
        nombre, funcion = f"edificio_{vanos}x{pisos}", ("edificio", vanos, pisos)
        c[nombre] = (funcion, "estatico:Q", 0, u(esquina, 0))
        c[nombre + "_modos"] = (funcion, "modal", 6, periodos(6))
    return c


CASOS = _casos()


def maquina() -> str:
    modelo = next((x.split(":")[1].strip() for x in Path("/proc/cpuinfo").read_text().splitlines()
                   if x.startswith("model name")), "") if Path("/proc/cpuinfo").exists() else ""
    return f"{modelo or platform.processor() or platform.machine()}, {os.cpu_count()} núcleos"


def medir(programa: str, caso: str, lamina: str | None = None, vueltas: int = VUELTAS):
    """Repite un caso en este proceso: ([(cantidad, unidad, valor)], medianas por etapa, vueltas)."""
    import modelos

    m = importlib.import_module(programa)
    (nombre, *args), tarea, modos, cantidades = CASOS[caso]
    funcion = lambda: getattr(modelos, nombre)(*args)
    entrada = funcion if programa == "con_mamut" else (
        funcion().model({"method": "linearStatic"}).to_dict())
    extra = {"lamina": lamina} if lamina else {}
    todos, inicio = [], perf_counter()
    while len(todos) < vueltas + 1 and (len(todos) < 2 or perf_counter() - inicio < TOPE):
        valores, tiempos = m.resolver(entrada, tarea, modos, **extra)
        todos.append(tiempos)
    etapas = {e: median(t[e] for t in todos[1:]) for e in todos[0]}
    return [(q, unidad, float(f(valores))) for q, unidad, f in cantidades], etapas, len(todos) - 1


def _ocupado() -> float:
    """Segundos de CPU que han usado todos los procesos de la máquina; 0 si no es Linux."""
    ruta = Path("/proc/stat")
    if not ruta.exists():
        return 0.0
    usuario, bajo, sistema = map(int, ruta.read_text().split()[1:4])
    return (usuario + bajo + sistema) / os.sysconf("SC_CLK_TCK")


def _propio() -> float:
    t = os.times()
    return t.user + t.system + t.children_user + t.children_system


def _ejecutar(orden, entorno):
    """(resultado, carga al empezar, núcleos de otros procesos). Al pasar el límite mata también
    los procesos que abrió el hijo."""
    carga = os.getloadavg()[0] if hasattr(os, "getloadavg") else 0.0
    ocupado, propio, inicio = _ocupado(), _propio(), perf_counter()
    p = subprocess.Popen(orden, env=entorno, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         text=True, start_new_session=True)
    try:
        salida, error = p.communicate(timeout=LIMITE)
        r = (json.loads(salida.splitlines()[-1]) if p.returncode == 0 else
             {"motivo": f"código {p.returncode}: {error.strip()[-200:]}"})
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        return {"motivo": f"no terminó dos vueltas en {LIMITE} s"}, carga, 0.0
    otros = (_ocupado() - ocupado - (_propio() - propio)) / (perf_counter() - inicio)
    return r, carga, max(0.0, otros)


def _hijo(programa, caso, lamina):
    m = importlib.import_module(programa)
    try:
        filas, etapas, n = medir(programa, caso, lamina)
    except NotImplementedError as e:
        return {"motivo": str(e)}
    except Exception as e:
        return {"motivo": f"{type(e).__name__}: {e}"}
    return {"nombre": m.NOMBRE, "version": m.version(), "filas": filas,
            "etapas": etapas, "vueltas": n}


def leer(ruta):
    if not ruta.exists():
        return []
    with ruta.open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def _escribir(ruta, columnas, filas):
    with ruta.open("w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, columnas, lineterminator="\n")
        w.writeheader()
        w.writerows(filas)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    p.add_argument("programas", nargs="*", default=PROGRAMAS)
    p.add_argument("--caso", action="append", choices=CASOS)
    p.add_argument("--hilos", default="1")
    p.add_argument("--hijo", nargs=3, help=argparse.SUPPRESS)
    a = p.parse_args()
    if a.hijo:
        print("\n" + json.dumps(_hijo(a.hijo[0], a.hijo[1], a.hijo[2] if a.hijo[2] != "-" else None)))
        return
    entorno = {**os.environ, "OMP_NUM_THREADS": a.hilos, "OPENBLAS_NUM_THREADS": a.hilos,
               "MKL_NUM_THREADS": a.hilos}
    equipo = maquina()
    for programa in a.programas:
        for caso in a.caso or CASOS:
            con_laminas = caso.startswith(("cubierta", "placa"))
            laminas = LAMINAS_OPENSEES if programa == "con_opensees" and con_laminas else ("-",)
            for lamina in laminas:
                r, carga, otros = _ejecutar(
                    [sys.executable, __file__, "--hijo", programa, caso, lamina], entorno)
                if carga > CARGA_ALTA or otros > OTROS_ALTO:
                    print(f"AVISO: carga {carga:.2f} al empezar y {otros:.2f} núcleos ocupados por "
                          "otros procesos. Repita este caso.", flush=True)
                clave = programa if lamina == "-" else f"{programa} {lamina}"
                ausentes = [f for f in leer(SIN_DATOS)
                            if (f["program"], f["model"], f["threads"]) != (clave, caso, a.hilos)]
                if "motivo" in r:
                    print(clave, caso, "SIN DATOS:", r["motivo"], flush=True)
                    ausentes.append({"program": clave, "model": caso, "threads": a.hilos,
                                     "reason": r["motivo"]})
                    _escribir(SIN_DATOS, ["program", "model", "threads", "reason"], ausentes)
                    continue
                _escribir(SIN_DATOS, ["program", "model", "threads", "reason"], ausentes)
                nombre = r["nombre"] + ("" if lamina == "-" else f", {lamina}")
                e = r["etapas"]
                filas = [f for f in leer(RESULTADOS) if (
                    f["program"], f["model"], f["computer"], f["threads"]) != (
                        nombre, caso, equipo, a.hilos)]
                filas += [dict(zip(COLUMNAS, (
                    nombre, r["version"], caso, q, repr(v), unidad, f"{e['calcular']:.6g}", equipo,
                    "medir.py", f"{e['montar']:.6g}", f"{e['leer']:.6g}" if "leer" in e else "",
                    a.hilos, r["vueltas"], f"{carga:.2f}", f"{otros:.2f}"))) for q, unidad, v in r["filas"]]
                _escribir(RESULTADOS, COLUMNAS, filas)
                print(clave, caso, r["filas"][0], {k: round(v, 5) for k, v in e.items()},
                      f"carga {carga:.2f}, otros {otros:.2f}", flush=True)


if __name__ == "__main__":
    main()
