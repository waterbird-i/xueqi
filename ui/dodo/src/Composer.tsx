import { createPortal, flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { AttachmentMenu, Attachments, type Batch, type Menu } from './Attachments';
import { SendButton, type Action } from './SendButton';

type Options = {
  edit(): void;
  keyDown(event: KeyboardEvent): void;
  submit(): void;
  focusInput(): void;
  remove(id: number): void;
};

type EditorState = Action & {
  count: number;
  ready: boolean;
};

function Composer({ state, options }: { state: EditorState; options: Options }) {
  return (
    <>
      {/* 保留浏览器的输入法、选区和撤销栈。仅消息桥在收到匹配回执后清空未再编辑的草稿。 */}
      <textarea rows={1} maxLength={8000} data-renderer="react"
        aria-label={state.ready && !state.busy ? '给 dodo 发消息，按 Enter 发送' : '消息草稿'}
        onInputCapture={options.edit}
        onKeyDownCapture={event => options.keyDown(event.nativeEvent)} />
      <div className="row">
        <small hidden={!state.count}>{state.count ? state.count + ' / 8000' : ''}</small>
        {/* 现有工具栏、协作和模型入口独占此容器的子节点。 */}
        <div id="composerControls" style={{ display:'contents' }} />
        <SendButton action={state} submit={options.submit} focusInput={options.focusInput} />
      </div>
    </>
  );
}

export function mountComposer(container: HTMLElement, options: Options) {
  const root = createRoot(container);
  let state: EditorState = {label:'连接中', disabled:true, busy:false, revision:0, count:0, ready:false};
  let batch: Batch | undefined;
  let fileRevision = 0;
  let locked = false;
  let menu: { host: HTMLElement; content: Menu } | null = null;
  function render() {
    // 同一轮事件里可能连续触发 Enter、点击和原生回执。交互锁必须在下一次操作前生效。
    flushSync(() => root.render(<>
      <Composer state={state} options={options} />
      <Attachments batch={batch} revision={fileRevision} locked={locked} remove={options.remove} />
      {menu && createPortal(<AttachmentMenu menu={menu.content} />, menu.host)}
    </>));
  }
  render();
  return {
    input:container.querySelector('textarea')!,
    row:container.querySelector<HTMLElement>('#composerControls')!,
    send:container.querySelector<HTMLButtonElement>('#send')!,
    setFiles(next: Batch | undefined, disabled: boolean) {
      // 新会话可复用附件编号。按下旧按钮后切换会话，松开时不能移除新附件。
      fileRevision++;
      batch = next;
      locked = disabled;
      render();
    },
    showMenu(host: HTMLElement, content: Menu) {
      menu = { host, content };
      render();
    },
    hideMenu() {
      if (!menu) return;
      menu = null;
      render();
    },
    update(next: EditorState) {
      if (next.revision === state.revision && next.ready === state.ready && next.count === state.count) return;
      state = next;
      render();
    },
  };
}
