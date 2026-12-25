# Bitácora de sala limpia · ENG-ELM-013

- Ticket / PR: MAM-1055, cables, mallas, celosías con grandes desplazamientos y líneas eléctricas. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: crate nuevo `engine-elements-cable`. Sus elementos cumplen `element/1`. Los métodos `cableNetwork` y `powerLines` de `engine-api` lo usan (sección 10).
- Fuentes permitidas usadas: las de la tabla. Son informes públicos y dos artículos abiertos.
- Derivaciones propias: las de las secciones 2 a 7.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, por integración independiente y con ejemplos publicados, en `crates/engine-elements-cable/tests/`.
- Comparación con oráculo: no. El informe de la NASA publica resultados propios de un programa comercial; se usan como ejemplo publicado, no se ejecutó ese programa.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| G. A. Hrinda, *Snap-Through Instability Patterns in Truss Structures*, NASA, <https://ntrs.nasa.gov/api/citations/20100016317/downloads/20100016317.pdf>, texto completo y figuras 5, 11 y 14 | Geometría y tablas 1, 2 y 3. |
| USDA RUS Bulletin 1724E-200, copia de <https://www.govinfo.gov/content/pkg/GOVPUB-A68-PURL-LPS124223/pdf/GOVPUB-A68-PURL-LPS124223.pdf>, secciones 7.6 a 7.10 y ejemplos 9-1 a 9-3; el resto, por extractos | Vano regulador, vano máximo, tensión en el apoyo y tabla de oscilación de la figura 7-6. |
| USBR, *Transmission Line Design Manual*, <https://www.usbr.gov/tsc/techreferences/mands/mands-pdfs/TrnsLine.pdf>, solo extractos; el PDF no se pudo descargar entero | Problema del conductor roto del apéndice A-1: datos y tabla E. |
| arXiv 2401.05609v5, <https://arxiv.org/pdf/2401.05609v5>, sección 4.1 | Cable de 304,8 m, casos A y B de la tabla 4. |

Conocimiento general, sin fuente verificada: catenaria elástica, barra corrotacional, longitud de arco de Keller, densidad de fuerzas de Schek, relajación dinámica con amortiguamiento cinético y ecuación cúbica del cambio de estado. Se derivaron o se comprobaron como dice la sección 8. Se leyó el ejemplo de red de cables de P. Joli y otros (EJCM), pero no se usa: sus datos se citan en unidades sin dimensión y con una errata en E. No se pudo abrir el boletín 1724E-152 completo.

## 1. Problema

Torres atirantadas, líneas eléctricas, cubiertas tensadas y domos necesitan cables con su curva exacta, barras que giran sin límite, equilibrio más allá de los puntos límite, y una forma inicial.

## 2. Catenaria

`s` mide el cable sin tensar desde su mitad, `L` es su longitud, `w` la carga por esa longitud y `M` la tensión en la mitad: `T = M − w s`. Con `dr/ds = T/|T| + T/EA`, la cuerda es `d = M L/EA + ∫T/|T| ds`. Sean `H` y `V` las partes de `M` transversal y paralela a `w`, y `S = T_a + T_b` la suma de tensiones en los extremos.

- `T_b² − T_a² = 2 V w L`, luego la parte paralela es `2 V L/S`.
- Con `sinh α = a/H` y `sinh β = b/H`, `tanh((β − α)/2) = (b − a)/(T_a + T_b) = w L/S`. La parte transversal es `H (2/w) atanh(w L/S)`.

Ninguna resta números casi iguales, así que sirven igual para cable tenso y flojo. Si `x = wL/S` pasa de 0,5, `1 − x` se calcula como `[H²/(T_b + b) + H²/(T_a − a)]/S`.

`d(M)` es el gradiente de `∫(T + T²/2EA) ds`, que es convexa: la solución es única. Newton con el paso acotado por el signo de la derivada de esa energía la encuentra desde cualquier inicio. La flexibilidad es `L/EA·I + ∫(I − t tᵀ)/T ds`; en el plano se integra en forma cerrada, y con Gauss de 8 puntos si la tensión varía poco, donde la forma cerrada restaría números parecidos (el mayor error visto con 50 cifras, en cinco casos del borde de esa zona y cinco integrandos, es 1,4e-14 de `∫ds/T`). La rigidez es su inversa. Con `∫ s (I − t tᵀ)/T ds` sale la derivada respecto a la carga.

Un cable plegado, con sus extremos en la misma vertical, no tiene rigidez transversal. Uno sin peso es una cuerda, sin fuerza si le sobra longitud. La deformación libre multiplica la longitud y conserva el peso total.

La longitud que da una tensión se busca con Newton encerrado; `∂M/∂L = −K [M/EA + (t_a + t_b)/2]`.

## 3. Barra

`N = EA (l − L)/L`, con el alargamiento `(2X·u + u·u)/(l + l₀)` para no perder cifras. Tangente `(EA/L) t tᵀ + (N/l)(I − t tᵀ)`. Las que solo trabajan a tracción o a compresión dejan de tener fuerza y rigidez.

## 4. Equilibrio

`equilibrium` recibe un rasgo `Problem` con residuo, tangente, derivada con λ y escala. No conoce los cables.

- Control de carga. Primero correcciones completas mientras la tangente sea definida positiva. Hacen falta: con partes rígidas que giran, buscar la energía mínima en cada paso avanza en zigzag (más de 200 iteraciones en una cadena de aisladores; completas, de 7 a 13 en los tramos probados). Si fallan, se empieza de nuevo descendiendo la energía, con `K + μI` definida positiva y la corrección alargada o cortada; tras 4, 8, 16... pasos se prueban otra vez las completas desde ahí. En tramos de 20 vanos con giros de cadena de hasta 1,2 rad, solo con descenso hacían falta de 99 a 141 iteraciones; así tardan de 4 a 20 veces menos, medido con la máquina compartida, y dan los mismos giros.
- Desplazamiento y arco. Un plano `n·Δu = c`: `K δr = r`, `K δp = p`, `δλ = (c − n·Δu − n·δr)/(n·δp)`. En el arco `n` es la tangente unitaria del camino. El paso se reduce si la tangente gira más de 37°.
- Escala del residuo: la mayor fuerza, y al menos 1e-5·EA. La fuerza de una barra solo se conoce a EA por el redondeo, y sin ese mínimo una red que acaba sin fuerzas nunca converge.
- Puntos críticos. Cambia el número de autovalores negativos. Se encierran con secante y bisección sobre el autovalor más próximo a cero, hallado por iteración inversa. Si λ cambia de sentido es un límite; si no, una bifurcación. El modo permite seguir el otro camino.

`newton.rs` y `pushover.rs` de `engine-analysis` no se tocan ni se copian. Su iteración va con `LinearSystem`, casos e historias aceptadas, y `NewtonSystem::evaluate` es privada; no sirven a un problema sin modelo.

## 5. Formas

Densidad de fuerzas: `CᵀQC x = p − CᵀQC_f x_f`. Con condiciones de longitud, fuerza o longitud sin tensar, `∂l_b/∂q_k = −(z_b·C_k)(t_b·Δ_k)`, con `z_b = D⁻¹C_bᵀ`, y se toma el menor cambio relativo de `q`. Relajación dinámica: masas `Σk` con paso unidad, que cumplen `ω² ≤ 2Σk/m < 4`; en cada máximo de energía cinética se vuelve medio paso y se para.

## 6. Líneas

El conductor guarda su longitud sin tensar a temperatura cero; hielo, viento, temperatura y alargamiento permanente cambian la carga y la deformación libre. La cúbica `H²(H − A) = EA(w₂L)²/24` se resuelve con Newton desde la izquierda de su única raíz positiva, donde la función es cóncava y creciente. La tensión en el apoyo es convexa en `H`; Newton desde la derecha da la raíz de menor flecha.

En un tramo, cada cadena es una barra rígida (100 veces la rigidez del conductor, alargamiento de 1e-5) con medio peso y medio viento en la grapa. El conductor no desliza.

## 7. Elementos

`CableElement` y `BarElement` entran en `NewtonSystem` junto a pórticos. La fuerza interna del cable incluye lo que `load_vector` reparte a los nudos, de modo que el residuo es el del cable exacto.

## 8. Comprobaciones

- Cuerda y punto intermedio contra integración adaptativa del equilibrio: 96 cables con `L/c` de 0,99 a 20, tres cuerdas y cuatro cargas, 2e-11 de la longitud.
- 300 000 cables al azar (exploración borrada): `L/c` de 0,8 a 1000 y a 1e-12 de la cuerda, EA de 1e3 a 1e11 y casi verticales. Ninguno falló y todas las tangentes salieron definidas positivas. 6 µs por cable, con la máquina compartida.
- Catenaria inextensible asimétrica en forma cerrada, 1e-9 en fuerzas, punto bajo y flecha.
- Tangente contra diferencias de cuarto orden: 3e-7 de su mayor término. Derivada con la carga: 1e-6.
- Plegado y colgado en vertical, a mano. Cable de arXiv: caso A, H a 5 N de 1599,97 kN, V a 0,001 N de 772,000 kN y flecha a 0,5 mm; caso B, con 50 m de desnivel, H y V a 5 N.
- Von Mises rebajada: `P(w)` exacta a lo largo del salto, y puntos límite `l³ = L b²` a 1e-7. Von Mises alta: bifurcación en `l³ = L z²` a 1e-8, y los dos caminos secundarios en equilibrio a mano.
- Red plana simétrica sin y con pretensión, `P = 4Nw/l`, 1e-6. Tirantes que se aflojan, a mano. Newton: cada residuo es del orden del cuadrado del anterior.
- Cable dividido en cuatro: el mismo cable a 1e-8. Suma de reacciones igual a cargas y pesos.
- NASA, 16 barras: los ocho puntos límite de la tabla 3, con dos retrocesos, a 0,0015 en carga y 0,12 in en desplazamiento, y el punto 10 a 0,005. El camino es simétrico a 1e-9.
- NASA, 4 y 8 barras: cargas límite a 1 % y desplazamientos a 0,4 in.
- Densidad de fuerzas: nudo a mano, equilibrio nudo a nudo a 1e-9 y condiciones a 1e-10. La malla cortada a su longitud sin tensar vuelve a la misma forma con Newton (1e-7) y con relajación (1e-4).
- USDA: vano regulador 1094 ft; hielo de 1/2 in, 2,093 lb/ft; vano máximo entre 7970 y 8007 ft; oscilación 1,460/1,094 a 1 %.
- Cambio de estado: catenaria elástica cerrada a 1e-10; la cúbica, a 1,2 % en vanos de 120 a 900 m.
- USBR, conductor roto: tensiones a 5 % (2841 lb contra 2710 en el primer vano; los demás, a 1,2 %) y desplazamientos a 12 % (143,6 in contra 145,8 en el primero).
- Tramo desigual de tres vanos, con giro en planta, desnivel, viento y hielo en un vano: equilibrio de cada grapa a mano a 1e-3 N, y cada cadena en la dirección de su fuerza a 3e-5.
- Tramo de cuatro vanos: en el tiempo del tendido, tensión a 1 N y cadenas verticales a 1e-5 rad; con cadenas de 60 m, todos los vanos a menos de 10 N de la tensión del vano regulador.
- El Newton del motor y el de este crate dan lo mismo en un mástil atirantado, 1e-9 m.

**Erratas de las fuentes.** El informe de la NASA dice que la celosía de cuatro barras lleva 10 000 lb; con sus datos la carga límite es 0,19·4EA(h/L)³ ≈ 55 kip, que es su factor 0,56 por 100 000 lb. En la de 16 barras cita 10⁶ y 10⁵ lb; los factores corresponden a 10⁶. El conductor roto del USBR usa el peso de un vano entero sobre la cadena vecina a la rotura en su método aproximado; por eso se compara con el exacto, cuyos vanos (de 900 a 1040 ft, orden dudoso en el texto extraído) se sustituyen por los iguales de 970 ft.

## 9. Límites

- Sin flexión del cable ni pandeo de la barra entre nudos. Material elástico lineal: no hay plastificación.
- La carga va por longitud sin tensar. La del viento sobre la longitud estirada difiere en la deformación.
- El conductor es un solo material. Separar alma y aluminio, con su punto de cambio de pendiente, exige curvas del fabricante; la fluencia entra como alargamiento que da quien llama.
- El control de carga no avisa por sí mismo de que ha saltado. `passes_critical` lo comprueba después, siguiendo el arco desde el punto anterior con pasos de un octavo de la distancia entre los dos.
- Dos autovalores que cruzan cero en sentidos opuestos dentro de un paso no se ven. Con pasos largos se puede pasar a otro camino cercano.
- Sin dinámica: ni salto, ni galope, ni rotura brusca del conductor. Sin deslizamiento por poleas o grapas.
- Los soportes de una línea son rígidos en `Section`; con torres flexibles se usa `Network` o los elementos.

## 10. Conexión con la API

`cable_network.rs` y `power_lines.rs` leen y comprueban los datos, y los pasan al núcleo; `run/` calcula y escribe. No tienen mecánica propia. Para ellos se añadió al núcleo:

- `Cable::from_force`: longitud para la que la tensión en la mitad tiene un componente dado según la cuerda. Vale con cuerda vertical y sin carga, donde `from_tension` no tiene sentido. Rechaza longitudes de más de diez veces la cuerda: plegado, un cable solo llega a tensiones menores que su propio peso con longitudes absurdas.
- `Catenary::lowest`: el punto donde la parte vertical de la tensión es cero.
- `Section::string_to_limits`: con cada límite, tensión en el vano regulador; gana el que da mayor longitud sin tensar. Un límite en el apoyo se cumple en el peor de los vanos, con la misma tensión horizontal en todos.
- `follow_loads` alterna descenso y correcciones completas (sección 4).
- `passes_critical`: si hay un punto límite o una bifurcación antes del factor siguiente. No contesta si el arco no llega.
- Una red sin nudos libres es válida: cables sueltos entre apoyos.

Un `force` de la entrada es la fuerza en la forma de referencia: la dada, o la que halla `form`. Así, una forma hallada con fuerzas constantes y luego cortada queda en equilibrio con las mismas cargas. El peso no entra en la búsqueda de forma, pero sí en el corte de los cables.

Comprobaciones por la interfaz pública, en `crates/engine-api/tests/cable_network.rs` y `power_lines.rs`: von Mises exacta con los tres controles (carga a 1e-6, límites a 1e-7) y con el salto detectado; bifurcación en `l³ = L z²` y caminos simétricos; cable plegado y barra pretensada con temperatura y asiento, a mano; nudo de densidad de fuerzas a mano, relajación en equilibrio, y casos que no mueven la forma; catenaria elástica nivelada en forma cerrada en tres estados (1e-8 m en la cuerda); peso total y tiro de cada lado en las torres. En kN y m salen los mismos valores.
