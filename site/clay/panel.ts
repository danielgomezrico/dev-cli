import { Vector3, type Object3D, type PerspectiveCamera } from 'three';

/** A sculpted frame around real text. The face of `body` is at its z 0, with a screen of `wide` by `high` around its origin. */
export type ClayPanel = { body: Object3D; wide: number; high: number };

/** Lays the `[data-panel]` of the page on the clay at any window size, so the words stay crisp and the frame stays clay.
 *  It moves by transform alone: the layout of the page never waits for the clay, nor jumps when it comes. */
export function createPanel(story: HTMLElement, changed: () => void) {
  const screen = story.querySelector<HTMLElement>('[data-panel]');
  const sizes = new ResizeObserver(changed);
  if (screen) sizes.observe(screen);
  const corner = new Vector3();

  return {
    pose({ body, wide, high }: ClayPanel, camera: PerspectiveCamera, canvas: HTMLElement) {
      if (!screen) return;
      camera.updateMatrixWorld();
      body.quaternion.copy(camera.quaternion);
      body.updateMatrixWorld();
      const seen = (x: number, y: number) => {
        body.localToWorld(corner.set(x, y, 0)).project(camera);
        return [((corner.x + 1) / 2) * canvas.clientWidth, ((1 - corner.y) / 2) * canvas.clientHeight];
      };
      const [left, top] = seen(-wide / 2, high / 2);
      const [right, bottom] = seen(wide / 2, -high / 2);
      const [across, down] = [(right - left) / screen.offsetWidth, (bottom - top) / screen.offsetHeight];
      screen.style.transform = `translate(${(left - screen.offsetLeft).toFixed(2)}px,${(top - screen.offsetTop).toFixed(2)}px) scale(${across.toFixed(4)},${down.toFixed(4)})`;
    },
    clear: () => sizes.disconnect(),
  };
}
