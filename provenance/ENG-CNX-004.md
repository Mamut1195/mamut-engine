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

## 2. Empalme con las seis fuerzas

Con x a lo largo de la barra, y hacia arriba y z = x × y, el alma es delgada y sus tornillos la dejan girar fuera de su plano, así que no toma cortante lateral, momento alrededor del alma ni torsión. Quedan dos cortantes de ala y dos ecuaciones de equilibrio en el centro de gravedad, sin ninguna hipótesis más:

```text
V_s + V_i = V_z                 V_s = (T − V_z y_i)/(y_s − y_i)
V_s y_s + V_i y_i = T           V_i = (V_z y_s − T)/(y_s − y_i)
```

Con alas iguales es la mitad del cortante en cada una y la torsión como un par. Repartir el cortante por inercias y pasar la torsión al centro de cortante da lo mismo. El momento alrededor del alma se reparte por `t b³/12`, porque las dos alas tienen la misma curvatura.

Cada ala queda con axil, cortante y momento en su plano. Su `group` y su `section` son los que ya había, por `sends`: no hay un cálculo aparte. Si los extremos se tocan, la presión de cada ala cuenta su peor borde. `flange_strengths` es solo axil, así que con `lateral` pide que las dos alas se envíen a quien compruebe lo demás.

La torsión de alabeo trae además un bimomento en la barra, que no está entre sus seis fuerzas; `lateral` no lo ve.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Seis fuerzas a la vez en un perfil de alas distintas, con pernos en alas y alma | Suma en el espacio de la fuerza y el momento de los 15 pernos | Menos de 10⁻⁴ N y N·m, con 200 kN y 70 kN·m |
| Reparto del momento lateral, placa de ala y contacto | A mano | 10⁻⁹ |
| Extremo de una barra de una estructura en el espacio | Equilibrio con sus fuerzas | Menos de 10⁻⁶ N y N·m |

Pruebas en `crates/engine-api/tests/connection_sends.rs`.
