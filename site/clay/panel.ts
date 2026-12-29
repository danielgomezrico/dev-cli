import { Vector3, type Object3D, type PerspectiveCamera } from 'three';

/** A sculpted frame around real text. `body` is built with a screen `wide` by 1, its face at z 0; `stem` is 1 tall, its foot at y 0. */
export type ClayPanel = { body: Object3D; stem: Object3D; wide: number; z: number };

/** Fits the clay to the `[data-panel]` of the page at any window size, so the words stay crisp and the frame stays clay. */
export function createPanel(story: HTMLElement, changed: () => void) {
  const screen = story.querySelector<HTMLElement>('[data-panel]');
  const sizes = new ResizeObserver(changed);
  if (screen) sizes.observe(screen);
  const [ahead, spot] = [new Vector3(), new Vector3()];

  return {
    pose({ body, stem, wide, z }: ClayPanel, camera: PerspectiveCamera, canvas: HTMLElement) {
      if (!screen) return;
      const { offsetLeft: left, offsetTop: top, offsetWidth: across, offsetHeight: tall } = screen;
      camera.updateMatrixWorld();
      spot.set(((left + across / 2) / canvas.clientWidth) * 2 - 1, 1 - ((top + tall / 2) / canvas.clientHeight) * 2, 0.5).unproject(camera).sub(camera.position);
      spot.multiplyScalar((z - camera.position.z) / spot.z).add(camera.position);
      const depth = camera.getWorldDirection(ahead).dot(body.position.copy(spot).sub(camera.position));
      const unit = canvas.clientHeight / (2 * Math.tan((camera.fov * Math.PI) / 360) * depth);
      const high = tall / unit;
      body.position.copy(spot);
      body.quaternion.copy(camera.quaternion);
      body.scale.set(across / unit / wide, high, high);
      stem.position.set(spot.x, 0, z - high * 0.2);
      stem.scale.set(1, Math.max(0.05, spot.y - high * 0.4), 1);
    },
    clear: () => sizes.disconnect(),
  };
}
