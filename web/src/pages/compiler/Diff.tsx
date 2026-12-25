import { useEffect, useRef } from 'react';
import { editor } from 'monaco-editor/esm/vs/editor/editor.api.js';

export default function Diff({
  before,
  after,
  light,
}: {
  before: string;
  after: string;
  light: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!host.current) return undefined;
    const view = editor.createDiffEditor(host.current, {
      readOnly: true,
      originalEditable: false,
      automaticLayout: true,
      theme: light ? 'vs' : 'estudy',
      renderSideBySide: false,
      diffWordWrap: 'on',
      wordWrap: 'on',
      minimap: { enabled: false },
      lineNumbersMinChars: 2,
      scrollBeyondLastLine: false,
      fontSize: 17,
      lineHeight: 28,
      padding: { top: 12 },
      renderOverviewRuler: false,
      enableSplitViewResizing: false,
    });
    const original = editor.createModel(before, 'plaintext'),
      modified = editor.createModel(after, 'plaintext');
    view.setModel({ original, modified });
    return () => {
      view.dispose();
      original.dispose();
      modified.dispose();
    };
  }, [before, after, light]);
  return <div className="ec-code" ref={host} aria-label="原句与改写对比" />;
}
