import type { Group, Mesh, Object3D } from 'three';
import type { LightPreset } from 'claymation/kit';
import { sculptBubble, type ClayBubble } from './clay/bubbles';
import type { ClayMark } from './clay/puppets';
import { AFLOAT, type ClayWorld } from './clay/world';

const DESK = { x: 0.44, z: 0.08 };
const DISH = { x: 1.08, z: 0.84 };
const HEAT: LightPreset = [0xff8c48, 3.4, [3.6, 2.2, 2.4], 0xf0c2a8, 0x9e4b2a, 1.55, 0xffbe76, 1.5, 1.08];
const OUTAGE: LightPreset = [0xb6c8ff, 2.05, [-2.3, 3.1, 3.4], 0x6b7fb8, 0x3e3554, 1.35, 0xff8c72, 1.55, 1.1];
const REVEAL: LightPreset = [0xffebb0, 3.35, [-2.8, 3.7, 3.1], 0xdcecff, 0xc49a5c, 1.85, 0xffdb7c, 1.65, 1.14];
const DUSK_LAMP: LightPreset = [0xffbe68, 2.75, [0.2, 2.9, 3.2], 0xb88b72, 0x6e473b, 1.55, 0xffe09c, 1.8, 1.14];

type Spot = readonly [number, number, number?, number?, number?];
const mark = ([x, y, z = 0, turn = 0, face = 0]: Spot): ClayMark => ({ x, y, z, turn, face });
const hop = (spot: Spot, on: string, beats = 1.35): ClayMark => ({ ...mark(spot), on, how: 'hop', beats });
const drop = (spot: Spot, on: string, beats = 1.05): ClayMark => ({ ...mark(spot), on, how: 'drop', beats });

const OFF_UP = (x: number, z: number): Spot => [x, 6.8, z, 0, 0];
const OFF_LEFT = (z: number): Spot => [-2.25, 0.25, z, 0, 26];
const OFF_RIGHT = (z: number): Spot => [3.1, 0.25, z, 0, -26];

// Distinct scatter slots inside the front-right Reclaim Dish (`x: 1.08, z: 0.84`) so all 6 mint pebbles stay visible!
const DISH_SLOTS: Record<string, Spot> = {
  mods: [0.95, 0.06, 0.78, 4, -8],
  targ: [1.14, 0.06, 0.74, -5, 12],
  xcode: [1.23, 0.06, 0.88, 6, -10],
  pods: [1.02, 0.06, 0.93, -4, 14],
  grad: [1.11, 0.16, 0.84, 3, -6],
  sim: [0.99, 0.15, 0.85, -3, 8],
  err: [1.19, 0.14, 0.79, 0, 0],
  again: [1.06, 0.22, 0.82, 0, 0],
};

// Every bubble tail points UP/OUT away from its clay piece so ZERO clay objects or sprouts are hidden under their own bubble!
const SAYS: Record<string, { of: string; edge: number; tip: [number, number, number]; way: number; wide: number; reach?: number }> = {
  mods: { of: 'mods', edge: 0x3b7f8c, tip: [0, 0.46, 0.14], way: -16, wide: 4.1, reach: 0.56 },
  targ: { of: 'targ', edge: 0xd45b38, tip: [-0.26, 0.28, 0.16], way: -72, wide: 2.9, reach: 0.68 },
  xcode: { of: 'xcode', edge: 0x4573b8, tip: [0.22, 0.36, 0.16], way: 22, wide: 3.9, reach: 0.72 },
  grad: { of: 'grad', edge: 0x658a44, tip: [-0.14, 0.44, 0.14], way: -18, wide: 2.9, reach: 0.68 },
  dirty: { of: 'dirty', edge: 0xd99626, tip: [0.04, 0.44, 0.12], way: -8, wide: 3.5, reach: 0.56 },
  shield: { of: 'ring', edge: 0xd99626, tip: [0.02, 0.36, 0.14], way: -10, wide: 3.4, reach: 0.58 },
  kept: { of: 'dirty', edge: 0xd99626, tip: [0.04, 0.44, 0.12], way: -8, wide: 3.6, reach: 0.58 },
};

/** After `clean` an actor stays where it is, unless it says otherwise. */
function carry(cast: Record<string, Record<string, ClayMark>>) {
  const rest = ({ x, y, z, turn, face }: ClayMark): ClayMark => ({ x, y, z, turn, face });
  for (const marks of Object.values(cast)) {
    marks.agent ??= rest(marks.clean);
    marks.when ??= rest(marks.agent);
    marks.install ??= rest(marks.when);
  }
  return cast;
}

const PANEL_Z = -1.3;
const LAST = ['agent', 'when', 'install'];

export const WORLD: ClayWorld = {
  meta: { set: { size: 8.6, shadowSize: 5.5 }, lens: { focus: 0.44, band: 0.33, blur: 1.9, vignette: 0.15 } },
  light: {
    morning: 'morning',
    spawn: 'studio',
    bloat: HEAT,
    crash: OUTAGE,
    scan: REVEAL,
    clean: 'studio',
    agent: REVEAL,
    when: 'studio',
    install: DUSK_LAMP,
  },
  cast: carry({
    disk: {
      morning: mark([0.38, 0, 0.06, 0, -8]),
      spawn: mark([0.38, 0, 0.06, 0, -4]),
      bloat: mark([0.38, 0, 0.06, -2, 0]),
      crash: mark([0.38, 0, 0.06, -4, 3]),
      scan: hop([0.38, 0, 0.06, 0, -6], 'lift', 1.4),
      clean: mark([0.38, 0, 0.06, 0, -6]),
      install: mark([0.38, 0, 0.06, 0, -8]),
    },
    ag1: {
      morning: mark(OFF_LEFT(0.55)),
      spawn: hop([-0.74, 0, 0.54, 0, 26], 'ag1', 1.25),
      bloat: mark([-0.82, 0, 0.6, -9, 22]),
      crash: mark([-0.84, 0, 0.62, -16, 18]),
      scan: mark([-0.74, 0, 0.54, 0, 24]),
      clean: hop([-0.68, 0, 0.5, 2, 20], 'kept', 1.35),
      agent: hop([-0.7, 0, 0.56, 0, 16], 'run', 1.3),
      install: mark([-0.64, 0, 0.48, 0, 24]),
    },
    ag2: {
      morning: mark(OFF_LEFT(0.88)),
      spawn: hop([-0.26, 0, 0.88, 0, 14], 'ag2', 1.25),
      bloat: mark([-0.32, 0, 0.94, -8, 10]),
      crash: mark([-0.34, 0, 0.96, -15, 6]),
      scan: mark([-0.26, 0, 0.86, 0, 14]),
      clean: hop([-0.22, 0, 0.82, -2, 12], 'kept', 1.4),
      agent: hop([-0.18, 0, 0.86, 0, 10], 'pass', 1.3),
      install: mark([-0.2, 0, 0.8, 0, 14]),
    },
    ag3: {
      morning: mark(OFF_RIGHT(0.84)),
      spawn: hop([0.96, 0, 0.42, 0, -14], 'ag3', 1.25),
      bloat: mark([1.02, 0, 0.46, 8, -10]),
      crash: mark([1.04, 0, 0.48, 15, -6]),
      scan: mark([0.96, 0, 0.42, 0, -14]),
      clean: hop([0.92, 0, 0.38, 2, -12], 'kept', 1.4),
      agent: hop([0.96, 0, 0.42, 0, -16], 'pass', 1.35),
      when: hop([0.9, 0, 0.5, 0, -6], 'error', 1.3),
      install: mark([0.9, 0, 0.36, 0, -14]),
    },
    ag4: {
      morning: mark(OFF_RIGHT(0.45)),
      spawn: hop([1.36, 0, 0.36, 0, -24], 'ag4', 1.25),
      bloat: mark([1.44, 0, 0.4, 10, -20]),
      crash: mark([1.46, 0, 0.42, 17, -16]),
      scan: mark([1.36, 0, 0.36, 0, -24]),
      clean: hop([1.3, 0, 0.32, -2, -22], 'kept', 1.35),
      agent: hop([1.34, 0, 0.38, 0, -26], 'pass', 1.4),
      install: mark([1.28, 0, 0.3, 0, -24]),
    },
    mods: {
      morning: mark(OFF_UP(1.18, -0.52)),
      spawn: drop([1.18, 0, -0.52, -5, -14], 'mods', 1.15),
      bloat: mark([1.08, 0, -0.44, -7, -12]),
      crash: mark([1.08, 0, -0.44, -7, -12]),
      scan: hop([-0.46, 1.34, -0.52, 0, 8], 'lift', 1.4),
      clean: hop(DISH_SLOTS.mods, 'w1', 1.25),
      install: mark(DISH_SLOTS.mods),
    },
    targ: {
      morning: mark(OFF_UP(0.02, 0.04)),
      spawn: mark(OFF_UP(0.02, 0.04)),
      bloat: drop([0.04, 0.8, 0.06, 11, 10], 'targ', 1.05),
      crash: mark([0.04, 0.8, 0.06, 13, 10]),
      scan: hop([-0.02, 1.34, -0.52, 0, 4], 'lift', 1.4),
      clean: hop(DISH_SLOTS.targ, 'w2', 1.25),
      install: mark(DISH_SLOTS.targ),
    },
    xcode: {
      morning: mark(OFF_UP(0.76, 0.04)),
      spawn: mark(OFF_UP(0.76, 0.04)),
      bloat: drop([0.74, 0.8, 0.06, -12, -10], 'xcode', 1.05),
      crash: mark([0.74, 0.8, 0.06, -14, -10]),
      scan: hop([0.42, 1.34, -0.52, 0, 0], 'lift', 1.4),
      clean: hop(DISH_SLOTS.xcode, 'w3', 1.25),
      install: mark(DISH_SLOTS.xcode),
    },
    pods: {
      morning: mark(OFF_UP(0.68, 0.02)),
      spawn: mark(OFF_UP(0.68, 0.02)),
      bloat: drop([0.68, 1.28, 0.04, -16, 14], 'pods', 1.05),
      crash: mark([0.68, 1.28, 0.04, -18, 14]),
      scan: hop([0.86, 1.34, -0.52, 0, -5], 'lift', 1.4),
      clean: hop(DISH_SLOTS.pods, 'w4', 1.25),
      install: mark(DISH_SLOTS.pods),
    },
    grad: {
      morning: mark(OFF_UP(0.1, 0.02)),
      spawn: mark(OFF_UP(0.1, 0.02)),
      bloat: drop([0.1, 1.28, 0.04, 17, -12], 'grad', 1.05),
      crash: mark([0.1, 1.28, 0.04, 19, -12]),
      scan: hop([1.28, 1.34, -0.52, 0, -10], 'lift', 1.4),
      clean: hop(DISH_SLOTS.grad, 'w5', 1.25),
      install: mark(DISH_SLOTS.grad),
    },
    sim: {
      morning: mark(OFF_UP(0.39, 0.0)),
      spawn: mark(OFF_UP(0.39, 0.0)),
      bloat: drop([0.39, 1.66, 0.0, 6, 4], 'sim', 1.0),
      crash: mark([0.39, 1.66, 0.0, 8, 4]),
      scan: hop([0.2, 1.76, -0.54, 0, 2], 'lift', 1.4),
      clean: hop(DISH_SLOTS.sim, 'w5', 1.25),
      install: mark(DISH_SLOTS.sim),
    },
    dirty: {
      morning: mark(OFF_UP(1.52, -0.1)),
      spawn: mark(OFF_UP(1.52, -0.1)),
      bloat: drop([1.52, 0, -0.08, -6, -18], 'dirty', 1.05),
      crash: mark([1.52, 0, -0.08, -8, -18]),
      scan: mark([1.52, 0, -0.08, 0, -16]),
      clean: hop([1.44, 0, -0.02, 0, -12], 'kept', 1.25),
      install: mark([1.44, 0, -0.02, 0, -14]),
    },
    err: {
      morning: mark(OFF_UP(0.36, 1.2)),
      spawn: mark(OFF_UP(0.36, 1.2)),
      bloat: mark(OFF_UP(0.36, 1.2)),
      crash: drop([0.36, 0, 1.2, -3, 0], 'err', 0.95),
      scan: hop([0.66, 1.76, -0.54, 0, -4], 'lift', 1.35),
      clean: hop(DISH_SLOTS.err, 'w5', 1.25),
      install: mark(DISH_SLOTS.err),
    },
    cmd: {
      morning: mark(OFF_LEFT(0.18)),
      spawn: mark(OFF_LEFT(0.18)),
      bloat: mark(OFF_LEFT(0.18)),
      crash: mark(OFF_LEFT(0.18)),
      scan: hop([-0.78, 0, 0.14, 0, 22], 'cmd', 1.25),
      clean: mark([-0.78, 0, 0.14, 0, 22]),
      when: hop([-0.74, 0, 0.2, 0, 14], 'you', 1.25),
      install: mark([-0.78, 0, 0.14, 0, 22]),
    },
    ring: {
      morning: mark(OFF_UP(1.52, -0.08)),
      spawn: mark(OFF_UP(1.52, -0.08)),
      bloat: mark(OFF_UP(1.52, -0.08)),
      crash: mark(OFF_UP(1.52, -0.08)),
      scan: drop([1.52, 0, -0.08, 0, -16], 'shield', 1.15),
      clean: hop([1.44, 0, -0.02, 0, -12], 'kept', 1.25),
      install: mark([1.44, 0, -0.02, 0, -14]),
    },
    badge: {
      morning: mark(OFF_UP(0.3, 1.3)),
      spawn: mark(OFF_UP(0.3, 1.3)),
      bloat: mark(OFF_UP(0.3, 1.3)),
      crash: mark(OFF_UP(0.3, 1.3)),
      scan: drop([0.3, 0, 1.3, 0, -4], 'stamp', 1.15),
      clean: mark([0.3, 0, 1.3, 0, -4]),
      install: mark([0.3, 0, 1.3, 0, -4]),
    },
    hook: {
      morning: mark(OFF_LEFT(0.45)),
      spawn: mark(OFF_LEFT(0.45)),
      bloat: mark(OFF_LEFT(0.45)),
      crash: mark(OFF_LEFT(0.45)),
      scan: mark(OFF_LEFT(0.45)),
      clean: mark(OFF_LEFT(0.45)),
      agent: hop([-0.46, 0, 0.42, 0, 18], 'hook', 1.25),
      when: hop([-0.42, 0, 0.5, 0, 8], 'open', 1.25),
      install: mark([-0.46, 0, 0.42, 0, 18]),
    },
    again: {
      morning: mark(OFF_UP(0.38, 0.06)),
      spawn: mark(OFF_UP(0.38, 0.06)),
      bloat: mark(OFF_UP(0.38, 0.06)),
      crash: mark(OFF_UP(0.38, 0.06)),
      scan: mark(OFF_UP(0.38, 0.06)),
      clean: mark(OFF_UP(0.38, 0.06)),
      agent: drop([0.38, 0.82, 0.06, -3, 0], 'fail', 0.95),
    },
  }),

  build({ THREE, kit, scene, camera, aspect }) {
    const { sd, op, piece, bead } = kit;
    const fit = (a: number) =>
      void kit.frame(camera, a, {
        target: [-1.36, 1.78, 0],
        dir: [0, 0.38, 1],
        width: 9.6,
        height: 5.9,
        fov: 30,
        tallTarget: [0.42, 2.72, 0],
        tallDir: [0, 0.44, 1],
        tallWidth: 4.85,
        tallHeight: 7.85,
        tallFov: 33,
      });
    fit(aspect);

    const CLOSE = { hand: 1, grip: 0.35 };
    const group = (note: number, ...parts: Object3D[]) => {
      const all = new THREE.Group();
      all.add(...parts);
      all.userData.note = note;
      scene.add(all);
      return all;
    };

    // Rectangular beveled terracotta-kraft studio workbench slab with front lip & unobstructed front-right Reclaim Dish
    const deskSlab = op.carve(
      0.055,
      op.blend(
        0.08,
        sd.box(DESK.x, -0.32, DESK.z, 2.48, 0.32, 1.56, 0.2),
        sd.box(DESK.x, -0.06, DESK.z + 1.48, 2.42, 0.08, 0.1, 0.05),
      ),
      sd.cylinder(DISH.x, 0.05, DISH.z, 0.33, 0.11, 0.05),
    );
    const bench = piece(
      deskSlab,
      [DESK.x - 2.65, -0.72, DESK.z - 1.75, DESK.x + 2.65, 0.12, DESK.z + 1.75],
      0xd9b082,
      { seed: 2, detail: 15, lumps: 0.52, flats: 14, floor: AFLOAT, material: { scale: 2.3, wax: 0.35 } },
    );
    bench.position.y = 0.01;

    // Pressed stoneware Reclaim Dish rim at front-right (`x: 1.08, z: 0.84`), visible from `scan` through `install`!
    const dishRim = piece(
      op.move(sd.torus(0, 0, 0, 0.33, 0.042), DISH.x, 0.042, DISH.z),
      [DISH.x - 0.44, -0.04, DISH.z - 0.44, DISH.x + 0.44, 0.13, DISH.z + 0.44],
      0x68b888,
      { seed: 3, detail: 56 },
    );
    scene.add(bench, dishRim);

    // Physical stoneware Sorting Bridge / Weigh-Shelf that rises behind Platter on `scan.lift` so bloat never levitates in thin air!
    const shelfGroup = new THREE.Group();
    const shelfPlank = piece(
      op.blend(
        0.05,
        sd.box(0.42, 1.24, -0.52, 1.18, 0.075, 0.32, 0.05),
        sd.cylinder(-0.48, 0.62, -0.56, 0.085, 0.62, 0.03),
        sd.cylinder(1.32, 0.62, -0.56, 0.085, 0.62, 0.03),
      ),
      [-0.86, 0, -0.92, 1.7, 1.38, -0.14],
      0xc79e72,
      { seed: 46, detail: 28, flats: 10 },
    );
    const safeStrip = piece(
      sd.capsule([-0.96, 1.25, -0.19], [1.8, 1.25, -0.19], 0.048),
      [-1.08, 1.15, -0.28, 1.92, 1.35, -0.1],
      0x52c484,
      { seed: 47, detail: 52 },
    );
    shelfGroup.add(shelfPlank, safeStrip);
    scene.add(shelfGroup);

    // Ceramic desk mug on the left (`x: -1.14, z: -0.18`), well clear of the back-center studio lamp!
    const mugCup = op.carve(
      0.028,
      sd.cylinder(0, 0.23, 0, 0.22, 0.22, 0.045),
      sd.cylinder(0, 0.28, 0, 0.165, 0.2, 0.028),
    );
    const mugHandle = sd.coil(
      [
        [-0.2, 0.33, 0],
        [-0.33, 0.27, 0],
        [-0.32, 0.14, 0],
        [-0.2, 0.11, 0],
      ],
      0.034,
    );
    const mugMesh = piece(
      op.blend(0.03, mugCup, mugHandle),
      [-0.42, 0, -0.3, 0.3, 0.5, 0.3],
      0xf5ebd6,
      { seed: 4, detail: 64, material: CLOSE },
    );
    const coffee = new THREE.Mesh(
      new THREE.CylinderGeometry(0.156, 0.156, 0.05, 24),
      kit.clay(0x2e190e, { shine: 0.9, scale: 1.8 }),
    );
    coffee.position.set(0, 0.425, 0);
    const mugPivot = new THREE.Group();
    mugPivot.add(mugMesh, coffee);
    mugPivot.rotation.x = 0.14;
    const mug = new THREE.Group();
    mug.add(mugPivot);
    mug.position.set(-1.14, 0, -0.16);
    scene.add(mug);

    const steamBlob = piece(
      sd.ellipsoid(0, 0, 0, 0.085, 0.072, 0.072),
      [-0.13, -0.11, -0.11, 0.13, 0.11, 0.11],
      0xfffaf0,
      { seed: 5, detail: 64, floor: AFLOAT },
    );
    steamBlob.castShadow = false;
    const steams = [0, 1, 2].map(() => {
      const puff = steamBlob.clone();
      puff.castShadow = false;
      scene.add(puff);
      return puff;
    });

    // Studio gooseneck lamp positioned back-center-right (`x: -0.15, z: -1.12`) aimed warmly across Platter & critters!
    const lampStem = op.blend(
      0.04,
      sd.cylinder(0, 0.06, 0, 0.24, 0.06, 0.04),
      sd.coil(
        [
          [0, 0.1, 0],
          [-0.05, 0.85, -0.06],
          [0.14, 1.56, 0.1],
          [0.36, 1.66, 0.28],
        ],
        0.044,
        0.036,
      ),
      op.move(op.rotateX(op.rotateZ(sd.cone(0, 0, 0, 0.26, 0.09, 0.25, 0.04), -0.35), 0.35), 0.42, 1.48, 0.36),
    );
    const lampStand = piece(
      lampStem,
      [-0.36, 0, -0.34, 0.82, 1.82, 0.74],
      0x3a4558,
      { seed: 6, detail: 44 },
    );
    lampStand.position.set(-0.22, 0, -1.12);
    const lampBulb = new THREE.Mesh(
      new THREE.SphereGeometry(0.115, 20, 16),
      new THREE.MeshBasicMaterial({ color: 0xffe49c }),
    );
    lampBulb.position.set(0.2, 1.46, -0.74);
    // The canvas is see-through, where added light would leave a black rim: this glow fades by its own opacity
    const lampHalo = new THREE.Mesh(
      new THREE.SphereGeometry(0.62, 32, 24),
      new THREE.ShaderMaterial({
        transparent: true,
        depthWrite: false,
        uniforms: { light: { value: new THREE.Color(0xffd27a) } },
        vertexShader: `varying vec3 facing; varying vec3 toEye;
          void main() { vec4 at = modelViewMatrix * vec4(position, 1.0); facing = normalize(normalMatrix * normal); toEye = normalize(-at.xyz); gl_Position = projectionMatrix * at; }`,
        fragmentShader: `uniform vec3 light; varying vec3 facing; varying vec3 toEye;
          void main() { float middle = max(0.0, dot(normalize(facing), normalize(toEye))); gl_FragColor = vec4(light, 0.62 * pow(middle, 3.2)); }`,
      }),
    );
    lampHalo.position.copy(lampBulb.position);
    const lampPoint = new THREE.PointLight(0xffb85c, 0, 5.6, 1.6);
    lampPoint.position.set(0.35, 1.38, -0.25);
    scene.add(lampStand, lampBulb, lampHalo, lampPoint);

    // The terminal of the whole story: a clay monitor whose screen is the `.term` of the page
    const PANEL = { wide: 2.7, bezel: 0.1, deep: 0.13 };
    const panelBody = piece(
      op.blend(
        0.04,
        sd.box(0, 0, -PANEL.deep, PANEL.wide / 2 + PANEL.bezel, 0.5 + PANEL.bezel, PANEL.deep, 0.09),
        sd.box(0, 0, -PANEL.deep * 2, PANEL.wide / 2 - 0.3, 0.3, PANEL.deep, 0.1),
      ),
      [-PANEL.wide / 2 - 0.2, -0.7, -0.55, PANEL.wide / 2 + 0.2, 0.7, 0.1],
      0xe9d9ba,
      { seed: 91, detail: 34, lumps: 0.7, flats: 8, floor: AFLOAT, material: CLOSE },
    );
    const panelStem = piece(sd.cylinder(0, 0.5, 0, 0.13, 0.5, 0.03), [-0.18, 0, -0.18, 0.18, 1.02, 0.18], 0xd3bf9b, {
      seed: 92,
      detail: 44,
    });
    scene.add(panelBody, panelStem);

    // Hero character: Platter (morphable clay SSD buddy with separate happy smile vs strained frown, and sleep lids vs wince `> <` lids!)
    const diskTorso = op.blend(
      0.08,
      sd.box(0, 0.46, 0, 0.54, 0.36, 0.36, 0.15),
      sd.ellipsoid(-0.24, 0.07, 0.08, 0.15, 0.08, 0.19),
      sd.ellipsoid(0.24, 0.07, 0.08, 0.15, 0.08, 0.19),
      sd.capsule([-0.52, 0.44, 0.04], [-0.66, 0.31, 0.14], 0.07, 0.055),
      sd.capsule([0.52, 0.44, 0.04], [0.66, 0.31, 0.14], 0.07, 0.055),
    );
    const diskBody = new THREE.Group();
    const diskMesh = piece(
      diskTorso,
      [-0.78, 0, -0.46, 0.78, 0.9, 0.48],
      0xeae1cf,
      { seed: 10, detail: 56, flats: 10, material: CLOSE },
    );
    const smileMouth = piece(
      sd.coil(
        [
          [-0.11, 0.44, 0.365],
          [0, 0.39, 0.375],
          [0.11, 0.44, 0.365],
        ],
        0.02,
      ),
      [-0.16, 0.34, 0.31, 0.16, 0.5, 0.43],
      0x352c25,
      { seed: 11, detail: 120, lumps: 0.2, dents: 0 },
    );
    const strainMouth = piece(
      sd.coil(
        [
          [-0.12, 0.38, 0.365],
          [-0.04, 0.43, 0.375],
          [0.04, 0.39, 0.375],
          [0.12, 0.43, 0.365],
        ],
        0.021,
      ),
      [-0.17, 0.33, 0.31, 0.17, 0.49, 0.43],
      0x352c25,
      { seed: 15, detail: 120, lumps: 0.2, dents: 0 },
    );
    const faceplate = piece(
      sd.box(0, 0.24, 0.34, 0.38, 0.08, 0.045, 0.03),
      [-0.44, 0.12, 0.26, 0.44, 0.36, 0.42],
      0x2a3342,
      { seed: 16, detail: 72 },
    );
    const pipMats = [0, 1, 2, 3, 4].map(() => kit.clay(0x56c288, { shine: 0.7 }));
    const pips = pipMats.map((mat, i) => {
      const pip = new THREE.Mesh(new THREE.SphereGeometry(0.038, 16, 12), mat);
      pip.scale.z = 0.55;
      pip.position.set(-0.24 + i * 0.12, 0.24, 0.385);
      return pip;
    });
    const diskEyes = [-1, 1].map((side) => {
      const eye = kit.eye(0.082);
      eye.position.set(side * 0.17, 0.58, 0.33);
      eye.rotation.y = side * 0.1;
      return eye;
    });
    // Peaceful `◡ ◡` curved sleep eyelids for blinks and `install`
    const sleepLids = [-1, 1].map((side) => {
      const lid = piece(
        sd.coil(
          [
            [-0.065, 0.015, 0],
            [0, -0.024, 0.02],
            [0.065, 0.015, 0],
          ],
          0.02,
        ),
        [-0.1, -0.06, -0.04, 0.1, 0.06, 0.06],
        0x352c25,
        { seed: 12 + side, detail: 120, lumps: 0.2, dents: 0 },
      );
      lid.position.set(side * 0.17, 0.575, 0.375);
      return lid;
    });
    // Strained `> <` chevron wince lids for `bloat` crushing and `crash`!
    const winceLids = [-1, 1].map((side) => {
      const innerX = -side * 0.055;
      const outerX = side * 0.06;
      const lid = piece(
        op.union(
          sd.capsule([outerX, 0.038, 0], [innerX, 0, 0.02], 0.02),
          sd.capsule([innerX, 0, 0.02], [outerX, -0.038, 0], 0.02),
        ),
        [-0.1, -0.08, -0.04, 0.1, 0.08, 0.06],
        0x352c25,
        { seed: 18 + side, detail: 120, lumps: 0.2, dents: 0 },
      );
      lid.position.set(side * 0.17, 0.58, 0.378);
      return lid;
    });
    diskBody.add(diskMesh, smileMouth, strainMouth, faceplate, ...pips, ...diskEyes, ...sleepLids, ...winceLids);
    const disk = group(0, diskBody);

    // Four clay worktree agent critters with forked git-branch antennae (two prongs + commit beads!)
    const agentColors = [0xe56b55, 0x4f93c2, 0xe8b63e, 0x8e6db8];
    const BLINK_PERIODS = [5.3, 7.1, 6.2, 8.4];
    const BLINK_OFFSETS = [1.1, 4.3, 2.7, 6.1];
    const critterInner: Group[] = [];
    const critterEyes: Object3D[][] = [];
    const critterLids: Object3D[][] = [];
    const makeAgent = (i: number, color: number) => {
      const bodyShape = op.blend(
        0.045,
        sd.ellipsoid(0, 0.2, 0, 0.2, 0.19, 0.19),
        // Git-branch Y-fork antenna on top of each agent!
        sd.capsule([0, 0.35, 0], [0, 0.44, 0], 0.026, 0.022),
        sd.capsule([0, 0.43, 0], [-0.075, 0.52, 0], 0.02, 0.018),
        sd.capsule([0, 0.43, 0], [0.075, 0.54, 0], 0.02, 0.018),
        sd.sphere(-0.08, 0.53, 0, 0.042),
        sd.sphere(0.08, 0.55, 0, 0.042),
        sd.ellipsoid(-0.09, 0.04, 0.06, 0.07, 0.04, 0.09),
        sd.ellipsoid(0.09, 0.04, 0.06, 0.07, 0.04, 0.09),
      );
      const inner = new THREE.Group();
      const mesh = piece(bodyShape, [-0.28, 0, -0.26, 0.28, 0.64, 0.28], color, {
        seed: 20 + i,
        detail: 68,
        material: CLOSE,
      });
      const eyes = [-1, 1].map((side) => {
        const eye = kit.eye(0.046);
        eye.position.set(side * 0.072, 0.24, 0.165);
        eye.rotation.y = side * 0.14;
        return eye;
      });
      const lids = [-1, 1].map((side) => {
        const lid = new THREE.Mesh(new THREE.BoxGeometry(0.07, 0.02, 0.03), bead(0x2b221e));
        lid.position.set(side * 0.072, 0.24, 0.185);
        return lid;
      });
      inner.add(mesh, ...eyes, ...lids);
      critterInner.push(inner);
      critterEyes.push(eyes);
      critterLids.push(lids);
      return group(i + 1, inner);
    };
    const [ag1, ag2, ag3, ag4] = agentColors.map((c, i) => makeAgent(i, c));

    // Morphable bloat lumps: each wrapped in a child group so `bloat` can lower them with Platter's crushed top and `clean` can squeeze-morph them into glossy mint pebbles that stay in the front Reclaim Dish!
    const morphShapes: Record<string, Group> = {};
    const wrapMorph = (id: string, note: number, lumpMesh: Object3D, pelletColor: number) => {
      const lumpWrap = new THREE.Group();
      lumpWrap.add(lumpMesh);
      const pellet = piece(
        sd.ellipsoid(0, 0.075, 0, 0.105, 0.075, 0.105),
        [-0.14, 0, -0.14, 0.14, 0.18, 0.14],
        pelletColor,
        { seed: 80 + note, detail: 72, lumps: 0.25, material: { shine: 0.65 } },
      );
      pellet.visible = false;
      const holder = new THREE.Group();
      holder.add(lumpWrap, pellet);
      holder.userData = { lumpWrap, pellet };
      morphShapes[id] = holder;
      return group(note % 7, holder);
    };

    // Four clustered sub-packages on `mods` matching the 4 worktree critters ("Each clones its own packages")!
    const mods = wrapMorph(
      'mods',
      1,
      piece(
        op.blend(
          0.08,
          sd.ellipsoid(0, 0.24, 0, 0.36, 0.24, 0.3),
          sd.box(-0.22, 0.38, 0.08, 0.15, 0.14, 0.14, 0.05),
          sd.box(0.22, 0.36, 0.06, 0.15, 0.14, 0.14, 0.05),
          sd.box(-0.14, 0.42, -0.14, 0.14, 0.13, 0.13, 0.05),
          sd.box(0.16, 0.4, -0.14, 0.14, 0.13, 0.13, 0.05),
        ),
        [-0.5, 0, -0.4, 0.5, 0.64, 0.4],
        0x448996,
        { seed: 31, lumps: 1.4, dents: 4, material: CLOSE },
      ),
      0x58c488,
    );

    const targ = wrapMorph(
      'targ',
      2,
      piece(
        op.blend(
          0.07,
          sd.cylinder(0, 0.22, 0, 0.31, 0.2, 0.08),
          sd.box(0, 0.22, 0, 0.38, 0.14, 0.12, 0.05),
          sd.box(0, 0.22, 0, 0.12, 0.14, 0.38, 0.05),
        ),
        [-0.44, 0, -0.44, 0.44, 0.48, 0.44],
        0xd9603b,
        { seed: 32, lumps: 1.3, dents: 3, material: CLOSE },
      ),
      0x6ed49c,
    );

    const xcode = wrapMorph(
      'xcode',
      3,
      piece(
        op.folds(sd.box(0, 0.24, 0, 0.33, 0.22, 0.27, 0.09), [1, 0.3, 0], 0.24, 0.035, 3),
        [-0.44, 0, -0.36, 0.44, 0.52, 0.36],
        0x4d7cc2,
        { seed: 33, lumps: 1.3, dents: 3, material: CLOSE },
      ),
      0x50b87e,
    );

    const errBlock = piece(
      op.carve(
        0.02,
        sd.box(0, 0.22, 0, 0.4, 0.21, 0.25, 0.065),
        op.union(
          sd.capsule([0, 0.32, 0.25], [0, 0.19, 0.25], 0.034),
          sd.sphere(0, 0.11, 0.25, 0.036),
        ),
      ),
      [-0.48, 0, -0.32, 0.48, 0.48, 0.32],
      0xc93b3b,
      { seed: 37, detail: 64, material: CLOSE },
    );
    // The second full disk, weeks later. This time it is the agent that clears it.
    const again = wrapMorph('again', 1, errBlock.clone(), 0x5cc78c);

    const pods = wrapMorph(
      'pods',
      4,
      piece(
        op.blend(
          0.09,
          sd.ellipsoid(-0.14, 0.18, 0, 0.2, 0.18, 0.2),
          sd.ellipsoid(0.14, 0.2, 0.04, 0.21, 0.19, 0.19),
          sd.ellipsoid(0, 0.34, -0.02, 0.18, 0.16, 0.17),
        ),
        [-0.4, 0, -0.32, 0.4, 0.56, 0.32],
        0xbe4f75,
        { seed: 34, lumps: 1.4, material: CLOSE },
      ),
      0x76d9a3,
    );

    const grad = wrapMorph(
      'grad',
      5,
      piece(
        op.blend(
          0.08,
          sd.ellipsoid(0, 0.2, 0, 0.28, 0.2, 0.24),
          sd.coil(
            [
              [-0.18, 0.32, 0.1],
              [0.05, 0.44, 0.12],
              [0.22, 0.34, 0.04],
            ],
            0.075,
            0.045,
          ),
        ),
        [-0.38, 0, -0.32, 0.38, 0.56, 0.32],
        0x71944e,
        { seed: 35, lumps: 1.3, material: CLOSE },
      ),
      0x5cc78c,
    );

    const sim = wrapMorph(
      'sim',
      6,
      piece(
        sd.box(0, 0.18, 0, 0.3, 0.17, 0.24, 0.08),
        [-0.38, 0, -0.32, 0.38, 0.42, 0.32],
        0x736c8a,
        { seed: 36, lumps: 1.4, dents: 4 },
      ),
      0x68cf96,
    );

    const err = wrapMorph('err', 0, errBlock, 0x56c085);

    // Dirty worktree folder (`wip branch`) with a bright green branch sprout — NEVER deleted!
    const folderBase = piece(
      op.union(
        sd.box(0, 0.17, 0, 0.3, 0.16, 0.21, 0.05),
        sd.box(-0.12, 0.33, -0.04, 0.13, 0.065, 0.08, 0.03),
      ),
      [-0.38, 0, -0.3, 0.38, 0.44, 0.3],
      0xe6a94e,
      { seed: 38, detail: 60, material: CLOSE },
    );
    const sprout = piece(
      op.blend(
        0.03,
        sd.capsule([0, 0.31, 0], [0, 0.52, 0], 0.03),
        sd.ellipsoid(0.09, 0.51, 0, 0.09, 0.045, 0.055),
        sd.ellipsoid(-0.08, 0.46, 0, 0.075, 0.04, 0.05),
      ),
      [-0.2, 0.26, -0.12, 0.22, 0.62, 0.12],
      0x46ad68,
      { seed: 39, detail: 84 },
    );
    const dirty = group(4, folderBase, sprout);

    // Golden safety ring (◆ held tier) crowning `dirty`
    const ringTorus = piece(
      op.move(sd.torus(0, 0, 0, 0.45, 0.05), 0, 0.055, 0),
      [-0.56, -0.02, -0.56, 0.56, 0.15, 0.56],
      0xf2b632,
      { seed: 40, detail: 56 },
    );
    const gem = piece(
      op.move(op.rotateZ(sd.box(0, 0, 0, 0.085, 0.085, 0.05, 0.02), Math.PI / 4), 0, 0.16, 0.45),
      [-0.18, 0.02, 0.34, 0.18, 0.32, 0.56],
      0xffdc73,
      { seed: 41, detail: 84 },
    );
    const ring = group(5, ringTorus, gem);

    // 35°-tilted stoneware Terminal Console Slate (`>_`) so the visitor sees the human CLI terminal facing the camera!
    const cmdTilt = new THREE.Group();
    const keycapBase = piece(
      op.blend(
        0.04,
        sd.box(0, 0.13, 0, 0.42, 0.12, 0.32, 0.065),
        sd.box(0, 0.24, -0.02, 0.35, 0.075, 0.25, 0.045),
      ),
      [-0.5, 0, -0.4, 0.5, 0.38, 0.4],
      0x242e3d,
      { seed: 42, detail: 62, material: CLOSE },
    );
    const promptGlyph = piece(
      op.union(
        sd.coil(
          [
            [-0.16, 0.33, -0.08],
            [-0.03, 0.33, 0.0],
            [-0.16, 0.33, 0.08],
          ],
          0.026,
        ),
        sd.capsule([0.04, 0.33, 0.08], [0.18, 0.33, 0.08], 0.026),
      ),
      [-0.24, 0.26, -0.16, 0.24, 0.4, 0.18],
      0xf7cf59,
      { seed: 43, detail: 110 },
    );
    cmdTilt.add(keycapBase, promptGlyph);
    cmdTilt.rotation.x = 0.52;
    cmdTilt.position.y = 0.08;
    const cmd = group(2, cmdTilt);

    // 4-way Agent Hook Hub with 4 colored connector beads matching the 4 worktree critters!
    const hookInner = new THREE.Group();
    const hookBody = piece(
      op.blend(
        0.04,
        sd.cylinder(0, 0.12, 0, 0.25, 0.11, 0.055),
        sd.torus(0, 0.24, 0, 0.12, 0.036),
      ),
      [-0.32, 0, -0.32, 0.32, 0.34, 0.32],
      0x45a876,
      { seed: 44, detail: 68, material: CLOSE },
    );
    const hookPins = agentColors.map((c, i) => {
      const ang = (i / 4) * Math.PI * 2 + 0.4;
      const pin = new THREE.Mesh(new THREE.SphereGeometry(0.045, 14, 12), bead(c));
      pin.position.set(Math.cos(ang) * 0.23, 0.16, Math.sin(ang) * 0.23);
      return pin;
    });
    hookInner.add(hookBody, ...hookPins);
    hookInner.rotation.x = 0.32;
    const hook = group(3, hookInner);

    // Embossed `[DEV]` brass-clay seal tilted 32° toward camera so `DEV` reads sharply in every frame from `scan` onward!
    const badgeTilt = new THREE.Group();
    const sealBase = piece(
      sd.cylinder(0, 0.11, 0, 0.38, 0.105, 0.055),
      [-0.45, 0, -0.45, 0.45, 0.26, 0.45],
      0xf2be38,
      { seed: 45, detail: 58, material: CLOSE },
    );
    const sealLetters = kit.text('DEV', 0x1b2330, { size: 0.185, weight: 0.115 });
    sealLetters.rotation.x = -Math.PI / 2;
    sealLetters.position.set(0, 0.22, 0.06);
    badgeTilt.add(sealBase, sealLetters);
    badgeTilt.rotation.x = 0.54;
    badgeTilt.position.y = 0.11;
    const badge = group(6, badgeTilt);

    // Large high-contrast glossy cyan-pearl sweat drop on `crash.sweat`
    const sweatDrop = piece(
      sd.drop(0, 0, 0, 0.095, 0.025, 0.21),
      [-0.14, -0.08, -0.14, 0.14, 0.26, 0.14],
      0x8fe0ff,
      { seed: 51, detail: 96, floor: AFLOAT, material: { shine: 0.95 } },
    );
    (sweatDrop.material as { emissive?: { set(c: number): void } }).emissive?.set(0x285670);
    sweatDrop.castShadow = false;
    scene.add(sweatDrop);

    const many = (first: Mesh, count: number) =>
      Array.from({ length: count }, () => {
        const copy = first.clone();
        copy.castShadow = false;
        scene.add(copy);
        return copy;
      });
    const redSparks = many(
      piece(
        sd.capsule([0, 0, 0], [0, 0.17, 0], 0.044, 0.026),
        [-0.08, -0.05, -0.08, 0.08, 0.23, 0.08],
        0xe34c3b,
        { seed: 48, detail: 80, floor: AFLOAT },
      ),
      8,
    );
    const goldSparks = many(
      piece(
        sd.ellipsoid(0, 0, 0, 0.068, 0.1, 0.048),
        [-0.1, -0.13, -0.08, 0.1, 0.13, 0.08],
        0xffe17d,
        { seed: 49, detail: 80, floor: AFLOAT },
      ),
      10,
    );
    const stars = many(
      piece(
        sd.ellipsoid(0, 0, 0, 0.065, 0.065, 0.04),
        [-0.1, -0.1, -0.08, 0.1, 0.1, 0.08],
        0xfff0c2,
        { seed: 50, detail: 80, floor: AFLOAT },
      ),
      12,
    );
    stars.forEach((star, i) => star.position.set(((i * 3.83) % 9.4) - 4.3, 1.55 + ((i * 1.61) % 2.7), -4.8));
    (stars[0].material as { emissive?: { set(c: number): void } }).emissive?.set(0xa38e56);

    // Sculpted hand-pinched 3D clay bubbles with low emissive so real studio light & shadows model the clay lumps
    const bubbles = Object.fromEntries(
      Object.entries(SAYS).map(([id, { of, tip, ...cut }], i): [string, ClayBubble] => {
        const body = sculptBubble(kit, { ...cut, color: 0xfff7e6, seed: 60 + i * 3 });
        (body.material as { emissive?: { set(c: number): void } }).emissive?.set(0x110d08);
        scene.add(body);
        return [id, { body, of, tip }];
      }),
    );

    const WIPE_CUES: Record<string, string> = {
      mods: 'w1',
      targ: 'w2',
      xcode: 'w3',
      pods: 'w4',
      grad: 'w5',
      sim: 'w5',
      err: 'w5',
    };
    const STACK_ACTORS = ['targ', 'xcode', 'pods', 'grad', 'sim'] as const;

    /** The step each actor first shows up in. From there on it belongs to the desk. */
    const ENTERS: Record<string, string> = {
      ag1: 'spawn', ag2: 'spawn', ag3: 'spawn', ag4: 'spawn', mods: 'spawn',
      targ: 'bloat', xcode: 'bloat', pods: 'bloat', grad: 'bloat', sim: 'bloat', dirty: 'bloat',
      err: 'crash', cmd: 'scan', ring: 'scan', badge: 'scan', hook: 'agent', again: 'agent',
    };
    const order = Object.keys(WORLD.light);
    const stagedActors: Record<string, Object3D> = {
      ag1, ag2, ag3, ag4, mods, targ, xcode, pods, grad, sim, dirty, err, cmd, ring, badge, hook, again,
    };

    return {
      actors: {
        disk,
        ag1,
        ag2,
        ag3,
        ag4,
        mods,
        targ,
        xcode,
        pods,
        grad,
        sim,
        dirty,
        err,
        cmd,
        ring,
        badge,
        hook,
        again,
      },
      bubbles,
      panel: { body: panelBody, stem: panelStem, wide: PANEL.wide, z: PANEL_Z },
      resize: fit,
      play(story) {
        const step = story.step();

        // Hide off-stage waiting actors so nothing hovers behind mobile captions or leaks across jumps
        for (const [id, act] of Object.entries(stagedActors)) {
          const allowed = order.indexOf(step) >= order.indexOf(ENTERS[id]);
          const inBand = act.position.y > -0.5 && act.position.y < 2.75 && act.position.x > -2.05 && act.position.x < 2.85;
          act.children.forEach((child) => {
            child.visible = allowed && inBand;
          });
        }

        // Front-right Reclaim Dish rim stays visible from `scan` through `install` (full object continuity!)
        dishRim.visible = order.indexOf(step) >= order.indexOf('scan');

        // Physical stoneware Sorting Shelf rises in `scan` (`lift`), lights its mint check-strip on `safe`, and retracts in `clean`
        if (step === 'scan') {
          const liftSince = story.since('lift');
          const rise = liftSince < 0 ? 0 : Math.min(1, liftSince / 0.9);
          shelfGroup.visible = rise > 0.02;
          shelfGroup.position.y = -1.42 * (1 - kit.ease.out(rise));
          const safeSince = story.since('safe');
          safeStrip.visible = safeSince >= 0;
          if (safeStrip.visible) {
            safeStrip.scale.x = Math.max(0.05, kit.ease.back(Math.min(1, safeSince / 0.7)));
          }
        } else if (step === 'clean') {
          const retract = Math.min(1, Math.max(0, (story.since('w5') + 0.1) / 1.1));
          shelfGroup.visible = retract < 0.98;
          shelfGroup.position.y = -1.45 * kit.ease.inOut(retract);
          safeStrip.visible = true;
          safeStrip.scale.x = 1;
        } else {
          shelfGroup.visible = false;
        }

        // Mug coffee continuity & tipping empty on `bloat.groan`!
        coffee.visible = step === 'morning' || step === 'spawn';
        coffee.position.y = step === 'morning' ? 0.425 : 0.27;
        const humPulse = step === 'morning' ? story.pulse('hum', 1.4) : 0;
        const tipped =
          step === 'bloat'
            ? Math.min(1, Math.max(0, story.since('groan') / 0.6))
            : order.indexOf(step) > order.indexOf('bloat')
              ? 1
              : 0;
        mugPivot.rotation.z = -1.28 * kit.ease.back(tipped) + 0.06 * humPulse;
        mugPivot.position.y = 0.19 * Math.sin(tipped * Math.PI * 0.5);

        // Rising clay steam puffs in `morning` (`sip`) angling gently left/up into clear open sky!
        const sipSince = step === 'morning' ? story.sinceLast('sip') : -1;
        steams.forEach((puff, i) => {
          const age = sipSince >= 0 ? sipSince - i * 0.5 : -1;
          puff.visible = age >= 0 && age < 2.6;
          if (!puff.visible) return;
          const p = age / 2.6;
          puff.position.set(
            mug.position.x - 0.06 * age + 0.04 * Math.sin(age * 2.8 + i),
            0.54 + age * 0.34,
            mug.position.z + 0.04 * Math.cos(age * 2.2 + i),
          );
          puff.scale.setScalar(Math.max(0.06, Math.sin(p * Math.PI) * (1.2 - i * 0.16)));
        });

        // Platter dynamic squash: wake-up stretch in `morning`, progressive crushing in `bloat`, crushed in `crash`, un-squash in `scan`, deep cozy exhale in `install`!
        const blocked = step === 'agent' && story.since('fail') >= 0 && story.since('free') < 0;
        let squash = 1;
        if (step === 'morning') {
          const w = story.since('wake');
          if (w >= 0 && w < 1.6) {
            squash = w < 0.35 ? 1 - 0.15 * Math.sin((w / 0.35) * Math.PI) : 1 + 0.16 * Math.sin(((w - 0.35) / 1.25) * Math.PI);
          }
        } else if (step === 'bloat') {
          const count = (['targ', 'xcode', 'pods', 'grad', 'sim'] as const).filter((c) => story.since(c) >= 0).length;
          const sq = story.since('squash');
          const base = 1 - count * 0.055;
          squash = sq >= 0 ? 0.6 + 0.05 * Math.exp(-sq * 2.6) * Math.cos(sq * 9) : base;
        } else if (step === 'crash') {
          squash = 0.58;
        } else if (step === 'scan') {
          const lifted = story.since('lift');
          const held = story.since('hold');
          const stamped = story.since('stamp');
          squash = lifted < 0 ? 0.6 : held >= 0 && stamped < 0 ? 0.91 : 1 + 0.08 * story.pulse('stamp', 1.4);
        } else if (step === 'agent') {
          squash = blocked ? 0.76 : 1 + 0.1 * story.pulse('free', 1.4);
        } else if (step === 'install') {
          const s = story.since('sigh');
          if (s >= 0) {
            squash = s < 0.7 ? 1 + 0.09 * Math.sin((s / 0.7) * Math.PI) : 0.93 + 0.03 * Math.min(1, (s - 0.7) / 1.2);
          }
        }
        kit.squash(diskBody, squash);

        // Dynamically lower the bloat stack in `bloat` & `crash` (and before `scan.lift`) so blocks physically press into Platter's squashed top!
        const crushDrop =
          step === 'bloat' || step === 'crash' || (step === 'scan' && story.since('lift') < 0)
            ? -(1 - squash) * 0.82
            : 0;
        for (const id of STACK_ACTORS) {
          morphShapes[id].position.y = crushDrop;
        }

        // Platter mouth & eye expression: strained `> <` wince + worried mouth in `bloat`/`crash`, peaceful `◡ ◡` sleep lids in `install`!
        const strained =
          (step === 'bloat' && story.since('pods') >= 0) ||
          step === 'crash' ||
          blocked ||
          (step === 'scan' && story.since('lift') < 0);
        smileMouth.visible = !strained;
        strainMouth.visible = strained;

        const blink = (story.total() + 37) % 8.3;
        const peacefulSleep = step === 'install' && story.since('sigh') >= 0.5;
        const naturalBlink = !strained && !peacefulSleep && ((blink > 2.4 && blink < 2.66) || (blink > 6.1 && blink < 6.32));
        diskEyes.forEach((e) => (e.visible = !strained && !peacefulSleep && !naturalBlink));
        sleepLids.forEach((l) => (l.visible = peacefulSleep || naturalBlink));
        winceLids.forEach((l) => (l.visible = strained));

        // Platter belly LED capacity pips
        const activePips =
          step === 'morning'
            ? story.since('wake') >= 0
              ? 1
              : 0
            : step === 'spawn'
              ? 2
              : step === 'bloat'
                ? story.since('squash') >= 0
                  ? 5
                  : 4
                : step === 'crash'
                  ? 5
                  : step === 'scan'
                    ? story.since('lift') >= 0
                      ? 3
                      : 5
                    : step === 'clean'
                      ? story.since('w5') >= 0
                        ? 1
                        : 3
                      : blocked
                        ? 5
                        : step === 'agent'
                          ? 3
                          : 1;
        const pipHex =
          step === 'bloat' || step === 'crash' || blocked
            ? 0xe34a3b
            : step === 'spawn' || (step === 'scan' && activePips > 2)
              ? 0xf0ad35
              : 0x52c484;
        pips.forEach((pip, i) => {
          const lit = i < activePips;
          (pip.material as { color?: { setHex(c: number): void } }).color?.setHex(lit ? pipHex : 0x3b4557);
          const pulse = step === 'morning' && i === 0 ? 1 + 0.28 * story.pulse('wake', 1.5) : 1;
          pip.scale.set(pulse, pulse, 0.55 * pulse);
        });

        // Four worktree critters: smooth multi-pose slump in `crash.halt`, prime-period organic blinks, staggered wave cheer on `clean.kept` & `install.paste`!
        const haltSince = step === 'crash' ? story.since('halt') : -1;
        const slumpAmt = haltSince >= 0 ? Math.min(1, haltSince / 0.55) : blocked && story.since('hook') < 0 ? Math.min(1, story.since('fail') / 0.55) : 0;
        critterInner.forEach((inner, i) => {
          const hookSince = step === 'clean' ? story.since('kept') - i * 0.14 : step === 'agent' ? story.since('hook') - i * 0.14 : -1;
          const cheer = hookSince >= 0 && hookSince < 1.2 ? Math.sin((hookSince / 1.2) * Math.PI) * 0.22 : 0;
          const nod = step === 'install' ? story.pulse('paste', 1.6) * 0.1 : 0;
          const s = 1 - 0.38 * kit.ease.out(slumpAmt) + cheer + nod + 0.02 * story.sway(4 + (i % 2) * 2, i * 2.3);
          kit.squash(inner, s);
          const cBlink = (story.total() + BLINK_OFFSETS[i]) % BLINK_PERIODS[i];
          const cShut = slumpAmt > 0.35 || (step === 'install' && story.since('sigh') >= 0.7) || (cBlink > 2.1 && cBlink < 2.36);
          critterEyes[i].forEach((e) => (e.visible = !cShut));
          critterLids[i].forEach((l) => (l.visible = cShut));
        });

        // Morphable bloat blobs: squeeze-morph over 0.75 beats in `clean` into glossy mint pebbles that STAY in the front Reclaim Dish through `install`!
        for (const [id, holder] of Object.entries(morphShapes)) {
          if (id === 'again') continue;
          const { lumpWrap, pellet } = holder.userData as { lumpWrap: Group; pellet: Object3D };
          if (step === 'clean') {
            const since = story.since(WIPE_CUES[id]);
            const morphed = since >= 0;
            lumpWrap.visible = !morphed || since < 0.75;
            pellet.visible = morphed;
            if (morphed) {
              const p = Math.min(1, since / 0.75);
              lumpWrap.scale.setScalar(Math.max(0.04, (1 - p) * 0.76));
              pellet.scale.setScalar(0.35 + 0.65 * kit.ease.back(p));
            } else {
              lumpWrap.scale.setScalar(0.76);
            }
          } else if (LAST.includes(step)) {
            lumpWrap.visible = false;
            pellet.visible = true;
            pellet.scale.setScalar(1);
          } else if (step === 'scan') {
            lumpWrap.visible = true;
            pellet.visible = false;
            lumpWrap.scale.setScalar(story.since('lift') >= 0 ? 0.76 : 1);
          } else {
            lumpWrap.visible = true;
            pellet.visible = false;
            lumpWrap.scale.setScalar(1);
          }
        }

        // The block on Platter's head turns into a pebble and hops into the dish the moment the agent frees the space
        const { lumpWrap: blockWrap, pellet: blockPellet } = morphShapes.again.userData as { lumpWrap: Group; pellet: Object3D };
        const freed = step === 'agent' ? story.since('free') : 9;
        const flown = Math.min(1, Math.max(0, freed / 1.1));
        const seat = again.position;
        const [dishX, dishY, dishZ = 0] = DISH_SLOTS.again;
        blockWrap.visible = freed < 0.5;
        blockWrap.scale.setScalar(freed < 0 ? 0.9 : Math.max(0.04, 0.9 - freed * 1.7));
        blockPellet.visible = freed >= 0;
        blockPellet.position.set((dishX - seat.x) * flown, (dishY - seat.y) * flown + 1.7 * flown * (1 - flown), (dishZ - seat.z) * flown);
        morphShapes.again.position.y = blocked ? -(1 - squash) * 0.82 : 0;

        // Single non-looping dramatic sweat drop sliding down Platter's crushed cheek on `crash.sweat`
        const sweatSince = step === 'crash' ? story.since('sweat') : -1;
        sweatDrop.visible = sweatSince >= 0 && sweatSince < 2.2;
        if (sweatDrop.visible) {
          const p = Math.min(1, sweatSince / 1.7);
          sweatDrop.position.set(0.06, 0.44 - p * p * 0.4, 0.44);
          sweatDrop.scale.setScalar(p < 0.2 ? 0.4 + p * 3 : p < 0.88 ? 1 : Math.max(0.1, (1 - p) * 8.3));
        }

        // Red pressure sparks on `bloat.groan`
        const groanSince = step === 'bloat' ? story.since('groan') : -1;
        redSparks.forEach((spark, i) => {
          spark.visible = groanSince >= 0 && groanSince < 1.4;
          if (!spark.visible) return;
          const angle = (i / redSparks.length) * Math.PI * 2;
          const dist = 0.64 + groanSince * 0.76;
          spark.position.set(0.38 + Math.cos(angle) * dist, 0.36 + Math.sin(angle) * 0.4, 0.36);
          spark.rotation.z = angle - Math.PI / 2;
          spark.scale.setScalar(Math.max(0.05, 1.15 - groanSince * 0.75));
        });

        // Gold reveal sparks when `DEV` drop-stamps onto the desk (`scan.stamp`) + warm nod on `install.hooks`
        const stampSince = step === 'scan' ? story.since('stamp') : -1;
        goldSparks.forEach((spark, i) => {
          spark.visible = stampSince >= 0 && stampSince < 1.5;
          if (!spark.visible) return;
          const angle = (i / goldSparks.length) * Math.PI * 2;
          const dist = 0.4 + 0.68 * (1 - (1 - Math.min(1, stampSince)) ** 2);
          spark.position.set(0.3 + Math.cos(angle) * dist, 0.3 + Math.abs(Math.sin(angle)) * dist, 1.3);
          spark.rotation.z = -angle;
          spark.scale.setScalar(Math.max(0.05, 1.25 - stampSince * 0.75));
        });
        if (step === 'install') {
          kit.squash(badgeTilt, 1 + 0.1 * story.pulse('hooks', 1.4));
        }

        // Warm radial lamp pool & twinkling evening stars in `install` (`install.lamp`)
        const night = step === 'install' ? Math.min(1, Math.max(0, (story.since('lamp') + 0.15) / 1.6)) : 0;
        lampBulb.visible = night > 0.05;
        lampHalo.visible = night > 0.05;
        lampHalo.scale.setScalar(0.75 + 0.35 * night);
        lampPoint.intensity = 1.85 * night;
        stars.forEach((star, i) => {
          star.visible = night > i / 16;
          if (star.visible) star.scale.setScalar(0.85 + 0.3 * story.sway(4 + (i % 3) * 2, i * 1.4));
        });
      },
    };
  },
};
