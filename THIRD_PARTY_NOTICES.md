# Third-party notices

Massif translates or adapts parts of the following software. Their notices follow.

## cloud-lab

https://github.com/lovisdotio/cloud-lab: the light model of the Render side's clouds (`crates/massif-render/src/trace.wgsl`: its phase of three lobes, its orders of multiple scattering, its fill by height and openness to the sky) and the Perlin-Worley noise they are shaped from (`crates/massif-render/src/cloud_noise.rs`).

```
MIT License

Copyright (c) 2026 Lovis Odin

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Matlas, by Archietect

https://github.com/Prometheus-Laboratories/Matlas: a fork of Massif. Taken or adapted from it: Minecraft 26.4's data (`crates/massif-anvil`), whole rows on computers with two graphics cards (`crates/massif-app/src/whole_rows.rs`), palettes of mixed entries (`crates/massif-legacy/src/minecraft`), movement keys by place (`crates/massif-app/src/keymap.rs`), the blocks of imported worlds in 3D (`crates/massif-app/src/view3d.rs`), the floor of flat worlds and water over open caves (`crates/massif-core`), and French texts.

Copyright (C) 2026 Archietect

Licensed under the GNU General Public License, version 3 or (at your option) any later version (GPL-3.0-or-later), as Massif itself: https://www.gnu.org/licenses/gpl-3.0.html.

## Dynamic Trees

https://github.com/DynamicTreesTeam/DynamicTrees: the shapes of its trees (`crates/massif-core/assets/dynamic_trees`) and the way it grows them when a world is generated (`crates/massif-core/src/treegen/dynamic.rs`).

```
MIT License

Copyright (c) 2025 DynamicTreesTeam

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```
