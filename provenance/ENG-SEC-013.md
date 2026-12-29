# Bitácora de sala limpia · ENG-SEC-013

- Ticket / PR: MAM-1055, viga mixta con conectores deformables. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `CompositeBeam` de `engine-design` (`composite/beam.rs`) y el método `compositeBeams` de `engine-api`.
- Fuentes permitidas usadas: ninguna leída para este ticket. La teoría de dos vigas elásticas que comparten la curvatura y deslizan en la junta, de Newmark, es conocimiento general sin verificar en una fuente concreta.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/composite_beam.rs` y `crates/engine-api/tests/composite_beams.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Modelo

Las dos partes tienen la misma flecha `v` y cada una su desplazamiento axial, `u₁` y `u₂`. Con `d` la distancia entre centroides y `ε₀` la deformación libre de la primera menos la de la segunda:

```text
deslizamiento:  s = u₁ − u₂ + d v'
energía:        ½ ∫ [EA₁ (u₁' − ε₀)² + EA₂ u₂'² + (EI₁ + EI₂) v''² + k s²] dx
momento:        M = M₁ + M₂ + N₂ d,   M₁/EI₁ = M₂/EI₂
```

Cada elemento lleva `v` cúbica y `u₁`, `u₂` cuadráticos. Así `u` y `v'` tienen el mismo grado y una conexión muy rígida no bloquea la flexión. Se integra con cuatro puntos de Gauss y se resuelve por Cholesky en banda. Las fuerzas se leen del equilibrio del elemento.

Un conector con `strength` mantiene esa fuerza por longitud mientras desliza más. Su energía es convexa: Newton, acortando el paso cuando se pasa, halla el equilibrio.

`connection` suma lo que resisten los conectores entre una sección y el punto sin momento, o extremo, más cercano de cada lado, y toma el menor. Un lado que acaba en un empotramiento sin pasar por un punto sin momento no limita: allí el apoyo sujeta las dos partes, y la fuerza entre ellas no tiene que venir de los conectores. Si ninguno limita, falta el campo. Es la `Q` de [ENG-SEC-014](ENG-SEC-014.md).

`connectors` da la fuerza por longitud de cada tramo, `k s` sin pasar de `strength`, en las secciones de `stations` y en los dos extremos del tramo. `largest` es la mayor de esas secciones: entre dos de ellas puede haber algo más.

## 2. Solución exacta de comparación

En una viga simple con carga uniforme `q`, la fuerza `F` entre las partes cumple:

```text
F'' − α² F = −β M,   α² = k (1/EA₁ + 1/EA₂ + d²/ΣEI),   β = k d/ΣEI
F = β/α² [q x (L − x)/2 − q/α² (1 − (e^(−αx) + e^(−α(L−x)))/(1 + e^(−αL)))]
```

La flecha sale de `ΣEI v'' = M − F d`.

## 3. Comprobaciones

Errores relativos medidos el 2026-12-25, con 200 a 400 elementos.

| Caso | Referencia | Error |
| --- | --- | --- |
| Viga simple, cuatro rigideces de 1e6 a 1e10 N/m² | Fuerza entre partes de §2 | 1,6e-10 |
| La misma | Flecha en el centro | 1,8e-11 |
| La misma | Momento por estática | 3,6e-12 |
| La misma | Deslizamiento en el apoyo | 1,5e-7 |
| Vanos de 9 y 6 m con cargas distintas, sin unión y rígida | Tres momentos | 1,5e-14 |
| Los mismos | Flecha | 2,1e-6 |
| Losa que retrae, unión rígida | Compatibilidad a mano | 1,5e-11 |
| Conectores plastificados, dos tramos distintos | Estática | 7,6e-13 |
| Voladizo con unión rígida | `P L³/(3 EI)` | 1,6e-5 |

Los dos errores de 1e-5 y 2e-6 son de la referencia, que toma la unión como rígida del todo.

## 4. Límites

- La abolladura del perfil entra en la resistencia de su sección, con la unión parcial: [ENG-SEC-015](ENG-SEC-015.md).
- Las dos partes son elásticas y no se separan. Una losa fisurada entra con su módulo y su área de esa zona, iguales en toda la viga.
- No cuenta la deformación por cortante.
- Las cargas de una misma lista actúan a la vez y cada `load` parte de cero. Con conectores que plastifican no se pueden sumar sus resultados.
- `lower_only` supone que la parte de arriba solo pesa.
- Entre dos empotramientos las fuerzas axiales de las partes pueden no anularse, porque los extremos no se acercan. `moment` se da entonces respecto al centroide de la parte de abajo.
