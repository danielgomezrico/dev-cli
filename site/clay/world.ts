import type { LightName, LightPreset } from 'claymation/kit';
import type { SceneContext, SceneMeta } from 'claymation/stage';
import type { Object3D } from 'three';
import type { Reading } from '../story/clock';
import type { ClayBubble } from './bubbles';
import type { ClayPanel } from './panel';
import type { ClayCast } from './puppets';

/** The `floor` of a piece that stands on nothing. Left out, claymation puts a floor at 0 and darkens all that is below it. */
export const AFLOAT = -1e3;

export type Built = {
  /** By the names of the cast. */
  actors?: Record<string, Object3D>;
  /** By the data-bubble of their words. */
  bubbles?: Record<string, ClayBubble>;
  /** The clay around the `[data-panel]` of the page. */
  panel?: ClayPanel;
  /** Everything else that moves. `story` counts beats, `time` is the set's own, in seconds. */
  play?(story: Reading, time: number): void;
  resize?(aspect: number): void;
};
/** One clay world for the whole story. claymation's shapes.md says how to model, its set-light-lens.md how to frame. */
export type ClayWorld = {
  meta?: Pick<SceneMeta, 'set' | 'lens'>;
  /** The light of each step. */
  light: Record<string, LightName | LightPreset>;
  cast: ClayCast;
  build(ctx: SceneContext): Built;
};
export type Sculpts = object[];
