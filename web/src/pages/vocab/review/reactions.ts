export type Mood =
  'ready' | 'annoyed' | 'angry' | 'fire' | 'smash' | 'praise' | 'correct' | 'reveal';
export type Pose = { mood: Mood; line: string; serial: number };
export const SHOO_MS = 950;
export const idle: Pose = { mood: 'ready', line: '你拼，我敲', serial: 0 };
export function onMistake(wrong: number, total: number): Mood {
  if (wrong * 5 > total * 4) return 'smash';
  if (wrong * 2 > total) return 'fire';
  return 'angry';
}
export function fastAndClean(word: string, elapsed: number, mistakes: number) {
  return mistakes === 0 && elapsed <= Math.max(3000, Array.from(word).length * 650);
}
const lines: Record<Mood, string[]> = {
  ready: ['下一词，来吧', '键盘就绪', '这次看你的'],
  annoyed: ['别烦我，忙着呢', '爪子都要打结了', '嘘，在想单词'],
  angry: ['喵，敲错了', '看清再敲呀', '这键不对'],
  fire: ['尾巴都炸毛了', '我的胡子着火了', '冷静，我要冷静'],
  smash: ['这屏幕我不要了', '换台电脑吧'],
  praise: ['Great!', 'Perfect!', 'Excellent!', 'Good!', 'Brilliant!', 'Amazing!'],
  correct: ['拼对了', '这回对了', '稳稳拿下'],
  reveal: ['记住它，下次再战'],
};
export function react(mood: Mood, serial: number): Pose {
  const choices = lines[mood];
  return { mood, serial, line: choices[serial % choices.length] ?? '' };
}
