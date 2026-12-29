import { CONTACT, HOP_HEIGHT, timeMove, type Mark, type Move } from '../story/marks';
import type { Reading } from '../story/clock';
import type { Score } from '../story/score';

/** World units with y up. `turn` leans it and `face` turns it to the side, in degrees. */
export type ClayMark = Mark & { z?: number; face?: number };
/** A list is a route: it starts on the first mark, whatever step the visitor comes from, and takes the others on their cues. */
export type ClayCast = Record<string, Record<string, ClayMark | ClayMark[]>>;
type Place = { x: number; y: number; z: number; turn: number; face: number };
/** `tall` is 1 at rest, less when squashed. The volume stays. */
export type Pose = Place & { tall: number };
type Moving = { from: Place; to: Place; how: Move; cue?: string; late: number; delay: number; duration: number; still: boolean };
type Triple = { x: number; y: number; z: number; set(x: number, y: number, z: number): unknown };
/** What it needs of a three.js object. Its origin is at its feet, and its size is baked in or on a child. */
export type Puppet = { position: Triple; rotation: Triple; scale: Triple };

const mix = (a: number, b: number, p: number) => a + (b - a) * p;
const between = (a: Place, b: Place, p: number): Place => ({
  x: mix(a.x, b.x, p), y: mix(a.y, b.y, p), z: mix(a.z, b.z, p), turn: mix(a.turn, b.turn, p), face: mix(a.face, b.face, p),
});
const inOut = (p: number) => (p < 0.5 ? 2 * p * p : 1 - (2 - 2 * p) ** 2 / 2);
const far = (a: Place, b: Place) => Math.hypot(b.x - a.x, b.y - a.y, b.z - a.z);
const SAME = 1e-3;
const CROUCH = 0.1;
/** Beats each puppet takes to breathe, and to shift its weight. */
export const BREATH = 4;
export const LEAN = 8;
/** Share of the move, height, after the contact: gives way, springs back, settles. */
const SETTLE = [[CONTACT, 0.74], [0.66, 1.1], [0.82, 0.95], [1, 1]];

function settled(p: number) {
  const next = SETTLE.findIndex(([at]) => at >= p);
  if (next <= 0) return next ? 1 : SETTLE[0][1];
  const [[a, from], [b, to]] = [SETTLE[next - 1], SETTLE[next]];
  return mix(from, to, inOut((p - a) / (b - a)));
}

/** Where a move is when a share `p` of it is over. In stop motion it is only ever looked at on a pose. */
export function poseOf(how: Move, from: Place, to: Place, p: number): Pose {
  if (p <= 0) return { ...from, tall: 1 };
  if (p >= 1) return { ...to, tall: 1 };
  const heading = Math.sign(to.x - from.x);
  if (how === 'glide') {
    if (p < 0.14) return { ...from, x: from.x - heading * 0.05 * (p / 0.14), turn: from.turn + heading * 5 * (p / 0.14), tall: 0.95 };
    const over = { ...to, x: to.x + heading * 0.08, turn: to.turn - heading * 5 };
    if (p < 0.72) return { ...between(from, over, inOut((p - 0.14) / 0.58)), tall: 1.03 };
    return { ...between(over, to, inOut((p - 0.72) / 0.28)), tall: 1 };
  }
  if (p >= CONTACT) return { ...to, tall: settled(p) };
  if (how === 'drop') {
    const fallen = (p / CONTACT) ** 2;
    return { ...between(from, to, fallen), tall: 1 + 0.12 * fallen };
  }
  if (p < CROUCH) return { ...from, tall: 1 - 0.22 * Math.sin((p / CROUCH) * Math.PI) };
  const air = (p - CROUCH) / (CONTACT - CROUCH);
  const arc = 4 * air * (1 - air);
  const place = between(from, to, air);
  return { ...place, y: place.y + arc * (0.5 + far(from, to) * HOP_HEIGHT), turn: place.turn - heading * 14 * arc, tall: 1 + 0.12 * Math.abs(1 - 2 * air) };
}

/** Moves the clay that lives through the whole story, by the same marks and on the same cues as actors.ts. */
export function createPuppets(cast: ClayCast, score: Score) {
  const moves = new Map<string, Moving[]>();
  const place = ({ x, y, z = 0, turn = 0, face = 0 }: ClayMark): Place => ({ x, y, z, turn, face });

  function poseAt(id: string, total: number): Pose | undefined {
    const route = moves.get(id);
    if (!route) return;
    const now = score.secondsAt(total);
    const move = route.findLast(({ delay, still }) => still || now >= delay) ?? route[0];
    if (move.still) return { ...move.to, tall: 1 };
    // A hair ahead: rounding must not leave it in the air on the very pose of its contact.
    return poseOf(move.how, move.from, move.to, (now - move.delay) / move.duration + 1e-6);
  }

  return {
    ids: Object.keys(cast),
    /** `total` is where the clock stands in the step being left. */
    send(step: string, { jump, isCalm }: { jump: boolean; isCalm: boolean }, total: number) {
      for (const [id, marks] of Object.entries(cast)) {
        const now = poseAt(id, total);
        const marked = marks[step];
        const leg = (from: Place, to: Place, isStill: boolean, mark?: ClayMark): Moving => ({
          from, to, cue: mark?.on, late: mark?.late ?? 0, ...timeMove(score, step, mark ?? { x: 0, y: 0 }),
          still: isStill || (far(from, to) < SAME && Math.abs(from.turn - to.turn) + Math.abs(from.face - to.face) < SAME),
        });
        if (Array.isArray(marked)) {
          const legs = marked.slice(1).map((mark, i) => leg(place(marked[i]), place(mark), isCalm, mark));
          moves.set(id, isCalm ? legs.slice(-1) : legs);
          continue;
        }
        // Without a mark it stays, but what is still on its way gets there.
        const to = marked ? place(marked) : moves.get(id)?.at(-1)?.to;
        if (to) moves.set(id, [leg(now ?? to, to, jump, marked)]);
      }
    },
    /** Puts a puppet where it is now. `give` is what a finger pressed into it; it breathes on its own. */
    pose(id: string, puppet: Puppet, clock: Reading, give = 0) {
      const now = poseAt(id, clock.total());
      if (!now) return;
      const phase = Object.keys(cast).indexOf(id) * 1.7;
      const tall = Math.max(0.5, now.tall * (1 + 0.014 * clock.sway(BREATH, phase)) + give);
      const wide = 1 / Math.sqrt(tall);
      puppet.position.set(now.x, now.y, now.z);
      puppet.rotation.set(0, (now.face * Math.PI) / 180, ((now.turn + 0.7 * clock.sway(LEAN, phase * 1.9)) * Math.PI) / 180);
      puppet.scale.set(wide, tall, wide);
    },
    /** When each cue is really seen, looking only at the poses the camera shoots: the first one in contact, or, for
     *  what leaves on its cue, the first one that has left. */
    late(step: string, perBeat: number) {
      return [...moves].flatMap(([id, route]) => route.flatMap(({ cue, late, how, from, to, still }) => {
        if (!cue || still) return [];
        let left = false;
        for (let i = 0; i <= score.paceOf(step).loopFrom * perBeat; i++) {
          const now = poseAt(id, i / perBeat)!;
          const seen = how === 'glide' ? far(now, from) > SAME : left && far(now, to) < SAME;
          left ||= far(now, to) > SAME;
          if (seen) return [{ cue, ms: Math.round((i / perBeat - score.beatOf(step, cue) - late) * score.beat * 1000) }];
        }
        return [{ cue, ms: Infinity }];
      }));
    },
    onCue: () => [...moves].flatMap(([id, route]) => route.flatMap(({ cue }) => (cue ? [{ id, cue }] : []))),
  };
}
