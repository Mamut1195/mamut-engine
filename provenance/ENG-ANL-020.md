# Bitácora de sala limpia · ENG-ANL-020

- Ticket / PR: MAM-1055, fluencia, retracción y envejecimiento. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `stages/ageing.rs` de `engine-analysis` y `materials` de `stagedConstruction`.
- Fuentes permitidas usadas: ninguna leída para este ticket. Lo que es conocimiento general va marcado así.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y con una integración independiente, en `crates/engine-analysis/tests/stages.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Ley

Superposición lineal, conocimiento general: `ε(t) = ∫ J(t, t') dσ(t') + ε_sh(t)`, con `E₀ J(t, t') = 1/m(t') + φ(t, t')`. `m` es el módulo a esa edad entre el del modelo, y `φ` la deformación diferida entre la elástica con el módulo del modelo. Si una fuente refiere `φ` a otro módulo, quien llama lo convierte.

`m`, `φ` y `ε_sh` los da quien llama, como tablas o con formas generales sin coeficientes propios. El motor no nombra ninguna norma.

## 2. Paso

Con la regla del trapecio en cada paso `i`, `J̄(t, i) = ½[J(t, tᵢ₋₁) + J(t, tᵢ)]`. Como toda la rigidez de una pieza envejece igual, la ley vale para el desplazamiento elástico `w` del [ENG-ANL-019](ENG-ANL-019.md):

```text
Δu = E₀J̄(tₙ, n) Δwₙ + Σ_{i<n} E₀[J̄(tₙ, i) − J̄(tₙ₋₁, i)] Δwᵢ + Δε_sh x
Δwₙ = r (Δu − Σ cᵢ Δwᵢ − Δε_sh x),   r = 1/(E₀J̄(tₙ, n))
```

`x` son los desplazamientos de una dilatación uniforme, que no dependen de los ejes del elemento; los brazos rígidos no se dilatan. Las curvaturas de temperatura siguen la misma ley como deformaciones. Las cargas en el vano no añaden nada: con los extremos quietos, el campo de deformación que causan es ortogonal al de los desplazamientos de los nudos, y al multiplicarlo por `φ` lo sigue siendo.

Los pasos crecen en progresión geométrica, cinco por década, porque la fluencia es más rápida al principio. Hay 20 por defecto entre dos etapas.

## 3. Módulo ajustado por edad

Con `ageing_coefficient` χ, cada intervalo es un paso con `E₀J̄(t, i) = 1/m(tᵢ₋₁) + χ φ(t, tᵢ₋₁)`. El intervalo `i` sigue fluyendo después con esa misma expresión; es una elección, exacta con un solo intervalo.

## 4. Comprobaciones

Errores relativos medidos el 2026-12-25 con las pruebas de depuración, salvo donde se da la unidad.

| Caso | Referencia | Error |
| --- | --- | --- |
| Viga continua con fluencia igual y carga permanente | Momentos sin cambio, giros por `J(t)/J(t₀)` | 0 y 7e-16 |
| Asiento impuesto, a 3000 días | Integración propia por punto medio, 3000 pasos: 0,168672 | 60 pasos 0,24 %; 120, 0,10 %; 240, 0,04 % |
| Voladizo que recibe un apoyo a los 60 días | `R = R_el Δφ / (1/m + χφ)` | 0 en binary64 |
| Barra de dos materiales entre dos muros, con retracción | A mano, con χ | 2e-16 |

## 5. Límites

- Fluencia lineal con la tensión: no vale para tensiones altas, desde cerca de la mitad de la resistencia.
- Coeficiente de Poisson constante.
- Una sección con hormigones de dos edades necesita dos piezas unidas.
- Una barra con su propio lecho o una lámina con lecho no envejecen: el terreno fluiría con ellas. Los muelles aparte, sí se pueden usar.
