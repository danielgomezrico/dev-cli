import * as kit from 'claymation';
import * as THREE from 'three';
import type { ClayWorld } from './world';

/** The whole of a worker's file: sculpts the world once and sends it to clay.ts. */
export function sculpt(world: ClayWorld) {
  const [width, height] = [1280, 720];
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(30, width / height, 0.25, 80);
  const set = kit.claySet(scene, world.meta?.set);
  const work: { pieces?: object[] } = {};
  const meta = { ...kit.DEFAULT_META, ...world.meta };
  // Nothing is drawn here, so nobody asks for the renderer.
  const renderer = null as unknown as THREE.WebGLRenderer;
  kit.sculpted(work, () => world.build({ THREE, kit, scene, camera, set, renderer, aspect: width / height, width, height, headless: false, meta } as never));
  postMessage(work.pieces);
}
