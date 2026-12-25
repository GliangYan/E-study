import { useEffect, useRef } from 'react';
import * as monaco from 'monaco-editor/esm/vs/editor/editor.api.js';
import 'monaco-editor/esm/vs/editor/contrib/hover/browser/hoverContribution.js';
import 'monaco-editor/esm/vs/editor/contrib/codeAction/browser/codeActionContributions.js';
// Vite provides the worker constructor for ?worker imports.
// oxlint-disable-next-line import/default
import Worker from 'monaco-editor/esm/vs/editor/editor.worker.js?worker';
import { position, type Diagnostic } from './types';

self.MonacoEnvironment = { getWorker: () => new Worker() };
monaco.editor.defineTheme('estudy', {
  base: 'vs-dark',
  inherit: true,
  rules: [],
  colors: {
    'editor.background': '#0d1726',
    'editor.foreground': '#e0eaf6',
    'editor.lineHighlightBackground': '#132238',
    'editorCursor.foreground': '#D4B18A',
    'editorLineNumber.foreground': '#7895b7',
    'editor.selectionBackground': '#345071',
    'editorError.foreground': '#f49791',
  },
});
interface Props {
  fix?: (() => void) | undefined;
  value: string;
  onChange: (v: string) => void;
  run: () => void;
  issues: Diagnostic[];
  focus?: Diagnostic;
  light: boolean;
  size: number;
  busy: boolean;
}
export default function Editor(props: Props) {
  const host = useRef<HTMLDivElement>(null);
  const instance = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const latest = useRef(props);
  useEffect(() => {
    latest.current = props;
  });
  useEffect(() => {
    if (!host.current) return undefined;
    const ed = monaco.editor.create(host.current, {
      value: latest.current.value,
      language: 'plaintext',
      theme: latest.current.light ? 'vs' : 'estudy',
      ariaLabel: '英语编辑器',
      wordWrap: 'on',
      automaticLayout: true,
      fontSize: latest.current.size,
      lineHeight: 32,
      padding: { top: 20 },
      lineNumbersMinChars: 3,
      minimap: { enabled: false },
      scrollBeyondLastLine: false,
      folding: false,
      overviewRulerLanes: 0,
      renderLineHighlight: 'line',
      contextmenu: false,
      quickSuggestions: false,
      renderValidationDecorations: 'on',
    });
    instance.current = ed;
    const change = ed.onDidChangeModelContent(() => latest.current.onChange(ed.getValue()));
    ed.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => latest.current.run());
    const model = ed.getModel();
    const command = ed.addAction({
      id: 'english.fix',
      label: 'Quick Fix · 应用参考答案',
      run: () => latest.current.fix?.(),
    });
    const provider = monaco.languages.registerCodeActionProvider('plaintext', {
      provideCodeActions(target, _range, context) {
        if (target !== model || !latest.current.fix || !context.markers.length) return undefined;
        return {
          actions: [
            {
              title: 'Quick Fix · 应用参考答案',
              kind: 'quickfix',
              command: { id: 'english.fix', title: '应用参考答案' },
            },
          ],
          dispose() {},
        };
      },
    });
    const i = ed.getValue().indexOf('___');
    if (i >= 0 && model)
      ed.setSelection(
        monaco.Range.fromPositions(model.getPositionAt(i), model.getPositionAt(i + 3)),
      );
    return () => {
      provider.dispose();
      command.dispose();
      change.dispose();
      ed.dispose();
      model?.dispose();
      instance.current = null;
    };
  }, []);
  useEffect(() => {
    const ed = instance.current;
    if (ed && props.value !== ed.getValue()) ed.setValue(props.value);
    ed?.updateOptions({ fontSize: props.size, readOnly: props.busy });
    monaco.editor.setTheme(props.light ? 'vs' : 'estudy');
  }, [props.value, props.size, props.light, props.busy]);
  useEffect(() => {
    const model = instance.current?.getModel();
    if (!model) return;
    monaco.editor.setModelMarkers(
      model,
      'english',
      props.issues.flatMap((d) =>
        position(props.value, d)
          ? [
              {
                startLineNumber: model.getPositionAt(d.start ?? 0).lineNumber,
                startColumn: model.getPositionAt(d.start ?? 0).column,
                endLineNumber: model.getPositionAt(d.end ?? 0).lineNumber,
                endColumn: model.getPositionAt(d.end ?? 0).column,
                severity: monaco.MarkerSeverity.Error,
                code: d.code,
                message: [d.message, d.hint].filter(Boolean).join('\n'),
              },
            ]
          : [],
      ),
    );
  }, [props.value, props.issues]);
  useEffect(() => {
    const ed = instance.current,
      model = ed?.getModel(),
      d = props.focus;
    if (!ed || !model || !d || !position(model.getValue(), d)) return;
    const range = monaco.Range.fromPositions(
      model.getPositionAt(d.start ?? 0),
      model.getPositionAt(d.end ?? 0),
    );
    ed.revealRangeInCenter(range);
    ed.setSelection(range);
    ed.focus();
  }, [props.focus]);
  return <div className="ec-code" ref={host} />;
}
