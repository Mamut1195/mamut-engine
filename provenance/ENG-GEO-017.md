# Bitácora de sala limpia · ENG-GEO-017

- Ticket / PR: MAM-1055, pilotes, grupos, encepados y cimentaciones a tracción. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulos `capacity`, `neutral_plane`, `axial`, `bending`, `curves`, `broms`, `group`, `block`, `cap` y `uplift` de `engine-geo::pile`, y el método `piles` de `engine-api`, por JSON, TOML, Rust y Python (sección 9), y en `foundations` (secciones 10 a 12). `lateral`, `spring` y `PileDiscretization` (ENG-GEO-005 y 006) no cambian.
- Fuentes permitidas usadas: las de la tabla. Son manuales públicos de USACE y FHWA, un libro que su autor publica gratis y un artículo.
- Derivaciones propias: las de las secciones 2 a 7.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y con ejemplos publicados, en `crates/engine-geo/tests/pile_{axial,bending,cap,capacity,group}.rs` y `crates/engine-api/tests/piles.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente, leída por las partes que se citan | Qué se tomó |
| --- | --- |
| USACE EM 1110-2-2906 (1991), <https://vulcanhammer.info/wp-content/uploads/2017/08/em-1110-2-2906.pdf> | Métodos α, β, `Nc` y `Nq` (4-3a), bloque (4-3b), grupo rígido por rigideces (4-5). |
| FHWA NHI-05-042 (2006), <https://vulcanhammer.info/wp-content/uploads/2017/08/fhwa-nhi-05-042-043.pdf> | Meyerhof con SPT (9.7.1.1a) y los ejemplos F.2.1.1, F.2.4.1, F.2.4.2, F.3.4, F.4.1 y F.5.4. |
| FHWA NHI-16-009, volumen 1 (2016), <https://www.grlengineers.com/wp-content/uploads/2016/09/nhi16009_v1.pdf> | α (7.2.1.3.2), β (7.2.1.3.4), Brown (7.2.1.3.5), Eslami-Fellenius (7.2.1.3.6), Nottingham-Schmertmann (7.2.1.3.7), bloque y `Nc` de Skempton (7.2.2.3), zapata equivalente (7.3.5.3) y plano neutro (7.3.5.7 y 7.3.6.1). |
| Fellenius, *Basics of Foundation Design* (2024), <https://vulcanhammer.net/wp-content/uploads/2024/06/436-the-red-book-basics-of-foundation-design-2024.pdf> | Eslami-Fellenius (7.9.7). |
| Reese, *Behavior of Piles and Pile Groups Under Lateral Load*, FHWA/RD-85/106 (1986), <https://highways.dot.gov/media/110696> | Presiones y ejemplos de Broms (7.1) y el coeficiente 0,93 del pilote largo empotrado en terreno creciente (ec. 6.81 y fig. 6.9). |
| USACE EM 1110-1-1905 (1992), <https://web.archive.org/web/2017id_/http://www.publications.usace.army.mil/Portals/76/Publications/EngineerManuals/EM_1110-1-1905.pdf> | Base que arranca el terreno de encima (5-7b). |
| Levy, *The uplift capacity of transmission pylon foundations*, Ground Engineering (2013), <https://emap-romulus-prod.s3.eu-west-1.amazonaws.com/wp-content/uploads/sites/9/2013/10/GE-Oct-2013-The-uplift-capacity-of-transmission-pylon-foundations-Levy.pdf> | Cono y cortante vertical, y que el cono ha quedado del lado inseguro en ensayos. |

No se leyeron los originales de Broms, Meyerhof, Brown, Eslami, Nottingham, Skempton, Coyle y Reese, Hetényi, Hrennikoff ni Saul: se citan por los manuales de la tabla o como nombre del método. La viga sobre terreno elástico, con y sin axil, es conocimiento general y se dedujo de nuevo en las pruebas. De Fellenius (1988) solo se vio un extracto de un buscador. IEEE 691 es de pago y no se usó. Meyerhof y Adams y EPRI EL-2870 no se pudieron leer.

## 1. Problema

Hacen falta la capacidad, el asiento y la respuesta lateral de un pilote, el reparto de un encepado y los esfuerzos para comprobarlo. Cada método va aparte. Los factores, límites y coeficientes de una norma los da quien llama; una correlación con autor lleva los suyos.

## 2. Capacidad axial

Todos los métodos dan lo mismo: tramos lineales de resistencia unitaria del fuste y una resistencia unitaria de punta. `Shaft` integra exactamente.

```text
α:         τ = α·su                 q = Nc·su
β:         τ = K·tan δ·σ'v          q = Nq·σ'v     con límite, o tensión constante bajo una profundidad crítica
Meyerhof:  τ = 2N' o N' kPa ≤ 100   q = 400 No + 40 (Nb − No) Db/b ≤ 400 Nb (300 en limo) kPa
Brown:     τ = Fv·(A + B·N60)       q = 3,55·N60 ksf, con N60 entre 3 y 50
Eslami:    τ = Cs·qE                q = Ct·media geométrica de qE,  qE = qt − u2
Nottingham: τ = K·fs                q = (q1 + q2)/2, camino de mínimos de 0,7 a 3,75 b
```

- Entre lecturas del cono todo es lineal y se integra en forma cerrada, incluidos el logaritmo y el camino de mínimos. El resultado no depende de cada cuánto se leyó.
- **Brown en grava no lleva constantes.** La fila de grava de la tabla 7-10 del manual da el mismo valor para A y B en compresión, y parece una errata. Quien tenga el original puede dar su recta.
- Compresión `= fuste + punta − peso`; tracción `= fuste a tracción + peso`. El peso descuenta el agua. Dar peso cero reproduce los métodos a mano que lo ignoran.
- Plano neutro solo con fuerzas: `Qd + negativo(z) = punta + positivo(z a L)`. El primer miembro crece y el segundo baja, así que hay un solo corte y se halla por bisección.

## 3. Carga y asiento

`w' = −Q/EA` y `Q' = peso − perímetro·τ(w − s)`, con `s` el asiento del terreno. Se integra desde la punta hacia arriba con Runge-Kutta de orden 4 para un asiento de punta dado. No hay sistema no lineal, y por eso sigue también las curvas que pierden resistencia tras el pico. Para una carga, se busca el asiento de punta.

## 4. Carga lateral

`(EI·y'')'' + P·y'' + p(y, z) = 0`, con vigas cúbicas y el terreno repartido e integrado con cuatro puntos de Gauss, no en los nudos. Newton con búsqueda en la dirección del paso, y rigidez secante donde la tangente es singular.

Dos fallos que encontró la exploración con entradas al azar, ya corregidos y con prueba:

- **Falso equilibrio.** Con el terreno casi agotado, la matriz tangente era singular salvo por el redondeo. El paso salía de 10¹¹ m, y el redondeo de las fuerzas con esa flecha era mayor que la carga, así que la tolerancia lo daba por bueno. Ahora se descarta el paso que va más allá de lo posible, y es un error que el redondeo tape la carga.
- **Carga posible rechazada con compresión.** Newton desde el reposo puede toparse con una rigidez que no es definida positiva aunque haya equilibrio más allá. Entonces se mueve la cabeza por pasos hasta que toma la carga.

Con compresión la carga puede tener un pico; se devuelve el estado anterior a él.

Broms sale de la estática de sus presiones: `9·su·b` desde 1,5 b en arcilla y `3·Kp·γ'·z·b` en arena. El manual omite la excentricidad de la cabeza fija en algunas ecuaciones; aquí cuenta siempre.

## 5. Grupo

Cada pilote tiene seis movimientos de cabeza, lineales en los del encepado, `v = A·U`. La rigidez es `ΣAᵀkA`. Los signos en cada plano de flexión son los de `bending`, para pasar de uno a otro sin cambios.

Con curvas, `iterate` busca el movimiento `U` del encepado en el que `R(U) = F − ΣAᵀq(A·U)` es cero. Da pasos de Newton, `ΔU = (ΣAᵀk_tA)⁻¹·R`, con la rigidez tangente `k_t` de cada pilote, y con la secante donde la tangente no sujeta el encepado. Cada paso se acorta, o con la secante se alarga, hasta que `R·ΔU` casi se anula: con curvas que solo crecen, eso es bajar por una energía convexa, y hay como mucho una solución. Acaba cuando lo que falta de cada fuerza y momento no pasa de 1e-6 de los mayores. Si en 25 pasos lo que falta no baja un 10 %, no hay equilibrio cerca: los pilotes se mueven sin fin.

**Falso equilibrio corregido.** Antes se repetía con la rigidez secante hasta que las fuerzas de los pilotes dejaban de cambiar. Con una carga centrada sobre pilotes iguales, cada uno lleva `V/n` con cualquier rigidez, así que no cambiaban nunca y el primer o segundo paso se daba por bueno: nadie miraba si la curva daba esa fuerza con ese movimiento. Con cuatro pilotes de 691,2 kN y 9000 kN, más un momento de 300 kN·m, el encepado bajaba 652 078 m sin `failure`. Por debajo de la resistencia el asiento también salía corto: con un grupo de 1337,6 kN por pilote y el 99 % de la carga, 5,0 mm donde el pilote solo da 21,1. Es el mismo cálculo bajo una estructura, en `foundations.piles`.

Tracción:

- Con otra rigidez, la energía es convexa y hay una sola solución.
- Si el encepado se separa y el pilote pierde también lo lateral, las fuerzas saltan. Puede haber varias soluciones o ninguna. Se cambian todos los pilotes que contradicen su estado y, si eso entra en un ciclo, uno a uno.

El grupo no calcula la interacción entre pilotes: los factores los da quien llama, en la rigidez o en el multiplicador p.

Bloque: lados con la resistencia del terreno, y `Nc = 5(1 + D/5B)(1 + B/5L) ≤ 9`. El asiento usa la zapata equivalente, con `settlement` o con reparto uniforme que se abre.

## 6. Encepado

- `section` suma lo que hay más allá de un plano vertical. `inside`, lo que hay dentro de un perímetro convexo. Un pilote cortado cuenta por la parte de su área. No se elige ninguna distancia ni factor.
- Bielas: con reacciones `R` en `p`, el tirante `Rᵢ·Rⱼ·|pᵢ − pⱼ|/(h·ΣR)` equilibra todos los nudos, porque `Σⱼ Rᵢ·Rⱼ·(pⱼ − pᵢ)/ΣR = Rᵢ·(c − pᵢ)`, con `c` la resultante. Con dos y tres pilotes es la única solución.
- Con cuatro sobra una incógnita. Los pesos `w` con `Σw = 0` y `Σw·p = 0` dan un estado propio `wᵢ·wⱼ`. Restarlo hasta anular una diagonal deja los tirantes en los lados.

## 7. Tracción de torres

Cono: peso del tronco de terreno, exacto con Simpson porque el área es una parábola. Cortante vertical: prisma más rozamiento. Base profunda: resistencia sobre el anillo. El bloque de pilotes en arena que se abre 1H:4V es el cono con tangente 0,25. La documentación dice que en los ensayos que cita Levy la mitad de 45 torres no llegó a su carga con el cono.

## 8. Comprobaciones

| Magnitud, FHWA NHI-05-042 | Publicado | Diferencia admitida en la prueba |
| --- | --- | --- |
| F.2.4.1, fuste, punta y total | 1648, 182 y 1830 kN | 0,1 %, 0,5 % y 0,1 % |
| F.2.4.2, fuste y punta | 898 y 715 kN | 0,1 % y 0,3 % |
| F.2.1.1, fuste y punta unitaria | 418 kN y 6724 kPa | 0,2 % y 0,01 % |
| F.2.4.1, bloque | 94 654 kN | 0,01 % |
| F.5.4, peso y rozamiento del bloque | 6412 y 41 452 kN | 0,1 % y 0,01 % |
| F.3.4, asiento por capas | tabla F-4 | 0,11 mm por capa |

En F.2.1.1 el manual redondea la punta a 854 kN; salen 852.

Broms contra los ejemplos de FHWA/RD-85/106, en kip: 13,4, 50,3, 63,2 y 94,2 en arcilla; 34,36, 40,4 y 56,4 en arena, a 0,4 %. El momento publicado de 57,0 kip·ft sale 56,6. En F.4.1 la fórmula da 201,2 kN y el manual lee 219 en un gráfico logarítmico, un 8 % más. Además, la carga de colapso de un pilote rígido sobre curvas p-y plásticas coincide con Broms entre −1 % y +0,5 %.

Contra soluciones cerradas e independientes:

- Axial: terreno lineal con punta elástica, 1e-8. Plano neutro con t-z rígido contra el de solo fuerzas, 0,2 %.
- Lateral: series de potencias para pilote finito en terreno uniforme (2e-6) y creciente (5e-6), en flecha, giro, momento y cortante a toda profundidad. Viga sin fin con axil de 0, 0,3 y 0,7 veces `√(k·EI)`, 1e-5, y pandeo a ±1 % de esa carga. El error baja con la cuarta potencia del tamaño.
- Rigidez de cabeza secante: devuelve las fuerzas a 1e-7. La tangente predice un cambio pequeño a 0,2 %.
- Grupo: equilibrio, compatibilidad y ley de cada pilote en 160 casos con pilotes desiguales e inclinados. Iterado sobre curvas p-y, da el pilote solo a 1e-4.
- Grupo sobre curvas de dos tramos, a mano: 1,15 MN a 25 mm en un lado y 0,35 MN a 3,5 mm en el otro, 1e-7. Con curvas que se agotan, falla con 4,01 MN donde caben 4, también a tracción, y con un momento de 1,02 MN·m donde cabe 1.
- Grupo centrado contra un pilote solo, por sus curvas t-z: 5,2361 y 5,2356 mm al 90 % de la resistencia, 21,1206 y 21,1206 al 99 %, 40,3931 y 40,3931 al 99,9 %. Al 100,1 %, al 150 % y a tracción al 120 %, `failure`.
- Cono CPT: contra decenas de miles de rebanadas, 1e-7; el camino de mínimos, 2e-4.
- Encepado: a mano y desde los dos lados de cada sección, 1e-9. Bielas: equilibrio de todos los nudos con reacciones desiguales.

Exploración borrada: 8000 cargas laterales al azar sobre curvas de forma irregular. En todas las aceptadas, la rigidez secante devuelve la carga a 1e-5, y ninguna carga rechazada quedó por debajo del cortante de un estado hallado imponiendo flechas de 0,2, 1, 5 y 20 m. Y 20 000 grupos con pilotes que se separan: en 50 existía un equilibrio, hallado probando todas las combinaciones, que `Separates` no encuentra y rechaza con error.

## 9. Método `piles`

Datos y validación en `engine-api/src/piles/` (`soil`, `single` y `group`), y cálculo en `run/piles.rs` y `run/piles/groups.rs`. Las cargas de un grupo van aparte del grupo, en `group_loads`, para que las reacciones de una estructura puedan ocupar su lugar sin cambiar el grupo.

Lo que se añadió al núcleo para conectarlo:

- `curves`: elige los puntos de las curvas de Matlock y Reese, 24 con paso cúbico hasta la meseta, y da a una curva t-z el rozamiento de cada profundidad. Matlock queda a menos del 1 % de la fórmula entre 1 y 100 mm.
- `Pile::head_curve`: carga-asiento de la cabeza ya resuelta, a 1e-3 entre puntos. `Pile::moved`: el pilote lateral con flecha y giro impuestos, con su rigidez secante.
- El pilote lateral factoriza con una `LDLᵀ` de banda, de tres columnas, en vez de la de referencia, que es densa.
- `cut_section` y `cut_perimeter` calculan una vez la geometría de cada corte del encepado, y `with_loads` cambia las cargas.
- Un grupo con las curvas de un pilote itera hasta que las fuerzas de las curvas equilibran la carga a 1e-6 de la mayor (sección 5).

Decisiones:

- Reese (1974) supone terreno uniforme. Con capas se le da el peso `σ'v/z`, que devuelve la tensión efectiva real. Con el peso de la propia capa, una arena bajo arcilla blanda resistía de más.
- Más allá del último punto de una curva de quien llama, la resistencia se queda en la última. Sin eso, `tz` prolonga el último tramo, y la punta pasaba de su resistencia.
- `tension_ratio`, `tension`, `axial_factor` y `p_multipliers` no tienen valor por defecto: ninguno es seguro.
- Una carga que nada sujeta lleva `failure` y no detiene las demás.
- `settlement.ground` con algún asiento exige `tension_ratio` en todas las capas. El terreno que baja más que el pilote se cuelga de él por el lado a tracción de la curva t-z. Sin la relación ese lado valía cero y el rozamiento negativo desaparecía sin decirlo: 300 kN de carga máxima donde son 812.
- El bloque se compara con todas las cargas, también las que los pilotes no sostienen.
- Las bielas usan la reacción entera de cada pilote, con el peso del encepado, como si bajara por la columna: del lado seguro.

Fallo que encontró el fixture, corregido y con prueba: en el plano sin carga, el giro del encepado deja flechas de 1e-20 m. El tramo negativo de cada curva p-y se interpolaba desde su extremo lejano, y la resta dejaba más ruido que fuerza, así que Newton no acababa. Ahora se parte del extremo cercano al origen. `HeadCurve::stiffness` tenía el mismo defecto.

| Prueba de `engine-api` | Referencia | Tolerancia relativa |
| --- | --- | --- |
| Capacidad con agua, peso y factores, plano neutro y Broms corto | a mano | 1e-9 |
| Flecha y giro de la cabeza con fuerza y momento | Hetényi, pilote largo | 2e-4 |
| Asiento a compresión y a tracción con curvas lineales | `EA·w'' = k·w` | 1e-7 |
| Reparto, sección, punzonamiento, bielas y bloque, y carga que gobierna | a mano | 1e-9 |
| Asiento del bloque | integral | 2e-3 |
| Grupo con curvas no lineales | el pilote solo con las mismas fuerzas | 1e-4 lateral, 1e-3 axial |
| Rozamiento negativo por curvas, arcilla de 40 kPa y 300 kN | `300 + 64z = 57,6 + 64(20 − z)`: 8,106 m y 818,8 kN, con todo el rozamiento movilizado | 1e-3 el plano; 1 % menos la fuerza, porque junto al plano el rozamiento no llega al máximo |

## 10. Grupos bajo una estructura

`foundations.piles` usa los tipos `soils`, `piles` y `groups` del método y cambia `group_loads` por `group_supports`: grupo, nudo de cada columna, dirección `along` y casos. En cada caso, lo contrario de las seis reacciones del nudo, girado a los ejes del grupo, actúa en la columna; el resto es el mismo cálculo.

Espectro: las seis reacciones de una columna están en una caja `[mín, máx]⁶`, pero no se sabe qué puntos de ella actúan a la vez. Se calculan sus vértices, 64 como mucho.

- Con rigideces en números y todos los pilotes sujetos, las fuerzas son lineales en las reacciones. Axiles, momentos y cortantes de una sección y la fuerza de un perímetro son lineales; el cortante y el momento de un pilote y el momento de un perímetro, que juntan dos direcciones con `hypot`, son convexos. El máximo de una función convexa en una caja está en un vértice. El asiento del bloque crece con la carga vertical.
- Si un pilote que no tira igual que empuja no se despega en ningún vértice, tampoco dentro: los asientos de la cabeza son lineales, y una combinación convexa de valores no negativos no es negativa. Si se despega en alguno, es un error.
- La rigidez de las curvas no es lineal: error.
- El tirante entre dos pilotes, `Rᵢ·Rⱼ/ΣR`, no es convexo. Con `R₁ + R₂` fijo es mayor en el centro que en los extremos: error con `struts`.
- Con varias columnas harían falta `2^(6n)` vértices: error. No es imposible, es que no está hecho.

Pruebas en `tests/pile_foundations.rs`, a mano y con tolerancia de 1e-7: `V/4 ± M/(4·x)` con el momento llevado al pie del encepado y dos direcciones `along`; dos columnas sobre cuatro pilotes; con espectro, `V/4 + M_y/4 + M_x/3.2` con los extremos de cada reacción, y los errores de despegue y de bielas.

## 11. Hormigón del grupo

`concrete` compara las fuerzas de un grupo con secciones de `concrete_design`. No hay comprobaciones nuevas: el pilote usa las de las barras, la sección del encepado las de los muros, y el punzonamiento las de las zapatas.

- Signos. En la sección una tracción es positiva, `y` es la dirección del plano 1 del pilote y `z` la del plano 2. Con el momento positivo del pilote, el de una fuerza lateral positiva sobre la cabeza, `Mz = −M₁` y `My = M₂`.
- Axil bajo la cabeza. El fuste lo toma poco a poco, así que está entre el de la cabeza y cero. El conjunto de fuerzas que resiste una sección es convexo: si resiste en los dos extremos con un momento, resiste entre ellos.
- El momento de una sección del encepado se reparte en todo su ancho. Es la media, no el pico junto al pilar.
- El perímetro descuenta lo que los pilotes y el peso toman dentro. Uno que rodea todo el encepado no existe y se omite.

Espectro. Los vértices del apartado 10 bastan si lo que se compara es convexo en las reacciones.

- La utilización de una sección es la escala a la que la fuerza sale de un cuerpo convexo que contiene el origen: es convexa. Con `factors` que cambian con la deformación el cuerpo puede no serlo: error.
- Con `shear_tension`, la tracción `c·|V|` se suma al axil. En un punto interior, `|V|` no pasa de la media de los vértices, así que el punto cae entre los vértices con su tracción y los vértices sin ella. Se comparan los dos juegos, en el pilote y en el encepado.
- La tensión de un perímetro en cada punto es lineal, y su valor absoluto, convexo.
- `service` y las bielas piden fuerzas que actúan a la vez: error.

Pruebas, a mano: bloque rectangular y barras en una sección del encepado, `V/(u·d)` en dos perímetros, tirante, pilote a tracción pura `N/(A·fy)`, cortante de dos direcciones, y con espectro la suma de los dos cortantes extremos.

## 12. Terreno bajo una zapata

`foundations` da cuatro cosas que ya estaban en `engine-geo`; aquí solo se conectan. Sus fuentes están en los apartados 7 y 8, en ENG-GEO-009 y en ENG-GEO-012.

- `bearing.lower`: `TwoLayers`. El ancho y el largo son los del área eficaz de cada caso. El método pide carga vertical; una fuerza horizontal es un error, porque quitarla daría una capacidad insegura.
- `pullouts`: la tracción de la columna, `−N`, frente a cada forma de arranque, con un factor. No usa `weight` ni `weight_factors`: el peso propio va en `foundation`, ya sin el del terreno que ocupa. La tracción es lineal en la reacción, así que con espectro basta el extremo. Una zapata con viga de enlace se rechaza, porque la viga cambia lo que le llega.
- `base_springs`: los resortes van al centro de la base. Con la zapata girada llevan `rotation`, con sus ejes por filas. No se añaden solos al modelo: el nudo de una zapata pide un apoyo en Uz, así que los resortes van entre ese nudo y otro en el mismo sitio. `model.base_springs` los pone ([ENG-GEO-029](ENG-GEO-029.md)).
- `settlement.flexibility`: la derivada del asiento en cada centro respecto a la fuerza en cada zapata, en el estado de cada caso.

`engine_analysis::pile::solve` no se conecta: `lateral` y `settlement` de `piles` ya dan la flexión con p-y y el asiento con t-z y q-z. En `solve` los dos tampoco se influyen, porque no tiene rigidez geométrica.

Pruebas en `tests/foundations.rs`, a mano y con tolerancia de 1e-7: las tres formas de dos capas con `Nc·sc = (π + 2)·(1 + 0.2·B/L)`; tronco de pirámide, prisma con rozamiento y base; resortes de un cuadrado, `4.7·G·B/(1 − ν)` y `4·G·B³/(1 − ν)`, puestos de nuevo en un modelo; y con terreno lineal, el asiento igual a la suma de flexibilidad por fuerza.

## 13. Límites

- α, β, K, Nq, Cs y los factores de grupo los da quien llama. Los gráficos de α, los de Ks y el método de Nordlund no se programan: son figuras leídas a ojo.
- El pilote lateral es elástico; no hay sección que se agriete ni rótulas. La compresión es constante a lo largo del pilote.
- Las curvas p-y, t-z y q-z no tienen memoria: ni ciclos ni descarga.
- El encepado es rígido. Los pilotes no interactúan salvo por los factores de quien llama.
- Con curvas que pierden resistencia tras el pico (`residual < 1`) un grupo puede tener varios equilibrios. Se da uno, que puede no ser el que se alcanza al cargar despacio: en 2 de 40 grupos al azar, con cargas excéntricas, el motor halló equilibrio donde una subida lenta se para al 92 % y al 85 % de la carga. Seguir ese camino pide la historia de la carga, que no es un dato. Con `residual = 1` no pasa.
- `Separates` puede no hallar un equilibrio que existe; da error, nunca un resultado falso. `Tension::Stiffness` no tiene ese problema.
- Las bielas son para una sola columna, sin pilotes a tracción y solo con cargas verticales.
- `inside` admite solo perímetros convexos.
- Torres: no hay interacción entre conos vecinos, succión ni carga inclinada. Los métodos de Meyerhof y Adams y de EPRI no están porque no se pudieron leer.
- Con las curvas de un pilote, los momentos de su hormigón ya llevan la compresión sobre la deformada, también en el tramo fuera del terreno; la carga crítica y la esbeltez están en `buckling` ([ENG-GEO-028](ENG-GEO-028.md)). Con rigideces en números solo se compara la cabeza, porque no se conoce el momento más abajo, y no hay segundo orden.
- No se comprueban las bielas, los nudos ni el anclaje de los tirantes: `concrete.ties` compara solo la tracción de sus barras.
- Bajo una estructura, el grupo no cambia la rigidez de los apoyos del modelo: si importa, hay que darla en el modelo.
- En `piles` la sección del pilote es una sola, `beta` y `alpha` no eligen su coeficiente, y el efecto de un pilote inclinado en sus curvas p-y no se cuenta.
- La capacidad del bloque es solo de arcilla y a compresión; el bloque a tracción está en `uplift`, y solo una zapata lo usa por JSON.
- Los conos de dos zapatas vecinas no se descuentan: hay que bajar el ángulo.
- Dos capas y resortes de base son para zapatas; un grupo de pilotes no los usa.
