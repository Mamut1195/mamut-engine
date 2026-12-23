# Bitácora de sala limpia · ENG-ELM-011

- Ticket / PR: MAM-1055, barras de pórtico divididas por dentro. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1` gana `Element::joints`, las posiciones de los nudos interiores. `engine-input/1` gana `member_parts` en `pDelta`, `pDeltaCombinations` y `buckling.linear`, y `results/1`, `members` en cada modo de pandeo.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ELM-007`, `ENG-LOAD-003`, `ENG-ANL-007`, `ENG-ANL-008` y `ENG-ANL-013`. No se abrió ningún libro, artículo ni página externa.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/member_parts.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Por qué dividir

La flecha cúbica de una barra es exacta para su flexión sin axil. Con axil la solución tiene senos y cosenos, y Kg solo la aproxima. El error es de orden 4 en la longitud: al partir la barra en dos se divide entre 16 (`ENG-ANL-007`).

## 2. La barra dividida

`DividedMember` es un elemento de `n + 1` nudos: los dos extremos y después las `n − 1` juntas, de i a j. Suma las matrices de sus partes, que son barras corrientes. La primera lleva la liberación y el brazo rígido de i, y la última los de j. Las juntas dividen en partes iguales la recta entre los extremos de la parte deformable, y `n` es 1, 2, 4 u 8 para que las posiciones no tengan redondeo.

- **Cargas.** Uniformes, peso y temperatura valen igual en todas las partes. Una carga variable se corta en las juntas. Una puntual va a su parte, y si cae en una junta es una carga de ese nudo.
- **Recuperación.** Cada estación se calcula en su parte. Una estación en una junta pertenece a la parte anterior, porque una carga puntual actúa justo después de su sección. Los puntos críticos se buscan por separado en cada parte.
- **Extremos.** Solo se dan las acciones de los dos extremos reales. En las juntas se comprueba el equilibrio como en cualquier nudo.

Las juntas solo existen en el sistema de ecuaciones. La entrada, los pisos, los grupos y los resultados conservan los nudos y barras del usuario. No se condensan: su rigidez con Kg cambia en cada iteración de P-Delta, y en pandeo la condensación depende del factor que se busca.

## 3. Qué no se divide

Una celosía en partes es un mecanismo. `frame2d.fiber` ya integra su longitud (`ENG-ELM-010`). Los resortes no tienen longitud que dividir, y las láminas se mallan. Los métodos sin Kg no dividen: sus barras ya son exactas.

## 4. Comprobaciones

Error de una columna modelada con una barra:

| Caso | 1 parte | 2 | 4 | 8 |
| --- | ---: | ---: | ---: | ---: |
| Pandeo articulada | 21,585 % | 0,752 % | 0,051 % | 0,003 % |
| Pandeo en voladizo | 0,752 % | 0,051 % | 0,003 % | 0,000 % |
| Pandeo empotrada y articulada | 48,583 % | 2,566 % | 0,205 % | 0,014 % |
| Pandeo empotrada | sin modo | 1,321 % | 0,752 % | 0,051 % |
| Momento con carga repartida, 0,1 de Euler | −2,2125 % | −0,0093 % | −0,0006 % | −0,0000 % |
| Momento con carga repartida, 0,3 de Euler | −7,8769 % | −0,1051 % | −0,0068 % | −0,0004 % |
| Momento con carga repartida, 0,6 de Euler | −22,4418 % | −0,7043 % | −0,0470 % | −0,0030 % |

- **Contra la misma barra partida a mano.** 60 marcos al azar con cargas variables y puntuales, también en las juntas, peso propio, temperatura con gradiente, brazos, liberaciones, cortante y lecho elástico, en los tres métodos: 1,3e-12 en desplazamientos, extremos y diagramas, y 8e-13 en los factores de pandeo.
- **Coste.** Pórtico espacial de 3211 nudos y 8658 barras, en segundos con 1, 2 y 4 partes: 13, 20 y 37 en P-Delta con dos combinaciones, y 11, 17 y 32 en tres modos de pandeo. La memoria con 4 partes sube de 0,9 a 2,4 GB en P-Delta.
