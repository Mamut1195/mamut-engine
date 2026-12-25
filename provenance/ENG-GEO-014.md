# Bitácora de sala limpia · ENG-GEO-014

- Ticket / PR: MAM-1055, empujes de tierra y muros de contención en voladizo. Sin PR.
- Autor: Amp, subagente · 2026-12-24.
- Rol: implementador.
- Contrato implementado: módulos `earth_pressure` y `retaining` de `engine-geo`. La conexión con los formatos de entrada está en [ENG-GEO-016](ENG-GEO-016.md).
- Fuentes permitidas usadas: las de la tabla. Todas son informes públicos de USACE o FHWA.
- Derivaciones propias: las de las secciones 2 a 5.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y con ejemplos publicados, en `crates/engine-geo/tests/earth_pressure.rs` y `crates/engine-geo/tests/retaining.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| USACE EM 1110-2-2502 (1989), <https://vulcanhammer.net/wp-content/uploads/2017/01/em_1110-2-2502.pdf> | Jaky (ec. 3-4), Coulomb (§3-12), Mononobe-Okabe (§3-26, ecs. 3-44 a 3-51), carga en línea y en franja (figs. 3-26 y 3-27), límite de Coulomb pasivo, ejemplo M-10b. |
| USACE, *Seismic Analysis of Cantilever Retaining Walls, Phase I*, ADA408335, <https://vulcanhammer.net/wp-content/uploads/2021/06/ada408335.pdf> | Ejemplo completo del apéndice A; signos de las inclinaciones y de `kv`, y Mononobe-Okabe activo y pasivo (ecs. B-1 a B-4, fig. B-1). |
| FHWA NHI-06-089 (2006), <https://www.fhwa.dot.gov/engineering/geotech/pubs/nhi06089.pdf>, leído por extractos en texto del capítulo 10 | `K₀ = (1 − sen φ)·OCR^sen φ` (ec. 10-3, Mayne y Kulhawy), que Coulomb pasivo no es fiable con δ mayor que φ/3, y los ejemplos 10-1 y 10-3. Sus figuras no se vieron. |
| FHWA NHI-01-031, <https://www.fhwa.dot.gov/engineering/geotech/pubs/012546.pdf>, solo un extracto de un buscador | El tope de `K₀` en `Kp` (ec. 9-22). |

Rankine con superficie inclinada, el corte de tracción `−2c√K` y la solución de Flamant son conocimiento general. No se leyeron en su fuente; se comprobaron como dice la sección 6. No se pudieron abrir FHWA NHI-11-032 ni EM 1110-2-2502 en el sitio de USACE (acceso denegado). El manual cita una regla de una norma para el reposo con talud: no se tomó.

## 1. Problema

Se necesitan el empuje sobre un muro de sótano o de contención y los esfuerzos de un muro en voladizo, por metro, con cada acción aparte y sin mayorar.

## 2. Coeficientes

Ángulos: φ del suelo, δ del muro, ω del trasdós desde la vertical (positivo si hay suelo encima), β de la superficie, `ψ = atan(kh/(1 − kv))`. `kv` positivo aligera el suelo.

- Reposo: `(1 − sen φ)·OCR^sen φ`, solo terreno horizontal. Error si pasa de `Kp`.
- Rankine: `cos β·(cos β ∓ r)/(cos β ± r)`, con `r = √(cos²β − cos²φ) = √(sen(φ − β)·sen(φ + β))`. El empuje va paralelo a la superficie. Error si |β| > φ.
- Mononobe-Okabe: `P = ½·K·γ·(1 − kv)·h²`, con

```text
activo:  K = cos²(φ−ψ−ω) / {cos ψ cos²ω cos(ψ+ω+δ) [1 + √R]²},  R = sen(φ+δ) sen(φ−ψ−β) / [cos(ψ+ω+δ) cos(β−ω)]
pasivo:  K = cos²(φ−ψ+ω) / {cos ψ cos²ω cos(ψ−ω+δ) [1 − √R]²},  R = sen(φ+δ) sen(φ−ψ+β) / [cos(ψ−ω+δ) cos(β−ω)]
```

Coulomb es el caso ψ = 0. El empuje activo forma δ + ω con la horizontal, hacia abajo sobre el muro; el pasivo δ − ω, hacia arriba.

No hay solución, y se da error, si `φ − ψ ∓ β < 0`; si el trasdós es tan tendido como la superficie; si `φ − ψ ∓ ω ≥ 90°`; o si la fuerza activa apunta hacia abajo. En el pasivo tampoco si `R ≥ 1`. Como `sen A·sen B − cos C·cos D` se reduce aquí a `−cos(φ+δ+β−ω)·cos(φ−ψ+ω)`, eso equivale a `φ + δ + β − ω ≥ 90°`: ningún plano desliza.

Coulomb pasivo con δ grande da resistencia de más, porque la rotura real es curva. La documentación lo avisa. No se añade espiral logarítmica: las tablas del manual son una figura, y no se ha verificado otra fórmula.

## 3. Presión a lo largo del muro

En cada capa `p' = max(0, K·σ'v + c')`, con `c' = −2c√Ka` en activo y `+2c√Kp` en pasivo. σ'v es lineal entre capas y nivel freático, así que cortando también donde `p' = 0` el resultado es exacto. La fuerza y el momento de cada tramo son cerrados.

Se separan tres partes: suelo sin sobrecarga, lo que añade la sobrecarga y agua. Con cohesión, la segunda es menor que `K·q` en la zona donde la primera es cero.

La grieta va de la superficie a donde `p'`, con la sobrecarga, deja de ser negativa. Quien llama elige: vacía (queda solo el agua freática) o llena, con `γw·z` hasta su fondo. Una zona negativa más honda, bajo una capa que empuja, vale cero y no se llena.

## 4. Cargas en la superficie

Flamant da `σx = (2P/π)·x²z/(x² + z²)²`. Integrando con `s = z/√(x² + z²)`:

```text
línea:   F = (P/π)·s²                 M = (P/π)·[z − x·atan(z/x)]
franja:  p = (q/π)·[atan(x/z) − xz/(x² + z²)]   entre los dos bordes
         F = (q/π)·[z·atan(x/z)]      M = (q/2π)·[xz + z²·atan(x/z) − x²·atan(z/x)]
```

`F` y `M` son la fuerza por encima de `z` y su momento allí. Un factor explícito las multiplica: 1 con el muro que cede y 2 con el rígido, los dos valores del manual. La variante empírica del manual para cargas a menos de 0,4 h del muro no se incluye.

**Diferencia con el manual.** La forma `β − sen β·cos 2α` es la elástica solo si α va a la bisectriz de β. La figura 3-27 la mide al centro de la franja, `atan((x₁ + x₂)/2z)`. Con ese ángulo sale su tabla del ejemplo M-10b (2,06 k/ft); la solución elástica da 1,830 k/ft, un 11 % menos. Se usa la elástica, que coincide con la integral de Flamant.

## 5. Muro en voladizo

El muro, el suelo sobre el talón y el de la puntera son un cuerpo, cortado por un plano vertical en la punta del talón. Los pesos salen de áreas de polígonos convexos cortados por capas, nivel freático y sección. Las presiones las da quien llama, en el plano y en el alzado por separado, así que sirve cualquier método y el incremento sísmico va donde diga quien llama.

Cada acción lleva su fuerza vertical y horizontal y sus dos momentos respecto a la punta de la puntera. La base es un `Plan` de `B × 1 m` de `footing`, que da contacto, vuelco, deslizamiento y corte; nada de eso se repite. En el alzado el momento es respecto al centro de la sección, con la excentricidad del peso y de la parte vertical del empuje sobre el trasdós inclinado. En puntera y talón, positivo es lo que empuja hacia arriba.

El recorte de polígonos es propio (`retaining/shape.rs`): el de `footing` es privado y ese módulo no se tocó.

## 6. Comprobaciones

- Coulomb y Mononobe-Okabe contra la búsqueda de la cuña crítica por equilibrio, en 81 casos con ω de −12° a 9°, β de −10° a 13° y `kv` de los dos signos: 2e-6. En 3 de ellos el pasivo no tiene solución, y la búsqueda tampoco encuentra cuña.
- Coulomb sin ángulos es Rankine; con δ = β y muro vertical, Rankine con talud; con coeficientes sísmicos nulos, Mononobe-Okabe es Coulomb. Ángulo límite por los dos lados en cada método.
- Tres tramos con agua, sobrecarga y cohesión, a mano, y contra integración numérica a cinco profundidades. Grieta a mano: `zc = 2c/(γ√Ka)`, con sobrecarga, bajo el nivel freático, entre dos capas y en toda la altura.
- Línea y franja contra Flamant y contra integración numérica, 1e-6. Franja sin fin junto a un muro rígido: `p = q`.
- Ejemplo M-10b del manual: con su ángulo salen las 11 presiones de la tabla a 0,0011 ksf, y con ellas 2,06 k/ft y el brazo de 18,92 ft a 0,1 ft.
- Ejemplo completo del apéndice A de ADA408335:

| Magnitud | Informe | Tolerancia de la prueba |
| --- | --- | --- |
| Peso del hormigón y momento | 8625 lb y 44 812,5 lb·ft | 1e-9 |
| Peso del suelo y momento | 18 000 lb y 162 000 lb·ft | 1e-9 |
| Empuje y momento | 10 137,5 lb y 67 583 lb·ft | 0,15 % |
| Resultante desde la puntera | 5,23 ft | 0,1 % |
| Presión en puntera y talón | 3249 y 848 psf | 0,2 % y 0,8 % |
| Deslizamiento | 1,84 | 0,2 % |
| Cortante en el pie del alzado, con su Ka = 0,41 | 8302,5 lb | 1e-9 |
| Contacto y momento del talón | 12 694 lb y 38 694 lb·ft | 0,4 % y 0,6 % |
| Contacto de la puntera a 19,5 in | 4293 lb | 0,2 % |

  El informe toma 4,667 ft como brazo del empuje triangular del alzado, de 18 ft. Son 6 ft, así que su momento de 38 748 lb·ft queda corto y no se compara.
- Ejemplo 10-3 de FHWA NHI-06-089, muro con relleno a 10°: Ka 0,35; pesos y momentos de su tabla a 1e-4; componentes 9418,9 y 1660,8 lb a 0,2 %; vertical 29 773,4 lb a 0,1 %; resultante a 5,55 ft a 0,2 %; presión máxima 3318,1 psf y deslizamiento 1,72 a 0,3 %. Ejemplo 10-1: Ka 0,374.
- Pesos con talud, dos capas, nivel freático y trasdós inclinado contra integración por columnas, 3e-4; hormigón, puntera, subpresión e inercias a mano.
- Alzado contra integración por rebanadas, con los dos paramentos inclinados y empuje a 11°.
- Equilibrio global con factores distintos y contacto parcial: el contacto equilibra las acciones, y los esfuerzos de alzado, puntera y talón equilibran el bloque donde se juntan.

## 7. Límites

- Coulomb y Mononobe-Okabe son para suelo sin cohesión. No dicen dónde actúa la fuerza; usar su K en capas supone reparto lineal.
- Con el paramento muy tendido se forma otro plano de rotura en el suelo; no se detecta. La documentación pide usar entonces el plano vertical del talón.
- Agua en reposo, sin flujo ni agua por encima del terreno. Con suelo sumergido, quien llama elige el `kh` equivalente.
- Suelo sin drenaje en tensiones totales: sin agua en el terreno. No se mezclan en un perfil capas en tensiones totales y efectivas.
- No hay empujes de compactación, ni reposo con talud, ni superficies quebradas, ni suelo más alto que el alzado.
- La inercia cuenta hormigón y suelo del talón; no la sobrecarga ni el suelo de la puntera. `kv` se aplica factorizando los pesos.
- En puntera y talón no se cuenta el momento de las fuerzas horizontales en su canto. La parte vertical del empuje del plano actúa en la punta del talón.
- La presión pasiva delante de la base y de la llave, la flexión de la llave, el agua delante y las capas sobre la puntera están resueltas en [ENG-GEO-016](ENG-GEO-016.md).
