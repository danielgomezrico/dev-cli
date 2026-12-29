import { LIGHTS, sculpted, type LightName, type LightPreset } from 'claymation/kit';
import { mountStage, type MountedStage } from 'claymation/mount';
import { Box3, Color, Ray, Vector3, type Object3D } from 'three';
import { Spring, type Reading } from '../story/clock';
import type { Draw } from '../story/drawing';
import { createBubbles } from './bubbles';
import { createPanel } from './panel';
import { BREATH, LEAN, createPuppets, type ClayCast } from './puppets';
import type { Built, ClayWorld, Sculpts } from './world';

/** Poses a beat: near the 12 a second of stop motion shot on twos, and always one exactly on each quarter beat. */
const POSES = 8;
const RESERVE = 4;
const PIXELS = { finger: 9e5, mouse: 2.2e6 };
/** A refresh this late, in ms, means the graphics card is behind. */
const BEHIND = 45;
const PRESS = -3;

const isColor = (field: number) => field === 0 || field === 3 || field === 4 || field === 6;
const presetOf = (light: LightName | LightPreset): LightPreset => (typeof light === 'string' ? LIGHTS[light] : light);
function blend(a: LightPreset, b: LightPreset, p: number) {
  return a.map((from, i) => {
    const to = b[i];
    if (Array.isArray(from) && Array.isArray(to)) return from.map((n, axis) => n + (to[axis] - n) * p);
    if (isColor(i)) return new Color(from as number).lerp(new Color(to as number), p).getHex();
    return (from as number) + ((to as number) - (from as number)) * p;
  }) as unknown as LightPreset;
}

/** Sculpting takes seconds and would freeze the page, so a worker does it. Without one the page sculpts by itself. */
function askSculptor(hire?: () => Worker): Promise<Sculpts | null> {
  if (!hire) return Promise.resolve(null);
  return new Promise((resolve) => {
    try {
      const worker = hire();
      const done = (pieces: Sculpts | null) => {
        worker.terminate();
        resolve(pieces);
      };
      worker.onmessage = ({ data }) => done(data);
      worker.onerror = () => done(null);
    } catch {
      resolve(null);
    }
  });
}

/** Notes which cues and idle motions a scene really reads, so the lab knows what is drawn. */
function watched(clock: Reading, cues: Set<string>, idle: Set<string>): Reading {
  return {
    ...clock,
    since: (cue) => (cues.add(cue), clock.since(cue)),
    sinceLast: (cue, late) => (cues.add(cue), clock.sinceLast(cue, late)),
    pulse: (cue, fade) => (cues.add(cue), clock.pulse(cue, fade)),
    sway: (beats, shift = 0) => (idle.add(`${beats}:${shift}`), clock.sway(beats, shift)),
  };
}

/** Tells the story in clay, on the story's clock. `root` is the .clay box of the world: see kit/example-clay. */
export function drawClay(root: HTMLElement, world: ClayWorld, hire?: () => Worker): Draw {
  return ({ story, score, clock, isCalm }) => {
    const controller = new AbortController();
    const canvas = document.createElement('canvas');
    root.prepend(canvas);
    const puppets = createPuppets(world.cast as ClayCast, score);
    const springs = new Map(puppets.ids.map((id) => [id, new Spring()]));
    const cues = new Set<string>();
    const idle = new Set<string>();
    let every = 1;
    const held = clock.seenThrough((total) => (isCalm() ? score.paceOf(clock.step()).loopFrom - 1 : (Math.floor((total * POSES) / every + 1e-6) * every) / POSES));
    const seen = watched(held, cues, idle);

    let stage: MountedStage | undefined;
    let built: Built = {};
    let lights = { from: presetOf(world.light[score.steps[0].id]), to: presetOf(world.light[score.steps[0].id]) };
    const litNow = () => blend(lights.from, lights.to, isCalm() ? 1 : Math.min(1, Math.max(0, held.total() / score.turnOf(held.step()))));

    // The set's own time, for the sea and the wind. It never jumps when a step begins.
    let frames = 0;
    let shot = '';
    let shotAt = 0;
    const bubbles = createBubbles(root, score, () => void shoot(true));
    const panel = createPanel(story, () => void shoot(true));
    const fps = (POSES * score.bpm) / 60;

    function actor(id: string): Object3D {
      const found = built.actors?.[id];
      if (!found) throw new Error(`The clay world builds no actor "${id}"`);
      return found;
    }
    function pose(time: number) {
      for (const id of puppets.ids) puppets.pose(id, actor(id), held, springs.get(id)!.value);
      built.play?.(seen, time);
      if (stage) {
        bubbles.pose(built.bubbles ?? {}, actor, stage.camera, canvas, held, (id) => springs.get(id)!.value);
        if (built.panel) panel.pose(built.panel, stage.camera, canvas);
        stage.set.setLight(litNow());
        stage.renderer.toneMappingExposure = stage.set.exposure;
      }
    }

    /** Shoots the pose of this moment, unless it is on the screen already. */
    function shoot(now = false) {
      if (!stage) return;
      const next = `${held.step()} ${held.total()}`;
      if (next === shot && !now) return;
      const passed = shot.startsWith(`${held.step()} `) ? Math.round((held.total() - Number(shot.split(' ')[1])) * POSES) : 1;
      const dt = Math.min(0.25, (performance.now() - shotAt) / 1000);
      springs.forEach((spring) => spring.step(0, dt));
      frames += Math.max(1, passed);
      shot = next;
      shotAt = performance.now();
      stage.shoot(frames / fps);
      return true;
    }

    let raf = 0;
    let drewAt = 0;
    let late: boolean[] = [];
    function loop(now: number) {
      raf = requestAnimationFrame(loop);
      if (drewAt) {
        late.push(now - drewAt > BEHIND);
        drewAt = 0;
        // A slow card shoots on fours: still stop motion, and still on the beat.
        if (late.length >= 8) {
          if (late.filter(Boolean).length >= 5) every = POSES / RESERVE;
          late = [];
        }
      }
      if (shoot()) drewAt = now;
    }
    function setPresent(present: boolean) {
      cancelAnimationFrame(raf);
      drewAt = 0;
      if (present) raf = requestAnimationFrame(loop);
    }

    const ready = askSculptor(hire)
      .then((from) =>
        mountStage({
          canvas,
          clear: true,
          keys: false,
          // Holds still: this file says when a frame is shot. No loop either, the time given is the time shown.
          params: new URLSearchParams('t=0'),
          overrides: { fps, seconds: 0 },
          maxPixels: matchMedia('(pointer:coarse)').matches ? PIXELS.finger : PIXELS.mouse,
          scene: {
            meta: { ...world.meta, light: lights.to },
            build(ctx) {
              built = sculpted({ from }, () => world.build(ctx));
              return { update: pose, resize: (aspect) => built.resize?.(aspect) };
            },
          },
        }),
      )
      .then((mounted) => {
        if (controller.signal.aborted) return mounted.dispose();
        stage = mounted;
        shoot(true);
        root.dataset.ready = '';
      })
      .catch((error) => {
        // No WebGL here: sky, words and sound go on, with whatever the page marks .flat.
        console.warn('The clay could not be shown', error);
        story.dataset.flat = '';
      });

    function touched(x: number, y: number) {
      if (!stage) return;
      const { left, top, width, height } = canvas.getBoundingClientRect();
      const eye = stage.camera.position.clone();
      const aim = new Vector3(((x - left) / width) * 2 - 1, 1 - ((y - top) / height) * 2, 0.5).unproject(stage.camera).sub(eye).normalize();
      const ray = new Ray(eye, aim);
      const pressable = [...puppets.ids.map((id) => ({ id, body: actor(id) })), ...bubbles.ownersOf(built.bubbles ?? {}).map(({ of, body }) => ({ id: of, body }))];
      const hits = pressable.flatMap(({ id, body }) => {
        const at = ray.intersectBox(new Box3().setFromObject(body), new Vector3());
        return at ? [{ id, far: at.distanceTo(eye) }] : [];
      });
      return hits.sort((a, b) => a.far - b.far)[0]?.id;
    }
    canvas.addEventListener('pointermove', ({ clientX, clientY, pointerType }) => {
      if (pointerType === 'mouse') canvas.style.cursor = touched(clientX, clientY) ? 'pointer' : '';
    }, { signal: controller.signal });

    return {
      show(step, jump) {
        lights = { from: litNow(), to: presetOf(world.light[step]) };
        puppets.send(step, jump, held.total());
      },
      setPresent,
      touchAt(x, y) {
        const id = touched(x, y);
        if (!id) return;
        const squash = () => {
          springs.get(id)!.kick(PRESS);
          // The first give is seen at once, not on the next pose.
          springs.get(id)!.step(0, 0.03);
          shotAt = performance.now();
          shoot(true);
        };
        return { note: actor(id).userData.note, squash };
      },
      async settle() {
        await ready;
        shoot();
      },
      measure(step) {
        if (!stage) throw new Error('The clay is not on the screen: this browser has no WebGL, or the world does not build');
        cues.clear();
        idle.clear();
        shoot(true);
        const { left, top, width, height } = canvas.getBoundingClientRect();
        const { camera } = stage;
        const placed = puppets.onCue().map(({ id, cue }) => {
          const { min, max } = new Box3().setFromObject(actor(id));
          const corners = [min.x, max.x].flatMap((x) => [min.y, max.y].flatMap((y) => [min.z, max.z].map((z) => new Vector3(x, y, z).project(camera))));
          const xs = corners.map(({ x }) => left + ((x + 1) / 2) * width);
          const ys = corners.map(({ y }) => top + ((1 - y) / 2) * height);
          return { cue, box: new DOMRect(Math.min(...xs), Math.min(...ys), Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)) };
        });
        return {
          late: [...puppets.late(step, POSES / every), ...bubbles.late(step, POSES / every)],
          drawn: [...cues],
          placed,
          idle: [...puppets.ids.flatMap(() => [BREATH, LEAN]), ...[...idle].map((name) => Number(name.split(':')[0]))],
        };
      },
      clear() {
        controller.abort();
        bubbles.clear();
        panel.clear();
        cancelAnimationFrame(raf);
        stage?.dispose();
        canvas.remove();
        delete root.dataset.ready;
        delete story.dataset.flat;
      },
    };
  };
}
