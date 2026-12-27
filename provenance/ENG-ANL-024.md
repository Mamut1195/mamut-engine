# Bitácora de sala limpia · ENG-ANL-024

- Ticket / PR: MAM-1055, momentos de láminas en sus bordes. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `model.edge_moments` de `engine-input/1`; `engine-analysis`, `edge_moments.rs`. Sin el campo los documentos no cambian.
- Fuentes permitidas usadas: ninguna para el método. El valor `0,0513 q a²` de la prueba de la placa empotrada es el conocido de la serie, citado de memoria.
- Derivaciones propias: las de las secciones 1 y 2.
- Código de terceros copiado: ninguno. `mamut-structures`, del mismo dueño, tiene un cálculo propio con el mismo fin; se leyó para saber qué pide, y aquí el método se dedujo de nuevo y vale también para cuadriláteros oblicuos.
- Validación: las pruebas de la sección 3.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Qué falta en el elemento

El cuadrilátero tiene giros bilineales. A lo largo de su dirección 1 el momento `m₁₁` es casi constante, así que en un apoyo repite el del centro, a medio elemento de distancia. Con un cortante `v` el error es `v h/2`, que solo baja en proporción al tamaño.

## 2. Corrección

El equilibrio de un trozo de placa da `∂m₁₁/∂s₁ + ∂m₁₂/∂s₂ = v₁`, con los signos de los resultados: el momento positivo estira la cara de +z, y `Vx = ∂Mx/∂x + ∂Mxy/∂y`. La carga repartida cambia el cortante, y no aparece.

En cada elemento las direcciones 1 y 2 son las rectas que unen los medios de sus lados opuestos, de semilongitudes `h₁` y `h₂`. Si no son perpendiculares, se usan las componentes contravariantes del tensor, `m^{ij} = dⁱ·M·dʲ`, con `d` la base dual, que cumplen la misma ecuación con derivadas a lo largo de esas rectas. En la esquina `n`, de coordenadas naturales `ξ = ±1`:

- La pendiente propia del elemento a lo largo del lado se quita: `m₁₁` toma la media de los dos extremos del lado.
- Se suma `ξ₁ h₁ (v₁ − ∂m₁₂/∂s₂)`, con `v₁` del centro, porque en las esquinas el cortante oscila.
- `∂m₁₂/∂s₂` sale de los torsores de los nudos, la media de los elementos del panel que llegan a cada uno y están casi en el mismo plano. Así se ve el cambio de torsor entre un elemento y el siguiente.

`m₁₂` no se corrige: en componentes contravariantes queda igual, y las tres componentes cartesianas de cada esquina se rehacen con lo que ganan `m₁₁` y `m₂₂`. El centro, las fuerzas de membrana y los cortantes no cambian.

Todo es lineal en los resultados, de modo que se aplica a cada modo antes de combinar. Sobre envolventes ya combinadas, sin signo, no se podría restar.

## 3. Comprobaciones

`crates/engine-api/tests/edge_moments.rs`:

| Caso | Referencia | Tolerancia |
|---|---|---|
| Ménsula de cuatro elementos, recta y girada 0,6 rad en planta | `P (L − x)`; sin corregir, el apoyo da 7/8 | 1e-6 |
| La misma con lados inclinados 0,3 m | La media de los dos lados, con el mismo momento; sin corregir falta del 14 al 25 % | 5e-2 |
| Un modo de espectro, `m a (L − x)` | A mano | 1e-6 |
| Placa cuadrada empotrada, 8 × 8, centro del lado | `0,0513 q a²`; sin corregir queda más de un 10 % por debajo | 3e-2 |
| Barras de `concrete_design.slabs` en la ménsula | `P L` | 1e-6 |

Límites: los triángulos conservan sus momentos, aunque cuentan en la media de torsores. En un apoyo puntual el momento no tiene límite, con corrección o sin ella.

## 4. Por etapas

`stagedConstruction` admite la corrección. La parte de cada elemento, momentos y cortantes propios, es lineal y se aplica al total. La media de torsores en una esquina depende de qué elementos existen, así que no se puede sacar del total: al hormigonar un paño sin tensión, la media de su vecino bajaría a la mitad sin que hubiera pasado nada. Se acumula por incrementos, `T ← T + media(Δm)`, con los elementos presentes en cada paso. La fluencia y la retracción entran solas, porque el cambio de momentos de cada paso ya las lleva. El torsor acumulado se combina con los mismos factores que el resto del estado, y el de `change` es la diferencia de los dos.

`crates/engine-api/tests/staged_ties.rs`:

| Caso | Referencia | Tolerancia |
|---|---|---|
| Ménsula en dos vertidos, cargas en tres etapas, fluencia y retracción, primer y segundo orden | `Σ P (L − x)` en cada etapa, en la combinación y en `change` | 1e-6 |
| Placa que se tuerce, en una etapa | `linearStatic` corregido | 1e-9 |
| La misma en dos mitades: la segunda sin carga | Los momentos de la primera no cambian; la carga siguiente da los de la placa entera | 1e-9 |
