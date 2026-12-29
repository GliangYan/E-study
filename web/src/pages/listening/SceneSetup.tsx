import { CheckCircleFilled, CloseOutlined } from '@ant-design/icons';
import './scene-setup.css';

const roles = [
  { role: '服务员', image: 'restaurant/counter.jpg' },
  { role: '酒店前台', image: 'hotel/counter.jpg' },
  { role: '出租车司机', image: 'taxi/driver.jpg' },
];

export function SceneSetup({
  value,
  onChange,
  disabled,
}: {
  value: string;
  onChange: (value: string) => void;
  disabled: boolean;
}) {
  return (
    <fieldset className="ls-role" disabled={disabled}>
      <legend>你想扮演谁？</legend>
      <div className="ls-roles">
        {roles.map(({ role, image }) => {
          const selected = value.trim() === role;
          return (
            <button
              type="button"
              key={role}
              aria-pressed={selected}
              style={{
                backgroundImage: 'url(' + import.meta.env.BASE_URL + 'listening/' + image + ')',
              }}
              onClick={() => onChange(selected ? '' : role)}
            >
              {selected && <CheckCircleFilled aria-hidden="true" />}
              {role}
            </button>
          );
        })}
      </div>
      <div className="ls-role-input">
        <input
          aria-label="我的角色"
          maxLength={20}
          value={value}
          placeholder="输入其他角色，留空随机分配"
          onChange={(e) => onChange(e.target.value)}
        />
        {value && (
          <button type="button" aria-label="清空角色" onClick={() => onChange('')}>
            <CloseOutlined />
          </button>
        )}
      </div>
    </fieldset>
  );
}
