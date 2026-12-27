# Bitácora de sala limpia · ENG-GEO-024

- Ticket / PR: MAM-1055, desembalse rápido y estados de una presa de tierra en `slopes`. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `engine_geo::slope::{Undrained, Consolidated, Stages}`, `Slope::{solve, stages}`; en `engine-input/1`, `soils[].consolidated_undrained` y `states[].{replacements, consolidated_in, required_factor}`; en `results/1`, `solutions[].stages`, `slices[].undrained` y `states`. También en TOML, Rust y Python.
- Fuentes permitidas usadas: las de la sección 4.
- Derivaciones propias: las de las secciones 2 y 3.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: el ejemplo del apéndice G de EM 1110-2-1902 y a mano, en `crates/engine-geo/tests/slope.rs` y `crates/engine-api/tests/geotechnics.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Tres etapas

Para cada superficie y cada método:

1. Con el agua de antes, resistencias efectivas y sin sismo se hallan en cada base `σ' = (N − U)/l` y `τ = S/l`.
2. Los suelos que no drenan toman una resistencia sin rozamiento, `τff`, y se resuelve con el agua de después y el sismo.
3. Donde la resistencia efectiva con la `N` de la etapa 2 y el agua de después es menor, la sustituye, y se resuelve otra vez.

Con la envolvente `c, φ` de tensiones totales y la efectiva `c', φ'`:

```text
τ(Kc=1)  = c·cos φ·cos φ'/(1 − sen φ) + σ'·sen φ·cos φ'/(1 − sen φ)
τ(Kc=Kf) = c' + σ'·tan φ'
Kc  = [σ' + τ(sen φ' + 1)/cos φ']/[σ' + τ(sen φ' − 1)/cos φ']
Kf  = (σ' + c'·cos φ')(1 + sen φ')/[(σ' − c'·cos φ')(1 − sen φ')]
τff = [(Kf − Kc)·τ(Kc=1) + (Kc − 1)·τ(Kc=Kf)]/(Kf − 1)
```

Si una de las tensiones menores no es de compresión, se toma la menor de las dos envolventes.

## 2. Decisiones

- `σ'` negativa se toma como 0.
- `Kc` se limita a `[1, Kf]`. Donde el talud ya rompía antes, el suelo está en rotura y toma la envolvente efectiva; no se da error, para que una búsqueda no calle esas superficies.
- Las dos aguas cortan las rebanadas en las tres etapas, y así cada base es la misma.
- Un suelo que no drena conserva su agua: pesa saturado bajo la más alta de las dos líneas.
- Las sobrecargas y los anclajes del estado actúan en las tres etapas. Del estado anterior solo se toma el agua.
- Las búsquedas, el refinado y la aceleración crítica usan la etapa 3. Con la misma agua antes y después y sismo, es el cálculo pseudoestático con resistencia sin drenaje.

## 3. Estados de una presa

Cada estado se resuelve en las mismas superficies o con su propia búsqueda. `replacements` cambia un suelo por otro en un estado. `states` da, por estado con `required_factor`, el menor factor de cada método y el exigido entre él. El factor exigido lo da quien llama. El deslizamiento de Newmark es el de [ENG-GEO-018](ENG-GEO-018.md), sin cambios.

## 4. Fuentes

- USACE EM 1110-2-1902 (2003), apéndice G, en extractos de la copia http://www.pdhonline.com/courses/c254/c254content.pdf: el procedimiento, sus fórmulas y su ejemplo.

No leído: el original de Duncan, Wright y Wong (1990), que ese apéndice sigue.

## 5. Comprobaciones

Talud del apéndice G: 110 ft, embalse de 103 a 24 ft, un círculo, 60 rebanadas.

| Valor | Publicado | Motor | Diferencia |
| --- | --- | --- | --- |
| Etapa 1, Bishop | 2,20 | 2,197 | 0,1 % |
| Etapa 2, Bishop | 1,52 | 1,512 | 0,5 % |
| Etapa 3, Bishop | 1,44 | 1,434 | 0,4 % |
| Etapa 3, Spencer | 1,44 | 1,435 | 0,3 % |

| Prueba | Referencia | Tolerancia |
| --- | --- | --- |
| `τff` con `Kc` = 1, 2 y `Kf`, y con tracción | a mano | 1e-12 |
| `d` = 1379 psf y `ψ` = 18,2° | apéndice G | 1e-3 |
| Resistencia sin drenaje que nunca manda | el talud drenado con el agua de después | 1e-5 |
| Peso del suelo que no drena | el mismo con un solo peso | 1e-9 |
| Suelo cambiado en un estado | otro documento con ese suelo | igual |

## 6. Límites

- El agua de cada estado es un dato: no se calcula la filtración ni cómo bajan las presiones con el tiempo. Un suelo drena del todo o nada.
- La resistencia sin drenaje no baja con los ciclos de un sismo, ni hay licuefacción: se dan resistencias reducidas.
- No están los métodos de dos etapas de Lowe y Karafiath ni del USACE de 1970.
- Newmark es un bloque rígido: ni la presa vibra ni la aceleración cambia con la altura.
- Las grietas y la erosión interna de una presa no se comprueban.
