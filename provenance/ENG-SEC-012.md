# Bitácora de sala limpia · ENG-SEC-012

- Ticket / PR: MAM-1055, secciones de varios materiales con estado inicial. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `composite` (`construction.rs`) y ampliación de `section` (`joined.rs`) de `engine-design`; `stress`, `additions` y `construction` en las secciones de `concreteSections` y `concrete_design`. Los perfiles y su conexión están en [ENG-SEC-014](ENG-SEC-014.md).
- Fuentes permitidas usadas: ninguna leída para este ticket. El módulo efectivo ajustado por edad, la compatibilidad de deformaciones y la relajación son conocimiento general sin verificar en una fuente concreta.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/composite.rs` y `crates/engine-api/tests/composite_sections.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Tensiones por etapas

Cada pieza `j` tiene su matriz `G` (área, momentos estáticos y de inercia), su módulo `E` y un plano de tensiones `s = [σ₀, σ_y, σ_z]`. El hormigón va sin el área de sus barras y perfiles. En un instante con piezas nuevas, tendones y fuerza `ΔF`:

```text
(Σ E G) Δx = ΔF − Σ G_t [σ_t, 0, 0],   Δs = E Δx
```

Un tendón postesado se ancla sobre la sección sin él, así que no pierde nada en su propia etapa. Uno pretesado entra en las dos sumas y pierde por el acortamiento de la transferencia. Una pieza nueva empieza sin tensión.

En el tiempo entre dos etapas, con fluencia `φ` de la tensión que había, coeficiente de envejecimiento `χ`, retracción `ε` y relajación `ρ`:

```text
Ē = E/(1 + χφ),   l = φ s/E + [ε, 0, 0]
(Σ Ē G) Δx = Σ G (Ē l + [ρ, 0, 0]),   Δs = Ē (Δx − l) − [ρ, 0, 0]
```

## 2. Estado inicial en la sección no lineal

Al acabar, cada pieza tiene una deformación elástica `s/E`. La que le sobra respecto a la del contorno, `s/E − s₀/E₀`, es su plano inicial en `Section`. La fluencia y la retracción ya pasadas no cuentan: solo la deformación que da tensión. Con las fuerzas totales, el estado de servicio reproduce las tensiones acumuladas mientras nada se fisura.

Para un tendón, la deformación inicial sale de su curva, que puede haber pasado la zona elástica. Sin adherencia, su tensión no depende de la sección y la da quien llama, otra en rotura si quiere.

## 3. Integración

Una pieza con deformación propia se integra aparte, con la misma integral exacta por los lados del polígono y su propio plano. El acero de un perfil usa la curva de compresión dos veces, con el plano y con el plano opuesto. Donde hay perfil no hay hormigón: se resta.

## 4. Plano límite

Con piezas fuera del contorno o deformación propia, el pivote ya no es una cara. Para cada pendiente `k` de las deformaciones, la de la cara `ε` cumple `máx(Lᵢ − k dᵢ) ≤ ε ≤ ε_s − k D`: `L` es el límite de cada esquina de hormigón menos su deformación propia, `d` su profundidad y `D` la del acero más lejano. La envolvente recorre el lado de la tracción con `k` creciente hasta que los dos lados se tocan, y vuelve por el de la compresión. El límite para compresión uniforme es una restricción más, a la profundidad `h(1 − ε_u/ε_c)`. Las secciones sin piezas añadidas siguen usando el pivote de siempre, con los mismos resultados bit a bit.

## 5. Con las fuerzas del análisis por etapas

`concrete_design.members[].tendons` pone cada tendón de `stagedConstruction` en la sección de cada estación, donde lo corta el plano normal al eje. Las combinaciones llevan `primary: false`, así que sus fuerzas son las de la sección entera, con los momentos secundarios. Falta la tensión que el tendón tendría sin deformación de la sección:

```text
σ₀ = γ_p [P/A − E_p ε(y, z)]
```

`P` es la fuerza de la cuerda en su etapa y `ε`, la deformación elástica de la sección neta y sin fisuras con las fuerzas del hormigón en esa etapa. Con las fuerzas de la etapa, la sección devuelve entonces `P`; con otras, el tendón toma lo que le toca por compatibilidad. La fluencia y las pérdidas están en `P`, y por eso el módulo del hormigón es el de esa edad. Un tendón que se inclina entra con el área `A cos θ`, y su componente transversal se quita del cortante y de la torsión.

Donde se juntan dos cuerdas cuenta la de menos fuerza.

## 6. Comprobaciones

Errores relativos medidos el 2026-12-25.

| Caso | Referencia | Error |
| --- | --- | --- |
| Viga de acero que lleva la losa fresca y luego trabaja con ella | Superposición de `M c / I` a mano | 2e-16 |
| La misma, con los planos iniciales en el estado de servicio | Las tensiones por etapas | 1,5e-8 |
| Pilar que fluye y se retrae con barras centradas | Módulo ajustado a mano, y equilibrio | 1e-16 |
| Transferencia, relajación y momento sobre un tendón excéntrico | Flexibilidad de la sección neta a mano | 2e-16 |
| Rectángulo con tendón y barras, con y sin fluencia del tendón | Bisección de la fibra neutra, escrita en la prueba | 2e-15 |
| T asimétrica con el ala como pieza añadida, flexión esviada | La misma T de una pieza | 2e-10 |
| Viga T con tendón parabólico: tensión sin deformación y tensión en servicio | Sección transformada a mano | 1e-16 y 1,4e-12 |
| La misma, resistencia con y sin adherencia | Bloque y dos aceros plastificados a mano | 9e-15 |
| La misma, cortante que queda | Estática y pendiente de la primera cuerda | 1e-8 |
| Dos vanos desiguales, tendón a un lado, rozamiento y fluencia | La fuerza de la cuerda en su etapa | < 1e-6 (tolerancia) |
| Banda de losa con tres tendones que no están centrados | Momento por estática y resistencia a mano sin el giro | 2,4e-12 y 9e-5 |
| La misma sección dibujada en otro sitio, con `centered` | La original | < 1e-9 |

## 7. Límites

- Las piezas trabajan con adherencia perfecta, salvo la conexión de [ENG-SEC-014](ENG-SEC-014.md).
- La fluencia por secciones usa un solo paso por intervalo. Es tan buena como el coeficiente de envejecimiento; varias etapas sin fuerza la refinan.
- Las tensiones por etapas son elásticas, sin fisuras: el estado de servicio sí las tiene.
- Con `tendons`, la sección no lleva `options`, `construction`, `initial` ni `stress` propios, y necesita alguna barra o perfil además de los tendones. Las flechas, los cortantes por capacidad y los nudos de `concrete_design` no usan esas secciones.
- La fuerza cuenta entera desde el anclaje, sin longitud de transferencia.
- En `slabs`, punto por punto, los tendones son cargas: no cuenta su reserva hasta plastificar ni la compresión que dan.
- Un bloque de tensiones no sirve con hormigón de dos edades, porque depende de una sola fibra neutra. Se rechaza.
