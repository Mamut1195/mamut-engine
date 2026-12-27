# Guía de usuario de MAMUT Engine para Python

> **validación humana requerida** antes de usar resultados en una decisión de
> ingeniería. Ejecutar un ejemplo o recibir `status="ok"` no certifica un proyecto.

Python prepara documentos, llama al motor Rust y presenta sus resultados. No
implementa un segundo solver. Esta guía usa exclusivamente el
[voladizo del repositorio](../../../crates/engine-api/fixtures/input/valid/cantilever-linear-static.json).
Son datos sintéticos para comprobar flexión lineal; no representan un diseño real
ni una verificación de grandes desplazamientos.

## Instalación desde una wheel local

**No hay paquete en PyPI. Publicación: PENDIENTE, sin decidir.** No se debe
intentar instalar por nombre desde un índice. La construcción requiere Rust de
la toolchain del repo, maturin y dependencias ya disponibles localmente; no
descarga herramientas. Desde la raíz del repositorio:

```bash
export CARGO_NET_OFFLINE=true PIP_NO_INDEX=1 RUSTUP_AUTO_INSTALL=0
maturin build --offline --locked --release \
  --manifest-path bindings/python/Cargo.toml --out dist/python
python -m venv .venv
# Sustituye <wheel> por el nombre exacto del archivo recién construido.
.venv/bin/python -m pip install --no-index --no-deps 'dist/python/<wheel>.whl'
.venv/bin/python -c 'import mamut_engine as me; print(me.version())'
```

El consumidor de la wheel no necesita Rust. Estos comandos asumen un shell
POSIX y un destino compatible con la wheel construida. El procedimiento de dos
builds, hashes y artefactos de distribución está en el
[README del binding](../README.md#construcción-y-consumo-offline);
esta instalación básica no demuestra reproducibilidad ni portabilidad.

## Inicio rápido con el documento real

Ejecuta desde la raíz del repo o cualquier subdirectorio suyo, con la wheel
accesible al intérprete. La búsqueda ascendente evita depender de una ubicación
de máquina:

```python
from pathlib import Path
import mamut_engine as me

relative = Path("crates/engine-api/fixtures/input/valid/cantilever-linear-static.json")
cwd = Path.cwd().resolve()
root = next((p for p in (cwd, *cwd.parents)
             if (p / relative).is_file() and (p / "bindings/python").is_dir()), None)
if root is None:
    raise RuntimeError("Ejecuta dentro del repositorio para localizar el fixture")

model = me.Model.from_json((root / relative).read_text(encoding="utf-8"))
report = me.validate(model, lang="es")
print(report["diagnostics"])
assert not any(d["severity"] == "error" for d in report["diagnostics"])
results = me.run(model, lang="es")
document = results.to_dict()
case = next(c for c in document["cases"] if c["case"] == model.data["cases"][0]["name"])
tip_id = model.data["model"]["members"][0]["nodes"][1]
tip = next(n for n in case["nodes"] if n["id"] == tip_id)
print(results.status, tip["displacements"][1])  # Uy, m; aproximadamente -0.4266666667
```

`validate()` devuelve diagnósticos topológicos; no ejecuta el análisis ni
demuestra estabilidad. Los errores de argumento/contrato pueden lanzar una
excepción incluso antes del informe. `Model`, un diccionario `engine-input/1`
o un JSON `str` son entradas admitidas por `run` y `validate`.

## Versión, contratos y compatibilidad

```python
print(me.version())
print(me.schema("engine-input", 1))
print(me.schema("results/1"))
print(results.version)
```

En la ejecución local de esta tarea, `version()` informa
`engine_version="0.1.0"` y contratos `engine-input/1`, `results/1`.
Consulta siempre la versión instalada: una cadena de versión no sustituye la
comprobación del contrato ni de las capacidades. Los mayores desconocidos se
rechazan con `Unsupported` (`ENG-E-0009`). `schema()` publica también
`capabilities/1` y `method-descriptor/1`.

`Results.version` describe al productor del documento e incluye sus contratos
de dominio, como `element/1` y `system/1`; puede diferir de `version()`.
`__version__` es la cadena de versión del motor. Los DTO y anotaciones están en
`mamut_engine.types`, con `py.typed` y stubs incluidos.

Los metadatos declaran Python >=3.10 y ABI `abi3-py310`. La evidencia local
documentada en ENG-PY-007 y la ejecución de estos notebooks usan Linux x64 con
CPython 3.13.5. El tag ABI no acredita otros intérpretes, plataformas ni
arquitecturas: su validación es **DESCONOCIDO** en esta tarea. La matriz
candidata del README conserva sus casillas PENDIENTES.

## Capacidades y madurez

La fuente de disponibilidad y evidencia es el motor instalado:

```python
caps = me.capabilities()
for descriptor in caps["method_descriptors"]:
    print(descriptor["workflow"]["method_id"], descriptor["status"],
          descriptor["fixtures"], descriptor["provenance"])
```

La consulta local durante esta tarea informa:

| Método o postproceso | Estado del descriptor |
| --- | --- |
| `linearStatic` | `Validated` |
| `combinations` | `Validated` |
| `modal` | `Validated` |
| `responseSpectrum` | `Validated` |
| `pDelta` | `Stable` (Stable; ENG-BENCH-002; Validated: PENDIENTE (sin ticket asignado)) |
| `pDeltaCombinations` | **Experimental** |
| `nonlinearStatic` | **Experimental** |
| `soilProfile` | **Experimental** |
| `consolidation1d` | **Experimental** |
| `concreteSections` | **Experimental** |
| `retainingWalls` | **Experimental** |
| `footings` | **Experimental** |
| `connections` | **Experimental** |
| `cableNetwork` | **Experimental** |
| `powerLines` | **Experimental** |
| `tanks` | **Experimental** |
| `compositeBeams` | **Experimental** |
| `silos` | **Experimental** |
| `gravityDams` | **Experimental** |
| `masonry` | **Experimental** |
| `steelMembers` | **Experimental** |
| `slopes` | **Experimental** |
| `liquefaction` | **Experimental** |
| `sheetWalls` | **Experimental** |
| `siteResponse` | **Experimental** |
| `piles` | **Experimental** |
| `solids` | **Experimental** |
| `timeHistory` | **Experimental** |
| `harmonic` | **Experimental** |
| `randomVibration` | **Experimental** |
| `movingLoads` | **Experimental** |
| `footfall` | **Experimental** |
| `raft` | **Experimental** |
| `stagedConstruction` | **Experimental** |
| `pushover` | **Experimental** |
| `buckling.linear` | **Experimental** |

**Fuente del criterio:** el registro de `crates/engine-api/src/methods.rs`, que es lo que
devuelve `capabilities()`. Todos los marcados `Experimental` exigen
`options.allow_experimental=true`; también `concrete_design`, `steel_design` y `foundations`.
`Structure.allow_experimental()` lo escribe, y los módulos de
[áreas sin estructura](#áreas-sin-estructura) lo ponen solos. `pDelta` no es experimental, pero tampoco está
validado: Stable; ENG-BENCH-002; Validated: PENDIENTE (sin ticket asignado). Elementos,
leyes y otras entradas sin estado de madurez propio: validación independiente
**DESCONOCIDO**.
`run: true` indica disponibilidad, no madurez. Una capacidad ausente no se debe
suponer disponible. La evidencia de un método se limita a los casos que cita;
no valida cualquier combinación de elementos, cargas o geometría. Los
[notebooks](#notebooks-reproducibles) comparan ejemplos pequeños con cálculos a mano y valores
publicados; no sustituyen esa evidencia. P-Delta no
necesita `allow_experimental`; los métodos experimentales que lo exigen requieren
`options.allow_experimental=true` y revisión de sus límites.

Geotecnia sí tiene capacidades `soilProfile` y `consolidation1d` y pruebas
existentes en [sfc010.rs](../../../crates/engine-api/tests/sfc010.rs), además de
[transporte Python](../tests/test_sfc010.py). Las pruebas Rust incluyen un perfil
hidrostático y límites analíticos de consolidación. Ambas capacidades siguen
siendo **experimentales**; el cuaderno 7 del manual las ejecuta en casos pequeños, sin acreditar una
validación geotécnica general. Sus campos con sufijos `_kpa`, `_kn_m3`, `_m`,
`_s` declaran las unidades concretas del contrato; no se deben reinterpretar.

## Áreas sin estructura

Cada método que no necesita un modelo tiene su módulo, y todos se usan igual: `run` recibe los campos
del método en `engine-input/1` como argumentos con nombre, monta el documento, acepta por usted que es
experimental y devuelve `Results`.

- **Tipos.** Los campos de cada lista son `TypedDict` de `mamut_engine.types`, con su unidad al lado: el
  editor completa sus nombres dentro de `{…}` y marca los que sobran o faltan. Cada módulo reexporta
  las clases de sus resultados.
- **Unidades.** Con `units`, los números de entrada y los de los resultados van en ese sistema. La
  unidad de cada campo sale del esquema (`"unit"`). Los textos de los errores, `to_dict()` y
  `to_json()` siguen en SI. En `solids`, los datos y resultados de calor, que llevan W o J, son
  iguales en todos los sistemas.
- **`Structure.run` no convierte la entrada**: lee las opciones en SI con cualquier `units`, y solo
  convierte los resultados. Si le pasa uno de estos métodos con otro sistema, lanza un `UnitsWarning`.
  Lo mismo pasa con `Structure.concrete_design`, `steel_design` y `foundations`, y con las opciones
  de `raft` en `Structure.run`; `Structure.raft(...)` sí convierte.
- **Errores.** Los da el motor, con el objeto que falla y lo que hay que cambiar.

| Módulo | Método | Dónde leer los resultados |
| --- | --- | --- |
| `piles` | `piles` | `piles`, `pile_groups` |
| `steel` | `steelMembers` | `steel_profiles`, `steel_members` |
| `connections` | `connections` | `connections` |
| `concrete` | `concreteSections` | `concrete_sections`, `concrete_trusses` |
| `masonry` | `masonry` | `masonry` |
| `retaining_walls` | `retainingWalls` | `retaining_walls` |
| `footings` | `footings` | `footings`, `concrete_footings`, `concrete_straps` |
| `sheet_walls` | `sheetWalls` | `sheet_walls`, `excavation_bottoms`, `excavation_piping`, `anchor_lengths` |
| `slopes` | `slopes` | `slopes`, `infinite_slopes` |
| `liquefaction` | `liquefaction` | `liquefaction` |
| `site_response` | `siteResponse` | `site_response` |
| `record_spectrum` | `recordSpectrum` | `record_spectra` |
| `soil_tests` | `soilTests` | `soil_tests` |
| `ground_improvement` | `groundImprovement` | `stone_columns`, `rigid_inclusions` |
| `soil_structure` | `soilStructure` | `soil_structure` |
| `tanks` | `tanks` | `tank_walls`, `tank_cells`, `tank_flotation`, `tank_liquids`, `elevated_tanks` |
| `composite_beams` | `compositeBeams` | `composite_beams` |
| `silos` | `silos` | `silos` |
| `dams` | `gravityDams` | `gravity_dams` |
| `solids` | `solids` | `solids`: `seepage`, `heat`, `stages`, `strength_reductions` |
| `cables` | `cableNetwork` | `cable_networks` |
| `power_lines` | `powerLines` | `power_lines` |

Los factores y resistencias de estos ejemplos son solo números: los suyos salen de su norma.

**Pilotes.**

```python
from mamut_engine import piles

found = piles.run(
    units="kN-m",
    soils=[{"id": "clay", "layers": [
        {"thickness": 20, "unit_weight": 18, "undrained_strength": [40, 80],
         "alpha": {"adhesion": 0.6, "bearing_factor": 9}}]}],
    piles=[{"id": "P1", "soil": "clay", "length": 12, "width": 0.4, "perimeter": 1.6,
            "toe_area": 0.16, "loads": [{"id": "dead", "axial": 300}],
            "capacities": [{"id": "alpha", "shaft": ["alpha"], "toe": "alpha",
                            "resistance_factors": {"shaft": 0.7, "toe": 0.7}}]}])
capacity = found.piles[0].capacities[0]
print(capacity.compression, capacity.in_compression)  # kN, y la carga que más usa
```

**Acero.** `rules` lleva las curvas y factores de la norma; sin barras, da las propiedades del perfil.

```python
from mamut_engine import steel

found = steel.run(units="N-mm", profiles=[{"id": "I300", "shape": {
    "kind": "i_section", "height": 300, "flange_width": 150, "flange_thickness": 10.7,
    "web_thickness": 7.1, "fillet": 15}}])
print(found.steel_profiles[0].area, found.steel_profiles[0].iz)  # mm² y mm⁴
```

**Conexiones.** Un grupo de seis pernos con cortante excéntrico.

```python
from mamut_engine import connections

found = connections.run(units="N-mm", groups=[{
    "id": "bracket", "method": "elastic",
    "bolts": [{"grid": {"count": [2, 3], "spacing": [70, 80]}, "diameter": 22,
               "strength": {"shear": 120e3}}],
    "actions": [{"id": "dead", "force": [0, -150e3, 0], "at": [120, 0]}]}])
print(found.connections.groups[0].governing)  # acción, límite, uso y perno
```

**Secciones de hormigón.**

```python
from mamut_engine import concrete

found = concrete.run(
    units="kN-m",
    concretes=[{"id": "c", "curve": {"kind": "block", "stress": 21e3, "depth_ratio": 0.85}}],
    steels=[{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e6,
                                  "yield_stress": 420e3}}],
    sections=[{"id": "column", "concrete": "c",
               "shape": {"kind": "rectangle", "width": 0.4, "height": 0.6},
               "bars": [{"steel": "s", "area": 5e-4, "layout": {
                   "kind": "rectangle", "width": 0.4, "height": 0.6, "cover": 0.06,
                   "along_width": 3, "along_height": 4}}],
               "strength": {"crushing": 0.003,
                            "demands": [{"id": "wind", "force": [-1200, 50, 250]}]}}])
print(found.concrete_sections[0].strength["wind"].utilization)
```

**Mampostería.**

```python
from mamut_engine import masonry

found = masonry.run(
    units="kN-m",
    masonries=[{"id": "brick", "modulus": 2e6, "shear_modulus": 0.8e6, "cohesion": 200,
                "friction": 0.4, "tension": 150, "crushing": 2500,
                "factors": {"sliding": 0.6, "diagonal": 0.7, "toe_crushing": 0.8,
                            "rocking": 0.9}}],
    piers=[{"id": "wall", "masonry": "brick", "length": 2.4, "thickness": 0.15, "height": 2.5,
            "shear_span": 2.5, "demands": [{"id": "wind", "compression": 90, "shear": 18}]}])
print(found.masonry.piers[0].worst)
```

**Muros de contención.**

```python
from mamut_engine import retaining_walls

found = retaining_walls.run(
    units="kN-m",
    walls=[{"id": "road", "toe": 1.1, "heel": 2.4, "base_thickness": 0.6, "unit_weight": 24,
            "stem": {"height": 4.6, "top": 0.3, "back_batter": 0.25},
            "backfill": {"height": 4.6, "layers": [
                {"thickness": 6, "unit_weight": 18, "friction_angle": 0.55}]},
            "plane_pressure": {"method": "rankine"}, "soil": "sand", "strength": ["basic"]}],
    cases=[{"id": "basic", "factors": {"concrete": 1, "heel_soil": 1, "earth": 1}}],
    soils=[{"id": "sand", "sliding": {"friction": 0.6}}])
print(found.retaining_walls[0].sliding)
```

**Zapatas.** Con las fuerzas de cada columna, sin el resto de la estructura.

```python
from mamut_engine import footings

found = footings.run(
    units="kN-m", columns=[{"node": 1, "at": [0, 0]}],
    cases=[{"id": "wind", "forces": [{"node": 1, "force": [35, 0, -600], "moment": [0, 60]}]}],
    footings=[{"id": "F", "node": 1, "size": [2.2, 1.8], "thickness": 0.5, "weight": 48,
               "soil": "sand", "strength": ["wind"]}],
    soils=[{"id": "sand", "pressure": 250, "sliding": {"friction": 0.5}}])
print(found.footings[0].pressure)  # la mayor, su esquina y lo que da el suelo
```

**Pantallas.**

```python
from mamut_engine import sheet_walls

found = sheet_walls.run(units="kN-m", walls=[{
    "id": "quay", "methods": ["cantilever"],
    "layers": [{"thickness": 20, "unit_weight": 18, "friction_angle": 0.6}],
    "states": [{"id": "open", "conditions": {"excavation": 3, "surcharge": 10},
                "passive_factor": 0.67}]}])
print(found.sheet_walls[0].equilibrium[0].toe)  # profundidad del pie, m
```

**Taludes.**

```python
from mamut_engine import slopes

found = slopes.run(units="kN-m", infinite_slopes=[{
    "id": "hill", "inclination": 0.35, "depth": 2.5, "unit_weight": 19, "friction_angle": 0.55,
    "cohesion": 4}])
print(found.infinite_slopes[0].factor)
```

**Licuefacción.** Los golpes, `fines` y `acceleration`, en partes de g, no tienen unidad.

```python
from mamut_engine import liquefaction

found = liquefaction.run(
    units="kN-m", earthquakes=[{"id": "design", "acceleration": 0.3, "magnitude": 7}],
    profiles=[{"id": "borehole", "correlations": ["youd_spt"],
               "overburden_exponent": 0.7,
               "ground": {"water_depth": 1.5, "water_unit_weight": 9.81, "layers": [
                   {"thickness": 10, "unit_weight": 18, "saturated_unit_weight": 19.5}]},
               "layers": [{"id": "sand", "top": 3, "bottom": 5, "blows": 12}]}])
print(found.liquefaction[0].results[0].layers[0].factor)
```

**Respuesta del terreno.**

```python
import math
from mamut_engine import site_response

shaking = [2 * math.sin(2 * math.pi * 2 * 0.01 * i) for i in range(400)]  # m/s², a 2 Hz
found = site_response.run(
    units="kN-m",
    columns=[{"id": "site", "layers": [
        {"id": "sand", "thickness": 5, "density": 1.8, "velocity": 200, "damping": 0.05}],
              "rock": {"kind": "rigid"}}],
    records=[{"id": "sine", "step": 0.01, "accelerations": shaking, "place": "within",
              "strain_ratio": 0.65}])
print(found.site_response[0].largest)
```

**Espectro de un registro.** Da cada registro con cada amortiguamiento; el periodo 0 es el suelo.

```python
import math
from mamut_engine import record_spectrum

shaking = [2 * math.sin(2 * math.pi * 2 * 0.01 * i) for i in range(400)]  # m/s², a 2 Hz
found = record_spectrum.run(
    units="kN-m", records=[{"id": "sine", "time_step": 0.01, "accelerations": shaking}],
    damping=[0.05], periods=[0, 0.5, 1])
print([(p.period, p.pseudo_acceleration) for p in found.record_spectra[0].points])
```

**Ensayos del terreno.** Cada valor dice si es medido, supuesto, calculado, ajustado o estimado.

```python
import math
from mamut_engine import soil_tests

found = soil_tests.run(
    units="kN-m",
    blow_counts=[{"id": "N 7 m", "blows": 14, "energy_ratio": 0.72, "rod_length": 8,
                  "effective_stress": 80, "overburden": "liao_whitman",
                  "correlations": ["hatanaka_uchida"]}])
angle = found.soil_tests[0].estimate("hatanaka_uchida")
print(math.degrees(angle.value), angle.range, angle.in_range)
```

**Terreno mejorado.** Columnas de grava o inclusiones rígidas bajo una carga extensa.

```python
import math
from mamut_engine import ground_improvement

found = ground_improvement.run(
    units="kN-m",
    stone_columns=[{
        "id": "GC", "diameter": 0.8, "layout": "triangle", "spacing": 1.7, "load": 100,
        "friction_angle": math.radians(40), "modulus": 100e3, "unit_weight": 10,
        "layers": [{"thickness": 5, "modulus": 2000, "unit_weight": 6.5}]}])
columns = found.stone_columns[0]
print(columns.untreated, columns.settlement, columns.layers[0].factor)
```

**Suelo y estructura.** El periodo y el amortiguamiento sobre el suelo, y sus resortes en el modelo.

```python
from mamut_engine import Structure, soil_structure

ground = {"width_x": 4, "width_y": 3, "depth": 1, "shear_modulus": 25e3, "poisson": 0.35,
          "density": 1.8}
found = soil_structure.run(units="kN-m", foundations=[{
    "id": "F", **ground, "soil_damping": 0.04,
    "structures": [{"id": "S", "direction": "x", "mass": 150, "height": 8, "period": 0.4,
                    "damping": 0.05}]}])
tower = found.soil_structure[0].structures[0]
print(tower.period, tower.lengthening, tower.damping)

s = Structure(units="kN-m", dim=3)
s.node(1, (0, 0, 0))
s.base_springs(100, (1,), **ground, frequency=1 / tower.period)
```

**Depósitos.**

```python
from mamut_engine import tanks

found = tanks.run(units="kN-m", walls=[{
    "id": "reservoir", "radius": 10.15, "height": 6, "young": 28e6, "poisson": 0.2,
    "thickness": 0.3, "base": "hinged",
    "loads": [{"id": "water", "liquid": {"unit_weight": 9.81}}],
    "cases": [{"id": "full", "factors": [{"load": "water", "factor": 1.4}]}]}])
print(found.tank_walls[0].hoop_tension)  # kN/m, con su profundidad y su caso
```

**Vigas mixtas.** La losa y la viga deslizan entre sí lo que ceden los conectores.

```python
from mamut_engine import composite_beams

found = composite_beams.run(units="kN-m", beams=[{
    "id": "floor", "length": 12,
    "upper": {"modulus": 31e6, "area": 0.3, "inertia": 4.225e-4, "centroid": 0.465},
    "lower": {"modulus": 210e6, "area": 8.45e-3, "inertia": 2.313e-4, "centroid": 0.2},
    "connectors": [{"stiffness": 300e3, "strength": 330}],
    "supports": [{"at": 0}, {"at": 12}],
    "loads": [{"id": "live", "uniform": [{"force": -14}]}]}])
print(found.composite_beams[0].loads["live"].largest_deflection.value)
```

**Silos.**

```python
from mamut_engine import silos

found = silos.run(units="kN-m", silos=[{"id": "grain", "diameter": 8, "height": 24, "states": [
    {"id": "fill", "unit_weight": 8, "wall_friction": 0.32, "lateral_ratio": 0.5}]}])
print(found.silos[0].horizontal)
```

**Presas.**

```python
from mamut_engine import dams

found = dams.run(units="kN-m", dams=[{
    "id": "D", "profile": [[0, 0], [24, 0], [0, 30]], "unit_weight": 24, "water_unit_weight": 9.81,
    "sections": [{"id": "base", "level": 0, "friction": 0.8, "cohesion": 100}],
    "loadings": [{"id": "usual", "headwater": 28, "uplift": "full"}],
    "combinations": [{"id": "usual", "loading": "usual",
                      "factors": {"weight": 1, "headwater": 1, "uplift": 1},
                      "limits": {"sliding": 1.5, "overturning": 1.2, "compression": 5000}}]}])
print(found.gravity_dams[0].governs)
```

**Cuerpos por elementos finitos.** Una presa de tierra de caras verticales, de 8 m de ancho, con agua
a 10 y a 2 m. `exits` es la cara por donde el agua puede salir al aire.

```python
from mamut_engine import solids

found = solids.run(
    units="kN-m",
    mesh={"domain": "plane_strain", "thickness": 1,
          "blocks": [{"id": "low", "shape": "quad4", "material": "silt", "divisions": [16, 4],
                      "corners": [[0, 0], [8, 0], [8, 2], [0, 2]]},
                     {"id": "high", "shape": "quad4", "material": "silt", "divisions": [16, 16],
                      "corners": [[0, 2], [8, 2], [8, 10], [0, 10]]}],
          "places": [{"id": "upstream", "line": [[0, 0], [0, 10]]},
                     {"id": "downstream", "line": [[8, 0], [8, 2]]},
                     {"id": "open", "line": [[8, 2], [8, 10]]}]},
    seepage={"materials": [{"id": "silt", "conductivity": 1e-6}], "water_unit_weight": 9.81,
             "flows": [{"id": "steady", "free_surface": True, "exits": ["open"],
                        "heads": [{"place": "upstream", "head": 10},
                                  {"place": "downstream", "head": 2}]}]})
flow = found.solids.seepage[0]
print(flow.discharges["upstream"])  # m³/s; Dupuit: k (10² − 2²) / (2 · 8) = 6e-6
```

**Cables.**

```python
from mamut_engine import cables

found = cables.run(units="kN-m", networks=[{
    "id": "stay",
    "nodes": [{"id": "a", "position": [0, 0, 0], "fixed": ["x", "y", "z"]},
              {"id": "b", "position": [50, 0, 0]},
              {"id": "c", "position": [100, 0, 0], "fixed": ["x", "y", "z"]}],
    "members": [{"id": "left", "kind": "cable", "nodes": ["a", "b"], "ea": 42e3,
                 "unstressed_length": 50.5, "weight": 0.02},
                {"id": "right", "kind": "cable", "nodes": ["b", "c"], "ea": 42e3,
                 "unstressed_length": 50.5, "weight": 0.02}],
    "loads": [{"id": "P", "nodes": [{"node": "b", "force": [0, 0, -10]}]}],
    "cases": [{"id": "dead", "weight_factor": 1, "constant": [{"load": "P", "factor": 1}]}]}])
print(found.cable_networks[0].members[0].tension)
```

**Líneas eléctricas.**

```python
from mamut_engine import power_lines

found = power_lines.run(
    units="kN-m",
    conductors=[{"id": "drake", "ea": 32e3, "weight": 0.01597, "diameter": 0.02814,
                 "expansion": 1.89e-5}],
    weathers=[{"id": "calm", "temperature": 15}, {"id": "hot", "temperature": 75}],
    lines=[{"id": "valley", "conductor": "drake",
            "towers": [{"id": "T1", "position": [0, 0, 20]},
                       {"id": "T2", "position": [260, 0, 45]}],
            "stringing": {"weather": "calm", "tension": 28},
            "states": [{"id": "hot", "weather": "hot"}]}])
print(found.power_lines[0].states[0].spans[0].tension)  # horizontal, kN
```

## Ejes, unidades y signos

La entrada exige `units: "SI"` y `model.axes: "Z-up"`: terna diestra, X-Y
horizontal y Z hacia arriba. D2 usa el plano XY, Z=0, y activa Ux, Uy, Rz;
no hay transformación implícita al plano XZ. El ejemplo carga en −Y, no en −Z.

En este ejemplo estructural se usan m, kg, s, N, N·m, Pa y rad: E en N/m²,
A en m² e I en m⁴. El documento no convierte unidades ni signos; `Structure` y las
áreas sin estructura sí convierten, con `units`. Los
vectores nodales de resultados tienen siempre seis posiciones
`[Ux, Uy, Uz, Rx, Ry, Rz]`; Uy ocupa 1 y Rz ocupa 5 aunque D2 solo active tres
GDL. Traslaciones en m, rotaciones en rad, reacciones en N y N·m. Los GDL
inactivos conservan ceros; consulta las identidades nodales para distinguirlos.
Rz positivo gira de X hacia Y.

Para el miembro horizontal del fixture, el eje local x va de i a j (+X).
Las acciones locales de extremo D2 siguen
`[Fx_i, Fy_i, Mz_i, Fx_j, Fy_j, Mz_j]`; no se deben confundir con los esfuerzos
de sección `stations[].forces_local` (`N,Vy,Vz,T,My,Mz`, cara positiva).

## Resultados y procedencia

`run()` devuelve `Results` solo para `ok` o `warning`; revisa siempre
`diagnostics`. `partial` distingue documentos fallidos o incompletos importados.
`to_json()` conserva los bytes de texto originales del motor y `to_dict()`
produce una copia independiente. El documento conserva casos, combinaciones,
modos, envolventes, convergencia, identidades y diagnósticos. En este voladizo
se leen desplazamientos y reacciones desde el caso por nombre y nodo por ID.

La procedencia incluye `engine_version`, `contracts`, `methods`, `target`,
`git_commit` e `input_sha256`. Un `git_commit` nulo significa **DESCONOCIDO**;
no se completa con un valor supuesto. La huella del input es RFC 8785/JCS
calculada por Rust, no el hash de `Model.to_json()`. Si cambia el modelo
vinculado, los accesos al resultado lanzan `StaleResultsError` (`PY-E-STALE`):
vuelve a ejecutar y conserva la entrada utilizada. Importar resultados sin
modelo conserva la procedencia declarada, sin autenticarla.

`to_arrays()` proporciona listas sin dependencias adicionales; `to_numpy()`
requiere NumPy y devuelve copias `float64` en orden C con memoria propia.
Cada bloque conserva `path`; cada tabla, `row_ids`, `dofs`, `units`, `shape`
y `frame`. No mezcles casos ni presupongas que un ID es un índice. pandas
es opcional para presentación y no forma parte de las dependencias del motor.

## Errores y explicación

```python
try:
    results = me.run(model, lang="es")
except me.EngineError as error:
    print(error.code, error.severity, error.entities, error.cause, error.details)
    print(error.diagnostics)
    try:
        print(me.explain(error.code, lang="es"))
    except me.InvalidInputError:
        print("Sin entrada en el catálogo Rust; consulta cause y details")
    # document conserva la salida fallida si existe; results permite inspeccionarla.
    # Ninguna de las dos propiedades garantiza una solución utilizable.
    raise
```

`EngineError` es la base Python. Conserva el código y los diagnósticos Rust;
`document` y `results` pueden ser `None`. Los errores de frontera añaden rutas
en `details`. `explain()` consulta el catálogo local; un código desconocido,
incluidos los códigos locales Python sin entrada Rust, produce `InvalidInputError`.

| Código | Interpretación / clase habitual |
| --- | --- |
| `API-E-INPUT` | Entrada inválida, `InvalidInputError` |
| `ENG-E-0009` | Contrato incompatible, `Unsupported` |
| `ENG-E-0013` | Método/operación no soportado, `Unsupported` |
| `ENG-E-0006` | Inestabilidad/singularidad, `Unstable` |
| `ENG-E-0007` | No convergencia, `NotConverged` |
| `API-I-CANCELLED` | Cancelación cooperativa, `Cancelled` / `CancelledError` |
| `ENG-E-0012` | Fallo interno contenido, `InternalEngineError` |
| `PY-E-STALE` | Cambió el input vinculado, `StaleResultsError` |
| `PY-E-NUMPY` | Falta NumPy para la exportación, `MissingNumPyError` |

`AnalysisError` agrupa fallos de análisis, incluidas `Unstable` y
`NotConverged`. No conviertas una excepción o un resultado parcial en éxito.

## Notebooks reproducibles

El **manual** es una serie de cuadernos con un índice, [manual.ipynb](../notebooks/manual.ipynb).
Explica cada método con su fórmula, un ejemplo y una comprobación, y dibuja los resultados:

| Cuaderno | Qué trata |
| --- | --- |
| [01](../notebooks/manual_01_fundamentos.ipynb) | Unidades, ejes, rigidez, cargas, pórticos, pisos y láminas |
| [02](../notebooks/manual_02_dinamica_y_segundo_orden.ipynb) | Modos, espectro, historia lineal, P-Delta y pandeo |
| [03](../notebooks/manual_03_hormigon.ipynb) | Hormigón: vigas, columnas, muros, losas, flechas, bielas y tirantes |
| [04](../notebooks/manual_04_edificio.ipynb) | Un edificio en 3D, de las cargas a las comprobaciones |
| [05](../notebooks/manual_05_no_lineal.ipynb) | Fibras, rótulas, muros que se fisuran, pushover, aisladores y FNA |
| [06](../notebooks/manual_06_acero_mixtas_y_mamposteria.ipynb) | Acero, uniones, vigas mixtas y mampostería |
| [07](../notebooks/manual_07_suelo.ipynb) | Cimentaciones, muros de contención, pilotes, taludes y licuefacción |
| [07b](../notebooks/manual_07b_ensayos_y_mejora.ipynb) | Ensayos, drenes y precarga, columnas de grava, desembalse rápido y estructura sobre suelo blando |
| [08](../notebooks/manual_08_obras_especiales.ipynb) | Depósitos, silos, presas, cables, sólidos, etapas y vibraciones |
| [09](../notebooks/manual_09_uso.ipynb) | Python, JSON, TOML, línea de comandos y Rust |
| [10](../notebooks/manual_10_comparacion.ipynb) | Resultados y tiempos frente a otros programas |
| [11](../notebooks/manual_11_lo_que_falta.ipynb) | Límites del motor y del manual |

El manual necesita NumPy y matplotlib, y el archivo `manual_comun.py` de su carpeta. Hay además tres
cuadernos cortos sobre el transporte de datos:

1. [Modelo 2D básico](../notebooks/01_modelo_2d_basico.ipynb): ejecuta Rust y
   compara Uy con `P·L³/(3·E·I)` usando los parámetros del propio fixture.
2. [Barrido paramétrico](../notebooks/02_barrido_parametrico.ipynb): usa
   `mamut_engine.experiments.sweep`, verifica linealidad y la forma cerrada.
3. [Resultados, NumPy y pandas](../notebooks/03_resultados_numpy_pandas.ipynb):
   conserva IDs, GDL y unidades; si falta alguna biblioteca opcional lo indica
   y continúa con listas.

La comparación de estos tres usa P con signo (−12 N en el original), L=4 m, E=200 Pa,
I=3 m⁴. Para P negativa, Uy es negativa. La tolerancia relativa `1e-9`, sin
tolerancia absoluta, deja margen al redondeo binary64 de este pequeño sistema;
no es un umbral de aceptación de proyectos ni se extrapola a otros modelos.

Con `nbclient`, `nbformat` e `ipykernel` ya provisionados en el mismo entorno
Python que consume la wheel, desde la raíz:

```bash
python bindings/python/notebooks/run_notebooks.py                                             # todos
python bindings/python/notebooks/run_notebooks.py bindings/python/notebooks/manual_07_suelo.ipynb  # uno
```

El ejecutor usa ese intérprete, ejecuta cada notebook en un kernel nuevo y
termina con error si falla una celda. No instala dependencias ni guarda outputs
en el repo. NumPy y pandas tampoco se instalan automáticamente.

## Licencia y contribuciones

Modelo dual **AGPL-3.0-only + licencia comercial**. La AGPL permite usos
comerciales cumpliendo sus términos; no impone una condición de uso no
comercial. Consulta [LICENSE](../../../LICENSE) y [NOTICE](../../../NOTICE).
Titular: **MAMPRO SAS**, confirmado en
[ADR-001, 2026-10-15](../../../docs/adr/ADR-001-fundacionales.md).
Contacto: **mampro.proyectos@gmail.com**.

El texto de la licencia comercial y el texto del CLA están **PENDIENTES** de
redacción/revisión legal; esta guía no los sustituye ni concede términos
comerciales nuevos. El documento de proceso [CLA.md](../../../docs/CLA.md)
existe en `docs/`, y la regla de contribución está en
[CONTRIBUTING.md](../../../CONTRIBUTING.md). El registro de firmas y su control
automatizado siguen PENDIENTES según ese documento.

Para proponer métodos, sigue el
[procedimiento comunitario](PROCEDIMIENTO_COMUNITARIO.md). La prueba con un
usuario real de Jonathan («gate usuario»), el smoke de una wheel
publicada/candidata en entorno limpio con capturas y la publicación PyPI
siguen **PENDIENTES**; la evidencia local está en
[ENG-PY-008](../../../provenance/ENG-PY-008.md).
