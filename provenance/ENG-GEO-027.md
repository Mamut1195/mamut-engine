# Bitácora de sala limpia · ENG-GEO-027

- Ticket / PR: MAM-1055, columnas de grava e inclusiones rígidas. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `improvement::{columns, inclusions}` de `engine-geo` y método `groundImprovement`.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: ejemplos publicados y soluciones cerradas, en `crates/engine-geo/tests/improvement.rs`; `crates/engine-api/tests/ground_improvement.rs` para la conexión.
- Comparación con oráculo: no. El artículo de Priebe imprime la salida de un programa de su empresa; no se leyó como referencia ni se usó.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| H. J. Priebe, "The design of vibro replacement", *Ground Engineering* (diciembre de 1995) | `n0`, `n1`, `fd` con sus dos límites, la parte `m'` de la carga en las columnas y la resistencia conjunta; lecturas de sus gráficos en la pág. 36. |
| Barksdale y Bachus, *Design and Construction of Stone Columns*, FHWA/RD-83/026 y 027 (1983) | Abombamiento cerca de la superficie (18 o 22 veces `c`) y en profundidad (`9·c·Kp`), carga del suelo (`5c`) y ejemplo 1 del apéndice C. |
| Proyecto nacional ASIRI, *Recommandations pour la conception, le calcul, l'exécution et le contrôle des ouvrages sur sols améliorés par inclusions rigides verticales* (2012), cap. 2, 3 (3.1.1.3) y 5 (4.2.1.2) | Celda con transferencia de carga, `mq` y `mτ`, plataforma con `mτ = 2` y `K·tanδ = 1`, mecanismo de Prandtl en la cabeza y su tabla 5.III. |

Frank y Zhao (1982) y Combarieu (1988) no se leyeron: se citan por ASIRI.

## 1. Columnas de grava

Con `a = Ac/A`, `Kac = tan²(45° − φc/2)` y `f(µ, a) = (1 − µ)(1 − a)/(1 − 2µ + a)`:

    n0 = 1 + a·[(½ + f)/(Kac·f) − 1]

`n1` es la misma expresión con `1/a' = 1/a + (1/a1 − 1)`, donde `a1` es el `a` para el que `n0 = Dc/Ds`. El artículo la resuelve para µ = 1/3. Aquí sale de la cuadrática para cualquier µ, en la forma sin cancelación. Con `a → 1`, `n1 = Dc/Ds`.

`n2 = fd·n1`, con `fd = 1/(1 + (K0c − Ws/Wc)/K0c·Wc/pc)`, `K0c = 1 − sen φc` y los pesos sobre el centro del estrato. El artículo desprecia la diferencia de pesos; aquí se usan los dos. Los límites son los suyos: `fd ≥ 1`, `fd ≤ (Dc/Ds)/(pc/ps)` y `n2 ≤ 1 + a·(Dc/Ds − 1)`, la columna y el suelo que se acortan juntos.

Como un solo suelo: `tan φ = m'·tan φc + (1 − m')·tan φs` y `c = (1 − m')·cs`, con `m' = (n1 − 1)/n1`.

**Abombamiento.** La menor de `N·c` en los suelos a menos de tres diámetros de la superficie y `9·c·Kp` en los que siguen por debajo. El suelo toma `5c` del primero, sin pasar de la columna entre `stress_ratio`. `N` lo da quien llama.

## 2. Inclusiones rígidas

La inclusión y el suelo de su celda son dos barras que se acortan una junto a otra. Con `z` hacia abajo, asientos `yp` e `ys`, perímetro `P` y rozamiento `τ(yp − ys)`:

    dQp/dz = −P·τ    dQs/dz = P·τ    dyp/dz = −Qp/(Ap·Ep)    dys/dz = −Qs/(As·Es)

**Leyes.** Rigidez inicial `k = m·EM/D` hasta la mitad del límite, `k/5` hasta el límite, que se alcanza a seis veces el primer movimiento. En la plataforma, una columna ficticia del mismo diámetro sobre la cabeza, con `mτ = 2` y un límite igual a la tensión vertical en el suelo de al lado.

**Solución.** Elementos de dos nudos con el rozamiento en los nudos. La energía es convexa con los límites fijos, así que se busca su mínimo con Newton y paso acortado. Fuera, una iteración ajusta el límite de la plataforma a la tensión, que baja a la vez. Bajo una losa los dos asientan igual arriba, con la fuerza entre ellos que haga falta; un terraplén carga por igual.

**Solo cuenta la carga nueva**: la presión y el peso de la plataforma. El suelo ya descansa bajo su peso.

**Límite en la cabeza.** `σp/q = Nq/(a·(Nq − 1) + 1)`. Es un dato del resultado, `head_limit`, y no recorta la solución: si `head_stress` lo pasa, la plataforma no puede dar esa carga.

## 3. Comprobaciones

| Prueba | Referencia | Error |
| --- | --- | --- |
| `n0`, `n1` y `fd`, estrato 5 del ejemplo de Priebe | 2,35, 2,30 y 1,38, leídos por él en sus gráficos | menos de 1 % |
| Sustitución entera | `n1 = Dc/Ds` | 1e-9 |
| Abombamiento, FHWA/RD-83/027, ap. C, ejemplo 1 | 9,07 ksf y 161 kips | menos de 0,2 % |
| Celda lejos de sus límites, losa y terraplén, dos estratos | exponencial de la matriz del sistema | menos de 1e-5 |
| Inclusión rígida con rozamiento y punta agotados | equilibrio a mano: plano neutro, fuerza máxima y asiento del suelo | 0,1 a 0,2 % |
| `head_limit` con 38° | Nq = 48,9 de la tabla 5.III | menos de 0,1 % |
| 1500 celdas al azar con datos corrientes | hay equilibrio en todas; las dos partes suman la carga | 3e-16; con la malla cuatro veces más fina, menos de 0,03 % |

La primera referencia de la celda lineal tenía el signo del rozamiento cambiado. Lo delató que la inclusión no recogía carga cuando el suelo asentaba más. Se corrigió la referencia, no el motor.

## 4. Datos

Ningún coeficiente de norma: `N` del abombamiento, la relación de tensiones, los límites del rozamiento y de la punta y todos los módulos los da quien llama. Un módulo presiométrico estimado se da como los demás; el motor no lo deduce de otro ensayo.

## 5. Límites

- Las dos partes son una celda de una malla sin bordes, con la carga extensa. Bajo una zapata la carga se reparte y el asiento es menor. Priebe da gráficos para zapatas, sin fórmula: no se copian.
- Priebe pide que la columna llegue a un terreno firme. Lo que haya bajo ella se calcula aparte.
- El abombamiento es para arcillas sin drenaje. La rotura general bajo el borde se mira en `slopes` con la resistencia conjunta.
- La plataforma solo trabaja por rozamiento con la columna ficticia. No hay geotextil ni losa que flecte entre cabezas.
- La inclusión no se comprueba como pieza: `largest_stress` se compara con la del hormigón fuera. No hay flexión por carga horizontal ni borde de talud.
- La columna drena; ese tiempo es el de `drains` en `consolidation1d`, con su diámetro.
