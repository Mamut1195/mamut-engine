# Bitácora de sala limpia · ENG-LOAD-003

- Ticket / PR: MAM-1055, cargas de tramo generales y temperatura en pórticos. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `MemberLoad` pasa de estructura a enumeración (`Uniform`, `Trapezoidal`, `Point`, `InitialStrain`). `engine-input/1` gana campos opcionales; `results/1` no cambia.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-LOAD-001`, `ENG-ELM-002` y `ENG-ELM-003`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/span_loads.rs` y `uniform_temperature.rs`. Además, 80 modelos aleatorios 3D inclinados, la mitad con liberaciones y la mitad con temperatura: la barra entera y la misma barra partida en cuatro, con nudos en las cargas, difieren menos de 1e-12 relativo.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Fuerzas equivalentes

Con r = x/L y t = 1 − r, los desplazamientos transversales usan H = [t²(1+2r), r t² L, r²(1+2t), −r² t L] y los axiales y de torsión [t, r]. El trabajo virtual de una fuerza P en r es HᵀP. El de un momento M es H′ᵀM, con H′ = [−6rt/L, t(1−3r), 6rt/L, r(3r−2)], porque el giro es v′. En el otro plano w′ = −ry: cambian de signo las entradas de giro y el trabajo del momento.

Una carga lineal entre a y b da un integrando de grado 4. Tres puntos de Gauss integran hasta grado 5, así que el resultado es exacto salvo redondeo.

## 2. Deformación inicial

La tensión nace de ε − ε₀, con ε₀ = α(ΔT + Gy y + Gz z). Comparado con ε = u′ − y rz′ + z ry′, resulta u₀′ = αΔT, rz₀′ = −αGy, ry₀′ = αGz. Las fuerzas equivalentes son ∫BᵀDε₀dx: ∓EA u₀′ en el axil y ∓EI κ₀ en los giros. Los cortantes integran cero.

## 3. Acciones en una sección

En la sección x, el equilibrio del trozo [0, x] resta la resultante F de las cargas anteriores y su momento respecto de la sección, S. Para una carga lineal de q_a a q en un tramo d, con la sección a distancia e de su final: F = (q_a + q)d/2 y S = F e + (2q_a + q)d²/6.

## 4. Estaciones

Entre cargas, N y V son cuadráticos en x. Tres muestras por tramo dan el polinomio y con él los ceros de V y los vértices. M′ vale −V − m, con m constante, y m sale de comparar el salto de M con la integral de V por Simpson, que es exacta en ese grado. Una carga puntual aporta dos estaciones: la suya y el `f64` siguiente.

Los extremos de una combinación siguen saliendo de las estaciones comunes de sus casos, como antes. Si el máximo de la suma cae entre ellas, el informado queda por debajo.
