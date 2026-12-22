# VISF+ v1.0.0

**An extended, unofficial edition of VISF (VI Sex Framework) for Grand Theft Auto VI on VODKA.**

> [!NOTE]
> **Based on VISF and BBC Mods by fxceless.** VISF+ started as a fork of
> [fxceless/VISF](https://github.com/fxceless/VISF) and is built on the code of
> [fxceless/bbc-mods](https://github.com/fxceless/bbc-mods) **v0.7.61**, which contains **VISF v0.1.23**.
> All the groundwork (the scene framework, the animation packs, Undress / Character Swap / Wardrobe
> and the Mod Settings menu) comes from there. VISF+ is an independent, unofficial continuation;
> please do not report its problems to fxceless.

VISF+ keeps VISF and the parts VISF needs (Undress / Character Swap / Wardrobe and the Mod Settings
menu) and adds a camera, a flashlight, a better Fappages roster, outfit and tattoo cycling with
NPC clothes, voice packs, a HUD and much more. It is one DLL that lives entirely in VODKA's `mods`
folder: no extra loader and no mod manager. The other BBC Mods (Classic Mode, First Person,
Chainsaw and the rest) are not part of it; see [Also uses mods](#also-uses-mods).

- **Game:** Grand Theft Auto VI, build **1.0.2.1**
- **Launcher:** [VODKA](https://github.com/skuza-oss/vodka) **0.8.x** (only VODKA is supported)
- **Recommended:** a **controller** (Xbox or DualSense). Every action also has a keyboard key, but
  the scene controls are designed for a controller.
- **Works with** Kerosene and ViceHook (tested together; ViceHook is required for some features)

---

## Contents

1. [Install (easy - vodka controlled)](#install-easy---vodka-controlled)
2. [Controller recommended](#controller-recommended)
3. [Features](#features)
4. [Sound effects and voices: make your own](#sound-effects-and-voices-make-your-own)
5. [Experimental features (very WIP)](#experimental-features-very-wip)
6. [Controls at a glance](#controls-at-a-glance)
7. [Settings and files](#settings-and-files)
8. [Known issues](#known-issues)
9. [Troubleshooting](#troubleshooting)
10. [Updating and uninstalling](#updating-and-uninstalling)
11. [Building from source](#building-from-source)
12. [Also uses mods](#also-uses-mods)
13. [Credits and license](#credits-and-license)

---

## Install (easy - vodka controlled)

VISF+ is installed by copying one folder. Nothing next to `vodka.exe` and no game file is changed.

### Requirements

1. **Windows 10 or 11** (64-bit).
2. **GTA VI build 1.0.2.1** running through **VODKA 0.8.x**. Start the game once with VODKA before you
   add mods.
3. **Kerosene** in VODKA's `mods` folder. It brings **ViceHook**, which VISF+ uses for the
   flashlight, the club dancers, the "Clear the club" dancers and for creating some characters.
   VISF+ still starts without it, but these features stay off.
4. Window mode **Borderless** or **Windowed**. The VISF+ HUD is a small overlay window; exclusive
   fullscreen can hide it.

### Remove the official BBC Mods first

VISF+ already contains BBC Mods. Two copies would hook the same game functions.

1. Close the game.
2. Delete (or move away) `bbc_mods.dll` and `xinput1_4.dll` **next to `vodka.exe`**, if you have them
   from the official BBC Mods.
3. **Do not use the BBC Mod Manager** any more. It puts the official files back and the official
   version then runs instead of VISF+.

### Install

1. Download **`VISF-Plus-v1.0.0.zip`** from the [Releases](../../releases) page of this repository.
2. **Close the game.** The VODKA launcher may stay open.
3. Open your VODKA folder (the folder that contains `vodka.exe`, usually called `vodka-win64`).
4. Extract the zip **into that folder**. The zip contains one folder called `mods`. Afterwards you
   have:

   ```text
   vodka-win64\
     vodka.exe
     mods\
       VISF+.dll                    <- the mod
       intimacy\                    <- its animations, voices, sounds, settings, logs
         bbc_mods.dll               <- small helper, do not delete
         packs\  voices\  sounds\  solo\  settings\
         VISF-PLUS-GUIDE.txt        <- the complete guide
       Kerosene.asi, ViceHook.dll   <- optional: from Kerosene (not part of VISF+)
   ```

   If Windows asks whether to replace files in `mods\intimacy\settings`, choose **No** for files you
   changed yourself (for example your clothes list).
5. Start the **VODKA launcher** and open **Mods**. **`VISF+.dll`** must be listed and switched on.
6. Click **Play** and load a save in free roam.
7. Open **Pause Menu > Mod Settings > VISF+** and make sure **Intimacy Framework** is on.
8. The VISF+ HUD at the bottom left shows **VISF+ v1.0.0** in its title.

That is all. To switch VISF+ off, untick `VISF+.dll` under **Mods** in the VODKA launcher (with the
game closed).

> [!NOTE]
> Other mods that VISF+ works with or that you may know from BBC Mods are listed under
> [Also uses mods](#also-uses-mods). None of them is part of this release.

---

## Controller recommended

VISF+ is built around a controller:

- Scene controls use **LB** (actions) and **RB** (move the scene) together with the face buttons,
  sticks and D-pad, so you can change position, speed, camera, voice, partner and outfit without
  leaving the scene.
- The controller works even when another window has the focus.
- DualSense: rumble, HD haptics and adaptive triggers follow the scene (adjustable).

Keyboard and mouse work too: every action has a key, and the HUD always shows the current
buttons. All bindings can be changed in the menu or in `intimacy-keys.ini`.

---

## Features

### 1. More animations: about 180 positions

- **142 positions in 15 packs** ship with this release: the official VISF packs for bed, couch,
  chair, table, wall, car front and car back seat, plus a first-person POV pack.
- **37 more positions** ("Skyrim V1", 22 and "Skyrim V2", 15) can be converted locally from the
  Skyrim SexLab packs of Billyy, Leito and Nibbles with the included converter
  [`tools/skyrim-port`](tools/skyrim-port). That makes **179 positions**. They are not included here
  because the animators' permission is needed to redistribute them.
- **All Animations** switch: every scene can go through the positions of all packs.
- Switch packs inside a scene (**LB + X** / **RB + View**), change position, speed in two step sizes,
  and move, lift and rotate the whole scene or each character with **RB + sticks**.

### 2. Better camera control

- Three scene cameras on **LB + RB**: **Free Orbit**, **Jason POV** (look around with the right
  stick, zoom with the triggers) and **Cinematic Close-Up**.
- Free Orbit: turn around the scene with the right stick, **pan** the view with **LB + right stick**.
- The first-person POV pack switches to its own camera by itself and back afterwards.

### 3. Adjustable field of view

- **LB + left stick up / down** widens or narrows the Free Orbit field of view between **20° and
  100°** (default 52°). Panning back resets it.

### 4. Flashlight

- **Key 8** cycles a light from the camera: **Off > 30 % > 60 % > 100 %**. No lamp is visible, only
  the light falls on what you look at, from every camera.
- **Key 9** changes its colour: Neutral (5000 K), Warm (3500 K), Very warm (2700 K), Cool (6500 K).
- **Flashlight Power** in the menu (Low, Normal, High). Needs ViceHook.

### 5. Better Fappages with a better stripper pool

- Fappages (the escort app on Jason's phone) shows a hand-picked roster of **16 women**, including
  **Vicki**, **Lexi Campbell** and the story character **Viper**, each with her own look, club,
  pickup spot and price.
- Three ways to meet in the chat: she comes to you (**+$150 ride**), you pick her up, or she brings
  **one or two dancers** along (the whole booking then costs **$350**).
- **Key 1** calls more dancers from the remaining roster, also in free roam while your date follows
  you. Send a single dancer home with the held Send Home combination (**LB + X**, 0.7 s).
- Free-roam helpers: **teleport** to a date who waits at her pickup spot (**LB + D-pad Down**) or have
  her **brought to you** for $150 (**LB + D-pad Right**). The phone puts itself away after a booking.

### 6. Meet Lucia for free as Jason

- **Lucia** is the last entry on Fappages and costs nothing. She comes with the hair, tattoos,
  piercings, make-up and clothes she has in **your own story**, copied from your save.

### 7. Cycle the women in a scene

- **LB + D-pad Right**: only your partner turns into another woman of the roster (or Lucia),
  randomly, like a shuffled deck, without leaving the scene.
- **LB + D-pad Left**: only the dancers around the scene change.
- **Keys 3 / 4**: your partner becomes **Lucia** (story look) or **Vicki** directly.

### 8. Cycle clothes and tattoos

- **RB + Y / A / X / B** (keyboard **5 / 6 / Y / Z**) change her **top, bottom, shoes and tattoos**,
  one category each, in random order without repeats. **Two quick presses** go back.
- **RB + LT** (keyboard **Delete**, press twice) removes a piece you do not like from the list for
  good.
- What you choose is **saved per woman** and worn again the next time she appears.
- **Keep Lucia's Clothes and Tattoos**: the Lucia you play keeps a chosen outfit, also while walking
  around and after loading. Keyboard 5 / 6 / Y / Z work in free roam as Lucia too.
- **Key 7** puts her clothes back on during a scene and takes them off again.

### 9. Wear NPC clothes (not buyable in the game)

- The clothes list `mods\intimacy\settings\intimacy-clothes.txt` comes with **about 480 entries**,
  including pieces that **only NPCs wear** and cannot be bought in any shop: latex and leather,
  lingerie, club and stripper outfits.
- `intimacy-clothes-catalog.txt` lists **over 5,000** women's pieces and tattoos with their IDs, and
  `intimacy-clothes-seen.txt` records what the women of your scenes wore. Copy a line into your
  list to add it. Format and examples are explained in the file itself.

### 10. 420 mode (smoke and effects)

- **Key B** gives Jason a joint in his scenes. He takes a drag every 5 to 10 s and breathes out
  drawn smoke, until you press B again (it continues in the next scenes).
- Optional: the game's own intoxication (swaying camera), muffled sound, colour haze, a breathing
  dark frame and light rings, in four colour schemes. Everything wears off within 30 to 60 s.
- Every part can be set or switched off in the menu (420: Smoke, High, Screen Effects, Colours,
  Wear-off Time, Muffled Sound).
- **Note:** the screen effects use moving colours and pulsing light. Switch them off if you are
  sensitive to light.

### 11. Works with Kerosene

- The **VISF+ HUD** is styled after **Kerosene's menu overlay** (dark translucent panel, title bar
  with an accent line, label/value rows, toggle pills and key badges).
- Tested together with **Kerosene** and **ViceHook** under VODKA. The default buttons avoid
  Kerosene's (F2, F3, F4, F11, F12, RB + D-pad Left) and the VODKA-Safe keyboard preset avoids F7
  and F10.
- VISF+ checks every game function it changes against the bytes it expects and leaves a part out
  rather than crash when another mod or a different game build is found.

### More features

- **VISF+ HUD**: a small panel at the bottom left with voice, position, speed, orgasm state, partner
  and all messages. It hides itself in scenes after a few seconds (adjustable) and can sit above the
  minimap.
- **Voice packs**: moans, phrases, orgasms, a greeting and chatter as plain WAV files, one folder per
  voice. Two English voices ship: **Jessica (EN)** and **Roxy (EN)**. Add your own folders; see
  [Sound effects and voices: make your own](#sound-effects-and-voices-make-your-own).
- **Dirty talk** in five levels, **companion chatter** on foot and in the car, and quieter sound with
  distance.
- **Orgasm on a button** (**LB + R3**, after 15 s in a position), a **long orgasm** (hold
  **LB + L3**), and an optional **automatic orgasm** every 1 to 8 minutes.
- **Scene sound loops** (oral and clapping) in the tempo of the position, with their own volume and
  tempo keys.
- **Quick start** (**LB + D-pad Up**): start a scene with the nearest person within 25 m, anytime.
- **Pole dancing** for your date and for dancers at a free stripper pole; **club dancers** who walk
  over during scenes at the strip clubs.
- **Extra dancers next to a scene**: the women who came along take a place around the scene.
- Many fixes against crashes and freezes compared with the base version, and a sound output
  without crackle.
- Everything in **one DLL in VODKA's `mods` folder**, settings in `mods\intimacy\settings`, logs in
  `mods\intimacy\logs`.
- A complete English guide is installed with the mod: `mods\intimacy\VISF-PLUS-GUIDE.txt`.

---

## Sound effects and voices: make your own

Every sound in VISF+ is a plain WAV file in `mods\intimacy`. You can replace, delete or add files
at any time; no tool and no rebuild is needed.

**What ships** (all generated with ElevenLabs; nothing is recorded from a real person):

| Folder | What plays | Files |
|---|---|---|
| `sounds\clap\veryslow` ... `veryfast` | skin-on-skin clapping loops, one tempo per folder | 45 |
| `sounds\oral\veryslow` ... `veryfast` | wet mouth sound loops for oral positions | 45 |
| `sounds\420\exhales` | one drag on the joint and a slow exhale, played once per drag (420 mode) | 5 |
| `voices\Jessica (EN)` | moans, phrases, orgasms, greeting and chatter | 93 |
| `voices\Roxy (EN)` | the same, as a stripper booked for the night | 65 |

**How the sound effects play**

- The scene loops follow the **tempo of the position** (very slow to very fast). If a tempo folder
  is missing, the nearest one is used. Several files in one folder take turns.
- Menu switches: **Oral Sounds**, **Clapping Sounds**; volume: **Scene Sound Volume** (also for the
  420 exhales). The 420 folder is read again at every drag, and the same file never plays twice in
  a row.
- **Format:** WAV, 16-bit PCM or mu-law, mono is best (stereo and other sample rates are converted
  to 22050 Hz mono). A loop must repeat **without a gap or click** at its end.

**Make your own with ElevenLabs and an AI of your choice**

1. **ElevenLabs:** use **Sound Effects** for the scene loops and the 420 exhales, and **Text to
   Speech** (model *Eleven v3*) with a stock voice or a voice you made with **Voice Design** for a
   voice pack.
2. **An AI of your choice** (any chat assistant or coding assistant) can do the tedious part: give
   it the folder list above and ask it to write a short sound description or a line for every
   file, to check what comes back, and to cut and name the files `01.wav`, `02.wav` and so on.
3. **Or use the scripts in [`tools/voice-gen`](tools/voice-gen)**, which made the shipped files:

   | Script | Makes |
   |---|---|
   | `generate-sfx.ps1` | the clap and oral loops: generates real takes, keeps only the clean single sounds and lays them out in an exact rhythm per tempo, so every loop is seamless |
   | `generate-smoke.ps1` | the 420 exhales: generates takes and keeps only those that contain breathing and no words |
   | `design-voice.ps1` | a new synthetic voice from a text description (prints its voice ID) |
   | `generate.ps1` + `lines.json` | a whole voice pack: every line is generated, checked with speech-to-text and saved into the right folder |

   They need your ElevenLabs API key in the environment variable `ELEVENLABS_API_KEY` (never put
   it in a file). Existing files are kept unless you pass `-Regenerate`. For example:

   ```powershell
   $env:ELEVENLABS_API_KEY = 'your key'
   powershell -ExecutionPolicy Bypass -File tools\voice-gen\generate-sfx.ps1 -Only '^clap'
   ```

   To add a voice, enter its folder name and voice ID in the list at the top of `generate.ps1`.
   Every generation uses your ElevenLabs credits.

4. **A new voice** is simply a new folder in `mods\intimacy\voices` with the sub-folders `moans`,
   `phrases`, `orgasm`, `greeting` and `chatter` (see `mods\intimacy\README.txt` and chapter 10.4
   of the guide). The folder name is the name in the mod menu.

> [!IMPORTANT]
> Use only stock voices, voices you designed, or a clone of a person who agreed to this use. Never
> clone someone's voice from recordings without their consent. Check the ElevenLabs terms of your
> plan before you share generated audio.

---

## Experimental features (very WIP)

These work, but are rough and not tested much. Expect odd moments.

### Vicki: "Clear the club for us" ($5,000)

A fourth reply in Vicki's Fappages chat. You are taken to her club, people on foot around the club
are removed while the booking runs, and every 2 to 6 minutes another dancer arrives (five at most)
to dance or to join next to your scenes.

### "Bring Lucia's Twin"

A reply in Lucia's Fappages chat. Lucia arrives with a twin sister who has her face and body but a
randomly chosen hairstyle, hair colour, tattoos and outfit of her own.

### Also experimental

- **Inviting a partner for an extra dancer** (**X** near her): she and an invited man from Lucia's
  Fappages list get a scene of their own that you can edit (**RB + R3**) and stop again.
- Lucia's own jobs from upstream VISF (stripper pole, street, strip club shifts).

---

## Controls at a glance

Defaults; everything can be changed. "LB +" means hold LB.

| Where | Action | Controller | Keyboard |
|---|---|---|---|
| Free roam | Start a scene with the nearest person | LB + D-pad Up | F8 |
| Free roam | Teleport to your waiting date | LB + D-pad Down | Alt + T |
| Free roam | Have her brought to you ($150) | LB + D-pad Right | Alt + C |
| Free roam | Call another dancer | - | 1 |
| Free roam, near a dancer | Invite / start / stop (WIP) | X | - |
| Scene | End the scene | LB + B | Backspace |
| Scene | Next / previous position | LB + D-pad Right / Left* | ] / [ |
| Scene | Next / previous pack | LB + X / RB + View | 0 / M |
| Scene | Faster / slower | LB + D-pad Up / Down | + / - (U / T fine) |
| Scene | Next camera | LB + RB | F6 |
| Scene | Move the scene / a character | hold RB + sticks | Numpad |
| Scene | Next woman / only the dancers change | LB + D-pad Right / Left | Alt + G / 2 |
| Scene | Partner becomes Lucia / Vicki | - | 3 / 4 |
| Scene | Next voice / dirty talk on-off | LB + A / LB + View | Alt + V / Alt + P |
| Scene | Orgasm / long orgasm | LB + R3 / hold LB + L3 | Alt + O / Alt + L |
| Scene | Top / bottom / shoes / tattoos | RB + Y / A / X / B | 5 / 6 / Y / Z |
| Scene | Delete the piece (press twice) | RB + LT | Delete |
| Scene | Flashlight / its colour | - | 8 / 9 |
| Scene | 420 on / off | - | B |
| Free Orbit | Pan / field of view | LB + right stick / LB + left stick | - |

\* The woman change uses LB + D-pad Left/Right by default and wins. Controller players should give
the position change its own buttons, for example **RB + RT / LB + LT**.

The full list is in [`mods/intimacy/VISF-PLUS-GUIDE.txt`](mods/intimacy/VISF-PLUS-GUIDE.txt).

---

## Settings and files

- **In the game:** Pause Menu > Mod Settings > **VISF+** (switches, volumes, 420, HUD, keys).
- **Files:** `vodka-win64\mods\intimacy\settings\`

| File | What it is |
|---|---|
| `mods.ini` | the on/off switches of the menu |
| `intimacy-keys.ini` | keys and controller buttons (`preset = custom` for your own) |
| `intimacy-voices.ini` | voice, volumes, frequencies, 420, flashlight, HUD timing |
| `intimacy-clothes.txt` | your list for the clothes buttons |
| `intimacy-clothes-catalog.txt` | all women's pieces and tattoos with IDs |
| `intimacy-clothes-saved.txt` | written by the mod: each woman's saved outfit |

- **Logs:** `vodka-win64\mods\intimacy\logs\bbc-mods.log` (lines from VISF+ start with `intimacy`). The
  log starts fresh with every game start: copy it before you restart after a problem.

---

## Known issues

- **Rare freezes when characters are created** (a booking arrives, a dancer or guest is called). The
  game then stops responding and VODKA closes it after 30 seconds. Characters are now created one
  after another and through ViceHook, which made this much rarer, but it is not proven gone. Save
  before you book or call a lot of people at once.
- **Crashes inside the NVIDIA driver** (`nvwgf2umx.dll`, code `0xC0000409`) were seen together with
  3x/4x frame generation through MFG Unlocker and ReShade add-ons. Test with 2x frame generation and
  without ReShade first.
- **Hands and feet** do not always touch exactly; bodies differ. Fix heights with RB + sticks.
- **Not every clothing piece fits every body**; animations pass through clothes that stay on.
- **Without the converted solo loops** (see Feature 1), dancers next to a scene stand idle.
- **Save games:** money spent or earned is real game money, and the clothes Lucia wears are saved by
  the game. Keep backups of your saves.
- **Single player only.** Never take a modded game online.

---

## Troubleshooting

| Problem | What to check |
|---|---|
| No VISF+ in the menu | `mods\VISF+.dll` exists (not `.disabled`), it is on under **Mods** in VODKA, and no official `bbc_mods.dll` / `xinput1_4.dll` lies next to `vodka.exe` |
| BBC plugins (Chainsaw, Custom Radio ...) missing | `VISF+.dll` is on and `mods\intimacy\bbc_mods.dll` exists (see [Also uses mods](#also-uses-mods)) |
| No HUD | Borderless or windowed mode; "VISF+ HUD" on in the menu |
| A button does nothing | Most work only in a scene; check the HUD for the current binding |
| No voice | Voice Volume, Windows default audio device, WAV files in the voice folder |
| Crackling sound | Try without mods and with another audio device first; a USB receiver on the same hub as a wireless headset can cause it |
| Characters float or sink | Hold RB and use the sticks, or change the offsets in the pack's `pack.json` |
| The game froze and closed after 30 s | See Known issues; keep `bbc-mods.log` and VODKA's `crashes.log` |

More in the guide, chapter 17.

---

## Updating and uninstalling

- **Update:** close the game and extract the new zip over the old files. Your changed settings and
  your clothes list stay if you do not let Windows replace them.
- **Uninstall:** close the game and delete `mods\VISF+.dll` and the folder `mods\intimacy`. Save your
  own voice folders and lists first if you want to keep them.
- Before removing the mod for good, switch off **Keep Lucia's Clothes and Tattoos** in the game and
  save, so that Lucia wears her own clothes again.

---

## Building from source

Only needed if you want to change the mod. Users take the release zip.

1. Install Git, [Rust](https://rustup.rs) (stable, MSVC) and the Microsoft C++ Build Tools, or run
   `VISF-Plus-Setup.bat` once, which installs them.
2. `Build.bat` builds `dist\VISF+.dll`, `dist\bridge\bbc_mods.dll` and a release zip.
3. `Install.bat` builds and installs into your VODKA `mods` folder (it never overwrites files you
   changed).
4. Tests: `cargo test --lib --manifest-path mods/intimacy/Cargo.toml`

The source of the mod is in `mods/intimacy`, the start-up code in `payload` and `bridge`. Converting
the Skyrim packs: see `tools/skyrim-port` and chapter 13 of the guide.

---

## Also uses mods

VISF+ is made to run next to these mods. None of them is included here; get them from their
authors.

**Recommended**

- **[Kerosene](https://github.com/ACDevkit/Kerosene)** by ACDevkit and contributors: the mod menu for
  VODKA. It brings **ViceHook**, which VISF+ needs for the flashlight, the club dancers and for
  creating some characters. VISF+ also uses Kerosene's wardrobe catalogue for its clothes lists,
  and its HUD is styled after Kerosene's menu overlay.

**Optional: plugins from the official [BBC Mods](https://github.com/fxceless/bbc-mods/releases) release**

These are separate DLLs in VODKA's `mods` folder. They look for a module called `bbc_mods.dll`;
`VISF+.dll` answers to that name through its small helper `mods\intimacy\bbc_mods.dll` and starts
them, so they are off whenever VISF+ is off.

- **Chainsaw** (`chainsaw.dll`)
- **Car Trunk Wardrobe** (`car_wardrobe.dll`)
- **Custom Radio** (`custom_radio.dll`)
- **Lucia Emotes** (`lucia_emotes.dll`)
- **Salon Plus** (`salon_plus.dll`)
- **VI CBBE Body Studio** (`vi_body.dll`)

Copy only these plugin DLLs (and their folders) from the official release. Never copy its
`bbc_mods.dll` or `xinput1_4.dll`, and do not use the BBC Mod Manager: two copies of the mod would
hook the same game functions.

**Works well alongside**

- **[Open All Interiors](https://github.com/AvixWinner/open-all-interiors)** by AvixWinner: opens
  locked doors and interiors.

## Credits and license

- **BBC Mods and VISF** by **fxceless** and contributors, GPL-3.0. VISF+ is an unofficial fork; please
  do not report its problems to them.
- **Kerosene** by ACDevkit and contributors, MIT: the clothing catalogue data, and the look of its
  menu overlay, which the VISF+ HUD follows.
- **ViceHook** (script interface), MIT.
- **Animations:** the official VISF packs. The optional Skyrim packs are converted from animations
  by **Billyy**, **Leito** and **Nibbles** and are not included.
- **Voices:** all voice clips are computer generated with ElevenLabs. "Jessica" is an ElevenLabs
  stock voice and "Roxy" a voice designed from a text description; **neither is a real person's
  voice**. Scene sounds are generated as well.
- The VISF+ additions were written with the help of AI coding assistants.

**License:** the code is licensed under the **GNU General Public License v3.0** (see
[LICENSE](LICENSE)). If you share a modified DLL, share its source code under the same license.

This project is not affiliated with or endorsed by Rockstar Games or Take-Two Interactive. It
contains no game files.

The original BBC Mods README is kept in [`docs/BBC-MODS-UPSTREAM-README.md`](docs/BBC-MODS-UPSTREAM-README.md),
its patch notes in [`docs/BBC-MODS-UPSTREAM-PATCH-NOTES.md`](docs/BBC-MODS-UPSTREAM-PATCH-NOTES.md).
