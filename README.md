# Morrowell

Terraria's openness, Noita's world (every material is a simulated cell),
Hollow Knight's movement and combat. Co-op. Rust + Bevy 0.19.

`SPEC.md` is the contract. `PLAN.md` is where we are. `legacy/` is the April 2025
prototype, kept for reference.

## Run

A plain launch opens Morrowell. `tools/morrowell.sh` runs the local release build.
Use the mouse or navigate with Up/Down, change values with Left/Right,
select with Enter and go back with Esc. F2 opens Dev World and Arena.

Continue opens the most recent play save. Worlds includes developer saves.
New World keeps size, difficulty and seed in memory until Create World.
An existing world opens with its saved difficulty. To try the menu in
isolation, set `PLATYPUS_SAVE_DIR` to a fresh folder.

The title uses its own unsaved simulation. The sky, lighting and props run
normally. The camera and moon are staged in `crates/game/src/title/scene.rs`.
Navigation and the draft live in `title/flow.rs`, layout in `title/view.rs`.
New World and Continue stay in this window. While the chasm fills the
screen, the bar tracks world planning, reading a save and loading the
terrain around the player. The game fades in once the camera has settled.
The arrival title uses the player's position and waits for a steady
crossing before announcing a new biome.

The title traveller wears the starting outfit. In play, stand still next
to a campfire for six seconds to sit facing the fire. Moving or using a
tool interrupts the pose. Equipment, collision and healing stay unchanged.

```sh
cargo run -p platypus --release                    # the game
PLATYPUS_WORLD=flat cargo run -p platypus --release  # an empty sandbox box
PLATYPUS_WORLD=arena cargo run -p platypus --release # the arena: dummies, pause/step/slow motion (P . ,), boxes (Y), O spawns what's picked in its panel (a pack, or one kind)
PLATYPUS_WORLD=arena PLATYPUS_ARENA=cave cargo run -p platypus --release  # its floor another way: flat, cave, slopes, stairs, course (the way-finding course), real (seed 1's start), real:SEED:X:Y
```

The bestiary: F12 (anywhere; in the arena, its panel's "Bestiary"): every creature as a
card, searched as you type, filtered by part (foe, critter, villager, thing) and kind; one
opened shows its numbers, how it takes each kind of hurt, its moves, and, in the arena, the
real creature live on a stage (standing, walking, its weapon, each move with what it can
hit drawn over it), with Place, Fight, Open file and Reload. Edit its file (or `moves.ron`)
while it fights: Reload (or saving the file) changes the creatures already about.

A fight as a test: in the arena's Fight section, Record (everything is reset first), fight,
"Stop and save" (`saves/fights/fight-N.ron`); "Replay the last" plays it back. Headless:

```sh
PLATYPUS_REPLAY=saves/fights/fight-1.ron PLATYPUS_WORLD=arena PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 ./target/release/platypus   # exit 0: it ended as recorded
```

The bestiary written out, to check a creature without opening the game (cards, live
strips of everything it does, its numbers in `bestiary.md`; every creature in ~2 min):

```sh
cargo build --release -p platypus && ./target/release/platypus-bestiary out/ spider troll   # or no names: all of them
```

```sh
PLATYPUS_WORLD=small cargo run -p platypus --release # the small world preset (12288 × 6144; medium 49152 × 24576; default large, 196608 × 49152)
PLATYPUS_SEED=42 cargo run -p platypus --release     # another world
PLATYPUS_SPAWN_X=3900 cargo run -p platypus --release  # start elsewhere (e.g. the tundra; worldview lists the biomes)
PLATYPUS_SPAWN_Y=4800 cargo run -p platypus --release  # start on a cave floor that deep (4800 = the deep band: mithril, rubies)
PLATYPUS_SPAWN_X=23550 PLATYPUS_SPAWN_Y=18000 cargo run -p platypus --release  # inside a crypt (worldview lists where they are)
```

Look at a whole generated world, or a region of it at 1:1, without starting the game:

```sh
cargo run -p platypus_worldview --release -- --out world.png                  # all of it, ~2048 px wide
cargo run -p platypus_worldview --release -- --region 24000,18150,1800,750    # x,y,w,h in cells (y up)
cargo run -p platypus_worldview --release -- --seed 7 --preset small --scale 6
```

A strip down the left edge marks the vertical bands (sky, peaks, surface,
underground, caverns, deep, underworld); the dashed cyan line is sea level; a
strip along the top shows the biomes. It also prints the biomes, lakes and sky
islands with their positions, to point `--region` at.

The toolchain is pinned in `rust-toolchain.toml`; rustup fetches it on first build.

**Play:** A/D move (you always face the cursor; moving away from it you backpedal) · hold Ctrl to crouch and creep through three-block gaps. Release it under a low roof and you stand as soon as there's room · in water, hold Space to swim toward W/A/S/D · Space jump (hold for height, tap for a hop, again in the air
for up to three air jumps (each resets a fall), against a wall to wall-jump) · S (or ↓) drops through a wooden
platform · Shift dash (the dodge: a moment untouchable, costs stamina) · + and − zoom (the keys that type them, on any layout; the
keypad's too)

**Hands** (the default; items in `assets/data/items.ron`, icons in `icons.ron`; what you hold shows in your hand and moves: tools swing as they mine, wands point as they cast, a held torch burns — `held` in `weapons.ron`): 1–0 or the mouse wheel pick a hotbar slot, X the next of three hotbars ·
LMB use it (hold it with the cursor below you to dig straight down, beside you for a
tunnel: the smart cursor digs a hole you fit; Alt toggles it; what the pick will take is lit yellow) · C switches the
pickaxe between a block at a time and a round bite out of the rock nearest you toward the cursor (it
can't reach through rock) · hold Ctrl for the
right tool for what's at the cursor (auto tool) · the key left of 1 (or F1) switches
to the dev tools and back · swords and a bow: the shortsword, longsword and bow start on hotbar 2 (X, then 7, 8 or
9; 60 arrows beside them). Hold LMB with the bow to draw, let go to loose. Swords: hold LMB to swing at the cursor through the combo. In the air, S + LMB (or LMB aimed well
below you) strikes down: whatever it hits bounces you up a jump's height and gives back your air jumps and
dash (creatures, hostile spits and bolts, lava, fire, acid, webs). The shortsword slashes under you; the
longsword plunges, point down and falling fast, bouncing on as long as S is held and slamming what's near
where it lands (weapons and moves in `assets/data/weapons.ron`) ·
A ladle, bucket or flask: RMB fills it (at a furnace, melts bars and ore from your pack into it), LMB pours it at the cursor · F kicks what's at your feet (logs and other objects by their weight, sand and gold, items, barrels; creatures take a blow: 8 damage and a knock) · Gold (top right, under the bolts) is dust in the world, one cell a coin: it bursts out of the dying and out of chests, glitters and glows, and is taken when you walk into it ·
**Villagers:** a new world starts on a plain with a village beside it
(the guide, the smith, the healer, the merchant; `assets/data/creatures/`).
Walk up to one and it talks; right-click it for what it does for gold: click
a row to buy one (Shift: ten), the healer heals, and the merchant buys what
you drop on its $ slot.

Some have more to say than that: a conversation (`assets/data/talk/`, one
file each) runs down a column at the right of the screen, beside a painting
of whoever's speaking (`assets/portraits/`, made from any painting by
`tools/portrait.py`). Lines come in letter by letter; Space, Enter or a click brings the rest, then goes on; a number, or a click
on it, says that; the wheel looks back; Esc leaves. A line with no
`who:` is narration, set in italics with no name to it. Lines and replies can
wait on what's so (`when:`), and parts can give things and note them of you
(`does:`). A file's checked by the tests: everyone and everywhere it names,
and that it can be got to the end of whatever's said.

**The haunted manor**: one to a world, about fifty rooms, from its attics to
the mine under its cellars (`crates/worldgen/src/sites/manor.rs`). Its front
doors are barred from the inside. What happened there is only told by the
house: letters and books lying about (right-click to read,
`assets/data/pages.ron`), and what's left of the household. What you do there
is remembered and shows in the house after (`crates/game/src/manor/`; its
people in `creatures/custom/household.rs` and `poltergeist.rs`). To start in it:
`PLATYPUS_SITE=haunted_mansion`.

The game saves (to `saves/<world>-<seed>/`, every minute, on quitting and with
Ctrl+S) and loads that save at start: what you changed in the world, where you
are, what you carry and wear, chests, stations, creatures. `PLATYPUS_SAVE=name`
picks another, `PLATYPUS_SAVE=off` turns it off, `PLATYPUS_FRESH=1` starts over
(the arena and flat sandboxes don't save unless `PLATYPUS_SAVE` is given; the
start kit is only for a new game: a loaded save has what it had).
Crafting: with the inventory open, the panel on the right lists what you can
make (click one to make it) and, dimmed, what you're short of; a recipe shows
once you've held something that goes into it. Some need a station near:
workbench (planks, by hand), furnace (stone, planks, torches, at a workbench:
smelts ore into bars), anvil (iron bars: tools, armour, hooks), arcane altar
(unlocked by finding gems: wands and staffs). Set a station down like a chest;
a pickaxe takes it back. Milestones (first ore, first bar, the caverns, a troll
killed...) pop up at the top and give things or unlock recipes
(`assets/data/crafting.ron`, `progression.ron`).
Esc (or I) opens the inventory: drag stacks between slots (or click one up and
click it down), right-click takes half, Shift-click moves across, hover for what
it is and does, click outside to throw it out. Under the pack, Crafting opens
the crafting panel (tabs by sort, click a recipe to make one) and Quick sort
tidies the pack; Settings, bottom right, is the game menu (save, quit). Potions: click one in the hand, or H for the first healing one you carry (it heals 10 a second,
then potion sickness for a while); the screen's edges flash red when you're hurt, breathe slowly red at low health, glow green
when you heal. Boots can fly: in rocket boots (worn from the start while developing), hold
Space in the air to thrust up (3 s, refilling whenever they're not firing, a moment after they stop, over as long as they fire; under water
they fire too, at about half thrust, bubbling, no flame; the exhaust is fire that burns
what's under you and lights grass and wood; their charge shows top right while worn); cloud boots (in the pack) give a triple
jump. E throws the grappling hook (worn in the Hook slot from the start while
developing) at the cursor, Terraria's: it grabs rock, platforms, chests, bodies
and creatures, pulls you straight to what it holds and you hang there (S stops
the pull). It's a real rope: S pays it out to hang lower, W climbs it, A/D pump
a swing; press away from a wall you're against to kick off it; it wraps round
corners it's pulled over, and pulled in onto one you slip round it. Hung from a
ledge's lip, W (or pressing toward the ledge) climbs up onto it. Space jumps off
it (a full jump on top of the swing), E again hooks somewhere else. It comes
loose if you dig out what it holds. Something smaller than you (a
chest, a body, a bat) is pulled to you instead. Gear (armour, trinkets) goes in the
Worn column beside it (drag it there: the slots it fits light up white; or Shift-click it on and off); the Stats panel
shows what it adds up to, and a piece's tooltip compares it with what you wear. Gear found in
chests is rolled: common, uncommon (green), rare (blue), epic (purple), with bonuses named
into it ("Keen longsword of Slaughter"), better the deeper it's found. Creatures leave bodies: right-click one to loot what it wore and
carried (the chest window; R takes all); an emptied body fades. Enemies wear and wield gear
(`wears` in their creature file, their weapon as an item), rolled where they spawn: what they
wear is what they drop. Uniques (the Troll's Club, the Broodmother's Fang: venom on hit) are
legendary and rare. Mining and building work in 6 × 6-cell blocks;
the outlined block is the one you'll hit (the first minable block on the line from
your hand to the cursor, so you dig the face you see) or fill (under the cursor,
or against whatever the line meets). What you mine drops out and drifts to you;
blocks count in cells, shown as whole blocks. You start with a copper pickaxe and
axe, torches, bombs, platforms, foci (6–0: radiant, fire and acid wands, fire and
storm staffs; more on hotbars 2 and 3: the radiant, frost and blaze staffs are
hotbar 3's 8, 9 and 0) and glow sticks (in the pack).

**Magic:** wands and staffs hold their spells (recipes in
`assets/data/spells.ron`): a wand one (LMB), a staff two (LMB and RMB); what a
focus holds shows in its tooltip. A found wand or staff
rolls its spells from its element's (any, for a plain one) up to its tier (wands
1, staffs 2: lightning and the flame jet are staff spells). Its stats (and your
gear's) make them stronger: a fire wand's +40% fire power, spell power, cast
speed. Each focus glows and gives off sparks at its tip (its `aura` in
items.ron: embers, frost mist, crackle, acid drips), more while casting.
Casting costs mana (the blue bar, refilling). A spell is a list of runes
(`assets/data/runes.ron`, hot-reloaded): a carrier (bolt, orb, arrow, flame
stream, lightning), what it carries (spark, blast, ignite, heat, frost, acid,
water) and modifiers (heavy, fire trail, quick, trigger). Beams are held: an
instant line from your hand to whatever it meets, what it carries going off
there every tick. The frost staff's frost ray freezes water it plays on (sweep
it over a lake for an ice bridge) and crusts lava to stone; the blaze staff's
fire ray lights what burns at range and boils water; the radiant staff's
vaporiser eats what it plays on (dirt at once, stone in a moment, bedrock never)
and burns through armour, and its right button throws a star bomb (a bouncing
star that vaporises soft ground and throws what's near; no fire). Their right
buttons conjure: the frost staff raises an ice wall where you aim (it melts,
slowly; enemies hack at it), the blaze staff a wall of flame that burns five
seconds; the acid staff (in the pack) drops a toxic cloud, a heavy gas that
sinks into pits, eats at what breathes it and flashes into fire when lit. Gases
are drawn as a haze now. Spells called from the sky need open sky (under a roof
or underground they fizzle): the storm staff's right button calls lightning out
of a storm it gathers over the spot (rain comes with it, in worlds with
weather); the fire staff's calls a meteor, a burning rock that leaves a crater,
fire and a splash of lava. Void (the void wand and staff, in the pack; the camera
glides after you when you blink or go through a portal): the
wand blinks you to where its bolt lands, moving as you were; the staff's left
button opens portals (cast twice for a pair: whatever goes into one comes out
of the other, its speed turned to face out: you, creatures, chests, spells,
water and sand), its right a stasis bubble (everything in it stops for a few
seconds, then goes on as it was: freeze a fireball, walk round it). The radiant
wand has the spark bolt; the storm wand (in the pack) a shock bolt that arcs
where it lands, into water and what's wet. The gravity
wand (hotbar 2) holds a well at the cursor while you hold the button: it lifts
what's loose and tears out rock, spins it in a ball, carries creatures it can
lift; swing it (whip it and some flies off), let go to drop it all. Swing the well and let go to throw what it holds (an orc thrown hard takes fall
damage when it lands; rock dropped on something hurts it). The force wand is a
telekinetic shout from you toward the cursor: left flings everything in the cone
away, right drags it in. Pushed at the ground it throws you up (hold it to hover),
at a wall it kicks you off it; pulling at a ceiling hauls you up. Held spells drain mana and it doesn't come back while you hold them.
The staffs are level II of both: bigger, stronger. Spells work
through the cell sim: a fireball's blast is a bomb's, smaller, and can hurt
you; the storm wand's lightning is the sky's, from the wand, and charges any
water it strikes (everyone in the pool is shocked, you too). Acid eats most
things softer than hard rock, not glass or gold. Fire into water is doused in a
burst of steam; fireballs skip across water if they come in low; frost freezes
water into ice you can stand on (the frost wand, hotbar 2) and slide on (ice is slippery for
every creature; it doesn't chill you, a frost bolt does); bolts fizzle out
underwater; blasts in water throw it up. Chests sit in cave pockets underground
(right-click to open, R takes everything, loot by depth in `assets/data/loot.ron`);
mine one to take it with you.

**Dev tools** (the key left of 1, or F1, switches to them and back; a panel on the
right has a button for every dev action, with its key; tuning in `assets/data/tools.ron`, hot-reloaded):

| Key | Tool | LMB |
|---|---|---|
| 1 | Pickaxe | mine the playfield (rock, dirt, logs on the ground; not standing trees); each cell takes damage until it reaches its `hardness` (dirt fast, stone slow, obsidian slower, bedrock never). Cracks show as darkening |
| 2 | Bomb | throw toward the cursor; bounces, explodes after the fuse: crater, hot debris, flung sand/water, fire, smoke, screen shake + flash, damage + knockback. Bombs don't set each other off (`chain_reaction` in `tools.ron`), so a string of them digs a shaft |
| 3 | Spawner | pour the selected material; Q/E cycle through every material; Shift also replaces solids |
| 4 | Igniter | set flammable things alight (wood, oil, coal, grass) |
| 5 | Eraser | delete instantly |
| 6 | Heat / Freeze | heat what's under the cursor; Shift freezes. Rock glows then melts to lava (1400 °C), sand turns to glass, water boils or freezes, wood and oil ignite, methane explodes |
| 7 | Glow stick | throw one; it glows green or blue for 90 s |
| 8 | Axe | cut the background: standing trees, burnt trunks, cave walls, wherever the playfield in front is empty. Chop a trunk to fell a tree |

The pickaxe only digs the playfield, the axe only the background; the eraser and
the heat tool reach both. RMB erases with any tool · the wheel (or `[` `]`) radius · + and − zoom · Tab free camera
(WASD flies, Shift faster) ·
dev actions (letters in dev mode, F-keys always, or the panel): H performance HUD
(F3) · J chunk borders + dirty rects (F4) · V thunderstorm here (F5) · B clear skies (F6) ·
F2 (U in dev mode) up to the surface · the dev panel's reset buttons (click twice): reset the world (the land as the seed made it, what's in it gone; you and your pack stay, back at the start) or reset everything (a fresh start) · N lightning at the cursor (F7) · M +3 hours (F8) · K lighting off (F9) · L light (a small beam, a big one, a torch in the off hand, none) · G plant a torch · O spawn a warband (a troll, three orcs, two archers; packs in `assets/data/packs.ron`, or pick one kind in the arena panel) · the HUD at the top right shows life as
hearts (20 a heart), mana as blue stars and stamina as green bolts (20 each), and
status timers under them (what's on you as a percentage each, Noita's way: wet, acid,
oil, blood at once, never more than all of you; wading in water washes acid off, a
puddle at your feet wets them but won't put you out; fire too is a share of you: embers underfoot light a little of you
and it soon burns out, standing in flames all of you; wet takes its place (a puddle knocks it down), oil spreads it; a step in acid clings and eats
until it wears off or you jump in water; burning shows as flames all over you and a
flickering firelight); underground it's dark: the lantern you always carry only shows you and
the rock beside you, so bring a torch or a light, and what lives there shows as eyes in the dark
(crisp, blinking; bats grey-brown, vampire bats red); the caves hold oil pools, acid pools in acid-proof crust, loose
TNT barrels and dynamite and now and then a miners' camp (a mine cart loaded with TNT, a barrel, dynamite, a lantern):
hit them, shoot them or set them alight and they blow (in a chain) — do it from afar; big spiders are tougher, spit a
lot of acid, bleed acid, shrug acid off, and keep their legs curled when dead; dying just refills health (`PLATYPUS_RESPAWN=1` to respawn at the start)

**Sound** (DESIGN §7e): made from recipes in `assets/data/sounds.ron` (saved: made again),
played by bevy_seedling. Effects are placed in the world; the ambience follows what's around
you (fire, lava, water, rain, wind, a cave's air, drips) and the music its mood (day, night,
underground). F11 mutes; `PLATYPUS_MUTE=1` starts muted; the arena panel's Sounds row plays
each; `PLATYPUS_SOUND_LOG=1` logs what plays and what's heard. `PLATYPUS_HIT=i` (b, j, k,
`old`) plays another take of the sword hit on every blow, to compare.

**Backdrops** (DESIGN §4.3b): Noita-like ranges behind the surface (sharp faceted peaks,
snow, cloud heaps rising behind, a look per biome, calm parallax), the sun by day in a warm bloom, twinkling stars and
a big phased moon on near-black nights (eight nights a cycle from full; `PLATYPUS_MOON`=0–7 to pick one; all fixed to the view, too far off to move with it); underground, a dark void behind the back walls tinted by
the band and zone, with a few faint twinkles far off (scenario `voidlook`, `PLATYPUS_DEPTH` or
`PLATYPUS_ZONE`). `cargo run
--release -p platypus_backdrop -- <dir>` writes stills (`peaks.png`, `peaks-*.png`,
`tiles-cave.png`). Scenarios: `backdrop` (`PLATYPUS_BIOME=desert PLATYPUS_HOUR=18`: the player on
that biome's surface), `underlook` (a big cavern 390 cells down, glow sticks thrown).

**Tempo** (being decided: DESIGN D7): F10 anywhere (or the arena panel's Tempo row) switches
live between presets of how fast and heavy movement is, in `assets/data/tempo.ron`:
*Hollow Knight* (the player's file: snappy, heavy), *Middle*, and *Terraria* (its own numbers,
scaled: a run-up, a skid when turning, a held steady rise to the jump, a slow fall). *Middle*
is the default; your pick is remembered (`saves/tempo.txt`). `PLATYPUS_TEMPO=Terraria` starts in one. Other creatures are paced with it.

Things to try: pour water then lava on it (obsidian + steam) · oil on water, then
ignite · a bomb in a wooden structure (paint wood with Q/E) · mine under a sand
pocket · melt a hole in rock with the heat gun · freeze a lake, watch it thaw ·
find a greenish methane pocket underground and set it off (bomb or heat gun) ·
set a forest alight: fire climbs the trunks, embers blow downwind into the next
canopy, burning branches fall · chop through a trunk with the axe (or a bomb):
the tree topples, sheds its crown and lands as a log you can mine · drop a tree on an orc ·
light a tree at the base: it chars black and snaps · call lightning onto a tree (F7): it runs down the trunk and the whole tree goes up at once · burnt wood leaves charcoal; put charred wood out with water for more ·
lava, fire, steam and acid hurt; flames set creatures alight (they spread fire as they run; jump in water) · boil acid (heat gun) into a corrosive cloud that rains acid, then light the cloud ·
pour oil on a lake and light it · freeze the ground under an orc (Shift + heat gun) to slow it, or to put yourself out ·
watch the clouds: fronts drift with the wind and rain where they're heavy; rain puts out forest fires and fills puddles; boiled water rises and rains back down ·
run and dash through tall grass and watch it part and wobble back ·
the HUD shows the material and temperature under the cursor ·
edit `materials.ron` or `creatures/player.ron` while the game runs.

## Check your work

```sh
cargo test --workspace --release        # sim, physics, worldgen behaviour (headless, seconds)
cargo run -p platypus_bench --release   # sim budgets; exits non-zero on regression
PLATYPUS_SCENARIO=run cargo run -p platypus --release   # scripted in-game run, prints frame stats
PLATYPUS_ZOOM=6 ...                                      # start zoomed in
```

Scenarios: `idle`, `pan`, `avalanche`, `run`, `tools`, `tree`, `blast`, `fell`, `burn`, `acid`, `rain`, `swim`, `night`, `dusk`, `cave`, `flood` (a block of water collapsing in a dug hall), `strike` (lightning onto the nearest tree), `hands` (digs a shaft, builds, chops with auto tool, plants a torch), `chest` (places, opens, fills and breaks a chest), `chestfall` (digs out a chest's floor: it falls), `drop` (holds S on a platform), `magic` (every starter wand at orcs; `PLATYPUS_WORLD=flat` for a clear view), `shock` (lightning into a pool with orcs in it, flat world), `inventory` (opens it, hovers a wand, drags it to hotbar 3; moves the real mouse pointer), `well` (the gravity wand lifts the ground and two orcs, swings, drops it; flat world), `force` (pushes a sand pile and orcs away, then pulls; flat world), `splash` (spells into a pool and an oil pit; flat world), `critters` (a rabbit, a bird and a frog walked at: they flee), `arena` (`PLATYPUS_WORLD=arena`: wands at the dummies, an orc spawned, pause and three steps, quarter speed; logs ticks and readouts), `webs` (arena world: a walk through open air, then through web; logs both), `nest` (small world: into the nearest spider nest with a torch; logs what's about), `underground` (arena world: each underground enemy in turn against a player standing still, then a spider climbing a column; logs what each cost and where the player ends), `life` (arena world, try `PLATYPUS_HOUR=22`: fireflies, fish, bats; logs whether each stays where it lives), `crossing` (arena world: through a falling sand stream; out of a pit of water by jumping at the surface), `held` (arena world: the pickaxe into the floor, the torch, a wand casting, a bomb thrown, the axe; logs what's wielded), `warband` (arena world: O spawns the default pack; logs what came), `archery` (arena world: the bow at a dummy, into the floor, through lava, the arrows picked up, an orc archer), `fight` (arena world: the shortsword against an orc, then a troll; logs both sides), `troll` (arena world: a troll struck with steel until it hangs on at 1–3 hp, then set alight; logs its health: the sword can't finish it, fire does), `bestiary` (arena world: the bestiary opened on `PLATYPUS_PICK` (default the troll), `PLATYPUS_SEARCH` typed; logs the cards shown, the opened one's details and what its live stage shows as it changes), `reload` (arena world: a troll's moves, brain and poise taken away and its health cap lowered, then the bestiary's Reload: logs them back), `layouts` (arena world: each layout in turn from the panel; logs where the player stands after each), `record` (arena world: a fight recorded: an orc put down and fought with the shortsword for 9 s, saved to `saves/fights/`; play it back with `PLATYPUS_REPLAY`), `grab` (arena world: a troll beside the player snatches it up, squeezes twice and hurls it; a second grab broken by striking the troll hard; then a skeleton given the `fire_ray` move sweeps it at the player; logs each phase, the hold, the throw and the burn), `reactions` (arena world: a skeleton struck lightly with each kind of hurt, then slashed till it drips and falters, the player stung, the skeleton clubbed dead; logs how each landed (hurt, resisted, absorbed), the arena's Fight readout and what the player saw of skeletons), `melee` (arena world: both swords at a dummy, a pogo, a blast mid-dodge; logs hits, stamina and hp), `wands` (arena world: the spark wand into the floor and at a sandbag, the flame wand at dummies 90 and 180 cells off), `gear` (arena world: a blast with nothing on, then in full iron; logs both and the stats; rolls a piece of each rarity; opens the equipment screen), `loot` (arena world: an orc in gear struck dead; logs its body's contents and right-clicks it open), `fang` (arena world: the Broodmother's Fang at an orc; logs its health and its venom), `chaos` (a stress test, best in the arena world; in a generated world it fights where the player starts, `PLATYPUS_CHAOS_RUN=1` moving right to stream the world in: waves of mixed enemies every 3 s, `PLATYPUS_CHAOS`=8 a wave × its number, the player casting at them; bombs, sand, water, lava and lightning; logs creatures, bodies, particles, sparks and mesh/image uploads each second; with `--features spikes` and `PLATYPUS_PROFILE=5` the heaviest systems every 5 s), `spider` (arena world: a cave spider against a player standing still; logs its spits, bites and stings and what they cost), `rocket` (arena world: rocket boots over an orc on planks; logs the climb, the orc and the fire), `potion` (arena world: low health, a blow, a potion drunk with H, H again while sick; logs the health), `rocketswim` (arena world: a deep pit of water, the boots empty: logs the charge after 3 s in the water, then the rise on a held jump), `craft` (arena world: wood, stone, ore given; planks and a workbench made and set down with the hands, a furnace, bars, an anvil, a grappling hook; logs each step, the milestones and the recipes shown), `save_a` then `save_b` (arena world, the same `PLATYPUS_SAVE`, `save_a` with `PLATYPUS_FRESH=1`: `save_a` digs, builds, fills a chest, sets down a workbench, moves the player and saves; `save_b` loads it; both log the same things to compare), `fall` (arena world: rocket high, fall, brake near the ground and land; the same without braking; a triple jump in cloud boots; logs hp at each landing), `void` (arena world: a blink along the floor; a portal in the floor and one on a column's face, and a chest, water and the player dropped through; stasis on a walking orc and a fireball thrown into it; logs each), `call` (arena world: called lightning on an orc in the open, then on one under a stone roof (it fizzles), a meteor on a third; logs each), `conjure` (arena world: an ice wall stops a charging orc, another walks into a fire wall, a toxic cloud on the first, then lit with the fire ray; logs each), `beams` (arena world: the frost ray over the pool and the lava pit, the fire ray on a dummy, the vaporiser into the floor and at the sandbag, a star bomb; logs what each did), `surface` (a pocket dug 300 cells down, the player dropped in, then F2 back up: logs where it lands and whether the sound heard underground each time), `sounds` (arena world: every sound effect in turn, 0.8 s apart, named in the log, then the beds and music), `walk` (D held across the generated surface for 8 s, nothing else: the distance, the share at full speed, dead stops, the share off the ground; try each `PLATYPUS_TEMPO`), `tempo` (arena world: each tempo preset in turn, the same moves measured: the run-up, top speed, the slide on letting go, a turn, a held jump, a tap, a 150-cell drop; one line each), `pogo` (arena world, any layout: the shortsword's down slash with S held and the cursor level ahead, chained along the dummies; the longsword's plunges onto a dummy from 165 up, a click each as it falls within reach; a plunge through a spider's spit; the down slash off the lava (a pool is made where the pit would be if the layout, e.g. `flat`, has none); a plunge onto the floor beside a dummy, its slam; logs each), `backwall` (arena world: a stone wall put up in the background, the player on a ledge at its top, a spider on the floor: it climbs the wall behind at the player; logs how high and how near), `hook` (arena world, a course: hooked on a column's face over an overhang, onto its top with W (a mantle), up to a beam to hang, S down the rope, A/D pumping a swing and a jump off it, a kick off the column, a chest pulled in; logs each), `ice` (arena world: frost bolts freeze the pool; a run and slide on it vs on stone; a frost bolt chills an orc), `foci` (arena world, `PLATYPUS_SLOT`=1–30, try `PLATYPUS_HOUR=22`: holds a focus out to see its aura; `PLATYPUS_CAST=1` casts), `editor` (arena world, `PLATYPUS_EDIT_DIR` = a folder of sprite COPIES: paints a stroke with the real pointer, undoes it, logs both), `forestfire` (a crown near the start set alight, the land pinned at `PLATYPUS_WET` (default 0.05): the forest cells lost in 25 s), `regrow` (a forest burnt, an hour, the player away for `PLATYPUS_DAYS` (default 3), back: forest, grass, burnt soil and ash counted before, burnt and after; `PLATYPUS_STAY=1` stays there instead, an hour passing every tenth of a second), `wildfire` (the world clock's lightning in a forest 3 750+ cells east of the start, the player there `PLATYPUS_DAYS` later (default 0.25): the scar counted), `refill` (the nearest spider nest's keepers killed, away `PLATYPUS_DAYS` (default 4), back: who's there), `reset` (a hole dug and an orc spawned, then the dev reset, `PLATYPUS_RESET=all` for everything), `gold` (arena world: a warband struck dead, its gold bursts out and is walked up; gold into lava, acid and water; a blast in a heap), `goldheap` (a hollow dug under the start and `PLATYPUS_GOLD` (default 6 000) poured in: a hoard in the dark), `kick` (arena world: a log, a sand heap and a TNT barrel kicked in turn, then the floor; logs where each went), `logmagic` (flat world: a log pushed by the force wand, then lifted, carried and dropped by the gravity wand; logs the log), `cast` (arena world: a stone mould and a furnace; the ladle filled at the furnace from copper bars, poured into the mould, set, the mould dug away, the casting kicked; logs each step), `boulder` (flat world: a round boulder let go at the top of a steep ramp: it rolls and breaks; logs the pieces), `trap` (medium world: to the nearest boulder trap, walked onto its wire or plate; logs the fall and the player's health), `village` (a walk through the village from the start, D held; logs where each villager is and what it's doing every second; try `PLATYPUS_HOUR=22`), `shop` (400 gold and hurt, through the village: buys from the smith, is healed and buys potions, sells the merchant a pickaxe and buys torches; logs each trade), `climb` (A held, jumping at walls, up the mountain west of seed 1's start; logs the cells that change round the player each second; `PLATYPUS_WAY=right` the other way, `PLATYPUS_GLIDE=1` flies the camera steadily up the slope instead, the same every run; `PLATYPUS_CAMLOG=1`, in any scenario, logs the camera and the player every frame), `star` (try `PLATYPUS_HOUR=22`: a falling star called just west of the start; logs the crater's meteorite and mithril, the star wisps and the news; `PLATYPUS_STAR=away` one that fell hours ago where no one was, then goes to see its crater), `raid` (a warband on the village from the east, the player at the start; logs raiders, villagers and the player's health every 2 s; `PLATYPUS_RAID=away` one that came while no one was there: the damage, hours passing away from it, the guide paid, then walking back in to find it mended), `quake` (an earthquake where the player is, best on a cave floor with `PLATYPUS_SPAWN_Y=4800`: what falls round the player each second; `PLATYPUS_QUAKE=surface` its heart 300 cells west of the start: how deep and wide its chasm is), `pedlar` (a pedlar comes to the village while the player is at the start; where it is every 2 s, its wares, then a day on: it leaves), `course` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=course`: the player on the course's tower, a `PLATYPUS_KIND` (default the orc) at the far left; logs where it is each second and whether it gets to the player; `PLATYPUS_NONAV=1` with no planned way, to compare), `dig` (arena world: the player sealed in a shell of `PLATYPUS_WALL` (dirt, stone, obsidian, glass), a cave spider 200 cells off; logs how near it is each second and whether it digs its way in; `PLATYPUS_SCENARIO_SECS=120` gives stone time). `legs` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=real`: a stilt stalker (`PLATYPUS_KIND`) led over the hills west of the start, the player waiting further on, the camera following the walker; logs the slope under it, its tilt and how high it rides each half second; `PLATYPUS_WAY=right` east into the village, `PLATYPUS_SHOTS=dir` a picture every 2 s (`PLATYPUS_SHOT_EVERY` another gap), `PLATYPUS_KILL=1` struck dead near the end, `PLATYPUS_PRICK=1` a 3-hp cut at 4 s, `PLATYPUS_AHEAD` how far beyond it the player waits (600; struck, the player walks away for `PLATYPUS_RETREAT` s, 1.4), `PLATYPUS_FEETLOG=1` each foot, `PLATYPUS_TAILLOG=1` its tail's tip each frame; anything that hurts it is logged). `manor` (`PLATYPUS_SITE=haunted_mansion`: put about the haunted manor and made to do what `PLATYPUS_STEPS` says, `"0:go 1530 1176;2:walk d;4:walk -;20:tally"`; the places are the manor's own, the steps at the top of `scenario/manor.rs`). In any scenario `PLATYPUS_WAYLOG=1` logs each creature's planned way and its jumps. Bench scenarios: `settled`, `deep`, `avalanche`, `streaming`. Add `PLATYPUS_OFFSCREEN=1` to run with no window at all (the camera draws into an image, HUD and all; nothing comes to the front or takes the focus, so you can work meanwhile; screenshots work with the screen locked); with `PLATYPUS_SHOW=1` too, a window shows that image, so a scenario can be watched. Add `PLATYPUS_SCREENSHOT=out.png` to
capture the window (and `PLATYPUS_FRAMES=30` to capture that many frames after it, `out.png.001.png` on, the camera's position for each in the log: to look for flicker frame to frame), `PLATYPUS_SCENARIO_SECS=10` to change the length, `PLATYPUS_NOLIGHT=1` to start with lighting off.
Scenarios run without vsync; `PLATYPUS_VSYNC=1` runs them with it, to see the
frame pacing a player gets. For stutter, build with `--features spikes`: every
frame over `PLATYPUS_SPIKES` ms (default 12) is logged with its heaviest Bevy
systems (render world included), and every sim tick over 4 ms with its phases
(edits, cells, broken, particles, bodies, weather).

## Add things (no engine changes)

Everything under `assets/data/` hot-reloads while the game runs.

- **A material:** add an entry to `assets/data/materials.ron` (kind, density, colours, …).
- **A reaction:** add a line to `reactions` in the same file.
- **An enemy with an existing AI:** copy `assets/data/creatures/orc.ron` (or `troll.ron`),
  change its art, size, stats, `kind` (`assets/data/kinds.ron`: how it takes each kind of
  hurt; `profile`/`cant` to change it), `weapon` (weapons.ron), `poise`/`heft` and its
  `hunter` brain's choices (`close: Walk(..)`, `attack: Swing(reach, every, combo)`; all of
  them in `crates/game/src/creatures/brain/hunter.rs`). Spawn it by its file name (the arena
  panel lists it).
- **A lair** (a nest, a pit): an entry in `assets/data/lairs.ron` (how deep, which underground biomes, how often, what lines it, who lives there). New worlds (and unvisited chunks) have it.
- **A move** (a creature's own attack): add one to `assets/data/moves.ron` (its range,
  how often, and its phases: a windup to read, the strike, the recovery; each phase's pose
  and acts: `Lunge`, `Strike`, `Cast` a spell, `Slam`, `Summon`, `Sound`, `Grab` and
  `Throw`, `Beam`; a phase's `clip` plays a pose of the creature's art; the file's top
  says each) and name it in the creature's file (`moves: ["my_move", ..]`, tried in order).
  Watch it in the arena: O spawns the creature, the panel's Fight section shows what it does.
- **A page to read:** an entry in `assets/data/pages.ron`, and `c.page(x, y, "its_name")`
  where it lies in the building (`crates/worldgen/src/sites/`). Read, it's noted as
  `read:its_name`, which a conversation can ask after (`Done("read:its_name")`).
- **An underground enemy:** copy one of `spider`, `slime`, `vampire_bat`, `skeleton`, `egg_sac` in `assets/data/creatures/`: its `hunter` brain's `close` (`Crawl`, `Hop`, `Swoop`, `Walk`), `custom` for code of its own (the egg sac's `hatchery`), `touch` for contact damage, `cling` in its movement to climb walls and ceilings, and to crawl over any wall behind it (a cave's, a built one, trunks and leaves).
- **A weapon:** a sprite pointing right with a `grip` anchor, and an entry in
  `assets/data/weapons.ron` (damage, knockback, its combo of moves).
- **A sprite:** write `assets/art/<name>.ron` (palette characters, frames as text
  grids, clips; see `crates/art/src/lib.rs`), look at it with
  `cargo run -p platypus_art --release -- sheet assets/art/<name>.ron` (also `check`,
  `describe`, `render`, `import`), and draw a creature with it: `art: "<name>"` in its
  creature file. Editing it reloads the game's live creatures. Or draw it in the game:
  `PLATYPUS_WORLD=arena`, E opens the art editor (it saves the same text files). From a
  script: `platypus-art get|set|paint <file> <path> ...`, e.g.
  `platypus-art paint assets/art/dummy.ron frames.stand 9,0=x 10,0=x`. Gear's `look` in
  `assets/data/gear.ron` is drawn onto any humanoid (the player, orcs, skeletons): palette
  letters recoloured in some parts, and rows drawn over named parts (`over`; the art file
  can use it too). A pose layer tagged
  `front_arm` plus a `fans` entry gives the creature an arm that aims where it casts.
- **Amb- **A new way of fighting:** first a choice in the `hunter` brain
  (`crates/game/src/creatures/brain/hunter.rs`: a `Close` or an `Attack`). A brain of its
  own (`creatures/brain/`) only when no setting of `hunter` will do: a component with its
  settings plus a system writing `Controls`, registered by name
  (`app.register_brain::<Shepherd>("shepherd").add_systems(FixedUpdate, herd.in_set(BrainSet))`),
  then any creature file can say `brain: (kind: "shepherd", params: (...))`.
- **One creature's own trick:** copy `crates/game/src/creatures/custom/_template.rs` to
  `custom/<name>.rs` (a component read from `params`, and the hooks it needs: spawn, think,
  hit, death), add one `.register_custom::<...>()` line in `CustomPlugin`, and say
  `custom: (name: "<name>", params: (...))` in its file. When a second creature needs it,
  move it into the shared brains.


  #[serde(default)]
  struct Hopper { interval: f32 }

  app.register_brain::<Hopper>("hopper")
     .add_systems(FixedUpdate, hop.in_set(TickSet::Intent));
  ```

  then any creature file can use `brain: (kind: "hopper", params: (interval: 1.5))`.

## Layout

```
crates/sim/       the cell world: materials, chunks, parallel deterministic stepping (no Bevy)
crates/worldgen/  seeded generation: a WorldPlan, then chunk = f(plan, position) (no Bevy)
crates/worldview/ platypus-worldview: renders a generated world to PNG
crates/physics/   bodies vs the grid + the shared movement controller (no Bevy)
crates/game/      Bevy app: world, render, camera, creatures, tools, debug, scenario
crates/bench/     headless performance budgets
assets/data/      materials.ron, creatures/*.ron
```
