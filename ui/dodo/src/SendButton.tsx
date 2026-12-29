import { useRef } from 'react';

export type Action = {
  label: string;
  disabled: boolean;
  busy: boolean;
  revision: number;
};

type Props = {
  action: Action;
  submit(): void;
  focusInput(): void;
};

export function SendButton({ action, submit, focusInput }: Props) {
  const pressed = useRef<number | null>(null);
  const { label, disabled, busy, revision } = action;
  return (
    <button id="send" data-renderer="react" className={busy ? 'stop' : ''}
      title={label} aria-label={label} disabled={disabled}
      onPointerDown={event => { if (event.button === 0) pressed.current = revision; }}
      onPointerCancel={() => { pressed.current = null; }}
      onKeyDown={event => {
        if (!event.repeat && (event.key === ' ' || event.key === 'Enter')) pressed.current = revision;
      }}
      onClick={event => {
        // 按住停止时，本轮可能已经结束，也可能已经切换到另一轮。
        const changed = pressed.current !== null && pressed.current !== revision;
        pressed.current = null;
        if (changed || event.detail > 1) return focusInput();
        submit();
      }}>
      {label}
    </button>
  );
}
