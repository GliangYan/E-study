// Check both distribution modes before publishing. Scripts stay out of the signed-in client.
import { readFileSync } from 'node:fs';
import scenes from '../../contracts/listening.json' with { type: 'json' };
export function checkListening() {
  const root = new URL('../public/', import.meta.url);
  for (const scene of scenes) {
    if (!readFileSync(new URL(scene.background, root)).length)
      throw Error('缺少背景图 ' + scene.id);
    for (const { level, steps } of scene.levels) {
      const name = scene.id + ' ' + level;
      if (steps.length < 1 || steps.length > 10) throw Error(name + ' 必须有 1～10 项');
      const ids = new Set<string>();
      for (const step of steps) {
        const field = scene.fields.find((f) => f.id === step.id);
        if (
          !field ||
          ids.has(step.id) ||
          field.options.length !== 3 ||
          new Set(field.options.map((o) => o.id)).size !== 3 ||
          !field.options.some((o) => o.id === step.correct)
        )
          throw Error(name + ' 字段或选项无效 ' + step.id);
        ids.add(step.id);
        const wav = readFileSync(new URL(step.audio, root));
        const backup = readFileSync(new URL(step.audio.replace(/\.wav$/, '.m4a'), root));
        if (
          wav.length <= 44 ||
          wav.toString('ascii', 0, 4) !== 'RIFF' ||
          wav.toString('ascii', 8, 12) !== 'WAVE' ||
          backup.toString('ascii', 4, 8) !== 'ftyp'
        )
          throw Error(name + ' 音频无效 ' + step.audio);
      }
    }
  }
}
