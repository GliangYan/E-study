import type { LogFilters } from './logAddress';
import type { ReactNode } from 'react';

import { Button, DatePicker, Input, Select, Typography } from 'antd';

import { USERNAME_MAX_LENGTH } from '@/shared/limits';

import {
  ANY_RESULT,
  MODULE_MAX_LENGTH,
  NO_FILTERS,
  RESULT_OPTIONS,
  resultNamed,
} from './logAddress';

interface LogFiltersProps {
  /**
   * What the fields' ids start with. Each list has its own filters, and the
   * other list's are in the page too, hidden: an id shared by two fields
   * would leave one of them with no label of its own.
   */
  idPrefix: string;
  filters: LogFilters;
  /** What the person is choosing, as it changes. */
  onChange: (next: LogFilters) => void;
  /** What the person chose, once "查询" or "重置" says so — or Enter, in any field. */
  onSearch: (next: LogFilters) => void;
  /** What is wrong with what was chosen, when something is. */
  problem?: string;
  /** Whether this list is narrowed by a module too. */
  withModule: boolean;
}

/** A label and the control it names, as one thing: when the filters wrap, the two stay together. */
function Field({ id, label, children }: { id: string; label: string; children: ReactNode }) {
  return (
    <div className="table-filters__field">
      <label htmlFor={id}>{label}</label>
      {children}
    </div>
  );
}

/**
 * The filters of a list of logs: whose, which outcome, and between which
 * moments. They say nothing to the list until "查询" is pressed — or Enter,
 * in any field; "重置" asks for everything.
 *
 * The moments are picked in the reader's own time, to the second, and are
 * sent as they were picked — with the offset of this clock (`logTime`).
 */
export function LogFilters({
  idPrefix,
  filters,
  onChange,
  onSearch,
  problem,
  withModule,
}: LogFiltersProps) {
  const idOf = (field: string) => `${idPrefix}-${field}`;

  return (
    <form
      className="table-filters"
      onSubmit={(event) => {
        event.preventDefault();
        onSearch(filters);
      }}
    >
      <Field id={idOf('username')} label="用户名">
        <Input
          id={idOf('username')}
          className="filter-control filter-control--text"
          value={filters.username}
          onChange={(event) => onChange({ ...filters, username: event.target.value })}
          placeholder="登录名的一部分"
          allowClear
          maxLength={USERNAME_MAX_LENGTH}
        />
      </Field>
      <Field id={idOf('result')} label="结果">
        {/* Three choices: every option is in the page, where it can be found. */}
        <Select
          id={idOf('result')}
          className="filter-control filter-control--choice"
          virtual={false}
          value={filters.result ?? ANY_RESULT}
          onChange={(value: string) => onChange({ ...filters, result: resultNamed(value) })}
          options={RESULT_OPTIONS}
        />
      </Field>
      <Field id={idOf('from')} label="开始时间">
        <DatePicker
          id={idOf('from')}
          className="filter-control filter-control--time"
          showTime
          value={filters.from ?? null}
          onChange={(value) => onChange({ ...filters, from: value ?? undefined })}
          placeholder="不限"
        />
      </Field>
      <Field id={idOf('to')} label="结束时间">
        <DatePicker
          id={idOf('to')}
          className="filter-control filter-control--time"
          showTime
          value={filters.to ?? null}
          onChange={(value) => onChange({ ...filters, to: value ?? undefined })}
          placeholder="不限"
        />
      </Field>
      {withModule ? (
        <Field id={idOf('module')} label="模块">
          <Input
            id={idOf('module')}
            className="filter-control filter-control--choice"
            value={filters.module}
            onChange={(event) => onChange({ ...filters, module: event.target.value })}
            placeholder="如 user、role"
            allowClear
            maxLength={MODULE_MAX_LENGTH}
          />
        </Field>
      ) : null}
      {/* Together, so that when the filters wrap the two go to the next line as one. */}
      <div className="table-filters__buttons">
        <Button type="primary" htmlType="submit">
          查询
        </Button>
        <Button onClick={() => onSearch(NO_FILTERS)}>重置</Button>
      </div>
      {problem ? (
        // On a line of its own, under the filters it is about.
        <div className="table-filters__problem">
          <Typography.Text type="danger" role="alert">
            {problem}
          </Typography.Text>
        </div>
      ) : null}
    </form>
  );
}
