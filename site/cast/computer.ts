import type { Mesh, Object3D } from 'three';
import type { SceneContext } from 'claymation/stage';
import { cutScreen, type ClayPanel } from '../clay/panel';
import { soften, type Bend } from '../clay/soft';
import { AFLOAT } from '../clay/world';
import { HAND, INK, clamp, createEyes, groupOf, type Look } from './tools';

/** The open bay of the case: the disk, two shelves of four places. */
export const BAY = { x: 0.47, wide: 1.24, floor: 0.27, shelf: 0.73, z: 0.22 };
export const SCREEN = { wide: 4.25, high: 2.0, y: 2.6, z: -0.12, bezel: 0.13 };
const FACE = -1.32;
const CREAM = 0xeae1cf;
const SLATE = 0x2a3342;

export type ComputerPose = {
  /** 0 slim, 1 as full as it gets, more only for a moment. */
  full: number;
  tall: number;
  /** How far its top is thrown to the side. */
  sway: number;
  /** Height of the lump that goes down inside, and how big it is. */
  gulp: { at: number; size: number };
  look: Look;
  mood: 'happy' | 'strained' | 'asleep';
  blinking: boolean;
  /** The monitor is its head. */
  head: { roll: number; lift: number; push: number };
  lights: number;
  flash: number;
  keys: (i: number) => number;
};

export function createComputer(ctx: SceneContext) {
  const { THREE, kit } = ctx;
  const { sd, op, piece } = kit;
  const FLESH = { ...HAND, rest: true };

  const shell = piece(
    op.carve(
      0.04,
      op.blend(0.06, sd.box(0, 0.7, -0.12, 1.92, 0.65, 0.62, 0.15), sd.ellipsoid(-1.4, 0.06, 0.2, 0.24, 0.08, 0.24), sd.ellipsoid(1.4, 0.06, 0.2, 0.24, 0.08, 0.24)),
      sd.box(BAY.x, 0.72, 0.3, BAY.wide, 0.47, 0.5, 0.06),
    ),
    [-2.1, 0, -0.85, 2.1, 1.46, 0.62], CREAM, { seed: 10, detail: 34, lumps: 0.55, dents: 2, flats: 0, material: FLESH },
  );
  const back = piece(sd.box(BAY.x, 0.72, -0.17, BAY.wide - 0.01, 0.47, 0.04, 0.02), [-0.85, 0.2, -0.25, 1.78, 1.24, -0.1], SLATE, { seed: 16, detail: 30, material: { rest: true } });
  const shelf = piece(sd.box(BAY.x, BAY.shelf - 0.03, 0.1, BAY.wide, 0.022, 0.26, 0.015), [-0.85, 0.64, -0.2, 1.78, 0.76, 0.42], 0x4b5870, { seed: 17, detail: 44, material: { rest: true } });
  const plate = piece(sd.box(FACE, 0.36, 0.49, 0.43, 0.16, 0.04, 0.05), [FACE - 0.51, 0.14, 0.4, FACE + 0.51, 0.58, 0.58], SLATE, { seed: 18, detail: 54, material: { rest: true } });
  const bends = [shell, back, shelf, plate].map(soften);

  const mouth = (points: [number, number, number][], seed: number) => piece(sd.coil(points, 0.022), [-0.24, -0.12, -0.08, 0.24, 0.12, 0.12], INK, { seed, detail: 90, lumps: 0.2, dents: 0 });
  const smile = mouth([[-0.13, 0.03, 0], [0, -0.035, 0.01], [0.13, 0.03, 0]], 11);
  const grit = mouth([[-0.14, -0.03, 0], [-0.05, 0.03, 0.01], [0.05, -0.02, 0.01], [0.14, 0.03, 0]], 15);
  const eyes = createEyes(ctx, 0.095, 0.19);
  const wince = groupOf(ctx, ...[-1, 1].map((side) => {
    const lid = mouth([[side * 0.07, 0.045, 0], [side * -0.06, 0, 0.01], [side * 0.07, -0.045, 0]], 19 + side);
    lid.position.set(side * 0.19, 0, 0.04);
    return lid;
  }));
  const name = kit.text('DISK', 0xfff3cf, { size: 0.19, weight: 0.085 });
  const pips = Array.from({ length: 8 }, () => new THREE.Mesh(new THREE.SphereGeometry(0.05, 16, 12), kit.clay(0x56c288, { shine: 0.7 })));
  const neck = piece(sd.cylinder(0, 1.36, -0.36, 0.3, 0.24, 0.05), [-0.4, 1.06, -0.76, 0.4, 1.68, 0.04], 0xd3bf9b, { seed: 92, detail: 30 });
  // Small things ride on the clay: they are carried to wherever the case goes under them
  const riders: [Object3D, number, number, number][] = [
    [smile, FACE, 0.71, 0.5], [grit, FACE, 0.71, 0.5], [eyes.body, FACE, 0.93, 0.47], [wince, FACE, 0.93, 0.47], [name, FACE, 0.31, 0.6],
    ...pips.map((pip, i): [Object3D, number, number, number] => [pip, BAY.x + (i - 3.5) * 0.3, 0.15, 0.5]),
  ];
  const torso = groupOf(ctx, shell, back, shelf, plate, ...riders.map(([rider]) => rider));
  const body = groupOf(ctx, torso, neck);

  const [halfWide, halfHigh] = [SCREEN.wide / 2 + SCREEN.bezel, SCREEN.high / 2 + SCREEN.bezel];
  const monitor = piece(
    op.blend(0.05, sd.box(0, 0, -0.13, halfWide, halfHigh, 0.13, 0.1), sd.box(0, -0.1, -0.34, halfWide - 0.5, halfHigh - 0.35, 0.16, 0.12)),
    [-halfWide - 0.1, -halfHigh - 0.1, -0.62, halfWide + 0.1, halfHigh + 0.1, 0.1], CREAM,
    { seed: 91, detail: 22, lumps: 0.7, flats: 0, floor: AFLOAT, material: HAND },
  );
  monitor.add(cutScreen(ctx, SCREEN.wide, SCREEN.high, 0.1));
  const panel: ClayPanel = { body: monitor, wide: SCREEN.wide, high: SCREEN.high, roll: 0 };

  const keyBase = piece(sd.box(0, 0.07, 0, 0.98, 0.06, 0.34, 0.05), [-1.08, 0, -0.44, 1.08, 0.18, 0.44], 0xd3bf9b, { seed: 42, detail: 40, material: HAND });
  const cap = piece(sd.box(0, 0, 0, 0.074, 0.04, 0.074, 0.025), [-0.1, -0.06, -0.1, 0.1, 0.06, 0.1], 0xfaf4e6, { seed: 43, detail: 80, floor: AFLOAT });
  const keys = Array.from({ length: 30 }, (_, i) => {
    const key = cap.clone();
    key.position.set(((i % 10) - 4.5) * 0.184, 0.15, (Math.floor(i / 10) - 1) * 0.19);
    return key;
  });
  const tilted = groupOf(ctx, keyBase, ...keys);
  tilted.rotation.x = 0.16;
  tilted.position.y = 0.05;
  const keyboard = groupOf(ctx, tilted);

  const paint = (mesh: Mesh, hex: number) => (mesh.material as unknown as { color: { setHex(c: number): void } }).color.setHex(hex);
  const round = (value: number) => Math.round(value * 200) / 200;

  return {
    body,
    keyboard,
    panel,
    monitor,
    pose(pose: ComputerPose) {
      const [full, sway, at, size] = [pose.full, pose.sway, pose.gulp.at, pose.gulp.size].map(round);
      const bend: Bend = (x, y, z) => {
        const middle = Math.max(0, 1 - (x / 2.05) ** 2);
        const belt = Math.max(0, 1 - ((y - 0.6) / 0.86) ** 2);
        const lump = size && size * Math.exp(-(((y - at) / 0.24) ** 2));
        return [
          x * (1 + 0.1 * full * belt + 0.06 * lump) + sway * (y / 1.3) ** 2,
          y + 0.16 * full * middle * clamp(y / 1.3),
          z + (0.2 * full * belt * middle + 0.14 * lump) * clamp((z + 0.1) / 0.6),
        ];
      };
      const key = `${full} ${sway} ${at} ${size}`;
      bends.forEach((apply) => apply(key, bend));
      riders.forEach(([rider, x, y, z]) => rider.position.set(...bend(x, y, z)));
      kit.squash(torso, pose.tall);

      eyes.body.visible = pose.mood !== 'strained';
      smile.visible = pose.mood !== 'strained';
      grit.visible = wince.visible = pose.mood === 'strained';
      eyes.pose(pose.look, pose.mood === 'asleep' || pose.blinking);

      const top = (1.3 + 0.16 * full) * pose.tall - 1.3;
      neck.position.set(sway, top, 0);
      monitor.position.set(sway * 1.5, SCREEN.y + top + pose.head.lift, SCREEN.z + pose.head.push);
      panel.roll = pose.head.roll;

      pips.forEach((pip, i) => {
        const hot = pose.lights > 6 || pose.flash > 0.1;
        paint(pip, i >= pose.lights && pose.flash <= 0.1 ? 0x8d8676 : hot ? 0xe34a3b : pose.lights > 4 ? 0xf0ad35 : 0x52c484);
        pip.scale.setScalar(1 + 0.6 * pose.flash);
      });
      keys.forEach((one, i) => (one.position.y = 0.15 - 0.05 * pose.keys(i)));
    },
    /** Where a point of the disk is, with the case as swollen as it was last posed. */
    face: FACE,
  };
}
export type Computer = ReturnType<typeof createComputer>;
