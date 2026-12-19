```
                         _
                      __| | _____   __
                     / _` |/ _ \ \ / /
                    | (_| |  __/\ V /
                     \__,_|\___| \_/

                     your disk, back.

             a short story told in ascii. scroll.
                              |
                              |
                              v
```

```
 CHAPTER 1 ................................................ 2019

            .---------------------------.
            |  .---------------------.  |
            |  | ~/projects/app      |  |     one laptop.
            |  | $ git pull          |  |     one repo.
            |  | $ flutter run       |  |     one build folder.
            |  '---------------------'  |
            '---------------------------'
           /_____________________________\

   DISK  [#######...................................]  410 GB free

                                                   life was good.
```

```
 CHAPTER 2 ............................................... today

                              you
                             .---.
                             |o_o|   "ok agents, go build stuff"
                             '-+-'
            .--------+---------+---------+--------.
            |        |         |         |        |
          [o_o]    [o_o]     [o_o]     [o_o]    [o_o]
           ai-1     ai-2      ai-3      ai-4     ai-5
            |        |         |         |        |
            v        v         v         v        v
          wt/a     wt/b      wt/c      wt/d     wt/e

                 one git worktree per agent.
                 five branches at once. magic.
```

```
 CHAPTER 3 .............................. every worktree is a world

   wt/feature-login/
   |-- src/ ........................   38 MB   <- what you care about
   |-- node_modules/ ...............  1.2 GB
   |-- build/ ......................  640 MB
   |-- .dart_tool/ .................  410 MB
   |-- ios/Pods/ ...................  900 MB
   |-- android/.gradle/ ............  1.1 GB
   '-- target/ .....................  2.4 GB
                                     -------
                                    ~ 6.7 GB

        6.7 GB   x   8 worktrees   x   3 repos   =   160 GB
        ------                                       -------
      one branch                            one tuesday afternoon

        the agent finishes.  the branch merges.  the PR closes.

                       the folder?

                           .
                           .
                           .
                   the folder stays.  forever.
```

```
 CHAPTER 4 ................................. the part nobody sees

                            /\
                           /  \          your code
                          / {} \         ~ 2 GB
   ~~~~~~~~~~~~~~~~~~~~~~/------\~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
                        /        \
                       / DerivedData\         ~/.gradle/caches
                      /  ~/.npm   Pods \      ~/.pnpm-store
                     / iOS simulators    \    ~/.cargo/registry
                    / Android AVDs  NDKs   \  ~/.pub-cache
                   / system-images  logs     \  Hugging Face models
                  / /tmp/zombie-worktrees      \  docker images
                 / sim runtimes  DeviceSupport   \  stale lockfiles
                /__________________________________\
                                                      ~ 180 GB
```

```
 CHAPTER 5 ...................................... tuesday, 3:47 pm

  .--------------------------------------------------------------.
  | ai-3 > Compiling app v0.1.0                                  |
  | ai-3 > error: failed to write target/debug/libapp.rlib       |
  |        No space left on device (os error 28)                 |
  | ai-4 > npm ERR! code ENOSPC                                  |
  | ai-5 > FAILURE: Could not create Gradle cache dir            |
  | ai-1 > xcodebuild: error: disk full                          |
  | ai-2 > ...                                                   |
  '--------------------------------------------------------------'

   DISK  [############################################]  0 bytes free

             (x_x)    (x_x)    (x_x)    (x_x)    (x_x)
              ai-1     ai-2     ai-3     ai-4     ai-5
```

```
 CHAPTER 6 ............................................ the ritual

   browser tab #14:  "how to free disk space mac developer"

     $ du -sh * | sort -h                          (again)
     $ rm -rf ~/Library/Developer/Xcode/DerivedData
     $ flutter clean && flutter pub cache repair
     $ pod deintegrate && pod cache clean --all
     $ rm -rf node_modules                         (x 23 folders)
     $ cargo clean                                 (which ones?)
     $ go clean -modcache
     $ xcrun simctl delete unavailable
     $ find . -name __pycache__ -exec rm -rf {} +
     $ docker system prune -a                      (wait, my images)
     $ git worktree prune                          (which repo??)

               .-------.
             .'   12    '.        3:47 pm  -->  6:20 pm
            |      |      |
            | 9    o-- 3  |       different path. different flag.
            |             |       same wasted afternoon.
             '.    6    .'
               '-------'
```

```
 CHAPTER 7 ............................................. enter dev

   $ dev purge ~/projects

     [projects] [extras] [worktrees] [temp]  [logs]
     [xcode]  [android] [emulators] [caches] [docker]
         \        \         |         /        /
          '--------'--------+--------'--------'
                            |
                            v
                  ten scanners, in parallel.
                  everything, in one tree, with sizes.
```

```
  .- dev purge -------------------------- 70.5 GB of 117.8 GB -.
  |                                                            |
  |  [x] Projects                                    31.2 GB   |
  |    [x] app (flutter)                              6.7 GB   |
  |      [x] build/                                   640 MB   |
  |      [x] .dart_tool/                              410 MB   |
  |  [-] Git worktrees                               24.9 GB   |
  |    [x] wt/feature-login                           6.7 GB   |
  |    [ ] wt/spike-ai                          <>    5.1 GB   |
  |  [x] Xcode                                       18.3 GB   |
  |  [ ] Emulators                                   22.0 GB   |
  |    [ ] Pixel_7 (android-34)                 <>    9.2 GB   |
  |  [-] Package caches                              13.0 GB   |
  |  [ ] Docker                                       8.4 GB   |
  |                                                            |
  |  space toggle   / filter   enter delete   q abort          |
  |  <> expensive to recreate: shown, never pre-checked        |
  '------------------------------------------------------------'
```

```
 CHAPTER 8 ................................................. after

   deleting  [##############################################]  100%

     Projects ............ 214 items ......  31.2 GB
     Git worktrees .......   7 items ......  19.8 GB
     Xcode ...............  41 items ......  18.3 GB
     Package caches ......   1 item  ......   1.2 GB
                                            ---------
     freed                                   70.5 GB

   DISK  [##################..........................]  312 GB free

             (^_^)    (^_^)    (^_^)    (^_^)    (^_^)
                       "ok. where were we?"
```

```
 CHAPTER 9 ............................................. every day

          .-----------> morning coffee ------------.
          |                                        |
          |                                        v
    $ dev purge -y                          spin up agents
    (seconds, not                                  |
     an afternoon)                                 v
          ^                               worktrees, builds,
          |                               caches, simulators
          |                                        |
          '------- merge, ship, repeat <-----------'
```

```
 CHAPTER 10 ................................... what it won't touch

        .-----------.
        |   .---.   |      x  anything outside home, scan roots, tmp
        |  ( dev )  |      x  /  /Users  /Volumes/<disk>  your home
        |   '---'   |      x  a project root itself
         \  SAFE   /       x  running emulators, booted simulators
          \       /        x  symlink targets
           '.   .'         x  your source code
             '-'
                           <> tier (emulators, runtimes, SDK images,
    $ dev purge -n            models, venvs, dirty worktrees) is
    shows it all,             listed but never pre-checked.
    deletes nothing.
```

```
 INSTALL ............................................. 30 seconds

  .------------------------------------------------------------------.
  | $ cargo install --git https://github.com/danielgomezrico/dev-cli |
  |                                                                  |
  |   or                                                             |
  |                                                                  |
  | $ git clone https://github.com/danielgomezrico/dev-cli           |
  | $ cd dev-cli && make setup install                               |
  '------------------------------------------------------------------'

   macOS or Linux.  git, docker, go, xcrun used when present.
```

```
 CHEATSHEET ...........................................................

   dev purge -n                    look, don't touch
   dev purge                       pick from the tree
   dev purge ~/projects            scan a whole folder of repos
   dev purge -y                    default selection, no questions
   dev purge -y --all              include the <> tier too
   dev purge --only worktrees      just the agents' leftovers
   dev purge --skip docker,xcode   leave those alone

   keys   up/down move    space toggle    left/right fold
          a all   n none   / filter   enter delete   q quit

   every flag, scanner and rule  -->  docs/REFERENCE.md
```

```
                         .-----------.
                         |  THE END  |
                         '-----------'

             more agents.  more worktrees.  same disk.

                          $ dev purge

                                                                  MIT
```
