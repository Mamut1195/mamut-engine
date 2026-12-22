# Bitácora de sala limpia · ENG-ELM-007

- Ticket / PR: MAM-1055, cortante y brazos rígidos en barras de pórtico. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1`. `engine-input/1` acepta las propiedades de sección `Asy` y `Asz`; `results/1` no cambia.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ELM-002` y `ENG-ELM-003`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/span_loads.rs` y `crates/engine-elements-frame/tests/invariants.rs`. Además, los modelos aleatorios de `ENG-LOAD-003` con áreas de cortante: la barra entera y partida difieren menos de 1e-13 relativo.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Barra flexible a cortante

En un plano, V = GAs(v′ − θ) y M = EI θ′. Sin cargas V es constante, M es lineal, θ cuadrática y v cúbica. Con Φ = 12EI/(GAs L²), r = x/L y t = 1 − r, los valores unitarios en los extremos dan:

- v: [t²(1+2r) + Φt, r t(t + Φ/2)L, r²(1+2t) + Φr, −r t(r + Φ/2)L] / (1+Φ).
- θ: [−6rt/L, t(1−3r+Φ), 6rt/L, r(3r−2+Φ)] / (1+Φ).

Con Φ = 0 son los polinomios de Hermite y θ = v′. Las reacciones de esos campos son la rigidez: 12EI/L³ y 6EI/L² se dividen por 1+Φ, la rotación directa vale (4+Φ)EI/L/(1+Φ) y la cruzada (2−Φ)EI/L/(1+Φ).

**Cargas.** Una fuerza trabaja con v y un momento con θ. Por reciprocidad el vector es exacto. Una fuerza uniforme da lo mismo que sin cortante, porque las integrales de v no dependen de Φ. Un momento uniforme m da ∓m/(1+Φ) en las fuerzas y mΦL/(2(1+Φ)) en cada giro.

**Liberaciones.** Al eliminar un giro, la rigidez restante es 3EI/L/(1+Φ/4) y el giro eliminado sigue al otro con −(2−Φ)/(4+Φ). La inversa del bloque de giros suma Φ/12 a sus cuatro entradas.

**Rigidez geométrica.** N∫v′² con esos campos: 36+60Φ+30Φ², 4+5Φ+2,5Φ² y −(1+5Φ+2,5Φ²) sustituyen a 36, 4 y −1, todo dividido por (1+Φ)². Un voladizo comprimido tiende a P_E/(1+P_E/(GAs)); el error baja a la cuarta parte al duplicar las barras (1,1e-4, 2,8e-5 y menos de 1e-5 con 8, 16 y 32).

**Masa consistente.** ρA∫vᵀv con cuatro puntos de Gauss, exactos hasta grado 7. Con Φ = 0 se conserva la forma cerrada anterior, y todos los resultados previos conservan sus bytes.
