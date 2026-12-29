import { memo, useLayoutEffect } from 'react';

type Message = {
  role: string;
  text: string;
  source?: string;
  peer?: string;
  segment?: number;
};

type Welcome = {
  session?: boolean;
  title: string;
  description: string;
  chooseProject?: (kind: 'adoptProject' | 'clearProject') => void;
};

export type StreamSnapshot = {
  messages: readonly Message[];
  provider?: string;
  empty: Welcome | null;
};

type Inline = ['span' | 'code' | 'strong', string];
type Block = ['pre', string] | ['strong' | 'p', Inline[]];

export type StreamOptions = {
  icon: string;
  botParts: (text: string) => Block[];
  openOpinion: (details: HTMLDetailsElement) => void;
  afterRender: () => void;
};

function WelcomePage({ icon, content }: { icon: string; content: Welcome }) {
  const { session, title, description, chooseProject } = content;
  return (
    <div id="empty" className={session ? 'session' : ''} data-renderer="react">
      <div className="snow" aria-hidden="true"><img alt="dodo" src={icon} /></div>
      <h2>{title}</h2>
      {description && <p>{description}</p>}
      {chooseProject && <>
        <button className="link" onClick={() => chooseProject('adoptProject')}>沿用此项目</button>
        <button className="link" onClick={() => chooseProject('clearProject')}>新建无项目对话</button>
      </>}
    </div>
  );
}

// 每次快照都有新的消息对象。按字段比较，流式输出只重新解析变化的回复。
const MessageRow = memo(function MessageRow({
  role, text, source, peer, options,
}: Message & { options: StreamOptions }) {
  if (role === 'opinion') {
    return (
      <div className="opinion" data-renderer="react">
        <details onToggle={event => options.openOpinion(event.currentTarget)}>
          <summary>查看 {peer} 的独立意见</summary>
          <p>{text}</p>
        </details>
      </div>
    );
  }
  if (role !== 'bot') {
    const style = role === 'user' || role === 'hint' ? role : 'bot';
    return <div className={style} data-renderer="react">{text}</div>;
  }
  return (
    <div className="bot" data-renderer="react">
      <b>{source ? 'dodo · ' + source : 'dodo'}</b>
      {options.botParts(text).map(([Tag, content], i) => (
        <Tag key={i}>
          {typeof content === 'string' ? content :
            content.map(([Part, value], j) => <Part key={j}>{value}</Part>)}
        </Tag>
      ))}
    </div>
  );
});

export function Stream({ options, snapshot }: { options: StreamOptions; snapshot: StreamSnapshot }) {
  useLayoutEffect(options.afterRender);
  const { messages, provider, empty } = snapshot;
  if (empty) {
    // 路径变化时替换旧按钮，避免在旧项目按下、切换后松开时确认了新项目。
    const project = empty.chooseProject ? empty.description : undefined;
    return <WelcomePage key={project} icon={options.icon} content={empty} />;
  }

  // 快照没有消息 ID。按内容区分有展开状态的意见，前面的消息被撤回时仍保留原节点。
  const occurrences = new Map<string, number>();
  return messages.map(({ role, text, source, peer, segment }, index) => {
    let key: string | number = index;
    if (role === 'opinion') {
      const author = source || provider;
      peer ||= author === 'Antigravity' ? 'Codex' : 'Pi';
      const identity = JSON.stringify([segment, author, peer]) + text;
      const occurrence = occurrences.get(identity) || 0;
      occurrences.set(identity, occurrence + 1);
      key = occurrence + ':' + identity;
    }
    return <MessageRow key={key} role={role} text={text} source={source} peer={peer} options={options} />;
  });
}
