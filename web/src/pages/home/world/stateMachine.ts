import { gsap } from 'gsap';
import { settings } from './config';

export type Phase =
  'IDLE' | 'EXPLORE' | 'TRANSITION_TO_NAV' | 'NAVIGATION' | 'TRANSITION_TO_IDLE' | 'ENTER_MODULE';
const ease = gsap.parseEase('sine.inOut');
const approachEase = gsap.parseEase('power2.inOut');
const { timing } = settings;

export class Flight {
  state: Phase = 'IDLE';
  private from = 0;
  private elapsed = 0;
  private duration = 0;
  private inactive = 0;
  private entry = 0;
  revision = 0;
  blend = 0;
  selected = -1;
  phase = 0;
  clock = 0;
  hover = -1;
  focus = -1;
  dragging = false;
  playing = true;

  get journey() {
    return this.duration ? ease(Math.min(1, this.elapsed / this.duration)) : 1;
  }
  get approach() {
    return approachEase(this.entry);
  }
  get arrived() {
    return this.entry >= 1;
  }
  get locked() {
    return this.state === 'ENTER_MODULE';
  }
  get highlighted() {
    return this.hover >= 0 ? this.hover : this.focus;
  }
  private start(state: Phase, duration: number) {
    this.from = this.blend;
    this.duration = duration;
    this.elapsed = 0;
    this.state = state;
    this.revision++;
  }
  activity() {
    if (this.locked || this.dragging) return;
    this.inactive = 0;
    if (this.state !== 'NAVIGATION' && this.state !== 'TRANSITION_TO_NAV')
      this.start('TRANSITION_TO_NAV', timing.open);
  }
  move() {
    if (this.state === 'EXPLORE') this.inactive = 0;
    else this.activity();
  }
  explore() {
    if (this.locked) return;
    this.inactive = 0;
    this.hover = this.focus = -1;
    if (this.state !== 'EXPLORE') this.start('EXPLORE', timing.unfoldOrbit);
  }
  reset() {
    if (this.locked || this.dragging) return;
    this.inactive = 0;
    this.hover = this.focus = -1;
    this.start('TRANSITION_TO_IDLE', timing.close);
  }
  enter(index: number) {
    if (this.locked || this.dragging || index < 0 || !Number.isInteger(index)) return;
    this.selected = index;
    this.state = 'ENTER_MODULE';
  }
  tick(dt: number) {
    if (this.playing) this.clock += dt;
    if (this.locked) {
      this.entry = this.playing ? Math.min(1, this.entry + dt / timing.enter) : 1;
      return;
    }
    if (this.highlighted >= 0 || this.dragging) this.inactive = 0;
    else this.inactive += dt;
    let motion = dt;
    if (
      (this.state === 'NAVIGATION' || this.state === 'EXPLORE') &&
      this.inactive >= timing.idle &&
      this.playing
    ) {
      motion = Math.min(dt, this.inactive - timing.idle);
      this.reset();
    }
    if (!this.dragging || this.state === 'EXPLORE') {
      this.elapsed = this.playing ? this.elapsed + motion : this.duration;
      const nav = this.state === 'TRANSITION_TO_NAV' || this.state === 'NAVIGATION';
      this.blend = this.from + ((nav ? 1 : 0) - this.from) * this.journey;
      if (this.elapsed >= this.duration) {
        if (this.state === 'TRANSITION_TO_NAV') this.state = 'NAVIGATION';
        if (this.state === 'TRANSITION_TO_IDLE') this.state = 'IDLE';
      }
    }
    if (this.playing)
      this.phase +=
        ((dt * Math.PI * 2) / timing.orbit) *
        (1 - this.blend) *
        (this.state === 'EXPLORE' ? 0.38 : 1);
  }
}
