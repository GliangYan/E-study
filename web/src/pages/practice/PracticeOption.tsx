import { CheckOutlined, CloseOutlined, SoundOutlined } from '@ant-design/icons';
import type { PracticeTurn } from '@/shared/api/practice';

interface Props {
  option: PracticeTurn['options'][number];
  index: number;
  tried: boolean;
  disabled: boolean;
  reason?: string;
  choose: () => void;
  preview: () => void;
  cancelPreview: () => void;
  listen: () => void;
}

export function PracticeOption({
  option,
  index,
  tried,
  disabled,
  reason,
  choose,
  preview,
  cancelPreview,
  listen,
}: Props) {
  const letter = String.fromCharCode(65 + index);
  // A mark for what the option turned out to be, once the turn has said.
  const mark =
    option.correct === true ? (
      <CheckOutlined aria-label="正确选项" />
    ) : option.correct === false ? (
      <CloseOutlined aria-label="错误选项" />
    ) : null;
  return (
    <div
      className={`practice-option-wrap option-${index}`}
      data-correct={option.correct === true}
      data-tried={tried}
    >
      <button
        type="button"
        className="practice-option"
        disabled={disabled || tried}
        onClick={choose}
        onMouseEnter={preview}
        onMouseLeave={cancelPreview}
        onFocus={preview}
        onBlur={cancelPreview}
      >
        <span className="practice-letter">{letter}</span>
        <span lang="en">{option.text}</span>
        {mark ? <span className="practice-option-mark">{mark}</span> : null}
      </button>
      <button
        type="button"
        className="practice-option-audio"
        aria-label={`朗读选项 ${letter}`}
        onClick={listen}
      >
        <SoundOutlined aria-hidden="true" />
      </button>
      {reason ? <p className="practice-option-reason">{reason}</p> : null}
    </div>
  );
}
