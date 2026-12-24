"""Modelos de comparación, con todos los números para repetirlos en otro programa.

Cada función devuelve una Structure sin analizar. Los datos de los modelos publicados son los de
su fuente, en sus unidades; la fuente está en resultados.csv y en el cuaderno.
"""
from __future__ import annotations

import math

import mamut_engine as me


def voladizo() -> me.Structure:
    """Voladizo de 4 m con 12 kN en la punta."""
    s = me.Structure(dim=2, units="kN-m")
    s.material("acero", E="200 GPa")
    s.section("viga", A="100 cm2", I="8000 cm4")
    s.node(1, (0, 0))
    s.node(2, (4, 0))
    s.member(1, (1, 2), "viga", "acero")
    s.fixed(1)
    s.node_load("Q", 2, fy=-12)
    return s


def portico_simple() -> me.Structure:
    """Pórtico de 288 in de luz y 144 in de alto con 0,1 kip/in en la viga. SAP2000, ejemplo 1-018.

    Apoyo fijo en el nudo 1 y deslizante en el 3. Nudo 5: centro de la viga. Asy es el área de
    cortante del ejemplo, con G = 11500 ksi."""
    s = me.Structure(dim=2, units="kip-in")
    s.material("acero", E=29900, G=11500)
    s.section("W8X31", A=9.12, I=110, Asy=2.28)
    for id, x, y in ((1, 0, 0), (2, 0, 144), (3, 288, 0), (4, 288, 144), (5, 144, 144)):
        s.node(id, (x, y))
    for id, ends in ((1, (1, 2)), (2, (3, 4)), (3, (2, 5)), (4, (5, 4))):
        s.member(id, ends, "W8X31", "acero")
    s.pinned(1)
    s.support(3, ("Uy",))
    for viga in (3, 4):
        s.uniform_load("Q", viga, (0, -0.1))
    return s


def portico_pandeo() -> me.Structure:
    """Pórtico biarticulado de 144 x 144 in con 1 kip en cada columna. SAP2000, ejemplo 1-019.

    Sin deformación axil ni de cortante: el área se multiplica por 100000, como en el ejemplo.
    E = 29000 ksi, el de su cálculo a mano; la figura del ejemplo dice 29900, y con ese valor no
    sale la carga que publica."""
    s = me.Structure(dim=2, units="kip-in")
    s.material("acero", E=29000)
    s.section("W8X31", A=9.12e5, I=110)
    for id, x, y in ((1, 0, 0), (2, 0, 144), (3, 144, 0), (4, 144, 144)):
        s.node(id, (x, y))
    for id, ends in ((1, (1, 2)), (2, (3, 4)), (3, (2, 4))):
        s.member(id, ends, "W8X31", "acero")
    s.pinned(1, 3)
    for nudo in (2, 4):
        s.node_load("P", nudo, fy=-1)
    s.allow_experimental()
    return s


# Espectro del ejemplo 1-022: El Centro 1940 N-S, 5 %, (periodo en s, aceleración en g).
ESPECTRO_1_022 = [
    (0.0769, 0.505311), (0.0795, 0.519598), (0.0800, 0.520045), (0.0833, 0.518093),
    (0.0870, 0.493366), (0.0909, 0.477599), (0.0951, 0.527825), (0.0952, 0.530631),
    (0.1000, 0.581609), (0.1053, 0.564412), (0.1111, 0.523663), (0.1176, 0.572438),
    (0.1190, 0.588211), (0.1250, 0.627807), (0.1333, 0.665413), (0.1429, 0.636531),
    (0.1538, 0.905796), (0.1602, 0.804605), (0.1667, 0.787220), (0.1818, 0.943909),
    (0.2000, 1.005620), (0.2222, 0.746135), (0.2420, 0.704753), (0.2500, 0.798052),
    (0.2857, 0.718264), (0.3333, 0.880624), (0.4000, 0.882996), (0.4313, 0.921167),
    (0.5000, 1.046620), (0.6667, 0.641750), (1.0000, 0.482251), (1.2730, 0.258617),
    (2.0000, 0.160189)]


def portico_7_pisos() -> me.Structure:
    """Pórtico de 7 pisos y 2 vanos. SAP2000, ejemplo 1-022, y ETABS, ejemplo 7.

    Los nudos llevan la numeración del ejemplo. Allí cada piso es un diafragma, que impide el
    acortamiento de las vigas. Aquí las vigas llevan 1e6 in² de área, con el mismo efecto."""
    s = me.Structure(dim=2, units="kip-in")
    s.material("acero", E=29500)
    for nombre, area, inercia in (
            ("W14X176", 51.7, 2150), ("W14X211", 62.1, 2670), ("W14X246", 72.3, 3230),
            ("W14X287", 84.4, 3910), ("W24X110", 1e6, 3330), ("W24X130", 1e6, 4020),
            ("W24X160", 1e6, 5120)):
        s.section(nombre, A=area, I=inercia)
    exterior = ["W14X246"] * 3 + ["W14X211"] * 2 + ["W14X176"] * 2
    interior = ["W14X287"] * 3 + ["W14X246"] * 2 + ["W14X211"] * 2
    vigas = ["W24X160"] * 2 + ["W24X130"] * 2 + ["W24X110"] * 3
    y, alturas = 0.0, [162, 162, 156, 156, 156, 156, 156]
    for columna in range(3):
        s.node(columna + 1, (360 * columna, 0))
    s.fixed(1, 2, 3)
    for piso in range(7):
        y += alturas[piso]
        abajo, arriba = 3 * piso + 1, 3 * piso + 4
        for columna in range(3):
            s.node(arriba + columna, (360 * columna, y))
            s.member(7 * columna + piso + 1, (abajo + columna, arriba + columna),
                     interior[piso] if columna == 1 else exterior[piso], "acero")
        for vano in range(2):
            s.member(22 + 7 * vano + piso, (arriba + vano, arriba + vano + 1), vigas[piso],
                     "acero")
        s.mass(arriba + 1, ux=0.49)
        s.node_load("LAT", arriba, fx=[2.5, 5, 7.5, 10, 12.5, 15, 20][piso])
    return s


def bathe_wilson() -> me.Structure:
    """Pórtico de 9 pisos y 10 vanos de Bathe y Wilson (1972). SAP2000, ejemplo 1-021.

    E = 432000 kip/ft², A = 3 ft², I = 1 ft⁴ y 3 kip·s²/ft² de masa por longitud, que va a los
    nudos según la longitud de barra que les toca."""
    s = me.Structure(dim=2, units="kip-in")
    s.material("m", E=432000 / 144)
    s.section("s", A=3 * 144, I=12**4)
    masa, columnas = 3 / 144, 11
    for piso in range(10):
        for c in range(columnas):
            s.node(100 * piso + c, (240 * c, 120 * piso))
    s.fixed(*range(columnas))
    barra = 0
    for piso in range(1, 10):
        for c in range(columnas):
            barra += 1
            s.member(barra, (100 * (piso - 1) + c, 100 * piso + c), "s", "m")
            if c:
                barra += 1
                s.member(barra, (100 * piso + c - 1, 100 * piso + c), "s", "m")
            longitud = 120 * (0.5 if piso == 9 else 1) + 240 * (0.5 if c in (0, 10) else 1)
            s.mass(100 * piso + c, ux=masa * longitud, uy=masa * longitud)
    return s


def edificio_2_pisos(J: float = 1e-3) -> me.Structure:
    """Edificio de 2 pisos y 2 x 2 vanos con masa excéntrica. SAP2000, ejemplo 1-024.

    E = 350000 y 500000 kip/ft². El ejemplo no da la constante de torsión; J, en ft⁴, casi no
    influye."""
    s = me.Structure(dim=3, units="kip-in")
    pie = 12.0
    s.material("columnas", E=350000 / 144, G=150000 / 144)
    s.material("vigas", E=500000 / 144, G=200000 / 144)
    s.section("columna", A=4 * 144, J=J * pie**4, Iy=1.25 * pie**4, Iz=1.25 * pie**4)
    # Iy dobla la viga en el plano vertical.
    s.section("viga", A=5 * 144, J=J * pie**4, Iy=2.61 * pie**4, Iz=1.67 * pie**4)
    for piso in range(3):
        for i in range(9):
            s.node(9 * piso + i + 1, (35 * pie * (i % 3), 25 * pie * (i // 3), 13 * pie * piso))
    s.fixed(*range(1, 10))
    barra = 0
    for piso in (1, 2):
        base = 9 * piso + 1
        for i in range(9):
            barra += 1
            s.member(barra, (base - 9 + i, base + i), "columna", "columnas")
            for otro in ([i + 1] if i % 3 < 2 else []) + ([i + 3] if i < 6 else []):
                barra += 1
                s.member(barra, (base + i, base + otro), "viga", "vigas")
        centro = 27 + piso
        s.node(centro, (38 * pie, 27 * pie, 13 * pie * piso))
        s.diaphragm(centro, range(base, base + 9))
        # El motor exige que el maestro toque un elemento: un resorte sin rigidez.
        s.spring(100 + piso, (centro,), "Rz", 0)
        s.mass(centro, ux=6.2112 / pie, uy=6.2112 / pie)
    return s


def cubierta(n: int) -> me.Structure:
    """Cubierta cilíndrica de Scordelis y Lo, un cuarto con n x n láminas.

    Radio 25 ft, largo 50 ft, 40° desde la clave al borde libre, espesor 0,25 ft, E = 4,32e8
    lb/ft², nu = 0 y 90 lb/ft² hacia abajo. SAP2000, ejemplo 2-006. El nudo 0 es el centro del
    borde libre."""
    s = me.Structure(dim=3, units="kip-in")
    s.material("m", E=432000 / 144, G=216000 / 144)
    for i in range(n + 1):          # del borde libre a la clave
        giro = math.radians(40) * (1 - i / n)
        for j in range(n + 1):      # del centro al apoyo curvo
            nudo = (n + 1) * i + j
            s.node(nudo, (300 * math.sin(giro), 300 * j / n, 300 * math.cos(giro)))
            sujetos = set()
            if j == 0:
                sujetos |= {"Uy", "Rx", "Rz"}
            if i == n:
                sujetos |= {"Ux", "Ry", "Rz"}
            if j == n:
                sujetos |= {"Ux", "Uz"}
            if sujetos:
                s.support(nudo, sorted(sujetos))
    for i in range(n):
        for j in range(n):
            a = (n + 1) * i + j
            s.shell(n * i + j + 1, (a, a + 1, a + n + 2, a + n + 1), 3, "m")
            s.surface_load("G", n * i + j + 1, (0, 0, -0.09 / 144))
    return s


def placa(n: int) -> me.Structure:
    """Placa cuadrada de 2 in, apoyada en el borde, un cuarto con n x n láminas.

    Espesor 1e-4 in, E = 17,472e6 lb/in², nu = 0,3 y 1e-4 lb/in². SAP2000, ejemplo 2-005. El
    nudo 0 es el centro. La flecha es mucho mayor que el espesor: solo compara el elemento."""
    s = me.Structure(dim=3, units="kip-in")
    s.material("m", E=17472, G=6720)
    for i in range(n + 1):
        for j in range(n + 1):
            nudo = (n + 1) * i + j
            s.node(nudo, (i / n, j / n, 0))
            sujetos = {"Ux", "Uy", "Rz"}
            if i == 0:
                sujetos.add("Ry")
            if j == 0:
                sujetos.add("Rx")
            if i == n:
                sujetos |= {"Uz", "Rx"}
            if j == n:
                sujetos |= {"Uz", "Ry"}
            s.support(nudo, sorted(sujetos))
    for i in range(n):
        for j in range(n):
            a = (n + 1) * i + j
            s.shell(n * i + j + 1, (a, a + n + 1, a + n + 2, a + 1), 1e-4, "m")
            s.surface_load("Q", n * i + j + 1, (0, 0, -1e-7))
    return s


def edificio(vanos: int, pisos: int) -> me.Structure:
    """Edificio de pórticos para medir tiempos: vanos x vanos de 6 m y pisos de 3 m.

    Hormigón con E = 25 GPa, G = 10 GPa y 2500 kg/m³. Columnas de 0,5 x 0,5 m y vigas de 0,3 x
    0,6 m, con J = 0,0088 y 0,0037 m⁴. Sin deformación por cortante, sin diafragmas y con las
    bases empotradas. Un solo caso, Q: 20 kN/m hacia abajo en cada viga y 10 kN según X en cada
    nudo de cada piso.

    La masa de las barras va a los nudos, la mitad a cada extremo, en Ux, Uy y Uz."""
    s = me.Structure(dim=3, units="kN-m")
    s.material("hormigon", E="25 GPa", G="10 GPa")
    s.section("columna", A=0.25, J=0.0088, Iy=0.5**4 / 12, Iz=0.5**4 / 12)
    s.section("viga", A=0.18, J=0.0037, Iy=0.3 * 0.6**3 / 12, Iz=0.6 * 0.3**3 / 12)
    lado = vanos + 1
    planta = lado * lado
    masas: dict[int, float] = {}
    for piso in range(pisos + 1):
        for i in range(planta):
            s.node(planta * piso + i + 1, (6 * (i % lado), 6 * (i // lado), 3 * piso))
    s.fixed(*range(1, planta + 1))
    barra = 0

    def añade(i: int, j: int, seccion: str, longitud: float) -> None:
        nonlocal barra
        barra += 1
        s.member(barra, (i, j), seccion, "hormigon")
        for nudo in (i, j):
            masas[nudo] = masas.get(nudo, 0.0) + 2.5 * {"columna": 0.25, "viga": 0.18}[
                seccion] * longitud / 2

    for piso in range(1, pisos + 1):
        base = planta * piso + 1
        for i in range(planta):
            añade(base - planta + i, base + i, "columna", 3)
            for otro in ([i + 1] if i % lado < vanos else []) + (
                    [i + lado] if i // lado < vanos else []):
                añade(base + i, base + otro, "viga", 6)
                s.uniform_load("Q", barra, (0, 0, -20))
            s.node_load("Q", base + i, fx=10)
    for nudo, m in masas.items():
        if nudo > planta:
            s.mass(nudo, ux=m, uy=m, uz=m)
    return s


def columna_pdelta(barras: int = 8) -> me.Structure:
    """Columna en voladizo de 4 m en 8 barras u otro número, EI = 2000 kN·m², A = 1 m².

    Caso G, 90 kN hacia abajo en la punta; caso H, 1 kN lateral. La de Euler es
    pi² EI / (4 L²) = 308 kN."""
    s = me.Structure(dim=2, units="kN-m")
    s.material("m", E="20 GPa")
    s.section("s", A=1, I=1e-4)
    for i in range(barras + 1):
        s.node(i + 1, (0, 4 * i / barras))
        if i:
            s.member(i, (i, i + 1), "s", "m")
    s.fixed(1)
    s.node_load("G", barras + 1, fy=-90)
    s.node_load("H", barras + 1, fx=1)
    return s


def voladizo_modos() -> me.Structure:
    """Voladizo de 4 m en 32 barras con masa repartida: E = 200 GPa, A = 0,01 m², I = 8e-5 m⁴ y
    7850 kg/m³. La masa va a los nudos, en Ux y Uy, según la longitud que les toca."""
    s = me.Structure(dim=2, units="kN-m")
    s.material("acero", E="200 GPa", rho="7850 kg/m3")
    s.section("viga", A=0.01, I=8e-5)
    n = 32
    for i in range(n + 1):
        s.node(i + 1, (4 * i / n, 0))
        if i:
            s.member(i, (i, i + 1), "viga", "acero")
            masa = 7.85 * 0.01 * 4 / n * (0.5 if i == n else 1)
            s.mass(i + 1, ux=masa, uy=masa)
    s.fixed(1)
    s.node_load("P", n + 1, fy=-1)
    return s
