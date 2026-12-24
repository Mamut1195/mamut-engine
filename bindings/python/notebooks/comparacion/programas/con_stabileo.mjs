// Proceso de Node para con_stabileo.py: una petición JSON por línea, una respuesta por línea.
import { createInterface } from "node:readline";
import { performance } from "node:perf_hooks";
import { pathToFileURL } from "node:url";

const { initStabileoEngine, version } = await import(pathToFileURL(process.argv[2]));
const motor = await initStabileoEngine();
console.log(JSON.stringify({ version }));
for await (const linea of createInterface({ input: process.stdin })) {
  const { metodo, args } = JSON.parse(linea);
  try {
    const antes = performance.now();
    const resultado = motor[metodo](...args);
    console.log(JSON.stringify({ resultado, segundos: (performance.now() - antes) / 1000 }));
  } catch (e) {
    console.log(JSON.stringify({ error: `${e.name}: ${e.message}` }));
  }
}
