# Bitácora de sala limpia · ENG-HYD-001

- Ticket / PR: MAM-1055, piscinas, depósitos, silos y presas de gravedad. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: crate `engine-hydro`, módulos `tank`, `silo` y `dam`, y métodos `tanks`, `silos` y `gravityDams` de `engine-api` (sección 9).
- Fuentes permitidas usadas: las de la tabla. Todas son públicas.
- Derivaciones propias: las de las secciones 2 a 6.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, con integración independiente y con ejemplos publicados, en `crates/engine-hydro/tests/` y `crates/engine-api/tests/hydro.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| G. W. Housner, *The Dynamic Behavior of Water Tanks* (1963), <https://authors.library.caltech.edu/records/f7pme-a4k16> | Masas, alturas, altura de ola y modelo de dos masas, con sus ejemplos. |
| IITK-GSDMA, guía sísmica de depósitos, <https://www.iitk.ac.in/nicee/IITK-GSDMA/EQ08.pdf> | Reparto de las presiones de Housner en pared y fondo, y el ejemplo 4. |
| Ejemplo de depósito circular de la Universidad de Colorado, <https://civil.colorado.edu/~silverst/cven4830/Circular_Tank_Example[1].pdf> | Coeficientes de las tablas de la PCA para H²/(D·t) = 3, solo para comprobar. |
| J. M. Rotter, *Silo and Hopper Design for Strength*, <https://mechanicseng.wordpress.com/wp-content/uploads/2013/12/silo-and-hopper-design-for-strength.pdf> | Janssen, Walker en llenado, tolva tendida y los valores de comprobación. |
| Ding (2004), <https://era.ed.ac.uk/bitstream/1842/10875/1/Ding2004.pdf>, y Mehos, solo extractos | La razón de Walker en descarga; se rehízo con el círculo de Mohr. |
| C. N. Zangar, USBR EM-11, <https://www.usbr.gov/tsc/techreferences/hydraulics_lab/pubs/EM/EM11.pdf> | Problema del paramento inclinado, su curva y su gráfico de `Cm`. |
| USBR DSO-18-10, <https://www.usbr.gov/damsafety/TechDev/DSOTechDev/DSO-2018-10.pdf> | Serie de Westergaard y su valor en una presa de 100 ft. |
| FERC, *Engineering Guidelines*, capítulo 3, <https://ferc.gov/sites/default/files/2020-04/chap3.pdf> | Método de gravedad, subpresión con drenes y grieta, y el ejemplo del apéndice C. |
| USACE EM 1110-2-2200, <https://damtoolbox.org/images/a/af/EM_1110-2-2200.pdf> | Acciones y subpresión. |
| USACE, informe ADA374718, <https://vulcanhammer.net/wp-content/uploads/2018/02/ada374718.pdf> | Ejemplo de grieta con drenes. |
| USBR, *Design of Gravity Dams*, §4-34, <https://www.usbr.gov/tsc/techreferences/mands/mands-pdfs/gravitydams.pdf> | Tensiones en los paramentos y presión de Zangar. |

De la Monografía 27 del USBR (placas rectangulares) solo se leyeron extractos. Son tablas de coeficientes de placas y no se usan. No se leyeron Westergaard (1933, de pago), Walker (1966) ni TID-7024; lo suyo viene de las fuentes de la tabla. La lámina cilíndrica, el potencial lineal de un tanque, las funciones de Bessel, la cuadratura tanh-sinh y la suma acelerada de series alternadas son conocimiento general, comprobado como dice la sección 7.

## 1. Problema

Tres familias de estructuras que contienen agua o sólidos a granel. Cada acción sale aparte y sin mayorar. No se nombra ninguna norma: factores de descarga, coeficientes sísmicos y márgenes los da quien llama.

## 2. Pared cilíndrica

`D·w'''' + (E·t/R²)·w = p`, con `D = E·t³/12(1 − ν²)` y `β⁴ = E·t/(4·D·R²)`.

- **Espesor constante.** La presión es lineal por tramos. Cada salto y cada cambio de pendiente se resuelve en una pared sin fin, en forma cerrada, y se añaden cuatro funciones `e^-u·cos u` y `e^-u·sen u` que decaen desde los dos bordes. Los cuatro factores salen de las condiciones de borde. Nada crece con la altura, así que una pared alta no pierde cifras.
- **Espesor variable.** Las cuatro ecuaciones de primer orden se integran con Runge-Kutta en elementos cortos. Cada uno da sus fuerzas de extremo, y el equilibrio de nudos es un sistema de bloques de 2×2. En un escalón, momento y cortante son continuos.
- **Temperatura.** La media cambia el radio libre; la diferencia entre caras da la curvatura `(1 + ν)·α·ΔT/t` en las dos direcciones.

Las celdas rectangulares dan la presión en cada cara de cada pared y en cada fondo, para lleno, vacío y los dos ajedrezados. La flotación usa `Plan::uplift` de `engine-geo`.

## 3. Agua en un sismo

**Housner.** Se usan las constantes cerradas de sus presiones: √3; √(5/2) y 5/6 en el rectángulo; √(27/8) y 27/32 en el círculo. Su artículo redondea y escribe 0,6 en vez de 27/32 para la masa convectiva del círculo, un 29 % menos; el valor exacto en poca agua es 2/(λ² − 1) = 0,837.

**Potencial lineal.** Con `η` la profundidad entre la semilongitud (o el radio), el modo `n` tiene número de onda `k` igual a `(n − ½)·π`, o a la raíz `n` de `J₁'`; su parte de la presión en la pared es `2/k²` o `2/(k² − 1)`, y

```text
ω² = g·k·tanh(kη)/L          m/M = parte·tanh(kη)/(kη)
h_pared/h = 1 − tanh(kη/2)/(kη)          h_con fondo/h = h_pared/h + 1/(kη·senh kη)
```

Lo impulsivo es el total menos todos los modos, con la cola de la suma por integral. La presión impulsiva en la pared se calcula con otra serie, en senos de la altura, y sumada en altura da la misma masa.

El depósito elevado son dos masas en serie, con los dos modos en forma cerrada.

## 4. Silos y tolvas

Janssen: `σv = γ·z₀·(1 − e^-z/z₀) + q·e^-z/z₀`, con `z₀ = A/(U·μ·K)`; sin rozamiento queda `γ·z + q`. Walker: `x·dq/dx = m·(F·(1 + μ/tan β) − 1)·q − γ·x`, resuelto también donde la fórmula da 0/0.

La razón de Walker en descarga sale del círculo de Mohr de un sólido que rompe hacia la salida: `(1 + sen φ·cos ε)/(1 − sen φ·cos(2β + ε))`, `ε = δ + asen(sen δ/sen φ)`.

## 5. Presas

Una sección es un corte recto, horizontal o inclinado, y lo de encima es un cuerpo rígido. Los momentos van respecto al extremo de aguas abajo.

- **Agua y sedimentos.** La presión se integra a lo largo de la poligonal, exacta con dos puntos por tramo.
- **Subpresión.** Altura de agua lineal entre los extremos y quebrada en los drenes. En ellos queda `salida + (1 − E)·(H − salida)`, con `H` la altura sin drenes; la salida no baja del nivel de aguas abajo. Con la grieta hasta `c`, la altura de su cara llega entera a la punta. Quien llama elige: toda la altura, sin contar los drenes que la grieta pasa; toda hasta los drenes y, pasados, lo que ellos dejan; o la subpresión de antes de la grieta.
- **Tensiones en los paramentos.** La tensión normal de la fórmula de viga y lo que empuja en la cara dan, por equilibrio de una cuña, las otras dos componentes; de ellas, las principales.
- **Grieta.** Sin tracción, la parte comprimida es `3a`, con `a` la distancia de la resultante al extremo de aguas abajo. Se busca `c = L − 3a(c)` desde el paramento con tracción, el de aguas arriba o el de aguas abajo (ahí `a` va a la otra cara), con 4096 pasos y luego bisección, y se toma la primera solución: la grieta crece desde fuera. Si no la hay, la presa vuelca. La tensión final sale de `Plan::contact` de `engine-geo`.
- **Deslizamiento.** Usa `sliding` de `engine-geo`, con la cohesión solo en la longitud comprimida que se le dé.

## 6. Presión del embalse en un sismo

`p = C·α·γw·h`. Todas suponen presa rígida, embalse largo y fondo que no absorbe.

- **Westergaard.** `C = (8/π²)·Σ sen(nπs/2)/(n²·√(1 − (4h/(n·c·T))²))`, `n` impar. La suma con T sin fin se conoce, así que solo se suma lo que cambia, que cae como `1/n⁴`. Error si `T ≤ 4h/c`.
- **Parábola.** `7/8·√s`.
- **Zangar.** Su curva, con el `Cm` de su gráfico, que da quien llama.
- **Paramento inclinado, exacto.** El agua es media banda con un extremo inclinado θ. Con `m = 2θ/π`, la transformación de Schwarz-Christoffel desde un cuadrante, `dz ∝ ζ^-m·(1 − ζ²)^((m−1)/2)·dζ`, lleva la superficie (p = 0) al eje imaginario, el paramento a (0, 1) y el fondo a (1, ∞). Con `ζ = sen t`, `|dz| ∝ cot^m t·dt`. El flujo por el paramento es constante; se suma con su imagen par en el eje real y su imagen impar en el imaginario:

```text
s(a) = (2·cos θ/π)·∫₀ᵃ cot^m t dt
C(a) = (2·cos θ/π²)·∫₀^(π/2) cot^m t·ln|(sen t + sen a)/(sen t − sen a)| dt
```

  Se calcula con `w = ln tan t`, donde `cot^m t·dt = e^(−mw)/(2·cosh w)·dw`. `s` es entonces una serie alternada, que se invierte por Newton, y `C` tres integrales tanh-sinh cortadas en el punto y en `w = 0`. Una primera versión, con la integral en `t`, erraba hasta un 11 % muy cerca de la superficie con θ = 75°; la descubrió repetir el cálculo con más puntos.

## 7. Comprobaciones

**Pared.** Derivadas numéricas contra las cuatro ecuaciones, con cuatro parejas de bordes, presión con saltos, temperatura, espesor constante y espesor con rampa y escalón. Numérica contra exacta: hasta unas 5e-10; la prueba exige 1e-8. Pie empotrado de una pared alta contra su fórmula, 1e-9. Coeficientes de la PCA, H²/(D·t) = 3: momento del pie −0,03322 (tabla −0,0333), cortante 0,2619 (tabla 0,262), anillo a 0,0045 y momentos a 0,0002.

**Agua.** Las presiones exactas, integradas, dan las masas y alturas, a 2e-5; la suma de 300 modos y lo impulsivo es `ρ·a·x`, a 1e-6. Límites de poca agua (8/π², onda larga, 14·ζ(3)/π³) y raíces de `J₁'`. Housner contra la solución exacta, con la profundidad de 0,01 a 100 veces la semilongitud:

| Cociente | Rectángulo | Círculo |
| --- | --- | --- |
| Masa impulsiva | 1,005 a 1,107 | 0,958 a 1,072 |
| Masa convectiva sobre la del primer modo | 1,021 a 1,029 | 1,007 a 1,012 |
| Suma de las dos masas sobre el total | 0,838 a 1,079 | 0,849 a 1,058 |

Periodo convectivo a menos de 0,7 %. Ejemplos de Housner: 6 s (sale 5,88; él no da decimales) y ola de 1,5 ft; 4,0 s; elevado, 4,2 y 1,1 s. Ejemplo 4 de IITK-GSDMA: masas y alturas relativas a 0,003, periodo a 0,01 s y presiones a 1 %.

**Silos.** Equilibrio y ecuación diferencial de la rebanada, en bin y tolva; sin rozamiento, un líquido por la razón lateral; 63, 86 y 95 % a 1, 2 y 3 profundidades de referencia; razón mínima 0,659 de Rotter; descarga contra el círculo de Mohr, 1e-12.

**Presas.** Triángulo a mano; peso con galería, sedimentos, hielo e inercia contra rebanadas y a mano. Con agua hasta la coronación a los dos lados y toda la subpresión, cualquier corte de un perfil quebrado da el empuje de Arquímedes, 1e-9. Tensiones de paramento contra el equilibrio de la cara, con corte inclinado. Grieta contra el equilibrio a mano con los tres comportamientos del agua, antes y después de los drenes, y por los dos lados de cerrada y pasante.

| Ejemplo | Magnitud | Publicado | Tolerancia de la prueba |
| --- | --- | --- | --- |
| FERC, apéndice C | Subpresión sin grieta, kip | 22,23 y 177,84 | 0,01 |
| | Grieta a lo largo de la base, ft | 5,26 a 5,27 | 0,01 |
| | Fuerzas finales, kip | 333,05 y 438,85 | 0,02 y 0,1 |
| | Deslizamiento | 1,024 | 0,001 |
| ADA374718 | Subpresión, kip | 200,78 | 0,01 |
| | Grieta, ft, con E = 0,25 y 0 | 8,23 y 30,735 | 0,01 |
| | Embalse que abre la grieta, ft | 98,97 | 0,01 |

En el ejemplo de FERC la resultante corta la base en x = 155,075; el texto imprime 155,75, que no cuadra con sus propias fuerzas.

**Embalse en sismo.** Serie de Westergaard contra la suma directa cerca de la resonancia, 1e-9; DSO-18-10, 3,25 psi (sale 3,2445). Fuerza y momento de la parábola, y de la serie lenta con `14·ζ(3)/π³`. Paramento inclinado a 0°, constante de Catalan. A 15, 45, 60 y 75°, elementos finitos escritos aparte para esto, 3e-4. En 60 puntos de −85 a 85°, contra la misma integral con 30 cifras o más: 1e-11 con el paso fino, y unas 3e-9 con el que queda, tres veces más rápido.

Valores de `Cm` exactos a 0, 15, 30, 45, 60 y 75°: 0,7425; 0,6103; 0,5056; 0,4078; 0,3050; 0,1821. Zangar, que midió, da 0,735 y 0,165 a 0 y 75°.

## 8. Límites

- Las paredes rectangulares dan presiones, no flexión. La placa se resuelve con los elementos lámina del motor; las tablas de la Monografía 27 solo cubren algunas proporciones y habría que interpolar.
- Pared cilíndrica: lámina delgada, simétrica y con apoyo que gira y se mueve del todo o nada. El giro de la base sí puede ser elástico, y el pretensado entra como presión negativa. Sin desplazamiento impuesto.
- Agua en sismo: paredes rígidas, fondo plano y olas pequeñas. La aceleración vertical es la de un depósito rígido, `ρ·a·z`. Sin pared flexible, sin techo que la ola toque y sin suelo que ceda. La ola de Housner es solo la de su artículo.
- Con la profundidad mayor que 1,5 veces la semilongitud, la presión impulsiva de Housner en la pared tiene su centro a 3/8, y no a la altura que él da a la masa. La documentación manda a la solución exacta.
- Silos: llenado y descarga centrados. Descarga excéntrica, cargas locales y silos muy bajos dependen de reglas empíricas de cada norma.
- Presas: por metro, cuerpo rígido y tensiones lineales en la sección; cerca de la base mandan la roca y el pie. Un corte que atraviesa una galería da error, porque sus dos trozos no son una viga. Sin agua que vierta por encima, sin respuesta dinámica de la presa ni resistencia a tracción.
- El paramento inclinado exacto es de una sola pendiente, hasta 85°, y con agua incompresible. Su fuerza tarda unos 7 ms por carga; las demás, menos de 0,3 ms.

## 9. Conexión con los formatos

Tres métodos `Experimental`, sin modelo: `tanks`, `silos` y `gravityDams`. En `engine-api`, un archivo por método lee y valida, y otro en `run/` calcula. Las fórmulas están todas en `engine-hydro`, al que se añadió:

- `Edge::Elastic`, base que no se mueve y gira contra un muelle.
- `Wall::peaks`, mayores valores de una pared con sus cargas juntas. Mira ocho puntos en cada longitud `1/β`, más los saltos de presión y espesor, y afina alrededor del mejor. Las estaciones pueden saltarse el máximo; esto no.
- `Liquid`, que da lo mismo con Housner y con el potencial exacto, y suma las partes por raíz de cuadrados o por valores absolutos.
- `TwoMass::base`, cortante y momento en la base de un depósito elevado.
- `Hopper::worst_height`, altura con la mayor presión en la tolva.
- `Section::check`, que valida una hipótesis sin calcularla, y la grieta desde los dos paramentos.

Decisiones:

- **Paredes.** Una carga que un caso no nombra no actúa. Una carga que ningún caso usa es un error, porque se habría olvidado.
- **Silos.** Sin factores de descarga salen las presiones de Janssen; la guía avisa de que no bastan si el silo se vacía.
- **Presas.** Un factor ausente es un error. `sliding`, `overturning` y `compression` son obligatorios. Sin `tension` ni `compressed` no se admite tracción ni grieta. El vuelco solo se mide en el extremo de aguas abajo.
- **Gobierna** la mayor utilización de todas las secciones y combinaciones. Si nada equilibra una sección, gobierna ella, sin utilización.

Comprobado en `crates/engine-api/tests/hydro.rs` con cuentas a mano: anillo y pie empotrado de una pared larga, celdas, flotación, masas y espectro, las dos frecuencias del depósito elevado, equilibrio de silo y tolva, triángulo con sus límites, grieta por bisección aparte, y unidades en kN-m y N-mm.
