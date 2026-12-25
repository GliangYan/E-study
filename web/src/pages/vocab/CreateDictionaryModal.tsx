import type { VocabCreateDictionary, VocabCreateDictionaryView } from '@/shared/api/vocab';

import { useMutation } from '@tanstack/react-query';
import { Form, Input, Modal, Typography } from 'antd';
import { useState } from 'react';

import { createDictionary } from '@/shared/api/vocab';
import { secondsToWait } from '@/shared/api/envelope';
import {
  DICTIONARY_DESCRIPTION_MAX_LENGTH,
  DICTIONARY_NAME_MAX_LENGTH,
  DICTIONARY_WORDS_MOST,
} from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';
import { useWaiting } from '@/shared/ui/useWaiting';
import { wordsOf } from './wordList';

interface NewDictionary {
  name: string;
  description?: string;
  /** The list as it was pasted, before it is read as words. */
  words: string;
}

interface CreateDictionaryModalProps {
  onClose: () => void;
  /** Once the backend has made it: what came of the list. */
  onCreated: (made: VocabCreateDictionaryView) => void;
}

/** What is said of the list while it is being pasted, and before it can be sent. */
function problemWith(text: string): string | null {
  const count = wordsOf(text).length;
  if (count === 0) return '请粘贴至少一个词，一行一个';
  if (count > DICTIONARY_WORDS_MOST)
    return `一本词典最多 ${DICTIONARY_WORDS_MOST} 个词，再多请分成几本`;
  return null;
}

/**
 * A dictionary of one's own, made from a list of words pasted in: what it is
 * called, a word about it, and the words. The list is sent one word a line,
 * tidied as the backend keeps words; what the backend still objects to it
 * says of a field, and that is where it is shown.
 *
 * A few may be made in an hour, no more: when the backend says to wait, the
 * form says for how long.
 */
export function CreateDictionaryModal({ onClose, onCreated }: CreateDictionaryModalProps) {
  const [form] = Form.useForm<NewDictionary>();
  const [failure, setFailure] = useState<unknown>(null);
  // The list as it stands, to say how many words it holds while it is pasted into.
  const [pasted, setPasted] = useState('');
  const { secondsLeft, waitFor } = useWaiting();

  const save = useMutation({
    mutationFn: (input: VocabCreateDictionary) => createDictionary(input),
  });

  const submit = async (values: NewDictionary): Promise<void> => {
    setFailure(null);
    const description = values.description?.trim();
    const input: VocabCreateDictionary = {
      name: values.name.trim(),
      description: description || undefined,
      words: wordsOf(values.words),
    };
    try {
      const made = await save.mutateAsync(input);
      onCreated(made);
    } catch (error) {
      const seconds = secondsToWait(error);
      if (seconds !== null) waitFor(seconds);
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Modal
      title="新建词典"
      open
      onCancel={onClose}
      okText="创建"
      cancelText="取消"
      confirmLoading={save.isPending}
      onOk={() => form.submit()}
      width={560}
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      {secondsLeft > 0 ? <output className="wait-notice">还要等 {secondsLeft} 秒</output> : null}
      <Form<NewDictionary>
        form={form}
        layout="vertical"
        requiredMark={false}
        onFinish={(values) => void submit(values)}
      >
        <Typography.Paragraph>
          只有你自己看得到这本词典。词表里的词先在词库里找，找不到的也收进来，仅保存单词，不自动生成释义和例句。
        </Typography.Paragraph>
        <Form.Item
          name="name"
          label="名字"
          rules={[
            { required: true, whitespace: true, message: '请给词典起个名字' },
            {
              max: DICTIONARY_NAME_MAX_LENGTH,
              message: `名字最多 ${DICTIONARY_NAME_MAX_LENGTH} 个字符`,
            },
          ]}
        >
          <Input maxLength={DICTIONARY_NAME_MAX_LENGTH} autoComplete="off" />
        </Form.Item>
        <Form.Item name="description" label="说明" extra="可不填">
          <Input.TextArea rows={2} maxLength={DICTIONARY_DESCRIPTION_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="words"
          label="单词表"
          extra={
            pasted.trim() === '' ? (
              `一行一个词或者一个短语，最多 ${DICTIONARY_WORDS_MOST} 个。`
            ) : (
              // How many words the list holds is the list's own answer: said as one sentence.
              <output>{wordsOf(pasted).length} 个词。一行一个词或者一个短语。</output>
            )
          }
          rules={[
            {
              validator: (_rule, text: string) => {
                const problem = problemWith(text ?? '');
                return problem === null ? Promise.resolve() : Promise.reject(new Error(problem));
              },
            },
          ]}
        >
          <Input.TextArea
            rows={10}
            placeholder={'cancel\nice cream\nMr.'}
            autoComplete="off"
            onChange={(event) => setPasted(event.target.value)}
          />
        </Form.Item>
      </Form>
    </Modal>
  );
}
