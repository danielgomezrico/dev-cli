import type { Group, Mesh, Object3D } from 'three';
import type { LightPreset } from 'claymation/kit';
import { sculptBubble, type ClayBubble } from './clay/bubbles';
import type { ClayMark } from './clay/puppets';
import { AFLOAT, type ClayWorld } from './clay/world';

const HEAT: LightPreset = [0xff8c48, 3.4, [3.6, 2.2, 2.4], 0xf0c2a8, 0x9e4b2a, 1.55, 0xffbe76, 1.5, 1.08];
const OUTAGE: LightPreset = [0xb6c8ff, 2.05, [-2.3, 3.1, 3.4], 0x6b7fb8, 0x3e3554, 1.35, 0xff8c72, 1.55, 1.1];
const REVEAL: LightPreset = [0xffebb0, 3.35, [-2.8, 3.7, 3.1], 0xdcecff, 0xc49a5c, 1.85, 0xffdb7c, 1.65, 1.14];
const NIGHT: LightPreset = [0xffbe68, 2.5, [0.2, 2.9, 3.2], 0xb88b72, 0x6e473b, 1.5, 0xffe09c, 1.7, 1.12];

type Spot = readonly [number, number, number?, number?, number?];
const mark = ([x, y, z = 0, turn = 0, face = 0]: Spot): ClayMark => ({ x, y, z, turn, face });
const hop = (spot: Spot, on: string, beats = 1.35): ClayMark => ({ ...mark(spot), on, how: 'hop', beats });
const drop = (spot: Spot, on: string, beats = 1.05): ClayMark => ({ ...mark(spot), on, how: 'drop', beats });

const STEPS = ['morning', 'spawn', 'bloat', 'crash', 'scan', 'clean', 'agent', 'when', 'install'] as const;
type Step = (typeof STEPS)[number];

/** The open bay of the computer: the disk. Two shelves of four places. */
const BAY = { x: 0.47, wide: 1.24, floor: 0.27, shelf: 0.73, z: 0.22 };
const place = (column: number, row: 0 | 1, turn = 0): Spot => [BAY.x + (column - 1.5) * 0.6, row ? BAY.shelf : BAY.floor, BAY.z, turn, 0];

/** The processes, two on each side of the computer. In a tall window there is no room beside it: they line up in front. */
const HOMES: Record<string, { x: number; z: number; face: number; tall: [number, number] }> = {
  ag1: { x: -3.38, z: 0.3, face: 16, tall: [-1.61, 2.0] },
  ag2: { x: -2.46, z: 0.8, face: 10, tall: [-0.71, 2.12] },
  ag3: { x: 2.46, z: 0.8, face: -10, tall: [0.71, 2.12] },
  ag4: { x: 3.38, z: 0.3, face: -16, tall: [1.61, 2.0] },
};
const home = (id: string, turn = 0): Spot => [HOMES[id].x, 0, HOMES[id].z, turn, HOMES[id].face];

/** Each leftover: the process that throws it, the cue it lands on, its place on the disk, and the cue that deletes it. */
const JUNK: Record<string, { by: string; step: Step; at: Spot; gone: string }> = {
  mods: { by: 'ag1', step: 'spawn', at: place(1, 0, -2), gone: 'w1' },
  targ: { by: 'ag2', step: 'bloat', at: place(2, 0, 3), gone: 'w2' },
  xcode: { by: 'ag3', step: 'bloat', at: place(3, 0, -3), gone: 'w3' },
  pods: { by: 'ag3', step: 'bloat', at: place(1, 1, 4), gone: 'w4' },
  grad: { by: 'ag4', step: 'bloat', at: place(3, 1, -4), gone: 'w4' },
  sim: { by: 'ag4', step: 'bloat', at: place(2, 1, 2), gone: 'w5' },
};
const NO_ROOM: Spot = [0.62, 0, 1.02, -4, 0];
const thrown = (by: string): Spot => [HOMES[by].x, 0.45, HOMES[by].z, 0, 0];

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

function processMarks(id: string, side: number, agentCue: string, whenCue?: string) {
  return everyStep({
    morning: mark([side * 5.6, 0, HOMES[id].z, 0, 0]),
    spawn: hop(home(id), id, 1.4),
    bloat: mark(home(id)),
    crash: mark(home(id, side * -7)),
    scan: mark(home(id)),
    clean: hop(home(id, side * 2), 'kept'),
    agent: hop(home(id), agentCue),
    when: whenCue ? hop(home(id, side * 2), whenCue) : mark(home(id)),
    install: mark(home(id)),
  });
}

const BADGE_HOME: Spot = [1.74, 0, 1.0, 0, -6];

const SAYS: Record<string, { of: string; edge: number; tip: [number, number, number]; way: number; wide: number; reach?: number }> = {
  a1: { of: 'ag1', edge: 0xe56b55, tip: [0, 0.8, 0.1], way: 10, wide: 2.7, reach: 0.5 },
  a2: { of: 'ag2', edge: 0x4f93c2, tip: [0, 0.8, 0.1], way: 24, wide: 2.7, reach: 0.5 },
  a3: { of: 'ag3', edge: 0xe07aa8, tip: [0, 0.8, 0.1], way: -24, wide: 2.7, reach: 0.5 },
  a4: { of: 'ag4', edge: 0x8e6db8, tip: [0, 0.8, 0.1], way: -10, wide: 2.7, reach: 0.5 },
  mods: { of: 'mods', edge: 0x3b7f8c, tip: [0, 0.36, 0.1], way: 6, wide: 4.1, reach: 0.3 },
  targ: { of: 'targ', edge: 0xd45b38, tip: [0, 0.06, 0.3], way: 206, wide: 2.9, reach: 0.5 },
  xcode: { of: 'xcode', edge: 0x4573b8, tip: [0.04, 0.06, 0.3], way: 174, wide: 3.9, reach: 1.55 },
  grad: { of: 'grad', edge: 0x658a44, tip: [-0.17, 0.16, 0.25], way: 84, wide: 2.9, reach: 0.12 },
  dirty: { of: 'dirty', edge: 0xd99626, tip: [0, 0.06, 0.3], way: 196, wide: 3.3, reach: 0.72 },
  wait: { of: 'ag2', edge: 0x4f93c2, tip: [0, 0.7, 0.1], way: 4, wide: 3, reach: 0.55 },
  room: { of: 'err', edge: 0xc93b3b, tip: [0.16, 0.42, 0.1], way: 48, wide: 2.9, reach: 0.4 },
  shield: { of: 'dirty', edge: 0xd99626, tip: [0, 0.06, 0.3], way: 184, wide: 3.4, reach: 0.62 },
  kept: { of: 'dirty', edge: 0xd99626, tip: [0, 0.06, 0.3], way: 176, wide: 3.4, reach: 0.62 },
  claude: { of: 'ag1', edge: 0xe56b55, tip: [0, 0.8, 0.1], way: 42, wide: 4, reach: 0.4 },
};

const SCREEN = { wide: 4.25, high: 2.0, y: 2.58, z: -0.12, bezel: 0.13 };

export const WORLD: ClayWorld = {
  meta: { set: { size: 9.6, shadowSize: 6.5 }, lens: { focus: 0.5, band: 0.46, blur: 1.4, vignette: 0.12 } },
  light: {
    morning: 'morning',
    spawn: 'studio',
    bloat: HEAT,
    crash: OUTAGE,
    scan: REVEAL,
    clean: 'studio',
    agent: REVEAL,
    when: 'studio',
    install: NIGHT,
  },
  cast: {
    computer: everyStep({ morning: mark([0, 0, 0]) }),
    keyboard: everyStep({ morning: mark([0.1, 0, 1.55]) }),
    ag1: processMarks('ag1', -1, 'run', 'open'),
    ag2: processMarks('ag2', -1, 'pass'),
    ag3: processMarks('ag3', 1, 'pass'),
    ag4: processMarks('ag4', 1, 'pass', 'error'),
    ...Object.fromEntries(
      Object.entries(JUNK).map(([id, { by, step, at }]) => [id, everyStep({ morning: mark(thrown(by)), [step]: hop(at, id, 1.5) })]),
    ),
    dirty: everyStep({ morning: mark(place(0, 0)), bloat: hop(place(0, 0, 4), 'dirty', 0.9), scan: mark(place(0, 0)), clean: hop(place(0, 0), 'kept', 1) }),
    ring: everyStep({ morning: mark([place(0, 0)[0], 5.6, 0.95]), scan: drop([place(0, 0)[0], BAY.floor, 0.3], 'shield', 1.15) }),
    err: everyStep({ morning: mark(thrown('ag2')), crash: hop(NO_ROOM, 'err', 1.6) }),
    again: everyStep({ morning: mark(thrown('ag1')), agent: hop(NO_ROOM, 'fail', 1.6) }),
    badge: everyStep({
      morning: mark([BADGE_HOME[0], 5.8, 1]),
      scan: drop(BADGE_HOME, 'stamp', 1.15),
      agent: hop([1.68, 0, 1.16, 0, 4], 'hook', 1.4),
      when: hop(BADGE_HOME, 'you', 1.3),
    }),
  },

  build({ THREE, kit, scene, camera, aspect }) {
    const { sd, op, piece, bead } = kit;
    let isTall = false;
    /** How much nearer the processes stand when a long phone leaves room under the computer. */
    let nearer = 0;
    const fit = (a: number) => {
      isTall = a < 1;
      nearer = 0.8 * Math.min(1, Math.max(0, (0.56 - a) / 0.09));
      kit.frame(camera, a, {
        target: [0, 1.6, 0],
        dir: [0, 0.26, 1],
        width: 8.5,
        height: 5,
        fov: 28,
        tallTarget: [0, 1.35, 0],
        tallDir: [0, 0.42, 1],
        tallWidth: 5,
        tallHeight: 9.7,
        tallFov: 30,
      });
    };
    fit(aspect);

    const CLOSE = { hand: 1, grip: 0.35 };
    const CREAM = 0xeae1cf;
    const INK = 0x352c25;
    const group = (note: number, ...parts: Object3D[]) => {
      const all = new THREE.Group();
      all.add(...parts);
      all.userData.note = note;
      scene.add(all);
      return all;
    };

    const bench = piece(
      op.blend(0.08, sd.box(0, -0.32, 0.95, 3.95, 0.32, 2.15, 0.2), sd.box(0, -0.06, 3, 3.88, 0.08, 0.1, 0.05)),
      [-4.15, -0.72, -1.4, 4.15, 0.12, 3.3],
      0xd9b082,
      { seed: 2, detail: 14, lumps: 0.52, flats: 14, floor: AFLOAT, material: { scale: 2.3, wax: 0.35 } },
    );
    bench.position.y = 0.01;
    scene.add(bench);

    // The computer. Its case has a face and an open bay: the disk, where everything the processes write piles up
    const caseBody = piece(
      op.carve(
        0.04,
        op.blend(
          0.06,
          sd.box(0, 0.7, -0.12, 1.92, 0.65, 0.62, 0.15),
          sd.ellipsoid(-1.4, 0.06, 0.2, 0.24, 0.08, 0.24),
          sd.ellipsoid(1.4, 0.06, 0.2, 0.24, 0.08, 0.24),
        ),
        sd.box(BAY.x, 0.72, 0.3, BAY.wide, 0.47, 0.5, 0.06),
      ),
      [-2.1, 0, -0.85, 2.1, 1.46, 0.62],
      CREAM,
      { seed: 10, detail: 42, lumps: 0.55, dents: 2, flats: 0, material: CLOSE },
    );
    const bayBack = piece(sd.box(BAY.x, 0.72, -0.17, BAY.wide - 0.01, 0.47, 0.04, 0.02), [-0.85, 0.2, -0.25, 1.78, 1.24, -0.1], 0x2a3342, { seed: 16, detail: 40 });
    const bayShelf = piece(sd.box(BAY.x, BAY.shelf - 0.03, 0.1, BAY.wide, 0.022, 0.26, 0.015), [-0.85, 0.64, -0.2, 1.78, 0.76, 0.42], 0x4b5870, { seed: 17, detail: 48 });
    const FACE = -1.32;
    const line = (points: [number, number, number][], thick: number, seed: number) =>
      piece(sd.coil(points, thick), [-0.24, -0.12, -0.08, 0.24, 0.12, 0.12], INK, { seed, detail: 100, lumps: 0.2, dents: 0 });
    const smile = line([[-0.13, 0.03, 0], [0, -0.035, 0.01], [0.13, 0.03, 0]], 0.022, 11);
    const strain = line([[-0.14, -0.03, 0], [-0.05, 0.03, 0.01], [0.05, -0.02, 0.01], [0.14, 0.03, 0]], 0.022, 15);
    for (const mouth of [smile, strain]) mouth.position.set(FACE, 0.71, 0.5);
    const eyes = [-1, 1].map((side) => {
      const eye = kit.eye(0.095);
      eye.position.set(FACE + side * 0.19, 0.93, 0.47);
      return eye;
    });
    const sleepLids = [-1, 1].map((side) => {
      const lid = line([[-0.075, 0.02, 0], [0, -0.026, 0.01], [0.075, 0.02, 0]], 0.021, 13 + side);
      lid.position.set(FACE + side * 0.19, 0.93, 0.51);
      return lid;
    });
    const winceLids = [-1, 1].map((side) => {
      const lid = line([[side * 0.07, 0.045, 0], [side * -0.06, 0, 0.01], [side * 0.07, -0.045, 0]], 0.022, 19 + side);
      lid.position.set(FACE + side * 0.19, 0.93, 0.51);
      return lid;
    });
    const plate = piece(sd.box(FACE, 0.36, 0.49, 0.43, 0.16, 0.04, 0.05), [FACE - 0.51, 0.14, 0.4, FACE + 0.51, 0.58, 0.58], 0x2a3342, { seed: 18, detail: 70 });
    const plateText = kit.text('DISK', 0xfff3cf, { size: 0.19, weight: 0.085 });
    plateText.position.set(FACE, 0.31, 0.56);
    const pips = Array.from({ length: 8 }, (_, i) => {
      const pip = new THREE.Mesh(new THREE.SphereGeometry(0.05, 16, 12), kit.clay(0x56c288, { shine: 0.7 }));
      pip.position.set(BAY.x + (i - 3.5) * 0.3, 0.15, 0.5);
      return pip;
    });
    const neck = piece(sd.cylinder(0, 1.36, -0.36, 0.3, 0.24, 0.05), [-0.4, 1.06, -0.76, 0.4, 1.68, 0.04], 0xd3bf9b, { seed: 92, detail: 34 });
    const caseGroup = new THREE.Group();
    caseGroup.add(caseBody, bayBack, bayShelf, smile, strain, ...eyes, ...sleepLids, ...winceLids, plate, plateText, ...pips);
    const computer = group(0, caseGroup, neck);

    const [halfWide, halfHigh] = [SCREEN.wide / 2 + SCREEN.bezel, SCREEN.high / 2 + SCREEN.bezel];
    const monitor = piece(
      op.blend(
        0.05,
        sd.box(0, 0, -0.13, halfWide, halfHigh, 0.13, 0.1),
        sd.box(0, -0.1, -0.34, halfWide - 0.5, halfHigh - 0.35, 0.16, 0.12),
      ),
      [-halfWide - 0.1, -halfHigh - 0.1, -0.62, halfWide + 0.1, halfHigh + 0.1, 0.1],
      CREAM,
      { seed: 91, detail: 26, lumps: 0.7, flats: 0, floor: AFLOAT, material: CLOSE },
    );
    monitor.position.set(0, SCREEN.y, SCREEN.z);
    const glow = new THREE.PointLight(0x9fd0ff, 0, 5, 1.5);
    glow.position.set(0, 2.1, 1.5);
    scene.add(monitor, glow);

    // The keyboard: its keys go down whenever somebody types
    const keyBase = piece(sd.box(0, 0.07, 0, 0.98, 0.06, 0.34, 0.05), [-1.08, 0, -0.44, 1.08, 0.18, 0.44], 0xd3bf9b, { seed: 42, detail: 44, material: CLOSE });
    const keyCap = piece(sd.box(0, 0, 0, 0.074, 0.04, 0.074, 0.025), [-0.1, -0.06, -0.1, 0.1, 0.06, 0.1], 0xfaf4e6, { seed: 43, detail: 90, floor: AFLOAT });
    const keys = Array.from({ length: 30 }, (_, i) => {
      const key = keyCap.clone();
      key.position.set(((i % 10) - 4.5) * 0.184, 0.15, (Math.floor(i / 10) - 1) * 0.19);
      return key;
    });
    const keyboardTilt = new THREE.Group();
    keyboardTilt.add(keyBase, ...keys);
    keyboardTilt.rotation.x = 0.16;
    keyboardTilt.position.y = 0.05;
    const keyboard = group(2, keyboardTilt);

    // The processes: gears with a face. They turn while they work and stop when they are stuck
    const processColors = [0xe56b55, 0x4f93c2, 0xe07aa8, 0x8e6db8];
    const BLINKS = [[5.3, 1.1], [7.1, 4.3], [6.2, 2.7], [8.4, 6.1]];
    const processes = processColors.map((color, i) => {
      const inner = new THREE.Group();
      const teeth = Array.from({ length: 8 }, (_, tooth) =>
        op.rotateZ(sd.box(0, 0.335, 0, 0.075, 0.08, 0.095, 0.03), (tooth / 8) * Math.PI * 2),
      );
      const gear = piece(
        op.blend(0.03, op.rotateX(sd.cylinder(0, 0, 0, 0.3, 0.1, 0.04), Math.PI / 2), ...teeth),
        [-0.46, -0.46, -0.16, 0.46, 0.46, 0.16],
        color,
        { seed: 20 + i, detail: 58, floor: AFLOAT, material: CLOSE },
      );
      gear.position.y = 0.5;
      const front = piece(sd.ellipsoid(0, 0.5, 0.1, 0.225, 0.225, 0.08), [-0.28, 0.22, -0.02, 0.28, 0.78, 0.22], 0xfaf0dc, { seed: 26 + i, detail: 70 });
      const feet = piece(
        op.union(sd.ellipsoid(-0.13, 0.05, 0.08, 0.1, 0.055, 0.13), sd.ellipsoid(0.13, 0.05, 0.08, 0.1, 0.055, 0.13)),
        [-0.27, 0, -0.1, 0.27, 0.14, 0.26],
        color,
        { seed: 30 + i, detail: 64 },
      );
      const label = kit.text('AI', INK, { size: 0.115, weight: 0.13 });
      label.position.set(0, 0.405, 0.185);
      const open = [-1, 1].map((side) => {
        const eye = kit.eye(0.052);
        eye.position.set(side * 0.085, 0.565, 0.155);
        return eye;
      });
      const shut = [-1, 1].map((side) => {
        const lid = new THREE.Mesh(new THREE.BoxGeometry(0.08, 0.022, 0.03), bead(0x2b221e));
        lid.position.set(side * 0.085, 0.565, 0.185);
        return lid;
      });
      inner.add(gear, front, feet, label, ...open, ...shut);
      return { inner, gear, open, shut, body: group(i + 1, inner) };
    });
    const [ag1, ag2, ag3, ag4] = processes.map(({ body }) => body);

    const errShape = piece(
      op.carve(
        0.02,
        sd.box(0, 0.24, 0, 0.36, 0.23, 0.22, 0.065),
        op.union(sd.capsule([0, 0.36, 0.22], [0, 0.22, 0.22], 0.036), sd.sphere(0, 0.12, 0.22, 0.038)),
      ),
      [-0.44, 0, -0.3, 0.44, 0.52, 0.3],
      0xc93b3b,
      { seed: 37, detail: 60, material: CLOSE },
    );
    const lumps: Record<string, Mesh> = {
      mods: piece(
        op.blend(
          0.05,
          sd.box(0, 0.12, 0, 0.26, 0.11, 0.18, 0.05),
          sd.box(-0.13, 0.28, 0.02, 0.1, 0.09, 0.1, 0.03),
          sd.box(0.12, 0.27, 0.03, 0.1, 0.09, 0.1, 0.03),
        ),
        [-0.32, 0, -0.24, 0.32, 0.42, 0.24], 0x448996, { seed: 31, detail: 70, lumps: 1.2, material: CLOSE },
      ),
      targ: piece(sd.cylinder(0, 0.18, 0, 0.24, 0.17, 0.07), [-0.3, 0, -0.3, 0.3, 0.42, 0.3], 0xd9603b, { seed: 32, detail: 70, lumps: 1.2, material: CLOSE }),
      xcode: piece(op.folds(sd.box(0, 0.18, 0, 0.25, 0.17, 0.18, 0.06), [1, 0.3, 0], 0.18, 0.025, 3), [-0.32, 0, -0.26, 0.32, 0.42, 0.26], 0x4d7cc2, { seed: 33, detail: 70, lumps: 1.2, material: CLOSE }),
      pods: piece(
        op.blend(0.07, sd.ellipsoid(-0.1, 0.13, 0, 0.15, 0.13, 0.15), sd.ellipsoid(0.11, 0.14, 0.03, 0.16, 0.14, 0.15), sd.ellipsoid(0, 0.26, 0, 0.14, 0.12, 0.13)),
        [-0.3, 0, -0.22, 0.32, 0.44, 0.24], 0xbe4f75, { seed: 34, detail: 70, lumps: 1.2, material: CLOSE },
      ),
      grad: piece(op.blend(0.06, sd.ellipsoid(0, 0.16, 0, 0.24, 0.16, 0.18), sd.ellipsoid(0.1, 0.29, 0.03, 0.12, 0.09, 0.1)), [-0.3, 0, -0.24, 0.3, 0.44, 0.24], 0x71944e, { seed: 35, detail: 70, lumps: 1.2, material: CLOSE }),
      sim: piece(sd.box(0, 0.18, 0, 0.23, 0.17, 0.17, 0.06), [-0.3, 0, -0.24, 0.3, 0.42, 0.24], 0x736c8a, { seed: 36, detail: 70, lumps: 1.3, dents: 4 }),
      err: errShape,
      again: errShape.clone(),
    };
    const tick = piece(
      sd.coil([[-0.09, 0.01, 0], [-0.03, -0.06, 0.01], [0.1, 0.08, 0]], 0.03),
      [-0.16, -0.12, -0.05, 0.16, 0.14, 0.07],
      0x46d68c,
      { seed: 47, detail: 90, floor: AFLOAT, lumps: 0.2 },
    );
    const leftovers = Object.fromEntries(
      Object.entries(lumps).map(([id, lump], i) => {
        const check = tick.clone();
        check.position.set(0.06, 0.2, 0.27);
        return [id, { lump, check, body: group((i % 6) + 1, lump, check) }];
      }),
    );

    // Uncommitted work: a folder with a sprout. It is on the disk from the start and nobody ever deletes it
    const folder = piece(
      op.union(sd.box(0, 0.16, 0, 0.25, 0.15, 0.17, 0.04), sd.box(-0.1, 0.31, -0.03, 0.11, 0.05, 0.07, 0.02)),
      [-0.32, 0, -0.24, 0.32, 0.42, 0.24], 0xe6a94e, { seed: 38, detail: 70, material: CLOSE },
    );
    const sprout = piece(
      op.blend(0.03, sd.capsule([0.08, 0.28, 0], [0.08, 0.5, 0], 0.028), sd.ellipsoid(0.17, 0.5, 0, 0.09, 0.045, 0.055), sd.ellipsoid(0, 0.45, 0, 0.075, 0.04, 0.05)),
      [-0.12, 0.24, -0.1, 0.3, 0.6, 0.1], 0x46ad68, { seed: 39, detail: 84 },
    );
    sprout.position.set(0, -0.13, 0.19);
    const dirty = group(4, folder, sprout);
    const ring = group(5, piece(
      op.move(op.rotateX(sd.torus(0, 0, 0, 0.33, 0.042), Math.PI / 2), 0, 0.26, 0),
      [-0.42, -0.14, -0.08, 0.42, 0.66, 0.08], 0xf2b632, { seed: 40, detail: 64, floor: AFLOAT },
    ));

    const badgeTilt = new THREE.Group();
    const seal = piece(sd.cylinder(0, 0.1, 0, 0.36, 0.095, 0.05), [-0.43, 0, -0.43, 0.43, 0.24, 0.43], 0xf2be38, { seed: 45, detail: 58, material: CLOSE });
    const sealText = kit.text('dev', 0x1b2330, { size: 0.165, weight: 0.115 });
    sealText.rotation.x = -Math.PI / 2;
    sealText.position.set(0, 0.2, 0.03);
    badgeTilt.add(seal, sealText);
    badgeTilt.rotation.x = 0.85;
    badgeTilt.position.y = 0.24;
    const badge = group(6, badgeTilt);

    const sweat = piece(sd.drop(0, 0, 0, 0.09, 0.025, 0.2), [-0.14, -0.12, -0.14, 0.14, 0.26, 0.14], 0x8fe0ff, { seed: 51, detail: 90, floor: AFLOAT, material: { shine: 0.95 } });
    sweat.castShadow = false;
    scene.add(sweat);

    const many = (first: Mesh, count: number) =>
      Array.from({ length: count }, () => {
        const copy = first.clone();
        copy.castShadow = false;
        scene.add(copy);
        return copy;
      });
    const crumb = (color: number, seed: number) =>
      piece(sd.ellipsoid(0, 0, 0, 0.06, 0.085, 0.05), [-0.09, -0.12, -0.08, 0.09, 0.12, 0.08], color, { seed, detail: 80, floor: AFLOAT });
    const redSparks = many(crumb(0xe34c3b, 48), 8);
    const goldSparks = many(crumb(0xffe17d, 49), 10);
    const mintSparks = many(crumb(0x6ee0a4, 52), 24);
    const stars = many(crumb(0xfff0c2, 50), 12);
    stars.forEach((star, i) => star.position.set(((i * 3.83) % 13) - 6.4, 2.6 + ((i * 1.61) % 2.9), -4.8));
    (stars[0].material as { emissive?: { set(c: number): void } }).emissive?.set(0xa38e56);

    const bubbles = Object.fromEntries(
      Object.entries(SAYS).map(([id, { of, tip, ...cut }], i): [string, ClayBubble] => {
        const body = sculptBubble(kit, { ...cut, color: 0xfff7e6, seed: 60 + i * 3 });
        (body.material as { emissive?: { set(c: number): void } }).emissive?.set(0x110d08);
        scene.add(body);
        return [id, { body, of, tip }];
      }),
    );

    const clamp = (value: number) => Math.min(1, Math.max(0, value));
    const inStep = (step: string, from: Step) => STEPS.indexOf(step as Step) >= STEPS.indexOf(from);
    const paint = (mesh: Mesh, hex: number) => (mesh.material as unknown as { color: { setHex(c: number): void } }).color.setHex(hex);
    /** Throws crumbs out of a point, `since` beats after the hit. */
    const burst = (sparks: Mesh[], since: number, [x, y, z]: [number, number, number], far: number, half = false) =>
      sparks.forEach((spark, i) => {
        spark.visible = since >= 0 && since < 1.4;
        if (!spark.visible) return;
        const angle = (i / sparks.length) * Math.PI * (half ? 1 : 2);
        const out = 0.2 + far * (1 - (1 - Math.min(1, since)) ** 2);
        spark.position.set(x + Math.cos(angle) * out, y + Math.sin(angle) * out, z);
        spark.rotation.z = angle - Math.PI / 2;
        spark.scale.setScalar(Math.max(0.05, 1.15 - since * 0.8));
      });

    return {
      actors: {
        computer, keyboard, ag1, ag2, ag3, ag4, dirty, ring, badge,
        ...Object.fromEntries(Object.entries(leftovers).map(([id, { body }]) => [id, body])),
      },
      bubbles,
      panel: { body: monitor, wide: SCREEN.wide, high: SCREEN.high },
      resize: fit,
      play(story) {
        const step = story.step();
        const since = story.since;
        const failing = step === 'agent' && since('fail') >= 0 && since('free') < 0;
        const stuck = step === 'crash' || (step === 'scan' && since('stamp') < 0) || (step === 'clean' && since('kept') < 0);

        // A tall window has no room beside the computer: the processes, and what they throw, start in front of it
        const shift = (body: Object3D, id: string, share: number) => {
          const { x, z, tall } = HOMES[id];
          body.position.x += (tall[0] - x) * share;
          body.position.z += (tall[1] + nearer - z) * share;
        };
        if (isTall) ['ag1', 'ag2', 'ag3', 'ag4'].forEach((id, i) => shift(processes[i].body, id, 1));
        keyboard.visible = !isTall;
        badgeTilt.scale.setScalar(isTall ? 0.76 : 0.92);
        if (isTall) badge.position.set(badge.position.x - BADGE_HOME[0], badge.position.y, badge.position.z + 1.15 + nearer);

        // What the processes leave on the disk. It is hidden until it is thrown, and squeezed to nothing when it is deleted
        for (const [id, { lump, check, body }] of Object.entries(leftovers)) {
          const junk = JUNK[id];
          const enters = junk?.step ?? (id === 'err' ? 'crash' : 'agent');
          const cue = junk ? id : id === 'err' ? 'err' : 'fail';
          const by = junk?.by ?? (id === 'err' ? 'ag2' : 'ag1');
          const toSlot = (junk?.at ?? NO_ROOM)[0];
          if (isTall) {
            const share = clamp((body.position.x - toSlot) / (HOMES[by].x - toSlot));
            shift(body, by, share);
            if (!junk) body.position.x -= NO_ROOM[0] * (1 - share);
          }

          let size = 1;
          if (!inStep(step, enters)) size = 0;
          else if (step === enters) size = clamp((since(cue) + 0.7) / 0.35);
          let deleted = -1;
          if (step === 'clean') deleted = since(junk?.gone ?? 'w5');
          else if (id === 'again') deleted = step === 'agent' ? since('free') : 9;
          else if (id === 'err' && inStep(step, 'agent')) deleted = 9;
          else if (step === 'agent') deleted = since('free') - 0.12 * Object.keys(JUNK).indexOf(id);
          else if (inStep(step, 'when')) deleted = 9;
          if (deleted >= 0) size *= 1 - kit.ease.inOut(clamp(deleted / 0.5));
          body.visible = size > 0.02;
          const listed = step === 'scan' ? since(junk && junk.at[1] === BAY.shelf ? 'safe' : 'lift') : step === 'clean' ? 9 : step === 'agent' ? since('fix') : -1;
          const nudge = step === 'scan' && listed >= 0 ? Math.exp(-4 * listed) * 0.24 : 0;
          lump.scale.set(size * (1 + nudge), size * (1 + nudge), size);
          check.visible = !!junk && listed >= 0 && size > 0.6;
          check.scale.setScalar(Math.max(0.05, kit.ease.back(clamp(listed / 0.4))));
        }

        ring.visible = inStep(step, 'scan') && ring.position.y < 3;
        badge.visible = inStep(step, 'scan') && badge.position.y < 4.5;

        // How the computer feels: it wakes, strains as the disk fills, and sleeps at the end
        const filled = ['targ', 'xcode', 'pods', 'grad', 'sim'].filter((id) => step === 'bloat' && since(id) >= 0).length;
        let tall = 1;
        if (step === 'morning') tall = 1 + 0.07 * Math.sin(clamp(since('wake') / 1.6) * Math.PI * 2) * (since('wake') < 1.6 ? 1 : 0);
        else if (step === 'bloat') tall = since('squash') >= 0 ? 0.92 + 0.05 * Math.exp(-since('squash') * 2.6) * Math.cos(since('squash') * 9) : 1 - filled * 0.01;
        else if (step === 'crash') tall = 0.92;
        else if (step === 'scan') tall = since('stamp') < 0 ? 0.94 : 1 + 0.05 * story.pulse('stamp', 1.4);
        else if (step === 'clean') tall = 1 + 0.05 * story.pulse('w5', 1.4);
        else if (step === 'agent') tall = failing ? 0.94 : 1 + 0.06 * story.pulse('free', 1.4);
        else if (step === 'install') tall = 1 + 0.05 * Math.sin(clamp(since('sigh') / 1.4) * Math.PI);
        kit.squash(caseGroup, tall);
        const shiver = step === 'bloat' && since('groan') >= 0 ? Math.exp(-since('groan')) * 0.05 * story.sway(0.5) : 0;
        caseGroup.position.x = shiver;

        const strained = (step === 'bloat' && since('pods') >= 0) || step === 'crash' || (step === 'scan' && since('stamp') < 0) || failing;
        const asleep = (step === 'install' && since('sigh') >= 0.5) || (step === 'morning' && since('wake') < 0);
        const blink = (story.total() + 37) % 8.3;
        const blinks = !strained && ((blink > 2.4 && blink < 2.66) || (blink > 6.1 && blink < 6.32));
        smile.visible = !strained;
        strain.visible = strained;
        eyes.forEach((eye) => (eye.visible = !strained && !asleep && !blinks));
        sleepLids.forEach((lid) => (lid.visible = !strained && (asleep || blinks)));
        winceLids.forEach((lid) => (lid.visible = strained));

        const cleared = ['w1', 'w2', 'w3', 'w4', 'w5'].filter((cue) => step === 'clean' && since(cue) >= 0).length;
        const lit =
          step === 'morning' ? (since('boot') >= 0 ? 1 : 0)
          : step === 'spawn' ? (since('mods') >= 0 ? 2 : 1)
          : step === 'bloat' ? 2 + filled
          : step === 'crash' || step === 'scan' ? 8
          : step === 'clean' ? 8 - cleared
          : step === 'agent' ? (since('free') < 0 ? 8 : 1)
          : 1;
        pips.forEach((pip, i) => {
          paint(pip, i >= lit ? 0x8d8676 : lit > 6 ? 0xe34a3b : lit > 4 ? 0xf0ad35 : 0x52c484);
          pip.scale.setScalar(1 + (step === 'morning' ? 0.5 * (story.pulse('boot', 1.5) + story.pulse('hum', 1.5)) : 0) * (i < lit ? 1 : 0));
        });

        // Keys go down under whoever types
        const typing = { morning: ['pick', 'auto'], scan: ['cmd', 'stamp'], when: ['you'], install: ['paste', 'hooks'] }[step as 'morning'] ?? [];
        const typed = typing.map(since).filter((ago) => ago >= 0 && ago < 1.6);
        keys.forEach((key, i) => {
          const down = typed.length ? Math.max(0, Math.sin((typed[0] * 5 + ((i * 7) % 10) / 1.6) * Math.PI)) ** 4 : 0;
          key.position.y = 0.15 - 0.045 * down;
        });

        const worked = step === 'agent' ? (since('fail') < 0 ? story.total() : since('pass') < 0 ? since('run') - since('fail') : since('pass')) : step === 'clean' ? since('kept') : step === 'scan' ? since('stamp') : story.total();
        processes.forEach(({ inner, gear, open, shut }, i) => {
          const halted = stuck || (failing || (step === 'agent' && since('fail') >= 0 && since('pass') < 0));
          const speed = step === 'install' ? 0.12 : 0.42;
          gear.rotation.z = (i % 2 ? -1 : 1) * (halted ? 0.2 * i : worked * speed + 0.2 * i);
          const fell = step === 'crash' ? clamp(since('halt') / 0.55) : stuck ? 1 : failing && since('hook') < 0 ? clamp(since('fail') / 0.55) : 0;
          const cheered = step === 'clean' ? since('kept') - i * 0.14 : step === 'agent' ? since('pass') - i * 0.14 : -1;
          const cheer = cheered >= 0 && cheered < 1.2 ? Math.sin((cheered / 1.2) * Math.PI) * 0.18 : 0;
          kit.squash(inner, 1 - 0.2 * kit.ease.out(fell) + cheer + 0.02 * story.sway(4 + (i % 2) * 2, i * 2.3));
          const [period, offset] = BLINKS[i];
          const wink = (story.total() + offset) % period;
          const closed = fell > 0.35 || (step === 'install' && since('sigh') >= 0.7) || (wink > 2.1 && wink < 2.36);
          open.forEach((eye) => (eye.visible = !closed));
          shut.forEach((lid) => (lid.visible = closed));
        });

        const dripping = step === 'crash' ? since('sweat') : -1;
        sweat.visible = dripping >= 0 && dripping < 2.2;
        const slid = clamp(dripping / 1.7);
        sweat.position.set(FACE + 0.36, 1.08 - slid * slid * 0.6, 0.62);
        sweat.scale.setScalar(slid < 0.2 ? 0.4 + slid * 3 : slid < 0.88 ? 1 : Math.max(0.1, (1 - slid) * 8.3));

        burst(redSparks, step === 'bloat' ? since('groan') : -1, [BAY.x, 0.72, 0.7], 1.3);
        burst(goldSparks, step === 'scan' ? since('stamp') : -1, [badge.position.x, 0.3, badge.position.z + 0.35], 0.6, true);
        const wipes: [number, Spot][] =
          step === 'clean' ? Object.values(JUNK).map(({ gone, at }) => [since(gone), at])
          : step === 'agent' ? Object.values(JUNK).map(({ at }) => [since('free'), at])
          : [];
        mintSparks.forEach((spark) => (spark.visible = false));
        wipes.forEach(([ago, [x, y, z = 0]], i) => burst(mintSparks.slice(i * 4, i * 4 + 4), ago - 0.2, [x, y + 0.2, z + 0.3], 0.34));

        const night = step === 'install' ? clamp((since('lamp') + 0.15) / 1.6) : 0;
        glow.intensity = 2.2 * night + (step === 'morning' ? 0.9 * story.pulse('boot', 3) : 0);
        stars.forEach((star, i) => {
          star.visible = night > i / 16;
          if (star.visible) star.scale.setScalar(0.85 + 0.3 * story.sway(4 + (i % 3) * 2, i * 1.4));
        });
      },
    };
  },
};
