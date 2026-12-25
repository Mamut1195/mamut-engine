# Bitácora de sala limpia · ENG-ANL-016

- Ticket / PR: MAM-1055, cálculo no lineal en el espacio: solución de sistemas y pushover. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `PushoverOptions`, `EquivalentOscillator`, `BilinearFit`, `DemandRule` y `Demand` en `engine-analysis`; `lateral_cases`, `lateral_pattern`, `states`, `mass_kind`, `mass_source` y `performance` de `pushover` en `engine-input/1`; `TangentPlan` en `engine-assembly`, `FactorPlan` en `engine-linalg` y `NewtonSystem` en `engine-analysis`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa para esta pieza. Que el método N2 es de Fajfar, sus fórmulas y el pushover modal de Chopra y Goel son conocimiento general, sin verificar en sus artículos.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: en `crates/engine-assembly/tests/tangent_plan.rs` y las pruebas de Newton y pushover que ya existían.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Reutilizar el patrón entre iteraciones

En un cálculo no lineal cambian los números de la tangente, pero no dónde están. `TangentPlan` busca una sola vez el lugar de cada término de cada barra en el triángulo inferior reducido, con sus coeficientes si hay pisos rígidos. Ensamblar es después una suma. `FactorPlan` guarda el orden de eliminación y los bloques de la factorización mientras el patrón no cambie; si cambia, los calcula de nuevo. Ninguno de los dos cambia la solución: el orden de eliminación depende solo del patrón, y se comprueba comparando los desplazamientos bit a bit con los de una factorización nueva.

La suma se hace en otro orden que antes, así que los resultados no lineales anteriores pueden cambiar en el último dígito. De los 67 casos de determinismo solo cambia el hash de `slab-uplift`: ningún número se mueve más de 5e-8 en su unidad del SI.

El residuo se reduce con la traspuesta de las restricciones: las fuerzas de un nudo que depende de un piso rígido pasan a su nudo maestro.

## 2. Control del desplazamiento en un mecanismo

Con plasticidad perfecta la fuerza lateral deja de crecer y la tangente es singular, aunque con el desplazamiento impuesto la solución existe. Solo entonces se suma a la tangente un resorte `k` en el GDL de control y al residuo su tirón `k·(objetivo − u_c)`. Con `δu_c = objetivo − u_c` los dos términos se anulan, así que la corrección es la misma y el sistema es regular. `k` es el propio término diagonal.

Una rótula cambia de momento con el axil, pero su giro no cambia el axil: la tangente exacta no es simétrica. Repartir ese término entre los dos lados inventaba axiles, y un edificio de 255 barras se paraba a 0,10 m con 15 iteraciones por paso. Ahora se deja fuera (`ENG-ELM-017`) y se corrige con lo que hizo el desequilibrio en las últimas iteraciones (`ENG-ANL-017`, sección 3). El mismo edificio llega a los 0,50 m pedidos con 3,5 iteraciones de media, y 9 como mucho. Solo se aplica si algún elemento lo necesita, así que los demás resultados no cambian.

## 3. Repartos

- `uniform`: `M·r`. `modal`: `M·φ` del modo con las rigideces en reposo; se divide entre `rᵀMφ`, para que la resultante según la dirección sea 1 N. Con masas excéntricas o pisos que giran lleva su torsión.
- Los nudos de un piso rígido entregan sus fuerzas a su maestro, también en las reacciones: `Fx`, `Fy` y `Mz + Δx·Fy − Δy·Fx`.

## 4. Un grado de libertad

Con `F = Mφ` y `φ = 1` en el control: `m* = φᵀMr`, `Γ = m*/φᵀMφ`, `d* = d/Γ`, `F* = V/Γ`, `T* = 2π√(m*·dy/Fy)`. Para un modo elástico, `T*` es su periodo y `Γφ·Sd` su respuesta espectral.

- Curva bilineal con la misma área: `plastic`, `dy = 2(d − E/Fmax)`; `hardening`, bisección de la fuerza de fluencia, con la primera recta por el punto de la curva a `secant·Fy`.
- N2: `R = m*·Sa/Fy`; `μ = R` desde el periodo de esquina y `μ = 1 + (R − 1)·Tc/T` por debajo. Sin fluencia, el desplazamiento elástico.
- `coefficients`: factor bilineal en periodo y R, dado por quien llama. El motor no lleva ninguno.
- MPA: cada modo empuja hasta su punto; se combina la diferencia con la gravedad, con el signo de un sismo según la dirección. Las derivas se combinan línea a línea antes de buscar la mayor.

## 5. Comprobaciones

- Edificio excéntrico de tres pisos, en régimen elástico: MPA igual a `responseSpectrum` con CQC, a 1e-5 en desplazamientos, reacciones, esfuerzos y derivas. Con dos pisos y muro de láminas, con X − 0,3Y y en los dos sentidos: igual a `linearStatic`, a 1e-8.
- Piso sobre columnas con rótulas: `Σ2M/h` a 1e-6 sin excentricidad de resistencia; con ella, entre las dos cotas, con giro del signo debido y equilibrio de fuerza y torsión a 1e-5.
- Torre de cuatro pisos con rótulas en las vigas y en la base, con el momento de la base lineal en el axil: el mecanismo a mano, `Σ2M_viga + Σ(M₀ + c·N)` entre el brazo de las fuerzas, a 1e-7, en los dos sentidos y con ocho iteraciones por paso como mucho.
- Dos pórticos de fibras iguales bajo un piso rígido contra el mismo pórtico plano, con ida y vuelta: 2e-3 de la fuerza máxima, por el distinto reparto de fibras en z.
- N2 a mano en un voladizo elastoplástico, a los dos lados del periodo de esquina y en dos sistemas de unidades: 1e-5. Curvas bilineales y coeficientes a mano: 1e-12 y 1e-9.

## 6. Límites

- Un solo grado de libertad no ve los modos altos, la duración ni el cambio de forma al dañarse. MPA suma modos como si fueran independientes, lo que tras fluir es una aproximación.
- Las fuerzas combinadas de MPA pueden pasar la resistencia de una barra; no se recalculan a partir de los giros. Las rótulas y las fibras no se combinan: están en `mode1`, `mode2`…
- Las láminas no llevan P-Delta en `pushover`, y `second_order` las rechaza.
