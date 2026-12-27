# Bitácora de sala limpia · ENG-GEO-020

- Ticket / PR: MAM-1055, lo que las aplicaciones calculaban por su cuenta en cimentaciones y muros. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `consolidation1d` con dos de sus tres propiedades, `breakdown` en `retainingWalls`, `results_by_case` en `foundations`, `cuts` y `stations` en las zapatas de `concrete_design`, `member_beds`, el método `footings` y `strip`.
- Fuentes permitidas usadas: ninguna nueva. Todo es equilibrio y las relaciones de [ENG-GEO-002](ENG-GEO-002.md), [ENG-GEO-006](ENG-GEO-006.md), [ENG-GEO-010](ENG-GEO-010.md) y [ENG-GEO-014](ENG-GEO-014.md).
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, con las cuentas de la sección de cada pieza.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Consolidación con dos de tres propiedades

`cv = k/(mv·γw)` liga los tres datos de una capa. Con dos, el tercero es `cv = k/(γw·mv)`, `mv = k/(γw·cv)` o `k = cv·mv·γw`, y sale en `derived` con el índice de su capa. Con los tres sigue la comprobación de 1e-10, y con menos de dos, `ENG-E-0003`. La procedencia declarada no cambia: `assumed_parameters` solo nombra lo que dio quien llama.

Comprobado con `cv = 2,25`, `mv = 0,001`, `γw = 10`, `k = 0,0225`, quitando cada uno: el valor vuelve con menos de 1e-14 relativo, y el asiento, con menos de 1e-12. Los documentos con los tres datos dan la misma salida.

## 2. Desglose de un muro

`breakdown` publica lo que `retaining` ya calculaba: acciones sin factor en la base, al pie del alzado y en las caras de puntera y talón, y las presiones de cada acción por tramos. Las profundidades van desde la superficie en cada cara, y los tramos se cortan en el pie de esa cara. La grieta es la de la presión con la sobrecarga.

Las sumas de cada caso usan los factores de ese caso. El momento de la base incluye el de la llave, como la comprobación de estabilidad.

Comprobado a mano:

- Diez acciones a la vez (hormigón, suelos, sobrecarga, agua, sismo, inercia y subpresión) contra sus fuerzas y brazos: 1e-9.
- Relleno con cohesión y sobrecarga: grieta `(2c/√Ka − q)/γ` y empuje `½·Ka·γ·(h − z₀)²` en las dos caras: 1e-9. Puntera y talón contra la integral numérica de `max(0, a + b·x)`: 1e-6.

## 3. Zapatas caso a caso

`results_by_case` separa los estados que ya se comprobaban por el caso del que vienen. Cada caso pasa por la misma función que da el peor, así que no hay una segunda cuenta. Del estado con más presión salen la carga, su resultante, el plano `p = max(0, a + b·x + c·y)`, las esquinas y el polígono de contacto, que es el recorte de la planta por `p > 0`. El vuelco sale en los cuatro bordes, y `axis` dice a qué lado es paralelo cada uno.

El hormigón tiene el suyo en `concrete_design.footings[].results_by_case`, con las mismas funciones y con las barras que la zapata eligió para todos sus casos.

Con un espectro, cada comprobación tiene su peor estado, que no tiene por qué ser el de la carga y el contacto que se dan.

Comprobado a mano, con una zapata de 2,5 × 2,0 m: contacto completo, `N/A ± M/W`; contacto parcial, triángulo de longitud `3·(B/2 − e)` y máximo `2N/(3·L·(B/2 − e))`; vuelco en un solo borde, `M` contra `0,9·N·B/2`. Todo a 1e-9. Cada caso es idéntico, bit a bit, a una zapata con ese único caso.

## 4. Secciones de la zapata

El momento y el cortante de una sección son los que ya se comprobaban en las caras: el suelo que queda a un lado, menos el peso y más el agua. `cuts` y `stations` los piden en otro sitio. A lo largo de una fila de columnas valen los de la viga de ENG-GEO-011; a través, cada columna tiene su parte y su ancho, y bajo ella vale la sección de su cara.

Bajo una sola columna la carga entra en su eje, sin repartir en su sección, y por eso el diagrama salta en `at = 0`. Los valores en las caras y fuera de ellas no dependen de eso.

Momento positivo tracciona abajo; cortante positivo empuja hacia arriba lo que queda antes de la sección. Cada valor es un par, menor y mayor: antes y después de la sección y, con un espectro, sus extremos, que se buscan como los de las demás comprobaciones.

Comprobado con la presión lineal integrada por Simpson, que es exacta para ella y para su primer momento, en secciones a los dos lados, en las dos direcciones y con la zapata descentrada: 1e-9. Los extremos libres dan cero.

## 5. Suelo a lo largo de barras Winkler

La reacción por longitud es `q = −k·v`, con `v` el cúbico de Hermite de los dos extremos, que es el mismo campo de la matriz de ENG-GEO-002. Por eso todo es lineal en los desplazamientos de los nudos:

- `∫N ds = [L/2, L²/12, L/2, −L²/12]` y `∫s·N ds = [3L²/20, L³/30, 7L²/20, −L³/20]`.
- Fuerza `∫q·e ds` y momento `∫(r − r₀)×e·q ds`, con `e` el eje local y `r₀` el centro de las barras por su longitud.
- Con brazos rígidos, el extremo se mueve `u + θ×a`, y su parte según `e` es `e·u + θ·(a×e)`.

Los factores se guardan una vez, y cada análisis los combina como otra respuesta más: en un espectro, primero entre modos y luego entre direcciones, sin pasar por desplazamientos ya combinados. En las barras divididas se leen los nudos interiores. En `stagedConstruction` cada barra usa su movimiento desde que llega, y no el del nudo.

La presión es `q` entre el ancho, con el signo de `toward`. El mayor y el menor son los de las estaciones: entre ellas el cúbico puede pasar algo más, y `stations` las junta.

Comprobado con una viga oblicua de dos barras, brazos rígidos y suelo en los dos ejes locales, en SI y en kN-m:

- Equilibrio de fuerzas y momentos con cargas y reacciones: menos de 1 mN y 1 mN·m con 950 kN de carga.
- Simpson sobre las cinco estaciones, exacto para un cúbico, da la misma fuerza.
- Espectro vertical: la fuerza del suelo es la de la base, a 1e-6. Los extremos con gravedad son `N ± 0,5·E`.
- P-Delta con barras divididas y una barra que llega en la segunda etapa: la suma del suelo es la carga.

## 6. Zapatas con fuerzas dadas

El método `footings` no tiene cálculo propio. Pone en cada columna un nudo sujeto y da las fuerzas a `foundations` y a `concrete_design` como si fueran reacciones, con el signo contrario. Un caso con semirrango entra como los dos extremos de una combinación sísmica, y por eso pasa por la misma búsqueda de ENG-GEO-015 y ENG-GEO-019, con su mismo error.

`strip` cambia tres cosas de una zapata de longitud `s`: no hay vuelco en sus extremos; la capacidad usa una longitud de 1e9 m con la carga de `1e9/s` franjas, y así los factores de forma tienden a 1; y se rechaza el momento a lo largo del muro. El par `t·H` de un empuje a lo largo lo toman los extremos del muro, y no se cuenta en la franja. El asiento, el punzonamiento, los resortes y el arrancamiento no se dan, porque dependen de la longitud real.

Comprobado:

- El mismo documento con una estructura de nudos sujetos da `footings` y `concrete_footings` idénticos, bit a bit.
- Un caso con semirrango contra sus 32 combinaciones de signos, cada una como un caso: presión, vuelco, deslizamiento, momento y cortante iguales a 1e-12; la capacidad es igual o peor, porque se busca también entre ellas.
- Franja: presión `N/B + 6M/B²` y momento en la cara, a 1e-9; área eficaz `B − 2e`, a 1e-9; capacidad contra una zapata de 2000 m, a 2e-3.
