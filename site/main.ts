import { drawClay } from './clay/clay';
import score from './score.json';
import type { ScoreFile } from './story/score';
import { playStory } from './story/story';
import { WORLD } from './world';

const INSTALL_CMD = 'cargo install --git https://github.com/danielgomezrico/dev-cli';

async function copyText(text: string): Promise<boolean> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall through to execCommand fallback
    }
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.append(area);
  area.select();
  const ok = document.execCommand('copy');
  area.remove();
  return ok;
}

/** In a tall window a word flies in from one side or the other, big, and never past the edge. */
function aimWords(story: HTMLElement) {
  // A bounding box would count the flight itself
  const leftOf = (el: HTMLElement | null): number => (el && el !== story ? el.offsetLeft + leftOf(el.offsetParent as HTMLElement | null) : 0);
  for (const word of story.querySelectorAll<HTMLElement>('.word')) {
    const [middle, half] = [leftOf(word) + word.offsetWidth / 2, (word.offsetWidth * Number(getComputedStyle(word).getPropertyValue('--big'))) / 2 + 12];
    const wanted = innerWidth * (Number(word.style.getPropertyValue('--w')) % 2 ? 0.68 : 0.32);
    const from = half * 2 > innerWidth ? innerWidth / 2 : Math.min(innerWidth - half, Math.max(half, wanted));
    word.style.setProperty('--fly-x', `${Math.round(from - middle)}px`);
  }
}

const HOOK_CMD = 'dev install --agent claude,codex,opencode --yes';
const HOLD_MS = (60 / score.bpm) * 3 * 1000;

function announce(text: string) {
  const live = document.getElementById('copy-status');
  if (live) live.textContent = text;
}

function showTyped(commands: string) {
  document.getElementById(commands)?.scrollIntoView({ behavior: 'smooth' });
}

function wireCopy(story: HTMLElement, goTo: (step: string) => boolean) {
  const status = story.querySelector<HTMLElement>('[data-status]')!;
  const action = story.querySelector<HTMLElement>('.step[data-step-id="install"] [data-install]')!;
  const hook = story.querySelector<HTMLElement>('[data-hook]')!;
  const typed = [...story.querySelectorAll<HTMLElement>('.screen[data-in="install"] .row')];
  const timers = new WeakMap<HTMLElement, number>();

  const flash = (el: HTMLElement, label: string) => {
    const prev = (el.dataset.label ??= el.textContent ?? '');
    el.textContent = label;
    window.clearTimeout(timers.get(el));
    timers.set(el, window.setTimeout(() => (el.textContent = prev), HOLD_MS));
  };
  const typeAgain = (rows: HTMLElement[]) =>
    rows.flatMap((row) => row.getAnimations()).forEach((typing) => {
      typing.cancel();
      typing.play();
    });

  /** Copies the line, then shows where it goes: the terminal of the last step. */
  async function install() {
    if (!(await copyText(INSTALL_CMD))) return showTyped('install');
    story.dataset.copied = '';
    delete story.dataset.hooked;
    action.textContent = 'Copy again';
    status.textContent = 'Copied. Paste it in your own terminal';
    announce('Install command copied. Paste it in your terminal and press Enter.');
    window.scrollTo({ top: 0, behavior: 'instant' });
    if (!goTo('install')) typeAgain(typed.slice(0, 1));
    action.focus({ preventScroll: true });
  }

  async function addHook() {
    if (!(await copyText(HOOK_CMD))) return showTyped('install');
    story.dataset.copied = story.dataset.hooked = '';
    flash(hook, 'Copied');
    status.textContent = 'Copied. Run it after the install ends';
    announce('Agent setup command copied. Run it in your terminal after the install ends.');
    typeAgain(typed.slice(1));
  }

  document.addEventListener('click', (event) => {
    const target = (event.target as Element | null)?.closest<HTMLElement>('[data-install],[data-hook],[data-copy-text]');
    if (!target) return;
    event.preventDefault();
    if (target.matches('[data-install]')) return void install();
    if (target.matches('[data-hook]')) return void addHook();
    const text = target.dataset.copyText!;
    void copyText(text).then((ok) => {
      if (!ok) return;
      flash(target, 'Copied');
      announce(`Copied ${text}`);
    });
  });
}

const storyEl = document.querySelector<HTMLElement>('.story')!;
storyEl.addEventListener('focusin', () => {
  if (window.scrollY > 0 && window.scrollY < window.innerHeight * 0.95) {
    window.scrollTo(0, 0);
  }
});

const { goTo } = playStory(storyEl, {
  score: score as unknown as ScoreFile,
  draw: drawClay(document.querySelector<HTMLElement>('.clay')!, WORLD, () => new Worker('sculptor.js')),
  music: Object.fromEntries(score.steps.map(({ id }) => [id, `music/${id}.mp3`])),
  touch: { url: 'music/touch.mp3', notes: 7, slot: 1.2 },
  labels: {
    steps: 'Steps of the story',
    next: 'Next step',
    auto: { playing: 'Pause', paused: 'Go on', ended: 'Watch again' },
    sound: {
      playing: 'Turn the sound off',
      starting: 'Turn the sound off',
      blocked: 'Turn the sound on',
      off: 'Turn the sound on',
    },
  },
});

wireCopy(storyEl, goTo);
aimWords(storyEl);
document.fonts.ready.then(() => aimWords(storyEl));
addEventListener('resize', () => aimWords(storyEl));
