#!/usr/bin/env bash
# Builds the browser game into web/dist: the WebAssembly module (game and renderer), the TypeScript page code and
# the static files. Needs Rust with the wasm32-unknown-unknown target, wasm-bindgen-cli matching Cargo.lock, and
# Node (for esbuild). vercel-install.sh fetches all of them.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$PWD/.tools:$HOME/.cargo/bin:$PATH"
ROOT=..
OUT=dist

cargo build --manifest-path "$ROOT/Cargo.toml" --release --target wasm32-unknown-unknown -p afterglow-web

rm -rf "$OUT"
mkdir -p "$OUT/pkg"
wasm-bindgen --target web --out-dir "$OUT/pkg" "$ROOT/target/wasm32-unknown-unknown/release/afterglow_web.wasm"
# Type declarations for the TypeScript checker (src/pkg is generated, not committed).
mkdir -p src/pkg && cp "$OUT"/pkg/*.d.ts src/pkg/ && rm "$OUT"/pkg/*.d.ts
if command -v wasm-opt >/dev/null; then
  for f in "$OUT"/pkg/*.wasm; do
    if wasm-opt -O3 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals \
        --enable-reference-types --enable-multivalue "$f" -o "$f.opt"; then
      echo "wasm-opt: $(basename "$f") $(stat -c%s "$f") -> $(stat -c%s "$f.opt") bytes"
      mv "$f.opt" "$f"
    else
      echo "wasm-opt failed on $(basename "$f"); shipping it unoptimised" >&2
      rm -f "$f.opt"
    fi
  done
fi

npx esbuild src/main.ts --bundle --format=esm --minify --target=es2022 --outfile="$OUT/main.js" --external:./pkg/*
cp index.html style.css hero.jpg "$OUT/"

# Content-hashed names, so a browser that cached an older build never pairs new page code with an old module.
HASH=$(cat "$OUT"/pkg/* | sha256sum | cut -c1-10)
mv "$OUT/pkg" "$OUT/pkg-$HASH"
sed -i "s#\./pkg/#./pkg-$HASH/#g" "$OUT/main.js"
grep -q "pkg-$HASH/" "$OUT/main.js" || { echo "pkg rename missed an import" >&2; exit 1; }
MAIN_HASH=$(sha256sum "$OUT/main.js" | cut -c1-10)
mv "$OUT/main.js" "$OUT/main-$MAIN_HASH.js"
CSS_HASH=$(sha256sum "$OUT/style.css" | cut -c1-10)
mv "$OUT/style.css" "$OUT/style-$CSS_HASH.css"
sed -i "s#\"main\.js\"#\"main-$MAIN_HASH.js\"#g; s#\"style\.css\"#\"style-$CSS_HASH.css\"#g" "$OUT/index.html"
grep -q "main-$MAIN_HASH.js" "$OUT/index.html" && grep -q "style-$CSS_HASH.css" "$OUT/index.html" || { echo "asset rename missed index.html" >&2; exit 1; }

echo "built $(du -sh "$OUT" | cut -f1) into web/$OUT"
