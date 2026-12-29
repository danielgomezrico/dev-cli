# Scrollytelling Section Brief: dev landing

**Pattern:** pinned visual, one step per gesture, also plays by itself. The page scrolls normally before and after the story.
**Section ID:** `story`
**References:** pi.dev, linear.app, the previous dev landing

The skill default is free native scroll with an observer. This landing already used the step player in `site/story/`, so it stays. Pause, step bars, arrows, swipe and "scroll on" at both ends are always available.

## Narrative

`dev` is a command-line tool. Agents build in many branches, leftovers fill the disk, and without `dev` the agent stops and hands the problem over. You run `dev purge` and see what goes and what stays. The next time it happens the agent clears the disk itself and goes on with the task.

The visitor must leave able to answer: where does it run, who runs it, when, what does it delete, and what happens without it.

## Pinned visual

- **Type:** one clay computer, in the centre of every step
- **Screen:** the terminal. Every step shows its command or output there, in the format `dev` really prints
- **Disk:** the open bay of the case, labelled DISK. Leftovers fill it, a red block finds no room, deleted items leave it empty. The folder with a sprout is uncommitted work and never leaves
- **Processes:** four gears marked AI. They turn while they work, throw their leftovers into the bay, and stop when the disk is full
- **Keyboard:** its keys go down when somebody types. **Seal:** `dev` itself, from the step where it arrives
- **Asset notes:** sculpted in `site/world.ts`. The screen is real HTML text, laid on the clay by `site/clay/panel.ts`

## Text

The computer keeps the centre, so text lives at its sides. The title takes one side and the second line answers from the other. Sides and heights change with the step. Each word starts big over the computer, crosses the screen and settles in its place. On phones the text goes above and below, and swaps in the steps marked `low`.

## Beats

| # | Headline | Sub-line | Visual state | Transition |
|---|---|---|---|---|
| 1 | Free disk space from your terminal. | You run it. Your AI agent can too. | the two commands, typed | initial |
| 2 | Four AI agents start building. | Four processes, one disk. | four gears arrive, the first one throws node_modules on the disk | whip |
| 3 | Build leftovers bury the disk. | Nobody deletes them. | usage climbs to 94%, the bay fills up | slam |
| 4 | Your agent gets stuck. | It stops and waits for you. | the red block finds no room, the gears stop | hush |
| 5 | One command finds it all. | Nothing is deleted until you confirm. | `dev purge` list, a tick on every item, a ring around your work | iris |
| 6 | Caches go. Your work stays. | Your tools rebuild what it deletes. | the bay empties, your work stays | punch |
| 7 | Now the agent unblocks itself. | Live, mid-task, and only safe items. | error, hook, clean, build finished | slam |
| 8 | It runs at three moments. | Nothing stays running in between. | you type, agent starts, disk is full | whip |
| 9 | Install it with one line. | Install copies it. You paste it. | the command in your terminal | dusk |

**Install button.** It is in every step. It copies the command, jumps to beat 9 and types the line there. The headline becomes "Copied. Paste it in your terminal." A second button copies the optional setup for AI agents. If the browser blocks copying, the page goes to the install cards, where the line can be selected.

## Pacing

- Beats: 9
- Length of each: `beats` in `site/score.json`, from 8.8 to 15 s, worked out from the words and events of the step
- One gesture moves one beat

## Mobile fallback

- **Strategy:** same steps, restacked: text, computer, text; the gears line up in front of it
- **Breakpoint:** portrait windows (`max-aspect-ratio: 1/1`); short landscape windows have their own layout
- **Notes:** on 320 px phones the lower text lies over the edge of the desk

## Accessibility

- Reduced motion: every step is shown settled, paused and silent
- Beat announcement: not needed, the captions are real text in source order and the drawing is `aria-hidden`. Copying is announced in a live region.
- Keyboard: arrows, Page Up/Down and Space move one beat; Tab pauses the story
- Terminal text contrast: light text on a fixed dark screen in every light

## Below the story

Plain sections repeat the answers for readers and search engines: the same failure with and without `dev`, when it runs, what it clears, what it keeps, install.
