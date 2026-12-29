// 工作台专用。字段缺失表示当前服务没有提供该能力或尚未收到回执。
export function createComposer({main, composer, row, usage, openWorkspace, add, button, decisionButton, workspaceCommand, routed, input, start, reactComposer}) {
  const files = !reactComposer && add(composer, 'div', '', 'attachments');
  if (files) {
    files.role = 'status';
    files.hidden = true;
  }
  const left = add(row, 'div', '', 'tools');
  const bar = add(main, 'div', '', 'status-bar');
  const pop = add(main, 'div', '', 'tool-pop');
  pop.id = 'toolPop';
  const pane = add(pop, 'div');
  pop.append(usage);
  pop.hidden = true;
  pop.role = 'group';
  let state, active, showUsed = false, fileKey, accessKey, gitKey, statsKey;

  function icon(parent, name) {
    const el = add(parent, 'i', '', 'icon '+name);
    el.ariaHidden = 'true';
    return el;
  }
  function tool(parent, id, glyph, title, fn) {
    const b = button(parent, '', () => fn ? fn() : toggle(b));
    b.id = id;
    b.title = b.ariaLabel = title;
    if (glyph) icon(b, glyph);
    if (!fn) b.ariaExpanded = 'false';
    return b;
  }
  const pick = tool(left, 'addFile', 'plus', '添加与操作');
  const access = tool(left, 'access', 'shield', '会话权限');
  const badge = add(access, 'span');
  const project = tool(bar, 'project', '', '当前项目');
  icon(project, 'heart');
  const name = add(project, 'span');
  const branch = tool(bar, 'branch', 'git', '分支与改动');
  const ref = add(branch, 'span');
  const changes = add(branch, 'span', '', 'changes');
  const stats = tool(bar, 'stats', '', '用量详情');
  const speed = add(stats, 'span', '', 'speed');
  icon(speed, 'gauge');
  const rate = add(speed, 'span');
  const quota = add(stats, 'span', '', 'quota');
  const meter = add(quota, 'i');
  const limit = add(quota, 'span');
  const context = add(stats, 'span', '', 'context');
  const ring = add(context, 'i');
  const percent = add(context, 'span');

  // 权限、项目等仍使用原弹层。先卸下附件菜单，再把容器交回原来的渲染逻辑。
  function clearPane() {
    reactComposer?.hideMenu();
    pane.replaceChildren();
  }
  function closeSearch() {
    if (!search) return;
    if (queryTimer) clearTimeout(queryTimer);
    search = results = null;
    routed({kind:'hideReferences'});
  }
  function dismiss(focus = true) {
    if (!active) return false;
    closeSearch();
    reactComposer?.hideMenu();
    active.ariaExpanded = 'false';
    if (focus) active.focus();
    pop.hidden = true;
    active = null;
    return true;
  }
  function place() {
    if (!active) return;
    const box = active.getBoundingClientRect();
    const rect = composer.getBoundingClientRect();
    const wide = pop.className === 'tool-pop add-menu';
    pop.style.setProperty('--menu-width', (rect.width || 300)+'px');
    pop.style.setProperty('--left', Math.max(8, wide ? rect.left : box.left) + 'px');
    pop.style.setProperty('--bottom', Math.min(innerHeight - 138, innerHeight - box.top + 6) + 'px');
  }
  function toggle(el) {
    if (active === el) return dismiss();
    dismiss(false);
    active = el;
    pop.className = el === pick ? 'tool-pop add-menu' : 'tool-pop';
    el.ariaExpanded = 'true';
    pop.ariaLabel = el.ariaLabel;
    pop.hidden = false;
    details();
    place();
    [...pane.querySelectorAll('button')].find(b => !b.disabled)?.focus();
  }
  window.addEventListener('resize', place);
  window.addEventListener('pointerdown', e => {
    if (active && !active.contains(e.target) && !pop.contains(e.target)) dismiss(false);
  }, true);

  let search, results, queryTimer, refsKey;
  function run(packet) {
    dismiss(false);
    input.focus();
    routed(packet);
  }
  function chooseProject(kind) {
    const apply = () => run({kind, confirmed:true});
    if (kind === 'adoptProject' || !(state.messages?.length || state.attachments?.items.length || state.access?.current)) return apply();
    clearPane();
    usage.hidden = true;
    add(pane, 'strong', '切换项目并开始新对话？');
    add(pane, 'small', '保留未发送的文字。当前历史、附件和临时权限不会带进新对话。');
    const actions = add(pane, 'div', '', 'scope-actions');
    button(actions, '取消', () => dismiss()).focus();
    decisionButton(actions, '继续', 'project-'+state.route+'-'+state.action, apply, 'once');
  }
  function back() {
    pop.className = 'tool-pop add-menu';
    details();
    place();
  }
  function submenu(title) {
    clearPane();
    pop.className = 'tool-pop';
    usage.hidden = true;
    button(pane, '‹  '+title, back, 'link');
    place();
  }
  function delegate() {
    submenu('委派给 Agent');
    add(pane, 'small', '选择独立会话，下一步核对模型和任务内容。');
    for (const [key, title] of [['codex','Codex'],['pi','Pi']]) {
      button(pane, title, () => run({kind:'startDelegate',provider:key})).id = 'assign-'+key;
    }
  }
  function choose() {
    run({kind:'chooseFiles'});
  }
  function addMenu() {
    const enabled = !!state.attachments;
    const note = enabled ? '' : '仅 Codex';
    const mac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
    const entries = [
      {id:'addPhotos',title:'添加文件或照片…',glyph:'clip',run:enabled && choose,shortcut:mac ? '⌘U' : 'Ctrl+U',note},
      {id:'addFolder',title:'添加文件夹…',glyph:'folder',run:enabled && (() => run({kind:'chooseFolder'})),note,
        tooltip:'仅添加目录引用，不更换项目或授予权限'},
      {id:'addArtifact',title:'添加产物…',glyph:'art',run:enabled && artifacts,note},
      {id:'capturePage',title:'截取浏览器画面',glyph:'camera',note:'未打开网页'},
      null,
      {id:'mentionFile',title:'提及文件…',glyph:'at',run:enabled && mentions,shortcut:'@',note},
      {id:'showCommands',title:'命令…',glyph:'command',run:commands,shortcut:'/'},
      null,
      {id:'delegateAgent',title:'委派给 Agent…',glyph:'agent',run:delegate},
    ];
    if (reactComposer) return reactComposer.showMenu(pane, {kind:'add',entries});
    for (const entry of entries) {
      if (!entry) { add(pane, 'hr'); continue; }
      const b = button(pane, entry.title, entry.run || (() => {}), 'add-option '+entry.glyph);
      b.id = entry.id;
      b.disabled = !entry.run;
      if (entry.tooltip) b.title = entry.tooltip;
      if (entry.note) add(b, 'small', entry.note);
      if (entry.shortcut) add(b, 'span', entry.shortcut, 'shortcut');
    }
  }
  function attachmentPage(content) {
    pop.className = 'tool-pop';
    usage.hidden = true;
    reactComposer.showMenu(pane, {...content,back,choose});
    place();
  }
  function artifacts() {
    const refs = state.references;
    const select = id => run({kind:'addReference',artifact:true,generation:refs.generation,id});
    if (reactComposer) return attachmentPage({kind:'artifacts',artifacts:refs?.artifacts || [],select});
    submenu('添加产物');
    if (!refs?.artifacts.length) add(pane, 'small', '本次对话还没有可添加的文件产物。');
    else refs.artifacts.forEach((file, id) => button(pane, file, () => select(id)));
    button(pane, '选择已导出的文件…', choose, 'link');
  }
  function query() {
    if (queryTimer) clearTimeout(queryTimer);
    queryTimer = setTimeout(() => {
      if (search) routed({kind:'listReferences',query:search.value});
    }, 100);
  }
  function showFiles(refs = state.references) {
    refsKey = JSON.stringify(refs);
    const select = id => run({kind:'addReference',generation:refs.generation,id});
    if (reactComposer) return attachmentPage({
      kind:'mentions', project:!!state.project, chooseProject:() => chooseProject('chooseProject'),
      query, references:refs, select,
    });
    results.replaceChildren();
    if (!refs || refs.loading) return add(results, 'small', '正在读取项目文件…');
    if (!refs.files.length) return add(results, 'small', '没有匹配的文件，可从本机选择。');
    for (const f of refs.files) button(results, f.name, () => select(f.id));
  }
  function mentions() {
    if (reactComposer) {
      showFiles(null);
      search = pane.querySelector('input');
    } else {
      submenu('提及文件');
      if (state.project) {
        search = add(pane, 'input');
        search.placeholder = '搜索项目文件';
        search.ariaLabel = search.placeholder;
        results = add(pane, 'div', '', 'matches');
        search.oninput = query;
        add(results, 'small', '正在读取项目文件…');
      } else {
        add(pane, 'small', '无项目，可先选择项目或添加单个文件。');
        button(pane,'选择项目文件夹…',() => chooseProject('chooseProject'));
      }
      button(pane, '选择本机文件…', choose, 'link');
    }
    refsKey = undefined;
    if (search) {
      search.focus();
      routed({kind:'listReferences',refresh:true});
    }
  }
  function commands() {
    submenu('命令');
    const options = [['/new　新对话',start],['/project　当前项目',project],['/permissions　会话权限',access],['/usage　用量详情',stats]];
    for (const [label, target] of options) {
      if (!target.hidden) button(pane, label, () => { dismiss(false); target.click(); }).disabled = target.disabled;
    }
  }
  function shortcut(e) {
    if (!state || pick.disabled || state.picking || state.delegation || state.question || e.repeat || e.isComposing) return false;
    if ((e.metaKey || e.ctrlKey) && e.key?.toLowerCase() === 'u' && state.attachments) {
      e.preventDefault();
      run({kind:'chooseFiles'});
      return true;
    }
    if (e.target !== input || e.metaKey || e.ctrlKey || e.altKey || !((e.key === '@' && state.attachments) || e.key === '/')) return false;
    const before = input.value.slice(0, input.selectionStart ?? input.value.length);
    if (e.key === '/' ? before.trim() : /\S$/.test(before)) return false;
    e.preventDefault();
    if (active !== pick) toggle(pick);
    if (e.key === '@') mentions(); else commands();
    return true;
  }
  pop.onkeydown = e => {
    if (!['ArrowDown','ArrowUp'].includes(e.key) || e.isComposing) return;
    const items = [...pane.querySelectorAll('button')].filter(b => !b.disabled);
    if (!items.length) return;
    e.preventDefault();
    let i = items.indexOf(document.activeElement);
    if (i < 0) i = e.key === 'ArrowDown' ? -1 : 0;
    items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length].focus();
  };
  function permissions() {
    const s = state, a = s.access;
    const modes = {auto:'自动审查', full:'完全访问', standard:'恢复只读'};
    const reason = a.changing ? '正在等待 Codex 确认权限…' : !s.ready ? '请先连接 Codex 或确认旧对话目录。' :
      a.checkingCli ? '正在核验本机 Codex CLI…' : !a.sessionCli ? '该平台的 Codex CLI 尚未通过会话权限验证。' :
      !a.canGrant ? a.warning || '请等待当前任务结束，或核对目录是否可用。' : '';
    add(pane, 'strong', '会话权限');
    add(pane, 'small', (s.project || '无项目')+' · 只对本次对话生效');
    for (const [key, title] of Object.entries(modes)) {
      if (key === 'standard' && (!a.current || a.mode === key)) continue;
      const option = button(pane, title, () => {
        clearPane();
        add(pane, 'strong', '切换到'+title+'？');
        add(pane, 'small', key === 'full' ?
          '本次对话可在项目外读写文件、执行命令和联网，无需逐次批准。操作可能无法撤销。' :
          key === 'auto' ? '可修改当前工作区。联网和越界操作由 Codex 审查，不会自动放开网络。' :
            '恢复只读并限制联网。已经执行的操作不会撤销。', key === 'full' ? 'caution' : '');
        const actions = add(pane, 'div', '', 'scope-actions');
        const cancel = button(actions, '取消', () => dismiss());
        decisionButton(actions, '确认'+title, 'mode-'+s.action+'-'+key, () => {
          if (active !== access) return;
          dismiss();
          workspaceCommand(s, 'sessionAccess', key);
        }, 'once');
        cancel.focus();
      });
      option.title = key === 'auto' ? '允许修改工作区，额外操作交给 Codex 审查' : key === 'full' ? '允许访问工作区外的文件和网络，无需逐次审批' : '恢复只读、禁网';
      option.ariaPressed = String(key === a.mode);
      option.disabled = !!reason || key === a.mode;
    }
    if (reason) add(pane, 'small', reason, 'caution');
    button(pane, '目录与权限 ›', () => openWorkspace(access), 'link');
  }
  function gitDetails() {
    const {git, project:cwd} = state;
    add(pane, 'strong', active === branch ? git.branch : '当前项目');
    add(pane, 'small', cwd || '无项目 · 使用独立工作目录');
    if (active === project) {
      if (state.legacyProject) {
        add(pane, 'small', '旧对话原目录 · '+state.legacyProject);
        button(pane, '沿用此项目并恢复对话', () => chooseProject('adoptProject'));
      }
      button(pane, '选择项目文件夹…', () => chooseProject('chooseProject'));
      if (cwd || state.legacyProject) button(pane, '新建无项目对话', () => chooseProject('clearProject'));
      if (!cwd) return;
    }
    if (git && active === branch) {
      const {diff, upstream, other, notice, untracked, ahead, behind} = git;
      const delta = ahead != null && behind != null ? ' · 领先 '+ahead+'，落后 '+behind : '';
      add(pane, 'small', upstream ? '本地上游 '+upstream+delta : '没有上游分支');
      if (notice) add(pane, 'small', notice);
      if (diff) {
        add(pane, 'strong', '相对 HEAD · '+diff.count+' 个文件  +'+diff.added+'  −'+diff.removed);
        for (const {path, lines} of diff.files) {
          const line = add(pane, 'div', '', 'file-line');
          add(line, 'span', path);
          add(line, 'small', lines ? '+'+lines[0]+'  −'+lines[1] : '二进制');
        }
        if (diff.files.length < diff.count) add(pane, 'small', '仅显示前 '+diff.files.length+' 个文件');
      }
      if (untracked) {
        add(pane, 'strong', '未跟踪 · '+untracked+' 个文件，未计入增删');
        for (const path of other) add(pane, 'small', path);
        if (other.length < untracked) add(pane, 'small', '仅显示前 '+other.length+' 个文件');
      }
    } else add(pane, 'small', git?.branch || git?.notice || '暂无 Git 信息');
    button(pane, '刷新项目状态', () => routed({kind:'refreshProject'}), 'link');
  }
  function details() {
    closeSearch();
    clearPane();
    usage.hidden = active !== stats && !(active === project && stats.hidden);
    if (active === access) return permissions();
    if (active === project || active === branch) return gitDetails();
    if (active === pick) return addMenu();
    add(pane, 'strong', state.provider+' · 用量');
    const u = state.usage;
    if (u?.speed) add(pane, 'small', rate.textContent+' · '+u.speed.tokens+' 个输出 token / '+
      u.speed.seconds.toFixed(1)+' 秒，含等待及工具时间');
    if (u?.context) add(pane, 'small', '上下文已用 '+u.context.used.toLocaleString()+' / '+
      u.context.size.toLocaleString()+' tokens');
    if (!quota.hidden && u) button(pane, '状态栏显示'+(showUsed ? '剩余' : '已用')+'额度', () => {
      showUsed = !showUsed;
      metrics(state);
      details();
    }, 'link');
  }
  function metrics(s) {
    const u = s.usage;
    const ag = s.provider === 'Antigravity' || s.provider === 'Pi';
    const windows = [s.limits?.primary, s.limits?.secondary].filter(l => Number.isFinite(l?.usedPercent));
    const l = windows.find(w => w.windowDurationMins === 10080) || windows[0];
    const label = [];
    speed.hidden = !u?.speed;
    if (u?.speed) {
      rate.textContent = '约 '+Math.round(u.speed.tokens/u.speed.seconds)+' tok/s';
      label.push(rate.textContent);
    }
    quota.hidden = ag ? !Number.isFinite(s.tokens) : !l;
    meter.hidden = ag;
    if (ag) {
      limit.textContent = s.tokens?.toLocaleString()+' tokens';
      if (!quota.hidden) label.push('本轮 '+limit.textContent);
    } else if (l) {
      const mins = l.windowDurationMins;
      const duration = !mins ? '订阅' : mins%1440 === 0 ? mins/1440+' 天' :
        mins%60 === 0 ? mins/60+' 小时' : mins+' 分钟';
      const value = Math.round(Math.min(100, Math.max(0, showUsed ? l.usedPercent : 100-l.usedPercent))*10)/10;
      meter.style.setProperty('--fill', value+'%');
      limit.textContent = (s.limitsStale ? '缓存 ' : '')+duration+' '+(showUsed ? '已用 ' : '')+value+'%';
      label.push((showUsed ? '' : '剩余 ')+limit.textContent);
    }
    context.hidden = !u?.context;
    if (u?.context) {
      const pct = Math.round(u.context.used/u.context.size*100);
      percent.textContent = pct+'%';
      context.className = 'context'+(pct >= 85 ? ' near' : '');
      ring.style.setProperty('--fill', Math.min(100, pct)+'%');
      label.push('上下文已用 '+pct+'%');
    }
    stats.title = stats.ariaLabel = label.join(' · ') || '用量详情';
    stats.hidden = !label.length;
  }
  function render(s, pending) {
    const collaboration = document.getElementById('collaborate');
    collaboration.title = collaboration.ariaLabel = collaboration.textContent;
    const locked = !!(s.busy || pending || s.question);
    const a = s.access, batch = s.attachments;
    if (s.picking || s.question || s.provider !== state?.provider || s.route !== state?.route || s.action !== state?.action) dismiss(false);
    state = s;
    pick.hidden = false;
    project.disabled = locked;
    pick.disabled = locked || !!batch?.loading;
    access.hidden = !a || (s.provider && s.provider !== 'Codex');
    access.disabled = !!a?.changing;
    badge.textContent = a?.changing ? '正在核对…' : a?.mode === 'full' ? '完全访问' : a?.mode === 'auto' ? '自动审查' : '权限';
    access.title = access.ariaLabel = '会话权限 · '+(a?.mode === 'standard' ? '查看权限范围' : badge.textContent);
    const key = JSON.stringify([a?.confirmation, a?.mode, a?.canGrant, a?.sessionCli, a?.checkingCli, a?.changing, a?.next, s.ready, locked]);
    if (key !== accessKey && active === access) dismiss(false);
    accessKey = key;
    const fk = JSON.stringify([s.route,s.action,batch,locked]);
    if (fileKey !== fk) {
      fileKey = fk;
      if (reactComposer) reactComposer.setFiles(batch, locked);
      else {
        files.replaceChildren();
        files.hidden = !batch || !(batch.items.length || batch.loading || batch.error);
        if (batch?.loading) add(files, 'small', '读取附件中…');
        if (batch?.error) button(files, batch.error+' ×', () => routed({kind:'removeFile', id:0}), 'caution').disabled = locked;
        for (const f of batch?.items || []) {
          const chip = button(files, f.name+'  ×', () => routed({kind:'removeFile', id:f.id}));
          chip.title = chip.ariaLabel = '移除 '+(f.path || f.name+' · '+f.size.toLocaleString()+' 字节');
          chip.disabled = locked;
        }
      }
    }
    if (search && refsKey !== JSON.stringify(s.references)) showFiles();
    const cwd = s.project, git = cwd && s.git;
    const gk = JSON.stringify([cwd, git, s.legacyProject]);
    if (gitKey !== gk) {
      gitKey = gk;
      name.textContent = cwd?.split(/[\\/]/).filter(Boolean).pop() || cwd || '无项目';
      project.title = project.ariaLabel = cwd || '无项目 · 选择项目文件夹';
      branch.hidden = !git?.branch;
      if (git?.branch) {
        ref.textContent = git.branch;
        changes.textContent = (git.diff ? '+'+git.diff.added+'  −'+git.diff.removed : '')+
          (git.ahead ? '  ↑'+git.ahead : '')+(git.behind ? '  ↓'+git.behind : '');
        branch.title = branch.ariaLabel = git.branch+' '+changes.textContent+' · 查看改动';
      }
      if (active === branch && branch.hidden) dismiss(false);
      if (active === project || active === branch) details();
    }
    const sk = JSON.stringify([s.provider,s.usage,s.limits,s.limitsStale,s.tokens]);
    if (statsKey !== sk) {
      statsKey = sk;
      metrics(s);
      if (active === stats && stats.hidden) dismiss(false);
      if (active === stats || active === project) details();
    }
  }
  return {render, dismiss, shortcut};
}
