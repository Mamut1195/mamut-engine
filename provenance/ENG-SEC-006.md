# Bitácora de sala limpia · ENG-SEC-006

- Ticket / PR: MAM-1055, armadura elegida, confinamiento, esbeltez y flechas de vigas y columnas de hormigón. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: ampliación de `concrete_design` y `concreteSections` en `engine-input/1` y `results/1`. Módulos `section::confinement`, `section::mean` y `member` de `engine-design`.
- Fuentes permitidas usadas: J. B. Mander, M. J. N. Priestley y R. Park, «Theoretical Stress-Strain Model for Confined Concrete», J. Struct. Eng. 114(8), 1988, 1804-1826, leído en el PDF del [sitio de un curso de la İTÜ](https://web.itu.edu.tr/darilmazk/file/Mander_Priestley_Park_StressStrainModelforConfinedConcrete.pdf); `ENG-SEC-004.md` y `ENG-SEC-005.md`. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/`, `crates/engine-api/tests/concrete_members.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Confinamiento

Presión efectiva `k_e f_l`, con `f_l` por equilibrio de los estribos en fluencia (ecuaciones 16 a 28). Los arcos entre estribos y entre barras son parábolas que salen a 45° (ecuaciones 12, 14, 15 y 20 a 22). La curva es la ecuación 3, con el pico en `ε_co [1 + 5 (f_cc/f_co − 1)]`.

Con presiones distintas en cada dirección, el artículo da un gráfico de la superficie de cinco parámetros de William y Warnke y remite para su cálculo a Elwi y Murray. Los coeficientes de los dos meridianos no están en el artículo: se escribieron de memoria y se aceptaron porque reproducen lo que sí está publicado en él. Con presiones iguales dan la ecuación 29 con un error menor que 5e-5 entre 0 y 0,3. En su ejemplo (30 MPa con 2,7 y 5,1 MPa) dan 1,652 frente a 1,65. Fuera de 0,3 se rechaza, porque el gráfico termina ahí.

La curva se pasa a 64 rectas. No se calcula la deformación de rotura de los estribos por energía: el último punto lo da quien llama.

## 2. Deformación media

Entre dos fisuras el hormigón ayuda. Con `σ` la mayor tracción del hormigón sin fisurar y `f` su resistencia, la parte fisurada es `ζ = 1 − β (f/σ)²` si `σ > f`, y 0 si no. Las deformaciones son `(1 − ζ) ε_entera + ζ ε_fisura`. `β` viene de la entrada.

Retracción: si el hormigón se acorta `ε_s` libremente y las barras no, medir las deformaciones desde el hormigón libre deja al hormigón su ley y añade a cada barra una fuerza `E_s A ε_s`. Se resuelve la sección con la carga más esas fuerzas y se resta `ε_s` al final. Vale igual con fisuras y sin ellas. La tensión que fisura no cuenta la retracción.

## 3. Flechas

`v'' = κ_z` y `w'' = −κ_y`, integradas con una parábola de curvatura por tramo, que es exacta para carga uniforme sin fisuras. Entre dos estaciones, el momento es el cúbico que cumple los dos momentos y los dos cortantes (`dM_z/dx = −V_y`, `dM_y/dx = V_z`), exacto para cargas lineales. Con `β < 1` la curvatura salta donde empieza la fisura: se busca ese punto y se corta ahí el tramo. Los brazos rígidos no se curvan.

La flecha respecto a la cuerda solo depende de la curvatura entre los extremos, así que también vale en vigas continuas, con los momentos del análisis.

## 4. Esbeltez

Para una barra con compresión `P` y rigidez `EI`, el momento añadido `d` cumple `d'' + k² d = −k² M`, con `k² = P/EI` y `d = 0` en los extremos. Se integra por tramos con la solución exacta y cuatro puntos de Gauss para `M`, y la solución libre `sin kx` cierra el otro extremo. Una imperfección `e sin(πx/L)` añade `P e/(1 − P/P_cr) sin(πx/L)`; actúa en una flexión cada vez y con los dos signos.

Con un espectro el diagrama no es simultáneo. Si `M_max` es el mayor momento de la barra, el añadido no pasa de `M_max [cos k(L/2 − x)/cos(kL/2) − 1]`, porque la función de Green es de un solo signo con `P < P_cr`. Es exacto con momento constante.

`P` es la mayor compresión de la barra. Los extremos no se desplazan: el efecto del piso necesita `pDelta`, y con esos métodos se rechaza para no contarlo dos veces.

## 5. Elección de armadura

Primero los estribos, porque fijan el ángulo de las bielas y con él la tracción que el cortante suma a las barras. Se ordenan por área entre separación y se toma el primero que resiste. Después, las combinaciones de opciones de barras por área total. Cada candidata se comprueba entera, sin suponer que más acero resiste más: con factores que dependen de la deformación no siempre es cierto. Se empieza por la demanda que descartó a la anterior.

Todas las almas con opciones usan la misma, porque son ramas de los mismos cercos.

## 6. Comprobaciones

- Mander: ecuación 29, ejemplo del artículo, presiones a mano en aro, espiral y rectángulo, y compresión pura de una columna con núcleo y recubrimiento.
- Estado medio: sección transformada a mano, retracción sola, reparto a mano, y equilibrio con retracción y fisuras por 200 000 franjas.
- Flecha: `5 q L⁴/384 EI`, voladizos en los dos sentidos, y viga de tres barras en el espacio contra la fórmula y contra los nudos del análisis, a 1e-6.
- Flecha fisurada de una viga continua de dos vanos, con fluencia y retracción, contra una integración aparte por 4 000 fibras y 1 200 puntos: 4e-5 en el máximo. No está entre las pruebas guardadas.
- Esbeltez: momentos distintos en los extremos, carga uniforme y momento constante contra sus soluciones exactas, a 1e-7. Columna en el espacio con flexión en los dos ejes contra `pDeltaCombinations` con 8 partes, al 80 % de la carga de pandeo: 1e-4. Esta última no está entre las pruebas guardadas.
- Elección: cada opción fijada una a una; la elegida es la de menos acero que resiste.
- `stirrup_options` en un alma que nada compara es un error: sin él, la opción más ligera parecía bastar. Lo descubrió el cuaderno, sin intervenir otro programa.

## 7. Límites

- No propone secciones de hormigón ni comprueba armadura mínima, separación entre barras, anclajes o solapes.
- La flecha no incluye la deformación por cortante ni recuerda fisuras de una carga anterior mayor. No sirve con máximos de un espectro.
- La esbeltez trata cada barra del modelo entre sus dos nudos y no aumenta el cortante.
- Tiempo: un edificio de 790 barras con 8 combinaciones, 16 opciones en columnas, 144 en vigas, 5 de estribos, esbeltez y 490 flechas tarda 3,8 s; sin diseño, 1,2 s.
