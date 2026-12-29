import { useRef, type KeyboardEvent, type RefObject } from 'react';
import { EffortControl, type Appearance, type EffortOptions } from './EffortControl';

type Provider = 'codex' | 'antigravity' | 'pi';
type Model = {
  id: string;
  name: string;
  preferred?: boolean;
  efforts: readonly string[];
};

export type PickerOptions = EffortOptions & {
  names: Record<Provider, string>;
  browse(provider: Provider): void;
  select(model: Model, source: HTMLButtonElement): void;
  load(): void;
  login(): void;
  deliberate(key: string, event: MouseEvent): boolean;
};

export type PickerSnapshot = {
  service: Provider;
  catalog: { models: readonly Model[]; loading?: boolean; error?: string; login?: boolean };
  model?: Model | null;
  target?: Model | null;
  warning: string;
  choice: { effort: string } | null;
};

export type Confirmation = {
  title: string;
  description: string;
  reset: string;
  key: string;
  cancel(): void;
  accept(): void;
};

function SwitchButtons({ request, options }: { request: Confirmation; options: PickerOptions }) {
  const pressed = useRef(false);
  return (
    <div className="model-actions">
      <button id="cancelSwitch" autoFocus onClick={request.cancel}>取消</button>
      <button id="confirmSwitch"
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
          if (active && options.deliberate(request.key, event.nativeEvent)) request.accept();
        }}>切换并续聊</button>
    </div>
  );
}

function navigate(event: KeyboardEvent<HTMLButtonElement>, i: number) {
  if (event.nativeEvent.isComposing || event.keyCode === 229) return;
  const buttons = event.currentTarget.parentElement!.querySelectorAll('button');
  const count = buttons.length;
  const to: Record<string, number> = {
    ArrowLeft:i-1, ArrowRight:i+1, ArrowUp:i-1, ArrowDown:i+1, Home:0, End:count-1,
  };
  if (!Object.hasOwn(to, event.key)) return;
  event.preventDefault();
  buttons[(to[event.key] + count) % count].focus();
}

type Props = {
  snapshot: PickerSnapshot;
  listVersion: number;
  options: PickerOptions;
  appearance: Appearance;
  confirmation: Confirmation | null;
  targetRef: RefObject<HTMLButtonElement | null>;
};

export function Picker({ snapshot, listVersion, options, appearance, confirmation, targetRef }: Props) {
  const { service, catalog, model, target, warning, choice } = snapshot;
  const { names } = options;
  return (
    <>
      <div className="services" data-renderer="react">
        {(Object.keys(names) as Provider[]).map(key =>
          <button id={'service-' + key} key={key} aria-pressed={key === service} onClick={() => options.browse(key)}>
            <i className={'engine-mark ' + key} /><span>{names[key]}</span>
          </button>)}
      </div>
      <div id="modelList" key={listVersion} role="group" aria-label="可用模型">
        {catalog.loading || !catalog.models.length ? (
          <div className="model-empty">
            <i className={'engine-mark ' + service} />
            <strong>{catalog.loading ? '正在读取模型…' : catalog.error || '暂时没有可用模型'}</strong>
            {!catalog.loading && (catalog.login ?
              <button className="link" id="loginAgy" onClick={event => {
                event.currentTarget.disabled = true;
                options.login();
              }}>登录 Antigravity ↗</button> :
              <button className="link" onClick={options.load}>重新读取</button>)}
          </div>
        ) : catalog.models.map((item, index) =>
          <button key={service + ':' + item.id} ref={item === target ? targetRef : null}
            className="model-item" title={item.id} aria-pressed={item === model}
            onClick={event => { if (event.detail <= 1) options.select(item, event.currentTarget); }}
            onKeyDown={event => navigate(event, index)}>
            <span>{item.name}</span>
            {item.preferred && service === 'codex' && <small>默认</small>}
          </button>)}
      </div>
      <div id="modelNotice" role="status" hidden={!warning}>{warning}</div>
      {choice && model ?
        <EffortControl key={JSON.stringify([service, model.id, model.efforts, appearance.style])}
          levels={model.efforts} choice={choice} options={options} appearance={appearance} /> :
        <div id="tiers" hidden />}
      <div id="modelConfirm" hidden={!confirmation} role="alertdialog" aria-label={confirmation?.title}>
        {confirmation && <>
          <strong>{confirmation.title}</strong>
          <p>{confirmation.description}</p>
          {confirmation.reset && <small>{confirmation.reset}</small>}
          <SwitchButtons request={confirmation} options={options} />
        </>}
      </div>
    </>
  );
}
