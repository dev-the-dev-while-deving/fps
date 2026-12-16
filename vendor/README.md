# Copied crates

`apex-render` (the pixel-art renderer on wgpu) and `apex-spec` (the data formats it draws, which it needs to
build) were copied from [apex-garage](https://github.com/dev-the-dev-while-deving/apex-garage) at commit
`abfa3b80ffd10099192b7a8d3fb20810e6795439`, so this game no longer depends on that repository and can change
the renderer freely. Only the sources, shaders, presets and assets were copied; apex-garage's examples and
tests stayed there. Changes made here do not flow back to apex-garage, nor its later changes here.
