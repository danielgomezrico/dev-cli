import type * as Clay from 'claymation/kit';
import type { BufferGeometry, Group, Material } from 'three';
import type { SceneContext } from 'claymation/stage';

type Options = Omit<Clay.PieceOptions, 'material' | 'paint'> & { between?: number };
/** `show(p)`: 0 is the first shape, 1 the second, 2 the third. */
export type Morph = { body: Group; show(p: number): void };

/** Replacement animation, as clay studios do it: one figure sculpted for every in-between, and only one on the set. */
export function sculptMorph({ piece }: Pick<typeof Clay, 'piece'>, shapes: Clay.Shape[], bounds: Clay.Bounds, { between = 4, ...options }: Options = {}): BufferGeometry[] {
  const count = (shapes.length - 1) * between + 1;
  return Array.from({ length: count }, (_, i) => {
    const leg = Math.min(shapes.length - 2, Math.floor(i / between));
    const p = i / between - leg;
    const [a, b] = [shapes[leg], shapes[leg + 1]];
    const shape: Clay.Shape = p === 0 ? a : p === 1 ? b : (x, y, z) => a(x, y, z) * (1 - p) + b(x, y, z) * p;
    return piece(shape, bounds, 0xffffff, options).geometry;
  });
}

/** Puts sculpted in-betweens on the set. Many actors can share the same ones, each with its own clay. */
export function createMorph({ THREE }: Pick<SceneContext, 'THREE'>, figures: BufferGeometry[], material: Material, last: number): Morph {
  const body = new THREE.Group();
  const meshes = figures.map((figure) => {
    const mesh = new THREE.Mesh(figure, material);
    mesh.castShadow = mesh.receiveShadow = true;
    mesh.visible = false;
    return mesh;
  });
  body.add(...meshes);
  let shown = 0;
  return {
    body,
    show(p) {
      meshes[shown].visible = false;
      shown = Math.round((Math.min(last, Math.max(0, p)) / last) * (figures.length - 1));
      meshes[shown].visible = true;
    },
  };
}
