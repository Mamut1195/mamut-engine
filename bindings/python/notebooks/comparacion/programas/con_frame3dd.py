"""Frame3DD, por su ejecutable y sus archivos de texto. FRAME3DD es la ruta del ejecutable.

Escribe los desplazamientos con seis decimales. Por eso el modelo va en N, mm y t: así son
millonésimas de milímetro."""
import os
from pathlib import Path
import re
import subprocess
import tempfile

from comun import Modelo, Reloj, sin_no_lineal

NOMBRE = "Frame3DD"
RUTA = os.environ.get("FRAME3DD", "frame3dd")


def version() -> str:
    hecho = subprocess.run([RUTA, "-a"], capture_output=True, text=True)
    encontrada = re.search(r"version:\s*(\S+)", hecho.stdout + hecho.stderr)
    assert encontrada
    return encontrada[1]


def _entrada(m: Modelo, casos, cortante, geometrica, modos) -> str:
    if m.laminas:
        raise NotImplementedError("sin láminas")
    if m.diafragmas:
        raise NotImplementedError("sin diafragma rígido")
    numero = {n: k for k, n in enumerate(m.nudos, 1)}
    t = ["comparacion", str(len(numero))]
    t += [f"{numero[n]} {1e3 * x!r} {1e3 * y!r} {1e3 * z!r} 0" for n, (x, y, z) in m.nudos.items()]
    apoyos = []
    for n in m.nudos:
        s = m.apoyos.get(n, set()) | ({"Uz", "Rx", "Ry"} if m.plano else set())
        if s:
            apoyos.append(" ".join([str(numero[n])] + [
                str(int(g in s)) for g in ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz")]))
    t += [str(len(apoyos)), *apoyos, str(len(m.barras))]
    for k, b in enumerate(m.barras, 1):
        s, e = b.seccion, b.ley
        g = e.get("G", e["E"] / 2)
        if m.plano:
            inercias = (s["I"], s["I"], s["I"])
        else:
            inercias = (s["J"], s["Iy"], s["Iz"])
        area = s.get("Asy", s["A"])
        t.append(" ".join(map(str, (
            k, numero[b.i], numero[b.j], 1e6 * s["A"], 1e6 * area, 1e6 * area,
            *(1e12 * v for v in inercias), 1e-6 * e["E"], 1e-6 * g, 0,
            1e-20))))  # La masa va en los nudos, pero exige una densidad positiva.
    t += [str(int(cortante)), str(int(geometrica)), "1", "1", "-1", "1", "0 0 0"]
    nudos, uniformes = {}, {}
    for caso in casos:
        a, b = m.cargas(caso)
        for n, f in a.items():
            nudos[n] = [p + q for p, q in zip(nudos.get(n, [0.0] * 6), f)]
        uniformes.update(b)
    if not nudos and not uniformes:  # Exige alguna carga, también para los modos.
        nudos[m.barras[-1].j] = [1.0, 0, 0, 0, 0, 0]
    orden = {b.id: k for k, b in enumerate(m.barras, 1)}
    t += [str(len(nudos))] + [f"{numero[n]} " + " ".join(repr(v * u) for v, u in zip(f, (1, 1, 1, 1e3, 1e3, 1e3)))
                                for n, f in nudos.items()]
    t.append(str(len(uniformes)))
    for id, q in uniformes.items():
        # Sin giro, el eje z local de una viga horizontal es vertical.
        t.append(f"{orden[id]} " + " ".join(repr(1e-3 * v) for v in m.por_id[id].local(q)))
    t += ["0", "0", "0", "0", str(modos)]
    if modos:
        t += ["1", "1", "1e-6", "0", "1", str(len(m.masas))]
        t += [f"{numero[n]} {1e-3 * a['Ux']!r} 0 0 0" for n, a in m.masas.items()]
        t += ["0", "0", "0", "0"]
    return "\n".join(t) + "\n"


def resolver(doc, tarea, modos=6):
    sin_no_lineal(tarea)
    r, valores = Reloj(), {}
    m = Modelo(doc)
    if tarea == "pandeo":
        raise NotImplementedError("sin factor de pandeo")
    modal = tarea == "modal"
    casos = {"pdelta": ["G", "H"]}.get(tarea) or (
        [] if modal else [tarea.split(":")[1]])
    if modal:
        m.exigir_masa_igual()
    texto = _entrada(m, casos, any("Asy" in b.seccion for b in m.barras), tarea == "pdelta",
                     modos if modal else 0)
    with tempfile.TemporaryDirectory() as carpeta:
        entrada, salida = Path(carpeta, "m.3dd"), Path(carpeta, "s.out")
        entrada.write_text(texto)
        r.marca("montar")
        hecho = subprocess.run([RUTA, "-i", entrada, "-o", salida, "-q"], capture_output=True,
                               text=True, env={**os.environ, "FRAME3DD_OUTDIR": carpeta})
        r.marca("calcular")
        if hecho.returncode not in (0, 182):  # 182: aviso de deformación grande.
            raise RuntimeError(f"código {hecho.returncode}: {hecho.stderr.strip()[-300:]}")
        if modal:
            valores["periodos"] = sorted((1 / float(v) for v in re.findall(
                r"MODE\s+\d+:\s+f=\s*(\S+)\s*Hz", salida.read_text())),
                reverse=True)[:modos]
        else:
            tabla = salida.read_text().split("N O D E   D I S P L A C E M E N T S")[1]
            tabla = tabla.split("F R A M E   E L E M E N T")[0]
            nombres = list(m.nudos)
            valores["u"] = dict.fromkeys(nombres, (0.0, 0.0, 0.0))
            for fila in re.findall(r"^\s*(\d+)\s+(\S+)\s+(\S+)\s+(\S+)", tabla, re.M):
                valores["u"][nombres[int(fila[0]) - 1]] = tuple(1e-3 * float(v)
                                                              for v in fila[1:])
        r.marca("leer")
    return valores, r.tiempos
