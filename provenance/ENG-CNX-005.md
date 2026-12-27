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
