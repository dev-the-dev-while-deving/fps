# Asset licences

Every model in `assets/models/` is by [Quaternius](https://quaternius.com) and released under
**CC0 1.0 (public domain)**: free to use, change and ship, credit appreciated but not required.

| File | Pack | Source |
| --- | --- | --- |
| `operative.glb` (the kit's "Cyberpunk Character") | Cyberpunk Game Kit | https://quaternius.com/packs/cyberpunkgamekit.html |
| `AC.glb`, `AC_Stacked.glb`, `Fence.glb`, `Light_Street_1.glb`, `Pipe_1.glb`, `Lootbox.glb`, `Door.glb`, `Enemy_Flying.glb` (the recon drone) | Cyberpunk Game Kit | https://quaternius.com/packs/cyberpunkgamekit.html |
| `Swat.glb`, `Spacesuit.glb` | Ultimate Modular Men | https://quaternius.com/packs/ultimatemodularcharacters.html |
| `Soldier.glb`, `SciFi.glb` | Ultimate Modular Women | https://quaternius.com/packs/ultimatemodularwomen.html |
| `UAL1_moves.glb` (jog, sprint, crouch, jump and more) | Universal Animation Library (Standard) | https://quaternius.itch.io/universal-animation-library |
| `UAL2_moves.glb` (slide) | Universal Animation Library 2 (Standard) | https://quaternius.com/packs/universalanimationlibrary2.html |
| `AR_1.glb`, `SMG_1.glb`, `Sniper_1.glb`, `Pistol_1.glb`, `Grenade_1.glb` (the Scattergun), `AR_4.glb` (Breach Rifle), `Sniper_2.glb` (Marksman DMR), `Pistol_3.glb` (Hand Cannon) | Sci-Fi Modular Gun Pack | https://quaternius.com/packs/scifimodularguns.html |

The files were taken from the mirror at https://github.com/trebeljahr/quaternius-showcase, whose `LICENSES.md`
records every Quaternius pack there as CC0-1.0. They are unmodified; the game recolours trim, visors and accents into team colours when it
loads, and gives the four player characters the operative's animations.

`UAL1_moves.glb` is `UAL1_Standard.glb` (CC0, from the copy in https://github.com/defold/examples under
`animation/3d_animations/assets/meshes/`) cut down to its skeleton and the clips the game plays, without the
mannequin mesh or finger tracks; the game retargets the clips onto the four characters. `UAL2_moves.glb` is
`UAL2_Standard.glb` (CC0, from the copy in https://github.com/series-ai/jam-ready-assets) cut down the same way.

The renderer and its look were copied from [apex-garage](https://github.com/dev-the-dev-while-deving/apex-garage).
