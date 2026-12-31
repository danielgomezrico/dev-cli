# Scrollytelling Section Brief: dev landing

**Pattern:** pinned visual, one step per gesture, also plays by itself. The page scrolls normally before and after the story.
**Section ID:** `story`
**References:** pi.dev, linear.app, the previous dev landing

The skill default is free native scroll with an observer. This landing already used the step player in `site/story/`, so it stays. Pause, step bars, arrows, swipe and "scroll on" at both ends are always available.

## Narrative

`dev` is a command-line tool. Agents build in many branches, leftovers fill the disk, and without `dev` the agent stops and hands the problem over. You run `dev free-disk-space` and see what goes and what stays. The next time it happens the agent clears the disk itself and goes on with the task.

The visitor must leave able to answer: where does it run, who runs it, when, what does it delete, and what happens without it.

## Pinned visual

- **Type:** one clay computer, in the centre of every step
- **Screen:** the terminal. Every step shows its command or output there, in the format `dev` really prints
- **Disk:** the case itself, labelled DISK, with a face and an open bay. It swells with every leftover, winces, hiccups when full and shrinks when it is emptied. The folder with a sprout is your work: it gets a shield and in the end a flower
- **dev:** the cursor of the terminal. It leaps out of the screen, turns from cursor to ball to creature, slaps a cross on what it will eat, eats it, burps and dives back in to sleep
- **Processes:** four AI agents. Each rolls in as a ball, bursts into a gear, cranks, winds up and throws its leftovers, melts into a puddle when it is stuck and springs back
- **The red block:** a build that finds no room. It rams the disk, falls over, and jumps in green once there is space
- **Asset notes:** staged in `site/world.ts`, characters in `site/cast/`, in-between shapes in `site/clay/morph.ts`, soft bending in `clay/soft.ts`, rubber arms in `clay/limb.ts`. The screen is real HTML text behind a hole in the clay (`clay/panel.ts`), so clay can leave it

## Text

The clay tells the story; words only name it. One title of at most six words per step, one line at a time on the screen, no second captions and no speech bubbles. Each title word flies big across the scene and settles beside the computer, above or below it on phones. The name of each folder goes down with the bite that eats it.

## Beats

| # | Headline | What the clay does | Transition |
|---|---|---|---|
| 1 | Free your disk from the terminal. | `dev` is typed: the cursor wakes, leaps out, becomes a creature, eats one leftover, dives back | initial |
| 2 | AI agents build. | four balls land and burst into gears; the first one throws node_modules into the disk | whip |
| 3 | Leftovers pile up. | leftovers fly in, the disk swells and winces, usage runs to 98% | slam |
| 4 | Agents get stuck. | the build rams the full disk twice and falls; the agents melt | hush |
| 5 | So you call dev. | it marks each cache with a cross, shields your work, asks, you say yes, it breathes in | iris |
| 6 | It eats the caches. | six bites, six names, a burp that shakes the room; your work flowers | punch |
| 7 | Or your agent calls it. | the build fails, an agent reaches into the screen and pulls `dev` out; the build finishes | slam |
| 8 | Sleeps until called. | three causes wake it: a key press, an agent that says hello, a full disk | whip |
| 9 | Take it home. | the command is typed; `dev` hugs the computer and all fall asleep | dusk |

**Install button.** It is in every step. It copies the command, jumps to beat 9 and types the line there. The headline becomes "Copied. Paste it in your terminal." A second button copies the optional setup for AI agents. If the browser blocks copying, the page goes to the install cards, where the line can be selected.

## Pacing

- Beats: 9
- Length of each: `beats` in `site/score.json`, from 6.2 to 12.5 s, worked out from the words and events of the step
- One gesture moves one beat

## Mobile fallback

- **Strategy:** same steps, restacked: title above or below the computer; the gears line up in front of it
- **Breakpoint:** portrait windows (`max-aspect-ratio: 1/1`); short landscape windows have their own layout
- **Notes:** on 320 px phones the lower text lies over the edge of the desk

## Accessibility

- Reduced motion: every step is shown settled, paused and silent
- Beat announcement: not needed, the captions are real text in source order and the drawing is `aria-hidden`. Copying is announced in a live region.
- Keyboard: arrows, Page Up/Down and Space move one beat; Tab pauses the story
- Terminal text contrast: light text on a fixed dark screen in every light

## Below the story

Plain sections repeat the answers for readers and search engines: the same failure with and without `dev`, when it runs, what it clears, what it keeps, install.
