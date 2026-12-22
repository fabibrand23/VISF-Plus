VISF+  -  the folder "mods\intimacy"
====================================

This folder holds every file VISF+ reads while the game runs: animations, voices and sounds.
They are all plain files. You can look at them, replace them, delete them and add your own.

What Install.bat does with your changes:
  - Files you added or changed are never overwritten.
  - packs\ and solo\ (animations): what you deleted stays deleted.
  - voices\ and sounds\: shipped files you deleted are put back
    (to get rid of a clip, replace it with one of your own or rename the voice's folder).
  - This README.txt is always written again.

The mod itself is mods\VISF+.dll (that is also its name in the VODKA launcher under "Mods").
Everything else is here in mods\intimacy\:
  settings\mods.ini              the switches of the mod menu (on/off)
  settings\intimacy-keys.ini     keys and controller buttons
  settings\intimacy-voices.ini   voice, volumes, frequencies (also "extra_orgasms")
  settings\intimacy-clothes.txt  your list for the clothes buttons
  logs\bbc-mods.log              the log (lines starting with "intimacy...")
  backup\                        the installer's backups and lists
  bbc_mods.dll                   do not delete: Chainsaw, Custom Radio, Salon Plus and the other
                                 BBC mods find VISF+.dll under this name
  VISF-PLUS-GUIDE.txt            the complete guide


Overview
--------

mods\intimacy\
|
+-- README.txt            this file
|
+-- packs\                positions for two people, one sub-folder per pack
|   +-- <pack>\
|       +-- pack.json     list of the pack's positions (name, file, height, tempo ...)
|       +-- NN_name.panim one position (animation for the man and the woman)
|
+-- solo\                 solo animations of the extra girls (one person per file)
|   +-- standing\         standing loops
|   |   +-- NN_name.panim one loop
|   |   +-- labels.txt    information only: file name | label
|   +-- lying\            lying loops (on the back, on the floor)
|       +-- NN_name.panim one loop
|       +-- labels.txt    information only: file name | label
|
+-- voices\               voices, one sub-folder per voice (= the name in the mod menu)
|   +-- VOICE-PROMPTS.txt             prompt texts for a new voice with MiniMax
|   +-- VOICE-PROMPTS-ELEVENLABS.txt  the same for ElevenLabs (see below)
|   +-- MOAN-PROMPTS-ELEVENLABS.txt   tips and texts for better moans with ElevenLabs
|   +-- <voice>\
|       +-- moans\        moans without words, by kind of position:
|       |   +-- foreplay\   foreplay, kissing
|       |   +-- oral\       muffled (her mouth is busy)
|       |   +-- slow\       slow
|       |   +-- normal\     normal tempo
|       |   +-- fast\       fast
|       +-- phrases\      spoken lines:
|       |   +-- tease\      before
|       |   +-- sex\        during the scene
|       |   +-- after\      when the scene ends
|       +-- orgasm\       one whole orgasm per file (LB+R3 / Alt+O)
|       +-- longOrgasm\   optional: a long orgasm (hold LB+L3 / Alt+L)
|       +-- greeting\     greeting when she arrives
|       +-- chatter\      talk while she follows you:
|           +-- general\    on foot
|           +-- car\        in the car
|           +-- pullover\   "pull over"
|
+-- sounds\               sound loops under the scene, the same for every voice
    +-- oral\             mouth sounds in oral positions
    |   +-- veryslow\ slow\ normal\ fast\ veryfast\    by the tempo of the position
    +-- clap\             clapping in the other positions
    |   +-- veryslow\ slow\ normal\ fast\ veryfast\
    +-- 420\
        +-- exhales\      a drag on the joint: inhale and slowly breathe out (420, key B)


packs\  -  positions
--------------------
Every sub-folder is a pack and appears in the mod menu under "Animation Pack".
A pack needs a pack.json and the .panim files it names.

pack.json, top level:
  "id"           the pack's folder name
  "name"         the name in the menu
  "anchor_type"  what the pack was made for:
                 bed (bed / open ground), couch, chair, table, wall, car_front, car_rear
  "stages"       the list of positions, in the order you step through them

pack.json, per position:
  "id", "label"     internal name and shown name
                    The name also decides the sound and the voice: "foreplay"/"kiss" = foreplay,
                    "oral"/"blowjob" = oral, "fast"/"press"/"cowgirl" = fast, otherwise slow.
                    "cunnilingus"/"facesit"/"69" = the man uses his mouth.
  "file"            the .panim file
  "loop"            true = plays in a loop
  "default_speed"   starting tempo (1.0 = as recorded)
  "strip"           how far the characters undress: none, top, bottoms, bikini, full
  "actor0_offset"   offset of the man [right, forward, up] in metres
  "actor1_offset"   offset of the woman; if she stands too low or too high, change the third number
  "penis_bend_deg"  angle in degrees
  optional: "oral_mouth_open" (0..1.5), "oral_role" (none, female_to_male, male_to_female, mutual_69)

Delete a position: remove its block from pack.json (and delete the .panim file).
Delete a pack: delete the whole sub-folder. Deleted packs stay deleted, also after an update.

This release ships 15 packs with 142 positions. The packs "Skyrim V1" (22) and "Skyrim V2" (15)
are not included; convert them yourself from your own copies of the Skyrim animations with
tools\skyrim-port (see the guide, chapter 13).


solo\  -  solo animations of the extra girls
--------------------------------------------
Dancers who come along with a booking or are called with key 1 take a place around the scene
(random angle, 1.7 to 2.6 m away), look at you and play one of these loops; every 2 to 5
minutes each changes to another one at random. Standing and lying loops take turns: she lies
down (feet towards you) and gets up again.

- EVERY .panim file in solo\ and its sub-folders (up to 3 levels deep) is used.
  The sub-folders only keep things tidy, e.g. solo\standing\, solo\mine\.
- One file = one person. If a file has two people, the woman is used.
- Delete a file = the animation is gone. Add a file = the animation is in.
  The folder is read again at every scene start; no restart is needed.
- At least 2 files so that she can change; with 4 or more each of the girls plays a different one.
- Height and place are inside the file (no pack.json).
- Only standing or only lying? Delete or empty the other sub-folder.

Not shipped: no .panim file is included in this release (the animators' permission is needed to
pass them on). Make them with tools\skyrim-port from your own Skyrim SexLab packs:
    skyrim-port solo <list.txt> ...
The lists tools\skyrim-port\solo_extra_girl.txt and solo_extra_girl_lying.txt create these files.
Without them the extra girls stand idle next to the scene.

solo\standing\:
  01_standing_solo_slow    standing, slow, hands in front
  02_standing_solo_belly   standing, hands higher on the belly
  03_standing_solo_behind  standing, one hand behind
  04_standing_solo_wide    standing, wide stance, lower in the knees

solo\lying\ (on the back, on the floor):
  01_lying_fingering_1     upper body raised
  02_lying_fingering_2     leaning back
  03_lying_fingering_3     flat
  04_lying_fingering_4     flat
  05_lying_solo_1          upper body raised
  06_lying_solo_2          hips raised
  07_lying_solo_3          flat
  08_lying_solo_4          flat, legs up
  09_lying_solo_5          flat, legs raised


voices\  -  voices
------------------
Every sub-folder with at least one WAV file is a voice and appears in the mod menu under
"Partner Voice". The folder name is the name shown.

- Format: WAV, 16 bit PCM or mu-law, best mono. File names are free; clips play at random,
  never the same one twice in a row.
- If a sub-folder under moans\ is missing, the closest one is used (e.g. normal instead of
  fast). If a folder for lines is missing, she says nothing at that moment.
- Folder names starting with "Secret Girl" only appear with the switch "Secret Girl Voice";
  folders with "Personal" in their name only with "Personal Naming".
- The extra girls only use the folders moans\foreplay, slow, normal and fast (never lines),
  each from the voice after the partner's, played a little higher or lower.
  Their orgasms (mod menu "Extra Girl Orgasms") come from orgasm\ of the current voice.

Shipped: Jessica (EN), Roxy (EN). Both are computer-generated voices, not a real person's.

The folder voices\generic\ is special: it is the voice of the extra girls next to the scene
(chat reply "... with extra girls"), not a partner voice; it does not appear in the mod menu.
  generic\moans\normal\     their moans (moans\slow, fast, foreplay are used too)
  generic\orgasm\           their orgasms
  generic\chatter\general\  lines of the dancers in a cleared club ("Clear the club",
                            Vicki's chat): a dancer who dances there instead of lying down
                            talks with these
If it holds at least one moan clip, the extra girls use ONLY these files. The mod does not ship
this folder and the installer never touches it. Without it the extra girls take the offered
voices in turn. Volume: mod menu "Extra Girl Volume" (20 / 40 / 60 / 80 / 100 % of the voice
volume, default 40).

Making a new voice: the voices\ folder holds two prompt files. Each has 5 ready prompt texts
for each of the 14 folders (70 in all) with their target files, and the instructions for an AI
that works through them in order:
  VOICE-PROMPTS.txt             for MiniMax TTS: eight fixed tags in (round brackets),
                                drawn-out sounds, sliders emotion / speed / pitch
  VOICE-PROMPTS-ELEVENLABS.txt  for ElevenLabs eleven_v3: directions in [square brackets],
                                API call and checks as used for Jessica and Roxy
The texts of the two files differ and cannot be swapped. MOAN-PROMPTS-ELEVENLABS.txt has
reworked moan texts and tips for ElevenLabs. None of these files is a voice; the mod does not
read them. Use a stock voice, a designed voice, or a clone of a person who agreed to this use;
never a voice cloned from someone's recordings without their consent.


sounds\  -  sound loops
-----------------------
Short WAV loops that play under the scene. The sub-folder follows the tempo of the position;
if one is missing, the next one is used. Several files in a folder take turns. Format as for
the voices (converted to 22050 Hz mono).
Switch off: mod menu "Oral Sounds" / "Clapping Sounds"; volume: "Scene Sound Volume".

sounds\420\exhales\ are not loops: at every drag on the joint (420, key B) ONE of these files
plays once (inhale, then breathe out slowly; 3 to 5 seconds), never the same one twice in a row.
You can add your own files or delete shipped ones at any time; the folder is read at every
drag. Volume: "Scene Sound Volume".
