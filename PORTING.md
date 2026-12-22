# Porting progress

Milestones are defined in [the project plan](docs/plan.md), recovered from Claude's
`a-long-time-ago-vast-abelson.md` plan. Numbers below come from `ih-tools`
runs against a local install. No game data is stored in this repository.

## M0. Foundations (done)

- Workspace, licence, CI for Windows, Linux and macOS.
- `ih-vfs`: `.big` reader and the original's file priority rules, ported from
  `Win32BIGFileSystem.cpp`, `ArchiveFileSystem.cpp`, `ArchiveFile.cpp` and `FileSystem.cpp`:
  - loose files beat archives;
  - archives mount per folder, recursively, in case-insensitive path order;
  - first archive wins, except `-mod` archives, which overwrite (so within a mod
    folder the last one wins);
  - archive directory listings always recurse;
  - extension-less files inside archives cannot be opened.
- Mod profiles (`profiles/*.toml`), covering Contra's selectively enabled `.ctr` packs.
- `ih-ini` (started early): exact port of `INI::readLine`, `strtok` tokenising, and a
  structural parser with the nested-block table (`crates/ih-ini/src/structure.rs`).
- `ih-tools`: `installs`, `archives`, `ls`, `which`, `extract`, `cat`, `scan`.

### Results

| Data | Archives | Files | INI files | INI lines | Top-level blocks | Module classes used | Structure problems |
|---|---|---|---|---|---|---|---|
| Stock Zero Hour + Generals | 38 | 25,303 | 222 | 569,871 | 14,017 | 205 | 0 |
| Contra X Beta 2 | 52 | 37,888 | 460 | 1,178,304 | 31,626 | 203 | 0 |

Mounting takes about 0.1 s and a full INI scan about 0.35 s (release build).

### Findings to carry forward

- `Data\INI\Default\ButtonSets.ini` ships in both games' archives but no code loads it
  (there is no `ButtonSet` block). `scan` skips it until the load-order manifest exists.
- Both installs contain an empty `launcher\MapsZH.big`. The original's recursive search
  mounts it ahead of the root `MapsZH.big`; harmless because it is empty.
- Duplicate `CommandSet` names are a fatal error in the original (`ControlBar.cpp`),
  while duplicate `Object`s parse on top of each other. To be decided in M1 whether to
  keep the error or downgrade it to a warning. (Still open: decided when definitions are
  built into templates in M4.)

## M1. Data layer (done)

- **Schema from the source.** `ih-schemagen` reads the original C++ and generates
  `crates/ih-ini/src/schema/generated.rs`: 285 field tables, 3,093 field definitions,
  all 223 module names resolved through class inheritance, and 121 name lists (including
  those in the WWVegas libraries). Regenerate with
  `cargo run -p ih-schemagen -- reference/ea-zh/GeneralsMD/Code crates/ih-ini/src/schema/generated.rs`.
- **Field validation.** Every field resolves to its exact C++ definition, following
  `initFromINIMulti` (tables in order, first match wins, catch-all entries).
- **Values** (`crates/ih-ini/src/values.rs`). Ports of every value parser in the schema (the
  generic `INI::` ones and about 100 specialised module, draw and UI parsers), checked by a
  test that fails if a regenerated schema adds one that is not ported. They keep the
  original's tokenising (`strtok` separator sets, quoted strings), `sscanf`-style numbers, and unit conversions (milliseconds to whole frames,
  degrees to radians, per-second to per-frame). File-local `static` parsers are matched
  by source file, because several files reuse names like `parseOCL`. Original quirks are
  kept, e.g. `parseDebrisObjectNames` skips every second name.
- **Load order** (`crates/ih-ini/src/load_order.rs`). The exact startup sequence from
  `GameEngine::init` and each subsystem's `init()`, including that GameData loads before
  `-mod` archives are mounted, files loaded on demand, and per-map `map.ini`/`solo.ini`.
  `ih-tools load-order` prints it with the archive each file comes from.
- **Strings** (`crates/ih-formats/src/strings.rs`). CSF and text STR tables, with label
  lookup, `map.str`, speech names and escape handling. `ih-tools strings` looks up labels.
- **Coverage** (`ih-tools coverage`). Reports are in `docs/coverage/`.

### Results

| Data | INI files loaded | Fields | Unknown fields | Values parsed | Invalid values | Undefined references |
|---|---|---|---|---|---|---|
| Stock Zero Hour | 215 | 386,620 | 0 | 100% | 0 | 69 |
| Contra X Beta 2 | 453 | 847,388 | 0 | 100% | 0 | 207 |

Script actions and conditions live in map files and are covered in M7.

### Findings to carry forward

- Files that ship but are never loaded: `ButtonSets.ini` and `ControlBarResizer.ini`
  (the code that loads it is commented out), `Default\Webpages.ini`, and the
  debug/demo-only `GameDataDebug`, `CommandMapDebug`, `CommandMapDemo`.
- Contra's `Data\INI\DefenseTowers.ini` is never loaded, so `AmericaBuildingDefenseLaser`
  and `AmericaBuildingDefenseGunHigh` do not exist in the game.
- Contra uses a text `Data\Generals.str`, which the engine prefers over the CSF.
- `TransitionDamageFX`'s OCL parser passes its arguments in the wrong order, so the OCL
  pointer overwrites the effect's location and the OCL itself stays null: transition OCLs
  never fire in the original. The value is parsed normally; the simulation must keep it inert.
- Stock data has real dangling references the original tolerates as null, e.g. an
  `InstantDeathBehavior` with `FX = FINAL ...` (a phase word copied from `SlowDeath`),
  `OCL = INITIAL OCL_`, and a missing `GC_Nuke_ChinaCarpetBomb` payload.
- Under Contra, stock campaign `map.ini` files name command buttons Contra renamed. The
  original treats an unknown button in a `CommandSet` as a fatal error, so those
  campaign maps would not load with Contra in either engine.

## M2. Model viewer (done)

- **W3D reader** (`crates/ih-formats/src/w3d.rs`): meshes (all prelit material variants,
  per-pass vertex materials, shaders, per-vertex colours, texture stages), hierarchies,
  raw and compressed animations (time-coded and adaptive-delta, decoded as
  `motchan.cpp` does), HLODs, boxes. Malformed objects are skipped and reported, the rest
  of the file still loads.
- **Textures** (`crates/ih-formats/src/texture.rs`): Targa (true-colour, grey,
  colour-mapped, RLE) and DDS (DXT1/3/5 and uncompressed). A `.tga` name loads the
  `.dds` of the same name first, searching `Data\<language>\Art\Textures\` then
  `Art\Textures\`.
- **Renderer** (`crates/ih-render`, wgpu): fixed-function emulation of WW3D2 on
  Direct3D 8:
  - Direct3D-style per-vertex lighting with GameData's object lights;
  - colour sources from `meshmatdesc.cpp`: vertex colours pre-multiplied, prelit meshes
    unlit;
  - texture stage 0 primary gradient and stage 1 detail colour/alpha functions;
  - alpha test (0x60) and the blend and depth states from `shader.cpp`;
  - two-sided meshes, opaque-then-translucent ordering, 4× MSAA.
- **Texture mappers**: environment (camera and world space), cheap environment, linear
  offset (scrolling), scale, grid (flipbook) and rotate.
- **Poses and animation** (`pose.rs`): hierarchy poses as `htree.cpp` builds them,
  rigid and skinned meshes, interpolation as `hrawanim.cpp`/`hcanim.cpp`.
- **House colour**: `HOUSECOLOR` meshes take the colour as material ambient and diffuse.
  `ZHCA` textures get the original's HSV hue shift on pixels whose alpha is below 255;
  `ZHCD` textures get the 16-step palette.
- **Tools**: `ih-tools models` (describe or scan all), `textures` (decode, export colour
  and alpha), `render` (one model, optional animation frame), `sheet` (a grid of models).

### Results

| Data | Model files | Meshes | HLODs | Animations | Failed objects | Textures decoded |
|---|---|---|---|---|---|---|
| Stock Zero Hour | 8,897 | 70,585 | 6,505 | 4,090 | 10 | 6,774 of 6,774 |
| Contra X Beta 2 | 12,312 | 110,633 | 9,733 | 5,312 | 10 | 10,188 of 10,188 |

Of 70,136 HLOD sub-object references in stock data, 45 name objects no file contains
(helper boxes and the like the original also skips).

### Findings to carry forward

- **Targa row order.** WWLib's `Targa::Load` stores every image bottom row first and
  uploads it as is, so for Targas v = 0 is the image's bottom row. The DDS files were
  converted to match. Decoding Targas top-down puts colours on the wrong parts.
- The five `uisabotr_*.w3d` UI animations are malformed: a channel's chunk size is 3
  bytes short. The original reads garbage from that point on.
- `GENERALSKEL`, the hierarchy for six General portrait animations, is not in the data.
- Only time-coded compressed animations occur (21 stock, 72 Contra). The adaptive-delta
  decoder is checked by a unit test only.

### Not yet done (later milestones)

- Which sub-objects show depends on model condition state (muzzle flashes, afterburners,
  upgrade parts, damage states). That comes with drawables in M4; `--hide` stands in.
- Bump-environment mapping (Contra only, 1,885 materials) draws with the original's
  no-bump-support fallback. Sine, step and zig-zag offset, screen, random and edge
  mappers are not used by stock or Contra data and draw with plain UVs.
- LOD switching by screen size (the highest-detail LOD is always used), camera-aligned
  meshes (none in stock data), specular (none in stock data), shadows, fog.
- The model viewer uses GameData's afternoon object lights; M3's map viewer uses
  per-map lighting.

To compare against the game, see [docs/reference-models.md](docs/reference-models.md).

## M3. Map viewer (implemented; visual review pending)

Map loading, terrain with blend tiles and cliffs, roads, bridges, water, trees and props,
placed objects, map lighting and a tactical camera, in a window.

### Implemented

- Map DataChunk reader, RefPack decompression, height and blend tiles, cliff UVs,
  objects, polygon triggers, world properties and time-of-day lighting.
- Terrain atlas and base, blend and extra-blend layers, static vertex lighting,
  cloud and macro textures. Placed objects use their idle draw condition, including
  night and snow variants; standing water uses the height map for shore opacity.
- **Roads** (`crates/ih-render/src/roads.rs` and `roads/topology.rs`), continued from the unfinished
  working-tree port of `W3DRoadBuffer.cpp`:
  - adjacent map road-point pairs, reverse-endpoint duplicate suppression and the
    original 0.25-unit nudge for zero-length segments;
  - original `RoadWidth` / `RoadWidthInTexture` coordinates, terrain-cell maximum
    heights, collapsed columns and the original column-removal interpolation;
  - the shared terrain static lighting, texture alpha, cloud and macro modulation,
    depth testing without depth writes;
  - road definitions keep the reverse-creation linked-list order of
    `TerrainRoadCollection`, with `DefaultRoad` inheritance and ordered field layers.
  - tee, Y, slanted and four-way junction patches, normal/tight curved corners,
    angled mitres, cross-type alpha joins and texture stacking. Endpoint groups
    replace the original's mutable linked runs; the source's geometric calculations
    and patch UVs are retained.
- **Bridges** (`bridges.rs`): posed LEFT/SPAN/RIGHT meshes, nearest-span repetition,
  fixed bridges, horizontal fitting between map points, `BridgeScale` on width and
  height, terrain lighting, texture alpha testing, depth and projected clouds.
  Endpoints use the original triangle height interpolation plus 0.25 world units.
- **Rivers** (`water.rs`, `water.wgsl`): opposite-bank strips using `RiverStart`,
  per-point heights, original texture repeats and wobble, flowing texture coordinates,
  alpha-edge texture and sparkle/noise modulation. Standing water retains soft shores.
- **Windowed viewer** (`ih-game`): winit window and wgpu surface, resizing and surface
  recovery, terrain-following tactical camera, keyboard and edge pan, drag pan/orbit,
  wheel zoom, pitch/rotation, reset and overview. Background rendering is throttled;
  minimised windows wait. `--smoke` verifies setup and three resized/animated frames
  with a hidden window.
- Map-local `map.ini` definitions are loaded after startup definitions for rendering.
- `ih-tools maps` inspects/scans maps; `map-render` renders offscreen without opening
  a window. `--at X,Y --distance N --yaw N --pitch N` selects a closer view;
  `--time-ms N` fixes animation time. `map-check` validates road/bridge/water geometry
  and referenced textures across all mounted maps without a GPU.

### Verification (14 November 2026)

- `cargo test --workspace`: 62 tests passed, covering road geometry and topology,
  definition order, bridge span layout, river banks, terrain interpolation and
  camera controls. `cargo fmt --all --check` and workspace Clippy with
  `-D warnings` passed.
- All 150 stock maps parsed with no failures or warnings (281,480 map objects).
- All 333 Contra X maps parsed with no failures or warnings (531,339 map objects).
- CPU geometry verification: 150 stock maps, zero failures/asset warnings,
  206,360 road triangles, 508,370 water triangles, 199 bridges, 121 river areas.
  Contra: 333 maps, zero failures/asset warnings, 424,690 road triangles,
  1,258,140 water triangles, 248 bridges, 174 river areas.
- Headless GPU renders inspected: stock Tournament Desert (580 placed objects),
  stock Alpine Assault (664), and Contra X Tournament Desert (756). Road textures
  resolved without warnings on all three. These are visual smoke checks, not
  comparisons against retail screenshots.
- Further renders inspected: Twilight Flame bridge close-up, Winding River with
  bridges and flowing river strips, Dark Night. Dark Night contains an undefined
  `Scorch` object template, which is reported and skipped.
- Two Winding River renders at the same fixed 5,000 ms animation time produced
  identical PNG hashes on the local GPU; changing time from 0 to 5,000 ms changed
  the image. Stock and Contra INI coverage was regenerated and remains 100% with
  zero invalid values/unknown fields and the existing 69/207 dangling references.
- Hidden-window surface/configuration and resize/render checks passed on the local
  NVIDIA RTX 3070 Laptop GPU for stock Tournament Desert, Winding River and Contra
  Tournament Desert. Visible-window presentation and input feel need user review;
  Linux/macOS runtime behaviour has not been exercised locally.

### Milestone review

- Follow [the viewer review guide](docs/map-viewer.md): compare stock and Contra
  maps against the original and check visible presentation and input feel.
- This is a map viewer: object animations still use their initial idle pose; bridge
  damage updates, gameplay lights, shadows, shroud and fog remain in later work.
  Undefined road types are reported and skipped. Complex/degenerate junctions
  need the visual comparisons in addition to geometry validation.

## M4. Simulation core (movement, locomotion, traffic and initial AI slices implemented)

- Shared data definitions now live in `ih-ini`; `ih-client` adds render-specific
  interpretations. `ih-sim` has no dependency on the renderer, client or windowing.
- New `ih-math` f32/software-transcendental boundary and `ih-sim` logic RNG port
  (`RandomValue.cpp`), original frame/phase sleepy heap and wake behaviour
  (`GameLogic.cpp`, `UpdateModule.cpp`). Scheduler ties retain heap behaviour,
  rather than adding a new FIFO/object-ID ordering.
- Ordered objects and module slots, field layers/reskins, module-tag namespaces
  and Add/Remove/ReplaceModule operations. Unknown/unimplemented gameplay remains
  a data-bearing stub reported by class.
- Ground navigation and movement slice: 10-unit A*, source cost/turn constants,
  conservative footprints, cliffs/water/static obstacles, path shortening, parsed
  per-frame locomotor values, initial steering/integration and spatial buckets.
- Initial ground hierarchy uses the source's 10x10-cell blocks, local regions,
  global component equivalence and bridge-end connections. Clearance graphs are
  cached independently, and coarse corridors narrow fine search. Disconnected
  destinations skip fine search; transient obstacles may trigger an unrestricted
  fallback. Derived caches are excluded from state hashes and explicitly
  invalidated for static edits. `nav-check --from X,Y --to X,Y` reports search work.
- Pristine bridge navigation layers from posed W3D mesh widths and map endpoints,
  connected only at end cells. Bank/deck footprint transitions, rail boundaries,
  plane heights, ground underpass clearance and bridge picking are implemented.
  `nav-check` inspects CPU-side entry clearance and bank-to-bank routes.
- Initial live traffic: geometry bounding circles, source ungrouped priority
  rules, blocked-frame tracking and delayed repathing around transient objects.
  Swept disc clipping guards the corridor integrator against tunnelling/overlap;
  headless scenarios assert no overlaps every tick. Partition relocation commits
  during each physics update. Waiting units use idle art, and scenario cameras
  initially frame all spawned units.
- Timestamped spawn/move/stop/destroy commands, a 30 Hz integer clock and versioned
  canonical v4 state hash including bridge/layer setup, RNG, objects, module state,
  heap order, queued commands, traffic, AI actions and disabled status. `ih-tools sim-run` replays twice
  and compares every tick. Prior-version hash logs must be regenerated.
- Initial AI movement states use the source IDs for idle, move-to, follow-path,
  face-position and face-object. Success/failure returns to idle; replacement and
  Stop interrupt old actions. Failed actions remain observable in order counters,
  including a global count that survives object removal.
- All thirteen source disabled reasons have independent replacement deadlines,
  explicit clearing and end-of-frame expiry. Module eligibility uses the source's
  any-intersection mask (AI allows HELD, physics allows all reasons). The current
  ground integrator suspends drive while disabled and retains the AI action.
- Scenario checkpoints assert snapshot positions, stationary state, flags, AI
  state/outcome, facing and completed orders. They run headlessly, in offscreen
  scenario renders and in hidden smoke checks, while interactive play remains free.
- `ih-game --scenario ...` displays interpolated units with idle/MOVING art and
  animations, selection rings, terrain picking and move/stop/pause controls.
  `map-render --scenario ... --sim-frame N` produces reproducible movement stills.
- See [the movement guide](docs/m4-movement.md) and `scenarios/m4-*.toml`.

### Ground locomotion, physics and collisions

The initial ground integrator is replaced by ports of the original movement code
(`crates/ih-sim/src/locomotion.rs`):

- `Locomotor.cpp`: `locoUpdate_moveTowardsPosition` with the `TREADS`,
  `FOUR_WHEELS`/`MOTORCYCLE` (minimum turn speed, turning only while moving,
  reversing and three-point turns, the impassable-terrain look-ahead, the "donut"
  timer), `TWO_LEGS` (wander offset) and `OTHER` models; `rotateObjAroundLocoPivot`
  with `TurnPivotOffset`; braking factors and the exact braking slide onto the goal;
  `locoUpdate_maintainCurrentPosition`; the three logic random draws of
  `Locomotor::Locomotor` at object creation.
- `PhysicsUpdate.cpp`: motive forces (outside forces keep only their lateral part
  while driven), forward/lateral friction with `Extra2DFriction`, gravity
  (`Gravity = -64`), Euler integration, no x/y integration while braking, the
  ground clamp and `StickToGround`, `getForwardSpeed2D`'s per-axis magnitude,
  `scrubVelocity2D`. `PhysicsBehavior` mass and friction come from INI.
- Path following uses `Path::computePointOnPath`: closest segment, the next node
  or next segment's middle as goal when the line is passable, and the remaining
  distance along the path. Object paths now begin with the current segment's
  start node.
- `Locomotor` INI parsing keeps the original's unconverted `BIGNUM` defaults for
  unset `Braking` and `MinTurnSpeed` (they were previously divided like set values).

Collisions and traffic (state hash v7), from `PhysicsUpdate.cpp`, `AIUpdate.cpp`,
`AIStates.cpp`, `AIPathfind.cpp`, `Object.cpp`, `SquishCollide.cpp` and `Locomotor.cpp`:

- An end-of-frame collision pass runs each touching ground pair both ways, in
  object-ID order: `SquishCollide` first, then `PhysicsBehavior::onCollide`.
  Insubstantial objects (no physics, not `IMMOBILE`) are ignored; immobile objects
  bounce with `StructureStiffness`; non-AI bodies are pushed apart by their
  overlap (at most 5).
- AI units go through `AIUpdateInterface::processCollision` and `blockedBy`
  (goal proximity, crushable targets, reversing, crossing infantry, collision and
  facing angles, same-cell and head-on path priority), `calculateMaxBlockedSpeed`,
  `needToRotate` and the collision-ignore timer.
- `doLocomotor`: blocked frames, the blocked speed cap and the decaying/recovering
  bump speed limit feed the locomotor's original `*blocked` branch.
- `AIInternalMoveToState` recomputes the path when blocked and stuck, or blocked
  for more than two seconds (ironhour also spaces recomputations by one second).
- Moving out of the way (`aiMoveAwayFromUnit`, `Pathfinder::getMoveAwayFromPath`,
  `AIMoveOutOfTheWayState`): infantry blocking a vehicle, and the lower-priority
  unit of a head-on deadlock, take the cheapest reachable cell whose box (grown by
  both units' cell radii) clears the other unit's path and the previous one's,
  follow it as a temporary state for up to ten seconds, then resume their order.
- Crushing: `Object::canCrushOrSquish` (`CrusherLevel` above `CrushableLevel`, or
  any crusher against `SquishCollide`; never allies), `checkForOverlapCollision`
  (a moving crusher overlaps what it can crush, the crushee stays passive) and
  `SquishCollide` (an enemy crusher reaching the infantry's centre while moving
  toward it). Crushers are never blocked by what they can crush.
- `Locomotor::fixInvalidPosition` pushes ground bodies off invalid cells; there is
  no terrain gate on ground steps (deck edges still stop a step).

Deviations until the missing systems exist, each marked in the code:

- Bodies that cannot crush each other may not overlap: swept clipping stops a step
  at contact and the rest slides along it. The original lets bodies overlap, so
  collisions are detected within `CONTACT_RANGE` (1 unit) of touching.
- Squished objects are removed outright and logged in `Simulation::crushed`;
  the original deals `HUGE_DAMAGE_AMOUNT` of crush damage, and death modules,
  vehicle crush damage (front/back crush points) and `CrushDie` arrive with
  bodies and damage in M5.
- Allies are objects with the same owner until players and teams exist.
- Not ported: `moveAllies` (allies on a move-aside path moving too), ability/busy
  exemptions, dead and panic states, `isWaitingForPath`, and the always-checked
  look-ahead to the next path segment (the original skips it when very close).
- Off-centre pivot turning goes through the same clipping as the rest of the step.
- Not ported yet: damage-state speed/turn penalties, bouncing, pitch/roll/yaw,
  falling damage, and the thrust and climber locomotors (see air locomotion below).
- `ih-tools sim-run --watch ID [--watch-every N]` prints one object's movement
  state every N frames (default 15); `sim-run` also reports crushes and move-asides.

Air locomotion (state hash v8), from `Locomotor.cpp`, `PhysicsUpdate.cpp`,
`AIUpdate.cpp` and `Thing.cpp`:

- `HOVER` (helicopters) and `WINGS` (fixed-wing flight) steer in 2D as `OTHER`
  does; `AllowAirborneMotiveForce` gates motive force once airborne (higher than
  three frames of falling, `-9 * Gravity`); airborne flyers are never blocked.
- `handleBehaviorZ` for every `ZAxisBehavior` and `calcLiftToUseAtPt`: lift toward
  `PreferredHeight` over the surface (water where the point is in a water area),
  with `PreferredHeightDamping`, `SpeedLimitZ` and `Lift`.
- `locoUpdate_maintainCurrentPosition` for hover (brake to a stop) and wings
  (circle the held position at `CirclingRadius` or the minimum turn radius);
  flyers keep calling it while idle, so they stay up (`doLocomotor`).
- Aerodynamic friction (`AerodynamicFriction`) instead of ground friction when
  significantly above the terrain, unless `Apply2DFrictionWhenAirborne`.
- Flyers take straight paths (`computeQuickPath`) and are not collided with ground
  units. `map-render --at X,Y,Z` aims the camera at a height.
- Not yet: `THRUST` (needs pitch/roll orientation), the `CIRCLE_FOR_LANDING` code path, `ULTRA_ACCURATE`, damage-state
  lift, and the over-water model condition. `THRUST` and `CLIMBER` use `OTHER`.

### The map's own objects (state hash v9)

From `GameLogic::startNewGame` (GameLogic.cpp), `SidesList::ParseSidesDataChunk`
(SidesList.cpp), `PlayerList::newGame`/`validateTeam` (PlayerList.cpp) and
`Pathfinder::classifyObjectFootprint` (AIPathfind.cpp):

- Maps' `SidesList` chunks are read: side dictionaries, build lists (with the
  version 3 fields) and teams. Player scripts in it are left for M7. All 150
  stock and 333 Contra maps parse.
- `Simulation::load_map_objects` creates the map's logic objects in map order,
  at the stored height above the ground, with their facing (`normalizeAngle`),
  on the layer nearest that height. Road/bridge points, objects without
  templates, `OPTIMIZED_TREE`s, `PROP`s and `CLEARED_BY_BUILD` fluff without a
  fence are skipped. ironhour always takes the multiplayer setting (`useTrees` on,
  `forceFluffToProp` on), so the result does not depend on detail settings.
  `handleNameChange`'s two renames are applied.
- Owners: player 0 is neutral, then each side with a player name. An object's
  `originalOwner` team gives its `teamOwner`; a player's default team is
  `team<playerName>`; unknown owners are neutral.
- Obstacle cells: each immobile, not-small `STRUCTURE` on the ground marks its
  `BOX` (rotated, sampled every half cell) or circle footprint as obstacle cells,
  then closes off pinched clear cells nearby (`CELL_IMPASSABLE`) and marks
  the border as pinched (`MARK_BORDER_PINCHED`); `FenceWidth` objects mark a fence line
  without pinching. Mines, projectiles and bridge towers are skipped. Obstacles
  are added after the terrain and bridges, one object at a time, as the original
  does. This replaces the earlier stand-in, which blocked a disc for every
  structure or immobile object.
- Units are kept out of structures by those cells, as in the original, where AI
  units get no collision force from them: the no-overlap clipping and the overlap
  check apply to mobile bodies only. Pairs of immobile objects are left out of
  the collision pass.
- The partition registers immobile objects in every bucket their bounding circle
  covers, clipped to the map, so large ones no longer widen every query. Contra's
  water planes (`WTR_800C`, radius 5657) had made each query scan the whole map.
  Collision shapes are worked out once per object.
- Scenario spawns keep IDs 1..n and the map's objects follow. The window still
  draws the map's objects as static scenery, and only scenario objects can be
  selected, until objects can change (M5).
- `sim-run` reports how the map's objects were sorted and the obstacle-cell counts.
- Not yet: landmark bridges and wall pieces (`IsBridge`, `WALK_ON_TOP_OF_WALL`),
  object properties from the map (`objectName`, initial health and the rest of
  `updateObjValuesFromMapProperties`), `onBuildComplete`, team activation, build
  lists turned into players' bases, removing obstacles when objects die,
  and rubble cells.

### Sleepy physics (state hash v10)

`SLEEPY_PHYSICS` from `PhysicsUpdate.cpp`: after each update a `PhysicsBehavior`
sleeps (`calcSleepTime`) once it has run at least once (`UPDATE_EVER_RUN`, now
hashed) and has no velocity, acceleration or live motive force, on the ground
layer and not above the terrain. A force applied from outside its update, even a
zero one, wakes it with `setWakeFrame(UPDATE_SLEEP_NONE)`: next frame, or this
frame if it is already due. So a resting unit given an order starts moving one
frame after its AI's first motive force, and an EMP'd unit's body sleeps once its
last motive force expires. Forces from AI updates wake their own body at once;
forces from commands and collisions are checked after those passes. Overlap
tracking (`getCurrentOverlap`) is not kept yet and counts as none. The braking
slide, applied with the physics step here, also wakes the body.

Stock scenarios are run with `profiles/stock.toml`, which leaves out Contra's
archives: Contra's launcher renames the packs it enables to `.big`, so with no
profile ironhour mounts them, as the original game would. The Contra profile's
excludes now match any extension, so its result does not depend on how the
launcher last left the install.

### Terrain cells and locomotor surfaces (state hash v11)

From `AIPathfind.cpp` (`classifyMap`, `classifyMapCell`,
`validLocomotorSurfacesForCellType`, `validMovementTerrain`), `TerrainLogic.cpp`
(`getWaterHandle`, `isUnderwater`), `PolygonTrigger::pointInTrigger` and
`WorldHeightMap.cpp`/`BaseHeightMap.cpp` (cliff state):

- Cells have the original types and values (clear, water, cliff, rubble,
  obstacle, bridge-impassable, impassable). A cell is a cliff when the map's stored
  cliff state says so; only maps without it fall back to the 9.8 slope rule. The
  stand-in before this ORed the two. A cell is water when any corner is under
  the highest water area over it (integer `pointInTrigger`, water at z 0 or above).
  Cliffs then grow one cell into clear ground, and a pinched border is kept
  around them. The `type & CELL_CLIFF` test is kept as written.
- Each locomotor's `Surfaces` decide which cells it may use: the simulation keeps
  one terrain view per distinct surface mask (ground units use the base grid),
  for paths, steering, `fixInvalidPosition`, moving out of the way and repaths.
  Boats stay on water, cliff climbers may use cliffs, and ground units use
  neither. Collisions and blocking apply to any locomotor without `AIR`
  (`isDoingGroundMovement`), boats included.
- Hover lift over water uses the same water lookup. Grid water (`getWaterGridHeight`)
  is not supported. Cell types are part of the setup hash.
- Not yet: rubble from destroyed buildings, wall layers, crusher and per-surface
  zone tables (zones are still computed per view and radius).

### Chassis tilt and sway (render-only; state hash v12)

From `Drawable.cpp` (`applyPhysicsXform`, `calcPhysicsXform` and its `Treads`,
`Wheels`, `Motorcycle`, `HoverOrWings` and `Thrust` models) and
`BaseHeightMap.cpp` (the smoothed terrain normal from `getHeightMapHeight`):

- Vehicles settle onto the slope under them with spring/damper suspension,
  pitch and roll as they accelerate, brake and turn (`ForwardAccelerationPitchFactor`,
  `LateralAccelerationRollFactor` and the pitch limits), wheeled vehicles bounce
  on rough ground (`BounceAmount`) and rise when steeply pitched; helicopters and
  planes tilt with their speed and sway (`RudderCorrection*`, `ElevatorCorrection*`);
  thrust locomotors wobble and roll. Every locomotor field these read is parsed
  with the original's units and defaults.
- Kept as written: the acceleration roll is limited by the pitch limits;
  `deltaZ_X3` in the normal is `d6 - d0`; a motorcycle's roll test
  (`> 0.5 && < -0.5`) is never true, so motorcycles never roll.
- The original stepped the models once per drawn frame, which the retail game
  locked to the 30 Hz logic; ironhour steps them once per logic frame and
  interpolates, so they look the same at any frame rate. Bounces use the client
  random stream, never the logic one.
- The logic now keeps `m_prevAccel` (the forces other modules applied, which the
  models read); it is hashed, hence v12.
- Not yet: the tread bump over objects being crushed (needs `getCurrentOverlap`),
  per-wheel suspension and steering angles (truck draw modules), shock rates from
  explosions (M5), and pitch/roll in the logic for `THRUST` steering.

### Goal cells (state hash v13)

From `AIPathfind.cpp` (`updatePos`, `removePos`, `updateGoal`, `removeGoal`,
`adjustDestination`, `checkForAdjust`, `checkDestination`,
`snapClosestGoalPosition`, `getRadiusAndCenter`, `PathfindCell::setGoalUnit`
and `setPosUnit`) and `AIStates.cpp` (`AIInternalMoveToState::onEnter`, the idle
state):

- Every mobile AI unit marks the cells it stands on and the cells of its goal,
  with the original cell flags (goal, moving, fixed, goal-of-another-moving). Its
  footprint is one, two or three cells across (two-wide units sit on cell
  corners, odd widths on cell centres, as `getRadiusAndCenter` rounds).
- A move order adjusts its goal to the nearest cell, in the original 400-cell
  square spiral, that is not an obstacle, not a cliff, not an ally's goal, not
  occupied by a stationary unit it cannot crush, and reachable by zone; failing
  that it snaps to a nearby free cell. Units sent to one spot therefore spread
  out and stop apart instead of queueing for it. Goals sit on the grid, so a unit
  ends up to half a cell from the clicked point (with the original's 0.05-cell
  offset for even widths).
- Idle units hold a goal where they stand; destroyed units release their cells.
  Follow-path orders claim only the final point, unadjusted. Hover and wing
  aircraft keep their own aircraft goals.
- A path is routed to its goal on the layer it was chosen on. A unit standing
  exactly on a path node now passes it (the original aims past nodes with its
  look-ahead point); before, a unit that braked onto a deck end could stall.
- Not yet: group moves (`AIGroup`), the ignored obstacle, `tightenPath` and
  `checkPathCost` for group destinations, and bridge-end cells shared by both
  layers (`objectInteractsWithBridgeEnd`).

### Group moves, follow-path legs and box shapes (state hash v14)

From `AIGroup.cpp` (`groupMoveToPosition`, `friend_computeGroundPath`,
`friend_moveInfantryToPos`, `friend_moveVehicleToPos`, `computeIndividualDestination`,
`groupTightenToPosition`, `getMinMaxAndCenter`, `clampToMap`, `clampWaypointPosition`),
`AIStates.cpp` (`AIFollowPathState`), `AIPathfind.cpp` (`moveAllies`) and
`PartitionManager.cpp` (the 2D collide tests):

- A `group_move` command (and right-click with several units selected; drag a box
  to select) moves a selection as the original does. Far or large groups follow
  one shared ground path: infantry in three columns (five from 16), vehicles in
  two lanes (three from 5), each ending at its own adjusted spot. Short moves keep
  the group's shape (each unit keeps its offset, at most six bounding radii). A
  click inside the middle half of the group's box gathers it
  (`GroupMoveClickToGatherAreaFactor`). `AIData`'s `MinInfantryForGroup`,
  `MinVehiclesForGroup`, `MinDistanceForGroup` and `DistanceRequiresGroup` and the
  locomotors' `GroupMovementPriority` are read; Contra's own values apply.
- Kept as written: vehicles on a straight shared path move individually (the
  end node is the path's first, which the vehicle layout rejects); vehicles are
  balanced into lanes once per priority group; tightening measures both sides of
  the box with its width.
- Follow-path legs: intermediate legs keep their speed (`setPathExtraDistance`)
  and finish by the easy close-enough test (`CloseEnoughDist`, now parsed); points
  within a cell are skipped; a failed or unreachable leg is retried (10 retries per
  order) and then skipped; the final leg adjusts its goal.
- `moveAllies`: after a new path, idle allies standing on it are asked to move out
  of the way (infantry never ask infantry). When no route around the units exists
  the terrain route is taken and the allies on it asked to move, as the original
  plans through allies' cells.
- Collision shapes: contact, the no-overlap clipping and the overlap check use the
  original's 2D tests (a box corner inside the other box; circles as squares at
  their facing; close centres always touch) instead of bounding circles, so
  boxes park side by side as in the original. Steps involving a box are clipped by
  bisection and slide along the boxes' edges. Collision forces still use bounding
  circles, as in the original.
- Stand-ins: tightening goes through an adjusted move, not
  `AIMoveAndTightenState`'s approach path; infantry pass through infantry, and a
  stationary one does not block them; turning boxes may overlap at their corners,
  and the overlap check counts a centre inside another body. Formations and
  waypoint appends are not ported. (The shared path is now `findGroundPath`; see
  the pathfinder section.)

### Wall pieces

From `GameLogic::startNewGame` (the bridge pass) and `Pathfinder::newMap`:
`WALK_ON_TOP_OF_WALL` map objects (the fortress walls on Fallen Empire, Iron
Dragon and many Contra maps) are created first, by the neutral player, and their
footprints become obstacle cells like any structure's, arches included, as
`newMap` classifies every existing object. The wall-top layer
(`classifyWallCells`, `WallHeight`) has no connection to the ground in the
original; only units placed or garrisoned on walls reach it, so it comes with
containers in M5.

### Landmark bridges

From `TerrainLogic.cpp` (`addLandmarkBridgeToLogic`, `Bridge::Bridge(Object*)`):
`IsBridge` objects (Monument train bridge, Tsing Ma, European landmark bridge,
Asian flood bridge) become bridge layers: the object's box is the deck, flat at
the object's height, end to end along its facing and as wide as the box. They
load on every stock and Contra map that places them; where their ends meet the
ground (Tsing Ma, the European bridge on gc_airgeneral) units cross them. Towers,
damage and the bridge objects themselves come with M5. `ih-tools maps --uses
NAME,...` lists the maps that place given templates.

### Crushers and fences (state hash v15)

From `AIPathfind.cpp` (`validMovementPosition`, `m_crusherZones` and
`getEffectiveZone`'s crusher flag): units that can crush (`CrusherLevel` above
0) may enter fence obstacle cells, so they path straight through fence lines
that others must go round, with zones of their own. Each crusher gets a terrain
view with fence cells open (only on maps that have fences). Contra's long
Winding River run changes for that reason. A test drives a tank through a fence
that a jeep goes round.

### Overlaps and the tread bump (state hash v15)

From `PhysicsUpdate.cpp` (`addOverlap`, `checkForOverlapCollision`, the
overlap hand-over at the end of `update`, `calcSleepTime`) and `Drawable.cpp`
(`calcPhysicsXformTreads`):

- A crusher records what it is driving over (`m_currentOverlap`, the latest one
  each frame); each physics update moves it to `m_previousOverlap`. Both are
  hashed, and a body with either set does not sleep.
- Tracked vehicles rise over what they crush: the chassis tilts along the
  overlapped object with rough vibration at speed, sits on top of it once over
  it, lifts by half a unit over infantry and `LOW_OVERLAPPABLE` things, kicks
  its pitch when it leaves an overlap in the air, and falls back with the
  original's fake z. Shrubbery is smashed through without a bump.
- Not yet: the zero-damage crush hit (`DamageFX`), front and back crush states
  and the crush point logic, which need bodies (M5).

### Truck wheels and turning (state hash v16)

From `W3DTruckDraw.cpp` (`doDrawModule`, `updateBones`), the wheel part of
`W3DTankTruckDraw.cpp`, `Drawable::calcPhysicsXformWheels`' `DO_WHEELS` blocks,
`Locomotor::rotateObjAroundLocoPivot` and `HTreeClass::Control_Bone`:

- The logic keeps `getTurning` (turning at the limit this update, cleared at the
  start of each move), hashed, hence v16.
- Wheeled vehicles with `HasSuspension` keep per-wheel offsets and a steering
  angle (spring factor 0.9, dropping wheels damped, extension limit, smoothing
  by tenths, reversed when backing up), and their wheels extend when airborne.
- Truck draw modules spin their tires with speed (backwards when reversing, the
  rear faster while powersliding), steer and lift the front tires, lift the rear
  ones, drive the mid pairs, and swing a cab towards the path and a trailer the
  other way, by controlling bones after the animation pose as `Control_Bone`
  does. Motorcycles use the four-wheel suspension rules.
- Not yet: dust, dirt and powerslide effects and sounds (particles, audio), and
  `W3DTankDraw`'s tread scrolling.

All seventeen scenarios pass with v16 hashes (every-tick replay equality, no
overlaps or rejected commands, all orders finished, required bridge traversals),
now with every map object loaded: 142 logic objects on Tournament Desert (756 with
Contra) and 492 on Winding River (764):

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `387bf78ac1f6f6a7` | `30bde09daa5df1f4` |
| AI/status orders | `351c9012c36ef05f` | `b4662293ac58b4b1` |
| Bridges | `88acb55e28cf4839` | `e8f4bc1e7cc349d5` |
| Traffic, Tournament Desert (three move-asides) | `f41dc0ff3e07af9b` | `591b2d9156d603b0` |
| Traffic, Winding River | `3d4582ed81caebdb` | `77920fe2a9ae1647` |
| Long map travel | `d9d9b1034c61a9e9` | `701f331ecfb89675` |
| Crusader through an enemy Ranger (crushed at frame 132) | `0b10383d2dfa496a` | |
| Crusader through an allied Ranger (steps aside) | `71d778e59d93a55c` | |
| Comanche out and back (`m4-air`; Contra `AirF_AmericaVehicleComanche`) | `f79bee39535e32a9` | `8b1fc73e686ebcd1` |
| Group move across Tournament Desert, then gather (`m4-group`) | `3594e1aa80ee9440` | |

Asset-free fixtures: `87aaf71c7fb391f4` (ground), `5061e484e5c3d3d6`
(bridge/deck stop), `f9a106e167100524` (head-on traffic, resolved by a
move-aside), `2931e91aa547ffcb` (AI/status orders). Unit tests also cover a tank
squishing enemy infantry, allied infantry stepping aside, a hovering body
climbing to and holding its preferred height (over ground and water), box,
circle and fence footprints with pinched-gap closing, map-object sorting and
owners, and a tank routing around a map structure. Earlier hash tables are
superseded.


### Verification (v4, before the locomotion port)

- 110 workspace tests passed; formatting and workspace Clippy pass.
- Asset-free synthetic fixtures hash to `f3653e098b76c23b` (ground),
  `eb2e076f238f6b44` (bridge/deck stop), `66512131ec5b2c98` (head-on traffic),
  and `71e29433699be8fd` (AI/status orders).
  They pass in debug/release locally and run in
  the existing three-OS CI test matrix. Only local Windows execution was observed.
- Stock and Contra scenarios each replay 1,200 ticks twice with matching hashes
  at every frame and no rejected/unfinished orders. Stock uses Crusader/Ranger;
  Contra uses Humvee1/Ranger because Contra disables the stock Crusader's movement.
- Before/after offscreen unit renders inspected; hidden-window scenario smoke
  checks passed for stock and Contra.
- Stock and Contra bridge scenarios each complete two opposite-end traversals
  over 1,200 ticks with matching hashes at every tick, no rejected commands and
  all orders finished. Final v4 hashes: stock `23669f0448a21c71`, Contra
  `4e58507f8039d36b`. Desert v4 hashes: stock `5906f49c0df99820`, Contra
  `b29baf2aa2c7ae30`.
- Bank-to-bank navigation succeeds on all four stock Winding River crossings and
  all three retained by Contra for a 15-unit footprint radius. Bridge crossing
  still inspected offscreen; hidden-window surface/resize checks passed for both
  bridge scenarios. Contra reports a missing placed building model `CBOldMslm_B`;
  movement is unaffected and the warning remains visible.
- Four 1,800-tick traffic replays (stock/Contra, desert/bridge) finish with
  matching hashes every tick, no overlaps/rejected orders and all orders finished.
  Each exchanges two vehicles past a parked third vehicle; both bridge runs
  complete two traversals. Final v4 hashes:

  | Traffic scenario | Stock | Contra |
  |---|---|---|
  | Tournament Desert | `25f624d03c84e581` | `2c55d8aedb1921e3` |
  | Winding River | `ee5bb98597773bd3` | `b3392d3351dd6688` |

- Traffic tests cover off-centre contact escape with stock-sized boxes, parked
  obstacles, opposing units, followers, blocker removal, occupied-deck underpasses
  and long-step tunnelling. Open-ground and bridge traffic stills were inspected.
- Hierarchy tests verify reachability against unrestricted search on seeded grids,
  reduced fine-cell work on a large detour, disconnected-goal rejection before
  fine search, alternate-route fallback for transient traffic, separate clearance
  classes, cache invalidation/clone isolation and unchanged hashes after cache warmup.
- Both 6,000-tick long-map scenarios finish with every-tick replay equality, no
  overlaps/rejected orders and completed orders. Stock traverses two bridges;
  Contra traverses one. Final v4 hashes are `ed48eb0a2350f00d` and
  `a4e5f69307b55ccb`, respectively. Corner regressions cover reaching intermediate
  waypoints before turning and retrying terrain-blocked movement.
- At radius 15, Winding River has 914 zones/17 components in stock and 915/13 in
  Contra. The cross-map query expands 280 coarse/3,228 fine nodes in stock and
  304 coarse/3,404 fine nodes in Contra; these counts exclude initial zone building.
- Two AI/status logs run 1,200 ticks each with matching every-tick hashes, all
  twenty-four checkpoints passing, no overlaps/rejections/failed actions and all
  actions finished. They exercise overlapping EMP/HELD expiry, explicit script
  re-enable, follow-path and both facing states. Final v4 hashes: stock
  `1d222a39729ab9d7`, Contra `d0970703c7536062`.
- Disabled and final-facing scenario stills were inspected; AI/status hidden-window
  surface/resize/render/checkpoint smoke checks pass for both stock and Contra.
- AI/status regressions cover module exception masks, independent/replaced timers,
  stop during disable, new-command rejection, moving/destroyed facing targets,
  later-leg failure, interruption, path visit order and per-tick replay equality.

### Model condition states (render-only)

Drawables pick their art from the object's condition flags as `W3DModelDraw` does
(`crates/ih-client/src/condition.rs`):

- Parsing as `parseConditionState`: `DefaultConditionState` copied into later
  states (animations replaced as soon as a state names its own),
  `AliasConditionState`, `TransitionState` pairs, `IgnoreConditionStates`,
  `Model = NONE`, accumulated `Show/HideSubObject` lists, `Animation` /
  `IdleAnimation` with distance covered and repeat counts, `AnimationMode`,
  `TransitionKey`, `WaitForStateToFinishIfPossible`, `Flags`,
  `AnimationSpeedFactorRange` and `WeaponMuzzleFlash`.
- `findBestInfo` (`SparseMatchFinder`): most shared flags, then fewest flags the
  object lacks, the first state winning ties.
- `setModelState`: transition states between transition keys, waiting for the
  current animation to finish, keeping hidden sub-objects while the model stays the
  same; `adjustAnimation` (random choice, a different idle animation each time,
  random/first/last/maintained start frames, speed factor); every animation mode;
  idle-animation cycling and `RESTART_ANIM_WHEN_COMPLETE`; walk cycles synced to
  movement speed (`adjustAnimSpeedToMovementSpeed`).
- Sub-object visibility as `doHideShowSubObjs` (full name, then the part after the
  container name; sub-objects on bones below a hidden one's bone follow it),
  muzzle flashes hidden, headlights shown only at night. Models are built once;
  each instance carries a hidden mask.
- The viewer and `map-render --scenario` set `MOVING` while a move order is under
  way and not blocked for more than a quarter second (`AIInternalMoveToState`),
  plus the map's `NIGHT`/`SNOW`. Placed map objects use the same best-match rule
  for their idle state.
- `ih-tools draw-check` parses every template's states. Stock: 2,585 draw modules,
  23,042 states and 4,774 transitions, all with an idle state; 68 of 5,918 models
  and 51 of 3,146 animations do not resolve (debug tiles, unshipped snow/night
  variants, files without the named animation). Contra: 6,040 modules, 37,024
  states, 7,279 transitions, all with an idle state; 110 of 8,936 models and 129
  of 4,278 animations do not resolve.

Not yet: turret rotation and recoil, weapon/particle-system bones, the condition
flags that combat, damage, construction and garrisons set (M5), terrain decals,
shadows and track marks.

### Pathfinder (state hash v17)

From `AIPathfind.cpp` (`findPath`, `internalFindPath`, `findClosestPath`,
`findGroundPath`, `examineNeighboringCells` and its straight-line probe,
`checkChangeLayers`, `checkForMovement`, `checkDestination`,
`validMovementPosition`, `validMovementTerrain`, `clearCellForDiameter`,
`buildActualPath`, `buildGroundPath`, `prependCells`, `Path::optimize`,
`optimizeGroundPath`, `isLinePassable`, `isGroundPathPassable`,
`iterateCellsAlongLine`, `updateLayer`, the `PathfindCell` cost functions and
the sorted open list), `AIUpdateInterface::computePath` and
`TerrainLogic::objectInteractsWithBridgeLayer` / `Bridge::isCellOnEnd`:
`crates/ih-sim/src/pathfind.rs`.

- Terrain is tested at the cell a unit's centre is in, as in the original; the
  unit's footprint (`getRadiusAndCenter`) is tested only against units' cells.
  Parked allies cost three diagonals and mark the path blocked-by-ally (so they
  are asked to move), moving allies near the start cost the same, parked
  enemies that cannot be crushed block. Pinched cells, cliffs, obstacles and
  cells outside the coarse corridor carry the original costs; the search keeps
  the 30,000-cell pool limit and `costToGoal`'s heuristic.
- `computePath`: flyers and a clear line to an intermediate follow-path point
  go straight; otherwise `findPath`, then `findClosestPath` (the reachable cell
  nearest the goal where the unit may stop). Stuck units repath with `findPath`
  through units' cells. Paths end on cell coordinates.
- Bridge layers cover their padded extent with impassable off-deck cells and
  fall back to the ground beyond it (`getCell`); a following unit takes the
  layer of its path segment while on the deck or at an end within ten units of
  the deck height (`updateLayer`), so it drives off a bridge without an exit
  node. Off-deck layer cells are valid for `fixInvalidPosition`.
- Group moves follow `findGroundPath`'s six-cell-wide path (goal moved to a
  cell clear for the full width, narrow cells cost more, parked units that may
  not be crushed narrow the width), optimised by `optimizeGroundPath`.
- Removed stand-ins: the clearance-radius search and traffic-avoiding repath,
  the group path's kept final goal (dropped from the hash, hence v17), and the
  four-cell skip of intermediate points.
- ironhour differences: the zone manager's hierarchical pre-pass is the coarse
  zone corridor; the logical extent is the whole grid (computer players do not
  path off the map); no ignored obstacle, dozer exception or `patchPath` yet
  (they need structures as objects, M5); destinations beyond the map are
  rejected rather than clipped; a step over a deck's side still stops (falling
  is not modelled), but the ends are open.

All seventeen scenarios pass with v17 hashes (every-tick replay equality, no
overlaps or rejected commands, all orders finished, required bridge traversals):

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `50ac676da45a40c6` | `52945e86afc31803` |
| AI/status orders | `435bb8287e60d776` | `f1a093696099c2ca` |
| Bridges | `c32127bf385468d4` | `7a203c2dd1c44503` |
| Traffic, Tournament Desert (three move-asides) | `f102d581f183da5e` | `638f23a99abb4f01` |
| Traffic, Winding River | `5a5a63357f0e945c` | `a4318decb3944f73` |
| Long map travel | `04f1dcf92f79ff61` | `6e3453a4602374bf` |
| Crusader through an enemy Ranger (crushed at frame 132) | `1eb317d2ffd8664b` | |
| Crusader through an allied Ranger (steps aside) | `edb54d8c71a1e88d` | |
| Comanche out and back | `7ee5d752c9169f04` | `1647afb075f3cf6f` |
| Group move across Tournament Desert, then gather (`m4-group`) | `c306251d7532e9d4` | |

Asset-free fixtures: `47b60629732b08cf` (ground), `6102ebcddb58c498` (bridge;
its deck now sits 8 units up, within the layer's height tolerance),
`83d672c19cc9a9ed` (head-on traffic), `85a16f8f5203655c` (AI/status orders).
The tight-valley group jam and the mixed tank and infantry start deadlock noted
earlier have not been re-checked in the window since this port.

### Still required for M4

The milestone check (units path across a map on command; a command log gives the
same state hashes everywhere) is met for ground, helicopter and group movement: seventeen
stock and Contra scenarios replay identically, and the asset-free fixtures assert
fixed hashes on Windows, Linux and macOS in CI. Runs on installed data have only
been made on Windows. Remaining M4 work (movement and the simulation core):

- Pathfinder: `patchPath`, the ignored obstacle and dozer rules (with
  structures as objects), the zone manager's own blocks and hierarchical
  search, attack and approach paths (M5).
- Group moves: formations and waypoint appends (with the control bar, M6).
- Traffic: overlapping bodies (and with them vehicle crush damage), crowded
  bottleneck recovery. Occupied goals or routes with no passing room wait until
  space is free.
- Drawables: tread scrolling (`W3DTankDraw`), which needs per-instance texture
  offsets in the renderer.

Moved to M5, because they need weapons, bodies, containers or production:

- `THRUST` locomotors: every one in stock and Contra drives a projectile
  (missiles, shells, flame and toxin streams), so they come with
  `MissileAIUpdate`.
- Damage-state speed penalties, bouncing and falling damage, rubble cells and
  obstacle removal on death, bridge damage, destruction and repair.
- Incremental zone updates (obstacles change only when things are built or
  destroyed) and the wall-top layer (reached only by placed or garrisoned units).
- Combat, guard, transport, mood and other AI states; disabled side effects
  (inertia, held transports, tint, special-power timers, riders, power).
- Map object properties (health, veterancy, names for scripts), build lists and
  players' bases.
- Turrets, recoil, weapon and particle-system bones; crush damage states.

Your review: [the M4 checklist](docs/m4-movement.md#review-checklist), and the
M3 visual review ([docs/map-viewer.md](docs/map-viewer.md)).

## M5. Combat and economy (logic done; in-game review pending)

The summary, open gaps and review list are at the end of this section.

### Bodies, damage and death (state hash v18)

From `ActiveBody.cpp`, `StructureBody.cpp`, `HighlanderBody.cpp`,
`ImmortalBody.cpp`, `InactiveBody.cpp`, `Armor.cpp`, `Damage.h`,
`Object::attemptDamage`/`attemptHealing`/`kill`/`onDie`, `DieModule.cpp`
(`DieMuxData`), `DestroyDie.cpp`, `SlowDeathBehavior.cpp`, `AIDeadState`
(`markAsDead`), `GameLogic::destroyObject` and `processDestroyList`, and
`ThingTemplate::parseArmorTemplateSet` with `SparseMatchFinder`:
`crates/ih-sim/src/body.rs` and `death.rs`.

- `Armor` definitions (`Default` and per damage type, as percentages) and each
  template's `ArmorSet`s: a definition's first `ArmorSet` replaces the inherited
  ones, and the set with the most matching conditions (then the fewest extra)
  applies. Unresistable damage ignores armour.
- Bodies keep health, maximum and initial health, subdual damage (with the
  `DISABLED_SUBDUED` switch), the damage state (`UnitDamagedThreshold` and
  `UnitReallyDamagedThreshold` from GameData) and the last damage. Highlander
  bodies stop at one hit point except to unresistable damage, immortal ones
  always do, inactive ones die only to unresistable damage. Healing caps at the
  maximum. Crossing a quarter of health draws the fear voice's random roll.
- Death runs each die module in order. `DestroyDie` (death types, veterancy,
  exempt and required status) destroys the object, which is removed at the end
  of the frame. `SlowDeathBehavior` marks the AI dead, rolls among the
  applicable slow-death modules by probability plus overkill bonus, sinks the
  body after its delay (holding it), runs its midpoint and final phases and
  destroys it; flung deaths get their random force. Units in the dead state stop
  (infantry slow by a fifth each frame) and take no orders.
- Crushing deals `HUGE_DAMAGE_AMOUNT` of `CRUSH` with a `CRUSHED` death
  (`SquishCollide`), so crushed units die through their own die modules.
- A `damage` scenario command (named damage and death types) stands in for
  weapons and scripts. Drawables show `DAMAGED`, `REALLYDAMAGED`, `RUBBLE` and
  `DYING`.
- Not yet: damage FX, body particle systems, damaged sounds and the fear voice
  itself; retaliation; killing pilots and garrisons and status damage; veterancy
  and upgrade armour sets; structure rubble height and its pathfinding update;
  the phases' FX, object creation lists and weapons (their random choices are
  drawn); the battle bus's slow death (jets and helicopters: see M8); the
  game LOD's slow-death scale (always full); a bounce model for flung bodies;
  other die and damage modules. The map's own objects are still drawn by the
  static scene, so one destroyed by a command stays visible.

All seventeen scenarios pass with v18 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `3d7410f1f15adc41` | `9caea83f77aeb8fa` |
| AI/status orders | `6879bc25a296c681` | `3cc9a469fee93897` |
| Bridges | `0202bf4b647acc86` | `3ab5c85622b787de` |
| Traffic, Tournament Desert (three move-asides) | `13cdd24e8a137a79` | `dee4ba3edf8a32c0` |
| Traffic, Winding River | `99f1e9daf2674bec` | `5f75eb20ed989183` |
| Long map travel | `39cad5878bdf5bcb` | `98f226b7b9c12e0a` |
| Crusader through an enemy Ranger (crushed at frame 132, removed by its `DestroyDie`) | `4726f75067e747b4` | |
| Crusader through an allied Ranger (steps aside) | `df73bb880242f11a` | |
| Comanche out and back | `ff6cdd3898328ab8` | `259e95cb35e7dd79` |
| Group move across Tournament Desert, then gather (`m4-group`) | `33dafea8b9bfcfee` | |

Asset-free fixtures: `1ca894b4bfa34d26` (ground), `c9162aeaa9b686da` (bridge),
`c2893ca6584acd42` (head-on traffic), `afafec6389d4c4e1` (AI/status orders).
`tests/bodies.rs` covers armour, damage states, healing, the three special
bodies, `DestroyDie` death types, the end-of-frame removal, and a slow death
that sinks and is destroyed on schedule with matching hashes in two runs.

### Weapons and the attack order (state hash v19)

From `Weapon.cpp` (`WeaponTemplate` fields, `getAttackRange` and the other
accessors with `RATIONALIZE_ATTACK_RANGE`, `fireWeaponTemplate`,
`dealDamageInternal`, `estimateWeaponTemplateDamage`, `Weapon` construction,
`reloadWithBonus`, `privateFireWeapon`, `preFireWeapon`, `getStatus`,
`isWithinAttackRange`, the weapon store's delayed damage), `WeaponSet.cpp`
(`parseWeaponTemplateSet`, `updateWeaponSet`, `getVictimAntiMask`,
`chooseBestWeaponForTarget`), `PartitionManager`'s boundary distances, and
`AIStates.cpp` (`AIAttackState`, `AttackStateMachine`, the aim, fire and
approach states and their range transitions) with `StateMachine`'s transition
order: `crates/ih-sim/src/weapons.rs` and `attack.rs`.

- Weapon definitions and each template's `WeaponSet`s (a definition's first set
  replaces the inherited ones; the best condition match applies). Objects get
  their weapons with full clips when created.
- Firing: clips, clip reloads, delays between shots (random between `Min` and
  `Max`), pre-attack delays per shot, attack or clip, shared reload times, one
  barrel per model. Range uses the 2D distance between bounding circles, less a
  quarter cell. Instant weapons deal damage now; slow ones after the flight time
  (distance over `WeaponSpeed`). Area damage reaches objects whose bounding
  spheres are within the radius, with the primary and secondary amounts and the
  allies, enemies, neutrals, self, suicide, similar and airborne rules, and
  directional damage within `RadiusDamageAngle`.
- `attack` and `attack_position` commands: the unit aims, fires when ready, aims
  again while reloading, and closes in when out of range. The attack succeeds
  when the victim dies and fails when the attacker runs out of ammo. As in the
  original, aiming and firing alternate frames, so shot delays round up to even
  frame counts.
- Relationships until players exist: the same owner is an ally, the neutral
  player is neutral, other owners are enemies.
- Stand-ins: a projectile weapon's damage lands at its (scattered) destination
  after the flight time instead of launching its projectile object
  (projectiles come next); the approach paths to the victim and stops once in
  range (`findAttackPath` is not ported); the chase is the approach (no
  pursuit); aiming turns the body (no turrets).
- Not yet: weapon bonuses (all neutral), FX, OCLs, fire sounds, lasers and
  streams, historic bonuses, scatter-target tables, shockwaves, request-assist,
  leech range, continued attacks, firing line of sight, pitch limits, weapon
  locks, auto-targeting, retaliation and guard.

All scenarios pass with v19 hashes. `m5-fight` (stock): a Crusader closes on
another and kills it with its cannon while two Rangers duel; both attacks
succeed.

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `92dcce6ece5fb53d` | `84c18d5059ad4895` |
| AI/status orders | `341bd9068e5e1233` | `a74fb36a525e6400` |
| Bridges | `2f01fea0569a04fa` | `a4afc94009038079` |
| Traffic, Tournament Desert | `132ffa7db58e479c` | `397aa432361b0306` |
| Traffic, Winding River | `535422fdc3ea0a76` | `b53643c864df3626` |
| Long map travel | `eac430d5a5668475` | `61be301a8529eec5` |
| Crush enemy / crush ally | `c9f1be7a3d420baf` / `4696436a97b705b6` | |
| Comanche out and back | `7d6c2873ea937e3c` | `f7d79dfeb3d1b415` |
| Group move (`m4-group`) | `4f499b57d231d345` | |
| Fight (`m5-fight`) | `cc0f042ff17f26d9` | |

Asset-free fixtures: `b09fcd2ac1f31379` (ground), `3342568b41d0ffed` (bridge),
`5e5c5299b925f3f7` (head-on traffic), `73ae2a0f752820ea` (AI/status orders).
`tests/weapons.rs` covers firing cadence, clip reloads, closing into range,
area damage that spares allies, and delayed projectile damage with matching
hashes in two runs.

### Projectiles (state hash v20)

From `DumbProjectileBehavior.cpp`, `BezierSegment.cpp` and `BezFwdIterator.cpp`,
the projectile branch of `WeaponTemplate::fireWeaponTemplate`,
`WeaponStore::handleProjectileDetonation`, `shouldProjectileCollideWith`,
`PhysicsBehavior::onCollide`'s hand-off to `projectileHandleCollision`, and
`PartitionManager::estimateTerrainExtremesAlongLine` (partition cells of
`PartitionCellSize`, each the highest ground sample a grid step apart):
`crates/ih-sim/src/projectiles.rs`.

- A weapon with a `ProjectileObject` creates that object for the launcher's
  owner. A dumb projectile flies a Bezier arc whose middle control points sit
  `FirstHeight`/`SecondHeight` above the highest terrain along the line, at
  `FirstPercentIndent`/`SecondPercentIndent` of the way, one forward-difference
  segment per frame at the weapon's speed (scaled by range with
  `ScaleWeaponSpeed`). It bends towards a moving victim at
  `FlightPathAdjustDistPerSecond`, faces along its path, and detonates at the
  end of the arc, at `MaxLifespan`, or when it touches something its weapon's
  `ProjectileCollidesWith` allows (always the intended victim, never the
  launcher). The detonation fires a fresh copy of the weapon from the
  projectile at its position, crediting the launcher, then destroys or kills
  the projectile.
- Stock Crusader shells (`GenericTankShell`) now fly as objects.
- Not yet: launch bones (projectiles start at the launcher's position), the
  launcher's velocity, bridge layers under a flight, garrison-clearing hits,
  tumbling (its random rates are drawn), and collisions are tested as bounding
  spheres. Projectiles without a `DumbProjectileBehavior` (missiles and other
  behaviours) still land their damage after the flight time.

All scenarios pass with v20 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `783b74a096faa502` | `7bf11f35573fb3e8` |
| AI/status orders | `454e09a9635fb0f4` | `5f03fe2e895da75d` |
| Bridges | `d505e5ba8d16b15f` | `4e30134741e84e64` |
| Traffic, Tournament Desert | `345a0cafd845ee19` | `361b09020a0582d7` |
| Traffic, Winding River | `dc58499c45f191cb` | `dc69051c5fd90b1f` |
| Long map travel | `6217fd0e58bee944` | `9d3ed54ec4fd997c` |
| Crush enemy / crush ally | `2cc44a4fd8e6f56e` / `076f619a4a6a6da5` | |
| Comanche out and back | `166caea28c23d331` | `380cd86ffd0efca4` |
| Group move (`m4-group`) | `a8444f5cbda807d0` | |
| Fight (`m5-fight`) | `f476524da4693a07` | |

Asset-free fixtures: `a4804c1138cc3e1c` (ground), `0ff7f69f7b2ea864` (bridge),
`66d284ec19e96e74` (head-on traffic), `1e477c5d7e3dc353` (AI/status orders).
`tests/projectiles.rs` covers a shell arcing to its victim and detonating once
(with matching hashes in two runs) and a structure in the way taking the hit.

### Missiles (state hash v21)

From `MissileAIUpdate.cpp` (launch, ignition, the no-turn and attack states,
lock-on, kill and kill-self, fuel, collisions and detonation) and the `THRUST`
locomotor (`moveTowardsPositionThrust`, `calcDirectionToApplyThrust`,
`tryToRotateVector3D`, `tryToOrientInThisDirection3D`, `getForwardSpeed3D`,
and the template values capped by `setMaxAcceleration`/`setMaxTurnRate`/
`setMaxSpeed`): `crates/ih-sim/src/missiles.rs`.

- A weapon whose projectile has a `MissileAIUpdate` launches a missile object:
  an initial push along the launch direction (raised towards higher targets),
  no thrust until `IgnitionDelay`, then ignition (armed, fuel started), straight
  flight for `DistanceToTravelBeforeTurning`, then steering with thrust inside
  `MaxThrustAngle` and the body turning along its velocity (missiles keep a
  pitch). Within `DistanceToTargetForLock` it cheats straight at the target.
- It detonates on touching what its weapon collides with or the ground near its
  goal, or out of fuel with `DetonateOnNoFuel`; a tracked target that is gone
  makes it destroy itself after `KillSelfDelay`. Detonation fires the weapon
  from the missile, credited to the launcher (`MissileCallsOnDie` kills the
  missile too).
- `m5-missiles` (stock): a Missile Defender kills a Crusader with its missiles.
- Stand-ins and gaps: missiles start at the top of the launcher's geometry
  (`GeometryHeight`) facing its way, without launch bones or the launcher's
  velocity; the flight integrates gravity, aerodynamic friction and motive
  forces itself; ground contact counts only while descending. Not yet:
  ignition FX and exhaust, countermeasures and jamming, garrison hits, bridge
  layers, dive heights, damaged-state locomotor values.

All scenarios pass with v21 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `76d08ba8d1d9e967` | `1bc548d946a441c7` |
| AI/status orders | `138037e0d9802541` | `d2ec8c4c2738f26a` |
| Bridges | `186b888868f8965c` | `a25acd32dfa1581b` |
| Traffic, Tournament Desert | `79a05ff5325dd5a6` | `afeabd9ecc073788` |
| Traffic, Winding River | `5bd237bf5160b4c4` | `45e0708f84c7da6c` |
| Long map travel | `d553f605bd14c037` | `65f70eaae5a83053` |
| Crush enemy / crush ally | `adcb1415763bf381` / `d8ce6fca23ae31f8` | |
| Comanche out and back | `7b5b5ee12e96839e` | `39a8fdc8cfba7d7f` |
| Group move (`m4-group`) | `1b644470378e8a37` | |
| Fight (`m5-fight`) | `ce416d6364f2058e` | |
| Missiles (`m5-missiles`) | `d2fd2dd4fd008335` | |

Asset-free fixtures: `5d61b43b47c11dcf` (ground), `6ecd8cf53572cdbf` (bridge),
`39eef15d88b28099` (head-on traffic), `ccbf347b2bfe827c` (AI/status orders).
`tests/missiles.rs` covers the state sequence of a missile that turns onto a
target off its launch line and hits it once (matching hashes in two runs), and
a missile that destroys itself when its target is gone.

### Auto-targeting and guard (state hash v22)

From `AIIdleState` (`AIStates.cpp`), `AIUpdateInterface::getNextMoodTarget`,
`resetNextMoodCheckTime`, `AI::findClosestEnemy` and its partition filters,
`AI::getAdjustedVisionRangeForObject`, `Object::isAbleToAttack`,
`WeaponSet::getAbleToAttackSpecificObject`/`getAbleToUseWeaponAgainstTarget`,
`AIGuard.cpp` (`AIGuardMachine`, its inner, outer, return, idle, crate and
attack-aggressor states, `lookForInnerTarget`, `hasAttackedMeAndICanReturnFire`,
`ExitConditions`) and `AIGuardState`: `crates/ih-sim/src/targeting.rs` and
`guard.rs`.

- Idle units enter `AIIdleState` (a random first sleep of up to two seconds)
  and, with `AutoAcquireEnemiesWhenIdle = YES`, check every
  `MoodAttackCheckRate` (the first check randomly offset by up to half of it)
  for the closest enemy within vision range (times `GuardOuterModifierHuman`)
  that a weapon can already reach; they attack it as the AI's own order, so they
  do not chase it out of range. Enemy buildings count only with
  `ATTACK_BUILDINGS` or as base defences; insignificant buildings are skipped
  with `AttackIgnoreInsignificantBuildings`.
- `guard` command (a position): the unit returns to its post, scans every
  `GuardEnemyScanRate` within its inner range (vision times
  `GuardInnerModifierHuman`), attacks what it finds until it dies or leaves that
  range, pursues it within the outer range for `GuardChaseUnitsDuration`, then
  returns; anything that damages it while it guards is attacked back and
  followed. The original's transition limit (twenty nested transitions) applies.
- Player orders clear the AI-picked flag, so attacks ordered by the player
  still close in.
- `m5-guard` (stock): two Rangers guarding a point shoot down an enemy Ranger
  and return to their posts.
- Not yet: guarding objects or areas, the flying-only and no-pursuit modes,
  entering and hijacking guards, crates, team targets, attack priorities, mood
  for computer players (every player is treated as human), fog, stealth, line
  of sight, retaliation by nearby friends.

All scenarios pass with v22 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `a5379f8623070107` | `0e66aabd7e3487e1` |
| AI/status orders | `6b6739d6bc7f2aea` | `c458c305abe7e6c5` |
| Bridges | `b2fd995c6680b812` | `5da7b6c20c0b3ac4` |
| Traffic, Tournament Desert | `efc270b2ae6b3cc2` | `efedc6e7480ff8c6` |
| Traffic, Winding River | `a84b72351f97ca87` | `983bc9a98c5cdf9d` |
| Long map travel | `cca97896b540f998` | `20137a0db77db178` |
| Crush enemy / crush ally | `86b3430e9e325355` / `95d9e726b8428f3e` | |
| Comanche out and back | `d78d09f6ef3f8fe3` | `76fde6240f1be8ed` |
| Group move (`m4-group`) | `465aecb74284d311` | |
| Fight (`m5-fight`) | `673237b5acaa6cbb` | |
| Missiles (`m5-missiles`) | `29267b4d3bccaab8` | |
| Guard (`m5-guard`) | `0210974d049f4be0` | |

Asset-free fixtures: `83a9ed56e8160497` (ground), `18c270831950fb5a` (bridge),
`45f03e44a29c2b00` (head-on traffic), `7b652696f20dc574` (AI/status orders).
`tests/targeting.rs` covers an idle unit shooting an enemy that walks into
range (with matching hashes in two runs), not chasing an auto-acquired target
that runs, and a guard that returns to its post, hunts an intruder within its
range and goes back.

### Orders in the window

`ih-game` now gives combat orders to the selection: right-click an enemy to
attack it (unarmed units move there), Ctrl+right-click to force-fire at any
object or at the ground, and Alt+right-click to guard the point. Weapons'
projectiles (shells, missiles) are loaded with the scenario's units and drawn,
missiles pitched along their flight. `m5-skirmish` sets up a small battle to
command: try it with
`cargo run --release -p ih-game -- --profile profiles/stock.toml --scenario scenarios/m5-skirmish.toml`.
Map objects destroyed in the logic are still drawn by the static scene.

### Money, power and unit production (state hash v23)

From `Money.cpp`, `Energy.cpp`, `ProductionPrerequisite.cpp`,
`ThingTemplate::calcCostToBuild`/`calcTimeToBuild`/`getBuildFacilityTemplate`,
`BuildAssistant::canMakeUnit`/`isPossibleToMakeUnit`, `Player::canBuild`/
`canBuildMoreOfType`, `ProductionUpdate.cpp` and the default, queue and
supply-centre production exits: `crates/ih-sim/src/production.rs`.

- Players have money (`deposit` command; withdrawals never go below zero) and
  sciences (`grant_science`). Power is the sum of owned objects'
  `EnergyProduction`: positive values produce, negative ones consume.
- `produce` command (factory, unit): the unit needs a build button in the
  factory's `CommandSet`, its `Buildable` status, every `Prerequisites` line
  (any one object of an `Object` line, each `Science`), room under
  `MaxSimultaneousOfType` (queued units count) and a free queue slot
  (`MaxQueueEntries`, 9). The cost is withdrawn when queued.
  `cancel_production` refunds it in full.
- Build time is `BuildTime` in frames, slowed by low power
  (`LowEnergyPenaltyModifier`, `Min`/`MaxLowEnergyProductionSpeed`; no power at
  all counts as a supply ratio of 0) and sped up by `MultipleFactory` for each
  extra factory of the unit's first prerequisite. It is recomputed every frame,
  as in the original.
- `QuantityModifier` builds several units per entry. Factories with
  `NumDoorAnimations` open the door (`DoorOpeningTime`) before the unit leaves
  and keep it waiting open while units follow.
- Exits: the unit appears at `UnitCreatePoint`, faces the factory's way and
  follows an exit path (as the AI's own order) to `NaturalRallyPoint`, then to
  the rally point (`set_rally_point`) if one is set. It ignores collisions with
  its factory while leaving. Queue exits (War Factory) wait `ExitDelay` between
  units after the `InitialBurst`.
- `m5-production` (stock): a Barracks makes three Rangers and a War Factory two
  Crusaders that drive to a rally point.
- Not yet: upgrades in the queue, handicaps and faction cost/time changes,
  dozer construction and structures under construction, spawn-point exits
  (bones), the airborne-creation push, power
  bonuses and disabled power plants, sold factories, max-simultaneous link
  keys, script-disabled factories, computer players (`ONLY_BY_AI` units are
  refused), the exit path's path-through-units flag and its own state ID (it
  uses the follow-path state), supply gathering, sciences from player
  templates.

All scenarios pass with v23 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `fdc79f7b9c1042f0` | `95a7b54cf948cfa5` |
| AI/status orders | `4c017667743f7032` | `3eeba263bed102f2` |
| Bridges | `088adca66c474509` | `e3cc1d0f19136396` |
| Traffic, Tournament Desert | `da7a38a29b26df8c` | `2185195b0c48d485` |
| Traffic, Winding River | `272ca6b786b2f2c1` | `f5fb263d6afe6193` |
| Long map travel | `7e18d2bba63867c1` | `3356193203ec647a` |
| Crush enemy / crush ally | `bae37b906dff2fd0` / `35f544b0cd855ea7` | |
| Comanche out and back | `8578cd5c5ebf036c` | `0926024f055d6391` |
| Group move (`m4-group`) | `24bf3d4ddf4ca127` | |
| Fight (`m5-fight`) | `2dd640aed16fa1d7` | |
| Missiles (`m5-missiles`) | `24604e8be0711ef7` | |
| Guard (`m5-guard`) | `58b0731ca1c75c98` | |
| Skirmish (`m5-skirmish`) | `3be775044bd9bdc7` | |
| Production (`m5-production`) | `ac3bb3767d236ded` | |

Asset-free fixtures: `9131a353573eafc4` (ground), `424d3a3306db6ff1` (bridge),
`bc2ec9dcb92ea481` (head-on traffic), `7dc29ebf6aca1043` (AI/status orders).
`tests/production.rs` covers cost, build time and the exit to the natural rally
point; the power and multiple-factory time changes; prerequisites, money, the
nine-entry queue and refunds; a queue exit's delay between a batch's two units
and the rally point; the door delay; and matching hashes in two runs.

### Supply gathering (state hash v24)

From `DockUpdate.cpp`, `SupplyWarehouseDockUpdate.cpp`, `SupplyCenterDockUpdate.cpp`,
`AIDock.cpp` (`AIDockMachine` and its eight states), `AIDockState` and
`privateDock`, `SupplyTruckAIUpdate.cpp` (`SupplyTruckStateMachine`),
`ResourceGatheringManager.cpp`, `ActionManager::canTransferSuppliesAt`,
`Player::findClosestByKindOf`, `PartitionManager::findPositionAround` and
`tryPosition`, and `getPristineBonePositionsForConditionState`:
`crates/ih-sim/src/supply.rs`, with dock bones loaded in `bridges.rs`.

- Supply warehouses hold `StartingBoxes`; supply centres pay
  `BaseValuePerSupplyBox` (100) per box to their owner. `DeleteWhenEmpty`
  warehouses are destroyed with their last box.
- Docks queue trucks at approach positions (`DockWaitingNN` bones, or as many
  as needed with `NumberApproachPositions = -1`, placed with
  `findPositionAround` next to the building), let one in at a time, and move it
  through `DockStart`, `DockAction` and `DockEnd`. Bones come from the default
  model's hierarchy at rest, scaled by `Scale`; a model without `DockStart`
  docks the truck where it stands. Trucks take a box every
  `SupplyWarehouseActionDelay` (up to `MaxBoxes`) and unload after
  `SupplyCenterActionDelay`.
- Truck autopilot: trucks leaving a supply centre start gathering; afterwards
  they go to the closest warehouse within `SupplyWarehouseScanDistance` (or
  their player-chosen one) and the closest own supply centre, and wait by a
  cash generator, command centre or structure when there is nothing to
  gather. `dock` command (truck, warehouse or centre) sends one by hand; `stop`
  takes it off autopilot.
- `m5-supply` (stock): a China Supply Center builds two trucks that earn
  8,800 from the north-west supply dock in three minutes. `sim-run` now prints
  money, trucks and partly emptied warehouses.
- Not yet: GLA workers (`WorkerAIUpdate`), supply drones, stealth grants, crippled docks, sold or unfinished docks, shroud, computer
  players' doubled scan range, rally points after docking, damaged-model
  bones. Docks are searched in object order rather than each player's
  registration list (the same order for objects present from the start).
  Supply trucks keep their last command source when an order ends (other
  units still reset it).

All scenarios pass with v24 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `7822ea366c50f9cc` | `c157a1a8804731ea` |
| AI/status orders | `3d17229b57194c72` | `caa10c902baa3ebd` |
| Bridges | `7eeb6072d0bd8823` | `4794ae2189c4e3ef` |
| Traffic, Tournament Desert | `554a51dd9b1a6bf3` | `ba6e93789862c3ff` |
| Traffic, Winding River | `f237410d62c07263` | `14edf2896872d4a5` |
| Long map travel | `0f121a9bd7b00637` | `99f40c0864aae1f1` |
| Crush enemy / crush ally | `b7af128753638191` / `a30e1d8116fe215b` | |
| Comanche out and back | `46166dd4786b6539` | `7635c1bd9c1c4d5d` |
| Group move (`m4-group`) | `80f238471cb651b6` | |
| Fight (`m5-fight`) | `44f57851395e6f03` | |
| Missiles (`m5-missiles`) | `a28d0ddb10e4500b` | |
| Guard (`m5-guard`) | `0ede913608e66b73` | |
| Skirmish (`m5-skirmish`) | `759675c931c62a28` | |
| Production (`m5-production`) | `3eacf8d699c19841` | |
| Supply (`m5-supply`) | `19b889b4f72af5dc` | |

Asset-free fixtures: `de857b77f7dac677` (ground), `159641d53719732e` (bridge),
`fecbe9542aa0a586` (head-on traffic), `93f3fe7f0c1a0928` (AI/status orders).
`tests/supply.rs` covers a truck ferrying a warehouse's boxes until it is
deleted, a truck from the supply centre gathering on its own, a stopped truck
giving its slot back, and matching hashes in two runs.

### Upgrades (state hash v25)

From `Upgrade.cpp` (`UpgradeTemplate`, `UpgradeCenter`), `UpgradeMuxData`
(`Module.cpp`), `UpgradeModule.cpp` (`UpgradeMux`), `Object::updateUpgradeModules`,
`giveUpgrade`, `removeUpgrade`, `affectedByUpgrade` and `canProduceUpgrade`,
`Player::addUpgrade`, `removeUpgrade`, `onUpgradeCompleted` and the kind-of
cost changes, `ProductionUpdate::queueUpgrade`/`cancelUpgrade` and the research
half of its update, and the upgrade modules listed below:
`crates/ih-sim/src/upgrades.rs`.

- `Upgrade` blocks start from `DefaultUpgrade`. Player upgrades apply to all of
  the player's objects, including ones made later; object upgrades apply to the
  building that researched them. Research takes `BuildTime` seconds (no power
  penalty) and costs `BuildCost`. `research` and `cancel_research` commands
  (factory, upgrade) need an upgrade button in the factory's command set; a
  player upgrade must be affordable and not already done or under way, and an
  object upgrade must change something on that building. Cancelling refunds
  the cost. As in the original, object upgrades also mark the player as
  researching them, and that mark is never cleared.
- Upgrade modules run once when their `TriggeredBy` upgrades are present (all
  of them with `RequiresAllTriggers`) and no `ConflictsWith` one is, removing
  `RemovesUpgrades` first. Ported effects: `WeaponSetUpgrade` and
  `ArmorUpgrade` (the `PLAYER_UPGRADE` weapon and armour sets),
  `MaxHealthUpgrade` (all four change types), `CommandSetUpgrade` (with
  `CommandSetAlt`/`TriggerAlt`; production and research use the new set),
  `StatusBitsUpgrade`, `PowerPlantUpgrade` (`EnergyBonus` while the object
  lives), `CostModifierUpgrade` (unit costs by kind, until the object is
  deleted) and `GrantScienceUpgrade`. `WeaponBonusUpgrade` is recorded only.
  The others (locomotor sets, object creation, replacement, sub-objects, model
  conditions, radar, stealth, special powers, shroud, experience, passengers
  firing) count as executed with no effect yet; FX lists do not play.
- `m5-upgrades` (stock): a Barracks researches flash-bang grenades (both
  Rangers switch weapon sets) and a Power Plant installs advanced control rods
  (power 5 to 10). `sim-run` prints upgrades, executed modules and weapons.
- Not yet: veterancy upgrades, capture (`onCapture`), upgrades from scripts or
  crates, per-name production cost and time changes, upgrade cameos, the
  `Upgrade_` checks of special powers.

All scenarios pass with v25 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `0a1bcab9671b233d` | `a5ef8ef0ba82f261` |
| AI/status orders | `df32d896cd36f823` | `f0470420ebd661f2` |
| Bridges | `1657e64df8c69d30` | `2487381e86a30e08` |
| Traffic, Tournament Desert | `8e909552d524254c` | `cf1ab902c631fff4` |
| Traffic, Winding River | `46916719098b2ab8` | `609dd76a96d7e216` |
| Long map travel | `55ec5725028ec778` | `e424068aaa715de6` |
| Crush enemy / crush ally | `6ecabd52747f7782` / `c78ee350fb295e62` | |
| Comanche out and back | `a2c6d110a41f8f26` | `a4891df04e5626a2` |
| Group move (`m4-group`) | `c85b80244d93a8e1` | |
| Fight (`m5-fight`) | `4d850c62ad156326` | |
| Missiles (`m5-missiles`) | `cad4dc46cc959e76` | |
| Guard (`m5-guard`) | `372faaf9ecc961d0` | |
| Skirmish (`m5-skirmish`) | `24f8ec688004a919` | |
| Production (`m5-production`) | `cd5ffc6713821738` | |
| Supply (`m5-supply`) | `1b717715ca38f821` | |
| Upgrades (`m5-upgrades`) | `88253e2ebbe98b31` | |

Asset-free fixtures: `5ba417034bdeee4c` (ground), `3717a0b7a6465625` (bridge),
`b86f6c9bc6081723` (head-on traffic), `e30b1ca86dcb00d7` (AI/status orders).
`tests/upgrades.rs` covers a player armour upgrade reaching existing and later
units (and not another player's), a weapon set upgrade, an object upgrade on
one building with a cancelled one refunded, a cost modifier ending with its
building, and matching hashes in two runs.

### Construction and workers (state hash v26)

From `BuildAssistant.cpp` (`buildObjectNow`, `isLocationLegalToBuild`,
`isLocationClearOfObjects`, `iterateFootprint`, `checkSampleBuildLocation`,
`clearRemovableForConstruction`, `moveObjectsForConstruction`),
`DozerAIUpdate.cpp` (`construct`, `newTask`, the task bookkeeping,
`findGoodBuildOrRepairPosition`, `DozerPrimaryStateMachine`, the build half of
`DozerActionStateMachine`, `aiDoCommand`, `privateResumeConstruction`),
`WorkerAIUpdate.cpp` (`WorkerStateMachine`, `construct`, `newTask`,
`exitingSupplyTruckState`), `Player::onStructureConstructionComplete`, and
`Pathfinder::addObjectToPathfindMap`/`removeObjectFromPathfindMap` and
`getIgnoredObstacleID`: `crates/ih-sim/src/construction.rs`.

- `construct` command (dozer, building, position, angle): the dozer needs a
  construct button for it and the usual prerequisites and money. Shrubs and
  `CLEARED_BY_BUILD` objects on the site are removed; your and neutral units
  standing there are sent away (a random spot 0.5 to 1.5 times 1.4 site radii
  out); anything else in the way, enemies, immobile objects or disabled ones,
  refuses the build. The site must be on the map, on the ground layer, free of
  water, cliffs and impassable cells (sampled every three cells, then every
  cell), within `AllowedHeightVariationForBuilding`, clear of other buildings
  and their `FactoryExitWidth` lanes and `FactoryExtraBibWidth`, and reachable
  by the dozer.
- The cost is paid when the site is placed. The site starts at 1 health and
  blocks pathing at once. The dozer drives to a spot beside it and adds
  100 / `BuildTime` frames percent each frame (slowed by low power), with the
  health to match. When it finishes, power and upgrades count, and the dozer
  backs off five cells. Player orders stop the job; `resume_construction`
  (dozer, site) picks it up at the same percent.
- Buildings under construction produce and use no power, count for no
  prerequisites, cannot fire, cannot take or give supplies, and run no upgrade
  modules.
- GLA Workers switch between the dozer and supply truck brains as the original
  does. A worker from a supply centre gathers on its own, a construct order
  takes it off supply duty, and a `dock` order puts it back. As in the
  original, the worker states' exit hooks never run (their signature does not
  override `State::onExit`). Workers finish where they built.
- Every structure created during the game (spawned, built or produced) now
  joins the pathfinder, and objects that are removed leave it. Units leaving a
  factory ignore its cells (`ignoreObstacle`) until their next order. Goals are
  not tested for reachability from a unit standing on a structure's cells.
- `m5-construction` (stock): a USA dozer builds a Power Plant and a Barracks; a
  GLA Supply Stash trains a Worker that gathers, and another Worker builds a
  GLA Barracks. `sim-run` reports buildings under construction and their
  builders.
- Not yet: repair and fortify, bored dozers (repairs and mine clearing),
  bridges, walls (line builds), rebuilding, selling, flattening terrain under
  new buildings, `RestrictConstruction` terrain tiles, shroud,
  `SupplyBuildBorder`, stealthed objects in the way, computer players'
  placement rules. Cells a removed structure pinched shut stay impassable. The
  supply test's warehouse is no longer a structure, so it keeps its cells open
  for trucks without dock bones.

All scenarios pass with v26 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `8cca96590b8fa2ba` | `a1edeebe77d8385c` |
| AI/status orders | `dae0859e3682fa6c` | `a4b6d1d021de14d3` |
| Bridges | `ca3c1adf77fb5b71` | `3794f71baba382ed` |
| Traffic, Tournament Desert | `3fb9c0202030844d` | `9f726e4706a415a9` |
| Traffic, Winding River | `a468dc9cbd3f8f7d` | `1f8a08cab7e43f5b` |
| Long map travel | `f837be84dab74275` | `b5ccd5afcc399abf` |
| Crush enemy / crush ally | `059b0e84ad03514f` / `633f23aa039e0445` | |
| Comanche out and back | `8f87cb1c75e6d65f` | `32ed0051597b4d3b` |
| Group move (`m4-group`) | `dffdbeaabfbd472c` | |
| Fight (`m5-fight`) | `64488ed7802bf60d` | |
| Missiles (`m5-missiles`) | `1cf2fd454ab46891` | |
| Guard (`m5-guard`) | `f517a8bcef4e7dc5` | |
| Skirmish (`m5-skirmish`) | `1d493dcc60d79ac2` | |
| Production (`m5-production`) | `e02877d1c59248a3` | |
| Supply (`m5-supply`) | `200ef2903a7748c7` | |
| Upgrades (`m5-upgrades`) | `bcdda671a0a079a6` | |
| Construction (`m5-construction`) | `d3be0767b626771e` | |

Asset-free fixtures: `1eebff4f0e84cd21` (ground), `acbb55dd3bd50234` (bridge),
`f5abc456948df1ec` (head-on traffic), `dd1e2546fd0f884e` (AI/status orders).
`tests/construction.rs` covers a dozer building a barracks (cost, 1 health,
blocked cells, build time, full health, backing off), sites refused for
overlap, the map edge and money, power counting only once built, stopping and
resuming construction, a worker that gathers, builds and gathers again, and
matching hashes in two runs.

### Repair and selling (state hash v27)

From `DozerAIUpdate.cpp` (`privateRepair`, `canAcceptNewRepair`, the repair
half of the action machine, `isRepairMostImportant`, the bored idle state and
`findObjectToRepair`), `ActionManager::canRepairObject`,
`Object::getSoleHealingBenefactor`/`attemptHealingFromSoleBenefactor`,
`BuildAssistant::sellObject` and `BuildAssistant::update`, and
`ProductionUpdate::cancelAndRefundAllProduction`: `crates/ih-sim/src/construction.rs`.

- `repair` command (dozer, building): a dozer (or worker) repairs your or a
  neutral building that is damaged, finished and not a bridge. It heals
  `RepairHealthPercentPerSecond` of the maximum health each second, as the
  building's only healer (another dozer cannot join in), and stops when the
  building is whole or can no longer be repaired.
- A dozer left idle for `BoredTime` with no task repairs the closest damaged
  building of its own within `BoredRange`.
- `sell` command (building): production is cancelled and refunded, then after
  1.5 seconds the building comes down over three seconds and pays
  `RefundValue`, or its cost times `SellPercentage`. A building being sold
  builds nothing, fires at nothing and takes no supplies; its cells are freed
  when it is destroyed.
- `m5-repair-sell` (stock): a dozer repairs a Barracks from 400 to 1,000
  health while a Power Plant sells for 400. `sim-run` prints damaged buildings
  and the sell list.
- Not yet: mine clearing by bored dozers, bridge repair and scaffolding,
  fortifying, selling containers (`onSelling`), killing
  the building's own mines when sold, the engineer and hacker repair
  variants.

All scenarios pass with v27 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `c7c4fb9fba67b363` | `8fa20c3791dc8053` |
| AI/status orders | `04dbc2ddb74c188d` | `39d250f28b29df18` |
| Bridges | `b9db8329057bc7ee` | `32559fa0a3ccbdf6` |
| Traffic, Tournament Desert | `1d7655948d043c9e` | `1dde07e1e3225fb6` |
| Traffic, Winding River | `29cc8b65a32787aa` | `e40f60ff8e23bec4` |
| Long map travel | `0e9f5dffdd9c280e` | `c91fc9017b5c2174` |
| Crush enemy / crush ally | `05b7db4777554ea8` / `8d17b24671c5fa8c` | |
| Comanche out and back | `6fd991f041c1b544` | `bf2617d3cff0f4e0` |
| Group move (`m4-group`) | `f4e02d26d5b8a3df` | |
| Fight (`m5-fight`) | `689a8a78054a5258` | |
| Missiles (`m5-missiles`) | `6539ec254c8dba2c` | |
| Guard (`m5-guard`) | `ba78296ecf4ee2b2` | |
| Skirmish (`m5-skirmish`) | `8d7473f4ac0d850b` | |
| Production (`m5-production`) | `1e1127e9d7a8e452` | |
| Supply (`m5-supply`) | `805a26f437fc2a5e` | |
| Upgrades (`m5-upgrades`) | `bf587bd1481209fb` | |
| Construction (`m5-construction`) | `969da62d440b0807` | |
| Repair and selling (`m5-repair-sell`) | `c6da8f8225014a31` | |

Asset-free fixtures: `c69457b93633602e` (ground), `99b00e16d024b43b` (bridge),
`a3df58a256ff5f59` (head-on traffic), `ea117984d660041d` (AI/status orders).
`tests/construction.rs` adds an ordered repair at 2% a second, a bored dozer
repairing a nearby building but not a distant one, and a sale's timing and
half refund.

### Transports (state hash v28)

From `OpenContain.cpp` (`addToContain`, `removeFromContainViaIterator`,
`addOrRemoveObjFromWorld`, `onCollide`, `isValidContainerFor`,
`exitObjectViaDoor`, `scatterToNearbyPosition`, `orderAllPassengersToExit`,
`processDamageToContained`, `onDie`, `onDelete`), `TransportContain.cpp`,
`AIEnterState`, `AIExitState`, `privateEnter`/`privateExit`/`privateEvacuate`,
`ActionManager::canEnterObject` and `Object::onContainedBy`/`onRemovedFrom`:
`crates/ih-sim/src/contain.rs`.

- `enter` command (unit, transport): the unit walks to the transport, ignoring
  it as an obstacle, and gets in when it touches it (`onCollide`) or reaches
  its centre. It must be of an `AllowInsideKindOf` kind (infantry by default)
  and not a `ForbidInsideKindOf` one, belong to the transport's owner, have a
  `TransportSlotCount`, and fit in the `Slots` left. A transport taken by an
  enemy first is attacked instead.
- Passengers leave the world: they are out of the partition, collisions, goal
  cells, targeting and area damage, are held, cannot fire, and are not drawn.
- `exit` (passenger) and `evacuate` (transport): passengers wait out
  `ExitDelay` between each other, then appear at `ExitStart` and walk to
  `ExitEnd`, cycling through `NumberOfExitPaths` exits (`ExitStartNN`), and on
  to the rally point; they ignore collisions for a second. A ground transport
  on terrain its riders cannot stand on keeps them in. Exit bones come from
  the default model (now also `ConditionState = NONE`, not only
  `DefaultConditionState`, which dock bones use too).
- `InitialPayload` fills the transport on its first update (the Troop
  Crawler's Red Guards); `HealthRegen%PerSec` heals passengers;
  `ArmedRidersUpgradeMyWeaponSet` switches the weapon set while armed infantry
  ride.
- A dying transport deals `DamagePercentToUnits` of each passenger's maximum
  health (burned or normal death), kills those that could not get out, and
  scatters the rest around it; one that is removed takes its passengers.
- The overlap invariant excuses units that ignore collisions or the object
  they overlap.
- `m5-transports` (stock): three Rangers ride a Humvee east and get out of its
  three exits; a Troop Crawler unloads its eight Red Guards.
- Not yet: passengers firing from inside (Humvee, Battle Bus), garrisons,
  tunnels, Overlord/Helix containers, parachutes, heal containers, stealth
  garrisons, instant exits, `KeepContainerVelocityOnExit`, entering a moving
  transport (the goal is where it was).

All scenarios pass with v28 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `d3d22c82301bce6f` | `9cfa1ee0ef47c62d` |
| AI/status orders | `cd3a80e41b965209` | `99c3c72bdb8459ee` |
| Bridges | `2e54d179280b2931` | `af4a83818dc174cb` |
| Traffic, Tournament Desert | `5f4cb098730952e1` | `5e57ffb228a688e7` |
| Traffic, Winding River | `c4e374aeee8986fd` | `d19068638159e786` |
| Long map travel | `2e31dfc4758f4a29` | `8bfdd511efb46fbd` |
| Crush enemy / crush ally | `8c0fcc7efe0c831b` / `a89b836cd6b88088` | |
| Comanche out and back | `b01e0f4f9ee55977` | `287bdf18f129e577` |
| Group move (`m4-group`) | `852e658f587668ee` | |
| Fight (`m5-fight`) | `3136f21425599074` | |
| Missiles (`m5-missiles`) | `4200830d5a89e764` | |
| Guard (`m5-guard`) | `058611e128ea9e7f` | |
| Skirmish (`m5-skirmish`) | `2f7fc74191c8029d` | |
| Production (`m5-production`) | `b4688f57d39e1446` | |
| Supply (`m5-supply`) | `7aac42f2027a0739` | |
| Upgrades (`m5-upgrades`) | `23d53ce1ae9c53bb` | |
| Construction (`m5-construction`) | `f8852af33bc722f9` | |
| Repair and selling (`m5-repair-sell`) | `33fbd64bf6f494c9` | |
| Transports (`m5-transports`) | `700d16b88cb1a634` | |

Asset-free fixtures: `1167296da13d34e1` (ground), `38c394d1f1d637d0` (bridge),
`ebcef21670040b2a` (head-on traffic), `b54c831f25310f9a` (AI/status orders).
`tests/transports.rs` covers getting in, riding and evacuating with the exit
delay; slots, kinds and owners; a dying transport's damage to passengers; an
initial payload; and matching hashes in two runs.

### Garrisons and passengers firing (state hash v29)

From `GarrisonContain.cpp` (`isValidContainerFor`, `onContaining`,
`onRemoving`, `recalcApparentControllingPlayer`, `exitObjectViaDoor`,
`update`, `matchObjectsToGarrisonPoints` with `removeInvalidObjectsFromGarrisonPoints`,
`addValidObjectsToGarrisonPoints` and `trackTargets`,
`findClosestFreeGarrisonPointIndex`, `calcBestGarrisonPosition`,
`loadGarrisonPoints`, `healObjects`, `moveObjectsWithMe`,
`onBodyDamageStateChange`, `onObjectCreated`), `OpenContain::isPassengerAllowedToFire`,
`redeployOccupants`/`putObjAtNextFirePoint`, and the fire-point range tests in
`AIAttackAimAtTargetState` and `WeaponSet`: `crates/ih-sim/src/contain.rs`.

- Any unit not `NO_GARRISON` can garrison a building with `GarrisonContain`
  up to `ContainMax`, while the building is not really damaged (unless
  `GARRISONABLE_UNTIL_DESTROYED`) and not occupied by someone else. The
  building takes its first occupant's side and can attack, and goes back to
  its own side when empty.
- Garrisoned units keep their AI but cannot move. An attacking occupant takes
  the free `FIREPOINTnn` closest to its target (bones of the pristine,
  damaged or really damaged model; a model without them puts every point at
  the centre), moves to a closer free one as the target moves, and goes back
  to the centre when it stops attacking. Range for picking and keeping
  targets is measured from that point.
- Units leave from the centre, or a major radius to the front or back when
  the centre cannot be walked. A building that becomes really damaged throws
  everyone out. `HealObjects` heals occupants over `TimeForFullHeal`;
  `InitialRoster` fills it on creation; `MobileGarrison` keeps occupants
  with a moving garrison.
- Transport passengers fire when `PassengersAllowedToFire` is set and they
  are infantry. Riders sit at the transport's `FIREPOINTnn` bones (or its
  centre) and follow it as it moves.
- `m5-garrison` (stock): two Rangers take the industrial warehouse in the
  middle of Tournament Desert (its model has no fire point bones), kill an
  enemy Ranger from inside and come back out.
- Not yet: weapon bonuses for garrisoned units, clearing buildings
  (`ImmuneToClearBuildingAttacks`), stealth garrisons and hiding the
  garrisoned state from enemies, non-enclosing containers (station points,
  Fire Base), evacuation to the left or right, the garrison gun effect,
  turret passengers, tunnels, Overlord and Helix containers. The range test
  places the occupant at its fire point between frames rather than inside it.

All scenarios pass with v29 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `2ef77a9b18e56fa5` | `39b58a2b2e60bdc9` |
| AI/status orders | `86d9c52f45a0b8a3` | `245aa1c3027c9ed2` |
| Bridges | `94809991c57e5faf` | `6bc06abd4aa7bcae` |
| Traffic, Tournament Desert | `2d64d32eb1f4c709` | `fdafdfb518b1e99d` |
| Traffic, Winding River | `266876dac28f29af` | `cdc0960d32e595b7` |
| Long map travel | `4564132f89e87783` | `51d993120e7b51ce` |
| Crush enemy / crush ally | `be948f9871a090a9` / `adfcd9292e3968f0` | |
| Comanche out and back | `e0d32089c80e00c1` | `7f1bd557c1530e05` |
| Group move (`m4-group`) | `2995fd03450083b4` | |
| Fight (`m5-fight`) | `af1083263bd6dd98` | |
| Missiles (`m5-missiles`) | `9bf138d8c9d34774` | |
| Guard (`m5-guard`) | `dc14469214d4d267` | |
| Skirmish (`m5-skirmish`) | `f5ff9a1bd6783fe3` | |
| Production (`m5-production`) | `81810e9c13b248d4` | |
| Supply (`m5-supply`) | `a975df879492d59c` | |
| Upgrades (`m5-upgrades`) | `ba2f7cdb22706b49` | |
| Construction (`m5-construction`) | `3cc15e22ebabccdd` | |
| Repair and selling (`m5-repair-sell`) | `f3d25b4881cca38f` | |
| Transports (`m5-transports`) | `674480bf40d74dd4` | |
| Garrison (`m5-garrison`) | `79167e46fa881fda` | |

Asset-free fixtures: `a1e524c895c5bcea` (ground), `a88dd0018e8bfa5b` (bridge),
`90b1dcb6d0ca1643` (head-on traffic), `6571b9e6225414fd` (AI/status orders).
`tests/garrisons.rs` covers taking a building over, shooting out and leaving;
`NO_GARRISON` units and enemies being refused; a really damaged building
being abandoned and refusing occupants; infantry firing from a transport;
and matching hashes in two runs.

### Tunnels (state hash v30)

From `TunnelContain.cpp` (`addToContainList`, `removeFromContain`,
`isValidContainerFor`, `onContaining`, `onRemoving`, `onDie`, `onDelete`,
`onObjectCreated`, `update`) and `TunnelTracker.cpp` (`isValidContainerFor`,
`onTunnelCreated`, `onTunnelDestroyed`, `healObjects`): `crates/ih-sim/src/contain.rs`.

- Each player has one tunnel network: all of their `TunnelContain` buildings
  share one list of passengers, up to `GameData`'s `MaxTunnelCapacity`, and
  take anything but aircraft (with a `TransportSlotCount`, as `canEnterObject`
  requires). A tunnel joins its network when it is created.
- Units go in through any tunnel and come out of the one that is evacuated, at
  its exit bones. Inside, every tunnel heals every passenger over
  `TimeForFullHeal` each frame (fully once they have been in that long).
- A tunnel that dies or is removed leaves the network; passengers who went in
  through it now count as inside another tunnel. When the last tunnel goes,
  everyone inside is destroyed.
- Units walking into any container may step onto invalid cells
  (`AIEnterState`'s `setAllowInvalidPosition`), so they reach structures that
  block pathing.
- `m5-tunnels` (stock): three Rebels go into one Tunnel Network and come out of
  another 350 units away. `sim-run` prints each player's tunnels and their
  passengers.
- Not yet: tunnel defence (the nemesis and `AI_GUARD_TUNNEL_NETWORK`), hurried
  exits, selling the last tunnel, capture, cave networks (`CaveContain`).

All scenarios pass with v30 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `0cdf76f0d4bf3992` | `0b2db3cdcfbfef38` |
| AI/status orders | `cd4c51fbe56b91b4` | `b410eecee8b4e1bf` |
| Bridges | `5a2bd174c36181a6` | `34389a768e77aa2b` |
| Traffic, Tournament Desert | `1010e910a6ca3a50` | `7cc3323897ab93c4` |
| Traffic, Winding River | `d6b15b0fb3c9055a` | `b64952187cc60db2` |
| Long map travel | `f750d952e9eda09e` | `47dd0e2bcaf8400f` |
| Crush enemy / crush ally | `43c5dba86a99635c` / `9f8edacff89c6cd3` | |
| Comanche out and back | `bfe249bdd1332ae0` | `21eb520c8e602330` |
| Group move (`m4-group`) | `fde49e33a463d125` | |
| Fight (`m5-fight`) | `4ccdc064809e7aab` | |
| Missiles (`m5-missiles`) | `5cbde234fb14b07b` | |
| Guard (`m5-guard`) | `58089b198bcb90f6` | |
| Skirmish (`m5-skirmish`) | `0d34d0dd96d7cd40` | |
| Production (`m5-production`) | `1535fa53ca243fff` | |
| Supply (`m5-supply`) | `bd7ad9d0fea2a09f` | |
| Upgrades (`m5-upgrades`) | `cb576ebeb4d2c82a` | |
| Construction (`m5-construction`) | `cb516cf25843d17c` | |
| Repair and selling (`m5-repair-sell`) | `a25aba2319f6c334` | |
| Transports (`m5-transports`) | `60b7188b7461684a` | |
| Garrison (`m5-garrison`) | `475a8aee674652b1` | |
| Tunnels (`m5-tunnels`) | `42d9cf9f6d7d4cb9` | |

Asset-free fixtures: `32914657700142db` (ground), `0b4350862cc4e256` (bridge),
`c031b905990058b8` (head-on traffic), `774a01d0b06533b0` (AI/status orders).
`tests/tunnels.rs` covers entering one tunnel and leaving from another, the
shared capacity and aircraft refused, healing inside, passengers moving to
another tunnel and dying with the last one, and matching hashes in two runs.

### Weapon bonuses and veterancy (state hash v31)

From `Weapon.cpp` (`WeaponBonus`, `WeaponBonusSet`, `Weapon::computeBonus`, the
bonus-aware getters), `ExperienceTracker.cpp`, `Object::scoreTheKill`,
`Object::onVeterancyLevelChanged`, `ActiveBody::onVeterancyLevelChanged`,
`UpgradeCenter::init` and `ExperienceScalarUpgrade`: `crates/ih-sim/src/veterancy.rs`.

- Weapon bonuses: `GameData` `WeaponBonus` lines and each weapon's own
  `WeaponBonus` lines give, per condition, multipliers for damage, radius,
  range, rate of fire and pre-attack delay; an object's set conditions add
  up (each adds its multiplier minus one). They apply to attack range,
  delays between shots, clip reloads, pre-attack delays and damage and
  radius when a weapon hits. Conditions set so far: `VETERAN`, `ELITE`,
  `HERO`, `GARRISONED` (inside a garrison) and `PLAYER_UPGRADE`
  (`WeaponBonusUpgrade`). Projectiles use their launcher's bonus as it is
  when they hit, not when they were fired.
- Veterancy: killing an enemy of a playable side (not neutral) gives a
  trainable killer the victim's `ExperienceValue` for its level, times the
  killer's experience scalar (`ExperienceScalarUpgrade`'s `AddXPScalar`), or
  passes it to an experience sink. Levels come from `ExperienceRequired`. A
  new level runs the upgrade modules, gives the `Upgrade_Veterancy_*` object
  upgrade, scales maximum health by `HealthBonus_*` (keeping the ratio), and
  switches the `VETERAN`/`ELITE`/`HERO` weapon set flags and bonus
  conditions. `set_veterancy` command (object, level 0 to 3).
- Not yet: skill points and bounties for kills, container bonuses passed to
  passengers, the other bonus conditions (horde, nationalism, battle plans,
  continuous fire, enthusiasm), promotion sounds and animations.

All scenarios pass with v31 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `f8784cbc1344f773` | `c0c6e0337bfb5817` |
| AI/status orders | `53774be8af05935d` | `6a280508b7d6c120` |
| Bridges | `bb8f59cd1224302d` | `60285e568e48b80c` |
| Traffic, Tournament Desert | `97cd52a4568f18da` | `c71cd61cb28f3f86` |
| Traffic, Winding River | `8d1db04ab343dec1` | `ffd2d4ec40fb7269` |
| Long map travel | `452bce1717a30249` | `64a35b27d7c6f364` |
| Crush enemy / crush ally | `25f0ed4a46fc9b76` / `cf41e98cfde605da` | |
| Comanche out and back | `5fb4d8ddaf25c736` | `8b89466a271939e2` |
| Group move (`m4-group`) | `1cd303a6af45cd02` |  |
| `m5-construction` | `748708c6f4c6359a` | |
| `m5-fight` | `99075682c0ecaf6a` | |
| `m5-garrison` | `ec7409bbb8c7194b` | |
| `m5-guard` | `511d13fa727f8481` | |
| `m5-missiles` | `d9c4c34d595ad744` | |
| `m5-production` | `d8e131922edeea92` | |
| `m5-repair-sell` | `7ff39912e78c29ed` | |
| `m5-skirmish` | `6c24156bcbf503bc` | |
| `m5-supply` | `64bdc95dfedccd1a` | |
| `m5-transports` | `6373ed972f2180d6` | |
| `m5-tunnels` | `0b54258024b3bfc1` | |
| `m5-upgrades` | `5e9585f88f2b493a` | |

Asset-free fixtures: `03993afe03c9308d` (ground), `b26043fb530c8cd4` (bridge),
`67679682a78be711` (head-on traffic), `8c4e58d12bee1dce` (AI/status orders).
`tests/veterancy.rs` covers experience from kills, promotion with its health
and damage bonuses, no experience for neutral kills, and the elite rate of
fire and hero weapon set.

### Object creation lists (state hash v32)

From `ObjectCreationList.cpp` (`GenericObjectCreationNugget` for `CreateObject`
and `CreateDebris`, `ApplyRandomForceNugget`, `FireWeaponNugget`,
`AttackNugget`, `calcRandomForce`), `LifetimeUpdate.cpp`, `CreateObjectDie.cpp`,
`ObjectCreationUpgrade.cpp`, `SlowDeathBehavior::doPhaseStuff` and the OCL half
of `WeaponTemplate::fireWeaponTemplate`: `crates/ih-sim/src/ocl.rs`.

- Nuggets create objects (or `GenericDebris` for `CreateDebris`) `Count`
  times, with the owner of the source unless told otherwise, at the source or
  an explicit position, plus `Offset` along the facing. Dispositions:
  `LIKE_EXISTING`, `ON_GROUND_ALIGNED`, `SEND_IT_FLYING`, `SEND_IT_UP`,
  `SEND_IT_OUT`, `RANDOM_FORCE`, `INHERIT_VELOCITY` and `WHIRLING` set the
  position, facing and physics force, drawing random values in the original
  order. `MinLifetime`/`MaxLifetime` replace the template's lifetime.
- `LifetimeUpdate` kills its object after a random lifetime (the hash keeps
  the death frame).
- Hooked up: `CreateObjectDie` (with `DieMuxData` and `TransferPreviousHealth`),
  slow-death phase OCLs and weapons, a weapon's `FireOCL` (before scatter) and
  `ProjectileDetonationOCL`, and `ObjectCreationUpgrade`.
- Faithful quirk: `ObjectNames` and `ModelNames` keep only every other name,
  because `parseDebrisObjectNames` reads a second token on each pass.
- Not yet: `DeliverPayload` (aircraft deliveries), debris models, animations
  and particles (client), bounce and spin, floating, invulnerability, slaved
  objects, ignoring collision with the source, fades, and
  `RequiresLivePlayer`.

All scenarios pass with v32 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `abcb96c43efd26dd` | `86d2c12cbc96d16e` |
| AI/status orders | `6d8e0432f343c37f` | `38defa594e126191` |
| Bridges | `31b87a5040a8a4e5` | `700401095600f2ae` |
| Traffic, Tournament Desert | `659d7fa23f1e893f` | `e2a8a0113259c0a7` |
| Traffic, Winding River | `c7846ba537bf6c25` | `73b90c9c42571343` |
| Long map travel | `19001e9cf07d7b79` | `fbcce4db685b1656` |
| Crush enemy / crush ally | `6673154f90155c47` / `61023fc793723150` | |
| Comanche out and back | `1daa661f220b6c06` | `9d780d87fd905bb9` |
| Group move (`m4-group`) | `c7a6bd663c77ba64` |  |
| `m5-construction` | `87cfa0440e91dd47` | |
| `m5-fight` | `9bce359838713247` | |
| `m5-garrison` | `e997321f5401f6fd` | |
| `m5-guard` | `3edeeeffc34c255f` | |
| `m5-missiles` | `a5c0f295d22ae249` | |
| `m5-production` | `c22350c83b49dcff` | |
| `m5-repair-sell` | `8b84ec96934e9d42` | |
| `m5-skirmish` | `ca57d73e030f45a7` | |
| `m5-supply` | `b6a21e62a0101954` | |
| `m5-transports` | `4b4c7efdbe9da477` | |
| `m5-tunnels` | `273c69d070ac612a` | |
| `m5-upgrades` | `88a25906ce5676b7` | |

Asset-free fixtures: `9fd5d4a24a5442f6` (ground), `cdc091a00ef422db` (bridge),
`7a1e18bf45c3d636` (head-on traffic), `39ee23a33e2cbe05` (AI/status orders).
`tests/ocl.rs` covers survivors and expiring debris on death, the
every-other-name quirk, a weapon's `FireOCL` with an offset, and determinism.
In stock `m5-fight`, destroyed vehicles now leave `GenericDebris`.

### Stealth and detection (state hash v33)

From `StealthUpdate.cpp`, `StealthDetectorUpdate.cpp`, `StealthUpgrade.cpp`,
`PartitionFilterStealthedAndUndetected` and the stealth checks in
`WeaponSet::getAbleToAttackSpecificObject`, `cannotPossiblyAttackObject`,
`AIAttackApproachTargetState` and `getNextMoodTarget`: `crates/ih-sim/src/stealth.rs`.

- `StealthUpdate` runs every frame. An object that may stealth (`CAN_STEALTH`,
  set by `InnateStealth` or a `StealthUpgrade`) becomes `STEALTHED` once
  `StealthDelay` has passed with nothing forbidding it. Forbidding conditions:
  attacking, moving faster than `MoveThresholdSpeed`, firing a given weapon
  slot, recent damage, no black market (with the original's lagging check
  timer and its random draw), being inside a non-garrison container, riders
  attacking, and `RequiredStatus`/`ForbiddenStatus`. Anything that forbids
  it restarts the delay. `UseRiderStealth` takes the rules from the first
  rider. `RevealDistanceFromTarget` reveals near the victim, and granted
  stealth (`receive_grant`) counts down for special powers to use later.
- `StealthDetectorUpdate` scans every `DetectionRate` frames (first scan at a
  random frame, as the constructor draws it), over `DetectionRange` or the
  vision range, with the kind-of filters and the garrisoned or contained
  rules. It marks stealthed non-allies as `DETECTED` for one rate plus a
  frame, and stealthed riders of a garrison for one rate plus two.
  `OrderIdleEnemiesToAttackMeUponReveal` makes idle enemies in vision range
  check for targets at once.
- A stealthed, undetected object (not a `DISGUISER`) cannot be targeted:
  auto-targeting skips it, as it skips a building garrisoned only by
  undetected stealthed enemies. Attack orders on it, aiming and firing all
  fail, and an approach stops when the victim stealths. A stealthed unit does
  not pick targets of its own unless its AI has `AutoAcquireEnemiesWhenIdle`
  `Stealthed` or it sits in a container its passengers fire from.
- Fixed while testing this slice: after an order ended, the AI went back to
  idle but slept for good, so units never auto-targeted after a move. Idle
  now runs the next frame, as in the original.
- Profiles: both profiles now exclude Rise of the Reds' archives, which its
  launcher enables in the Zero Hour folder, as Contra's does.
- Not yet: disguises (bomb trucks), the client side (opacity, heat vision,
  IR particles, sounds, EVA, radar events), slave and spawn stealth,
  `USING_ABILITY`, script-disabled stealth, `IGNORING_STEALTH` for weapons
  with a continue range, and garrison apparent owners.
- Known gap found here: `GLAInfantryRebel` never auto-targets, with or
  without stealth (it predates this slice). The new `m5-stealth` scenario
  uses a Ranger as the watcher.

All scenarios pass with v33 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `b66a15a030bcc692` | `7ac56b9893b4a7ad` |
| AI/status orders | `f4d6539552eedc52` | `485b08c8623c6dac` |
| Bridges | `f2113ff78bf64d37` | `777e9472a752d0aa` |
| Traffic, Tournament Desert | `572dfb4a3c9caf17` | `cb1ec0b8d0d15242` |
| Traffic, Winding River | `bc48bfcb54be81c3` | `8e843f481641d145` |
| Long map travel | `b85f544a8e808884` | `9441d1fcaec212eb` |
| Crush enemy / crush ally | `b930d7f761b3875e` / `02fa457177a8b8cc` | |
| Comanche out and back | `71c141e5dfd8ed33` | `7b3ddbff4135ff48` |
| Group move (`m4-group`) | `fc101c21ae726526` |  |
| `m5-construction` | `e6e3b5b83dd2abf8` | |
| `m5-fight` | `76985fc4422315a1` | |
| `m5-garrison` | `528355543aaa7e32` | |
| `m5-guard` | `657a94d170ab6135` | |
| `m5-missiles` | `25eeaac36a10fa0e` | |
| `m5-production` | `62b78ef21889e7c8` | |
| `m5-repair-sell` | `977fc3354277b28c` | |
| `m5-skirmish` | `68a0c0c249952835` | |
| `m5-stealth` | `6c54f8c35dea6a10` | |
| `m5-supply` | `3822b43b264375a2` | |
| `m5-transports` | `389e75b8cc63f116` | |
| `m5-tunnels` | `51bf256ae8d57df0` | |
| `m5-upgrades` | `666a22f53c2f8a36` | |

Asset-free fixtures: `c0152113b75327cd` (ground), `cbde734037fae148` (bridge),
`a8e0f2f6de2e439d` (head-on traffic), `060815e3e61a144a` (AI/status orders).
`tests/stealth.rs` covers the stealth delay, a guard ignoring a stealthed
unit and refusing an order to attack it, a detector revealing it so the guard
fires, moving and firing revealing it, and determinism. In stock
`m5-stealth`, Colonel Burton hides from a Ranger beside him until a Scout
Drone's detector reveals him, then takes fire.

### Shroud and fog (state hash v34)

From `PartitionCell::addLooker`/`removeLooker`/`getShroudStatusForPlayer`,
`PartitionManager::doShroudReveal`, `undoShroudReveal`, `queueUndoShroudReveal`
and `processPendingUndoShroudRevealQueue`, `DiscreteCircle.cpp`,
`PartitionData::doCircleFill`/`doSmallFill`/`getShroudedStatus`,
`Object::look`/`unlook`/`handleShroud`/`getShroudClearingRange`, and
`PartitionFilterFreeOfFog`: `crates/ih-sim/src/shroud.rs`.

- Each player has a level per partition cell (`PartitionCellSize`, 40 when a
  test fixture leaves it out): 1 shrouded, 0 fogged, below 0 clear (one less
  per looker). Every map starts shrouded.
- An object looks over `ShroudClearingRange` (default: its vision range; its
  bounding radius while under construction) for its owner and allies, or for
  everyone with `REVEAL_TO_ALL`. `ShroudRevealToAllRange` reveals to
  non-allies unless the object is stealthed and undetected. Nothing looks
  from inside a transport or tunnel; garrisoned units do.
- An object looks again when it enters another cell, changes owner, enters
  or leaves a container, dies, starts or finishes construction, or changes
  stealth status. Each old look is undone `UnlookPersistDuration` later, so
  fog closes in behind a moving unit.
- An object counts as clear to a player if any cell it covers is clear,
  fogged if none is clear but some are fogged, and shrouded otherwise.
  `ALWAYS_VISIBLE` objects and passengers are always clear.
- Fog never blocks an attack (the original dropped that check), but a human
  player's units only auto-target enemies that are clear to them. Every
  player is human until player types exist.
- sim-run prints each player's clear, fogged and shrouded cell counts.
- Not yet: shrouders (GPS scramblers), map reveals and observers (scripts),
  spied vision, box geometry (covered as a circle of the bounding radius),
  threat and value maps, and the client side (drawing, ghost objects).

All scenarios pass with v34 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `ed6acf9f6f0a65be` | `bef4bf9774b258a8` |
| AI/status orders | `ec15ffa0816ddc4b` | `6b6e002a6c0e2d22` |
| Bridges | `21ba129d1c2334db` | `c3409c8b945e3ab3` |
| Traffic, Tournament Desert | `7e23eae6df473589` | `dea5bdf21d619086` |
| Traffic, Winding River | `3148663b5eeccf07` | `69068354c58320d7` |
| Long map travel | `78b67274b6a152c3` | `3ade076c00f9741c` |
| Crush enemy / crush ally | `0ec4a25a2507d6a1` / `bd36a15e2190da7d` | |
| Comanche out and back | `a0daa5a6b8394d66` | `e44fc1c7914eb29d` |
| Group move (`m4-group`) | `e12a76290d20fe2b` |  |
| `m5-construction` | `703ccc470ca18495` | |
| `m5-fight` | `884e69494b9a7494` | |
| `m5-garrison` | `58ac686fa3fd376e` | |
| `m5-guard` | `ac46aa6b7f0780c5` | |
| `m5-missiles` | `a18964a8d4742426` | |
| `m5-production` | `13f577fa2e215289` | |
| `m5-repair-sell` | `277b16fdb945e315` | |
| `m5-skirmish` | `de46e4cdd6eaa8c2` | |
| `m5-stealth` | `771488d73ba4b3a2` | |
| `m5-supply` | `e84b45763409b8b2` | |
| `m5-transports` | `c7ec8d55c2e8fbfb` | |
| `m5-tunnels` | `d8397ae2cf1b9946` | |
| `m5-upgrades` | `1bcc653dc70eaea4` | |

Asset-free fixtures: `7ca735eeb9c78ead` (ground), `1b9523b623e4838c` (bridge),
`9698feb644191d73` (head-on traffic), `7be23028ea7345a2` (AI/status orders).
`tests/shroud.rs` covers the discrete circle, clearing for one side only,
fog returning after the persist time, auto-targeting only what the side can
see (until an allied scout reveals it), and determinism. The garrison test's
transport gained a vision range, since passengers see through their transport.

### Sciences, ranks and special powers (state hash v35)

From `Science.cpp`, `RankInfo.cpp`, `SpecialPower.cpp`, `SpecialPowerModule.cpp`,
`OCLSpecialPower.cpp`, `CashHackSpecialPower.cpp`, `CashBountyPower.cpp`, the
rank, skill and science functions of `Player.cpp` (`resetRank`,
`setRankLevel`, `addSkillPoints`, `addSkillPointsForKill`, `doBountyForKill`,
`addScience`, `grantScience`, `attemptToPurchaseScience`,
`isCapableOfPurchasingScience`, the shared special power timers) and
`AIGroup::groupDoSpecialPower*`: `crates/ih-sim/src/sciences.rs`.

- Every player starts at rank 1 with that rank's sciences and purchase
  points. Kills of enemies of a playable side give the victim's
  `SkillPointValue` for its veterancy level (its `ExperienceValue` when unset);
  enough points raise the rank, granting each new rank's sciences and points.
  The `add_skill_points` command adds points directly.
- `purchase_science` buys a science whose prerequisites the player has, for
  its `SciencePurchasePointCost` (free sciences cannot be bought).
  `GrantScienceUpgrade` now goes through `grantScience` (grantable sciences
  only).
- Special power modules keep their `ReloadTime` timer: started when the
  object is created (not while under construction), restarted on use,
  paused by `StartsPaused`, or shared across the player's objects with
  `SharedSyncedTimer` (a shared timer starts ready). Gaining a power's
  `RequiredScience` makes it ready at once. The `special_power` command
  (object, power, optional target object or location) checks the science and
  readiness, then runs the power:
  - `OCLSpecialPower`: the OCL (or the first `UpgradeOCL` whose science the
    player has) at the map edge near the source or target, the farthest edge,
    at the location, or above it, aimed at the target.
  - `CashHackSpecialPower`: takes up to `MoneyAmount` (or an upgrade amount)
    from the target's owner.
  - `CashBountyPower`: with its science, the player earns `Bounty` of each
    kill's build cost.
  - Every other power module keeps its timer and does nothing else yet.
- sim-run prints each player's rank, points and sciences.
- Not yet: player templates (intrinsic sciences and points per side),
  disabled and hidden sciences, script rank limits, special abilities that
  walk to their target, spy vision, defectors, cleanup, demoralise, Baikonur,
  `UpdateModuleStartsAttack`, view objects, `OCLAdjustPositionToPassable`,
  aircraft deliveries (`DeliverPayload`, so most airstrike OCLs create
  nothing yet), and sounds, EVA and superweapon timers.

All scenarios pass with v35 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `13088ad44dcf773d` | `3360e746df3c1d1a` |
| AI/status orders | `fc4456f70e0e7094` | `28005e0555deb960` |
| Bridges | `ac5092ac38b9b159` | `e2cfebea10efdc99` |
| Traffic, Tournament Desert | `eae556d427d06840` | `0b6577abbfe92dc3` |
| Traffic, Winding River | `a76545c8eadfe623` | `3efe9a00e7afb383` |
| Long map travel | `575dcc4525993c39` | `8284886b48d374e0` |
| Crush enemy / crush ally | `5d8ce4966122ac88` / `7b7416f455c60556` | |
| Comanche out and back | `fac465d3c1d73ad0` | `e801b47a10edbf86` |
| Group move (`m4-group`) | `07d9645db911af65` |  |
| `m5-construction` | `5b02a2552d70517f` | |
| `m5-fight` | `10c9757a57eedfe9` | |
| `m5-garrison` | `a5727bc682a4719a` | |
| `m5-guard` | `e5f7e741a83bc6d1` | |
| `m5-missiles` | `90d653499dd65126` | |
| `m5-production` | `e8f6c94a77410915` | |
| `m5-repair-sell` | `ba647ed33d3b914b` | |
| `m5-skirmish` | `e75690c639fc4542` | |
| `m5-stealth` | `5d6a41fdd31939d3` | |
| `m5-supply` | `4c738c99caffe80c` | |
| `m5-transports` | `07f2aa890356dfd4` | |
| `m5-tunnels` | `47c9e023ce6d3961` | |
| `m5-upgrades` | `b008cae75d0e1f61` | |

Asset-free fixtures: `1ff4cac75292d408` (ground), `e6e7a3fa22ae6f0d` (bridge),
`e30b8b614c47439a` (head-on traffic), `2490929e1510b83b` (AI/status orders).
`tests/sciences.rs` covers ranks from kills, buying sciences with
prerequisites and points, a power that needs a science and reloads, a shared
timer across two buildings, a cash hack, a cash bounty and determinism. In
stock `m5-fight`, player 1 earns 120 skill points from its kills.

### Crates and radar (state hash v36)

From `CrateSystem.cpp`, `CreateCrateDie.cpp`, `CrateCollide.cpp`,
`MoneyCrateCollide.cpp`, `HealCrateCollide.cpp`, `UnitCrateCollide.cpp`,
`VeterancyCrateCollide.cpp`, `ExperienceTracker::gainExpForLevel`,
`RadarUpgrade.cpp` and `Player::addRadar`/`removeRadar`/`hasRadar`:
`crates/ih-sim/src/crates.rs`.

- `CreateCrateDie` (with its die filters) tries each `CrateData` in order,
  unless an ally made the kill: it always draws `CreationChance`, then checks
  `VeterancyLevel`, `KilledByType` and `KillerScience`, picks a `CrateObject`
  by weight and places it near the body (5 then 125 units out) with a random
  facing. Crates are neutral unless `OwnedByMaker`.
- Anything that touches a crate tries to pick it up (crates have no
  locomotor, so they get their own contact pass after the traffic collisions).
  It must be non-neutral, have an AI (or be a building with
  `BuildingPickup`), match the kind-of filters, be alive, and meet
  `ForbidOwnerPlayer` and `PickupScience`. The crate must be on the ground
  and its picker not a parachute. Used crates are destroyed.
  - Money: `MoneyProvided`, plus an `UpgradedBoost` for a completed upgrade.
  - Heal: heals every object of the player.
  - Unit: `UnitCount` of `UnitType` around the picker.
  - Veterancy: levels for the picker or everyone of its side within
    `EffectRange`. As in the original, it only acts when the crate's own AI
    is heading for that object, so only pilot-style crates work.
- `RadarUpgrade` counts a radar for its player (`DisableProof` ones
  separately), removed when the building goes; `has_radar` reads the count.
- sim-run prints whether each player has radar.
- Not yet: salvage crates (need the GLA side science from player
  templates), shroud, sabotage and car-bomb crates, the computer player's
  crate hunting, parachutes, FX and animations, radar loss during power
  outages, and script-disabled radar.

All scenarios pass with v36 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `851712c37617d264` | `b656dc43b686d426` |
| AI/status orders | `29a41c8229b1474d` | `a217c92f5beeac90` |
| Bridges | `a2abfebb3077b9da` | `ed6c63e8df113c88` |
| Traffic, Tournament Desert | `93b78aa006ee1764` | `1012108bf20f202f` |
| Traffic, Winding River | `810257ee392b1410` | `b10879c1ac6f34ca` |
| Long map travel | `3e8d6a49194076ae` | `0e924ec9c61bcfd9` |
| Crush enemy / crush ally | `6087c1b510317394` / `96fec04d0f4ab4c7` | |
| Comanche out and back | `85d398f4e4e3fc70` | `0c79e3710c771f29` |
| Group move (`m4-group`) | `9737715850a2809f` |  |
| `m5-construction` | `ea5782dcf6972976` | |
| `m5-fight` | `c09c86456fc12ac2` | |
| `m5-garrison` | `309886b9ed359be8` | |
| `m5-guard` | `28964f33e18f0a2b` | |
| `m5-missiles` | `806cbcb1bca45f28` | |
| `m5-production` | `2482ba7266e428ea` | |
| `m5-repair-sell` | `8deddc1f3920dfc6` | |
| `m5-skirmish` | `7406214593905de7` | |
| `m5-stealth` | `e7da3946557882cf` | |
| `m5-supply` | `fb1d764368f35fdc` | |
| `m5-transports` | `527c1e3ac8eaaee2` | |
| `m5-tunnels` | `2fca91efee3291f2` | |
| `m5-upgrades` | `425dad8fff19bfdb` | |

Asset-free fixtures: `440fe03debd2780f` (ground), `9baf5630b40e979e` (bridge),
`c2c7d62797b37145` (head-on traffic), `359c23ced05f1d6c` (AI/status orders).
`tests/crates.rs` covers a kill dropping a neutral money crate (and not the
conditional ones) that pays the unit that drives over it, heal and unit
crates, radar from an upgrade lost with its building, and determinism.

### FX lists as logic events (state hash v37)

`crates/ih-sim/src/fx.rs`. The original calls `FXList::doFXPos`/`doFXObj` from
logic code, but everything an FX list does (sounds, particles, tracers,
scorch marks, camera shake) is client-side and uses only the client's random
numbers. So the simulation records `fx_events` each frame: which list played,
where, for which object, pointing where, and whether only one side may see it.
Events are cleared at the start of every frame and are not hashed. sim-run
checks that both replays produce the same events and counts them per list.

- Weapons (`fireWeaponTemplate`): `FireFX`/`ProjectileDetonationFX` and their
  `Veterancy*` variants for the shooter's level, not before the weapon's
  `SuspendFXDelay` has passed. A contact weapon plays at the target, others at
  the shooter. A stealthed, undetected shooter's FX are marked for its own
  side only, unless the weapon has `PlayFXWhenStealthed` or the shooter is a
  mine.
- `FXListDie` (now a die module, with its die filters): `DeathFX`, pointed at
  the damage dealer with `OrientToObject`, gated by `InitiallyActive` (default
  yes, as patched in 1.02), `TriggeredBy` and `ConflictsWith`.
- `SlowDeathBehavior` phases play the FX they already drew.
- The hash version moves because `FXListDie` modules are no longer stubs
  (module kinds are hashed); no state changed.
- Not yet: body `DamageFX`, transition damage FX, missile ignition and exhaust,
  crate, special power and construction FX, muzzle flashes at barrel bones
  (`handleWeaponFireFX`), and playing the lists (client).

All scenarios pass with v37 hashes:

| Scenario | Stock | Contra |
|---|---|---|
| Desert (`m4-desert` / `m4-contra`) | `0fd95dd0a45df9e6` | `67bd4b8cce463d28` |
| AI/status orders | `efbb1ed1fa522deb` | `94323a4e64c8c4ba` |
| Bridges | `536e09060e8444a8` | `8bc38c39e499efcb` |
| Traffic, Tournament Desert | `f146e78962ffe752` | `e062a8b07774b66d` |
| Traffic, Winding River | `76684c841471d522` | `d10f20c516aab491` |
| Long map travel | `7b3bf16420dfda28` | `c077e77911b6a5ea` |
| Crush enemy / crush ally | `672b3b3b0c8086aa` / `476e3a9017e4c395` | |
| Comanche out and back | `b666e8860e910f5c` | `3aead5adac4f1dfa` |
| Group move (`m4-group`) | `a10aebf3c6dbea8e` |  |
| `m5-construction` | `91703b09d3935d24` | |
| `m5-fight` | `032a1fb835d6e078` | |
| `m5-garrison` | `ad8a8d8c3f787b0b` | |
| `m5-guard` | `412ba6fe70a8d69c` | |
| `m5-missiles` | `37da71522f1ca8a3` | |
| `m5-production` | `2f9f699455aa30c6` | |
| `m5-repair-sell` | `00c9f92715530ff5` | |
| `m5-skirmish` | `d1b593b337167556` | |
| `m5-stealth` | `1e56265eace8676d` | |
| `m5-supply` | `8dd8a79eda259501` | |
| `m5-transports` | `4a2b8b93717d8352` | |
| `m5-tunnels` | `d39c745e2d41615d` | |
| `m5-upgrades` | `ff1df36e8c2acb15` | |

Asset-free fixtures: `955d59d4b2390e9c` (ground), `c1dc68eca8a9c275` (bridge),
`164334d065abb4ac` (head-on traffic), `c89763192dc27e57` (AI/status orders).
`tests/fx.rs` covers fire FX after the suspend delay, the hero variant, and
death FX pointed at the killer while an inactive one stays silent. In stock
`m5-fight`: 69 machine-gun and 15 tank-gun fire FX, 15 shell detonations,
and the tank and Ranger deaths.

### M5 summary

Every M5 system in the plan now has a deterministic logic slice with
asset-free tests and stock scenarios. There are twenty slices, state hash v18
to v37:

| Slice | Hash |
|---|---|
| Bodies, damage and death | v18 |
| Weapons and the attack order | v19 |
| Projectiles | v20 |
| Missiles | v21 |
| Auto-targeting and guard | v22 |
| Money, power and unit production | v23 |
| Supply gathering | v24 |
| Upgrades | v25 |
| Construction and workers | v26 |
| Repair and selling | v27 |
| Transports | v28 |
| Garrisons and passengers firing | v29 |
| Tunnels | v30 |
| Weapon bonuses and veterancy | v31 |
| Object creation lists | v32 |
| Stealth and detection | v33 |
| Shroud and fog | v34 |
| Sciences, ranks and special powers | v35 |
| Crates and radar | v36 |
| FX lists as logic events | v37 |

`ih-tools sim-run` replays every scenario twice and compares each tick's hash
and FX events. All 30 scenarios (23 stock, 7 Contra X) pass at v37.

The biggest gaps left, roughly in the order the later milestones need them:

- Player templates and sides (intrinsic sciences, so GLA salvage crates and
  side-specific powers work), player types (computer players: mood matrix,
  chasing targets, crate hunting) and teams. Needed for M7.
- Aircraft deliveries (`DeliverPayload`, so airstrike and paradrop OCLs),
  special abilities that walk to their target, spy vision, and the remaining
  special power and crate modules.
- Retaliation, `AIAttackPursueTargetState`, weapon line of sight, turrets and
  the full "can attack" check, plus retaliation by stealthed units.
- Disguises, slave and spawn stealth, shrouders (GPS scramblers) and spied
  vision.
- Damage FX, transition FX, muzzle flashes at bones, and playing FX lists at
  all: the client still has no particle or sound system (M6).
- `GLAInfantryRebel` never auto-targets (found while porting stealth).

Review list for the in-game check (when the GPU is free), using
`cargo run --release -p ih-game -- --profile profiles/stock.toml --scenario <file>`:

1. `scenarios/m5-skirmish.toml`: order units to attack, then watch them pick
   their own targets after a move. Since v33 they also do this after a move
   order.
2. `scenarios/m5-stealth.toml`: Colonel Burton should stay untouched beside
   the Ranger until the Scout Drone arrives, then take fire.
3. `scenarios/m5-fight.toml`: destroyed tanks leave debris (`GenericDebris`).
4. `scenarios/m5-garrison.toml` and `scenarios/m5-tunnels.toml`: units enter,
   fire out and leave. Passengers no longer reveal shroud from inside
   transports.
5. Fog is logic-only so far, so nothing draws it yet. Expect no visual change.

## M6. Interface and audio (in progress)

### Window layout scripts

From `GameWindowManagerScript.cpp` (`winCreateFromScript`, `parseWindow`,
`parseChildWindows`, `parseScreenRect`, the layout block and the field table)
and the status and style bit names in `GameWindowGlobal.cpp`:
`crates/ih-formats/src/wnd.rs`.

- A layout is `KEY = value;` statements plus structure words (`WINDOW`,
  `CHILD`, `END`, `ENDALLCHILDREN`, the layout block). Each window keeps its
  type, `SCREENRECT` (absolute pixels at its creation resolution) and every
  field as labelled value lists. There are typed accessors for name, status
  and style bits, the four callbacks, font, text and tooltip labels, text
  colours and draw data (image, colour, border per entry). The gadget data
  (`LISTBOXDATA`, `COMBOBOXDATA`, `SLIDERDATA` and others) stays as labelled
  lists for the window system to read.
- Two original tolerances are kept. An unknown word skips to the next
  semicolon, and because Contra's main menu has a stray `(China)` after a
  tooltip, that swallows the next statement, as in the game. `SCREENRECT`
  tokens split on spaces, commas, colons and `=`, so the stock LAN lobby's
  missing commas parse.
- `ih-tools wnd` describes one layout as a tree, or scans every layout and
  lists window types, fields and the callback names the game would look up.
  The callback names are the table the window system must provide.

| Profile | Layouts | Windows | Errors |
|---|---|---|---|
| Stock | 80 | 1,670 | 0 |
| Contra X Beta 2 | 80 | 1,689 | 0 |

Callbacks named across stock layouts: 55 system, 46 input, 20 draw,
1 tooltip, 39 layout init, 30 update and 32 shutdown.

### Live window trees

From `GameWindowManager.cpp` (`winCreate`, `linkWindow`,
`addWindowToParent`), `GameWindow.cpp` (`winPointInChild`,
`winGetScreenPosition`, `winHide`, `winEnable`) and `parseScreenRect`'s scaling:
the new `crates/ih-ui` crate.

- A layout loads into an arena of windows scaled to the display (truncating,
  as the original does) and positioned relative to the parent.
- New children and new top-level windows go to the head of their list, so
  the last window in a file is topmost. Drawing runs back to front, skipping
  hidden windows.
- `window_at` finds the topmost visible top-level window under a point, then
  descends: hidden children are skipped, and a disabled child lets the windows
  below it (or its parent) take the point. Edges are inclusive.
- `ih-tools wnd` loads every layout into one live manager at 1024×768: 1,670
  stock and 1,689 Contra windows, all found again by name.
- Not yet: modal windows, focus and capture, input messages to the system and
  input callbacks, gadget behaviour (buttons, check boxes, radio groups,
  sliders, list and combo boxes, text entry, tab controls), the callback
  table, mapped images, fonts and drawing.

### Drawing layouts (images and colours)

From `W3DGameWinDefaultDraw` (`W3DGameWindow.cpp`), `Image.cpp`
(`parseImageCoords`, `parseImageStatus`) and `W3DDisplay::drawImage` and
`drawFillRect`: `crates/ih-ui/src/draw.rs` and `crates/ih-render/src/ui.rs`.

- `MappedImage` definitions are read as texture, declared texture size, pixel
  coordinates and rotation. UVs are the coordinates over the declared size, and
  `ROTATED_90_CLOCKWISE` turns the corners.
- The window system makes a back-to-front draw list. A window with the `IMAGE`
  status stretches its state's first image (disabled or enabled) over itself
  plus `IMAGEOFFSET`. Other windows draw a one-pixel border and a filled inside
  in their state's colours. White with zero alpha is `WIN_COLOR_UNDEFINED` and
  is skipped, and `W3DNoDraw` windows draw nothing.
- `ih-render` has a 2D pass: alpha-blended textured or flat quads in screen
  pixels, batched by texture in draw order, sharing the model renderer's
  texture cache. `render_ui` draws offscreen.
- `ih-tools ui-render <layout> --out <png>` draws a layout. The stock main menu
  (63 windows, 80 quads, 30 of them images, 1,324 mapped images known) shows
  the grid frame, the logo and the button column in place, with no missing
  textures. Its backdrop is black because the parent is `W3DNoDraw`; the game
  shows the 3D shell map there.
- Not yet: text and fonts, the gadgets' own drawing (push button end caps,
  check boxes, sliders, list and combo boxes), menu draw callbacks such as
  `W3DMainMenuDraw`, the highlight state, input and the in-game window.

### Text, fonts and push buttons

From `render2dsentence.cpp` (`Render2DSentenceClass::Initialize_GDI_Font`),
`W3DDisplayString`, `GlobalLanguage::adjustFontSize`, `HeaderTemplate.cpp`,
`W3DPushButton.cpp` and `W3DStaticText.cpp`: `crates/ih-ui/src/text.rs` and
`draw.rs`.

- Fonts are TrueType files rasterised by `fontdue` into one glyph atlas, which
  the renderer takes as a texture.
  - A window's font is its header template's, else its own `FONT`, else the
    default window font (Times New Roman 14).
  - Sizes grow with the display width (`ResolutionFontAdjustment`, between
    1x and 2x), then convert at 96 dots per inch.
  - "Generals" is Arial squeezed to a 40% average width, as the original does.
  - A border colour draws a one-pixel drop shadow, and `&` hotkey marks are not
    drawn.
  - Families come from the Windows font folder (or common Linux and macOS
    folders), falling back to the game's own `GenArial.ttf`.
- Push buttons draw three images (left, tiled middle cropped at the end,
  right) when they have a middle image, otherwise one image or colours. Their
  text is centred in the state's colours.
- Static text draws its colours or image, then its text vertically centred,
  either centred or 7 pixels in, wrapped 10 pixels short of the width.
- Check boxes, radio buttons and entry fields draw as plain windows plus text
  for now. Window text comes from the string table.
- The main menu's button column renders with its labels in the right place.
  The faction and load-game sub-buttons also show, because the original hides
  them in `MainMenuInit` (still to come).

### Input and the controls

From `GameWindowManager::winProcessMouseEvent`, the gadget input functions in
`GameClient/GUI/Gadget/` and the W3D gadget draws: `crates/ih-ui/src/input.rs`
and `draw.rs`.

- Mouse moves highlight the enabled control under the cursor and tell its owner
  (entering and leaving). A pressed control captures the mouse until release.
  `NOINPUT` windows (button labels) hand clicks to their parent.
- Push buttons select on release over the button, or on press with
  `ON_MOUSE_DOWN` or `CHECK_LIKE` (which toggles). Leaving lets go of a press.
- Check boxes toggle. Radio buttons clear the others of their `GROUP` under
  the same parent. Sliders set and drag their value between `MINVALUE` and
  `MAXVALUE`. List boxes select a row. Combo boxes open their drop-down and
  pick a row. Entry fields take keyboard focus, characters up to `MAXLEN`,
  backspace and Enter.
- Each control reports to its owner (its parent) as a message. The handler is
  found by walking up past `PassSelectedButtonsToParentSystem` and
  `PassMessagesToParentSystem` windows. Clicks also produce interface sound
  events (`GUIClick`, `GUICheckboxClick`, `GUIComboBoxClick`) for the audio
  system.
- Drawing covers check boxes and radio buttons (background, checked or
  unchecked box, text), slider thumbs at the value, list rows with the
  selection framed, combo boxes (the chosen row and the open drop-down) and
  typed text. Their exact original layouts (scroll bars, column widths, cursor,
  font-based row heights) are still approximate.

### The shell and the skirmish menus

From `Shell.cpp` and the menu callbacks in `GUICallbacks/Menus/`
(`MainMenu.cpp`, `SkirmishGameOptionsMenu.cpp`, `SkirmishMapSelectMenu.cpp`,
the options and credits back buttons), `GUIUtil.cpp` and the map cache:
`crates/ih-ui/src/shell.rs`.

- The shell is a stack of layouts. Pushing hides the screen below, and popping
  removes the top and shows the one below again.
- Main menu:
  - Init hides every drop-down but the main one, the faction art and the save
    buttons.
  - Single Player, Multiplayer and Load/Replay switch drop-downs, and their
    Back buttons switch back.
  - Skirmish, Options and Credits push their screens, and Exit asks the game
    to quit.
- Skirmish setup:
  - Each slot has a player combo box: the name entry for slot 0; for the other
    seven, Open, Closed and Easy, Medium or Hard AI.
  - Each slot also has a faction (Random or a playable side from
    `PlayerTemplate.ini`), a colour (Random or a `MultiplayerColor`) and a team
    (None or 1 to 4).
  - Starting cash comes from `StartingMoneyChoice`, plus the superweapon limit
    and the map name. The map defaults to Tournament Desert.
  - Select Map lists the cache's official multiplayer maps.
  - Start checks for at least two players on a map that fits them, then hands
    the game a `GameSetup`.
- Interface sounds from clicks come out as events for the audio system.
- `ih-tools shell <window names...> [--out png]` clicks through the real menus
  headless. On stock data it finds 13 sides, 8 colours, 4 cash choices and 64
  maps, and the path main menu → Single Player → Skirmish → Select Map → OK →
  Start produces the setup (Tournament Desert, you against an Easy AI,
  $10,000). The rendered skirmish screen matches the original's layout.
- Not yet: menu transitions, the shell map and menu schemes, start positions
  on the map preview, the options themselves, preferences, the load and score
  screens, and the campaign, challenge, network, replay and save screens.

### The menus in the game window

`crates/ih-game/src/shell.rs` and `main.rs`.

- `ih-game --shell` opens in the menus, drawn by the UI pass over the loaded
  map. The map stands in for the shell map, which is not ported yet. Mouse and
  keyboard go to the window system while the menus are up, and Exit quits.
- Start Game loads the chosen map in the same window and plays the setup as a
  scenario:
  - Each playing slot gets its side's `StartingBuilding` at the map's
    `Player_N_Start` waypoint and `StartingUnit0` beside it, plus the starting
    money.
  - Random sides come from a fixed seed, and start positions go in slot order.
  - Skirmish players are numbered after the map's own players, so the map's
    civilian objects keep their owner. Before this they shared player 1 with
    the human.
  - AI players do nothing until M7.
- `ih-game --smoke --shell` clicks Single Player, Skirmish and Start through the
  real menus in a hidden window, starts the game, runs 60 frames and renders.
  On stock Tournament Desert: an Air Force General command center and dozer
  against a Demolitions General command center and worker, $10,000 each.
- Not yet: interface sounds (the audio system is next), the load and score
  screens, the in-game control bar, returning to the menus, resizing the menus
  with the window, and human players choosing start positions.

### Map previews and chosen start positions

- Skirmish setup draws the map's TGA preview from its full VFS path, fitted to
  the cached map extent. The game window and headless shell renderer use the
  same texture loader, including mod overrides.
- Start markers come from the cached `Player_N_Start` waypoints. Clicking cycles
  a position through the active players, then releases it. Changing maps clears
  choices; opening or closing a slot releases its choice.
- Game start reserves chosen positions before assigning the remaining players
  free starts. Duplicate, invalid or insufficient starts are rejected rather
  than dropping players or overlapping their bases.
- Asset-free tests cover cache coordinates, marker cycling, explicit and
  unassigned starts, inactive slots and invalid assignments.

### Interface sound playback (first audio slice)

`crates/ih-audio`, based on `INIAudioEventInfo.cpp`, `AudioEventRTS.cpp`
(filename generation, localization and play information) and `AudioSettings`.

- `AudioEvent`s inherit `DefaultSoundEffect`. Later definitions replace earlier
  ones using those defaults, matching the original parser. Sounds, volume,
  volume/pitch variation, delay, UI type, random selection and limits are read.
- Paths use `AudioRoot`, `SoundsFolder` and `SoundsExtension`. A localized clip
  takes precedence over the generic clip. Reads use the existing VFS, including
  mod mount priority; there is no asset extraction or installation modification.
- Kira/CPAL opens the system output; Symphonia decodes WAV (PCM and ADPCM), MP3
  and Ogg/Vorbis from VFS bytes. Decoded UI samples are cached and reused.
- The game consumes shell sound events. The gain combines the event's percentage,
  `DefaultSoundVolume`, `Relative2DVolume` and volume variation. Selection uses
  client-only randomness and never advances the simulation RNG or state hash.
- Active voices respect the event limit and `SampleCount2D`. Completed handles
  release their slots. This initial pool drops excess requests; original priority
  stealing and interrupt semantics are not ported yet.
- `--no-audio` disables output; hidden-window smoke checks stay silent. A missing
  audio device reports a warning and leaves the game running.
- Removed the invented `GUICheckboxClick` event: stock data has no such event and
  the original checkbox gadget does not request one. Radio buttons are also
  silent; combo opening uses `GUIClick` and list selection `GUIComboBoxClick`,
  following the original gadget sources.
- `ih-tools audio-check [event names...]` resolves and decodes the base clips
  without opening an output device. With no names it checks all UI event base
  sounds (not attack/decay or time-of-day variants).
- Asset-free tests exercise default inheritance and replacement, localized lookup
  and fallback, PCM decoding, corrupt input, per-event and total voice limits,
  cache reuse, and releasing voices by processing Kira's mock mixer.
- Linux CI installs ALSA build headers; no CI job requires an audio device.

Verification for this slice: formatting, workspace Clippy with warnings denied,
workspace tests and release simulation tests pass locally. The hidden-window
shell still starts a skirmish with audio disabled. Stock menu checks decode
three clips for `GUIClick`, `GUIComboBoxClick` and `GUIClickDisabled`; Contra
resolves those three events to two overridden clips. Both checks have zero
failures. Hardware listening review is still pending.

Next audio slices: positional world sounds and FX dispatch, attack/body/decay
and loop control, unit speech and EVA queues, streaming music and category
volume preferences. Options, the in-game control bar and other M6 UI gaps remain
as listed above.

### Positional world sounds and combat FX

- `FXList` Sound nuggets now dispatch after every simulation tick, including
  catch-up ticks and minimized-window simulation updates. Sound-only dispatch
  leaves particles and other FX nuggets for the renderer. No simulation hashes
  or simulation RNG are changed.
- World voices have a separate `SampleCount3D` budget. Gain uses
  `Default3DSoundVolume`, `Relative2DVolume`, event variation and the original
  inverse-distance attenuation, with a hard `MaxRange` cutoff. GLOBAL events
  use AudioSettings' global ranges. Out-of-range requests are culled before I/O.
- Active world sounds update their stereo panning and gain as the camera moves
  or rotates. The listener sits 50 units above the camera's terrain target.
  This is a stereo approximation; original microphone zoom rules and hardware
  surround rendering are not ported.
- Restricted FX only play for their owner. Team sharing awaits player/team
  relationships; unspecified observers cannot hear restricted FX.
- `audio-check --fx <FXList names...>` checks the actual Sound entries without
  opening a device. Explicit audio event names can now include world sounds.
- Tests cover inverse-distance falloff, cutoff, camera-relative panning, FX
  parsing, independent UI/world budgets and private-event filtering.
- Still pending: moving emitter attachment, ambient drawable loops, original
  priority stealing and full attack/body/decay loop control.

### Unit speech, initial EVA and streaming music

- `DialogEvent`s and `MusicTrack`s inherit their own original defaults. Filename
  lookup uses `StreamingFolder` or `MusicFolder`, with localized files preferred,
  and the existing VFS mount priority. Category gains use `DefaultSpeechVolume`
  and `DefaultMusicVolume`.
- Unit selection and move/attack orders request the first owned selected unit's
  inherited `VoiceSelect`, `VoiceMove` or `VoiceAttack` event. Enemy selections
  never request their voice. Unit responses expire after two seconds and replace
  older pending responses rather than accumulating stale acknowledgements.
- A separate, bounded speech channel serializes unit responses and EVA/dialog.
  Higher priority announcements run first, FIFO for equal priority, with duplicate
  suppression and expiration. A unit response cannot interrupt an announcement.
  Sound-effect voice budgets do not consume the narration channel.
- Eva.ini supplies side-specific sound lists, priority, repeat interval and
  expiration. Priority zero disables an event. Initial client-side sources are
  low power, lost units/buildings, damage to owned structures and general rank
  increases. Client snapshots and clocks do not alter simulation hashes.
- These are initial sources, not the full original EVA checker: superweapon,
  detection, upgrade, sabotage and economy failure notifications remain to wire.
  Teams, exact original interrupt/timeout policy and scripted campaign dialogue
  are also pending. EVA repeat/expiration currently use elapsed client time.
- Shell music loops the original `Shell` track. Starting a game switches to the
  matching `Game_USA_`, `Game_CHI_` or `Game_GLA_` playlist, advancing in name order
  and wrapping when the tracks end. Adaptive combat music is not ported yet.
- Music uses Kira's streaming decoder over the compressed bytes read from the
  VFS. It does not decode or cache an entire track as PCM. Replacement loads
  before the old track stops; stream errors are reported. `--no-music` preserves
  effects and speech, while `--no-audio` and smoke mode disable all output.
- `music-check [tracks...]` probes the real stream headers without an output
  device. `audio-check --eva-side <side> <events...>` checks EVA mappings and
  their actual sound/dialog assets; explicit dialog names are supported too.
- Asset-free tests cover speech priority, FIFO, duplicate suppression, expiry,
  cooldowns, disabled EVA, localized dialog, stream probing, and failed music
  replacement preserving the current track. Hardware listening remains pending.

Remaining audio parity: ambient/moving emitters, attack/body/decay loops and
original voice stealing; complete EVA sources, long campaign speech streaming,
adaptive music, and persistent category preferences in the options UI.

### Audio completion: emitter and voice lifecycles

Attack/body/decay segments now progress through finite or infinite LoopCount,
random and ALL body selection, pre/post delays and time-of-day sound variants.
Drawable ambient sounds track position and damage state; range culling, removal
and event replacement release the emitter, with decay on ordinary stops. The
bounded pool steals lower-priority voices and INTERRUPT replaces the oldest
matching event at its limit. Mock-mixer tests exercise complete loop lifecycles,
movement, stops and voice replacement without requiring an output device.

### Audio completion: streaming dialogue and saved options

- DialogEvent playback now uses the streaming decoder, including short EVA
  dialogues; long speech never enters the whole-PCM sound cache. The narration
  API exposes explicit priority/interrupt/stop requests for M7 script actions.
  Stream errors are surfaced rather than silently blocking the voice channel.
- Options' SFX, Voice and Music sliders preview changes on active sounds and
  streams. Back restores the original values; Accept saves atomically to the
  per-user ironhour/audio.toml. --audio-preferences overrides that path.
  Invalid values are rejected without overwriting valid settings. Installed
  game files and the original game's options are not modified.
- Fixed unloaded window names remaining discoverable: reopening Options now
  targets its live controls. Tests exercise actual slider input, reopening,
  cancel, accept, preferences replacement and streaming dialogue playback.

### Audio implementation closure and milestone boundary

The remaining M6 audio infrastructure is implemented for the current engine:

- Ambient and movement emitters have independent channels, move with objects,
  choose damage/time-of-day variants, and run attack/body/decay lifecycles.
  Script hooks can disable individual emitters or pause/resume ambient audio.
- Listener placement and zoom volume now follow AudioManager::update using the
  configured microphone height/percentage and zoom gain, rather than a fixed
  50-unit vertical listener. Output remains stereo through the open backend.
- EVA notifications now include failed purchases, research completion, stolen
  cash, visible heroes/superweapons, ownership changes and power readiness/use.
  Ephemeral notices are cleared each tick and excluded from deterministic hashes.
  EVA expiry and cooldown use logic time, so pauses do not consume them.
- Every Eva.ini event and side mapping is supported by the notification API.
  Beacons, team/ally relationships, sabotage and other absent gameplay modules
  must produce their notifications when those modules are ported; audio does
  not invent gameplay state for systems the simulation still lists as stubs.
- Script-requested music replacement supports fade-out, fade-in and Silence.
  The original's music changes are ScriptActions::doMusicTrackChange; their
  campaign/skirmish decisions belong to M7's scripts, not a filename-based
  combat-music guess. Streaming dialogue priority/interrupt/stop APIs are ready
  for the same script layer. These are integration dependencies, not missing
  decoder, mixer, streaming or notification implementations.
- New maps replace the audio registry from map overrides and clear old voices,
  narration state and cached samples while preserving user volume preferences.
- Offline mixer tests assert actual channel output and live mute, alongside
  emitter, priority, streaming, settings, clock and notification tests.
  `audio-render` writes review WAVs without a device. Stock EVA and Contra music
  produced non-silent PCM; `audio-device-check` opened the native device and
  submitted a GUI click. A human listening review remains a review task.

The interface closure below completes the current M6 implementation slice.

### M6 control bar and command routing

The native game now loads ControlBar.wnd, CommandSet/CommandButton definitions,
faction ControlBarScheme images and localized CommandMap bindings. Owned
selection drives command cameos; production, construction, research, science
purchases, special powers, repair, sell, guard, rally and container commands route
through simulation commands. Unsupported simulation commands stay disabled.
Prerequisites, money, science points and recharge state gate available buttons.
The setup grants the chosen side's intrinsic sciences before play.

HUD state includes production cancellation/progress, selection health, money,
power, general points, tooltips, faction art and a shroud-aware radar. Targeted
building placement previews the footprint and legality, supports wheel rotation
and Shift repeat placement; Escape cancels targeting. The original localized
hotkeys drive stop/scatter, selection, control groups, camera reset, options and
bar visibility. Pause/options and returning to the main menu are connected.
Windows recompute from creation coordinates on resize without losing entry or
slider state. The native smoke check clicks a production cameo and verifies its
queue and cost, then captures the world and HUD together.

### M6 interface closure and verification

Loading and score screens use the original WND layouts. Loading shows active
players, map preview and start markers; scores collect production, casualties,
kills and deposited supplies without changing deterministic simulation hashes.
The pause menu opens saved audio/display/scroll options, ends a sandbox into
scores, or returns to the main menu. Resolution changes resize the live UI;
cancel restores previews. Interface settings use a separate user file beside
audio preferences. Unsupported graphics/network settings are disabled.

Context cursors use Mouse.ini assets. Localized camera keys, saved views,
selection groups, general-power pages and command targeting are connected.
Radar interaction requires the simulation's radar capability; absent RadarUpdate
behavior remains an explicit gameplay dependency. Unfinished buildings display
construction progress and cannot issue regular production commands.

Workspace tests, strict Clippy and release simulation checks pass. Native stock
and Contra smoke flows click through menus, load a skirmish, queue and cancel
production through real HUD hit regions, verify cost/refund, open scores and
return to the main menu. Captured HUD/loading/score screens were visually checked.
This is sandbox verification; human play/listening review remains outstanding.

M6 does not implement missing simulation commands: attack-move, dedicated
construction cancellation and unported module actions remain disabled. Existing
M4/M5 visual/gameplay gaps still apply. Script music and dialogue requests are
not connected yet (see M7).

### Clips the game data does not ship

Checking every audio event found 19 clips that the stock (and Contra) sound
definitions name but no archive contains. All are retail data mistakes:
`Voice.ini` lists `irancl` beside `irancla`..`irancld`, `iworre` beside
`iworrea`..`iworref`, `vsupspe`, `vlisata`..`vlisate`, and `ucheer` where
the file is `ucheergl`. The original's Miles playback plays nothing when a
random pick lands on one of them.

- `ih_audio::MissingClip` marks these. Playback treats a missing pick as
  silence (UI, world, emitter and decay segments alike) and records it in
  `Audio::missing`, instead of returning an error the game logged on every
  pick.
- `ih-tools audio-check` counts them as "not in the game data" and fails only
  on real decode errors: stock 525 events, 1,666 clips, 19 missing, 0 failures;
  Contra 1,190 events, 5,053 clips, 19 missing, 0 failures.
- `ih-tools music-check` now probes every named track and reports missing
  files the same way. Stock: 68 tracks, 2 missing (the `Silence` placeholder
  `NoFilename` and an unused `Cin_USA_05_Test`). Contra: 119 tracks, 14 missing,
  12 of them `Silence1.mp3` placeholders. That file ships only in the optional
  Enhanced and The Score music packs, which the profile leaves out, so those
  tracks are silent in the game too.

## M7. Script engine and skirmish AI (first playable; played match pending)

### Script files

From `Scripts.cpp` (the `PlayerScriptsList`, `ScriptList`, `ScriptGroup`,
`Script`, `OrCondition`, `Condition`, `ScriptAction` and `ScriptActionFalse`
chunk readers, `Parameter::ReadParameter`), `DataChunkInput::readNameKey` and
`SidesList::ParseSidesDataChunk`: `crates/ih-formats/src/scripts.rs`.

- `.scb` files and maps parse into per-player script lists: loose scripts and
  groups. Each script has its flags (active, one-shot, the difficulties it runs
  at, subroutine, evaluation delay), OR-ed lists of AND-ed conditions, actions
  and "if false" actions. Parameters keep their type, int, real and string, or a
  coordinate.
- Newer chunks (condition 4, action 2) store a name key: the internal name's
  id in the file's name table, shifted past a type byte as dictionary keys are.
  The name, such as `TEAM_DESTROYED`, is the identity. Older chunks keep only
  the enum index; coverage names them from entries that store both.
- In maps the scripts nest at the end of `SidesList`, after the teams.
- `ih-tools scripts [source] [--all]` parses the two `.scb` files and every map
  and counts each action and condition by name, skirmish scripts first. Stock:
  152 sources, 0 errors, 3,983 scripts in `.scb` files and 23,906 in maps. The
  skirmish and multiplayer scripts use 60 action and 36 condition types (maps
  add 233 and 49 more). Contra: 335 sources, 0 errors, the same 60 and 36.
  Most used: `OBJECTLIST_ADDOBJECTTYPE`, `SET_ATTACK_PRIORITY_THING`,
  `ENABLE_SCRIPT`, `TEAM_GUARD_AREA`, `SET_FLAG`, `SKIRMISH_BUILD_BUILDING`;
  conditions `FLAG`, `COUNTER`, `PLAYER_HAS_OBJECT_COMPARISON`,
  `CONDITION_TRUE`, `NAMED_NOT_DESTROYED`. The full list is in
  `docs/coverage/m7-scripts.md` and sets the porting order.
- Not yet: the old-version parameter fix-ups.

### The script engine core

From `ScriptEngine.cpp` (`update`, `executeScripts`, `executeScript`,
`evaluateConditions`, `executeActions`, `newMap` and
`checkConditionsForTeamNames`, the flag, counter and timer functions,
`enableScript`, `disableScript`, `callSubroutine`), `Scripts.cpp`
(`duplicateAndQualify`, `Parameter::qualify`), `SidesList.cpp`
(`prepareForMP_or_Skirmish`, `ParsePlayersDataChunk`) and
`Player::initFromDict`: `crates/ih-sim/src/script_engine.rs` and
`crates/ih-formats/src/scripts.rs`.

- Each frame, before the objects, countdown timers tick. Then each side runs
  its loose scripts, then its active non-subroutine groups.
- A script runs when active, allowed at the side's difficulty, and past its
  next evaluation frame. A delay moves that frame on, and the first frame for
  delayed scripts is drawn at random within the first two seconds.
- Conditions are an OR of AND lists, short-circuited. True runs the actions,
  and false runs the "if false" actions. One-shot scripts then switch off.
- Ported conditions: `CONDITION_TRUE`, `CONDITION_FALSE`, `FLAG`, `COUNTER`
  and `TIMER_EXPIRED`.
- Ported actions:
  - flags and counters (set, increment, decrement);
  - timers: seconds, milliseconds, random, stop, restart, add and subtract;
  - `ENABLE_SCRIPT` and `DISABLE_SCRIPT` for scripts and groups;
  - `CALL_SUBROUTINE` for subroutine groups and scripts;
  - `NO_OP`.
- Anything else evaluates false or does nothing, and is counted in
  `unhandled`. Engine state (counters, flags, active and next-frame) is in the
  state hash. No scenario has scripts yet, so no scenario hash changes.
- Skirmish assignment:
  - The map's civilian side keeps its scripts.
  - When no other map side has scripts, `SkirmishScripts.scb` gives each
    skirmish side its list by player name, using the file's `ScriptsPlayers`
    chunk.
  - Each AI player gets a copy of the list of the first skirmish side whose
    faction has its `PlayerTemplate` `Side`; human players get the civilian
    list. Each general has its own side and list.
  - Copies are qualified with the start index: script and group names, and
    script, team, counter, flag and subroutine parameters, gain the suffix.
    Side parameters naming the template player are renamed to the player.
- `ih-tools skirmish-scripts [map] --faction --difficulty --frames` runs a
  human and one AI general on a map headless.
  - On stock Tournament Desert (USA, Normal, 1,800 frames) the AI gets 323
    scripts in 32 groups, and the run ends with 78 counters and 15 flags.
  - It reaches 20 unported entries, the next porting order. Most met:
    `MUSIC_TRACK_HAS_COMPLETED`, `SKIRMISH_PLAYER_FACTION`, `BUILT_BY_PLAYER`,
    `PLAYER_LOST_OBJECT_TYPE`, `SKIRMISH_SPECIAL_POWER_READY`,
    `PLAYER_HAS_OBJECT_COMPARISON`.
  - Actions reached: `OBJECTLIST_ADDOBJECTTYPE`, `SET_ATTACK_PRIORITY_THING`,
    `SKIRMISH_BUILD_BUILDING`, `PLAYER_GIVE_MONEY` and others.
- Not yet: UI-interaction flags, fades, and the conditions and actions only
  campaign maps use. Whether the civilian list should also stay with the
  civilian player once a human takes a copy needs checking against the original.

### World conditions and faction construction

World queries now resolve qualified player names and the This Player/Enemy/Local
aliases, object-type lists, faction/count comparisons, named objects, credits,
energy, upgrades, science and ready powers. Object-loss comparisons retain their
previous counts in deterministic state. Object-list maintenance, money changes
and base/unit construction toggles execute against real simulation state.

`ScriptTeams` dictionaries are parsed from SCB files. The headless runner can
dump assigned scripts and team dictionaries with `--dump`, and now creates the
starting buildings/units, money and intrinsic science before running scripts.
Faction construction reads AIData's SkirmishBuildList, transforms the plan about
the starting command center, marks requested entries and uses real dozers,
placement checks and paid construction. Frame-zero dozer orders are now valid.
AI base requests and object-list/count state participate in the state hash.

### Team work orders and native skirmish integration

Qualified SCB team prototypes now drive real recruitment and factory work
orders, with production-condition/difficulty checks, priorities and instance
limits. Produced objects join their requesting team; creation scripts run in
that team's context. Guard, hunt, transport/garrison/exit, command-button power
and upgrade actions are connected. Trigger polygons and skirmish perimeter
aliases support area value/count checks and start-position conditions.

AI supply requests find paid, legal construction sites near warehouses.
Completed supply centers now run the one-shot free-unit SpawnBehavior path;
other SpawnBehavior variants remain explicit stubs. Collector replacement uses
AIData's difficulty-specific gatherer counts. Tests verify team production costs
and membership, and that the free spawn waits for construction and runs once.

Menu-started skirmishes now assign scripts, teams and faction build lists.
Starting dozers are moved out of terrain/structure cells blocked for their
radius. Newly constructed/produced templates load their draw assets as needed.

### The computer player

From `AIPlayer.cpp`, `AISkirmishPlayer.cpp`, `Team.cpp`, `AI.cpp` and
`ScriptActions.cpp`: `script_engine/teams.rs`, `script_engine/building.rs` and
`script_engine/world.rs`.

- Team building follows the original: the teams whose production condition holds
  compete by priority, one of the highest is drawn at random, and its units are
  recruited from teams that can spare them or trained. A team out of time goes
  with its required units or disbands. Teams under strength are reinforced.
  Scripts run on creation, enemy sighted, all clear, idle, unit lost and team
  destroyed, and success and failure move a team's priority.
- Base building follows the general's build list, rebuilds lost structures,
  replaces dozers and adds base defences and supply centres. Sciences are bought
  in the order of the side's `SkillSet`s.
- `TEAM_ATTACK_AREA`, `TEAM_SET_ATTITUDE`, `RECRUIT_TEAM`, the command-button
  team actions and nearest-team building work.
- A dozer is no longer pushed off its own building site (`fixInvalidPosition`
  exempts dozers). This was what stalled most bases.
- The locked Boss General is no longer offered as a skirmish side: 12 remain.

### Fixes that finished matches needed

- Gridlock. The original lets bodies overlap in several cases, which dissolves
  jams; bodies here never overlap, so a ring of units waiting for each other
  stood still for good. A ground unit that has had an order to move for five
  seconds (`GRIDLOCK`) without moving now passes through others for two. This is
  a deviation. It changes the replay hashes of `m4-group`,
  `m4-traffic-bridges-contra`, `m5-supply` and `m5-transports`; their orders end
  with the same outcomes. `m5-construction` changes with the dozer fix.
- `KillWhenRestingOnGround`: wreckage dies where it lands instead of piling up,
  which changes the hashes of `m5-fight` and `m5-missiles`.
- A weapon with `WeaponSpeed = 0` (`TroopCrawlerAssault`) never lands its damage,
  instead of overflowing the frame count.
- A factory without an exit refuses orders instead of taking the money and losing
  the unit.

### Match checks

Every general at each difficulty plays a match to its result: 36 of 36 won by the
computer against an idle USA player on stock Tournament Desert, both starting
with one command centre and dozer. Frames to the result (30 per second):

| General | Easy | Normal | Hard |
|---|---|---|---|
| America | 28,131 | 11,944 | 8,505 |
| AmericaLaserGeneral | 27,756 | 11,032 | 6,302 |
| AmericaAirForceGeneral | 60,856 | 12,364 | 21,867 |
| AmericaSuperWeaponGeneral | 60,702 | 31,487 | 20,256 |
| China | 60,553 | 10,776 | 7,699 |
| ChinaNukeGeneral | 61,670 | 12,714 | 7,546 |
| ChinaTankGeneral | 60,044 | 10,188 | 8,127 |
| ChinaInfantryGeneral | 62,711 | 8,849 | 6,654 |
| GLADemolitionGeneral | 38,386 | 13,526 | 11,260 |
| GLA | 60,053 | 13,356 | 9,288 |
| GLAStealthGeneral | 78,584 | 25,554 | 8,184 |
| GLAToxinGeneral | 60,033 | 14,450 | 7,548 |

Easy is slow by the stock scripts' own timers: they launch attacks 210 seconds
apart and escalate one step every 20 seconds.

Two computer players against each other on Hard (Tournament Desert) also finish:
GLA beats China at frame 40,974, USA beats China at 11,247, the Tank General beats
the Air Force General at 11,334, and the Toxin General beats the Air Force General
at 17,214. So do Hard games against an idle player on Alpine Assault (USA, Nuke
General) and Winter Wolf (GLA, China).

`ih-tools skirmish-scripts` plays a match headless and prints the result, what
each builder is doing, units that are ordered to move but stand still, refused
orders and unhandled script calls. `--opponent` puts a second computer player in
the other slot.

### Left for later

- Needs simulation work planned for M8: `TEAM_HUNT_WITH_COMMAND_BUTTON` (capturing, sniping, demo charges and other
  special abilities); `TEAM_GUARD_IN_TUNNEL_NETWORK`;
  `TEAM_CAPTURE_NEAREST_UNOWNED_FACTION_UNIT`; `PLAYER_TRIGGERED_SPECIAL_POWER`
  and `PLAYER_COMPLETED_SPECIAL_POWER`; GLA rebuild holes; attack-move.
- Spy satellite pings never expire (`DeletionUpdate`,
  `DynamicShroudClearingRangeUpdate`), so the area they reveal stays in view.
- `MUSIC_SET_TRACK`, `MUSIC_TRACK_HAS_COMPLETED` and `SPEECH_PLAY` are not
  connected to the audio engine.
- The conditions and actions that only campaign maps use.
- A person has not yet played a full match against the computer.

## M8. Mod hardening and release (started)

### Aircraft and airfields

From `ParkingPlaceBehavior.cpp`, `JetAIUpdate.cpp`, `JetSlowDeathBehavior.cpp`,
`HelicopterSlowDeathBehavior.cpp` and `InstantDeathBehavior.cpp`: `airfield.rs`,
`jets.rs` and `crash.rs` in `ih-sim`.

- An airfield keeps a place for an aircraft from the moment it is ordered, and
  refuses an order when it is full. Cancelling the order or losing the aircraft
  frees the place. The hangar door stays open while its place is taken.
- An aircraft is built in its hangar, taxis to its place, waits for a runway,
  takes off (side by side when both runways are free), attacks, returns, lands,
  taxis back and reloads. Orders given on the ground wait until it is in the air.
  Helicopters lift off from the helipad and need no place.
- Attack runs fly over the target. Weapons that reload at base send the aircraft
  home when empty; one with nothing to do goes home after its idle time. Guarding,
  the Aurora's supersonic run, sneak-attack offsets and targeter limits are in.
- A damaged aircraft ordered to its airfield lands and is repaired; helicopters
  then lift off again. In the game, right-clicking your own airfield gives that order.
- When the airfield dies, or is sold, its parked aircraft go with it. The ones in
  the air return, circle, lose health when out of ammunition, and move to another
  airfield with room.
- Shot-down jets fall forward and blow up on the ground, helicopters spin down and
  leave a hull. One killed on its parking place blows up at once.
- The computer player builds and flies them, and counts an aircraft with a waiting
  order as busy.
- Drawn: hangar doors, engine flames and afterburners, the parked height.

Fixed on the way:

- The `DestroyDie` that every object inherits from `DefaultThingTemplate` was not
  dropped when the object defined its own ending, so infantry and others vanished
  instead of playing their slow death. It is now dropped for the slow, jet,
  helicopter and instant deaths. Classes whose own ending is not ported
  (`KeepObjectDie`, structure collapse and topple, battle bus, neutron missile, and
  civilian buildings that leave rubble) still use it as a stand-in.
- An aircraft without `JetAIUpdate` (a Chinook) ordered into an airfield crashed the
  first version of this work; it then stopped over it; it now lands (see below).
- `map-render --scenario` draws units built during the scenario.

Checks: `tests/aircraft.rs` (11 tests on a made-up airfield), and four scenarios:

| Scenario | Hash |
|---|---|
| `m8-airfield` (Comanche and two Raptors: sortie, repair, guard) | `4be61c96b1375377` |
| `m8-airfield-lost` (MIGs lose their airfield and find another) | `0a62ce35bf07c540` |
| `m8-aurora` (Aurora and Raptor against a Gattling Cannon) | `ec879cf1ccc6dde2` |
| `m8-airfield-contra` (Contra X F-16XLs; a Comanche repaired) | `77387378daf3f0cb` |

All 34 scenarios replay with matching hashes. The older scenarios' hashes all
changed, because the list of modules is part of them. The 36 matches
against an idle player (every general at each difficulty) are still all won.
Five Hard games between two computer players, each against the Tank General, end as
they did before aircraft: the Air Force General loses and four are undecided after
60,000 frames.

Not yet:

- Aircraft carriers (`FlightDeckBehavior`), aircraft that only deliver
  (`DeliverPayload`: paradrops and airstrikes), countermeasures, flying around tall
  buildings, handing parked aircraft over when an airfield is captured.
- Ejecting pilots (`EjectPilotDie`), rolling and pitching in turns, looping crash
  animations, smoke that follows a falling aircraft, the lock-on cursor, some sounds.

### Transport helicopters

From `ChinookAIUpdate.cpp`, `AIRappelState` in `AIStates.cpp` and
`ActionManager::canGetRepairedAt`: `chinook.rs` in `ih-sim`. Contra X uses the same
class for its Air Force helicopters, the Comanche included.

- A Chinook lands when someone wants to get in or out, stays down while they do, and
  lifts off again. Soldiers walk to where it comes down and follow it if it moves.
  On the ground it stands in others' way like a vehicle. Other orders wait until it
  is in the air.
- Sent to an airfield, it lands beside it, is repaired and lifts off. An order given
  during the repair ends it.
- Combat drop: it flies over a point or a building and lowers its ropes, and those who
  can rappel go down. Into an enemy building each kills up to two of the garrison
  (and dies on killing two), then the rest take it over; at a full one, they end beside it. The game's
  Combat Drop button gives the order.
- Carrying passengers costs it the supplies aboard and stops the gathering. Supply
  Lines adds to each of its deliveries.
- Shot down in the air, it takes its passengers with it.

Changed on the way, for everyone:

- `findPositionAround` tests the real shapes instead of their bounding circles. Contra X
  maps have flat objects so wide that no spot ever counted as free. Supply trucks,
  builders and new units therefore wait or stop closer to buildings.
- The transport a unit is getting into no longer blocks its own path, as in the original.
- A walk out of a building no longer ends inside its wall. The original has the rule
  that caused it (`buildActualPath` steps back from a pinched goal); this is an
  ironhour exception.

Differences: a unit without a container (the Contra X Comanche) carries out an order
given on the ground once it flies, where the original forgets it; a repaired helicopter
is done with its airfield at lift-off.

Checks: `tests/helicopters.rs` (14 tests on made-up data), and two scenarios:

| Scenario | Hash |
|---|---|
| `m8-chinook` (boarding, unloading, a building stormed, repair) | `7b3e684c940bc8e4` |
| `m8-chinook-contra` (Contra X: boarding, a drop, repair) | `7838de2f5539ba0e` |

All 36 scenarios replay with matching hashes. Besides the two airfield ones above, five
older ones changed: `m4-air-contra`, `m5-construction`, `m5-production`, `m5-supply`,
`m5-transports`. The 36 matches against an idle player are still all won, and the five
Hard games between computer players end as before (the Air Force General loses, now
after 47,548 frames; four undecided after 60,000).

Not yet: moving to a point to unload there and leaving the map (used by reinforcement
scripts), riders on a Helix's back, the drawn ropes, rotor wash, and boarding a
transport by right-clicking it in the game (the Enter button works).
