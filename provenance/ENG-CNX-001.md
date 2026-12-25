# Bitácora de sala limpia · ENG-CNX-001

- Ticket / PR: MAM-1055, mecánica de conexiones. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: crate nuevo `engine-connections`. Solo depende de `engine-core`, y ningún otro crate depende de él. Sin conexión todavía con los formatos de entrada.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de las secciones 2 a 7.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y con ejemplos publicados, en `crates/engine-connections/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket." Tampoco se abrió `mamut-steel-connections`.
- Revisor de sala limpia: PENDING.

| Fuente | Qué se leyó y qué se tomó |
| --- | --- |
| Lue, Liao, Chang y Hsu (2017), <https://jmstt.ntou.edu.tw/cgi/viewcontent.cgi?article=1226&context=journal>, entero | Método del centro instantáneo con la curva `(1 − e^(−10Δ))^0,55`; tablas 1, 2 y 4 y ejemplo a 80°. |
| Iwankiw (1987), <https://ej.aisc.org/index.php/engj/article/download/493/492/492>, entero | Fila de 9 tornillos a 36 in de excentricidad, tabla 2. |
| Muir (2008), <https://ej.aisc.org/index.php/engj/article/download/928/927>, entero | Fuerzas uniformes sin la condición de tamaño, y su ejemplo. |
| AISC, *Design Examples* v15.1, <http://www.aisc.org/media/q5fcgxxu/v151_vol-1_design-examples.pdf>, por extractos | II.B-1 (bloque de cortante, fuerza del ala) y II.C-3 (Whitmore). |
| AISC, *Design Examples* 13.ª ed., 15 páginas, <https://user.eng.umd.edu/~ccfu/ref/ConnExamples.pdf> | II.C-3 (riostra al alma de un pilar) y II.D-1 (palanca). |
| CIDECT, *Design Guide 3*, 2.ª ed., <https://res.cloudinary.com/engineering-com/image/upload/v1691093793/tips/CIDECT-Design_Guide_03_Ed02_mhxoam.pdf>, capítulo 5 y tabla A1 | Plastificación de la cara: axil y los dos momentos. |
| Virginia Tech, informe de placas de extremo, <https://vtechworks.lib.vt.edu/server/api/core/bitstreams/022dbc14-64d8-4dac-9056-8c65f20fc8c8/content>, resumen de parámetros y §2.8 | Mecanismo de cuatro tornillos extendido sin rigidizar, y parámetro del enrasado. |

Son conocimiento general, sin leer en su fuente: la forma exponencial de Fisher, la regla `s²/4g` de Cochrane, el ensanche de Whitmore y la fórmula 4m + 1,25e. No se pudo abrir el PDF completo de AISC v15.1 (acceso denegado). Por eso no hay un coeficiente publicado de soldaduras para comparar.

## 1. Convenio

Plano de la conexión x, y; z sale de él y separa las piezas. Momentos por la mano derecha. `Action` lleva tres fuerzas, tres momentos y su punto. Los factores, las curvas y las tensiones los da quien llama.

## 2. Grupos

**Elástico.** Pieza rígida sobre muelles. Una soldadura equivale a dos puntos de Gauss, exactos para el producto de dos funciones lineales. El giro fuera del plano se resuelve en ejes principales, y así una fila de tornillos admite el momento que puede resistir y da error con el otro.

**Centro instantáneo.** Las incógnitas son la dirección `n` del movimiento `[ux, uy, θL]`, un punto de la esfera. Se escala hasta que un conector llega a su límite. Se busca que la resultante `G(n)` sea paralela a la carga. Como cada conector absorbe trabajo, `G(n)·n > 0`: `G` nunca es opuesta a `n`, es homótopa a la identidad y cubre la esfera. Luego siempre hay solución. Newton amortiguado desde la carga y, si se detiene, desde los mejores de 400 puntos fijos. La carga es la que pide el equilibrio, no una suma de coeficientes. Las curvas por ángulo hacen el problema no conservativo, y por eso no se minimiza una energía.

## 3. Contacto y placa base

Presión `min(k·w⁻, p)` en un polígono y anclajes `min(kₐ·w⁺, T)`. La presión con tope es la diferencia de dos presiones lineales sin tope, así que sus integrales son exactas. El equilibrio minimiza una energía convexa de tres incógnitas.

El límite plástico es `λ = mín D(q) / (F·q)`, con `D` el trabajo de los topes en el movimiento rígido `q`. `D` es convexo, y se minimiza en el plano `F·q = 1`. Una carga fija, como el axil, resta su trabajo.

## 4. Palanca

Media ala con carga `T` y palanca `Q`: `T·m − Q·n` en el alma y `Q·n` en el tornillo. El límite es un programa lineal cuyos tres vértices son los tres mecanismos; el mínimo es exacto. En el elástico, el borde no se mueve:

```text
Q/T = [n·m²/(2EI) − 1/k] / [1/k + n²·m/EI + n³/(3EI)],   y cero si es negativo
```

La palanca desaparece cuando `k·n·m² ≤ 2EI`; con placa rígida es nula.

## 5. Líneas de rotura

`Mechanism` recibe nudos con su desplazamiento y piezas planas, y suma `|Δpendiente × lado|` en cada lado común. Comprueba que las piezas sean planas y que no haya un nudo en medio de un lado, que escondería una charnela. `least` busca las mejores medidas. Todo mecanismo da una carga igual o mayor que la real.

- Cara de tubo. Con axil sale la fórmula de CIDECT. Con momento, su mecanismo es el de una franja por medio lado; con dos o tres franjas sale hasta un 7 % menos en rectángulos largos, y se usa el menor.
- Placa de extremo, relativa a la viga, de una a cuatro filas interiores y una exterior. Las charnelas del alma se mueven entre filas.
- Tornillo junto a un borde. Con apoyo detrás, el borde no pasa del nivel del tornillo. Sale `4√(3 + 4e/m)`, a menos de un 8 % de `8 + 2,5e/m`.

## 6. Agujeros

**Bloque de cortante.** Entre filas paralelas a la carga hay huecos. Cada hueco se rompe a tracción o cuesta un plano de cortante en cada fila vecina, haga lo que haga el resto. Así, cada uno elige por separado, una vez con cortante bruto y otra con neto, y sale el mínimo de todas las combinaciones.

**Desgarro.** Distancia libre sobre la fuerza de cada tornillo: la menor de tres rectas, por el centro y por los dos lados del agujero.

## 7. Conexiones y componentes

- Reparto entre alas y alma elástico o solo por alas; las sumas son las de la barra.
- Riostra: equilibrio de cartela, viga y pilar con la forma de Muir. Mover fuerza al pilar deja un momento entre cartela y viga.
- Panel: `V = τ·d·t + 4M/h`; las cuatro esquinas son un mecanismo.
- Componentes: leyes poligonales en serie y paralelo. El momento plástico con axil es el mínimo, sobre los ejes de giro, del trabajo de los límites.

La fórmula usual con brazo equivalente para varias filas no es exacta: en el caso de la prueba difiere en 0,08 % del equilibrio, que es lo que se programa.

## 8. Comprobaciones

| Magnitud | Referencia | Diferencia |
| --- | --- | --- |
| Grupo 2 × 6, elástico, 8 ángulos | Lue, tabla 4 | menor que 0,0015 |
| Grupo 2 × 6, centro instantáneo, 8 ángulos | Lue, tabla 4 | menor que 0,0025 |
| Fila de 9 a 36 in, 5 ángulos | Iwankiw, tabla 2 | menor que 0,7 %, con dos decimales impresos |
| Riostra | Muir; AISC II.C-3 | redondeo de lo impreso |
| Palanca, 20 kips con 0,521 in | AISC II.D-1 | menor que 0,5 % |
| Bloque de cortante, 320 kips y 7,88 in² | AISC II.B-1 | redondeo |
| Whitmore, 19,4 in | AISC II.C-3 | redondeo |
| Cara de tubo, axil | CIDECT, tabla A1 | 1e-9 |
| Placa de extremo, 4 tornillos, extendida y enrasada | Virginia Tech | 1e-6 |

**Diferencia con lo publicado.** Con la carga casi centrada, los valores de Iwankiw no cumplen el equilibrio: a 2 in y 60° da 8,59 y aquí sale 8,272. Otro método, energía mínima a carga dada, da 0,340 in de deformación máxima con 8,272 y 0,56 in con 8,59. Lue da 11,571 a 89° y aquí sale 11,544.

Además: equilibrio de grupos mixtos y soldaduras con resistencia según el ángulo; placa sin anclajes, como una zapata, dentro y fuera del núcleo; sección fisurada con anclajes; placa cóncava con dos momentos contra una malla de 2 mm; bloque rectangular; equilibrio al 99,5 % del límite plástico y ninguno al 100,5 %; palanca elástica por trabajo virtual; bloque de cortante contra las 16 combinaciones a mano; leyes en serie y paralelo; capacidad de giro por los dos lados.

Exploración al azar, no conservada: 6000 grupos sin ningún fallo del centro instantáneo; 1500 placas con anclajes, con equilibrio al 50, 95 y 99 % del límite y ninguno al 102 %, salvo una sin converger al 99 % cuyo límite era 0,0017 veces la carga; 3000 uniones por componentes.

## 9. Límites

- La placa del contacto es rígida. La flexión sale después, por rectas que elige quien llama; la placa flexible y su palanca van aparte, con la T.
- Las líneas de rotura son cotas superiores de los patrones programados. No hay placas de extremo rigidizadas ni cuatro columnas de tornillos: se dan como `Mechanism`.
- La cara de tubo no combina axil y momentos. Como la superficie límite es convexa, sumar las tres fracciones es seguro respecto a estos patrones.
- En las soldaduras, el límite se mira en el centro de cada trozo, como en el método publicado.
- El centro instantáneo no combina tracción fuera del plano: faltaría una curva que dependa de las dos.
- El bloque de cortante arranca todos los tornillos a la vez; no mira bloques con parte de una fila. Los bordes oblicuos se miden sobre el eje del último tornillo.
- Whitmore y las fuerzas uniformes no dicen nada del pandeo de la cartela.
- Los tornillos pretensados que no deslizan se tratan solo con el método elástico y su rigidez.
