import { useRef } from 'react';

export type Deliberate = (key: string, event: MouseEvent) => boolean;

type ButtonProps = {
  request: string;
  deliberate: Deliberate;
  submit(): void;
  children: string;
  disabled?: boolean;
  className?: string;
};

// 只接受在当前按钮上开始的操作。切换请求会卸载按钮，旧的按下状态不会传给新请求。
export function DecisionButton({ request, deliberate, submit, children, disabled, className }: ButtonProps) {
  const pressed = useRef(false);
  return (
    <button className={className} disabled={disabled}
      onPointerDown={event => { pressed.current = event.button === 0 && event.isPrimary !== false; }}
      onPointerCancel={() => { pressed.current = false; }}
      onBlur={() => { pressed.current = false; }}
      onKeyDown={event => {
        if (event.key !== 'Enter' && event.key !== ' ') return;
        pressed.current = !event.nativeEvent.isComposing && event.keyCode !== 229 && !event.repeat &&
          !event.ctrlKey && !event.metaKey && !event.altKey;
        if (!pressed.current) event.preventDefault();
      }}
      onClick={event => {
        const active = pressed.current;
        pressed.current = false;
        if (active && !disabled && deliberate(request, event.nativeEvent)) submit();
      }}>{children}</button>
  );
}

export type ApprovalProps = {
  request: string;
  approval: {
    summary: string;
    detail?: string;
    reason?: string;
    updating?: boolean;
    accept: boolean;
    decline: boolean;
  };
  decide(decision: 'accept' | 'decline'): void;
};

export function Approval({ approval, request, decide, disabled, deliberate }:
  ApprovalProps & { disabled: boolean; deliberate: Deliberate }) {
  const guard = { request, disabled, deliberate };
  return (
    <>
      <strong className="approval-summary">{approval.summary}</strong>
      <div className="approval-info" tabIndex={0}>
        {approval.detail && <pre>{approval.detail}</pre>}
        {approval.reason ? <small className="caution">{approval.reason}</small> :
          approval.updating ? <small>正在核对最新状态…</small> :
          approval.accept && <small>仅针对这一项操作，不会记住本次例外。</small>}
      </div>
      <div className="decisions" data-renderer="react">
        {approval.decline && <DecisionButton {...guard} submit={() => decide('decline')}>拒绝</DecisionButton>}
        {approval.accept && <DecisionButton {...guard} className="once" submit={() => decide('accept')}>仅允许本次</DecisionButton>}
      </div>
    </>
  );
}
