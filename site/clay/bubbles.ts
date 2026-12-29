import type * as Clay from 'claymation/kit';
import { Color, Vector3, type Mesh, type Object3D, type PerspectiveCamera } from 'three';
import { middleOf, type BubbleCut } from '../story/bubble';
import type { Reading } from '../story/clock';
import { stepOfPiece } from '../story/cue';
import type { Score } from '../story/score';
import { AFLOAT } from './world';

type Kit = Pick<typeof Clay, 'sd' | 'op' | 'piece'>;
type Options = Pick<BubbleCut, 'way'> & Partial<Pick<BubbleCut, 'reach' | 'curl'>> & {
  /** Width for a height of 1, near that of its words. It is stretched to fit them, so a guess is enough. */
  wide: number;
  color: number;
  /** Colour of the rolled edge and the tail: the one of what speaks, so the eye knows whose words they are. */
  edge: number;
  seed: number;
  material?: Clay.ClayOptions;
};
type Body = { wide: number; x: number; y: number };
/** A bubble and the point of its actor its tail touches, from the actor's feet. */
export type ClayBubble = { body: Object3D; of: string; tip: [number, number, number] };

const THICK = 0.34;
const [CORNER, EDGE] = [0.32, 0.28];
const RIM = 0.16;
const TAIL = { root: 0.32, tip: 0.085 };
/** Kept close enough to catch scene lighting while clearing foreground clay pieces. */
const FRONT = 1.85;
const GROW = [[0, 0.4, 0.3, -12], [0.125, 0.8, 0.72, -7], [0.25, 1.09, 1.16, 4], [0.375, 1.04, 0.92, -2], [0.5, 0.98, 1.04, 1], [0.625, 1, 1, 0]];
const NOD = [[0, 1.05, 0.9, 0], [0.125, 1.02, 0.96, -2], [0.25, 0.97, 1.07, 2], [0.375, 1.01, 0.98, -1], [0.5, 1, 1, 0]];
const GONE = 0.25;

function at(poses: number[][], since: number) {
  const next = poses.findIndex(([beat]) => beat >= since);
  if (next <= 0) return (next ? poses[poses.length - 1] : poses[0]).slice(1);
  const [a, b] = [poses[next - 1], poses[next]];
  const p = (since - a[0]) / (b[0] - a[0]);
  return a.slice(1).map((from, i) => from + (b[i + 1] - from) * p);
}

/** Hand-pressed clay slab contour with organic asymmetric wobble so it never reads as a CSS stadium pill. */
function outside(x: number, y: number, wide: number, seed: number) {
  const wobbleX = 0.045 * Math.sin(y * 3.4 + seed * 1.7) + 0.025 * Math.cos(x * 2.1 - seed);
  const wobbleY = 0.042 * Math.cos(x * 2.7 + seed * 2.3) + 0.022 * Math.sin(y * 4.1 + seed);
  const [across, up] = [Math.abs(x + wobbleX) - wide / 2 + CORNER, Math.abs(y + wobbleY) - 0.5 + CORNER];
  return Math.hypot(Math.max(across, 0), Math.max(up, 0)) + Math.min(Math.max(across, up), 0) - CORNER;
}

function pressed(cx: number, cy: number, wide: number, seed: number): Clay.Shape {
  return (x, y, z) => {
    const outline = outside(x - cx, y - cy, wide, seed) + EDGE;
    const dish = 0.03 * Math.max(0, 1 - ((x - cx) / (wide * 0.5)) ** 2 - ((y - cy) / 0.5) ** 2);
    const deep = Math.abs(z) - (THICK - dish) + EDGE;
    return Math.hypot(Math.max(outline, 0), Math.max(deep, 0)) + Math.min(Math.max(outline, deep), 0) - EDGE;
  };
}

/** Sculpts a hand-pinched clay slab bubble with a thick rolled rim and curved clay coil tail. */
export function sculptBubble({ sd, op, piece }: Kit, { wide, way, reach = 0.55, curl = 0.34, color, edge, seed, material }: Options) {
  const [face, rim] = [new Color(color), new Color(edge)];
  const { x, y: down } = middleOf({ wide, high: 1, way, reach });
  const y = -down;
  const far = Math.hypot(x, y);
  const bend = [(-y / far) * reach * curl, (x / far) * reach * curl];
  const root = (reach + 0.32) / far;
  const tail = sd.coil([[x * root, y * root, 0], [x * root * 0.46 + bend[0], y * root * 0.46 + bend[1], 0.03], [0, 0, 0]], TAIL.root, TAIL.tip);
  const air = 0.24;
  const body = piece(op.blend(0.19, pressed(x, y, wide, seed), tail), [
    Math.min(-0.12, x - wide / 2) - air, Math.min(-0.12, y - 0.5) - air, -THICK - air,
    Math.max(0.12, x + wide / 2) + air, Math.max(0.12, y + 0.5) + air, THICK + air,
  ], 0xffffff, { seed, detail: 28,
    paint: (px, py) => face.clone().lerp(rim, Math.min(1, Math.max(0, (outside(px - x, py - y, wide, seed) + RIM) / 0.11))),
    lumps: 2.0, dents: 5, flats: 6, floor: AFLOAT, material: { hand: 1, grip: 0.42, prints: 0.85, scale: 2.0, ...material } });
  body.userData.bubble = { wide, x, y } satisfies Body;
  return body;
}

/** Hangs each bubble of the world on its actor and fits it to its words, the `.bubble` with the same data-bubble. */
export function createBubbles(root: HTMLElement, score: Score, changed: () => void) {
  const words = [...root.querySelectorAll<HTMLElement>('[data-bubble]')].map((el, i) => ({
    el, i, id: el.dataset.bubble!, step: stepOfPiece(el), cue: el.dataset.cue!, late: Number(el.dataset.late ?? 0),
    wide: el.offsetWidth, high: el.offsetHeight, shown: false,
  }));
  const sizes = new ResizeObserver(() => {
    for (const word of words) [word.wide, word.high] = [word.el.offsetWidth, word.el.offsetHeight];
    changed();
  });
  words.forEach(({ el }) => sizes.observe(el));
  const [spot, look, middle] = [new Vector3(), new Vector3(), new Vector3()];

  function growth(word: (typeof words)[number], clock: Reading) {
    if (word.step !== clock.step()) {
      const left = 1 - (clock.total() + score.lead / score.beat) / GONE;
      return word.shown && left > 0 ? [left, left, 0] : undefined;
    }
    const since = clock.since(word.cue) - word.late + 1e-6;
    word.shown = since >= 0;
    if (!word.shown) return;
    const last = clock.sinceLast(word.cue, word.late) + 1e-6;
    return last < since ? at(NOD, last) : at(GROW, since);
  }

  return {
    pose(bubbles: Record<string, ClayBubble>, actor: (id: string) => Object3D, camera: PerspectiveCamera, canvas: HTMLElement, clock: Reading, give: (id: string) => number) {
      camera.updateMatrixWorld();
      for (const word of words) {
        const bubble = bubbles[word.id];
        if (!bubble) throw new Error(`The clay world builds no bubble "${word.id}"`);
        const grown = growth(word, clock);
        bubble.body.visible = !!grown;
        word.el.style.opacity = grown ? '1' : '0';
        if (!grown) continue;
        const { body, of, tip } = bubble;
        const { wide, x, y } = (body as Mesh).userData.bubble as Body;
        const press = give(of);
        const [across, tall, turn] = [grown[0] * (1 - press / 2), grown[1] * (1 + press), grown[2]];

        spot.copy(actor(of).position).add(look.set(...tip));
        spot.addScaledVector(look.copy(camera.position).sub(spot).normalize(), FRONT);
        const depth = camera.getWorldDirection(look).dot(middle.copy(spot).sub(camera.position));
        const unit = canvas.clientHeight / (2 * Math.tan((camera.fov * Math.PI) / 360) * depth);
        const [fitX, fitY] = [word.wide / unit / wide, word.high / unit];

        body.position.copy(spot);
        body.quaternion.copy(camera.quaternion);
        const tiltSign = word.i % 2 ? 1 : -1;
        body.rotateY(0.11 * tiltSign);
        body.rotateX(-0.08);
        const lean = ((turn + tiltSign * 2.4 + 1.6 * clock.sway(8, word.i * 1.7)) * Math.PI) / 180;
        body.rotateZ(lean);
        body.scale.set(fitX * across, fitY * tall, fitY);
        body.updateMatrixWorld();
        body.localToWorld(middle.set(x, y, THICK)).project(camera);
        const left = ((middle.x + 1) / 2) * canvas.clientWidth;
        const top = ((1 - middle.y) / 2) * canvas.clientHeight;
        word.el.style.transform = `translate(${left.toFixed(2)}px,${top.toFixed(2)}px) translate(-50%,-50%) rotate(${(-lean).toFixed(4)}rad) scale(${across.toFixed(3)},${tall.toFixed(3)})`;
      }
    },
    ownersOf: (bubbles: Record<string, ClayBubble>) => Object.values(bubbles).filter(({ body }) => body.visible),
    late: (step: string, perBeat: number) =>
      words.filter((word) => word.step === step).map(({ cue, late }) => {
        const wanted = score.beatOf(step, cue) + late;
        return { cue, ms: Math.round((Math.ceil(wanted * perBeat - 1e-6) / perBeat - wanted) * score.beat * 1000) };
      }),
    clear: () => sizes.disconnect(),
  };
}
