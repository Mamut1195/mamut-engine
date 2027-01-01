# Bitácora de sala limpia · ENG-ELM-016

- Ticket / PR: MAM-1055, barra de fibras en el espacio. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: elemento `frame3d.fiber` (`PlasticFrame3D` en `engine-elements-frame3d`) y sección `fiber_section.spatial` en `engine-laws`; en `engine-input/1`, `polygons`, `circles`, `torsion`, `strips_z` y `z` de `fibers`; en `results/1`, `curvature_y` y `moment_y`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa para esta pieza.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica e independiente, en `crates/engine-laws/tests/spatial_fibers.rs`, `crates/engine-elements-frame3d/tests/plastic.rs` y `crates/engine-api/tests/spatial_fibers.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Sección

`ε(y, z) = ε0 + κy z − κz y`, y las fuerzas `N = Σ σA`, `My = Σ zσA`, `Mz = −Σ yσA`, con tracción positiva. La torsión es elástica y va aparte, `T = GJ θ′`. Los ejes no tienen que ser principales ni pasar por el centroide.

Un polígono, con huecos o sin ellos, se corta con una rejilla sobre su rectángulo envolvente. Cada celda guarda el área y el centroide exactos de la parte de polígono que contiene, así que el área y los momentos estáticos son exactos con cualquier rejilla; a la inercia solo le falta la de cada celda respecto a su centroide. Un anillo se divide en sectores con su área y su centroide exactos, `2/3 · sen(α)/α · (b³ − a³)/(b² − a²)`.

Las barras de armadura se suman: no descuentan el hormigón que ocupan, como en `frame2d.fiber`.

## 2. Barra

Parte del equilibrio, como la barra plana de [ENG-ELM-010](ENG-ELM-010.md). Las incógnitas son las deformaciones de siete secciones de Lobatto, `N` y los dos momentos de cada extremo en cada plano. En cada sección las fuerzas de la ley igualan a las del equilibrio, y a lo largo de la barra

`∫ε dx = alargamiento`, `∫κ (x/L − 1) dx = θi`, `∫κ x/L dx = θj`, en cada plano.

No se supone ninguna forma para las deformaciones: basta una barra por viga o columna. La tangente sale de derivar esas ecuaciones y es simétrica.

Con segundo orden, `N` actúa sobre el giro de la cuerda (`½ψ²L` en el alargamiento) y sobre la flecha respecto a ella, en los dos planos. La flecha se obtiene integrando el polinomio de grado seis que pasa por las siete curvaturas. Los giros deben ser moderados.

Si hay cargas en el tramo, se suma a las ecuaciones la parte elástica de su diagrama que los siete puntos no ven.

## 3. Ablandamiento

Al bajar la resistencia, la deformación se junta en una sección, que representa una longitud `w L`. La rama de bajada de su ley se estira en `crushing_length/(w L)`, de modo que el acortamiento que aplasta el hormigón no depende de `w` ni de `L`. En el espacio la longitud por defecto es el lado menor de la sección, la opción más frágil.

## 4. Comprobaciones y errores medidos

- **Celdas** de un trapecio con entalla y hueco triangular, y de un anillo: área y momentos estáticos a 1e-14; inercia del anillo de 20 × 64 a 3e-3.
- **Sección en L contra `engine-design`**, que integra la parábola en forma cerrada: con N = −400 kN y tres direcciones de flexión, menos de 100 N y 100 N·m de diferencia con 140 × 100 celdas, una vez sumado el hormigón que aquella descuenta tras cada barra. Con 28 × 20, 2,4 kN de 411 (0,6 %).
- **Tubo del todo plástico**: `4/3 fy (R³ − r³)` en una dirección oblicua, 2e-3.
- **Derivadas** de la respuesta con hormigón fisurado y acero plastificado, con segundo orden y sin él, contra diferencias finitas.
- **Barra elástica**: igual a `frame3d.euler_elastic` con cortante, liberaciones y brazos. **Columna con axil**: `H (tan kL − kL)/(P k)` en los dos planos.
- **Círculo macizo de acero** empujado a (0,6; −0,8) con P-Delta. El centro del círculo, hasta ±c, toma el axil: `N = 2 fy [c √(R² − c²) + R² asen(c/R)]` y `M = 4/3 fy (R² − c²)^(3/2)`. Fuerza lateral a menos del 2 % y momento a menos del 1 %.
- **Plano contra espacio**: columna de hormigón de 0,40 × 0,30 m con más acero en una cara, 600 kN y ciclo +50, −40, +20 mm hasta el aplastamiento: 41 puntos iguales a 1e-5 de la fuerza máxima.
- **Malla**: la misma columna, empujada a 0,8/0,6 fuera de los ejes hasta 72 mm. La fuerza máxima es 43,28 kN con una barra y 43,54 kN con cuatro (0,6 %), y al final 35,19 y 35,32 kN (0,4 %), con la curva un 19 % por debajo del máximo.

## 5. Límites

- Torsión elástica, sin interacción con la flexión, y secciones planas: no hay alabeo ni deslizamiento de la armadura.
- Con P-Delta, una sección simétrica que pierde toda su rigidez puede caer hacia el lado que no se empuja. Es un pandeo real, y la curva acaba ahí con `API-W-PUSHOVER-STOPPED`.

## 6. Temperatura

Desde 2027-01-01. Una deformación libre `ε₀` y una curvatura libre `κ₀`, uniformes en la barra, no hacen fuerza. Las incógnitas de cada sección siguen siendo las deformaciones que sí la hacen, así que las leyes no cambian y la historia de cada fibra no se mueve al calentarse sin coacción. Cambia la compatibilidad: `∫ε dx = alargamiento − ε₀L`, `∫κ(x/L − 1) dx = θi + κ₀L/2`, `∫κ x/L dx = θj − κ₀L/2`.

En segundo orden la flecha es la de las curvaturas que hacen fuerza más la libre, `w₀ = κ₀(x² − Lx)/2`: entra en el brazo del axil y en `½∫w′²`, cuyo término `κ₀²L³/24` y el cruzado son exactos.

Las fuerzas nodales equivalentes son las que sujetan la barra en reposo, `EAε₀` y `EIκ₀`, como en la barra de Euler. Están en la carga y en la fuerza interna, así que no cambian el equilibrio; dan la escala de la tolerancia, sin la que una barra libre y caliente no tenía con qué comparar su desequilibrio. Por lo mismo cuentan en `strain` y en `input` de la energía, con el mismo valor en los dos.

- Barra sujeta, `E = 30 GPa`, 0,5 × 0,1 m, 4 m, 3 K: `N = −90 000 N/m` y la flecha de la viga-columna exacta, 1,416255e-6 m, con seis cifras, en `nonlinearStatic`, `pushover` y `timeHistory`. Libre con 50 K: `N = 0` y la flecha lineal.
- Derivadas de la fuerza respecto a los giros y al factor del calor, contra diferencias centradas, con fibras fisuradas y que fluyen.
- **Viga empotrada con rótulas** de 100 kN·m, 4 m, `EI = 8·10⁴ kN·m²`, 30 K y 300 K/m: cada rótula gira `(αG − Mp/EI)·L/2 = 4,7e-3 rad`, con `N = −720 kN`, a 1e-6.
- Cama que solo empuja: con todo apretado, igual a la lineal; despegada por el gradiente, una barra de 8 m frente a 32 da el movimiento del extremo con un 3 % o un 11 % de error, según el signo del gradiente, y dos barras, con un 0,1 %.
