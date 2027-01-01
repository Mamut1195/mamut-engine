# Bitácora de sala limpia · ENG-CNX-002

- Ticket / PR: MAM-1055, conexiones con las fuerzas del análisis. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `connection_design` en `engine-input/1` y en `results/1`, y `spring_i` y `spring_j` de las barras, con `ElasticEnds` en `engine-elements-frame`. El cálculo de cada pieza es el de `connections` (ENG-CNX-001), sin cambios.
- Fuentes permitidas usadas: ninguna. Es estática.
- Derivaciones propias: las de las secciones 1, 2 y 5.
- Código de terceros copiado: ninguno.
- Validación: `connection_design.rs` y `semi_rigid.rs`, en `crates/engine-api/tests/`, y `crates/engine-elements-frame/tests/elastic_ends.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. De la sección a la pieza

`[N, Vy, Vz, T, My, Mz]` de una sección son las acciones de la parte de mayor x/L sobre la de menor. La pieza recibe lo que la barra hace al nudo:

```text
en el extremo i:  F = +(N, Vy, Vz),  M = +(T, My, Mz)
en el extremo j:  F = −(N, Vy, Vz),  M = −(T, My, Mz)
```

Con brazos rígidos, las secciones primera y última ya están en la cara del nudo. Los ejes de la pieza, en los locales de la barra, con s = +1 en i y −1 en j:

| Vista | x | y | z |
| --- | --- | --- | --- |
| `face` | (0, 0, −s) | (0, 1, 0) | (s, 0, 0) |
| `side` | (s, 0, 0) | (0, 1, 0) | (0, 0, s) |

Son ternas a derechas. Si el origen de la pieza está a `d` de la cara, `M' = M − d × F`. Sin barra, la pieza recibe la reacción cambiada de signo, en ejes globales. En una zona de panel se proyectan los momentos de las vigas en la normal a la primera viga y su altura; el cortante es la media del que dan los pilares.

## 2. Qué actúa a la vez

Cada estado se compara entero y manda el peor. Con espectro solo se conoce la terna `[N, My, Mz]`; se junta con los dos extremos de Vy, Vz y T. En una reacción no se conoce ninguna terna, y se prueban las 64 esquinas. Si el conjunto de cargas que una pieza resiste es convexo, basta con las esquinas. Lo es en el reparto elástico de un grupo y en la placa base; con una curva por ángulo no está demostrado.

`left_out` da el mayor tamaño de cada fuerza que el tipo de pieza no toma. Así no se pierde en silencio el cortante de una placa base ni la torsión de una viga.

## 3. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Pórtico girado 53,13° en planta, con brazos rígidos; nueve uniones de ocho tipos en los dos extremos; tres combinaciones con viento en los dos sentidos | El método `connections` con las fuerzas copiadas a mano de los resultados | Menos de 10⁻⁹; misma causa y mismo límite |
| Lo mismo con `pDeltaCombinations` | Igual | Igual |
| Nudo cargado del pórtico | Equilibrio de fuerzas y momentos en ejes globales, llevados de la cara al nudo | Menos de 10⁻⁴ N y N·m |
| Espectro con dos combinaciones: grupo y placa base | Enumeración aparte de los estados simultáneos | Menos de 10⁻⁹ |
| `peak1` de `timeHistory` | La reacción de ese instante; `maximum` se rechaza | Menos de 10⁻⁴ N y N·m |

## 4. Límites

- No hay lista que reciba las seis componentes salvo `groups`: el resto se avisa en `left_out`.
- `block_shears` y `gussets` toman solo la fuerza en su dirección.

## 5. Extremos semirrígidos

El nudo gira `u` y el extremo de la barra `u − P s`, con `P` los ejes locales de los muelles y `s` lo que giran. El equilibrio de los muelles da

```text
(PᵀKP + k) s = Pᵀ(K u − f)
K' = K − KP (PᵀKP + k)⁻¹ PᵀK        f' = f − KP (PᵀKP + k)⁻¹ Pᵀ f
```

La matriz geométrica y la de masa se proyectan con `T = I − P (PᵀKP + k)⁻¹ PᵀK`, como las liberaciones. El momento que `Kg` deja en los muelles los gira un poco más, y ese giro entra en la recuperación. Con `k → 0` sale la liberación y con `k → ∞`, el nudo rígido. En una barra en partes, solo la primera y la última llevan los muelles.

**Búsqueda.** Con una rigidez `k`, el análisis da `M`, luego el giro `θ = M/k`, y la rigidez nueva es `M(θ)/θ`, de la curva. Al bajar `k` sube `θ`, y en una curva cóncava baja la secante: con una sola unión, los valores decrecen desde la inicial y llegan a la solución más rígida. No se parte del momento, porque en la meseta un momento no fija el giro. Con varias uniones o casos la monotonía no está demostrada; se comprueba el cambio y se avisa.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Elemento con dos muelles, giros en los nudos y carga repartida | Sistema de 2 × 2 de los extremos, a mano | 10⁻⁵ N·m |
| `k` muy pequeña y muy grande: rigidez, masa y `Kg` | La liberación y la barra rígida | 10⁻⁹ |
| Pandeo de una columna sobre un muelle | `βL tan βL = cL/EI` | 10⁻³ con una parte, 10⁻⁶ con ocho |
| P-Delta de la misma columna | `M₀ = H tan(βL)/β / (1 − P tan(βL)/(cβ))` | 10⁻⁶ |
| Viga girada y con brazos, una unión elástica y otra que plastifica | Pendiente-deflexión a mano | Momentos 10⁻⁶; giro 10⁻⁵ |

**Límites.** Todos los casos comparten una rigidez, la menor. Solo `joints` la calcula; el resto se da a mano.

**Con `axial`.** La curva es la de las filas con el axil de cada caso, `M(θ, N)`, la misma que da la resistencia. Dos filas a ±h, con `T − C = N` y `(T + C) h = M`, giran `θ = (T/k_t + C/k_c)/2h`: la rigidez secante depende de N aunque todo sea elástico, y la meseta es `h(2T_y − N)`. Con filas desiguales, N da un momento `M₀` antes de girar. Si la barra llega con menos que `M₀`, la unión no gira hacia su momento y ningún muelle positivo lo representa: es un error. Con una sola unión la solución es única, porque `M(θ, N)` no baja y la recta de la barra sí.

**Con `opposite`.** El panel gira con `(M₁ − M₂)/z`, así que la flexibilidad que añade a la unión 1 es `p (1 − M₂/M₁)`, y la resistencia que le deja, `V/|1 − M₂/M₁|`. El signo importa: la petición pedía `|1 − M₂/M₁|`, que con `M₂ > M₁ > 0` suma un giro que en realidad se resta. Por debajo de cero el panel sale de la serie y su giro se descuenta: `θ = θ_filas − p |r| M`. Si `θ` cambia de signo, la unión gira en contra de su momento y es un error. Si el panel fluye por la otra viga, esta no fija su giro, y también.

**Búsqueda con los dos.** La rigidez de cada viga cambia la de la otra, y tomarla tal como sale puede ir y volver sin fin: en un prototipo del nudo elástico con 4.000 datos al azar que tienen solución, 506 no acababan en 400 análisis con tolerancia 10⁻⁶. Con una secante en la flexibilidad `1/k` de cada extremo, entre las dos últimas vueltas, acaban todos en la solución del sistema de 2 × 2: la mitad en 9 o menos, el 95 % en 32, y 54 en más de los 50 por defecto. Los extremos sin estos campos buscan como antes. Que pare se comprueba igual, con la rigidez de la unión en ese giro; si no para es un error, y no un aviso.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Viga de 6 m con tracción de 196 kN, filas de 200 kN | 40,8 kN·m, 2,2364 mrad y 18,244 MN·m/rad | 10⁻⁹ |
| Tracción y compresión de 60 kN, una unión elástica y otra que plastifica, viga girada y con brazos | Pendiente-deflexión a mano | 10⁻⁶ |
| Axil que al principio gira la unión al revés | Dos filas comprimidas, a mano | 10⁻⁶ |
| Dos vigas distintas, con momentos del mismo signo y del contrario | Sistema de 2 × 2 | Momentos 10⁻⁷; giros 10⁻⁶ |
| Dos vigas y axil en una, en los dos sentidos | Giro de las filas y de la viga, a mano | 10⁻⁷ |
| Panel que fluye con momentos contrarios | `M₁ − M₂ = V z` | 10⁻⁵ |
| Espectro | Cada estado, con los dos extremos de la otra viga, en `connections` | 10⁻⁹ |

**Límites de los dos campos.**

- Una unión que gira en contra de su momento se rechaza. Pasa en vigas desiguales cuando el panel es lo más flexible. Necesita las uniones y el panel como piezas del modelo.
- Con una relación positiva, el panel toma la fuerza de su fila, como en `connections`; si además hay axil, esa fuerza lleva la parte del axil. Con una negativa, toma solo el momento.
- El giro que la otra viga devuelve es `|r|` veces lo que el panel entero añade a la flexibilidad inicial. Con una fila traccionada por sentido es exacto, en la misma proporción que con `r > 0`. Con varias es una hipótesis: el panel cambia también el centro de giro. Con dos filas a 0,35 y 0,20 m, la flexibilidad se aparta un 4 % con `r = −0,25` y un 16 % con `−0,5` de la que daría la serie con una flexibilidad negativa, que tampoco es exacta.
- El cortante de los pilares no alivia el panel de una fila: está del lado seguro. La pieza `panels` sí lo cuenta.
- Con espectro no se sabe qué momentos de las dos vigas van juntos: cada uno se junta con los dos extremos de la otra.
