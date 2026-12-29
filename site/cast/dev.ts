import type { SceneContext } from 'claymation/stage';
import type { Shape } from 'claymation/kit';
import { createLimb } from '../clay/limb';
import { createMorph, sculptMorph } from '../clay/morph';
import type { Point } from '../clay/soft';
import { AFLOAT } from '../clay/world';
import { HAND, INK, createEyes, groupOf, ramp, type Look } from './tools';

/** What `dev` is made of, in the order it changes. */
export const DEV = { cursor: 0, ball: 1, shut: 2, open: 3 };
export type DevPose = { shape: number; fat: number; tall: number; lean: number; look: Look; asleep: boolean; hands: [Point, Point] };
const YELLOW = 0xf2be38;

/** `dev`: the cursor of the terminal, that jumps out of it, grows a mouth and eats what nobody needs. */
export function createDev(ctx: SceneContext) {
  const { kit, THREE } = ctx;
  const { sd, op, piece } = kit;
  const belly = op.blend(0.07, sd.ellipsoid(0, 0.5, 0, 0.45, 0.47, 0.37), sd.ellipsoid(-0.2, 0.06, 0.1, 0.16, 0.07, 0.2), sd.ellipsoid(0.2, 0.06, 0.1, 0.16, 0.07, 0.2));
  const shapes: Shape[] = [
    sd.box(0, 0.4, 0, 0.2, 0.35, 0.1, 0.05),
    sd.sphere(0, 0.4, 0, 0.37),
    belly,
    op.carve(0.04, op.blend(0.07, belly, sd.ellipsoid(0, 0.52, 0.04, 0.5, 0.5, 0.36)), sd.ellipsoid(0, 0.44, 0.42, 0.37, 0.29, 0.38)),
  ];
  const clay = kit.clay(YELLOW, { offset: 4, ...HAND, vertexColors: true });
  const skin = createMorph(ctx, sculptMorph(kit, shapes, [-0.6, 0, -0.46, 0.6, 1.1, 0.52], { seed: 45, detail: 50, lumps: 0.7, dents: 1 }), clay, 3);
  const throat = piece(sd.ellipsoid(0, 0.44, 0.02, 0.31, 0.24, 0.17), [-0.36, 0.16, -0.2, 0.36, 0.72, 0.24], 0x7a2430, { seed: 46, detail: 40, floor: AFLOAT });
  const tongue = piece(sd.ellipsoid(0, 0.28, 0.2, 0.17, 0.055, 0.12), [-0.23, 0.18, 0.02, 0.23, 0.38, 0.38], 0xe27a86, { seed: 47, detail: 60, floor: AFLOAT });
  const smile = piece(sd.coil([[-0.17, 0.05, 0], [-0.08, -0.02, 0.03], [0.08, -0.02, 0.03], [0.17, 0.05, 0]], 0.024), [-0.24, -0.1, -0.06, 0.24, 0.12, 0.1], INK, { seed: 48, detail: 80, lumps: 0.2, dents: 0 });
  smile.position.set(0, 0.46, 0.355);
  const name = kit.text('dev', 0x1b2330, { size: 0.12, weight: 0.13 });
  name.rotation.x = -0.5;
  const eyes = createEyes(ctx, 0.13, 0.17, YELLOW);
  const arms = [-1, 1].map(() => createLimb(ctx, kit.clay(YELLOW, { offset: 9 }), 0.052));
  const inner = groupOf(ctx, skin.body, throat, tongue, smile, name, eyes.body, ...arms.map(({ body }) => body));
  const body = new THREE.Group();
  body.add(inner);

  return {
    body,
    pose({ shape, fat, tall, lean, look, asleep, hands }: DevPose) {
      skin.show(shape);
      const grown = ramp(shape, 1.3, 2);
      const gape = ramp(shape, 2.1, 3);
      throat.visible = gape > 0.1;
      // The hollow is still shallow while the mouth opens: the dark comes forward to fill it
      throat.position.z = 0.17 * (1 - gape);
      throat.scale.set(0.45 + 0.55 * gape, 0.3 + 0.7 * gape, 1);
      throat.position.y = 0.44 * (0.7 - 0.7 * gape);
      tongue.visible = gape > 0.6;
      smile.visible = grown > 0.7 && gape < 0.1;
      name.visible = grown > 0.7;
      name.position.set(0, 0.7 + 0.08 * gape, 0.352 + 0.02 * gape);
      eyes.body.position.set(0, 0.56 + 0.42 * grown + 0.05 * gape, 0.12 + 0.02 * gape + (1 - grown) * 0.1);
      eyes.pose(look, asleep, 1 + 0.12 * gape);
      eyes.body.scale.setScalar(asleep ? Math.max(0.7, grown) : Math.max(0.01, grown));
      eyes.body.visible = grown > 0.05 || asleep;
      arms.forEach((arm, i) => {
        const side = i ? 1 : -1;
        arm.body.visible = grown > 0.5;
        const [x, y, z] = hands[i];
        const reach = 0.42 * grown;
        arm.reach([side * 0.38, 0.5, 0.06], [side * (0.55 + reach * 0.4), (0.5 + y) / 2 - 0.1, z / 2 + 0.08], [x, y, z]);
      });
      const wide = (1 + 0.32 * fat) / Math.sqrt(tall);
      inner.scale.set(wide, tall * (1 + 0.1 * fat), wide);
      inner.rotation.z = lean;
    },
  };
}
export type Dev = ReturnType<typeof createDev>;
