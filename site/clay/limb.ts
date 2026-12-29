import type { Group, Material } from 'three';
import type { SceneContext } from 'claymation/stage';
import type { Point } from './soft';

const [ALONG, AROUND] = [9, 8];
export type Limb = { body: Group; reach(from: Point, elbow: Point, hand: Point): void };

/** A rolled coil with a ball at its end: an arm that bends anywhere. `elbow` pulls the curve, it is not on it. */
export function createLimb({ THREE }: Pick<SceneContext, 'THREE'>, material: Material, thick: number): Limb {
  const count = (ALONG + 1) * AROUND;
  const [place, normal] = [new Float32Array(count * 3), new Float32Array(count * 3)];
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.BufferAttribute(place, 3));
  geometry.setAttribute('normal', new THREE.BufferAttribute(normal, 3));
  const faces: number[] = [];
  for (let ring = 0; ring < ALONG; ring++)
    for (let side = 0; side < AROUND; side++) {
      const [a, b] = [ring * AROUND + side, ring * AROUND + ((side + 1) % AROUND)];
      faces.push(a, b, a + AROUND, b, b + AROUND, a + AROUND);
    }
  geometry.setIndex(faces);
  const coil = new THREE.Mesh(geometry, material);
  coil.frustumCulled = false;
  const palm = new THREE.Mesh(new THREE.SphereGeometry(thick * 1.75, 16, 12), material);
  coil.castShadow = palm.castShadow = true;
  const body = new THREE.Group();
  body.add(coil, palm);
  const [along, across, up] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];

  return {
    body,
    reach(from, elbow, hand) {
      for (let ring = 0; ring <= ALONG; ring++) {
        const p = ring / ALONG;
        const [a, b, c] = [(1 - p) ** 2, 2 * p * (1 - p), p * p];
        const at = from.map((n, axis) => n * a + elbow[axis] * b + hand[axis] * c);
        along.set(...(from.map((n, axis) => (elbow[axis] - n) * (1 - p) + (hand[axis] - elbow[axis]) * p) as Point)).normalize();
        across.set(0.13, 0.05, 1).cross(along).normalize();
        up.copy(along).cross(across);
        for (let side = 0; side < AROUND; side++) {
          const angle = (side / AROUND) * Math.PI * 2;
          const i = (ring * AROUND + side) * 3;
          for (let axis = 0; axis < 3; axis++) {
            const out = Math.cos(angle) * across.getComponent(axis) + Math.sin(angle) * up.getComponent(axis);
            normal[i + axis] = out;
            place[i + axis] = at[axis] + out * thick * (1.12 - 0.24 * p);
          }
        }
      }
      geometry.attributes.position.needsUpdate = geometry.attributes.normal.needsUpdate = true;
      palm.position.set(...hand);
    },
  };
}
