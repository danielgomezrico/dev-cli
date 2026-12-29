import type { Bounds, Shape } from 'claymation/kit';
import type { SceneContext } from 'claymation/stage';
import type { Mesh } from 'three';
import { createMorph, sculptMorph } from '../clay/morph';
import { AFLOAT } from '../clay/world';
import { HAND, groupOf } from './tools';

const BOX: Bounds = [-0.34, 0, -0.27, 0.34, 0.46, 0.27];
/** `shape`: 0 is the ball it is thrown as, 1 is what it turns out to be. */
export type LumpPose = { shape: number; size: number; tall: number; lean: number; cross: number };

/** What builds leave on the disk, and the build that finds no room there. */
export function createLeftovers(ctx: SceneContext) {
  const { kit, THREE } = ctx;
  const { sd, op, piece } = kit;
  const block = op.carve(0.02, sd.box(0, 0.23, 0, 0.32, 0.22, 0.21, 0.065), op.union(sd.capsule([0, 0.35, 0.21], [0, 0.21, 0.21], 0.036), sd.sphere(0, 0.11, 0.21, 0.038)));
  const looks: Record<string, [Shape, number]> = {
    old: [op.blend(0.05, sd.box(0, 0.13, 0, 0.22, 0.12, 0.18, 0.05), sd.box(0.03, 0.32, 0, 0.15, 0.07, 0.13, 0.04)), 0x9a8f7c],
    mods: [op.blend(0.05, sd.box(0, 0.12, 0, 0.26, 0.11, 0.18, 0.05), sd.box(-0.13, 0.28, 0.02, 0.1, 0.09, 0.1, 0.03), sd.box(0.12, 0.27, 0.03, 0.1, 0.09, 0.1, 0.03)), 0x448996],
    targ: [sd.cylinder(0, 0.18, 0, 0.24, 0.17, 0.07), 0xd9603b],
    xcode: [op.folds(sd.box(0, 0.18, 0, 0.25, 0.17, 0.18, 0.06), [1, 0.3, 0], 0.18, 0.025, 3), 0x4d7cc2],
    pods: [op.blend(0.07, sd.ellipsoid(-0.1, 0.13, 0, 0.15, 0.13, 0.15), sd.ellipsoid(0.11, 0.14, 0.03, 0.16, 0.14, 0.15), sd.ellipsoid(0, 0.26, 0, 0.14, 0.12, 0.13)), 0xbe4f75],
    grad: [op.blend(0.06, sd.ellipsoid(0, 0.16, 0, 0.24, 0.16, 0.18), sd.ellipsoid(0.1, 0.29, 0.03, 0.12, 0.09, 0.1)), 0x71944e],
    sim: [sd.box(0, 0.18, 0, 0.23, 0.17, 0.17, 0.06), 0x736c8a],
    err: [block, 0xc93b3b],
    again: [block, 0xc93b3b],
  };
  const cross = piece(op.union(sd.capsule([-0.08, -0.08, 0], [0.08, 0.08, 0], 0.03), sd.capsule([-0.08, 0.08, 0], [0.08, -0.08, 0], 0.03)), [-0.14, -0.14, -0.05, 0.14, 0.14, 0.07], 0xfff1d0, { seed: 47, detail: 80, floor: AFLOAT, lumps: 0.2 });

  return Object.fromEntries(
    Object.entries(looks).map(([id, [look, color]], i) => {
      const clay = kit.clay(color, { offset: i * 1.3, ...HAND, vertexColors: true });
      const skin = createMorph(ctx, sculptMorph(kit, [sd.sphere(0, 0.21, 0, 0.2), look], BOX, { seed: 31 + i, detail: 56, lumps: 1.1, between: 3 }), clay, 1);
      const mark: Mesh = i ? cross.clone() : cross;
      mark.position.set(0.02, 0.18, 0.28);
      const inner = groupOf(ctx, skin.body, mark);
      const body = new THREE.Group();
      body.add(inner);
      return [id, {
        body,
        clay,
        pose({ shape, size, tall, lean, cross: crossed }: LumpPose) {
          skin.show(shape);
          body.visible = size > 0.02;
          const wide = size / Math.sqrt(tall);
          inner.scale.set(wide, size * tall, wide);
          inner.rotation.z = lean;
          mark.visible = crossed > 0.02;
          mark.scale.setScalar(Math.max(0.05, crossed));
        },
      }];
    }),
  );
}
export type Lump = ReturnType<typeof createLeftovers>[string];
