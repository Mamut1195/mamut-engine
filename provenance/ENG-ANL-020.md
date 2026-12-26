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

## 5. Pandeo por fluencia

Con `second_order` ([ENG-ANL-019](ENG-ANL-019.md), apartado 8) el axil de cada instante actúa sobre la deformada que la fluencia aumenta. En una columna biarticulada con una curva inicial de media onda, `c₀`, y `β = P/P_cr`, la amplitud que se añade cumple `c(t) = β ∫ E₀J(t, s) d(c + c₀)`.

- Si `β (1 + φ) < 1`, la flecha tiende a la del módulo final, `c₀ β(1 + φ)/(1 − β(1 + φ))`. Si es mayor, crece sin límite, aunque la rigidez de ese instante siga siendo estable. La superposición por pasos muestra ese crecimiento, y el aviso del punto siguiente lo dice.
- Con `ageing_coefficient` el intervalo es un solo paso, inestable cuando `β (1/m + χφ) > 1`: ahí sí se detiene, con la etapa y los dos tiempos.

- **Carga crítica a largo plazo.** En cada etapa se factoriza `Σ r∞ K₀ + Kg`, con `r∞ = 1/(1/m(t') + φ(∞, t'))` y `t'` la edad que tiene cada pieza en esa etapa. `φ(∞, t')` es la suma de los términos con el crecimiento en 1, o el valor de la tabla en su mayor duración. Si la inercia tiene valores negativos, `StageState::long_term` da por bisección la parte de `Kg` que cabe, y la API avisa con `API-W-LONG-TERM-BUCKLING`. Es la fórmula de Euler con el módulo `E/(1 + φ)`.
  - Es un aviso y no un error. Por debajo de la carga crítica instantánea hay equilibrio en todos los tiempos pedidos y las flechas son correctas, como en un `pushover` que se para; el pandeo instantáneo no tiene equilibrio, y ese sí es un error.
  - Es exacto si la fluencia no depende de la edad de carga. Si depende, avisa pronto, porque lo que la flecha añade después fluye menos. Con el material de las pruebas, cargado a 28 días, una integración propia hasta 1e8 días da estas flechas entre la súbita:

    | Carga entre la crítica a largo plazo | 0,9 | 1,05 | 1,2 | 1,5 | 2 |
    | --- | --- | --- | --- | --- | --- |
    | 1000 días | 2,8 | 4,0 | 6,5 | 37 | 7e6 |
    | 1e8 días | 3,1 | 4,7 | 8,1 | 65 | 5e10 |

  - Solo se miran las etapas desde la última que pone o quita piezas o apoyos: las anteriores no duran, y su flecha es la calculada. Una combinación con factores propios mira esas mismas etapas con sus factores, sin sus cargas súbitas.
  - Si la fórmula da una fluencia infinita, como con edad cero y sin desplazamiento de la edad, no se compara.

| Caso | Referencia | Error |
| --- | --- | --- |
| Carga crítica a largo plazo sin edad, con edad, con `ageing_coefficient` y con tabla | `P_cr/(1/m + φ)`: sin aviso al 99 %, y con aviso y su valor al 101 y al 130 % | 1e-3 |
| Material sin edad, al 90 % de esa carga | Flecha del módulo final, diez veces la curva inicial | 2 % |
| El mismo al 110 % | Entre 3000 y 10 000 días la flecha se multiplica por más de 20 | se cumple |
| Columna con curva inicial, 30 % de su carga crítica, de 14 a 20 000 días | Integración propia de la amplitud, 2000 pasos | súbita 3e-5; al final, con la flecha más de cuatro veces mayor, 2,7 % con 20 pasos, 0,5 % con 80, 0,09 % con 320 |
| Material sin edad, 40 % de la crítica y `φ` = 1 | Flecha del módulo final | 9e-4 |
| El mismo al 60 %, sobre la carga a largo plazo | La flecha a 1000 días es más de tres veces la de 300 | se cumple |
| Módulo ajustado por edad, al 99,5 y al 100,5 % de `P_cr/(1 + χφ)` | Estable con gran flecha, e inestable | se cumple |

El error de los pasos se reduce a la mitad al doblarlos: viene del principio de la curva de fluencia, muy rápido.

## 6. Límites

- Fluencia lineal con la tensión: no vale para tensiones altas, desde cerca de la mitad de la resistencia.
- Coeficiente de Poisson constante.
- Una sección con hormigones de dos edades necesita dos piezas unidas.
- Una barra con su propio lecho o una lámina con lecho no envejecen: el terreno fluiría con ellas. Los muelles aparte, sí se pueden usar.
