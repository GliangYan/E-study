import { SettingOutlined } from '@ant-design/icons';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import { accentOf, isNatural } from '@/shared/speech/browserSpeech';
import type { Accent } from '@/shared/speech/speechSettings';
import type { BrowserSpeech } from '@/shared/speech/useBrowserSpeech';

/** The least and the most the speed may be set to: the range the settings keep. */
const RATE_LEAST = 0.5;
const RATE_MOST = 1.5;
const RATE_STEP = 0.05;

const ACCENTS: ReadonlyArray<{ accent: Accent; said: string }> = [
  { accent: 'us', said: '美音' },
  { accent: 'uk', said: '英音' },
];

interface Props {
  speech: BrowserSpeech;
  word: string;
  systemOnly?: boolean;
  children?: ReactNode;
  /** The panel was put away: the keyboard goes back to the word. */
  onClosed: () => void;
}

/**
 * The gear in the toolbar, and the panel it opens: in which accent,
 * how fast, in whose voice, and whether a word is read aloud at all. What is
 * chosen here is heard on the very next word.
 */
export function SpeechSettings({ speech, word, onClosed, systemOnly, children }: Props) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const { settings, changeSettings, voices } = speech;

  useEffect(() => {
    if (!open) return undefined;
    const shut = (): void => {
      setOpen(false);
      onClosed();
    };
    // A click anywhere else, or Escape, puts the panel away.
    const elsewhere = (event: PointerEvent): void => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) shut();
    };
    const escape = (event: KeyboardEvent): void => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      shut();
    };
    document.addEventListener('pointerdown', elsewhere);
    document.addEventListener('keydown', escape);
    return () => {
      document.removeEventListener('pointerdown', elsewhere);
      document.removeEventListener('keydown', escape);
    };
  }, [open, onClosed]);

  /** The English voices the browser has, the natural ones of Edge first. */
  const listed = useMemo(
    () => [...voices].sort((one, other) => Number(isNatural(other)) - Number(isNatural(one))),
    [voices],
  );

  const changeAccent = (accent: Accent): void => {
    // A voice of the other accent would go on being read in: the choice is
    // left to the accent again.
    const chosen = listed.find((voice) => voice.name === settings.voiceName);
    const keeps = settings.voiceName?.startsWith('system:')
      ? settings.accent === accent
      : chosen && accentOf(chosen) === accent;
    if (settings.voiceName?.startsWith('system:') && !keeps) {
      changeSettings({ accent, voiceName: accent === 'uk' ? 'system:Daniel' : 'system:Samantha' });
      return;
    }
    changeSettings(keeps ? { accent } : { accent, voiceName: null });
  };

  const panelLabel = children ? '学习设置' : '声音设置';
  return (
    <>
      <fieldset className="study-accents" aria-label="发音试听">
        {ACCENTS.map(({ accent, said }) => (
          <button
            key={accent}
            type="button"
            aria-label={'试听' + said}
            aria-pressed={settings.accent === accent}
            onClick={() => {
              changeAccent(accent);
              speech.speak(word, true);
              onClosed();
            }}
          >
            {said}
          </button>
        ))}
      </fieldset>
      <div className="study-settings" ref={root}>
        <button
          type="button"
          className="study-gear"
          aria-label={panelLabel}
          aria-expanded={open}
          aria-controls="study-sound-settings"
          onClick={() => {
            if (open) onClosed();
            else speech.refreshVoices();
            setOpen(!open);
          }}
        >
          <SettingOutlined /> {children ? '学习设置' : '音色与语速'}
        </button>
        {open ? (
          <section
            className="study-settings-panel"
            id="study-sound-settings"
            aria-label={panelLabel}
          >
            {children}
            <div className="study-setting">
              <span className="study-setting-name">口音</span>
              {ACCENTS.map(({ accent, said }) => (
                <label key={accent} className="study-choice">
                  <input
                    type="radio"
                    name="study-accent"
                    checked={settings.accent === accent}
                    onChange={() => changeAccent(accent)}
                  />
                  {said}
                </label>
              ))}
            </div>
            <label className="study-setting">
              <span className="study-setting-name">
                语速 <output>{settings.rate}×</output>
              </span>
              <input
                type="range"
                min={RATE_LEAST}
                max={RATE_MOST}
                step={RATE_STEP}
                value={settings.rate}
                onChange={(event) => changeSettings({ rate: Number(event.target.value) })}
              />
            </label>
            <label className="study-setting">
              <span className="study-setting-name">音色</span>
              <select
                value={settings.voiceName ?? ''}
                onChange={(event) => {
                  const name = event.target.value;
                  if (name.startsWith('system:')) {
                    changeSettings({
                      voiceName: name,
                      accent: name === 'system:Daniel' ? 'uk' : 'us',
                    });
                    return;
                  }
                  const voice = listed.find((v) => v.name === event.target.value);
                  changeSettings({
                    voiceName: voice?.name ?? null,
                    accent: voice ? (accentOf(voice) ?? settings.accent) : settings.accent,
                  });
                }}
              >
                <option value="">有道词典发音</option>
                <optgroup label="系统音频 · macOS">
                  {['Samantha', 'Daniel', 'Kathy', 'Fred'].map((name) => (
                    <option key={name} value={'system:' + name}>
                      {name} · {name === 'Daniel' ? '英音' : '美音'}
                    </option>
                  ))}
                </optgroup>
                {!systemOnly &&
                  listed.map((voice) => (
                    <option key={voice.voiceURI} value={voice.name}>
                      {voice.name}
                    </option>
                  ))}
              </select>
            </label>
            <label className="study-setting study-setting-sound">
              <input
                type="checkbox"
                checked={settings.sound}
                onChange={(event) => changeSettings({ sound: event.target.checked })}
              />
              <span className="study-setting-name">读出单词</span>
            </label>
            <button type="button" className="study-gear" onClick={() => speech.speak(word, true)}>
              试听当前词
            </button>
            <p className="study-settings-note">
              单词默认使用有道。系统音频由 Mac 生成，例句也使用所选的系统音色。
            </p>
            {!systemOnly && voices.length === 0 ? (
              <p className="study-settings-note">浏览器没有英语音色，仍可使用有道词典发音。</p>
            ) : null}
          </section>
        ) : null}
      </div>
    </>
  );
}
