import type { UseQueryResult } from '@tanstack/react-query';
import type { TableProps } from 'antd';

import { Table } from 'antd';
import { useLocation, useNavigate } from 'react-router';

import type { PageResponse } from '@/shared/api/types';

import { LoadFailure } from './LoadFailure';
import { addressWith, pagingOf } from './listAddress';

export interface PagedTableProps<Item> {
  /** The page as it was asked of the backend, with whatever state asking left it in. */
  result: UseQueryResult<PageResponse<Item>>;
  columns: NonNullable<TableProps<Item>['columns']>;
  rowKey: NonNullable<TableProps<Item>['rowKey']>;
  /** What is said when the page has no rows. */
  empty?: string;
}

/**
 * A table of one page of a list the backend pages through. Which page, and
 * how many rows it holds, live in the address of the page (`listAddress`):
 * turning to another page changes the address, and the page asks the backend
 * for what the address says.
 *
 * A page that cannot be loaded says so here, with the request to quote and a
 * way to try again; the page that holds it has nothing to do for that.
 */
export function PagedTable<Item>({ result, columns, rowKey, empty }: PagedTableProps<Item>) {
  const { pathname, search } = useLocation();
  const navigate = useNavigate();
  const paging = pagingOf(search);
  const page = result.data;

  const turnTo = (nextPage: number, nextSize: number): void => {
    const next = `${pathname}${addressWith(search, { page: nextPage, page_size: nextSize })}`;
    if (next !== `${pathname}${search}`) void navigate(next);
  };

  return (
    <>
      <LoadFailure of={result} />
      <Table<Item>
        rowKey={rowKey}
        columns={columns}
        dataSource={page?.items ?? []}
        // The first load is waited for; a later one is not, so the rows stay to be read.
        loading={result.isPending}
        size="middle"
        pagination={{
          current: page?.page ?? paging.page,
          pageSize: page?.page_size ?? paging.pageSize,
          total: page?.total ?? 0,
          showSizeChanger: true,
          pageSizeOptions: [20, 50, 100],
          showTotal: (total) => `共 ${total} 条`,
          onChange: (nextPage, nextSize) => turnTo(nextPage, nextSize),
        }}
        locale={{ emptyText: empty ?? '没有记录' }}
      />
    </>
  );
}
