# Especificación normativa de mamut-toml/1

- Ticket: MAM-939 (T1).
- Fecha: 2026-10-31 (America/Guayaquil).
- Estado: decisión documental; implementación y verificación funcional posteriores.
- Decisión arquitectónica: [ADR-006](../adr/ADR-006-mamut-toml.md).
- Procedencia: [ENG-TOML-001](../../provenance/ENG-TOML-001.md).

## 1. Alcance y autoridad

Las palabras DEBE, NO DEBE y PUEDE expresan requisitos, prohibiciones y
opciones del formato. Este documento define una representación TOML legible
de [engine-input/1](../../crates/engine-api/schemas/engine-input-1.json).
La sintaxis de referencia es TOML 1.1.0. Las decisiones vigentes de Jonathan
para MAM-939 prevalecen sobre el plan de entrada TOML, revisiones v4, v4.1,
v4.2 y v4.3. El resumen de tickets se considera desactualizado en alias,
salidas y tratamiento de identificadores equivalentes.

La conversión está en `engine-toml`, que usan la CLI y Python, y ocurre antes de
engine-api. El alcance de MAM-939 NO DEBE modificar engine-api, engine-wasm,
engine-input/1 ni results/1. La Opción 0 conserva cli-error/1 y
cli-describe/1: en este último, inputs.format sigue siendo const "json".
No se añaden campos ni códigos de error del CLI.
`cases[].temperature_loads` entró después, en engine-input/1, con el ticket
de temperatura uniforme de la cercha. Este mapeo lo traduce. results/1 no
cambia. Esta especificación no declara que el CLI actual implemente TOML.

La dependencia prevista es toml =1.1.8+spec-1.1.0, con
default-features=false y std, serde, parse, display; sin unbounded.
Se incorporó en engine-cli con MAM-938 y ahora está solo en engine-toml. Jonathan edita Cargo;
esta entrega documental no cambia dependencias.

El versionado de mamut-toml se rige por MAM-990. Los asuntos de la sección 10
permanecen sin resolver; este documento no los convierte en decisiones.

### Decisiones del consejo · ronda 2

Cada fila queda registrada como **decidido por el consejo (delegación de Jonathan), 2026-10-31, pendiente de revisión de Jonathan**.
Estos puntos salen del registro DESCONOCIDO; se conservan los identificadores
de los demás puntos abiertos.

| Punto cerrado | Decisión |
| --- | --- |
| (b), U2 | Recuento: 32 códigos en total, 14 ENG-E, 9 CLI-E y 9 API (4 API-E, 4 API-W, 1 API-I); 27 son `*-E-*`. Comprobado en error-codes/1 (docs/contracts/error-codes-1.json) en la base actual 4fcde46d45ccff13c2a89f23123720d361d9fe96, con el mismo resultado. |
| (a), U1 | NaN/±inf y demás números no finitos → en `run`, ENG-E-0008, salida 2, como en JSON; en `validate`, diagnóstico ENG-E-0009 en validate-report/1, salida 2, como en JSON (engine-cli, lib.rs, validate_input). Datetime/fechas y horas TOML → CLI-E-VALIDATION, salida 2. |
| (d), U4 | vendor/ existe hoy; vendor-crates/ es futuro. No se crea ni se cambia ninguno en esta entrega. |
| (f), U6 | MAM-993 usa [ADR-005](../adr/ADR-005-alias-name-idmap.md); este documento arquitectónico es ADR-006. No hay choque. |

### Decisiones del consejo · ronda 3

Atribución de la decisión: **Decisión del consejo (delegada por Jonathan, relatada por J0, 2026-10-31), pendiente de revisión de Jonathan**.

| Punto | Decisión |
| --- | --- |
| U3 | Dos clases de hash distintas: {4, 4.0, 4e0} y {0, 0.0, -0.0}. Las representaciones de cada clase comparten hash; las dos clases tienen hashes distintos. |

U3 sale del registro de puntos abiertos.

### Decisión de Jonathan · U8

Atribución: **decisión de Jonathan del 2026-10-31, relayada por J0, opción A**.

| Punto | Decisión |
| --- | --- |
| U8 | En TOML, un archivo de entrada que falta, un error de lectura, UTF-8 inválido o un tamaño excedido producen CLI-E-DOCUMENT, salida 2, invalid_input, igual que el código actual y JSON. CLI-E-INTERNAL, salida 70, internal, queda solo para error de E/S interna o de salida (por ejemplo, fallo al escribir la salida) y fallo interno. |

U8 sale del registro de puntos abiertos. No hay cambio de código: la regla
coincide con el comportamiento actual de main para JSON.

## 2. Documento e identidades

La raíz DEBE contener format = "mamut-toml/1" y units = "SI".
El emisor DEBE escribirlos primero, en ese orden; el lector no exige orden
textual de claves. Una versión de formato no soportada se rechaza.
El bloque [engine] está prohibido: no existe vía para introducir JSON crudo.
Tampoco se aceptan schema, model, axes ni analyses como claves de la raíz.

La conversión deriva schema = "engine-input/1", model.axes = "Z-up" y
analyses = [analysis]. [analysis] es único y su method es obligatorio.
Las opciones de cada método se anidan en analysis.options del JSON,
excepto linearStatic, que solo contiene method. [options] de la raíz es
distinto de esas opciones de análisis.

Las colecciones omitidas se convierten en colecciones vacías: nodes,
members, sections, laws, supports, masses, cases y combinations satisfacen
así los campos obligatorios del JSON. Las extensiones prescribed,
diaphragms, springs, shells, shell_beds, member_beds, shell_materials, shell_sections, isolators, stories, groups y strips también admiten vacío. [options] omitido produce {};
allow_experimental ausente mantiene false. El export DEBE omitir
colecciones vacías. No se inventan propiedades materiales ni opciones
numéricas de análisis.

Todas las referencias son por id o nombre; nunca por posición de array.
En engine-input/1, los ids de nudos, miembros, springs y shells son enteros entre
0 y 4294967295, ambos incluidos. Los ids de apoyos, masas, secciones y
combinaciones, los nombres de leyes y los nombres de casos son strings.
Para alias de texto de nudos, barras y resortes, U5 está cerrado en
[V1.md](../V1.md), sección 13. `name` es un string opcional de hasta 256
bytes UTF-8 en `[[nodes]]`, `[[members]]` y `[[springs]]`. El `id` entero
sigue siendo obligatorio y el convertidor no asigna uno. El mismo `name`
puede repetirse entre esas tres colecciones. Dentro de una colección, un
`name` o un `id` repetido es CLI-E-VALIDATION. El nombre no se copia al
JSON del motor. Al exportar, el convertidor escribe `name` solo para los
ids presentes en un documento `idmap/1` que acompaña al modelo. Ese
documento es JSON y exige `format`, `nodes`, `members` y `springs`; cada
entrada tiene `name` e `id`. No se publica un esquema de `idmap/1` y no
se acepta `input_sha256`: esos puntos siguen abiertos en
[ADR-005](../adr/ADR-005-alias-name-idmap.md) y este texto no los cierra.

Los identificadores textuales admiten "" y tienen un máximo de 256 bytes
UTF-8, también al exportar. La longitud se mide antes de cualquier
truncado para diagnósticos. Superar el límite produce error sin eco.
No hay normalización NFC/NFD; las identidades se comparan por bytes.
Los ámbitos son los del esquema; springs y shells comparten el de members.
shells no admite `name`: `idmap/1` no la incluye.

Los GDL son Ux, Uy, Uz, Rx, Ry, Rz, con esas mayúsculas. Las cargas
Fx, Fy, Fz, Mx, My, Mz corresponden respectivamente a esos seis GDL.
Las unidades son SI: m, kg, s, N, Pa, rad y momentos N·m.
Los campos geotécnicos conservan los sufijos del esquema, incluidos _m,
_kn_m3, _kpa, _s, _m2_s, _per_kpa y _m_s; no se renombran ni se
convierten implícitamente a otra unidad.

## 3. Mapeo completo del esquema

D significa forma directa en su nivel: estructura y claves conservadas.
R significa derivación, renombre, aplanado o valor por defecto. La raíz,
descrita en la sección 2, no es una definición de $defs y no se cuenta.
La tabla contiene exactamente las 41 definiciones del esquema con forma
propia: 20 D y 21 R. Queda fuera `vector3`, un tipo auxiliar. Los hijos siguen su propio mapeo aunque el contenedor sea D.

| Definición de $defs | Forma TOML | Clase | Renombres, derivaciones, valores por defecto y rechazos |
| --- | --- | --- | --- |
| id | id o referencia entera | D | Entero 0..4294967295. No se convierte un float en identidad. |
| dof | string de GDL | D | Solo Ux, Uy, Uz, Rx, Ry, Rz. |
| method | analysis.method | D | Ocho valores literales del esquema; no se traducen. |
| model | Hijos en la raíz | R | Se reconstruye model; axes se deriva como Z-up. Sin tabla model ni axes escrito. Colecciones omitidas: vacías. |
| node | [[nodes]] | R | id, x, y; name opcional y fuera del JSON. coordinates = [x,y,z], z = 0 si falta. dim y dofs locales prevalecen sobre [defaults]; ambos deben quedar definidos. D2 exige z = 0. |
| member | [[members]] | R | id obligatorio; name opcional y fuera del JSON. from y to forman nodes = [from,to]; section y law son referencias textuales. element, orientation, release_i, release_j, winkler, spring_i, spring_j, offset_i, offset_j y load_point se conservan. element ausente deja al motor sus valores frame2d.euler_elastic o frame3d.euler_elastic según dimensión. |
| parameter | Clave numérica en sección o ley | R | Cada par clave = valor forma {name,value}; no hay lista TOML de parámetros ni sobrescritura de duplicados. Reservas P1 en leyes. |
| section | `[sections.<nombre>]` | R | El nombre de tabla forma id; sus entradas numéricas forman properties, incluso si la tabla está vacía. La tabla profile se conserva. |
| law | `[laws.<nombre>]` | R | El nombre forma name; las entradas numéricas forman parameters. kind, points y mode son metadatos conservados y están prohibidos como nombres de parámetro (P1). Sin kind se conserva la semántica histórica del motor. |
| support | [[supports]] | R | node y exactamente uno de restrained o type. id omitido: `N<nodo>`. type se expande según la dimensión del nudo; no se añaden tipos (P2). Colisión con id escrito: error sin eco. |
| dofValue | Clave de componente = número | R | Forma {dof,value}; emisión en orden Ux,Uy,Uz,Rx,Ry,Rz. Sin GDL repetidos. |
| mass | [[masses]] | R | id, node y claves Ux..Rz forman values; componentes ausentes se omiten, sin masa implícita. |
| load | [[cases.loads]] | R | node y claves Fx..Mz forman values con GDL Ux..Rz; componentes ausentes se omiten, sin rellenarlas con cero. |
| uniformLoad | [[cases.member_loads]] | R | member se conserva. force_per_length y moment_per_length son vectores de tres números; vector omitido se reconstruye como [0,0,0]. El export omite vectores completamente nulos. |
| trapezoidal_load | [[cases.member_trapezoidal_loads]] | D | member, start y end obligatorios; start y end son x/L, 0 ≤ start < end ≤ 1. force_per_length_start y force_per_length_end son vectores de tres números; vector omitido: [0,0,0]. El export omite vectores nulos. |
| point_load | [[cases.member_point_loads]] | D | member y position obligatorios; position es x/L, 0 < position < 1. force y moment son vectores de tres números; vector omitido: [0,0,0]. El export omite vectores nulos. |
| uniform_temperature | [[cases.temperature_loads]] | D | member, alpha_per_kelvin y delta_t_kelvin son obligatorios y se conservan. gradient_y_kelvin_per_m y gradient_z_kelvin_per_m son opcionales y se conservan si están escritos. Un mismo member repetido en el caso es error. El export omite el array vacío. |
| surface_load | [[cases.surface_loads]] | D | shell y force_per_area obligatorios; vector de tres números en N/m² y ejes globales. |
| pressure_load | [[cases.pressure_loads]] | D | shells y level obligatorios; unit_weight y pressure opcionales, cero si faltan, y se conservan si están escritos. |
| area_load | [[cases.area_loads]] | D | nodes, de 3 a 64 esquinas en orden, y force_per_area obligatorios; span opcional, vector de tres números. |
| seismic_load | [cases.seismic_load] | D | direction y exponent obligatorios; coefficient, base_shear, eccentricity, base y torsion_amplification opcionales, conservados si están escritos. weight es [[cases.seismic_load.weight]], con case y factor; el caso puede declararse después. |
| case | [[cases]] | D | name, seismic_load opcional, self_weight opcional, vector de tres números en m/s², y colecciones de cargas; loads omitido produce []; member_loads, member_trapezoidal_loads, member_point_loads, temperature_loads, surface_loads, pressure_loads y area_loads conservan su carácter opcional y admiten vacío. Orden del documento conservado dentro de cada colección. El export escribe self_weight, seismic_load y loads, luego member_loads, member_trapezoidal_loads, member_point_loads, temperature_loads, surface_loads, pressure_loads y area_loads, y prescribed, opcional, con los campos de la raíz. |
| combination | `[combinations.<id>]` | R | Nombre de tabla → id; cada clave de caso y factor → terms. Sin casos inexistentes ni términos repetidos. |
| term | Clave de caso = factor; tablas gravity/lateral/reference | R | En combinación, forma corta → {case,factor}. En pDelta y en buckling.linear se conserva explícitamente {case,factor}. No se inventa factor. |
| prescribed | [[prescribed]] | D | node, dof, value obligatorios; sin valor por defecto. |
| diaphragm | [[diaphragms]] | D | master, slaves obligatorios; identidades de nudos, sin renumeración por posición. |
| story | [[stories]] | D | id, bottom, top obligatorios; alturas en m, Z en D3 e Y en D2. id único. |
| group | [[groups]] | D | id obligatorio y al menos una barra, resorte o lámina en members y shells, que conservan su orden. along opcional, vector horizontal. id único. |
| strip | [[strips]] | D | id, from y to obligatorios; al menos una barra, resorte o lámina en members y shells. orientation, vector, y positions, lista creciente de 0 a 1, opcionales. id único. |
| spring | [[springs]] | D | Mismas claves del esquema, más name opcional y fuera del JSON. id, nodes, kind, dof obligatorios; condiciones de k/law y direction/rotation en sección 4. |
| shell_bed | [[shell_beds]] | D | id, shells y modulus obligatorios; friction, shear_stiffness, beyond, toward y compression_only opcionales. Los nudos con otro módulo van en [[shell_beds.node_moduli]]. |
| member_bed | [[member_beds]] | D | id y members obligatorios; width, toward, stations y compression_only opcionales. Barras con winkler. |
| node_modulus | [[shell_beds.node_moduli]] | D | node y modulus obligatorios. |
| shell | [[shells]] | D | id y nodes obligatorios, con thickness y law o con section; axis opcional. Tres o cuatro nudos distintos y espesor > 0. |
| shell_material | [[shell_materials]] | D | id y modulus obligatorios. |
| shell_section | [[shell_sections]] | D | id y uno de layers, ribbed, stiffness o reinforced. bottom opcional, solo con layers. |
| shell_layer | [[shell_sections.layers]], y slab en [shell_sections.ribbed] | D | material y thickness obligatorios; angle opcional. |
| shell_ribbed, shell_ribs, shell_deck | [shell_sections.ribbed] | D | slab obligatorio; ribs_x, ribs_y, deck, middle y ribs_above opcionales. |
| shell_stiffness | [shell_sections.stiffness] | D | thickness, membrane, bending y shear obligatorios. |
| shell_reinforced, shell_bars | [shell_sections.reinforced] | R | Mismos campos que en JSON; el hormigón va en concrete y cada capa de barras en [[shell_sections.reinforced.bars]]. |
| shell_temperature | [[cases.shell_temperatures]] | D | shells y delta_t_kelvin obligatorios; alpha_per_kelvin, sin section. |
| varying_load | [[cases.varying_loads]] | D | shell y uno de force_per_area o pressure, con un valor por nudo. |
| edge_load | [[cases.edge_loads]] | D | shell, nodes y force_per_length obligatorios. |
| winkler | winkler en [[members]] | D | Exactamente {k} para D2 o {ky,kz} para D3, valores ≥ 0. Sin mezclar ramas; conserva restricciones del motor sobre liberaciones. |
| analysis | [analysis] | R | analyses, de longitud uno, se representa por una tabla. method selecciona rama; options se aplana. Opciones de otra rama: error. |
| massSource | [analysis.mass_source] | D | method, case, factor, direction, gravity obligatorios; additional_cases opcional, en [[analysis.mass_source.additional_cases]] con case y factor. Opcional solo en modal, responseSpectrum, timeHistory, harmonic, randomVibration, movingLoads y footfall. Sin suma implícita con masas nodales. |
| pDeltaOptions | [analysis] y tablas gravity/lateral | R | Se aplana options; seis campos obligatorios, sin tolerancias ni escalas por defecto; member_parts opcional: 1, 2, 4 u 8. |
| modalOptions | [analysis] | R | Se aplana options; mode_count, mass_kind, directions obligatorios. directions es array de vectores, no de tablas espectrales. |
| spectrumTable | [[analysis.directions.spectra]] | D | pairs, units, damping, interpolation, extrapolation obligatorios. Espectros bajo su dirección; no existe analysis.spectra global. |
| spectrumDirection | [[analysis.directions]] | D | direction y spectra obligatorios; spectra tiene al menos una tabla. residual_acceleration, minimum_base_shear y eccentricity opcionales, no negativos; torsion_amplification opcional. |
| torsion_amplification | Tabla en línea en [cases.seismic_load] y [[analysis.directions]] | R | limit y maximum obligatorios. |
| spectrumOptions | [analysis] | R | Se aplana options; seis campos obligatorios; combinations y mass_source opcionales. Conserva orden de direcciones y espectros. |
| spectrum_combination | [[analysis.combinations]] | D | id, spectrum_factor y static_loads obligatorios. static_loads, en [[analysis.combinations.static_loads]] con case y factor, tiene al menos uno. No son las [[combinations]] del modelo. |
| newton_options | [analysis], nonlinearStatic | R | Se aplana options; cinco campos obligatorios; criterios adicionales conservan sus escalas positivas. Sin combinaciones ni diafragmas. |
| hinges[] | [[hinges]] | R | Mismos campos que en JSON; la capacidad va en [[hinges.capacity]]. La barra las nombra con hinge_i y hinge_j. |
| isolators[] | [[isolators]] | R | Mismos campos que en JSON. |
| rigid_links[] | [[rigid_links]] | R | Mismos campos que en JSON. |
| base_springs[] | [[base_springs]] | R | Mismos campos que en JSON; id es el del primero de sus seis resortes. |
| edge_moments[] | [[edge_moments]] | R | Mismos campos que en JSON. |
| struts[] | [[struts]] | R | Mismos campos que en JSON: id y members, con dos barras. |
| fibers | [[sections.<nombre>.patches]], [[...polygons]], [[...circles]] y [[...bars]] | R | Las listas forman fibers, con crushing_length, torsion y density en [sections.<nombre>]. La barra que la usa lleva element = "frame2d.fiber" o "frame3d.fiber" y law = "". |
| pushover_options | [analysis], pushover | R | Se aplana options; siete campos obligatorios y uno de lateral, [[analysis.lateral_cases]] o [analysis.lateral_pattern]. gravity, [[analysis.gravity]], puede omitirse y produce []. [analysis.performance] y [analysis.mass_source] son optativos. Sin combinaciones. |
| p_delta_combinations_options | [analysis], pDeltaCombinations | R | Se aplana options; tolerance y max_iterations obligatorios y member_parts opcional. |
| time_history_options | [analysis], timeHistory | R | Se aplana options, con los nombres y el anidamiento de JSON: [[analysis.motions]], [[analysis.functions]], [[analysis.forces]], [analysis.initial], [analysis.direct], [analysis.nonlinear] y [[analysis.static_loads]]. |
| harmonic_options | [analysis], harmonic | R | Se aplana options, con los nombres y el anidamiento de JSON: [[analysis.loads]] y, opcionales, [analysis.direct] y [[analysis.static_loads]]. |
| random_vibration_options | [analysis], randomVibration | R | Se aplana options, con los nombres y el anidamiento de JSON: [[analysis.sources]] y [[analysis.correlations]], o [analysis.gusts] con [[analysis.gusts.points]]. |
| moving_loads_options | [analysis], movingLoads | R | Se aplana options, con los nombres y el anidamiento de JSON: [[analysis.trains]], [[analysis.crossings]] y, opcionales, [[analysis.controls]] y dynamic. |
| footfall_options | [analysis], footfall | R | Se aplana options, con los nombres y el anidamiento de JSON: weight, [[analysis.harmonics]] y, opcionales, walk e impulse. |
| raft_options | [analysis], raft | R | Se aplana options, con los nombres y el anidamiento de JSON: shells, [[analysis.layers]] y, opcionales, overburden y friction. |
| staged_options | [analysis], stagedConstruction | R | Se aplana options, con los nombres y el anidamiento de JSON: [[analysis.stages]] y, opcionales, [[analysis.materials]], [[analysis.tendons]], [[analysis.combinations]], steps, member_parts, changes, second_order y shortening. |
| geo_parameter | Tabla en línea {value, provenance} | D | Ambos obligatorios; provenance solo measured, assumed, correlated o range. No se sustituye por número desnudo. |
| soil_layer | [[analysis.layers]], soilProfile | D | thickness_m obligatorio; gamma_kn_m3 y gamma_sat_kn_m3 son geo_parameter, con requisitos físicos adicionales del motor. |
| soil_options | [analysis], soilProfile | R | Se aplana options; layers y depths_m obligatorios. Sin valores geotécnicos implícitos; requisitos adicionales en sección 4. |
| consolidation_layer | [[analysis.layers]], consolidation1d | D | thickness_m y elements obligatorios en el esquema; cv_m2_s, mv_per_kpa, k_m_s, kh_m_s y secondary_ratio conservan geo_parameter y exigencias del motor. |
| consolidation_load | [[analysis.history]] | D | time_s obligatorio en esquema; delta_stress_kpa conserva geo_parameter. Sin incremento de tensión inventado. |
| consolidation_options | [analysis], consolidation1d | R | Se aplana options; layers, drainage, history, output_times_s, theta, max_step_s obligatorios. water_unit_weight_kn_m3 mantiene geo_parameter. drains, lifts, goals y secondary conservan los nombres y el anidamiento de JSON: [[analysis.lifts]] y [[analysis.goals]] llevan encabezado, y drains y secondary van en línea. |
| concrete_sections_options | [analysis], concreteSections | R | Se aplana options; sections, trusses o ambas; con solo trusses no hacen falta concretes. Lo demás conserva los nombres y el anidamiento de JSON: las listas de tablas llevan encabezado, como [[analysis.sections.strength.demands]], y las tablas sin listas van en línea. |
| retaining_walls | [analysis], retainingWalls | R | Se aplana options; cases obligatorio, y walls, propped_walls o ambas. Los campos de retaining_walls, con los nombres y el anidamiento de JSON: [[analysis.walls]], [[analysis.propped_walls]], [[analysis.cases]] y, opcionales, [[analysis.soils]], [analysis.resistance_factors] y [analysis.concrete_design]. |
| footings_options | [analysis], footings | R | Se aplana options; columns, cases y footings obligatorios, con los nombres y el anidamiento de JSON: [[analysis.columns]], [[analysis.cases]] con [[analysis.cases.forces]], [[analysis.footings]] y, opcionales, los demás bloques de foundations y [analysis.concrete_design]. |
| connections | [analysis], connections | R | Se aplana options, con una lista por tipo de pieza y al menos una pieza: [[analysis.groups]], [[analysis.base_plates]], [[analysis.tees]], [[analysis.held_bolts]], [[analysis.end_plates]], [[analysis.tube_faces]], [[analysis.yield_lines]], [[analysis.block_shears]], [[analysis.whitmore_sections]], [[analysis.gussets]], [[analysis.splices]], [[analysis.shear_plates]], [[analysis.double_angles]], [[analysis.panels]], [[analysis.joints]], [[analysis.web_forces]], [[analysis.column_flanges]], [[analysis.sections]], [[analysis.ties]], [[analysis.tube_joints]], [[analysis.beam_hinges]], [[analysis.column_beams]], [[analysis.round_joints]], [[analysis.layouts]] y [[analysis.balances]]. all_limits, opcional, va en [analysis]. Lo que un empalme o una rótula envía a otras piezas va en [[analysis.splices.sends]] y [[analysis.beam_hinges.sends]]. Los campos de connections, con los nombres y el anidamiento de JSON. |
| cable_network | [analysis], cableNetwork | R | Se aplana options; networks obligatorio. Los nombres y el anidamiento de JSON: [[analysis.networks]] con [[analysis.networks.nodes]], [[analysis.networks.members]], [[analysis.networks.loads]], form y [[analysis.networks.cases]]. |
| power_lines | [analysis], powerLines | R | Se aplana options; conductors, weathers y lines obligatorios. Los nombres y el anidamiento de JSON: [[analysis.conductors]], [[analysis.weathers]] y [[analysis.lines]] con [[analysis.lines.towers]], stringing y [[analysis.lines.states]]. |
| tanks | [analysis], tanks | R | Se aplana options; al menos una de walls, cells, flotation y liquids. Los campos de tanks, con los nombres y el anidamiento de JSON: [[analysis.walls]], [[analysis.cells]], [[analysis.flotation]], [[analysis.liquids]] y [[analysis.elevated]]. |
| composite_beams | [analysis], compositeBeams | R | Se aplana options; beams obligatorio. Los campos de composite_beams, con los nombres y el anidamiento de JSON: [[analysis.beams]] con upper y lower, y [[analysis.beams.connectors]], [[analysis.beams.supports]] y [[analysis.beams.loads]]. |
| silos | [analysis], silos | R | Se aplana options; silos obligatorio. Los campos de silos, con los nombres y el anidamiento de JSON: [[analysis.silos]] y [[analysis.silos.states]]. |
| gravity_dams | [analysis], gravityDams | R | Se aplana options; dams obligatorio. Los campos de gravity_dams, con los nombres y el anidamiento de JSON: [[analysis.dams]] con [[analysis.dams.sections]], [[analysis.dams.loadings]] y [[analysis.dams.combinations]]. |
| masonry_options | [analysis], masonry | R | Se aplana options; al menos una lista de muros o edificios. Los campos de masonry_options, con los nombres y el anidamiento de JSON: [[analysis.masonries]], [[analysis.buildings]] con [[analysis.buildings.stories]] y [[analysis.buildings.cases]], las demás listas igual, y [analysis.concrete_design]. |
| steel_members | [analysis], steelMembers | R | Se aplana options; profiles obligatorio. Los campos de steel_members, con los nombres y el anidamiento de JSON: [[analysis.profiles]] y, opcionales, [[analysis.steels]], [[analysis.rules]] y [[analysis.members]] con [[analysis.members.loads]]. |
| slopes_options | [analysis], slopes | R | Se aplana options; slopes, infinite_slopes o las dos, con los nombres y el anidamiento de JSON: [[analysis.soils]], [[analysis.slopes]] con [[analysis.slopes.regions]] y [[analysis.slopes.states]], [[analysis.infinite_slopes]] y [[analysis.records]]. |
| liquefaction_options | [analysis], liquefaction | R | Se aplana options; earthquakes y profiles obligatorios: [[analysis.earthquakes]] y [[analysis.profiles]] con [[analysis.profiles.layers]]. |
| sheet_walls_options | [analysis], sheetWalls | R | Se aplana options; al menos una de [[analysis.walls]], [[analysis.bottoms]], [[analysis.piping]] y [[analysis.anchors]]. Las fases van en [[analysis.walls.staged.stages]]. |
| site_response_options | [analysis], siteResponse | R | Se aplana options; [[analysis.columns]] con [[analysis.columns.layers]] y [[analysis.records]] obligatorios; [[analysis.curves]], opcional. |
| record_spectrum_options | [analysis], recordSpectrum | R | Se aplana options; los registros van en [[analysis.records]]. |
| soil_tests_options | [analysis], soilTests | R | Se aplana options; al menos una de [[analysis.samples]], [[analysis.blow_counts]], [[analysis.cones]], [[analysis.shear_waves]], [[analysis.oedometers]] y [[analysis.shear_strengths]]; [[analysis.grounds]] lleva su [analysis.grounds.profile]. |
| ground_improvement_options | [analysis], groundImprovement | R | Se aplana options; [[analysis.stone_columns]], [[analysis.rigid_inclusions]] o ambas, con sus layers en [[analysis.stone_columns.layers]] y [[analysis.rigid_inclusions.layers]]; bulging y platform son tablas. |
| soil_structure_options | [analysis], soilStructure | R | Se aplana options; [[analysis.foundations]] obligatorio, con sus [[analysis.foundations.structures]]. |
| piles | [analysis], piles | R | Se aplana options; piles, groups o ambas. Los campos de piles, con los nombres y el anidamiento de JSON: [[analysis.soils]], [[analysis.piles]], [[analysis.groups]], [[analysis.group_loads]]. |
| solids | [analysis], solids | R | Se aplana options; mesh obligatorio, y al menos uno de seepage, heat y stress. Los campos de solids, con los nombres y el anidamiento de JSON: [analysis.mesh] con [[analysis.mesh.blocks]] o [[analysis.mesh.cells]] y [[analysis.mesh.places]]; [analysis.seepage] con [[analysis.seepage.flows]]; [analysis.heat] con [[analysis.heat.runs]]; y [analysis.stress] con [[analysis.stress.stages]] y [analysis.concrete_design]. |
| foundations | [foundations] | R | Tabla de la raíz, opcional, junto a un análisis de estructura en el espacio. Los campos de foundations, con los nombres y el anidamiento de JSON: [[foundations.footings]], [foundations.piles] con sus listas o ambos y, opcionales, [[foundations.soils]], [[foundations.straps]], [[foundations.weight_factors]], resistance_factors, [foundations.settlement] con [[foundations.settlement.layers]], [[foundations.base_springs]] y [[foundations.pullouts]]. |
| concrete_design | [concrete_design] | R | Tabla de la raíz, opcional, junto a un análisis de estructura. Los campos de concrete_sections_options y al menos uno de members, walls, trusses, slabs, footings o straps; sin members ni walls, concretes y sections son opcionales; con los nombres y el anidamiento de JSON: [[concrete_design.members]], [[concrete_design.walls]], [[concrete_design.trusses]], [[concrete_design.slabs]], [[concrete_design.footings]], [[concrete_design.straps]] y, opcionales, [[concrete_design.deflections]], [[concrete_design.capacity_shears]], [[concrete_design.joints]] y [[concrete_design.infill_pushes]] con [[concrete_design.infill_pushes.frame]]. |
| steel_design | [steel_design] | R | Tabla de la raíz, opcional, junto a un análisis de estructura. Los campos de steel_design, con los nombres y el anidamiento de JSON: [[steel_design.profiles]], [[steel_design.steels]], [[steel_design.rules]] y [[steel_design.members]], los cuatro obligatorios. |
| connection_design | [connection_design] | R | Tabla de la raíz, opcional, junto a un análisis de estructura; pieces y checks obligatorios: [connection_design.pieces] con las listas de connections, como [[connection_design.pieces.joints]], sin actions, y [[connection_design.checks]]; opcional, [connection_design.iteration]. |
| masonry_design | [masonry_design] | R | Tabla de la raíz, opcional, junto a un análisis de estructura; masonries obligatorio, y walls, struts o ambos, salvo que concrete_design.infill_pushes use sus infills: [[masonry_design.masonries]], [[masonry_design.walls]] con [masonry_design.walls.confinement], [[masonry_design.infills]] sin demands, [[masonry_design.struts]] y [masonry_design.concrete_design]. |
| load_envelope | [[load_envelopes]] | R | Tabla de la raíz, opcional, junto a un análisis de estructura; id y of obligatorios, stations opcional. |
| buckling_options | [analysis], buckling.linear | R | Se aplana options; mode_count y reference obligatorios. reference es {case,factor} de un caso existente. mode_count es entero 0..16384. No se inventa factor. member_parts es opcional. |

Los rechazos adicionales de esta representación incluyen el límite de id,
las reservas P1 y los duplicados que una tabla no puede representar.
La cobertura de las 41 formas no promete exportabilidad de cualquier JSON
válido sin atender a esas restricciones.

## 4. Claves permitidas: ALLOWED

Estas listas son exhaustivas. Se comparan claves literales ya leídas por
TOML, nunca rutas construidas concatenando puntos. Por ejemplo, "a.b" es
una clave y a.b expresa anidación TOML; no son intercambiables.
Una clave desconocida se rechaza. Los nombres dinámicos descritos en la
tabla son la única excepción a las listas cerradas.

En las tablas siguientes, «obligatorias» no implica que las demás claves
puedan tener cualquier tipo. Se conservan los tipos, rangos, cardinalidades,
enum, const y condiciones del esquema y los controles del motor.
Un array de tres componentes se escribe como [x,y,z]; una matriz de
rotación tiene tres filas de tres números.

### 4.1. Raíz, modelo y cargas

| Tabla o ubicación | ALLOWED | Obligatorias y condiciones |
| --- | --- | --- |
| Raíz | format, units, defaults, nodes, sections, laws, members, supports, masses, springs, shells, shell_beds, member_beds, shell_materials, shell_sections, prescribed, diaphragms, stories, groups, strips, cases, combinations, analysis, foundations, concrete_design, options | format, units, analysis. Las demás colecciones admiten omisión según sección 2. |
| [defaults] | dim, dofs | Ninguna; solo aporta valores a nudos que los omiten. dim: D2 o D3. |
| [[nodes]] | id, name, x, y, z, dim, dofs | id, x, y; name opcional. dim y dofs deben resultar de la tabla o de defaults. z ausente: 0. |
| [sections] | Nombres de sección dinámicos | Cada valor es tabla de sección. "" permitido. |
| `[sections.<nombre>]` | Nombres de propiedades dinámicos | Valores numéricos; forman properties. No existe clave envolvente properties. patches y bars son listas de fibras, crushing_length su longitud de aplastamiento y density su densidad, no propiedades. |
| `[sections.<nombre>.profile]` | kind y las medidas de su forma, como en steel_shape | kind y las de esa forma. |
| `[[sections.<nombre>.patches]]` | law, y, z, strips | Todas. y, z: dos números en orden creciente. strips: entero ≥ 1. |
| `[[sections.<nombre>.bars]]` | law, area, y | Todas. |
| [laws] | Nombres de ley dinámicos | Cada valor es tabla de ley. "" permitido. |
| `[laws.<nombre>]` | kind, points, mode y nombres dinámicos de parámetros numéricos | kind, points y mode nunca son parámetros. No existe subtabla params ni parameters. |
| [[members]] | id, name, from, to, section, law, element, orientation, release_i, release_j, winkler, spring_i, spring_j, offset_i, offset_j, load_point | id, from, to, section, law; name opcional. orientation, offset_i y offset_j: tres números. load_point: dos. spring_i/j: tabla con t, my y mz, todos opcionales. release_i/j: booleano o tres booleanos, según esquema y dimensión. |
| members.winkler | k; o ky, kz | Exactamente una rama: k para D2; ky y kz para D3. Todos ≥ 0. |
| [[supports]] | id, node, restrained, type | node y exactamente una forma de restricción. id autoasignado si falta. |
| [[masses]] | id, node, Ux, Uy, Uz, Rx, Ry, Rz | id, node; values se construye incluso si queda vacío. |
| [[springs]] | id, name, nodes, kind, dof, k, law, direction, rotation | id, nodes, kind, dof; name opcional. Condiciones debajo de la tabla. |
| [[shells]] | id, nodes, thickness, law, section, axis | id, nodes, y thickness y law, o section. axis: tres números. |
| [[shell_materials]] | id, modulus, modulus_across, poisson, shear_modulus, transverse_shear, density, expansion | id, modulus. |
| [[shell_sections]] | id, layers, bottom, ribbed, stiffness, reinforced | id y uno de layers, ribbed, stiffness, reinforced. |
| [[prescribed]] | node, dof, value | Todas. |
| [[diaphragms]] | master, slaves | Todas. |
| [[stories]] | id, bottom, top | Todas. |
| [[groups]] | id, members, shells, along | id; members admite barras y resortes. |
| [[shell_beds]] | id, shells, modulus, node_moduli, friction, shear_stiffness, beyond, toward, compression_only | id, shells, modulus. beyond, con shear_stiffness. |
| [[member_beds]] | id, members, width, toward, stations, compression_only | id, members. toward, solo con width o compression_only. |
| [[shell_beds.node_moduli]] | node, modulus | Todas. |
| [[strips]] | id, members, shells, from, to, orientation, positions | id, from, to; members admite barras y resortes. |
| [[cases]] | name, self_weight, seismic_load, loads, member_loads, member_trapezoidal_loads, member_point_loads, temperature_loads, surface_loads, pressure_loads, area_loads, shell_temperatures, varying_loads, edge_loads, prescribed | name; loads omitido: []. |
| [[cases.prescribed]] | node, dof, value | Todas. Movimiento de ese caso, en m o rad. |
| [[cases.loads]] | node, Fx, Fy, Fz, Mx, My, Mz | node; values se construye con las componentes presentes. |
| [[cases.member_loads]] | member, force_per_length, moment_per_length | member; vectores omitidos: [0,0,0]. |
| [[cases.member_trapezoidal_loads]] | member, start, end, force_per_length_start, force_per_length_end | member, start, end; vectores omitidos: [0,0,0]. |
| [[cases.member_point_loads]] | member, position, force, moment | member, position; vectores omitidos: [0,0,0]. |
| [[cases.temperature_loads]] | member, alpha_per_kelvin, delta_t_kelvin, gradient_y_kelvin_per_m, gradient_z_kelvin_per_m | Las tres primeras. Coeficiente en 1/K e incremento en K. gradient_y_kelvin_per_m y gradient_z_kelvin_per_m, opcionales, en K/m. Un member repetido en el caso es error. |
| [[cases.surface_loads]] | shell, force_per_area | Todas. |
| [combinations] | Ids de combinación dinámicos | Cada valor es tabla. "" permitido. |
| `[combinations.<id>]` | Nombres de caso dinámicos | Cada valor es factor numérico de un caso existente. |
| [options] | allow_experimental | Opcional, booleano; ausente: false. |

Las leyes conservan kind ∈ {elastic, steel.bilinear_kinematic, concrete.parabolic,
multilinear_elastic, elastic.cubic, elastic_plastic}, mode ∈ {both, compression_only,
tension_only} y points con entre 2 y 16384 pares numéricos.
El conversor no añade parámetros para completar una ley.

P2 mantiene solo pin, roller-x, roller-y y el empotramiento, cuyo literal
TOML puede escribirse "\u0066\u0069\u0078\u0065\u0064".
Esta escritura escapada conserva el valor existente. No se incorporan
otros type, incluido roller-z. Las listas exactas de la expansión por
dimensión quedan registradas como U10; restrained permite expresar
explícitamente los GDL. type y restrained juntos son error.

En springs, nodes contiene uno o dos ids; con dos, son nudos distintos.
kind = "spring.linear" exige k ≥ 0 y prohíbe law.
kind = "spring.nonlinear" exige law, prohíbe k y requiere nonlinearStatic, pushover o timeHistory con nonlinear.
direction y rotation son mutuamente excluyentes; direction tiene tres
componentes y rotation es 3×3. La ley se interpreta directamente como
fuerza/desplazamiento o momento/giro, sin transformación material.

### 4.2. [analysis] según method

method es obligatorio en todas las ramas. Ninguna admite una subtabla
options: las opciones del método están aplanadas en esta representación.
El carácter * marca los campos adicionales obligatorios del esquema.
No se permite ninguna clave de otra rama, aunque tenga un valor inocuo.

| method | ALLOWED, incluido method | Obligatorias adicionales |
| --- | --- | --- |
| linearStatic | method | Ninguna. |
| pDelta | method, gravity, lateral, tolerance, max_iterations, displacement_scale, rotation_scale, member_parts | gravity*, lateral*, tolerance*, max_iterations*, displacement_scale*, rotation_scale*. |
| pDeltaCombinations | method, tolerance, max_iterations, member_parts | tolerance*, max_iterations*. |
| modal | method, mode_count, mass_kind, directions, mass_source | mode_count*, mass_kind*, directions*. |
| responseSpectrum | method, mode_count, mass_kind, directions, modal_combination, directional_combination, directional_factors, secondary_factor, combinations, mass_source | mode_count*, mass_kind*, directions*, modal_combination*, directional_combination*, directional_factors*. |
| nonlinearStatic | method, case, load_factors, tolerance, max_iterations, force_scale, displacement_scale, displacement_tolerance, energy_scale, energy_tolerance, second_order | case*, load_factors*, tolerance*, max_iterations*, force_scale*. |
| pushover | method, gravity, lateral, lateral_cases, lateral_pattern, control, targets, step, second_order, tolerance, max_iterations, states, mass_kind, mass_source, performance | control*, targets*, step*, second_order*, tolerance*, max_iterations*. |
| timeHistory | method, mode_count, mass_kind, damping, mode_damping, rayleigh, time_step, steps, motions, functions, forces, initial, direct, nonlinear, history_nodes, history_members, static_loads, mass_source | mass_kind*, time_step*, history_nodes*. |
| harmonic | method, mode_count, mass_kind, damping, mode_damping, rayleigh, loss_factor, frequencies, loads, direct, history_nodes, history_members, static_loads, mass_source | mass_kind*, frequencies*, loads*. |
| randomVibration | method, mode_count, mass_kind, damping, mode_damping, rayleigh, duration, sources, correlations, gusts, acceleration_weight, history_nodes, static_loads, mass_source | mode_count*, mass_kind*, duration*. |
| movingLoads | method, line, direction, spacing, trains, crossings, controls, dynamic, history_nodes, static_loads, mass_source | line*, direction*, spacing*, trains*, crossings*. |
| footfall | method, mode_count, mass_kind, damping, mode_damping, rayleigh, weight, harmonics, paces, walk, impulse, history_nodes, mass_source | mode_count*, mass_kind*, weight*, harmonics*, paces*, history_nodes*. |
| raft | method, shells, layers, overburden, friction | shells*, layers*. |
| stagedConstruction | method, stages, materials, tendons, combinations, steps, member_parts, changes, second_order, shortening | stages*. |
| soilProfile | method, layers, depths_m, groundwater_depth_m, water_unit_weight_kn_m3 | layers*, depths_m*. |
| consolidation1d | method, layers, drainage, history, output_times_s, theta, max_step_s, water_unit_weight_kn_m3, drains, lifts, goals, secondary | layers*, drainage*, history*, output_times_s*, theta*, max_step_s*. |
| concreteSections | method, concretes, steels, sections, trusses | sections o trusses. |
| retainingWalls | method, walls, propped_walls, cases, soils, resistance_factors, concrete_design | cases*. |
| connections | method, all_limits, groups, base_plates, tees, held_bolts, end_plates, tube_faces, yield_lines, block_shears, whitmore_sections, gussets, splices, shear_plates, double_angles, panels, joints, web_forces, column_flanges, sections, ties, tube_joints, beam_hinges, column_beams, round_joints, layouts, balances | Una de las listas, que comprueba el motor. |
| cableNetwork | method, networks | networks*. |
| powerLines | method, conductors, weathers, lines | conductors*, weathers*, lines*. |
| tanks | method, walls, cells, flotation, liquids, elevated | walls, cells, flotation o liquids. |
| compositeBeams | method, beams | beams*. |
| silos | method, silos | silos*. |
| gravityDams | method, dams | dams*. |
| masonry | method, masonries, piers, perforated_walls, buildings, infills, arches, panels, slender_walls, facades, concrete_design | Una lista, sin contar masonries. |
| steelMembers | method, profiles, steels, rules, members | profiles*. |
| slopes | method, soils, slopes, infinite_slopes, records, gravity | slopes o infinite_slopes. |
| liquefaction | method, earthquakes, profiles | earthquakes*, profiles*. |
| sheetWalls | method, walls, bottoms, piping, anchors | una de las cuatro listas. |
| siteResponse | method, curves, columns, records, tolerance, max_iterations, frequencies, histories | columns*, records*. |
| recordSpectrum | method, records, damping, periods | records*, damping*, periods*. |
| soilTests | method, water_unit_weight, grounds, samples, blow_counts, cones, shear_waves, oedometers, shear_strengths | una de las seis listas de ensayos. |
| groundImprovement | method, stone_columns, rigid_inclusions | una de las dos listas. |
| soilStructure | method, foundations | foundations*. |
| piles | method, soils, piles, groups, group_loads, concrete_design | piles o groups. |
| footings | method, columns, cases, footings, straps, soils, weight_factors, resistance_factors, settlement, base_springs, pullouts, piles, concrete_design | columns*, cases*; footings o piles. |
| solids | method, mesh, seepage, heat, stress | mesh*, y uno de los otros tres. |
| buckling.linear | method, mode_count, reference, member_parts | mode_count*, reference*. |

linearStatic, pDelta, modal y responseSpectrum son métodos estables.
pDeltaCombinations, nonlinearStatic, pushover, timeHistory, harmonic, randomVibration, movingLoads, footfall, raft, stagedConstruction, soilProfile, consolidation1d, concreteSections, retainingWalls, connections, cableNetwork, powerLines, tanks, compositeBeams, silos, gravityDams, masonry, steelMembers, slopes, liquefaction, sheetWalls, siteResponse, recordSpectrum, soilTests, groundImprovement, soilStructure, piles, footings, solids y buckling.linear requieren
[options] allow_experimental = true; se conserva el control de engine-api.
buckling.linear sigue Experimental mientras la página de Timoshenko–Gere
siga desconocida y ENG-ANL-006 no tenga firma de J4.

### 4.3. Tablas internas y restricciones de análisis

| Tabla o ubicación | ALLOWED | Obligatorias, tipos y condiciones |
| --- | --- | --- |
| [analysis.gravity], [analysis.lateral], pDelta | case, factor | Ambas en cada tabla. case referencia un caso existente. |
| [[analysis.gravity]], pushover | case, factor | Ambas. lateral es el nombre de un caso, sin factor. |
| analysis.control, pushover | node, y dof o angle | node y una de las otras dos. |
| [analysis.reference], buckling.linear | case, factor | Ambas. case referencia un caso existente. factor es un número finito; no se inventa. |
| [analysis.mass_source], modal, responseSpectrum, timeHistory, harmonic, randomVibration, movingLoads o footfall | method, case, factor, direction, gravity, additional_cases | Todas menos additional_cases. method: masses_from_case, system_case o masses_from_system_case; case existente; factor ≥ 0; direction de tres números; gravity > 0. |
| [[analysis.directions]], responseSpectrum | direction, spectra, residual_acceleration, minimum_base_shear, eccentricity, torsion_amplification | direction y spectra. direction de tres números; spectra con al menos un espectro. |
| [[analysis.combinations]], responseSpectrum | id, spectrum_factor, static_loads | Todas. spectrum_factor ≥ 0; static_loads con al menos un caso existente y su factor. |
| [[analysis.directions.spectra]] | pairs, units, damping, interpolation, extrapolation | Todas. pairs: al menos dos pares numéricos. 0 ≤ damping < 1; interpolation: linear o logLog; extrapolation: error o plateau. |
| [[analysis.layers]], soilProfile | thickness_m, gamma_kn_m3, gamma_sat_kn_m3 | thickness_m > 0 obligatorio en esquema. Los otros dos son geo_parameter. |
| [[analysis.layers]], consolidation1d | thickness_m, cv_m2_s, mv_per_kpa, k_m_s, kh_m_s, secondary_ratio, elements | thickness_m y elements obligatorios en esquema; thickness_m y coeficientes son geo_parameter. elements entero 1..2048. |
| [[analysis.history]], consolidation1d | time_s, delta_stress_kpa | time_s ≥ 0 obligatorio en esquema; delta_stress_kpa es geo_parameter. |
| Cada geo_parameter, también en línea | value, provenance | Ambas. value numérico finito; provenance: measured, assumed, correlated o range. |

No hay tabla interna para directions de modal: es un array no vacío
de vectores de tres números. En modal y responseSpectrum, mode_count es
entero 1..16384 y mass_kind es lumped o consistent. En buckling.linear,
mode_count es entero 0..16384. reference no añade una magnitud física:
es el caso y el factor cuya solución lineal define Kg. mass_source no
autoriza suma implícita de dos fuentes de masa.

En responseSpectrum, modal_combination es srss o cqc;
directional_combination es srss o weightedSum; directional_factors es
array no vacío de números ≥ 0. units de cada espectro es exactamente
periodSecondsAccelerationMetersPerSecondSquared o
frequencyHertzAccelerationMetersPerSecondSquared. No se confunde con
units de la raíz ni se reordena pairs.

En pDelta, 0 < tolerance < 1; max_iterations es entero 1..16384;
displacement_scale y rotation_scale son positivos.
En nonlinearStatic, tolerance y force_scale son positivos,
max_iterations es entero 1..16384 y load_factors contiene entre 1 y
16384 valores absolutos, admitiendo descarga y repeticiones. Cada
criterio displacement_tolerance o energy_tolerance requiere su escala
positiva correspondiente; todos los criterios activos deben cumplirse.
Se mantienen las incompatibilidades del motor con combinaciones y diafragmas.

En soilProfile, layers tiene entre 1 y 16384 entradas; depths_m,
entre 1 y 16384 valores ≥ 0. groundwater_depth_m y
water_unit_weight_kn_m3 son geo_parameter. Aunque el esquema no los
enumera todos en required, el motor exige gamma_kn_m3 en cada capa,
gamma_sat_kn_m3 bajo el nivel freático, groundwater_depth_m y
water_unit_weight_kn_m3 incluso en seco. No se rellenan valores ausentes;
se conserva el diagnóstico de datos incompletos. Profundidad positiva
hacia abajo y tensiones en kPa, con compresión positiva.

En consolidation1d, layers tiene entre 1 y 2048 entradas; history,
entre 2 y 257; output_times_s, entre 1 y 16384 valores ≥ 0;
theta está entre 0 y 1 y max_step_s > 0. drainage es top, bottom
o double. El motor exige water_unit_weight_kn_m3 y al menos dos de cv_m2_s,
mv_per_kpa y k_m_s, con procedencia: el tercero sale de cv = k/(mv·γw) y se
devuelve en derived; con los tres, tienen que cumplir esa relación. history es creciente y empieza en cero; los tiempos
de salida son crecientes, sin extrapolación. Se conservan todos los
presupuestos de elementos, memoria, trabajo y coste del esquema.
En concreteSections, retainingWalls, connections, cableNetwork, powerLines, tanks, compositeBeams, silos, gravityDams, masonry, steelMembers, slopes, liquefaction, sheetWalls, siteResponse, recordSpectrum, soilTests, groundImprovement, soilStructure, piles, footings, solids y los métodos de vibración, el conversor comprueba nombres, tipos y campos obligatorios de cada
tabla. Los campos propios de cada kind, las referencias entre materiales y secciones y los
rangos los comprueba el motor.
Para soilProfile, consolidation1d, concreteSections, retainingWalls, connections, cableNetwork, powerLines, tanks, compositeBeams, silos, gravityDams, masonry, steelMembers, slopes, liquefaction, sheetWalls, siteResponse, recordSpectrum, soilTests, groundImprovement, soilStructure, piles, footings y solids, modelo estructural, casos y
combinaciones deben estar vacíos.

## 5. Controles anteriores a engine-api

El conversor DEBE realizar estos controles sin entregar datos inválidos
al motor:

1. Leer como máximo 64 MiB (67108864 bytes), antes de parsear; el byte
   siguiente excede el límite. El documento debe ser UTF-8.
2. Parsear con TOML 1.1.0 y rechazar claves o tablas duplicadas. No se
   permite la política de conservar la última aparición.
3. Justo tras parsear, comprobar profundidad máxima 64 sobre el árbol,
   antes de mapear o resolver referencias. El límite propio del lector
   es una segunda barrera; unbounded está prohibido.
4. Recorrer el árbol y rechazar datetime/fechas y horas TOML en todas sus
   formas con CLI-E-VALIDATION, salida 2; NaN, +inf, -inf y cualquier otro
   número no finito con ENG-E-0008, salida 2, en `run`, y con ENG-E-0009,
   salida 2, en `validate`, como en JSON. No existe null;
   ni el conversor ni el export lo introducen como sustituto de ausencia.
   Todos los enteros deben estar en ±(2^53−1), es decir,
   entre -9007199254740991 y 9007199254740991.
5. Comprobar format y units obligatorios, las listas ALLOWED literales,
   tipos, ramas, campos obligatorios y reservas P1. No hay normalización
   Unicode ni reinterpretación de claves con punto.
6. Comprobar límite de 256 bytes por id, identidades exactas y referencias:
   from/to, node, member, section, law, case, master/slaves, nodes de
   springs y referencias de términos y mass_source deben existir.
   No se tratan S01 y S1, ni 0 y 00, como ids duplicados.
7. Aplicar valores de defaults, z = 0 y vectores de carga omitidos;
   reconstruir las listas del JSON. Autoasignar id de apoyo `N<nodo>`
   cuando falte; si coincide con un id escrito, rechazar sin eco y
   señalar el apoyo escrito. No se renombra silenciosamente. Tampoco
   se permite que dos autoasignaciones produzcan el mismo id exacto.
8. Para cada miembro, calcular la intersección entre las claves de
   properties de su sección y las claves de parameters de su ley.
   Si no está vacía, producir error propio sin eco antes de engine-api.
   Los metadatos kind, points y mode no son parámetros.
9. Entregar engine-input/1 a engine-api, conservando sus validaciones
   físicas y topológicas. Convertir representación no certifica
   estabilidad, convergencia ni resultados.

No se deben fusionar duplicados de properties, parameters ni values al
exportar JSON: una propiedad, un parámetro o un GDL repetido produce
CLI-E-VALIDATION sin eco. Los ids duplicados son exclusivamente los
idénticos byte a byte; ENG-E-0002 conserva ese significado cuando
procede del motor. Las reglas del conversor usan las salidas de la sección 9.

U11, en `docs/V1.md` sección 13: la raíz cuenta como nivel 1. El límite
sigue siendo 64 y el control sigue siendo justo después de parsear.

## 6. Orden canónico del export

El export DEBE emitir las secciones de primer nivel en este orden:

format, units, defaults, nodes, sections, laws, members, supports,
masses, springs, shells, shell_beds, member_beds, shell_materials, shell_sections, prescribed, diaphragms, stories, groups, strips, cases,
combinations, analysis, foundations, concrete_design, options.

Las cargas de cada caso se escriben dentro de ese caso, en el orden
self_weight, seismic_load, loads, member_loads, member_trapezoidal_loads,
member_point_loads, temperature_loads, surface_loads, pressure_loads,
area_loads y prescribed. Se omiten las colecciones vacías y los vectores de carga de barra
completamente nulos; el lector los reconstruye según las reglas anteriores.

| Contenido | Orden obligatorio |
| --- | --- |
| nodes, members, supports, masses, springs, shells | Por id, con orden natural de la sección 7. Para ids enteros no negativos coincide con el orden numérico. |
| sections, laws | Por nombre, por bytes UTF-8; no por orden natural. |
| combinations | Por id con orden natural; términos por nombre de caso, por bytes. |
| properties, parameters | Por nombre de clave, por bytes UTF-8. |
| Componentes de GDL | Ux, Uy, Uz, Rx, Ry, Rz; cargas en correspondencia Fx, Fy, Fz, Mx, My, Mz. |
| cases, loads, member_loads, member_trapezoidal_loads, member_point_loads, temperature_loads, surface_loads, pressure_loads, area_loads, prescribed, diaphragms, stories, groups, strips | Conservan el orden del documento dentro de cada colección. |
| directions, spectra, pairs, layers, history, output_times_s, load_factors | Conservan el orden del documento. No se ordenan muestras ni historia física. |

Las claves con punto o que no admitan escritura simple DEBEN escribirse
entre comillas para conservar la clave literal. Se conservan los bytes
Unicode, sin NFC/NFD. El export repetido de la misma entrada DEBE
producir los mismos bytes.

U9, decidido en [docs/V1.md](../V1.md) sección 13, fija esa escritura:
UTF-8, saltos LF y un solo salto al final. `format` y `units` se escriben
en la columna 0. Cada encabezado de tabla queda en la columna 0 y sus
claves llevan sangría de dos espacios, también en una tabla anidada.
No se extrae `[defaults]` quitando un valor que la persona escribió en
el nudo, la barra o una opción. Un booleano escrito se emite, incluido
`allow_experimental = false` y una liberación `false`. Siguen omitiéndose
las colecciones vacías y los vectores de carga de barra completamente
nulos, porque el lector los reconstruye.

Un float de valor entero solo PUEDE escribirse como Integer cuando
|v| ≤ 2^53−1. Por encima de ese límite DEBE conservar representación
float; por ejemplo, 1e20 puede emitirse como 1.0e20.
El export rechaza números no finitos con ENG-E-0008, salida 2.
U3 establece dos clases de hash distintas: {4, 4.0, 4e0} y
{0, 0.0, -0.0}. Las representaciones de cada clase comparten hash;
las dos clases tienen hashes distintos. Rige la atribución de la ronda 3
en la sección 1.

El hash de un documento TOML es el del JSON convertido, calculado mediante
la canonicalización de engine-api. No se calcula sobre los bytes TOML.
El export reordena arrays del JSON, y el orden de arrays participa en el
hash; no se promete igualdad con el hash del JSON fuente.

B2: el ensamblaje suma en orden de entrada. Al reordenar miembros
u otras colecciones que aportan contribuciones, puede variar el redondeo
en coma flotante.
Por tanto, el reordenamiento puede afectar resultados numéricos y sus
diagnósticos, además de input_sha256, recordFingerprint y huellas de pasos.
Las observaciones del prototipo sobre unos pocos modelos no demuestran
igualdad física universal. Las pruebas posteriores deben distinguir
estabilidad de bytes de una misma entrada, hash del JSON convertido y
comparación numérica entre entradas reordenadas.

## 7. Orden natural exacto: cmp_natural

El algoritmo opera sobre bytes UTF-8, sin locale ni normalización.
Solo los bytes ASCII 0..9 son dígitos, mediante u8::is_ascii_digit.
NO DEBE usarse char::is_numeric ni convertir una corrida numérica a entero.
Ⅻ, ٣, ９ y los superíndices no cuentan como dígitos.

1. Se parte cada id en corridas maximales alternas de dígitos ASCII y
   bytes no dígitos. Los dígitos ASCII no aparecen dentro de una secuencia
   UTF-8 multibyte; los cortes respetan sus fronteras.
2. Todo id con algún dígito precede a cualquier id sin dígitos.
   Los ids sin dígitos se comparan entre sí por bytes.
3. Entre ids con dígitos, se comparan las corridas correspondientes.
   Una corrida de dígitos precede a una corrida de texto.
   Dos corridas de texto se comparan por bytes.
4. Para comparar corridas de dígitos, se quitan los ceros iniciales.
   Si queda vacío se usa "0". Se compara primero la longitud restante
   y luego los bytes, sin conversión a entero de ningún tamaño.
5. Si todas las corridas comunes empatan, precede el id con menos
   corridas. Así, S1 precede a S1a y x10y a x10y2.
   S1 precede a S porque se aplica antes la agrupación por presencia
   de dígitos.
6. Si también empata el número de corridas, se comparan los bytes
   completos originales como desempate final. S01 precede a S1;
   0 precede a 00. Ambos pares se aceptan (H1).
7. Solo los bytes completos idénticos comparan igual. El comparador
   puede devolver igualdad; la colección rechaza el mismo id exacto
   repetido, sin confundirlo con equivalencia numérica.

La clave se precalcula una vez por id y se ordena mediante
sort_by_cached_key (H2). Debe contener la agrupación con/sin dígitos,
las corridas comparables y el desempate por bytes, sin retokenizar cada
comparación. La cota pública sigue siendo 256 bytes por id.

El ejemplo normativo exacto de orden es:

0, 1, 10, -1, S1, S2, S10, S-1, "", A, S.

### 7.1. Batería completa de v4.2, actualizada con H1 y H2

Cada fila cita el número original del caso en el plan v4.2 §3.
«Menor» y «mayor» son resultados del comparador; «error» se refiere
al control de una colección. El caso 32 excede la cota pública: se
conserva como requisito de comparación sin enteros y se registra la
tensión de su integración en U7. No se declara ejecutada esta batería.

| Caso | Entrada | Resultado exigido |
| --- | --- | --- |
| 1 | S1, S2 | S1 < S2. |
| 2 | S2, S10 | S2 < S10. |
| 3 | S1, S10 | S1 < S10. |
| 4 | N2, N10 | N2 < N10. |
| 5 | a1b2, a1b10 | a1b2 < a1b10. |
| 6 | a1b10, a2b1 | a1b10 < a2b1. |
| 7 | S01, S1 | Orden por bytes: S01 < S1; sin error. |
| 8 | 0, 00 | Orden por bytes: 0 < 00; sin error. |
| 9 | 0, 1 | 0 < 1. |
| 10 | 007, 8 | 007 < 8. |
| 11 | 99999999999999999999999, 100000000000000000000000 | El primero es menor, sin desbordamiento. |
| 12 | S99999999999999999999999, S100000000000000000000000 | El primero es menor, sin desbordamiento. |
| 13 | S1, S | S1 < S; los ids sin dígitos van después. |
| 14 | S1, S1a | S1 < S1a. |
| 15 | S1, S1-2 | S1 < S1-2. |
| 16 | S1a, S1b | S1a < S1b. |
| 17 | A1, a1 | A1 < a1, por bytes. |
| 18 | base, top | base < top, por bytes. |
| 19 | Z, a | Z < a, por bytes. |
| 20 | z9, a | z9 < a; tener dígitos precede al grupo sin dígitos. |
| 21 | Ⅻ | No tiene dígitos ASCII; grupo sin dígitos. |
| 22 | ٣ | No tiene dígitos ASCII; grupo sin dígitos. |
| 23 | N1, N٣ | N1 < N٣. |
| 24 | n, ñ | n < ñ, por bytes UTF-8. |
| 25 | "\u00e9", "e\u0301" | Distintos y aceptados; la segunda secuencia precede a la primera por bytes. Sin normalización. |
| 26 | 🏗1, 🏗2, 🏗10 | 🏗1 < 🏗2 < 🏗10. |
| 27 | 1a, a1 | 1a < a1. |
| 28 | S1, Sa | S1 < Sa. |
| 29 | "", a | "" < a dentro del grupo sin dígitos. |
| 30 | 1, "" | 1 < "". |
| 31 | S1, S1 | Comparador: igualdad, resultado 0. Si son dos registros, mismo id exacto duplicado. |
| 32 | S seguido de 4096 nueves; S1 seguido de 4096 ceros | Comparador: primero menor, sin convertir a entero. Conversor público: longitud excedida, error sin eco; integración pendiente en U7. |
| 33 | S seguido de 100 ceros y 5; S5 | Orden por bytes: primero menor; sin error por equivalencia. |
| 34 | Colección ["a","a"] | Error por mismo id exacto repetido; nunca por equivalencia numérica. ENG-E-0002 solo conserva ese significado en el motor. |
| 35 | x10y, x10y2 | x10y < x10y2. |
| 36 | S2/S10 y S10/S2 | Menor y mayor, respectivamente; antisimetría. |

Las pruebas posteriores deben cubrir totalidad, antisimetría,
transitividad, idempotencia y permutaciones deterministas, incluidos
empates numéricos resueltos por bytes. Los casos 7, 8 y 33 sustituyen
los antiguos resultados de error por orden por bytes. También deben
probarse "" en apoyos y secciones, 256 y 257 bytes por id, y
colisión de `N<nodo>` con un id escrito.

## 8. Diagnósticos sin eco

Los errores DEBEN usar el sobre cli-error/1 existente, sin campos nuevos.
Solo se permite obtener message() y span() del error TOML; nunca
Display, to_string() ni Debug, ni interpolaciones que los invoquen.
message() también debe sanearse: si contiene contenido de la entrada,
se sustituye por texto propio constante. No se incluyen fragmentos
fuente, valores, ids completos ni rutas de ejecución.

span() expresa posiciones en bytes. Se convierte a línea y columna
en caracteres UTF-8 para presentación, con una prueba multibyte.
Los punteros se forman por segmentos, escapando ~ como ~0 y / como
~1 conforme a RFC 6901. Cada segmento de clave emitido se limita a
64 bytes sin romper UTF-8; si se añade …, cabe dentro de esos 64 bytes.
Una clave desconocida se señala por el padre y su ubicación, sin
reproducir la clave. La línea y la columna no requieren campos nuevos.
U11, en `docs/V1.md` sección 13: si el error tiene posición, la línea y
la columna empiezan en 1. Si no tiene posición, no se inventa una línea.
El código del diagnóstico no cambia.

La colisión de propiedades de sección y parámetros de ley lleva
error propio sin eco y puntero a la ubicación del parámetro en la ley.
Si el nombre afectado es contenido sensible, se señala su tabla padre.
No se usa el truncado como permiso para revelar parte de un valor.
Como segunda barrera, con entrada TOML el CLI DEBE sustituir cause y
message de ENG-E-0002 por texto constante sin nombre.

Las pruebas de aceptación deben usar un valor centinela en duplicados,
clave desconocida, tipo incorrecto, id demasiado largo, colisión de
apoyo y colisión sección/ley. Ni convert ni run deben repetirlo,
ni siquiera en stderr. La ubicación puede ser parcial cuando el lector
no aporte span; no se inventa un fragmento para suplirlo.

## 9. Salidas aprobadas

Se reutiliza el [registro de códigos](../contracts/error-codes-1.json).
Las siguientes categorías corresponden a fallos anteriores al motor.
No crean códigos ni alteran las salidas de análisis de engine-api.

| Situación | Código | Salida de proceso | Categoría existente |
| --- | --- | --- | --- |
| Documento TOML inválido, sintaxis o duplicación de claves | CLI-E-DOCUMENT | 2 | invalid_input |
| NaN/±inf y cualquier otro número no finito en `run`, como en JSON | ENG-E-0008 | 2 | invalid_input |
| NaN/±inf y cualquier otro número no finito en `validate`, como en JSON: diagnóstico en validate-report/1 | ENG-E-0009 | 2 | invalid |
| Datetime/fechas y horas TOML en todas sus formas | CLI-E-VALIDATION | 2 | invalid_input |
| Incumplimiento de reglas del formato, límites o referencias; colisión de alias | CLI-E-VALIDATION | 2 | invalid_input |
| Argumentos o flags inválidos | CLI-E-USAGE | 2 | usage |
| Versión de formato no soportada | CLI-E-UNSUPPORTED | 3 | unsupported |
| Archivo de entrada TOML que falta, error de lectura, UTF-8 inválido o tamaño excedido | CLI-E-DOCUMENT | 2 | invalid_input |
| Error de E/S interna o de salida, o fallo interno | CLI-E-INTERNAL | 70 | internal |

Los fallos del conversor se emiten por stderr como cli-error/1; stdout
queda vacío si todavía no se comenzó a escribir una salida. Un fallo
durante escritura puede dejar bytes parciales. No se fabrican results/1
ni engineResults para un análisis que no se ejecutó. La validación
directa que sí llega a engine-api conserva su informe existente; no se
rediseña validate-report/1 en este ticket.

La clasificación de fechas y no finitos está decidida por el consejo,
según el registro de la sección 1. La regla de U8 está
decidida por Jonathan (opción A), según la sección 1: archivo de entrada
TOML que falta, error de lectura, UTF-8 inválido o tamaño excedido →
CLI-E-DOCUMENT, salida 2, igual que JSON, el código y el README de
engine-cli; CLI-E-INTERNAL, salida 70, solo para E/S interna o de salida
y fallo interno. No se alteran 0/1 de
éxito/aviso ni 4/5/6 de análisis, cancelación y tiempo límite.

## 10. Registro de puntos abiertos

U5, U9 y U11 quedaron decididos en [docs/V1.md](../V1.md), sección 13.
U7 y U10 siguen en **DESCONOCIDO — pendiente de decisión de Jonathan**.
No se elige una alternativa por silencio, ni se presenta como verificada.

| Punto | Estado | Contradicción o precisión pendiente |
| --- | --- | --- |
| U7 | DESCONOCIDO — pendiente de decisión de Jonathan | Caso 32 de v4.2, con 4096 dígitos, frente al máximo público de 256 bytes por id. La comparación matemática y el rechazo público están descritos; queda pendiente el alcance de la prueba que exigía aceptación del caso largo. |
| U9 | Decidido en docs/V1.md, sección 13 | Dos exports del mismo modelo son los mismos bytes: UTF-8, LF, un salto final, sangría de dos espacios y las claves en el orden de la sección 6. No se borra un valor que la persona escribió. |
| U10 | DESCONOCIDO — pendiente de decisión de Jonathan | El plan v4 exige expandir los cuatro type de apoyo según dimensión, pero no enumera las listas de GDL para todas las dimensiones y conjuntos activos. El esquema solo define restrained. No se deducen listas nuevas para cerrar ese vacío. |
| U11 | Decidido en `docs/V1.md`, sección 13 | La raíz cuenta como nivel 1. Línea y columna, cuando existan, empiezan en 1. |

El rendimiento y el umbral de la prueba de 8 MiB con muchos tramos por id
son **DESCONOCIDO — pendiente de decisión de Jonathan** después de medir
en el entorno de integración. T1 no presenta mediciones nuevas.

## 11. Verificación exigida a la implementación posterior

La cobertura deberá recorrer las 37 definiciones y sus referencias,
ramas oneOf y condiciones allOf/if, relacionando campos del esquema
con este mapeo en ambos sentidos. Un campo nuevo sin forma documentada
debe hacer fallar la comprobación. Se cubrirá cada valor enum y const.

Se requieren negativos por tabla ALLOWED y por método, tipos inválidos,
reservas P1, referencias ausentes, duplicados exactos, intersección
sección/ley, fechas, no finitos, null de entrada al export, enteros fuera
de rango, ids fuera de u32, profundidad 65 y 81, tamaño 8 MiB más un
byte y claves extensas. Se cubrirán las fronteras 2^53−1 y 2^53,
1e20, claves con punto, Unicode y números que desborden a infinito.
Fechas y horas deben producir CLI-E-VALIDATION/2; NaN/±inf y los demás
no finitos, ENG-E-0008/2 en `run` y ENG-E-0009/2 en `validate`;
al exportar, ENG-E-0008/2. Se comprobarán las dos
clases de hash de U3: {4, 4.0, 4e0} y {0, 0.0, -0.0}, con igualdad dentro
de cada clase y diferencia entre clases. Para TOML, archivo de entrada
que falta, error de lectura, UTF-8 inválido o tamaño excedido deben
producir CLI-E-DOCUMENT/2; un fallo al escribir la salida, CLI-E-INTERNAL/70.
Las expectativas de U7 requieren decisión antes de cerrar sus pruebas.
U11 ya está decidido en `docs/V1.md`, sección 13.

La sintaxis TOML 1.1 incluye tablas en línea multilínea, coma final
permitida por esa gramática y escapes \e y \xHH. Un diferencial con
un lector TOML 1.0 solo puede usar el subconjunto 1.0; no acredita
cobertura 1.1. Se emplearán casos y mutaciones deterministas.

Las pruebas de export comprobarán repetición de bytes, omisión de vacíos,
conservación de literales, orden natural, orden por bytes y hash del
JSON convertido. No confundirán ese hash con el del JSON original ni
tomarán las mediciones del plan como pruebas ejecutadas en MAM-939.
La comparación física debe tener en cuenta B2.

## 12. Fuentes documentales

- Esquema propio: [engine-input/1](../../crates/engine-api/schemas/engine-input-1.json).
- Registro propio: [error-codes/1](../contracts/error-codes-1.json).
- Contrato actual: [README del CLI](../../crates/engine-cli/README.md)
  y [guía de agentes](../GUIA_CLI_AGENTES.md).
- Plan de entrada TOML, secciones v4, v4.1, v4.2 y v4.3; resumen de
  tickets TOML, con las salvedades de la sección 1.
- [TOML 1.1.0](https://toml.io/en/v1.1.0), especificación normativa de sintaxis; sin consulta de red
  en esta tarea.
- Decisiones vigentes de Jonathan comunicadas para MAM-939.
