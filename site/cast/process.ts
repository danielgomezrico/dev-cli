import type { Shape } from 'claymation/kit';
import type { SceneContext } from 'claymation/stage';
import type { BufferGeometry } from 'three';
import { createLimb } from '../clay/limb';
import { createMorph, sculptMorph } from '../clay/morph';
import type { Point } from '../clay/soft';
import { AFLOAT } from '../clay/world';
import { HAND, INK, clamp, createEyes, groupOf, mix, ramp, type Look } from './tools';

/** What a process is made of: a ball that arrives, a gear that works, a puddle that is stuck. */
export const PROCESS = { ball: 0, gear: 1, puddle: 2 };
export type ProcessPose = { shape: number; spin: number; tall: number; lean: number; look: Look; asleep: boolean; hands: [Point, Point] };
const HUB = 0.5;
const TOOTH = Math.PI / 4;

/** The in-betweens every process shares. */
export function sculptProcess({ kit }: SceneContext): BufferGeometry[] {
  const { sd, op } = kit;
  const teeth = Array.from({ length: 8 }, (_, tooth) => op.rotateZ(sd.box(0, 0.335, 0, 0.075, 0.08, 0.095, 0.03), tooth * TOOTH));
  const shapes: Shape[] = [
    sd.sphere(0, -0.16, 0, 0.31),
    op.blend(0.03, op.rotateX(sd.cylinder(0, 0, 0, 0.3, 0.1, 0.04), Math.PI / 2), ...teeth),
    op.blend(0.1, sd.ellipsoid(0, -0.4, 0.02, 0.42, 0.17, 0.24), sd.ellipsoid(-0.34, -0.46, 0.12, 0.2, 0.07, 0.18), sd.ellipsoid(0.32, -0.46, 0.16, 0.22, 0.06, 0.2), sd.ellipsoid(0.06, -0.47, 0.28, 0.2, 0.05, 0.14)),
  ];
  return sculptMorph(kit, shapes, [-0.62, -HUB, -0.36, 0.62, 0.47, 0.5], { seed: 20, detail: 44, floor: AFLOAT, between: 5 });
}

/** A process of an AI agent: it cranks, it throws what it leaves on the disk, and it melts when it cannot go on. */
export function createProcess(ctx: SceneContext, figures: BufferGeometry[], color: number, seed: number) {
  const { kit, THREE } = ctx;
  const { sd, piece } = kit;
  const clay = kit.clay(color, { offset: seed * 1.4, ...HAND, vertexColors: true });
  const skin = createMorph(ctx, figures, clay, 2);
  skin.body.position.y = HUB;
  const face = piece(sd.ellipsoid(0, 0, 0, 0.225, 0.225, 0.08), [-0.28, -0.28, -0.12, 0.28, 0.28, 0.12], 0xfaf0dc, { seed: 26 + seed, detail: 60, floor: AFLOAT });
  const label = kit.text('AI', INK, { size: 0.115, weight: 0.13 });
  label.position.set(0, -0.1, 0.085);
  const eyes = createEyes(ctx, 0.06, 0.088);
  eyes.body.position.set(0, 0.07, 0.055);
  const mask = groupOf(ctx, face, label, eyes.body);
  const feet = [-1, 1].map((side) => {
    const foot = piece(sd.ellipsoid(0, 0.05, 0.08, 0.1, 0.055, 0.13), [-0.14, 0, -0.1, 0.14, 0.14, 0.26], color, { seed: 30 + seed, detail: 54 });
    foot.position.x = side * 0.13;
    return foot;
  });
  const arms = [-1, 1].map(() => createLimb(ctx, kit.clay(color, { offset: seed }), 0.04));
  const inner = groupOf(ctx, skin.body, mask, ...feet, ...arms.map(({ body }) => body));
  const body = new THREE.Group();
  body.add(inner);

  return {
    body,
    pose({ shape, spin, tall, lean, look, asleep, hands }: ProcessPose) {
      skin.show(shape);
      const gear = clamp(1 - Math.abs(shape - PROCESS.gear));
      const melt = ramp(shape, 1, 2);
      // Its eight teeth look alike, so a gear can be turned back by whole teeth before it melts, and nobody sees it
      const turn = spin % TOOTH;
      skin.body.rotation.z = shape === PROCESS.gear ? spin : turn * gear;
      const shown = ramp(shape, 0.3, 0.9);
      mask.visible = shown > 0.05;
      mask.scale.set(shown * (1 + 0.12 * melt), shown * (1 - 0.42 * melt), shown);
      mask.position.set(0, HUB - 0.36 * melt, mix(0.1, 0.27, melt));
      mask.rotation.x = -0.5 * melt;
      eyes.pose(look, asleep);
      feet.forEach((foot, i) => {
        foot.visible = shown > 0.5 && melt < 0.5;
        foot.position.z = 0.05 * Math.sin(spin * 3 + i * Math.PI) * gear;
      });
      arms.forEach((arm, i) => {
        const side = i ? 1 : -1;
        arm.body.visible = shown > 0.5;
        const [x, y, z] = hands[i];
        const root: Point = [side * (mix(0.3, 0.34, melt) - 0.13 * Math.sin(melt * Math.PI)), mix(0.46, 0.1, melt), 0.1];
        arm.reach(root, [side * (Math.abs(x) + 0.14), (root[1] + y) / 2 - 0.08 * (1 - melt), 0.12 + z / 2], hands[i]);
      });
      kit.squash(inner, tall);
      inner.rotation.z = lean;
    },
  };
}
export type Process = ReturnType<typeof createProcess>;
