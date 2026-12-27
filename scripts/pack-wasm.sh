#!/usr/bin/env bash
# Packs the engine that scripts/build-wasm.sh built, with the version of its commit, for every
# application to install the same file: mamut-engine-wasm-<version>-g<commit>.tgz
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
out=${1:?Usage: pack-wasm.sh <output-directory>}
[[ -z $(git status --porcelain) ]] || {
    printf 'Commit first: the package takes the name of the commit.\n' >&2
    exit 1
}
commit=$(git rev-parse HEAD)
export MAMUT_ENGINE_GIT_COMMIT=$commit
bash scripts/build-wasm.sh
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cp -r crates/engine-wasm/{README.md,js,pkg,package.json} "$scratch/"
python3 -I - "$scratch/package.json" "$commit" <<'P'
import json, sys
path, commit = sys.argv[1:]
package = json.load(open(path))
package["version"] += f"-g{commit[:12]}"
package["gitHead"] = commit
json.dump(package, open(path, "w"), indent=2, ensure_ascii=False)
P
mkdir -p "$out"
npm pack "$scratch" --pack-destination "$out" --ignore-scripts
