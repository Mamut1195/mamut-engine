# Bitácora de sala limpia · ENG-CNX-005

- Ticket / PR: MAM-1055, lo que la aplicación de uniones de acero todavía pedía. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: los campos nuevos de `connections` en `engine-input/1` y en `results/1`, y lo que piden a `engine-connections`. Sigue a ENG-CNX-004 y a ENG-ANC-001.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket." De `mamut-steel-connections` se leyó, por encargo, qué datos tiene y qué deja sin comprobar.
- Revisor de sala limpia: PENDING.

Ninguna norma se nombra en el motor. Sus coeficientes y límites son datos de quien llama.

## 1. Placas de refuerzo del alma en el panel

El alma, el marco de esquinas y cada placa tienen la misma distorsión `γ`. Cada uno toma `min(k γ, V_y)`, con `k = G b t` y `V_y = τ_y b t` en una placa, y `4 k_c/h` y `4 M_c/h` en el marco. La suma crece con `γ` por tramos rectos: se quitan en orden los que ya fluyen y el resto da `γ`. La resistencia es la suma de todos los `V_y`, porque el cortante de un panel es dúctil.

Una placa en cortante puro tiene la misma fuerza por longitud en sus cuatro bordes, `q = V_d/b`: la vertical equilibra el cortante, y la horizontal, su par. Con `develop`, `q = τ_y t`.

No están: una placa que sigue más allá del panel sin soldadura horizontal, la flexión por estar a un solo lado del alma (media suma de los dos espesores) ni el espesor mínimo contra el pandeo, que es una regla de cada norma.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Reparto elástico, con la placa ya en fluencia y con todo en fluencia | A mano | 10⁻⁹ |
| Suma de alma, marco y placas en 200 distorsiones | `Panel::at` más cada placa, con la distorsión como dato | 10⁻⁹ |
| Fila, límites y unidades por el motor | A mano | 10⁻⁹ |

Pruebas en `crates/engine-connections/tests/joints.rs` y `crates/engine-api/tests/connection_details.rs`.

## 2. Separaciones y distancias a los bordes

Es geometría: la pareja más cercana, los vecinos de cada fila en un ángulo dado y en su perpendicular, la distancia de un punto a un segmento y la de dos segmentos, cero si se cortan. Dos pernos están en la misma fila si su desvío no pasa de 10⁻⁹ veces el tamaño de la disposición. Los límites son datos; una medida igual a su límite, con 10⁻⁹ relativo, lo cumple.

No entra en `governing`, que es la parte en uso de una resistencia: una separación igual a su mínimo daría 1 y taparía a todas las demás. Por eso lo que no cumple sale en `unmet`.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Filas desiguales, también giradas, bordes inclinados y soldaduras que se cruzan | A mano | 10⁻¹² |
| Pareja más cercana de 50 disposiciones al azar | Todas las parejas | 10⁻¹² |
| Disposición propia y la de un grupo, por el motor | A mano, y una contra otra | 10⁻⁹ |

Pruebas en `crates/engine-connections/tests/layout.rs` y `crates/engine-api/tests/connection_details.rs`.

## 3. Equilibrio de un nudo

`sends` no basta. Cada fuerza enviada es una acción aparte de quien la recibe, con su fila, y ninguna pieza suma las de varias; además solo envían los empalmes y las rótulas. Lo que sí dice ya es qué parte de una fuerza enviada no toma su destino, en `left_out`. Faltaba la suma, y es lo único que añade `balances`: `ΣF` y `Σ(M + r × F)` en el nudo, contra el tamaño que admite quien llama. No recibe fuerzas de `sends`, porque estas van en los ejes de la pieza que las da, y las dos vigas de un nudo los tienen opuestos.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Fuerzas en el espacio con sus momentos, y su reacción en otro punto | A mano | 10⁻⁹ |
| Nudo en K: sus ramas y el cordón | `along` y `out_of_balance` de `tube_joints` | 10⁻⁹ |

Pruebas en `crates/engine-api/tests/connection_details.rs`.

## 4. Armadura de anclaje

La grieta separa el cuerpo de hormigón, y las barras que la cruzan son el único tirante: toman toda la carga, sin sumar el hormigón. En tracción, cada anclaje reparte la suya a partes iguales entre las barras a su alcance. Es un reparto que equilibra las fuerzas, no la elección de una rigidez: si las barras no rodean al anclaje queda un par, y por eso el resultado da la distancia entre las dos resultantes. Sin lugares, cada anclaje tiene las suyas.

En cortante, el tirante va en su dirección y toma esa componente. Lo que no va en la dirección de ninguna barra sigue en el hormigón y se compara con `shear_breakout`. Un tirante a una distancia `e` bajo el cortante, con brazo `z` hasta la compresión, toma `V(1 + e/z)`: es el momento en el punto de la compresión. `offset` es obligatorio para que nadie lo olvide.

`tension_breakout` deja de compararse y sigue sirviendo a `pryout`. Hasta ahora había que quitarlo, y con él se perdía el cabeceo. En `interaction`, cada armadura ocupa el sitio del hormigón que sustituye.

La resistencia de una barra (fluencia y longitud a cada lado de la grieta), el alcance y el brazo `z` son datos de quien llama.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Un anclaje con 60 kN y 30 kN, con las barras y resistencias del ejemplo | STATIX, EN 1992-4: 98 % y 31 % | Redondeo del ejemplo |
| Fuerza del tirante con `e/z` | EN 1992-4, fórmula (6.6) | 10⁻⁹ |
| Reparto entre barras comunes y resultante descentrada | A mano | 10⁻⁹ |
| Cortante inclinado con barras en una sola dirección | El borde con solo la otra componente | Ninguna |
| Placa base entera, con interacción y cabeceo | A mano, y la misma placa sin armadura | 10⁻⁹ |

Pruebas en `crates/engine-connections/tests/anchorage.rs` y `crates/engine-api/tests/connection_details.rs`.

Fuentes, leídas en extractos de búsqueda y no enteras:

- STATIX, *Anchor reinforcement to EN 1992-4: worked example*: https://statix.engineering/learn/anchor-reinforcement-en-1992-4
- EN 1992-4:2018, 6.4 y fórmula (6.6): https://pdfcoffee.com/bs-en-19924-2018-pdf-free.html

## 5. Placa extrema con rigidizador y con fuerza axial

El rigidizador sujeta la placa fuera del ala como el alma la sujeta dentro. La placa se pliega sobre él y sobre el ala, hasta un borde libre: es el patrón que ya había para el ala de una columna junto a una placa de continuidad y cerca del extremo (`ColumnFlange`), y se usa ese. El motor busca el menor trabajo entre las filas juntas y en grupos.

Con fuerza axial `N` (tracción positiva) en el eje de la viga, a la altura `a` del centro del ala comprimida, el equilibrio de momentos en ese centro da `M + N a = Σ T h`. La compresión que queda es `Σ T − N`. Si toda la tracción estuviera en la fila más alta, `h_1`, sería `(M + N a)/h_1 − N`; si eso es negativo, esto es, `M < N (h_1 − a)`, el ala puede no estar comprimida, y el motor lo rechaza en vez de girar sobre ella. Con `M + N a ≤ 0`, las filas están en el lado comprimido y la demanda es cero.

### Diferencia con las fórmulas publicadas

Cerca del borde libre, el motor da menos que la guía 39 del AISC, y la diferencia es justo un término de su fórmula, `b h_1/(4 d_e)`: una charnela a lo largo de la fila más alta, con la franja hasta el borde girando `1/(2 d_e)`. En el patrón del motor esa franja sigue plana hasta el borde y no hace falta la charnela. Las líneas de rotura dan una cota superior, así que el patrón de menos trabajo es el que vale: el motor queda del lado seguro, un 15 % por debajo en el ejemplo de cuatro pernos y un 13 % en el de ocho. Lejos del borde los dos coinciden.

| Qué | Publicado | Motor | Diferencia |
| --- | --- | --- | --- |
| Cuatro pernos con rigidizador, ejemplo 5.3-2 (in) | 233 (la fórmula da 232,77) | 198,70 | `b h_1/(4 d_e)` = 34,07; sin él, menos de 10⁻³ |
| Ocho pernos con rigidizador, ecuación 6-10 con los datos del ejemplo 6.3-3 (in) | 528,24 | 457,62 | `b h_1/(4 d_e)` = 70,63; sin él, menos de 10⁻³ |
| Cuatro pernos, borde lejano (in) | 318,923 | 318,923 | Menos de 2·10⁻³ admitido en la prueba |
| Trabajo exterior e interior del mismo patrón | Uno contra otro | | 10⁻⁹ |
| Momento con axial, de tracción y de compresión | A mano, con la fuerza de cada ala | | 10⁻⁹ |
| Fila, límites y envío desde un empalme, por el motor | A mano | | 10⁻⁹ |

No están el espesor ni las soldaduras del rigidizador: las líneas de rotura no dicen qué parte de la fuerza pasa por él.

Pruebas en `crates/engine-connections/tests/plates.rs` y `crates/engine-api/tests/connection_details.rs`.

Fuente, leída en extractos y no entera:

- AISC, *Design Guide 39, End-Plate Moment Connections* (2023), tabla 5-11, ejemplos 5.3-2 y 6.3-3 y ecuación 6-10: https://pdfcoffee.com/aisc-design-guide-39-end-plate-moment-connections-2023-4-pdf-free.html
