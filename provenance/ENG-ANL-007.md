# Bitácora de sala limpia · ENG-ANL-007

- Ticket / PR: MAM-1055, P-Delta y pandeo con cargas en la barra, pandeo con `−Kg` no definida y máximo de las combinaciones. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1` gana `Element::loaded_geometric_stiffness`, con implementación por defecto. Los esquemas JSON no cambian.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ANL-006`, `ENG-ELM-007`, `ENG-LA-008-DISPERSO` y `ENG-LOAD-003`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/buckling.rs`, `span_loads.rs` y `temperature_geometric.rs`, y en `crates/engine-analysis/tests/buckling.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Kg con cargas en la barra

La segunda variación es `∫N(x) v′² dx`. Con cargas, el axil no es EA(uⱼ−uᵢ)/L: el equilibrio da `N(0) = EA(uⱼ−uᵢ)/L + f₀`, con f₀ la fuerza nodal equivalente en el extremo i, y `N(x) = N(0) + ΔN(x)`, con ΔN la resultante axial de las cargas anteriores a x.

- La parte constante N(0) usa la forma cerrada de siempre.
- ΔN se integra por tramos entre cargas con cuatro puntos de Gauss. N es cuadrático como mucho y v′² tiene grado 4, así que la integral es exacta.
- Una deformación inicial ε₀ tiene `f₀ = −EAε₀` y ΔN = 0: la temperatura resta EAαΔT.
- Una cercha permanece recta, y su Kg depende solo de la media de N. Una carga uniforme no la cambia; la temperatura sí.

Las cargas conservan su dirección global. El caso de referencia aporta sus cargas multiplicadas por su factor. Kg sigue sin incluir los términos de cortante, momento ni torsión.

**Peso propio.** En una columna empotrada y libre con peso q por longitud, el giro cumple `EI θ″ + q s θ = 0`, con s desde la punta. La serie `Σ (−β s³)ᵏ / Π (3j)(3j−1)` se anula en s = 1 para β = qL³/EI = 7,8373. El motor converge a ese valor con orden 4: el error es 1,3e-5 con 8 barras y 9e-7 con 16.

## 2. Pandeo con `−Kg` singular o indefinida

`K φ = λ (−Kg) φ` se resolvía con `−Kg` como métrica, que debe ser definida positiva. No lo es en dos casos corrientes: una columna inclinada, porque su dirección axial no coincide con ningún GDL y no deja filas nulas, y un pórtico con alguna barra en tracción. El primero fallaba con `ENG-E-0006` y el segundo con `ENG-E-0010`.

Con K definida positiva se toma K como métrica: `−Kg φ = μ K φ`, con `λ = 1/μ`. Una dirección sin carga da μ = 0 y una traccionada μ < 0; solo interesan los μ positivos mayores. Si K tiene mecanismos se conserva el camino anterior, que los cuenta.

**Precisión.** El producto interior de K cancela términos grandes y pierde las cifras que separan a K de su modo más blando. Por eso los modos se refinan con dos pasos de iteración de subespacio, en los que K solo interviene al resolver y cada valor es el cociente `(Bφ)ᵀK⁻¹(Bφ)/φᵀBφ`, con B = −Kg. Su error es cuadrático en el de φ. Frente a la misma matriz resuelta aparte con 40 cifras, el error relativo es menor que 2e-11 con 4, 8, 16 y 24 barras, igual en vertical que inclinada.

**Edificios.** Un edificio tiene muchas cargas críticas próximas. Si el primer espacio no las separa, K se cambia por `K + σKg` con σ por debajo de la primera, comprobado con la inercia. Los valores pasan a `1/(λ−σ)` y se separan.

**Completitud.** `K − λB` tiene tantos valores negativos como factores entre 0 y λ, también con B indefinida. El corte se pone entre el último factor pedido y el siguiente.

Los resultados de pandeo anteriores pueden cambiar en el redondeo.

## 3. Brazos rígidos no alineados con la barra

`ENG-ELM-007` usaba solo el axil de la barra en el término del brazo. Si el brazo no es paralelo a la barra, el cortante también lo comprime. El brazo es el límite de una barra muy rígida, cuya Kg depende de la fuerza a lo largo de su propio eje: con F la fuerza completa en el extremo y d el brazo, la matriz de giros es `(F·d)(d dᵀ/|d|² − I)`.

En una columna 3D inclinada con brazos oblicuos el error era 0,8 % en el primer factor y 9 % en el tercero. Ahora la diferencia con barras rígidas baja diez veces cuando estas son diez veces más rígidas, en 2D y 3D, con cargas en la barra y temperatura.

## 4. Máximo de una combinación

El máximo de una suma no está donde los máximos de los sumandos. Cada combinación añade a las secciones comunes aquellas donde se anula su propio cortante, calculadas con sus desplazamientos y cargas. Los casos no reciben esas secciones, para que el resultado no crezca con el producto de casos y combinaciones.

Una barra 3D con carga uniforme solo se evaluaba en cinco secciones. Una viga empotrada y apoyada daba `qL²/16` en lugar de `9qL²/128`, un 11 % menos. Ahora usa las mismas secciones críticas que las demás cargas, igual que Winkler.

En 200 modelos aleatorios de 2D y 3D, los extremos de una combinación coinciden con los de un solo caso con las cargas ya multiplicadas, con diferencia relativa menor que 1e-12. Antes la diferencia llegaba al 2,5 %.

## 5. Huellas

`docs/validation-report/fixtures/val032/index.json` guarda el SHA-256 de `pdelta.rs`, que cambió al recibir las cargas. Se editó solo esa entrada; no se tocaron fixtures, tolerancias ni referencias. El golden `input-sfc010-winkler2d-run` del CLI cambia porque su barra gana la sección donde se anula el cortante.

| Anterior | Nueva |
| --- | --- |
| `16e12bbdf65bf5429479abb86b12c941d513ea6616705a2481ff781c9ddf3bfe` | `5fb95fd31179681047406dfd792931a6825ab289429c37595dddaaf8550e804b` |
