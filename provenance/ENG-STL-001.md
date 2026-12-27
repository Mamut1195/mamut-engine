# Bitácora de sala limpia · ENG-STL-001

- Ticket / PR: MAM-1055, mecánica de barras de acero. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `steel` de `engine-design`, y el método `steelMembers` y el bloque `steel_design` de `engine-api` por JSON, TOML, Rust y Python.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de las secciones 2 a 6.
- Código de terceros copiado: ninguno. No se añade ninguna crate, ni externa ni del repositorio.
- Validación: analítica y con ejemplos publicados, en `crates/engine-design/tests/steel_profile.rs`, `steel_buckling.rs`, `steel_strength.rs` y `steel_member.rs`, y `crates/engine-api/tests/steel_members.rs` y `steel_design.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| CISC, *Torsional Section Properties of Steel Shapes* (2002), <http://dir.cisc-icca.ca/files/technical/techdocs/updates/torsionprop.pdf>, leído entero en texto | Definiciones de `J`, `Cw`, centro de cortante y `βx`, y los ejemplos W610x125, C310x31, L203x102x13, WT180x67, WRF1200x244, HSS324x9.5 y HSS203x102x6.4. |
| AISC, *Design Examples* v15.1, <https://www.aisc.org/media/q5fcgxxu/v151_vol-1_design-examples.pdf>, y v16.0, <https://cloud.aisc.org/biggie_bin/first-semester-design-examples-v160_compressed.pdf>, solo extractos | Mecánica de E.2 y E.12 (`Cw`, `J`), WT7x34 (tensiones de pandeo) y E.4 (`K` del ábaco). Ningún coeficiente de resistencia. |
| JRC, *Eurocodes: Background & Applications. Design of Steel Buildings* (2015), <https://orbi.uliege.be/bitstream/2268/194798/1/Eurocodes%20Background&applications%20design%20of%20steel%20buildings.pdf>, solo las páginas del momento crítico | Forma cerrada con tres factores y tres momentos críticos (164,7, 1778,8 y 133,4 kN·m). |
| Glauz, *Generalized Elastic Lateral-Torsional Buckling of Steel Beams*, Engineering Journal 2025, <https://ej.aisc.org/index.php/engj/article/download/1336/1327/1358>, leído en parte | Que `β` vale para cualquier forma y que la solución uniforme es exacta con las mismas ondas en flexión y giro. |

Conocimiento general, no leído en su fuente: Euler, Vlasov, Bredt, Timoshenko y Gere (vigas estrechas 4,013, 16,94 y 28,3, resorte `16π²EI/L³`, coeficientes de placa), bandas finitas de Cheung, el ajuste de El Darwish y Johnston (1965), Ayrton y Perry, Winter, Lawson y las ecuaciones de los pórticos. Cada uno se comprobó como dice la sección 7.

## 1. Problema

Se necesitan las propiedades, el pandeo elástico y la resistencia de barras de acero de pared delgada, sin nombrar una norma ni llevar sus coeficientes.

`section::Shape` no sirvió como base: su recorte y sus lados son privados, y aquí cada región tiene su propia tensión de fluencia. Se reutiliza el tipo `section::Properties`, con su convenio de ejes principales, y `member::Piece` para los diagramas.

## 2. Perfiles

Un perfil son regiones macizas (chapas y acuerdos) y una línea media con espesores.

- Áreas, inercias, módulos y `β`: integrales exactas en las regiones, por el teorema de Green para polinomios homogéneos hasta grado 3.
- Acuerdos: arco de 12 cuerdas con el área exacta. Tubo: 64 lados con el área exacta.
- Alabeo: `w' + r = γ` en la línea media, con energía `½Σt∫γ²ds` mínima. En paredes abiertas γ = 0; en células sale el flujo de Bredt. Un solo sistema lineal vale para perfiles abiertos, cerrados y de varias células. El centro de cortante anula `∫wy` y `∫wz`.
- `Cw = ∫w²t ds`, más `t³/12·∫ρ²ds` de las paredes abiertas: el alabeo en el espesor, único en angulares y tes.
- `J = Σbt³/3 + Bredt − 0,10504·t⁴` por extremo libre, solución de Saint-Venant para un rectángulo largo. En I, T, canal y angular se suma `α·D⁴` por unión.

El ajuste de α se comparó con diferencias finitas de `∇²φ = −2`, extrapoladas de mallas t/16 y t/32, en 60 uniones: hasta un acuerdo de un espesor de ala el error de `J` es menor que el 2 %, y que el 2,5 % hasta 1,5 espesores. Más allá se toma la proporción comprobada más cercana, o nada. En la esquina, el ala tiene un extremo libre también en la cara exterior; sin restarlo el error era del 3 al 9 %.

### Rectángulo macizo y áreas que se deforman por cortante

Un rectángulo de lados `a ≥ t` no es una pared delgada. Su torsión es la solución de Saint-Venant por separación de variables, deducida aquí: la función de alabeo es `ω = yz − Σ cₙ sen(kₙ z) senh(kₙ y)/cosh(kₙ a/2)`, con `kₙ = nπ/t`, `n` impar, y `cₙ` los coeficientes de la serie de `2z` en el espesor entre `kₙ`: anula la tensión en los cuatro lados. De ella salen `J = a t³/3 · [1 − (192/π⁵)(t/a) Σ th(kₙ a/2)/n⁵]` e `I_ω = ∫ω²dA`, término a término. Se suman 200 términos: el resto queda bajo el redondeo.

Cuando el momento cambia a lo largo de la barra, cada pared recibe un flujo `q` que equilibra el cambio de las tensiones normales. Su energía por unidad de longitud, `∫q²/(2Gt) ds`, se iguala a `V²/(2 G A_s)`, y así `A_s = 1/∫(q₁²/t) ds`, con `q₁` el flujo de una fuerza unidad. En una pared abierta basta el equilibrio. En una celda queda un flujo constante, que se fija con la condición de no girar, `∮q/t ds = 0`; se cumple sola si `q` se toma como el gradiente de un potencial en los nudos de la línea media más la solución particular de cada pared, y así un solo sistema resuelve cualquier perfil. `q` es de segundo grado en cada pared, y tres puntos de Gauss integran su cuadrado sin error.

La energía es una forma cuadrática de `(Vy, Vz)`: con ella se tiene el área en cualquier dirección, y en un ángulo cuenta el acoplamiento de las dos flexiones. Si todas las paredes están en una línea, la dirección del espesor toma el `5/6` de Jourawski. No entran los radios de acuerdo ni el valor de `area` de una tabla.

El nombre de una inercia es el del eje alrededor del que se flecta: `iy = ∫z²dA`, `iz = ∫y²dA`.

## 3. Pandeo de la barra

Desplazamientos `u`, `v` y giro `φ` del centro de cortante, en ejes principales. Con `m_u = ∫uσ`, `m_v = ∫vσ`, tracción positiva:

```text
2U = ∫ [EI₁u''² + EI₂v''² + ECwφ''² + GJφ'²]
   + ∫ [N(u'² + v'²) − 2N·u₀·v'φ' + 2N·v₀·u'φ' − 2m_u·φv'' + 2m_v·φu''
        + (N·r₀² + m_u·β_u + m_v·β_v)φ'² + (q_u·a_u + q_v·a_v)φ²]
```

`a` es la distancia del centro de cortante al punto de la carga. Las cargas salen de los diagramas: `q = −m''` y, en cada quiebro, una puntual. Así no pueden contradecirse.

- Forma cerrada en compresión: raíz menor del cúbico. Con longitudes distintas toma las tres ondas iguales, del lado seguro.
- Forma cerrada en flexión: cuadrática, con los factores de quien llama.
- Caso general (`ThinBar`): cúbicas de Hermite en 32 partes o más, con apoyos rígidos o elásticos en cualquier punto de la sección. La malla se afina junto a cada apoyo hasta el alcance del alabeo, `√(ECw/GJ)`. Sin eso, un voladizo estrecho salía un 0,7 % alto.

El factor menor se busca contando los pivotes negativos de `K − λS`, así que no se salta ninguno, y se afina con iteración inversa. `engine-linalg` ya resuelve un problema parecido, pero `engine-design` no depende de él y el encargo solo permite tocar `src/lib.rs`.

## 4. Placas y bandas

`PlateField`: senos a lo largo y 16 bandas cúbicas a lo ancho, con compresión lineal, cortante y bordes libres, apoyados, empotrados o elásticos. Larga (una onda y su cuadratura) o de longitud finita (varios armónicos, que el cortante acopla).

`strip_buckling`: el perfil entero, con membrana lineal y flexión cúbica en cada banda. El trabajo de la compresión cuenta los desplazamientos transversales y no el longitudinal, como en la teoría de barras. `fold_motion` dice cuánto se mueven los pliegues: casi cero en el pandeo local. Las tensiones se calculan con la sección de las bandas, para que sumen las fuerzas pedidas.

## 5. Plastificación

La función soporte `D(e) = Σf_y∫|ε|dA` es exacta por integración a cada lado del eje neutro. El factor de carga es el mínimo de `D` en los planos con `e·f = 1`: un problema convexo que se resuelve con dos búsquedas de raíz monótonas, sin casos perdidos en secciones asimétricas.

Cortante: tensión uniforme en cada chapa, en equilibrio con `Vy`, `Vz` y sin torsión, con el menor máximo (Lawson). Torsión: flujo de Bredt en células, o montón de arena en perfiles abiertos. Von Mises deja `f_y√(1 − (τ/τ_y)²)` en cada chapa.

## 6. Resistencia y longitud efectiva

- `member_strength`: `λ = √(fluencia/crítica)`, curva y tres factores (fluencia, rigidez y resultado). Vale para compresión, flexión y cortante.
- `effective_section`: el ancho perdido mueve el eje neutro, así que se repite con pasos que se acortan si oscila.
- `Compactness`, `Interaction` y `amplification`: límites, exponentes y coeficientes de quien llama.
- `ColumnEnds`: funciones de estabilidad y signo de la rigidez de los nudos. Por debajo de `kL = 2π` ninguna barra pandea sola, así que el primer signo negativo es la carga menor. Rigideces de cero a infinito, y desplome libre, impedido o con resorte.

### Comparación de una barra

`Rules` reúne lo que una norma añade: curvas, límites de esbeltez, factores e interacción. `SectionStrength` es lo que no depende de las longitudes; con las cargas críticas de un tramo (`Critical`) da sus resistencias y las compara.

- Esbeltez de una pared sin unidades: `b/t·√(f_y/E)`, y `D/t·f_y/E` en tubos. En flexión el límite depende de la razón ψ de tensiones de sus extremos, con rectas entre los puntos dados.
- Pandeo lateral, dos formas: una curva de `√(M/M_cr)`, o una recta en la longitud entre arriostramientos. En la segunda, la longitud equivalente de un `M_cr` cualquiera es la que da ese momento con flexión uniforme, por bisección; así también vale con apoyos reales.
- Compresión con giro: si la raíz del cúbico está por debajo de los tres modos aislados, va con la curva de giro. Con apoyos, cada modo aislado se obtiene haciendo 10⁴ veces más rígidos los otros movimientos.
- Interacción de un tramo: el pandeo depende de todo el tramo, así que en un caso se suman las mayores razones aunque estén en puntos distintos. Con varias filas concurrentes por punto, como en un espectro, a cada fila se le suma lo que al mayor de su punto le falta para el mayor del tramo: `r_fila + (máx_tramo − máx_punto)`. Con una fila por punto es el máximo del tramo; con varias, las filas no se mezclan.
- Amplificación: `C/(1 − N/N_cr)`, al menos 1. Si `N` alcanza `N_cr`, el uso es al menos `N/N_cr` más los momentos.
- Sección eficaz en compresión: `N` por lo que se mueve el centroide se suma al momento.
- Sección bajo sus seis fuerzas: superficie plástica exacta. La suma de razones de cada fuerza sola es una cota superior, porque la superficie es convexa; se resuelve por orden de cota y se para cuando ninguna puede superar la peor. Si las paredes no permiten plastificar, `hypot(ΣN, M; ΣV, T)` con las resistencias de la sección, del lado seguro.

## 7. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| `Cw` de cinco perfiles y dos armados | CISC y AISC | 1 % o menos, con sus cifras redondeadas |
| `J` de perfiles abiertos | CISC, que mide a ejes y no descuenta extremos | 4,5 % o menos |
| `J` del armado de AISC E.2 | Diferencias finitas, 5,02 in⁴; el ejemplo suma `bt³/3`, 5,41 | 0,3 % |
| Propiedades de un angular desigual con acuerdo | Malla de puntos de 0,1 mm | 0,3 % o menos |
| Dos células desiguales | Bredt a mano | 1e-9 |
| Compresión y momento uniforme, 400 perfiles al azar | Formas cerradas contra `ThinBar` | 1,3e-6 o menos |
| Voladizo y viga estrechos, altura de la carga | Timoshenko | 0,2 % |
| Columna sujeta a lo largo de un ala | Timoshenko | 0,2 % |
| Axil y dos momentos sin simetría | `ThinBar` contra bandas finitas | 0,5 % |
| Momentos críticos del JRC | Factores redondeados del ejemplo | 1,5 % |
| WT7x34 | 30,0, 16,2, 165 y 29,5 ksi | 0,6 % |
| Placas con gradiente y bordes distintos | Ecuación diferencial integrada desde un borde | 1e-4 |
| Placas con cortante | 5,34, 8,98 y 9,34 | 0,3 % |
| Rectángulo y tubo plásticos | `1 − n²`, `m₁ + ¾m₂²` y `cos(πn/2)` | 1e-9 y 0,2 % |
| Superficie plástica de un angular, 96 ejes neutros | Suma de fibras | 0,3 % |
| Factor K | Ecuaciones trascendentales de los dos pórticos | 1e-7 |
| Dos normas inventadas en una barra: curvas, recta lateral, amplificación e interacción | Cuentas a mano | 1e-6 |
| Peor punto de la superficie plástica por cotas | Probar todos los puntos | 1e-9 |
| Cargas críticas con horquillas, en I y canal | Formas cerradas | 0,2 % |
| Tubo comprimido y flectado por `steelMembers` | Cuentas a mano con sus diámetros | 0,5 % |
| `steel_design` | `steelMembers` con las fuerzas de sus estaciones | Exacto con longitudes; 0,2 % con apoyos, con la parábola en tramos cortos |
| Interacción con espectro | Suma a mano sobre las filas concurrentes | 1e-9 |
| Flexión débil de un I con el alma esbelta | `f_y·W_pl` en ambos signos: el redondeo no comprime el alma | 1e-9 |
| Áreas de cortante de I, tubo, cajón desigual y ángulo | Integral a mano o sumada a lo largo del recorrido | 1e-9; ángulo y tubo, 0,2 % |
| `J` del rectángulo macizo, de 1:1 a 10:1 | Coeficientes de cuatro cifras de las tablas habituales | 0,04 % |
| `I_ω` del rectángulo macizo, 1:1 y 2:1 | Diferencias finitas de la ecuación de Saint-Venant | 0,1 % |
| Perfil elegido | Cada perfil más ligero, por separado, no resiste | Exacto |

En el WRF1200x244 el CISC da `βx` = 763 mm con una fórmula aproximada y `Ix` = 7240·10⁶ mm⁴; a mano, con sus dimensiones, la integral da 792 mm y 7197·10⁶ mm⁴, que son los valores de la prueba. En AISC E.12 el brazo se redondea a 11,3 in; por eso `Cw` difiere un 0,5 %.

Dos normas inventadas pasan por las mismas funciones: una reduce el resultado, con curva exponencial y rectas; otra reduce la fluencia y la rigidez, con curva de Perry y suma de potencias.

La exploración se borró: 400 perfiles al azar de seis formas, con diagramas y apoyos variados, 1600 secciones eficaces, y 120 de ellos con hasta 20 combinaciones de seis fuerzas cada uno. Encontró tres fallos, corregidos: la búsqueda con cortante recalculaba el campo y podía no acotar, la sección eficaz no convergía en casos extremos, y el ruido de las ondas muy largas en alas libres.

## 8. Límites

- La interacción no cuenta cortante ni torsión: los cuenta la comprobación de la sección, si las reglas la piden.
- Cada norma mide las paredes a su manera; el motor usa el ancho plano y `wall_widths` lo cambia.
- La condición de interacción usa la menor de las compresiones resistentes, no una por eje: del lado seguro.
- El perfil elegido no cambia la rigidez del modelo: hay que repetir el análisis.
- Con espectro y apoyos reales, el momento se toma uniforme, del lado seguro: sus extremos no son un diagrama. Un voladizo pide entonces longitudes.
- `strip_buckling` y `ColumnEnds` siguen solo en Rust.

- Barras rectas, elásticas y de sección constante. No hay alas inclinadas ni variables. La flexión previa al pandeo no cuenta.
- `ThinBar` no admite un momento en un extremo libre de girar: su efecto depende de cómo se aplica.
- Chapas en contacto cara con cara: se dan como una más gruesa. `J` de armados y plegados no suma las uniones, del lado seguro; se puede sustituir por el de una tabla.
- El bimomento no está en la superficie plástica. Con cortante el resultado no es el óptimo, y la tensión uniforme no se anula en los bordes libres, como en las áreas de cortante habituales.
- Las bandas tienen extremos simplemente apoyados. No se separan los modos: `fold_motion` orienta.
- Una placa con cortante y más de diez anchos se trata como larga. No hay cargas concentradas en el borde ni campo de tracciones.
- El coeficiente de una pared en la sección eficaz supone bordes apoyados, salvo que quien llama dé otro.
