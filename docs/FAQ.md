# Questions and answers

## Can I get banned for it?

Skulltape records the CS2 window the way Windows lets any program do. It puts nothing into the game, does not read its
memory and needs no launch option, so it works with Trusted Mode. The note after the hotkey is a window of its own on top of
CS2, and can be turned off. It learns about rounds and kills from Game State
Integration, a feed that CS2 offers for this.

Nobody at Valve has approved it. If your league has its own anti-cheat, ask there first, above all about recording keys.

## What does "Record keys" save?

It is off until you switch it on.

- It saves actions such as "forward" or "jump" and when you pressed them. Other keys are dropped at once.
- It listens only while CS2 is in front, and stops while you type in the chat or the console. Unusual binds may defeat
  that.
- It never sends a key and hooks nothing.
- What it saves stays on your PC beside the clip, and is deleted with it.
- It does not work while CS2 runs as administrator. Skulltape tells you so.

## What does it send over the internet?

It asks GitHub whether there is a newer version, and sends nothing about you. You can turn that off in Settings. It never
does so while CS2 runs.

## Why is there no clip?

- CS2 has to be restarted once after the setup.
- Warmup, demos, watched matches and modes without rounds, such as deathmatch, give no clips.
- Settings, Status shows what Skulltape sees.

## Known limits

- The FPS cost has not been measured yet.
- AMD encoding is less tested than NVIDIA and Intel.
- Kills after your own death, reconnecting and overtime were only tested with simulated matches.
- Recording keys has not been tried in the real game yet.
- A clip exported in original quality can start up to 1 s before your mark, unless it has effects.
- Motion blur takes a while: about a minute for a 10 s clip on a laptop.
- The installer has no Windows signature, so Windows warns about it.
