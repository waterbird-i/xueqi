import { useState } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { DecisionButton, type Deliberate } from './Approval';

type Grant = {
  disabled: boolean;
  warning: string;
  label: string;
  request: string;
  submit(): void;
};

type WorkspaceSnapshot = {
  path: string;
  capability: string;
  next: string;
  warning?: string;
  notes: readonly string[];
  actions: readonly { label: string; submit(): void; style?: string }[];
  grant?: Grant;
  records: readonly {
    title: string;
    empty: string;
    rows: readonly { text: string; detail: string; title?: string }[];
  }[];
  back(): void;
};

function GrantControls({ grant, deliberate }: { grant: Grant; deliberate: Deliberate }) {
  const [confirming, setConfirming] = useState(false);
  if (!confirming) {
    return <button className="authorize" disabled={grant.disabled}
      onClick={() => flushSync(() => setConfirming(true))}>授权目录写入和联网</button>;
  }
  return (
    <>
      <small className="caution">{grant.warning}</small>
      <button autoFocus onClick={() => flushSync(() => setConfirming(false))}>取消</button>
      <DecisionButton className="once" request={grant.request} deliberate={deliberate}
        submit={grant.submit}>{grant.label}</DecisionButton>
    </>
  );
}

function Workspace({ snapshot, deliberate }: { snapshot: WorkspaceSnapshot; deliberate: Deliberate }) {
  const { path, capability, next, warning, notes, actions, grant, records, back } = snapshot;
  return (
    <>
      <div className="directory-title" data-renderer="react">
        <strong>工作目录</strong><button className="link" onClick={back}>返回对话</button>
      </div>
      <div className="directory-path">{path}</div>
      <section className="scope">
        <div className="scope-line"><span>当前会话</span><b>{capability}</b></div>
        <div className="scope-line"><span>Codex 下轮</span><b>{next}</b></div>
        {warning && <small className="caution">{warning}</small>}
        {notes.map(note => <small key={note}>{note}</small>)}
        {(grant || actions.length > 0) && <div className="scope-actions">
          {grant && <GrantControls grant={grant} deliberate={deliberate} />}
          {actions.map(action => <button key={action.label} className={action.style}
            onClick={action.submit}>{action.label}</button>)}
        </div>}
      </section>
      {records.map(({ title, empty, rows }) => <section key={title} className="records">
        <strong>{title}</strong>
        {rows.length ? <ol>{rows.map((row, index) => <li key={index} title={row.title}>
          <span>{row.text}</span><small>{row.detail}</small>
        </li>)}</ol> : <small>{empty}</small>}
      </section>)}
    </>
  );
}

export function mountWorkspace(container: HTMLElement, deliberate: Deliberate) {
  const root = createRoot(container);
  let generation = 0;
  return (snapshot: WorkspaceSnapshot | null) => {
    // 仅在权限快照或路由变化时重建，不能沿用旧目录的确认或按压状态。
    generation++;
    flushSync(() => root.render(snapshot &&
      <Workspace key={generation} snapshot={snapshot} deliberate={deliberate} />));
  };
}
