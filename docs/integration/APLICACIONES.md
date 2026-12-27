# Cómo se conecta una aplicación al motor

El motor calcula. La aplicación pone los datos, el dibujo y los informes. Una norma es un paquete
aparte, que escribe factores en la entrada del motor y lee sus resultados.

Cada aplicación guarda en su raíz un `engine-usage.json`. Dice qué toma del motor, qué calcula ella
todavía y qué deja fuera. El motor lo compara con lo que tiene de verdad, sin otra lista que mantener:
usa su registro de métodos, elementos y leyes, y los esquemas `engine-input/1` y `results/1`.

```json
{
  "schema": "engine-usage/1",
  "app": "mi-aplicacion",
  "features": [
    {"id": "estatico", "uses": ["method:linearStatic", "input:model.members", "results:cases.nodes"]},
    {"id": "espectro-de-un-registro", "own": ["src/calculations/record-spectrum.ts"],
     "missing": ["method:recordSpectrum"]},
    {"id": "malla", "own": ["src/calculations/mesh.ts"], "why": "Prepara el dibujo, no calcula resistencia."}
  ],
  "not_used": [{"path": "method:silos", "why": "Fuera del producto."}]
}
```

## Qué es una ruta

- `method:`, `element:` o `law:`, y un nombre de `capabilities/1`. Un método puede seguir con los campos de
  sus opciones: `method:connections.base_plates.anchorage`.
- `input:` o `results:`, y los nombres de los campos desde la raíz del contrato, unidos por puntos:
  `input:model.members.load_point`. Las listas no llevan nombre, `*` es cualquier clave de un mapa y
  `=valor`, al final, pide uno de los valores de un campo.

## Qué avisa

| Aviso | Qué ha pasado | Qué hacer |
| --- | --- | --- |
| `already_available` | El motor ya tiene lo que estaba en `missing` | Tomarlo del motor y borrar el cálculo propio |
| `undecided_area` | El motor tiene un método o un bloque que la aplicación no nombra | Usarlo, o ponerlo en `not_used` con su motivo |
| `unknown_path` | La aplicación nombra algo que este motor no tiene | Corregir la ruta, o pasarla a `missing` |
| `undeclared_use` | Un modelo de la aplicación lleva algo que nadie declaró | Declararlo en su función |
| `contradiction` | Una ruta se usa y a la vez se deja fuera | Quitarla de uno de los dos sitios |
| `incomplete_feature`, `repeated_feature` | A la declaración le falta algo o repite un `id` | Completarla |

No puede ver una fórmula que nadie declaró. Por eso los cálculos propios van en una sola carpeta, y una
prueba de la aplicación comprueba que cada archivo de esa carpeta está en algún `own`.

## Cómo se ejecuta

- CLI: `mamut-engine usage engine-usage.json modelo-1.json modelo-2.json`. Sale con 0 sin avisos y con 2 si
  los hay.
- JavaScript: `check_usage(texto, [modelos])` de `mamut-engine-wasm/wasm`.
- Python: `mamut_engine.check_usage(declaracion, modelos)`.
- Rust: `engine_api::check_usage`.

Los modelos son los que la aplicación escribe en sus propias pruebas.

## Actualizar el motor

`scripts/pack-wasm.sh <carpeta>` empaqueta el motor del commit actual. El archivo lleva el commit en su
versión, `mamut-engine-wasm-0.1.0-g<commit>.tgz`, así que dos paquetes distintos nunca se llaman igual y
todas las aplicaciones instalan el mismo. Tras cambiarlo, la comprobación dice qué sobra y qué es nuevo.
