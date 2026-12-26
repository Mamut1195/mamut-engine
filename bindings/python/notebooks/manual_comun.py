"""Lo que comparten los cuadernos del manual: estilo de los gráficos, tablas y comprobaciones."""
import math

import matplotlib.pyplot as plt
import numpy as np

import mamut_engine as me

__all__ = ["AZUL", "GRIS", "ROJO", "VERDE", "compara", "math", "me", "np", "plt", "resumen", "tabla"]

plt.rcParams.update({"figure.figsize": (8, 4), "figure.dpi": 110, "axes.grid": True,
                     "grid.alpha": 0.3, "axes.spines.top": False, "axes.spines.right": False})
AZUL, ROJO, VERDE, GRIS = "#1f5fa8", "#c0392b", "#2e8b57", "#777777"

COMPROBACIONES: list[tuple[str, float, float]] = []  # (qué, diferencia, tolerancia)


def compara(que, motor, mano, unidad="", tol=1e-6, de="a mano"):
    """Escribe el valor del motor y el de contraste. Falla si difieren más que tol, relativa."""
    diferencia = motor / mano - 1
    print(f"{que:<46} motor {motor:>12.6g}   {de} {mano:>12.6g} {unidad:<7} "
          f"diferencia {diferencia:+.1e}")
    assert abs(diferencia) <= tol, f"{que}: difiere {diferencia:.2e}, más que {tol:g}"
    COMPROBACIONES.append((que, diferencia, tol))


def resumen(cuantas=5):
    """Cuenta las comprobaciones de este cuaderno y escribe las de mayor diferencia."""
    print(f"{len(COMPROBACIONES)} comprobaciones superadas. Las de mayor diferencia:")
    for que, diferencia, tol in sorted(COMPROBACIONES, key=lambda c: -abs(c[1]))[:cuantas]:
        print(f"{100 * diferencia:+8.3f} %   (tolerancia {100 * tol:g} %)   {que}")


def tabla(columnas, filas):
    """Tabla de Markdown."""
    from IPython.display import Markdown, display

    lineas = [columnas, ["---"] * len(columnas), *filas]
    display(Markdown("\n".join("| " + " | ".join(map(str, f)) + " |" for f in lineas)))
