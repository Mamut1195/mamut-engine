# Bitácora de sala limpia · ENG-ELM-012

- Ticket / PR: MAM-1055, lámina plana de tres nudos para plantas irregulares, huecos y transiciones. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1` con el rasgo `SurfaceElement`; tipo `shell.triangle_elastic` en `engine-elements-shell`. No cambia ningún esquema: el elemento todavía no está registrado.
- Fuentes leídas:
  - C. A. Felippa, "A study of optimal membrane triangles with drilling freedoms" (2003), https://www.scipedia.com/wd/images/d/d3/Draft_Samper_275927944_8115_Pl218.pdf. De ahí salen la plantilla ANDES, sus parámetros óptimos, `β₀ = (1 − 4ν²)/2` con mínimo 0,01 y el factor 3/2 para las tensiones. Se leyeron extractos del texto, no el artículo entero. Los extractos incluían el programa del artículo; no se copió: la expresión de la sección 2 está reducida a mano y no usa sus variables.
  - H. M. Jeon, Y. Lee, P. S. Lee y K. J. Bathe, "The MITC3+ shell element in geometric nonlinear analysis" (2015), https://web.mit.edu/kjb/www/Principal_Publications/The_MITC3%2B_shell_element_in_geometric_nonlinear_analysis.pdf. Extractos con la formulación lineal del MITC3+, usada solo en el prototipo de comparación. El artículo original de 2014 no se leyó.
  - Extractos devueltos por el buscador, sin abrir la página: "An evaluation on the performance of two simple triangular bending plate elements" (2018), https://doi.org/10.1051/matecconf/201819202046, con las fórmulas del DKMT; y el resumen de "A comparative formulation of T3γs, DST, DKMT and MITC3+", https://www.sciencedirect.com/science/article/pii/S0997753818309628.
- Conocimiento general, sin fuente verificada: modos incompatibles de curvatura media nula, solución de la placa circular empotrada y valor 0,3024 de la cubierta cilíndrica.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-shell/tests/triangle.rs`. Antes hubo un prototipo propio en Python para comparar formulaciones de flexión.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Geometría y signos

La normal z sigue el orden de los nudos. El eje x local es la proyección de `axis` o, si falta, el lado 1-2. Los signos de N, M y V son los de la lámina de cuatro nudos (`ENG-ELM-008`). `h₁, h₂, h₃` son las funciones lineales. El lado k va del nudo k al siguiente, con vector `s_k = (x_k, y_k)`, y `A` es el área. Las coordenadas naturales que se devuelven son `[h₂, h₃]`: centro (1/3, 1/3) y esquinas (0, 0), (1, 0) y (0, 1).

## 2. Membrana

Un triángulo de deformación constante es muy rígido en flexión. Se usa el triángulo óptimo de Felippa, con giros normales reales.

**Deformación media.** Sale del movimiento de los lados: `A ε̄ = ∮ sim(u ⊗ n) ds`. Cada lado se mueve linealmente y además se comba como una viga con los giros de sus extremos, por un factor `α`. El área de la comba es `α ℓ²(θ_b − θ_a)/12`, así que cada lado añade `α(θ_b − θ_a)/(12A)·[y², x², −2xy]` a `[εx, εy, γxy]`. Con `α = 3/2` se obtiene la matriz de Felippa.

**Flexión.** Los giros `θ̃ = θ − ½(v,x − u,y)`, sin la rotación de los desplazamientos lineales, dan una deformación lineal de media nula. Sea `G_k` el tensor que solo alarga el lado k: `G_k = [−y₁y₂, −x₁x₂, x₁y₂ + x₂y₁]/(4A)`, con 1 y 2 los otros dos lados. En la esquina c, seguida de n y p:

`ε_c = G_cn(θ̃_c + 2θ̃_n + θ̃_p) + G_np(θ̃_n − θ̃_p) − G_pc(θ̃_c + θ̃_n + 2θ̃_p)`.

Las longitudes de los lados se cancelan. La rigidez toma `β₀` veces la energía de esta deformación; las tensiones la toman entera, que es el factor 3/2 del artículo. Con ν cercano a 0,5 el mínimo de 0,01 evita un modo sin energía.

**Lados junto a una lámina de cuatro nudos.** Esa lámina tiene los lados rectos: con N constante no da momentos normales en los nudos. El triángulo da `±N ℓ²/8`. Para que los dos elementos encajen, `beside_quads` pone `α = 0` en los lados que comparten. No hay otra salida sin tocar la lámina de cuatro nudos: con los tres lados rectos la parte media es la del triángulo de deformación constante, y la parte de flexión solo puede añadir rigidez.

## 3. Flexión y cortante

Se compararon cuatro opciones en Python, con placa apoyada de 6×4 m, t = 0,006 y diagonales paralelas. Error en el centro con 8×8, y error medio cuadrático del cortante en el centro de los elementos, respecto a qb/3:

| Elemento | w apoyada | w empotrada, cuadrada | Mx | V, 8×8 | V, 16×16 |
| --- | --- | --- | --- | --- | --- |
| MITC3 | −77,7 % | no se midió | −55,7 % | 839 % | 1594 % |
| MITC3+ | −4,6 % | −7,5 % | −4,4 % | 26 % | 19 % |
| DKMT | −1,0 % | +3,0 % | +2,6 % | 14 % | 14 % |
| Elegido | −0,4 % | +5,2 % | +5,4 % | 6,4 % | 4,2 % |

El DKMT es algo mejor en desplazamientos y en momentos de esquina. No se eligió por dos razones. Su cortante medio en un voladizo delgado queda 8 % por debajo del equilibrio y no mejora al afinar la malla; el del elegido es exacto. Y un momento torsor constante hace trabajo sobre la comba de sus lados, así que no pasa la prueba de la parcela junto a una lámina de cuatro nudos. En mallas irregulares y delgadas la ventaja en cortante se pierde: con 8×8 y 16×16 el error es 14 y 19 % en el elegido y 13 y 14 % en el DKMT. El MITC3+ necesita además un parámetro `d = 1/10000` para no tener un modo falso.

**Elemento elegido.** Los giros son lineales más un modo interno por lado, `β += 6 h_a h_b s_k a_k/ℓ_k²`, que suma `a_k` a la deformación de cortante del lado: `e_k = w_b − w_a + s_k·(β_a + β_b)/2 + a_k`, con `β = (θy, −θx)`. A la curvatura de cada modo se le quita su media, así que un momento constante no hace trabajo sobre él, sea cual sea el elemento vecino. En cada esquina el cortante es el que da `e_k` en sus dos lados, y entre esquinas es lineal. Las `a_k` toman el valor de mínima energía, con un sistema de 3×3. Si la placa es delgada, `e_k` tiende a cero sin bloquear. Es la misma idea que los modos incompatibles de la lámina de cuatro nudos. La combinación concreta es propia: no se encontró publicada con esta forma.

Como `w` lineal sin giros solo produce cortante, la integral del cortante equilibra las cargas en cualquier malla. Las integrales usan los puntos medios de los lados, exactos aquí.

## 4. Masa, cargas y rigidez geométrica

La masa sigue los criterios de `ENG-ELM-008`: concentrada, un tercio por nudo, solo traslaciones; consistente, funciones lineales e inercia del espesor. La fuerza por área va por tercios. La presión con superficie libre se integra en la parte del triángulo bajo el nivel, exacta. La rigidez geométrica usa la N media y gradientes lineales de u, v y w, con los mismos términos que `ENG-ELM-009`.

## 5. Comprobaciones

Entre paréntesis, la referencia. "Cuatro" es la lámina de cuatro nudos en la misma malla de nudos, "Paral." y "Altern." son dos triángulos por celda con diagonales paralelas o alternas, y "Mixta" alterna celdas de cuatro nudos y pares de triángulos como un tablero, con los lados marcados. Todo son errores en %.

**Rango.** 12 en cinco formas, hasta 100:1, con t de 0,5 a 0,001 m, ν de −0,9 a 0,499 y los lados marcados o no. Las mallas libres, planas y plegadas, tienen solo seis movimientos sin fuerza.

**Parcela.** Deformación y curvatura constantes exactas en cuatro mezclas de triángulos y láminas de cuatro nudos, en un plano oblicuo. Un muro mitad y mitad estirado, resuelto, da N = 1 con 1e-9.

**Cortante constante sin giros.** No es un estado de equilibrio y el elemento lo relaja: el error es 4,5 % con lados de hasta 0,25 veces el espesor y baja con el cuadrado de esa relación. No es exacto como en la lámina de cuatro nudos.

**Rectángulo de dos triángulos doblado en su plano.** Energía exacta a 1e-9, de 1:7 a 30:1.

**Voladizo en su plano, 9×3 m** (FL³/3EI + FL/(5/6 G A)):

| Malla | 3×1 | 6×2 | 12×4 | 24×8 |
| --- | --- | --- | --- | --- |
| Cuatro | −3,9 | −2,4 | −1,0 | −0,5 |
| Paral. | +0,4 | −1,5 | −0,9 | −0,5 |
| Altern. | +0,9 | −1,1 | −0,8 | −0,5 |
| Mixta | +12,9 | −4,4 | −1,8 | −0,7 |
| Cuatro, inclinados 0,25 | −21,2 | −5,2 | −1,3 | −0,5 |
| Paral., inclinados 0,25 | −14,1 | −3,2 | −1,1 | −0,6 |

**Placa apoyada, 6×4 m** (serie de `ENG-ELM-008`), `w / Mx / My` en el centro, con la media de los elementos que tocan el nudo:

| t, celdas | 4×4 | 8×8 | 16×16 |
| --- | --- | --- | --- |
| 0,4 Cuatro | −2,0 / +4,4 / −2,6 | −0,5 / +0,7 / −0,6 | −0,1 / +0,2 / −0,1 |
| 0,4 Paral. | −0,9 / +23,1 / +7,1 | +0,0 / +6,9 / +1,4 | +0,1 / +1,9 / +0,3 |
| 0,4 Mixta | −3,2 / +11,2 / −0,9 | −0,1 / +4,5 / +1,0 | +0,2 / +1,7 / +0,5 |
| 0,004 Cuatro | −2,2 / +4,4 / −2,5 | −0,6 / +0,7 / −0,6 | −0,1 / +0,2 / −0,1 |
| 0,004 Paral. | −1,6 / +20,5 / +8,1 | −0,4 / +5,4 / +2,1 | −0,1 / +1,4 / +0,5 |
| 0,004 Altern. | −1,2 / +25,7 / +9,2 | −0,5 / +7,6 / +2,4 | −0,1 / +1,9 / +0,6 |
| 0,004 Mixta | −5,4 / +6,0 / −5,5 | −1,2 / +1,3 / −1,2 | −0,3 / +0,3 / −0,3 |

Con t = 0,04 los errores son casi los de 0,004.

**Placa empotrada, 6×4 m**, w (cuatro nudos con 16 y 32 celdas, extrapolado; no es una forma cerrada):

| t, celdas | 4×4 | 8×8 | 16×16 |
| --- | --- | --- | --- |
| 0,4 Cuatro | −4,0 | −1,4 | −0,4 |
| 0,4 Paral. | +22,7 | +7,9 | +2,4 |
| 0,004 Cuatro | −3,8 | −1,6 | −0,4 |
| 0,004 Paral. | +21,2 | +5,9 | +1,5 |
| 0,004 Mixta | −10,7 | −3,3 | −0,8 |

**Placa circular empotrada** (qR⁴/64D + qR²/4S), un cuarto, solo triángulos, w y momento en el centro:

| t/R | 2 anillos | 4 | 8 | 16 |
| --- | --- | --- | --- | --- |
| 0,2 | +15,7 / +25,4 | +4,2 / +3,1 | +1,1 / −0,2 | +0,3 / −0,3 |
| 0,002 | +19,6 / +27,4 | +4,6 / +5,1 | +1,1 / +0,7 | +0,3 / +0,0 |

**Cubierta cilíndrica** (0,3024) y **pandeo de placa cuadrada apoyada** (4π²D/b² con cortante):

| Celdas | Cubierta 4, 8, 16 | Pandeo 4, 8, 16 |
| --- | --- | --- |
| Cuatro | +4,5, +0,5, −0,3 | +9,4, +2,2, +0,6 |
| Paral. | +3,3, +1,0, +0,2 | −2,9, −0,7, −0,2 |
| Altern. | +8,3, +2,2, +0,5 | −2,7, −0,5, −0,1 |
| Mixta | +1,6, −0,5, −0,5 | +7,3, +1,5, +0,3 |

**Cortante en el centro de los elementos**, placa apoyada, error medio cuadrático de Vx y Vy respecto a qb/2:

| t, celdas | 4×4 | 8×8 | 16×16 |
| --- | --- | --- | --- |
| 0,04 Cuatro | 1,3 / 3,2 | 0,5 / 1,1 | 0,2 / 0,3 |
| 0,04 Paral. | 6,6 / 10,5 | 4,3 / 6,0 | 2,7 / 3,6 |
| 0,04 Paral., irregular | 8,4 / 11,8 | 8,0 / 7,9 | 7,3 / 6,6 |
| 0,04 Mixta | 19,8 / 31,6 | 21,2 / 32,7 | 21,2 / 31,5 |

**Otras.** La rigidez no cambia con los seis órdenes de los nudos (1e-13) ni al girar en el espacio. Los resultados de la lámina de cuatro nudos son idénticos bit a bit: 400 láminas al azar con rigidez, masas, rigidez geométrica, cargas, resultantes y ejes dan la misma huella antes y después del cambio.

## 6. Límites

- En losas el triángulo es peor que la lámina de cuatro nudos con los mismos nudos: más flexible si está empotrado, con momentos de esquina mayores en mallas gruesas y con más error de cortante. Conviene usarlo solo donde haga falta.
- En placas delgadas, el cortante de los elementos que tocan una frontera entre los dos tipos oscila. En el tablero, el caso más duro, no baja al afinar. Con media losa de cada tipo y t = 0,04, el error de Vy es 23, 14 y 9 % en 4, 8 y 16 celdas. Los momentos y los desplazamientos sí convergen.
- Hay que marcar los lados compartidos con láminas de cuatro nudos. Sin marcar, un muro mitad y mitad estirado tiene cerca de la frontera un 14 % de error en N que no baja, y el tablero en voladizo se aleja de la solución: +13, +25 y +29 %.
- Un triángulo con lados marcados es rígido en su plano. Una tira de 30:1 en tablero, con elementos alargados, da −88 % con 12×2 y −75 % con 24×4. En una transición conviene que cada triángulo tenga un solo lado marcado.
- Una carga por metro normal a un lado del borde, en el plano, pide también los momentos `±q ℓ²/8`. Si solo se reparte en fuerzas, el error de N llega al 26-28 % en el elemento del extremo de la carga y no baja al afinar; fuera de esa columna es 4 % o menos.
- Un momento normal en un nudo gira el triángulo unas cuatro veces menos que la lámina de cuatro nudos: 5,2 y 4,7 frente a 19,3, por M/(E t ℓ²). La unión de una viga con un muro depende, pues, del elemento y del tamaño de la malla.
- Es isótropo, lineal, plano y de espesor constante. Kg no incluye momentos ni cortantes de referencia.
