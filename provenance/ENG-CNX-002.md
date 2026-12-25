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

**Límites.** Todos los casos comparten una rigidez, la menor. La curva se toma sin axil. Solo `joints` la calcula; el resto se da a mano.
