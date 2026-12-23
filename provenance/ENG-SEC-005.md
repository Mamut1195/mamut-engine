# Bitácora de sala limpia · ENG-SEC-005

- Ticket / PR: MAM-1055, vigas y columnas de hormigón con las fuerzas del análisis. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `concrete_design` de `engine-input/1` y `concrete_members` de `results/1`. Amplía `engine-design` (`shear`, `section::cracks`), que sigue sin conocer el análisis.
- Fuentes permitidas usadas: `ENG-SEC-004.md` y `ENG-ANL-012.md`. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/`, `crates/engine-api/tests/concrete_members.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Reparto de responsabilidades

`engine-design` dice cuánto resiste una sección. `engine-api/src/concrete_members.rs` dice qué barras llevan cada sección y qué casos las cargan, y `run/concrete_members.rs` las compara con el documento de resultados ya terminado. Un método de análisis nuevo que escriba `stations` sirve sin cambios. Los coeficientes vienen de la entrada.

## 2. Ángulo de las bielas

Con cotangente `c`, los estribos dan `V_c + (A f / s) z c` y las bielas `σ b z c / (1 + c²)`. El primero crece siempre; el segundo crece hasta `c = 1` y después baja. La resistencia, el menor de los dos, es máxima donde se cruzan con `c ≥ 1`. Sin aporte del hormigón, `1 + c² = σ b s / (A f)`. Se busca por bisección entre los límites de quien llama y, si no hay cruce, se toma el límite que más resiste.

El ángulo es el de mayor resistencia a cortante. No busca el que menos estribos pide para una fuerza dada, ni tiene en cuenta la torsión.

## 3. Cortante en dos direcciones

Los estribos y las bielas de cada dirección tienen su parte usada, `a` y `b`. Se unen como `(aⁿ + bⁿ)^(1/n)`. El exponente lo da quien llama. En una sección circular con las dos direcciones iguales, `n = 2` es exacto: el resultado no depende de los ejes.

El aporte del hormigón se agota en la misma superficie. Con `e = ((V_y/V_cy)ⁿ + (V_z/V_cz)ⁿ)^(1/n)`, si `e > 1` el hormigón toma `V_y/e` y `V_z/e`, y los estribos el resto. Con una sola dirección es `V − V_c`. Si una dirección con cortante tiene `V_c = 0`, el hormigón no aporta en ninguna.

La torsión suma en la rama y la pared más desfavorables. La tracción longitudinal es la suma de las dos celosías y la torsión.

## 4. Separación de fisuras

En una fisura, el hormigón de la franja traccionada no tiene tensión. La adherencia `τ` en el perímetro de las barras se la devuelve en una longitud `l`: `τ Σ(π φ) l = f_ct A_c`. Con `φ = 4 A_s / Σ(π φ)` y `ρ = A_s / A_c`, `l = (f_ct / 4τ) φ/ρ`. La separación queda entre `l` y `2l`, y crece con el recubrimiento. Por eso `s = k_c · recubrimiento + k_b · φ/ρ`, con los dos factores de entrada.

Una fisura recién abierta deja en las barras `σ = f_ct (1 + n ρ)/ρ`. El hormigón entre fisuras quita `β σ / E_s` a la deformación media, con `β` de entrada, y deja al menos una parte `least_strain` de la deformación de la barra.

La franja sigue la dirección de la cara más traccionada y no pasa del eje neutro. Descuenta huecos. Sin curvatura es toda la sección, lo que da la mayor separación. El recubrimiento es la distancia libre al contorno, la mayor de las barras de la franja.

## 5. Unión con el análisis

Para cada barra y cada nombre pedido se recorren todas las estaciones, que incluyen los extremos de cada diagrama. `N`, `My` y `Mz` tienen los mismos ejes y signos en los dos lados.

- En un espectro, la flexión usa las tres filas de `concurrent`, que sí actúan juntas. El cortante y la torsión usan sus máximos por separado, que es más desfavorable.
- `maximum` y `minimum` de `timeHistory` se rechazan: no actúan juntos.
- Un nombre que está a la vez en un caso y una combinación se rechaza.
- Si la barra es más rígida en un eje local y el contorno en el otro, con más de un 10 % de diferencia en los dos, una de las secciones está girada 90° y se rechaza.
- `shear_tension` suma la tracción de la celosía como axil. Junto a un momento máximo es más desfavorable que la realidad.

## 6. Comprobaciones

- Ángulo: el cruce a mano, los límites, y 2 101 cotangentes que nunca resisten más, con y sin hormigón.
- Dos direcciones: igual a una sola cuando la otra es cero; sección circular girada; suma con exponente 1.
- Fisuras: franja de una viga con dos diámetros a mano, una sección en U con dos ramas, y un cajón traccionado.
- Viga apoyada con carga uniforme: `q L²/8` en el centro y `q L/2` en los apoyos, y las mismas relaciones que `concreteSections`. Repetida en kN y m.
- Columna con empuje en las dos direcciones, axil y torsión.
- Espectro con gravedad: la peor de las filas simultáneas, que difiere de usar los máximos.

## 7. Límites

- No elige barras ni estribos, ni dice si una barra cumple.
- No incluye esbeltez de la barra: hace falta un análisis de segundo orden.
- El brazo `z` y el aporte del hormigón son constantes: no cambian con el axil de cada estación.
- El cortante cerca del apoyo se compara entero; `range` permite empezar más adentro.
- No comprueba anclajes, separación de barras, armadura mínima ni nudos.
- Tiempo: unos 16 µs por punto comprobado, en un núcleo. Un edificio de 790 barras con 8 combinaciones, 40 560 puntos, pasa de 1,1 a 1,8 s.
