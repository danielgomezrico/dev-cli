import type { Object3D } from 'three';
import type { SceneContext } from 'claymation/stage';

export const INK = 0x352c25;
export const HAND = { hand: 1, grip: 0.35 };

export const clamp = (value: number) => Math.min(1, Math.max(0, value));
export const mix = (a: number, b: number, p: number) => a + (b - a) * p;
const smooth = (p: number) => p * p * (3 - 2 * p);
/** 0 before `from`, 1 after `to`, soft at both ends. */
export const ramp = (now: number, from: number, to: number) => smooth(clamp((now - from) / (to - from)));
/** 0, up to 1 at `peak`, and back to 0 at `to`. */
export const swell = (now: number, from: number, peak: number, to: number) => (now < peak ? ramp(now, from, peak) : 1 - ramp(now, peak, to));
/** What jelly does after a knock: swings that die out. */
export const wobble = (since: number, beats = 0.5, fade = 1.6) => (since < 0 ? 0 : Math.exp((-3 * since) / fade) * Math.sin((since / beats) * Math.PI * 2));

type Spatial = { position: { x: number; y: number; z: number }; rotation: { y: number }; scale: { x: number } };
/** A place of the world as `body` sees it, so that its hand can touch it. */
export function seenFrom({ position, rotation, scale }: Spatial, [x, y, z]: [number, number, number]): [number, number, number] {
  const [dx, dz] = [(x - position.x) / scale.x, (z - position.z) / scale.x];
  const [cos, sin] = [Math.cos(rotation.y), Math.sin(rotation.y)];
  return [dx * cos - dz * sin, (y - position.y) / scale.x, dx * sin + dz * cos];
}

export type Look = [across: number, up: number];
/** A pair of eyes that open, shut and look around. */
export function createEyes({ THREE, kit }: Pick<SceneContext, 'THREE' | 'kit'>, radius: number, apart: number, skin?: number) {
  const body = new THREE.Group();
  const { sd, piece } = kit;
  const lid = piece(sd.coil([[-0.8, 0.2, 0], [0, -0.28, 0.1], [0.8, 0.2, 0]], 0.22), [-1.2, -0.7, -0.4, 1.2, 0.6, 0.5], INK, { seed: 13, detail: 14, lumps: 0.2, dents: 0 });
  const pairs = [-1, 1].map((side) => {
    const open = kit.eye(radius);
    const line = side < 0 ? lid : lid.clone();
    line.scale.setScalar(radius * 0.9);
    line.position.z = radius * (skin ? 0.9 : 0.55);
    const shut = groupOf({ THREE }, line);
    // Eyes that stand out of a head need a lid all around, or the line hangs in the air
    if (skin) shut.add(new THREE.Mesh(new THREE.SphereGeometry(radius * 1.02, 20, 16), kit.clay(skin)));
    open.position.x = shut.position.x = side * apart;
    body.add(open, shut);
    return { open, shut };
  });
  return {
    body,
    pose([across, up]: Look, closed: boolean, wide = 1) {
      for (const { open, shut } of pairs) {
        open.visible = !closed;
        shut.visible = closed;
        open.rotation.set(-up * 0.6, across * 0.7, 0);
        open.scale.set(wide, wide, 1);
      }
    },
  };
}
/** Irregular blinks, each pair of eyes with its own `shift`. */
export const blinks = (total: number, shift: number) => {
  const now = (total + shift * 3.7 + 20) % (5.3 + (shift % 3));
  return now > 2.1 && now < 2.36;
};

export function groupOf({ THREE }: Pick<SceneContext, 'THREE'>, ...parts: Object3D[]) {
  const group = new THREE.Group();
  group.add(...parts);
  return group;
}
