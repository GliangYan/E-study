import type { VocabDictionary, VocabWordList } from '@/shared/api/vocab';
import type { TableProps } from 'antd';

import { useQuery } from '@tanstack/react-query';
import { Button, Modal, Table } from 'antd';
import { useState } from 'react';

import { fetchDictionaryWords } from '@/shared/api/vocab';
import { vocabWordsKey } from '@/shared/api/keys';
import { LoadFailure } from '@/shared/ui/LoadFailure';

import { Meanings } from './Meanings';

/** How many words a page of the list holds. The list is read through, not searched: one size is enough. */
const PAGE_SIZE = 20;

interface DictionaryWordsModalProps {
  dictionary: Pick<VocabDictionary, 'id' | 'name'>;
  onClose: () => void;
}

/**
 * The words of a dictionary, a page at a time, in the order they are learned.
 * Which page is on screen is this dialog's own to remember: it is not the
 * address of anything, and closing the dialog is leaving the list.
 */
export function DictionaryWordsModal({ dictionary, onClose }: DictionaryWordsModalProps) {
  const [page, setPage] = useState(1);
  const words = useQuery({
    queryKey: vocabWordsKey(dictionary.id, page, PAGE_SIZE),
    queryFn: ({ signal }) => fetchDictionaryWords(dictionary.id, page, PAGE_SIZE, signal),
  });

  const columns: NonNullable<TableProps<VocabWordList>['columns']> = [
    // Where the word comes in the dictionary: the order it is learned in.
    { title: '#', dataIndex: 'position', width: 72 },
    {
      title: '单词',
      dataIndex: 'headword',
      render: (headword: string, word) => (
        <>
          <span lang="en">{headword}</span>
          {word.phonetic ? (
            <span className="dictionary-word-sound" lang="en">
              {word.phonetic}
            </span>
          ) : null}
        </>
      ),
    },
    {
      title: '释义',
      dataIndex: 'meaning',
      // A word pasted in that the pool did not have has no meaning.
      render: (meaning: VocabWordList['meaning']) =>
        meaning.length > 0 ? (
          <Meanings meaning={meaning} />
        ) : (
          <span className="dictionary-word-waiting">词库暂无释义</span>
        ),
    },
  ];

  return (
    <Modal
      title={`词表：${dictionary.name}`}
      open
      onCancel={onClose}
      width={760}
      footer={<Button onClick={onClose}>关闭</Button>}
    >
      <LoadFailure of={words} />
      <Table<VocabWordList>
        rowKey="word_id"
        size="small"
        columns={columns}
        dataSource={words.data?.items ?? []}
        loading={words.isFetching}
        pagination={{
          current: words.data?.page ?? page,
          pageSize: PAGE_SIZE,
          total: words.data?.total ?? 0,
          showSizeChanger: false,
          showTotal: (total) => `共 ${total} 条`,
          onChange: (next) => setPage(next),
        }}
        locale={{ emptyText: '这本词典里还没有词' }}
      />
    </Modal>
  );
}
