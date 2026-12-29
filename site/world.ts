import type { Mesh } from 'three';
import type { LightPreset } from 'claymation/kit';
import { BAY, createComputer } from './cast/computer';
import { createDev, DEV } from './cast/dev';
import { createLeftovers } from './cast/leftovers';
import { createProcess, PROCESS, sculptProcess } from './cast/process';
import { blinks, clamp, groupOf, HAND, mix, ramp, seenFrom, swell, wobble, type Look } from './cast/tools';
import type { ClayMark } from './clay/puppets';
import type { Point } from './clay/soft';
import { AFLOAT, type ClayWorld } from './clay/world';
import type { Reading } from './story/clock';

const HEAT: LightPreset = [0xff8c48, 3.4, [3.6, 2.2, 2.4], 0xf0c2a8, 0x9e4b2a, 1.55, 0xffbe76, 1.5, 1.08];
const OUTAGE: LightPreset = [0xb6c8ff, 2.05, [-2.3, 3.1, 3.4], 0x6b7fb8, 0x3e3554, 1.35, 0xff8c72, 1.55, 1.1];
const REVEAL: LightPreset = [0xffebb0, 3.35, [-2.8, 3.7, 3.1], 0xdcecff, 0xc49a5c, 1.85, 0xffdb7c, 1.65, 1.14];
const NIGHT: LightPreset = [0xffbe68, 2.5, [0.2, 2.9, 3.2], 0xb88b72, 0x6e473b, 1.5, 0xffe09c, 1.7, 1.12];

type Spot = readonly [number, number, number?, number?, number?];
const mark = ([x, y, z = 0, turn = 0, face = 0]: Spot): ClayMark => ({ x, y, z, turn, face });
const hop = (spot: Spot, on: string, beats = 1.35): ClayMark => ({ ...mark(spot), on, how: 'hop', beats });

const STEPS = ['morning', 'spawn', 'bloat', 'crash', 'scan', 'clean', 'agent', 'when', 'install'] as const;
type Step = (typeof STEPS)[number];
const orderOf = (step: string) => STEPS.indexOf(step as Step);
/** Beats since a cue of any step: far below zero in the steps before it, far above in the steps after it. */
const FAR = 99;

const place = (column: number, row: 0 | 1, turn = 0): Spot => [BAY.x + (column - 1.5) * 0.6, row ? BAY.shelf : BAY.floor, BAY.z, turn, 0];

/** The processes, two on each side of the computer. In a tall window there is no room beside it: they line up in front. */
const HOMES: Record<string, { x: number; z: number; face: number; tall: [number, number] }> = {
  ag1: { x: -3.45, z: 0.3, face: 16, tall: [-1.64, 1.75] },
  ag2: { x: -2.5, z: 0.85, face: 10, tall: [-0.95, 2.0] },
  ag3: { x: 2.82, z: 0.6, face: -10, tall: [0.96, 2.0] },
  ag4: { x: 3.62, z: -0.1, face: -16, tall: [1.64, 1.75] },
};
const home = (id: string, turn = 0): Spot => [HOMES[id].x, 0, HOMES[id].z, turn, HOMES[id].face];

/** Each leftover: the process that throws it, the step it lands in, its place on the disk, and the bite that eats it. */
const JUNK: Record<string, { by: string; step: Step; at: Spot; bite: string }> = {
  mods: { by: 'ag1', step: 'spawn', at: place(1, 0, -2), bite: 'w1' },
  targ: { by: 'ag2', step: 'bloat', at: place(2, 0, 3), bite: 'w2' },
  xcode: { by: 'ag3', step: 'bloat', at: place(3, 0, -3), bite: 'w3' },
  pods: { by: 'ag3', step: 'bloat', at: place(1, 1, 4), bite: 'w5' },
  grad: { by: 'ag4', step: 'bloat', at: place(3, 1, -4), bite: 'w4' },
  sim: { by: 'ag4', step: 'bloat', at: place(2, 1, 2), bite: 'w6' },
};
const PILE = Object.keys(JUNK);
/** The disk fills up again while nobody looks: all of it at once, one after the other. Beats after the start of `agent`, and after `error`, on the poses the camera shoots. */
const REFILL = { agent: { from: 0.75, gap: 0.125 }, when: { from: -1.25, gap: 0.25 } };
const refillOf = (step: keyof typeof REFILL, id: string) => REFILL[step].from + PILE.indexOf(id) * REFILL[step].gap;
/** Beats between two slaps, when `dev` marks what it is going to eat. */
const SLAP = 0.25;
const NO_ROOM: Spot = [0.62, 0, 1.0, -4, 0];
const thrown = (by: string): Spot => [HOMES[by].x, 0.75, HOMES[by].z, 0, 0];
/** Where a leftover is when `dev` swallows it, from the feet of `dev`. */
const MOUTH: Point = [-0.12, 0.52, 0.45];

/** Where the cursor waits, on the screen, and where `dev` stands when it is out. */
const CURSOR: Spot = [1.5, 1.74, 0.12];
const OUT: Spot = [1.95, 0, 1.3, 0, -12];

/** Fills in the steps where an actor just stays where it was. */
function everyStep(marks: Partial<Record<Step, ClayMark>>) {
  let last = Object.values(marks)[0]!;
  return Object.fromEntries(STEPS.map((step) => {
    const own = marks[step];
    if (own) last = own;
    const { x, y, z, turn, face } = last;
    return [step, own ?? { x, y, z, turn, face }];
  }));
}
const agentMarks = (id: string, side: number) => ({
  ...everyStep({
    morning: mark([side * 6.2, 0, HOMES[id].z]),
    spawn: hop(home(id), id, 1.7),
    bloat: mark(home(id)),
  }),
  clean: [mark(home(id)), hop(home(id, side * 2), 'kept')],
  agent: [mark(home(id, side * 2)), hop(home(id), 'pass')],
});

export const WORLD: ClayWorld = {
  meta: { set: { size: 9.6, shadowSize: 6.5 }, lens: { focus: 0.5, band: 0.5, blur: 1.2, vignette: 0.12 } },
  light: { morning: 'morning', spawn: 'studio', bloat: HEAT, crash: OUTAGE, scan: REVEAL, clean: 'studio', agent: REVEAL, when: 'studio', install: NIGHT },
  cast: {
    computer: everyStep({ morning: mark([0, 0, 0]) }),
    keyboard: everyStep({ morning: mark([0.1, 0, 1.55]) }),
    ag1: agentMarks('ag1', -1),
    ag2: agentMarks('ag2', -1),
    ag3: agentMarks('ag3', 1),
    ag4: agentMarks('ag4', 1),
    old: everyStep({ morning: mark(place(2, 0, -3)) }),
    ...Object.fromEntries(Object.entries(JUNK).map(([id, { by, step, at }]) => [id, {
      ...everyStep({ morning: mark(thrown(by)), [step]: hop(at, id, 1.6) }),
      agent: [mark(thrown(by)), { ...hop(at, '', 1.4), late: refillOf('agent', id) }],
      when: [mark(thrown(by)), { ...hop(at, 'error', 1.4), late: refillOf('when', id) }],
    }])),
    dirty: everyStep({ morning: mark(place(0, 0)), clean: hop(place(0, 0), 'kept', 1) }),
    err: everyStep({ morning: mark(thrown('ag2')), crash: hop(NO_ROOM, 'err', 1.7) }),
    again: everyStep({ morning: mark(thrown('ag1')), agent: hop(NO_ROOM, 'fail', 1.7) }),
    dev: {
      ...everyStep({ morning: mark(CURSOR) }),
      morning: [mark(CURSOR), hop(OUT, 'out', 1.9), hop(CURSOR, 'back', 1.9)],
      scan: [mark(CURSOR), hop(OUT, 'out', 1.9)],
      clean: [mark(OUT), hop(CURSOR, 'back', 1.9)],
      agent: [mark(CURSOR), hop(OUT, 'hook', 1.9), hop(CURSOR, 'back', 1.9)],
      install: [mark(CURSOR), hop(OUT, 'out', 1.9)],
    },
  },

  build(ctx) {
    const { THREE, kit, scene, camera, aspect } = ctx;
    const { sd, op, piece } = kit;
    let isTall = false;
    /** How much nearer the processes stand when a long phone leaves room under the computer. */
    let nearer = 0;
    const fit = (a: number) => {
      isTall = a < 1;
      nearer = 0.8 * clamp((0.56 - a) / 0.09);
      kit.frame(camera, a, {
        target: [0, 1.6, 0], dir: [0, 0.26, 1], width: 8.7, height: 5, fov: 28,
        tallTarget: [0, 1.35, 0], tallDir: [0, 0.42, 1], tallWidth: 5, tallHeight: 9.7, tallFov: 30,
      });
    };
    fit(aspect);

    const bench = piece(
      op.blend(0.08, sd.box(0, -0.32, 0.95, 4.3, 0.32, 2.15, 0.2), sd.box(0, -0.06, 3, 4.22, 0.08, 0.1, 0.05)),
      [-4.5, -0.72, -1.4, 4.5, 0.12, 3.3], 0xd9b082,
      { seed: 2, detail: 13, lumps: 0.52, flats: 14, floor: AFLOAT, material: { scale: 2.3, wax: 0.35 } },
    );
    bench.position.y = 0.01;
    const computer = createComputer(ctx);
    const figures = sculptProcess(ctx);
    const agents = [0xe56b55, 0x4f93c2, 0xe07aa8, 0x8e6db8].map((color, i) => ({ id: `ag${i + 1}`, side: i < 2 ? -1 : 1, ...createProcess(ctx, figures, color, i) }));
    const lumps = createLeftovers(ctx);
    const dev = createDev(ctx);

    // Uncommitted work: a folder with a sprout. Nobody ever eats it, and in the end it flowers
    const folder = piece(
      op.union(sd.box(0, 0.16, 0, 0.25, 0.15, 0.17, 0.04), sd.box(-0.1, 0.31, -0.03, 0.11, 0.05, 0.07, 0.02)),
      [-0.32, 0, -0.24, 0.32, 0.42, 0.24], 0xe6a94e, { seed: 38, detail: 60, material: HAND },
    );
    const sprout = piece(
      op.blend(0.03, sd.capsule([0, 0, 0], [0, 0.22, 0], 0.028), sd.ellipsoid(0.09, 0.22, 0, 0.09, 0.045, 0.055), sd.ellipsoid(-0.08, 0.17, 0, 0.075, 0.04, 0.05)),
      [-0.2, -0.04, -0.1, 0.22, 0.32, 0.1], 0x46ad68, { seed: 39, detail: 74, floor: AFLOAT },
    );
    const flower = piece(
      op.blend(0.02, ...Array.from({ length: 5 }, (_, i) => sd.ellipsoid(Math.cos(i * 1.257) * 0.075, Math.sin(i * 1.257) * 0.075, 0, 0.058, 0.058, 0.03))),
      [-0.18, -0.18, -0.06, 0.18, 0.18, 0.06], 0xff8fb2, { seed: 41, detail: 80, floor: AFLOAT },
    );
    const heart = piece(sd.sphere(0, 0, 0.03, 0.045), [-0.07, -0.07, -0.04, 0.07, 0.07, 0.1], 0xffd84d, { seed: 44, detail: 80, floor: AFLOAT });
    flower.add(heart);
    flower.position.set(0, 0.27, 0.03);
    const plant = groupOf(ctx, sprout, flower);
    plant.position.set(0.06, 0.2, 0.19);
    // What is kept gets a shield, before dev opens its mouth
    const shield = groupOf(ctx,
      piece(op.blend(0.06, sd.box(0, 0.05, 0, 0.13, 0.09, 0.03, 0.03), sd.ellipsoid(0, -0.04, 0, 0.115, 0.15, 0.04)), [-0.19, -0.24, -0.08, 0.19, 0.2, 0.08], 0x2fa866, { seed: 53, detail: 80, floor: AFLOAT }),
      piece(sd.coil([[-0.07, 0, 0.055], [-0.02, -0.055, 0.06], [0.08, 0.07, 0.055]], 0.024), [-0.12, -0.1, 0, 0.13, 0.12, 0.1], 0xfff6dc, { seed: 47, detail: 80, floor: AFLOAT, lumps: 0.2 }),
    );
    const work = groupOf(ctx, folder, plant, shield);

    const sweat = piece(sd.drop(0, 0, 0, 0.09, 0.025, 0.2), [-0.14, -0.12, -0.14, 0.14, 0.26, 0.14], 0x8fe0ff, { seed: 51, detail: 80, floor: AFLOAT, material: { shine: 0.95 } });
    sweat.castShadow = false;
    const glow = new THREE.PointLight(0x9fd0ff, 0, 5, 1.5);
    glow.position.set(0, 2.1, 1.5);

    const many = (color: number, seed: number, count: number) => {
      const crumb = piece(sd.ellipsoid(0, 0, 0, 0.06, 0.085, 0.05), [-0.09, -0.12, -0.08, 0.09, 0.12, 0.08], color, { seed, detail: 70, floor: AFLOAT });
      return Array.from({ length: count }, (_, i) => {
        const copy = i ? crumb.clone() : crumb;
        copy.castShadow = false;
        scene.add(copy);
        return copy;
      });
    };
    const [redCrumbs, goldCrumbs, mintCrumbs, stars] = [many(0xe34c3b, 48, 10), many(0xffe17d, 49, 12), many(0x6ee0a4, 52, 14), many(0xfff0c2, 50, 12)];
    stars.forEach((star, i) => star.position.set(((i * 3.83) % 13) - 6.4, 2.6 + ((i * 1.61) % 2.9), -4.8));
    (stars[0].material as { emissive?: { set(c: number): void } }).emissive?.set(0xa38e56);
    /** Throws crumbs out of a point, `since` beats after the hit. */
    const burst = (crumbs: Mesh[], since: number, [x, y, z]: Point, far: number, half = false) =>
      crumbs.forEach((crumb, i) => {
        crumb.visible = since >= 0 && since < 1.4;
        if (!crumb.visible) return;
        const angle = ((i + (half ? 0.5 : 0)) / crumbs.length) * Math.PI * (half ? 1 : 2);
        const out = 0.2 + far * (1 - (1 - Math.min(1, since)) ** 2) * (0.75 + 0.25 * (i % 2));
        crumb.position.set(x + Math.cos(angle) * out, y + Math.sin(angle) * out - since * since * 0.35, z);
        crumb.rotation.z = angle - Math.PI / 2 + since * 3;
        crumb.scale.setScalar(Math.max(0.05, Math.min(0.5 + since * 4, 1.25 - since * 0.8)));
      });

    const actors = {
      computer: computer.body, keyboard: computer.keyboard, dirty: work, dev: dev.body,
      ...Object.fromEntries(agents.map(({ id, body }) => [id, body])),
      ...Object.fromEntries(Object.entries(lumps).map(([id, { body }]) => [id, body])),
    };
    Object.values(actors).forEach((body, i) => {
      body.userData.note = i % 7;
      scene.add(body);
    });
    scene.add(bench, computer.monitor, sweat, glow);
    const mouth = new THREE.Vector3();

    return {
      actors,
      panel: computer.panel,
      resize: fit,
      play(story: Reading) {
        const step = story.step() as Step;
        const now = story.total();
        const ago = (of: Step, cue: string) => (of === step ? story.since(cue) : orderOf(step) > orderOf(of) ? FAR : -FAR);
        const reached = (of: Step) => orderOf(step) >= orderOf(of);

        // A tall window has no room beside the computer: who works, and what they throw, stands in front of it
        const forward = (id: string, share: number): [number, number] => {
          const { x, z, tall } = HOMES[id];
          return isTall ? [(tall[0] - x) * share, (tall[1] + nearer - z) * share] : [0, 0];
        };
        computer.keyboard.visible = !isTall;

        // dev: the cursor leaps off the screen, turns into a creature, eats, and goes back in
        const trip: Partial<Record<Step, [string, string?]>> = { morning: ['out', 'back'], scan: ['out'], agent: ['hook', 'back'], install: ['out'] };
        const [leaves, returns] = step === 'clean' ? [undefined, 'back'] : (trip[step] ?? []);
        const sinceOut = leaves ? story.since(leaves) : step === 'clean' ? FAR : -FAR;
        const sinceBack = returns ? story.since(returns) : -FAR;
        const bites: [number, number][] =
          step === 'morning' ? [[story.since('bite'), 1]]
          : step === 'clean' ? ['w1', 'w2', 'w3', 'w4', 'w5', 'w6'].map((cue) => [story.since(cue), 1])
          : step === 'agent' || step === 'when' ? PILE.map((_, i): [number, number] => [story.since(step === 'agent' ? 'free' : 'eat') - i * 0.125, 1])
          : [];
        const wakes = step === 'when' ? [swell(story.since('you'), -0.25, 0.25, 1.9), swell(story.since('open'), -0.25, 0.25, 1.9), ramp(story.since('error'), -0.25, 0.25) - ramp(story.since('eat'), 1.6, 2.6)] : [0];
        const awake = Math.max(...wakes);
        const isOut = sinceOut > -0.95 && sinceBack < 0;
        const home = clamp(1 - dev.body.position.y / CURSOR[1]);
        if (isTall) {
          dev.body.position.x -= OUT[0] * home;
          dev.body.position.z += (1.35 + nearer) * home;
          // Seen from higher up, the frame of the screen would hide its feet
          dev.body.position.y += 0.2 * (1 - home);
        }
        const size = mix(step === 'when' ? 1 : 0.8, isTall ? 0.95 : 1.22, home);
        // The two leaves of the same tale: `returning` turns the creature back into a cursor on its way up
        const returning = ramp(sinceBack, -0.95, -0.3);
        let shape = mix(ramp(sinceOut, -0.7, -0.25) + ramp(sinceOut, 0, 0.45), DEV.cursor, returning);
        const gape = Math.max(
          0,
          ...bites.map(([since]) => swell(since, -0.75, -0.3, 0.12)),
          step === 'scan' ? ramp(story.since('stamp'), -0.5, 0) * (0.8 + 0.2 * story.sway(1)) : 0,
          step === 'clean' ? swell(story.since('burp'), -0.3, 0, 1.2) : 0,
          step === 'agent' ? swell(story.since('free'), -1.6, -1.2, 0.9) : step === 'when' ? swell(story.since('eat'), -0.8, -0.4, 0.9) : 0,
        );
        shape += gape * clamp(shape - 1);
        if (step === 'when') shape = awake * (2 + gape);
        else if (!isOut) shape = 0;
        const eaten = bites.filter(([since]) => since >= 0).length / Math.max(1, bites.length);
        const slimmed = step === 'clean' ? ramp(story.since('burp'), 0, 0.8) : step === 'agent' ? ramp(story.since('free'), 1.4, 2.4) : step === 'when' ? ramp(story.since('eat'), 1.1, 2) : step === 'morning' ? ramp(story.since('bite'), 0.8, 1.8) : 0;
        const fat = eaten * (step === 'morning' ? 0.45 : 1) * (1 - slimmed) + 0.3 * Math.max(0, ...bites.map(([since]) => (since >= 0 ? wobble(since, 0.5, 1) : 0)));
        const boss = step === 'scan' ? 0.12 * wobble(story.since('stamp'), 0.5) + 0.1 * ramp(story.since('stamp'), -1.2, -0.4) * -1 + 0.14 * ramp(story.since('stamp'), -0.2, 0.1) : 0;
        const waving = (step === 'install' && sinceOut > 0.8 && story.since('sigh') < -0.8) || (step === 'morning' && sinceOut > 0.4 && story.since('bite') < -0.8);
        const patting = step === 'clean' && story.since('kept') > -1 && story.since('kept') < 1.6;
        const beat = Math.abs(story.sway(2));
        const idleHands: [Point, Point] = [[-0.62, 0.3 + 0.06 * beat, 0.16], [0.62, 0.3 + 0.06 * beat, 0.16]];
        // It slaps a mark on each thing it will eat, spares the folder, and hugs the computer good night
        const touching = (spot: Point) => seenFrom({ position: dev.body.position, rotation: dev.body.rotation, scale: { x: size } }, spot);
        const onTop = ([x, y, z = 0]: Spot): Point => [x + 0.05, y + 0.36, z + 0.34];
        const slaps = step === 'scan' ? story.since('lift') / SLAP + 1 : -1;
        const slapping = slaps >= 0 && slaps < PILE.length + 1;
        const sparing = step === 'scan' && story.since('safe') > -0.4 && story.since('safe') < 0.7;
        const hugging = step === 'install' ? ramp(story.since('sigh'), -0.8, -0.1) : 0;
        const slap = (): Point => {
          const [x, y, z] = onTop(JUNK[PILE[Math.min(PILE.length - 1, Math.floor(slaps))]].at);
          return touching([x, y, z + 0.45 * (1 - (slaps % 1))]);
        };
        const hands: [Point, Point] =
          slapping ? [slap(), idleHands[1]]
          : sparing || patting ? [touching([place(0, 0)[0], 0.62 + 0.1 * story.sway(0.5), BAY.z + 0.3]), idleHands[1]]
          : hugging ? [[mix(-0.62, -0.98, hugging), mix(0.3, 0.72, hugging), mix(0.16, -0.1, hugging)], [mix(0.62, 0.2, hugging), mix(0.3, 0.42, hugging), mix(0.16, 0.5, hugging)]] :
          gape > 0.3 ? [[-0.72, 0.85, 0.3], [0.72, 0.85, 0.3]]
          : waving ? [[-0.72 + 0.12 * story.sway(1), 1.05, 0.2], idleHands[1]]
          : idleHands;
        // While it is not out, it is the cursor of the terminal, and sleeps there
        const isIn = !isOut && (step === 'morning' || step === 'scan' ? step === 'morning' || story.since('cmd') >= 0 : reached('clean'));
        const stirred = step === 'morning' ? swell(story.since('type'), -0.1, 0.2, 1) : step === 'agent' ? swell(story.since('fail'), 0, 0.3, 1.2) : 0;
        dev.body.visible = isOut || isIn;
        dev.pose({
          shape,
          fat,
          tall: 1 + boss + 0.3 * stirred + (isIn && step !== 'when' ? 0.07 * story.sway(4) : 0) + 0.05 * beat * clamp(shape - 1) + 0.16 * wobble(sinceOut, 0.6) + (step === 'when' ? 0.07 * story.sway(4) + 0.12 * wobble(Math.min(...['you', 'open', 'error'].map(story.since).filter((since) => since >= 0), FAR), 0.5) : 0),
          lean: 0.05 * story.sway(4, 1) * clamp(shape - 1) + 0.16 * hugging + (slapping || sparing ? 0.1 : 0),
          look: step === 'scan' && story.since('lift') > -0.8 && story.since('stamp') < -0.6 ? [-1.2 + 0.5 * story.sway(1), 0.1] : patting ? [-1.3, 0] : gape > 0.2 ? [-0.8, 0.3] : [-0.2 + 0.4 * story.sway(8), 0],
          asleep: isIn ? awake < 0.4 && stirred < 0.3 : step === 'install' && story.since('sigh') > 0.9 ? true : gape < 0.1 && blinks(now, 5),
          hands,
        });
        dev.body.scale.multiplyScalar(size);
        mouth.set(...MOUTH).multiplyScalar(size).add(dev.body.position);

        // What the processes leave on the disk: thrown as a ball, it takes its shape as it lands, and is sucked out as taffy
        const swallowed = (id: string, junk?: (typeof JUNK)[string]) =>
          id === 'old' ? ago('morning', 'bite')
          : !junk ? -FAR
          : step === 'when' ? story.since('eat') - PILE.indexOf(id) * 0.125
          : reached('when') ? FAR
          : step === 'agent' ? story.since('free') - PILE.indexOf(id) * 0.125
          : step === 'clean' ? story.since(junk.bite)
          : -FAR;
        const scared = step === 'scan' ? ramp(story.since('out'), 0, 1) + 1.4 * ramp(story.since('stamp'), -0.6, 0) : step === 'clean' ? 1.6 : step === 'agent' ? 1.6 * ramp(story.since('hook'), 0, 1) : 0;
        for (const [id, lump] of Object.entries(lumps)) {
          const junk = JUNK[id];
          const { body } = lump;
          const crash = id === 'err' ? 'crash' : 'agent';
          const [enters, cue] = junk ? [junk.step, id] : [crash, id === 'err' ? 'err' : 'fail'] as [Step, string];
          const by = junk?.by ?? (id === 'err' ? 'ag2' : 'ag1');
          const since = id === 'old' ? FAR : junk && step === 'agent' ? now - refillOf(step, id) : junk && step === 'when' ? story.since('error') - refillOf(step, id) : ago(enters, cue);
          const slot = junk?.at ?? NO_ROOM;
          if (isTall && id !== 'old') {
            const share = clamp((body.position.x - slot[0]) / (HOMES[by].x - slot[0]));
            const [x, z] = forward(by, share);
            body.position.x += x - (junk ? 0 : NO_ROOM[0] * (1 - share));
            body.position.z += z;
          }
          // The finished build stands in the place of `targ`
          let grown = since < -0.8 || (step === 'when' && id === 'targ') ? 0 : 1;
          let tall = 1 + 0.035 * story.sway(3 + (PILE.indexOf(id) % 3), PILE.indexOf(id) * 1.7);
          let lean = 0;
          let shape = ramp(since, -0.15, 0.35);
          if ((step === 'agent' || step === 'when') && junk) {
            // The finished build stands in the place of one of them
            const refilled = step === 'agent' ? now - 0.1 - PILE.indexOf(id) * 0.11 : id === 'targ' ? -1 : story.since('error') + 1.2 - PILE.indexOf(id) * 0.2;
            grown = ramp(refilled, 0, 0.25);
            tall += 0.35 * wobble(refilled, 0.5, 1);
          }
          const slapped = step === 'scan' && junk ? story.since('lift') - PILE.indexOf(id) * SLAP : -1;
          if (slapped >= 0) tall += 0.4 * wobble(slapped + 0.27, 0.5, 1);
          if (since >= 0 && since < 2) tall += 0.2 * wobble(since, 0.5);
          if (junk && scared) {
            body.position.x += 0.016 * scared * story.sway(0.25, id.length * 0.31);
            tall -= 0.06 * scared;
            lean += 0.05 * scared * story.sway(0.25, id.length * 0.17);
          }

          if (id === 'err' || id === 'again') {
            // The build that does not fit: it runs into the full disk, is thrown back, and falls over
            if (id === 'err' && step === 'crash') {
              const again = story.since('retry');
              const run = again < 0 ? ramp(again, -0.9, 0) ** 2 : Math.exp(-5 * again);
              body.position.z -= 0.42 * run;
              body.position.y += 0.4 * swell(again, -0.8, -0.4, 0) + 0.55 * swell(again, 0, 0.35, 0.8);
              tall -= 0.35 * (again >= 0 ? Math.exp(-6 * again) : 0) + 0.12 * swell(again, -1.3, -1, -0.8);
              lean += 1.45 * ramp(again, 0.2, 0.8) + 0.12 * wobble(again - 0.8, 0.5);
              if (again > 0.2) body.position.y += 0.16 * ramp(again, 0.3, 0.8);
            }
            if (id === 'err' && (step === 'scan' || step === 'clean')) {
              lean = 1.45 * (step === 'clean' ? 1 - ramp(story.since('kept'), -0.3, 0.3) : 1);
              body.position.y += 0.16 * (lean / 1.45);
            }
            // dev pushes it aside where there is no room for both
            if (isTall && step === (id === 'again' ? 'agent' : step === 'clean' ? 'clean' : 'scan')) body.position.x -= 0.6 * ramp(sinceOut, -0.2, 0.2);
            if (reached(id === 'err' ? 'clean' : 'agent')) {
              // With room again it turns green and jumps into the disk: the build is done
              const pass = id === 'err' ? ago('clean', 'kept') : ago('agent', 'pass');
              const into = ramp(pass, -0.8, 0);
              const [x, y, z = 0] = place(2, 0);
              body.position.set(mix(body.position.x, x, into), mix(body.position.y, y, into) + 0.75 * swell(pass, -0.8, -0.4, 0), mix(body.position.z, z, into));
              tall += 0.25 * wobble(pass, 0.5);
              grown *= mix(1, 0.86, into);
              // What it built is the leftover of tomorrow
              if (id === 'err' && reached('agent')) grown *= step === 'agent' ? 1 - ramp(now - refillOf(step, 'targ'), -0.3, 0) : 0;
              lump.clay.color.setHex(0xc93b3b).lerp(new THREE.Color(0x4fbf7b), into);
            }
          }

          // It breathes in, and all that is marked is drawn to its mouth
          const drawn = junk && step === 'scan' ? ramp(story.since('stamp'), 0, 0.8) * (0.7 + 0.3 * story.sway(1, PILE.indexOf(id) * 0.4)) : 0;
          tall += 0.32 * drawn;
          lean -= 0.42 * drawn;
          body.position.x += 0.1 * drawn * clamp(mouth.x - body.position.x);
          body.position.z += 0.16 * drawn;

          const gone = swallowed(id, junk);
          const pull = ramp(gone, -0.7, 0);
          if (pull > 0) {
            const [x, y, z] = [body.position.x, body.position.y, body.position.z];
            body.position.set(mix(x, mouth.x, pull), mix(y, mouth.y, pull) + 0.22 * Math.sin(pull * Math.PI), mix(z, mouth.z + 0.1, Math.sqrt(pull)) + 0.75 * Math.sin(pull * Math.PI));
            tall = 1 + 0.9 * Math.sin(pull * Math.PI);
            lean = (mouth.x > x ? -1 : 1) * 1.2 * Math.sin(pull * Math.PI);
            shape = 1 - ramp(pull, 0.4, 0.9);
            grown *= gone >= 0 ? 0 : 1 - 0.5 * pull;
          }
          const listed = (cue: string, gap: number) => kit.ease.back(clamp((story.since(cue) - PILE.indexOf(id) * gap) / 0.35));
          const crossed = !junk || gone > -0.7 ? 0 : step === 'scan' ? listed('lift', SLAP) : step === 'clean' ? 1 : step === 'agent' ? listed('fix', 0.1) : 0;
          lump.pose({ shape, size: grown, tall, lean, cross: crossed });
          body.visible &&= reached(id === 'old' ? 'morning' : enters);
        }

        // The folder holds its breath while its neighbours go, and flowers when it is over
        const kept = ago('clean', 'kept');
        const bloom = kit.ease.back(clamp(kept / 0.9));
        kit.squash(folder, 1 - 0.1 * (step === 'clean' && kept < 0 ? 1 : 0) + 0.18 * wobble(kept, 0.6) + 0.02 * story.sway(4));
        plant.scale.setScalar(0.85 + (isTall ? 0.5 : 0.6) * bloom - 0.25 * (step === 'clean' && kept < 0 ? 1 : 0));
        plant.rotation.z = 0.12 * story.sway(4, 2) + 0.3 * wobble(kept, 0.8);
        flower.visible = kept > 0.1;
        flower.scale.setScalar(Math.max(0.05, kit.ease.back(clamp((kept - 0.1) / 0.8))));

        const guarded = step === 'scan' ? story.since('safe') : step === 'agent' ? story.since('fix') : step === 'clean' ? FAR : -FAR;
        const guard = kit.ease.back(clamp((guarded + 0.4) / 0.4)) * (step === 'scan' ? 1 : 1 - ramp(sinceBack, -1.4, -0.9));
        shield.visible = guard > 0.02;
        shield.position.set(-0.04, 0.17 + 0.5 * (1 - ramp(guarded, -0.4, 0)), 0.27);
        shield.scale.setScalar(Math.max(0.05, guard * (1.15 + 0.25 * wobble(guarded, 0.5) + 0.12 * Math.max(0, ...bites.map(([since]) => (since >= 0 ? wobble(since, 0.5, 0.6) : 0))))));

        // The computer: it swallows, swells, gags, shrinks. Its screen nods like a head
        const inside = step === 'bloat' ? ['targ', 'xcode', 'pods', 'grad', 'sim'].map(story.since) : step === 'spawn' ? [story.since('mods')] : [];
        const landed = inside.filter((since) => since >= 0);
        const meals = bites.filter(([since]) => since >= -0.6).length;
        const stuffed =
          step === 'morning' ? 0.12 * (1 - ramp(story.since('bite'), -0.6, 0))
          : step === 'spawn' ? 0.14 * ramp(story.since('mods'), 0, 0.3)
          : step === 'bloat' ? 0.14 + 0.13 * landed.length + 0.25 * ramp(story.since('squash'), 0, 0.3) + 0.35 * swell(story.since('groan'), -0.5, 0, 0.9)
          : step === 'crash' || step === 'scan' ? 1
          : step === 'clean' ? 1 - meals / 6
          : step === 'agent' ? ramp(now, 0.1, 0.9) - ramp(story.since('free'), -0.5, 0.75)
          : step === 'when' ? ramp(story.since('error'), -1.2, -0.1) - ramp(story.since('eat'), -0.3, 0.75)
          : 0;
        const knock = (since: number, force: number) => force * wobble(since, 0.55);
        const latest = landed.length ? Math.min(...landed) : -1;
        const swayed =
          (latest >= 0 ? knock(latest, 0.08) : 0) +
          (step === 'bloat' ? knock(story.since('groan'), 0.22) : 0) +
          (step === 'crash' ? knock(story.since('err'), 0.1) + knock(story.since('retry'), 0.2) : 0) +
          (step === 'agent' ? knock(story.since('fail'), 0.16) + knock(story.since('pass'), 0.1) : 0) +
          (step === 'clean' ? knock(story.since('kept'), 0.1) + knock(story.since('burp') - 0.1, 0.2) : 0) +
          (step === 'when' ? knock(story.since('error'), 0.12) : 0);
        // A disk this full hiccups, and nobody can stop it
        const queasy = step === 'crash' || (step === 'bloat' && story.since('groan') > 1) || (step === 'scan' && story.since('out') < -0.5);
        const hic = queasy ? swell(now % 2, 0.9, 1.05, 1.6) : 0;
        const gulped = latest >= 0 && latest < 1.1 ? { at: mix(1.25, 0.2, latest / 1.1), size: 0.9 * Math.sin(clamp(latest / 1.1) * Math.PI) } : { at: 0, size: 0 };
        const stuck = step === 'crash' || (step === 'scan') || (step === 'clean' && story.since('w3') < 0);
        const failing = step === 'agent' && story.since('fail') >= 0 && story.since('free') < 0;
        const strained = (step === 'bloat' && landed.length > 1) || step === 'crash' || step === 'scan' || (step === 'clean' && story.since('w3') < 0) || (failing && story.since('hook') < 0) || (step === 'when' && story.since('error') > -0.5 && story.since('eat') < 0);
        const happy = step === 'clean' ? ramp(story.since('kept'), -0.2, 0.4) : step === 'agent' ? ramp(story.since('pass'), -0.2, 0.4) : 0;
        const drooped = step === 'crash' ? ramp(story.since('melt'), 0, 1) : step === 'scan' ? 1 - ramp(story.since('out'), -0.9, -0.4) : 0;
        const woke = step === 'morning' ? wobble(story.since('boot'), 1, 2) * 0.12 : 0;
        const pushedOut = Math.max(sinceOut > -1 && sinceOut < 0.6 ? wobble(sinceOut + 0.85, 0.7, 1) : 0, sinceBack >= 0 ? -wobble(sinceBack, 0.7, 1) : 0);
        const typed = ({ morning: ['type'], scan: ['cmd', 'stamp'], agent: ['run', 'fix'], when: ['you'], install: ['paste'] } as Partial<Record<Step, string[]>>)[step]?.map(story.since).filter((since) => since >= 0 && since < 1.5) ?? [];
        const flash = step === 'when' ? swell(story.since('error'), -0.1, 0.1, 1.4) : 0;
        const [devX, devY] = [clamp((dev.body.position.x + 2) / 4), clamp(dev.body.position.y / 2)];
        computer.pose({
          full: stuffed + 0.03 * story.sway(4) + 0.22 * hic,
          tall: 1 + woke + 0.012 * story.sway(4, 1) - 0.05 * (step === 'bloat' ? ramp(story.since('squash'), 0, 0.2) : 0) - 0.06 * drooped + 0.05 * happy * Math.abs(story.sway(2)) - 0.12 * (latest >= 0 ? Math.exp(-5 * latest) : 0),
          sway: swayed + 0.05 * happy * story.sway(4) + 0.012 * story.sway(8),
          gulp: gulped,
          look: dev.body.visible ? [devX * 1.3, devY * 0.8 - 0.3] : latest >= 0 ? [0.9, 0.1] : [0.5 * story.sway(8, 1), 0],
          mood: strained ? 'strained' : (step === 'morning' && story.since('boot') < 0) || (step === 'install' && story.since('sigh') >= 0.3) ? 'asleep' : 'happy',
          blinking: blinks(now, 1),
          head: {
            roll: 0.006 * story.sway(8) - 0.05 * drooped + 0.35 * swayed + 0.025 * happy * story.sway(4) + 0.03 * pushedOut,
            lift: 0.018 * story.sway(4, 0.7) + 0.07 * hic - 0.05 * drooped + 0.08 * happy * Math.abs(story.sway(2)) + (typed.length ? 0.05 * Math.abs(wobble(typed[0], 0.5)) : 0),
            push: 0.14 * pushedOut,
          },
          lights: step === 'morning' ? (story.since('boot') >= 0 ? 1 : 0) : clamp(stuffed) * 7 + 1,
          flash,
          keys: (i) => (typed.length ? Math.max(0, Math.sin((typed[0] * 5 + ((i * 7) % 10) / 1.6) * Math.PI)) ** 4 : 0),
        });
        if (step === 'bloat') burst(redCrumbs, story.since('groan'), [BAY.x, 0.72, 0.75], 1.4);
        else burst(redCrumbs, step === 'crash' ? story.since('retry') : step === 'agent' ? story.since('fail') : -1, [isTall ? 0 : NO_ROOM[0], 0.5, 0.95], 0.8);

        // The processes: a ball rolls in and becomes a gear; the gear works, winds up and throws; stuck, it melts
        agents.forEach(({ id, side, body, pose }, i) => {
          const [x, z] = forward(id, 1);
          if (reached('spawn')) {
            body.position.x += x;
            body.position.z += z;
          }
          const arrived = ago('spawn', id);
          const revived = step === 'clean' ? story.since('kept') - i * 0.125 : step === 'agent' ? story.since('free') - 0.5 : FAR;
          const melted =
            // One tries to get up again, and cannot
            step === 'crash' ? ramp(story.since('melt') - i * 0.25, 0, 1.1) - (i === 2 ? 0.55 * swell(story.since('sweat'), 0.5, 1.1, 1.6) : 0)
            : step === 'scan' ? 1
            : step === 'clean' ? 1 - ramp(revived, -0.7, 0)
            : step === 'agent' ? (i ? 0.35 : 0.85) * ramp(story.since('fail') - 0.3 - i * 0.2, 0, 1) * (1 - ramp(revived, 0, 0.6))
            : 0;
          const throws = Object.entries(JUNK).filter(([, junk]) => junk.by === id && (junk.step === step || step === 'agent' || step === 'when'))
            .map(([lump]) => (step === 'agent' ? now - refillOf(step, lump) : step === 'when' ? story.since('error') - refillOf(step, lump) : story.since(lump)));
          if (step === 'crash' && i === 1) throws.push(story.since('err'));
          if (step === 'agent' && i === 0) throws.push(story.since('fail'));
          const windup = Math.max(0, ...throws.map((since) => swell(since, -1.7, -1.05, -0.75)));
          const release = Math.max(0, ...throws.map((since) => swell(since, -0.95, -0.7, 0.1)));
          const halted = stuck || melted > 0.1;
          const speed = step === 'bloat' ? 1.5 : step === 'install' ? 0.1 : 0.8;
          const cheer = step === 'clean' ? clamp(revived + 0.2) : step === 'agent' ? clamp(story.since('pass')) : 0;
          const asleep = step === 'install' && story.since('sigh') >= i * 0.25;
          const work = now * speed * Math.PI + i;
          const crank = halted || asleep ? 0 : 1;
          const calling = step === 'agent' && i === 0 && story.since('fail') > 1.2 && story.since('hook') < 0.2;
          const near = -side;
          // A new session: one of them jumps up and says hello, and dev looks up
          const greets = step === 'when' && i === 2 ? story.since('open') : -FAR;
          body.position.y += 0.7 * swell(greets, -0.8, -0.4, 0) + 0.3 * cheer * swell((now + 8 - i * 0.5) % 4, 0, 0.35, 0.7);
          // They come closer to sleep
          if (step === 'install') body.position.x -= side * (isTall ? 0.08 : 0.3) * ramp(story.since('sigh'), -0.8, 0.2);
          const at = (px: number, py: number, pz: number): Point => [px, py, pz];
          const pump = (phase: number, which: number): Point => at(which * (0.42 + 0.06 * Math.cos(work + phase)), 0.42 + 0.17 * Math.sin(work + phase) * crank, 0.26 + 0.12 * Math.cos(work + phase) * crank);
          const hands: [Point, Point] = [pump(0, -1), pump(Math.PI, 1)];
          if (cheer > 0.05) {
            hands[0] = at(-0.52, mix(0.42, 0.98 + 0.1 * story.sway(1, i), cheer), 0.12);
            hands[1] = at(0.52, mix(0.42, 0.98 - 0.1 * story.sway(1, i), cheer), 0.12);
          }
          if (windup + release > 0.05) hands[near < 0 ? 0 : 1] = at(near * mix(0.45, 0.72, release), mix(0.5 + 0.55 * windup, 0.75, release), mix(-0.1, 0.35, release));
          if (melted > 0.05) {
            hands[0] = at(mix(hands[0][0], -0.6, melted), mix(hands[0][1], 0.05, melted), 0.24);
            hands[1] = at(mix(hands[1][0], 0.6, melted), mix(hands[1][1], 0.05, melted), 0.24);
          }
          // The one that is stuck waves for help, and dev hears it
          if (greets > -0.8 && greets < 1.8) hands[0] = at(-0.52 + 0.14 * story.sway(0.5), 0.98, 0.2);
          // The one next to the screen reaches in and pulls dev out of it, or taps it on the head to say hello
          const hook = step === 'agent' ? story.since('hook') : -FAR;
          const grabs = i !== 2 ? 0 : step === 'agent' ? ramp(hook, -2, -1.2) * (1 - ramp(hook, 0, 0.4)) : step === 'when' ? swell(greets, -0.3, 0, 0.5) : 0;
          if (grabs > 0.02) {
            const { x: devX, y: devY, z: devZ } = dev.body.position;
            const grip = seenFrom({ position: body.position, rotation: body.rotation, scale: { x: 1 } }, [devX + 0.2, devY + 0.45, devZ + 0.2]);
            hands[0] = hands[0].map((n, axis) => mix(n, grip[axis], grabs)) as Point;
          }
          if (calling) hands[1] = at(0.5 + 0.16 * story.sway(0.5), 0.95, 0.2);
          else if (melted > 0.9) hands[(i + 1) % 2][1] += 0.4 * swell((now + i * 1.1) % 4, 1, 1.4, 1.9);
          if (asleep) hands.forEach((hand, n) => (hand[1] = 0.22 + 0.01 * n));
          const towards: Look = windup + release > 0.1 ? [near * 1.1, 0.2] : dev.body.visible ? [near, 0.1 + 0.4 * devY] : halted ? [near * 0.9, 0.5] : [near * 0.5 + 0.3 * story.sway(8, i * 2), 0];
          pose({
            shape: arrived < 0.55 ? PROCESS.gear * ramp(arrived, -0.05, 0.5) : PROCESS.gear + melted,
            spin: (i % 2 ? -1 : 1) * (now * speed * 0.9 + i * 0.3),
            tall: 1 + 0.25 * wobble(arrived, 0.6) - 0.2 * windup + 0.22 * release + 0.05 * crank * Math.sin(work * 2) + mix(0.03, 0.14, clamp(melted)) * story.sway(mix(4, 2, Math.round(clamp(melted))), i * 0.7) + 0.12 * cheer * Math.abs(story.sway(1, i * 0.2)) + (step === 'clean' ? 0.22 * wobble(revived, 0.6) : 0),
            lean: near * (0.22 * release - 0.18 * windup) + 0.06 * cheer * story.sway(2, i * 0.3) - (step === 'clean' ? 0.3 * side * wobble(story.since('burp') - 0.15, 0.6) : 0),
            look: towards,
            asleep: asleep || (melted > 0.6 && !calling && (step === 'crash' ? story.since('sweat') > 0 : !dev.body.visible)) || blinks(now, i * 1.3),
            hands,
          });
          body.visible = arrived > -0.95;
        });

        const dripping = step === 'crash' ? story.since('sweat') : -1;
        sweat.visible = dripping >= -0.6 && dripping < 2.2;
        const slid = clamp(dripping / 1.7);
        sweat.position.set(computer.face + 0.4, 1.12 - slid * slid * 0.6, 0.78);
        sweat.scale.setScalar(dripping < 0 ? 0.3 + ramp(dripping, -0.6, 0) : slid < 0.88 ? 1.3 : Math.max(0.1, (1 - slid) * 10));

        const feet: Point = [dev.body.position.x, 0.16, dev.body.position.z + 0.3];
        burst(goldCrumbs, step === 'clean' ? story.since('burp') : sinceBack < -1.5 && sinceOut > -1 ? sinceOut : -1, step === 'clean' ? [mouth.x, mouth.y, mouth.z + 0.2] : feet, 0.75, step !== 'clean');
        const chewed = Math.min(FAR, ...bites.map(([since]) => since).filter((since) => since >= 0));
        burst(mintCrumbs, chewed < 1.4 ? chewed : -1, [mouth.x, mouth.y, mouth.z + 0.15], 0.5);

        const night = step === 'install' ? clamp((story.since('lamp') + 0.15) / 1.6) : 0;
        glow.intensity = 2.2 * night + (step === 'morning' ? 0.9 * story.pulse('boot', 3) : 0);
        stars.forEach((star, i) => {
          star.visible = night > i / 16;
          if (star.visible) star.scale.setScalar(0.85 + 0.3 * story.sway(4 + (i % 3) * 2, i * 1.4));
        });
      },
    };
  },
};
