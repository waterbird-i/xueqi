import { useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react';

export type Appearance = {
  style: 'capsule' | 'slider' | 'spectrum' | 'wave' | 'classic';
  glow: boolean;
  chinese: boolean;
};

type Motion = {
  move(index: number, position?: number): void;
  locate(clientX: number, smooth: boolean): [number, number];
  show(visible: boolean): void;
  dispose(): void;
};

export type EffortOptions = {
  effortName(key: string, chinese: boolean): string;
  createEffortMotion(tiers: HTMLElement, track: HTMLElement, buttons: HTMLButtonElement[],
    ticks: HTMLElement[], canvas: HTMLCanvasElement | null): Motion;
  commit(effort: string): void;
};

type Props = {
  levels: readonly string[];
  choice: { effort: string };
  appearance: Appearance;
  options: EffortOptions;
};

export function EffortControl({ levels, choice, appearance, options }: Props) {
  const { style, glow, chinese } = appearance;
  const tiers = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const motion = useRef<Motion | null>(null);
  const drag = useRef<{ pointer: number; origin: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const initial = Math.max(0, levels.indexOf(choice.effort));
  const indexRef = useRef(initial);
  const [index, setIndex] = useState(initial);
  const [shine, setShine] = useState(false);
  const smooth = style === 'slider' || style === 'capsule';
  const amount = levels.length <= 1 ? .5 : index / (levels.length - 1);
  const label = (key: string) => options.effortName(key, chinese);

  // 模型、档位列表或样式变化时由父组件换 key。普通回执保留轨道、焦点和波形。
  useLayoutEffect(() => {
    const node = track.current;
    if (!node || !tiers.current) return;
    const controller = options.createEffortMotion(tiers.current, node,
      Array.from(node.querySelectorAll('button')), Array.from(node.querySelectorAll<HTMLElement>('.vernier i')),
      node.querySelector('canvas'));
    motion.current = controller;
    controller.move(indexRef.current);
    controller.show(true);
    return () => {
      controller.dispose();
      motion.current = null;
    };
  }, [options]);

  // 保存失败时回执可能与上一份快照同档，仍须撤销本地预览。
  useLayoutEffect(() => {
    if (indexRef.current === initial) return;
    drag.current = null;
    setDragging(false);
    setShine(false);
    indexRef.current = initial;
    setIndex(initial);
    motion.current?.move(initial);
  }, [choice, initial]);

  function preview(next: number, position = next) {
    motion.current?.move(next, position);
    if (next === indexRef.current) return;
    setShine(next > indexRef.current);
    indexRef.current = next;
    setIndex(next);
  }
  function choose(next: number) {
    preview(next);
    options.commit(levels[next]);
  }
  function navigate(event: KeyboardEvent<HTMLButtonElement>, from: number) {
    if (event.nativeEvent.isComposing || event.keyCode === 229 || event.altKey || event.ctrlKey || event.metaKey) return;
    const to: Record<string, number> = {
      ArrowLeft:from-1, ArrowUp:from-1, ArrowRight:from+1, ArrowDown:from+1, Home:0, End:levels.length-1,
    };
    if (!Object.hasOwn(to, event.key)) return;
    event.preventDefault();
    const next = Math.max(0, Math.min(to[event.key], levels.length - 1));
    if (next === indexRef.current) return;
    preview(next);
    track.current?.querySelectorAll('button')[next].focus();
    options.commit(levels[next]);
  }
  function move(event: PointerEvent<HTMLDivElement>) {
    if (drag.current?.pointer !== event.pointerId || !motion.current) return;
    preview(...motion.current.locate(event.clientX, smooth));
  }
  function begin(event: PointerEvent<HTMLDivElement>) {
    if (style === 'classic' || levels.length < 2 || event.button !== 0 || !event.isPrimary || drag.current) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { pointer: event.pointerId, origin: indexRef.current };
    setDragging(smooth);
    move(event);
  }
  function finish(event: PointerEvent<HTMLDivElement>, save: boolean) {
    const active = drag.current;
    if (!active || active.pointer !== event.pointerId) return;
    drag.current = null;
    setDragging(false);
    if (save) choose(indexRef.current);
    else preview(active.origin);
  }

  return (
    <div id="tiers" ref={tiers} data-renderer="react"
      className={'effort-control effort-' + style + (glow ? ' lit' : '') + (levels.length ? ' rank-' + Math.round(amount * 3) : '')}
      style={levels.length ? { '--effort-strength': amount, '--effort-center': (index + .5) / levels.length * 100 + '%' } as CSSProperties : undefined}>
      <div className="tier-title">思考强度<small>{levels.length ? label(levels[index]) : '模型固定'}</small></div>
      {levels.length > 0 && (
        <div className="effort-track" ref={track} role="group" aria-label="思考强度"
          style={{ '--steps': levels.length } as CSSProperties}
          onPointerDown={begin}
          onPointerMove={event => {
            if (drag.current && event.currentTarget.hasPointerCapture(event.pointerId)) move(event);
          }}
          onPointerUp={event => finish(event, true)}
          onPointerCancel={event => finish(event, false)}
          onLostPointerCapture={event => finish(event, false)}>
          {style === 'spectrum' && <i className="band">{shine && <i key={index} />}</i>}
          <i className={dragging ? 'effort-thumb dragging' : 'effort-thumb'} aria-hidden="true" />
          {style === 'wave' && <canvas className="effort-pulse" aria-hidden="true" />}
          {style === 'slider' && <div className="vernier">
            {Array.from({ length: (levels.length - 1) * 6 + 1 }, (_, i) =>
              <i key={i} className={i % 6 ? '' : 'major'} />)}
          </div>}
          {levels.map((key, i) => {
            const text = label(key);
            const title = text === key ? key : text + ' · ' + key;
            return <button key={key} className="effort-stop" title={title} aria-label={title}
              disabled={levels.length === 1} aria-pressed={i === index} tabIndex={i === index ? 0 : -1}
              onClick={() => choose(i)} onKeyDown={event => navigate(event, i)}>{text}</button>;
          })}
        </div>
      )}
    </div>
  );
}
