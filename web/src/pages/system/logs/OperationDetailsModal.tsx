import type { OperationLogView } from '@/shared/api/types';

import { Button, Descriptions, Modal, Tag } from 'antd';
import dayjs from 'dayjs';

import { actionNamed, moduleNamed } from '../logNames';

/** How a moment is read: to the second, in the reader's own time. */
const TIME_FORMAT = 'YYYY-MM-DD HH:mm:ss';

/**
 * One write, whole: who did what to which, what was sent, whether it worked,
 * and the request to quote. What was sent is what the backend wrote down,
 * with the secret values already taken out.
 */
export function OperationDetailsModal({
  log,
  onClose,
}: {
  log: OperationLogView;
  onClose: () => void;
}) {
  return (
    <Modal
      title="操作详情"
      open
      onCancel={onClose}
      footer={<Button onClick={onClose}>关闭</Button>}
      width={640}
    >
      <Descriptions
        column={1}
        size="small"
        items={[
          { key: 'who', label: '操作人', children: log.username },
          {
            key: 'what',
            label: '做了什么',
            children: `${moduleNamed(log.module)} · ${actionNamed(log.action)}`,
          },
          { key: 'target', label: '对象', children: log.target || '—' },
          {
            key: 'result',
            label: '结果',
            children: log.success ? <Tag color="success">成功</Tag> : <Tag color="error">失败</Tag>,
          },
          // Only what went wrong is worth a line: that it worked says the line above.
          ...(log.success
            ? []
            : [{ key: 'error', label: '错误', children: log.error_message || '—' }]),
          { key: 'duration', label: '耗时', children: `${log.duration_ms} ms` },
          { key: 'from', label: '地址', children: log.ip || '—' },
          { key: 'at', label: '时间', children: dayjs(log.created_at).format(TIME_FORMAT) },
          { key: 'request', label: '请求编号', children: <code>{log.request_id}</code> },
          {
            key: 'params',
            label: '参数',
            // Laid out to be read. A write that sent nothing says so, in words.
            children: (
              <pre className="log-params">
                {log.params === null || log.params === undefined
                  ? '—'
                  : JSON.stringify(log.params, null, 2)}
              </pre>
            ),
          },
        ]}
      />
    </Modal>
  );
}
