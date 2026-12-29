import { useRef, type KeyboardEvent } from 'react';

export type QuestionProps = {
  question: {
    text: string;
    approval?: boolean;
    options: readonly { label: string; description?: string }[];
  };
  answer(text: string, event: MouseEvent): void;
};

function navigate(event: KeyboardEvent<HTMLButtonElement>, index: number) {
  if (event.nativeEvent.isComposing || event.keyCode === 229 || event.altKey || event.ctrlKey || event.metaKey) return;
  const buttons = event.currentTarget.parentElement!.querySelectorAll('button');
  const count = buttons.length;
  const to: Record<string, number> = { ArrowUp:index-1, ArrowDown:index+1, Home:0, End:count-1 };
  if (!Object.hasOwn(to, event.key)) return;
  event.preventDefault();
  buttons[(to[event.key] + count) % count].focus();
}

export function Question({ question, answer, disabled }: QuestionProps & { disabled: boolean }) {
  const custom = useRef<HTMLInputElement>(null);
  const submit = useRef<HTMLButtonElement>(null);
  const label = question.options?.length ? '其他答案' : '输入你的答案';
  return (
    <>
      <div className="choices" data-renderer="react">
        <strong>{question.text}</strong>
        {question.approval ? <small>无法核验此请求，请在工作台检查会话状态</small> :
          question.options.map((option, index) =>
            <button key={index} className="option" disabled={disabled}
              onClick={event => answer(option.label, event.nativeEvent)}
              onKeyDown={event => navigate(event, index)}>
              <span className="number" aria-hidden="true">{index + 1}</span>
              <span>{option.label}{option.description && <small>{option.description}</small>}</span>
            </button>)}
      </div>
      {!question.approval && <div className="reply">
        <input ref={custom} aria-label={label} placeholder={label} maxLength={2000}
          onKeyDown={event => {
            if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing || event.keyCode === 229) return;
            event.preventDefault();
            if (!event.repeat) submit.current?.click();
          }} />
        <button ref={submit} aria-label="提交自定义答案" disabled={disabled} onClick={event => {
          const text = custom.current?.value.trim();
          if (text) answer(text, event.nativeEvent);
          else custom.current?.focus();
        }}>提交</button>
      </div>}
    </>
  );
}
