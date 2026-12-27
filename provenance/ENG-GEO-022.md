# Bitácora de sala limpia · ENG-GEO-022

- Ticket / PR: MAM-1055, muros de suelo reforzado en `retainingWalls`. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `engine_geo::retaining::reinforced`; `walls[].reinforcement` en `engine-input/1` y en `results/1`. También en TOML, Rust y Python.
- Fuentes permitidas usadas: las de la sección 4.
- Derivaciones propias: las de las secciones 1 a 3.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: a mano, con una búsqueda de la cuña y con el ejemplo E4 de la FHWA, en `crates/engine-geo/tests/reinforced.rs` y `crates/engine-api/tests/retaining_walls.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Estabilidad externa

El suelo reforzado es el del talón de un muro sin base, cuyo alzado es el paramento. Contacto, vuelco, deslizamiento y capacidad portante son los de [ENG-GEO-014](ENG-GEO-014.md) y [ENG-GEO-016](ENG-GEO-016.md), sin código nuevo. `base` da además la presión uniforme `N/(B − 2e)`.

## 2. Capas

Por metro de muro, en una capa a profundidad `z` que sujeta una altura `s` de paramento:

```text
T  = K·σv·s,   K = r(z)·tan²(45° − φ/2)
Le = L − La(z)
arranque = F(z)·σ·Le
```

`r(z)` y `F(z)` van en línea recta de la coronación a `transition_depth`, y desde ahí no cambian. Los da quien llama: dependen del refuerzo y de la norma. `F(z)` es la fuerza sobre la tensión vertical y la longitud, con sus dos caras, y no se aumenta con la sobrecarga.

`La` es la distancia al paramento donde la capa más tira:

- Refuerzo que se deforma más que el suelo: el plano de Rankine desde el pie. Con el terreno inclinado `β`, forma con la horizontal `45° + φ/2 + (β − asen(sen β/sen φ))/2`.
- Refuerzo de acero: `0,3·H₁` en la mitad superior de `H₁`, y una recta hasta el pie en la inferior, con `H₁ = H/(1 − 0,3·tan β)`.

Tensión vertical para la tracción:

- `simplified`: el peso encima y la sobrecarga. Un talud pesa como una carga de media altura de lo que sube en 0,7 H.
- `coherent_gravity`: `V/(L − 2M/V)`, con el momento del empuje de detrás sobre esa profundidad.

## 3. Sismo

La inercia de la cuña entre el paramento y la línea de `La` se reparte por igual entre las capas, y `seismic_pullout` multiplica el arranque.

## 4. Fuentes

- FHWA NHI-10-024 (2009), en extractos: https://www.fhwa.dot.gov/engineering/geotech/pubs/nhi10024/nhi10024.pdf. Tracción, línea de tracción máxima, longitud de arranque, sobrecarga de un talud e inercia por capa.
- FHWA NHI-10-025, ejemplo E4, en extractos: 1,02 ksf y 12,75 k en una capa a 9,37 ft.

No leídos: Allen y otros (2001), de donde sale el método simplificado, y los originales del método de gravedad coherente.

## 5. Comprobaciones

| Prueba | Referencia | Error medido o tolerancia |
| --- | --- | --- |
| Tensión y tracción de una capa | ejemplo E4 de la FHWA | < 0,7 % |
| Plano y peso de la cuña con 0°, 12° y 25° de talud | la cuña de mayor empuje entre 90 000 | 1e-4 |
| Línea y área del acero bajo un talud 1:2 | suma de 200 000 franjas | 1e-9 |
| Cinco geomallas: rotura, unión, arranque, bloque y sismo | a mano | 1e-9 |
| Flejes con el empuje inclinando la masa | a mano | 1e-9 |

## 6. Límites

- El suelo reforzado está drenado: con agua dentro, el método no vale, y se rechaza.
- La estabilidad mixta, con una superficie que corta capas y sale de la masa, se comprueba en `slopes` con cada capa como anclaje ([ENG-GEO-023](ENG-GEO-023.md)).
- El deslizamiento sobre una capa no se comprueba aparte; el de la base, sí.
- Ni paramento inclinado, ni muros escalonados o espalda con espalda, ni cargas puntuales en coronación. Las resistencias a largo plazo, con fluencia y daño, son datos.
- No se calcula el movimiento del paramento.
