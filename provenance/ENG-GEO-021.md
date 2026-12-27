# Bitácora de sala limpia · ENG-GEO-021

- Ticket / PR: MAM-1055, límites de las zapatas con fuerzas dadas. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: extremos escritos en `footings` con varias columnas y con vigas de enlace; `piles` en `footings`; `strip_length` en las zapatas.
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
