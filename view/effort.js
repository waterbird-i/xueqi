// Provider keys are kept intact. Only the text on screen is localized.
export function effortName(key, chinese) {
  if (!key) return '固定';
  const names = {
    none:'关闭', minimal:'极低', low:'低', medium:'中', high:'高', xhigh:'超高',
    max:'最大', ultra:'极致', persistent:'持续',
  };
  if (!Object.hasOwn(names, key)) return key;
  return chinese ? names[key] : key[0].toUpperCase() + key.slice(1);
}

export function createEffortControl(sheet, head, tiers, onStyle) {
  const styles = {
    capsule:['悬停胶囊','悬停展开全部档位'],
    slider:['游标推子','拖动游标逐档调节'],
    spectrum:['光谱轨道','渐变色带指示强度'],
    wave:['谐波脉冲','波幅随强度变化'],
    classic:['经典分段','分段按钮直接选择'],
  };
  let prefs = {style:'wave', glow:true, chinese:false};
  let model, choice;
  const sample = {effort:'high'};
  const sampleLevels = ['low','medium','high','xhigh'];

  function add(parent, tag, cls, text = '') {
    const el = document.createElement(tag);
    el.className = cls;
    el.textContent = text;
    parent.append(el);
    return el;
  }
  function action(parent, id, label, cls, fn) {
    const el = add(parent, 'button', cls, label);
    el.id = id;
    el.onclick = fn;
    return el;
  }

  // The preview has its own selection, so experimenting never changes a turn.
  function render(container, levels, target) {
    container.replaceChildren();
    container.className = 'effort-control effort-' + prefs.style + (prefs.glow ? ' lit' : '');
    const title = add(container, 'div', 'tier-title', '思考强度');
    const value = add(title, 'small', '', '模型固定');
    if (!levels.length) return;
    const track = add(container, 'div', 'effort-track');
    track.role = 'group';
    track.ariaLabel = '思考强度';
    const buttons = levels.map((key, i) => {
      const label = effortName(key, prefs.chinese);
      const b = add(track, 'button', 'effort-stop', label);
      b.title = b.ariaLabel = label === key ? key : label + ' · ' + key;
      b.onclick = () => select(i);
      b.onkeydown = e => {
        if (e.isComposing || e.keyCode === 229 || e.altKey || e.ctrlKey || e.metaKey) return;
        const next = {ArrowLeft:i-1, ArrowUp:i-1, ArrowRight:i+1, ArrowDown:i+1,
          Home:0, End:levels.length-1}[e.key];
        if (next == null) return;
        e.preventDefault();
        const index = Math.max(0, Math.min(next, levels.length-1));
        select(index);
        buttons[index].focus();
      };
      return b;
    });
    function select(index) {
      target.effort = levels[index];
      const amount = levels.length === 1 ? 0.5 : index / (levels.length - 1);
      container.style.setProperty('--effort-strength', amount);
      container.style.setProperty('--effort-center', (index + 0.5) / levels.length * 100 + '%');
      value.textContent = effortName(target.effort, prefs.chinese);
      buttons.forEach((b, i) => {
        b.ariaPressed = String(i === index);
        b.tabIndex = i === index ? 0 : -1;
      });
    }
    select(Math.max(0, levels.indexOf(target.effort)));

    // Use the actual button boundaries, including horizontal scroll for long lists.
    function drag(e) {
      const i = buttons.findIndex(b => b.getBoundingClientRect().right > e.clientX);
      const index = i < 0 ? buttons.length - 1 : i;
      if (target.effort !== levels[index]) select(index);
    }
    track.onpointerdown = e => {
      if (e.button !== 0 || !e.isPrimary) return;
      track.setPointerCapture(e.pointerId);
      drag(e);
    };
    track.onpointermove = e => {
      if (track.hasPointerCapture(e.pointerId)) drag(e);
    };
  }

  const open = action(head, 'effortSettings', '样式', 'effort-settings', () => {
    panel.hidden = false;
    refreshSettings();
    cards[prefs.style].focus();
  });
  open.title = open.ariaLabel = '设置思考强度样式';
  const panel = add(sheet, 'div', 'effort-panel');
  panel.hidden = true;
  const bar = add(panel, 'div', 'effort-bar');
  add(bar, 'strong', '', '思考强度样式');
  action(bar, 'effortDone', '完成', 'link', () => {
    panel.hidden = true;
    open.focus();
  });
  const live = add(panel, 'div', 'effort-preview');
  const preview = add(live, 'div', '');
  add(live, 'span', 'effort-caption', '实时预览 · 点击或拖动切换');
  const gallery = add(panel, 'div', 'effort-gallery');
  const cards = {};
  for (const [style, [label, hint]] of Object.entries(styles)) {
    const card = action(gallery, 'effortStyle-'+style, '', 'effort-card', () => change({style}));
    card.title = hint;
    add(card, 'i', 'effort-art effort-'+style);
    add(card, 'span', '', label);
    cards[style] = card;
  }
  function toggle(id, label, key) {
    const b = action(panel, id, label, 'effort-toggle', () => change({[key]:!prefs[key]}));
    b.role = 'switch';
    add(b, 'i', '');
    return b;
  }
  const glow = toggle('effortGlow', '底部氛围光', 'glow');
  const chinese = toggle('effortChinese', '思考强度显示中文', 'chinese');
  function refreshSettings() {
    render(preview, sampleLevels, sample);
    for (const [key, card] of Object.entries(cards)) card.ariaPressed = String(key === prefs.style);
    glow.ariaChecked = String(prefs.glow);
    chinese.ariaChecked = String(prefs.chinese);
  }
  function change(patch) {
    setStyle({...prefs, ...patch});
    onStyle({...prefs});
  }
  function setStyle(value) {
    if (sheet.hidden) panel.hidden = true;
    if (!value || !Object.hasOwn(styles, value.style)) return;
    if (prefs.style === value.style && prefs.glow === value.glow && prefs.chinese === value.chinese) return;
    prefs = {...value};
    if (model) render(tiers, model.efforts, choice);
    if (!panel.hidden) refreshSettings();
  }
  function draw(m, selected) {
    model = m;
    choice = selected;
    render(tiers, model.efforts, choice);
  }
  return {setStyle, draw};
}
