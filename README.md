[![dev, a clay creature that lives in the terminal, about to eat the caches of a full disk](site/public/og.png)](https://danielgomezrico.github.io/dev-cli/)

**[danielgomezrico.github.io/dev-cli](https://danielgomezrico.github.io/dev-cli/)** · [Install](#get-it) · [Full reference](docs/REFERENCE.md) · Rust · macOS & Linux

## Status

- **Stage:** Prod
- **Deployed:**
  - CLI (`cargo install`): https://github.com/danielgomezrico/dev-cli (GitHub)
  - Web landing: https://danielgomezrico.github.io/dev-cli/ (GitHub Pages)

```text
#====================================#
| DEV COMICS * #01 * FREE * RUST CLI |
|====================================|
|          _                         |
|       __| | _____   __             |
|      / _` |/ _ \ \ / /             |
|     | (_| |  __/\ V /              |
|      \__,_|\___| \_/               |
|  --------------------------------  |
|  *   THE DISK THAT ATE ITSELF   *  |
|  --------------------------------  |
|                                    |
|           .------------.           |
|         .'  @@@@@@@@@@  '.         |
|        /  @@(O)    (O)@@  \        |
|       |  @@@   /  \   @@@  |       |
|       |  @@ \vvvvvvvv/ @@  |       |
|        \  @@ \^^^^^^/ @@  /        |
|     ,---'-.@@@@@@@@@@@@.-'---,     |
|    / Pods  '-.  ||  .-' target\    |
|   (  .--------'----'--------.  )   |
|    \ | .------------------. | /    |
|     \| | $ cargo build    | |/     |
|      | | ERR: DISK FULL!  | |      |
|      | '------------------' |      |
|     /________________________\     |
|                                    |
|  || ||| | ||  "it was fine at 9am" |
|  || ||| | ||  A TRUE DEV STORY.    |
#====================================#

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | MONDAY. 9:02 AM. CLEAN SLATE.  | |
| '--------------------------------' |
|                                    |
|     .--------------------.   ( (   |
|     | .----------------. |    ) )  |
|     | | $ git clone    | |  c[___] |
|     | |   ready. (^_^) | |         |
|     | '----------------' |  fresh  |
|     '--------------------'  brew.  |
|    /______________________\        |
|                                    |
|  SSD [##..................]  9%    |
+------------------------------------+

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | 9:15 AM. YOU GET AMBITIOUS.    | |
| '--------------------------------' |
|       .----------------------.     |
|       | Spin up four agents. |     |
|       | One worktree each!   |     |
|       '----------.-----------'     |
|                   \                |
|                  (^_^)             |
|                   /|\              |
|    .--------+----+---+--------.    |
|    |        |        |        |    |
| +-----+  +-----+  +-----+  +-----+ |
| |[o_o]|  |[o_o]|  |[o_o]|  |[o_o]| |
| |wt-01|  |wt-02|  |wt-03|  |wt-04| |
| +-----+  +-----+  +-----+  +-----+ |
|   *CLACK!*  *BZZT!*  *INSTALL!*    |
|                                    |
|  SSD [####................] 22%    |
+------------------------------------+

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | X-RAY: INSIDE JUST ONE BRANCH. | |
| '--------------------------------' |
|  ________________________________  |
| /  wt-01/   (one single tree)    \ |
| |  node_modules/ [#######] 2.1G  | |
| |  target/       [#####..] 1.6G  | |
| |  ios/Pods/     [####...] 1.1G  | |
| |  build/.gradle [#####..] 1.6G  | |
| |  ----------------------------  | |
| |  ONE WORKTREE:         6.4 GB  | |
| \________________________________/ |
|                                    |
|     ...now multiply by four.       |
|                                    |
|  SSD [#########...........] 47%    |
+------------------------------------+

                  |
                  v

   TUE   [####] [####]    merged.
      \      \
   WED    [####] [####]   closed.
        \      \
   THU     [####] [####]  forgotten.
          \      \
   FRI  +---+---+---+---+---+---+
        |###|###|###|###|###|###|
        |###|###|###|###|###|###|
        +---+---+---+---+---+---+
          ...every byte still here.

   SSD [#############.......] 66%

                  |
                  v

    .----------------------------.
    |  AND THAT'S ONLY THE TIP.  |
    '----------------------------'

                  /\
                 /  \   your code:
                /src/\     18 MB
  ~^~^~^~^~^~^~/------\~^~^~^~^~^~^~^~
   ~  ~   ~   /  .::.  \   ~   ~   ~
             /  ::  ::  \
  -20 GB    / DerivedData\
           /  Sim Runtimes\
          / .:: Android :::\
  -50 GB /   AVDs  SysImgs  \
        /  NDKs  .gradle     \
       / :::: ~/.cargo :::::::\
      /  ~/.npm  pnpm  pub     \
  -90|  Playwright   Docker     |
  GB |  Zombie wt/  stale /tmp  |
      \  HF AI Models  caches  /
       \ ::: ############ ::: /
        \   ##############   /
         \   ############   /
  -118 GB '-.   ######   .-'
             '-._####_.-'
                 '##'

   SSD [##################..] 94% !!

                  |
                  v

  .----------.
  | 3:47 PM. |
  '----------'

    \     |   /    \   |     /
      \   |  /  !!  \  |   /
  ======  *  K R A K !  *  ======
      /  ___ _  _  ___  ___ ___  \
     /  | __| \| |/ _ \/ __| _ \  \
    --  | _|| .` | (_) \__ \  _/  --
     \  |___|_|\_|\___/|___/_|    /
      /   |  \  !!  /  |   \
    /     |   \    /   |     \

  No space left on device (os err 28)
  xcodebuild: disk full

 +-----------------+ +--------------+
 |     .-----.     | | [X_X]  [X_X] |
 |    / O   O \    | | wt-01  wt-02 |
 |   |    O    | ! | | [X_X]  [X_X] |
 |    \  ___  /    | | wt-03  wt-04 |
 |     '-----'     | |  ALL DOWN.   |
 +-----------------+ +--------------+
 SSD [####################] 100% FULL

                  |
                  v

 +-----------------+ +--------------+
 | THE 19-TAB HUNT | |  BOMB SQUAD  |
 +-----------------+ +--------------+
 | [so][rd][gh][x] | |  .---.       |
 | [gh][so][rd][x] | | / ;_; \  'o  |
 |                 | |  \ ~ /  drip |
 | "safe to nuke   | |  /---\       |
 |  DerivedData?"  | |  \ /  SNIP?! |
 |                 | |   X          |
 | "why is System  | | -=[.gradle]  |
 |  Data 180 GB?!" | | -=[Derived]  |
 |                 | |              |
 | 3:47 -> 6:15 PM | | RED OR BLUE? |
 +-----------------+ +--------------+


                  .
                  .
                  .
        there's a better way.


        \    \     |     /    /
         \    \    |    /    /
      \  .------------------------.  /
 ------  | $ dev free-disk-space_ |  ------
      /  '------------------------'  \
         /    /    |    \    \
        /    /     |     \    \

         ___ ___ ___ ___
        | __| _ \ __| __|
        | _||   / _|| _|
        |_| |_|_\___|___|

     one command. zero guessing.

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | TEN SCANNERS. ALL IN PARALLEL. | |
| '--------------------------------' |
|                                    |
|        .---.                       |
|       /  |  \   )))  RUST / RAYON  |
|      | --*-- |  )))  10 SCANNERS   |
|       \  |  /   )))  ZERO DELETES  |
|        '---'                       |
|                                    |
|  Projects    [#########]  31.4 GB  |
|  Emulators   [#######..]  22.0 GB  |
|  Worktrees   [#######..]  21.8 GB  |
|  Xcode       [######...]  18.2 GB  |
|  Pkg Caches  [####.....]  11.4 GB  |
|  Android SDK [###......]   9.6 GB  |
|  Docker      [##.......]   4.1 GB  |
|  Temp dirs   [#........]   1.4 GB  |
|  Logs        [#........]   0.9 GB  |
|  Extras      [#........]   0.4 GB  |
|                                    |
|  Flutter / Node / Rust / Go / iOS  |
|  Android / Ruby / Python / etc.    |
+------------------------------------+

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | YOU PICK. NOTHING'S GONE YET.  | |
| '--------------------------------' |
|                                    |
| .- will delete 75.5 GB of 121 ---. |
| |>[x] Projects           31.4 GB | |
| |  [x] ~/p/shop          12.1 GB | |
| |    [x] node_modules/    9.0 GB | |
| |    [x] .next/           3.1 GB | |
| | [-] Git worktrees      21.8 GB | |
| |  [ ] wt/wip (dirty) <>  2.4 GB | |
| | [x] Xcode              18.2 GB | |
| | [ ] Emulators       <> 22.0 GB | |
| | [-] Package caches     11.4 GB | |
| | [x] Docker              4.1 GB | |
| '--------------------------------' |
|  Space toggle  / filter  q abort   |
|  Enter = review, then y = delete   |
|                                    |
|   .----------------------------.   |
|   | WAIT-- it SIZED everything,|   |
|   | pre-checked the safe stuff,|   |
|   | & left <> items UNCHECKED?!|   |
|   '--------------.-------------'   |
|                   \   *AHA!*       |
|                     (^o^)          |
|                                    |
|  <> = costly to rebuild: AVDs,     |
|   sim runtimes, venvs, HF models,  |
|   global caches, dirty worktrees.  |
+------------------------------------+

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | PARANOID RULES. ZERO EXCUSES.  | |
| '--------------------------------' |
|                                    |
|  .-----------.  NEVER TOUCHES:     |
|  |\         /|  /, $HOME, /Users,  |
|  | \  SAFE / |  project roots, or  |
|  |  | RUST|  |  /Volumes/<disk>    |
|  |  \  *  /  |                     |
|   \  \   /  /   NEVER FOLLOWS      |
|    \  \ /  /    SYMLINKS           |
|     '-.V.-'     (checks real root) |
|                                    |
|  [x] Booted iOS sims & live AVDs   |
|      are NEVER even listed         |
|  [x] Dirty / locked worktrees:     |
|      shown, never pre-checked      |
|  [x] Non-TTY without -y?           |
|      dry-run only (exit 2)         |
|  [x] Press [q] anytime = 0 B gone  |
+------------------------------------+

                  |
                  v

           .-------------.
           |  [ ENTER ]  |  *CLACK!*
           '------v------'
                  |
     \     \      v      /     /
      \  [####] [####] [####]  /
       \    \     |     /     /
  __      ___  _  ___  ___  ___ _  _
  \ \    / / || |/ _ \/ _ \/ __| || |
   \ \/\/ /| __ | (_) | (_) \__ \ __ |
    \_/\_/ |_||_|\___/ \___/|___/_||_|
            \     |     /
             \   \|/   /
              '-.   .-'
                |:::|
                '---'
          * parallel wipe *

+------------------------------------+
|  Projects .......... 31.4 GB   ok  |
|  Git worktrees ..... 19.4 GB   ok  |
|  Xcode ............. 18.2 GB   ok  |
|  Docker ............  4.1 GB   ok  |
|  Temp / Logs / etc .  2.4 GB   ok  |
|  --------------------------------  |
|  FREED ............. 75.5 GB       |
|  log: dev free-disk-space --log    |
|  SSD [###.................] 14% :) |
+------------------------------------+

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | 3:49 PM. TWO MINUTES LATER.    | |
| '--------------------------------' |
|                                    |
|   [^_^]   [^_^]   [^_^]   [^_^]    |
|   wt-01   wt-02   wt-03   wt-04    |
|       all agents: back online.     |
|                                    |
|            .------------------.    |
|            | Where were we?   |    |
|            '---.--------------'    |
|               /                    |
|        .-----.      ( (            |
|       / B _ B \      ) )   *shhh*  |
|        \  u  /     c[___]  (fans   |
|        /|   |\             silent) |
|                                    |
|   two minutes. not two hours.      |
+------------------------------------+

                  |
                  v

+------------------------------------+
| .--------------------------------. |
| | YOUR UTILITY BELT.             | |
| '--------------------------------' |
|  _   _   _   ____   _   _   _   _  |
| |=|=|=|=|=|=[DEV ]=|=|=|=|=|=|=|=| |
|  '   '   '   ''''   '   '   '   '  |
|                                    |
|  $ dev free-disk-space -n          |
|    X-ray dry run: 0 bytes deleted  |
|                                    |
|  $ dev free-disk-space ~/projects  |
|    sweep all repos & monorepos     |
|                                    |
|  $ dev free-disk-space --only xcode|
|    sniper: Xcode leftovers only    |
|                                    |
|  $ dev free-disk-space --skip xcode|
|    hands off that zone             |
|                                    |
|  $ dev free-disk-space -y          |
|    autopilot (safe defaults only)  |
|                                    |
|  $ dev free-disk-space -y --all    |
|    full wipe (incl. <> tier)       |
|                                    |
|  $ dev free-disk-space --log       |
|    replay of the last cleanup      |
|                                    |
|  $ dev free-ram-space              |
|    who sits on the RAM, and why    |
|                                    |
|  $ dev free-ram-space clean --safe |
|    evict zombies, spare the busy   |
+------------------------------------+

                  |
                  v

#====================================#
|                                    |
|         ~  T H E   E N D  ~        |
|      .----------------------.      |
|      |  ...of full disks.   |      |
|      '----------------------'      |
|                                    |
|    .--> coffee ---> agents --.     |
|    |                         |     |
|    |                         v     |
|  free-disk-space         worktrees |
|    ^                         |     |
|    |                         v     |
|    '---- ship <--- caches --'      |
|                                    |
|  --------------------------------  |
|  NEXT ISSUE:                       |
|  "The Laptop That Never Filled Up" |
|                                    |
|  STARRING: you, four agents, and   |
|  75 GB you didn't know you had.    |
|  --------------------------------  |
|  RUST * MACOS & LINUX * MIT * #01  |
#====================================#
```

## Get it

```sh
cargo install --git https://github.com/danielgomezrico/mdev-cli
dev free-disk-space -n  # look first, zero bytes deleted
dev free-ram-space      # list what holds memory for nothing, kills nothing
```

macOS or Linux. Every flag, scanner, keybinding, and safety rule: [docs/REFERENCE.md](docs/REFERENCE.md).
