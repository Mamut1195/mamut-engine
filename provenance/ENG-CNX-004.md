# Bitácora de sala limpia · ENG-CNX-004

- Ticket / PR: MAM-1055, límites de las uniones de acero. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: los campos nuevos de `connections` en `engine-input/1` y en `results/1`, y lo que piden a `engine-connections`. Sigue a ENG-CNX-003.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

Ninguna norma se nombra en el motor. Sus coeficientes son datos obligatorios de la entrada.

## 1. Una pieza da sus fuerzas a otras

El mecanismo es el que ya tenían los `groups`: la fuerza pasa a ser una acción más de quien la recibe, su fila dice de qué `piece` viene, y lo que gobierna allí cuenta también para quien la envía. `sends` lo abre a las demás listas. Las fuerzas se reparten al leer las opciones, antes de validarlas, así que las comprobaciones, el límite de memoria y el cálculo no distinguen una acción enviada de una escrita.

Primero dan las rótulas y después los empalmes. Un empalme no envía a otro, así que no hay ciclos. La traducción de axil, cortante y momento a la acción de cada lista es la misma función que usa `connection_design` con las fuerzas de una barra; lo que una lista no toma sale en `left_out`.

En el lado donde la gravedad va contra el sismo, `V = 2M/(L − 2s) − w(L − 2s)/2` levanta la viga y el momento tira del ala inferior: se envían con signo negativo.

`panels` necesita los dos momentos a la vez, y una acción enviada es una sola fuerza. Por eso nombra sus rótulas en `beams`, igual que `column_beams`, y suma sus momentos en la cara.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Rótula, empalme por alas, tirante, alma del pilar y grupo, en cadena | A mano | 10⁻⁹ |
| Once piezas de once listas que reciben tres fuerzas | El mismo documento con las fuerzas escritas a mano | Ninguna, ni en un bit |
| Zona de panel con dos rótulas | A mano | 10⁻⁹ |
| Empalme de una estructura con un tirante y una placa con su grupo | La fila de cada pieza | 10⁻⁹ |

Pruebas en `crates/engine-api/tests/connection_sends.rs`.
