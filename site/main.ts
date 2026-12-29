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

function wireCopy() {
  const live = document.getElementById('copy-status');
  const holdMs = (60 / score.bpm) * 3 * 1000;
  const timers = new WeakMap<HTMLElement, number>();

  const flash = (el: HTMLElement, label: string, announcement: string) => {
    const prev = el.dataset.label ?? el.textContent ?? '';
    el.dataset.label = prev;
    el.textContent = label;
    if (live) live.textContent = announcement;
    const old = timers.get(el);
    if (old) window.clearTimeout(old);
    timers.set(
      el,
      window.setTimeout(() => {
        el.textContent = prev;
      }, holdMs),
    );
  };

  document.addEventListener('click', (event) => {
    const target = (event.target as Element | null)?.closest<HTMLElement>('[data-copy],[data-copy-text]');
    if (!target) return;
    event.preventDefault();
    const text = target.dataset.copyText ?? INSTALL_CMD;
    void copyText(text).then((ok) => {
      if (ok) {
        flash(target, 'Copied!', `Copied ${text} to clipboard.`);
      } else {
        document.getElementById('install')?.scrollIntoView({ behavior: 'smooth' });
      }
    });
  });
}

wireCopy();

const storyEl = document.querySelector<HTMLElement>('.story')!;
storyEl.addEventListener('focusin', () => {
  if (window.scrollY > 0 && window.scrollY < window.innerHeight * 0.95) {
    window.scrollTo(0, 0);
  }
});

playStory(storyEl, {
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
