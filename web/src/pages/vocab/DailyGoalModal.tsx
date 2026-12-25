import type { VocabDictionary } from '@/shared/api/vocab';

import { useMutation } from '@tanstack/react-query';
import { Form, InputNumber, Modal } from 'antd';
import { useState } from 'react';

import { patchMine } from '@/shared/api/vocab';
import { DAILY_GOAL_HINT, DAILY_GOAL_LEAST, DAILY_GOAL_MOST } from '@/shared/limits';

import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';

interface DailyGoalForm {
  per_day: number;
}

interface DailyGoalModalProps {
  dictionary: VocabDictionary;
  onClose: () => void;
  /** Once the backend has taken it: the goal as it now stands. */
  onSaved: (perDay: number) => void;
}

/**
 * How many new words a task made of this dictionary holds. A number the
 * backend would not take is refused by the field itself rather than quietly
 * made the nearest one that it would; and if the backend objects all the
 * same, it is said under the field.
 */
export function DailyGoalModal({ dictionary, onClose, onSaved }: DailyGoalModalProps) {
  const [form] = Form.useForm<DailyGoalForm>();
  const [failure, setFailure] = useState<unknown>(null);

  const save = useMutation({
    mutationFn: (perDay: number) => patchMine(dictionary.id, { per_day: perDay }),
  });

  const submit = async ({ per_day }: DailyGoalForm): Promise<void> => {
    setFailure(null);
    try {
      await save.mutateAsync(per_day);
      onSaved(per_day);
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Modal
      title={`每日目标：${dictionary.name}`}
      open
      onCancel={onClose}
      okText="保存"
      cancelText="取消"
      confirmLoading={save.isPending}
      onOk={() => form.submit()}
      width={420}
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      <Form<DailyGoalForm>
        form={form}
        layout="vertical"
        requiredMark={false}
        initialValues={{ per_day: dictionary.mine?.per_day }}
        onFinish={(values) => void submit(values)}
      >
        <Form.Item
          name="per_day"
          label="每天学几个新词"
          extra="每天的任务里有几个新词。改了以后，之后开的组按新的来，已经开的那组不变。"
          rules={[
            { required: true, message: '请填一个数' },
            {
              type: 'integer',
              min: DAILY_GOAL_LEAST,
              max: DAILY_GOAL_MOST,
              message: DAILY_GOAL_HINT,
            },
          ]}
        >
          {/* With no least and most of its own, and left as typed when the field is
              left: a number outside them is the rule's to refuse, where the person
              looks. Bounded here, the field would show 101 and quietly hold 10. */}
          <InputNumber precision={0} changeOnBlur={false} style={{ width: '100%' }} />
        </Form.Item>
      </Form>
    </Modal>
  );
}
