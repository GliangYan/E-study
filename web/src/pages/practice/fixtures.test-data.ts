import type { PracticeSession, PracticeTurn } from '@/shared/api/practice';

export function practiceTurn(overrides: Partial<PracticeTurn> = {}): PracticeTurn {
  return {
    turn_no: 1,
    other_line: 'Are you ready to order?',
    other_line_zh: '您准备好点餐了吗？',
    other_line_audio: null,
    options: [
      'Could I see the menu, please?',
      'It was yesterday.',
      'I am a window.',
      'Go away.',
    ].map((text) => ({ text, audio: null, correct: null, why: null })),
    attempts: [],
    hint: null,
    result: null,
    ...overrides,
  };
}

export function practiceSession(overrides: Partial<PracticeSession> = {}): PracticeSession {
  return {
    id: 'test-session',
    status: 'active',
    demo: true,
    source: 'given',
    topic: '餐厅点餐',
    difficulty: 'B1',
    scenario: {
      title_zh: '雨夜的小餐厅',
      title_en: 'A little restaurant',
      category: '餐饮',
      setting_en: 'A quiet restaurant on a rainy evening.',
      other_name: 'Daniel',
      other_role: 'Waiter',
      other_gender: 'male',
      player_role: 'Guest',
      goal_en: 'Order your dinner.',
    },
    scene_image: null,
    portrait_image: null,
    turn_count: 4,
    current_turn: 1,
    score: 0,
    turn: practiceTurn(),
    summary: null,
    ...overrides,
  };
}
