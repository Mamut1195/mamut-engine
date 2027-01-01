# Bitácora de sala limpia · ENG-MPO-003

- Ticket / PR: MAM-1055, rellenos dentro del pórtico. Sin PR.
- Autor: Amp, subagente · 2027-01-01.
- Rol: implementador.
- Contrato implementado: `infill_pushes` de `concrete_design` y `model.struts` en `engine-input/1`; `infills` en los puntos de `concrete_members` y `concrete_capacity_shears`, y `struts` en los casos, en `results/1`; y `engine_design::masonry::infill::FixedMember::inside`. El panel, el ancho de la diagonal, la longitud en que se apoya y su resistencia son los de ENG-MPO-001, sin cambios.
- Fuentes permitidas usadas: ninguna; es estática.
- Derivaciones propias: las de las secciones 1 a 4.
- Código de terceros copiado: ninguno.
- Validación: `crates/engine-design/tests/masonry.rs`, `crates/engine-api/tests/masonry_design.rs` y `crates/engine-api/tests/structure.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Empuje del relleno

En el modelo, la diagonal va de nudo a nudo y no dobla nada. El relleno se apoya en la columna y en la viga junto al nudo. Con el panel libre `l × h`, `d = √(l² + h²)` y la compresión `S`, ENG-MPO-001 da la parte horizontal `S l/d`, que va a las columnas, la vertical `S h/d`, que va a las vigas, y la longitud `a` en que se reparte cada una.

Cada columna o viga es una pieza de longitud libre `L` con los dos extremos empotrados y una carga uniforme `w = F/a` en `[0, a]` desde la cara del nudo. `FixedMember::forces` da sus cortantes `V₀`, `V₁` y momentos `M₀`, `M₁` en los extremos. A distancia `x`, con `p(x) = w · min(x, a)`:

```text
V(x) = V₀ − p(x)
M(x) = V₀ x − M₀ − p(x) · (x − min(x, a)/2)
```

`V = M'`, y `V(0) − V(L) = F`: los dos cortantes que el relleno mete en la pieza suman su parte de la diagonal. Dentro de los nudos, más allá de la parte libre, el cortante se mantiene.

**Lado y sentido.** Los da la geometría. Las dos diagonales definen el rectángulo del vano. Una fila de barras va de una esquina a la siguiente; el relleno la empuja hacia fuera, `n`. Cada diagonal llega a uno de sus dos extremos, y ahí se apoya. En los ejes locales, `Vy = V n·y`, `Vz = V n·z`, `My = M n·z` y `Mz = −M n·y`, porque `My' = Vz` y `Mz' = −Vy`. No hace falta decir qué columna es la del inicio ni cómo está dibujada.

**Qué compresión.** Con dos diagonales de media área, `S = N_b − N_a`: la parte común, como la del acortamiento de las columnas, no es del puntal. Con signo positivo trabaja `a`, y con negativo, `b`. Si una sola trabaja de verdad, la fórmula es la misma.

**Dónde se compara.** Además de los puntos pedidos, en las caras y en ocho partes de la longitud en que se apoya, que es donde el cortante y el momento cambian.

## 2. Espectro y resistencia del relleno

Con un espectro, `S` está entre `min N_b − max N_a` y `max N_b − min N_a`, y el sentido no se conoce. Cada punto se compara sin empuje, con el mayor de un lado y con el mayor del otro, sumados a cada extremo del análisis. Si varios rellenos tocan la pieza, se prueban todas las parejas. El máximo de una suma no pasa de la suma de los máximos, así que queda del lado seguro.

Con `overstrength` la diagonal empuja con la resistencia sin factores de ENG-MPO-001 por ese número, y los dos sentidos se prueban igual. En servicio se usa siempre la fuerza del análisis.

## 3. Dos medias diagonales como un puntal

Un análisis lineal no sabe cuál de las dos se comprime. Con dos medias de axil `N₁` y `N₂`, la que se comprime debe llevar `S = |N₁ − N₂|` y la otra cero.

Se da a las dos la misma deformación inicial sin tensión, `ε`. Como tienen el mismo `E A/2`, su ley es

```text
N₁ = (EA/2)(ε₁ − ε),   N₂ = (EA/2)(ε₂ − ε)
```

Su diferencia no depende de `ε` salvo por lo que se mueve el pórtico, y se elige `ε` para que la que se estira quede en cero. Entonces `ε = ε₂` y `N₁ = (EA/2)(ε₁ − ε₂)`. En un vano que solo se ladea, `ε₂ = −ε₁` y `N₁ = E A ε₁`: la de un puntal con toda el área. Lo común a las dos, que es lo que se acortan las columnas bajo los pisos, no carga el puntal; ese es el acuerdo habitual para un relleno, que se construye después y no toma la gravedad.

`ε` es una carga más del mismo sistema lineal. Cada vano `j` tiene un caso interno con `ε = 10⁻⁴`, que no se publica. Con `U_ij` el axil de la mitad en reposo del vano `i` en el caso de `j`, se resuelve `Σ U_ij c_j = −N_i`, y si en algún vano trabaja la otra mitad, se cambia la que reposa y se repite. Equilibrio y compatibilidad se cumplen a la vez: desplazamientos, axiles, reacciones, franjas, pisos y envolventes salen del análisis y no de una corrección posterior, que solo valdría en un vano articulado.

Cada combinación se resuelve con sus propios sentidos: `G − E` no usa la diagonal de `G + E`. Por eso una combinación no es la suma de sus casos.

## 4. Por qué solo `linearStatic`

- **Espectro.** El signo de un modo es arbitrario: cambiarlo cambia qué diagonal trabaja. El tirón que esto añade a las columnas va con `|S|`, es siempre del mismo signo y no es lineal, así que no se puede combinar por CQC ni por SRSS. El cortante del vano y `S` sí son correctos con las dos mitades. Se rechaza y el mensaje dice qué usar.
- **Segundo orden, empuje por pasos y tiempo.** Superponen otra rigidez en cada paso. Ya existe la forma exacta: una barra que solo trabaja a compresión en `nonlinearStatic`.
- `prescribed` del modelo actúa en todos los casos, también en los internos, y `deflections` de losas resuelve la estructura de nuevo sin ellos. Las dos se rechazan.

## 5. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Vano de 6 × 3,5 m con panel de 5,60 × 3,25 m y 57,885 kN | A mano: los cortantes de cada columna suman 50,06 kN y los de la viga 29,05 kN | 10⁻⁴, la del dato |
| Columnas de 40 × 40 y 40 × 60, en los dos sentidos, recto y a 30° con barras dibujadas al revés y otros ejes locales, cada 25 mm en las columnas y 50 mm en la viga | La pieza sola, empotrada, con el empuje como carga repartida del análisis | 10⁻⁹ |
| `capacity_shears` con rótulas en los dos extremos | Pieza apoyada: `F (1 − a/(2L))` | 10⁻⁹ |
| Columna entre dos rellenos | Cada uno con su puntal; los dos hacia su lado | 10⁻⁹ |
| Espectro: cada punto y extremo | El análisis más cada empuje | 10⁻⁹ |
| Espectro de un modo | El mismo modo como carga estática, con `model.struts` | El espectro da 0,995, 0,998 y 0,998 del cortante: las dos mitades acortan y estiran las columnas por igual, y el puntal no |
| Pórtico articulado de 6 × 3,5 m con 80 kN en la cabeza, en los dos sentidos | 80 · 3,5/6 = 46,67 kN en una columna, 0 en la otra y los 80 kN en un solo pie | 10⁻⁹ |
| Dos vanos de 6 y 4 m con tres columnas distintas, gravedad y calor en una diagonal, tres casos | El pórtico sin diagonales con la fuerza de los puntales en los nudos, y `E A` por lo que se acorta una más que la otra | 10⁻⁸ |
| La misma estructura en kN y m por Rust y por Python | A mano | 10⁻⁹ y 10⁻⁷ |

## 6. Límites

- El empuje no cambia el análisis. El nudo recibe la diagonal entera; la parte pequeña que la pieza lleva a su otro extremo actúa de verdad allí. En el ejemplo, 3,05 de 49,23 kN. Para tenerla en el análisis hay que dividir la columna donde se apoya la diagonal.
- Los dos extremos se toman empotrados. Un nudo que gira pasa momento de una punta a la otra; también pide dividir la columna. Una rótula declarada en la punta de una barra se rechaza.
- Lo reciben `members` y `capacity_shears`. `joints`, `deflections` y las barras de acero no: la fuerza entre relleno y nudo no pasa por su panel de una forma que la estática fije.
- Con espectro o con las dos mitades sin `model.struts`, el axil de las columnas del vano es el de las dos diagonales: a cada una le falta `V h/(2 l)` de tracción, con `l` y `h` entre nudos. El empuje es correcto, pero la flexión con axil de esas columnas no lo incluye.
- La distribución uniforme en la longitud de apoyo es la hipótesis de ENG-MPO-001; la real depende del mortero y de la separación.
