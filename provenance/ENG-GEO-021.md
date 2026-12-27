# Bitácora de sala limpia · ENG-GEO-021

- Ticket / PR: MAM-1055, límites de las zapatas con fuerzas dadas. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: extremos escritos en `footings` con varias columnas y con vigas de enlace; `piles` en `footings`; `strip_length` en las zapatas; `compression_only` en `member_beds`; `stations` en los muros de `retainingWalls`.
- Fuentes permitidas usadas: ninguna nueva. Equilibrio y la búsqueda de [ENG-GEO-015](ENG-GEO-015.md) y [ENG-GEO-019](ENG-GEO-019.md).
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: fuerza bruta sobre todos los vértices.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Varias columnas que oscilan

`footings` ya llevaba `force_swing` y `moment_swing` de cada columna hasta `largest_in_wide_box`; faltaba demostrarlo.

**Qué datos hacen falta.** El semirrango de cada una de las cinco componentes de cada columna. Un espectro da el mayor valor de cada una, no con qué signo llega respecto de las demás. Los estados posibles están dentro de la caja `centro ± semirrango` de `5·n` variables, sea cual sea la correlación, y el peor de la caja no queda por debajo del peor real. Un signo supuesto entre dos columnas quitaría estados y podría quedar del lado inseguro; por eso no se admite. Quien tenga estados simultáneos los da como casos.

**Precio.** La caja contiene estados que no ocurren, como todas las columnas a la vez arriba. El motor no puede acotar cuánto sobra sin conocer la correlación.

**Comprobación.** Fuerzas y semirrangos al azar, con escalas 0,5, 1, 1,5 y 2,5, contra cada vértice dado como un caso propio:

| Zapata | Vértices | Documentos | Zapatas estables | Peor resultado por debajo |
| --- | --- | --- | --- | --- |
| Dos columnas, y par con viga de enlace | 1024 | 400 | 455 | 4,8e-6 en deslizamiento con adherencia y contacto parcial; 3e-13 en lo demás |
| Tres columnas | 32768 | 16 | 15 | 9e-14 |

Se compararon presión, contacto, vuelco, deslizamiento, capacidad, flexión, cortante, punzonamiento, cortes y viga. El peor caso de `unstable` coincidió en todos. La búsqueda tarda hasta 0,45 s por documento en release, con la máquina compartida.

**Límite.** Es una búsqueda local, no una cota, en lo que no es lineal. En un caso sin equilibrio se para en el fallo, así que los demás valores de ese caso no son los peores; `unstable` lo nombra.

## 2. Grupos de pilotes en `footings`

`footings` rechazaba `piles`, aunque `foundations.piles` ya lee las reacciones de un documento. Ahora las lee de las fuerzas dadas, sin otra cuenta. Un caso que oscila entra como los extremos de un espectro, con las condiciones de ENG-GEO-017: una columna por grupo y rigideces en números, donde el peor está en un vértice porque todo es lineal.

Comprobado: el grupo es idéntico, bit a bit, al del método `piles` con esas cargas; con oscilación, la compresión de cada pilote es la peor de los 32 signos, a 1e-12.

## 3. Asiento de una zapata corrida

La franja no tiene longitud, y el asiento depende de ella. `strip_length` da la de la zapata entera, con la franja en el centro. La presión neta es la de la franja, y el rectángulo cargado, el entero. Lo demás no la usa.

Comprobado: una franja de 1 m de una zapata de 12 m, junto a otra aislada, da el asiento de las dos y la distorsión de la zapata entera, a 1e-12.

## 4. Suelo que no tira bajo barras Winkler

Con `w` el descenso hacia el suelo, la reacción por longitud es `k·max(0, w)`. Dentro de una barra, `w` es el mismo cúbico de Hermite de ENG-GEO-002:

- El contacto son los tramos con `w ≥ 0`. Se parte el cúbico en sus puntos de giro, que salen de una ecuación de segundo grado, y en cada tramo monótono hay como mucho un cero, por bisección hasta el último dígito.
- La matriz es `∫ k N Nᵀ dx` en esos tramos, con cuatro puntos de Gauss en cada uno, exactos para grado seis.
- La reacción es cero donde acaba el contacto. Por eso la fuerza es la matriz por los desplazamientos, y la derivada no lleva término por el movimiento de ese borde: la matriz es la tangente.
- En reposo, toda la barra apoya, y Newton empieza con la matriz bilateral. Si toda apoya, se usan las mismas funciones cerradas y el resultado es idéntico al bilateral.

`member_ground` lee el suelo bilateral y le quita la fuerza y el momento de los tramos que tiran.

Comprobado, en el plano y en el espacio:

| Caso | Referencia | Error máximo admitido |
| --- | --- | --- |
| Viga larga sin peso, carga de 400 kN en el centro, barras de 0,5 m | Se despega en `x = π/(2λ)`, donde la viga libre de Hetényi de longitud `π/λ` tiene flecha nula en sus extremos; flecha `Pλ/(2k)·(cosh π + 1)/senh π` y momento `P/(4λ)` por el mismo factor | 1e-3 en contacto y momento, 1e-4 en flecha y presión |
| Una sola barra muy rígida con la carga fuera del núcleo central | Triángulo de longitud `3(L/2 − e)` y máximo `2P/(3(L/2 − e))` | 1e-5 en contacto, 5 Pa en 250 kPa |
| Todo en contacto | El suelo bilateral | Idéntico |

Medido en la viga larga, en 12 m, con Newton en seis vueltas:

| Barras | Contacto | Presión máxima | Momento |
| --- | --- | --- | --- |
| 1 m | −2,8e-5 | −8,3e-5 | −2,6e-5 |
| 0,5 m | −1,7e-6 | −5,2e-6 | −1,7e-6 |
| 0,25 m | −1,0e-7 | −3,3e-7 | −1,1e-7 |

Límites: solo `nonlinearStatic`, un caso de cargas por documento. No hay hueco inicial ni segundo parámetro. El suelo del otro eje local sigue siendo bilateral aunque la viga se despegue.

## 5. Diagramas de un muro

`breakdown` daba los esfuerzos del alzado en su pie y los de puntera y talón en la cara. Con `stations`, las mismas funciones se piden en secciones a lo largo de cada pieza y se suman con los factores de cada caso.

Comprobado: alzado con el triángulo de empuje por encima de cada sección, `½·Ka·γ·z²` y su tercio, a 1e-6 N; puntera y talón con la integral numérica de `max(0, a + b·x)` menos los pesos, a 0,1 N; en la primera sección, idénticos a `stem`, `toe` y `heel`, y en la punta, cero. Si el empuje en el plano del talón está inclinado, su parte vertical actúa en la punta del talón, y allí la fuerza es esa parte y el momento, cero.

La misma entrada por TOML y por JSON da lo mismo, también con `balanced`, `piles`, `strip_length` y `compression_only`.

## 6. Límites que siguen, y por qué

- `strip` no admite momento a lo largo del muro ni cuenta allí el par `t·H`: un muro que flecta en su plano no trabaja como franja. La zapata entera, sin `strip`, ya lo calcula.
- `strip` sin punzonamiento, resortes ni arrancamiento: un muro no punzona su zapata, y los otros dos dependen de la longitud y de la forma enteras.
- `strip` con una viga de enlace: la viga une puntos, y su separación a lo largo del muro es un dato que la franja no tiene.
- Un caso con oscilación en `settlement.service`: los extremos no son un estado, y repartirlos entre zapatas inventaría una correlación. El asiento con un estado sísmico se pide con ese estado escrito.
- Bajo la columna, los diagramas de `cuts` y `stations` suponen la carga en su eje. Lo que se comprueba y arma son las caras, y ahí y fuera de la columna los valores son exactos.
- `results_by_case` con un espectro da un solo plano de contacto, el de mayor presión: cada comprobación tiene su propio estado y no hay un plano común.
- `max` y `min` de `member_beds` son los de las estaciones: entre ellas el error baja con el cuadrado de su separación, y `stations` llega a 101.
