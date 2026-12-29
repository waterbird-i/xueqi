import { createRef } from 'react';
import { flushSync } from 'react-dom';
import { Picker, type Confirmation, type PickerOptions, type PickerSnapshot } from './Picker';
import type { Appearance } from './EffortControl';
import { createRoot } from 'react-dom/client';
import { Progress, type PlanStep } from './Progress';
import { Stream, type StreamOptions, type StreamSnapshot } from './Stream';
import { Question, type QuestionProps } from './Question';
import { Approval, type ApprovalProps, type Deliberate } from './Approval';

export function mount(container: HTMLElement) {
  const root = createRoot(container);
  let generation = 0;
  return (plan: readonly PlanStep[] | null | undefined, activity = '') => {
    // 相邻快照可能合并渲染。计划清空后，下一项任务必须从折叠状态开始。
    if (!plan?.length) {
      generation++;
      root.render(activity ? <div className="summary">{activity}</div> : null);
      return;
    }
    root.render(<Progress key={generation} plan={plan} activity={activity} />);
  };
}

export function mountStream(container: HTMLElement, options: StreamOptions) {
  const root = createRoot(container);
  let generation = 0;
  let hadMessages = false;
  return (snapshot: StreamSnapshot) => {
    // 清空和下一批消息可能合并提交，旧对话展开的意见不能带入新对话。
    if (hadMessages && !snapshot.messages.length) generation++;
    hadMessages = !!snapshot.messages.length;
    root.render(<Stream key={generation} options={options} snapshot={snapshot} />);
  };
}

export function mountPicker(container: HTMLElement, options: PickerOptions) {
  const root = createRoot(container);
  const targetRef = createRef<HTMLButtonElement>();
  let listVersion = 0;
  let snapshot: PickerSnapshot | null = null;
  let confirmation: Confirmation | null = null;
  let appearance: Appearance = { style:'wave', glow:true, chinese:false };

  // 只在选择器内容变化时同步提交。消息桥同一轮就要定位 Pi 核验行、恢复焦点或关闭弹层。
  function render() {
    flushSync(() => root.render(snapshot && <Picker snapshot={snapshot} listVersion={listVersion} options={options}
      appearance={appearance} confirmation={confirmation} targetRef={targetRef} />));
  }
  return {
    draw(next: PickerSnapshot) {
      const focused = container.querySelector('#modelList')?.contains(document.activeElement);
      snapshot = next;
      // 旧目录按下的按钮不能在新路由松开后生效。档位轨道和确认框各自保留生命周期。
      listVersion++;
      render();
      const list = container.querySelector<HTMLElement>('#modelList')!;
      list.scrollTop = 0;
      const row = targetRef.current;
      row?.scrollIntoView({ block:'nearest' });
      if (focused) {
        const tab = container.querySelector<HTMLButtonElement>('#service-' + next.service);
        (row || tab)?.focus({ preventScroll:true });
      }
      return row;
    },
    showConfirm(request: Confirmation | null) {
      confirmation = request;
      render();
    },
    setStyle(next?: Appearance) {
      if (!next || !['capsule','slider','spectrum','wave','classic'].includes(next.style)) return;
      if (next.style === appearance.style && next.glow === appearance.glow && next.chinese === appearance.chinese) return;
      appearance = next;
      if (snapshot) render();
    },
    hide() {
      if (!snapshot) return;
      snapshot = confirmation = null;
      render();
    },
  };
}

export { mountComposer } from './Composer';
export { mountWorkspace } from './Workspace';

type Prompt = ({ kind: 'question' } & QuestionProps) | ({ kind: 'approval' } & ApprovalProps);

export function mountPrompt(container: HTMLElement, deliberate: Deliberate) {
  const root = createRoot(container);
  let current: Prompt | null = null;
  let generation = 0;
  let disabled = false;

  function render() {
    const prompt = current;
    flushSync(() => root.render(!prompt ? null : prompt.kind === 'question' ?
      <Question key={generation} {...prompt} disabled={disabled} /> :
      <Approval key={generation} {...prompt} disabled={disabled} deliberate={deliberate} />));
  }
  return {
    show(prompt: Prompt | null) {
      current = prompt;
      generation++;
      disabled = false;
      render();
    },
    setDisabled(next: boolean) {
      // 同题回执只更新按钮，保留自定义答案、选区和输入法状态。
      if (!current || disabled === next) return;
      disabled = next;
      render();
    },
  };
}
