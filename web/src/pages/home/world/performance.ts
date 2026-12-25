import { settings } from './config';
export function quality(compact: boolean) {
  const cfg = settings.performance;
  const max = compact ? cfg.mobileDpr : cfg.maxDpr;
  let scale = Math.min(max, window.devicePixelRatio);
  let frames = 0,
    seconds = 0;
  return {
    ratio(w: number, h: number) {
      return Math.min(scale, Math.sqrt((compact ? cfg.lowPixels : cfg.maxPixels) / (w * h)));
    },
    sample(dt: number) {
      frames++;
      seconds += dt;
      if (seconds < 2) return false;
      const fps = frames / seconds;
      seconds = frames = 0;
      const before = scale;
      if (fps < (compact ? 27 : 45)) scale = Math.max(0.68, scale - 0.16);
      else if (fps > 57) scale = Math.min(max, window.devicePixelRatio, scale + 0.08);
      return scale !== before;
    },
    bloom() {
      return !compact && scale >= 0.88;
    },
  };
}
