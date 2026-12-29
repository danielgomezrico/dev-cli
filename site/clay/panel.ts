import { Vector3, type Object3D, type PerspectiveCamera } from 'three';
import type { SceneContext } from 'claymation/stage';

/** A sculpted frame around real text. The face of `body` is at its z 0, with a screen of `wide` by `high` around its
 *  origin. It always faces the camera, and `roll` tilts it like a head, in radians. */
export type ClayPanel = { body: Object3D; wide: number; high: number; roll: number };

/** A hole in the picture where the screen is. The page behind shows through it, and clay in front still covers it. */
export function cutScreen({ THREE }: Pick<SceneContext, 'THREE'>, wide: number, high: number, corner: number) {
  const [x, y] = [wide / 2, high / 2];
  const outline = new THREE.Shape();
  outline.moveTo(-x + corner, -y).lineTo(x - corner, -y).quadraticCurveTo(x, -y, x, -y + corner);
  outline.lineTo(x, y - corner).quadraticCurveTo(x, y, x - corner, y).lineTo(-x + corner, y);
  outline.quadraticCurveTo(-x, y, -x, y - corner).lineTo(-x, -y + corner).quadraticCurveTo(-x, -y, -x + corner, -y);
  const nothing = new THREE.MeshBasicMaterial({ color: 0, transparent: true, opacity: 0, blending: THREE.NoBlending, toneMapped: false });
  const hole = new THREE.Mesh(new THREE.ShapeGeometry(outline), nothing);
  hole.position.z = 0.03;
  return hole;
}

/** Lays the `[data-panel]` of the page on the clay at any window size, so the words stay crisp and the frame stays clay.
 *  It moves by transform alone: the layout of the page never waits for the clay, nor jumps when it comes. */
export function createPanel(story: HTMLElement, changed: () => void) {
  const screen = story.querySelector<HTMLElement>('[data-panel]');
  const sizes = new ResizeObserver(changed);
  if (screen) sizes.observe(screen);
  const corner = new Vector3();

  return {
    pose({ body, wide, high, roll }: ClayPanel, camera: PerspectiveCamera, canvas: HTMLElement) {
      if (!screen) return;
      camera.updateMatrixWorld();
      body.quaternion.copy(camera.quaternion);
      body.rotateZ(roll);
      body.updateMatrixWorld();
      const seen = (x: number, y: number) => {
        body.localToWorld(corner.set(x, y, 0.03)).project(camera);
        return [((corner.x + 1) / 2) * canvas.clientWidth, ((1 - corner.y) / 2) * canvas.clientHeight];
      };
      const [left, top] = seen(-wide / 2, high / 2);
      const [right, rise] = seen(wide / 2, high / 2);
      const [foot, bottom] = seen(-wide / 2, -high / 2);
      const across = Math.hypot(right - left, rise - top) / screen.offsetWidth;
      const down = Math.hypot(foot - left, bottom - top) / screen.offsetHeight;
      const turn = Math.atan2(rise - top, right - left);
      screen.style.transform = `translate(${(left - screen.offsetLeft).toFixed(2)}px,${(top - screen.offsetTop).toFixed(2)}px) rotate(${turn.toFixed(4)}rad) scale(${across.toFixed(4)},${down.toFixed(4)})`;
    },
    clear: () => sizes.disconnect(),
  };
}
