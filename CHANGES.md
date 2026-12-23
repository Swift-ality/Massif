# Dynamic Trees support, and what the Extension API needs for it

This branch lets Massif's tree generator grow the trees of the
[Dynamic Trees](https://github.com/DynamicTreesTeam/DynamicTrees) mod, in the
mod's own blocks, with no object layer to make and no schematic to bring from
the game. The code is one commit on top of `15adc0ce`; this file is a
second one, to drop when merging. The feature is off until the user asks for it.

It had to change Massif itself, because an extension cannot do this today. It
is meant as a working reference: **part 1** is what an extension needs from the
API to do the same, **part 2** is what this branch changes.

## Part 1: what to add to the Extension API

Today an extension can register one hook, `massif.on_export_chunk`. It reads
the finished chunk and adds NBT at its root. It changes no block, and nothing
runs before the export. Dynamic Trees needs the following.

| # | Feature | Needed? | What this branch does instead |
|---|---|---|---|
| 1 | Register a tree engine | Required | `Engine::Dynamic`, `treegen/dynamic.rs` |
| 2 | Read the package's own data files | Required | `include_str!` of `assets/dynamic_trees/*.txt` |
| 3 | Rules for a mod's blocks at export | Required | sets of states in `ExportContext` |
| 4 | Say how a mod's blocks turn | Required | `coredir` in `transform_state` |
| 5 | Say what a mod's blocks look like | Required for the views | `dynamic::look`, `tree_view.rs` |
| 6 | A choice in the interface | Recommended | checkbox and buttons in Grow trees, Populate |
| 7 | Behaviour without the extension | Required | not needed, it is built in |

Names and shapes below are proposals. Nothing in this part exists yet.

### 1. Register a tree engine

This is the main one. An extension gives a function that grows one tree from
the species' settings:

```lua
massif.register_tree_engine({
	id = "dynamic",            -- oak@dynamic in scripts
	name = "Dynamic Trees",
	namespace = "dynamictrees",
	supports = function(params) return true end,
	crown = function(params) return 6.0 end,
	grow = function(params, rng)
		return {
			size = { 9, 12, 9 },
			anchor = { 4, 1, 4 },
			palette = { "minecraft:air", "dynamictrees:oak_branch[radius=8]" },
			blocks = {}, -- palette indices: x first, then z, then y
		}
	end,
})
```

- **`params`** is `TreeParams`, read only: at least `height`, `trunk`, `wood`,
  `leaves`, `form`, `scale`, `block_set` and `seed`.
- **The result** is an `ObjectDef`. Block states are free text, so a mod's
  blocks already work in it.
- **`supports`** says which species the engine can grow. The others must fall
  back to `Rules`. Here palms, dead trees, bushes, pale oak and azalea do.
- **`crown`** gives the radius of the crown, so that trees are spaced properly.
  The mod's trees are wider than the game's.
- **The same settings and seed must give the same tree.** The random numbers
  should come from Massif (`rng`), not from `math.random`.
- **It runs in the editor**, for the preview and when a layer is grown, not
  only at export. The grown trees can be kept in the map as they are now, so
  the export need not call Luau for each tree.

Everything that uses species then works by itself: the brush, the Forest node,
Populate, vegetation groups and scripts. In the code, `Engine` is a closed enum
matched in `treegen::grow`, `Species::crown` and `species::find`. It would need
a variant naming an extension's engine, saved in the map as `<package>:<id>`.

This probably wants a permission of its own, for example `trees.engines`.

### 2. Read the package's own data files

The shapes are 11 text files. `require` and file access are off in an
extension, so they would have to be pasted in `main.luau`. A read-only
`massif.read_text("shapes/oak.txt")`, limited to the package's folder, is
enough. `docs/workshop-design.md` already plans that access.

### 3. Rules for a mod's blocks at export

Overlapping trees and the ground are settled in `stand_objects`, after the
trees are grown. The mod checks its trees in the game, so three rules matter:

- **Protected blocks.** Nothing may replace a branch, a trunk shell or the soil
  under a trunk. A cut branch makes the mod drop part of the tree.
- **Weak blocks.** The mod's leaves only take the place of air and plants,
  never of another tree.
- **Soil that follows the ground.** The block under the trunk becomes the
  mod's version of the block already there: `grass_block` becomes
  `rooty_grass_block`, `sand` becomes `rooty_sand`, and so on.

They can be declared once and need no code per chunk:

```lua
massif.block_rules({
	protect = { "dynamictrees:*_branch", "dynamictrees:trunk_shell", "dynamictrees:rooty_*" },
	only_in_air = { "dynamictrees:*_leaves" },
	ground = {
		marker = "dynamictrees:rooty_dirt",
		becomes = function(state) return "dynamictrees:rooty_dirt" end,
	},
})
```

`becomes` is called once per block of the map's palette, when the export
starts. A block hook at export (`chunk:set_block`) would not replace these
rules: a tree crosses chunks, and by then the overlaps are already settled.

### 4. Say how a mod's blocks turn

Objects are turned and mirrored when they are placed. `transform_state` knows
the game's properties, not a mod's. Dynamic Trees' trunk shells have `coredir`,
the side the trunk is on (`n`, `nw`…). A declaration is enough:

```lua
massif.block_property("dynamictrees:trunk_shell", "coredir", "compass")
```

Without it, trunks wider than one block are broken as soon as they are turned.

### 5. Say what a mod's blocks look like

The mod draws its branches by code, so they have no model that Massif can read.

- **An alias** to a block of the game, for the map's colours, the 3D view and
  the renderer: `dynamictrees:oak_branch` looks like `minecraft:oak_wood`.
- **A width**, optional: `radius` in sixteenths of a block, so that the tree
  preview draws thin branches thin.
- **Hidden blocks**: a trunk shell is not drawn, the trunk covers it.

### 6. A choice in the interface

With engines registered, **Grow trees** can list them by itself. Two more
things made a large difference in use:

- one button that switches every species of the map, and the trees already on
  it, to the engine and back, as one undo step (`species::set_dynamic`);
- the same choice in Populate.

A general "Tree engine" choice in both places would do for any extension, so
extensions need no interface code of their own.

### 7. Behaviour without the extension

- A map made with the extension must open without it. Keep the grown trees, say
  which package is missing, and do not regrow them.
- Growing that species again without the extension should fall back to `Rules`,
  with a warning.
- The export should name the mod the world needs, and warn when the version
  exported to has no build of it. The manifest's `mods` could carry the
  versions.

### Suggested order

1. Engine (1) with data files (2): trees grow and show in every tool.
2. Export rules (3) and turning (4): the trees are whole in the game.
3. Looks (5) and missing extension (7).
4. The choice in the interface (6).

With 1 to 4 done, `treegen/dynamic.rs` can be ported to Luau as an extension,
and the parts of this branch in Massif's own code can go.

## Part 2: what this branch changes

### For the user

- **Grow trees ▸ Dynamic Trees ▸ Use the mod** grows a species as the mod's.
- **Dynamic Trees for every species** switches the whole map, and back.
- **Populate** has the same choice. Scripts write `oak@dynamic`.
- 11 trees: oak, swamp oak, birch, tall birch, spruce, mega spruce, jungle,
  mega jungle, acacia, dark oak, cherry.

### In the code

| File | Change |
|---|---|
| `massif-core/src/treegen/dynamic.rs` | New: the mod's own world generation ported to Rust |
| `massif-core/assets/dynamic_trees/` | The mod's shapes (JoCodes) and its MIT licence |
| `massif-core/src/treegen.rs` | `Engine::Dynamic` |
| `massif-core/src/species.rs` | `set_dynamic`, `is_dynamic`, crowns, layers spaced again |
| `massif-core/src/populate.rs` | `Settings::dynamic_trees` |
| `massif-core/src/objects.rs` | Turning `coredir`, colours |
| `massif-anvil/src/chunk.rs` | Protected wood, weak leaves, soil of the ground |
| `massif-assets/src/lib.rs`, `massif-render/src/materials.rs` | The game's looks for the mod's blocks |
| `massif-app/src/` | Grow trees, Populate, the tree preview |

### What was checked

- Tests added: `a_map_switches_to_dynamic_trees_and_back`,
  `species_grow_as_dynamic_trees`, `populate_grows_dynamic_trees`,
  `dynamic_trees_stand_whole_on_their_soil`, and those of `dynamic.rs`.
- In the game, on NeoForge 1.21.1 with Dynamic Trees 1.7.2: the world loads
  with no unknown block. After about 30 minutes' worth of random ticks, none of
  10,113 branches, 3,565 trunk shells and 210 soils was lost or changed. 8 of
  51,362 leaves were gone and 1,064 had grown.
- The whole test suite was run on Linux on `15adc0ce`. 1,116 tests of the app
  pass and 5 fail. 4 of them fail on `15adc0ce` without this branch too:
  `the_tools_rows_line_up`, `every_panel_fits_the_narrowest_sidebar`,
  `the_help_opens_and_searches` and `the_menus_do_what_they_say`. The fifth,
  `popovers_are_ready_with_the_summary_and_brushes`, ran out of time in the
  whole run and passes alone. The other crates' tests pass. Clippy gives no
  warning in the code this branch adds.
- The test in the game above was made with the branch as it was on `18e58c65`.

### Not checked, and known limits

- Felling a tree, and playing on 1.20.1 and 26.1.2, were not tried.
- Without the mod, or on a version it has no build for, the trees are missing.
- The mod treats mega spruce, mega jungle, tall birch and swamp oak as common
  trees of their wood when they grow or seed.
- The World 3D view draws branches as whole blocks. Only the tree preview has
  their real width.
- The new texts of the interface are in English only.
- A Forest node must be applied again to space its trees for the new crowns.
