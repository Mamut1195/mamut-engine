# Bitácora de sala limpia · ENG-SEC-009

- Ticket / PR: MAM-1055, bielas y tirantes. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `struts` de `engine-design` y `mamut_engine.struts`.
- Fuentes permitidas usadas: ninguna externa. El teorema del límite inferior de la plasticidad y el método símplex con la regla de Bland son conocimiento general. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/struts.rs` y `bindings/python/tests/`. Fuera del repositorio, contra el optimizador de SciPy en celosías al azar.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

La pieza es una celosía plana con barras de resistencia `Cᵢ` a compresión y `Tᵢ` a tracción. En cada dirección libre de cada nudo, `Σ nᵢ eᵢ + F + λ P = 0`, con `F` las cargas fijas, `P` la que crece y `eᵢ` la dirección de la barra desde el nudo. Se busca el mayor `λ ≥ 0` con `−Cᵢ ≤ nᵢ ≤ Tᵢ`.

Por el teorema del límite inferior, cualquier reparto en equilibrio que no supere la resistencia da una carga segura si las barras son dúctiles. El mayor de ellos es la carga límite de esa celosía. No hacen falta rigideces, y una celosía con más barras de las necesarias suma sus caminos. Una celosía con menos barras sirve si la carga queda en equilibrio.

## 2. Solución

Cada fuerza se separa en compresión y tracción, ambas positivas y con su tope, y el problema es lineal. Se resuelve con el método símplex en dos fases: la primera busca un reparto para las cargas fijas y la segunda aumenta `λ`. Entre las filas que empatan sale la del pivote mayor, que limita el redondeo; tras muchos pasos sin avance decide la regla de Bland, que evita los ciclos. La carga se divide por su mayor componente, así que las unidades no cambian el resultado. Al terminar, el error que queda en las ecuaciones originales se descuenta con la inversa de la base. Después se comprueba el equilibrio de todos los nudos, a 1e-9 de la mayor fuerza de la celosía.

El factor es único. Las fuerzas de las barras pueden no serlo: se da uno de los repartos posibles.

## 3. Ancho de una biela

En un nudo con un apoyo de largo `b` y un tirante que abraza un alto `h`, perpendiculares, la biela con ángulo `θ` respecto al tirante tiene el ancho de la proyección de las dos caras: `b sen θ + h cos θ`.

## 4. Comprobaciones

- Muro con las dos diagonales: la suma de dos caminos, cada uno con una barra distinta que manda, a 1e-9.
- Las mismas resistencias de 1e-6 a 1e9 veces, y una barra 1e13 veces más fuerte: el mismo resultado.
- Gravedad que alivia el tirante, levantamiento que lo agota y levantamiento que lo supera.
- Viga de acople con barras en diagonal: `V = 2 T sen α`.
- Doce paños en fila, con tirante o biela que manda en cada uno.
- Doce celosías irregulares de 20 nudos: el mismo factor al partir cada barra en dos y cambiar el orden. Con la regla de Bland sola, falla por redondeo.
- Fuera del repositorio, 4496 celosías al azar de 4 a 72 nudos contra `linprog` de SciPy: el mismo factor, a 4e-12, y las mismas celosías sin solución. La más lenta tardó 0,06 s.

## 5. Límites

- Solo celosías planas, y la celosía la dibuja quien llama. No propone una.
- No comprueba el tamaño de los nudos ni que las bielas quepan en la pieza.
- La resistencia de bielas y nudos, la armadura mínima que da ductilidad y el ángulo mínimo los pone cada norma.
- No calcula flechas ni fisuras.
- No toma por sí solo las fuerzas del análisis, ni se usa desde JSON o TOML.
