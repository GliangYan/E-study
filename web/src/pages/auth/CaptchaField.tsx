import type { Captcha } from '@/shared/api/types';

import { Button, Form, Input } from 'antd';

/** How many characters a captcha counts. */
const CAPTCHA_LENGTH = 4;

/** The captcha as a picture the page can show: its SVG, inline. */
function captchaSource(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

interface CaptchaInputProps {
  /** Given by the form, and passed on to the input so that the label finds it. */
  id?: string;
  value?: string;
  /** Given by the form, as forms give it: the value, not the event it came in. */
  onChange?: (value: string) => void;
  captcha: Captcha;
  refreshing: boolean;
  onRefresh: () => void;
}

function CaptchaInput({ id, value, onChange, captcha, refreshing, onRefresh }: CaptchaInputProps) {
  return (
    <div className="captcha-row">
      <Input
        id={id}
        className="captcha-input"
        value={value}
        onChange={(event) => onChange?.(event.target.value)}
        autoComplete="off"
        maxLength={CAPTCHA_LENGTH}
        placeholder="图中的 4 个字符，不区分大小写"
      />
      <Button
        type="default"
        className="captcha-image"
        onClick={onRefresh}
        loading={refreshing}
        aria-label="换一张验证码"
        title="看不清？换一张"
      >
        {!refreshing ? <img src={captchaSource(captcha.image)} alt="验证码" /> : null}
      </Button>
    </div>
  );
}

/**
 * A captcha and the field its answer goes into. The picture is a button, so
 * that somebody who cannot read it gets another one with one click.
 */
export function CaptchaField(props: Omit<CaptchaInputProps, 'id' | 'value' | 'onChange'>) {
  return (
    <Form.Item
      name="captcha_code"
      label="验证码"
      rules={[{ required: true, whitespace: true, message: '请输入验证码' }]}
    >
      <CaptchaInput {...props} />
    </Form.Item>
  );
}
