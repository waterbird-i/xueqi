type FileItem = { id: number; name: string; size: number; path?: string | null };
export type Batch = { items: readonly FileItem[]; loading?: boolean; error?: string };

type Props = { batch?: Batch; revision: number; locked: boolean; remove(id: number): void };

export function Attachments({ batch, revision, locked, remove }: Props) {
  return (
    <div className="attachments" role="status" data-renderer="react"
      hidden={!batch || !(batch.items.length || batch.loading || batch.error)}>
      {batch?.loading && <small>读取附件中…</small>}
      {batch?.error && <button key={revision} className="caution" disabled={locked} onClick={() => remove(0)}>{batch.error} ×</button>}
      {batch?.items.map(file => {
        const title = '移除 ' + (file.path || file.name + ' · ' + file.size.toLocaleString() + ' 字节');
        return <button key={revision + ':' + file.id} title={title} aria-label={title} disabled={locked}
          onClick={() => remove(file.id)}>{file.name}  ×</button>;
      })}
    </div>
  );
}

type Entry = {
  id: string;
  title: string;
  glyph: string;
  run?: (() => void) | false | null;
  shortcut?: string;
  note?: string;
  tooltip?: string;
};

type Submenu = {
  back(): void;
  choose(): void;
  select(id: number): void;
};

type Mentions = Submenu & {
  kind: 'mentions';
  project: boolean;
  chooseProject(): void;
  query(): void;
  references?: {
    generation: number;
    loading?: boolean;
    files: readonly { id: number; name: string }[];
  };
};

export type Menu =
  | { kind: 'add'; entries: readonly (Entry | null)[] }
  | (Submenu & { kind: 'artifacts'; artifacts: readonly string[] })
  | Mentions;

function Matches({ menu }: { menu: Mentions }) {
  const refs = menu.references;
  if (!refs || refs.loading) return <small>正在读取项目文件…</small>;
  if (!refs.files.length) return <small>没有匹配的文件，可从本机选择。</small>;
  return refs.files.map(file => <button key={refs.generation + ':' + file.id}
    onClick={() => menu.select(file.id)}>{file.name}</button>);
}

export function AttachmentMenu({ menu }: { menu: Menu }) {
  if (menu.kind === 'add') {
    return menu.entries.map((entry, i) => !entry ? <hr key={i} /> :
      <button className={'add-option ' + entry.glyph} key={entry.id} data-renderer="react"
        id={entry.id} title={entry.tooltip} disabled={!entry.run} onClick={entry.run || undefined}>
        {entry.title}
        {entry.note && <small>{entry.note}</small>}
        {entry.shortcut && <span className="shortcut">{entry.shortcut}</span>}
      </button>);
  }
  if (menu.kind === 'artifacts') {
    return <>
      <button className="link" onClick={menu.back}>‹  添加产物</button>
      {menu.artifacts.length ? menu.artifacts.map((name, id) =>
        <button key={id} onClick={() => menu.select(id)}>{name}</button>) :
        <small>本次对话还没有可添加的文件产物。</small>}
      <button className="link" onClick={menu.choose}>选择已导出的文件…</button>
    </>;
  }
  return <>
    <button className="link" onClick={menu.back}>‹  提及文件</button>
    {menu.project ? <>
      <input placeholder="搜索项目文件" aria-label="搜索项目文件" onInputCapture={menu.query} />
      <div className="matches"><Matches menu={menu} /></div>
    </> : <>
      <small>无项目，可先选择项目或添加单个文件。</small>
      <button onClick={menu.chooseProject}>选择项目文件夹…</button>
    </>}
    <button className="link" onClick={menu.choose}>选择本机文件…</button>
  </>;
}
