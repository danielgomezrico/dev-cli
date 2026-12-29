import type { BufferAttribute, Mesh } from 'three';

export type Point = [number, number, number];
/** Where a point of the clay at rest is once the piece is bent. */
export type Bend = (x: number, y: number, z: number) => Point;

/** Makes a sculpted piece bend. Its clay needs `material: { rest: true }`, so its finger marks stay on it. */
export function soften(mesh: Mesh) {
  const { geometry } = mesh;
  const place = geometry.getAttribute('position') as BufferAttribute;
  const rest = place.clone();
  geometry.setAttribute('rest', rest);
  geometry.computeVertexNormals();
  mesh.frustumCulled = false;
  let last = '';

  /** `key` names the bend: the same one twice in a row costs nothing. */
  return (key: string, bend: Bend) => {
    if (key === last) return;
    last = key;
    const [from, to] = [rest.array, place.array as Float32Array];
    for (let i = 0; i < from.length; i += 3) [to[i], to[i + 1], to[i + 2]] = bend(from[i], from[i + 1], from[i + 2]);
    place.needsUpdate = true;
    geometry.computeVertexNormals();
  };
}
